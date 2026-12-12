# Rust hardware development

For the proposed production image and boot/resource requirements, see
[minimum OS requirements](minimal-os.md).

The implemented targets are:

| Board | OS | Hardware decoder | Media | Validation |
| --- | --- | --- | --- | --- |
| Zero 2 W | Pi OS Lite 32-bit | `v4l2h264dec` | H.264 | Physical decode/KMS tests passed below |
| Pi 4 | Pi OS Lite 32-bit | `v4l2h264dec` | H.264 | Hardware validation pending |
| Pi 5 | Updated Pi OS Lite 64-bit (Trixie) | `v4l2slh265dec` | HEVC/H.265 | Physical 720p30 and 4K30 decode/KMS evidence below |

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

Physical 720p30 and 4K30 playback have been tested; 1080p30 has not been tested
separately. The initial 4K30 failure with linear-NV12 conversion was corrected
by translating SAND metadata at the KMS boundary (see the final section below).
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
cd /path/to/video-sync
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

## Two-Pi hardware-decode timing

Run against two already deployed Pis, with no other `video-sync` processes
running. The default pairing is Zero 2 W H.264 on A and Pi 5 HEVC on B:

```sh
make hardware-pair HOST_A=pi@video-a.local HOST_B=pi@video-b.local
# Equivalent, with explicit configuration and optional overrides:
python3 tools/pi_pair.py --host-a pi@video-a.local \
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

This records the earlier linear-NV12 workaround, superseded by the SAND metadata
fix at the end of this document.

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

## Pi 5 4K30 hardware test — 3 November 2026

Tested the same deployed release
`6fcab4d0bf3bfcbb97c12b7a98d2689399a20246c6c65c6a0ef7d29653492da9`
on physical `video-b` (Pi 5, Trixie 64-bit, kernel
`6.18.50+rpt-rpi-2712`, GStreamer 1.26.2). A separate
`player-a-hevc-4k30.mp4` fixture preserves the existing media: 3840×2160,
30 fps, 90 frames, no B frames, keyframes at 0/30/60, approximately 21.8 Mbps.
The project validator checked its frame timestamps and structure. Decoder
selection remained explicitly `v4l2slh265dec`, with no software fallback.
Read-only libdrm queries during playback confirmed **3840×2160 at 60 Hz**
active scanout; video content remained 30 fps.

| Test | Expected frames | Delivered / sink-rendered | Maximum delivery/submission error | Result |
| --- | ---: | ---: | ---: | --- |
| Hardware decode, 15 seconds | 450 | 450 / not applicable | 0.121 ms | Passed; no drops or 33 ms deadline violations |
| Rust KMS, 120 seconds | 3600 | 36 / 36 | 10,861.579 ms | Failed; 1% coverage, 29 recorded submissions over 33 ms |
| Rust KMS without debug logging, 15 seconds | 450 | 14 / 14 | 10,832.431 ms | Failed; 3.11% coverage |

The long KMS run recorded 3,466 skipped timeline frames, with a further
98-frame tail never submitted. Sink-reported drops were zero: those counts
only cover frames that reached the sink and do not establish timeline coverage.
Skipped loop indices also mean the smoke report's `completed_loops` field is
timeline progress, not evidence of successfully playing that many full loops.

Isolated, unclocked GStreamer probes using the same 90-frame fixture and
`fakesink sync=false` completed hardware decode in **0.665 seconds**, versus
**10.976 seconds** with `videoconvert ! video/x-raw,format=NV12` added
(about 8.2 frames/second including startup). This identifies the current linear
conversion path as a throughput bottleneck independently of Rust scheduling
and KMS output. The no-debug repeat also excludes diagnostic logging as the
sole cause. These short fixture probes do not establish capacity for arbitrary
4K media or a sustained maximum bitrate.

One-second process/thermal samples during the long run peaked at **60.4°C**,
**126,528 KiB player RSS**, and **93.4% of one core** for the player's
process-lifetime average CPU reading. All throttling readings were `0x0`.
RSS excludes kernel/decoder/display allocations, and these CPU readings are
not instantaneous peaks.

**4K HDMI playback failed with the linear-conversion implementation.** Correct 720p
pictures depend on linear conversion because the earlier tiled display path
was corrupt; removing that conversion without correcting and validating the
surface layout is not an established fix. 1080p performance remains untested.
Submission timestamps are not page-flip or physical display measurements, so
the inter-display 33 ms requirement remains unverified. No visual confirmation
was obtained for this 4K run.

Evidence, commands/harnesses, fixture validation, resource samples, pipeline
diagnostics and an aggregate `summary.json` are retained locally in
`artifacts/pi-runs/pi5-4k30-20261103/` and on the Pi in
`~/video-sync/artifacts/pi5-4k30-20261103/` (ignored by Git). No application code,
release selection, system packages, clocks or services were changed for this
test. All test processes were stopped afterward.

## Pi 5 SAND metadata fix — 3 November 2026

The corruption was a **tile-stride interpretation mismatch**, not a requirement
to convert the decoded pixels. The installed GStreamer 1.26.2 decoder exported
SAND128 DMA-BUFs with `NV12_128C8` VideoMeta and packed tile geometry:
`GST_VIDEO_TILE_MAKE_STRIDE` stores X tile count in the lower 16 bits and Y
tile count in the upper 16. The tiles are 128×8 bytes for luma and 128×4
for chroma. At 4K, both packed strides were `0x010e001e` = **17,694,750**
(30 columns × 270 tiles tall).

The [GStreamer KMS importer](https://github.com/GStreamer/gstreamer/blob/1.26.2/subprojects/gst-plugins-bad/sys/kms/gstkmssink.c)
copies VideoMeta strides into framebuffer pitches. With parameter-zero
`NV12:0x0700000000000004`, the
[Pi 6.18 display driver](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/drivers/gpu/drm/vc4/vc4_plane.c)
expects **column heights in pixel rows** there: **2160 for Y, 1080 for UV**.
Tracing `drmModeAddFB2WithModifiers` confirmed the unmodified direct GStreamer
pipeline passed 17,694,750 for both pitches, explaining the corrupted scanout
despite successful negotiation and rendered counts. At 720p, the equivalent
incorrect value was 5,898,250 rather than 720/360.

`src/backend/sand.rs` now translates this metadata only for the exact
SAND128 DMA-BUF caps and supported VideoMeta layout. It derives each column
height from the negotiated tile geometry, including padding, rather than
assuming the visible frame height. It rewrites VideoMeta on the display's
shallow buffer copy; DMA-BUF memory and offsets are retained, and the decoder's
original metadata is untouched. The DRM modifier continues to describe the
tiled layout. This metadata is specifically for KMS import; it is not a linear
pixel representation for software converters. Hardware display negotiation
explicitly requires SAND128 DMA-BUF output and adds no `videoconvert`.

This adapter is validated against the updated Pi 6.18 driver and installed
GStreamer 1.26.2 packages described above; other driver/metadata conventions
need separate validation. Unexpected layouts fail preparation instead of
silently reintroducing CPU conversion or corrupted output. No system packages,
GStreamer libraries or kernel files were patched. Raspberry Pi's
[PiSP hardware converter](https://github.com/raspberrypi/libpisp/blob/main/src/gst/usage.md)
was investigated as an alternative; it is not needed for this fix.

The first 60-second 4K30 Rust test passed **1800/1800 submissions and sink-rendered
frames**, **20 complete loops**, **zero drops**, and **0.205 ms** maximum
same-host submission error. The user confirmed **correct pictures and smooth
motion** during this run. The player CPU snapshot after 22 seconds was **1.9%
of one core** with **40,160 KiB RSS**, versus the previous conversion run's
93.4% lifetime-average CPU peak and 126,528 KiB peak RSS. These process readings
exclude kernel/decoder/display allocations and are not instantaneous CPU peaks.

The final deployed release is
`fbeb09a15c117f39023c610915797b2a4bf1e0e6c57e16fc424e5176f52b7c9d`.
Its **120-second 4K30 KMS acceptance test** passed **3600/3600 frames submitted
and sink-rendered**, **40 complete loops**, **zero skipped frames**, **zero
sink-reported drops**, and **zero submission errors over 33 ms**. Submission
error was **0.100 ms median, 0.119 ms p95, 0.134 ms p99, and 0.234 ms maximum**;
the largest recorded loop-boundary submission error was **0.125 ms**. A trace
confirmed DRM received 2160/1080 pitches with the original SAND modifier.
Read-only DRM queries confirmed 3840×2160 at 60 Hz scanout for the 30 fps video.

One-second samples in that run recorded **40,320 KiB peak player RSS**, **60.4°C
maximum temperature**, and `throttled=0x0` throughout. The process-lifetime CPU
average peaked at **7.1% of one core during startup** and settled near **1.6%**
late in the run. The output has no CPU pixel conversion.

Host formatting/Clippy, nine Rust tests and seven Python tests passed.
Feature-enabled Clippy and 13 unit tests passed, including padded/per-plane
SAND pitches, malformed layout rejection, retained memory identity and decoder
metadata ownership. All five decoder and three display integration tests passed;
the two-node Docker software-decode lab passed. ARM64 and ARMv7 releases built.
The final release also passed 15-second physical regressions at 720p30 KMS
(450/450 submitted and rendered, 0.215 ms maximum submission error) and 4K30
decode-only (450/450 frames, 0.130 ms maximum delivery error), both without drops.
These software tests complement the physical Pi run; they do not emulate SAND
scanout. The user-confirmed visual run supplies the picture check.

Local evidence is in `artifacts/pi5-conversion-investigation/`, with hardware
logs also under `~/video-sync/artifacts/conversion-investigation/` on the Pi.
The prior release is retained for rollback. Timing here is single-node
submission timing, **not physical inter-display skew** or page-flip feedback;
the project's physical 33 ms synchronization requirement still needs a
multi-display measurement. The short synthetic fixture does not establish
arbitrary-content, bitrate, thermal-soak or multi-day reliability limits.

## Two-Pi hardware-decode synchronization — 3 November 2026

Ran two five-minute physical-Pi sessions, alternating the coordinator between
`video-a` (Zero 2 W, H.264 `v4l2h264dec`) and `video-b` (Pi 5, HEVC
`v4l2slh265dec`). Both media files were 1280×720, 30 fps, 90-frame fixtures.
Each player delivered **9,000/9,000 corresponding frames and 100 complete
loops per session**, with no missing, duplicate, out-of-order or dropped
frames. Decoder selection was explicit, with no software fallback. This was
scheduled decoded-frame delivery with **no HDMI output**.

| Coordinator | Median skew | p99 skew | Maximum skew | Maximum skew plus both clock allowances | Maximum loop-boundary skew |
| --- | ---: | ---: | ---: | ---: | ---: |
| video-a | 4.402 ms | 5.463 ms | 5.870 ms | 31.854 ms | 5.573 ms |
| video-b | 0.729 ms | 1.951 ms | 2.637 ms | 29.788 ms | 2.627 ms |

Both sessions passed the 33 ms gate **under the recorded Chrony clock bounds
and sidecar assumptions described above**. All 9,000 compared frame bounds in
each session stayed within the gate. The uncertainty allowances are substantial:
these results do not establish sub-millisecond timing accuracy or physical
inter-display synchronization. Clock-quality samples remained synchronized,
with no query errors or invalid sampling gaps. The playback clock's maximum
recorded update age was 0.503 seconds with A coordinating and 1.517 seconds
with B coordinating; neither run lost frame coverage.

The existing releases were used without redeployment: ARMv7
`2f51073dd77b095b39db95999cac6c6251f844bd8cfe71ff6d867d27c05df8cb` and ARM64
`fbeb09a15c117f39023c610915797b2a4bf1e0e6c57e16fc424e5176f52b7c9d`.
The monitor, orchestration and analyzer use Python's standard library and
Chrony; no clock settings, system packages, services or playback binaries were
changed. All test processes stopped and both final throttling readings were
`0x0`. Fifteen Python utility/report tests and `git diff --check` passed.

Local raw evidence, release hashes, probe/analyzer snapshots, media/health
checks and reports are in `artifacts/pi-runs/pair-decode-20261103/`.
Remote evidence is retained under
`~/video-sync/artifacts/pair-20261103T101916Z-b8cd6968/` on each Pi. A preliminary
six-second calibration check also passed, with 180/180 frames per player and
31.752 ms maximum skew plus clock allowances, under
`artifacts/pi-runs/pair-calibration-check-20261103/`.
