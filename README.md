# Video Sync

Video Sync plays looping videos across Raspberry Pi displays. Each player
decodes its own file and shares timing over the local network. A single player
can run offline. In a two-player set, one player can start on its own and the
second joins the running timeline.

The macOS installer prepares microSD cards for **Raspberry Pi Zero 2 W** and
**Raspberry Pi 4 Model B**. You can mix models in a single batch.

## Prepare a set of displays

1. Gather one Pi, microSD card, HDMI display and power supply per player.
   Choose **Private Wi-Fi** for router-free playback. One player hosts the
   network automatically. You can also use existing 2.4 GHz Wi-Fi or Ethernet.
   A Zero 2 W needs a supported USB adapter for Ethernet.
2. Export one H.264 MP4 per display at constant 30 fps, up to 1920 × 1080,
   with 8-bit 4:2:0 video and no B-frames. Start on a keyframe at timestamp
   zero and include a keyframe at least every 60 frames (2 seconds).
   Give every video the same frame count.
3. In Video Sync Installer, assign each player a model, name and video.
   Configure the network, then choose direct card writing or image export.
   A download-enabled build fetches and verifies the software for each model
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
Run these commands from the repository root. Build only the models you need.

```sh
make boot-image
make boot-image-pi4
./installer/bundle.sh
open 'installer/target/release/bundle/Video Sync Installer.app'
```

The Zero 2 W base is `artifacts/boot-image/sdcard.img`. The Pi 4 base is
`artifacts/boot-image/pi4/sdcard.img`. Keep the matching
`.provisioning.sha256` beside each local image.

For a download-enabled installer, follow the [signed image release guide](docs/image-releases.md).
It covers building both boards from a tag, testing the candidate and promoting
it to Cloudflare R2. Review the [distribution checklist](docs/distribution.md)
before publishing.

## Development

| Area | Where to start |
| --- | --- |
| Rust player, coordination and decoding | [Runtime guide](docs/rust.md) and [source](src/) |
| Board profiles and boot services | [Buildroot](image/README.md) and [image inventory](docs/boot-image-manifest.md) |
| Simulation, fixtures and Docker | [Development guide](docs/development.md) and [utilities](dev/) |
| Raspberry Pi OS and SSH deployment | [Hardware guide](docs/hardware.md) and [unattended services](docs/unattended.md) |
| Image packaging and publishing | [Release scripts](tools/) and [GitHub Actions](.github/workflows/) |
| Static site and setup guide | [Website](website/README.md) |

Run `make test` for Rust and Python checks and `make lab` for a local
two-player simulation. The [installer tests](installer/README.md) use
real base images and generated media. The Pi 5 HEVC path is available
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
