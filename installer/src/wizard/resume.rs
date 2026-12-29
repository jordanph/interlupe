use super::*;
use crate::installations::{self, Installation};
use anyhow::{Context as _, Result, ensure};
use security_framework::passwords;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};

const SERVICE: &str = "com.videosync.sd-installer.resume";
const ACCOUNT: &str = "write-v1";

fn path() -> Result<PathBuf> {
    Ok(std::env::home_dir()
        .context("Missing home directory")?
        .join("Library/Application Support/Video Sync/write-v1.enc"))
}

// Keep generated keys, cluster identity and validated clip hashes in Batch.
// Never persist a device, erase approval, or an in-flight operation.
#[derive(Serialize, Deserialize)]
struct Draft {
    active: usize,
    confirmed: BTreeSet<usize>,
    name: String,
    editing: Option<Installation>,
    save_install: bool,
    single_network: bool,
    connection: Connection,
    wifi: Wifi,
    developer: bool,
    public_key: Option<PathBuf>,
    verbose: bool,
    persistent: bool,
    diagnostic: BTreeSet<usize>,
    software_version: Option<String>,
    software_notice: Option<String>,
    destination: Option<PathBuf>,
}

fn decode(bytes: &mut [u8], password: &str) -> Result<(Draft, provision::Batch)> {
    let (draft, batch): (Draft, provision::Batch) =
        serde_json::from_slice(installations::unseal(bytes, password)?)?;
    let count = batch.images.len();
    ensure!(
        (1..=MAX_PLAYERS).contains(&count)
            && draft.active < count
            && draft
                .confirmed
                .iter()
                .chain(&draft.diagnostic)
                .all(|&i| i < count)
            && batch.images.iter().all(|p| provision::valid_name(&p.name)),
        "Invalid saved card setup"
    );
    Ok((draft, batch))
}

fn load() -> Result<Option<(Draft, provision::Batch)>> {
    let file = path()?;
    if !file.try_exists()? {
        return Ok(None);
    }
    ensure!(
        file.metadata()?.len() <= 4 * 1024 * 1024,
        "Saved card setup is too large"
    );
    let key = passwords::get_generic_password(SERVICE, ACCOUNT)
        .context("Cannot read restart key from Keychain")?;
    decode(&mut fs::read(file)?, std::str::from_utf8(&key)?).map(Some)
}

impl Wizard {
    pub fn startup(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut wizard = Self::new(window, cx);
        wizard.watch_updates(cx);
        match load() {
            Ok(None) => {}
            Err(e) => wizard.error = Some(format!("Could not resume writing cards. {e:#}")),
            Ok(Some((draft, batch))) => {
                wizard.restore(draft, batch, window, cx);
                wizard.scan_cards(wizard.active, window, cx);
            }
        }
        wizard
    }

    pub(super) fn clear_resume(&self) {
        if self.step == Step::Write
            && let Ok(file) = path()
            && file.exists()
        {
            let _ = fs::remove_file(file);
            let _ = passwords::delete_generic_password(SERVICE, ACCOUNT);
        }
    }

    pub(super) fn save_resume(&self, cx: &App) -> Result<()> {
        let batch = self.batch.as_deref().context("Missing card setup")?;
        let mut wifi = self.wifi(cx);
        if self.offline() || self.connection != Connection::Wifi {
            wifi.password.clear();
        }
        let draft = Draft {
            active: self.active,
            confirmed: self.confirmed_writes.clone(),
            name: self.install_name.read(cx).value().to_string(),
            editing: self.editing.clone(),
            save_install: self.save_install,
            single_network: self.single_network,
            connection: self.connection,
            wifi,
            developer: self.developer,
            public_key: self.public_key.clone(),
            verbose: self.verbose,
            persistent: self.persistent,
            diagnostic: self
                .players
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.video.is_none().then_some(i))
                .collect(),
            software_version: self.software_version.clone(),
            software_notice: self.software_notice.clone(),
            destination: self.destination.clone(),
        };
        let password = uuid::Uuid::new_v4().to_string();
        let bytes = installations::seal(&serde_json::to_vec(&(draft, batch))?, &password)?;
        let file = path()?;
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        passwords::set_generic_password(SERVICE, ACCOUNT, password.as_bytes())
            .context("Cannot save restart key in Keychain")?;
        tmp.persist(file)?;
        Ok(())
    }

    fn restore(
        &mut self,
        draft: Draft,
        batch: provision::Batch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.players.clear();
        for (i, image) in batch.images.iter().enumerate() {
            self.add_player(window, cx);
            let player = &mut self.players[i];
            player
                .name
                .update(cx, |v, cx| v.set_value(image.name.clone(), window, cx));
            player.board = image.board;
            let video = Some(Video {
                path: image.video.path.clone(),
                check: ClipCheck::Ready(image.video.clone()),
            });
            if draft.diagnostic.contains(&i) {
                self.diagnostic = video;
            } else {
                player.video = video;
            }
            self.bases.insert(image.board, image.base.clone());
        }
        self.local_images = matches!(batch.images[0].base, Source::Local(_));
        for (input, value) in [
            (&self.install_name, draft.name),
            (&self.ssid, draft.wifi.ssid),
            (&self.country, draft.wifi.country),
            (&self.password, draft.wifi.password),
        ] {
            input.update(cx, |v, cx| v.set_value(value, window, cx));
        }
        self.hidden = draft.wifi.hidden;
        self.editing = draft.editing;
        self.save_install = draft.save_install;
        self.single_network = draft.single_network;
        self.connection = draft.connection;
        self.developer = draft.developer;
        self.public_key = draft.public_key;
        self.verbose = draft.verbose;
        self.persistent = draft.persistent;
        self.software_version = draft.software_version;
        self.software_notice = draft.software_notice;
        self.destination = draft.destination;
        self.active = draft.active;
        self.confirmed_writes = draft.confirmed;
        self.batch = Some(Arc::new(batch));
        self.step = Step::Write;
        self.furthest = Step::Review;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encrypted_restart_keeps_the_exact_set_and_only_verified_progress() -> Result<()> {
        let image = |name: &str, rank| {
            json!({
                "name":name,"board":"Zero2w","hostname":null,"filename":"player.img",
                "bytes":1024,"rank":rank,"base":{"Local":"/base.img"},
                "video":{"path":"/film.mp4","sha256":"original-digest","fps":"30000/1001",
                    "frames":300,"width":1920,"height":1080}
            })
        };
        let batch = json!({
            "editing":false,"dashboard":null,"access":null,"developer":null,
            "images":[image("left",1),image("right",2)],"suffix":"abcdef012345",
            "cluster":[1,2,3],"wifi":"derived-configuration","private":null,
            "ethernet":false,"fps":"30000/1001","frames":300
        });
        let mut draft = json!({
            "active":1,"confirmed":[0],"name":"Gallery","save_install":false,
            "single_network":false,"connection":"Wifi","developer":false,
            "verbose":true,"persistent":false,"diagnostic":[],
            "wifi":{"country":"AU","ssid":"Gallery","hidden":true,"password":"secret-passphrase"}
        });
        let key = "test-only-restart-password";
        let encrypt =
            |d: &serde_json::Value| installations::seal(&serde_json::to_vec(&(d, &batch))?, key);
        let mut bytes = encrypt(&draft)?;
        assert!(!bytes.windows(17).any(|w| w == b"secret-passphrase"));
        let (state, restored) = decode(&mut bytes.clone(), key)?;
        assert_eq!(state.active, 1);
        assert_eq!(state.confirmed, BTreeSet::from([0]));
        assert_eq!(state.wifi.password, "secret-passphrase");
        assert_eq!(serde_json::to_value(restored)?, batch);
        bytes[30] ^= 1;
        assert!(decode(&mut bytes, key).is_err());
        draft["active"] = json!(2);
        assert!(decode(&mut encrypt(&draft)?, key).is_err());
        draft["active"] = json!(1);
        draft["confirmed"] = json!([2]);
        assert!(decode(&mut encrypt(&draft)?, key).is_err());
        Ok(())
    }
}
