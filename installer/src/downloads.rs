use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use flate2::read::GzDecoder;
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use tempfile::NamedTempFile;

use crate::image::{Base, Board, Source, sha256};

const MIB: u64 = 1 << 20;
const URL: Option<&str> = option_env!("VIDEO_SYNC_IMAGE_URL");
const KEY: Option<&str> = option_env!("VIDEO_SYNC_IMAGE_PUBLIC_KEY");

pub fn configured() -> bool {
    URL.is_some() && KEY.is_some()
}

pub struct Selection {
    pub sources: BTreeMap<Board, Source>,
    pub version: String,
    pub warning: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    manifest: String,
    signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    version: String,
    min_installer_version: String,
    provisioning_version: u32,
    boards: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    image_bytes: u64,
    download_bytes: u64,
    image_sha256: String,
    download_sha256: String,
}

fn verify(bytes: &[u8], key: &[u8]) -> Result<Manifest> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(
            envelope.manifest.as_bytes(),
            &hex::decode(envelope.signature)?,
        )
        .map_err(|_| anyhow::anyhow!("Invalid player software signature"))?;
    let release: Manifest = serde_json::from_str(&envelope.manifest)?;
    let version = Version::parse(&release.version)?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Expected a stable release"
    );
    ensure!(
        release.schema == 1
            && release.provisioning_version == 1
            && Version::parse(&release.min_installer_version)?
                <= Version::parse(env!("CARGO_PKG_VERSION"))?,
        "Update interlupe to use this software"
    );
    for board in Board::ALL {
        let asset = release
            .boards
            .get(board.slug())
            .context("Incomplete release")?;
        ensure!(
            (1..=2048 * MIB).contains(&asset.download_bytes)
                && (512..=4096 * MIB).contains(&asset.image_bytes)
                && [&asset.image_sha256, &asset.download_sha256]
                    .iter()
                    .all(|s| s.len() == 64 && hex::decode(s).is_ok()),
            "Invalid image metadata"
        );
    }
    Ok(release)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().unwrap())?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

fn curl() -> Command {
    let mut command = Command::new("/usr/bin/curl");
    command.args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--connect-timeout",
        "5",
    ]);
    command
}

struct Store {
    root: PathBuf,
    url: String,
    key: Vec<u8>,
}

pub fn cache_dir() -> Result<PathBuf> {
    Ok(std::env::home_dir()
        .context("Missing home directory")?
        .join("Library/Caches/Video Sync Installer/images"))
}

pub fn prepare(boards: &[Board], progress: impl Fn(String)) -> Result<Selection> {
    let url = URL.context("Image downloads are not configured")?;
    ensure!(url.starts_with("https://"), "Image hosting requires HTTPS");
    Store {
        root: cache_dir()?,
        url: url.trim_end_matches('/').to_owned(),
        key: hex::decode(KEY.context("Missing image public key")?)?,
    }
    .select(boards, &progress)
}

impl Store {
    fn latest(&self) -> Result<(Manifest, Vec<u8>)> {
        let response = curl()
            .args(["--max-time", "12", "--max-filesize", "65536"])
            .arg(format!("{}/stable.json", self.url))
            .output()?;
        ensure!(
            response.status.success(),
            "Could not check for updates. {}",
            String::from_utf8_lossy(&response.stderr).trim()
        );
        let manifest = verify(&response.stdout, &self.key)?;
        let latest = self.root.join("latest.json");
        if latest.exists() {
            let previous = fs::read(&latest)?;
            let old = verify(&previous, &self.key)?;
            ensure!(
                Version::parse(&manifest.version)? > Version::parse(&old.version)?
                    || previous == response.stdout,
                "Refused an older or changed software release"
            );
        }
        atomic_write(&latest, &response.stdout)?;
        Ok((manifest, response.stdout))
    }

    fn select(&self, boards: &[Board], progress: &dyn Fn(String)) -> Result<Selection> {
        fs::create_dir_all(&self.root)?;
        let lock = File::options()
            .create(true)
            .append(true)
            .open(self.root.join(".lock"))?;
        lock.try_lock()
            .context("Another installer is updating player software")?;
        let result = self.latest().and_then(|(release, bytes)| {
            let dir = self.root.join(&release.version);
            fs::create_dir_all(&dir)?;
            atomic_write(&dir.join("release.json"), &bytes)?;
            self.resolve(release, boards, true, progress)
        });
        let error = match result {
            Ok(ready) => return Ok(ready),
            Err(error) => error,
        };
        // A partially downloaded update must not displace a complete offline set.
        let mut versions: Vec<_> = fs::read_dir(&self.root)?
            .flatten()
            .filter_map(|entry| Version::parse(entry.file_name().to_str()?).ok())
            .collect();
        versions.sort_unstable();
        for version in versions.into_iter().rev() {
            let path = self.root.join(version.to_string()).join("release.json");
            if let Ok(bytes) = fs::read(path)
                && let Ok(release) = verify(&bytes, &self.key)
                && release.version == version.to_string()
                && let Ok(mut selection) = self.resolve(release, boards, false, progress)
            {
                selection.warning = Some(format!("Using saved software. {error:#}"));
                return Ok(selection);
            }
        }
        Err(error)
    }

    fn resolve(
        &self,
        release: Manifest,
        boards: &[Board],
        online: bool,
        progress: &dyn Fn(String),
    ) -> Result<Selection> {
        let mut sources = BTreeMap::new();
        for &board in boards {
            let slug = board.slug();
            let dir = self.root.join(&release.version).join(slug);
            let path = dir.join("sdcard.img");
            let asset = &release.boards[slug];
            progress(format!("Checking {} software…", board.label()));
            if !valid(&path, board, asset) {
                ensure!(online, "Missing cached software");
                fs::create_dir_all(&dir)?;
                let part = dir.join("download.part");
                let url = format!("{}/{}/{slug}.img.gz", self.url, release.version);
                download(&url, &part, asset, board, progress)?;
                progress(format!("Extracting and verifying {}…", board.label()));
                let temp = tempfile::tempdir_in(&dir)?;
                let image = temp.path().join("sdcard.img");
                extract(&part, &image, asset.image_bytes)?;
                let checksum = "sdcard.img.provisioning.sha256";
                fs::write(temp.path().join(checksum), &asset.image_sha256)?;
                Base::verified(&image, board, &asset.image_sha256)?;
                fs::rename(image, &path)?;
                fs::rename(temp.path().join(checksum), dir.join(checksum))?;
                fs::remove_file(part)?;
            }
            sources.insert(
                board,
                Source::Downloaded {
                    path,
                    sha256: asset.image_sha256.clone(),
                },
            );
        }
        Ok(Selection {
            sources,
            version: release.version,
            warning: None,
        })
    }
}

fn valid(path: &Path, board: Board, asset: &Asset) -> bool {
    fs::metadata(path).is_ok_and(|m| m.len() == asset.image_bytes)
        && fs::read_to_string(path.with_extension("img.provisioning.sha256"))
            .is_ok_and(|hash| hash.trim() == asset.image_sha256)
        && Base::verified(path, board, &asset.image_sha256).is_ok()
}

fn download(
    url: &str,
    part: &Path,
    asset: &Asset,
    board: Board,
    progress: &dyn Fn(String),
) -> Result<()> {
    let size = asset.download_bytes;
    let start = fs::metadata(part).map_or(0, |m| m.len());
    if start < size {
        let mut command = curl();
        command.args([
            "--speed-limit",
            "1024",
            "--speed-time",
            "30",
            "--max-filesize",
            &size.to_string(),
        ]);
        if start > 0 {
            command.args(["--continue-at", "-"]);
        }
        let mut child = command
            .arg("--output")
            .arg(part)
            .arg(url)
            .stderr(Stdio::piped())
            .spawn()?;
        let began = Instant::now();
        while child.try_wait()?.is_none() {
            std::thread::sleep(Duration::from_millis(250));
            let done = fs::metadata(part).map_or(0, |m| m.len());
            let rate = done.saturating_sub(start) as f64 / began.elapsed().as_secs_f64();
            progress(format!(
                "{} · {:.1} / {:.1} MiB · {:.1} MiB/s · {:.1} MiB left",
                board.label(),
                done as f64 / MIB as f64,
                size as f64 / MIB as f64,
                rate / MIB as f64,
                size.saturating_sub(done) as f64 / MIB as f64
            ));
        }
        let result = child.wait_with_output()?;
        if !result.status.success() {
            if matches!(result.status.code(), Some(33 | 63)) {
                let _ = fs::remove_file(part);
            }
            bail!(
                "Download failed. Retry to continue. {}",
                String::from_utf8_lossy(&result.stderr).trim()
            );
        }
    }
    if fs::metadata(part)?.len() != size || sha256(&File::open(part)?)? != asset.download_sha256 {
        fs::remove_file(part)?;
        bail!("Download checksum failed. Retry to download a fresh copy.");
    }
    Ok(())
}

fn extract(part: &Path, path: &Path, size: u64) -> Result<()> {
    let mut compressed = GzDecoder::new(File::open(part)?);
    let mut file = File::create_new(path)?;
    let mut buffer = vec![0; 65536];
    let mut remaining = size;
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        let block = &mut buffer[..n];
        compressed.read_exact(block)?;
        if block.iter().all(|&byte| byte == 0) {
            file.seek(SeekFrom::Current(n as i64))?;
        } else {
            file.write_all(block)?;
        }
        remaining -= n as u64;
    }
    ensure!(compressed.read(&mut [0])? == 0, "Image exceeds signed size");
    file.set_len(size)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use serde_json::json;

    fn sign(key: &Ed25519KeyPair, manifest: &str) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"manifest":manifest,"signature":hex::encode(key.sign(manifest.as_bytes()))}),
        )
        .unwrap()
    }

    fn key() -> Ed25519KeyPair {
        let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pk.as_ref()).unwrap()
    }

    #[test]
    fn reject_tampering_and_incompatible_metadata() {
        let signer = key();
        let public = signer.public_key().as_ref();
        let asset = json!({"download_bytes":10,"image_bytes":512,"download_sha256":"a".repeat(64),"image_sha256":"b".repeat(64)});
        let manifest = json!({"version":"1.0.0","schema":1,"min_installer_version":"0.1.0",
            "provisioning_version":1,"boards":{"zero2w":asset}})
        .to_string();
        let data = sign(&signer, &manifest);
        assert!(verify(&data, public).is_ok());
        assert!(verify(&data, key().public_key().as_ref()).is_err());
        assert!(
            verify(
                String::from_utf8(data)
                    .unwrap()
                    .replace("1.0.0", "2.0.0")
                    .as_bytes(),
                public
            )
            .is_err()
        );
        for invalid in [
            manifest.replace("0.1.0", "99.0.0"),
            manifest.replace("1.0.0", "../bad"),
            manifest.replace("zero2w", "unknown"),
        ] {
            assert!(verify(&sign(&signer, &invalid), public).is_err());
        }
    }

    #[test]
    #[ignore = "requires localhost access"]
    fn resumes_interrupted_http_and_rejects_corruption() -> Result<()> {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        let host = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/test.gz", host.local_addr()?);
        let server = std::thread::spawn(move || -> Result<()> {
            for attempt in 0..2 {
                let (mut stream, _) = host.accept()?;
                let headers = BufReader::new(&stream)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                if attempt == 0 {
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc")?;
                } else {
                    assert!(
                        headers
                            .iter()
                            .any(|line| line.eq_ignore_ascii_case("Range: bytes=3-"))
                    );
                    stream.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef")?;
                }
            }
            Ok(())
        });
        let tmp = tempfile::tempdir()?;
        let part = tmp.path().join("download.part");
        let asset = Asset {
            download_bytes: 6,
            download_sha256: "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721"
                .into(),
            image_bytes: 0,
            image_sha256: String::new(),
        };
        let fetch = || download(&url, &part, &asset, Board::Zero2w, &drop);
        assert!(fetch().is_err());
        assert_eq!(fs::read(&part)?, b"abc");
        fetch()?;
        server.join().unwrap()?;
        assert_eq!(fs::read(&part)?, b"abcdef");
        fs::write(&part, b"broken")?;
        assert!(fetch().is_err());
        assert!(!part.exists());
        Ok(())
    }

    #[test]
    #[ignore = "downloads the signed Zero 2 W image from the configured release host"]
    fn live_player_download() -> Result<()> {
        let cache = tempfile::tempdir()?;
        let store = Store {
            root: cache.path().to_owned(),
            url: URL
                .context("Missing image URL")?
                .trim_end_matches('/')
                .to_owned(),
            key: hex::decode(KEY.context("Missing image public key")?)?,
        };
        let selection = store.select(&[Board::Zero2w], &drop)?;
        assert!(selection.warning.is_none());
        assert!(selection.sources.contains_key(&Board::Zero2w));
        Ok(())
    }

    #[test]
    #[ignore = "requires VIDEO_SYNC_TEST_RELEASE pointing at packaged images"]
    fn signed_zero2w_release() -> Result<()> {
        let source = PathBuf::from(std::env::var("VIDEO_SYNC_TEST_RELEASE")?).canonicalize()?;
        let host = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let signer = key();
        let manifest = fs::read_to_string(source.join("manifest.json"))?;
        let stable = host.path().join("stable.json");
        fs::write(&stable, sign(&signer, &manifest))?;
        let version = verify(&fs::read(&stable)?, signer.public_key().as_ref())?.version;
        std::os::unix::fs::symlink(&source, host.path().join(&version))?;
        let store = Store {
            root: cache.path().to_path_buf(),
            url: format!("file://{}", host.path().display()),
            key: signer.public_key().as_ref().to_vec(),
        };
        let dir = store.root.join(&version).join("zero2w");
        fs::create_dir_all(&dir)?;
        let part = dir.join("download.part");
        std::io::copy(
            &mut File::open(source.join("zero2w.img.gz"))?.take(MIB),
            &mut File::create(&part)?,
        )?;
        let first = store.select(&[Board::Zero2w], &drop)?;
        assert_eq!(first.sources.len(), 1);
        assert!(!part.exists());
        assert!(first.warning.is_none());
        fs::write(
            &stable,
            sign(
                &signer,
                &manifest.replace(
                    &format!("\"version\": \"{version}\""),
                    "\"version\": \"0.0.0\"",
                ),
            ),
        )?;
        assert!(store.latest().is_err());
        fs::remove_file(&stable)?;
        let offline = store.select(&Board::ALL, &drop)?;
        assert!(offline.warning.is_some());
        assert_eq!(offline.sources, first.sources);
        let cached = &offline.sources[&Board::Zero2w];
        // Even a valid board and a matching replacement sidecar cannot change the pin.
        let mut image = File::options().write(true).open(cached.path())?;
        image.seek(SeekFrom::End(-1))?;
        image.write_all(&[1])?;
        let changed = sha256(&File::open(cached.path())?)?;
        fs::write(dir.join("sdcard.img.provisioning.sha256"), changed)?;
        assert!(cached.open(Board::Zero2w).is_err());
        assert!(store.select(&Board::ALL, &drop).is_err());
        Ok(())
    }
}
