# Video Sync Installer

The macOS app turns a Zero 2 W Buildroot base into one bootable SD card image per player.

## Build and run

Install the Xcode command line tools, Rust and Node.js. The installed app uses FFmpeg and e2fsprogs locally. With Homebrew:

```sh
brew install ffmpeg e2fsprogs
```

From the repository root, build the discovery-enabled base with Docker. Keep the generated image and its `.provisioning.sha256` file together when moving them to another Mac.

```sh
make boot-image
cd installer
npm ci
npm run tauri build
open 'src-tauri/target/release/bundle/macos/Video Sync Installer.app'
```

For local development, run `cargo run --manifest-path installer/src-tauri/Cargo.toml` from the repository root. The macOS bundle expects the tools on PATH or in the standard Homebrew locations for Apple Silicon and Intel.

To exercise the full export against the repository's generated player fixtures, run from the repository root:

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  VIDEO_SYNC_TEST_BASE="$PWD/artifacts/boot-image/sdcard.img" \
  cargo test --manifest-path installer/src-tauri/Cargo.toml -- --include-ignored
```

## Prepare a set of cards

1. Choose 1–16 Raspberry Pi Zero 2 W players. Name each player and assign it an H.264 MP4. Clips may show different content. Each must use 8-bit 4:2:0 video, fit within 1920 × 1080, start at timestamp zero on a keyframe, and use constant 30 fps with B-frames disabled. All clips must have the same number of frames.
2. Enter the country code, network name and password for a shared 2.4 GHz WPA2 Personal network. A single Pi can be prepared for offline playback. The app stores the derived WPA2 key inside each card image. Keep the images private.
3. Select `artifacts/boot-image/sdcard.img` and an export folder. The installer checks the base checksum and creates a new folder containing one image per player and `SHA256SUMS`. Each exported data partition uses the selected video’s size plus 5% and 64 MiB of headroom, rounded up to a whole MiB.
4. In Raspberry Pi Imager, select each exported `.img` using **Use custom** and write it to a separate SD card with enough capacity. Skip any OS customisation prompts. Insert each card in its assigned Pi and attach HDMI before powering on.

The installer adds the same 12-hex-character UUID suffix to the network names in a batch. A player labelled `video-a` might be reachable as `video-a-6c1eb98504a2.local`. All cards in a batch share the same peer list. Keep the original images if you need to replace a card later, or export and replace the whole set together to get a new set of addresses. The Wi-Fi network must pass local multicast and allow the players to reach one another over TCP. Guest networks with client isolation cannot run a multi-player installation.
