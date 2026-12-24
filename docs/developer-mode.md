# Debug a live installation

Use Developer Mode on a trusted network. A key holder can sign in as
`player`, change playback files, run code as the player and request a reboot.
The normal installer leaves SSH off. To return a card to normal operation,
rewrite it with Developer Mode off. Rebooting alone preserves SSH access.

## Prepare the cards

1. Build the [installer and base image](../README.md#build-from-source)
   or select a release with Developer Mode support. Developer Mode uses the
   same player build as normal installations.
2. On **Players**, enable **Developer Mode**. Choose a single OpenSSH public
   key such as `~/.ssh/id_ed25519.pub`. If needed, create a dedicated pair
   with `ssh-keygen -t ed25519 -f ~/.ssh/video-sync` using a new filename,
   then load the private key on the Mac with `ssh-add ~/.ssh/video-sync`.
   Only the public key goes onto the cards. Password login, forwarding and
   root login are disabled.
3. Leave verbose health on for one-second samples and individual frame gaps.
   Turn it off for ten-second summaries. Optional persistence copies the
   rotating JSONL log onto the SD card and can affect timings and card wear.
4. Select existing Wi-Fi or Ethernet for the simplest Mac connection.
   A single developer player can use either and still runs its own timeline.
   Write the cards or save images. Keep the **Developer access** details
   before leaving the installer. Boot the Pis.
5. On a LAN use the displayed batch-specific `.local` names or DHCP leases.
   With private Wi-Fi, copy the raw 64-hex WPA2 key and join the displayed
   SSID prefix followed by the current host rank. The host can change.
   Use a client supporting raw keys. Dashboard-enabled sets supply DHCP. Otherwise set your
   Mac to an unused address such as `10.42.0.250` with mask `255.255.255.0`.
   The first player is `10.42.0.1`, the second `10.42.0.2`, and so on.
   Joining can disconnect your Mac from its current network. Restore DHCP
   after testing.
6. Use **Copy SSH command** and verify the host key for each Pi in Terminal
   before using **Live monitor**. Each new card generates its own host key.
   If a key changes, check the actual card before updating known hosts.
   A serial console can show the fingerprint with
   `ssh-keygen -lf /data/ssh/ssh_host_ed25519_key.pub`.

## Watch and collect

Open **Dashboard** in the sidebar and choose **Live monitor**. It fills in the prepared batch or
accepts space-separated hostnames and IPv4 addresses for an earlier setup.
The monitor uses the Mac's SSH agent and configuration without prompting.
Each player is polled independently about every three seconds. Compare
session IDs, leaders, terms, sample ages and frame counts. Clock mapping
includes differences between boot epochs. It is not a measure of screen skew.
CPU usage needs two readings. Radio signal and voltage alarms depend on
driver support. Polling and logging add load, particularly on the Zero 2 W.

Live monitor waits for the same problem on a player for at least 15 seconds
before showing advice. It checks SSH access, missing or stale telemetry,
playback retries, local fallback, stale sync and low voltage. A fresh healthy
reading clears the warning. Stale event detection allows 15 seconds for the
normal ten-second sampling interval before starting the warning timer.
Developer pause suppresses playback warnings. A peer outage while video
continues locally only produces monitor guidance. Brief elections, cumulative
skipped frames and individual frame gaps do not trigger a warning.

The raw log retains short failures for investigation. New player errors and
retries include a `fault` field (`setup`, `video`, `display` or `network`).
Normal handoffs and session changes can have a null fault.

Run these examples from the repository root, replacing the IPs as needed.

```sh
make developer-logs HOSTS=10.42.0.1
make developer-export HOSTS="10.42.0.1 10.42.0.2"
```

Stop the live stream with Ctrl-C. Export saves a tar per player in a
new folder under `artifacts/`. It includes available health and network
logs and excludes media, SSH keys and Wi-Fi configuration. Keep reports
private as they include network addresses, player IDs and error messages.

- `/run/video-sync/health.jsonl` records startup, preparation, backend
  measurement, timing, skipped frames, failures, joins and retry delays.
  Uptime is in seconds since boot. Delivery and submission times measure
  software work. Use matching timecode clips on the physical displays to
  verify visible synchronization.
- `/data/state/health.jsonl` is the optional persistent copy. Each location
  retains the current file and one previous segment of up to 4 MiB each.
  Unexpected power loss can lose recent writes.
- `/run/developer-network.log` records IPv4 address, wireless mode and
  carrier changes with boot-relative times. This log lives in RAM.
  If a player never connects, use the serial console or inspect a persistent
  log offline. SSH requires connectivity.

## Exercise recovery and test a binary

```sh
ssh player@10.42.0.2 video-debug pause
ssh player@10.42.0.2 video-debug restart
make developer-build
make developer-deploy HOSTS=10.42.0.2
ssh player@10.42.0.2 video-debug restore
ssh player@10.42.0.2 video-debug reboot
```

Pause stops playback and election participation while networking stays up.
Restart resumes or restarts the player. Check the other display keeps
looping, then verify the returning player joins the existing timeline.

The build uses the Buildroot ARM toolchain for the Zero 2 W. Deploy
streams `artifacts/developer/video-sync` over SSH, checks SHA-256 and runs
the CLI help before replacing the RAM override and restarting playback.
Check for a fresh startup event and advancing frames. Restore removes the
override and restarts the original player. Reboot clears both the override
and pause flag. SSH remains independent of a failing test player.
