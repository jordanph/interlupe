//! Real TCP/process tests: no video hardware required.
use serde_json::Value;
use std::{
    fs,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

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
