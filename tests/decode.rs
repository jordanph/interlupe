#![cfg(feature = "gstreamer")]

use std::path::Path;
use video_sync::rate::FrameRate;
use video_sync::{
    backend::{self, BackendKind, Decoder},
    clock::monotonic,
    protocol::Session,
};

/// Run with GStreamer, ffprobe, and the generated media fixtures installed.
#[test]
#[ignore = "requires generated media and native GStreamer decoder plugins"]
fn decodes_prefetched_loops_and_recovers_after_skipping() {
    check_loops("media/player-a.mp4", Decoder::Software);
}

#[test]
#[ignore = "requires generated HEVC media and native GStreamer decoder plugins"]
fn hevc_decodes_prefetched_loops_and_recovers_after_skipping() {
    check_loops("media/player-a-hevc.mp4", Decoder::SoftwareHevc);
}

fn check_loops(path: &str, decoder: Decoder) {
    let mut backend = backend::create(BackendKind::Gstreamer, Path::new(path), decoder).unwrap();
    let session = Session {
        transport: Default::default(),
        session_id: "decode-test".into(),
        sequence: 1,
        fps: FrameRate::THIRTY,
        frames: 90,
        duration: 9.0,
        start: None,
    };
    backend.prepare(&session, monotonic() + 30.0).unwrap();
    assert_eq!(backend.measurement(), "decoded_frame_delivery");
    for absolute in 0..270 {
        backend.deliver(absolute).unwrap();
        backend.prepare_ahead(absolute).unwrap();
    }
    backend.deliver(902).unwrap();
    backend.prepare_ahead(902).unwrap();
    backend.deliver(987).unwrap();
    backend.prepare_ahead(987).unwrap();
    // Skip retained tail frames to next-loop frame one, then a whole loop.
    backend.deliver(991).unwrap();
    backend.deliver(1170).unwrap();
}

#[test]
#[ignore = "requires generated media and native GStreamer decoder plugins"]
fn mismatched_media_never_finishes_preparing() {
    let mut backend = backend::create(
        BackendKind::Gstreamer,
        Path::new("media/player-a.mp4"),
        Decoder::Software,
    )
    .unwrap();
    let session = Session {
        transport: Default::default(),
        session_id: "mismatch".into(),
        sequence: 1,
        fps: FrameRate::THIRTY,
        frames: 180,
        duration: 6.0,
        start: None,
    };
    assert!(
        backend
            .prepare(&session, monotonic() + 30.0)
            .unwrap_err()
            .to_string()
            .contains("frame rate/count")
    );
}

#[test]
#[ignore = "requires generated media and native GStreamer decoder plugins"]
fn failed_preparation_never_announces_ready() {
    use std::{
        io::{BufRead, BufReader},
        net::TcpStream,
        process::{Child, Command, Stdio},
        time::Duration,
    };
    use video_sync::protocol::{Action, Reply, Request, read_message, write_message};
    struct Server(Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let binary = std::env::var("VIDEO_SYNC_TEST_BINARY")
        .unwrap_or_else(|_| env!("CARGO_BIN_EXE_video-sync").into());
    let mut server = Server(
        Command::new(&binary)
            .args([
                "coordinator",
                "--listen",
                "127.0.0.1:0",
                "--nodes",
                "player-a",
                "--frames",
                "180",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let listening: serde_json::Value = serde_json::from_str(&line).unwrap();
    let address = listening["address"].as_str().unwrap();
    for (media, decoder, error) in [
        ("media/player-a.mp4", "avdec_h264", "frame rate/count"),
        ("media/does-not-exist.mp4", "avdec_h264", "ffprobe failed"),
        (
            "media/player-a.mp4",
            "avdec_h265",
            "does not match requested decoder",
        ),
        (
            "media/player-a-hevc.mp4",
            "avdec_h264",
            "does not match requested decoder",
        ),
    ] {
        let path =
            std::env::temp_dir().join(format!("video-sync-failed-{}.jsonl", uuid::Uuid::new_v4()));
        let result = Command::new(&binary)
            .args([
                "player",
                "--node",
                "player-a",
                "--coordinator",
                address,
                "--backend",
                "gstreamer",
                "--decoder",
                decoder,
                "--media",
                media,
                "--startup-timeout",
                "3",
                "--output",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(error));
        // The player records failed preparation even in one-shot mode.
        let log = std::fs::read_to_string(&path).unwrap();
        let failure: serde_json::Value = serde_json::from_str(&log).unwrap();
        assert_eq!(failure["event"], "error");
        assert_eq!(failure["phase"], "preparation");
        assert_eq!(failure["fault"], "video");
        assert!(failure["error"].as_str().unwrap().contains(error));
        std::fs::remove_file(path).unwrap();
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        write_message(&mut stream, &Request::new("player-a", Action::Poll, None)).unwrap();
        let reply: Reply = read_message(BufReader::new(stream)).unwrap();
        assert!(reply.ready.is_empty());
        assert!(reply.config.start.is_none());
    }
}

#[test]
#[ignore = "requires generated H.264/HEVC media and native GStreamer decoder plugins"]
fn wrong_decoder_rejects_codec_before_preroll() {
    let session = Session {
        transport: Default::default(),
        session_id: "codec-mismatch".into(),
        sequence: 1,
        fps: FrameRate::THIRTY,
        frames: 90,
        duration: 3.0,
        start: None,
    };
    for (path, decoder) in [
        ("media/player-a.mp4", Decoder::SoftwareHevc),
        ("media/player-a-hevc.mp4", Decoder::Software),
    ] {
        let mut backend =
            backend::create(BackendKind::Gstreamer, Path::new(path), decoder).unwrap();
        let error = backend.prepare(&session, monotonic() + 30.0).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not match requested decoder"),
            "{error}"
        );
    }
}
