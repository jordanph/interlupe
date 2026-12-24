use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, c_char},
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
        net::{UnixListener, UnixStream},
    },
    process::Command,
};

use crate::provision::Batch;

unsafe extern "C" {
    fn media_id(name: *const c_char) -> u64;
    fn pass_fd(sock: i32, fd: i32) -> i32;
    fn receive_disk(sock: i32) -> i32;
    fn flush_disk(fd: i32) -> i32;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub disk: String,
    id: u64,
    pub name: String,
    pub bytes: u64,
}

impl Card {
    pub fn label(&self) -> String {
        format!(
            "{} · {:.2} GB · /dev/{}",
            self.name,
            self.bytes as f64 / 1e9,
            self.disk
        )
    }

    fn check(&self, size: u64) -> Result<()> {
        ensure!(
            size > 0 && size <= self.bytes && size.is_multiple_of(512),
            "The image does not fit this card or its sector size."
        );
        ensure!(
            cards()?.contains(self),
            "The selected card changed. Scan again."
        );
        Ok(())
    }
}

fn whole(name: &str) -> bool {
    name.strip_prefix("disk")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn candidate(disk: &str, info: &Value, id: u64) -> Option<Card> {
    let protocol = info["BusProtocol"].as_str()?;
    let sd = matches!(protocol, "Secure Digital" | "SD");
    if !whole(disk)
        || id == 0
        || info["DeviceIdentifier"] != disk
        || info["WholeDisk"] != true
        || info["RemovableMedia"] != true
        || info["WritableMedia"] != true
        || info["Ejectable"] != true
        || info["OSInternalMedia"] == true
        || !(sd || (protocol == "USB" && info["Internal"] == false))
    {
        return None;
    }
    let bytes = info["TotalSize"].as_u64()?;
    let block = info["DeviceBlockSize"].as_u64()?;
    // The exported MBR uses 512-byte logical sectors.
    if bytes == 0 || block != 512 {
        return None;
    }
    Some(Card {
        disk: disk.into(),
        id,
        bytes,
        name: info["MediaName"].as_str()?.to_owned(),
    })
}

fn diskutil(args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("/usr/sbin/diskutil")
        .args(args)
        .output()
        .context("Launch diskutil")?;
    if !out.status.success() {
        let message = format!(
            "diskutil {} failed ({}). {} {}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        );
        if message.contains("Operation not permitted") || message.contains("Permission denied") {
            return Err(DiskAccessDenied(message).into());
        }
        anyhow::bail!(message);
    }
    Ok(out.stdout)
}

fn metadata(args: &[&str]) -> Result<Value> {
    use std::process::Stdio;
    let plist = diskutil(args)?;
    let mut convert = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Start plutil to read disk information")?;
    convert.stdin.take().unwrap().write_all(&plist)?;
    let out = convert.wait_with_output()?;
    ensure!(
        out.status.success(),
        "Cannot decode diskutil {} output. {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).context("Parse disk information from plutil")
}

pub fn cards() -> Result<Vec<Card>> {
    let list = metadata(&["list", "-plist", "physical"])?;
    let mut cards = vec![];
    for item in list["AllDisksAndPartitions"]
        .as_array()
        .context("Missing physical disk list")?
    {
        let Some(disk) = item["DeviceIdentifier"].as_str().filter(|s| whole(s)) else {
            continue;
        };
        let name = CString::new(disk)?;
        let id = unsafe { media_id(name.as_ptr()) };
        let info = metadata(&["info", "-plist", disk])?;
        if let Some(card) = candidate(disk, &info, id) {
            cards.push(card);
        }
    }
    Ok(cards)
}

// Only a denial at the raw device boundary should trigger the privacy prompt.
// Permission errors on the source video or the local socket have other remedies.
#[derive(Debug)]
pub struct DiskAccessDenied(String);

impl std::fmt::Display for DiskAccessDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for DiskAccessDenied {}

fn device_error(error: std::io::Error) -> anyhow::Error {
    match error.raw_os_error() {
        Some(libc::EPERM | libc::EACCES) => anyhow::Error::new(error).context(DiskAccessDenied(
            "macOS denied direct disk access. Check Privacy & Security → Full Disk Access".into(),
        )),
        Some(libc::EBUSY) => anyhow::Error::new(error)
            .context("The disk is busy. Close other apps using it and retry"),
        Some(libc::EROFS) => {
            anyhow::Error::new(error).context("The disk is read-only. Check the adapter lock")
        }
        Some(libc::ENXIO | libc::ENODEV) => anyhow::Error::new(error)
            .context("The reader or card disconnected. Reinsert it and refresh"),
        _ => error.into(),
    }
}

fn send_card(disk: &str, id: u64, path: &std::ffi::OsStr) -> Result<()> {
    ensure!(
        whole(disk) && id != 0,
        "Invalid disk identifier or media identity"
    );
    // Repeat the physical, removable and writable checks after authentication.
    let list = metadata(&["list", "-plist", "physical"])
        .context("Recheck physical disks after administrator approval")?;
    ensure!(
        list["AllDisksAndPartitions"]
            .as_array()
            .is_some_and(|items| items.iter().any(|v| v["DeviceIdentifier"] == disk)),
        "{disk} is no longer a physical disk. Refresh the card list."
    );
    let name = CString::new(disk)?;
    let current = || unsafe { media_id(name.as_ptr()) };
    ensure!(
        current() == id,
        "The card at {disk} changed during approval. Refresh the card list."
    );
    let info = metadata(&["info", "-plist", disk])
        .with_context(|| format!("Recheck {disk} after administrator approval"))?;
    ensure!(
        info["WritableMedia"] != false,
        "{disk} is read-only. Check the adapter lock."
    );
    if candidate(disk, &info, id).is_none() {
        anyhow::bail!(
            "{disk} failed the removable card checks. Protocol {}, internal {}, whole {}, removable {}, writable {}, ejectable {}, OS internal {}, block size {}, size {}, name {}.",
            info["BusProtocol"],
            info["Internal"],
            info["WholeDisk"],
            info["RemovableMedia"],
            info["WritableMedia"],
            info["Ejectable"],
            info["OSInternalMedia"],
            info["DeviceBlockSize"],
            info["TotalSize"],
            info["MediaName"]
        );
    }
    let socket = UnixStream::connect(path).context("Connect to the installer's local socket")?;
    let device = format!("/dev/r{disk}");
    ensure!(current() == id, "The card changed before opening {device}.");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_EXCL | libc::O_NOFOLLOW)
        .open(&device)
        .map_err(device_error)
        .with_context(|| format!("Open {device} for exclusive read/write access"))?;
    ensure!(current() == id, "The card changed while opening {device}.");
    if unsafe { pass_fd(socket.as_raw_fd(), file.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error()).context("Send the open card to the installer");
    }
    Ok(())
}

// Return helper failures as data so AppleScript cannot conflate errno 1
// with cancelled authentication or replace the failed operation with a line number.
#[derive(serde::Serialize, serde::Deserialize, Debug)]
enum HelperReply {
    Opened,
    Failed { detail: String, denied: bool },
}

impl HelperReply {
    fn from_result(result: Result<()>) -> Self {
        match result {
            Ok(()) => Self::Opened,
            Err(error) => Self::Failed {
                denied: error.is::<DiskAccessDenied>(),
                detail: format!("{error:#}"),
            },
        }
    }
}

pub fn handle_helper() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--open-card")) {
        return;
    }
    let result = (|| -> Result<()> {
        let disk = args.next().context("Missing disk identifier")?;
        let id = args.next().context("Missing media identity")?;
        let path = args.next().context("Missing installer socket")?;
        send_card(
            disk.to_str().context("Invalid disk name")?,
            id.to_str()
                .context("Invalid media identity")?
                .parse()
                .context("Parse media identity")?,
            &path,
        )
    })();
    println!(
        "{}",
        serde_json::to_string(&HelperReply::from_result(result)).unwrap()
    );
    std::process::exit(0);
}

fn check_reply(output: &[u8]) -> Result<()> {
    if output.trim_ascii() == b"cancelled" {
        anyhow::bail!("Administrator approval was cancelled. No data was written.");
    }
    match serde_json::from_slice(output)
        .context("Invalid response from the administrator helper")?
    {
        HelperReply::Opened => Ok(()),
        HelperReply::Failed { detail, denied } => {
            if denied {
                return Err(DiskAccessDenied(detail).into());
            }
            anyhow::bail!(detail)
        }
    }
}

const AUTHORIZE: &str = r#"on run argv
        set cmd to quoted form of (item 1 of argv) & " --open-card " & quoted form of (item 2 of argv) & " " & quoted form of (item 3 of argv) & " " & quoted form of (item 4 of argv)
        try
            return do shell script cmd with administrator privileges
        on error number -128
            return "cancelled"
        end try
    end run"#;

fn open_card(card: &Card) -> Result<File> {
    let dir = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in("/private/tmp")
        .context("Create the private card handoff directory")?;
    let path = dir.path().join("card");
    let listener = UnixListener::bind(&path).context("Create the local card handoff socket")?;
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", AUTHORIZE])
        .arg(std::env::current_exe()?)
        .arg(&card.disk)
        .arg(card.id.to_string())
        .arg(path)
        .output()
        .context("Start the macOS administrator prompt")?;
    ensure!(
        out.status.success(),
        "Administrator command failed ({}). {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    check_reply(&out.stdout)?;
    listener.set_nonblocking(true)?;
    let (socket, _) = listener
        .accept()
        .context("Accept the administrator helper connection")?;
    let fd = unsafe { receive_disk(socket.as_raw_fd()) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error())
            .context("Receive the open card from the administrator helper");
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let device = file
        .metadata()
        .context("Inspect the device returned by the administrator helper")?;
    let expected = std::fs::metadata(format!("/dev/r{}", card.disk))
        .context("Recheck the raw device after opening")?;
    let name = CString::new(card.disk.as_str())?;
    ensure!(
        device.file_type().is_char_device()
            && device.rdev() == expected.rdev()
            && unsafe { media_id(name.as_ptr()) } == card.id,
        "The open device no longer matches the selected card. Refresh and select it again."
    );
    Ok(file)
}

fn transfer(
    mut source: impl Read,
    mut dest: impl Write,
    bytes: u64,
    phase: &str,
    progress: &impl Fn((String, Option<u8>)),
) -> Result<String> {
    let mut buf = vec![0; 4 * 1024 * 1024];
    let mut digest = Sha256::new();
    let mut done = 0;
    let mut last = None;
    while done < bytes {
        let percent = done * 100 / bytes;
        if last != Some(percent) {
            progress((phase.into(), Some(percent as u8)));
            last = Some(percent);
        }
        let len = (bytes - done).min(buf.len() as u64) as usize;
        source
            .read_exact(&mut buf[..len])
            .map_err(|err| {
                if phase == "Verifying card" {
                    device_error(err)
                } else {
                    err.into()
                }
            })
            .with_context(|| format!("{phase} failed reading a block at byte {done} of {bytes}"))?;
        digest.update(&buf[..len]);
        dest.write_all(&buf[..len])
            .map_err(device_error)
            .with_context(|| format!("{phase} failed writing a block at byte {done} of {bytes}"))?;
        done += len as u64;
    }
    progress((phase.into(), Some(100)));
    Ok(format!("{:x}", digest.finalize()))
}

fn verify(
    file: &mut File,
    bytes: u64,
    expected: &str,
    progress: &impl Fn((String, Option<u8>)),
) -> Result<()> {
    file.rewind()
        .context("Seek to the start of the card for verification")?;
    let hash = transfer(file, std::io::sink(), bytes, "Verifying card", progress)?;
    ensure!(
        hash == expected,
        "Verification failed. Write the card again before using it."
    );
    Ok(())
}

pub fn write_card(
    batch: &Batch,
    index: usize,
    card: &Card,
    progress: impl Fn((String, Option<u8>)),
) -> Result<()> {
    let status = |message| progress((message, None));
    let bytes = batch.images[index].bytes;
    card.check(bytes)
        .context("Check the selected card before image preparation")?;
    let (mut base, data) = batch
        .card_source(index, &status)
        .context("Prepare the card image before writing")?;
    let expected = transfer(
        base.stream(&data)?,
        std::io::sink(),
        bytes,
        "Checking image",
        &progress,
    )?;
    card.check(bytes)
        .context("Recheck the selected card before unmounting")?;
    status("Unmounting card…".into());
    diskutil(&["unmountDisk", &card.disk])?;
    card.check(bytes)
        .context("Recheck the selected card after unmounting")?;
    status("Waiting for administrator approval…".into());
    let mut target =
        open_card(card).with_context(|| format!("Accessing /dev/r{} before writing", card.disk))?;
    let hash = transfer(
        base.stream(&data)?,
        &mut target,
        bytes,
        "Writing card",
        &progress,
    )
    .context("Write failed. Do not use this card until rewritten")?;
    ensure!(
        hash == expected,
        "Image changed during writing. Write the card again."
    );
    status("Flushing card…".into());
    if unsafe { flush_disk(target.as_raw_fd()) } != 0 {
        return Err(device_error(std::io::Error::last_os_error())).context("Could not flush card");
    }
    verify(&mut target, bytes, &expected, &progress)
        .context("Card written but verification failed")?;
    drop(target);
    status("Ejecting card…".into());
    let name = CString::new(card.disk.as_str())?;
    ensure!(
        unsafe { media_id(name.as_ptr()) } == card.id,
        "Card verified but device changed before eject."
    );
    diskutil(&["eject", &card.disk]).context("Card verified. Eject manually before removing")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{image::Board, provision};

    #[test]
    fn helper_preserves_device_failures_and_only_prompts_for_denials() -> Result<()> {
        for (code, hint, prompt) in [
            (libc::EPERM, "Full Disk Access", true),
            (libc::EACCES, "Full Disk Access", true),
            (libc::EBUSY, "busy", false),
            (libc::EROFS, "read-only", false),
            (libc::ENXIO, "disconnected", false),
            (libc::EIO, "os error", false),
        ] {
            let failure =
                device_error(std::io::Error::from_raw_os_error(code)).context("Open /dev/rdisk4");
            let reply = HelperReply::from_result(Err(failure));
            let error = check_reply(&serde_json::to_vec(&reply)?)
                .unwrap_err()
                .context("Accessing card");
            let message = format!("{error:#}");
            assert!(
                message.contains("Open /dev/rdisk4")
                    && message.contains(hint)
                    && message.contains(&format!("os error {code}")),
                "{message}"
            );
            assert_eq!(error.is::<DiskAccessDenied>(), prompt);
        }
        Ok(())
    }

    #[test]
    fn distinguish_cancellation_and_local_failures() -> Result<()> {
        check_reply(b"\"Opened\"\n")?;
        let cancelled = check_reply(b"cancelled\n").unwrap_err();
        assert!(cancelled.to_string().contains("cancelled"));
        assert!(!cancelled.is::<DiskAccessDenied>());
        let socket = std::io::Error::from_raw_os_error(libc::EACCES);
        let reply = HelperReply::from_result(Err(socket).context("Connect socket"));
        let error = check_reply(&serde_json::to_vec(&reply)?).unwrap_err();
        assert!(!error.is::<DiskAccessDenied>());
        assert!(error.to_string().contains("Connect socket"));
        assert!(check_reply(b"").is_err());
        assert!(send_card("disk1s2", 1, "".as_ref()).is_err());
        Ok(())
    }

    #[test]
    fn transfer_errors_include_phase_and_block_offset() {
        let error = transfer(
            &[42u8; 10][..],
            std::io::sink(),
            512,
            "Verifying card",
            &drop,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Verifying card failed reading a block at byte 0 of 512")
        );
        let error = transfer(
            &[42u8; 512][..],
            &mut [0u8; 10][..],
            512,
            "Writing card",
            &drop,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Writing card failed writing a block at byte 0 of 512")
        );
    }

    #[test]
    fn passes_open_file_after_sender_exits() -> Result<()> {
        let (sender, socket) = std::os::unix::net::UnixStream::pair()?;
        {
            let mut source = tempfile::tempfile()?;
            source.write_all(b"example")?;
            source.rewind()?;
            assert_eq!(
                unsafe { pass_fd(sender.as_raw_fd(), source.as_raw_fd()) },
                0
            );
        }
        drop(sender);
        let fd = unsafe { receive_disk(socket.as_raw_fd()) };
        assert!(fd >= 0);
        let mut file = unsafe { File::from_raw_fd(fd) };
        let mut contents = String::new();
        file.read_to_string(&mut contents)?;
        assert_eq!(contents, "example");
        Ok(())
    }

    #[test]
    fn filters_disks() {
        let info = serde_json::json!({"DeviceIdentifier":"disk5","BusProtocol":"USB","Internal":false,
            "WholeDisk":true,"WritableMedia":true,"RemovableMedia":true,"Ejectable":true,
            "TotalSize":8000000000u64,"DeviceBlockSize":512,"MediaName":"Reader"});
        let card = candidate("disk5", &info, 1).unwrap();
        assert_ne!(card, candidate("disk5", &info, 2).unwrap());
        assert!(card.check(card.bytes + 512).is_err());
        assert!(card.check(513).is_err());
        assert!(candidate("disk5", &info, 0).is_none());
        for key in [
            "WholeDisk",
            "WritableMedia",
            "RemovableMedia",
            "Ejectable",
            "Internal",
        ] {
            let mut bad = info.clone();
            bad[key] = Value::Bool(key == "Internal");
            assert!(candidate("disk5", &bad, 1).is_none());
        }
        for bad in ["disk5s1", "disk", "/dev/disk5", "disk1;echo"] {
            assert!(!whole(bad));
        }
    }

    #[test]
    fn checks_written_range_and_detects_corruption() -> Result<()> {
        let bytes = vec![42u8; 4194304 + 512];
        let size = bytes.len() as u64;
        let expected = format!("{:x}", Sha256::digest(&bytes));
        let mut file = tempfile::tempfile()?;
        file.set_len(size + 512)?;
        assert_eq!(
            transfer(&bytes[..], &mut file, size, "write", &drop)?,
            expected
        );
        verify(&mut file, size, &expected, &drop)?;
        file.rewind()?;
        file.write_all(&[0])?;
        assert!(verify(&mut file, size, &expected, &drop).is_err());
        file.set_len(512)?;
        assert!(verify(&mut file, size, &expected, &drop).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires a Zero 2 W base, generated media and installer tools"]
    fn direct_stream_matches_saved_image() -> Result<()> {
        check_card_stream(provision::Network::Wifi(provision::Wifi {
            country: "AU".into(),
            ssid: "test".into(),
            password: "test-pass".into(),
            hidden: false,
        }))
    }

    #[test]
    #[ignore = "requires a private Wi-Fi base, generated media and installer tools"]
    fn direct_private_stream_matches_saved_image() -> Result<()> {
        check_card_stream(provision::Network::Private {
            country: "AU".into(),
        })
    }

    fn check_card_stream(network: provision::Network) -> Result<()> {
        use std::io::Seek;
        let board = Board::Zero2w;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/player-a.mp4");
        let clip = provision::inspect_clip(&path, |_| {})?;
        let request = provision::ExportRequest {
            dashboard: None,
            developer: None,
            base_images: [(
                board,
                crate::image::Source::Local(std::env::var("VIDEO_SYNC_TEST_BASE")?.into()),
            )]
            .into(),
            players: ["west", "east"]
                .map(|name| provision::Player {
                    name: name.into(),
                    board,
                    video: clip.clone(),
                })
                .into(),
            network,
        };
        let (batch, _) = provision::prepare(request, &drop)?;
        let (mut base, data) = batch.card_source(0, &drop)?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("reference.img");
        let bytes = base.write(&data, &path)?;
        assert_eq!(batch.images[0].bytes, bytes);
        let expected = crate::image::sha256(&File::open(&path)?)?;
        let mut target = tempfile::tempfile()?;
        let updates = std::cell::RefCell::new(Vec::new());
        let report = |event| updates.borrow_mut().push(event);
        assert_eq!(
            transfer(
                base.stream(&data)?,
                std::io::sink(),
                bytes,
                "Checking image",
                &report
            )?,
            expected
        );
        assert_eq!(
            transfer(
                base.stream(&data)?,
                &mut target,
                bytes,
                "Writing card",
                &report
            )?,
            expected
        );
        verify(&mut target, bytes, &expected, &report)?;
        assert_eq!(target.stream_position()?, bytes);
        for stage in ["Checking image", "Writing card", "Verifying card"] {
            let values: Vec<_> = updates
                .borrow()
                .iter()
                .filter(|(name, _)| name == stage)
                .map(|(_, p)| p.unwrap())
                .collect();
            assert_eq!(values.first(), Some(&0));
            assert_eq!(values.last(), Some(&100));
            assert!(values.windows(2).all(|a| a[0] < a[1]));
        }
        Ok(())
    }

    #[test]
    #[ignore = "read-only test requiring macOS Disk Arbitration"]
    fn discover() -> Result<()> {
        let list = metadata(&["list", "-plist", "physical"])?;
        for item in list["AllDisksAndPartitions"].as_array().unwrap() {
            let disk = CString::new(item["DeviceIdentifier"].as_str().unwrap())?;
            assert_ne!(unsafe { media_id(disk.as_ptr()) }, 0);
        }
        println!("{:?}", cards()?);
        Ok(())
    }
}
