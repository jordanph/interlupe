use anyhow::{Result, ensure};

/// The absolute frame index never resets at a loop boundary.
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    pub start: f64,
    pub fps: u32,
    pub frames: u32,
}

impl Timeline {
    pub fn new(start: f64, fps: u32, frames: u32) -> Result<Self> {
        ensure!(
            start.is_finite() && fps > 0 && frames > 0,
            "invalid timeline"
        );
        Ok(Self { start, fps, frames })
    }

    pub fn absolute_frame(self, now: f64) -> i64 {
        ((now - self.start) * f64::from(self.fps)).floor() as i64
    }

    pub fn position(self, absolute: i64) -> (i64, i64) {
        (
            absolute.div_euclid(i64::from(self.frames)),
            absolute.rem_euclid(i64::from(self.frames)),
        )
    }

    pub fn due(self, absolute: i64) -> f64 {
        self.start + absolute as f64 / f64::from(self.fps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn future_start_and_many_loops() {
        let t = Timeline::new(100.0, 30, 90).unwrap();
        assert_eq!(t.absolute_frame(99.0), -30);
        assert_eq!(t.position(t.absolute_frame(103.0)), (1, 0));
        assert_eq!(t.position(900_089), (10_000, 89));
        assert_eq!(t.due(900_000), 30_100.0);
        assert!(Timeline::new(0.0, 30, 0).is_err());
    }
}
