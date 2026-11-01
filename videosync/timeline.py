import math
from dataclasses import dataclass


@dataclass(frozen=True)
class Timeline:
    start: float
    fps: int
    frames: int

    def __post_init__(self):
        if self.fps <= 0 or self.frames <= 0:
            raise ValueError("fps and frame count must be positive")

    def absolute_frame(self, now):
        return math.floor((now - self.start) * self.fps)

    def position(self, absolute_frame):
        return divmod(absolute_frame, self.frames)

    def due(self, absolute_frame):
        return self.start + absolute_frame / self.fps
