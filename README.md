# Video Sync

Video Sync plays looping videos across Raspberry Pi displays. Each player
decodes its own file and shares timing over the local network. A single player
can run offline. In a two-player set, one player can start on its own and the
second joins the running timeline.

To keep the cost per screen low, Video Sync targets the **Raspberry Pi Zero 2 W**.
Its built-in Wi-Fi lets players sync without extra network hardware.

## Prepare a set of displays

1. Gather one Pi, microSD card, HDMI display and power supply per player.
   Choose **Private Wi-Fi** for router-free playback. One player hosts the
   network automatically. You can also use existing 2.4 GHz Wi-Fi or Ethernet.
   A Zero 2 W needs a supported USB adapter for Ethernet.
2. Export one H.264 MP4 per display at a constant 23.976, 24, 25, 29.97 or 30 fps,
   up to 1920 × 1080,
   with 8-bit 4:2:0 video and no B-frames. Start on a keyframe at timestamp
   zero and include a keyframe at least every two seconds.
   The maximum group sizes in rate order are 47, 48, 50, 59 and 60 frames.
   Give every video the same frame rate and frame count. For HDMI sound, include one
   mono or stereo AAC or MP3 track. Each Pi plays its own soundtrack.
   For a single sound source, export the other videos without audio.
3. In Video Sync Installer, assign each player a name and video.
   Configure the network, then choose direct card writing or image export.
   A download-enabled build fetches and verifies the software
   and saves it for offline use. Development builds can use local images.
4. Review the assignments before writing. **Writing erases the selected disk.**
   Keep exported images private because they can contain network credentials.
   Insert each card, connect HDMI and power up the players.

See the [installer guide](installer/README.md) for network testing, replacing
cards and verifying writes. The [hardware checklist](image/README.md#first-hardware-checks)
covers first boot and recovery.

For SSH access, the live monitor, log collection and temporary player builds,
see [Developer Mode](docs/developer-mode.md).

## Build from source

The local workflow uses macOS, Rust, Xcode command line tools and Docker.
Run these commands from the repository root.

```sh
make boot-image
./installer/bundle.sh
open 'installer/target/release/bundle/Video Sync Installer.app'
```

Keep `artifacts/boot-image/sdcard.img` and its matching
`sdcard.img.provisioning.sha256` together for local installation.

For a download-enabled installer, follow the [signed image release guide](docs/image-releases.md).
It covers building the Zero 2 W image from a tag, testing the candidate and promoting
it to Cloudflare R2. Review the [distribution checklist](docs/distribution.md)
before publishing.

## Development

| Area | Where to start |
| --- | --- |
| Rust player, coordination and decoding | [Runtime guide](docs/rust.md) and [source](src/) |
| Board configuration and boot services | [Buildroot](image/README.md) and [image inventory](docs/boot-image-manifest.md) |
| Simulation, fixtures and Docker | [Development guide](docs/development.md) and [utilities](dev/) |
| Raspberry Pi OS and SSH deployment | [Hardware guide](docs/hardware.md) and [unattended services](docs/unattended.md) |
| Image packaging and publishing | [Release scripts](tools/) and [GitHub Actions](.github/workflows/) |
| Static site and setup guide | [Website](website/README.md) |

Run `make test` for Rust and Python checks and `make lab` for a local
two-player simulation. The [installer tests](installer/README.md) use
a real base image and generated media. The Pi 5 HEVC path is available
separately for Raspberry Pi OS development. See [hardware results](docs/archive/hardware-results.md)
for recorded tests. Measuring visible synchronisation across displays still
requires a physical test.

## Reclaim disk space

Run cleanup commands after builds and tests finish. Preview commands with
`make -n clean-all`.

| Command | Removes |
| --- | --- |
| `make clean` | Root Rust target and installer compilation outputs |
| `make clean-dev` | Python caches and standard local, Docker and decode lab logs and reports |
| `make clean-website` | Website dependencies and generated site |
| `make clean-all` | All three groups above |

These commands keep the bundled Mac app, downloaded source archives, media,
base images, exported cards, hardware evidence, versioned releases and Docker
volumes. Rebuild the site with `cd website && npm ci && npm run build`.
