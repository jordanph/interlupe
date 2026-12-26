//! Stage all players first. No player is committed until the entire installation
//! is reporting healthy playback in the same session on the requested version.
use crate::{downloads, image::Board, installations::Installation};
use anyhow::{Context, Result, ensure};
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
    fn healthy(&self, version: &str, kind: Kind) -> bool {
        let mut session = None;
        for i in 0..self.item.players.len() {
            let Ok(s) = self.status(i) else { return false };
            if (kind == Kind::System && s.system_version.as_deref() != Some(version))
                || s.version != version
                || !s.shared
                || s.pending
                || s.fault.is_some()
                || s.hdmi.as_deref() == Some("disconnected")
                || session.as_ref().is_some_and(|id| id != &s.session)
            {
                return false;
            }
            session = Some(s.session);
        }
        session.is_some()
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
pub fn install(
    item: &Installation,
    p: &Package,
    kind: Kind,
    progress: impl Fn(String),
) -> Result<()> {
    let group = Group {
        item,
        key: item.credentials()?.key,
        id: uuid::Uuid::new_v4().to_string(),
    };
    let target = Version::parse(&p.version)?;
    let release = p.envelope.check(&p.public)?;
    let mut ids = vec![];
    progress("Checking all players…".into());
    for (i, m) in item.players.iter().enumerate() {
        let info = group.request(i, Op::Check, &[])?;
        let status = group.status(i)?;
        ensure!(
            !info.trial
                && !status.pending
                && status.shared
                && status.fault.is_none()
                && status.version == info.version,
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
            |op, bytes| group.request(i, op, bytes),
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
    for i in 0..item.players.len() {
        let s = group.status(i)?;
        ensure!(
            s.shared && !s.pending && s.fault.is_none(),
            "Player unavailable. Nothing was activated."
        );
    }
    let result = (|| -> Result<()> {
        progress("Restarting all updated players…".into());
        group.together(&ids, Op::Activate)?;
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
                group.together(&ids, Op::Confirm)?;
                return Ok(());
            }
        }
        anyhow::bail!("Playback did not recover on every player")
    })();
    if let Err(e) = result {
        progress("Requesting rollback…".into());
        let rollback = group.together(&ids, Op::Rollback);
        if rollback.is_err() {
            return Err(e.context("Some players were unreachable. Unconfirmed trials expire automatically. Check all versions after reconnection."));
        }
        return Err(
            e.context("Rollback requested on all updated players. Check versions after reboot.")
        );
    }
    Ok(())
}
