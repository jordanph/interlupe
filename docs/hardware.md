# Rust hardware development

For the proposed production image and boot/resource requirements, see
[minimum OS requirements](minimal-os.md).

The implemented targets are:

| Board | OS | Hardware decoder | Media | Validation |
| --- | --- | --- | --- | --- |
| Zero 2 W | Pi OS Lite 32-bit | `v4l2h264dec` | H.264 | Physical decode/KMS tests passed below |
| Pi 4 | Pi OS Lite 32-bit | `v4l2h264dec` | H.264 | Hardware validation pending |
| Pi 5 | Updated Pi OS Lite 64-bit (Trixie) | `v4l2slh265dec` | HEVC/H.265 | Physical 720p30 decode/KMS tests passed below |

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

Start with 720p30, then validate 1080p30. HEVC media can also be 4K30, but 4K
throughput, memory use and HDMI output have not been validated by this project.
The initial contract remains 30 fps, no B frames, a keyframe at frame zero, and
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
cd ~/repos/video-sync
export PI5_HOST=youruser@video-b.local
LOCAL_UID=$(id -u) LOCAL_GID=$(id -g) \
  docker compose --profile tools run --build --rm fixtures \
  python3 tools/media.py generate /media --codec hevc --skip-existing
PI_ARCH=arm64 make hardware-build
PI_ARCH=arm64 make hardware-deploy HOST="$PI5_HOST"
PI_ARCH=arm64 make hardware-test HOST="$PI5_HOST"
# Connect an HDMI display first:
PI_ARCH=arm64 make hardware-display HOST="$PI5_HOST"
```

`PI_ARCH=arm64` selects the AArch64 binary, HEVC fixture and hardware decoder.
The default `PI_ARCH=armhf` retains the Zero 2 W/Pi 4 workflow. Architecture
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

`dev/Dockerfile.pi-rust` uses the Docker host's architecture for compilation,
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
hardware memory without an explicit application pixel copy. **HEVC display
normalizes decoded frames to linear NV12 through `videoconvert` before appsink**:
the tested Pi stack accepts tiled DMA-BUF caps but displays corrupted pixels.
This conversion costs CPU and memory bandwidth; HEVC hardware decoding stays
explicitly enabled. Decode-only mode retains its original decoder output.
The later metadata-only buffer copy preserves the converted sample's memory.

The sink uses `sync=false` because the player already schedules submissions.
Appsrc retains at most one pending frame and replaces old queued frames when
the display cannot keep up. The existing decoder queue and two-frame loop tail
remain bounded. The sink still performs its own KMS/vblank work; this is an
initial HDMI path, not ahead-of-time presentation scheduling or genlock.

Observations use `kms_frame_submission`, not `decoded_frame_delivery`.
The `backend_complete` record includes submitted frames and the sink's
rendered/dropped counts, after bounded EOS draining. These counts are software
feedback, not DRM page-flip timestamps or physical screen measurements. Do not
interpret reported submission errors as proof of the inter-display 33 ms target.

A connected HDMI display and DRM/video device permissions are required. There
is no desktop/compositor integration, automatic software decoder fallback, or
automatic fallback from KMS to a windowed sink. Errors fail the session and
release both output and decoder resources.

## Verified on video-a — 2 November 2026

The ARMv7 release was cross-built on the Mac with Rust 1.99.1 and GStreamer
1.22 development libraries, then deployed to a physical Zero 2 W running
Raspbian 13 (Trixie), kernel `6.18.50+rpt-rpi-v7`, and GStreamer 1.26.2.
Checksum verification, dynamic library resolution and executable startup passed.

The initial 15-second Rust hardware-decode smoke test passed with **450/450 frames**,
**five loops**, **zero dropped frames**, and **6.49 ms** maximum same-host
decoded-frame delivery error. No throttling was reported, and both Rust
processes exited or were cleaned up after the test. Local evidence is retained
in `artifacts/pi-runs/20261102T110521Z-33874/` (ignored by Git).

The Rust KMS implementation then passed the 30-second hardware display test:
**900/900 timeline frames submitted**, **ten loops**, and **899 frames reported
rendered** by kmssink, with zero sink-reported drops. Maximum same-host submission
error was **1.28 ms**. Evidence is in
`artifacts/pi-runs/20261102T111728Z-36685/`. One submission was not counted as
rendered; a synchronous sink state-change adjustment did not remove that
difference in the 30-second run. A six-second appsrc diagnostic subsequently
reported **180/180 submitted and rendered**, with no queue-drop messages, in
`artifacts/pi-runs/kms-startup-debug/`. The single-frame difference in the longer
runs remains unexplained; no timing or coverage gates were relaxed.

Feature-enabled Clippy/unit tests, all three decoder integration tests, the
new display regression (pixel identity and timestamps across loops/skips, no
output during preparation), the two-player Docker decode lab, the host Rust and
Python tests, and `git diff --check` passed. The Docker lab delivered 450/450
corresponding frames with 1.82 ms maximum decoded-frame skew. Both Pi processes
were stopped after testing, with no throttling reported.

The user was away from the display during the Rust tests, so visible image,
fullscreen layout, smoothness and loop transitions remain unconfirmed. The
earlier standalone Python display probe was visually confirmed. These Rust
checks validate the KMS output path and sink software counts, not actual
inter-display timing or the 33 ms physical synchronization target.

## Pi 5 implementation verification — 3 November 2026

Both release targets built successfully: ARMv7 hard-float and AArch64, with
separate exported ELF binaries. Host formatting, Clippy, nine Rust tests and
seven Python utility tests passed. The feature-enabled Docker build also passed
Clippy/unit tests. All five decoder integration tests and both display
regressions passed, covering H.264/HEVC loops, skipped frames, pixel identity,
rewritten display timestamps and failed preparation never announcing READY.
One H.264 integration run emitted a GStreamer sample-writability critical warning
during seeking despite passing its frame/PTS checks; this was not a clean-log run.

A 15-second mixed H.264/HEVC software decode lab delivered **450/450**
corresponding frames over five loops, with no dropped frames or 33 ms violations.
Maximum decoded-frame skew was **2.43 ms**, and maximum loop-boundary skew was
**2.00 ms**. Evidence is retained under `artifacts/pi5-mixed-codec/`; fixture and
build logs are under `artifacts/pi5-*.log` (ignored by Git).

These are Linux userspace/software-decoder checks, not a physical Pi 5 test.
Pi 5 V4L2 HEVC decode, hardware surface handoff to KMS, visible image quality,
looping and 4K performance still require validation on the actual board. No Pi
was deployed to or changed during this implementation.

## Initial frame-count checks on video-b — 3 November 2026

Deployed the ARM64 Rust release to a physical **Raspberry Pi 5**, running
Raspberry Pi OS Trixie 64-bit, kernel `6.18.50+rpt-rpi-2712`, and GStreamer
1.26.2. The player explicitly used `v4l2slh265dec` hardware HEVC decoding;
there was no software fallback. The test fixture was **1280×720 at 30 fps**.

The 15-second decode test passed **450/450 frames**, five loops, no drops,
and **0.13 ms** maximum same-host decoded-frame delivery error. Evidence:
`artifacts/pi-runs/20261103T090051Z-48337/`.

The first Rust HDMI test failed with `not-negotiated`: an unconstrained appsink
selected the tiled `NV12_128C8` raw format, which kmssink rejected. A direct
GStreamer pipeline successfully negotiated DMA-BUF `DMA_DRM` with the Broadcom
NV12 modifier. Passing display caps upstream alone exposed a second requirement:
the stateless decoder requires downstream VideoMeta allocation support.
The bridge now forwards both display caps and allocation queries before preroll,
while retaining decoded buffer memory and metadata for display.

After this fix, the 30-second Rust HDMI test passed **900/900 submitted and
900/900 sink-rendered frames**, ten loops, and zero dropped frames. Maximum
same-host submission error was **0.21 ms**. Evidence:
`artifacts/pi-runs/20261103T090800Z-49387/`. Both Rust processes stopped after
testing, and `vcgencmd get_throttled` reported `0x0`. The initial versioned release
was `c75159fb1fc7d27e4e3ef5e0cca0d25730d040a297f0971e93af8ecd44df57fd`.

Host formatting/Clippy, nine Rust tests and seven Python tests passed. The
feature-enabled Docker build and all five decoder/three display regressions
passed, including allocation queries reaching the display before output and
incompatible display formats failing preparation. The final ARM64 build and
revised display path were deployed; the revised path has not been rerun on the
Zero 2 W. Previous physical Zero evidence above predates this change.

These checks confirmed 720p30 hardware decoding, looping and sink software
counts, but **did not validate correct pixels**. Subsequent user photos showed
mostly red output, repeated timestamps and stepped strips. Both this Rust path
and direct `v4l2slh265dec ! kmssink` playback were visibly corrupt despite
successful negotiation and rendered counts. See the linear-NV12 correction below.
1080p/4K playback and physical inter-display synchronization remain unverified.
No boot service was installed; the deployed binary remains available for the
next test.

## Pi 5 picture correction and visual confirmation — 3 November 2026

User photos disproved picture correctness for the initial DMA-BUF KMS path:
colour bars became mostly red with repeated timestamps and stepped diagonal
strips. The same corruption reproduced in direct GStreamer hardware-to-KMS
playback, outside the Rust bridge. A hardware-decoded frame converted to PNG
on the Pi looked correct, localizing the failure to tiled surface display rather
than the encoded file or basic HEVC decoding. The underlying driver/plugin
layout incompatibility has not been isolated to a specific upstream component.

The HEVC display path now runs `v4l2slh265dec ! videoconvert !
video/x-raw,format=NV12` before appsink. This explicitly converts SAND/tiled
surfaces into linear NV12 while keeping hardware HEVC decoding; decode-only
mode is unchanged. The user confirmed correct colour bars, diagonal stripe and
checkerboard in both the direct linear-NV12 test and the revised Rust player.
H.264 display does not add this conversion.

The visually confirmed **60-second Rust test** delivered **1800/1800 frames**,
**20 loops**, **1800 sink-rendered frames** and **zero drops**. Maximum same-host
submission error was **0.21 ms**. Evidence:
`artifacts/pi-runs/video-b-linear-rust-1/`, plus `artifacts/video-b-linear-*.log`.
The deployed release is
`6fcab4d0bf3bfcbb97c12b7a98d2689399a20246c6c65c6a0ef7d29653492da9`.
All player/coordinator processes stopped, with throttling still `0x0`.

A `ps` snapshot after about 31 seconds reported player CPU **23.5% of one core**
and **28,688 KiB RSS**. This is a single process snapshot including startup;
RSS excludes kernel/decoder/display allocations. The extra conversion has CPU
and memory-bandwidth costs: do not extrapolate these 720p30 results to 4K.
1080p/4K performance and inter-display synchronization remain unverified.

The display regression now explicitly requires linear NV12 without DMA-BUF
caps for HEVC, alongside pixel identity through loops/skips, allocation-query
forwarding and incompatible-format rejection. Host checks and feature-enabled
Clippy/unit tests pass. All five decoder and three display regressions pass.
