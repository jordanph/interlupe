# Minimum OS for the video-sync player

Status: design requirements, based on the current Rust player and physical
`video-a` checks. Updated **3 November 2026**. This document does not change the
Pi, build a new image, or claim that a minimal image has been validated.

See the [boot image manifest](boot-image-manifest.md) for the proposed
board-specific boot files, drivers, binaries and dependency checks against the
current application.

This document's measured baseline and detailed driver/plugin inventory are for
the **Zero 2 W**. The application now also implements a Pi 4 H.264 path and a
Pi 5 HEVC path; see [hardware targets and setup](hardware.md). A Pi 5 appliance
needs AArch64 glibc/runtime libraries, its matched firmware/device tree and updated
kernel, V4L2 stateless HEVC support, `h265parse` and `v4l2slh265dec` (`v4l2codecs`),
the KMS SAND metadata adapter, and HEVC frame-inspection support in ffprobe.
Pi hardware display no longer requires CPU pixel conversion. Do not reuse the
Zero's H.264 module list or RAM/boot measurements as a Pi 5 baseline. Pi 5
physical 720p30 and 4K30 decode/KMS checks pass with user-confirmed pictures
(see the hardware guide); its minimal image and boot/resource baseline remain
unvalidated.

## Recommended direction

Build a **32-bit ARM hard-float Linux appliance for the Raspberry Pi Zero 2 W**:
Pi boot firmware, a Pi-compatible kernel, glibc, a small init/supervisor,
the Rust player, the required GStreamer plugins, Wi-Fi, and clock management.
Keep SSH and rsync available for development. Run directly on Linux with no
desktop, compositor, browser, or container runtime.

Use the current Raspberry Pi OS Lite image as the hardware reference. First
make its startup reproducible and remove unnecessary services in a separate
test image. Then package the verified runtime in Buildroot. Keep the working
reference SD card/image for comparison and recovery.

The minimum is the complete runtime dependency closure, not just the Rust
binary. The existing executable dynamically links glibc/GStreamer, loads
additional plugin libraries, and launches `ffprobe` before playback.

## What we have actually verified

The current baseline is a physical Zero 2 W with Raspbian 13/Trixie, a 32-bit
`armv7l` kernel (`6.18.50+rpt-rpi-v7`), and GStreamer 1.26.2. The Rust release
is built on the Mac using an ARMv7 cross-toolchain and GStreamer 1.22 development
libraries. See [hardware development](hardware.md) for deployment and evidence.

Hardware H.264 decoding and Rust DRM/KMS output have run successfully. The most
recent 30-second test submitted 900 frames over ten loops; KMS reported 899
rendered and zero sink-reported drops. The one-frame difference remains
unexplained. Rust image appearance and loop smoothness still need visual
confirmation; physical inter-display synchronization has not been measured.

A read-only inspection on 3 November found:

| Observation | Current result | Interpretation |
| --- | --- | --- |
| Root filesystem usage | About 2.7 GB | Includes a general-purpose OS and development packages, not the minimum payload. |
| Kernel-visible RAM | About 425 MiB | Budget against usable RAM, not the board's nominal 512 MiB. Firmware reservations and kernel allocations matter. |
| Available RAM, warm system over SSH | About 298 MiB | Not a controlled idle/boot or playback peak measurement. Low `MemFree` alone does not mean the machine is out of memory. |
| Swap | About 423 MiB logical capacity, 14 MiB used; zram loaded | Logical zram capacity is not preallocated physical RAM. Establish a no-swap playback baseline before deciding whether to retain it. |
| Reported startup | 5.912 s kernel + 126.997 s userspace | Existing boot/provisioning record, not power-to-video timing or a repeatable cold-boot benchmark. |
| Large startup units | cloud-final 46.761 s; cloud-init-local 27.232 s; NetworkManager 21.746 s | Candidates for investigation; unit times overlap and must not be added as estimated savings. |
| Other provisioning/maintenance units | Host-key generation, filesystem resize, apt upgrade, console setup | Separate one-time provisioning from normal appliance boots. |
| Running non-player services | Bluetooth, Avahi, cron, D-Bus, NetworkManager, polkit, udisks2, login/getty, SSH, Chrony, journald, udev, wpa_supplicant | Several are useful for development but not intrinsic to video playback. |

The current boot includes provisioning activity. Do not interpret the two-minute
record as a normal future boot time, or promise that removing one service will
save its entire reported duration. CPU during playback and peak startup memory
have not yet been baselined.

## Required hardware and kernel support

Keep a matched Pi firmware/kernel/device-tree set for **Zero 2 W**. Preserve the
working VC4 KMS configuration while reducing userspace. The current config uses
`dtoverlay=vc4-kms-v3d`; its name does not mean we need a desktop or OpenGL
renderer. Board boot artifacts and kernel selection must follow the
[Pi boot configuration](https://www.raspberrypi.com/documentation/computers/config_txt.html)
and [Pi kernel guidance](https://www.raspberrypi.com/documentation/computers/linux_kernel.html).

The kernel must support:

- SD/MMC storage, the boot/root/media filesystems, and the board's device tree.
- VC4 DRM/KMS, HDMI/EDID/hotplug, and the DRM helpers selected by that driver.
- V4L2 memory-to-memory H.264 decoding, DMA-BUF and contiguous video memory.
  The working stack includes `bcm2835_codec`, `bcm2835_mmal_vchiq`,
  `vc_sm_cma`, V4L2 and videobuf2 dependencies. Preserve the downstream codec
  stack until a replacement has been proved on this board.
- Onboard SDIO Wi-Fi: the appropriate `brcmfmac` stack, cfg80211, regulatory
  support and firmware/NVRAM data for the actual radio revision. This unit
  requests the `brcmfmac43430-sdio` family; do not assume every board revision
  uses the same files or drop board-specific firmware links.
- TCP/IP, sockets, monotonic clocks, high-resolution timers, threads/futexes,
  and secure kernel randomness for the Rust/runtime/SSH paths.
- `/proc`, `/sys`, `/dev`/devtmpfs, `/dev/pts` for remote shells, and tmpfs for
  bounded writable runtime directories.

Required device nodes include the selected decoder (`/dev/video10` on the
reference image) and the appropriate `/dev/dri/card*` node. Give the dedicated
player account access to these through device ownership/rules; it should not
need to run the whole application as root. `/dev/dri/renderD128` alone is not
sufficient for KMS display control.

Do not aggressively reduce GPU/CMA allocations just to improve an idle RAM
number: decoder surfaces and scanout must still work during seeks and loops.
Retain real display-mode negotiation or a tested fixed HDMI mode. Do not bypass
vsync to make software timing numbers look better. KMS renders directly through
DRM; see the [kmssink documentation](https://gstreamer.freedesktop.org/documentation/kms/index.html).

After the reference tests pass, remove unused camera/ISP, Bluetooth and other
peripheral support where dependency analysis permits. Video-only playback does
not require an audio service, but VC4 HDMI may select kernel audio dependencies;
do not delete required modules simply because the application has no audio.

## Minimum userspace

| Component | Minimum requirement | Development/production decision |
| --- | --- | --- |
| C runtime | ARM hard-float glibc, dynamic loader, libgcc and transitive runtime libraries | Keep the existing ABI first. Rebuild against the chosen image SDK/sysroot; the current binary will not become musl-compatible by changing the rootfs. |
| Init and supervision | Mount filesystems, initialize devices, start services, reap children, restart failures with backoff | Keep systemd while trimming Pi OS. For Buildroot, use BusyBox init plus a small explicit service supervisor/respawn policy. Systemd is not a player requirement. |
| Device initialization | Required modules/firmware loaded and predictable DRM/video permissions | Keep udev initially; evaluate devtmpfs + mdev with explicit module loading in Buildroot. Some plugin builds still require libudev/libgudev libraries even without a udev daemon. |
| Playback | Release `video-sync` built with `--features gstreamer` | Start with explicit `--backend kms --decoder v4l2h264dec`, node identity, media, coordinator address and writable output path. Defaults otherwise select simulation/software decoding. |
| GStreamer | Core, app/base/video/allocator support and the plugins below, including their library dependencies | Build selected features; do not install every plugin collection in the final image. |
| Media validation | `ffprobe` executable with local MP4/H.264 frame inspection and JSON output | Required by the current application. A smaller build can replace the distro executable; removing it requires application changes. |
| Wi-Fi and addressing | One Wi-Fi authentication manager, firmware, regulatory data, link recovery, and static addressing or one DHCP client | Keep NetworkManager during reference work. Buildroot candidate: wpa_supplicant + BusyBox udhcpc. Avoid duplicate network managers. |
| Clock management | One Chrony instance, explicit LAN reference, readable clock quality/drift state | Required for the intended synchronized appliance; not integrated into the current player estimator. No Internet NTP dependency. |
| Remote maintenance | SSH key authentication, shell, rsync and stable node addresses | Keep OpenSSH + rsync initially. Dropbear is a later size option only after verifying the existing Mac workflow. |
| Logging | Small bounded logs, error/health events and rotation or capped buffers | Full per-frame output is a test mode; production logging needs changes described below. |

In fixed-coordinator mode, run one designated coordinator on the LAN. If a Pi
hosts it, supervise it as an additional process. In elected-coordinator mode,
each player can take the coordinator role within the same process. Give each
player durable writable election state. See [elected coordinator](rust.md#elected-coordinator).

For a minimal network with static IPs and an explicit coordinator address,
neither DNS nor mDNS is essential to the application. Our current
`video-a.local` SSH workflow **does** rely on mDNS, so retain Avahi in the
development image or replace `.local` with an IP/SSH alias before removing it.
Do not remove D-Bus/polkit while retained NetworkManager or other services still
depend on them.

### GStreamer plugin allowlist

These factories and plugin names were confirmed on `video-a`:

| Factories used | Plugin | Current plugin file |
| --- | --- | --- |
| `filesrc` (also `queue`/`fakesink` for probes) | coreelements | `libgstcoreelements.so` |
| `qtdemux` | isomp4 | `libgstisomp4.so` |
| `h264parse` | videoparsersbad | `libgstvideoparsersbad.so` |
| `v4l2h264dec` | video4linux2 | `libgstvideo4linux2.so` |
| `appsink`, `appsrc` | app | `libgstapp.so` |
| `kmssink` | kms | `libgstkms.so` |

Keep the shared libraries those plugins load, including applicable GLib/GObject,
GStreamer base/video/allocator helpers, libdrm and V4L2 discovery dependencies.
An `ldd` check on `video-sync` alone misses dynamically loaded plugins. Package
the plugin scanner/cache support expected by the selected GStreamer build and
provide a writable cache or a validated image-specific registry; test cold-cache
startup. No software decoder plugin is required for the production hardware
pipeline. Keep `avdec_h264` only in the diagnostic image if comparisons need it.

## Components to exclude from the final appliance

- X11, Wayland, desktop sessions, display managers, browsers, windowed sinks,
  general-purpose GUI libraries and font stacks unless a retained dependency
  actually needs them. KMS itself does not require Mesa/OpenGL rendering.
- Docker, Rust/Cargo, compilers, headers, Git, build caches and source trees.
  Build on the Mac/build host and deploy target artifacts.
- Python, GI bindings and lab/report utilities in the production runtime.
  The current `make hardware-display` runner uses Python on the Pi; keep that
  in a diagnostic image or replace its orchestration before removing Python.
- Full FFmpeg command-line transcoding tools, encoders, unrelated media formats,
  audio servers, Bluetooth services, camera auto-detection, printing and disk
  automounters. Retain the subset required by `ffprobe` and driver dependencies.
- cloud-init and resize/provisioning work on every normal boot. Bake completed
  configuration into the image or a separate one-time provisioning path first.
- Automatic package updates, periodic apt jobs, unnecessary cron jobs, login
  managers/gettys and persistent verbose journals in the production image.
  Keep a recovery console in development and an intentional maintenance path.

An installed but inactive package primarily costs storage; an active daemon
also costs RAM and scheduling/I/O. Measure those separately. Do not manually
delete arbitrary shared libraries from the reference image to chase size.

## Application work needed for a genuinely small, fast appliance

### Move full media validation out of every startup

[`src/media.rs`](../src/media.rs) currently launches `ffprobe -show_frames` and
parses frame metadata before READY. That requires frame-level inspection,
including H.264 decode capability in the probe, rather than just reading an MP4
header. The distro `ffprobe` links a large general-purpose multimedia stack.
Its full-file scan adds startup CPU and latency proportional to media length.
The 64 MiB capture limit in Rust is not a total process-memory bound; JSON
parsing, ffprobe and decoder memory are additional costs. See
[ffprobe's frame reporting options](https://ffmpeg.org/ffprobe.html#Main-options).

First ship a reduced `ffprobe` build with only the needed local-file/container/
H.264/JSON capabilities and its actual dependency closure. Keep frame-validation
semantics unchanged and test it against valid and deliberately invalid media.

Then add an install-time validation manifest bound to the exact asset content,
media-contract version and session requirements. At boot, verify asset identity
and compatibility without rebuilding the entire frame list. A full-file digest
still costs an SD read, so measure it too. Preserve mismatch/corruption detection;
do not simply skip checks to improve boot numbers. Once that replacement is
verified, production images can omit ffprobe and its FFmpeg libraries.

### Bound production telemetry

Finite diagnostic mode writes a JSON record for every frame. A retained
30-second run produced 325,779 bytes, roughly **37 MiB/hour**
or **0.9 GiB/day** at the same rate. This is a sample-based estimate, not a fixed
record size. Continuous per-frame SD logging is unsuitable for a minimal image;
putting the same unbounded file on tmpfs would eventually exhaust RAM instead.

The new unattended mode uses periodic summaries and size-bounded rotation; see
[its logging policy](unattended.md). Keep full frame capture limited to diagnostics
and collect all retained segments required by the timing report.

### Define long-lived service behavior

The finite hardware runner remains a diagnostic tool. The application now also
supports indefinite sessions, retry/backoff, session replacement, bounded health
logs and Pi OS boot services; see [unattended playback](unattended.md). A restarted
player rejoins the existing timeline. A restarted coordinator creates a new
readiness barrier/session; persistent coordinator timelines remain future work.

Production services use bounded volatile logging. For Buildroot, preserve the
same process supervision and runtime-directory behavior with the selected init
system. Validate power-on recovery and long-duration operation before treating
this as a production appliance. Chrony readiness gating and hardware watchdog
recovery are still separate work.

## Fast boot requirements

Start device setup, Wi-Fi, clock management and the player as soon as their own
dependencies permit. SSH and maintenance tasks must not hold up playback.
Use bounded readiness/retry checks rather than fixed sleeps or a blanket
"network online" dependency on unrelated interfaces.

For the current player, the actual path is:

1. Pi firmware loads the kernel; root and device nodes become available.
2. Wi-Fi associates, addressing becomes usable and the coordinator is reachable.
3. The player obtains session configuration, scans/validates media, prerolls the
   decoder and prepares KMS, then sends READY.
4. The coordinator waits for every required node and schedules a common start.
   Its current default lead is three seconds after the readiness barrier.
5. The player submits the first selected frame; HDMI scanout and the display's
   own processing occur afterward.

These milestones describe shared playback. Current multi-node elected mode can
loop locally while a coordinator is unavailable, then reopen its backend to join
the shared timeline. Measure power-to-local-picture and power-to-shared-picture
separately. Moving the full media scan out of startup still requires an
application change.

Keep Wi-Fi/clock startup independent of Internet availability. Use an explicit
LAN reference; configure an intentionally isolated Chrony master if required.
The current Rust estimator uses monotonic clocks and TCP replies, not Chrony
clock-quality gating. The OS clock service alone will not deliver physical
frame synchronization. See [Chrony's LAN time-source configuration](https://chrony-project.org/doc/4.8/chrony.conf.html).

Optimize in this order: remove repeated provisioning and unnecessary waits;
reduce media-validation work; avoid scanning unused plugins; remove unnecessary
services; then reduce kernel/modules and boot artifacts. Evaluate initramfs
removal only when the drivers needed to mount root are built in or otherwise
available. Avoid loading the entire root filesystem into a RAM-backed initramfs
on a 512 MiB device.

## Filesystem and update layout

| Area | Suggested contents and policy |
| --- | --- |
| Boot partition | Matched firmware, kernel, DTB, selected overlays and boot configuration; read-only during operation. |
| Root | Kernel modules, runtime libraries/plugins, init and system tools; read-only during operation. Begin with read-only ext4; compare SquashFS compression against decompression/boot costs later. |
| Persistent data | Node identity/network configuration, unique SSH host keys, clock drift state, media, retained application releases and atomic activation metadata. Writable for provisioning/updates, with an explicit policy for normal playback. |
| `/run`, `/tmp` and logs | Size-limited tmpfs for PID/socket/cache files and bounded temporary diagnostics. Avoid full-size writable root overlays that can quietly consume RAM. |

Keep video on SD; do not preload entire clips into RAM by default. Do not reduce
the measured decoder/scanout memory budget to make room for a RAM disk. Start
with no SD-backed swap and prove memory headroom; retain a small measured zram
configuration only if its resilience benefit justifies the CPU/RAM cost.

Preserve versioned application rollback. Limit retained releases after collecting
evidence. A read-only OS cannot be updated by treating system libraries as an
ordinary rsync target: build a matched replacement image. A/B OS slots are an
optional recovery mechanism with a storage cost, not part of the smallest
single-slot image. Provision unique identities/host keys once and preserve them
across updates. Keep an operator-accessible recovery image/SD workflow.

## Build and resource budgets

Buildroot is the proposed production image builder, with project configuration,
kernel config, rootfs overlay and application package kept in a `br2-external`
tree. Pin the Buildroot release, kernel/firmware commits, package versions and
hashes. Use its generated SDK/sysroot to rebuild the Rust/GStreamer application.
Begin with glibc; changing libc and kernel/decoder interfaces at the same time
would make regressions harder to isolate. The
[Buildroot manual](https://buildroot.org/downloads/manual/manual.html) describes
the init, device-management, SDK and external-tree options.

The following are **provisional engineering budgets**, not achieved measurements
or a claim about the absolute smallest possible image:

| Metric | Initial objective | Measurement rule |
| --- | --- | --- |
| Installed OS + boot content | At most 256 MiB, excluding media, logs, data and rollback copies | Count installed bytes and report partition/image sizes separately; compressed download size is a different metric. |
| Idle OS RAM | At most 64 MiB unavailable RAM after networking is ready, with no player | Record `/proc/meminfo`, `MemAvailable`, slab and proportional process memory; separate firmware reservations/CMA and reclaimable cache. |
| Playback/startup headroom | At least 128 MiB `MemAvailable` through the worst validated startup/loop/recovery case | Record peaks as well as steady state; no OOM or ongoing swap dependence. Test 720p first, then 1080p separately. |
| Idle background CPU | Aim below 1% of one CPU core averaged over a quiet minute | State whether CPU is normalized to one core or all four; measure Wi-Fi activity and playback separately. |
| Boot-to-first synchronized frame | Initial aspiration of 15 s on a provisioned device and controlled LAN with coordinator ready | Not a release guarantee. Establish a repeatable baseline before agreeing a hard deadline; report network/clock/session delays separately. |

Do not choose a smaller image over working hardware decode, correct clocks,
bounded memory or reliable recovery. Tune the budgets after controlled physical
measurements rather than substituting idle RSS or software submission timestamps
for end-to-end behavior.

## Validation and implementation sequence

1. Preserve the reference image. Capture at least 20 provisioned cold boots,
   excluding the first provisioning boot from normal-boot statistics. Record
   power-on, kernel entry, network usable, media ready, session start and first
   visible frame. `systemd-analyze` helps on Pi OS but omits firmware/display
   latency and is unavailable with BusyBox init. Use monotonic milestone logs
   and an external camera/measurement for power-to-visible timing.
2. Create a trimmed Pi OS image recipe. Complete provisioning once, retain SSH
   access, remove the identified unnecessary services and package groups, then
   repeat the hardware decode/display tests and boot measurements.
3. Address startup validation, bounded logging and long-lived session behavior.
   Keep the full diagnostic image while those changes are verified.
4. Build the first Buildroot image with the minimum runtime above. Validate
   device creation/permissions, Wi-Fi reconnection, clock source, plugin loading,
   cold-cache startup, media rejection and application rollback on a spare SD.
5. Repeat multi-loop tests, restart/late-join/coordinator-change checks, power
   cycling, disconnected HDMI, unavailable LAN master and network outages. Run
   a 24-hour stability/memory/write-volume test, then longer unattended tests.
6. Measure two physical displays against the original less-than-33 ms objective,
   including loops and recovery. The existing software/sink counts do not prove
   that target. Investigate the single-frame KMS count discrepancy alongside
   visual validation before claiming frame-perfect presentation.

The first deliverable should be a version-controlled image recipe and baseline
report, not manual package deletion on the only working player. The eventual
production image should boot with only device initialization, one network stack,
one clock service, supervision and the Rust player active; remote maintenance
and diagnostics should remain deliberate, bounded additions.
