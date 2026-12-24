//! Full media validation for installation and stream metadata for player startup.
use crate::rate::FrameRate;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::{backend::Decoder, clock::monotonic, protocol::Session};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Audio {
    Aac,
    Mp3,
}

#[derive(Debug, PartialEq)]
pub struct Media {
    pub audio: Option<Audio>,
    pub codec: String,
    pub fps: FrameRate,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub keyframes: Vec<u32>,
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
    #[serde(default)]
    frames: Vec<Frame>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Format {
    format_name: String,
    tags: Option<FormatTags>,
}

#[derive(Deserialize)]
struct FormatTags {
    major_brand: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
    codec_name: String,
    width: u32,
    height: u32,
    avg_frame_rate: String,
    r_frame_rate: String,
    nb_frames: Option<String>,
    pix_fmt: Option<String>,
}

#[derive(Deserialize)]
struct Frame {
    best_effort_timestamp_time: String,
    key_frame: u8,
    pict_type: String,
}

impl Probe {
    fn stream(&self) -> Result<(&Stream, FrameRate)> {
        let [stream] = self.streams.as_slice() else {
            anyhow::bail!("expected one video stream");
        };
        ensure!(
            matches!(stream.codec_name.as_str(), "h264" | "hevc"),
            "media requires H.264 or HEVC"
        );
        let fps = stream.avg_frame_rate.parse::<FrameRate>()?;
        ensure!(
            fps == stream.r_frame_rate.parse::<FrameRate>()?,
            "video must have a constant frame rate"
        );
        ensure!(
            stream.width > 0 && stream.height > 0,
            "invalid video dimensions"
        );
        Ok((stream, fps))
    }
}

impl Stream {
    fn media(&self, fps: FrameRate, frames: u32, keyframes: Vec<u32>) -> Media {
        Media {
            audio: None,
            codec: self.codec_name.clone(),
            fps,
            frames,
            width: self.width,
            height: self.height,
            keyframes,
        }
    }
}

pub fn parse_probe(bytes: &[u8]) -> Result<Media> {
    let probe: Probe = serde_json::from_slice(bytes).context("invalid ffprobe output")?;
    validate_frames(&probe)
}

fn validate_frames(probe: &Probe) -> Result<Media> {
    let (stream, fps) = probe.stream()?;
    let limit = fps.max_gop();
    let first = probe.frames.first().context("expected video frames")?;
    ensure!(first.key_frame == 1, "first frame must be a keyframe");
    let mut keyframes = Vec::new();
    for (index, frame) in probe.frames.iter().enumerate() {
        ensure!(
            frame.pict_type != "B",
            "initial media must disable B frames"
        );
        let pts: f64 = frame
            .best_effort_timestamp_time
            .parse()
            .context("invalid frame timestamp")?;
        ensure!(
            pts.is_finite() && (pts - index as f64 / f64::from(fps)).abs() <= 0.00001,
            "non-constant timestamps or nonzero first timestamp"
        );
        if frame.key_frame == 1 {
            keyframes.push(u32::try_from(index)?);
        }
    }
    let frames = u32::try_from(probe.frames.len())?;
    // Include the final group even when there is only one keyframe.
    for (&start, end) in keyframes
        .iter()
        .zip(keyframes.iter().copied().skip(1).chain([frames]))
    {
        ensure!(
            end - start <= limit,
            "keyframe at frame {start} covers {} frames. Export with a keyframe every {limit} frames (2 seconds) or less for fast synchronization.",
            end - start
        );
    }
    Ok(stream.media(fps, frames, keyframes))
}

// The inexpensive index probe includes audio. Keep the full frame scan
// video-only so audio timestamps never enter the video frame count.
fn stream_metadata(bytes: &[u8]) -> Result<(Stream, Result<Option<Audio>>)> {
    let data: serde_json::Value =
        serde_json::from_slice(bytes).context("invalid ffprobe output")?;
    let streams = data["streams"].as_array().context("missing streams")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .context("expected a video stream")?;
    let stream = serde_json::from_value(video.clone())?;
    let mut tracks = streams.iter().filter(|s| s["codec_type"] == "audio");
    let audio = tracks
        .next()
        .map(|track| {
            ensure!(tracks.next().is_none(), "export only one audio track");
            ensure!(
                matches!(track["channels"].as_u64(), Some(1 | 2)),
                "export mono or stereo audio"
            );
            match track["codec_name"].as_str() {
                Some("aac") => Ok(Audio::Aac),
                Some("mp3") => Ok(Audio::Mp3),
                _ => anyhow::bail!("export AAC or MP3 audio, or remove the audio track"),
            }
        })
        .transpose();
    Ok((stream, audio))
}

fn parse_stream_probe(bytes: &[u8], session_frames: u32) -> Result<Media> {
    let (video, audio) = stream_metadata(bytes)?;
    let probe = Probe {
        streams: vec![video],
        frames: vec![],
        format: None,
    };
    let (stream, fps) = probe.stream()?;
    // Fragmented MP4 can omit the index count. Installation checks the actual
    // frame count, and playback uses the session count for that file.
    let frames = match stream.nb_frames.as_deref() {
        None | Some("N/A") => session_frames,
        Some(frames) => frames.parse().context("invalid video frame count")?,
    };
    let mut media = stream.media(fps, frames, Vec::new());
    media.audio = audio.unwrap_or_else(|error| {
        eprintln!("Audio disabled: {error}");
        None
    });
    Ok(media)
}

impl Media {
    pub fn matches(&self, session: &Session) -> Result<()> {
        self.check_timing(session.fps, session.frames)
    }

    pub fn check_timing(&self, fps: FrameRate, frames: u32) -> Result<()> {
        ensure!(
            self.fps == fps && self.frames == frames,
            "video does not match session frame rate/count"
        );
        Ok(())
    }

    pub fn check_decoder(&self, decoder: Decoder) -> Result<()> {
        ensure!(
            self.codec == decoder.codec(),
            "media codec {} does not match requested decoder {} ({}); no fallback selected",
            self.codec,
            decoder.factory(),
            decoder.codec()
        );
        Ok(())
    }
}

/// Fully validate media before deploying or replacing it.
pub fn inspect(path: &Path, deadline: f64) -> Result<Media> {
    parse_probe(&probe(
        Path::new("ffprobe"),
        path,
        deadline,
        false,
        &[
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "stream=codec_name,width,height,avg_frame_rate,r_frame_rate:frame=best_effort_timestamp_time,key_frame,pict_type",
        ],
        None,
    )?)
}

/// Validate a clip against the Zero 2 W installation profile.
pub fn inspect_zero2w(ffprobe: &Path, path: &Path, deadline: f64) -> Result<Media> {
    inspect_zero2w_with_progress(ffprobe, path, deadline, |_| {})
}

#[derive(Clone, Copy, Debug)]
pub struct FrameScanProgress {
    pub frames_scanned: usize,
    pub indexed_frames: Option<usize>,
}

/// Validate the installation clip and report how many frames ffprobe has scanned.
pub fn inspect_zero2w_with_progress(
    ffprobe: &Path,
    path: &Path,
    deadline: f64,
    mut report: impl FnMut(FrameScanProgress) + Send + 'static,
) -> Result<Media> {
    let (video, audio) = stream_metadata(&index_probe(ffprobe, path, deadline)?)?;
    let audio = audio?;
    let indexed_frames = video
        .nb_frames
        .and_then(|count| count.parse().ok())
        .filter(|count| *count > 0);
    report(FrameScanProgress {
        frames_scanned: 0,
        indexed_frames,
    });
    let mut media = inspect_installation_clip(
        ffprobe,
        path,
        deadline,
        Some(Box::new(move |frames_scanned| {
            report(FrameScanProgress {
                frames_scanned,
                indexed_frames,
            });
        })),
    )?;
    media.audio = audio;
    Ok(media)
}

type ReportFrames = Box<dyn FnMut(usize) + Send>;

fn inspect_installation_clip(
    ffprobe: &Path,
    path: &Path,
    deadline: f64,
    report: Option<ReportFrames>,
) -> Result<Media> {
    let data = probe(
        ffprobe,
        path,
        deadline,
        true,
        &[
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_format",
            "-show_entries",
            "format=format_name:format_tags=major_brand:stream=codec_name,width,height,avg_frame_rate,r_frame_rate,pix_fmt:frame=best_effort_timestamp_time,key_frame,pict_type",
        ],
        report,
    )?;
    let probe: Probe = serde_json::from_slice(&data).context("invalid ffprobe output")?;
    ensure!(
        probe.format.as_ref().is_some_and(|format| {
            format.format_name.split(',').any(|name| name == "mp4")
                && format
                    .tags
                    .as_ref()
                    .and_then(|tags| tags.major_brand.as_deref())
                    .is_some_and(|brand| brand != "qt  ")
        }),
        "select an MP4 video"
    );
    let (stream, _) = probe.stream()?;
    ensure!(
        stream.codec_name == "h264" && stream.pix_fmt.as_deref() == Some("yuv420p"),
        "installation videos require 8-bit 4:2:0 H.264"
    );
    ensure!(
        stream.width <= 1920 && stream.height <= 1080,
        "installation videos must fit within 1920 × 1080"
    );
    validate_frames(&probe)
}

/// Get the dimensions and timing metadata without a frame-by-frame scan.
pub fn read_stream(path: &Path, deadline: f64, session_frames: u32) -> Result<Media> {
    parse_stream_probe(
        &index_probe(Path::new("ffprobe"), path, deadline)?,
        session_frames,
    )
}

fn index_probe(ffprobe: &Path, path: &Path, deadline: f64) -> Result<Vec<u8>> {
    probe(
        ffprobe,
        path,
        deadline,
        false,
        &[
            "-show_entries",
            "stream=codec_type,codec_name,channels,width,height,avg_frame_rate,r_frame_rate,nb_frames",
        ],
        None,
    )
}

/// Bound both probe time and captured output. A killed probe is always reaped.
fn probe(
    ffprobe: &Path,
    path: &Path,
    deadline: f64,
    reject_frame_errors: bool,
    options: &[&str],
    report: Option<ReportFrames>,
) -> Result<Vec<u8>> {
    ensure!(monotonic() < deadline, "media validation startup timeout");
    let mut child = Command::new(ffprobe)
        .args(["-v", "error", "-show_streams"])
        .args(options)
        .args(["-of", "json", "-i"])
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("launch ffprobe (install FFmpeg to inspect media)")?;
    const LIMIT: u64 = 64 * 1024 * 1024;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let output = thread::spawn(move || read_probe_output(stdout.take(LIMIT + 1), report));
    let errors = thread::spawn(move || {
        let mut data = Vec::new();
        stderr.take(16_385).read_to_end(&mut data).map(|_| data)
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if monotonic() < deadline => thread::sleep(Duration::from_millis(10)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                break match result {
                    Err(error) => Err(error.into()),
                    _ => Err(anyhow::anyhow!(
                        "media validation startup timeout or output limit exceeded"
                    )),
                };
            }
        }
    };
    let data = output
        .join()
        .map_err(|_| anyhow::anyhow!("ffprobe reader panicked"))??;
    let errors = errors
        .join()
        .map_err(|_| anyhow::anyhow!("ffprobe stderr reader panicked"))??;
    ensure!(
        data.len() <= LIMIT as usize && errors.len() <= 16_384,
        "ffprobe output limit exceeded"
    );
    ensure!(
        status?.success() && (!reject_frame_errors || errors.is_empty()),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&errors)
    );
    Ok(data)
}

fn read_probe_output(
    mut output: impl Read,
    report: Option<ReportFrames>,
) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    if let Some(mut report) = report {
        let mut output = BufReader::new(output);
        let mut frames_scanned = 0;
        let mut last_report = Instant::now();
        let mut reported_frames = 0;
        let mut line_start = 0;
        while output.read_until(b'\n', &mut data)? != 0 {
            // ffprobe's JSON writer puts each selected frame's key_frame field on its own line.
            if data[line_start..]
                .trim_ascii_start()
                .starts_with(b"\"key_frame\":")
            {
                frames_scanned += 1;
                if last_report.elapsed() >= Duration::from_millis(100) {
                    report(frames_scanned);
                    reported_frames = frames_scanned;
                    last_report = Instant::now();
                }
            }
            line_start = data.len();
        }
        if frames_scanned > reported_frames {
            report(frames_scanned);
        }
    } else {
        output.read_to_end(&mut data)?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn fixture() -> Value {
        json!({"streams": [{"codec_name": "h264", "width": 1280, "height": 720, "avg_frame_rate": "30/1", "r_frame_rate": "30/1"}],
            "frames": (0..90).map(|i| json!({"best_effort_timestamp_time": format!("{:.6}", f64::from(i)/30.0), "key_frame": u8::from(i % 60 == 0), "pict_type": if i % 60 == 0 {"I"} else {"P"}})).collect::<Vec<_>>()})
    }
    fn parse(value: Value) -> Result<Media> {
        parse_probe(&serde_json::to_vec(&value)?)
    }
    #[test]
    fn every_rate_checks_pts_group_length_and_session() {
        for (rate, fps) in ["24000/1001", "24/1", "25/1", "30000/1001", "30/1"]
            .into_iter()
            .zip(FrameRate::SUPPORTED)
        {
            let mut data = fixture();
            for key in ["avg_frame_rate", "r_frame_rate"] {
                data["streams"][0][key] = json!(rate);
            }
            for (i, frame) in data["frames"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                frame["best_effort_timestamp_time"] =
                    json!(format!("{:.6}", i as f64 / f64::from(fps)));
                frame["key_frame"] = json!(u8::from(i % fps.max_gop() as usize == 0));
            }
            let media = parse(data.clone()).unwrap();
            assert_eq!(media.fps, fps);
            for other in FrameRate::SUPPORTED {
                assert_eq!(media.check_timing(other, 90).is_ok(), fps == other);
            }
            let mut broken = data.clone();
            broken["frames"][44]["best_effort_timestamp_time"] = json!("1.0");
            assert!(parse(broken).is_err());
            data["frames"][fps.max_gop() as usize]["key_frame"] = json!(0);
            assert!(parse(data).is_err());
        }
    }

    #[test]
    fn valid_media_and_session_mismatch() {
        let m = parse(fixture()).unwrap();
        assert_eq!(m.frames, 90);
        assert_eq!(m.keyframes, vec![0, 60]);
        let mut session = Session {
            transport: Default::default(),
            session_id: "test".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 3.0,
            start: None,
        };
        assert!(m.matches(&session).is_ok());
        session.frames = 180;
        assert!(m.matches(&session).is_err());
    }
    #[test]
    fn keyframe_limit_includes_the_final_group() {
        for second in [None, Some(29), Some(61)] {
            let mut data = fixture();
            data["frames"][60]["key_frame"] = json!(0);
            if let Some(index) = second {
                data["frames"][index]["key_frame"] = json!(1);
            }
            assert!(
                parse(data)
                    .unwrap_err()
                    .to_string()
                    .contains("every 60 frames")
            );
        }
        let mut data = fixture();
        data["frames"].as_array_mut().unwrap().truncate(60);
        assert!(parse(data).is_ok());
    }

    #[test]
    fn startup_reads_stream_metadata_without_frame_entries() {
        let data = json!({"streams": [{"codec_type":"video","codec_name": "h264", "width": 1920, "height": 1080,
            "avg_frame_rate": "30/1", "r_frame_rate": "30/1", "nb_frames": "19036"}]});
        let bytes = serde_json::to_vec(&data).unwrap();
        let media = parse_stream_probe(&bytes, 90).unwrap();
        assert_eq!(media.frames, 19036);
        assert!(media.check_timing(FrameRate::THIRTY, 90).is_err());
        assert!(parse_probe(&bytes).is_err());
    }

    #[test]
    fn optional_audio_is_checked_independently_of_video() {
        let video = json!({"codec_type":"video","codec_name":"h264","width":1280,"height":720,
            "avg_frame_rate":"30/1","r_frame_rate":"30/1"});
        let aac = json!({"codec_type":"audio","codec_name":"aac","channels":2});
        for (tracks, expected) in [
            (json!([video]), Ok(None)),
            (json!([aac, video]), Ok(Some(Audio::Aac))),
            (
                json!([video, {"codec_type":"audio","codec_name":"mp3","channels":1}]),
                Ok(Some(Audio::Mp3)),
            ),
            (json!([video, aac, aac]), Err(())),
            (
                json!([video, {"codec_type":"audio","codec_name":"aac","channels":6}]),
                Err(()),
            ),
            (
                json!([video, {"codec_type":"audio","codec_name":"ac3","channels":2}]),
                Err(()),
            ),
        ] {
            let bytes = serde_json::to_vec(&json!({"streams":tracks})).unwrap();
            assert_eq!(stream_metadata(&bytes).unwrap().1.map_err(|_| ()), expected);
            let media = parse_stream_probe(&bytes, 90).unwrap();
            assert_eq!(media.frames, 90);
            assert_eq!(media.audio, expected.unwrap_or(None));
        }
    }

    #[test]
    fn hevc_matches_the_same_session_contract() {
        let mut data = fixture();
        data["streams"][0]["codec_name"] = json!("hevc");
        let hevc = parse(data).unwrap();
        let h264 = parse(fixture()).unwrap();
        assert_eq!(hevc.codec, "hevc");
        assert_eq!(hevc.frames, h264.frames);
        assert_eq!(hevc.keyframes, h264.keyframes);
    }
    #[test]
    fn rejects_variable_timing_origin_and_b_frames() {
        for (field, value) in [("best_effort_timestamp_time", "1.35"), ("pict_type", "B")] {
            let mut data = fixture();
            data["frames"][40][field] = json!(value);
            assert!(parse(data).is_err());
        }
        let mut data = fixture();
        data["frames"][0]["best_effort_timestamp_time"] = json!("0.1");
        assert!(parse(data).is_err());
    }
    #[test]
    fn rejects_codec_rate_and_missing_keyframe() {
        for (field, value) in [
            ("codec_name", "vp9"),
            ("avg_frame_rate", "30000/1001"),
            ("r_frame_rate", "0/0"),
        ] {
            let mut data = fixture();
            data["streams"][0][field] = json!(value);
            assert!(parse(data).is_err());
        }
        let mut data = fixture();
        data["frames"][0]["key_frame"] = json!(0);
        assert!(parse(data).is_err());
    }
}
