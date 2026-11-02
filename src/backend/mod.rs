use std::path::Path;

use anyhow::Result;
use clap::ValueEnum;

use crate::protocol::Session;

#[cfg(feature = "gstreamer")]
mod decode;
#[cfg(feature = "gstreamer")]
mod display;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BackendKind {
    Simulate,
    Gstreamer,
    /// Submit timeline-selected decoded frames directly to DRM/KMS HDMI output.
    Kms,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Decoder {
    #[value(name = "avdec_h264")]
    Software,
    #[value(name = "v4l2h264dec")]
    V4l2,
}

impl Decoder {
    pub fn factory(self) -> &'static str {
        match self {
            Self::Software => "avdec_h264",
            Self::V4l2 => "v4l2h264dec",
        }
    }
}

pub trait PlaybackBackend {
    fn measurement(&self) -> &'static str;
    fn prepare(&mut self, session: &Session, deadline: f64) -> Result<()>;
    fn deliver(&mut self, absolute: i64) -> Result<()>;
    fn prepare_ahead(&mut self, absolute: i64) -> Result<()>;
    fn finish(&mut self) -> Result<Option<serde_json::Value>> {
        Ok(None)
    }
}

struct Simulation;

impl PlaybackBackend for Simulation {
    fn measurement(&self) -> &'static str {
        "scheduler_dispatch"
    }
    fn prepare(&mut self, _: &Session, _: f64) -> Result<()> {
        Ok(())
    }
    fn deliver(&mut self, _: i64) -> Result<()> {
        Ok(())
    }
    fn prepare_ahead(&mut self, _: i64) -> Result<()> {
        Ok(())
    }
}

pub fn create(
    kind: BackendKind,
    path: &Path,
    decoder: Decoder,
) -> Result<Box<dyn PlaybackBackend>> {
    match kind {
        BackendKind::Simulate => Ok(Box::new(Simulation)),
        BackendKind::Gstreamer | BackendKind::Kms => {
            #[cfg(feature = "gstreamer")]
            {
                match kind {
                    BackendKind::Kms => Ok(Box::new(display::GstDisplay::new(path, decoder)?)),
                    _ => Ok(Box::new(decode::GstDecode::new(path, decoder)?)),
                }
            }
            #[cfg(not(feature = "gstreamer"))]
            {
                let _ = (path, decoder);
                anyhow::bail!("GStreamer backend requires a build with --features gstreamer");
            }
        }
    }
}
