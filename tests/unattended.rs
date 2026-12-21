//! Real TCP/process tests: no video hardware required.
use serde_json::{Value, json};
use std::{
    fs,
    io::BufReader,
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use video_sync::protocol::{Action, Request, read_message, write_message};

struct Lab {
    children: Vec<Child>,
    dir: PathBuf,
    address: String,
}
impl Lab {
    fn new() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap().to_string();
        let dir =
            std::env::temp_dir().join(format!("video-sync-recovery-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self {
            children: vec![],
            dir,
            address,
        }
    }
    fn spawn(&mut self, args: &[&str]) -> usize {
        let child = Command::new(env!("CARGO_BIN_EXE_video-sync"))
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        self.children.push(child);
        self.children.len() - 1
    }
    fn coordinator(&mut self, duration: &str) -> usize {
        let address = self.address.clone();
        self.spawn(&[
            "coordinator",
            "--listen",
            &address,
            "--nodes",
            "a,b",
            "--lead",
            "0.2",
            "--duration",
            duration,
            "--renew",
        ])
    }
    fn player(&mut self, node: &str) -> usize {
        let address = self.address.clone();
        let path = self.dir.join(format!("{node}.jsonl"));
        self.spawn(&[
            "player",
            "--node",
            node,
            "--coordinator",
            &address,
            "--continuous",
            "--startup-timeout",
            "2",
            "--output",
            path.to_str().unwrap(),
        ])
    }
    fn elected_player(&mut self, node: &str) -> usize {
        let config = self.dir.join("cluster.json");
        let vote = self.dir.join(format!("{node}.vote"));
        let output = self.dir.join(format!("{node}.jsonl"));
        self.spawn(&[
            "player",
            "--node",
            node,
            "--cluster",
            config.to_str().unwrap(),
            "--election-state",
            vote.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
        ])
    }
    fn records(&self, node: &str) -> Vec<Value> {
        fs::read_to_string(self.dir.join(format!("{node}.jsonl")))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
    fn wait(&self, predicate: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(12);
        while !predicate() {
            assert!(Instant::now() < end, "recovery timed out: {:?}", self.dir);
            thread::sleep(Duration::from_millis(25));
        }
    }
    fn stop(&mut self, index: usize) {
        self.children[index].kill().unwrap();
        self.children[index].wait().unwrap();
    }
}

fn probe(address: SocketAddr) -> Option<Value> {
    let timeout = Duration::from_millis(200);
    let mut stream = TcpStream::connect_timeout(&address, timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    write_message(&mut stream, &Request::new("a", Action::Prepare, None)).ok()?;
    read_message(BufReader::new(stream)).ok()
}

#[test]
fn invalid_clock_poll_keeps_playing_until_a_valid_update() {
    let mut lab = Lab::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    lab.spawn(&[
        "player",
        "--node",
        "a",
        "--coordinator",
        &listener.local_addr().unwrap().to_string(),
        "--output",
        lab.dir.join("a.jsonl").to_str().unwrap(),
    ]);
    let start = video_sync::clock::monotonic();
    for (action, bad) in [
        ("prepare", false),
        ("ready", false),
        ("poll", true),
        ("poll", false),
    ] {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let query: Value = read_message(BufReader::new(&stream)).unwrap();
        assert_eq!(query["action"], action);
        let now = video_sync::clock::monotonic();
        // Report impossible processing time on the first poll (negative RTT).
        write_message(&mut stream, &json!({
            "config": {"session_id":"test","sequence":1,"fps":30,"frames":90,"duration":0.0,"start":start},
            "ready":["a"],"received":now,"sent": if bad {now + 5.0} else {now}
        })).unwrap();
    }
    lab.wait(|| {
        let records = lab.records("a");
        let mut ages = records.iter().filter_map(|r| r["sync_age_s"].as_f64());
        ages.any(|age| age > 0.3) && ages.any(|age| age < 0.15)
    });
    assert!(!lab.records("a").iter().any(|r| r["event"] == "error"));
}

#[test]
fn second_player_joins_the_first_players_running_loop() {
    let mut lab = Lab::new();
    let sockets = ["a", "b"].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|socket| socket.local_addr().unwrap());
    let peers = json!({"a": a, "b": b});
    fs::write(
        lab.dir.join("cluster.json"),
        json!({"peers": peers}).to_string(),
    )
    .unwrap();
    // A returning player can remember a newer election term than the one playing.
    fs::write(
        lab.dir.join("a.vote"),
        json!({"member": "a", "peers": peers, "vote": {"term": 12, "node": "a"}}).to_string(),
    )
    .unwrap();
    drop(sockets);

    lab.elected_player("b");
    lab.wait(|| {
        lab.records("b").iter().any(|event| {
            event["event"] == "frame" && event["mode"] == "local" && event["loop"] == 1
        })
    });
    let original = lab.records("b")[0]["config"].clone();
    lab.elected_player("a");
    let shared_frames = |node| {
        lab.records(node)
            .into_iter()
            .filter(|event| event["event"] == "frame" && event["mode"] == "shared")
            .collect::<Vec<_>>()
    };
    lab.wait(|| !shared_frames("a").is_empty() && !shared_frames("b").is_empty());

    assert_eq!(probe(a).unwrap()["unavailable"], true);
    let reply = probe(b).unwrap();
    assert_eq!(reply["config"], original);
    assert_eq!(reply["ready"], json!(["a", "b"]));

    let incumbent = lab.records("b");
    assert_eq!(
        incumbent
            .iter()
            .filter(|event| event["event"] == "prepared")
            .count(),
        1
    );
    let frames: Vec<_> = incumbent
        .iter()
        .filter(|event| event["event"] == "frame")
        .collect();
    assert!(
        frames
            .iter()
            .all(|event| event["session_id"] == original["session_id"])
    );
    assert!(frames.windows(2).all(|pair| {
        let gap = pair[1]["oracle"].as_f64().unwrap() - pair[0]["oracle"].as_f64().unwrap();
        gap < 0.25
    }));

    // Both peers were already rendering independently. Changing the session
    // must not rebuild the joining decoder or interrupt its dispatch loop.
    let joining = lab.records("a");
    assert_eq!(
        joining.iter().filter(|r| r["event"] == "prepared").count(),
        1
    );
    let local = joining
        .iter()
        .rev()
        .find(|r| r["event"] == "frame" && r["mode"] == "local")
        .unwrap();
    let joined = &shared_frames("a")[0];
    assert_ne!(local["session_id"], joined["session_id"]);
    assert!(joined["oracle"].as_f64().unwrap() - local["oracle"].as_f64().unwrap() < 0.25);
    assert_eq!(joined["session_id"], original["session_id"]);
    assert!(joined["absolute_frame"].as_i64().unwrap() >= 90);
    let scheduled =
        original["start"].as_f64().unwrap() + joined["absolute_frame"].as_f64().unwrap() / 30.0;
    assert!((joined["scheduled"].as_f64().unwrap() - scheduled).abs() < 1e-6);
    assert!((joined["oracle"].as_f64().unwrap() - scheduled).abs() < 0.1);
    assert_eq!(joined["dropped"], 0);
}

#[test]
fn first_online_coordinates_then_quorum_recovers_and_fences_an_isolated_leader() {
    let mut lab = Lab::new();
    let sockets = ["a", "b", "c"].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b, c] = sockets
        .each_ref()
        .map(|listener| listener.local_addr().unwrap());
    fs::write(
        lab.dir.join("cluster.json"),
        json!({"peers": {
            "a": format!("localhost:{}", a.port()),
            "b": format!("localhost:{}", b.port()),
            "c": c
        }, "lead": 0.2})
        .to_string(),
    )
    .unwrap();
    drop(sockets);

    // Start b first to distinguish arrival order from member or address order.
    let first = lab.elected_player("b");
    lab.wait(|| probe(b).is_some_and(|reply| reply["unavailable"] == true));
    lab.wait(|| {
        lab.records("b").iter().any(|event| {
            event["event"] == "frame" && event["mode"] == "local" && event["loop"] == 1
        })
    });
    assert_eq!(probe(b).unwrap()["unavailable"], true);
    let players = [lab.elected_player("a"), lab.elected_player("c")];
    lab.wait(|| probe(b).is_some_and(|reply| reply["config"]["start"].is_number()));
    let original = probe(b).unwrap()["config"]["session_id"].clone();
    assert_eq!(probe(a).unwrap()["unavailable"], true);
    assert_eq!(probe(c).unwrap()["unavailable"], true);
    let joined = |name, id: &Value| {
        lab.records(name)
            .iter()
            .any(|event| event["event"] == "prepared" && event["config"]["session_id"] == *id)
    };
    lab.wait(|| joined("a", &original) && joined("b", &original) && joined("c", &original));
    lab.stop(first);

    let replacement = || {
        [a, c].into_iter().find_map(|address| {
            let reply = probe(address)?;
            let id = reply["config"]["session_id"].clone();
            (reply["config"]["start"].is_number() && id != original).then_some((address, id))
        })
    };
    lab.wait(|| replacement().is_some());
    let (leader, id) = replacement().unwrap();
    lab.wait(|| {
        ["a", "c"].into_iter().all(|name| {
            lab.records(name)
                .iter()
                .any(|event| event["event"] == "frame" && event["session_id"] == id)
        })
    });
    let restarted = lab.elected_player("b");
    lab.wait(|| {
        lab.records("b")
            .iter()
            .any(|event| event["event"] == "frame" && event["session_id"] == id)
    });
    assert_eq!(probe(b).unwrap()["unavailable"], true);
    assert_eq!(probe(leader).unwrap()["config"]["session_id"], id);

    lab.stop(restarted);
    lab.stop(players[usize::from(leader == a)]);
    lab.wait(|| probe(leader).is_some_and(|reply| reply["unavailable"] == true));
    let survivor = if leader == a { "a" } else { "c" };
    lab.wait(|| {
        let events = lab.records(survivor);
        events
            .iter()
            .skip_while(|event| event["session_id"] != id)
            .any(|event| event["event"] == "frame" && event["mode"] == "local")
    });
    assert_eq!(probe(leader).unwrap()["unavailable"], true);
}

#[test]
fn unresolved_hostnames_allow_solo_playback() {
    let mut lab = Lab::new();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    fs::write(
        lab.dir.join("cluster.json"),
        json!({"peers": {
            "a": format!("self.invalid:{port}"),
            "b": format!("offline.invalid:{port}")
        }})
        .to_string(),
    )
    .unwrap();
    drop(socket);
    lab.elected_player("a");
    lab.wait(|| {
        lab.records("a")
            .iter()
            .any(|event| event["event"] == "frame" && event["mode"] == "local")
    });
}
impl Drop for Lab {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn player_restart_joins_existing_timeline_and_coordinator_restart_recovers() {
    let mut lab = Lab::new();
    // Players can boot before the coordinator exists.
    lab.player("a");
    let b = lab.player("b");
    thread::sleep(Duration::from_millis(200));
    let server = lab.coordinator("0");
    lab.wait(|| lab.records("b").iter().any(|v| v["event"] == "health"));
    let original = lab
        .records("b")
        .into_iter()
        .find(|v| v["event"] == "prepared")
        .unwrap()["config"]
        .clone();
    thread::sleep(Duration::from_millis(400));
    lab.stop(b);
    lab.player("b");
    lab.wait(|| {
        lab.records("b")
            .iter()
            .filter(|v| v["event"] == "health")
            .count()
            >= 2
    });
    let records = lab.records("b");
    let joined = records
        .iter()
        .rev()
        .find(|v| v["event"] == "health")
        .unwrap();
    assert_eq!(joined["session_id"], original["session_id"]);
    assert!(joined["absolute_frame"].as_i64().unwrap() >= 10);
    assert_eq!(joined["dropped"], 0);
    // During outage the existing processes remain alive on their last mapping.
    lab.stop(server);
    thread::sleep(Duration::from_millis(1200));
    assert!(lab.children[0].try_wait().unwrap().is_none());
    lab.coordinator("0");
    lab.wait(|| {
        ["a", "b"].iter().all(|node| {
            lab.records(node)
                .iter()
                .any(|v| v["event"] == "health" && v["session_id"] != original["session_id"])
        })
    });
}

#[test]
fn finite_sessions_renew_without_process_respawn() {
    let mut lab = Lab::new();
    lab.coordinator("0.6");
    let a = lab.player("a");
    let b = lab.player("b");
    lab.wait(|| {
        ["a", "b"].iter().all(|node| {
            lab.records(node)
                .iter()
                .filter(|v| v["event"] == "health")
                .count()
                >= 2
        })
    });
    let sessions: Vec<_> = lab
        .records("a")
        .into_iter()
        .filter(|v| v["event"] == "prepared")
        .collect();
    assert_ne!(
        sessions[0]["config"]["session_id"],
        sessions[1]["config"]["session_id"]
    );
    assert!(lab.children[a].try_wait().unwrap().is_none());
    assert!(lab.children[b].try_wait().unwrap().is_none());
}

#[test]
fn expired_clock_holdover_ends_old_session_and_keeps_retrying() {
    let mut lab = Lab::new();
    let server = lab.coordinator("0");
    let address = lab.address.clone();
    let path = lab.dir.join("a.jsonl");
    let a = lab.spawn(&[
        "player",
        "--node",
        "a",
        "--coordinator",
        &address,
        "--continuous",
        "--holdover-timeout",
        "0.4",
        "--output",
        path.to_str().unwrap(),
    ]);
    lab.player("b");
    lab.wait(|| lab.records("a").iter().any(|v| v["event"] == "health"));
    lab.stop(server);
    lab.wait(|| {
        lab.records("a").iter().any(|v| {
            v["event"] == "error" && v["error"].as_str().unwrap().contains("holdover expired")
        })
    });
    assert!(lab.children[a].try_wait().unwrap().is_none());
}

#[test]
fn pair_preserves_timeline_when_leader_then_follower_leave() {
    let mut lab = Lab::new();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets.each_ref().map(|s| s.local_addr().unwrap());
    fs::write(
        lab.dir.join("cluster.json"),
        json!({"peers":{"a":a,"b":b}}).to_string(),
    )
    .unwrap();
    drop(sockets);
    let mut peer = lab.elected_player("b");
    lab.wait(|| {
        lab.records("b").iter().any(|r| {
            r["absolute_frame"]
                .as_i64()
                .is_some_and(|frame| frame >= 30)
        })
    });
    let id = lab.records("b")[0]["config"]["session_id"].clone();
    lab.elected_player("a");
    let playing = |lab: &Lab, node: &str, mode: &str| {
        lab.records(node)
            .iter()
            .rev()
            .find(|r| r["event"] == "frame")
            .is_some_and(|r| r["mode"] == mode && r["session_id"] == id)
    };
    lab.wait(|| playing(&lab, "a", "shared") && playing(&lab, "b", "shared"));
    assert_eq!(probe(b).unwrap()["config"]["session_id"], id);
    let begin = lab.records("a").len() - 1;
    for _ in 0..2 {
        lab.stop(peer);
        lab.wait(|| playing(&lab, "a", "local"));
        assert_eq!(probe(a).unwrap()["unavailable"], true);
        fs::remove_file(lab.dir.join("b.jsonl")).unwrap();
        peer = lab.elected_player("b");
        lab.wait(|| playing(&lab, "a", "shared") && playing(&lab, "b", "shared"));
        assert_eq!(probe(a).unwrap()["config"]["session_id"], id);
    }
    let events = lab.records("a");
    let frames: Vec<_> = events[begin..]
        .iter()
        .filter(|r| r["event"] == "frame")
        .collect();
    assert!(
        events[begin..]
            .iter()
            .all(|r| r["event"] == "frame" && r["session_id"] == id)
    );
    for pair in frames.windows(2) {
        assert!(
            pair[1]["absolute_frame"].as_i64().unwrap()
                > pair[0]["absolute_frame"].as_i64().unwrap()
        );
        assert!(pair[1]["oracle"].as_f64().unwrap() - pair[0]["oracle"].as_f64().unwrap() < 0.25);
    }
}
