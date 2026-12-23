//! Audio follows submitted video frames, never the decoder's prefetched cursor.
//! Use a separate demuxer so video key-unit seeks cannot flush audible samples.
use crate::media::Audio;
use crate::rate::FrameRate;
use anyhow::{Context, Result, bail};
use gstreamer::{self as gst, prelude::*};
use std::{
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const HDMI: &str = "alsasink device=hdmi:CARD=vc4hdmi,DEV=0 buffer-time=80000 latency-time=10000";
const MAX_DRIFT_MS: u64 = 80;

pub(super) struct Output {
    frames: Option<mpsc::SyncSender<(i64, Instant)>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Output {
    pub fn start(path: &Path, codec: Audio, count: u32, fps: FrameRate) -> Result<Self> {
        let path = path.to_owned();
        let (frames, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("hdmi-audio".into())
            .spawn(move || {
                let result = Track::open(&path, codec, HDMI).and_then(|mut track| {
                    while let Ok((frame, sent)) = rx.recv() {
                        track.follow(frame, count, fps, sent)?;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    eprintln!("HDMI audio disabled (video continues): {error:#}");
                }
            })?;
        Ok(Self {
            frames: Some(frames),
            worker: Some(worker),
        })
    }

    pub fn submit(&self, frame: i64) {
        // A slow or unavailable audio device must never stall KMS.
        if let Some(tx) = &self.frames {
            let _ = tx.try_send((frame, Instant::now()));
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.frames.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Track {
    pipeline: gst::Pipeline,
    previous: Option<i64>,
    check_at: Instant,
    ended: bool,
}

impl Track {
    fn open(path: &Path, codec: Audio, sink: &str) -> Result<Self> {
        let decoder = match codec {
            Audio::Aac => "aacparse ! avdec_aac",
            Audio::Mp3 => "mpegaudioparse ! avdec_mp3",
        };
        let pipeline = gst::parse::launch(&format!(
            "filesrc name=input ! qtdemux name=demux demux.audio_0 ! {decoder} ! audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate=48000,channels=2 ! {sink} name=output sync=true"
        ))?.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("expected audio pipeline"))?;
        let track = Self {
            pipeline,
            previous: None,
            check_at: Instant::now(),
            ended: false,
        };
        track
            .pipeline
            .by_name("input")
            .context("missing audio input")?
            .set_property("location", path.to_str().context("invalid audio path")?);
        // Preroll silently. The first submitted video frame starts the clock.
        track
            .pipeline
            .set_state(gst::State::Paused)
            .context("open audio output")?;
        let (result, state, _) = track.pipeline.state(gst::ClockTime::from_seconds(3));
        track.check_bus()?;
        result.context("audio preroll")?;
        anyhow::ensure!(state == gst::State::Paused, "audio preroll timed out");
        Ok(track)
    }

    fn check_bus(&self) -> Result<bool> {
        let bus = self.pipeline.bus().context("missing audio bus")?;
        let mut ended = false;
        while let Some(msg) = bus.pop() {
            match msg.view() {
                gst::MessageView::Error(err) => bail!("{} ({:?})", err.error(), err.debug()),
                gst::MessageView::Eos(_) => ended = true,
                _ => {}
            }
        }
        Ok(ended)
    }

    fn follow(&mut self, frame: i64, count: u32, fps: FrameRate, sent: Instant) -> Result<()> {
        let count = i64::from(count);
        let cycle = frame / count;
        let previous = self.previous.replace(frame);
        let first = previous.is_none();
        let restart = previous.is_none_or(|last| last / count != cycle);
        let jumped = previous.is_some_and(|last| frame != last + 1);
        let now = Instant::now();
        if !restart && !jumped && now < self.check_at {
            return Ok(());
        }
        self.ended |= self.check_bus()?;
        self.check_at = now + Duration::from_millis(250);
        // A short soundtrack stays silent until video wraps.
        if self.ended && !restart {
            return Ok(());
        }
        let target = gst::ClockTime::from_nseconds(
            fps.timestamp((frame % count) as u64) + now.duration_since(sent).as_nanos() as u64,
        );
        let drifted = !restart
            && self
                .pipeline
                .query_position::<gst::ClockTime>()
                .is_some_and(|pos| pos.mseconds().abs_diff(target.mseconds()) > MAX_DRIFT_MS);
        if (restart && (!first || frame % count != 0 || target.mseconds() > MAX_DRIFT_MS))
            || drifted
        {
            self.pipeline
                .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, target)
                .context("align HDMI audio with video")?;
            self.ended = false;
        }
        if first {
            self.pipeline
                .set_state(gst::State::Playing)
                .context("start HDMI audio")?;
        }
        Ok(())
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::monotonic, media};
    use std::process::Command;

    #[test]
    #[ignore = "requires FFmpeg, GStreamer audio parsers and libav"]
    fn soundtrack_follows_video() {
        gst::init().unwrap();
        for (encoder, codec) in [("aac", Audio::Aac), ("libmp3lame", Audio::Mp3)] {
            let path = std::env::temp_dir().join(format!("audio {}.mp4", uuid::Uuid::new_v4()));
            assert!(
                Command::new("ffmpeg")
                    .args([
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=size=160x90:rate=30:duration=2",
                        "-f",
                        "lavfi",
                        "-i",
                        "sine=frequency=440:duration=2",
                        "-c:v",
                        "libx264",
                        "-bf",
                        "0",
                        "-c:a",
                        encoder
                    ])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            let clip =
                media::inspect_zero2w(Path::new("ffprobe"), &path, monotonic() + 10.).unwrap();
            assert_eq!((clip.audio, clip.frames), (Some(codec), 60));
            let mut track = Track::open(&path, codec, "fakesink").unwrap();
            let output = track.pipeline.by_name("output").unwrap();
            assert!(
                output
                    .property::<Option<gst::Sample>>("last-sample")
                    .is_some()
            );
            for (frame, low, high) in [
                (30, 950, 1400),
                (60, 0, 400),
                (63, 40, 500),
                (96, 1150, 1600),
            ] {
                track
                    .follow(frame, 60, FrameRate::THIRTY, Instant::now())
                    .unwrap();
                thread::sleep(Duration::from_millis(100));
                assert!(!track.check_bus().unwrap());
                let position = track
                    .pipeline
                    .query_position::<gst::ClockTime>()
                    .unwrap()
                    .mseconds();
                assert!(
                    (low..high).contains(&position),
                    "frame {frame} position {position}"
                );
                let sample = output.property::<gst::Sample>("last-sample");
                let caps = sample.caps().unwrap().structure(0).unwrap();
                assert_eq!(caps.get::<i32>("channels").unwrap(), 2);
                assert_eq!(caps.get::<i32>("rate").unwrap(), 48000);
                assert!(
                    sample
                        .buffer()
                        .unwrap()
                        .map_readable()
                        .unwrap()
                        .iter()
                        .any(|b| *b != 0)
                );
            }
            // Simulate audio ending before the final video frames.
            track
                .follow(118, 60, FrameRate::THIRTY, Instant::now())
                .unwrap();
            thread::sleep(Duration::from_millis(350));
            track
                .follow(119, 60, FrameRate::THIRTY, Instant::now())
                .unwrap();
            assert!(track.ended);
            track
                .follow(120, 60, FrameRate::THIRTY, Instant::now())
                .unwrap();
            thread::sleep(Duration::from_millis(100));
            assert!(!track.ended && !track.check_bus().unwrap());
            assert!(
                track
                    .pipeline
                    .query_position::<gst::ClockTime>()
                    .unwrap()
                    .mseconds()
                    < 500
            );
            drop(track);
            std::fs::remove_file(path).unwrap();
        }
    }
}
