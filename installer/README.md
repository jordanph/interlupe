# interlupe

The macOS app writes SD cards directly or saves one image file per player from a single Raspberry Pi Zero 2 W Buildroot image.

## App icon

The website and Mac app share the green loop in `website/public/icon.svg`.
After changing the SVG, run `swift dev/app-icon.swift` from the repository root
on macOS, then `swift dev/error-cards.swift` to refresh the Pi splash.
Rebuild the app to include the new icon at all Dock and Finder sizes.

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
open 'installer/target/release/bundle/interlupe.app'
```

### Signed Mac downloads

Install `uv` on the build Mac. The disk image script uses it to run
dmgbuild 2.0.0 with Python 3.11 so the background appears on macOS Tahoe.
Check the mounted window in Finder before publishing.

For the current preview feed and public test key, run this from the repository root.

```sh
./tools/bundle-preview.sh --notarize
```

For production, [configure the production image URL and public key](../docs/image-releases.md#configure-production-once)
and use `./installer/bundle.sh --notarize`. Omit the flag for local ad hoc builds.

The Mac needs Xcode, a Developer ID Application identity with its private key
in Keychain, and a validated notarytool profile. To configure a new Mac, run
`security find-identity -v -p codesigning` and
`xcrun notarytool store-credentials interlupe`. Enter credentials at the prompts.
The scripts automatically select a single valid Developer ID Application certificate.
If you have several, export `MAC_SIGN_IDENTITY` with the desired certificate's
fingerprint from `security find-identity`. Set `MAC_NOTARY_PROFILE` to override
the profile name. Keep secrets in Keychain.

The script signs the four helpers and app with hardened runtime and secure
timestamps, submits a ZIP to Apple, waits for acceptance, and staples the
ticket to the app. It extracts a fresh ZIP and checks the signature, ticket
and Gatekeeper assessment. It then builds a Finder window with an Applications
shortcut, signs and notarizes the DMG, staples it and verifies the mounted app.
Distribute `installer/target/release/notarized/interlupe.dmg`. The stapled app
and ZIP remain beside it. To repackage the existing notarized app after a
layout change, run `./installer/dmg.sh` from the repository root.
A failed run can leave a previous release in that directory. Verify the printed
SHA-256 before uploading. Test the download on a clean Mac before release.

### Bundle contents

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

1. In **Players**, add one player per screen. Give each player a name and an H.264 MP4. Clips may show different content. Each must use 8-bit 4:2:0 video, fit within 1920 × 1080, start at timestamp zero on a keyframe, and use a constant 23.976, 24, 25, 29.97 or 30 fps with B-frames disabled. Keep keyframes at most two seconds apart (47, 48, 50, 59 or 60 frames respectively). All clips must have the same rate and frame count. Older player images support only 30 fps.
2. [Developer Mode](../docs/developer-mode.md) enables SSH and the live monitor with existing Wi-Fi or Ethernet for a single player. Empty players default to the bundled [two-minute Big Buck Bunny diagnostic](resources/Big-Buck-Bunny.txt) with stereo audio while Developer Mode is on. Choose another video to override it per player. With Dashboard networking and Developer Mode off, a single player skips **Network** and loops its video offline. For multiple players, **Private Wi-Fi** is the default. Enter the two-letter country code for the installation. The app generates a new WPA2 key for the batch. Use a current base image for every board. Keep the images private and write all cards from the same batch.

   With private Wi-Fi, the first player in the list has the shortest wait before hosting. Any player can host if started alone. No router, internet connection or Mac is needed during playback. Players continue looping locally through network loss and rejoin when a quorum can communicate. See [hardware checks](../image/README.md#private-wi-fi).

   Alternatively, choose **Ethernet** or **Existing Wi-Fi**. Ethernet tries DHCP first and current images fall back to link-local addressing. Connect each player with a supported USB Ethernet adapter, such as one based on the RTL8152 or AX88179. For Wi-Fi, enter the country code, network name and password for a shared 2.4 GHz WPA2 Personal network. The app stores the derived WPA2 key inside each Wi-Fi card image. Keep those images private.

   For **Existing Wi-Fi**, when you continue, choose **Skip Test** if you’re away from the network. If you’re nearby, choose **Test Wi-Fi** and allow Location Services when prompted. macOS requires this permission to show nearby network names. The installer never requests coordinates. If you declined, enable the installer under **System Settings → Privacy & Security → Location Services**. The test checks for a matching 2.4 GHz WPA2 Personal network, then disconnects your Mac from Wi-Fi and tries to join with the entered password. You may need to reconnect to your previous network manually. If the test fails, edit the details or select **Continue** to retry or skip. The test checks the Mac’s connection only.

3. In **Output**, select **Write SD cards** (default) or **Save image files**. With downloads configured, the installer checks for the latest compatible release and downloads missing software automatically using macOS curl. Retry resumes interrupted downloads. If the update fails, the app can reuse a complete verified release offline. **Show downloads in Finder** locates the cache. Remove unused version folders with the installer closed. For development, choose **Advanced · Use local images**. Use `artifacts/boot-image/sdcard.img`. Only file export needs an output folder.
4. In **Review**, check the players, connection and output. The installer checks the base image and verifies each copied video against its earlier validation. If a video changed, select it again.

### Write SD cards

1. Select **Continue to SD cards**. Choose the player, insert its card and select **Refresh** if necessary. Other removable USB drives can appear. Keep source files on a separate drive, disconnect unrelated drives and check the disk identifier and capacity.
2. Select **Erase and write…**, confirm the entire disk can be erased and approve administrator access in macOS. The installer assembles the image as it streams it to the card. It reads the card back and checks the SHA-256 digest against the original stream. Leave the card connected until verification and ejection finish. If a write or verification fails, write the card again before using it.
3. Remove the ejected card and label it with its player name. Insert a fresh card for the next player. Keep the wizard open on this step until the whole set is finished. You can write another copy for any player in the current set.

This mode saves no complete `.img` files. Allow temporary space on the Mac for one copied video and its ext4 data partition at a time. The partition size is the video size plus 5% and 64 MiB, rounded up to a whole MiB. The installer removes the temporary files after each operation.

### If macOS denies disk access

Administrator approval and Full Disk Access are separate. If macOS denies direct card access, the installer offers **Open Settings** and reveals the running app in Finder. In **System Settings → Privacy & Security → Full Disk Access**, enable **interlupe**. Use **+** to add the app if needed. This permission covers files across the Mac. You can revoke it after writing, or choose **Save image files** instead.

When access is denied, the installer saves the prepared set in an encrypted file with its key in macOS Keychain. Check the prompt for confirmation before quitting. Reopening returns you to **Write** with the same player selected, network credentials intact and verified cards marked complete. Keep the original videos and base image available. The installer rescans removable disks. Check the destination and confirm the write again. If you stayed in the app, select **Refresh** first.

The installer clears the restart copy after a successful write or when you leave or replace the set. The installer never resumes a write automatically. If the problem persists, include the full error from the bottom of the window when reporting it. The message identifies the disk, the failed operation and the system error when available.

### Save image files

Choose an export folder in **Output** and select **Create images** in **Review**. The installer creates a new folder with one `.img` per player and `SHA256SUMS`. Keep the files private if using Wi-Fi. To flash them later, choose **Use custom** in Raspberry Pi Imager and skip OS customisation.

### Using the cards

Insert each card in its assigned Pi and attach HDMI before powering on.

For networked players, the installer adds the same 12-hex-character UUID suffix to the network names in a batch. A player labelled `video-a` might be reachable as `video-a-6c1eb98504a2.local`. All cards in a batch share the same peer list. If you need replacements after closing the wizard, use saved image files or rewrite the entire set together to get matching addresses. For existing networks, the LAN must pass local multicast and allow the players to reach one another over TCP. Guest networks with client isolation cannot run a multi-player installation.

## Dashboard

Use a base image labelled `vs-dashboard-v2`. For one player, select
**Connect this player to Wi-Fi or Ethernet for Dashboard** on Players.
Leaving that option and Developer Mode off preserves offline setup.
On Review, keep **Save to Dashboard on this Mac** selected and give the
installation a name. The installer saves or updates the dashboard only after
every player’s card verifies and ejects, or after it publishes the complete
image folder. If saving fails, use **Retry Dashboard save** without rewriting.

Open an installation and choose **Edit or reflash…** to reload its setup.
This keeps the installation ID, management key and existing private Wi-Fi key.
For a replacement, keep the same settings and select the affected player on
Write. You can stop after that card verifies. Partial writes leave Dashboard
unchanged. Rewrite the whole set for changes to membership, network or timing.
Repeat exports use a new folder. Use **New setup…** for an independent installation.

Video, local image and SSH public key paths stay on this Mac. Videos are
checked again. Reselect moved files, and enter the router Wi-Fi password
again. Older dashboards and imported access files have no local setup paths.
Check their network settings and choose the matching videos before writing.

Open **Dashboard** at the bottom left. Open an installation to see the
players, their assigned files and the current leader. Select **Details**
for diagnostics. Previews are local stills generated from source videos.
Health is sampled independently on each player. The reported positions and
clock mappings cannot establish physical HDMI alignment. A missing response
only indicates that the Mac cannot reach that player.

- **Existing Wi-Fi and Ethernet** use the saved batch-specific `.local`
  names. Connect the Mac to the same LAN. Multicast DNS and TCP 9402 must
  be reachable. On an isolated switch, plug the Mac into that switch and
  allow time for IPv4 link-local addressing.
- **Private Wi-Fi** uses **Join network** and may disconnect the Mac from
  its current Wi-Fi. Allow Location Services for network scans. The player
  hosting the radio leases a management address. Use the Mac Wi-Fi menu
  to return to your usual network or join again if the host changes.
- **Older images** can still use **Live monitor** if provisioned with
  Developer Mode. For full controls, prepare a new batch with the current
  base image and rewrite all cards together.

For pause and play the leader proposes a transition roughly two seconds
ahead on the shared frame clock. Every configured player, including the
leader, must acknowledge the same proposal from its playback loop within
one second. Without fresh unanimous agreement the proposal expires and
playback stays unchanged. Once agreed, the leader publishes the signed
transition. A failure after agreement can still prevent delivery. The app
disables the controls while waiting and checks the resulting state on each
player. If confirmation times out, check the status of each player.
Restart and mute use a one-second schedule. Restart resumes from the beginning.

**Seek** accepts minutes and seconds within the video. Keep the app open
until seeking finishes. With v2 players the Mac pauses a playing group,
seeks while paused, and waits for every player to report the same target
frame before requesting synchronized play. A paused group stays paused.
Mute is preserved. Allow several seconds for the scheduled steps. The
players may show the new still at different times while decoding.
If a confirmation times out or the leader changes, check each player
before retrying. Quitting the app during a seek can leave playback paused.
Use **Play all** once the group is ready. During ordinary playback closing
the app leaves the players running.
Powering off the entire set resets playback to its normal startup state.

### Transfer dashboards to another Mac

1. In **Dashboard**, choose **Export all…** to copy every saved installation.
   To copy one, open it and choose **Export…**. When only one is saved,
   **Export…** also appears on the list.
2. Create a transfer password of at least 12 characters and save the encrypted
   `.vsync` file. Move it to the second Mac and share the password separately.
3. On the second Mac, open **Dashboard → Import…**, enter the password and
   choose the file. Connect to the players’ network to see live status.
   No SD cards need rewriting. Both Macs retain access.

Anyone with the file and password can control playback. The file includes
installation and player details, dashboard keys and any private Wi-Fi keys.
Videos, thumbnails and local setup paths stay on the original Mac.
Import skips IDs already saved on the receiving Mac. You can retry a partial
import safely. Older single-installation files still work. Use the updated
installer on the receiving Mac for multi-installation files.

Use **Manage** to rename or forget an installation locally. Keep a backup
before forgetting it. Forgetting removes local credentials and previews.
It does not revoke copies.

To keep saved setups available after the rename, interlupe still reads and writes installation records under `~/Library/Application Support/Video Sync/Installations`.
The management key and private Wi-Fi key are stored in Keychain. Protect
all provisioned images and SD cards as credentials. Use a trusted LAN.
Management requests and replies use HMAC-SHA256 and fresh challenges.
Telemetry is visible on the network. The existing election network still
assumes trusted peers. Do not expose the players to the internet.
