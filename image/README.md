# Raspberry Pi boot images

Build with Docker on macOS or Linux.

```sh
make boot-image       # Raspberry Pi Zero 2 W
make boot-image-pi4   # Raspberry Pi 4 Model B
# Optionally choose the number of cross-build workers.
IMAGE_JOBS=8 make boot-image-pi4
```

The Buildroot 2026.08.2 tarball is checked against its pinned SHA-256.
Docker keeps separate build trees and a shared download cache in the
`video-sync-zero2w-build` volume. Set `IMAGE_BUILD_VOLUME` to a different
name for a fresh build, especially after changing Buildroot package or
kernel selections. Allow several gigabytes of Docker storage and time
for kernel, media and host-tool compilation.

The build exports `sdcard.img`, its three partition images, `SHA256SUMS`,
and root filesystem file hashes and symlink listings. Zero 2 W exports to
`artifacts/boot-image/`, and Pi 4 Model B exports to
`artifacts/boot-image/pi4/`. The bases have a 32 MiB FAT partition, a 256 MiB system
partition, and an empty 512 MiB data partition. The installer replaces the
data partition with one sized for the selected video.

Both profiles use Raspberry Pi Linux 6.12, the Pi firmware pinned by
Buildroot, and GStreamer 1.24.13. Each uses its board's kernel configuration,
device tree, boot firmware and KMS overlay. Both profiles use stateful H.264
decoding and the same media contract, so they can join the same playback
cluster. They include `gst-inspect-1.0` and `gst-launch-1.0` for diagnosis.

The startup image appears on HDMI once Linux has initialized VC4. The
init script draws the bundled 480×270 PPM on the framebuffer before
the player starts. It exits after drawing so the player can take over
KMS. A headless boot continues when the framebuffer is unavailable.

## Provision a spare SD card

The [macOS installer](../installer/README.md) can populate either base and
export a mixed batch using [signed downloads](../docs/image-releases.md). For local images, select the base for each model used and keep its
`sdcard.img.provisioning.sha256` beside it. To provision from Linux, use the
manual process below.

Write `sdcard.img` as a custom image to a **spare** microSD card.
On a Linux machine, mount the third partition (label `video-data`).
The paths below are relative to that partition. The same paths appear
under `/data` at runtime.

| Path | Contents |
| --- | --- |
| `node` | One line with the player ID, such as `player-a`. |
| `media/loop.mp4` | The node's aligned H.264 MP4 clip. The repository's `media/player-a.mp4` fixture is 90 frames at 30 fps. |
| `cluster.json` or `coordinator` | An elected-cluster configuration, or one line such as `192.0.2.10:9400` using your external coordinator's actual address. The cluster file takes precedence. |
| `wpa_supplicant.conf` | Your Wi-Fi country, SSID and credentials. Set permissions to `0600` and ownership to root. |
| `ethernet` | Empty file that selects Ethernet and runs DHCP on the first detected Ethernet interface. Use the Pi 4 Ethernet port or a supported USB adapter on the Zero 2 W. Leave both network files absent for offline playback. |
| `authorized_keys` | Optional OpenSSH public keys, one per line. With this file present, the first boot creates a persistent host key and starts key-only SSH as `player`. |
| `hostname` and `hosts` | Optional local hostname and additional IPv4 hosts file entries. The image uses DHCP and resolves `.local` names over mDNS on Wi-Fi and Ethernet. Use fixed DHCP leases and hosts entries if you need static addressing. |

For a single-board test without a separate coordinator, use this
`cluster.json`, put `player-a` in `node`, and connect HDMI before boot.

```json
{
  "peers": {"player-a": "127.0.0.1:9401"},
  "fps": 30,
  "frames": 90,
  "duration": 0,
  "lead": 3
}
```

For a multi-node setup, provision the same cluster map on each card and
use a distinct `node` value. A Wi-Fi player waits for a connection and a
LAN IPv4 address. After 15 seconds without either, HDMI shows a connection
error and the Pi keeps retrying. Playback starts when Wi-Fi is ready, even
if other players are still booting. A single-player cluster can start offline.
The data partition is mounted `noexec`.
To update the player, rebuild the image and preserve the data
partition or back it up and restore it before using a replacement card.

## First hardware checks

Use DHCP lease information to locate the node if you provisioned SSH.

```sh
ssh player@NODE_IP 'video-sync --version'
ssh player@NODE_IP 'gst-inspect-1.0 v4l2h264dec && gst-inspect-1.0 kmssink'
ssh player@NODE_IP 'cat /run/video-sync/health.jsonl'
```

Look for the Video Sync splash followed by fullscreen video through
several loops. Power-cycle with the card provisioned and check when
the splash appears, whether HDMI blanks during the transition, and
whether playback returns. For a multi-node setup, also check the HDMI
error after sustained Wi-Fi loss, automatic recovery, and shared rejoin.
Serial boot logs are available at 115200 baud if SSH is absent.
See the [image analysis](../docs/boot-image-manifest.md) for the dependency
inventory and physical measurement plan.

## Initial Zero 2 W build verification

The generated image is 800 MiB, including the 512 MiB data partition.
About 109 MiB of space is used in the boot and root partitions combined,
including filesystem metadata. The image checksums and read-only ext4
checks passed. Under ARMv7 userspace emulation, the built `ffprobe`
reported all 90 fixture frames, the GStreamer MP4/H.264 parser pipeline
ran, and the built player completed a 90-frame simulation session over
TCP loopback. Physical boot, Wi-Fi, hardware decode and HDMI playback
still need the spare-card test.
