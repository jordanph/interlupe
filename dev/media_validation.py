"""Strict, intentionally small fixture validator. No audio in lab fixtures."""
import json
import subprocess
from fractions import Fraction


def inspect(path):
    result = subprocess.run([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_streams",
        "-show_frames", "-show_entries",
        "stream=codec_name,width,height,avg_frame_rate,r_frame_rate:frame=best_effort_timestamp_time,key_frame,pict_type",
        "-of", "json", str(path)], check=True, capture_output=True, text=True)
    data = json.loads(result.stdout)
    if len(data.get("streams", [])) != 1 or not data.get("frames"):
        raise ValueError("expected a video stream containing frames")
    stream, frames = data["streams"][0], data["frames"]
    fps = Fraction(stream["avg_frame_rate"])
    supported = (Fraction(24000, 1001), 24, 25, Fraction(30000, 1001), 30)
    if (stream["codec_name"] not in ("h264", "hevc") or fps not in supported
            or Fraction(stream["r_frame_rate"]) != fps):
        raise ValueError("fixtures require H.264 or HEVC at constant 23.976, 24, 25, 29.97 or 30 fps")
    for index, frame in enumerate(frames):
        if frame["pict_type"] == "B":
            raise ValueError("initial fixtures must disable B frames")
        if abs(float(frame["best_effort_timestamp_time"]) - index / float(fps)) > 0.00001:
            raise ValueError("non-constant timestamps or nonzero first timestamp")
    if not frames[0]["key_frame"]:
        raise ValueError("first frame must be a keyframe")
    keyframes = [i for i, frame in enumerate(frames) if frame["key_frame"]]
    if any(end - start > 2 * fps for start, end in zip(keyframes, keyframes[1:] + [len(frames)])):
        raise ValueError(f"fixtures require a keyframe every {int(2 * fps)} frames or less")
    return dict(fps=int(fps) if fps.denominator == 1 else str(fps), frames=len(frames), width=stream["width"],
                height=stream["height"], keyframes=keyframes)
