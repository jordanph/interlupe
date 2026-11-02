use crate::{
    backend::{self, BackendKind, Decoder},
    clock::{ClockEstimate, VirtualClock, monotonic},
    protocol::{Action, Reply, Request, Session, read_message, write_message},
    timeline::Timeline,
};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Debug, Args)]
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
            && session.duration > 0.0
            && session.duration * f64::from(session.fps) < i64::MAX as f64,
        "invalid session duration"
    );
    Ok(())
}

pub fn run(args: PlayerArgs) -> Result<()> {
    ensure!(!args.node.trim().is_empty(), "node must not be empty");
    ensure!(
        args.offset_ms.is_finite() && args.drift_ppm.is_finite() && args.drift_ppm > -1e6,
        "invalid oscillator parameters"
    );
    ensure!(
        args.startup_timeout.is_finite() && args.startup_timeout > 0.0,
        "startup timeout must be finite and positive"
    );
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
    if let Some(parent) = args.output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut output = BufWriter::new(File::create(&args.output)?);
    write_message(
        &mut output,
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
                    &Request::new(&node, Action::Poll, None),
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
        let count = (config.duration * f64::from(config.fps)).ceil() as i64;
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
            write_message(
                &mut output,
                &json!({"event": "frame", "node": args.node, "session_id": config.session_id,
                "absolute_frame": target, "loop": loop_number, "frame": frame,
                "scheduled": timeline.due(target), "oracle": oracle, "error_ms": (oracle - timeline.due(target)) * 1000.0,
                "clock_error_ms": clock_error * 1000.0, "rtt_ms": rtt * 1000.0, "sync_age_s": age,
                "dropped": (target - previous - 1).max(0), "measurement": measurement}),
            )?;
            previous = target;
            if target + 1 < count {
                backend.prepare_ahead(target)?;
            }
        }
        if let Some(stats) = backend.finish()? {
            write_message(
                &mut output,
                &json!({"event": "backend_complete", "node": args.node, "stats": stats}),
            )?;
        }
        write_message(
            &mut output,
            &json!({"event": "complete", "node": args.node, "total_frames": count}),
        )
    })();
    stop.store(true, Ordering::Relaxed);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("clock synchronization worker panicked"))?;
    result?;
    println!(
        "{}",
        json!({"event": "complete", "node": args.node, "output": args.output})
    );
    Ok(())
}
