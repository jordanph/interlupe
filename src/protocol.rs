use crate::rate::FrameRate;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{BufRead, Write};

pub const MAX_MESSAGE: usize = 65_536;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    #[serde(default)]
    pub transport: crate::dashboard::Transport,
    pub session_id: String,
    pub sequence: u64,
    pub fps: FrameRate,
    pub frames: u32,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Prepare,
    Ready,
    Poll,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_ack: Option<String>,
    pub node: String,
    pub action: Action,
    pub session_id: Option<String>,
    pub sequence: Option<u64>,
    pub fps: Option<FrameRate>,
    pub frames: Option<u32>,
}

impl Request {
    pub fn new(node: &str, action: Action, session: Option<&Session>) -> Self {
        Self {
            control_ack: None,
            node: node.into(),
            action,
            session_id: session.map(|s| s.session_id.clone()),
            sequence: session.map(|s| s.sequence),
            fps: session.map(|s| s.fps),
            frames: session.map(|s| s.frames),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<crate::dashboard::Offer>,
    pub config: Session,
    pub ready: Vec<String>,
    pub received: f64,
    pub sent: f64,
}

pub fn read_message<T: DeserializeOwned>(reader: impl BufRead) -> Result<T> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_MESSAGE + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if bytes.is_empty() {
        return Err(
            std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "connection closed").into(),
        );
    }
    ensure!(
        bytes.len() <= MAX_MESSAGE && bytes.last() == Some(&b'\n'),
        "invalid message size or missing newline"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn write_message(writer: &mut impl Write, value: &impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unbounded_or_unterminated_messages() {
        assert!(read_message::<serde_json::Value>(&b"{}"[..]).is_err());
        assert!(read_message::<serde_json::Value>(&vec![b' '; MAX_MESSAGE + 1][..]).is_err());
        assert!(read_message::<serde_json::Value>(&b"{}\n"[..]).is_ok());
    }
}
