# Rust hardware development

This guide covers Raspberry Pi OS development over SSH. For installer cards,
see the [Buildroot image](../image/README.md). Recorded results are in
the [hardware test archive](archive/hardware-results.md).

The Zero 2 W is the supported player. The Pi 5 is an experimental development setup.

| Board | OS | Hardware decoder | Media | Validation |
| --- | --- | --- | --- | --- |
| Zero 2 W | Pi OS Lite 32-bit | `v4l2h264dec` | H.264 | Physical decode/KMS tests passed |
| Pi 5 | Updated Pi OS Lite 64-bit (Trixie) | `v4l2slh265dec` | HEVC/H.265 | Physical 720p30 and 4K30 decode/KMS evidence |

Edit and build on the Mac; deploy the binary over SSH and run it natively on
the Pi. Docker is only the build environment. Rust supports decode-only
(`--backend gstreamer`) and direct DRM/KMS HDMI output (`--backend kms`).
Both use validated media, an explicitly selected decoder and the same shared
timeline. There is no automatic software fallback.

The Pi 5 path uses GStreamer's
[V4L2 stateless HEVC decoder](https://gstreamer.freedesktop.org/documentation/v4l2codecs/v4l2slh265dec.html).
Use the updated Raspberry Pi Trixie kernel **6.18 or newer** and its matching
GStreamer packages: Raspberry Pi's maintainers confirmed that older kernels
could produce corrupt HEVC output with this plugin, and that updating fixed it
([upstream issue](https://github.com/raspberrypi/linux/issues/7536)).
Plugin presence alone does not validate decoded images, KMS format negotiation,
loop seeking, or performance. These still require the actual Pi 5.

The [Pi 5 test record](archive/hardware-results.md#pi-5-sand-metadata-fix--3-november-2026)
covers physical 720p30 and 4K30 playback. Translating SAND metadata at the
KMS boundary resolved the initial 4K30 failure with linear-NV12 conversion.
Use a constant 23.976, 24, 25, 29.97 or 30 fps, no B frames, a keyframe at zero and at least every two seconds, and
matching frame counts/loop durations across nodes. Different nodes may use
different codecs; no protocol or coordinator change is needed.

## Pi 5 setup

Flash **Raspberry Pi OS Lite 64-bit**, enable key-based SSH, and set a unique
hostname (for example `video-b`). On the Pi:

```sh
sudo apt update
sudo apt full-upgrade -y
sudo apt install -y python3 gstreamer1.0-tools gstreamer1.0-plugins-base \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav \
  ffmpeg chrony rsync
sudo usermod -aG video,render "$(id -un)"
sudo reboot
```

Reconnect and verify:

```sh
getconf LONG_BIT                 # 64
uname -m                        # aarch64
uname -r                        # updated Raspberry Pi kernel, >= 6.18
cat /etc/os-release
gst-launch-1.0 --version
gst-inspect-1.0 v4l2slh265dec
gst-inspect-1.0 kmssink
ls -l /dev/dri/
```

On the Mac, with Docker Desktop running, generate **separate** HEVC fixtures
(the existing H.264 assets are preserved), build, deploy and test:

```sh
cd /path/to/video-sync
export PI5_HOST=youruser@video-b.local
LOCAL_UID=$(id -u) LOCAL_GID=$(id -g) \
  docker compose --profile tools run --build --rm fixtures \
  python3 dev/media.py generate /media --codec hevc --skip-existing
PI_ARCH=arm64 make hardware-build
PI_ARCH=arm64 make hardware-deploy HOST="$PI5_HOST"
PI_ARCH=arm64 make hardware-test HOST="$PI5_HOST"
# Connect an HDMI display first:
PI_ARCH=arm64 make hardware-display HOST="$PI5_HOST"
```

`PI_ARCH=arm64` selects the AArch64 binary, HEVC fixture and hardware decoder.
The default `PI_ARCH=armhf` retains the Zero 2 W workflow. Architecture
refers to the installed OS, not just the CPU. The Pi 5 workflow documented here
requires 64-bit Lite; a previously flashed 32-bit card needs replacing with a
64-bit installation (back up any needed files before reflashing).

## Build, deploy, test

After SSH keys and the probe dependencies in [development.md](development.md)
are configured, generate the aligned fixtures if needed (`make fixtures`, or
use the Docker fixture command in that guide). Then:

```sh
make hardware-build
make hardware-deploy HOST=pi@video-a.local
make hardware-test HOST=pi@video-a.local
# Thirty seconds of visible Rust HDMI playback:
make hardware-display HOST=pi@video-a.local
```

There is no hard-coded host or username. Use your own SSH destination.
Deployment checks the selected ARMv7/32-bit or AArch64/64-bit target and never
installs system packages, changes clocks, or starts a boot service.

`dev/docker/Dockerfile.pi-rust` uses the Docker host's architecture for compilation,
with the selected architecture’s linker and GStreamer development libraries.
The output targets `armv7-unknown-linux-gnueabihf` by default, or
`aarch64-unknown-linux-gnu` with `PI_ARCH=arm64`, with the `gstreamer` feature.
Bookworm's older glibc/GStreamer baseline is used for the binary; this is not an
exact copy of the Pi's Trixie sysroot. Runtime compatibility must be verified
on the actual image. Target-specific library lookup follows the
[pkg-config cross-compilation configuration](https://docs.rs/pkg-config/latest/pkg_config/#cross-compilation).

Docker caches the toolchain, Cargo registry and compilation outputs. The first
build downloads dependencies; subsequent builds reuse them. `Cargo.lock` fixes
Rust dependencies, but the upstream Rust image and apt repositories can change;
this is a repeatable development build, not a bit-for-bit reproducible toolchain.

The exported files are `artifacts/pi-build/video-sync` and `build-info.txt`
(or the separate `artifacts/pi-build-arm64/` directory for ARM64).
Deployment copies the binary to `~/video-sync/releases/<SHA256>/`, verifies its
checksum and executable startup, and atomically switches `~/video-sync/current`.
Previous releases are retained. Media is synced separately without `--delete`.
No compiler is installed on the Pi. To inspect the active release:

```sh
ssh pi@video-a.local 'readlink ~/video-sync/current; ~/video-sync/current/video-sync --version'
```

To roll back, replace `SHA256` below with an existing release directory name:

```sh
ssh pi@video-a.local 'cd ~/video-sync && test -x releases/SHA256/video-sync && ln -sfn releases/SHA256 current'
```

## Hardware smoke test

The smoke runner launches one Rust coordinator on a dynamically allocated
loopback port and one Rust player on the Pi. It explicitly selects
`v4l2h264dec` (ARMHF) or `v4l2slh265dec` (ARM64), with no software fallback.
It runs five three-second loops of `player-a.mp4` or `player-a-hevc.mp4`, respectively. The coordinator is stopped when the test finishes or fails.
No persistent player or coordinator is left running.

Each run retains coordinator/player logs, frame observations and `report.json`
under `~/video-sync/artifacts/rust-smoke-<run>/`. The Mac collects a copy under
`artifacts/pi-runs/<run>/`, including failed-run evidence where available.

The test requires successful preparation/completion, ordered unique frames and
at least 99% frame coverage. It reports delivery error but does not gate the
33 ms timing target: this is one node with a same-host coordinator, not a
multi-Pi synchronization test, and decoded-frame delivery is not HDMI timing.
Common-clock presentation measurements, service installation and unattended
startup remain separate work.

## Two-Pi hardware-decode timing

Run against two already deployed Pis, with no other `video-sync` processes
running. The default pairing is Zero 2 W H.264 on A and Pi 5 HEVC on B:

```sh
make hardware-pair HOST_A=pi@video-a.local HOST_B=pi@video-b.local
# Equivalent, with explicit configuration and optional overrides:
python3 dev/hardware/pi_pair.py --host-a pi@video-a.local \
  --host-b pi@video-b.local --duration 300 \
  --decoder-a v4l2h264dec --media-a media/player-a.mp4 \
  --decoder-b v4l2slh265dec --media-b media/player-b-hevc.mp4
```

This runs two five-minute sessions, alternating the coordinator between Pis.
Use `--coordinators a` or `b` to select one session, or `DURATION=15` with Make
for a short check. Decoding uses the explicit hardware factories, with no
software fallback and no HDMI output. It uses existing releases and validated
media, changes no clocks or services, refuses to replace prior evidence, and
stops its own children after completion or controller disconnect. The network must
permit connections from each player to the selected
coordinator's dynamically assigned TCP port. Only Mac-to-Pi SSH credentials
are needed; the Pis do not SSH into each other.

Each player already logs a Linux `CLOCK_MONOTONIC` timestamp immediately after
frame delivery. A Python sidecar samples the local relationship between
`CLOCK_REALTIME` and `CLOCK_MONOTONIC`, bracketing the real-time read with two
monotonic reads. Separate `chronyc -c tracking` queries record clock quality
approximately every second. The analyzer maps delivery timestamps into common
system time using surrounding samples. It does **not** reuse the coordinator
clock estimate that drives playback, compare different boot epochs directly,
or use the same-host report's `error_ms`/`clock_error_ms` as cross-Pi accuracy.
This measures scheduled decoded-frame delivery, not raw decoder throughput.

For each corresponding absolute frame, the report gives absolute delivery
skew and an uncertainty allowance from both clocks. Each node's allowance
includes Chrony's documented conditional bound:

```text
abs(system offset) + root dispersion + root delay / 2
```

It additionally allows 1000 ppm of error growth between quality queries, 1 ms
for unsampled system/monotonic mapping variation, observed mapping variation,
and calibration read latency. This depends on Chrony's references/error
estimates being valid and ordinary clock slewing staying within 1000 ppm; it
is not an independently calibrated physical-clock guarantee. Query failures,
unsynchronized/leap status, negative quality estimates, extreme frequency
estimates, sample gaps above five seconds, unbracketed frames, and observed
mapping changes above 2 ms prevent a pass. Do not step clocks during a run.
Chrony's small `System time` value alone is not its clock-accuracy bound.
See the [Chrony tracking reference](https://chrony-project.org/doc/latest/chronyc.html).

The report includes median/p95/p99/maximum skew, loop-boundary skew,
corresponding-frame coverage, missing/dropped frames, worst-frame evidence,
and counts above 33 ms. `passed_with_clock_bounds` requires at least 99%
corresponding coverage and every compared frame's skew **plus both clock
allowances** to stay within 33 ms. A lower bound above 33 ms or insufficient
coverage fails; a bound that straddles 33 ms is inconclusive. Inspect missing
frames even when coverage meets the gate. Separate clocks or public NTP
sources may leave a large uncertainty budget; a deliberately configured LAN
reference or independent hardware timing can improve the measurement.

Evidence is retained locally under `artifacts/pi-runs/pair-<run>/`, including
preflight release hashes, configuration, raw observations/clock telemetry,
player logs and per-session/aggregate reports. The same observations,
clock telemetry, and process logs remain on each Pi under
`~/video-sync/artifacts/pair-<run>/`. Local observations contain the remote
player log in their final `probe_complete` record. The monitor changes neither
the release selection nor the playback binary. HDMI submission, scanout and
physical screen skew remain separate measurements.

## Dual HDMI capture on macOS

Leave both running players connected by HDMI to two RØDE HDMI to USB-C
adapters on the Mac. Install the Xcode command line tools and Python 3,
then allow camera access for the invoking app when prompted. No audio,
SSH, player restart or Pi-side changes are required.

```sh
make capture-list
make capture-snapshot
make hardware-qa                 # 10 seconds of moving playback
make hardware-qa DURATION=60
make capture-record DURATION=90  # observe a reboot or expected interruption
```

Capture requires exactly two matching video devices. A and B are sorted by
macOS device ID. Keep the USB ports fixed and check the mapping after
recabling. These letters do not establish which Pi is player-a or player-b.
For a boot test, start recording first and wait at least two seconds after
the capture message before power cycling. Run QA once playback has resumed.
The existing hardware-pair and hardware-recovery targets exercise decode
without HDMI. Use hardware-display separately for a single Pi OS KMS run.

Each run prints its directory under `artifacts/pi-runs/hdmi-*`. Read
`report.json` for per-input results. Each input saves a midpoint JPEG,
device ID, drop count, frame CSV and (except snapshots) silent H.264 MP4.
Budget about 120 MB/minute combined. Recordings accept 1–3600 seconds.
The shared window begins at `start.txt` in Mac host-clock seconds.
Each movie starts at its own first sample. Use CSV presentation timestamps
for comparisons and check for gaps before drawing timing conclusions.

Only hardware-qa treats quality warnings as failures. All modes propagate
capture errors. QA expects moving, lit material at 1080p60 and flags:

- rates outside 57–63 fps, invalid timestamps, gaps over 100 ms,
  reported capture drops or skipped encoder frames
- at least one second of mean video-range luma at or below 20
- two seconds (or the entire shorter run) with fewer than five of 2,304
  sampled pixels changing by more than eight luma levels per frame

Static titles, fades or dark shots can trigger these heuristics. Inspect
the evidence before attributing a failure to a Pi. Passing checks show
both feeds are active. They do not establish correct content, display
compatibility or frame sync. Calibrate relative capture latency with a
split source and use identifiable frame numbers for skew measurements.

## Rust HDMI output

`make hardware-display` runs one Rust coordinator and KMS player for 30 seconds
(ten three-second loops), collects the evidence, and stops both processes.
It uses the same smoke runner, with additional checks for display completion
statistics and at least 99% of submitted frames reported rendered by the sink.

For manual sessions, start a coordinator with the desired node list and duration,
then run a player against it, for example from `~/video-sync` on the Pi:

```sh
# Terminal one:
current/video-sync coordinator --nodes player-a --duration 60 --frames 90
# Terminal two:
current/video-sync player --node player-a --backend kms --decoder v4l2h264dec \
  --media media/player-a.mp4 --startup-timeout 60 --output artifacts/manual-hdmi.jsonl
```

The output opens the DRM device, then the decoder prerolls before READY.
The display’s allowed caps and allocation queries are forwarded across the
appsink/appsrc bridge so the decoder negotiates a scanout-compatible format
and receives the sink’s VideoMeta support. No
video buffers are sent to the output until the shared timeline selects a frame.
Selected samples retain hardware memory/video metadata and are passed through
an [appsrc](https://gstreamer.freedesktop.org/documentation/app/appsrc.html) to
[kmssink](https://gstreamer.freedesktop.org/documentation/kms/index.html).
Frame timestamps are rewritten to increase across loops. H.264 samples retain
hardware memory without an explicit application pixel copy. **Pi HEVC display
also retains the decoder's SAND128 DMA-BUF surfaces without pixel conversion**.
The bridge translates packed tile strides in VideoMeta into per-plane column
heights for the Pi KMS driver, on a shallow buffer copy. It preserves the
decoder sample, memory ownership and plane offsets. Unsupported SAND metadata
fails before READY. Software HEVC display tests still normalize to linear NV12;
hardware decode-only mode retains its original output and metadata.

The sink uses `sync=false` because the player already schedules submissions.
Appsrc retains at most one pending frame and replaces old queued frames when
the display cannot keep up. Appsink queues up to two frames. A background
worker retains up to four final frames for playback while preparing the next
loop. The sink still performs its own KMS/vblank work.

Observations use `kms_frame_submission`, not `decoded_frame_delivery`.
The `backend_complete` record includes submitted frames and the sink's
rendered/dropped counts, after bounded EOS draining. These counts are software
feedback, not DRM page-flip timestamps or physical screen measurements. Do not
interpret reported submission errors as proof of the inter-display 33 ms target.

A connected HDMI display and DRM/video device permissions are required. There
is no desktop/compositor integration, automatic software decoder fallback, or
automatic fallback from KMS to a windowed sink. Errors fail the session and
release both output and decoder resources.

[Earlier test results](archive/hardware-results.md)

### Checking source cadence through HDMI

Generate the five silent 1080p counter clips in an empty directory with
`python3 dev/hardware/rate_markers.py generate artifacts/rate-clips`.
The filename is the rate numerator. Use the same 120-frame clip on both
players. After the shared session starts, run `make hardware-qa DURATION=12`
and give its evidence directory and source rate to the checker. For example,

```sh
python3 dev/hardware/rate_markers.py check artifacts/pi-runs/hdmi-EXAMPLE 24000/1001
```

The checker reads seven binary bars in each recording. It counts transitions
and wraps at the source rate, allowing repeated samples in the 60 fps USB
stream. A gap can originate anywhere between playback and capture. These
measurements cannot establish physical display skew.
