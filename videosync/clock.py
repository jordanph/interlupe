import time
from collections import deque


class VirtualClock:
    """An independent oscillator without changing the container/host system clock."""

    def __init__(self, offset_ms=0, drift_ppm=0, source=time.monotonic):
        self.source = source
        self.origin = source()
        self.offset = offset_ms / 1000
        self.rate = 1 + drift_ppm / 1_000_000

    def now(self):
        return self.origin + self.offset + (self.source() - self.origin) * self.rate


class ClockEstimate:
    """NTP-style four timestamps, recent minimum RTT filter, bounded corrections.

    This is a test clock estimator, not a replacement for Chrony on the Pis.
    The mapping uses only the virtual oscillator and received network timestamps.
    """

    def __init__(self):
        self.samples = deque(maxlen=12)
        self.offset = None
        self.rtt = None
        self.last_update = None

    def observe(self, t1, s2, s3, t4):
        rtt = (t4 - t1) - (s3 - s2)
        if rtt < 0 or rtt > 1:
            return False
        offset = ((s2 - t1) + (s3 - t4)) / 2
        self.samples.append((rtt, offset))
        best_rtt, target = min(self.samples)
        if self.offset is None:
            self.offset = target
        else:
            # Limit changes to 1 ms per sample to avoid a network outlier
            # causing a whole-frame jump. Timeline never reads wall time.
            self.offset += max(-0.001, min(0.001, target - self.offset))
        self.rtt = best_rtt
        self.last_update = t4
        return True

    def now(self, local):
        if self.offset is None:
            raise RuntimeError("clock has not synchronized")
        return local + self.offset
