use super::{Decoder, PlaybackBackend, decode::GstDecode};
use crate::diagnostics::Fault;
use crate::rate::FrameRate;
use crate::{clock::monotonic, protocol::Session};
use anyhow::{Context, Result, bail, ensure};
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSrc;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn matching_hdmi_connector(drm: &Path, width: u32, height: u32) -> Option<i32> {
    let mut connected = fs::read_dir(drm).ok()?.flatten().filter(|entry| {
        entry.file_name().to_string_lossy().contains("-HDMI-A-")
            && fs::read_to_string(entry.path().join("status"))
                .is_ok_and(|status| status.trim() == "connected")
    });
    let connector = connected.next()?.path();
    // Keep kmssink's normal connector selection when the output is ambiguous.
    if connected.next().is_some() {
        return None;
    }
    let mode = format!("{width}x{height}");
    let modes = fs::read_to_string(connector.join("modes")).ok()?;
    if !modes.lines().any(|candidate| candidate == mode) {
        return None;
    }
    fs::read_to_string(connector.join("connector_id"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The application selects frames; the sink handles KMS/vblank output.
/// Submission timestamps are not DRM page-flip or photon timestamps.
pub struct GstDisplay {
    audio: Option<super::audio::Output>,
    silent: bool,
    audio_path: Option<PathBuf>,
    decode: GstDecode,
    pipeline: gst::Pipeline,
    source: AppSrc,
    output: gst::Element,
    fps: FrameRate,
    previous: Option<i64>,
    submitted: u64,
}

impl GstDisplay {
    pub fn new(path: &Path, decoder: Decoder) -> Result<Self> {
        let mut display = Self::with_sink(path, decoder, "kmssink show-preroll-frame=false")?;
        if matches!(decoder, Decoder::V4l2)
            && fs::read_to_string("/proc/device-tree/model")
                .is_ok_and(|model| model.starts_with("Raspberry Pi Zero 2 W"))
        {
            display.audio_path = Some(path.to_owned());
        }
        Ok(display)
    }

    fn with_sink(path: &Path, decoder: Decoder, sink: &str) -> Result<Self> {
        let decode = GstDecode::for_display(path, decoder).context(Fault::Video)?;
        let pipeline = gst::parse::launch(&format!(
            "appsrc name=display_input is-live=true format=time max-buffers=1 max-bytes=0 max-time=0 block=false leaky-type=downstream ! {sink} name=display_output sync=false async=false qos=false enable-last-sample=false"
        ))
        .context("create display pipeline (KMS requires the kmssink plugin)")?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("expected display pipeline"))?;
        let source = pipeline
            .by_name("display_input")
            .context("missing display appsrc")?
            .downcast::<AppSrc>()
            .map_err(|_| anyhow::anyhow!("expected display appsrc"))?;
        let output = pipeline
            .by_name("display_output")
            .context("missing display sink")?;
        Ok(Self {
            audio: None,
            silent: false,
            audio_path: None,
            decode,
            pipeline,
            source,
            output,
            fps: FrameRate::THIRTY,
            previous: None,
            submitted: 0,
        })
    }

    fn check_error(&self) -> Result<()> {
        if let Some(message) = self
            .pipeline
            .bus()
            .and_then(|bus| bus.pop_filtered(&[gst::MessageType::Error]))
            && let gst::MessageView::Error(error) = message.view()
        {
            bail!("display: {} ({:?})", error.error(), error.debug());
        }
        Ok(())
    }
}

impl PlaybackBackend for GstDisplay {
    fn silence(&mut self, silent: bool) -> Result<()> {
        self.silent = silent;
        if silent && let Some(audio) = &self.audio {
            audio.silence();
        }
        Ok(())
    }
    fn measurement(&self) -> &'static str {
        "kms_frame_submission"
    }

    fn prepare(&mut self, session: &Session, deadline: f64) -> Result<()> {
        let metadata = self
            .decode
            .validate_media(session, deadline)
            .context(Fault::Video)?;
        if self.output.has_property("force-modesetting") {
            if let Some(connector_id) = matching_hdmi_connector(
                Path::new("/sys/class/drm"),
                metadata.width,
                metadata.height,
            ) {
                // Scan out a display-sized frame on the primary plane. The
                // sink restores the previous mode when the pipeline closes.
                self.output.set_property("connector-id", connector_id);
                self.output.set_property("force-modesetting", true);
                eprintln!(
                    "{}",
                    json!({"event": "kms_matching_mode", "connector_id": connector_id,
                           "width": metadata.width, "height": metadata.height})
                );
            } else {
                eprintln!("kms_refresh_fallback: no unambiguous HDMI mode for clip dimensions");
            }
        }
        // Open the DRM device before READY, with no frames queued or displayed.
        // Live appsrc does not preroll. Only deliver() starts output.
        self.pipeline
            .set_state(gst::State::Paused)
            .context("initialize KMS output; check HDMI and DRM permissions")?;
        let remaining = (deadline - monotonic()).clamp(0.0, 2.0);
        let (result, state, _) = self
            .pipeline
            .state(gst::ClockTime::from_nseconds((remaining * 1e9) as u64));
        self.check_error()?;
        result.context("display failed to prepare")?;
        ensure!(
            state == gst::State::Paused,
            "display did not reach PAUSED before readiness"
        );
        let source_pad = self
            .source
            .static_pad("src")
            .context("display source has no src pad")?;
        let allowed = source_pad.peer_query_caps(None);
        ensure!(!allowed.is_empty(), "display supports no video formats");
        self.decode.set_output_caps(&allowed, source_pad)?;
        self.decode
            .preroll(&metadata, deadline)
            .context(Fault::Video)?;
        self.fps = session.fps;
        if let (Some(path), Some(codec)) = (&self.audio_path, metadata.audio) {
            self.audio = super::audio::Output::start(path, codec, session.frames, session.fps)
                .map_err(|err| eprintln!("Cannot start HDMI audio: {err}"))
                .ok();
        }
        let mut caps = self.decode.caps().context(Fault::Video)?;
        caps.make_mut().set("framerate", session.fps.caps_rate());
        ensure!(
            caps.can_intersect(&allowed),
            "decoded format is incompatible with display"
        );
        self.source.set_caps(Some(&caps));
        // Reject unsupported SAND metadata before announcing READY.
        super::sand::kms_buffer(self.decode.prepared_sample()?)?;
        ensure!(monotonic() < deadline, "startup timeout preparing display");
        Ok(())
    }

    fn deliver(&mut self, absolute: i64) -> Result<()> {
        self.check_error()?;
        let sample = self.decode.sample(absolute).context(Fault::Video)?;
        // Copy only buffer metadata: retain hardware surfaces without copying pixels.
        let mut buffer = super::sand::kms_buffer(&sample)?;
        let buffer_ref = buffer.get_mut().context("display buffer is not writable")?;
        let pts = gst::ClockTime::from_nseconds(self.fps.timestamp(absolute as u64));
        buffer_ref.set_pts(pts);
        buffer_ref.set_dts(None);
        buffer_ref.set_duration(gst::ClockTime::from_nseconds(
            self.fps.timestamp(absolute as u64 + 1) - pts.nseconds(),
        ));
        if self
            .previous
            .is_none_or(|previous| previous + 1 != absolute)
        {
            buffer_ref.set_flags(gst::BufferFlags::DISCONT);
        }
        if self.previous.is_none() {
            self.pipeline
                .set_state(gst::State::Playing)
                .context("start KMS output")?;
        }
        // sync=false: the shared timeline has already chosen when to submit.
        // At most one queued buffer; a slow display replaces stale queued frames.
        self.source
            .push_buffer(buffer)
            .context("submit KMS frame")?;
        if !self.silent
            && let Some(audio) = &self.audio
        {
            audio.submit(absolute);
        }
        self.submitted += 1;
        self.previous = Some(absolute);
        self.check_error()
    }

    fn prepare_ahead(&mut self, absolute: i64) -> Result<()> {
        self.decode.prepare_ahead(absolute).context(Fault::Video)
    }

    fn finish(&mut self) -> Result<Option<serde_json::Value>> {
        self.check_error()?;
        self.audio.take();
        self.decode.finish()?;
        self.source.end_of_stream().context("finish KMS output")?;
        let message = self
            .pipeline
            .bus()
            .context("display has no bus")?
            .timed_pop_filtered(
                gst::ClockTime::from_seconds(2),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            )
            .context("timeout draining display output")?;
        if let gst::MessageView::Error(error) = message.view() {
            bail!("display: {} ({:?})", error.error(), error.debug());
        }
        let stats = self.output.property::<gst::Structure>("stats");
        let rendered = stats.get::<u64>("rendered")?;
        let dropped = stats.get::<u64>("dropped")?;
        ensure!(rendered > 0, "display sink rendered no frames");
        Ok(Some(json!({
            "submitted": self.submitted, "sink_rendered": rendered,
            "sink_dropped": dropped,
            "measurement": self.measurement(),
            "presentation_feedback": false,
        })))
    }
}

impl Drop for GstDisplay {
    fn drop(&mut self) {
        // Release displayed hardware surfaces before tearing down the decoder.
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn matching_mode_requires_one_connected_hdmi_with_the_clip_size() {
        let drm = std::env::temp_dir().join(format!("video-sync-drm-{}", uuid::Uuid::new_v4()));
        let hdmi = drm.join("card0-HDMI-A-2");
        fs::create_dir_all(&hdmi).unwrap();
        fs::write(hdmi.join("status"), "connected\n").unwrap();
        fs::write(hdmi.join("modes"), "2048x1152\n1280x720\n").unwrap();
        fs::write(hdmi.join("connector_id"), "35\n").unwrap();
        assert_eq!(matching_hdmi_connector(&drm, 1280, 720), Some(35));
        assert_eq!(matching_hdmi_connector(&drm, 1920, 1080), None);
        let second = drm.join("card0-HDMI-A-1");
        fs::create_dir(&second).unwrap();
        fs::write(second.join("status"), "connected\n").unwrap();
        assert_eq!(matching_hdmi_connector(&drm, 1280, 720), None);
        fs::write(hdmi.join("status"), "disconnected\n").unwrap();
        assert_eq!(matching_hdmi_connector(&drm, 1280, 720), None);
        fs::remove_dir_all(drm).unwrap();
    }

    fn pixels(buffer: &gst::BufferRef) -> u64 {
        let mut hash = DefaultHasher::new();
        buffer.map_readable().unwrap().as_slice().hash(&mut hash);
        hash.finish()
    }

    #[test]
    #[ignore = "requires generated media, ffprobe and GStreamer software decoder"]
    fn display_preserves_selected_frames_across_loops_and_skips() {
        check_display("media/player-a.mp4", Decoder::Software);
    }

    #[test]
    #[ignore = "requires generated HEVC media, ffprobe and GStreamer software decoder"]
    fn hevc_display_preserves_selected_frames_across_loops_and_skips() {
        check_display("media/player-a-hevc.mp4", Decoder::SoftwareHevc);
    }

    #[test]
    #[ignore = "requires generated media, ffprobe and GStreamer software decoder"]
    fn incompatible_display_format_fails_during_preparation() {
        let mut display = GstDisplay::with_sink(
            Path::new("media/player-a.mp4"),
            Decoder::Software,
            "capsfilter caps=video/x-raw,width=1 ! fakesink",
        )
        .unwrap();
        let session = Session {
            transport: Default::default(),
            session_id: "incompatible-display".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 3.0,
            start: None,
        };
        assert!(display.prepare(&session, monotonic() + 30.0).is_err());
        assert_eq!(display.submitted, 0);
    }

    fn check_display(path: &str, decoder: Decoder) {
        let mut display =
            GstDisplay::with_sink(Path::new(path), decoder, "fakesink signal-handoffs=true")
                .unwrap();
        let allocation_queries = Arc::new(AtomicUsize::new(0));
        let requests = Arc::clone(&allocation_queries);
        display
            .output
            .static_pad("sink")
            .unwrap()
            .add_probe(gst::PadProbeType::QUERY_DOWNSTREAM, move |_, info| {
                if let Some(query) = info.query()
                    && let gst::QueryView::Allocation(allocation) = query.view()
                    && allocation.get().0.is_some()
                {
                    requests.fetch_add(1, Ordering::SeqCst);
                }
                gst::PadProbeReturn::Ok
            })
            .unwrap();
        let observed = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&observed);
        display.output.connect("handoff", false, move |values| {
            let buffer = values[1].get::<gst::Buffer>().unwrap();
            received
                .lock()
                .unwrap()
                .push((buffer.pts().unwrap(), pixels(&buffer)));
            None
        });
        let session = Session {
            transport: Default::default(),
            session_id: "display-test".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 9.0,
            start: None,
        };
        // Reference pixels from one sequential decode with no seeks/prefetch.
        let mut reference = GstDecode::for_display(Path::new(path), decoder).unwrap();
        reference.prepare(&session, monotonic() + 30.0).unwrap();
        let hashes: Vec<_> = (0..90)
            .map(|index| pixels(reference.sample(index).unwrap().buffer().unwrap()))
            .collect();
        drop(reference);
        display.prepare(&session, monotonic() + 30.0).unwrap();
        if matches!(decoder, Decoder::SoftwareHevc | Decoder::V4l2Hevc) {
            let caps = display.decode.caps().unwrap();
            assert_eq!(
                caps.structure(0).unwrap().get::<String>("format").unwrap(),
                "NV12"
            );
            assert!(!caps.features(0).unwrap().contains("memory:DMABuf"));
        }
        assert!(
            allocation_queries.load(Ordering::SeqCst) > 0,
            "decoder allocation never reached display"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(
            observed.lock().unwrap().is_empty(),
            "output before delivery"
        );
        // Exercise a late join, retained tail frames, prefetched frame zero, and skipped loops.
        for absolute in [75, 85, 86, 87, 88, 89, 90, 91, 177, 181, 360] {
            display.deliver(absolute).unwrap();
            display.prepare_ahead(absolute).unwrap();
            let expected = (
                gst::ClockTime::from_nseconds(absolute as u64 * 1_000_000_000 / 30),
                hashes[absolute as usize % 90],
            );
            let deadline = monotonic() + 2.0;
            while observed.lock().unwrap().last() != Some(&expected) {
                assert!(monotonic() < deadline, "selected frame did not reach sink");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        let summary = display.finish().unwrap().unwrap();
        assert_eq!(summary["sink_rendered"], 11);
        assert_eq!(summary["submitted"], 11);
        assert_eq!(observed.lock().unwrap().len(), 11);
    }
}
