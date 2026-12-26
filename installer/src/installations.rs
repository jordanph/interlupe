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
                && (1..=16).contains(&self.players.len())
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
        ensure!(
            hex::decode(&c.key)?.len() == 32
                && self.private == c.wifi.is_some()
                && c.wifi
                    .as_ref()
                    .is_none_or(|s| s.len() == 64 && hex::decode(s).is_ok()),
            "Invalid credentials"
        );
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
    pub fn export(&self, path: &Path, password: &str) -> Result<()> {
        let portable = self.portable();
        let bytes = seal(
            &serde_json::to_vec(&(portable, self.credentials()?))?,
            password,
        )?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .write_all(&bytes)?;
        Ok(())
    }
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
fn open(bytes: &mut [u8], password: &str) -> Result<(Installation, Credentials)> {
    Ok(serde_json::from_slice(unseal(bytes, password)?)?)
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
pub fn import(path: &Path, password: &str) -> Result<()> {
    ensure!(
        fs::metadata(path)?.len() < 1024 * 1024,
        "Invalid transfer file"
    );
    let (mut item, c) = open(&mut fs::read(path)?, password)?;
    item.setup = None;
    item.register(&c)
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
    let (restored, key) = open(&mut bytes.clone(), pass).unwrap();
    assert_eq!(key.key, credentials.key);
    assert_eq!(restored.address(0), "left-abcd12345678.local:9402");
    assert!(!bytes.windows(6).any(|w| w == b"secret"));
    assert!(open(&mut bytes.clone(), "wrong password").is_err());
    bytes[29] ^= 1;
    assert!(open(&mut bytes, pass).is_err());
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
