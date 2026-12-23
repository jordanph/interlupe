# Video Sync Installer

The macOS app writes SD cards directly or saves one image file per player from a single Raspberry Pi Zero 2 W Buildroot image.

## Build and run

The installer is a native macOS app built with GPUI. Install Rust and the Xcode command line tools to build it. The macOS bundle supplies the tools needed to validate videos and export SD card images without Homebrew.

For automatic downloads, follow the [signed image release setup](../docs/image-releases.md). For local development without a download URL and public key, build the Zero 2 W base with Docker from the repository root. Keep each generated image and its `.provisioning.sha256` file together when moving them to another Mac.

```sh
make boot-image
```

Run the development app or build a locally signed macOS bundle from the repository root.

```sh
cargo run --locked --manifest-path installer/Cargo.toml
./installer/bundle.sh
open 'installer/target/release/bundle/Video Sync Installer.app'
```

The bundle includes `ffprobe` for H.264 MP4 validation and `mke2fs`, `debugfs`, and `e2fsck` for building and checking the ext4 data partition. The first bundle build downloads pinned FFmpeg and e2fsprogs source archives. The bundle includes the archives, license texts, and build scripts under `Contents/Resources`. For `cargo run` and the export tests below, use `brew install ffmpeg e2fsprogs` or put the tools on PATH. VoiceOver support in the installer currently covers the native file dialogs.

To exercise offline, private Wi-Fi, existing Wi-Fi and Ethernet exports, rebuild the base, generate the test videos with `make fixtures`, then run from the repository root.

```sh
python3 tools/package-images.py 0.1.1  # once per fresh output directory
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  VIDEO_SYNC_TEST_RELEASE="$PWD/artifacts/releases/0.1.1" \
  VIDEO_SYNC_TEST_BASE="$PWD/artifacts/boot-image/sdcard.img" \
  cargo test --locked --manifest-path installer/Cargo.toml -- --include-ignored --test-threads=1
```

## Prepare a set of cards

1. In **Players**, add 1–16 players. Give each player a name and an H.264 MP4. Clips may show different content. Each must use 8-bit 4:2:0 video, fit within 1920 × 1080, start at timestamp zero on a keyframe, and use a constant 23.976, 24, 25, 29.97 or 30 fps with B-frames disabled. Keep keyframes at most two seconds apart (47, 48, 50, 59 or 60 frames respectively). All clips must have the same rate and frame count. Older player images support only 30 fps.
2. [Developer Mode](../docs/developer-mode.md) enables SSH and the live monitor with existing Wi-Fi or Ethernet for a single player. Empty players default to the bundled [two-minute Big Buck Bunny diagnostic](resources/Big-Buck-Bunny.txt) while Developer Mode is on. Choose another video to override it per player. With Developer Mode off, a single player skips **Network** and loops its video offline. For multiple players, **Private Wi-Fi** is the default. Enter the two-letter country code for the installation. The app generates a new WPA2 key for the batch. Use a current base image for every board. Keep the images private and write all cards from the same batch.

   With private Wi-Fi, the first player in the list has the shortest wait before hosting. Any player can host if started alone. No router, internet connection or Mac is needed during playback. Players continue looping locally through network loss and rejoin when a quorum can communicate. See [hardware checks](../image/README.md#private-wi-fi).

   Alternatively, choose **Ethernet** or **Existing Wi-Fi**. Ethernet uses DHCP. Connect each player with a supported USB Ethernet adapter, such as one based on the RTL8152 or AX88179. For Wi-Fi, enter the country code, network name and password for a shared 2.4 GHz WPA2 Personal network. The app stores the derived WPA2 key inside each Wi-Fi card image. Keep those images private.

   For **Existing Wi-Fi**, when you continue, choose **Skip Test** if you’re away from the network. If you’re nearby, choose **Test Wi-Fi** and allow Location Services when prompted. macOS requires this permission to show nearby network names. The installer never requests coordinates. If you declined, enable the installer under **System Settings → Privacy & Security → Location Services**. The test checks for a matching 2.4 GHz WPA2 Personal network, then disconnects your Mac from Wi-Fi and tries to join with the entered password. You may need to reconnect to your previous network manually. If the test fails, edit the details or select **Continue** to retry or skip. The test checks the Mac’s connection only.

3. In **Output**, select **Write SD cards** (default) or **Save image files**. With downloads configured, the installer checks for the latest compatible release and downloads missing software automatically using macOS curl. Retry resumes interrupted downloads. If the update fails, the app can reuse a complete verified release offline. **Show downloads in Finder** locates the cache. Remove unused version folders with the installer closed. For development, choose **Advanced · Use local images**. Use `artifacts/boot-image/sdcard.img`. Only file export needs an output folder.
4. In **Review**, check the players, connection and output. The installer checks the base image and verifies each copied video against its earlier validation. If a video changed, select it again.

### Write SD cards

1. Select **Continue to SD cards**. Choose the player, insert its card and select **Refresh** if necessary. Other removable USB drives can appear. Keep source files on a separate drive, disconnect unrelated drives and check the disk identifier and capacity.
2. Select **Erase and write…**, confirm the entire disk can be erased and approve administrator access in macOS. The installer assembles the image as it streams it to the card. It reads the card back and checks the SHA-256 digest against the original stream. Leave the card connected until verification and ejection finish. If a write or verification fails, write the card again before using it.
3. Remove the ejected card and label it with its player name. Insert a fresh card for the next player. Keep the wizard open on this step until the whole set is finished. You can write another copy for any player in the current set.

This mode saves no complete `.img` files. Allow temporary space on the Mac for one copied video and its ext4 data partition at a time. The partition size is the video size plus 5% and 64 MiB, rounded up to a whole MiB. The installer removes the temporary files after each operation.

### If macOS denies disk access

Administrator approval and Full Disk Access are separate. If macOS denies direct card access, the installer offers **Open Settings** and reveals the running app in Finder. In **System Settings → Privacy & Security → Full Disk Access**, enable **Video Sync Installer**. Use **+** to add the app if needed. This permission covers files across the Mac. You can revoke it after writing, or choose **Save image files** instead.

If macOS asks you to reopen the app, start a new set and rewrite any previously completed networked cards so they share the same addresses. Otherwise select **Refresh**, recheck the card, and confirm the write again. The installer never resumes a write automatically. If the problem persists, include the full error from the bottom of the window when reporting it. The message identifies the disk, the failed operation and the system error when available.

### Save image files

Choose an export folder in **Output** and select **Create images** in **Review**. The installer creates a new folder with one `.img` per player and `SHA256SUMS`. Keep the files private if using Wi-Fi. To flash them later, choose **Use custom** in Raspberry Pi Imager and skip OS customisation.

### Using the cards

Insert each card in its assigned Pi and attach HDMI before powering on.

For networked players, the installer adds the same 12-hex-character UUID suffix to the network names in a batch. A player labelled `video-a` might be reachable as `video-a-6c1eb98504a2.local`. All cards in a batch share the same peer list. If you need replacements after closing the wizard, use saved image files or rewrite the entire set together to get matching addresses. For existing networks, the LAN must pass local multicast and allow the players to reach one another over TCP. Guest networks with client isolation cannot run a multi-player installation.
