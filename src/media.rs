//! Strict initial media contract, validated before a decoder can announce READY.
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::{clock::monotonic, protocol::Session};

#[derive(Debug, PartialEq)]
pub struct Media {
    pub codec: String,
    pub fps: u32,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub keyframes: Vec<u32>,
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Stream {
    codec_name: String,
    width: u32,
    height: u32,
    avg_frame_rate: String,
    r_frame_rate: String,
}

#[derive(Deserialize)]
struct Frame {
    best_effort_timestamp_time: String,
    key_frame: u8,
    pict_type: String,
}

fn is_thirty_fps(rate: &str) -> bool {
    let Some((num, den)) = rate.split_once('/') else {
        return false;
    };
    match (num.parse::<u64>(), den.parse::<u64>()) {
        (Ok(num), Ok(den)) => den > 0 && den.checked_mul(30) == Some(num),
        _ => false,
    }
}

pub fn parse_probe(bytes: &[u8]) -> Result<Media> {
    let probe: Probe = serde_json::from_slice(bytes).context("invalid ffprobe output")?;
    ensure!(
        probe.streams.len() == 1 && !probe.frames.is_empty(),
        "expected a video stream containing frames"
    );
    let stream = &probe.streams[0];
    ensure!(
        matches!(stream.codec_name.as_str(), "h264" | "hevc")
            && is_thirty_fps(&stream.avg_frame_rate)
            && is_thirty_fps(&stream.r_frame_rate),
        "media requires H.264 or HEVC at constant 30 fps"
    );
    ensure!(
        stream.width > 0 && stream.height > 0,
        "invalid video dimensions"
    );
    ensure!(
        probe.frames[0].key_frame == 1,
        "first frame must be a keyframe"
    );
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
            pts.is_finite() && (pts - index as f64 / 30.0).abs() <= 0.00001,
            "non-constant timestamps or nonzero first timestamp"
        );
        if frame.key_frame == 1 {
            keyframes.push(u32::try_from(index)?);
        }
    }
    Ok(Media {
        codec: stream.codec_name.clone(),
        fps: 30,
        frames: u32::try_from(probe.frames.len())?,
        width: stream.width,
        height: stream.height,
        keyframes,
    })
}

impl Media {
    pub fn matches(&self, session: &Session) -> Result<()> {
        ensure!(
            self.fps == session.fps && self.frames == session.frames,
            "video does not match session frame rate/count"
        );
        Ok(())
    }
}

/// Bound both validation time and captured output. A killed probe is always reaped.
pub fn inspect(path: &Path, deadline: f64) -> Result<Media> {
    ensure!(monotonic() < deadline, "media validation startup timeout");
    let mut child = Command::new("ffprobe").args([
        "-v", "error", "-select_streams", "v:0", "-show_streams", "-show_frames", "-show_entries",
        "stream=codec_name,width,height,avg_frame_rate,r_frame_rate:frame=best_effort_timestamp_time,key_frame,pict_type",
        "-of", "json", "-i",
    ]).arg(path).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context("launch ffprobe (install FFmpeg to validate media)")?;
    const LIMIT: u64 = 64 * 1024 * 1024;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let output = thread::spawn(move || {
        let mut data = Vec::new();
        stdout.take(LIMIT + 1).read_to_end(&mut data).map(|_| data)
    });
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
        status?.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&errors)
    );
    parse_probe(&data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn fixture() -> Value {
        json!({"streams": [{"codec_name": "h264", "width": 1280, "height": 720, "avg_frame_rate": "30/1", "r_frame_rate": "30/1"}],
            "frames": (0..90).map(|i| json!({"best_effort_timestamp_time": format!("{:.6}", f64::from(i)/30.0), "key_frame": u8::from(i == 0), "pict_type": if i == 0 {"I"} else {"P"}})).collect::<Vec<_>>()})
    }
    fn parse(value: Value) -> Result<Media> {
        parse_probe(&serde_json::to_vec(&value)?)
    }
    #[test]
    fn valid_media_and_session_mismatch() {
        let m = parse(fixture()).unwrap();
        assert_eq!(m.frames, 90);
        assert_eq!(m.keyframes, vec![0]);
        let mut session = Session {
            session_id: "test".into(),
            sequence: 1,
            fps: 30,
            frames: 90,
            duration: 3.0,
            start: None,
        };
        assert!(m.matches(&session).is_ok());
        session.frames = 180;
        assert!(m.matches(&session).is_err());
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
