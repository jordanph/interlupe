use std::{
    fs,
    net::TcpListener,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use video_sync::dashboard::{Command as Action, Status, query, seek_group};
struct Players(Vec<Child>, std::path::PathBuf);
impl Drop for Players {
    fn drop(&mut self) {
        for p in &mut self.0 {
            let _ = p.kill();
            let _ = p.wait();
        }
        let _ = fs::remove_dir_all(&self.1);
    }
}
#[test]
fn managed_player() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root).unwrap();
    let mut players = Players(vec![], root.clone());
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let key = "ad".repeat(32);
    fs::write(root.join("key"), &key).unwrap();
    fs::write(root.join("cluster"),serde_json::json!({"peers":{"left":addr.to_string()},"fps":30,"duration":0,"frames":90,"lead":0.15}).to_string()).unwrap();
    players.0.push(
        Command::new(env!("CARGO_BIN_EXE_video-sync"))
            .current_dir(&root)
            .args([
                "player",
                "--node",
                "left",
                "--cluster",
                "cluster",
                "--election-state",
                "vote",
                "--dashboard-listen",
                &endpoint,
                "--dashboard-key",
                "key",
                "--output",
                "log",
                "--continuous",
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let send = |cmd, s: &Status| query(&endpoint, "left", &key, cmd, s);
    let wait = |rev| {
        let end = Instant::now() + Duration::from_secs(12);
        loop {
            if let Ok(s) = send(Action::Status, &Status::default())
                && s.shared
                && !s.pending
                && s.revision == rev
                && s.position.frame >= 0
            {
                return s;
            }
            assert!(
                Instant::now() < end,
                "revision {rev}: {:?}",
                fs::read_to_string(root.join("log"))
            );
            thread::sleep(Duration::from_millis(100));
        }
    };
    let s = wait(0);
    assert!(query(&endpoint, "left", &"ab".repeat(32), Action::Pause, &s).is_err());
    send(Action::Pause, &s).unwrap();
    assert!(send(Action::Play, &s).is_err());
    let paused = wait(1);
    assert!(paused.position.paused);
    thread::sleep(Duration::from_millis(400));
    assert_eq!(paused.position, wait(1).position);
    send(Action::Seek(89), &paused).unwrap();
    let sought = wait(2);
    assert_eq!(sought.position.frame, 89);
    send(Action::Play, &sought).unwrap();
    let playing = wait(3);
    assert!(!playing.position.paused);
    send(Action::Mute(true), &playing).unwrap();
    let muted = wait(4);
    assert!(muted.position.muted);
    let group = [(endpoint.clone(), "left".to_owned())];
    let resumed = seek_group(&group, &key, &muted, 89).unwrap();
    assert!(resumed.position.muted && !resumed.position.paused);
    assert!(resumed.position.frame >= 89);
    assert_eq!(resumed.dropped, muted.dropped);
    send(Action::Restart, &resumed).unwrap();
    assert!(wait(resumed.revision + 1).position.frame < 30);
}

#[test]
fn pair_retains_paused_position_when_leader_reboots() {
    run_pair(false);
}

#[test]
fn majority_without_third_renderer_cannot_pause() {
    run_pair(true);
}

fn run_pair(missing_third: bool) {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root).unwrap();
    let mut players = Players(vec![], root.clone());
    let sockets = (0..5)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect::<Vec<_>>();
    let addr = sockets
        .iter()
        .map(|s| s.local_addr().unwrap().to_string())
        .collect::<Vec<_>>();
    let key = "cd".repeat(32);
    fs::write(root.join("key"), &key).unwrap();
    let mut peers = serde_json::json!({"left":addr[0],"right":addr[1]});
    if missing_third {
        peers["third"] = addr[4].clone().into();
    }
    let cluster = serde_json::json!({"peers":peers,"fps":30,"duration":0,"frames":90,"lead":0.15});
    fs::write(root.join("cluster"), cluster.to_string()).unwrap();
    let names = ["left", "right"];
    drop(sockets);
    let launch = |i: usize| {
        Command::new(env!("CARGO_BIN_EXE_video-sync"))
            .current_dir(&root)
            .args([
                "player",
                "--node",
                names[i],
                "--cluster",
                "cluster",
                "--election-state",
                &format!("vote{i}"),
                "--dashboard-listen",
                &addr[2 + i],
                "--dashboard-key",
                "key",
                "--output",
                &format!("log{i}"),
                "--continuous",
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let get = |i: usize, cmd, s: &Status| query(&addr[2 + i], names[i], &key, cmd, s);
    let wait = |rev| {
        let end = Instant::now() + Duration::from_secs(22);
        let mut latest = [Status::default(), Status::default()];
        loop {
            for (i, s) in latest.iter_mut().enumerate() {
                *s = get(i, Action::Status, &Status::default()).unwrap_or_default();
            }
            if latest.iter().all(|s| {
                s.leader.is_some()
                    && s.shared
                    && !s.pending
                    && s.revision == rev
                    && s.position.frame >= 0
            }) && latest[0].leader == latest[1].leader
                && latest[0].session == latest[1].session
            {
                return latest;
            }
            assert!(Instant::now() < end, "revision {rev}: {latest:?}");
            thread::sleep(Duration::from_millis(100));
        }
    };
    players.0.push(launch(0));
    players.0.push(launch(1));
    let initial = wait(0);
    let leader = usize::from(initial[0].leader.as_deref() == Some("right"));
    assert!(get(1 - leader, Action::Pause, &initial[1 - leader]).is_err());
    if missing_third {
        let error = get(leader, Action::Pause, &initial[leader]).unwrap_err();
        assert!(
            error.to_string().contains("Not all players agreed"),
            "{error}"
        );
        // Even a client with an outdated player list cannot bypass the
        // leader's requirement that all configured renderers pause first.
        let peers = [
            (addr[2].clone(), "left".into()),
            (addr[3].clone(), "right".into()),
        ];
        let err = seek_group(&peers, &key, &initial[leader], 45).unwrap_err();
        assert!(format!("{err:#}").contains("Not all players agreed"));
        thread::sleep(Duration::from_millis(1400));
        let still_playing = wait(0);
        for i in 0..2 {
            assert!(!still_playing[i].position.paused);
            assert!(still_playing[i].position.frame > initial[i].position.frame);
        }
        return;
    }
    get(leader, Action::Pause, &initial[leader]).unwrap();
    let paused = wait(1);
    assert!(paused[0].position.paused);
    assert_eq!(paused[0].position, paused[1].position);
    players.0[leader].kill().unwrap();
    players.0[leader].wait().unwrap();
    thread::sleep(Duration::from_secs(2));
    players.0[leader] = launch(leader);
    let recovered = wait(1);
    for s in &recovered {
        assert_eq!(s.position, paused[0].position);
    }
    let group = [
        (addr[2].clone(), "left".into()),
        (addr[3].clone(), "right".into()),
    ];
    let sought = seek_group(&group, &key, &recovered[0], 0).unwrap();
    assert!(sought.position.paused);
    assert_eq!(sought.position.frame, 0);
    let same = seek_group(&group, &key, &sought, 0).unwrap();
    assert_eq!(same.revision, sought.revision);
    let leader = usize::from(recovered[0].leader.as_deref() == Some("right"));
    get(leader, Action::Play, &sought).unwrap();
    let playing = wait(sought.revision + 1);
    let resumed = seek_group(&group, &key, &playing[leader], 89).unwrap();
    for (s, before) in wait(resumed.revision).iter().zip(playing) {
        assert!(!s.position.paused);
        assert!(s.position.frame >= 89);
        assert_eq!(s.dropped, before.dropped);
    }
}
