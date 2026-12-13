use crate::{
    clock::monotonic,
    protocol::{Action, Reply, Request, Session, read_message, write_message},
};
use anyhow::{Result, ensure};
use clap::Args;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufReader,
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Debug, Args)]
pub struct CoordinatorArgs {
    #[arg(long, default_value = "127.0.0.1:9400")]
    pub listen: String,
    #[arg(long, value_delimiter = ',', default_value = "player-a,player-b")]
    pub nodes: Vec<String>,
    #[arg(long, default_value_t = 30)]
    pub fps: u32,
    #[arg(long, default_value_t = 90)]
    pub frames: u32,
    #[arg(long, default_value_t = 15.0)]
    pub duration: f64,
    /// Start another session after a finite session expires. Duration 0 runs indefinitely.
    #[arg(long)]
    pub renew: bool,
    #[arg(long, default_value_t = 3.0)]
    pub lead: f64,
}

// Waiting players refresh READY every 100 ms.
const READY_TIMEOUT: f64 = 1.0;

pub struct State {
    nodes: BTreeSet<String>,
    ready: BTreeMap<String, f64>,
    ready_required: usize,
    config: Session,
    lead: f64,
    renew: bool,
}

impl State {
    pub fn new(args: &CoordinatorArgs) -> Result<Self> {
        ensure!(
            args.fps > 0 && args.frames > 0,
            "fps and frames must be positive"
        );
        ensure!(
            args.duration.is_finite()
                && args.duration >= 0.0
                && args.lead.is_finite()
                && args.lead > 0.0,
            "duration must be finite and nonnegative; lead must be finite and positive"
        );
        let nodes: BTreeSet<_> = args.nodes.iter().cloned().collect();
        ensure!(
            !nodes.is_empty()
                && nodes.len() == args.nodes.len()
                && nodes.iter().all(|n| !n.trim().is_empty()),
            "nodes must be nonempty and unique"
        );
        Ok(Self {
            ready_required: nodes.len(),
            nodes,
            ready: BTreeMap::new(),
            lead: args.lead,
            renew: args.renew,
            config: Session {
                session_id: uuid::Uuid::new_v4().to_string(),
                sequence: 1,
                fps: args.fps,
                frames: args.frames,
                duration: args.duration,
                start: None,
            },
        })
    }

    pub(crate) fn with_readiness_quorum(mut self) -> Self {
        self.ready_required = self.nodes.len() / 2 + 1;
        self
    }

    pub(crate) fn resume_local_playback(&mut self, node: &str, session: &Session) {
        self.config = session.clone();
        self.ready.insert(node.into(), monotonic());
    }

    pub fn reply(&mut self, request: Request, received: f64) -> Result<Reply> {
        ensure!(self.nodes.contains(&request.node), "unknown node");
        if self.renew
            && self.config.duration > 0.0
            && self
                .config
                .start
                .is_some_and(|start| received >= start + self.config.duration)
        {
            self.config.session_id = uuid::Uuid::new_v4().to_string();
            self.config.sequence += 1;
            self.config.start = None;
            self.ready.clear();
        }
        if self.config.start.is_none() {
            self.ready
                .retain(|_, last| received - *last < READY_TIMEOUT);
        }
        if matches!(request.action, Action::Ready) {
            ensure!(
                request.session_id.as_ref() == Some(&self.config.session_id),
                "stale session"
            );
            ensure!(
                request.sequence == Some(self.config.sequence),
                "stale sequence"
            );
            ensure!(
                request.fps == Some(self.config.fps) && request.frames == Some(self.config.frames),
                "media timeline mismatch"
            );
            self.ready.insert(request.node, received);
            if self.ready.len() >= self.ready_required && self.config.start.is_none() {
                self.config.start = Some(monotonic() + self.lead);
                println!(
                    "{}",
                    json!({"event": "start_scheduled", "config": self.config})
                );
            }
        }
        Ok(Reply {
            config: self.config.clone(),
            ready: self.ready.keys().cloned().collect(),
            received,
            sent: monotonic(),
        })
    }
}

fn handle(mut stream: TcpStream, state: &Mutex<State>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let request = read_message::<Request>(BufReader::new(stream.try_clone()?));
    let received = monotonic();
    let result = request.and_then(|r| state.lock().unwrap().reply(r, received));
    match result {
        Ok(reply) => write_message(&mut stream, &reply),
        Err(error) => write_message(&mut stream, &json!({"error": error.to_string()})),
    }
}

pub fn run(args: CoordinatorArgs) -> Result<()> {
    let state = Arc::new(Mutex::new(State::new(&args)?));
    let listener = TcpListener::bind(&args.listen)?;
    println!(
        "{}",
        json!({"event": "listening", "address": listener.local_addr()?.to_string()})
    );
    // Bound connection workers so a slow or broken peer cannot create unbounded threads.
    let mut workers = Vec::new();
    for stream in listener.incoming() {
        workers.retain(|worker: &thread::JoinHandle<()>| !worker.is_finished());
        let stream = stream?;
        if workers.len() >= 32 {
            continue;
        }
        let state = Arc::clone(&state);
        workers.push(thread::spawn(move || {
            if let Err(error) = handle(stream, &state) {
                eprintln!("connection: {error:#}");
            }
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        State::new(&CoordinatorArgs {
            listen: "127.0.0.1:0".into(),
            nodes: vec!["a".into(), "b".into()],
            fps: 30,
            frames: 90,
            duration: 15.0,
            renew: false,
            lead: 3.0,
        })
        .unwrap()
    }
    #[test]
    fn barrier_and_retries_never_reschedule() {
        let mut s = state();
        let a = Request::new("a", Action::Ready, Some(&s.config));
        assert!(s.reply(a, 0.0).unwrap().config.start.is_none());
        let b = Request::new("b", Action::Ready, Some(&s.config));
        let start = s.reply(b, 0.0).unwrap().config.start.unwrap();
        let a = Request::new("a", Action::Ready, Some(&s.config));
        assert_eq!(s.reply(a, 0.0).unwrap().config.start, Some(start));
    }
    #[test]
    fn expired_ready_cannot_release_the_barrier() {
        let mut s = state();
        let a = Request::new("a", Action::Ready, Some(&s.config));
        let b = Request::new("b", Action::Ready, Some(&s.config));
        s.reply(a, 0.0).unwrap();
        let waiting = s.reply(b, 2.0).unwrap();
        assert_eq!(waiting.ready, ["b"]);
        assert!(waiting.config.start.is_none());
        let a = Request::new("a", Action::Ready, Some(&s.config));
        assert!(s.reply(a, 2.1).unwrap().config.start.is_some());
    }

    #[test]
    fn renewal_rejects_old_ready_and_requires_a_new_barrier() {
        let mut s = state();
        s.renew = true;
        let a = Request::new("a", Action::Ready, Some(&s.config));
        s.reply(a, 0.0).unwrap();
        let b = Request::new("b", Action::Ready, Some(&s.config));
        let old = s.reply(b, 0.0).unwrap().config;
        let stale = Request::new("a", Action::Ready, Some(&old));
        assert!(s.reply(stale, old.start.unwrap() + old.duration).is_err());
        assert_ne!(s.config.session_id, old.session_id);
        assert_eq!(s.config.sequence, old.sequence + 1);
        assert!(s.config.start.is_none());
        assert!(s.ready.is_empty());
        let a = Request::new("a", Action::Ready, Some(&s.config));
        assert!(s.reply(a, monotonic()).unwrap().config.start.is_none());
        let b = Request::new("b", Action::Ready, Some(&s.config));
        assert!(s.reply(b, monotonic()).unwrap().config.start.is_some());
    }

    #[test]
    fn indefinite_session_does_not_expire_or_reset_for_rejoining_nodes() {
        let mut s = state();
        s.config.duration = 0.0;
        s.renew = true;
        for node in ["a", "b"] {
            let r = Request::new(node, Action::Ready, Some(&s.config));
            s.reply(r, monotonic()).unwrap();
        }
        let old = s.config.clone();
        let ready = Request::new("a", Action::Ready, Some(&old));
        assert_eq!(s.reply(ready, monotonic() + 86400.0).unwrap().config, old);
    }

    #[test]
    fn rejects_stale_unknown_and_mismatched_nodes() {
        let mut s = state();
        for field in 0..4 {
            let mut r = Request::new("a", Action::Ready, Some(&s.config));
            match field {
                0 => r.session_id = Some("stale".into()),
                1 => r.sequence = Some(0),
                2 => r.frames = Some(180),
                _ => r.node = "stranger".into(),
            }
            assert!(s.reply(r, 0.0).is_err());
        }
        assert!(s.ready.is_empty());
    }
}
