# Video Sync Installer

The macOS app builds one SD card image per player from Raspberry Pi Zero 2 W and Pi 4 Model B Buildroot bases. One batch can contain both models.

## Build and run

The installer is a native macOS app built with GPUI. Install Rust and the Xcode command line tools. Install the tools the app uses to inspect MP4s and build ext4 partitions.

```sh
brew install ffmpeg e2fsprogs
```

From the repository root, build the bases for the models you use with Docker. Keep each generated image and its `.provisioning.sha256` file together when moving them to another Mac.

```sh
make boot-image
make boot-image-pi4
```

Run the development app or build a locally signed macOS bundle from the repository root.

```sh
cargo run --locked --manifest-path installer/Cargo.toml
./installer/bundle.sh
open 'installer/target/release/bundle/Video Sync Installer.app'
```

The app finds FFmpeg and e2fsprogs on PATH or in the standard Homebrew locations for Apple Silicon and Intel. VoiceOver support in the installer currently covers the native file dialogs.

To exercise offline, Wi-Fi and mixed-board Ethernet exports, rebuild both bases, generate the test videos with `make fixtures`, then run from the repository root.

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  VIDEO_SYNC_TEST_BASE="$PWD/artifacts/boot-image/sdcard.img" \
  VIDEO_SYNC_TEST_PI4_BASE="$PWD/artifacts/boot-image/pi4/sdcard.img" \
  cargo test --locked --manifest-path installer/Cargo.toml -- --include-ignored --test-threads=1
```

## Prepare a set of cards

1. In **Players**, add 1–16 players. Select Zero 2 W or Pi 4 Model B for each player, then give it a name and an H.264 MP4. Clips may show different content. Each must use 8-bit 4:2:0 video, fit within 1920 × 1080, start at timestamp zero on a keyframe, and use constant 30 fps with B-frames disabled. All clips must have the same number of frames.
2. A single player skips **Network** and loops its video offline. For multiple players, choose **Ethernet** or **Wi-Fi** in **Network**. Ethernet uses DHCP and requires a freshly built base with Ethernet support for each model. Plug Pi 4 players into the LAN using their Ethernet ports, and use a supported USB Ethernet adapter for each Zero 2 W, such as one based on the RTL8152 or AX88179. For Wi-Fi, enter the country code, network name and password for a shared 2.4 GHz WPA2 Personal network. The app stores the derived WPA2 key inside each Wi-Fi card image. Keep those images private.
3. In **Image files**, select the bases for the models in your batch. Use `artifacts/boot-image/sdcard.img` for Zero 2 W and `artifacts/boot-image/pi4/sdcard.img` for Pi 4 Model B. Choose an export folder.
4. In **Review**, check the player assignments and output location, then select **Create images**. The installer checks the board and checksum for each base and creates a new folder with one image per player and `SHA256SUMS`. Each exported data partition uses the selected video’s size plus 5% and 64 MiB of headroom, rounded up to a whole MiB.
5. In Raspberry Pi Imager, select each exported `.img` using **Use custom** and write it to a separate SD card with enough capacity. The filename ends in `-zero2w.img` or `-pi4.img`. Skip any OS customisation prompts. Insert each card in its assigned Pi and attach HDMI before powering on.

For networked players, the installer adds the same 12-hex-character UUID suffix to the network names in a batch. A player labelled `video-a` might be reachable as `video-a-6c1eb98504a2.local`. All cards in a batch share the same peer list. Keep the original images if you need to replace a card later, or export and replace the whole set together to get a new set of addresses. The LAN must pass local multicast and allow the players to reach one another over TCP. Guest networks with client isolation cannot run a multi-player installation.
