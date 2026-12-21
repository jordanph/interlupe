# Development lab

The application is Rust. Python 3.9+ is used only for lab orchestration, reports,
fixture generation/validation, and standalone Pi diagnostics. The former
`videosync` Python application has been removed. See [the Rust guide](rust.md)
for application architecture and backend details.

The targets are **Zero 2 W and Pi 4** with H.264 on Raspberry Pi OS Lite
**32-bit**, plus **Pi 5** with HEVC on updated Lite **64-bit**. Zero 2 W and
Pi 5 have physical decode/KMS evidence (Pi 5 at 720p30 and 4K30); Pi 4 remains unvalidated.
See the hardware guide for exact prerequisites and measurement limits. Buildroot is a later milestone.
For Rust cross-compilation, deployment and single-Pi testing, see
[hardware development](hardware.md).

## First run on the Mac

```sh
make test
./test-sync.sh local
```

`make test` runs Rust formatting, Clippy, unit tests, and the remaining Python
utility tests. The lab builds Rust and launches a coordinator and two independent
Rust players. They simulate five three-second loops at 30 fps with initial
clock offsets of +350/-800 ms and drift of +80/-120 ppm. Host clocks are unchanged.

Results are written to `artifacts/local/`: JSONL observations, process logs,
and a gated `report.json`. Each run replaces its own files; use another directory
when retaining evidence:

```sh
./test-sync.sh local --duration 60 --output artifacts/long-run
./test-sync.sh local --duration 20 --outage-at 8 --outage-for 4 --output artifacts/outage
```

Outage timing is relative to process launch, including the preparation lead.
The runner pauses the coordinator with SIGSTOP/SIGCONT while players continue
using their last clock mapping. The Rust implementation has no injected
application-message delay/jitter/loss; obsolete Python-only fault flags have
been removed. Real packet faults remain available through Docker netem.

A run fails for missing/incomplete players, fewer than 99% corresponding frames,
individual delivery error over 33 ms, or corresponding-frame skew over 33 ms.
The report also includes loop-boundary skew and clock error. The oracle compares
same-host monotonic timestamps, not physical display presentation.

## Docker and media fixtures

Install Docker Desktop with Compose supporting `docker compose wait`.
`dev/docker/Dockerfile` builds the Rust application with GStreamer enabled and runs
feature-enabled Clippy/unit tests. The runtime contains the Rust binary plus
Python development tools; it contains no Python coordinator or player.

```sh
./test-sync.sh docker
DURATION=60 ./test-sync.sh docker
```

Compose runs a coordinator and two Rust players in separate containers. No ports
are published. Default players run as your UID. Output is in `artifacts/docker/`;
services are removed on exit. This native Debian Linux lab is not Pi emulation.

Generate aligned H.264 fixtures before decode tests:

```sh
mkdir -p media
LOCAL_UID=$(id -u) LOCAL_GID=$(id -g) docker compose --profile tools run --build --rm fixtures
BACKEND=gstreamer ./test-sync.sh docker
# Decoder integration tests plus a two-player decode run in one container:
make rust-decode
```

With FFmpeg installed locally, `make fixtures` generates the same clips.
Generation refuses to overwrite existing MP4s. Validate an existing set with:

```sh
python3 dev/media.py validate media/player-a.mp4 media/player-b.mp4
```

The fixture validator in `dev/media_validation.py` checks H.264, constant 30 fps
from frame zero, no B frames, a keyframe at zero and at least every 60 frames, and matching frame counts,
dimensions, and keyframe positions across files. The installer scans frames during installation. The player checks
stream metadata at startup and prerolls before READY. This is intentionally strict
initial media tooling, not a general transcoder.

On a host with GStreamer development libraries/plugins installed:

```sh
./test-sync.sh local --backend gstreamer
```

The backend measures decoded-frame delivery through a bounded appsink. A
worker queues up to four final frames and seeks to the next loop while
playback continues. The slow-seek test holds the worker at the seek until
playback has consumed all four frames.
Neither decode mode nor the resulting report measures HDMI presentation.

## Network faults

```sh
COMPOSE_FILE=compose.yaml:dev/docker/compose.netem.yaml ./test-sync.sh docker
```

This applies 8 ms ±6 ms normally distributed egress delay and 1% packet loss to
each player's container. Only those containers use root and NET_ADMIN for `tc`.
The coordinator is unaffected; the asymmetric path can bias clock estimates and
cause the report to fail. During a longer run you can also use
`docker compose pause coordinator` and `docker compose unpause coordinator`.

## Official Pi OS diagnostic container

`dev/docker/Dockerfile.raspios` retains the official 2026-10-06 Raspberry Pi OS Lite
32-bit rootfs extraction and checksum verification. It now contains only Python
hardware diagnostics and fixture tools. The Rust binary is not cross-compiled
or installed by this image.

```sh
make pi
# Equivalent standalone software-decode probe (requires generated media):
./test-sync.sh pi
```

This builds/runs `pi-probe` from `dev/docker/compose.raspios.yaml` as `linux/arm/v7`.
It is a single-device software-decode diagnostic, not a synchronized application
session. The download/extraction needs several GB of Docker disk space.
Docker supplies its Linux VM kernel; the Pi firmware, decoder, HDMI, Wi-Fi,
and boot process are not emulated. Deploy the Rust application using the
separate [hardware workflow](hardware.md).

## Measurement boundaries

Synchronization uses **only** each player's virtual clock plus network replies.
For testing, the report has an independent oracle: the underlying host Linux
VM/macOS monotonic clock shared by all processes. It compares the same absolute
frame index across nodes, so a one-frame slip cannot masquerade as agreement.
That oracle is diagnostic-only and never selects a frame or controls playback.
The JSONL files must come from one host/VM; do not feed independent Pi monotonic
timestamps into this report. Separate Pis require timestamps mapped into a
common domain, with uncertainty recorded, and actual presentation feedback.

Docker Desktop on a Mac runs networking through a VM/backend. Containers on
that Mac do not send packets through a physical Wi-Fi link to each other.
Delay/loss profiles approximate selected network effects, not RF interference,
airtime contention, independent clocks, power management, or real hardware.
See [Docker's network architecture](https://docs.docker.com/desktop/features/networking/).
Kernel packet impairment is described in the [netem manual](https://man7.org/linux/man-pages/man8/tc-netem.8.html).

The current estimator has no drift regression, Chrony integration, or formal
clock uncertainty model. Strong asymmetric delay biases NTP-style estimates;
long outages accumulate oscillator drift. Large corrections are bounded, but
full clock-step recovery remains future work. There is no automatic session
restart: a changed coordinator session makes a player fail explicitly. Late
arrival within the same session skips to the current timeline position.

The local/container lab does not exercise HDMI. The Rust KMS backend now has a
bounded submission queue; see [hardware development](hardware.md#rust-hdmi-output).
DRM page-flip feedback, independent display refresh alignment, and seamless
hardware presentation timing remain unverified.
A successful software report is not evidence that physical displays meet 33 ms.
[GStreamer clocks and base times](https://gstreamer.freedesktop.org/documentation/application-development/advanced/clocks.html)
and [network clocks](https://gstreamer.freedesktop.org/documentation/net/gstnetclientclock.html)
are relevant to the next player implementation. The current harness does not
configure a GstNetClientClock.

## First plugged-in Pis

1. Flash Raspberry Pi OS Lite **32-bit** using Raspberry Pi Imager. Set unique
   hostnames, SSH keys, Wi-Fi credentials, and the correct Wi-Fi country there.
2. On each Pi install the probe dependencies:

   ```sh
   sudo apt update
   sudo apt install python3 python3-gi gir1.2-gstreamer-1.0 gstreamer1.0-tools \
     gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
     gstreamer1.0-plugins-bad gstreamer1.0-libav ffmpeg chrony rsync
   ```

3. Check the actual image/kernel/plugin combination before choosing a hardware
   pipeline. Hardware element availability is not assumed:

   ```sh
   dev/hardware/pi.sh doctor pi@video-a.local
   dev/hardware/pi.sh deploy pi@video-a.local
   dev/hardware/pi.sh decode pi@video-a.local
   dev/hardware/pi.sh display pi@video-a.local
   ```

`deploy` copies the standalone diagnostic probe, its media validator, and local media into
`~/video-sync` over SSH/rsync; it does not install packages, change clock settings,
or restart services. SSH destinations must be explicit. It never uses rsync
`--delete`. The probe uses `player-a.mp4` by default; deploy it to both devices
for the first hardware throughput check, then select each device's own file
when running the probe directly.

The probe explicitly requests `v4l2h264dec`, with no silent software fallback.
If that factory is missing, inspect `gst-inspect-1.0 video4linux2`, kernel
V4L2 devices, and the OS release before changing the pipeline. Selecting
`--decoder avdec_h264` manually is available for comparison and must not be
reported as hardware acceleration. Retain OS/kernel/plugin versions with
benchmark results. `kmssink` requires working DRM/KMS and access to the display
and video devices. Run from the Pi's non-desktop Lite environment; a competing
display owner or missing device permissions can prevent output.

The standalone probe loops for 60 seconds. Decode mode measures unpaced
throughput using fakesink handoffs; add `--realtime` when running it directly for
paced decoding. Display mode uses `kmssink sync=true`, but currently records no
presentation feedback. Neither probe joins the multi-node lab session yet.
For reference, see [fakesink](https://gstreamer.freedesktop.org/documentation/coreelements/fakesink.html)
and [kmssink](https://gstreamer.freedesktop.org/documentation/kms/index.html).

Configure Chrony against an explicit LAN master as a separate hardware setup
step. An isolated master needs an intentional local reference configuration;
clients must point to it rather than relying on Internet pools. Verify
`chronyc tracking` and `chronyc sources -v` on every device before timing tests.
Do not run competing time daemons or step clocks during a playback experiment.
No Chrony configuration is installed automatically.

## Next milestones

1. Extend the verified container decode runs with longer sessions, netem
   asymmetry, and coordinator outages. Retain loop seek-stall measurements.
2. Benchmark each Zero 2 W's decoder and KMS sink on the actual 32-bit image.
   Record CPU/RAM, decoder throughput, loop pauses, and stable video mode.
3. Extend the initial Rust KMS submission path with clock-aware presentation
   scheduling and Chrony-derived clock quality. Deploy a long-lived service only once the
   Pi pipeline is known to work; retain media identity and readiness checks.
4. Add DRM presentation feedback/common-domain timestamps and physical timing
   measurement. Tune/preload loops against the Pi's 512 MB memory budget.
5. Add restart/late-join recovery, multi-day tests, and then Buildroot.

Do not treat independent USB capture-device timestamps as the authoritative
inter-display synchronization measurement.
