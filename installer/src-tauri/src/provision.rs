use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use uuid::Uuid;
use video_sync::{clock::monotonic, media};

use crate::image::{self, Base, Ext4};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    base_image: PathBuf,
    destination: PathBuf,
    players: Vec<Player>,
    wifi: Option<Wifi>,
}

#[derive(Deserialize)]
struct Player {
    name: String,
    video: PathBuf,
}

#[derive(Deserialize)]
struct Wifi {
    country: String,
    ssid: String,
    password: String,
    hidden: bool,
}

#[derive(Serialize)]
pub struct Clip {
    fps: u32,
    frames: u32,
    width: u32,
    height: u32,
}

#[derive(Serialize)]
pub struct ExportResult {
    directory: PathBuf,
    frames: u32,
    fps: u32,
    images: Vec<ExportedImage>,
}

#[derive(Serialize)]
struct ExportedImage {
    name: String,
    hostname: String,
    filename: String,
    bytes: u64,
    sha256: String,
}

pub fn inspect_clip(path: &Path) -> Result<Clip> {
    ensure!(path.is_file(), "select a local MP4 file");
    let ffprobe = image::find_tool("ffprobe", "brew install ffmpeg")?;
    inspect(&ffprobe, path)
}

fn inspect(ffprobe: &Path, path: &Path) -> Result<Clip> {
    let media = media::inspect_zero2w(ffprobe, path, monotonic() + 2400.0)?;
    Ok(Clip {
        fps: media.fps,
        frames: media.frames,
        width: media.width,
        height: media.height,
    })
}

impl Wifi {
    fn config(&self) -> Result<String> {
        let country = self.country.trim().to_ascii_uppercase();
        ensure!(
            country.len() == 2 && country.bytes().all(|byte| byte.is_ascii_uppercase()),
            "enter a two-letter Wi-Fi country code, such as AU"
        );
        ensure!(
            (1..=32).contains(&self.ssid.len()),
            "Wi-Fi name must be 1–32 bytes"
        );
        let key = if self.password.len() == 64
            && self.password.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            self.password.to_ascii_lowercase()
        } else {
            ensure!(
                (8..=63).contains(&self.password.len()),
                "WPA2 requires an 8–63 byte password or a 64-digit hex key"
            );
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

fn valid_name(name: &str) -> bool {
    (1..=50).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

pub fn export(request: ExportRequest, progress: impl Fn(String)) -> Result<ExportResult> {
    ensure!(
        (1..=16).contains(&request.players.len()),
        "choose 1–16 players"
    );
    ensure!(
        request.wifi.is_some() || request.players.len() == 1,
        "configure Wi-Fi for a multi-player installation"
    );
    let wifi = request.wifi.as_ref().map(Wifi::config).transpose()?;
    let mut names = BTreeSet::new();
    for player in &request.players {
        ensure!(
            valid_name(&player.name),
            "use 1–50 lowercase letters, digits or internal hyphens for each player name"
        );
        ensure!(names.insert(&player.name), "player names must be unique");
        ensure!(
            player.video.is_file(),
            "choose a local MP4 for {}",
            player.name
        );
    }
    ensure!(request.destination.is_dir(), "choose an export folder");
    let ffprobe = image::find_tool("ffprobe", "brew install ffmpeg")?;
    let ext4 = Ext4::find()?;
    progress("Checking the Zero 2 W base image…".into());
    let mut base = Base::open(&request.base_image)?;

    let id = Uuid::new_v4().simple().to_string();
    let suffix = &id[..12];
    let peers: BTreeMap<_, _> = request
        .players
        .iter()
        .map(|player| {
            (
                player.name.as_str(),
                format!("{}-{suffix}.local:9401", player.name),
            )
        })
        .collect();
    let staging = tempfile::Builder::new()
        .prefix(".video-sync-")
        .tempdir_in(&request.destination)
        .context("create a temporary export folder")?;
    let workspace = tempfile::tempdir_in(staging.path())?;

    let mut frames = None;
    for player in &request.players {
        progress(format!("Checking every frame for {}…", player.name));
        let content = workspace.path().join(&player.name);
        fs::create_dir_all(content.join("media"))?;
        // Validate the exact bytes that will go on the card.
        let video = content.join("media/loop.mp4");
        fs::copy(&player.video, &video)
            .with_context(|| format!("copy the video for {}", player.name))?;
        fs::set_permissions(&video, PermissionsExt::from_mode(0o644))?;
        let clip = inspect(&ffprobe, &video)
            .with_context(|| format!("check the video for {}", player.name))?;
        let expected = *frames.get_or_insert(clip.frames);
        ensure!(
            clip.frames == expected,
            "{} has {} frames, but {} has {expected}. Export clips with the same frame count.",
            player.name,
            clip.frames,
            request.players[0].name
        );
    }

    let frames = frames.context("missing player clips")?;
    let cluster = serde_json::to_vec_pretty(&serde_json::json!({
        "peers": peers,
        "fps": 30,
        "frames": frames,
        "duration": 0,
        "lead": 3
    }))?;
    let mut images = Vec::new();
    for player in &request.players {
        progress(format!("Creating the SD image for {}…", player.name));
        let content = workspace.path().join(&player.name);
        let hostname = format!("{}-{suffix}", player.name);
        fs::write(content.join("cluster.json"), &cluster)?;
        fs::write(content.join("node"), format!("{}\n", player.name))?;
        fs::write(content.join("hostname"), format!("{hostname}\n"))?;
        if let Some(config) = &wifi {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(content.join("wpa_supplicant.conf"))?
                .write_all(config.as_bytes())?;
        }
        let video_size = fs::metadata(content.join("media/loop.mp4"))?.len();
        let data = ext4
            .format(&content, video_size, workspace.path())
            .with_context(|| format!("build the data partition for {}", player.name))?;
        let filename = format!("{hostname}.img");
        let path = staging.path().join(&filename);
        let bytes = base
            .write(data.as_file(), &path)
            .with_context(|| format!("assemble the SD image for {}", player.name))?;
        images.push(ExportedImage {
            name: player.name.clone(),
            hostname: format!("{hostname}.local"),
            filename,
            bytes,
            sha256: image::sha256(&File::open(path)?)?,
        });
    }

    workspace.close()?;
    let mut checksums = File::create(staging.path().join("SHA256SUMS"))?;
    for image in &images {
        writeln!(checksums, "{}  {}", image.sha256, image.filename)?;
    }
    checksums.sync_all()?;
    let directory = request.destination.join(format!("video-sync-{suffix}"));
    ensure!(!directory.exists(), "export folder already exists");
    fs::rename(staging.path(), &directory).context("publish the completed images")?;
    Ok(ExportResult {
        directory,
        frames,
        fps: 30,
        images,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{self, Read, Seek, SeekFrom},
        process::Command,
    };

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

    // Uses the repository's generated media fixtures and a real Buildroot base.
    #[test]
    #[ignore = "requires generated media, an installer base, ffprobe, and e2fsprogs"]
    fn exports_and_inspects_two_bootable_images() -> Result<()> {
        let test_base = std::env::var_os("VIDEO_SYNC_TEST_BASE")
            .context("set VIDEO_SYNC_TEST_BASE to the rebuilt sdcard.img")?;
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media");
        let destination = tempfile::tempdir()?;
        let players = ["a", "b"]
            .map(|id| Player {
                name: format!("video-{id}"),
                video: media.join(format!("player-{id}.mp4")),
            })
            .into_iter()
            .collect();
        let result = export(
            ExportRequest {
                base_image: test_base.into(),
                destination: destination.path().into(),
                wifi: Some(Wifi {
                    country: "AU".into(),
                    ssid: "IEEE".into(),
                    password: "password".into(),
                    hidden: false,
                }),
                players,
            },
            |_| {},
        )?;

        assert_eq!(
            (result.frames, result.fps, result.images.len()),
            (90, 30, 2)
        );
        let debugfs = image::find_tool("debugfs", "brew install e2fsprogs")?;
        let mut configs = Vec::new();
        for (index, exported) in result.images.iter().enumerate() {
            let path = result.directory.join(&exported.filename);
            assert_eq!(fs::metadata(&path)?.len(), exported.bytes);
            assert_eq!(image::sha256(&File::open(&path)?)?, exported.sha256);
            let mut image = File::open(&path)?;
            let mut mbr = [0; 512];
            image.read_exact(&mut mbr)?;
            let start = u32::from_le_bytes(mbr[486..490].try_into()?) as u64 * 512;
            let length = u32::from_le_bytes(mbr[490..494].try_into()?) as u64 * 512;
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
            assert_eq!(
                String::from_utf8(inspect_inode("cat /hostname")?)?.trim(),
                exported.hostname.trim_end_matches(".local")
            );
            let wifi = String::from_utf8(inspect_inode("stat /wpa_supplicant.conf")?)?;
            assert!(wifi.contains("Mode:  0600"), "{wifi}");
            assert!(
                wifi.split_whitespace()
                    .collect::<Vec<_>>()
                    .windows(4)
                    .any(|fields| fields == ["User:", "0", "Group:", "0"]),
                "{wifi}"
            );
            let id = ["a", "b"][index];
            data.write_all(&inspect_inode("cat /media/loop.mp4")?)?;
            data.rewind()?;
            assert_eq!(
                image::sha256(&data)?,
                image::sha256(&File::open(media.join(format!("player-{id}.mp4")))?)?
            );
            let cluster: serde_json::Value =
                serde_json::from_slice(&inspect_inode("cat /cluster.json")?)?;
            assert_eq!(
                cluster["peers"][&exported.name],
                format!("{}:9401", exported.hostname)
            );
            configs.push(cluster);
        }
        assert_eq!(configs[0], configs[1]);
        assert!(result.directory.join("SHA256SUMS").is_file());
        Ok(())
    }
}
