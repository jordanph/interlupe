use crate::rate::FrameRate;
use anyhow::{Result, ensure};

/// The absolute frame index never resets at a loop boundary.
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    pub start: f64,
    pub fps: FrameRate,
    pub frames: u32,
}

impl Timeline {
    pub fn new(start: f64, fps: FrameRate, frames: u32) -> Result<Self> {
        ensure!(start.is_finite() && frames > 0, "invalid timeline");
        Ok(Self { start, fps, frames })
    }

    pub fn absolute_frame(self, now: f64) -> i64 {
        let frame = ((now - self.start) * f64::from(self.fps)).floor() as i64;
        // Subtraction can round a deadline just below its own frame boundary.
        if now >= self.due(frame.saturating_add(1)) {
            frame.saturating_add(1)
        } else if now < self.due(frame) {
            frame.saturating_sub(1)
        } else {
            frame
        }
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
    fn exact_deadlines_across_long_runs() {
        for fps in FrameRate::SUPPORTED {
            let timeline = Timeline::new(123456.789, fps, 120).unwrap();
            for frame in [-1, 0, 1, 119, 120, 121, 1_000_000, 100_000_000] {
                let due = timeline.due(frame);
                assert_eq!(timeline.absolute_frame(due), frame);
                assert_eq!(timeline.absolute_frame(due - 1e-6), frame - 1);
            }
        }
    }

    #[test]
    fn future_start_and_many_loops() {
        let t = Timeline::new(100.0, FrameRate::THIRTY, 90).unwrap();
        assert_eq!(t.absolute_frame(99.0), -30);
        assert_eq!(t.position(t.absolute_frame(103.0)), (1, 0));
        assert_eq!(t.position(900_089), (10_000, 89));
        assert_eq!(t.due(900_000), 30_100.0);
        assert!(Timeline::new(0.0, FrameRate::THIRTY, 0).is_err());
    }
}
