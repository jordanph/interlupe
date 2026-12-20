//! Size-bounded JSONL telemetry, retaining current and one previous segment.
use anyhow::{Result, ensure};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub struct Telemetry {
    path: PathBuf,
    previous: PathBuf,
    file: File,
    size: u64,
    limit: u64,
    mirror: Option<Box<Telemetry>>,
}

impl Telemetry {
    pub fn new(path: &Path, limit: u64) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata()?.len();
        let mut previous = path.as_os_str().to_os_string();
        previous.push(".1");
        Ok(Self {
            path: path.into(),
            previous: previous.into(),
            file,
            size,
            limit,
            mirror: None,
        })
    }

    pub fn mirror(&mut self, path: &Path) {
        match Self::new(path, self.limit) {
            Ok(log) => self.mirror = Some(Box::new(log)),
            Err(error) => eprintln!("persistent log unavailable: {error}"),
        }
    }

    pub fn record(&mut self, value: &impl Serialize) -> Result<()> {
        let mut bytes = serde_json::to_vec(value)?;
        bytes.push(b'\n');
        self.append(&bytes)?;
        if let Some(log) = &mut self.mirror
            && let Err(error) = log.append(&bytes)
        {
            self.mirror = None;
            eprintln!("persistent logging stopped: {error}");
        }
        Ok(())
    }

    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() as u64 <= self.limit,
            "telemetry record exceeds log limit"
        );
        if self.size.saturating_add(bytes.len() as u64) > self.limit {
            // Opening the new path after rename keeps readers of the old segment valid.
            fs::rename(&self.path, &self.previous)?;
            self.file = File::create(&self.path)?;
            self.size = 0;
        }
        self.file.write_all(bytes)?;
        self.size += bytes.len() as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_and_reopen_stay_bounded_and_preserve_json_records() {
        let dir = std::env::temp_dir().join(format!("video-sync-log-{}", uuid::Uuid::new_v4()));
        let path = dir.join("health.jsonl");
        for _ in 0..3 {
            let mut log = Telemetry::new(&path, 128).unwrap();
            for i in 0..100 {
                log.record(&serde_json::json!({"index": i})).unwrap();
            }
        }
        for path in [&path, &dir.join("health.jsonl.1")] {
            let text = fs::read_to_string(path).unwrap();
            assert!(text.len() <= 128);
            assert!(text.ends_with('\n'));
            for line in text.lines() {
                serde_json::from_str::<serde_json::Value>(line).unwrap();
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
