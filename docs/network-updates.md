# Updating a Zero 2 W installation

Use Installer 0.2.2 or newer for throttled transfers and scheduled restarts.
Existing A/B cards work with this installer. Reflash single-slot cards once using **Edit or reflash**
with the original clips available. Back up the installation first. The base
image contains no installation credentials or video. Select it in the installer
and provision a separate card for each player.

Open the saved installation. With hosting configured, **Check for updates**
downloads a signed release once on the Mac and supports the existing offline
cache. With a local-key build, **Choose signed update** opens a file picker.
Select `release.json` beside its uncompressed `sdcard.img`. Keep the Mac on
the installation LAN through confirmation. TCP 9402 and 9403 must be
reachable. Offline players without dashboard credentials require a reflash.

## Stage the update

The installer transfers to one Pi at a time, pacing writes in 8 KiB pieces
at up to 768 KiB/s to leave space for synchronization traffic. Before each
4 MiB block it checks for shared playback and clock updates within the last
half second on every player. If the checks fail, the transfer pauses while the
players recover. Allow at least
six minutes per Pi for a full system update, plus verification. The duration
depends on Wi-Fi conditions and SD performance. Each Pi verifies its update
before the installer saves the pending restart. Playback continues on the
current version during staging.

* **Stage player app** sends only the application. Use it for releases
  compatible with the installed libraries and launcher. The service restarts
  without rebooting Linux. The signed binary is verified again at startup
  and copied to root-owned tmpfs. The data partition remains mounted noexec.
* **Stage system** sends the complete 256 MiB root filesystem including
  the app, libraries, GStreamer, services and modules. Each Pi reboots. The
  initial firmware, kernel, DTBs and recovery environment stay fixed. A
  different boot fingerprint or signing key requires a reflash. A rebuilt
  kernel can change this fingerprint even at the same source revision.

## Choose when to restart

After verification, choose **Restart playback** for the player app or
**Reboot players** for the full system. You can also leave the update staged
indefinitely, close the installer and return to the dashboard on the same Mac.
The inactive files remain on each Pi. An ordinary power cycle before activation
continues to use the current version.

For a one-time restart, enter the next local occurrence of a 24-hour time
such as `22:30`, or a specific date and time such as `2027-01-15 22:30`.
Choose **Schedule** and check the date and UTC offset in the confirmation.
The Mac saves that instant. Ambiguous or nonexistent local times during
daylight-saving changes are rejected. **Change time** and **Cancel schedule**
leave the update staged. **Forget** removes the local activation record.

Keep the installer open and the Mac awake, connected and able to access
Keychain for the scheduled minute and through confirmation. You can navigate
away from the installation in the app. The Mac checks shared playback and
readiness again. If it misses the selected minute, the installer leaves the
update pending for a new time. A restart does not run later on wake.
The saved schedule is local to this Mac and is excluded from exports.

Both operations interrupt playback at activation. Playback restarts in a new
session. The prior playhead, pause and mute state are not restored. Traffic
is authenticated with the installation key. Use a trusted LAN because
payloads and status are visible to observers.

## Recovery

Each Pi verifies the signed manifest, checks the release version and writes
resumable blocks. It verifies the full staged payload against the signed digest.
If staging stops, rerun the same update. The Mac checks every configured player
before activation and looks for three consecutive healthy shared-session polls
on the target version before sending confirmations. Do not disconnect the Mac
during the final confirmation. A network partition during that step can leave
mixed versions. Check the dashboard and repeat the release for lagging players.

The immutable initramfs consumes a one-shot trial marker on partition 4 before
booting the standby root on partition 2 or 3. The hardware watchdog covers
trial boot. The update service requests reboot after 200 seconds without
confirmation. The old root remains selected until confirmation. For a player
trial the previous installed overlay remains selected on disk. On a reported
group failure the dashboard requests rollback, including on reachable players
that just confirmed. Unconfirmed trials revert on reboot. Retain a replacement
card for damaged boot media or an unreadable data partition.

## Build and sign a local release

Use OpenSSL 3 and Python 3.11 or later. Keep the Ed25519 private PEM outside
the exported image directory and back it up securely. Use the same signing
key for subsequent releases. Increment the version on every release.

```sh
export VIDEO_SYNC_IMAGE_PUBLIC_KEY=$(openssl pkey -in "$KEY" -pubout -outform DER | tail -c 32 | xxd -p -c 32)
export VIDEO_SYNC_RELEASE=0.2.1
export IMAGE_EXPORT_DIR="$PWD/artifacts/images/$VIDEO_SYNC_RELEASE"
make boot-image
python3 tools/package-images.py "$VIDEO_SYNC_RELEASE" --input "$IMAGE_EXPORT_DIR"
tools/sign-local-release.sh "$KEY" "artifacts/releases/$VIDEO_SYNC_RELEASE" "$IMAGE_EXPORT_DIR"
sh installer/bundle.sh
```

For production use the [reviewed promotion workflow](image-releases.md).
Never publish the private key, provisioned images or saved installations.

## Acceptance testing

Run `cargo test --locked` and the installer release tests. The boot selector
tests in `tests/test_ota_boot.py` substitute device files and mounts.
After a matching Buildroot build, test an ARM player update with simulated
playback in an isolated container.

```sh
docker run --rm --network none -v video-sync-zero2w-build:/work:ro \
  -v "$IMAGE_EXPORT_DIR:/image:ro" -v "$PWD/dev/ota-smoke.py:/smoke.py:ro" \
  video-sync-image-builder python3 /smoke.py
```

Before deployment use spare cards and two physical Pis. Verify cold boot,
both update modes, actual HDMI continuity during staging, synchronized
rejoin, offline peers, lost Wi-Fi, power interruption during writing and
first boot, watchdog expiry, failed playback and rollback in both directions.
