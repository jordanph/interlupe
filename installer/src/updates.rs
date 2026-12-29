//! Stage all players first. No player is committed until the entire installation
//! is reporting healthy playback in the same session on the requested version.
use crate::{downloads, image::Board, installations::Installation};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, NaiveDateTime, NaiveTime, TimeZone};
use semver::Version;
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use video_sync::{
    dashboard::{self, Command, Status},
    ota::{self, Envelope, Info, Kind, Op},
};

#[derive(Clone)]
pub struct Package {
    pub version: String,
    image: PathBuf,
    envelope: Envelope,
    public: Vec<u8>,
}
pub fn prepare(local: Option<PathBuf>, progress: impl Fn(String)) -> Result<Package> {
    let public = hex::decode(
        option_env!("VIDEO_SYNC_IMAGE_PUBLIC_KEY")
            .context("Build the installer with the update public key")?,
    )?;
    let (manifest, image) = if let Some(path) = local {
        let image = path.with_file_name("sdcard.img");
        (path, image)
    } else {
        let selected = downloads::prepare(&[Board::Zero2w], progress)?;
        let path = downloads::cache_dir()?
            .join(selected.version)
            .join("release.json");
        (path, selected.sources[&Board::Zero2w].path().to_owned())
    };
    ensure!(image.is_file(), "Keep sdcard.img beside release.json");
    ensure!(
        manifest.metadata()?.len() <= 24000,
        "Oversized release file"
    );
    let envelope: Envelope = serde_json::from_slice(&fs::read(manifest)?)?;
    let version = envelope.check(&public)?.version;
    Ok(Package {
        version,
        image,
        envelope,
        public,
    })
}

struct Group<'a> {
    item: &'a Installation,
    key: String,
    id: String,
}
impl Group<'_> {
    fn request(&self, i: usize, op: Op, data: &[u8]) -> Result<Info> {
        let host = self.item.address(i).replace(":9402", ":9403");
        let name = &self.item.players[i].name;
        ota::request(&host, name, &self.key, &self.id, op, data)
            .with_context(|| format!("{name} · Update service on port 9403"))
    }
    fn status(&self, i: usize) -> Result<Status> {
        dashboard::query(
            &self.item.address(i),
            &self.item.players[i].name,
            &self.key,
            Command::Status,
            &Status::default(),
        )
    }
    // A busy wireless link can temporarily interrupt the shared session,
    // especially just after staging. Keep the gate closed until it recovers.
    fn wait_for_shared(&self, progress: &impl Fn(String), transfer: bool) -> Result<Vec<Status>> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let samples = (0..self.item.players.len())
                .map(|i| self.status(i))
                .collect::<Result<Vec<_>>>();
            match samples {
                Ok(players) if ready(&players) && (!transfer || fresh_clocks(&players)) => {
                    return Ok(players);
                }
                Err(e) if Instant::now() >= deadline => {
                    return Err(e.context("Player unavailable. Nothing was activated."));
                }
                _ => {}
            }
            ensure!(
                Instant::now() < deadline,
                "Players did not recover shared playback. Nothing was activated."
            );
            progress(
                if transfer {
                    "Transfer paused while the players refresh their clocks…"
                } else {
                    "Waiting for every player to rejoin shared playback…"
                }
                .into(),
            );
            thread::sleep(Duration::from_secs(1));
        }
    }
    fn healthy(&self, version: &str, kind: Kind) -> bool {
        let mut samples = Vec::new();
        for i in 0..self.item.players.len() {
            let Ok(s) = self.status(i) else { return false };
            if (kind == Kind::System && s.system_version.as_deref() != Some(version))
                || s.version != version
            {
                return false;
            }
            samples.push(s);
        }
        ready(&samples)
    }
    fn together(&self, ids: &[usize], op: Op) -> Result<()> {
        thread::scope(|scope| {
            let jobs: Vec<_> = ids
                .iter()
                .map(|&i| {
                    let op = op.clone();
                    scope.spawn(move || self.request(i, op, &[]))
                })
                .collect();
            for job in jobs {
                job.join()
                    .map_err(|_| anyhow::anyhow!("Update worker failed"))??;
            }
            Ok(())
        })
    }
}
// Shared mode can last for a second without a clock update. Leave
// headroom for a new sample before starting another 4 MiB block.
fn fresh_clocks(players: &[Status]) -> bool {
    players.iter().all(|s| (0.0..=0.5).contains(&s.age))
}

fn ready(players: &[Status]) -> bool {
    players.first().is_some_and(|first| {
        !first.session.is_empty()
            && players.iter().all(|s| {
                s.shared
                    && s.session == first.session
                    && !s.pending
                    && s.fault.is_none()
                    && s.hdmi.as_deref() != Some("disconnected")
            })
    })
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub version: String,
    pub kind: Kind,
    installation: String,
    members: Vec<String>,
    id: String,
    ids: Vec<usize>,
    pub at: Option<i64>,
}

fn members(item: &Installation) -> Vec<String> {
    item.players.iter().map(|m| m.name.clone()).collect()
}

// Interpret wall time once on the scheduling Mac. The Pis do not need an RTC
// or internet access. Reject gaps and ambiguous times at DST transitions.
pub fn schedule_time(text: &str, now: DateTime<Local>) -> Result<i64> {
    let text = text.trim();
    let local = if let Ok(time) = NaiveTime::parse_from_str(text, "%H:%M") {
        let today = now.date_naive();
        let date = if time <= now.time() {
            today.succ_opt().context("Date out of range")?
        } else {
            today
        };
        date.and_time(time)
    } else {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
            .context("Use 24-hour time, e.g. 22:30 or YYYY-MM-DD 22:30.")?
    };
    let date = Local
        .from_local_datetime(&local)
        .single()
        .context("This time is skipped or repeated by a clock change. Choose another time.")?;
    ensure!(date > now, "Choose a future date and time.");
    Ok(date.timestamp())
}

pub fn display_time(at: i64) -> String {
    Local
        .timestamp_opt(at, 0)
        .single()
        .map(|x| x.format("%a %d %b %Y at %H:%M %Z").to_string())
        .unwrap_or_else(|| "Invalid date".into())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Timing {
    Waiting,
    Due,
    Missed,
}
pub fn timing(at: Option<i64>, now: i64) -> Timing {
    match at {
        Some(t) if now >= t.saturating_add(60) => Timing::Missed,
        Some(t) if now >= t => Timing::Due,
        _ => Timing::Waiting,
    }
}

impl Pending {
    pub fn action(&self) -> &'static str {
        match self.kind {
            Kind::Player => "Restart playback",
            Kind::System => "Reboot players",
        }
    }
    pub fn schedule(&self, item: &Installation, at: Option<i64>) -> Result<Self> {
        let mut next = Self::load(item)?.context("This update is no longer pending.")?;
        ensure!(
            next.id == self.id && next.at == self.at,
            "This update changed. Reopen the dashboard."
        );
        next.at = at;
        next.save()?;
        Ok(next)
    }
    pub fn due(&self, now: i64) -> Timing {
        timing(self.at, now)
    }

    fn path(id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid installation ID"
        );
        Ok(std::env::home_dir()
            .context("Missing home directory")?
            .join("Library/Application Support/Video Sync/Updates")
            .join(format!("{id}.json")))
    }
    pub fn load(item: &Installation) -> Result<Option<Self>> {
        let path = Self::path(&item.id)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        let job: Self = serde_json::from_slice(&fs::read(path)?)?;
        job.validate(item)?;
        Ok(Some(job))
    }
    fn validate(&self, item: &Installation) -> Result<()> {
        ensure!(
            self.installation == item.id
                && self.members == members(item)
                && !self.ids.is_empty()
                && self.ids.iter().all(|&i| i < item.players.len())
                && self.ids.windows(2).all(|p| p[0] < p[1]),
            "Player list changed. Prepare a new update."
        );
        Ok(())
    }
    fn save(&self) -> Result<()> {
        let path = Self::path(&self.installation)?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
    pub fn forget_installation(item: &Installation) -> Result<()> {
        let path = Self::path(&item.id)?;
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    pub fn discard(&self) -> Result<()> {
        let path = Self::path(&self.installation)?;
        if path.try_exists()? {
            let current: Self = serde_json::from_slice(&fs::read(&path)?)?;
            ensure!(
                current.id == self.id,
                "Another update has replaced this one"
            );
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

pub fn stage(
    item: &Installation,
    p: &Package,
    kind: Kind,
    progress: impl Fn(String),
) -> Result<Pending> {
    let group = Group {
        item,
        key: item.credentials()?.key,
        id: uuid::Uuid::new_v4().to_string(),
    };
    let target = Version::parse(&p.version)?;
    let release = p.envelope.check(&p.public)?;
    let mut ids = vec![];
    progress("Checking all players…".into());
    let statuses = group.wait_for_shared(&progress, true)?;
    for (i, m) in item.players.iter().enumerate() {
        let info = group.request(i, Op::Check, &[])?;
        let status = &statuses[i];
        ensure!(
            !info.trial && status.version == info.version,
            "{} is not ready. Wait for shared playback.",
            m.name
        );
        let v = Version::parse(&info.version)?;
        ensure!(v <= target, "{} already runs a newer release", m.name);
        ensure!(
            info.platform == release.platform(),
            "{} needs a new SD card image for this release.",
            m.name
        );
        if v < target
            || (kind == Kind::System && status.system_version.as_deref() != Some(&p.version))
        {
            ids.push(i);
        }
    }
    ensure!(!ids.is_empty(), "All players already run {}", p.version);
    for &i in &ids {
        let name = &item.players[i].name;
        progress(format!("Staging {} on {name}…", p.version));
        ota::transfer(
            &p.image,
            &p.envelope,
            &p.public,
            kind,
            |op, bytes| {
                if matches!(op, Op::Block(..)) {
                    group.wait_for_shared(&progress, true)?;
                }
                group.request(i, op, bytes)
            },
            |percent| {
                progress(if percent == 100 {
                    format!("Verifying {name}…")
                } else {
                    format!("Sending to {name} · {percent}%")
                })
            },
        )?;
    }
    group.together(&ids, Op::Ready)?;
    let pending = Pending {
        version: p.version.clone(),
        kind,
        installation: item.id.clone(),
        members: members(item),
        id: group.id,
        ids,
        at: None,
    };
    pending.save()?;
    Ok(pending)
}

pub fn activate(item: &Installation, p: &Pending, progress: impl Fn(String)) -> Result<()> {
    p.validate(item)?;
    let group = Group {
        item,
        key: item.credentials()?.key,
        id: p.id.clone(),
    };
    let ids = &p.ids;
    let kind = p.kind;
    progress("Checking all players before restart…".into());
    let statuses = group.wait_for_shared(&progress, false)?;
    for (i, s) in statuses.iter().enumerate() {
        if !ids.contains(&i) {
            ensure!(
                s.version == p.version
                    && (kind == Kind::Player || s.system_version.as_ref() == Some(&p.version)),
                "Player version changed. Prepare a new update."
            );
        }
    }
    group.together(ids, Op::Ready)?;
    ensure!(
        p.at.is_none() || p.due(Local::now().timestamp()) == Timing::Due,
        "The restart window passed. Choose a new time."
    );
    let result = (|| -> Result<()> {
        progress("Restarting all updated players…".into());
        group.together(ids, Op::Activate)?;
        progress("Waiting for synchronized playback on every screen…".into());
        let deadline = Instant::now() + Duration::from_secs(145);
        let mut consecutive = 0;
        while Instant::now() < deadline {
            thread::sleep(Duration::from_secs(2));
            if group.healthy(&p.version, kind) {
                consecutive += 1;
            } else {
                consecutive = 0;
            }
            if consecutive >= 3 {
                group.together(ids, Op::Confirm)?;
                return Ok(());
            }
        }
        anyhow::bail!("Playback did not recover on every player")
    })();
    if let Err(e) = result {
        progress("Requesting rollback…".into());
        let rollback = group.together(ids, Op::Rollback);
        if rollback.is_err() {
            return Err(e.context("Some players were unreachable. Unconfirmed trials expire automatically. Check all versions after reconnection."));
        }
        return Err(
            e.context("Rollback requested on all updated players. Check versions after reboot.")
        );
    }
    p.discard()
}

#[test]
fn update_gate_waits_for_the_whole_session() {
    let playing = Status {
        session: "gallery".into(),
        shared: true,
        ..Default::default()
    };
    assert!(!ready(&[]));
    let mut pair = [playing.clone(), playing.clone()];
    assert!(ready(&pair));
    assert!(fresh_clocks(&pair));
    pair[1].age = 0.6;
    assert!(!fresh_clocks(&pair));
    pair[1].age = 0.1;
    assert!(fresh_clocks(&pair));
    pair[0].shared = false;
    assert!(!ready(&pair));
    pair[0].shared = true;
    assert!(ready(&pair));
    for status in [
        Status {
            session: "other".into(),
            ..playing.clone()
        },
        Status {
            pending: true,
            ..playing.clone()
        },
        Status {
            fault: Some("decoder".into()),
            ..playing.clone()
        },
        Status {
            hdmi: Some("disconnected".into()),
            ..playing.clone()
        },
    ] {
        pair[1] = status;
        assert!(!ready(&pair));
    }
}

#[cfg(test)]
mod scheduled_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn time_only_rolls_to_tomorrow_but_explicit_past_is_rejected() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 28, 20, 30, 12)
            .single()
            .unwrap();
        let today = Local
            .with_ymd_and_hms(2026, 12, 28, 21, 0, 0)
            .single()
            .unwrap();
        let tomorrow = Local
            .with_ymd_and_hms(2026, 12, 29, 20, 30, 0)
            .single()
            .unwrap();
        assert_eq!(schedule_time(" 21:00 ", now).unwrap(), today.timestamp());
        assert_eq!(schedule_time("20:30", now).unwrap(), tomorrow.timestamp());
        assert_eq!(
            schedule_time("2026-12-29 20:30", now).unwrap(),
            tomorrow.timestamp()
        );
        for invalid in [
            "",
            "tonight",
            "24:15",
            "7:60",
            "2026-12-28 20:30",
            "2026-12-31 28:00",
        ] {
            assert!(schedule_time(invalid, now).is_err(), "{invalid}");
        }
    }

    #[test]
    fn missed_minute_never_triggers_late_reboot() {
        assert_eq!(timing(None, 121), Timing::Waiting);
        assert_eq!(timing(Some(120), 119), Timing::Waiting);
        assert_eq!(timing(Some(120), 120), Timing::Due);
        assert_eq!(timing(Some(120), 179), Timing::Due);
        assert_eq!(timing(Some(120), 180), Timing::Missed);
        assert_eq!(timing(Some(120), 3600), Timing::Missed);
    }

    #[test]
    fn persisted_job_is_bound_to_the_original_installation_and_player_order() -> Result<()> {
        let mut item: Installation = serde_json::from_value(serde_json::json!({
            "name":"Gallery","id":"abcde1234567","network":"Wi-Fi","private":false,
            "players":[{"name":"left","video":"a","board":"zero2w"},{"name":"right","video":"b","board":"zero2w"}],
            "frames":30,"fps":30.0,"created":1
        }))?;
        let p = Pending {
            version: "0.2.2".into(),
            kind: Kind::System,
            installation: item.id.clone(),
            members: members(&item),
            id: uuid::Uuid::new_v4().to_string(),
            ids: vec![0, 1],
            at: Some(123456),
        };
        let mut restored: Pending = serde_json::from_slice(&serde_json::to_vec(&p)?)?;
        assert_eq!(p, restored);
        restored.validate(&item)?;
        item.players.swap(0, 1);
        assert!(restored.validate(&item).is_err());
        item.players.swap(0, 1);
        for ids in [vec![], vec![0, 0], vec![1, 0], vec![2]] {
            restored.ids = ids;
            assert!(restored.validate(&item).is_err());
        }
        item.id = "123456789abc".into();
        assert!(p.validate(&item).is_err());
        assert!(Pending::path("../bad").is_err());
        Ok(())
    }
}
