# Development lab

The hardware named in the specification is **Raspberry Pi Zero 2 W**. Start
with Raspberry Pi OS Lite **32-bit**; Buildroot is a later milestone.

This repository now has a phase-zero tooling prototype. Python 3.9+ runs the
lab and deployment tools. The Rust application is now started separately; see
[the Rust guide](rust.md) for its coordinator and simulated player. Python
simulation uses only the standard library. GStreamer is loaded only in
decode/probe modes.

## What is implemented

- Three independent OS processes: coordinator and two players. Docker gives
  each process its own container; native mode runs them on the Mac.
- TCP JSON-line control messages; PREPARE, local preparation, READY barrier,
  immutable session ID/sequence, and a start scheduled three seconds ahead.
- Absolute, monotonic coordinator timeline at 30 fps, with no reset at loop
  boundaries. A behind player skips old frame indices; an ahead player waits.
- Independent injected oscillators: A starts +350 ms with +80 ppm drift;
  B starts -800 ms with -120 ppm drift. Host/container clocks are never changed.
- A four-timestamp clock estimator with a recent minimum-RTT filter and bounded
  corrections. Players continue with their last mapping during an outage.
- Portable per-direction application-message delay/jitter/loss. Defaults are
  8 ms ±6 ms uniform delay and 1% message loss in each direction. Lost replies
  include the case where the server already processed a command. READY is
  idempotent, so retries cannot reschedule playback.
- An optional Linux `tc netem` profile for real packet delay/loss and TCP
  retransmission, rather than application-message faults.
- JSONL observations and a gated report: median/p95/p99/max skew, loop-boundary
  skew, clock estimation error, coverage, dropped indices, and delivery error.
- An optional real GStreamer software-decode lab, aligned MP4 fixtures,
  validation, and a standalone Pi hardware decode/KMS probe.

## First run on the Mac

```sh
make test
./test-sync.sh local
```

The default run plays five three-second simulated loops in two independent
processes. Read `artifacts/local/report.json` and the accompanying JSONL and
process logs. Artifacts are ignored by Git and each run replaces its own files.
Use a different output directory to retain a run:

```sh
./test-sync.sh local --duration 60 --output artifacts/long-run
./test-sync.sh local --duration 20 --outage-at 8 --outage-for 4 --output artifacts/outage
./test-sync.sh local --delay-ms 60 --jitter-ms 50 --loss .1 --output artifacts/stress
```

Outage timing is relative to process launch, including the preparation lead.
The native runner pauses the coordinator with SIGSTOP/SIGCONT; it does not pause
players. A random seed fixes the fault sequence, but OS scheduling means results
are not bit-for-bit deterministic. Stress profiles can legitimately fail.

A run fails if either process fails, a completion record is absent, fewer than
99% of scheduled frames have corresponding observations, any node misses a
33 ms delivery deadline, or corresponding-frame skew exceeds 33 ms. A startup
barrier failure also times out. Missing frames cannot silently improve skew.
Clock error is reported separately; a sub-5 ms clock offset is an engineering
target, not currently a lab acceptance gate.

## Docker

Install and start Docker Desktop with Compose v2 supporting `docker compose wait`.
The native ARM64 Debian container build and two-player GStreamer decode lab
have been verified on Docker Desktop. See `docs/verification.md` for recorded
results and the separate Raspberry Pi OS Lite 32-bit verification.

```sh
./test-sync.sh docker
DURATION=60 ./test-sync.sh docker
```

This builds a Debian Bookworm development image with GStreamer, ffprobe/FFmpeg,
and Python GI bindings. It runs at the host architecture for fast iteration;
it is **not** a Raspberry Pi OS image or an ARM hardware emulator. No ports are
published. Results are in `artifacts/docker`; services are removed on exit.
Only the optional netem profile needs NET_ADMIN. Default players run as your UID.

Generate two different, aligned 720p, 90-frame H.264 clips, then exercise real
GStreamer decoding in both containers:

```sh
mkdir -p media
LOCAL_UID=$(id -u) LOCAL_GID=$(id -g) docker compose run --build --rm fixtures
BACKEND=gstreamer ./test-sync.sh docker
```

Fixture generation refuses to overwrite existing MP4s. With local FFmpeg and
Linux GStreamer/Python GI dependencies installed, the equivalent commands are:

```sh
make fixtures
python3 tools/media.py validate media/player-a.mp4 media/player-b.mp4
./test-sync.sh local --backend gstreamer
```

The validator checks every decoded timestamp for constant 30 fps starting at
zero, H.264, disabled B frames, frame count, dimensions, first keyframe, and
matching keyframe indices across clips. Generated fixtures use baseline H.264,
720p, keyframes every 30 frames, and no audio. This is a deliberately strict
initial fixture format, not a general media transcoder.

GStreamer mode uses `avdec_h264` and an appsink limited to four decoded buffers.
It delivers the corresponding decoded frame at each timeline slot and checks
frame PTS. Near each loop boundary it retains up to two final samples and
seeks/prerolls the next loop before frame zero is due. This bounded lookahead
avoids paying the full seek cost at frame zero's deadline. The report calls this
`decoded_frame_delivery`; it does **not** mean HDMI presentation. Decode stalls
and non-seamless seeks can fail the lab, which is useful baseline evidence.

To exercise kernel networking instead of application faults:

```sh
COMPOSE_FILE=compose.yaml:dev/compose.netem.yaml ./test-sync.sh docker
```

Each player has 8 ms ±6 ms normally distributed egress delay and 1% packet loss.
This profile disables application faults and uses root inside those containers
for `tc`; the coordinator is unaffected. Replies have no added kernel delay,
so this also introduces path asymmetry. It can expose estimator bias. You can
also pause the coordinator from another terminal during a longer Docker run:

```sh
docker compose pause coordinator
# Wait a few seconds while players continue.
docker compose unpause coordinator
```

## Official Raspberry Pi OS Lite 32-bit userspace

The optional Pi profile builds from the **official 2026-10-06 Raspberry Pi OS
Lite 32-bit (Trixie) disk image**, rather than relabeling Debian as Pi OS. The
Docker build verifies the upstream SHA-256, extracts its Linux partition with
`debugfs` in a native build stage, and installs GStreamer inside the resulting
ARM32 root filesystem. The compressed download is approximately 544 MiB; allow
several GB of Docker disk space for extraction and build caching.

After generating the fixtures above:

```sh
make pi
# Equivalent:
BACKEND=gstreamer ./test-sync.sh pi
```

`dev/compose.raspios.yaml` selects `linux/arm/v7` for every service. Docker Desktop
uses CPU emulation where required. It retains the official OS package sources,
Python, and libraries; firmware/kernel modules are omitted from the container.
The source URL and checksum are pinned in `dev/Dockerfile.raspios`. To update
the release, change both build arguments together and repeat verification.

This runs the real Pi OS **userspace**, not a booted Pi disk image. Docker uses
its Linux VM kernel, not the Pi kernel, and it does not emulate the Zero 2 W's
VideoCore H.264 decoder, HDMI, Wi-Fi, or boot process. The lab still explicitly
uses `avdec_h264` software decoding. Timing under CPU emulation is diagnostic,
not a prediction of real Pi hardware performance. The default Debian lab stays
available as the faster development loop.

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

The lab does not implement bounded HDMI presentation queues, DRM page-flip
feedback, independent display refresh alignment, or seamless hardware loops.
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
   tools/pi.sh doctor pi@video-a.local
   tools/pi.sh deploy pi@video-a.local
   tools/pi.sh decode pi@video-a.local
   tools/pi.sh display pi@video-a.local
   ```

`deploy` copies application modules, the probe, and local media into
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
No Chrony configuration is installed automatically by this prototype.

## Next milestones

1. Extend the verified container decode runs with longer sessions, netem
   asymmetry, and coordinator outages. Retain loop seek-stall measurements.
2. Benchmark each Zero 2 W's decoder and KMS sink on the actual 32-bit image.
   Record CPU/RAM, decoder throughput, loop pauses, and stable video mode.
3. Connect the shared-session protocol to a clock-aware GStreamer output path
   and Chrony-derived clock quality. Deploy a long-lived service only once the
   Pi pipeline is known to work; retain media identity and readiness checks.
4. Add DRM presentation feedback/common-domain timestamps and physical timing
   measurement. Tune/preload loops against the Pi's 512 MB memory budget.
5. Add restart/late-join recovery, multi-day tests, and then Buildroot.

Do not treat independent USB capture-device timestamps as the authoritative
inter-display synchronization measurement.
