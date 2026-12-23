//! Stable fault codes shared by player telemetry, HDMI cards and Live monitor.
use serde::{Deserialize, Serialize};
use std::{fmt, fs, process::Command};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    Setup,
    Network,
    Video,
    Display,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?} failure")
    }
}

impl Fault {
    pub fn advice(self) -> &'static str {
        match self {
            Self::Setup => {
                "Player setup failed. Check that each SD card belongs to this installation and has a unique player name."
            }
            Self::Network => {
                "Cannot sync. Check that the other players are on and connected to the same network."
            }
            Self::Video => {
                "Cannot play the clip. Validate the original video in the installer and rewrite this SD card."
            }
            Self::Display => {
                "Cannot start the display. Check the HDMI cable, selected input and supported resolution."
            }
        }
    }

    fn card(self) -> &'static str {
        match self {
            Self::Setup => "setup-error",
            Self::Network => "network-error",
            Self::Video => "video-error",
            Self::Display => "display-error",
        }
    }
}

// Cluster startup can fail before the retry loop. Keep the onset in tmpfs
// across init respawns, but never carry it across a reboot or successful frame.
const STATE: &str = "/run/video-sync/failure";
const GRACE: f64 = 15.0;

fn onset(previous: Option<(Fault, f64, f64)>, fault: Fault, now: f64) -> f64 {
    match previous {
        Some((kind, first, last))
            if kind == fault && first <= last && last <= now && now - last <= 90.0 =>
        {
            first
        }
        _ => now,
    }
}

pub(crate) fn failed(fault: Fault) {
    if std::env::var_os("VIDEO_SYNC_SPLASH").is_none() {
        return;
    }
    let now = crate::clock::monotonic();
    let previous = fs::read(STATE)
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok());
    let first = onset(previous, fault, now);
    let _ = fs::write(STATE, serde_json::to_vec(&(fault, first, now)).unwrap());
    if now - first >= GRACE {
        // Only called once the session has released KMS. Never stop playback
        // to show a warning about peers or timing.
        let _ = Command::new("/usr/libexec/video-sync-splash")
            .arg(fault.card())
            .status();
    }
}

pub(crate) fn recovered() {
    if std::env::var_os("VIDEO_SYNC_SPLASH").is_some() {
        let _ = fs::remove_file(STATE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_same_failure_only() {
        let prior = Some((Fault::Video, 1., 8.));
        assert!(15.9 - onset(prior, Fault::Video, 15.9) < GRACE);
        assert_eq!(16. - onset(prior, Fault::Video, 16.), GRACE);
        assert_eq!(onset(prior, Fault::Network, 16.), 16.);
        assert_eq!(onset(None, Fault::Video, 16.), 16.);
        assert_eq!(onset(prior, Fault::Video, 120.), 120.);
    }
}
