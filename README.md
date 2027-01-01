<p align="center">
  <a href="https://interlupe.com/"><img src="website/public/icon.svg" width="88" alt="interlupe home"></a>
</p>

<h1 align="center">interlupe</h1>

<p align="center">
  Loop video on one screen or keep multiple screens in sync.<br>
  Free and open-source software for Raspberry Pi Zero 2 W.
</p>

<p align="center">
  <strong><a href="https://interlupe.com/">interlupe.com</a></strong> &nbsp;·&nbsp;
  <a href="https://interlupe.com/setup.html">Setup guide</a> &nbsp;·&nbsp;
  <a href="https://interlupe.com/help.html">Help</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build from source</a>
</p>

<p align="center">
  <img src="website/public/loop.webp" width="49%" alt="Ocean waves projected onto a gallery wall">
  <img src="website/public/sync.webp" width="49%" alt="A single orange ink pattern spanning three synchronised screens">
  <br>
  <em>Gallery concepts showing a single projection and a three-screen panorama.</em>
</p>

Each screen has its own Raspberry Pi and a copy of its video on a microSD card.
The players share timing over the local network, so you can disconnect
your Mac after setup.

- **One screen** can loop offline. Playback starts when you switch on the power.
- **Multiple screens** can show different films or [parts of a panorama](https://interlupe.com/video.html#panorama).
  In a two-screen installation, either player can start alone and the other joins the loop in progress.
- **Dashboard** lets you [check players and control playback](https://interlupe.com/dashboard.html)
  from your Mac. You can also [send updates](docs/network-updates.md) during playback and schedule a restart for after the show.

## Quick start

[Download interlupe for Mac](https://interlupe.com/) and have a microSD card reader handy.
You'll need an Apple silicon Mac and internet access for the first download.

**For each screen**, gather a Raspberry Pi Zero 2 W, a microSD card, a mini HDMI
to HDMI cable, a 5 V / 2 A micro USB power supply and an HDMI display or projector.

> [!WARNING]
> Writing a card erases the selected disk. Check the disk name and capacity first.
> Keep exported images private because they can contain network credentials.

1. **Choose your videos.** Add one player per screen, name it and select its
   H.264 MP4. Use the same frame rate and frame count for every video.
2. **Choose a network.** For one offline screen, skip networking. For multiple
   screens, choose **Private Wi-Fi** and one Pi will host the network automatically.
   You can also use [existing 2.4 GHz Wi-Fi or Ethernet](https://interlupe.com/network.html).
   Ethernet requires a supported USB adapter.
3. **Prepare the cards.** Review each assignment, then write the cards directly
   or export one image per player. The app verifies the downloaded player software
   and saves it for offline use.
4. **Start playback.** Insert each card into its Pi, connect HDMI and switch on the power.

See the [illustrated setup guide](https://interlupe.com/setup.html) for a walkthrough,
the [installer guide](installer/README.md) for card replacement and verification,
and the [hardware checklist](image/README.md#first-hardware-checks) for first boot and recovery.

## Video settings

| Setting | Requirement |
| --- | --- |
| File | H.264 MP4, up to 1920 × 1080 |
| Encoding | 8-bit 4:2:0, no B-frames |
| Frame rate | Constant 23.976, 24, 25, 29.97 or 30 fps |
| Keyframes | Start with a keyframe at timestamp zero, then at least every two seconds |
| Maximum GOP | 47 frames at 23.976 fps, 48 at 24, 50 at 25, 59 at 29.97, 60 at 30 |
| HDMI audio | Optional single mono or stereo track, AAC or MP3 |

Each Pi plays its own soundtrack. For a single sound source, export the other
videos without audio. See [video export examples](https://interlupe.com/video.html).

## Build from source

The local workflow uses macOS, Rust, Xcode command line tools and Docker.
Run these commands from the repository root.

```sh
make boot-image
./installer/bundle.sh
open 'installer/target/release/bundle/interlupe.app'
```

Keep `artifacts/boot-image/sdcard.img` and its matching
`sdcard.img.provisioning.sha256` together for local installation.

For a download-enabled installer, follow the [signed image release guide](docs/image-releases.md).
It covers building the Zero 2 W image from a tag, testing the candidate and promoting
it to Cloudflare R2. Review the [distribution checklist](docs/distribution.md)
before publishing.

## Development

See [Developer Mode](docs/developer-mode.md) for SSH access, the live monitor,
log collection and temporary player builds.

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

<details>
<summary>Reclaim disk space after development</summary>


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

</details>

## License

interlupe is released under the [MIT License](LICENSE). Third-party libraries,
tools and firmware retain their own licenses.
