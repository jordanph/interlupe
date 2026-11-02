# Rust hardware development

For the proposed production image and boot/resource requirements, see
[minimum OS requirements](minimal-os.md).

Use Raspberry Pi OS Lite **32-bit** on the Zero 2 W. Edit and build on the Mac;
deploy the binary over SSH and run it natively on the Pi. Docker is only the
build environment. The Rust player supports decode-only (`--backend gstreamer`)
and direct DRM/KMS HDMI output (`--backend kms`). Both use the same validated
media, decoder and shared-session timeline. The standalone `tools/pi.sh display`
probe remains useful for checking the hardware independently of Rust.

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
Deployment requires an ARMv7, 32-bit target and never installs system packages,
changes clocks, or starts a boot service.

`dev/Dockerfile.pi-rust` uses the Docker host's architecture for compilation,
with the ARM hard-float cross-linker and ARMHF GStreamer development libraries.
The output targets `armv7-unknown-linux-gnueabihf`, with the `gstreamer` feature.
Bookworm's older glibc/GStreamer baseline is used for the binary; this is not an
exact copy of the Pi's Trixie sysroot. Runtime compatibility must be verified
on the actual image. Target-specific library lookup follows the
[pkg-config cross-compilation configuration](https://docs.rs/pkg-config/latest/pkg_config/#cross-compilation).

Docker caches the toolchain, Cargo registry and compilation outputs. The first
build downloads dependencies; subsequent builds reuse them. `Cargo.lock` fixes
Rust dependencies, but the upstream Rust image and apt repositories can change;
this is a repeatable development build, not a bit-for-bit reproducible toolchain.

The exported files are `artifacts/pi-build/video-sync` and `build-info.txt`.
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
`v4l2h264dec`, with no software fallback, and runs five three-second loops of
`player-a.mp4`. The coordinator is stopped when the test finishes or fails.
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

The decoder prerolls and the output opens the DRM device before READY. No
video buffers are sent to the output until the shared timeline selects a frame.
Selected samples retain hardware memory/video metadata and are passed through
an [appsrc](https://gstreamer.freedesktop.org/documentation/app/appsrc.html) to
[kmssink](https://gstreamer.freedesktop.org/documentation/kms/index.html).
Frame timestamps are rewritten to increase across loops. Pixel data is not
explicitly copied by the application.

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
