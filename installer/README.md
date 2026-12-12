# Video Sync Installer

The macOS app builds one SD card image per player from Raspberry Pi Zero 2 W and Pi 4 Model B Buildroot bases. One batch can contain both models.

## Build and run

The installer is a native macOS app built with GPUI. Install Rust and the Xcode command line tools to build it. The macOS bundle supplies the tools needed to validate videos and export SD card images without Homebrew.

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

The bundle includes `ffprobe` for H.264 MP4 validation and `mke2fs`, `debugfs`, and `e2fsck` for building and checking the ext4 data partition. The first bundle build downloads pinned FFmpeg and e2fsprogs source archives. The bundle includes the archives, license texts, and build scripts under `Contents/Resources`. For `cargo run` and the export tests below, use `brew install ffmpeg e2fsprogs` or put the tools on PATH. VoiceOver support in the installer currently covers the native file dialogs.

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

   When you continue, choose **Skip Test** if you’re away from the network. If you’re nearby, **Test Wi-Fi** checks for a matching 2.4 GHz WPA2 Personal network, then disconnects your Mac from Wi-Fi and tries to join with the entered password. You may need to reconnect to your previous network manually. If the test fails, edit the details or select **Continue** to retry or skip. The test checks the Mac’s connection only.

3. In **Image files**, select the bases for the models in your batch. Use `artifacts/boot-image/sdcard.img` for Zero 2 W and `artifacts/boot-image/pi4/sdcard.img` for Pi 4 Model B. Choose an export folder.
4. In **Review**, check the player assignments and output location, then select **Create images**. The installer checks each base and verifies that the copied videos match the ones validated in **Players**. If a video changed, select it again. The installer creates a new folder with one image per player and `SHA256SUMS`. Each exported data partition uses the selected video’s size plus 5% and 64 MiB of headroom, rounded up to a whole MiB.
5. Insert a card and select **Choose SD card** beside its player. The installer lists writable, removable SD and USB media. Other USB drives can appear. Disconnect unrelated drives and check the disk identifier and capacity. Keep the exports on a separate drive.
6. Select **Erase and write…**, confirm the entire disk can be erased and approve administrator access in macOS. The installer checks the exported image, unmounts the card, writes it, then reads back the image and compares its SHA-256 checksum. Leave the card connected until **Card verified and ejected** appears. If a write or verification fails, write the card again before using it.
7. Label the card with its player name and repeat with a separate card for each player. Insert each card in its assigned Pi and attach HDMI before powering on.

Raspberry Pi Imager is optional. If your reader reports fixed media and the installer cannot list it, you can still use **Use custom** in Imager with the exported `.img` and skip OS customisation.

For networked players, the installer adds the same 12-hex-character UUID suffix to the network names in a batch. A player labelled `video-a` might be reachable as `video-a-6c1eb98504a2.local`. All cards in a batch share the same peer list. Keep the original images if you need to replace a card later, or export and replace the whole set together to get a new set of addresses. The LAN must pass local multicast and allow the players to reach one another over TCP. Guest networks with client isolation cannot run a multi-player installation.
