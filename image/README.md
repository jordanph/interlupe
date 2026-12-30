# Raspberry Pi boot images

Build with Docker on macOS or Linux.

```sh
make boot-image       # Raspberry Pi Zero 2 W
# Optionally choose the number of cross-build workers.
IMAGE_JOBS=8 make boot-image
```

The Buildroot 2026.08.2 tarball is checked against its pinned SHA-256.
Docker keeps the build tree and a download cache in the
`video-sync-zero2w-build` volume. Set `IMAGE_BUILD_VOLUME` to a different
name for a fresh build, especially after changing Buildroot package or
kernel selections. Allow several gigabytes of Docker storage and time
for kernel, media and host-tool compilation.

The build exports `sdcard.img`, boot, system and data images, `SHA256SUMS`,
and root filesystem file hashes and symlink listings. The exported image in
`artifacts/boot-image/` has a 32 MiB FAT partition, two 256 MiB system
slots and an empty 512 MiB data partition. The standby slot initially holds a
copy of the player binary for application-only updates. The installer replaces the
data partition with one sized for the selected video.

The Zero 2 W uses Raspberry Pi Linux 6.12, the Pi firmware pinned by
Buildroot and GStreamer 1.24.13 for stateful H.264 decoding. The image
includes `gst-inspect-1.0` and `gst-launch-1.0` for diagnosis.

The startup image appears on HDMI once Linux has initialized VC4. The
init script draws the bundled 480×270 PPM on the framebuffer before
the player starts. It exits after drawing so the player can take over
KMS. A headless boot continues when the framebuffer is unavailable.

## Provision a spare SD card

The [macOS installer](../installer/README.md) can use a [signed download](../docs/image-releases.md)
or a local base image. For a local build, keep
`sdcard.img.provisioning.sha256` beside it. To provision from Linux, use the
manual process below.

Write `sdcard.img` as a custom image to a **spare** microSD card.
On a Linux machine, mount the fourth partition (label `video-data`).
The paths below are relative to that partition. The same paths appear
under `/data` at runtime.

| Path | Contents |
| --- | --- |
| `node` | One line with the player ID, such as `player-a`. |
| `media/loop.mp4` | The node's aligned H.264 MP4 clip. The repository's `media/player-a.mp4` fixture is 90 frames at 30 fps. |
| `cluster.json` or `coordinator` | An elected-cluster configuration, or one line such as `192.0.2.10:9400` using your external coordinator's actual address. The cluster file takes precedence. |
| `private-wifi` | Installer-generated rank, player count, batch suffix, country and WPA2 key, root-owned mode `0600`. Requires the matching `hosts` file. |
| `wpa_supplicant.conf` | Your Wi-Fi country, SSID and credentials. Set permissions to `0600` and ownership to root. |
| `ethernet` | Empty file that selects Ethernet and runs DHCP on the first detected Ethernet interface. Use a supported USB Ethernet adapter. Leave all three network files absent for offline playback. |
| `developer` | Optional [Developer Mode](../docs/developer-mode.md) settings. Requires an authorized public key. Each flag occupies one line (`ssh`, optional `verbose` and `persistent`). |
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
use a distinct `node` value. A player configured for an existing Wi-Fi network waits for a connection and a
LAN IPv4 address. After 15 seconds in the same state, HDMI shows either
Wi-Fi or DHCP guidance and the Pi keeps retrying. Playback starts when Wi-Fi is ready, even
if other players are still booting. A single-player cluster can start offline.
The data partition is mounted `noexec`.
For [dashboard updates](../docs/network-updates.md), supply the release public
key and version when building. Unkeyed development builds leave the updater
disabled. Cards predating this layout require a one-time reflash.

## On-screen troubleshooting

The boot screen also checks for missing player settings and a missing or
empty clip. If playback cannot start or resume, repeated failures of the
same kind must span at least 15 seconds before a message appears. Retry
backoff can make this longer. A successful frame submission resets the
timer. An unavailable HDMI output can prevent the message itself from
appearing. Use [Live monitor](../docs/developer-mode.md) when available.

| Message | What to check |
| --- | --- |
| Can’t join Wi-Fi | Check the 2.4 GHz network name, password and range. |
| No IP address | Check the router’s DHCP service and available leases. |
| Waiting for other players | Check power and network connectivity on the other players. |
| Can’t load player settings | Check card assignment and recreate missing or invalid settings with the installer. |
| Can’t play the video | Validate the original clip and recreate the affected card. |
| Can’t start HDMI output | Check the cable, TV input and display mode. |

Regenerate the boot splash and bundled cards on macOS with `swift dev/error-cards.swift`.
Deploy the complete image so the launcher, framebuffer permissions, artwork
and player are updated together.

## Private Wi-Fi

Use the installer to provision one batch. Each player keeps its own
`10.42.0.<rank>/24` address across role changes. The data mount adds the
same peer names to `/etc/hosts` on every card. Player addressing is static. With Dashboard enabled the active host
runs udhcpd for management clients at `10.42.0.200–239`. The AP provides
no internet route or external DNS. The player binds independently of the radio and
can start without a quorum. Wi-Fi hosting never grants a playback vote.

On channel 6 each player looks for `vs-<batch>-<rank>` before hosting,
waiting about four seconds per rank on an empty channel. A client gives
its current host ten failed one-second status polls before rediscovery.
When two networks meet, clients periodically look for a lower-ranked host.
An empty secondary AP periodically stops hosting to scan in client mode.
This allows convergence on radios that cannot scan while hosting. Keep
players in mutual radio range. Recovery takes time and screens can drift
during an outage. Maximum client count and timing depend on firmware and
radio conditions. Test the intended set size on hardware.

For a two-screen check, use matching timecode clips and disconnect any LAN.

1. Boot both together. Check that only one batch SSID remains and the
   displayed frame counts converge.
2. Power off the host for at least 45 seconds. Check that the other screen
   keeps looping without a Wi-Fi error and advertises its own SSID.
3. Restore power. Check that the returning player joins the survivor's
   running loop without resetting it. Repeat with the other player first.
4. Boot the boards separately out of range, then bring them together.
   Allow a minute for the empty secondary AP to rescan. Check both
   the surviving SSID and visible sync over multiple loops.

## First hardware checks

With two RØDE adapters connected to a Mac, run
[`make hardware-qa`](../docs/hardware.md#dual-hdmi-capture-on-macos)
during moving playback, or `make capture-record DURATION=90` before a reboot.

If you provisioned SSH, use the DHCP lease on an existing network or the static address on private Wi-Fi.

```sh
ssh player@NODE_IP 'video-sync --version'
ssh player@NODE_IP 'gst-inspect-1.0 v4l2h264dec && gst-inspect-1.0 kmssink'
ssh player@NODE_IP 'cat /run/video-sync/health.jsonl'
```

Look for the interlupe splash followed by fullscreen video through
several loops. Power-cycle with the card provisioned and check when
the splash appears, whether HDMI blanks during the transition, and
whether playback returns. On existing Wi-Fi, check the HDMI error after sustained Wi-Fi loss,
automatic recovery and shared rejoin. On private Wi-Fi, verify that local
playback continues throughout the outage.
Serial boot logs are available at 115200 baud if SSH is absent.
See the [image analysis](../docs/boot-image-manifest.md) for the dependency
inventory and physical measurement plan.

## Initial Zero 2 W build verification

The original single-slot build was 800 MiB. A/B images are now 1,056 MiB plus the MBR.
About 109 MiB of space is used in the boot and root partitions combined,
including filesystem metadata. The image checksums and read-only ext4
checks passed. Under ARMv7 userspace emulation, the built `ffprobe`
reported all 90 fixture frames, the GStreamer MP4/H.264 parser pipeline
ran, and the built player completed a 90-frame simulation session over
TCP loopback. Physical boot, Wi-Fi, hardware decode and HDMI playback
still need the spare-card test.
