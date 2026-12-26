use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

const SECTOR: u64 = 512;
fn data_entry(mbr: &[u8; 512]) -> usize {
    if mbr[498] == 0x83 { 494 } else { 478 }
}
const MIB: u64 = 1024 * 1024;

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum Board {
    Zero2w,
}

impl Board {
    pub const ALL: [Self; 1] = [Self::Zero2w];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zero2w => "Raspberry Pi Zero 2 W",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Zero2w => "zero2w",
        }
    }

    pub fn disk_signature(self) -> u32 {
        match self {
            Self::Zero2w => 0x5653594e,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Source {
    Local(PathBuf),
    Downloaded { path: PathBuf, sha256: String },
}

impl Source {
    pub fn path(&self) -> &Path {
        match self {
            Self::Local(path) | Self::Downloaded { path, .. } => path,
        }
    }

    pub fn open(&self, board: Board) -> Result<Base> {
        match self {
            Self::Local(path) => Base::open(path, board),
            Self::Downloaded { path, sha256 } => Base::verified(path, board, sha256),
        }
    }
}

pub struct Base {
    file: File,
    mbr: [u8; SECTOR as usize],
    data_start: u64,
}

impl Base {
    pub fn open(path: &Path, board: Board) -> Result<Self> {
        ensure!(path.is_file(), "select a regular base image file");
        let mut checksum = path.as_os_str().to_os_string();
        checksum.push(".provisioning.sha256");
        let checksum = fs::read_to_string(checksum).context(
            "keep the .provisioning.sha256 file beside the base image from make boot-image",
        )?;
        Self::verified(path, board, checksum.trim())
    }

    pub fn verified(path: &Path, board: Board, expected: &str) -> Result<Self> {
        let mut file = File::open(path)?;
        ensure!(
            sha256(&file)? == expected,
            "the base image does not match its provisioning checksum"
        );
        file.rewind()?;
        let mut mbr = [0; SECTOR as usize];
        file.read_exact(&mut mbr)?;
        ensure!(
            mbr[510..] == [0x55, 0xaa]
                && mbr[450] == 0x0c
                && mbr[466] == 0x83
                && mbr[482] == 0x83
                && (mbr[494..510] == [0; 16] || mbr[498] == 0x83),
            "expected a base image with FAT boot, ext4 system, and ext4 data partitions"
        );
        let signature = u32::from_le_bytes(mbr[440..444].try_into()?);
        ensure!(
            signature == board.disk_signature(),
            "expected a base image for {}",
            board.label()
        );
        let mut end = 1;
        let entry_offset = data_entry(&mbr);
        for entry in mbr[446..entry_offset + 16].as_chunks::<16>().0 {
            let start = u64::from(u32::from_le_bytes(entry[8..12].try_into()?));
            let count = u64::from(u32::from_le_bytes(entry[12..16].try_into()?));
            ensure!(
                start >= end && count > 0,
                "invalid base image partition layout"
            );
            end = start + count;
        }
        ensure!(
            end * SECTOR <= file.metadata()?.len(),
            "truncated base image"
        );
        let data_start = u64::from(u32::from_le_bytes(
            mbr[entry_offset + 8..entry_offset + 12].try_into()?,
        ));
        Ok(Self {
            file,
            mbr,
            data_start,
        })
    }

    pub fn supports_dashboard(&mut self) -> Result<bool> {
        Ok(self.system_label()? == *b"vs-dashboard-v2\0")
    }
    pub fn supports_rates(&mut self) -> Result<bool> {
        Ok(self.supports_dashboard()?
            || self.system_label()? == *b"vs-dashboard-v1\0"
            || self.system_label()? == *b"vs-rates-v1\0\0\0\0\0")
    }

    pub fn supports_developer(&mut self) -> Result<bool> {
        Ok(self.supports_rates()? || self.system_label()? == *b"vs-developer-v1\0")
    }

    pub fn supports_private(&mut self) -> Result<bool> {
        Ok(self.supports_developer()? || self.system_label()? == *b"vs-private-v1\0\0\0")
    }

    pub fn supports_ethernet(&mut self) -> Result<bool> {
        Ok(self.supports_private()? || self.system_label()? == *b"vs-ethernet\0\0\0\0\0")
    }

    fn system_label(&mut self) -> Result<[u8; 16]> {
        let system_start = u32::from_le_bytes(self.mbr[470..474].try_into()?);
        // The Buildroot system volume label identifies available provisioning features.
        self.file.seek(SeekFrom::Start(
            u64::from(system_start) * SECTOR + 1024 + 120,
        ))?;
        let mut label = [0; 16];
        self.file.read_exact(&mut label)?;
        Ok(label)
    }

    pub fn image_size(&self, data_size: u64) -> Result<u64> {
        ensure!(data_size.is_multiple_of(SECTOR), "unaligned data partition");
        let sectors = data_size / SECTOR;
        ensure!(
            self.data_start + sectors <= u64::from(u32::MAX),
            "video exceeds the SD image format's capacity"
        );
        Ok(self.data_start * SECTOR + data_size)
    }

    // Recreate the same logical disk for file export, checksum and raw card I/O.
    pub fn stream<'a>(&'a mut self, mut data: &'a File) -> Result<impl Read + 'a> {
        let size = data.metadata()?.len();
        self.image_size(size)?;
        let mut mbr = self.mbr;
        let entry_offset = data_entry(&mbr);
        mbr[entry_offset + 12..entry_offset + 16]
            .copy_from_slice(&u32::try_from(size / SECTOR)?.to_le_bytes());
        self.file.seek(SeekFrom::Start(SECTOR))?;
        data.rewind()?;
        Ok(io::Cursor::new(mbr)
            .chain((&self.file).take((self.data_start - 1) * SECTOR))
            .chain(data.take(size)))
    }

    pub fn write(&mut self, data: &File, path: &Path) -> Result<u64> {
        let bytes = self.image_size(data.metadata()?.len())?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        ensure!(
            io::copy(&mut self.stream(data)?, &mut output)? == bytes,
            "the image source changed during export"
        );
        output.sync_all()?;
        Ok(bytes)
    }
}

pub struct Ext4 {
    mke2fs: PathBuf,
    debugfs: PathBuf,
    e2fsck: PathBuf,
}

impl Ext4 {
    pub fn find() -> Result<Self> {
        let install = "brew install e2fsprogs";
        Ok(Self {
            mke2fs: find_tool("mke2fs", install)?,
            debugfs: find_tool("debugfs", install)?,
            e2fsck: find_tool("e2fsck", install)?,
        })
    }

    pub fn size(video_size: u64) -> Result<u64> {
        // Allow for the ext4 journal, metadata and a little writable state on the Pi.
        let size = (video_size + video_size / 20 + 64 * MIB).div_ceil(MIB) * MIB;
        ensure!(
            size / SECTOR <= u64::from(u32::MAX) - 1024 * 1024,
            "video is too large"
        );
        Ok(size)
    }

    pub fn format(
        &self,
        content: &Path,
        video_size: u64,
        workspace: &Path,
    ) -> Result<NamedTempFile> {
        let size = Self::size(video_size)?;
        let data = NamedTempFile::new_in(workspace)?;
        data.as_file().set_len(size)?;
        run(Command::new(&self.mke2fs)
            .args([
                "-q",
                "-F",
                "-t",
                "ext4",
                "-b",
                "4096",
                "-m",
                "0",
                "-L",
                "video-data",
            ])
            .args(["-E", "root_owner=0:0", "-O", "^orphan_file"])
            .arg("-d")
            .arg(content)
            .arg(data.path()))?;
        for file in [
            "wpa_supplicant.conf",
            "private-wifi",
            "authorized_keys",
            "developer",
        ] {
            if !content.join(file).exists() {
                continue;
            }
            // mke2fs copies uid/gid from the Mac. Provisioning configuration belongs to root on the Pi.
            let mut commands = NamedTempFile::new_in(workspace)?;
            writeln!(commands, "set_inode_field /{file} uid 0")?;
            writeln!(commands, "set_inode_field /{file} gid 0")?;
            let response = run(Command::new(&self.debugfs)
                .args(["-w", "-f"])
                .arg(commands.path())
                .arg(data.path()))?;
            ensure!(
                response
                    .stderr
                    .split(|byte| *byte == b'\n')
                    .filter(|line| !line.is_empty())
                    .count()
                    <= 1,
                "could not set configuration ownership"
            );
        }
        run(Command::new(&self.e2fsck)
            .args(["-f", "-n"])
            .arg(data.path()))?;
        Ok(data)
    }
}

fn run(command: &mut Command) -> Result<std::process::Output> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().with_context(|| format!("run {name}"))?;
    ensure!(
        output.status.success(),
        "{name} failed: {} {}",
        String::from_utf8_lossy(&output.stderr).trim(),
        String::from_utf8_lossy(&output.stdout).trim()
    );
    Ok(output)
}

pub fn find_tool(name: &str, install: &str) -> Result<PathBuf> {
    let executable = std::env::current_exe().ok();
    let bundled = executable
        .as_deref()
        .and_then(Path::parent)
        .filter(|dir| dir.ends_with("Contents/MacOS"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let homebrew = [
        "/opt/homebrew/bin",
        "/opt/homebrew/opt/e2fsprogs/sbin",
        "/usr/local/bin",
        "/usr/local/opt/e2fsprogs/sbin",
    ];
    bundled
        .into_iter()
        .map(Path::to_path_buf)
        .chain(std::env::split_paths(&path))
        .chain(homebrew.into_iter().map(PathBuf::from))
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
        .with_context(|| format!("{name} is required. Install it with `{install}`."))
}

pub fn sha256(file: &File) -> Result<String> {
    let mut input = BufReader::with_capacity(MIB as usize, file);
    let mut digest = Sha256::new();
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        digest.update(bytes);
        let len = bytes.len();
        input.consume(len);
    }
    Ok(format!("{:x}", digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_label_preserves_older_features() -> Result<()> {
        let mut base = Base {
            file: tempfile::tempfile()?,
            mbr: [0; 512],
            data_start: 0,
        };
        for (label, rates) in [
            (b"vs-developer-v1\0", false),
            (b"vs-rates-v1\0\0\0\0\0", true),
        ] {
            base.file.seek(SeekFrom::Start(1024 + 120))?;
            base.file.write_all(label)?;
            assert_eq!(base.supports_rates()?, rates);
            assert!(
                base.supports_developer()?
                    && base.supports_private()?
                    && base.supports_ethernet()?
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_another_board_even_with_a_matching_checksum() -> Result<()> {
        let mut image = NamedTempFile::new()?;
        let mut mbr = [0u8; 512];
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        mbr[450] = 0x0c;
        mbr[466] = 0x83;
        mbr[482] = 0x83;
        image.write_all(&mbr)?;
        let digest = sha256(&File::open(image.path())?)?;
        let error = Base::verified(image.path(), Board::Zero2w, &digest)
            .err()
            .context("accepted an unknown board")?;
        assert!(error.to_string().contains("Zero 2 W"), "{error:#}");
        Ok(())
    }
}
