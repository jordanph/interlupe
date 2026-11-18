use std::collections::VecDeque;

/// Same-host monotonic epoch for interoperability with the Python lab oracle.
/// Across machines only the estimated mapping may be used, never this epoch.
pub fn monotonic() -> f64 {
    // CPython uses mach_absolute_time on macOS (uptime excluding sleep), whereas
    // macOS CLOCK_MONOTONIC includes sleep. Match the lab oracle's native epoch.
    #[cfg(target_os = "macos")]
    let clock_id = libc::CLOCK_UPTIME_RAW;
    #[cfg(not(target_os = "macos"))]
    let clock_id = libc::CLOCK_MONOTONIC;
    read_clock(clock_id)
}

// Count time spent suspended so a resumed member cannot serve an old lease.
pub(crate) fn election_time() -> f64 {
    #[cfg(target_os = "linux")]
    let clock_id = libc::CLOCK_BOOTTIME;
    #[cfg(not(target_os = "linux"))]
    let clock_id = libc::CLOCK_MONOTONIC;
    read_clock(clock_id)
}

fn read_clock(clock_id: libc::clockid_t) -> f64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time points to a valid writable timespec; no pointer is retained.
    let result = unsafe { libc::clock_gettime(clock_id, &mut time) };
    assert_eq!(result, 0, "CLOCK_MONOTONIC unavailable");
    time.tv_sec as f64 + time.tv_nsec as f64 / 1e9
}

pub struct VirtualClock {
    origin: f64,
    offset: f64,
    rate: f64,
}

impl VirtualClock {
    pub fn new(offset_ms: f64, drift_ppm: f64) -> Self {
        Self {
            origin: monotonic(),
            offset: offset_ms / 1000.0,
            rate: 1.0 + drift_ppm / 1e6,
        }
    }

    pub fn now(&self) -> f64 {
        self.origin + self.offset + (monotonic() - self.origin) * self.rate
    }
}

/// Lab estimator, not a replacement for Chrony or a clock uncertainty model.
#[derive(Default)]
pub struct ClockEstimate {
    samples: VecDeque<(f64, f64)>,
    offset: Option<f64>,
    pub rtt: f64,
    pub last_update: f64,
}

impl ClockEstimate {
    pub fn observe(&mut self, t1: f64, s2: f64, s3: f64, t4: f64) -> bool {
        if ![t1, s2, s3, t4].iter().all(|t| t.is_finite()) {
            return false;
        }
        let rtt = (t4 - t1) - (s3 - s2);
        if !(0.0..=1.0).contains(&rtt) {
            return false;
        }
        self.samples.push_back((rtt, ((s2 - t1) + (s3 - t4)) / 2.0));
        if self.samples.len() > 12 {
            self.samples.pop_front();
        }
        let &(best_rtt, target) = self
            .samples
            .iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        self.offset = Some(
            self.offset
                .map_or(target, |old| old + (target - old).clamp(-0.001, 0.001)),
        );
        self.rtt = best_rtt;
        self.last_update = t4;
        true
    }

    pub fn now(&self, local: f64) -> Option<f64> {
        self.offset.map(|offset| local + offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offset_bounded_correction_and_holdover() {
        let mut e = ClockEstimate::default();
        assert!(e.now(1.0).is_none());
        assert!(e.observe(100.75, 100.008, 100.009, 100.767));
        assert!((e.now(101.75).unwrap() - 101.0).abs() < 1e-9);
        let before = e.now(10.0).unwrap();
        assert!(e.observe(1.0, 1.105, 1.105, 1.01));
        assert!((e.now(10.0).unwrap() - before).abs() <= 0.001000001);
        assert!((e.now(20.0).unwrap() - e.now(10.0).unwrap() - 10.0).abs() < 1e-9);
        assert!(!e.observe(0.0, 0.0, 0.0, 2.0));
        assert!(!e.observe(f64::NAN, 0.0, 0.0, 0.0));
    }
}
