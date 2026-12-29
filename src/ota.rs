//! Independent management endpoint. Only signed release bytes can be activated.
//! One writer owns the inactive slot. Nothing received from the LAN names a path.
use crate::{
    dashboard::{self, sign, verify},
    protocol::{read_message, write_message},
};
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
const MIB: u64 = 1 << 20;
const CHUNK: u64 = 4 * MIB;
const SLOT: u64 = 256 * MIB;
const DIR: &str = "/data/ota";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Kind {
    Player,
    System,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub manifest: String,
    pub signature: String,
}
#[derive(Deserialize)]
pub struct Release {
    pub version: String,
    ota: Assets,
}
#[derive(Deserialize)]
struct Assets {
    platform: String,
    system: Asset,
    player: Asset,
}
#[derive(Deserialize)]
struct Asset {
    offset: u64,
    size: u64,
    sha256: String,
}
impl Release {
    pub fn platform(&self) -> &str {
        &self.ota.platform
    }
    fn asset(&self, k: Kind) -> &Asset {
        match k {
            Kind::System => &self.ota.system,
            Kind::Player => &self.ota.player,
        }
    }
}
impl Envelope {
    pub fn check(&self, key: &[u8]) -> Result<Release> {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(self.manifest.as_bytes(), &hex::decode(&self.signature)?)
            .map_err(|_| anyhow::anyhow!("Invalid update signature"))?;
        let r: Release =
            serde_json::from_str(&self.manifest).context("This release needs a newer SD image")?;
        let v = Version::parse(&r.version)?;
        ensure!(
            v.pre.is_empty() && v.build.is_empty(),
            "Expected stable version"
        );
        ensure!(
            r.ota.system.size == SLOT && (1..=8 * MIB).contains(&r.ota.player.size),
            "Unsupported payload size"
        );
        for a in [&r.ota.system, &r.ota.player] {
            ensure!(
                a.sha256.len() == 64 && hex::decode(&a.sha256).is_ok() && a.offset <= 4096 * MIB,
                "Invalid update metadata"
            );
        }
        Ok(r)
    }
}
fn read(path: &str) -> Result<String> {
    Ok(fs::read_to_string(path)?.trim().to_owned())
}
fn atomic(path: &str, data: impl AsRef<[u8]>) -> Result<()> {
    let tmp = format!("{path}.tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(data.as_ref())?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    File::open(Path::new(path).parent().unwrap().canonicalize()?)?.sync_all()?;
    Ok(())
}
fn digest(file: &mut File, a: &Asset) -> Result<()> {
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let n = io::copy(&mut file.take(a.size), &mut hash)?;
    ensure!(
        n == a.size && hex::encode(hash.finalize()) == a.sha256,
        "Update verification failed. Retry the transfer."
    );
    Ok(())
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Op {
    Check,
    Begin(Envelope, Kind),
    Block(u64, String),
    Verify,
    Ready,
    Activate,
    Confirm,
    Rollback,
}
#[derive(Serialize, Deserialize)]
struct Request {
    node: String,
    challenge: String,
    nonce: String,
    id: String,
    op: Op,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub version: String,
    pub platform: String,
    pub offset: u64,
    pub trial: bool,
}
fn response(key: &str, q: &Request, body: &str) -> Result<String> {
    sign(key, &("ota-response", q, body))
}
// Pace inside each 4 MiB protocol block. Sleeping between whole blocks
// would still saturate the Pi's radio and starve coordinator heartbeats.
// Start each interval afresh so a stalled socket never earns a burst.
const RATE: u64 = 768 * 1024;
fn send_payload(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    for packet in bytes.chunks(8192) {
        let start = Instant::now();
        out.write_all(packet)?;
        let interval = Duration::from_secs_f64(packet.len() as f64 / RATE as f64);
        thread::sleep(interval.saturating_sub(start.elapsed()));
    }
    Ok(())
}

pub fn request(host: &str, node: &str, key: &str, id: &str, op: Op, bytes: &[u8]) -> Result<Info> {
    let addr = host
        .to_socket_addrs()?
        .find(|a| a.is_ipv4())
        .context("No IPv4 address")?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(if matches!(op, Op::Verify) {
        120
    } else {
        20
    })))?;
    stream.set_write_timeout(Some(Duration::from_secs(25)))?;
    let mut io = BufReader::new(stream);
    let q = Request {
        node: node.into(),
        challenge: read_message(&mut io)?,
        nonce: Uuid::new_v4().to_string(),
        id: id.into(),
        op,
    };
    write_message(io.get_mut(), &(&q, sign(key, &("ota", &q))?))?;
    send_payload(io.get_mut(), bytes)?;
    let (body, tag): (String, String) = read_message(&mut io)?;
    verify(key, &("ota-response", &q, &body), &tag)?;
    let result: Result<Info, String> = serde_json::from_str(&body)?;
    result.map_err(anyhow::Error::msg)
}
pub fn transfer(
    image: &Path,
    e: &Envelope,
    key_bytes: &[u8],
    k: Kind,
    mut send: impl FnMut(Op, &[u8]) -> Result<Info>,
    progress: impl Fn(u64),
) -> Result<()> {
    let release = e.check(key_bytes)?;
    let asset = release.asset(k);
    let mut file = File::open(image)?;
    let mut retries = 0;
    loop {
        let mut offset = send(Op::Begin(e.clone(), k), &[])?.offset;
        ensure!(offset <= asset.size, "Invalid resume offset");
        file.seek(SeekFrom::Start(asset.offset + offset))?;
        while offset < asset.size {
            let mut data = vec![0; CHUNK.min(asset.size - offset) as usize];
            file.read_exact(&mut data)?;
            let op = Op::Block(offset, hex::encode(Sha256::digest(&data)));
            match send(op, &data) {
                Ok(info) => {
                    ensure!(
                        info.offset == offset + data.len() as u64,
                        "Invalid acknowledgement"
                    );
                    offset = info.offset;
                    progress(offset * 100 / asset.size);
                }
                Err(_) if retries < 3 => {
                    retries += 1;
                    thread::sleep(Duration::from_secs(2));
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        if offset == asset.size {
            send(Op::Verify, &[])?;
            return Ok(());
        }
    }
}

fn slot() -> Result<u8> {
    let n = read("/dev/ota-slot")?.parse()?;
    ensure!(matches!(n, 2 | 3), "Unknown system slot");
    Ok(n)
}
fn platform() -> Result<String> {
    read("/etc/ota-platform")
}
fn check(e: &Envelope) -> Result<Release> {
    let r = e.check(&hex::decode(read("/etc/ota-key")?)?)?;
    ensure!(
        r.ota.platform == platform()?,
        "Boot files changed. Reflash this player."
    );
    Ok(r)
}
fn eligible(kind: Kind, target: &str, running: &str, base: &str) -> Result<bool> {
    let target = Version::parse(target)?;
    let running = Version::parse(running)?;
    Ok(target > running
        || (target == running && kind == Kind::System && target > Version::parse(base)?))
}
fn current() -> Result<String> {
    read(if Path::new("/run/ota/player").exists() {
        "/run/ota/version"
    } else {
        "/etc/ota-version"
    })
}
fn launch(e: &Envelope, source: &str) -> Result<()> {
    let r = check(e)?;
    fs::copy(source, "/run/ota/new")?;
    let mut f = File::open("/run/ota/new")?;
    ensure!(
        f.metadata()?.len() == r.ota.player.size,
        "Invalid player file"
    );
    digest(&mut f, &r.ota.player)?;
    f.set_permissions(fs::Permissions::from_mode(0o755))?;
    atomic("/run/ota/version", r.version)?;
    fs::rename("/run/ota/new", "/run/ota/player")?;
    Ok(())
}
// Retain the current and previous signed player binaries, and the other slot's
// overlay, but never fill the media partition with superseded applications.
fn prune() -> Result<()> {
    let mut keep = Vec::new();
    for path in ["installed-2", "installed-3", "previous"] {
        if let Ok(bytes) = fs::read(path)
            && !bytes.is_empty()
        {
            let e: Envelope = serde_json::from_slice(&bytes)?;
            keep.push(check(&e)?.ota.player.sha256);
        }
    }
    for item in fs::read_dir(".")? {
        let name = item?.file_name().to_string_lossy().into_owned();
        if name.len() == 64 && hex::decode(&name).is_ok() && !keep.contains(&name) {
            fs::remove_file(name)?;
        }
    }
    Ok(())
}
fn restore() -> Result<()> {
    let path = format!("installed-{}", slot()?);
    if !Path::new(&path).exists() {
        return Ok(());
    }
    let e: Envelope = serde_json::from_slice(&fs::read(path)?)?;
    let r = check(&e)?;
    if Version::parse(&r.version)? > Version::parse(&read("/etc/ota-version")?)? {
        launch(&e, &r.ota.player.sha256)?;
    }
    Ok(())
}
fn reboot() {
    let _ = std::process::Command::new("/sbin/reboot").status();
}
#[derive(Serialize, Deserialize)]
struct Job {
    id: String,
    envelope: Envelope,
    kind: Kind,
    from: u8,
    offset: u64,
    verified: bool,
}
impl Job {
    fn save(&self) -> Result<()> {
        atomic("./job", serde_json::to_vec(self)?)
    }
    fn target(&self) -> String {
        match self.kind {
            Kind::System => format!("/dev/mmcblk0p{}", 5 - self.from),
            Kind::Player => "pending".into(),
        }
    }
    fn file(&self) -> Result<File> {
        ensure!(self.from == slot()?, "Slot changed");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(self.kind == Kind::Player)
            .open(self.target())?;
        if self.kind == Kind::System {
            ensure!(
                file.metadata()?.file_type().is_block_device()
                    && file.seek(SeekFrom::End(0))? == SLOT,
                "Invalid standby partition"
            );
        }
        Ok(file)
    }
}
use std::os::unix::fs::FileTypeExt;
struct Server {
    key: String,
    node: String,
    trial: bool,
}
impl Server {
    fn run(&mut self, q: &Request, io: &mut impl Read) -> Result<Info> {
        let mut info = Info {
            version: current()?,
            platform: platform()?,
            offset: 0,
            trial: self.trial,
        };
        if matches!(q.op, Op::Check) {
            return Ok(info);
        }
        ensure!(Uuid::parse_str(&q.id).is_ok(), "Invalid update ID");
        if self.trial {
            ensure!(
                matches!(q.op, Op::Confirm | Op::Rollback),
                "Trial in progress"
            );
        }
        if let Op::Begin(e, k) = &q.op {
            let r = check(e)?;
            ensure!(!Path::new("trial").exists(), "Reboot pending");
            ensure!(
                eligible(*k, &r.version, &info.version, &read("/etc/ota-version")?)?,
                "Already running this version or newer"
            );
            ensure!(
                !Path::new("/run/developer/video-sync").exists(),
                "Remove developer override before updating"
            );
            let from = slot()?;
            if *k == Kind::Player {
                let _ = prune();
            }
            let old = fs::read("job")
                .ok()
                .and_then(|v| serde_json::from_slice::<Job>(&v).ok());
            let resume = old.filter(|j| {
                j.from == from && j.kind == *k && j.envelope.signature == e.signature && !j.verified
            });
            let mut job = Job {
                id: q.id.clone(),
                envelope: e.clone(),
                kind: *k,
                from,
                offset: resume.map_or(0, |j| j.offset),
                verified: false,
            };
            let f = job.file()?;
            if *k == Kind::Player && f.metadata()?.len() < job.offset {
                job.offset = 0;
            }
            if *k == Kind::Player && job.offset == 0 {
                f.set_len(0)?;
            }
            job.save()?;
            info.offset = job.offset;
            return Ok(info);
        }
        let mut j: Job = serde_json::from_slice(&fs::read("job")?)?;
        ensure!(j.id == q.id, "Update superseded. Retry.");
        let r = check(&j.envelope)?;
        let a = r.asset(j.kind);
        match &q.op {
            Op::Block(at, hash) => {
                ensure!(
                    !j.verified && *at == j.offset && *at < a.size,
                    "Invalid block"
                );
                let mut bytes = vec![0; CHUNK.min(a.size - at) as usize];
                io.read_exact(&mut bytes)?;
                ensure!(
                    &hex::encode(Sha256::digest(&bytes)) == hash,
                    "Corrupt block"
                );
                let mut f = j.file()?;
                f.seek(SeekFrom::Start(*at))?;
                f.write_all(&bytes)?;
                f.sync_data()?;
                j.offset += bytes.len() as u64;
                j.save()?;
                info.offset = j.offset;
            }
            Op::Verify => {
                ensure!(j.offset == a.size, "Incomplete transfer");
                if let Err(e) = digest(&mut j.file()?, a) {
                    j.offset = 0;
                    j.verified = false;
                    j.save()?;
                    return Err(e);
                }
                j.verified = true;
                j.save()?;
            }
            Op::Activate | Op::Ready => {
                ensure!(
                    j.verified
                        && j.from == slot()?
                        && eligible(j.kind, &r.version, &current()?, &read("/etc/ota-version")?)?,
                    "Update not staged"
                );
                if matches!(q.op, Op::Ready) {
                    return Ok(info);
                }
                match j.kind {
                    Kind::System => {
                        ensure!(Path::new("/dev/watchdog").exists(), "No hardware watchdog");
                        let overlay = format!("installed-{}", 5 - j.from);
                        if Path::new(&overlay).exists() {
                            fs::remove_file(overlay)?;
                        }
                        atomic("./trial", format!("{}\n", 5 - j.from))?;
                    }
                    Kind::Player => {
                        let pid: i32 = read("/run/video-sync/player.pid")?.parse()?;
                        ensure!(
                            pid > 1
                                && matches!(
                                    fs::read_link(format!("/proc/{pid}/exe"))?.to_str(),
                                    Some("/usr/bin/video-sync" | "/run/ota/player")
                                ),
                            "Cannot restart player"
                        );
                        let installed = format!("installed-{}", slot()?);
                        let previous = if Path::new(&installed).exists() {
                            fs::read(installed)?
                        } else {
                            vec![]
                        };
                        atomic("./previous", previous)?;
                        launch(&j.envelope, "pending")?;
                        atomic("/run/ota/player-trial", &j.id)?;
                        // The launcher is supervised by BusyBox init.
                        unsafe {
                            libc::kill(pid, libc::SIGTERM);
                        }
                    }
                }
                self.trial = true;
                info.trial = true;
            }
            Op::Confirm => {
                ensure!(self.trial && current()? == r.version, "Wrong trial version");
                let s = dashboard::query(
                    "127.0.0.1:9402",
                    &self.node,
                    &self.key,
                    dashboard::Command::Status,
                    &Default::default(),
                )?;
                ensure!(
                    s.shared
                        && !s.pending
                        && s.fault.is_none()
                        && s.hdmi.as_deref() != Some("disconnected")
                        && s.version == r.version,
                    "Playback has not recovered"
                );
                match j.kind {
                    Kind::System => {
                        ensure!(
                            slot()? != j.from && read("/etc/ota-version")? == r.version,
                            "Wrong trial slot"
                        );
                        atomic("./active", format!("{}\n", slot()?))?;
                    }
                    Kind::Player => {
                        fs::rename("pending", &a.sha256)?;
                        atomic(
                            &format!("./installed-{}", slot()?),
                            serde_json::to_vec(&j.envelope)?,
                        )?;
                    }
                }
                atomic("/run/ota/confirmed", "ok")?;
                atomic("/run/ota/committed", &j.id)?;
                if j.kind == Kind::Player {
                    fs::remove_file("/run/ota/player-trial")?;
                }
                self.trial = false;
                info.trial = false;
            }
            Op::Rollback => {
                ensure!(
                    self.trial || read("/run/ota/committed").ok().as_ref() == Some(&j.id),
                    "No trial"
                );
                match j.kind {
                    Kind::System => {
                        atomic("./active", format!("{}\n", j.from))?;
                    }
                    Kind::Player => {
                        let installed = format!("./installed-{}", slot()?);
                        let previous = fs::read("previous")?;
                        if !previous.is_empty() {
                            atomic(&installed, previous)?;
                        } else if Path::new(&installed).exists() {
                            fs::remove_file(installed)?;
                            File::open(".")?.sync_all()?;
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
        Ok(info)
    }
    fn connection(&mut self, s: TcpStream) -> Result<()> {
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        s.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut io = BufReader::new(s);
        let challenge = Uuid::new_v4().to_string();
        write_message(io.get_mut(), &challenge)?;
        let (q, tag): (Request, String) = read_message(&mut io)?;
        ensure!(
            q.node == self.node && q.challenge == challenge,
            "Wrong target"
        );
        verify(&self.key, &("ota", &q), &tag)?;
        io.get_ref()
            .set_read_timeout(Some(Duration::from_secs(30)))?;
        let result = self.run(&q, &mut io).map_err(|e| format!("{e:#}"));
        let restart = result.is_ok()
            && (matches!(q.op, Op::Rollback)
                || (matches!(q.op, Op::Activate) && Path::new("trial").exists()));
        let body = serde_json::to_string(&result)?;
        let sent = write_message(io.get_mut(), &(&body, response(&self.key, &q, &body)?));
        if restart {
            thread::sleep(Duration::from_secs(1));
            reboot();
        }
        sent
    }
}
pub fn serve(restore_only: bool) -> Result<()> {
    std::env::set_current_dir(DIR)?;
    if restore_only {
        return restore();
    }
    let mut server = Server {
        key: read("/data/dashboard.key")?,
        node: read("/data/node")?,
        trial: Path::new("/run/ota/player-trial").exists()
            || Path::new("/dev/ota-trial").exists() && !Path::new("/run/ota/confirmed").exists(),
    };
    let listener = TcpListener::bind("0.0.0.0:9403")?;
    listener.set_nonblocking(true)?;
    let mut started = Instant::now();
    loop {
        if !server.trial {
            started = Instant::now();
        }
        if server.trial && started.elapsed() > Duration::from_secs(200) {
            reboot();
        }
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                let _ = server.connection(s);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50))
            }
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    #[test]
    fn payload_pacing_limits_bursts_and_preserves_tail() {
        let bytes = vec![7; RATE as usize / 10 + 1];
        let mut out = Vec::new();
        let start = Instant::now();
        send_payload(&mut out, &bytes).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(99));
        assert_eq!(out, bytes);
    }
    #[test]
    fn version_order_distinguishes_overlay_from_base() {
        assert!(eligible(Kind::System, "1.4.0", "1.4.0", "1.2.0").unwrap());
        assert!(!eligible(Kind::Player, "1.4.0", "1.4.0", "1.2.0").unwrap());
        for k in [Kind::Player, Kind::System] {
            assert!(!eligible(k, "1.3.0", "1.4.0", "1.2.0").unwrap());
            assert!(eligible(k, "1.5.0", "1.4.0", "1.2.0").unwrap());
        }
    }
    #[test]
    fn signed_transfer_resumes_and_detects_tampering() -> Result<()> {
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let public = key.public_key().as_ref();
        let data = b"first-second";
        let sha = hex::encode(Sha256::digest(data));
        let manifest = serde_json::json!({"version":"2.0.0","ota":{"platform":"test",
            "player":{"size":data.len(),"offset":4,"sha256":sha},
            "system":{"size":SLOT,"offset":0,"sha256":sha}}})
        .to_string();
        let mut e = Envelope {
            signature: hex::encode(key.sign(manifest.as_bytes())),
            manifest,
        };
        let path = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::write(&path, b"skipfirst-second")?;
        let mut verified = false;
        transfer(
            &path,
            &e,
            public,
            Kind::Player,
            |op, bytes| {
                let offset = match op {
                    Op::Begin(_, Kind::Player) => 6,
                    Op::Block(6, hash) => {
                        assert_eq!(bytes, b"second");
                        assert_eq!(hash, hex::encode(Sha256::digest(bytes)));
                        12
                    }
                    Op::Verify => {
                        verified = true;
                        12
                    }
                    _ => panic!("unexpected operation"),
                };
                Ok(Info {
                    version: String::new(),
                    platform: String::new(),
                    offset,
                    trial: false,
                })
            },
            |p| assert_eq!(p, 100),
        )?;
        assert!(verified);
        let r = e.check(public)?;
        assert!(digest(&mut File::open(&path)?, &r.ota.player).is_err());
        fs::write(&path, data)?;
        digest(&mut File::open(&path)?, &r.ota.player)?;
        fs::remove_file(path)?;
        e.manifest.push(' ');
        assert!(e.check(public).is_err());
        Ok(())
    }
}
