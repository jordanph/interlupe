#[cfg(test)]
use crate::rate::FrameRate;
use crate::{
    backend::{self, BackendKind, Decoder},
    clock::{ClockEstimate, VirtualClock, election_time, monotonic},
    cluster::{self, Cluster, Route},
    diagnostics::{self, Fault},
    protocol::{Action, Reply, Request, Session, read_message, write_message},
    telemetry::Telemetry,
    timeline::Timeline,
};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{
    io::{self, BufReader},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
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
    /// File holding the installation management key.
    #[arg(long, requires = "cluster")]
    pub dashboard_key: Option<PathBuf>,
    #[arg(long, default_value = "0.0.0.0:9402")]
    pub dashboard_listen: std::net::SocketAddr,
    #[arg(long, default_value = "127.0.0.1:9400", conflicts_with = "cluster")]
    pub coordinator: String,
    /// JSON configuration shared by the players that can host a coordinator.
    #[arg(long, requires = "election_state")]
    pub cluster: Option<PathBuf>,
    /// Durable term and vote file, unique to this player.
    #[arg(long, requires = "cluster")]
    pub election_state: Option<PathBuf>,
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
    /// Sample health every second and log individual scheduler gaps.
    #[arg(long)]
    pub verbose_health: bool,
    /// Optional second rotating log, e.g. on the SD card.
    #[arg(long)]
    pub persist_health: Option<PathBuf>,
    /// Maximum bytes per log file (one previous file is retained).
    #[arg(long, default_value_t = 4_194_304)]
    pub log_bytes: u64,
    /// Maximum seconds to follow the last clock mapping without a valid update.
    #[arg(long, default_value_t = 300.0)]
    pub holdover_timeout: f64,
}

#[derive(Clone)]
enum Coordinator {
    Static(String),
    Elected(Route),
}

impl Coordinator {
    fn endpoint(&self) -> Result<(SocketAddr, Option<u64>)> {
        match self {
            Self::Static(address) => Ok((
                address
                    .to_socket_addrs()?
                    .next()
                    .context("coordinator address not found")?,
                None,
            )),
            Self::Elected(route) => {
                let (address, term) = route.endpoint()?;
                Ok((address, Some(term)))
            }
        }
    }
}

#[derive(Debug)]
struct Reacquire(String);

impl std::fmt::Display for Reacquire {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Reacquire {}

#[derive(Debug)]
struct CoordinatorAvailable;

impl std::fmt::Display for CoordinatorAvailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("elected coordinator is reachable")
    }
}

impl std::error::Error for CoordinatorAvailable {}

#[derive(Default)]
struct ClockSync {
    estimate: ClockEstimate,
    last_contact: f64,
    // Only set for indefinite pairs. Keep a stable epoch within each session.
    playing: Option<Session>,
    key: Option<String>,
    transport: crate::dashboard::Transport,
    offer: Option<crate::dashboard::Offer>,
    control_ack: Option<String>,
    epoch_shift: f64,
}

impl ClockSync {
    fn observe_reply(
        &mut self,
        request: &Request,
        reply: &Reply,
        before: f64,
        after: f64,
    ) -> Result<()> {
        let next = &reply.config;
        let mut replacement = None;
        let mut shift = 0.0;
        if let Some(active) = &self.playing {
            if (next.fps, next.frames, next.duration)
                != (active.fps, active.frames, active.duration)
            {
                return Err(CoordinatorAvailable.into());
            }
            // Discovery must not move playback or refresh holdover. Confirm
            // the advertised identity with READY using the prepared media.
            if matches!(request.action, Action::Prepare) {
                return Ok(());
            }
            let Some(start) = next.start else {
                return Err(
                    io::Error::new(io::ErrorKind::WouldBlock, "waiting for pair start").into(),
                );
            };
            if next.session_id == active.session_id && next.sequence == active.sequence {
                shift = active.start.context("missing active start")? - start;
            } else {
                // An independent session has a different phase and possibly
                // a different epoch. Do not blend it with the local clock.
                replacement = Some(ClockEstimate::default());
            }
        }
        let estimate = replacement.as_mut().unwrap_or(&mut self.estimate);
        if !estimate.observe(before, reply.received + shift, reply.sent + shift, after) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid clock sample").into());
        }
        if let Some(estimate) = replacement {
            // Keep rendering the old session until the new one is due.
            if estimate.now(after).context("missing clock")?
                < next.start.context("missing start")?
            {
                return Err(io::Error::new(io::ErrorKind::WouldBlock, "future pair start").into());
            }
            self.playing = Some(next.clone());
            self.estimate = estimate;
        }
        self.epoch_shift = shift;
        self.last_contact = election_time();
        Ok(())
    }
}

fn request(
    coordinator: &Coordinator,
    expected_term: Option<u64>,
    request: &Request,
    clock: &VirtualClock,
    sync: &Mutex<ClockSync>,
) -> Result<(Session, Option<u64>)> {
    let (address, term) = coordinator.endpoint()?;
    if expected_term.is_some() && term != expected_term {
        return Err(Reacquire("elected coordinator changed; reacquire required".into()).into());
    }
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1))?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let before = clock.now();
    write_message(&mut stream, request)?;
    let value: Value = read_message(BufReader::new(stream))?;
    let after = clock.now();
    if term.is_some() && value.get("unavailable").and_then(Value::as_bool) == Some(true) {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, "coordinator has no quorum").into());
    }
    if let Some(error) = value.get("error") {
        if term.is_some() && error.as_str() == Some("stale session") {
            return Err(Reacquire("coordinator session changed; reacquire required".into()).into());
        }
        bail!("coordinator rejected request: {error}");
    }
    let reply: Reply = serde_json::from_value(value)?;
    // A replacement coordinator may have an entirely different monotonic epoch.
    // Reject the old session before allowing its clock mapping to change.
    if let Some(expected) = &request.session_id
        && (reply.config.session_id != *expected || request.sequence != Some(reply.config.sequence))
    {
        return Err(Reacquire("coordinator session changed; reacquire required".into()).into());
    }
    let mut state = sync.lock().unwrap();
    let next = &reply.config;
    if next.transport != Default::default() {
        next.transport.verify(
            &next.session_id,
            state.key.as_deref().context("Management not configured")?,
        )?;
    }
    if request.session_id.as_ref() == Some(&next.session_id)
        && !matches!(request.action, Action::Prepare)
        && state
            .playing
            .as_ref()
            .is_none_or(|p| p.session_id == next.session_id)
        && next.transport.revision < state.transport.revision
    {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, "Stale command").into());
    }
    state.observe_reply(request, &reply, before, after)?;
    if !matches!(request.action, Action::Prepare) {
        state.transport = next.transport.clone();
        state.offer = reply.offer;
        state.control_ack = None;
    }
    Ok((reply.config, term))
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
    let mut output = Telemetry::new(&args.output, args.log_bytes)?;
    if let Some(path) = &args.persist_health {
        ensure!(path != &args.output, "use a separate persistent log");
        output.mirror(path);
    }
    if args.continuous {
        output.record(
            &json!({"event":"startup","node":args.node,"uptime_s":monotonic(),
            "pid":std::process::id(),"backend":format!("{:?}",args.backend),
            "decoder":format!("{:?}",args.decoder),"verbose":args.verbose_health}),
        )?;
    }
    let cluster = args
        .cluster
        .as_ref()
        .map(|config| {
            let state = args
                .election_state
                .as_ref()
                .context("election state path required")?;
            Cluster::start(config, state, &args.node)
        })
        .transpose()
        .inspect_err(|e| {
            if args.continuous {
                diagnostics::failed(Fault::Setup);
            }
            let _ = output.record(&json!({"event":"cluster_error","fault":Fault::Setup,"node":args.node,"uptime_s":monotonic(),"error":format!("{e:#}")}));
        })?;
    let coordinator = cluster.as_ref().map_or_else(
        || Coordinator::Static(args.coordinator.clone()),
        |cluster| Coordinator::Elected(cluster.route.clone()),
    );
    let dashboard = match (&args.dashboard_key, &coordinator) {
        (Some(path), Coordinator::Elected(route)) => crate::dashboard::Dashboard::start(
            args.dashboard_listen,
            path,
            &args.node,
            route.clone(),
        )
        .map_err(|e| eprintln!("Dashboard unavailable: {e}"))
        .ok(),
        _ => None,
    };
    let mut delay = 1u64;
    loop {
        let mut active_since = None;
        let result = run_session(
            &args,
            dashboard.as_ref(),
            &coordinator,
            &mut active_since,
            &mut output,
        );
        // Session changes and handoffs are normal during elections.
        let fault = result
            .as_ref()
            .err()
            .filter(|e| !e.is::<CoordinatorAvailable>() && !e.is::<Reacquire>())
            .map(|e| e.downcast_ref::<Fault>().copied().unwrap_or(Fault::Network));
        if let Err(error) = &result {
            if let Some(d) = &dashboard {
                d.publish(crate::dashboard::Status {
                    fault: Some(fault.map_or_else(
                        || "Rejoining playback".to_owned(),
                        |kind| format!("{} {error:#}", kind.advice()),
                    )),
                    ..Default::default()
                })
            }
            let transition = error.is::<CoordinatorAvailable>();
            if args.continuous
                && let Some(kind) = fault
            {
                diagnostics::failed(kind);
            }
            if !transition || args.continuous {
                output.record(&json!({"event":if transition {"joining"} else {"error"},
                    "node":args.node,"uptime_s":monotonic(),"error":format!("{error:#}"),
                    "fault":fault,"phase":if active_since.is_some() {"playback"} else {"preparation"}}))?;
            }
        }
        if let Coordinator::Elected(route) = &coordinator {
            route.clear_local_playback();
        }
        if cluster.is_some()
            && result
                .as_ref()
                .is_err_and(|e| e.is::<Reacquire>() || e.is::<CoordinatorAvailable>())
        {
            continue;
        }
        if !args.continuous {
            return result;
        }
        if active_since.is_some_and(|started| monotonic() - started >= 30.0) {
            delay = 1;
        }
        let retry = json!({"event": "reacquire", "node":args.node,"uptime_s":monotonic(),"retry_s": delay,"fault":fault,
            "reason": result.err().map(|e| format!("{e:#}")).unwrap_or_else(|| "session ended".into())});
        output.record(&retry)?;
        eprintln!("{retry}");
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

fn run_session(
    args: &PlayerArgs,
    dashboard: Option<&crate::dashboard::Dashboard>,
    coordinator: &Coordinator,
    active_since: &mut Option<f64>,
    output: &mut Telemetry,
) -> Result<()> {
    let started = monotonic();
    let clock = Arc::new(VirtualClock::new(args.offset_ms, args.drift_ppm));
    let backend_error = |e: anyhow::Error| {
        if e.is::<Fault>() {
            e
        } else {
            e.context(match args.backend {
                BackendKind::Kms => Fault::Display,
                _ => Fault::Video,
            })
        }
    };
    let mut backend =
        backend::create(args.backend, &args.media, args.decoder).map_err(backend_error)?;
    let measurement = backend.measurement();
    let sync = Arc::new(Mutex::new(ClockSync {
        key: dashboard.map(|d| d.key.clone()),
        ..Default::default()
    }));
    let deadline = monotonic() + args.startup_timeout;
    // The pair's media contract is fixed. Preroll once before discovering the
    // current term so a slow decoder doesn't invalidate a pending handshake.
    let prepared = match coordinator {
        Coordinator::Elected(route)
            if route.continuous_pair()
                || (dashboard.is_some() && route.local_session().is_some()) =>
        {
            let local = route
                .local_session()
                .context("missing pair configuration")?;
            validate(&local)?;
            backend.prepare(&local, deadline).map_err(backend_error)?;
            Some((local.fps, local.frames))
        }
        _ => None,
    };
    let pair = prepared.is_some();
    let mut session: Option<Session> = None;
    let mut term = None;
    let (mut config, local_playback) = loop {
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
            coordinator,
            term,
            &Request::new(&args.node, action, session.as_ref()),
            &clock,
            &sync,
        ) {
            Ok((config, current_term)) => {
                validate(&config)?;
                if let Some(previous) = &session {
                    let mut expected = previous.clone();
                    expected.start = config.start;
                    expected.transport = config.transport.clone();
                    ensure!(expected == config, "session changed during preparation");
                    if config.start.is_some() {
                        break (config, false);
                    }
                } else if let Some(contract) = prepared {
                    if contract != (config.fps, config.frames) {
                        return Err(
                            anyhow::anyhow!("media timeline mismatch").context(Fault::Video)
                        );
                    }
                } else {
                    // Validation and preroll must precede READY, even for late joins.
                    backend.prepare(&config, deadline).map_err(backend_error)?;
                }
                term = current_term;
                session = Some(config);
            }
            Err(error) if retryable(&error) => {
                if let Coordinator::Elected(route) = coordinator {
                    if session.is_none()
                        && let Some(mut local) = route.local_session()
                    {
                        validate(&local)?;
                        if !pair {
                            backend
                                .prepare(&local, monotonic() + args.startup_timeout)
                                .map_err(backend_error)?;
                        }
                        if !route.start_local_playback(&mut local) {
                            return Err(CoordinatorAvailable.into());
                        }
                        break (local, true);
                    }
                    if term.is_some()
                        && election_time() - sync.lock().unwrap().last_contact > cluster::HOLDOVER
                    {
                        return Err(Reacquire("lost coordinator during preparation".into()).into());
                    }
                }
            }
            Err(error) => return Err(error),
        }
        thread::sleep(Duration::from_millis(100));
    };
    if pair && let Coordinator::Elected(route) = coordinator {
        let mut state = sync.lock().unwrap();
        if local_playback {
            // The local loop starts on the system clock, without a remote sample.
            let now = clock.now();
            let system = monotonic();
            state.estimate.observe(now, system, system, now);
        }
        state.playing = Some(config.clone());
        if !local_playback {
            let offset = state.estimate.now(clock.now()).context("missing clock")? - monotonic();
            route.remember_playback(&config, offset);
        }
    }
    *active_since = Some(monotonic());
    let mode = if local_playback { "local" } else { "shared" };
    output.record(
        &json!({"event": "prepared", "uptime_s":monotonic(), "prepare_ms":(monotonic()-started)*1000.0, "node": args.node, "mode": mode, "measurement": measurement, "config": config, "offset_ms": args.offset_ms, "drift_ppm": args.drift_ppm}),
    )?;
    let stop = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(AtomicBool::new(!local_playback));
    let error = Arc::new(Mutex::new(None::<anyhow::Error>));
    let worker = {
        let (clock, sync, stop, shared, error) = (
            Arc::clone(&clock),
            Arc::clone(&sync),
            Arc::clone(&stop),
            Arc::clone(&shared),
            Arc::clone(&error),
        );
        let (coordinator, node, original) =
            (coordinator.clone(), args.node.clone(), config.clone());
        let mut query = if local_playback {
            Request::new(&node, Action::Prepare, None)
        } else if pair {
            Request::new(&node, Action::Ready, Some(&original))
        } else {
            Request::new(&node, Action::Poll, Some(&original))
        };
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(200));
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                query.control_ack = sync.lock().unwrap().control_ack.take();
                match request(
                    &coordinator,
                    if pair { None } else { term },
                    &query,
                    &clock,
                    &sync,
                ) {
                    Ok((updated, _)) if pair && matches!(query.action, Action::Prepare) => {
                        query = Request::new(&node, Action::Ready, Some(&updated));
                    }
                    Err(e) if pair && e.is::<Reacquire>() => {
                        // Another term can win between discovery and READY.
                        query = Request::new(&node, Action::Prepare, None);
                    }
                    Ok((updated, current_term)) if pair => {
                        if let Coordinator::Elected(route) = &coordinator {
                            if route.leader().is_some_and(|(leader, epoch)| {
                                leader == node && Some(epoch) == current_term
                            }) {
                                route.remember_playback(&updated, 0.0);
                            } else {
                                let state = sync.lock().unwrap();
                                if let Some(now) = state.estimate.now(clock.now()) {
                                    route.remember_playback(
                                        &updated,
                                        now - state.epoch_shift - monotonic(),
                                    );
                                }
                            }
                        }
                    }
                    Ok((updated, _))
                        if local_playback && updated.session_id == original.session_id =>
                    {
                        // Our coordinator is now publishing this same local timeline.
                        shared.store(true, Ordering::Relaxed);
                    }
                    Ok((updated, _))
                        if !local_playback && {
                            let mut expected = original.clone();
                            expected.transport = updated.transport.clone();
                            updated == expected
                        } => {}
                    Err(e) if retryable(&e) => {
                        if local_playback && !pair {
                            shared.store(false, Ordering::Relaxed);
                        }
                    }
                    result => {
                        *error.lock().unwrap() = Some(match result {
                            Ok(_) if local_playback => CoordinatorAvailable.into(),
                            Ok(_) => {
                                Reacquire("coordinator session changed; restart required".into())
                                    .into()
                            }
                            Err(e) => e,
                        });
                        break;
                    }
                }
            }
        })
    };
    let result = (|| -> Result<()> {
        let mut timeline = Timeline::new(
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
        let mut decoder_offset = 0;
        let mut next_status = 0.;
        let mut delivery_ms = 0.;
        let mut last_tick = None;
        let mut last_revision = 0;
        let mut silent = false;
        let holdover = if pair || term.is_some() {
            args.holdover_timeout.min(cluster::HOLDOVER)
        } else {
            args.holdover_timeout
        };
        loop {
            if let Some(error) = error.lock().unwrap().take() {
                return Err(error);
            }
            let (now, rtt, age, clock_error, epoch_shift, connected, transport) =
                if local_playback && !pair {
                    (
                        monotonic(),
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        shared.load(Ordering::Relaxed),
                        sync.lock().unwrap().transport.clone(),
                    )
                } else {
                    let mut sync = sync.lock().unwrap();
                    let local = clock.now();
                    let now = sync
                        .estimate
                        .now(local)
                        .context("clock has not synchronized")?;
                    if let Some(active) = &sync.playing
                        && active.session_id != config.session_id
                    {
                        // Read the new identity and its clock under the same lock.
                        // The backend stays live, including any prefetched tail.
                        config = active.clone();
                        timeline.start = config.start.context("missing active start")?;
                        let target = sync.transport.position(timeline.absolute_frame(now)).frame;
                        last_tick = None;
                        if previous >= 0 {
                            let last = previous + decoder_offset;
                            decoder_offset = loop_offset(last, target, config.frames);
                            // Do not submit an identical frame twice.
                            previous = if target + decoder_offset == last {
                                target
                            } else {
                                -1
                            };
                        }
                        first = true;
                        next_health = 0.0;
                    }
                    let age = if pair && sync.last_contact == 0.0 {
                        0.0
                    } else if pair || term.is_some() {
                        election_time() - sync.last_contact
                    } else {
                        local - sync.estimate.last_update
                    };
                    // Only a live playback loop with recent clock contact can
                    // consent. A polling thread alone is insufficient.
                    if let Some(offer) = sync.offer.take()
                        && let Some(key) = sync.key.as_deref()
                        && previous >= 0
                        && age < 0.5
                        && offer.ready(&sync.transport, timeline.absolute_frame(now))
                    {
                        sync.control_ack = Some(offer.ack(key, &config.session_id, &args.node)?);
                    }
                    (
                        now,
                        sync.estimate.rtt,
                        age,
                        now - monotonic(),
                        sync.epoch_shift,
                        !pair || sync.last_contact != 0.0,
                        sync.transport.clone(),
                    )
                };
            if !pair && age > holdover {
                return Err(Reacquire("clock holdover expired; reacquire required".into()).into());
            }
            let tick = timeline.absolute_frame(now);
            let position = transport.position(tick);
            let target = position.frame;
            let quiet = position.paused || position.muted;
            if silent != quiet {
                backend.silence(quiet)?;
                silent = quiet;
            }
            let shared_now = connected && age <= holdover;
            if let Some(d) = dashboard
                // Report a completed transition only after the renderer
                // has submitted the requested frame (or already holds it).
                && (transport.pending(tick) || (previous >= 0 && last_revision == transport.revision))
                && monotonic() >= next_status
            {
                d.publish(crate::dashboard::Status {
                    session: config.session_id.clone(),
                    shared: shared_now,
                    position,
                    revision: transport.revision,
                    pending: transport.pending(tick),
                    dropped,
                    age,
                    rtt: rtt * 1000.,
                    offset_ms: (clock_error - epoch_shift) * 1000.,
                    delivery_ms,
                    ..Default::default()
                });
                next_status = monotonic() + 0.25;
            }
            if !transport.pending(tick) && transport.revision != last_revision {
                if let Some(last) = last_tick
                    && previous >= 0
                    && target != previous + tick - last
                    && target != previous
                {
                    let old = previous + decoder_offset;
                    decoder_offset = loop_offset(old, target, config.frames);
                    previous = if target + decoder_offset == old {
                        target
                    } else {
                        -1
                    };
                    first = true;
                }
                last_revision = transport.revision;
            }
            if target >= count {
                break;
            }
            if target < 0 || target <= previous {
                thread::sleep(Duration::from_secs_f64(
                    (timeline.due((tick + 1).max(0)) - now).clamp(0.0001, 0.005),
                ));
                continue;
            }
            let dispatch = monotonic();
            let decoder_frame = target + decoder_offset;
            backend.deliver(decoder_frame).map_err(backend_error)?;
            let oracle = monotonic(); // Measurement only; never drives frame selection.
            delivery_ms = (oracle - dispatch) * 1000.;
            if first && args.continuous {
                diagnostics::recovered();
            }
            let mode = if connected && age <= holdover {
                "shared"
            } else {
                "local"
            };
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
                    &json!({"event": "frame", "node": args.node, "mode": mode, "session_id": config.session_id,
                "absolute_frame": target, "loop": loop_number, "frame": frame,
                "scheduled": timeline.due(tick), "oracle": oracle, "error_ms": (oracle - timeline.due(tick)) * 1000.0,
                "clock_error_ms": clock_error * 1000.0, "rtt_ms": rtt * 1000.0, "sync_age_s": age,
                "dropped": skipped, "measurement": measurement}),
            )?;
            }
            if args.verbose_health && skipped > 0 {
                output.record(&json!({"event":"frame_gap","node":args.node,"session_id":config.session_id,
                    "uptime_s":oracle,"absolute_frame":target,"skipped":skipped,"deliver_ms":(oracle-dispatch)*1000.0}))?;
            }
            if oracle >= next_health {
                if args.summary || args.continuous {
                    let (leader, election_term) = match coordinator {
                        Coordinator::Elected(route) => route.leader().unzip(),
                        Coordinator::Static(address) => (Some(address.clone()), None),
                    };
                    output.record(&json!({"event": "health", "uptime_s":oracle,
                        "leader":leader, "term":election_term, "clock_offset_ms":if mode == "local" { 0.0 } else { (clock_error-epoch_shift)*1000.0 },
                        "deliver_ms":(oracle-dispatch)*1000.0, "session_elapsed_s":oracle-started,
                        "submission_lateness_ms":(now + (oracle-dispatch) - timeline.due(tick))*1000.0, "node": args.node, "mode": mode,
                        "session_id": config.session_id, "absolute_frame": target,
                        "loop": loop_number, "frame": frame, "delivered": delivered,
                        "dropped": dropped, "sync_age_s": age, "rtt_ms": rtt * 1000.0,
                        "measurement": measurement}))?;
                }
                next_health = oracle + if args.verbose_health { 1.0 } else { 10.0 };
            }
            last_tick = Some(tick);
            previous = target;
            if target + 1 < count {
                backend
                    .prepare_ahead(decoder_frame)
                    .map_err(backend_error)?;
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
    result?;
    println!(
        "{}",
        json!({"event": "complete", "node": args.node, "output": args.output})
    );
    Ok(())
}

// A new session may have fewer elapsed loops. Keep display PTS monotonic
// and preserve the desired frame modulo the clip length, even across a wrap.
fn loop_offset(last: i64, target: i64, frames: u32) -> i64 {
    let frames = i64::from(frames);
    -(target - last).div_euclid(frames) * frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn pair_handoff_preserves_decoder_order_and_phase() {
        // Ahead, behind, identical phase, and a jump while prefetching.
        for (last, target, expected) in [
            (11, 195, 15),
            (240, 12, 282),
            (97, 7, 97),
            (89, 0, 90),
            (86, 88, 88),
        ] {
            let decoder = target + loop_offset(last, target, 90);
            assert_eq!(decoder, expected);
            assert_eq!(decoder % 90, target % 90);
        }
    }

    #[test]
    fn independent_pair_switches_only_after_valid_ready_for_a_running_session() {
        let local = Session {
            transport: Default::default(),
            session_id: "local".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 0.0,
            start: Some(2.0),
        };
        let mut state = ClockSync {
            playing: Some(local.clone()),
            last_contact: 3.0,
            ..Default::default()
        };
        assert!(state.estimate.observe(5.0, 5.0, 5.0, 5.0));
        let mut reply = Reply {
            offer: None,
            config: Session {
                transport: Default::default(),
                session_id: "incumbent".into(),
                start: Some(3600.0),
                ..local.clone()
            },
            ready: vec![],
            received: 3610.0,
            sent: 3610.0,
        };
        let prepare = Request::new("a", Action::Prepare, None);
        let ready = Request::new("a", Action::Ready, Some(&reply.config));
        state.observe_reply(&prepare, &reply, 10.0, 10.02).unwrap();
        assert!(state.observe_reply(&ready, &reply, 10.0, 12.0).is_err());
        for start in [None, Some(3650.0)] {
            reply.config.start = start;
            assert!(state.observe_reply(&ready, &reply, 10.0, 10.02).is_err());
        }
        assert_eq!(state.playing, Some(local));
        assert_eq!(state.estimate.now(10.0), Some(10.0));
        assert_eq!(state.last_contact, 3.0);
        reply.config.start = Some(3600.0);
        state.observe_reply(&ready, &reply, 10.0, 10.02).unwrap();
        assert_eq!(state.playing, Some(reply.config.clone()));
        assert!((state.estimate.now(10.02).unwrap() - 3610.01).abs() < 1e-6);
        // The joining player can later become leader in its own epoch.
        reply.config.start = Some(0.01);
        reply.received = 11.01;
        reply.sent = 11.01;
        state.observe_reply(&ready, &reply, 11.0, 11.02).unwrap();
        assert!((state.estimate.now(11.02).unwrap() - 3611.01).abs() < 1e-6);
    }

    #[test]
    fn resumed_session_maps_a_new_leaders_epoch_before_clock_filtering() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let coordinator = Coordinator::Static(listener.local_addr().unwrap().to_string());
        let original = Session {
            transport: Default::default(),
            session_id: "playing".into(),
            sequence: 1,
            fps: FrameRate::THIRTY,
            frames: 90,
            duration: 0.0,
            start: Some(monotonic() - 120.0),
        };
        let sync = Mutex::new(ClockSync {
            playing: Some(original.clone()),
            ..Default::default()
        });
        let clock = VirtualClock::new(0.0, 0.0);
        let ready = Request::new("a", Action::Ready, Some(&original));
        let server = thread::spawn(move || {
            for changed in [false, true] {
                let (mut stream, _) = listener.accept().unwrap();
                let _: Request = read_message(BufReader::new(&stream)).unwrap();
                let mut config = original.clone();
                config.start = config.start.map(|start| start + 3600.0);
                if changed {
                    config.frames += 1;
                }
                let now = monotonic() + 3600.0;
                write_message(
                    &mut stream,
                    &Reply {
                        offer: None,
                        config,
                        ready: vec![],
                        received: now,
                        sent: now,
                    },
                )
                .unwrap();
            }
        });
        let poll = || request(&coordinator, None, &ready, &clock, &sync);
        poll().unwrap();
        let contact = {
            let state = sync.lock().unwrap();
            assert!((state.estimate.now(clock.now()).unwrap() - monotonic()).abs() < 0.1);
            assert!((state.epoch_shift + 3600.0).abs() < 1e-6);
            state.last_contact
        };
        assert!(poll().unwrap_err().is::<CoordinatorAvailable>());
        assert_eq!(sync.lock().unwrap().last_contact, contact);
        server.join().unwrap();
    }
}
