//! Exact constant video rates. Whole rates retain their original JSON encoding.
use anyhow::{Result, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate(u32, u32);

impl FrameRate {
    pub const THIRTY: Self = Self(30, 1);
    pub const SUPPORTED: [Self; 5] = [
        Self(24000, 1001),
        Self(24, 1),
        Self(25, 1),
        Self(30000, 1001),
        Self::THIRTY,
    ];

    pub fn max_gop(self) -> u32 {
        2 * self.0 / self.1
    }

    #[cfg(feature = "gstreamer")]
    pub(crate) fn one_second(self) -> u32 {
        self.0.div_ceil(self.1)
    }

    #[cfg(feature = "gstreamer")]
    pub(crate) fn caps_rate(self) -> gstreamer::Fraction {
        gstreamer::Fraction::new(self.0 as i32, self.1 as i32)
    }

    // Scale the absolute index once. Seek upward so SNAP_BEFORE includes
    // a keyframe whose exact timestamp lies between two nanoseconds.
    pub fn timestamp(self, frame: u64) -> u64 {
        (self.scaled(frame) / u128::from(self.0)) as u64
    }
    pub fn seek_timestamp(self, frame: u64) -> u64 {
        self.scaled(frame).div_ceil(u128::from(self.0)) as u64
    }
    fn scaled(self, frame: u64) -> u128 {
        u128::from(frame) * 1_000_000_000 * u128::from(self.1)
    }
}

impl From<FrameRate> for f64 {
    fn from(rate: FrameRate) -> f64 {
        f64::from(rate.0) / f64::from(rate.1)
    }
}

impl fmt::Display for FrameRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self(24000, 1001) => f.write_str("23.976"),
            Self(30000, 1001) => f.write_str("29.97"),
            _ => self.0.fmt(f),
        }
    }
}

impl FromStr for FrameRate {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        let (n, d) = match s {
            "23.976" => (24000, 1001),
            "29.97" => (30000, 1001),
            _ => {
                let (n, d) = s.split_once('/').unwrap_or((s, "1"));
                (n.parse::<u32>()?, d.parse::<u32>()?)
            }
        };
        for rate in Self::SUPPORTED {
            if d != 0 && u64::from(n) * u64::from(rate.1) == u64::from(d) * u64::from(rate.0) {
                return Ok(rate);
            }
        }
        bail!("expected constant 23.976, 24, 25, 29.97 or 30 fps")
    }
}

impl Serialize for FrameRate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.1 == 1 {
            serializer.serialize_u32(self.0)
        } else {
            serializer.serialize_str(&format!("{}/{}", self.0, self.1))
        }
    }
}

impl<'de> Deserialize<'de> for FrameRate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Rate {
            Whole(u32),
            Text(String),
        }
        let text = match Rate::deserialize(deserializer)? {
            Rate::Whole(n) => n.to_string(),
            Rate::Text(s) => s,
        };
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_rates_and_legacy_encoding() {
        for ((rate, wire), limit) in FrameRate::SUPPORTED
            .into_iter()
            .zip([r#""24000/1001""#, "24", "25", r#""30000/1001""#, "30"])
            .zip([47, 48, 50, 59, 60])
        {
            assert_eq!(serde_json::to_string(&rate).unwrap(), wire);
            assert_eq!(serde_json::from_str::<FrameRate>(wire).unwrap(), rate);
            assert_eq!(rate.to_string().parse::<FrameRate>().unwrap(), rate);
            assert_eq!(rate.max_gop(), limit);
            let frame = u64::from(rate.0) * 10000;
            assert_eq!(
                rate.timestamp(frame),
                u64::from(rate.1) * 10_000_000_000_000
            );
            assert!(rate.seek_timestamp(frame - 1) - rate.timestamp(frame - 1) <= 1);
        }
        for invalid in ["0", "0/0", "30/0", "2997/100", "24001/1001", "60"] {
            assert!(invalid.parse::<FrameRate>().is_err());
        }
    }
}
