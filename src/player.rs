use crate::{
    backend::{self, BackendKind, Decoder},
    clock::{ClockEstimate, VirtualClock, monotonic},
    protocol::{Action, Reply, Request, Session, read_message, write_message},
    telemetry::Telemetry,
    timeline::Timeline,
};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{
    io::BufReader,
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Args)]
pub struct PlayerArgs {
    #[arg(long)]
    pub node: String,
    #[arg(long, default_value = "127.0.0.1:9400")]
    pub coordinator: String,
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub offset_ms: f64,
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub drift_ppm: f64,
    #[arg(long, default_value_t = 30.0)]
    pub startup_timeout: f64,
    #[arg(long, value_enum, default_value = "simulate")]
    pub backend: BackendKind,
    #[arg(long, default_value = "media/player-a.mp4")]
    pub media: PathBuf,
    #[arg(long, value_enum, default_value = "avdec_h264")]
    pub decoder: Decoder,
    #[arg(long)]
    pub output: PathBuf,
    /// Reacquire sessions and retry failures indefinitely with bounded backoff.
    #[arg(long)]
    pub continuous: bool,
    /// Write periodic health summaries instead of per-frame diagnostics.
    #[arg(long)]
    pub summary: bool,
    /// Maximum bytes per log file (one previous file is retained).
    #[arg(long, default_value_t = 4_194_304)]
    pub log_bytes: u64,
    /// Maximum seconds to follow the last clock mapping without a valid update.
    #[arg(long, default_value_t = 300.0)]
    pub holdover_timeout: f64,
}

fn request(
    address: &str,
    request: &Request,
    clock: &VirtualClock,
    estimate: &Mutex<ClockEstimate>,
) -> Result<Session> {
    let address = address
        .to_socket_addrs()?
        .next()
        .context("coordinator address not found")?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1))?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let before = clock.now();
    write_message(&mut stream, request)?;
    let value: Value = read_message(BufReader::new(stream))?;
    let after = clock.now();
    if let Some(error) = value.get("error") {
        bail!("coordinator rejected request: {error}");
    }
    let reply: Reply = serde_json::from_value(value)?;
    // A replacement coordinator may have an entirely different monotonic epoch.
    // Reject the old session before allowing its clock mapping to change.
    if let Some(expected) = &request.session_id {
        ensure!(
            reply.config.session_id == *expected && request.sequence == Some(reply.config.sequence),
            "coordinator session changed; reacquire required"
        );
    }
    ensure!(
        estimate
            .lock()
            .unwrap()
            .observe(before, reply.received, reply.sent, after),
        "invalid clock sample"
    );
    Ok(reply.config)
}

fn retryable(error: &anyhow::Error) -> bool {
    error.downcast_ref::<std::io::Error>().is_some()
}

fn validate(session: &Session) -> Result<()> {
    Timeline::new(session.start.unwrap_or(0.0), session.fps, session.frames)?;
    ensure!(
        session.duration.is_finite()
            && session.duration >= 0.0
            && session.duration * f64::from(session.fps) < i64::MAX as f64,
        "invalid session duration"
    );
    Ok(())
}

pub fn run(args: PlayerArgs) -> Result<()> {
    validate_args(&args)?;
    let mut delay = 1u64;
    loop {
        let mut active_since = None;
        let result = run_session(&args, &mut active_since);
        if !args.continuous {
            return result;
        }
        if active_since.is_some_and(|started| monotonic() - started >= 30.0) {
            delay = 1;
        }
        eprintln!(
            "{}",
            json!({"event": "reacquire", "retry_s": delay,
            "reason": result.err().map(|e| format!("{e:#}")).unwrap_or_else(|| "session ended".into())})
        );
        thread::sleep(Duration::from_secs(delay));
        delay = (delay * 2).min(30);
    }
}

fn validate_args(args: &PlayerArgs) -> Result<()> {
    ensure!(!args.node.trim().is_empty(), "node must not be empty");
    ensure!(
        args.offset_ms.is_finite() && args.drift_ppm.is_finite() && args.drift_ppm > -1e6,
        "invalid oscillator parameters"
    );
    ensure!(
        args.startup_timeout.is_finite() && args.startup_timeout > 0.0,
        "startup timeout must be finite and positive"
    );
    ensure!(
        args.holdover_timeout.is_finite() && args.holdover_timeout > 0.0,
        "holdover timeout must be finite and positive"
    );
    ensure!(args.log_bytes >= 4096, "log-bytes must be at least 4096");
    Ok(())
}

fn run_session(args: &PlayerArgs, active_since: &mut Option<f64>) -> Result<()> {
    let clock = Arc::new(VirtualClock::new(args.offset_ms, args.drift_ppm));
    let mut backend = backend::create(args.backend, &args.media, args.decoder)?;
    let measurement = backend.measurement();
    let estimate = Arc::new(Mutex::new(ClockEstimate::default()));
    let deadline = monotonic() + args.startup_timeout;
    let mut session: Option<Session> = None;
    let config = loop {
        ensure!(
            monotonic() < deadline,
            "startup timed out waiting for coordinator/readiness barrier"
        );
        let action = if session.is_some() {
            Action::Ready
        } else {
            Action::Prepare
        };
        match request(
            &args.coordinator,
            &Request::new(&args.node, action, session.as_ref()),
            &clock,
            &estimate,
        ) {
            Ok(config) => {
                validate(&config)?;
                if let Some(previous) = &session {
                    let mut expected = previous.clone();
                    expected.start = config.start;
                    ensure!(expected == config, "session changed during preparation");
                    if config.start.is_some() {
                        break config;
                    }
                } else {
                    // Validation and preroll must precede READY, even for late joins.
                    backend.prepare(&config, deadline)?;
                }
                session = Some(config);
            }
            Err(error) if retryable(&error) => {}
            Err(error) => return Err(error),
        }
        thread::sleep(Duration::from_millis(100));
    };
    *active_since = Some(monotonic());
    let mut output = Telemetry::new(&args.output, args.log_bytes)?;
    output.record(
        &json!({"event": "prepared", "node": args.node, "measurement": measurement, "config": config, "offset_ms": args.offset_ms, "drift_ppm": args.drift_ppm}),
    )?;
    let stop = Arc::new(AtomicBool::new(false));
    let error = Arc::new(Mutex::new(None::<String>));
    let worker = {
        let (clock, estimate, stop, error) = (
            Arc::clone(&clock),
            Arc::clone(&estimate),
            Arc::clone(&stop),
            Arc::clone(&error),
        );
        let (address, node, original) =
            (args.coordinator.clone(), args.node.clone(), config.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(200));
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match request(
                    &address,
                    &Request::new(&node, Action::Poll, Some(&original)),
                    &clock,
                    &estimate,
                ) {
                    Ok(updated) if updated == original => {}
                    Err(e) if retryable(&e) => continue, // Hold the last mapping during an outage.
                    result => {
                        *error.lock().unwrap() = Some(match result {
                            Ok(_) => "coordinator session changed; restart required".into(),
                            Err(e) => e.to_string(),
                        });
                        break;
                    }
                }
            }
        })
    };
    let result = (|| -> Result<()> {
        let timeline = Timeline::new(
            config.start.context("missing start")?,
            config.fps,
            config.frames,
        )?;
        let count = if config.duration == 0.0 {
            i64::MAX
        } else {
            (config.duration * f64::from(config.fps)).ceil() as i64
        };
        let mut next_health = monotonic();
        let mut delivered = 0u64;
        let mut dropped = 0u64;
        let mut first = true;
        let mut previous = -1;
        loop {
            if let Some(error) = error.lock().unwrap().as_ref() {
                bail!("{error}");
            }
            let (now, rtt, age, clock_error) = {
                let estimate = estimate.lock().unwrap();
                let local = clock.now();
                let now = estimate.now(local).context("clock has not synchronized")?;
                (
                    now,
                    estimate.rtt,
                    local - estimate.last_update,
                    now - monotonic(),
                )
            };
            ensure!(
                age <= args.holdover_timeout,
                "clock holdover expired; reacquire required"
            );
            let target = timeline.absolute_frame(now);
            if target >= count {
                break;
            }
            if target < 0 || target <= previous {
                thread::sleep(Duration::from_secs_f64(
                    (timeline.due((previous + 1).max(0)) - now).clamp(0.0001, 0.005),
                ));
                continue;
            }
            backend.deliver(target)?;
            let oracle = monotonic(); // Measurement only; never drives frame selection.
            let (loop_number, frame) = timeline.position(target);
            delivered += 1;
            // Joining an existing timeline does not drop all frames before arrival.
            let skipped = if first {
                0
            } else {
                (target - previous - 1).max(0) as u64
            };
            first = false;
            dropped += skipped;
            if !(args.summary || args.continuous) {
                output.record(
                &json!({"event": "frame", "node": args.node, "session_id": config.session_id,
                "absolute_frame": target, "loop": loop_number, "frame": frame,
                "scheduled": timeline.due(target), "oracle": oracle, "error_ms": (oracle - timeline.due(target)) * 1000.0,
                "clock_error_ms": clock_error * 1000.0, "rtt_ms": rtt * 1000.0, "sync_age_s": age,
                "dropped": skipped, "measurement": measurement}),
            )?;
            }
            if oracle >= next_health {
                if args.summary || args.continuous {
                    output.record(&json!({"event": "health", "node": args.node,
                        "session_id": config.session_id, "absolute_frame": target,
                        "loop": loop_number, "frame": frame, "delivered": delivered,
                        "dropped": dropped, "sync_age_s": age, "rtt_ms": rtt * 1000.0,
                        "measurement": measurement}))?;
                }
                next_health = oracle + 10.0;
            }
            previous = target;
            if target + 1 < count {
                backend.prepare_ahead(target)?;
            }
        }
        if let Some(stats) = backend.finish()? {
            output
                .record(&json!({"event": "backend_complete", "node": args.node, "stats": stats}))?;
        }
        output.record(&json!({"event": "complete", "node": args.node, "total_frames": count}))
    })();
    stop.store(true, Ordering::Relaxed);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("clock synchronization worker panicked"))?;
    if let Err(error) = &result {
        output
            .record(&json!({"event": "error", "node": args.node, "error": format!("{error:#}")}))?;
    }
    result?;
    println!(
        "{}",
        json!({"event": "complete", "node": args.node, "output": args.output})
    );
    Ok(())
}
