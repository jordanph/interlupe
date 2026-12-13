# Unattended playback

The Rust player can retry startup, rejoin a running timeline, recover from a
replacement coordinator and run indefinitely. Pi OS system services start it at
boot and restart it after crashes. Physical HDMI synchronization and power-cycle
acceptance still require separate measurements.

The systemd deployment below uses a dedicated coordinator. For a deployment
where the playback hosts elect the coordinator, see
[elected coordinator configuration](rust.md#elected-coordinator).

## Runtime behavior

- Coordinator `--duration 0` creates an indefinite session. The initial start
  still requires every configured node to validate/preroll and send READY.
  Player restarts do not reset that session: they select the current absolute
  frame and decode to its position in the clip.
- Player `--continuous` retries failed preparation, backend errors and ended or
  changed sessions with delays of 1, 2, 4, 8, 16 and at most 30 seconds. After
  30 seconds of active operation, the next retry starts at one second again.
- A temporary network outage retains the last monotonic clock mapping. The
  default `--holdover-timeout 300` stops that session after five minutes without
  a valid clock update and retries acquisition. This is a recovery policy,
  not a guarantee of clock accuracy for five minutes; summaries report clock age.
- A coordinator process restart creates a new session and readiness barrier.
  Players automatically reacquire it, recreate decoder/display resources and
  synchronize to its new start. The previous session is not persisted across a
  coordinator reboot; continuous video through coordinator replacement is not
  guaranteed. New-session replies cannot update the old playback clock mapping.
- Finite coordinators can use `--renew` to create a fresh session after expiry.
  Every renewal requires a new readiness barrier and start lead; it has an
  intentional gap. Use duration zero for uninterrupted ordinary looping.
- Simulation/finite diagnostic commands keep their existing defaults. Do not
  point old player binaries at duration-zero sessions: deploy both players first.

Production uses ten-second cumulative health summaries with delivered/dropped
counts, frame/loop position, clock RTT and update age. Events include preparation,
completion and playback failures. Startup/retry failures go to stderr. No frames
before a late join count as dropped frames. Full frame records remain available
in finite diagnostic mode without `--summary`/`--continuous`.

All player JSONL files rotate at `--log-bytes` (default 4 MiB), retaining current
and `.1` only, including across process restarts. A record is never split between
segments. Diagnostics longer than the retention window must explicitly raise
this limit or collect successive segments; reports need the complete capture.
Each new invocation appends to the file, so use a fresh path for a diagnostic run.
The services put these files and plugin caches under `/run`. Service stdout and
stderr use a dedicated volatile journal namespace capped at 8 MiB, with rate
limiting. There is no continuous per-frame SD logging in service mode.

## Build, deploy and stage services

These examples assume a `pi` account with video and render group access.
The service user defaults to the username in `HOST=user@hostname`, or `pi`
when omitted. The deployment directory defaults to `/home/<user>/video-sync`.
Use `--user` or `--root` to override these defaults. No application runs as root.
The installer requires Pi OS systemd with journal namespace support (verified version: 257).

Build and deploy both architectures through the existing checksum release flow:

```sh
make hardware-build
make hardware-build PI_ARCH=arm64
make hardware-deploy HOST=pi@video-a.local
make hardware-deploy HOST=pi@video-b.local PI_ARCH=arm64
```

The example media are matching 720p30, 90-frame clips. Supply the actual `--fps`,
`--frames`, per-player `--media`, and `--nodes` for a different installation.
Media still receives full validation before READY. The Pi 5 uses HEVC; the Zero
2 W uses H.264. The media path is relative to the deployment root.

Stage reviewable configuration and validate units on each Pi without sudo:

```sh
make hardware-service-stage HOST=pi@video-a.local \
  SERVICE_ARGS='--role both --output artifacts/services/video-a'
make hardware-service-stage HOST=pi@video-b.local \
  SERVICE_ARGS='--node player-b --decoder v4l2slh265dec --media media/player-a-hevc.mp4 --output artifacts/services/video-b'
```

This stages `~/video-sync/services/install.sh`, service units and journal settings.
It does not enable or start services. Review the generated local files first.
Activate with an interactive sudo prompt on each Pi:

```sh
ssh -t pi@video-a.local 'sudo sh /home/pi/video-sync/services/install.sh'
ssh -t pi@video-b.local 'sudo sh /home/pi/video-sync/services/install.sh'
```

Alternatively `make hardware-service-install HOST=... SERVICE_ARGS='...'` stages
and activates using `sudo -n` when noninteractive sudo is available. Do not enable
passwordless sudo just for this workflow. The installer scans every frame of the
configured media as the player user before changing services. Set `--frames` to
the clip's frame count when staging the configuration. Future starts only read
stream metadata and preroll. For a manual media replacement, run
`video-sync validate-media` with the new media, decoder and frame count before
switching the player. Stop finite diagnostic players first to release KMS
ownership. On a shared or untrusted network, restrict TCP 9400 to the playback
LAN: the existing coordination protocol has no authentication.

The coordinator runs on video-a at TCP 9400; both players use
`video-a.local:9400`. Wi-Fi, name resolution and existing clock services remain
OS managed. Units start after `network.target` and retry as networking becomes
available; they do not wait for an Internet connection. `.local` requires Avahi.
The player estimator is still independent of Chrony readiness/uncertainty; these
services do not add a new clock-quality synchronization guarantee.

## Fullscreen HDMI on Raspberry Pi OS Lite

At each playback session start, the KMS player checks the connected HDMI
display. If one display is connected and it advertises the clip's resolution,
the player can select that mode automatically when the framebuffer size
differs. Playback then takes over the display using the KMS primary plane.
With no matching mode or multiple connected displays, the player uses the
sink's normal connector selection and scaling. If the driver declines scaling,
the clip can still appear at native size over the console.

If you need to set the HDMI mode or suppress the local login prompt even while
playback is stopped, the following manual procedure is available. Use SSH so
you can still administer the Pi after disabling that prompt.

```sh
grep -H . /sys/class/drm/card*-HDMI-A-*/status
cat /sys/class/graphics/fb0/virtual_size
cat /sys/class/drm/card0-HDMI-A-1/modes
ffprobe -v error -select_streams v:0 -show_entries stream=width,height \
  -of csv=p=0 ~/video-sync/media/player-a.mp4
```

Use the connected connector's sysfs path and the player's configured media
file. For the 1280×720 fixture on HDMI-A-1, select 720p60 if the display supports
it. This sets the HDMI refresh rate while the player keeps the clip's 30 fps
timeline. See [Raspberry Pi's KMS HDMI guide](https://pip.raspberrypi.com/categories/685-app-notes-guides-whitepapers/documents/RP-004341-WP/Troubleshooting-KMS-HDMI-output.pdf).

```sh
sudo cp -n /boot/firmware/cmdline.txt /boot/firmware/cmdline.txt.before-video-sync
sudoedit /boot/firmware/cmdline.txt
```

Keep the kernel command line on one line. Add
`video=HDMI-A-1:1280x720@60 quiet logo.nologo vt.global_cursor_default=0`,
replacing any existing mode for that connector. If the line contains both
`console=tty1` and a serial console, remove `console=tty1` and leave the serial
console in place.

```sh
sudo systemctl mask --now getty@tty1.service
sudo reboot
```

After reboot, check that the player is active, the framebuffer is 1280×720,
and the video fills the TV with no login text. To restore the original setup,
copy the backup over `cmdline.txt`, run
`sudo systemctl unmask getty@tty1.service`, and reboot.

## Operation and rollback

```sh
make hardware-service-status HOST=pi@video-a.local SERVICE_ARGS='--role both'
make hardware-service-status HOST=pi@video-b.local
ssh pi@video-a.local 'cat /run/video-sync-player/health.jsonl'
ssh -t pi@video-a.local 'sudo journalctl --namespace=video-sync -u video-sync-player -n 50 --no-pager'
```

`make hardware-service-stop HOST=... SERVICE_ARGS='--role both'` disables and
stops the selected services (requires sudo). On video-b omit `--role both`.
Restart a player with `sudo systemctl restart video-sync-player`; restart the
coordinator with `sudo systemctl restart video-sync-coordinator`.

Deploying a new checksum release switches `current` but does not replace a
running service process. Restart the relevant units after deployment. To roll
back, atomically switch `current` to a retained compatible release using the same
symlink/move flow as `dev/hardware/pi-rust.sh`, then restart units. Older releases without
`--continuous` cannot run these units; disable services before reverting to them.

## Acceptance

`make test` includes real TCP/process simulation tests for players starting before
the coordinator, player restart joining a current frame, coordinator outage and
replacement, and finite session renewal. Unit tests cover renewal barriers,
indefinite sessions and bounded log rotation/reopening. A process test also
checks expiry of a deliberately shortened clock holdover.

Run a bounded two-Pi hardware-decoder recovery check without sudo or HDMI:

```sh
make hardware-recovery HOST_A=pi@video-a.local HOST_B=pi@video-b.local
```

It uses the deployed binaries and matching 720p fixtures, refuses to interfere
with existing playback, restarts its own player/coordinator children, and collects
logs and a report under `artifacts/pi-runs/recovery-*/`. It stops all its processes
on completion. This verifies decoder/session recovery, not boot services or HDMI
presentation. Add `--display-b` when invoking `dev/hardware/pi_recovery.py` directly
to exercise Pi 5 KMS resource recreation with a connected display; video-a
continues in hardware-decode mode.

On physical hardware, check progressing health records on both nodes, restart a
player, then restart the coordinator and verify both adopt the new session ID.
Next test an actual reboot with services enabled, temporary Wi-Fi loss, missing
media and extended playback. A five-minute holdover expiry is intentionally
separate from short-outage recovery. Process supervision handles exits, not a
hung process; a watchdog and a 24-hour soak remain future acceptance work.

## Verification — 3 November 2026

- `make test`: 12 Rust unit tests, three TCP/process recovery tests and 17 Python
  tests passed, with formatting and Clippy checks.
- Existing finite local lab: 450/450 corresponding frames, no dropped frames,
  2.582 ms maximum scheduler-dispatch skew. This is same-host simulation evidence.
- Built and deployed ARMv7 release
  `73e8ca65c9522309e3b4d446b210a43ab94a6240396559b5942e26f226b14efb`
  and ARM64 release
  `6a66d7dca0f9d11029e7b39c1f2d6962220fd193356d66a9b537530c2c82148e`.
- Physical Zero 2 W + Pi 5 hardware-decoder recovery passed: initial playback,
  Pi 5 player restart joining the same session at absolute frame 155,
  coordinator replacement with a new common session, and continued looping.
  Evidence: `artifacts/pi-runs/recovery-20261103T105609Z/`.
- Repeated with Pi 5 KMS output and Zero 2 W hardware decode. All four recovery
  stages passed. Evidence: `artifacts/pi-runs/recovery-20261103T105748Z/`.
  This verifies backend recovery, not visible picture quality or inter-screen skew.
- Both service configurations passed `systemd-analyze verify` on their Pis and
  were staged under `~/video-sync/services/`. Noninteractive sudo is unavailable;
  services were not installed/enabled and no reboot was performed. Activate with
  the two interactive commands above before testing boot startup.

All temporary test processes were stopped. Boot/power-loss acceptance, actual
Wi-Fi interruption and a long-duration soak remain unverified. The Zero 2 W had
no connected HDMI display during these checks.
