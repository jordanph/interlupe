# Minimal boot image for video-sync

Design based on repository revision `404b002`. The first target is the
**Raspberry Pi Zero 2 W on ARMv7 hard-float glibc**. Use the same Buildroot
external tree for a separate **Pi 5 AArch64 glibc** image. Pi 4 can share the
H.264 userspace profile with Zero 2 W and needs its own boot files, kernel
configuration and physical acceptance run. The [first Zero 2 W recipe](../image/README.md)
exports the image and its generated filesystem manifest. The inventory below
also covers requirements for the proposed Pi 4 and Pi 5 profiles.

The planned first image boots from microSD and runs the current player directly
under Linux. It supports HDMI, local MP4 media, LAN coordination, unattended
restarts and bounded logging. Wi-Fi is the Zero 2 W transport. Pi 5 can use
wired Ethernet if deployment permits it. Retain key-based SSH and rsync on
the first test image so the existing release and recovery workflow is usable.

## Boot partition and kernel

Use a FAT boot partition, read-only ext4 system partition and separate ext4
data partition. Build in the partition parser, block layer, board SD host,
MMC core/block and ext4 needed for the root device. Mount root by PARTUUID
with `rootwait` and `ro`. Direct firmware-to-Linux boot can then omit U-Boot
and the initramfs. Include FAT/VFAT and its NLS dependencies in Linux if the
boot partition will be mounted on-device.

| Board | FAT boot files | Board-specific kernel and firmware |
| --- | --- | --- |
| Zero 2 W | `bootcode.bin`, a matched full `start.elf` and `fixup.dat` pair (or the reference board's selected full pair), `kernel7.img` or an explicitly named ARM zImage, `bcm2710-rpi-zero-2-w.dtb`, `overlays/vc4-kms-v3d.dtbo`, `config.txt`, `cmdline.txt`. Set `arm_64bit=0`. | BCM2710/BCM2837 board support from Raspberry Pi Linux and the `bcm2709` configuration family. H.264 decode uses the VideoCore firmware service. Keep the reference firmware settings and GPU/CMA memory split. The cut-down `start_cd.elf` firmware drops codec support. |
| Pi 5 | Nonempty `config.txt`, `cmdline.txt`, AArch64 kernel (`kernel_2712.img` or an explicit filename matching the config), `bcm2712-rpi-5-b.dtb` and the D0 variant for supported board revisions, plus any overlays explicitly referenced by the config. | Boot firmware resides in the onboard EEPROM. Record its version separately from the SD image. Use the Raspberry Pi BCM2712 kernel configuration and preserve the reference page size initially. Start with the validated 6.18-series kernel and matching Pi GStreamer behavior. Include the full-KMS configuration used by the selected device tree and boot config. |
| Pi 4 | Matched `start4.elf` and `fixup4.dat`, ARM kernel with a matching explicit name or `kernel7l.img`, `bcm2711-rpi-4-b.dtb`, full-KMS overlay if referenced, `config.txt`, `cmdline.txt`. | Onboard EEPROM bootloader, BCM2711 support, the VideoCore H.264 path and the board's own VC4/HDMI configuration. Wired Ethernet uses GENET and the board PHY. Validate this profile independently. |

Sources for the boot file layout and starting configurations.
[Raspberry Pi boot file reference](https://www.raspberrypi.com/documentation/computers/configuration.html#boot-folder-contents),
[Buildroot Zero 2 W defconfig](https://raw.githubusercontent.com/buildroot/buildroot/master/configs/raspberrypizero2w_defconfig),
[Buildroot Pi 5 defconfig](https://raw.githubusercontent.com/buildroot/buildroot/master/configs/raspberrypi5_defconfig).

Keep these kernel facilities either built in or under
`/lib/modules/<kernel-release>/`, including the generated dependency and
alias indexes for any modules. Exact module names and built-in status
come from the selected kernel build.

| Function | Driver or facility to retain |
| --- | --- |
| Board bring-up | Board DTB and its clocks, regulators, GPIO/pinctrl, interrupts, DMA and power-domain drivers. Keep Raspberry Pi firmware mailbox support where selected. On Pi 5 retain the BCM2712 PCIe/RP1 dependencies for any selected peripherals, plus the board's thermal and fan controls. |
| HDMI scanout | `vc4` DRM/KMS, HDMI PHY/controller and hotplug, EDID/DDC/I²C, DRM KMS/GEM/DMA helpers and DMA-BUF import/export. Keep kernel sound or CEC dependencies selected by VC4. Preserve framebuffer emulation in the initial build because current automatic modesetting consults its size before forcing a mode. Supply `/dev/dri/card*` and DRM connector sysfs entries. |
| Zero 2 W and Pi 4 decode | `CONFIG_VIDEO_CODEC_BCM2835` and the downstream `bcm2835_codec`, VCHIQ/MMAL and `vc_sm_cma` stack, common media-controller and V4L2 core, mem2mem and videobuf2 DMA-contiguous dependencies. Hardware decoder node is `/dev/video10` on the Zero reference card. Discover it at runtime. |
| Pi 5 decode | `CONFIG_VIDEO_RPI_HEVC_DEC` (`rpi-hevc-dec`), V4L2 mem2mem, media controller and Request API, videobuf2 DMA-contiguous and DMA-BUF. The current Pi device tree enables the decoder without the retired `rpivid-v4l2` overlay. Preserve the NV12 SAND128 layout and DRM modifier support end to end. Grant access to the paired `/dev/media*` and `/dev/video*` nodes. |
| Video allocations | CMA, contiguous DMA and the DMA heaps used by the selected driver/plugin chain. Keep reference reservations and heap device access where needed. Measure allocation headroom during seek/preroll and recovery before changing CMA. |
| Onboard Wi-Fi | SDIO and the board power-sequence support it uses, `brcmfmac` SDIO, `brcmutil`, `cfg80211`, RF kill and the relevant firmware loader and crypto dependencies. Install the exact `/lib/firmware/brcm/` binary, board-specific NVRAM `.txt` files/links and CLM blobs required by supported radios, as well as the selected wireless regulatory database and signature. Zero 2 W variants can require the BCM43430/43436 family, including the alternate firmware filenames and links. Pi 4/Pi 5 Wi-Fi packages use board-specific BCM43455-family assets where fitted. Verify actual filename requests and association on each supported revision. |
| Wired option | On Pi 5 retain BCM2712 PCIe, RP1, Cadence GEM `macb`, MDIO/PHY library and the populated board PHY driver. On a wired-only Pi 5 image, the Wi-Fi firmware and supplicant can be dropped after wired bring-up passes. |
| Linux runtime | ELF loader support, devtmpfs, procfs, sysfs, tmpfs, Unix sockets, TCP/IP, netlink and packet sockets for network setup, monotonic and high-resolution timers, futexes, entropy/`getrandom`, and PTYs for maintenance. |

[BCM2835 codec Kconfig](https://raw.githubusercontent.com/raspberrypi/linux/rpi-6.18.y/drivers/staging/vc04_services/bcm2835-codec/Kconfig),
[Pi HEVC codec Kconfig](https://raw.githubusercontent.com/raspberrypi/linux/rpi-6.18.y/drivers/media/platform/raspberrypi/hevc_dec/Kconfig),
[Pi 5 device tree](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/arch/arm64/boot/dts/broadcom/bcm2712-rpi-5-b.dts),
[Pi firmware packaging history](https://github.com/RPi-Distro/firmware-nonfree/commits),
[Pi kernel HEVC compatibility report](https://github.com/raspberrypi/linux/issues/7536).

## Target userspace

| Include | Files, binaries and responsibilities |
| --- | --- |
| BusyBox | `/sbin/init` through BusyBox, shell and applets used by init and maintenance scripts. Include mount/umount, mkdir/install or equivalents, chmod/chown, logger and bounded syslog support, process control, IP address/route setup, and `udhcpc` with its lease hook if using DHCP. Use a respawn service with explicit restart delay and privilege drop. |
| Device discovery | devtmpfs plus a standalone udev provider on the first common image. Include the daemon, coldplug tooling (`udevadm`), rules, and its shared libraries. Include `kmod`/`modprobe` with support for the chosen module compression if retaining modules. Use rules to give the unprivileged player access to the relevant DRM primary, video and media nodes. Start after those devices are ready. The inspected Buildroot `v4l2codecs` recipe requires a udev provider and libgudev. Explore mdev as a Zero-only trim once the selected `video4linux2` build has been verified. |
| Player | `/usr/bin/video-sync`, built with `--features gstreamer` against the image SDK and installed with explicit continuous KMS arguments. The same executable supplies the standalone coordinator subcommand when that topology is used. |
| ABI and libraries | ARMHF `/lib/ld-linux-armhf.so.3` or AArch64 `/lib/ld-linux-aarch64.so.1`, glibc, `libgcc_s.so.1`, GLib/GObject and the GStreamer core, app and video libraries are confirmed direct dependencies of the existing release artifacts. Retain the selected build's transitive libraries, including GStreamer base, allocators, codec parser support, libdrm, libudev/libgudev as selected, and any required GLib, compression, threading/math, C++ and network/crypto runtime libraries. Resolve exact SONAMEs and symlinks from the built artifacts. |
| Media validation | `ffprobe` on the player's PATH with local file input, MOV/MP4 demuxing, the target codec parser and native software decoder, JSON output, and its linked FFmpeg libraries and dependencies. Start with `libavformat`, `libavcodec` and `libavutil`, then retain any further libraries required by the actual selected build. Use H.264 on Zero/Pi 4 and HEVC on Pi 5. The software decoder in this row is for the current frame-level validator, independent of hardware playback. |
| Addressing | `wpa_supplicant` with nl80211 and WPA features matching the access point, its configuration and selected crypto/netlink libraries, plus `udhcpc` or static IP/route setup. Keep the supplicant and lease/reconnect handling running as appropriate. Configure `/etc/hosts` or LAN DNS and the glibc resolver configuration if using names. For `.local`, provide an mDNS responder and working resolver integration (for example Avahi, D-Bus and NSS mDNS). |
| Clock and operations | `chronyd` and optionally `chronyc` for LAN time and quality reporting. Chrony is useful for operations and cross-node measurements. The player uses its own monotonic-clock estimator over TCP and can operate without Chrony. Keep one time service and a LAN reference where the deployment needs wall time or comparative diagnostics. |
| Maintenance | `sshd`, its target helpers and `ssh-keygen` if generating keys on-device, the login shell, `rsync` and their linked libraries. Provision key-only access and unique persistent host keys. Keep a UART console/getty on the diagnostic variant and include `e2fsck` where unmounted data-volume repair will run on-device. |
| Configuration and state | Init/service and udev rules, users/groups and permissions, mount table, hostname, network settings, media, player arguments and node identity. Put video and writable persistent state on the data partition. Put GStreamer cache, sockets, PID files and capped logs on size-limited tmpfs. |

[Buildroot GStreamer package configuration](https://raw.githubusercontent.com/buildroot/buildroot/master/package/gstreamer1/gst1-plugins-bad/Config.in),
[FFmpeg package recipe](https://raw.githubusercontent.com/buildroot/buildroot/master/package/ffmpeg/ffmpeg.mk),
[ffprobe frame inspection](https://ffmpeg.org/ffprobe.html).

### GStreamer plugins to ship

| Profile | Factory → plugin file |
| --- | --- |
| Both | `filesrc` / `capsfilter` → `libgstcoreelements.so`; `qtdemux` → `libgstisomp4.so`; `appsink` / `appsrc` → `libgstapp.so`; `kmssink` → `libgstkms.so`. |
| H.264 | `h264parse` → `libgstvideoparsersbad.so`; `v4l2h264dec` → `libgstvideo4linux2.so`. |
| HEVC | `h265parse` → `libgstvideoparsersbad.so`; `v4l2slh265dec` → `libgstv4l2codecs.so`. |

Ship `gst-plugin-scanner` at its configured path and give the player a
writable registry location under `/run`. Scan on the target after module
loading and permission setup. The hardware factories depend on the devices the
plugin can open, so validate first boot with an empty registry under the actual
service account. Separately verify the Pi 5 decoder advertises the SAND128
DMA-BUF path, that the bridge negotiates it with the sink, and that the picture
looks correct through loops and seeks. Start from the Raspberry Pi 6.18
kernel plus Pi OS GStreamer 1.26.2 reference behavior. A stock Buildroot
GStreamer version number is insufficient evidence that the same caps and
metadata are exposed.

[GStreamer stateless codec discovery](https://gstreamer.freedesktop.org/documentation/v4l2codecs/index.html),
[GStreamer KMS sink](https://gstreamer.freedesktop.org/documentation/kms/index.html),
[Repository Pi 5 SAND verification](hardware.md#pi-5-sand-metadata-fix--3-november-2026).

Use a diagnostic variant with `gst-inspect-1.0`, `gst-launch-1.0`,
`v4l2-ctl`, `media-ctl`, `modetest`, `iw`, `ethtool` and access to kernel
logs. Python is also needed on the target for the existing Pi hardware test
runners where they execute Python there. The production image can omit those
tools and Python, plus compilers, Cargo, package managers, Docker, desktop and
graphics rendering stacks, software GStreamer decoders and pixel converters,
audio services, and FFmpeg transcoding binaries. Retain any shared library
that the configured runtime still needs.

## Service startup and data layout

- Mount persistent data and create the media, state and runtime paths before
  starting playback. An appliance can keep its OS read-only while retaining
  a writable `/data` directory. Keep node identity, network credentials, SSH
  host keys, optional clock drift state, media and release pointers there.
- Start Wi-Fi/addressing and device setup in parallel. Start SSH and Chrony
  independently of player readiness. Supervise the player as its own user
  with access to the mounted media and video devices. Preserve app health
  summaries and bounded log retention.
- With a fixed coordinator, configure its address and keep the coordinator
  process on the designated host. With an elected coordinator, give each
  appliance the same cluster JSON and its own persistent `--election-state`.
  The adjacent lock file and temporary replacements need a writable directory
  with locking, atomic rename and `fsync` semantics. Keep it on ext4 and
  preserve it across reboots and application updates.
- For elected-mode local playback before Wi-Fi is up, prefer hostname-form
  cluster entries and provision their IPv4 resolution. The current binary
  binds the hostname entry to all IPv4 interfaces while resolving peers in the
  background. A numeric local entry binds to that exact address and will
  need it configured first. Stable per-node addresses and a generated
  `/etc/hosts` file can avoid an mDNS daemon. In a two-player cluster both
  nodes are required for shared playback. A lone node can play locally and
  rejoin once shared coordination is available.
- Measure first local HDMI picture and first synchronized HDMI picture
  separately. Media parsing/validation and hardware preroll can hold up both.
  The elected or external coordinator also adds readiness and scheduled-start
  delays before shared playback.

[Current cluster behavior and options](rust.md#elected-coordinator).

## Build and prove the image

1. **Inventory the reference.** Capture boot files and config, kernel config,
   driver bindings and module dependency/firmware requests from each board.
   Include DRM connector/plane details, full successful `gst-inspect` output
   under the intended service user, ffprobe version, and peak resource
   measurements. Use the current Pi OS cards as controls.
2. **Build a pinned Linux-host recipe.** Add a Buildroot `br2-external` tree
   with board defconfigs, kernel fragments, rootfs overlay and permissions,
   `video-sync` Cargo package, and a `genimage` recipe for FAT/root/data.
   Pin and hash Buildroot, Pi kernel, firmware, GStreamer and its Pi patches
   if required, FFmpeg, Rust and other package inputs. Build in a Linux
   container or CI from the Mac. Keep `genimage`, `mkfs.vfat`, mtools,
   `mke2fs`, depmod, cross compiler and Cargo on the build host. Export one
   image, SDK, checksum and manifest per board profile.
3. **Check the full dependency closure before flashing.** Enumerate
   `PT_INTERP`, `DT_NEEDED` and SONAME symlinks recursively for every runtime
   executable, plugin and library with the SDK's `readelf` or equivalent.
   Include plugin scanner/discovery, NSS modules loaded at runtime, device
   rules, firmware symlinks and module aliases. Export installed package,
   file, module and firmware manifests with bytes and hashes. Validate the
   reduced ffprobe against representative good and rejected media from the
   current validator. Preserve the stock recipe first if an aggressive FFmpeg
   feature selection changes validation behavior.
4. **Test on spare cards.** Verify first power-on and cold-cache startup,
   on-device validation, a visible picture with correct color and no tiling
   corruption, repeatable loops, HDMI hotplug and mode selection, Wi-Fi
   reconnect, offline local mode and shared rejoin where configured, and
   recovery after process exit or power loss. Test production codecs and
   resolutions, including Pi 5 4K30. Collect repeated cold-boot milestones and
   at least a 24-hour soak. Record boot bytes, unpacked OS bytes, idle and peak
   RAM, CMA headroom, and workload CPU separately. Verify the physical
   33 ms sync objective with external display measurement.
5. **Measure before trimming further.** First reduce unused plugins and
   daemons. The biggest app-side boot opportunity is moving full frame
   validation to media installation using a manifest bound to asset content,
   session contract and validator version. Retain a way to detect wrong or
   corrupted media. Once that path is implemented and verified, remove
   `ffprobe` and its dedicated libraries from production. Tune kernel size,
   rootfs compression and maintenance packages against the cold-boot and
   headroom measurements.

[Buildroot user manual](https://buildroot.org/downloads/manual/manual.html),
[Existing minimal-OS budgets and baseline](minimal-os.md).
