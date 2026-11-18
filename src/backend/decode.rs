use super::{Decoder, PlaybackBackend};
use crate::{clock::monotonic, media, protocol::Session};
use anyhow::{Context, Result, bail, ensure};
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSink;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// Bounded appsink plus two retained tail frames and one next-loop sample.
/// Delivery is to this application, never to an HDMI sink.
pub struct GstDecode {
    pipeline: gst::Pipeline,
    sink: AppSink,
    path: PathBuf,
    decoder: Decoder,
    frame_count: i64,
    fps: u32,
    loop_number: i64,
    next_index: i64,
    first: Option<gst::Sample>,
    tail: BTreeMap<i64, gst::Sample>,
}

impl GstDecode {
    pub fn new(path: &Path, decoder: Decoder) -> Result<Self> {
        Self::with_output(path, decoder, false)
    }

    pub(super) fn for_display(path: &Path, decoder: Decoder) -> Result<Self> {
        Self::with_output(path, decoder, true)
    }

    fn with_output(path: &Path, decoder: Decoder, display: bool) -> Result<Self> {
        gst::init().context("initialize GStreamer")?;
        ensure!(
            gst::ElementFactory::find(decoder.factory()).is_some(),
            "requested decoder {} is not installed; no fallback selected",
            decoder.factory()
        );
        // Keep Pi HEVC surfaces in hardware memory. The display bridge converts
        // GStreamer's packed tile strides to DRM SAND column-height pitches;
        // videoconvert would otherwise untile every pixel on the CPU.
        let conversion = match (display, decoder) {
            (true, Decoder::V4l2Hevc) => {
                "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12:0x0700000000000004 ! "
            }
            (true, Decoder::SoftwareHevc) => "videoconvert ! video/x-raw,format=NV12 ! ",
            _ => "",
        };
        let pipeline = gst::parse::launch(&format!(
            "filesrc name=input ! qtdemux name=demux demux.video_0 ! {} ! {} ! {conversion}appsink name=frames sync=false max-buffers=4 drop=false enable-last-sample=false", decoder.parser(), decoder.factory()
        ))?.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("expected GStreamer pipeline"))?;
        let input = pipeline.by_name("input").context("missing filesrc")?;
        input.set_property(
            "location",
            path.to_str().context("media path must be UTF-8")?,
        );
        let sink = pipeline
            .by_name("frames")
            .context("missing appsink")?
            .downcast::<AppSink>()
            .map_err(|_| anyhow::anyhow!("expected appsink"))?;
        Ok(Self {
            pipeline,
            sink,
            path: path.to_path_buf(),
            decoder,
            frame_count: 0,
            fps: 0,
            loop_number: 0,
            next_index: 0,
            first: None,
            tail: BTreeMap::new(),
        })
    }

    fn check_error(&self) -> Result<()> {
        if let Some(message) = self
            .pipeline
            .bus()
            .and_then(|bus| bus.pop_filtered(&[gst::MessageType::Error]))
            && let gst::MessageView::Error(error) = message.view()
        {
            bail!("GStreamer: {} ({:?})", error.error(), error.debug());
        }
        Ok(())
    }

    fn pull(&self, timeout: f64) -> Result<gst::Sample> {
        self.check_error()?;
        if let Some(sample) = self.sink.try_pull_sample(gst::ClockTime::from_nseconds(
            (timeout.clamp(0.0, 2.0) * 1e9) as u64,
        )) {
            return Ok(sample);
        }
        self.check_error()?;
        bail!("EOS or decoder timeout while waiting for frame")
    }

    fn validate_pts(&self, sample: &gst::Sample, index: i64) -> Result<()> {
        let pts = sample
            .buffer()
            .context("sample has no buffer")?
            .pts()
            .context("decoded frame has no PTS")?;
        let expected = index as f64 / f64::from(self.fps);
        ensure!(
            (pts.nseconds() as f64 / 1e9 - expected).abs() <= 0.001,
            "decoded PTS does not match frame index {index}"
        );
        Ok(())
    }

    fn take_next(&mut self) -> Result<gst::Sample> {
        let sample = match self.first.take() {
            Some(first) => first,
            None => self.pull(2.0)?,
        };
        self.validate_pts(&sample, self.next_index)?;
        self.next_index += 1;
        Ok(sample)
    }

    fn seek_loop(&mut self, loop_number: i64) -> Result<()> {
        self.pipeline
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                gst::ClockTime::ZERO,
            )
            .context("loop seek failed")?;
        self.loop_number = loop_number;
        self.next_index = 0;
        self.first = Some(self.pull(2.0)?);
        self.validate_pts(self.first.as_ref().unwrap(), 0)
    }

    pub(super) fn set_output_caps(&mut self, caps: &gst::Caps, downstream: gst::Pad) -> Result<()> {
        // The appsink/appsrc bridge must preserve the display's format and
        // memory-feature constraints during decoder negotiation.
        self.sink.set_caps(Some(caps));
        // Stateless DMA-BUF decoders require downstream VideoMeta support.
        // Forward allocation negotiation as well as caps across the bridge.
        self.sink
            .static_pad("sink")
            .context("decoder sink has no pad")?
            .add_probe(gst::PadProbeType::QUERY_DOWNSTREAM, move |_, info| {
                if let Some(query) = info.query_mut()
                    && matches!(query.view(), gst::QueryView::Allocation(_))
                    && downstream.peer_query(query)
                {
                    gst::PadProbeReturn::Handled
                } else {
                    gst::PadProbeReturn::Ok
                }
            })
            .context("install display allocation query bridge")?;
        Ok(())
    }

    pub(super) fn caps(&self) -> Result<gst::Caps> {
        self.prepared_sample()?
            .caps()
            .map(ToOwned::to_owned)
            .context("prepared decoder sample has no caps")
    }

    pub(super) fn prepared_sample(&self) -> Result<&gst::Sample> {
        self.first.as_ref().context("decoder has not prerolled")
    }

    /// Retain the selected sample's memory and video metadata for display.
    pub(super) fn sample(&mut self, absolute: i64) -> Result<gst::Sample> {
        self.check_error()?;
        self.tail.retain(|&key, _| key >= absolute);
        if let Some(sample) = self.tail.remove(&absolute) {
            return Ok(sample);
        }
        let (loop_number, index) = (absolute / self.frame_count, absolute % self.frame_count);
        if loop_number != self.loop_number {
            self.seek_loop(loop_number)?;
        }
        while self.next_index < index {
            self.take_next()?;
        }
        self.take_next()
    }
    pub(super) fn validate_media(&self, session: &Session, deadline: f64) -> Result<media::Media> {
        let metadata = media::inspect(&self.path, deadline)?;
        ensure!(
            metadata.codec == self.decoder.codec(),
            "media codec {} does not match requested decoder {} ({}); no fallback selected",
            metadata.codec,
            self.decoder.factory(),
            self.decoder.codec()
        );
        metadata.matches(session)?;
        Ok(metadata)
    }

    pub(super) fn preroll(&mut self, metadata: &media::Media, deadline: f64) -> Result<()> {
        self.frame_count = i64::from(metadata.frames);
        self.fps = metadata.fps;
        ensure!(
            monotonic() < deadline,
            "startup timeout before decoder preroll"
        );
        self.pipeline
            .set_state(gst::State::Playing)
            .context("start decoder")?;
        self.first = Some(self.pull(deadline - monotonic())?);
        self.validate_pts(self.first.as_ref().unwrap(), 0)?;
        ensure!(
            monotonic() < deadline,
            "startup timeout during decoder preroll"
        );
        Ok(())
    }
}

impl PlaybackBackend for GstDecode {
    fn measurement(&self) -> &'static str {
        "decoded_frame_delivery"
    }
    fn prepare(&mut self, session: &Session, deadline: f64) -> Result<()> {
        let metadata = self.validate_media(session, deadline)?;
        self.preroll(&metadata, deadline)
    }
    fn deliver(&mut self, absolute: i64) -> Result<()> {
        self.sample(absolute)?;
        Ok(())
    }
    fn prepare_ahead(&mut self, absolute: i64) -> Result<()> {
        let (loop_number, index) = (absolute / self.frame_count, absolute % self.frame_count);
        if self.frame_count >= 3 && index >= self.frame_count - 3 && self.loop_number == loop_number
        {
            while self.next_index < self.frame_count {
                let key = loop_number * self.frame_count + self.next_index;
                let sample = self.take_next()?;
                self.tail.insert(key, sample);
            }
            self.seek_loop(loop_number + 1)?;
        }
        Ok(())
    }
}

impl Drop for GstDecode {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        self.first = None;
        self.tail.clear();
    }
}
