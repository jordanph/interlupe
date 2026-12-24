# Player image inventory

The Zero 2 W Buildroot image includes the ARMv7
Rust player with GStreamer, a glibc userspace and a board-specific kernel,
device tree and firmware. The [Pi 5 HEVC experiments](archive/hardware-results.md)
use Raspberry Pi OS and have no installer image.

| Model | Build | Boot files | Networking |
| --- | --- | --- | --- |
| Zero 2 W | `make boot-image` | [Zero 2 W layout](../image/zero2w/genimage.cfg) | Wi-Fi or USB Ethernet |

## Disk layout

| Partition | Base size | Contents |
| --- | --- | --- |
| FAT boot | 32 MiB | Firmware, configuration, zImage, device tree, KMS and Bluetooth overlays |
| Read-only ext4 system | 256 MiB | Linux userspace, player, multimedia and network services |
| Writable ext4 data | 512 MiB | Empty on release. The installer replaces it with a partition sized for each player's video and configuration. |

The MBR signature identifies the board. The installer checks the signature,
partition layout and SHA-256 digest before use. The current system label
`vs-dashboard-v2` adds local monitoring, scheduled playback controls,
private Wi-Fi management leases and Ethernet link-local fallback.
The v2 dashboard requires an acknowledgement from each player for pause and play.
The earlier v1 dashboard lacks this check. The older label `vs-rates-v1` adds five-rate playback and refresh selection to the features of
`vs-developer-v1`. Both support [Developer Mode](developer-mode.md),
private Wi-Fi and Ethernet. The earlier `vs-private-v1` label supports both
network modes without the developer helpers.
Older `vs-ethernet` images still support Ethernet.

## Runtime dependencies

- The [kernel fragment](../image/common/linux.fragment) and board configuration
  supply the BCM2835 codec, V4L2, VC4 DRM/KMS, DMA-BUF and CMA support.
  Keep Wi-Fi firmware, regulatory data, Ethernet drivers and device rules.
- The [post-build script](../image/common/post-build.sh) keeps the core,
  app, ISO MP4, H.264 parser, Video4Linux2 and KMS GStreamer plugins.
  Hardware playback uses `v4l2h264dec` and `kmssink`. Keep the plugin
  scanner and its runtime dependencies. The installer scans the full clip,
  and the player still needs `ffprobe` for startup metadata.
- HDMI audio needs the VC4 HDMI codec module, the ALSA card and PCM
  configuration, and membership of the player account in the audio group.
  Keep the GStreamer audio parsers, libav AAC and MP3 decoders, audio
  converter, resampler and ALSA sink. Older images lack these dependencies.
  Updating the player binary alone will leave them silent.
- BusyBox init supervises Wi-Fi, DHCP, SSH and the player. Avahi and NSS
  resolve local names. SSH needs provisioned public keys. The unprivileged
  player reads media and cluster settings from `/data` and stores election
  state in `/data/state/election.vote`. Health logs and the plugin registry
  live under `/run/video-sync` on tmpfs.
- The [player startup script](../image/common/rootfs/usr/libexec/video-sync-player)
  starts immediately on private Wi-Fi. The [private network service](../image/common/rootfs/usr/libexec/video-sync-private-wifi)
  uses iw, hostapd, hostapd_cli, wpa_supplicant and wpa_cli on wlan0.
  Only existing multi-player Wi-Fi networks gate playback on association and IPv4.
  Once networking is ready, a player can start locally while waiting for
  peers. The late joiner seeks to the running timeline.

## Verification

The [target check](../image/common/verify-target.sh) checks required files,
firmware, libraries and modules. Each build exports the disk and partition
images, `SHA256SUMS`, a provisioning checksum, file hashes and symlink
inventory. See the [image guide](../image/README.md) for provisioning and
hardware checks and the [release guide](image-releases.md) for publication.

Measure first visible playback after a cold boot, loop continuity, power-loss
recovery, network rejoin and physical inter-display timing. Record the board,
release and display modes with each result. Decoder and KMS submission logs
alone cannot establish visible timing.

Earlier [design requirements](archive/minimal-os.md) and
[proposed dependency inventory](archive/boot-image-manifest.md) are retained
for board porting and measurement history.
