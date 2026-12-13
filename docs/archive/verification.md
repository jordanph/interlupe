> Historical verification of the retired Python prototype. Commands below refer
> to that revision; use [development.md](../development.md) for current Rust workflows.

# Container verification — 1 November 2026

Verified on an Apple Silicon Mac with Docker Desktop 4.97.0, Docker Engine
29.9.2 (Linux ARM64 VM), and Docker Compose v5.6.1. These are short development
smoke tests, not long-duration reliability or physical presentation tests.

## Actual Raspberry Pi OS Lite 32-bit userspace

The image was extracted from the official
[2026-10-06 Raspberry Pi OS Lite ARMHF disk image](https://downloads.raspberrypi.com/raspios_lite_armhf/images/raspios_lite_armhf-2026-10-06/2026-10-06-raspios-trixie-armhf-lite.img.xz).
The upstream checksum was verified before extraction:

```text
2c302771f34c67a0b7ae7aa2e0dcdd3eac660504be59193c011ba79d412e1632
```

Runtime assertions passed:

- `/etc/rpi-issue`: Raspberry Pi reference 2026-10-06, pi-gen stage2.
- `/etc/os-release`: Raspbian GNU/Linux 13 (trixie).
- `dpkg --print-architecture`: `armhf`.
- Python pointer width: **32 bits**.
- GStreamer: **1.26.2**.
- Registered elements: `avdec_h264`, `appsink`, `fakesink`, `kmssink`.

The OS's own Raspberry Pi/Raspbian package repositories supplied GStreamer.
The final image runs as `linux/arm/v7` under Docker's CPU emulation. It uses the
Docker Linux kernel; the Pi firmware, kernel, and devices are not running.

## Two-player decode/loop test

Each player decoded its own 720p, 30 fps, 90-frame H.264 MP4 using `avdec_h264`.
Both followed one coordinator session for 15 seconds (five loops), with clock
offsets of +350/-800 ms, oscillator drift of +80/-120 ppm, and application-message
network faults of 8 ms ±6 ms delay plus 1% loss per direction.

| Pi OS Lite run | Corresponding frames | Maximum inter-node skew | Maximum individual delivery error | Result |
| --- | ---: | ---: | ---: | --- |
| Initial seek-at-boundary implementation | 450/450 | 6.56 ms | 38.20 ms | Failed deadline gate |
| Prepare-next-loop implementation | 450/450 | 7.51 ms | 8.77 ms | Passed |

The first run revealed 35–38 ms frame-zero delivery stalls at some loop
boundaries. The player now retains up to two tail samples, then seeks and
prerolls the next loop before its first-frame deadline. The queue remains
bounded. This uses the same decoder pipeline, rather than requiring a second
hardware decoder instance.

After that change:

- Skew median/p95/p99: **0.78 / 5.89 / 7.17 ms**.
- Maximum skew near loop boundaries: **5.45 ms**.
- Dropped frame indices: **0** on both nodes.
- Frame coverage: **100%** on both nodes.
- Skew violations above 33 ms: **0**.
- Individual delivery deadline violations above 33 ms: **0**.

No thresholds were relaxed to obtain the passing result. The original failed
run is retained alongside the successful run.

## Other checks and evidence

The native Debian Bookworm ARM64 image with GStreamer 1.22.0 also built and
passed the original two-player decode test: 450/450 corresponding frames,
5.54 ms maximum skew, and zero skew/deadline violations. The regression run
with updated loop preparation also passed: 450/450 frames, 6.66 ms maximum
inter-node skew, 4.49 ms maximum individual delivery error, and zero violations.

All **11 unit tests** passed. Shell syntax, Compose configuration, Python
syntax, and new-file whitespace checks passed.

Ignored local artifacts retain the complete evidence:

- `artifacts/verification/raspios-build.log`: source checksum and package build.
- `artifacts/verification/raspios-runtime.json`: OS, architecture, plugin checks.
- `artifacts/verification/raspios/report.json`: original failed run.
- `artifacts/verification/raspios-prefetch/report.json`: successful updated run.
- Corresponding JSONL frame observations and process logs in each run directory.
- `artifacts/verification/debian/report.json`: original native decode run.
- `artifacts/verification/debian-prefetch/report.json`: native regression run.

Reproduce after generating the fixtures described in `docs/development.md`:

```sh
make test
make pi
```

## What remains unverified

The timestamp being compared is **decoded-frame delivery to the application**,
not a DRM page flip or an HDMI presentation event. No physical Wi-Fi link,
independent Pi oscillators, display refresh clocks, or 512 MB board memory limit
were reproduced here. `v4l2h264dec` was not registered in the container; hardware
decoding remains untested. The presence of `kmssink` confirms installation,
not usable HDMI output. Both require tests on actual Zero 2 W boards.
