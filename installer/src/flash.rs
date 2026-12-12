use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, c_char},
    fs::File,
    io::{Read, Seek, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        io::{AsRawFd, FromRawFd},
        net::UnixListener,
    },
    path::Path,
    process::Command,
};

use crate::provision::ExportedImage;

unsafe extern "C" {
    fn media_id(name: *const c_char) -> u64;
    fn send_disk(name: *const c_char, expected: u64, path: *const c_char) -> i32;
    fn receive_disk(sock: i32) -> i32;
    fn flush_disk(fd: i32) -> i32;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    disk: String,
    id: u64,
    name: String,
    pub bytes: u64,
    block: u64,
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
            size > 0 && size <= self.bytes && size.is_multiple_of(self.block),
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
    if bytes == 0 || !matches!(block, 512 | 4096) {
        return None;
    }
    Some(Card {
        disk: disk.into(),
        id,
        bytes,
        block,
        name: info["MediaName"].as_str()?.to_owned(),
    })
}

fn diskutil(args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("/usr/sbin/diskutil").args(args).output()?;
    ensure!(
        out.status.success(),
        "diskutil {} failed. {} {}",
        args[0],
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    Ok(out.stdout)
}

fn metadata(args: &[&str]) -> Result<Value> {
    use std::process::Stdio;
    let plist = diskutil(args)?;
    let mut convert = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    convert.stdin.take().unwrap().write_all(&plist)?;
    let out = convert.wait_with_output()?;
    ensure!(out.status.success(), "Cannot read disk information.");
    Ok(serde_json::from_slice(&out.stdout)?)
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

pub fn handle_helper() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--open-card")) {
        return;
    }
    let mut open = || -> Option<i32> {
        let disk = args.next()?.into_string().ok()?;
        if !whole(&disk) {
            return None;
        }
        let id: u64 = args.next()?.to_str()?.parse().ok()?;
        // Repeat eligibility checks after the administrator prompt.
        cards()
            .ok()?
            .into_iter()
            .find(|card| card.disk == disk && card.id == id)?;
        let disk = CString::new(disk).ok()?;
        let path = CString::new(args.next()?.to_str()?).ok()?;
        Some(unsafe { send_disk(disk.as_ptr(), id, path.as_ptr()) })
    };
    if open() != Some(0) {
        eprintln!(
            "Cannot open the selected card. Check the reader, permissions and write protection."
        );
        std::process::exit(1);
    }
    std::process::exit(0);
}

fn open_card(card: &Card) -> Result<File> {
    let dir = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in("/private/tmp")?;
    let path = dir.path().join("card");
    let listener = UnixListener::bind(&path)?;
    let out = Command::new("/usr/bin/osascript").args(["-e", r#"on run argv
        set cmd to quoted form of (item 1 of argv) & " --open-card " & quoted form of (item 2 of argv) & " " & quoted form of (item 3 of argv) & " " & quoted form of (item 4 of argv)
        do shell script cmd with administrator privileges
    end run"#]).arg(std::env::current_exe()?).arg(&card.disk).arg(card.id.to_string()).arg(path).output()?;
    ensure!(
        out.status.success(),
        "Card access cancelled or denied. {}",
        String::from_utf8_lossy(&out.stderr)
    );
    listener.set_nonblocking(true)?;
    let (socket, _) = listener.accept()?;
    let fd = unsafe { receive_disk(socket.as_raw_fd()) };
    ensure!(fd >= 0, "Could not receive card access.");
    let file = unsafe { File::from_raw_fd(fd) };
    let device = file.metadata()?;
    let expected = std::fs::metadata(format!("/dev/r{}", card.disk))?;
    let name = CString::new(card.disk.as_str())?;
    ensure!(
        device.file_type().is_char_device()
            && device.rdev() == expected.rdev()
            && unsafe { media_id(name.as_ptr()) } == card.id,
        "Invalid card device."
    );
    Ok(file)
}

fn transfer(
    mut source: impl Read,
    mut dest: impl Write,
    bytes: u64,
    phase: &str,
    progress: &impl Fn(String),
) -> Result<String> {
    let mut buf = vec![0; 4 * 1024 * 1024];
    let mut digest = Sha256::new();
    let mut done = 0;
    let mut last = None;
    while done < bytes {
        let percent = done * 100 / bytes;
        if last != Some(percent) {
            progress(format!("{phase}… {percent}%"));
            last = Some(percent);
        }
        let len = (bytes - done).min(buf.len() as u64) as usize;
        source.read_exact(&mut buf[..len])?;
        digest.update(&buf[..len]);
        dest.write_all(&buf[..len])?;
        done += len as u64;
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn verify(
    file: &mut File,
    image: &ExportedImage,
    phase: &str,
    progress: &impl Fn(String),
) -> Result<()> {
    file.rewind()?;
    let hash = transfer(file, std::io::sink(), image.bytes, phase, progress)?;
    ensure!(
        hash == image.sha256,
        "{phase} failed. The checksum differs from the exported image."
    );
    Ok(())
}

pub fn write_card(
    path: &Path,
    image: &ExportedImage,
    card: &Card,
    progress: impl Fn(String),
) -> Result<()> {
    let mut source = File::open(path)?;
    let meta = source.metadata()?;
    ensure!(
        meta.is_file() && meta.len() == image.bytes,
        "Image size changed. Export again."
    );
    verify(&mut source, image, "Checking image", &progress)?;
    source.rewind()?;
    card.check(image.bytes)?;
    progress("Unmounting card…".into());
    diskutil(&["unmountDisk", &card.disk])?;
    card.check(image.bytes)?;
    progress("Waiting for administrator approval…".into());
    let mut target = open_card(card)?;
    let hash = transfer(source, &mut target, image.bytes, "Writing card", &progress)
        .context("Write failed. Do not use this card until rewritten")?;
    ensure!(
        hash == image.sha256,
        "Image changed during writing. Export and write again."
    );
    progress("Flushing card…".into());
    if unsafe { flush_disk(target.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error()).context("Could not flush card");
    }
    verify(&mut target, image, "Verifying card", &progress)?;
    drop(target);
    progress("Ejecting card…".into());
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
    use crate::image::Board;

    #[test]
    fn passes_open_file_after_sender_exits() -> Result<()> {
        unsafe extern "C" {
            fn pass_fd(sock: i32, fd: i32) -> i32;
        }
        let dir = tempfile::tempdir_in("/private/tmp")?;
        let path = dir.path().join("test");
        let listener = UnixListener::bind(&path)?;
        {
            let sender = std::os::unix::net::UnixStream::connect(&path)?;
            let mut source = tempfile::tempfile()?;
            source.write_all(b"example")?;
            source.rewind()?;
            assert_eq!(
                unsafe { pass_fd(sender.as_raw_fd(), source.as_raw_fd()) },
                0
            );
        }
        let (socket, _) = listener.accept()?;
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
        let image = ExportedImage {
            name: "test".into(),
            board: Board::Pi4,
            hostname: None,
            filename: "test.img".into(),
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        let mut file = tempfile::tempfile()?;
        file.set_len(image.bytes + 512)?;
        assert_eq!(
            transfer(&bytes[..], &mut file, image.bytes, "write", &drop)?,
            image.sha256
        );
        verify(&mut file, &image, "verify", &drop)?;
        file.rewind()?;
        file.write_all(&[0])?;
        assert!(verify(&mut file, &image, "verify", &drop).is_err());
        file.set_len(512)?;
        assert!(verify(&mut file, &image, "verify", &drop).is_err());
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
