use crate::{
    clock::{election_time, monotonic},
    coordinator::{CoordinatorArgs, State},
    protocol::{Request, Session, read_message, write_message},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

// Measure the leader's lease from before sending the first RPC. Peers promise
// to withhold competing votes for longer, starting when they receive the RPC.
const LEASE: f64 = 0.65;
const PROMISE: f64 = 1.0;
const TICK: Duration = Duration::from_millis(120);
const RPC_TIMEOUT: Duration = Duration::from_millis(150);
pub(crate) const HOLDOVER: f64 = PROMISE;

fn campaign_delay() -> f64 {
    1.35 + f64::from(uuid::Uuid::new_v4().as_bytes()[0]) / 512.0
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    peers: BTreeMap<String, SocketAddr>,
    fps: u32,
    frames: u32,
    duration: f64,
    lead: f64,
    renew: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            peers: BTreeMap::new(),
            fps: 30,
            frames: 90,
            duration: 0.0,
            lead: 3.0,
            renew: false,
        }
    }
}

impl Config {
    fn coordinator(&self) -> Result<State> {
        State::new(&CoordinatorArgs {
            listen: String::new(),
            nodes: self.peers.keys().cloned().collect(),
            fps: self.fps,
            frames: self.frames,
            duration: self.duration,
            lead: self.lead,
            renew: self.renew,
        })
        .map(State::with_readiness_quorum)
    }

    fn quorum(&self) -> usize {
        self.peers.len() / 2 + 1
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Vote {
    term: u64,
    node: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedVote {
    member: String,
    peers: BTreeMap<String, SocketAddr>,
    vote: Vote,
}

struct VoteFile {
    path: PathBuf,
    directory: File,
    _lock: File,
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

impl VoteFile {
    fn open(path: &Path, cluster: &Config, node: &str) -> Result<(Self, Vote)> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(append_suffix(path, ".lock"))?;
        lock.try_lock()
            .context("election state is already in use")?;
        let file = Self {
            path: path.to_owned(),
            directory: File::open(parent)?,
            _lock: lock,
        };
        let vote = match fs::read(path) {
            Ok(data) => {
                let saved: SavedVote = serde_json::from_slice(&data)?;
                ensure!(
                    saved.member == node && saved.peers == cluster.peers,
                    "election state belongs to a different member or peer list"
                );
                saved.vote
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let vote = Vote {
                    term: 0,
                    node: None,
                };
                file.save(cluster, node, &vote)?;
                vote
            }
            Err(error) => return Err(error.into()),
        };
        Ok((file, vote))
    }

    fn save(&self, cluster: &Config, node: &str, vote: &Vote) -> Result<()> {
        let temp = append_suffix(&self.path, &format!(".{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)?;
            serde_json::to_writer(
                &mut file,
                &SavedVote {
                    member: node.into(),
                    peers: cluster.peers.clone(),
                    vote: vote.clone(),
                },
            )?;
            file.flush()?;
            file.sync_all()?;
            fs::rename(&temp, &self.path)?;
            self.directory.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result.context("persist election term and vote")
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Election {
    PreVote,
    Vote,
    Heartbeat,
}

#[derive(Serialize, Deserialize)]
struct Rpc {
    election: Election,
    cluster: String,
    node: String,
    term: u64,
}

#[derive(Serialize, Deserialize)]
struct Ack {
    term: u64,
    accepted: bool,
}

struct Promise {
    node: String,
    term: u64,
    until: f64,
    leader: bool,
}

struct Member {
    node: String,
    config: Config,
    signature: String,
    file: VoteFile,
    vote: Vote,
    promise: Option<Promise>,
    campaign_at: f64,
    boot_until: f64,
    authority: Option<(f64, State)>,
    failed: bool,
}

impl Member {
    fn persist(&mut self, term: u64, node: Option<String>) -> Result<()> {
        let vote = Vote { term, node };
        if let Err(error) = self.file.save(&self.config, &self.node, &vote) {
            self.failed = true;
            self.authority = None;
            return Err(error);
        }
        self.vote = vote;
        Ok(())
    }

    fn promised(&self, now: f64) -> Option<&Promise> {
        self.promise.as_ref().filter(|promise| now < promise.until)
    }

    fn receive(&mut self, rpc: Rpc) -> Result<Ack> {
        let now = election_time();
        ensure!(
            rpc.term > 0
                && rpc.cluster == self.signature
                && rpc.node != self.node
                && self.config.peers.contains_key(&rpc.node),
            "election request from a different cluster or unknown member"
        );
        let available = !self.failed && now >= self.boot_until;
        let promise = self.promised(now);
        let compatible = promise.is_none_or(|p| p.term == rpc.term && p.node == rpc.node);
        let accepted = available
            && match rpc.election {
                Election::PreVote => rpc.term > self.vote.term && promise.is_none(),
                Election::Vote => {
                    let already_voted =
                        rpc.term == self.vote.term && self.vote.node.as_ref() == Some(&rpc.node);
                    if compatible && (already_voted || rpc.term > self.vote.term) {
                        if !already_voted {
                            self.persist(rpc.term, Some(rpc.node.clone()))?;
                            self.authority = None;
                        }
                        // Duplicate votes must preserve an existing heartbeat's routing.
                        if !self.promised(now).is_some_and(|promise| promise.leader) {
                            self.remember(rpc.node, rpc.term, false);
                        }
                        true
                    } else {
                        false
                    }
                }
                Election::Heartbeat => {
                    if rpc.term >= self.vote.term && compatible {
                        if rpc.term > self.vote.term {
                            self.persist(rpc.term, None)?;
                        }
                        self.authority = None;
                        self.remember(rpc.node, rpc.term, true);
                        true
                    } else {
                        false
                    }
                }
            };
        Ok(Ack {
            term: self.vote.term,
            accepted,
        })
    }

    fn remember(&mut self, node: String, term: u64, leader: bool) {
        let now = election_time();
        self.promise = Some(Promise {
            node,
            term,
            until: now + PROMISE,
            leader,
        });
        self.campaign_at = now + campaign_delay();
    }

    fn rpc(&self, election: Election, term: u64) -> Rpc {
        Rpc {
            election,
            cluster: self.signature.clone(),
            node: self.node.clone(),
            term,
        }
    }

    fn can_campaign(&self, now: f64) -> bool {
        !self.failed && now >= self.campaign_at && self.promised(now).is_none()
    }

    fn has_authority(&self, now: f64) -> bool {
        self.authority
            .as_ref()
            .is_some_and(|(until, _)| now < *until)
    }

    fn endpoint(&self) -> Option<(SocketAddr, u64)> {
        let now = election_time();
        if self.failed {
            return None;
        }
        if self.has_authority(now) {
            return Some((self.config.peers[&self.node], self.vote.term));
        }
        self.promised(now)
            .filter(|p| p.leader && p.node != self.node && p.term == self.vote.term)
            .map(|p| (self.config.peers[&p.node], p.term))
    }
}

fn connect(address: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(stream)
}

fn exchange(address: SocketAddr, rpc: &Rpc) -> Result<Ack> {
    let mut stream = connect(address, RPC_TIMEOUT)?;
    write_message(&mut stream, rpc)?;
    read_message(BufReader::new(stream))
}

fn collect(peers: &[SocketAddr], rpc: &Rpc) -> (usize, u64) {
    thread::scope(|scope| {
        let responses: Vec<_> = peers
            .iter()
            .map(|&address| scope.spawn(move || exchange(address, rpc)))
            .collect();
        let mut votes = 1; // The local member participates in every round.
        let mut latest = 0;
        for response in responses {
            if let Ok(Ok(ack)) = response.join() {
                latest = latest.max(ack.term);
                if ack.accepted {
                    votes += 1;
                }
            }
        }
        (votes, latest)
    })
}

fn tick(member: &Mutex<Member>, peers: &[SocketAddr], quorum: usize) -> Result<()> {
    let (rpc, started) = {
        let mut m = member.lock().unwrap();
        let now = election_time();
        let rpc = if m.has_authority(now) {
            let term = m.vote.term;
            let node = m.node.clone();
            m.remember(node, term, true);
            m.rpc(Election::Heartbeat, term)
        } else {
            m.authority = None;
            if !m.can_campaign(now) {
                return Ok(());
            }
            m.rpc(
                Election::PreVote,
                m.vote
                    .term
                    .checked_add(1)
                    .context("election term exhausted")?,
            )
        };
        (rpc, now)
    };
    let (votes, latest) = collect(peers, &rpc);
    if matches!(rpc.election, Election::Heartbeat) {
        let mut m = member.lock().unwrap();
        let now = election_time();
        if m.vote.term == rpc.term && m.has_authority(now) {
            if latest > rpc.term {
                m.persist(latest, None)?;
                m.authority = None;
            } else if votes >= quorum {
                m.authority.as_mut().unwrap().0 = started + LEASE;
            }
        }
        return Ok(());
    }

    let (rpc, started) = {
        let mut m = member.lock().unwrap();
        let now = election_time();
        if m.vote.term != rpc.term - 1 || !m.can_campaign(now) {
            return Ok(());
        }
        if latest >= rpc.term {
            m.persist(latest, None)?;
            return Ok(());
        }
        if votes < quorum {
            return Ok(());
        }
        let node = m.node.clone();
        m.persist(rpc.term, Some(node.clone()))?;
        m.remember(node, rpc.term, false);
        (m.rpc(Election::Vote, rpc.term), election_time())
    };
    let (votes, latest) = collect(peers, &rpc);
    let mut m = member.lock().unwrap();
    if m.vote.term == rpc.term && !m.failed {
        if latest > rpc.term {
            m.persist(latest, None)?;
        } else if votes >= quorum && election_time() < started + LEASE {
            m.authority = Some((started + LEASE, m.config.coordinator()?));
            println!(
                "{}",
                json!({"event": "coordinator_elected", "node": m.node, "term": rpc.term})
            );
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Incoming {
    Election(Rpc),
    Playback(Request),
}

fn handle(mut stream: TcpStream, member: &Mutex<Member>) -> Result<()> {
    let timeout = Duration::from_millis(350);
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let request: Incoming = read_message(BufReader::new(stream.try_clone()?))?;
    let received = monotonic();
    match request {
        Incoming::Election(rpc) => {
            let ack = member.lock().unwrap().receive(rpc)?;
            write_message(&mut stream, &ack)
        }
        Incoming::Playback(request) => {
            let reply = {
                let mut m = member.lock().unwrap();
                m.authority
                    .as_mut()
                    .filter(|(until, _)| election_time() < *until)
                    .map(|(_, state)| state.reply(request, received))
            };
            match reply {
                Some(Ok(reply)) => write_message(&mut stream, &reply),
                Some(Err(error)) => {
                    write_message(&mut stream, &json!({"error": error.to_string()}))
                }
                None => write_message(&mut stream, &json!({"unavailable": true})),
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct Route(Arc<Mutex<Member>>);

impl Route {
    pub(crate) fn local_session(&self) -> Option<Session> {
        let member = self.0.lock().unwrap();
        (member.config.peers.len() > 1).then(|| Session {
            session_id: uuid::Uuid::new_v4().to_string(),
            sequence: 1,
            fps: member.config.fps,
            frames: member.config.frames,
            duration: 0.0,
            start: None,
        })
    }

    pub(crate) fn endpoint(&self) -> Result<(SocketAddr, u64)> {
        let member = self.0.lock().unwrap();
        ensure!(
            !member.failed,
            "election state failed; restart the player after repairing storage"
        );
        member.endpoint().ok_or_else(|| {
            io::Error::new(io::ErrorKind::WouldBlock, "waiting for elected coordinator").into()
        })
    }
}

pub(crate) struct Cluster {
    pub(crate) route: Route,
    stop: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}

impl Cluster {
    pub(crate) fn start(path: &Path, state: &Path, node: &str) -> Result<Self> {
        let config: Config = serde_json::from_reader(File::open(path)?)
            .with_context(|| format!("read cluster config {}", path.display()))?;
        let address = *config
            .peers
            .get(node)
            .context("node is missing from cluster peers")?;
        ensure!(
            config.peers.len() <= 16
                && config.peers.values().collect::<BTreeSet<_>>().len() == config.peers.len()
                && config
                    .peers
                    .values()
                    .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified()),
            "cluster requires at most 16 unique, concrete peer addresses with nonzero ports"
        );
        config.coordinator()?;
        let signature = serde_json::to_string(&config)?;
        let quorum = config.quorum();
        let peers: Vec<_> = config
            .peers
            .values()
            .copied()
            .filter(|peer| *peer != address)
            .collect();
        let listener =
            TcpListener::bind(address).with_context(|| format!("listen on {address}"))?;
        listener.set_nonblocking(true)?;
        let (file, vote) = VoteFile::open(state, &config, node)
            .with_context(|| format!("open election state {}", state.display()))?;
        let now = election_time();
        let member = Arc::new(Mutex::new(Member {
            node: node.into(),
            config,
            signature,
            file,
            vote,
            promise: None,
            campaign_at: now + campaign_delay(),
            boot_until: now + PROMISE,
            authority: None,
            failed: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let serve = {
            let member = Arc::clone(&member);
            let stop = Arc::clone(&stop);
            thread::spawn(move || serve(listener, member, stop))
        };
        let election = {
            let member = Arc::clone(&member);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if let Err(error) = tick(&member, &peers, quorum) {
                        eprintln!("election: {error:#}");
                        let mut m = member.lock().unwrap();
                        m.failed = true;
                        m.authority = None;
                        break;
                    }
                    thread::sleep(TICK);
                }
            })
        };
        Ok(Self {
            route: Route(member),
            stop,
            workers: vec![serve, election],
        })
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn serve(listener: TcpListener, member: Arc<Mutex<Member>>, stop: Arc<AtomicBool>) {
    let mut tasks = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        tasks.retain(|task: &JoinHandle<_>| !task.is_finished());
        match listener.accept() {
            Ok((stream, _)) if tasks.len() < 32 => {
                let member = Arc::clone(&member);
                tasks.push(thread::spawn(move || {
                    if let Err(error) = handle(stream, &member) {
                        eprintln!("cluster connection: {error:#}");
                    }
                }));
            }
            Ok(_) => {}
            Err(error) => {
                if error.kind() != io::ErrorKind::WouldBlock
                    && error.kind() != io::ErrorKind::Interrupted
                {
                    eprintln!("cluster listener: {error:#}");
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    for task in tasks {
        let _ = task.join();
    }
}
