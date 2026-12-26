//! Local management. A fresh challenge binds each authenticated request to one
//! connection. Status is authenticated but visible to observers on the LAN.
use crate::{
    clock::monotonic,
    cluster::Route,
    protocol::{Session, read_message, write_message},
};
use anyhow::{Context, Result, ensure};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::BufReader,
    net::{TcpListener, TcpStream, ToSocketAddrs},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Command {
    Status,
    Pause,
    Play,
    Restart,
    Seek(u32),
    Mute(bool),
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Position {
    pub frame: i64,
    pub paused: bool,
    pub muted: bool,
}

impl Position {
    fn advance(mut self, ticks: i64) -> Self {
        if !self.paused {
            self.frame += ticks;
        }
        self
    }
}

// Deadlines use the session's unmodified frame clock. It continues ticking
// through pauses and survives a coordinator epoch change.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Transport {
    pub revision: u64,
    at: i64,
    before: Position,
    after: Position,
    signature: String,
}
// An offer is never executable. Only the coordinator retains the signed
// transition until every configured renderer has acknowledged this exact offer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    nonce: String,
    revision: u64,
    at: i64,
    position: Position,
}

impl Offer {
    pub(crate) fn ack(&self, key: &str, session: &str, node: &str) -> Result<String> {
        sign(key, &("ready", session, node, self))
    }

    pub(crate) fn ready(&self, current: &Transport, tick: i64) -> bool {
        let before = current.position(self.at);
        self.revision == current.revision + 1
            && tick < self.at
            && before.frame == self.position.frame
            && before.muted == self.position.muted
            && before.paused != self.position.paused
    }
}

impl Transport {
    pub(crate) fn offer(&self) -> Offer {
        Offer {
            nonce: Uuid::new_v4().to_string(),
            revision: self.revision,
            at: self.at,
            position: self.after,
        }
    }

    pub fn position(&self, tick: i64) -> Position {
        (if tick < self.at {
            self.before
        } else {
            self.after
        })
        .advance(tick - self.at)
    }
    fn payload(&self, id: &str) -> impl Serialize + use<> {
        (
            "transport",
            id.to_owned(),
            self.revision,
            self.at,
            self.before,
            self.after,
        )
    }
    pub(crate) fn verify(&self, id: &str, key: &str) -> Result<()> {
        if self == &Self::default() {
            return Ok(());
        }
        verify(key, &self.payload(id), &self.signature)
    }
    pub(crate) fn schedule(
        s: &mut Session,
        key: &str,
        cmd: Command,
        now: f64,
        expected: u64,
    ) -> Result<()> {
        let t = &mut s.transport;
        let tick =
            ((now - s.start.context("Waiting for playback")?) * f64::from(s.fps)).floor() as i64;
        ensure!(
            s.duration == 0. && tick >= t.at && t.revision == expected,
            "Playback changed or a command is pending"
        );
        // Allow one second to gather readiness and at least one further
        // second for distribution over the players' 200 ms polling loop.
        let lead = if matches!(cmd, Command::Pause | Command::Play) {
            2.0
        } else {
            1.0
        };
        let at = tick + (lead * f64::from(s.fps)).ceil() as i64 + 1;
        let before = t.position(at);
        let mut after = before;
        match cmd {
            Command::Pause => after.paused = true,
            Command::Play => after.paused = false,
            Command::Restart => {
                after.frame = 0;
                after.paused = false
            }
            Command::Mute(value) => after.muted = value,
            Command::Seek(frame) => {
                ensure!(frame < s.frames, "Outside video");
                after.frame = frame.into()
            }
            Command::Status => anyhow::bail!("Expected a command"),
        }
        ensure!(
            !matches!(cmd, Command::Pause | Command::Play) || before.paused != after.paused,
            "Playback state already changed"
        );
        *t = Self {
            revision: expected + 1,
            at,
            before,
            after,
            signature: String::new(),
        };
        t.signature = sign(key, &t.payload(&s.session_id))?;
        Ok(())
    }
    pub fn pending(&self, tick: i64) -> bool {
        tick < self.at
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Status {
    #[serde(default)]
    pub group_ready_supported: bool,
    pub session: String,
    pub leader: Option<String>,
    pub shared: bool,
    pub position: Position,
    pub revision: u64,
    pub pending: bool,
    pub dropped: u64,
    pub age: f64,
    pub rtt: f64,
    pub offset_ms: f64,
    pub delivery_ms: f64,
    pub cpu: Option<(u64, u64)>,
    pub fault: Option<String>,
    pub temperature: Option<f64>,
    pub uptime: f64,
    pub memory_mb: Option<u64>,
    pub signal: Option<i32>,
    pub hdmi: Option<String>,
    pub version: String,
    #[serde(default)]
    pub system_version: Option<String>,
}

fn mac(key: &str, data: &impl Serialize) -> Result<Hmac<sha2::Sha256>> {
    let bytes = hex::decode(key)?;
    ensure!(bytes.len() == 32, "Invalid installation key");
    let mut h = Hmac::new_from_slice(&bytes)?;
    h.update(&serde_json::to_vec(data)?);
    Ok(h)
}
pub(crate) fn sign(key: &str, data: &impl Serialize) -> Result<String> {
    Ok(hex::encode(mac(key, data)?.finalize().into_bytes()))
}
pub(crate) fn verify(key: &str, data: &impl Serialize, tag: &str) -> Result<()> {
    mac(key, data)?
        .verify_slice(&hex::decode(tag)?)
        .map_err(|_| anyhow::anyhow!("Authentication failed"))
}

#[derive(Serialize, Deserialize)]
struct Query {
    node: String,
    nonce: String,
    challenge: String,
    command: Command,
    session: String,
    revision: u64,
}
pub fn query(host: &str, node: &str, key: &str, cmd: Command, status: &Status) -> Result<Status> {
    ensure!(
        !matches!(cmd, Command::Pause | Command::Play) || status.group_ready_supported,
        "Update all players to use synchronized pause and play"
    );
    let timeout = Duration::from_millis(1400);
    let addr = host
        .to_socket_addrs()?
        .find(|a| a.is_ipv4())
        .context("No IPv4 address")?;
    let mut io = BufReader::new(TcpStream::connect_timeout(&addr, timeout)?);
    io.get_ref()
        .set_read_timeout(Some(if matches!(cmd, Command::Pause | Command::Play) {
            Duration::from_secs(3)
        } else {
            timeout
        }))?;
    io.get_ref().set_write_timeout(Some(timeout))?;
    let challenge: String = read_message(&mut io)?;
    let q = Query {
        node: node.into(),
        nonce: Uuid::new_v4().to_string(),
        challenge,
        command: cmd,
        session: status.session.clone(),
        revision: status.revision,
    };
    write_message(io.get_mut(), &(&q, sign(key, &("query", &q))?))?;
    let (body, tag): (String, String) = read_message(&mut io)?;
    verify(key, &("response", &q, &body), &tag)?;
    let result: Result<Status, String> = serde_json::from_str(&body)?;
    result.map_err(anyhow::Error::msg)
}

/// Run on a background thread. The existing v2 renderer only publishes a
/// completed paused revision after delivering (or already holding) its frame.
/// Keep the shared media position frozen until every renderer has done so.
pub fn seek_group(
    players: &[(String, String)], // (address, node)
    key: &str,
    initial: &Status,
    frame: u32,
) -> Result<Status> {
    let leader = players
        .iter()
        .position(|(_, name)| Some(name) == initial.leader.as_ref())
        .context("No seek leader")?;
    let send = |cmd, status: &Status| {
        let (host, node) = &players[leader];
        query(host, node, key, cmd, status)
    };
    let wait = |revision, paused, target| -> Result<Status> {
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        loop {
            let samples = thread::scope(|scope| {
                players
                    .iter()
                    .map(|(host, node)| {
                        scope.spawn(move || {
                            query(host, node, key, Command::Status, &Status::default())
                        })
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|h| h.join().expect("status worker panicked").ok())
                    .collect::<Vec<_>>()
            });
            ensure!(
                std::time::Instant::now() < deadline,
                "Timed out waiting for every player. Check playback before retrying"
            );
            if seek_ready(&samples, initial, revision, paused, target)? {
                return Ok(samples[leader].clone().unwrap());
            }
            thread::sleep(Duration::from_millis(250));
        }
    };

    let mut held = if initial.position.paused {
        wait(initial.revision, true, None)?
    } else {
        send(Command::Pause, initial).context("Could not pause for seek")?;
        wait(initial.revision + 1, true, None).context("Could not confirm pause")?
    };
    if held.position.frame != i64::from(frame) {
        send(Command::Seek(frame), &held).context("Could not seek while paused")?;
        held = wait(held.revision + 1, true, Some(frame))
            .context("Could not confirm the requested frame")?;
    }
    if initial.position.paused {
        return Ok(held);
    }
    send(Command::Play, &held).context("Could not resume after seek")?;
    wait(held.revision + 1, false, None).context("Could not confirm playback after seek")
}

fn seek_ready(
    samples: &[Option<Status>],
    initial: &Status,
    revision: u64,
    paused: bool,
    target: Option<u32>,
) -> Result<bool> {
    let mut ready = !samples.is_empty();
    let mut frame = target.map(i64::from);
    for sample in samples {
        let Some(s) = sample else {
            ready = false;
            continue;
        };
        ensure!(
            s.session == initial.session
                && s.revision <= revision
                && s.leader
                    .as_ref()
                    .is_none_or(|l| Some(l) == initial.leader.as_ref()),
            "Playback or leader changed during seek"
        );
        if !s.shared
            || s.leader.is_none()
            || s.pending
            || s.revision < revision
            || s.fault.is_some()
        {
            ready = false;
            continue;
        }
        ensure!(
            s.group_ready_supported
                && s.position.paused == paused
                && s.position.muted == initial.position.muted,
            "Player state changed during seek"
        );
        if paused {
            ensure!(
                *frame.get_or_insert(s.position.frame) == s.position.frame,
                "Players did not reach the same seek frame"
            );
        }
    }
    Ok(ready)
}

#[derive(Clone)]
pub(crate) struct Dashboard {
    pub key: String,
    node: String,
    latest: Arc<Mutex<(f64, Status)>>,
}
impl Dashboard {
    pub fn publish(&self, s: Status) {
        *self.latest.lock().unwrap() = (monotonic(), s);
    }
    pub fn start(
        addr: std::net::SocketAddr,
        path: &std::path::Path,
        node: &str,
        route: Route,
    ) -> Result<Self> {
        let key = fs::read_to_string(path)?.trim().to_owned();
        mac(&key, &())?;
        let listener = TcpListener::bind(addr)?;
        let this = Self {
            key,
            node: node.into(),
            latest: Default::default(),
        };
        let server = this.clone();
        thread::spawn(move || {
            let mut workers = Vec::new();
            for stream in listener.incoming().flatten() {
                workers.retain(|w: &thread::JoinHandle<()>| !w.is_finished());
                if workers.len() >= 8 {
                    continue;
                }
                let (server, route) = (server.clone(), route.clone());
                workers.push(thread::spawn(move || {
                    let _ = server.serve(stream, &route);
                }));
            }
        });
        Ok(this)
    }
    fn serve(&self, stream: TcpStream, route: &Route) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut io = BufReader::new(stream);
        let challenge = Uuid::new_v4().to_string();
        write_message(io.get_mut(), &challenge)?;
        let (q, tag): (Query, String) = read_message(&mut io)?;
        ensure!(
            q.node == self.node && q.challenge == challenge,
            "Wrong peer"
        );
        verify(&self.key, &("query", &q), &tag)?;
        let (updated, mut status) = self.latest.lock().unwrap().clone();
        status.leader = route.leader().map(|p| p.0);
        if monotonic() - updated > 3. && status.fault.is_none() {
            status.fault = Some("Waiting for playback".into())
        }
        status.pending |= route.control_pending(&status.session, status.revision);
        status.hardware();
        let result = if q.command == Command::Status {
            Ok(status)
        } else {
            route
                .control(&q.session, &self.key, q.command, q.revision)
                .map(|_| status)
                .map_err(|e| e.to_string())
        };
        let body = serde_json::to_string(&result)?;
        write_message(
            io.get_mut(),
            &(&body, sign(&self.key, &("response", &q, &body))?),
        )
    }
}
impl Status {
    fn hardware(&mut self) {
        self.group_ready_supported = true;
        self.system_version = fs::read_to_string("/etc/ota-version")
            .ok()
            .map(|s| s.trim().to_owned());
        self.version = std::env::var("VIDEO_SYNC_RUNNING_VERSION")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
        self.uptime = monotonic();
        self.cpu = fs::read_to_string("/proc/stat").ok().and_then(|s| {
            let ticks = s
                .lines()
                .next()?
                .split_whitespace()
                .skip(1)
                .take(8)
                .map(str::parse::<u64>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            Some((ticks.iter().sum(), ticks.get(3)? + ticks.get(4)?))
        });
        self.temperature = fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|v| v / 1000.);
        self.memory_mb = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("MemAvailable:")?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
            })
            .map(|kb| kb / 1024);
        self.signal = fs::read_to_string("/proc/net/wireless").ok().and_then(|s| {
            s.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("wlan0:")?
                    .split_whitespace()
                    .nth(2)?
                    .trim_end_matches('.')
                    .parse()
                    .ok()
            })
        });
        self.hdmi = fs::read_dir("/sys/class/drm").ok().and_then(|dir| {
            dir.flatten()
                .filter(|e| e.file_name().to_string_lossy().contains("HDMI"))
                .filter_map(|e| fs::read_to_string(e.path().join("status")).ok())
                .map(|s| s.trim().to_owned())
                .min()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_requires_fresh_matching_frames_before_release() {
        let held = Status {
            group_ready_supported: true,
            session: "session".into(),
            leader: Some("left".into()),
            revision: 5,
            shared: true,
            position: Position {
                frame: 1830,
                paused: true,
                muted: true,
            },
            ..Default::default()
        };
        let check = |other| seek_ready(&[Some(held.clone()), other], &held, 5, true, Some(1830));
        assert!(check(Some(held.clone())).unwrap());
        assert!(!check(None).unwrap());
        for other in [
            Status {
                pending: true,
                ..held.clone()
            },
            Status {
                revision: 4,
                ..held.clone()
            },
            Status {
                shared: false,
                ..held.clone()
            },
            Status {
                fault: Some("decoder".into()),
                ..held.clone()
            },
        ] {
            assert!(!check(Some(other)).unwrap());
        }
        for other in [
            Status {
                revision: 6,
                ..held.clone()
            },
            Status {
                leader: Some("right".into()),
                ..held.clone()
            },
            Status {
                session: "replacement".into(),
                ..held.clone()
            },
            Status {
                position: Position {
                    frame: 1829,
                    ..held.position
                },
                ..held.clone()
            },
            Status {
                position: Position {
                    muted: false,
                    ..held.position
                },
                ..held.clone()
            },
        ] {
            assert!(check(Some(other)).is_err());
        }
    }
}
