use anyhow::{Context, Result, ensure};
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use security_framework::passwords;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

const SERVICE: &str = "com.videosync.sd-installer.dashboard";
#[derive(Clone, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub video: String,
    pub board: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Setup {
    pub videos: Vec<PathBuf>,
    pub country: String,
    pub hidden: bool,
    pub local_image: Option<PathBuf>,
    pub developer: Option<crate::provision::Developer>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Installation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<Setup>,
    pub id: String,
    pub name: String,
    pub network: String,
    pub private: bool,
    pub players: Vec<Member>,
    pub frames: u32,
    pub fps: f64,
    pub created: u64,
    #[serde(default)]
    pub seen: u64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub key: String,
    pub wifi: Option<String>,
}
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn directory() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("HOME").context("Missing home directory")?)
            .join("Library/Application Support/Video Sync/Installations"),
    )
}
pub fn list() -> Result<Vec<Installation>> {
    let dir = directory()?;
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut items = vec![];
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let item: Installation = serde_json::from_slice(&fs::read(&path)?)?;
            item.validate()?;
            ensure!(item.path()? == path, "Unexpected installation filename");
            items.push(item);
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.created));
    Ok(items)
}
impl Installation {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.id.len() == 12
                && self.id.bytes().all(|b| b.is_ascii_hexdigit())
                && !self.name.trim().is_empty()
                && self.frames > 0
                && self.fps > 0.
                && self.fps <= 120.
                && !self.players.is_empty()
                && (!self.private
                    || self.players.len() <= crate::provision::PRIVATE_PLAYER_ADDRESSES)
                && self
                    .players
                    .iter()
                    .all(|m| crate::provision::valid_name(&m.name)),
            "Invalid installation"
        );
        Ok(())
    }
    pub fn address(&self, index: usize) -> String {
        if self.private {
            format!("10.42.0.{}:9402", index + 1)
        } else {
            format!("{}-{}.local:9402", self.players[index].name, self.id)
        }
    }
    fn path(&self) -> Result<PathBuf> {
        self.validate()?;
        Ok(directory()?.join(format!("{}.json", self.id)))
    }
    pub fn preview(&self, index: usize) -> Option<PathBuf> {
        self.validate().ok()?;
        Some(directory().ok()?.join(format!("{}-{index}.jpg", self.id)))
    }
    pub fn thumbnail(&self, index: usize, video: &Path) {
        if let Some(path) = self.preview(index) {
            unsafe extern "C" {
                fn video_preview(input: *const std::ffi::c_char, output: *const std::ffi::c_char);
            }
            if let (Ok(input), Ok(output)) = (
                std::ffi::CString::new(video.as_os_str().as_encoded_bytes()),
                std::ffi::CString::new(path.as_os_str().as_encoded_bytes()),
            ) {
                // SAFETY: Both C strings remain valid through this synchronous call.
                unsafe { video_preview(input.as_ptr(), output.as_ptr()) }
            }
        }
    }
    pub fn save(&self) -> Result<()> {
        let file = self.path()?;
        let dir = directory()?;
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.persist(file)?;
        Ok(())
    }
    pub fn register(&self, c: &Credentials) -> Result<()> {
        self.store(c, false)
    }
    pub fn store(&self, c: &Credentials, editing: bool) -> Result<()> {
        let path = self.path()?;
        let old = if editing {
            ensure!(path.is_file(), "Installation no longer saved on this Mac");
            let old = self.credentials()?;
            ensure!(
                old.key == c.key,
                "Dashboard credentials changed. Reopen the setup."
            );
            Some(old)
        } else {
            ensure!(!path.exists(), "Already saved on this Mac");
            None
        };
        self.validate_credentials(c)?;
        if old.as_ref().is_some_and(|o| o.wifi == c.wifi) {
            return self.save();
        }
        passwords::set_generic_password(SERVICE, &self.id, &serde_json::to_vec(c)?)
            .context("Save dashboard credentials to Keychain")?;
        if let Err(error) = self.save() {
            if let Some(old) = old {
                passwords::set_generic_password(SERVICE, &self.id, &serde_json::to_vec(&old)?)?;
            } else {
                passwords::delete_generic_password(SERVICE, &self.id)?;
            }
            return Err(error);
        }
        Ok(())
    }
    pub fn credentials(&self) -> Result<Credentials> {
        self.validate()?;
        Ok(serde_json::from_slice(
            &passwords::get_generic_password(SERVICE, &self.id)
                .context("Unlock the installation in Keychain")?,
        )?)
    }
    pub fn forget(&self) -> Result<()> {
        let path = self.path()?;
        crate::updates::Pending::forget_installation(self)?;
        if let Err(e) = passwords::delete_generic_password(SERVICE, &self.id)
            && e.code() != -25300
        {
            return Err(e.into());
        }
        fs::remove_file(path)?;
        for i in 0..self.players.len() {
            if let Some(path) = self.preview(i) {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }
    fn portable(&self) -> Self {
        let mut portable = self.clone();
        portable.setup = None;
        portable
    }
    fn validate_credentials(&self, c: &Credentials) -> Result<()> {
        ensure!(
            c.key.len() == 64
                && hex::decode(&c.key).is_ok()
                && self.private == c.wifi.is_some()
                && c.wifi
                    .as_ref()
                    .is_none_or(|s| s.len() == 64 && hex::decode(s).is_ok()),
            "Invalid credentials"
        );
        Ok(())
    }
}

type Record = (Installation, Credentials);

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TransferFile {
    // Keep single installations readable by older installers.
    Single(Record),
    Bundle { installations: Vec<Record> },
}

const MAX_TRANSFER: u64 = 8 * 1024 * 1024;

pub fn export(items: &[Installation], path: &Path, password: &str) -> Result<String> {
    export_with(items, path, password, Installation::credentials)?;
    Ok(format!(
        "Exported {}. Open Dashboard → Import on the other Mac.",
        count(items.len())
    ))
}

fn count(n: usize) -> String {
    format!("{n} installation{}", if n == 1 { "" } else { "s" })
}

fn export_with(
    items: &[Installation],
    path: &Path,
    password: &str,
    credentials: impl Fn(&Installation) -> Result<Credentials>,
) -> Result<()> {
    ensure!(!items.is_empty(), "No installations to export");
    let mut installations = Vec::new();
    for item in items {
        item.validate()?;
        let c = credentials(item).with_context(|| format!("Cannot export {}", item.name))?;
        item.validate_credentials(&c)?;
        installations.push((item.portable(), c));
    }
    let file = if installations.len() == 1 {
        TransferFile::Single(installations.pop().unwrap())
    } else {
        TransferFile::Bundle { installations }
    };
    let bytes = seal(&serde_json::to_vec(&file)?, password)?;
    ensure!(
        bytes.len() as u64 <= MAX_TRANSFER,
        "Transfer too large. Export individually."
    );
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing destination folder")?)?;
    tmp.write_all(&bytes)?;
    tmp.persist_noclobber(path)
        .context("Cannot save access file. Choose a new filename.")?;
    Ok(())
}

fn wrapping_key(password: &str, salt: &[u8]) -> Result<aead::LessSafeKey> {
    ensure!(
        password.chars().count() >= 12,
        "Use a transfer password of at least 12 characters"
    );
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600000).unwrap(),
        salt,
        password.as_bytes(),
        &mut key,
    );
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &key).unwrap(),
    ))
}
pub(crate) fn seal(data: &[u8], password: &str) -> Result<Vec<u8>> {
    let mut header = [0; 28];
    SystemRandom::new()
        .fill(&mut header)
        .map_err(|_| anyhow::anyhow!("Random source unavailable"))?;
    let mut body = data.to_vec();
    wrapping_key(password, &header[..16])?
        .seal_in_place_append_tag(
            aead::Nonce::try_assume_unique_for_key(&header[16..]).unwrap(),
            aead::Aad::from(b"video-sync-v1"),
            &mut body,
        )
        .map_err(|_| anyhow::anyhow!("Encryption failed"))?;
    Ok([header.as_slice(), &body].concat())
}
pub(crate) fn unseal<'a>(bytes: &'a mut [u8], password: &str) -> Result<&'a [u8]> {
    ensure!(bytes.len() > 44, "Invalid transfer file");
    let (header, body) = bytes.split_at_mut(28);
    let plain = wrapping_key(password, &header[..16])?
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(&header[16..]).unwrap(),
            aead::Aad::from(b"video-sync-v1"),
            body,
        )
        .map_err(|_| anyhow::anyhow!("Incorrect password or damaged transfer file"))?;
    Ok(plain)
}
pub fn import(path: &Path, password: &str) -> Result<String> {
    import_with(path, password, |item, c| {
        if item.path()?.try_exists()? {
            return Ok(false);
        }
        item.register(c)?;
        Ok(true)
    })
}

fn import_with(
    path: &Path,
    password: &str,
    mut register: impl FnMut(&Installation, &Credentials) -> Result<bool>,
) -> Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_TRANSFER + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_TRANSFER,
        "Transfer file is too large"
    );
    let file: TransferFile = serde_json::from_slice(unseal(&mut bytes, password)?)
        .context("Invalid dashboard access file")?;
    let mut records = match file {
        TransferFile::Single(record) => vec![record],
        TransferFile::Bundle { installations } => installations,
    };
    ensure!(!records.is_empty(), "No installations in this file");
    // Check the entire file before making any changes to Keychain.
    let mut ids = std::collections::HashSet::new();
    for (item, c) in &mut records {
        item.setup = None;
        item.seen = 0;
        item.validate()?;
        item.validate_credentials(c)?;
        ensure!(
            ids.insert(item.id.to_ascii_lowercase()),
            "Repeated installation in file"
        );
    }
    let mut added = 0;
    let mut skipped = 0;
    for (item, c) in records {
        match register(&item, &c) {
            Ok(true) => added += 1,
            Ok(false) => skipped += 1,
            Err(e) if added > 0 => {
                // Refresh the list so successfully imported dashboards are immediately usable.
                return Ok(format!(
                    "Imported {}. Could not save {}. Import again to continue. {e:#}",
                    count(added),
                    item.name
                ));
            }
            Err(e) => anyhow::bail!(
                "Imported {}. Could not save {}. Retry to continue. {e:#}",
                count(added),
                item.name
            ),
        }
    }
    let mut message = format!("Imported {}.", count(added));
    if skipped > 0 {
        message.push_str(&format!(" Skipped {skipped} already saved on this Mac."));
    }
    Ok(message)
}

#[test]
fn encrypted_transfer() {
    let pass = "correct horse battery";
    let item = Installation {
        setup: None,
        id: "abcd12345678".into(),
        name: "Gallery".into(),
        network: "Ethernet".into(),
        private: false,
        players: vec![Member {
            name: "left".into(),
            board: "Pi".into(),
            video: "loop.mp4".into(),
        }],
        frames: 90,
        fps: 30.,
        created: 123,
        seen: 0,
    };
    let credentials = Credentials {
        key: "secret".into(),
        wifi: None,
    };
    let mut bytes = seal(&serde_json::to_vec(&(&item, &credentials)).unwrap(), pass).unwrap();
    let (restored, key): Record =
        serde_json::from_slice(unseal(&mut bytes.clone(), pass).unwrap()).unwrap();
    assert_eq!(key.key, credentials.key);
    assert_eq!(restored.address(0), "left-abcd12345678.local:9402");
    assert!(!bytes.windows(6).any(|w| w == b"secret"));
    assert!(unseal(&mut bytes.clone(), "wrong password").is_err());
    bytes[29] ^= 1;
    assert!(unseal(&mut bytes, pass).is_err());
}

#[test]
fn local_setup_round_trip_and_transfer_privacy() -> Result<()> {
    let item: Installation = serde_json::from_value(serde_json::json!({
        "id":"abcd12345678", "name":"Gallery", "network":"Wi-Fi · Hall", "private":false,
        "players":[{"name":"left","video":"a.mp4","board":"Pi"}],
        "frames":90,"fps":30,"created":123,
        "setup":{"videos":["/local/a.mp4"],"country":"AU","hidden":true,
            "local_image":"/local/base.img",
            "developer":{"key":"/local/key.pub","verbose":true,"persistent":false}}
    }))?;
    let restored: Installation = serde_json::from_slice(&serde_json::to_vec(&item)?)?;
    let setup = restored.setup.as_ref().unwrap();
    assert_eq!(setup.videos[0], Path::new("/local/a.mp4"));
    assert_eq!(setup.country, "AU");
    assert!(setup.hidden);
    assert!(setup.developer.as_ref().unwrap().verbose);
    let transfer = serde_json::to_string(&restored.portable())?;
    assert!(!transfer.contains("/local/"));
    assert!(
        serde_json::from_str::<Installation>(&transfer)?
            .setup
            .is_none()
    );
    Ok(())
}

#[cfg(test)]
mod transfer_tests {
    use super::*;

    const PASSWORD: &str = "transfer test password";

    fn example(private: bool) -> Record {
        let item = Installation {
            id: if private {
                "123456789abc"
            } else {
                "abcdef123456"
            }
            .into(),
            name: if private { "Hall" } else { "Gallery" }.into(),
            network: if private { "Private Wi-Fi" } else { "Ethernet" }.into(),
            private,
            players: vec![Member {
                name: "left".into(),
                video: "loop.mp4".into(),
                board: "Pi".into(),
            }],
            frames: 900,
            fps: 30.,
            created: 123,
            seen: 456,
            setup: Some(Setup {
                videos: vec!["/local/loop.mp4".into()],
                country: "AU".into(),
                hidden: false,
                local_image: None,
                developer: None,
            }),
        };
        (
            item,
            Credentials {
                key: if private { "ab" } else { "cd" }.repeat(32),
                wifi: private.then(|| "ef".repeat(32)),
            },
        )
    }

    #[test]
    fn transfer_between_profiles_and_retry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("both.vsync");
        let (hall, a) = example(true);
        let (gallery, b) = example(false);
        let source = [hall.clone(), gallery.clone()];
        export_with(&source, &path, PASSWORD, |i| {
            Ok(if i.private { a.clone() } else { b.clone() })
        })?;
        let mut destination = std::collections::HashMap::new();
        let mut fail = true;
        let mut register = |item: &Installation, c: &Credentials| {
            if !item.private && fail {
                fail = false;
                anyhow::bail!("Keychain unavailable");
            }
            assert!(item.setup.is_none());
            assert_eq!(item.seen, 0);
            if destination.contains_key(&item.id) {
                return Ok(false);
            }
            destination.insert(item.id.clone(), (item.clone(), c.clone()));
            Ok(true)
        };
        assert!(import_with(&path, PASSWORD, &mut register)?.contains("Could not save Gallery"));
        assert!(import_with(&path, PASSWORD, &mut register)?.contains("Skipped 1"));
        assert!(import_with(&path, PASSWORD, &mut register)?.contains("Skipped 2"));
        assert_eq!(destination.len(), 2);
        assert_eq!(destination[&hall.id].1.wifi, a.wifi);
        assert_eq!(destination[&hall.id].1.key, a.key);
        assert_eq!(destination[&gallery.id].1.key, b.key);
        for item in source {
            assert_eq!(destination[&item.id].0.address(0), item.address(0));
        }
        Ok(())
    }

    #[test]
    fn single_file_compatibility_and_no_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("one.vsync");
        let (item, c) = example(true);
        let save = |password| {
            export_with(std::slice::from_ref(&item), &path, password, |_| {
                Ok(c.clone())
            })
        };
        assert!(save("short").is_err());
        assert!(!path.exists());
        save(PASSWORD)?;
        let bytes = fs::read(&path)?;
        assert!(save(PASSWORD).is_err());
        assert_eq!(fs::read(&path)?, bytes);
        let (legacy, _): Record = serde_json::from_slice(unseal(&mut bytes.clone(), PASSWORD)?)?;
        assert!(legacy.setup.is_none());
        fs::write(&path, seal(&serde_json::to_vec(&(item, c))?, PASSWORD)?)?;
        import_with(&path, PASSWORD, |i, _| {
            assert!(i.setup.is_none());
            Ok(true)
        })?;
        Ok(())
    }

    #[test]
    fn rejects_invalid_bundle_before_registration() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("bad.vsync");
        let mut invalid = example(true);
        invalid.1.wifi = None;
        for second in [invalid, example(false)] {
            let file = TransferFile::Bundle {
                installations: vec![example(false), second],
            };
            fs::write(&path, seal(&serde_json::to_vec(&file)?, PASSWORD)?)?;
            assert!(import_with(&path, PASSWORD, |_, _| panic!("unexpected write")).is_err());
        }
        Ok(())
    }
}
