use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use video_sync::rate::FrameRate;

use anyhow::{Context, Result, ensure};
use pbkdf2::pbkdf2_hmac;
use sha1::Sha1;
use uuid::Uuid;
use video_sync::{clock::monotonic, media};

use crate::image::{self, Base, Board, Ext4};
use crate::installations::{Credentials, Installation, Member, Setup};

pub struct DashboardRequest {
    pub name: String,
    pub previous: Option<Installation>,
}

fn random_key() -> Result<String> {
    let mut bytes = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| anyhow::anyhow!("Unable to generate installation key"))?;
    Ok(hex::encode(bytes))
}

fn dashboard_identity(
    previous: Option<(&Installation, Credentials)>,
    private: bool,
) -> Result<(String, Credentials)> {
    let (id, mut credentials) = match previous {
        Some((item, credentials)) => (item.id.clone(), credentials),
        None => (
            new_suffix(),
            Credentials {
                key: random_key()?,
                wifi: None,
            },
        ),
    };
    if !private {
        credentials.wifi = None;
    } else if credentials.wifi.is_none() {
        credentials.wifi = Some(random_key()?);
    }
    Ok((id, credentials))
}

fn new_suffix() -> String {
    Uuid::new_v4().simple().to_string()[..12].to_owned()
}

pub struct ExportRequest {
    pub dashboard: Option<DashboardRequest>,
    pub base_images: BTreeMap<Board, image::Source>,
    pub players: Vec<Player>,
    pub network: Network,
    pub developer: Option<Developer>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Developer {
    pub key: PathBuf,
    pub verbose: bool,
    pub persistent: bool,
}

fn public_key(path: &Path) -> Result<String> {
    let message = "Choose one OpenSSH public key (.pub), without options.";
    let mut bytes = Vec::new();
    use std::io::Read;
    File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    let input = std::str::from_utf8(&bytes).context(message)?;
    ensure!(bytes.len() <= 16384 && input.lines().count() == 1, message);
    let mut parts = input.split_ascii_whitespace();
    let kind = parts.next().context(message)?;
    let data = parts.next().context(message)?;
    ensure!(
        matches!(
            kind,
            "ssh-ed25519"
                | "ssh-rsa"
                | "ecdsa-sha2-nistp256"
                | "ecdsa-sha2-nistp384"
                | "ecdsa-sha2-nistp521"
                | "sk-ssh-ed25519@openssh.com"
                | "sk-ecdsa-sha2-nistp256@openssh.com"
        ),
        message
    );
    let key = format!("{kind} {data}\n");
    let mut tmp = tempfile::NamedTempFile::new()?;
    tmp.write_all(key.as_bytes())?;
    ensure!(
        std::process::Command::new("/usr/bin/ssh-keygen")
            .arg("-lf")
            .arg(tmp.path())
            .output()?
            .status
            .success(),
        message
    );
    Ok(key)
}

pub enum Network {
    Offline,
    Ethernet,
    Wifi(Wifi),
    Private { country: String },
}

pub struct Player {
    pub name: String,
    pub board: Board,
    pub video: Clip,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Wifi {
    pub country: String,
    pub ssid: String,
    pub password: String,
    pub hidden: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub(crate) path: PathBuf,
    sha256: String,
    pub fps: FrameRate,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
}

pub struct ExportResult {
    pub access: Option<Access>,
    pub directory: PathBuf,
    pub frames: u32,
    pub fps: FrameRate,
    pub images: Vec<ExportedImage>,
}

#[derive(Clone)]
pub struct ExportedImage {
    pub name: String,
    pub board: Board,
    pub hostname: Option<String>,
    pub filename: String,
    pub bytes: u64,
    pub sha256: String,
}

pub fn inspect_clip(
    path: &Path,
    report: impl FnMut(media::FrameScanProgress) + Send + 'static,
) -> Result<Clip> {
    ensure!(path.is_file(), "select a local MP4 file");
    let ffprobe = image::find_tool("ffprobe", "brew install ffmpeg")?;
    let sha256 = image::sha256(&File::open(path)?)?;
    let media = media::inspect_zero2w_with_progress(&ffprobe, path, monotonic() + 2400.0, report)?;
    ensure!(
        image::sha256(&File::open(path)?)? == sha256,
        "video changed during validation. Choose it again"
    );
    Ok(Clip {
        path: path.to_owned(),
        sha256,
        fps: media.fps,
        frames: media.frames,
        width: media.width,
        height: media.height,
    })
}

impl Clip {
    fn copy_to(&self, destination: &Path) -> Result<()> {
        fs::copy(&self.path, destination)?;
        ensure!(
            image::sha256(&File::open(destination)?)? == self.sha256,
            "video changed since validation. Choose it again in Players"
        );
        fs::set_permissions(destination, PermissionsExt::from_mode(0o644))?;
        Ok(())
    }
}

pub fn validate_country(country: &str) -> Result<()> {
    let country = country.trim();
    ensure!(
        country.len() == 2 && country.bytes().all(|byte| byte.is_ascii_alphabetic()),
        "enter a two-letter Wi-Fi country code, such as AU"
    );
    Ok(())
}

impl Wifi {
    pub fn validate(&self) -> Result<()> {
        validate_country(&self.country)?;
        ensure!(
            (1..=32).contains(&self.ssid.len()),
            "Wi-Fi name must be 1–32 bytes"
        );
        ensure!(
            (8..=63).contains(&self.password.len()) || self.has_hex_key(),
            "WPA2 requires an 8–63 byte password or a 64-digit hex key"
        );
        Ok(())
    }

    fn has_hex_key(&self) -> bool {
        self.password.len() == 64 && self.password.bytes().all(|byte| byte.is_ascii_hexdigit())
    }

    fn config(&self) -> Result<String> {
        self.validate()?;
        let country = self.country.trim().to_ascii_uppercase();
        let key = if self.has_hex_key() {
            self.password.to_ascii_lowercase()
        } else {
            let mut key = [0; 32];
            pbkdf2_hmac::<Sha1>(
                self.password.as_bytes(),
                self.ssid.as_bytes(),
                4096,
                &mut key,
            );
            hex(&key)
        };
        Ok(format!(
            "country={country}\nnetwork={{\n    ssid={}\n    scan_ssid={}\n    proto=RSN\n    key_mgmt=WPA-PSK\n    psk={key}\n}}\n",
            hex(self.ssid.as_bytes()),
            u8::from(self.hidden)
        ))
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").expect("writing to a String");
    }
    result
}

pub fn valid_name(name: &str) -> bool {
    (1..=50).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Access {
    pub hosts: Vec<String>,
    pub private_wifi: Option<(String, String)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Batch {
    editing: bool,
    dashboard: Option<(Installation, Credentials)>,
    pub access: Option<Access>,
    developer: Option<(String, String)>,
    pub images: Vec<PlannedImage>,
    suffix: String,
    cluster: Vec<u8>,
    wifi: Option<String>,
    private: Option<String>,
    ethernet: bool,
    fps: FrameRate,
    frames: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PlannedImage {
    pub name: String,
    pub board: Board,
    pub hostname: Option<String>,
    pub filename: String,
    pub bytes: u64,
    rank: usize,
    pub(crate) base: image::Source,
    pub(crate) video: Clip,
}

// Private Wi-Fi assigns 10.42.0.<rank>. Management DHCP starts at .200.
pub const PRIVATE_PLAYER_ADDRESSES: usize = 199;

pub fn prepare(
    request: ExportRequest,
    progress: &impl Fn(String),
) -> Result<(Batch, BTreeMap<Board, Base>)> {
    ensure!(!request.players.is_empty(), "choose at least one player");
    let offline = matches!(request.network, Network::Offline);
    let previous = request.dashboard.as_ref().and_then(|d| d.previous.as_ref());
    let identity = if request.dashboard.is_some() {
        let existing = previous
            .map(|item| item.credentials().map(|c| (item, c)))
            .transpose()?;
        Some(dashboard_identity(
            existing,
            matches!(request.network, Network::Private { .. }),
        )?)
    } else {
        None
    };
    let setup = Setup {
        videos: request
            .players
            .iter()
            .map(|p| p.video.path.clone())
            .collect(),
        country: match &request.network {
            Network::Private { country } => country.clone(),
            Network::Wifi(w) => w.country.clone(),
            _ => String::new(),
        },
        hidden: matches!(&request.network, Network::Wifi(w) if w.hidden),
        local_image: request
            .base_images
            .values()
            .find_map(|source| match source {
                image::Source::Local(path) => Some(path.clone()),
                _ => None,
            }),
        developer: request.developer.clone(),
    };
    let developer = request
        .developer
        .map(|options| -> Result<_> {
            ensure!(!offline, "Choose Ethernet or Wi-Fi for SSH.");
            let mut flags = "ssh\n".to_string();
            if options.verbose {
                flags.push_str("verbose\n");
            }
            if options.persistent {
                flags.push_str("persistent\n");
            }
            Ok((public_key(&options.key)?, flags))
        })
        .transpose()?;
    let ethernet = matches!(request.network, Network::Ethernet);
    ensure!(
        !offline || request.players.len() == 1,
        "choose Wi-Fi or Ethernet for multiple players"
    );
    let private = if let Network::Private { country } = &request.network {
        validate_country(country)?;
        ensure!(
            request.players.len() >= 2,
            "private Wi-Fi requires multiple players"
        );
        ensure!(
            request.players.len() <= PRIVATE_PLAYER_ADDRESSES,
            "Private Wi-Fi has only {PRIVATE_PLAYER_ADDRESSES} player addresses. Use an existing Wi-Fi network or Ethernet."
        );
        let key = match &identity {
            Some((_, c)) => c.wifi.clone().context("Missing private Wi-Fi key")?,
            None => random_key()?,
        };
        Some(format!("{} {key}", country.trim().to_ascii_uppercase()))
    } else {
        None
    };
    let wifi = match &request.network {
        Network::Wifi(wifi) => Some(wifi.config()?),
        _ => None,
    };
    let first_player = &request.players[0];
    let frames = first_player.video.frames;
    let fps = first_player.video.fps;
    let mut names = BTreeSet::new();
    for player in &request.players {
        ensure!(
            valid_name(&player.name),
            "use 1–50 lowercase letters, digits or internal hyphens for each player name"
        );
        ensure!(names.insert(&player.name), "player names must be unique");
        ensure!(
            player.video.path.is_file(),
            "choose a local MP4 for {}",
            player.name
        );
        ensure!(
            player.video.fps == fps,
            "{} uses {} fps. All videos must match {} at {fps} fps.",
            player.name,
            player.video.fps,
            first_player.name
        );
        ensure!(
            player.video.frames == frames,
            "{} has {} frames, but {} has {frames}. Export clips with the same frame count.",
            player.name,
            player.video.frames,
            first_player.name
        );
    }
    Ext4::find()?;
    let boards: BTreeSet<_> = request.players.iter().map(|player| player.board).collect();
    let mut bases = BTreeMap::new();
    for board in boards {
        let source = request
            .base_images
            .get(&board)
            .with_context(|| format!("choose a base image for {}", board.label()))?;
        progress(format!("Checking the {} base image…", board.label()));
        let mut base = source
            .open(board)
            .with_context(|| format!("check {} base image", board.label()))?;
        ensure!(
            request.dashboard.is_none() || base.supports_dashboard()?,
            "Dashboard requires newer player software. Choose a dashboard-compatible image or turn off Save to Dashboard on Review."
        );
        ensure!(
            fps == FrameRate::THIRTY || base.supports_rates()?,
            "This player image only supports 30 fps. Choose a newer image for {fps} fps."
        );
        ensure!(
            !ethernet || base.supports_ethernet()?,
            "rebuild the {} base image for Ethernet support",
            board.label()
        );
        ensure!(
            private.is_none() || base.supports_private()?,
            "choose a newer {} base image with private Wi-Fi support",
            board.label()
        );
        ensure!(
            developer.is_none() || base.supports_developer()?,
            "Rebuild the {} base image for Developer Mode.",
            board.label()
        );
        bases.insert(board, base);
    }

    let suffix = identity
        .as_ref()
        .map_or_else(new_suffix, |(id, _)| id.clone());
    let peers: BTreeMap<_, _> = request
        .players
        .iter()
        .map(|player| {
            (
                player.name.as_str(),
                if request.players.len() == 1 {
                    "127.0.0.1:9401".to_owned()
                } else {
                    format!("{}-{suffix}.local:9401", player.name)
                },
            )
        })
        .collect();
    let cluster = serde_json::to_vec_pretty(&serde_json::json!({
        "peers": peers,
        "fps": fps,
        "frames": frames,
        "duration": 0,
        "lead": 3
    }))?;
    let mut images = Vec::new();
    for player in request.players {
        let hostname = format!("{}-{suffix}", player.name);
        let bytes = bases[&player.board]
            .image_size(Ext4::size(fs::metadata(&player.video.path)?.len())?)?;
        images.push(PlannedImage {
            rank: images.len() + 1,
            name: player.name,
            board: player.board,
            hostname: (!offline).then(|| format!("{hostname}.local")),
            filename: format!("{hostname}-{}.img", player.board.slug()),
            bytes,
            video: player.video,
            base: request.base_images[&player.board].clone(),
        });
    }
    let access = developer.as_ref().map(|_| Access {
        hosts: images
            .iter()
            .map(|player| {
                if private.is_some() {
                    format!("10.42.0.{}", player.rank)
                } else {
                    player.hostname.clone().expect("networked developer player")
                }
            })
            .collect(),
        private_wifi: private.as_ref().map(|config| {
            (
                format!("vs-{suffix}-"),
                config.split_whitespace().last().unwrap().to_owned(),
            )
        }),
    });
    let dashboard = if let (Some(d), Some((_, credentials))) = (&request.dashboard, identity) {
        ensure!(!offline, "Dashboard requires a network");
        let name = &d.name;
        let install = Installation {
            setup: Some(setup),
            id: suffix.clone(),
            name: if name.trim().is_empty() {
                format!("Installation {suffix}")
            } else {
                name.trim().into()
            },
            network: match &request.network {
                Network::Wifi(w) => format!("Wi-Fi · {}", w.ssid),
                Network::Private { .. } => "Private Wi-Fi".into(),
                _ => "Ethernet".into(),
            },
            private: private.is_some(),
            players: images
                .iter()
                .map(|p| Member {
                    name: p.name.clone(),
                    video: p
                        .video
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    board: p.board.label().into(),
                })
                .collect(),
            frames,
            fps: f64::from(fps),
            created: previous.map_or_else(crate::installations::now, |i| i.created),
            seen: previous.map_or(0, |i| i.seen),
        };
        Some((install, credentials))
    } else {
        None
    };
    Ok((
        Batch {
            editing: previous.is_some(),
            dashboard,
            developer,
            access,
            images,
            cluster,
            private,
            wifi,
            ethernet,
            frames,
            fps,
            suffix,
        },
        bases,
    ))
}

impl Batch {
    pub fn installation(&self) -> Option<&Installation> {
        self.dashboard.as_ref().map(|(install, _)| install)
    }
    pub fn save_dashboard(&self) -> Result<()> {
        if let Some((install, credentials)) = &self.dashboard {
            install.store(credentials, self.editing)?;
            if self.editing {
                for i in 0..16 {
                    if let Some(path) = install.preview(i) {
                        let _ = fs::remove_file(path);
                    }
                }
            }
            for (i, p) in self.images.iter().enumerate() {
                install.thumbnail(i, &p.video.path);
            }
        }
        Ok(())
    }

    fn data(
        &self,
        player: &PlannedImage,
        workspace: &tempfile::TempDir,
        progress: &impl Fn(String),
    ) -> Result<File> {
        progress(format!("Copying the video for {}…", player.name));
        let content = workspace.path().join(&player.name);
        fs::create_dir_all(content.join("media"))?;
        player.video.copy_to(&content.join("media/loop.mp4"))?;
        progress(format!("Building the data partition for {}…", player.name));
        let hostname = format!("{}-{}", player.name, self.suffix);
        if let Some((_, credentials)) = &self.dashboard {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(content.join("dashboard.key"))?
                .write_all(credentials.key.as_bytes())?;
        }
        fs::write(content.join("cluster.json"), &self.cluster)?;
        fs::write(content.join("node"), format!("{}\n", player.name))?;
        fs::write(content.join("hostname"), format!("{hostname}\n"))?;
        if let Some((key, flags)) = &self.developer {
            for (file, value) in [("authorized_keys", key), ("developer", flags)] {
                let path = content.join(file);
                fs::write(&path, value)?;
                fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
            }
        }
        if self.ethernet {
            File::create(content.join("ethernet"))?;
        }
        let credential = if let Some(private) = &self.private {
            let mut hosts = File::create(content.join("hosts"))?;
            for peer in &self.images {
                writeln!(
                    hosts,
                    "10.42.0.{} {}-{}.local",
                    peer.rank, peer.name, self.suffix
                )?;
            }
            let config = format!(
                "{} {} {} {private}\n",
                player.rank,
                self.images.len(),
                self.suffix
            );
            Some(("private-wifi", config))
        } else {
            self.wifi
                .clone()
                .map(|config| ("wpa_supplicant.conf", config))
        };
        if let Some((file, config)) = credential {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(content.join(file))?
                .write_all(config.as_bytes())?;
        }
        let video_size = fs::metadata(content.join("media/loop.mp4"))?.len();
        let data = Ext4::find()?
            .format(&content, video_size, workspace.path())
            .with_context(|| format!("build the data partition for {}", player.name))?;
        Ok(data.into_file())
    }

    pub fn card_source(&self, index: usize, progress: &impl Fn(String)) -> Result<(Base, File)> {
        let player = &self.images[index];
        progress("Checking base image…".into());
        let mut base = player.base.open(player.board)?;
        ensure!(
            self.dashboard.is_none() || base.supports_dashboard()?,
            "Base no longer supports Dashboard"
        );
        ensure!(
            !self.ethernet || base.supports_ethernet()?,
            "Base no longer supports Ethernet"
        );
        ensure!(
            self.private.is_none() || base.supports_private()?,
            "Base no longer supports private Wi-Fi"
        );
        let workspace = tempfile::tempdir()?;
        let data = self.data(player, &workspace, progress)?;
        ensure!(
            base.image_size(data.metadata()?.len())? == player.bytes,
            "Image size changed. Review setup again."
        );
        Ok((base, data))
    }
}

pub fn export(
    request: ExportRequest,
    destination: &Path,
    progress: impl Fn(String),
) -> Result<(ExportResult, Batch)> {
    ensure!(destination.is_dir(), "choose an export folder");
    let (mut batch, mut bases) = prepare(request, &progress)?;
    let suffix = &batch.suffix;
    let frames = batch.frames;
    let staging = tempfile::Builder::new()
        .prefix(".video-sync-")
        .tempdir_in(destination)
        .context("create a temporary export folder")?;
    let mut images = vec![];
    for player in &batch.images {
        let workspace = tempfile::tempdir_in(staging.path())?;
        let data = batch.data(player, &workspace, &progress)?;
        progress(format!("Saving the image for {}…", player.name));
        let path = staging.path().join(&player.filename);
        let bytes = bases
            .get_mut(&player.board)
            .context("missing verified base image")?
            .write(&data, &path)
            .with_context(|| format!("assemble the SD image for {}", player.name))?;
        images.push(ExportedImage {
            name: player.name.clone(),
            board: player.board,
            hostname: player.hostname.clone(),
            filename: player.filename.clone(),
            bytes,
            sha256: image::sha256(&File::open(path)?)?,
        });
    }
    let mut checksums = File::create(staging.path().join("SHA256SUMS"))?;
    for image in &images {
        writeln!(checksums, "{}  {}", image.sha256, image.filename)?;
    }
    checksums.sync_all()?;
    let directory = if batch.editing {
        destination.join(format!("interlupe-{suffix}-{}", new_suffix()))
    } else {
        destination.join(format!("interlupe-{suffix}"))
    };
    ensure!(!directory.exists(), "export folder already exists");
    fs::rename(staging.path(), &directory).context("publish the completed images")?;
    Ok((
        ExportResult {
            access: batch.access.take(),
            directory,
            frames,
            fps: batch.fps,
            images,
        },
        batch,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{self, Read, Seek, SeekFrom},
        process::Command,
    };

    #[test]
    fn replay_preserves_addresses_and_keys_across_reflashes() -> Result<()> {
        let (id, original) = dashboard_identity(None, true)?;
        let item: Installation = serde_json::from_value(serde_json::json!({
            "id": id, "name":"Gallery", "network":"Private Wi-Fi", "private":true,
            "players":[{"name":"left","video":"a.mp4","board":"Pi"}],
            "frames":90,"fps":30,"created":123
        }))?;
        assert!(item.setup.is_none());
        let (replayed, same) = dashboard_identity(Some((&item, original.clone())), true)?;
        assert_eq!(id, replayed);
        assert_eq!(original.wifi, same.wifi);
        assert!(same.wifi.is_some());
        assert_eq!(original.key, same.key);
        let (_, wired) = dashboard_identity(Some((&item, same)), false)?;
        assert!(wired.wifi.is_none());
        let (_, private) = dashboard_identity(Some((&item, wired)), true)?;
        assert_eq!(private.key, original.key);
        assert_ne!(private.wifi, original.wifi);
        assert_ne!(dashboard_identity(None, true)?.0, id);
        Ok(())
    }

    #[test]
    fn wpa2_configuration_uses_the_standard_derived_key() {
        let config = Wifi {
            country: "us".into(),
            ssid: "IEEE".into(),
            password: "password".into(),
            hidden: true,
        }
        .config()
        .unwrap();
        assert!(config.contains("country=US\n"));
        assert!(config.contains("ssid=49454545\n"));
        assert!(config.contains("scan_ssid=1\n"));
        assert!(
            config
                .contains("psk=f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e\n")
        );
        assert!(!config.contains("password"));
    }

    #[test]
    fn player_names_fit_in_dns_after_adding_the_suffix() {
        assert!(valid_name("video-a"));
        assert!(valid_name(&"a".repeat(50)));
        assert!(!valid_name(&"a".repeat(51)));
        assert!(!valid_name("-video"));
        assert!(!valid_name("video.local"));
        assert!(!valid_name("../video"));
    }

    #[test]
    #[ignore = "requires VIDEO_SYNC_TEST_BASE, VIDEO_SYNC_RATE_CLIPS, ffprobe and ext4 tools"]
    fn provision_all_rates() -> Result<()> {
        let clips = fixture_base("VIDEO_SYNC_RATE_CLIPS")?;
        let base = image::Source::Local(fixture_base("VIDEO_SYNC_TEST_BASE")?);
        for (stem, fps) in ["24000", "24", "25", "30000", "30"]
            .into_iter()
            .zip(FrameRate::SUPPORTED)
        {
            let video = inspect_clip(&clips.join(format!("{stem}.mp4")), |_| {})?;
            assert_eq!(video.fps, fps);
            let request = ExportRequest {
                dashboard: None,
                players: vec![Player {
                    name: "screen".into(),
                    board: Board::Zero2w,
                    video,
                }],
                base_images: BTreeMap::from([(Board::Zero2w, base.clone())]),
                network: Network::Offline,
                developer: None,
            };
            let (batch, _) = prepare(request, &|_| {})?;
            let config: serde_json::Value = serde_json::from_slice(&batch.cluster)?;
            assert_eq!(config["fps"], serde_json::json!(fps));
            assert_eq!(config["frames"], 120);
            let workspace = tempfile::tempdir()?;
            batch.data(&batch.images[0], &workspace, &|_| {})?;
            assert_eq!(
                fs::read(workspace.path().join("screen/cluster.json"))?,
                batch.cluster
            );
        }
        Ok(())
    }

    #[test]
    fn reject_equal_counts_at_different_rates_before_export() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let player = |name: &str, fps: &str| Player {
            name: name.into(),
            board: Board::Zero2w,
            video: Clip {
                path: file.path().into(),
                sha256: String::new(),
                fps: fps.parse().unwrap(),
                frames: 120,
                width: 1920,
                height: 1080,
            },
        };
        let request = ExportRequest {
            dashboard: None,
            players: vec![player("one", "24"), player("two", "24000/1001")],
            base_images: BTreeMap::new(),
            developer: None,
            network: Network::Ethernet,
        };
        let err = prepare(request, &|_| {}).err().unwrap();
        assert!(err.to_string().contains("23.976 fps"));
    }

    #[test]
    fn copy_rejects_a_video_changed_since_validation() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("source.mp4");
        let destination = folder.path().join("loop.mp4");
        fs::write(&path, b"original")?;
        let clip = Clip {
            sha256: image::sha256(&File::open(&path)?)?,
            path,
            fps: FrameRate::THIRTY,
            frames: 90,
            width: 1280,
            height: 720,
        };
        clip.copy_to(&destination)?;
        assert_eq!(fs::read(&destination)?, b"original");

        fs::write(&clip.path, b"modified")?;
        let error = clip
            .copy_to(&destination)
            .expect_err("changed video must be selected again");
        assert!(
            error.to_string().contains("changed since validation"),
            "{error:#}"
        );
        Ok(())
    }

    #[test]
    fn private_country_is_a_single_code() {
        assert!(validate_country(" au ").is_ok());
        for invalid in ["", "A1", "AU\nssid=x", "A", "USA"] {
            assert!(validate_country(invalid).is_err());
        }
    }

    #[test]
    #[ignore = "requires generated media, a private Wi-Fi base, ffprobe, and e2fsprogs"]
    fn exports_private_pair() -> Result<()> {
        verify_exports(
            BTreeMap::from([(Board::Zero2w, fixture_base("VIDEO_SYNC_TEST_BASE")?)]),
            &[Board::Zero2w; 2],
            Network::Private {
                country: "au".into(),
            },
        )
    }

    // Uses the repository's generated media fixtures and a real Buildroot base.
    #[test]
    #[ignore = "requires generated media, an installer base, ffprobe, and e2fsprogs"]
    fn exports_and_inspects_two_bootable_images() -> Result<()> {
        let zero = fixture_base("VIDEO_SYNC_TEST_BASE")?;
        verify_exports(
            BTreeMap::from([(Board::Zero2w, zero)]),
            &[Board::Zero2w; 2],
            test_wifi(),
        )
    }

    #[test]
    #[ignore = "requires generated media, an installer base, ffprobe, and e2fsprogs"]
    fn exports_an_offline_player() -> Result<()> {
        let zero = fixture_base("VIDEO_SYNC_TEST_BASE")?;
        verify_exports(
            BTreeMap::from([(Board::Zero2w, zero)]),
            &[Board::Zero2w],
            Network::Offline,
        )
    }

    #[test]
    #[ignore = "requires generated media, an installer base, ffprobe, and e2fsprogs"]
    fn exports_an_ethernet_cluster() -> Result<()> {
        verify_exports(
            BTreeMap::from([(Board::Zero2w, fixture_base("VIDEO_SYNC_TEST_BASE")?)]),
            &[Board::Zero2w; 2],
            Network::Ethernet,
        )
    }

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINBFVRZ6QKrHJoiAABIMgldKfxAvYvh+t/+Ckjm6EWtT";

    #[test]
    fn strip_comments_and_reject_private_keys_options_and_extra_lines() -> Result<()> {
        let tmp = tempfile::NamedTempFile::new()?;
        fs::write(tmp.path(), format!("{KEY} local@example.org\n"))?;
        assert_eq!(public_key(tmp.path())?, format!("{KEY}\n"));
        for invalid in [
            "-----BEGIN OPENSSH PRIVATE KEY-----".into(),
            "ssh-ed25519 abc".into(),
            format!("restrict {KEY}"),
            format!("{KEY}\n{KEY}"),
        ] {
            fs::write(tmp.path(), invalid)?;
            assert!(public_key(tmp.path()).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires developer base, media and image tools"]
    fn exports_single_developer() -> Result<()> {
        verify_exports(
            BTreeMap::from([(Board::Zero2w, fixture_base("VIDEO_SYNC_TEST_BASE")?)]),
            &[Board::Zero2w],
            Network::Ethernet,
        )
    }

    #[test]
    #[ignore = "requires dashboard base image and bundled tools"]
    fn dashboard_private_provisioning() -> Result<()> {
        let base = fixture_base("VIDEO_SYNC_TEST_BASE")?;
        let video = inspect_clip(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/player-a.mp4"),
            |_| {},
        )?;
        let req = ExportRequest {
            dashboard: Some(DashboardRequest {
                name: "Gallery".into(),
                previous: None,
            }),
            developer: None,
            base_images: BTreeMap::from([(Board::Zero2w, image::Source::Local(base))]),
            network: Network::Private {
                country: "AU".into(),
            },
            players: ["left", "right"]
                .map(|name| Player {
                    name: name.into(),
                    board: Board::Zero2w,
                    video: video.clone(),
                })
                .into_iter()
                .collect(),
        };
        let (batch, _) = prepare(req, &|_| {})?;
        let (install, credentials) = batch.dashboard.as_ref().unwrap();
        assert_eq!(install.address(1), "10.42.0.2:9402");
        assert_eq!(install.name, "Gallery");
        assert!(credentials.wifi.is_some());
        assert_ne!(credentials.wifi.as_ref().unwrap(), &credentials.key);
        let workspace = tempfile::tempdir()?;
        for p in &batch.images {
            let _data = batch.data(p, &workspace, &|_| {})?;
            let content = workspace.path().join(&p.name);
            assert_eq!(
                fs::read_to_string(content.join("dashboard.key"))?,
                credentials.key
            );
            assert!(!content.join("developer").exists());
            assert!(!fs::read_to_string(content.join("cluster.json"))?.contains(&credentials.key));
        }
        Ok(())
    }

    fn fixture_base(variable: &str) -> Result<PathBuf> {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .with_context(|| format!("set {variable} to the matching sdcard.img"))
    }

    fn test_wifi() -> Network {
        Network::Wifi(Wifi {
            country: "AU".into(),
            ssid: "IEEE".into(),
            password: "password".into(),
            hidden: false,
        })
    }

    fn verify_exports(
        base_images: BTreeMap<Board, PathBuf>,
        boards: &[Board],
        network: Network,
    ) -> Result<()> {
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media");
        let destination = tempfile::tempdir()?;
        let players = ["a", "b"]
            .into_iter()
            .zip(boards.iter().copied())
            .map(|(id, board)| {
                let (report, progress) = std::sync::mpsc::channel();
                let video = inspect_clip(&media.join(format!("player-{id}.mp4")), move |scan| {
                    report.send(scan).expect("receive scan progress");
                })?;
                let updates: Vec<_> = progress.into_iter().collect();
                assert_eq!(updates.first().unwrap().frames_scanned, 0);
                assert_eq!(updates.last().unwrap().frames_scanned, 90);
                assert!(updates.iter().all(|scan| scan.indexed_frames == Some(90)));
                assert!(
                    updates
                        .windows(2)
                        .all(|pair| pair[0].frames_scanned < pair[1].frames_scanned)
                );
                Ok(Player {
                    name: format!("video-{id}"),
                    board,
                    video,
                })
            })
            .collect::<Result<_>>()?;
        let private = matches!(network, Network::Private { .. });
        let wifi = matches!(network, Network::Wifi(_));
        let ethernet = matches!(network, Network::Ethernet);
        let key = tempfile::NamedTempFile::new()?;
        fs::write(key.path(), KEY)?;
        let developer = private || ethernet;
        let (result, _) = export(
            ExportRequest {
                dashboard: None,
                developer: developer.then(|| Developer {
                    key: key.path().into(),
                    verbose: true,
                    persistent: true,
                }),
                base_images: base_images
                    .into_iter()
                    .map(|(board, path)| (board, image::Source::Local(path)))
                    .collect(),
                network,
                players,
            },
            destination.path(),
            |_| {},
        )?;

        assert_eq!(
            (result.frames, result.fps, result.images.len()),
            (90, FrameRate::THIRTY, boards.len())
        );
        let debugfs = image::find_tool("debugfs", "brew install e2fsprogs")?;
        let mut configs = Vec::new();
        let mut credentials = Vec::new();
        for (index, exported) in result.images.iter().enumerate() {
            let path = result.directory.join(&exported.filename);
            assert_eq!(fs::metadata(&path)?.len(), exported.bytes);
            assert_eq!(image::sha256(&File::open(&path)?)?, exported.sha256);
            let mut image = File::open(&path)?;
            let mut mbr = [0; 512];
            image.read_exact(&mut mbr)?;
            assert_eq!(exported.board, boards[index]);
            assert_eq!(mbr[440..444], boards[index].disk_signature().to_le_bytes());
            assert!(
                exported
                    .filename
                    .ends_with(&format!("-{}.img", boards[index].slug()))
            );
            let offset = if mbr[498] == 0x83 { 502 } else { 486 };
            let start = u32::from_le_bytes(mbr[offset..offset + 4].try_into()?) as u64 * 512;
            let length = u32::from_le_bytes(mbr[offset + 4..offset + 8].try_into()?) as u64 * 512;
            assert!(
                length < 512 * 1024 * 1024,
                "fixture should fit below the old minimum"
            );
            assert_eq!(start + length, exported.bytes);
            image.seek(SeekFrom::Start(start))?;
            let mut data = tempfile::tempfile_in(destination.path())?;
            let mut partition = tempfile::NamedTempFile::new_in(destination.path())?;
            assert_eq!(io::copy(&mut image.take(length), &mut partition)?, length);
            let inspect_inode = |command: &str| -> Result<Vec<u8>> {
                let output = Command::new(&debugfs)
                    .args(["-R", command])
                    .arg(partition.path())
                    .output()?;
                ensure!(
                    output.status.success(),
                    "debugfs failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(output.stdout)
            };
            assert_eq!(
                String::from_utf8(inspect_inode("cat /node")?)?.trim(),
                exported.name
            );
            let hostname = String::from_utf8(inspect_inode("cat /hostname")?)?;
            assert_matches_network_files(&inspect_inode, wifi, ethernet, private)?;
            let files = String::from_utf8(inspect_inode("ls -p /")?)?;
            assert_eq!(files.contains("/authorized_keys/"), developer);
            assert_eq!(files.contains("/developer/"), developer);
            assert_eq!(result.access.is_some(), developer);
            if developer {
                assert_eq!(
                    inspect_inode("cat /authorized_keys")?,
                    format!("{KEY}\n").as_bytes()
                );
                assert_eq!(
                    inspect_inode("cat /developer")?,
                    b"ssh\nverbose\npersistent\n"
                );
                assert!(files.contains("/100644/0/0/authorized_keys/"), "{files}");
            }
            if private {
                let access = result.access.as_ref().unwrap();
                assert_eq!(access.hosts, ["10.42.0.1", "10.42.0.2"]);
                let config = String::from_utf8(inspect_inode("cat /private-wifi")?)?;
                let fields: Vec<_> = config.split_whitespace().collect();
                assert_eq!(fields.len(), 5);
                assert_eq!(fields[0].parse::<usize>()?, index + 1);
                assert_eq!(fields[1], "2");
                assert_eq!(fields[3], "AU");
                assert_eq!(hex::decode(fields[4])?.len(), 32);
                let suffix = fields[2];
                assert_eq!(suffix.len(), 12);
                assert_eq!(hostname.trim(), format!("{}-{suffix}", exported.name));
                assert_eq!(
                    String::from_utf8(inspect_inode("cat /hosts")?)?,
                    format!("10.42.0.1 video-a-{suffix}.local\n10.42.0.2 video-b-{suffix}.local\n")
                );
                credentials.push(fields[1..].join(" "));
            }
            let id = ["a", "b"][index];
            data.write_all(&inspect_inode("cat /media/loop.mp4")?)?;
            data.rewind()?;
            assert_eq!(
                image::sha256(&data)?,
                image::sha256(&File::open(media.join(format!("player-{id}.mp4")))?)?
            );
            let cluster: serde_json::Value =
                serde_json::from_slice(&inspect_inode("cat /cluster.json")?)?;
            let peer = if wifi || ethernet || private {
                let hostname = format!("{}.local", hostname.trim());
                assert_eq!(exported.hostname.as_deref(), Some(hostname.as_str()));
                if boards.len() == 1 {
                    "127.0.0.1:9401".to_string()
                } else {
                    format!("{hostname}:9401")
                }
            } else {
                assert!(exported.hostname.is_none());
                "127.0.0.1:9401".to_owned()
            };
            assert_eq!(cluster["peers"][&exported.name], peer);
            configs.push(cluster);
        }
        assert!(credentials.windows(2).all(|pair| pair[0] == pair[1]));
        assert!(configs.iter().all(|config| config == &configs[0]));
        assert!(result.directory.join("SHA256SUMS").is_file());
        Ok(())
    }

    fn assert_matches_network_files(
        inspect_inode: &impl Fn(&str) -> Result<Vec<u8>>,
        wifi: bool,
        ethernet: bool,
        private: bool,
    ) -> Result<()> {
        let files = String::from_utf8(inspect_inode("ls -p /")?)?;
        assert_eq!(files.contains("/ethernet/"), ethernet, "{files}");
        assert_eq!(files.contains("/wpa_supplicant.conf/"), wifi, "{files}");
        assert_eq!(files.contains("/private-wifi/"), private);
        assert_eq!(files.contains("/hosts/"), private);
        if wifi || private {
            let config = String::from_utf8(inspect_inode(if private {
                "stat /private-wifi"
            } else {
                "stat /wpa_supplicant.conf"
            })?)?;
            assert!(config.contains("Mode:  0600"), "{config}");
            assert!(
                config
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .windows(4)
                    .any(|fields| fields == ["User:", "0", "Group:", "0"]),
                "{config}"
            );
        }
        Ok(())
    }
}
