//! Audio follows submitted video frames, never the decoder's prefetched cursor.
//! Use a separate demuxer so video key-unit seeks cannot flush audible samples.
use crate::media::Audio;
use crate::rate::FrameRate;
use anyhow::{Context, Result, bail};
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::{AppSink, AppSrc};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{path::Path, sync::mpsc, thread, time::Instant};

const HDMI: &str = "alsasink device=hdmi:CARD=vc4hdmi,DEV=0 buffer-time=80000 latency-time=10000";
const MAX_DRIFT_MS: u64 = 80;

pub(super) struct Output {
    flush: Arc<AtomicBool>,
    frames: Option<mpsc::SyncSender<Option<(i64, Instant)>>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Output {
    pub fn start(path: &Path, codec: Audio, count: u32, fps: FrameRate) -> Result<Self> {
        let path = path.to_owned();
        let (frames, rx) = mpsc::sync_channel(1);
        let flush = Arc::new(AtomicBool::new(false));
        let request = flush.clone();
        let worker = thread::Builder::new()
            .name("hdmi-audio".into())
            .spawn(move || {
                let result = Track::open(&path, codec, HDMI).and_then(|mut track| {
                    while let Ok(message) = rx.recv() {
                        if request.swap(false, Ordering::AcqRel) {
                            track.pipeline.set_state(gst::State::Ready)?;
                            // Force a seek on the first audible frame, including frame zero.
                            track.origin = Some(u64::MAX);
                            continue;
                        }
                        if let Some((frame, sent)) = message {
                            track.follow(frame, count, fps, sent)?;
                        }
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    eprintln!("HDMI audio disabled (video continues): {error:#}");
                }
            })?;
        Ok(Self {
            flush,
            frames: Some(frames),
            worker: Some(worker),
        })
    }

    pub fn silence(&self) {
        if let Some(tx) = &self.frames {
            // A full queue already guarantees the worker will wake.
            self.flush.store(true, Ordering::Release);
            let _ = tx.try_send(None);
        }
    }
    pub fn submit(&self, frame: i64) {
        // A slow or unavailable audio device must never stall KMS.
        if let Some(tx) = &self.frames {
            let _ = tx.try_send(Some((frame, Instant::now())));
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

// Use a single, continuous 48 kHz output timeline. Only the decoder seeks.
// Round absolute video timestamps so fractional samples never accumulate.
const RATE: u64 = 48_000;
const BYTES: usize = 4; // stereo S16LE
const PCM: &str = "audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2";

fn samples(ns: u64) -> u64 {
    ((u128::from(ns) * RATE as u128 + 500_000_000) / 1_000_000_000) as u64
}

fn time(n: u64) -> gst::ClockTime {
    gst::ClockTime::from_nseconds((u128::from(n) * 1_000_000_000 / RATE as u128) as u64)
}

struct Track {
    decoder: gst::Pipeline,
    input: AppSink,
    pipeline: gst::Pipeline,
    source: AppSrc,
    origin: Option<u64>,
    cursor: u64,
    cycle: u64,
    pending: Option<gst::Sample>,
    ended: bool,
}

fn pipeline(description: &str) -> Result<gst::Pipeline> {
    gst::parse::launch(description)?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("expected audio pipeline"))
}

fn check_bus(pipe: &gst::Pipeline) -> Result<()> {
    let bus = pipe.bus().context("missing audio bus")?;
    while let Some(msg) = bus.pop() {
        if let gst::MessageView::Error(err) = msg.view() {
            bail!("{} ({:?})", err.error(), err.debug());
        }
    }
    Ok(())
}

impl Track {
    fn open(path: &Path, codec: Audio, sink: &str) -> Result<Self> {
        let codec = match codec {
            Audio::Aac => "aacparse ! avdec_aac",
            Audio::Mp3 => "mpegaudioparse ! avdec_mp3",
        };
        let decoder = pipeline(&format!(
            "filesrc name=file ! qtdemux name=demux demux.audio_0 ! {codec} ! audioconvert ! audioresample ! {PCM} ! appsink name=pcm max-buffers=8 sync=false wait-on-eos=false"
        ))?;
        decoder
            .by_name("file")
            .context("missing audio input")?
            .set_property("location", path.to_str().context("invalid audio path")?);
        let pipeline = pipeline(&format!(
            "appsrc name=source format=time max-bytes=0 ! {PCM} ! {sink} name=output sync=true"
        ))?;
        let track = Self {
            input: decoder
                .by_name("pcm")
                .context("missing PCM input")?
                .downcast()
                .ok()
                .context("expected appsink")?,
            source: pipeline
                .by_name("source")
                .context("missing PCM output")?
                .downcast()
                .ok()
                .context("expected appsrc")?,
            decoder,
            pipeline,
            origin: None,
            cursor: 0,
            cycle: 0,
            pending: None,
            ended: false,
        };
        track.decoder.set_state(gst::State::Playing)?;
        track.pipeline.set_state(gst::State::Ready)?;
        let (result, state, _) = track.decoder.state(gst::ClockTime::from_seconds(3));
        check_bus(&track.decoder)?;
        result.context("audio preroll")?;
        anyhow::ensure!(state == gst::State::Playing, "audio preroll timed out");
        Ok(track)
    }

    fn seek(&mut self, offset: u64) -> Result<()> {
        self.decoder
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                time(offset),
            )
            .context("align audio decoder")?;
        self.pending = None;
        self.ended = false;
        Ok(())
    }

    fn push(&mut self, data: Vec<u8>) -> Result<()> {
        // A stalled device must not grow the queue indefinitely or block shutdown.
        anyhow::ensure!(
            self.source.current_level_bytes() < RATE * BYTES as u64,
            "HDMI audio stalled"
        );
        let start = self.cursor - self.origin.unwrap();
        let len = (data.len() / BYTES) as u64;
        let mut buf = gst::Buffer::from_mut_slice(data);
        let b = buf.get_mut().unwrap();
        b.set_pts(time(start));
        b.set_duration(time(start + len) - time(start));
        self.source.push_buffer(buf)?;
        self.cursor += len;
        Ok(())
    }

    fn silence(&mut self, until: u64) -> Result<()> {
        while self.cursor < until {
            let n = (until - self.cursor).min(RATE / 20);
            self.push(vec![0; n as usize * BYTES])?;
        }
        Ok(())
    }

    fn follow(&mut self, frame: i64, count: u32, fps: FrameRate, sent: Instant) -> Result<()> {
        check_bus(&self.pipeline)?;
        check_bus(&self.decoder)?;
        let frame = frame as u64;
        let count = u64::from(count);
        let target = samples(fps.timestamp(frame) + sent.elapsed().as_nanos() as u64);
        let boundary = |cycle| samples(fps.timestamp(cycle * count));
        let reset = self.origin.is_none_or(|base| {
            target < base
                || target > self.cursor + RATE / 2
                || self
                    .pipeline
                    .query_position::<gst::ClockTime>()
                    .is_some_and(|pos| {
                        (base + samples(pos.nseconds())).abs_diff(target)
                            > RATE * MAX_DRIFT_MS / 1000
                    })
        });
        if reset {
            self.pipeline.set_state(gst::State::Ready)?;
            self.cycle = frame / count;
            let offset = target - boundary(self.cycle);
            if self.origin.is_some() || offset > RATE / 1000 {
                self.seek(offset)?;
            }
            self.origin = Some(target);
            self.cursor = target;
            self.pipeline.set_state(gst::State::Playing)?;
        }

        // Keep a quarter second in hand, including across the decoder rewind.
        self.fill(target + RATE / 4, boundary)
    }

    fn fill(&mut self, limit: u64, boundary: impl Fn(u64) -> u64) -> Result<()> {
        while self.cursor < limit {
            let end = boundary(self.cycle + 1);
            if self.cursor >= end {
                self.cycle += 1;
                self.seek(0)?;
                continue;
            }
            if self.ended {
                self.silence(end.min(limit))?;
                continue;
            }
            let Some(sample) = self.pending.take().or_else(|| {
                self.input
                    .try_pull_sample(gst::ClockTime::from_mseconds(100))
            }) else {
                check_bus(&self.decoder)?;
                self.ended = self.input.is_eos();
                if !self.ended {
                    break;
                }
                continue;
            };
            let buf = sample.buffer().context("missing PCM buffer")?;
            let segment = sample
                .segment()
                .and_then(|s| s.downcast_ref::<gst::ClockTime>())
                .context("missing audio segment")?;
            let pts = buf.pts().context("missing PCM timestamp")?;
            let start = segment.start().context("missing segment start")?;
            let stream = segment
                .to_stream_time(pts.max(start))
                .context("invalid audio timestamp")?;
            let at = boundary(self.cycle) + samples(stream.nseconds());
            // Preserve MP4 edit lists and late audio starts without allocating
            // the entire silent interval. Clip decoder preroll and padding.
            self.silence(at.min(end).min(limit))?;
            if self.cursor >= limit && self.cursor < end {
                self.pending = Some(sample);
                break;
            }
            let trim =
                samples(start.saturating_sub(pts).nseconds()) + self.cursor.saturating_sub(at);
            let data = buf.map_readable().context("read PCM")?;
            let frames = (data.len() / BYTES) as u64;
            let len = frames.saturating_sub(trim).min(end - self.cursor);
            if len > 0 {
                self.push(data[trim as usize * BYTES..(trim + len) as usize * BYTES].to_vec())?;
            }
        }
        Ok(())
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        let _ = self.decoder.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::monotonic, media};
    use std::{process::Command, time::Duration};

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
                        // Cover the join even when the demuxer omits the last
                        // partial codec packet. The player must trim the excess.
                        "sine=frequency=440:duration=2.1",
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
            let mut track = Track::open(&path, codec, "appsink").unwrap();
            let output = track
                .pipeline
                .by_name("output")
                .unwrap()
                .downcast::<AppSink>()
                .unwrap();
            // Join late. A normal wrap must advance the same sink clock,
            // even though the decoder has already sought back to zero.
            let start = Instant::now();
            for frame in 48..=66 {
                let due = start + Duration::from_nanos(FrameRate::THIRTY.timestamp(frame - 48));
                thread::sleep(due.saturating_duration_since(Instant::now()));
                track
                    .follow(frame as i64, 60, FrameRate::THIRTY, due)
                    .unwrap();
                if frame == 59 {
                    assert_eq!(track.cycle, 1);
                }
            }
            // Check the entire rendered transition, including sub-frame buffers.
            let mut pcm = Vec::new();
            while let Some(sample) = output.try_pull_sample(gst::ClockTime::ZERO) {
                let caps = sample.caps().unwrap().structure(0).unwrap();
                assert_eq!(caps.get::<i32>("channels").unwrap(), 2);
                assert_eq!(caps.get::<i32>("rate").unwrap(), 48000);
                let buf = sample.buffer().unwrap();
                assert_eq!(buf.pts(), Some(time((pcm.len() / BYTES) as u64)));
                pcm.extend_from_slice(&buf.map_readable().unwrap());
            }
            assert!(pcm.len() >= RATE as usize * BYTES / 2);
            let mut quiet = 0;
            let mut longest = 0;
            for pair in pcm.as_chunks::<BYTES>().0.iter().skip(4800) {
                quiet = if *pair == [0; BYTES] { quiet + 1 } else { 0 };
                longest = longest.max(quiet);
            }

            assert!(longest < 96, "{encoder}: {longest} silent samples at join");
            assert!(track.origin.unwrap().abs_diff(samples(1_600_000_000)) < RATE / 20);
            assert!(
                track
                    .pipeline
                    .query_position::<gst::ClockTime>()
                    .unwrap()
                    .mseconds()
                    >= 500
            );
            // A jump beyond the queued samples must realign the output.
            track
                .follow(96, 60, FrameRate::THIRTY, Instant::now())
                .unwrap();
            assert!(track.origin.unwrap().abs_diff(samples(3_200_000_000)) < RATE / 20);
            drop(track);

            // A 2.1-second soundtrack in a longer video should stay silent
            // until the next video loop, then resume without resetting HDMI.
            let mut track = Track::open(&path, codec, "fakesink").unwrap();
            let output = track.pipeline.by_name("output").unwrap();
            let start = Instant::now();
            for frame in 57..=78 {
                let due = start + Duration::from_nanos(FrameRate::THIRTY.timestamp(frame - 57));
                thread::sleep(due.saturating_duration_since(Instant::now()));
                track
                    .follow(frame as i64, 75, FrameRate::THIRTY, due)
                    .unwrap();
                if frame == 65 || frame == 78 {
                    let sample = output.property::<gst::Sample>("last-sample");
                    let audible = sample
                        .buffer()
                        .unwrap()
                        .map_readable()
                        .unwrap()
                        .iter()
                        .any(|b| *b != 0);
                    assert_eq!(audible, frame == 78);
                }
            }
            check_bus(&track.pipeline).unwrap();
            drop(track);
            std::fs::remove_file(path).unwrap();
        }
    }
}
