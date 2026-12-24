use super::{Decoder, PlaybackBackend};
use crate::rate::FrameRate;
use crate::{clock::monotonic, media, protocol::Session};
use anyhow::{Context, Result, bail, ensure};
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSink;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

// Four remaining frames give the seek five frame periods including the
// frame just submitted. Trade two appsink slots for two more tail slots.
const TAIL_FRAMES: i64 = 4;

pub struct GstDecode {
    stream: Stream,
    pending: Option<Prefetch>,
}

struct Prefetch {
    tail: mpsc::Receiver<(i64, gst::Sample)>,
    worker: thread::JoinHandle<Result<Stream>>,
}

// Only one thread pulls from the pipeline at a time. While prefetching,
// the playback thread reads the channel and leaves its cursor untouched.
#[derive(Clone)]
struct Stream {
    pipeline: gst::Pipeline,
    sink: AppSink,
    path: PathBuf,
    decoder: Decoder,
    frame_count: i64,
    fps: FrameRate,
    loop_number: i64,
    next_index: i64,
    first: Option<gst::Sample>,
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
            "filesrc name=input ! qtdemux name=demux demux.video_0 ! {} ! {} ! {conversion}appsink name=frames sync=false max-buffers=2 drop=false enable-last-sample=false", decoder.parser(), decoder.factory()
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
            pending: None,
            stream: Stream {
                pipeline,
                sink,
                path: path.to_path_buf(),
                decoder,
                frame_count: 0,
                fps: FrameRate::THIRTY,
                loop_number: 0,
                next_index: 0,
                first: None,
            },
        })
    }
}

impl Stream {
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

    fn sample_pts(sample: &gst::Sample) -> Result<gst::ClockTime> {
        sample
            .buffer()
            .context("sample has no buffer")?
            .pts()
            .context("decoded frame has no PTS")
    }

    fn validate_pts(&self, sample: &gst::Sample, index: i64) -> Result<()> {
        let pts = Self::sample_pts(sample)?;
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

    fn seek_to(&mut self, loop_number: i64, target: i64) -> Result<()> {
        let position = self.fps.seek_timestamp(target as u64);
        self.first = None;
        self.pipeline
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE,
                gst::ClockTime::from_nseconds(position),
            )
            .with_context(|| format!("seek to loop {loop_number} frame {target}"))?;
        let first = self.pull(2.0)?;
        // A key-unit seek may land before the target. Use the sample's media
        // timestamp so the remaining frames are counted from that keyframe.
        let pts = Self::sample_pts(&first)?;
        let index = (pts.nseconds() as f64 * f64::from(self.fps) / 1e9).round() as i64;
        self.validate_pts(&first, index)?;
        ensure!(index <= target, "seek landed after target frame {target}");
        self.loop_number = loop_number;
        self.next_index = index;
        self.first = Some(first);
        Ok(())
    }

    /// Retain the selected sample's memory and video metadata for display.
    pub(super) fn sample(&mut self, absolute: i64) -> Result<gst::Sample> {
        self.check_error()?;
        let (loop_number, index) = (absolute / self.frame_count, absolute % self.frame_count);
        // Seek on late joins and after stalls. During playback, skip at least
        // a full keyframe interval before flushing to avoid seeking backwards.
        let fps = i64::from(self.fps.one_second());
        if loop_number != self.loop_number {
            self.seek_to(loop_number, if index >= fps { index } else { 0 })?;
        } else if (self.next_index == 0 && index >= fps)
            || index - self.next_index >= i64::from(self.fps.max_gop())
        {
            self.seek_to(loop_number, index)?;
        }
        while self.next_index < index {
            self.take_next()?;
        }
        self.take_next()
    }
}

impl GstDecode {
    fn join_prefetch(&mut self) -> Result<()> {
        if let Some(Prefetch { tail, worker }) = self.pending.take() {
            // Release skipped surfaces before waiting for decoder progress.
            drop(tail);
            self.stream = worker
                .join()
                .map_err(|_| anyhow::anyhow!("loop prefetch worker panicked"))??;
        }
        Ok(())
    }

    pub(super) fn sample(&mut self, absolute: i64) -> Result<gst::Sample> {
        if let Some(pending) = &self.pending {
            while let Ok((key, sample)) = pending.tail.recv() {
                if key == absolute {
                    return Ok(sample);
                }
                // The timeline can skip frames or entire loops.
            }
            self.join_prefetch()?;
        }
        self.stream.sample(absolute)
    }

    fn prefetch(
        &mut self,
        absolute: i64,
        before_seek: impl FnOnce() + Send + 'static,
    ) -> Result<()> {
        let count = self.stream.frame_count;
        let current = absolute / count;
        if self.pending.is_some()
            || current != self.stream.loop_number
            || count - absolute % count > TAIL_FRAMES + 1
        {
            return Ok(());
        }
        let mut stream = self.stream.clone();
        let (send, tail) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("loop-prefetch".into())
            .spawn(move || {
                while stream.next_index < count {
                    let key = current * count + stream.next_index;
                    let sample = stream.take_next()?;
                    if send.send((key, sample)).is_err() {
                        break;
                    }
                }
                drop(send);
                before_seek();
                stream.seek_to(current + 1, 0)?;
                Ok(stream)
            })
            .context("start loop prefetch")?;
        self.pending = Some(Prefetch { tail, worker });
        Ok(())
    }

    pub(super) fn set_output_caps(&mut self, caps: &gst::Caps, downstream: gst::Pad) -> Result<()> {
        // The appsink/appsrc bridge must preserve the display's format and
        // memory-feature constraints during decoder negotiation.
        self.stream.sink.set_caps(Some(caps));
        // Stateless DMA-BUF decoders require downstream VideoMeta support.
        // Forward allocation negotiation as well as caps across the bridge.
        self.stream
            .sink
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
        self.stream
            .first
            .as_ref()
            .context("decoder has not prerolled")
    }

    pub(super) fn validate_media(&self, session: &Session, deadline: f64) -> Result<media::Media> {
        let metadata = media::read_stream(&self.stream.path, deadline, session.frames)?;
        metadata.check_decoder(self.stream.decoder)?;
        metadata.matches(session)?;
        Ok(metadata)
    }

    pub(super) fn preroll(&mut self, metadata: &media::Media, deadline: f64) -> Result<()> {
        self.stream.frame_count = i64::from(metadata.frames);
        self.stream.fps = metadata.fps;
        ensure!(
            monotonic() < deadline,
            "startup timeout before decoder preroll"
        );
        self.stream
            .pipeline
            .set_state(gst::State::Playing)
            .context("start decoder")?;
        self.stream.first = Some(self.stream.pull(deadline - monotonic())?);
        self.stream
            .validate_pts(self.stream.first.as_ref().unwrap(), 0)?;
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
        self.prefetch(absolute, || {})
    }
    fn finish(&mut self) -> Result<Option<serde_json::Value>> {
        self.join_prefetch()?;
        Ok(None)
    }
}

impl Drop for GstDecode {
    fn drop(&mut self) {
        let _ = self.join_prefetch();
        let _ = self.stream.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires generated media, ffprobe and native GStreamer decoder plugins"]
    fn tail_is_delivered_while_loop_seek_is_blocked() {
        use std::time::Duration;

        let session = Session {
            transport: Default::default(),
            session_id: "slow-seek".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 0.0,
            start: None,
        };
        let mut decode =
            GstDecode::new(Path::new("media/player-a.mp4"), Decoder::Software).unwrap();
        decode.prepare(&session, monotonic() + 30.0).unwrap();
        decode.deliver(84).unwrap();
        decode.prepare_ahead(84).unwrap();
        assert!(decode.pending.is_none());
        decode.deliver(85).unwrap();
        let (release, blocked) = mpsc::channel();
        decode
            .prefetch(85, move || {
                blocked
                    .recv_timeout(Duration::from_secs(5))
                    .expect("playback waited for the seek");
            })
            .unwrap();
        for frame in 86..90 {
            let sample = decode.sample(frame).unwrap();
            decode.stream.validate_pts(&sample, frame).unwrap();
            decode.prepare_ahead(frame).unwrap();
        }
        release.send(()).unwrap();
        let first = decode.sample(90).unwrap();
        decode.stream.validate_pts(&first, 0).unwrap();
        assert!(decode.pending.is_none());
    }

    #[test]
    #[ignore = "requires generated media, ffprobe and native GStreamer decoder plugins"]
    fn late_join_and_mid_loop_stall_seek_to_preceding_keyframe() {
        let session = Session {
            transport: Default::default(),
            session_id: "late-join-decode".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 0.0,
            start: None,
        };
        for (path, decoder) in [
            ("media/player-a.mp4", Decoder::Software),
            ("media/player-a-hevc.mp4", Decoder::SoftwareHevc),
        ] {
            let mut decode = GstDecode::new(Path::new(path), decoder).unwrap();
            decode.prepare(&session, monotonic() + 30.0).unwrap();
            // First join mid-loop, then stall after starting the following loop.
            for loop_start in [0, 90] {
                if loop_start > 0 {
                    decode.sample(loop_start + 4).unwrap();
                }
                let sample = decode.sample(loop_start + 75).unwrap();
                let segment = sample
                    .segment()
                    .unwrap()
                    .downcast_ref::<gst::ClockTime>()
                    .unwrap();
                assert_eq!(segment.start(), Some(gst::ClockTime::from_seconds(2)));
                assert_eq!(
                    Stream::sample_pts(&sample).unwrap(),
                    gst::ClockTime::from_mseconds(2500)
                );
            }
        }
    }
}
