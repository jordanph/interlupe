# Rust application

The production application starts here as a Cargo package with a library and
one `video-sync` binary. Install stable Rust with Cargo, rustfmt, and Clippy.
The current application targets macOS and Linux; Pi builds target ARMv7 32-bit Linux
(`armv7-unknown-linux-gnueabihf`) or AArch64 64-bit Linux
(`aarch64-unknown-linux-gnu`, Pi 5). See [hardware development](hardware.md) for
the cached Docker cross-build, versioned SSH deployment and hardware-decode smoke test.

```sh
cargo run -- --help
make rust-check
make lab
```

`make lab` builds the Rust binary and launches its coordinator plus two
independent simulated players. It reuses the Python lab/report utilities (Python
3.9+) and writes logs, observations, and `report.json` to `artifacts/local/`.
It exercises five three-second loops with +350/-800 ms initial offsets and
+80/-120 ppm drift. Rust currently uses real TCP without injected message faults;
real packet faults are available through the Docker netem profile. The optional
GStreamer decode backend is described below.

For a shorter run or coordinator-outage check:

```sh
python3 dev/simulation/run_lab.py --duration 6 --output artifacts/rust-short
python3 dev/simulation/run_lab.py --duration 6 --outage-at 4 --outage-for 2 --output artifacts/rust-outage
```

To run individual processes, start the coordinator and then each player in its
own terminal:

```sh
cargo run -- coordinator --nodes player-a,player-b
cargo run -- player --node player-a --output artifacts/manual/player-a.jsonl
cargo run -- player --node player-b --output artifacts/manual/player-b.jsonl
```

The coordinator waits for every configured node's READY, then schedules one
immutable future start. Retries cannot move that start. The TCP JSON-line protocol
and observation schema are shared by the simulation and decode backends.
Python remains only in development and diagnostic tools under `dev/`.
Requests are bounded to 64 KiB and connections have read/write timeouts. This is
an unauthenticated LAN development protocol; the coordinator binds to localhost
by default. Use an explicit `--listen` address to expose it to other machines.
Stop the coordinator with Ctrl-C; players finish after the session duration.

Source layout:

- `src/main.rs`: CLI subcommands.
- `src/coordinator.rs`: session validation, readiness barrier, TCP server.
- `src/cluster.rs`: player-side elections, durable votes, and coordinator routing.
- `src/protocol.rs`: typed wire messages and bounded JSON-line I/O.
- `src/timeline.rs`: absolute frame calculations and loop positions.
- `src/clock.rs`: monotonic clock, injected oscillator, bounded clock estimator.
- `src/player.rs`: startup, polling/holdover, simulated dispatch, JSONL metrics.
- `src/backend/`: simulation, bounded GStreamer decoding, and DRM/KMS output.
- `src/media.rs`: install-time frame validation and startup stream metadata for H.264 and HEVC.

The player skips obsolete indices when behind and holds when ahead. A polling
thread updates clock estimates without blocking the frame loop. Temporary socket
failures retain the last estimate; changed sessions fail explicitly. Startup is
bounded by `--startup-timeout`. The estimator is the prototype's minimum-RTT
algorithm, not Chrony integration or a production clock-quality guarantee.

The default backend is simulation. Same-host native monotonic observations
measure application delivery, not display presentation
(`CLOCK_UPTIME_RAW` on macOS to match Python, `CLOCK_MONOTONIC` on Linux).
Do not compare these oracle timestamps across physical hosts. Next steps include
Chrony clock quality, Pi hardware decode/KMS verification, and measured
presentation feedback. `test-sync.sh` runs Rust locally and in Docker.
`dev/hardware/pi.sh` deploys only the standalone diagnostic tools. Rust hardware
build/deployment uses `dev/hardware/pi-rust.sh` and the `make hardware-*` targets.

## Elected coordinator

Start each player with the same cluster JSON and its own persistent election
state file. Use a numeric IP address or a hostname with a TCP port for each
player. Hostnames use IPv4 resolution and may be unavailable at boot. The
player retries peer resolution in the background and listens on all IPv4
interfaces when its own entry is a hostname. A numeric entry binds to the listed
address. Use the cluster on a trusted LAN.

```json
{
  "peers": {
    "player-a": "video-a.local:9401",
    "player-b": "video-b.local:9401",
    "player-c": "video-c.local:9401"
  },
  "fps": 30,
  "frames": 90,
  "duration": 0,
  "lead": 3
}
```

For example, run this on player A, then use the corresponding node, media, state
and log paths for B and C. The directories must exist. Keep the election state
and its adjacent lock file in persistent storage across player restarts.

```sh
video-sync player --node player-a --cluster cluster.json \
  --election-state state/player-a.vote --media media/player-a.mp4 \
  --output logs/player-a.jsonl --continuous
```

- An indefinite cluster gives election priority to the player that has been
  looping locally longer. Players that come online close together use randomized
  election timeouts. A majority of the configured players must be reachable to
  elect and retain a coordinator.
  Three players tolerate one loss. A two-player cluster needs both for shared
  playback.
- If the elected leader is already looping an indefinite session, it publishes
  that session's original start time and keeps playing on the same decoder and
  display pipeline. Each joining player validates and prerolls its media, sends
  READY, and then plays the current frame on the leader's timeline.
- When the leader has no running local timeline to share, it schedules a start
  once a majority has validated and prerolled its media. Before scheduling,
  coordinators count only READY reports from the last second. Waiting players
  refresh READY every 100 ms. Expiry cannot reset a scheduled start.
- In a multi-player configuration, a player with no reachable coordinator
  loops its clip locally using the configured frame rate and frame count.
  Local playback has no shared clock or READY barrier. Logs label these
  periods with `"mode": "local"` or `"mode": "shared"`.
- In an indefinite two-player cluster, each player prerolls once before the
  handshake and keeps its running timeline in local monotonic time. When
  valid updates stop for one second (or a shorter configured holdover), the
  player reports local mode and keeps feeding the decoder. Neither player
  can serve as coordinator alone. Once quorum returns, the elected player
  republishes its running session with the start expressed in its own clock.
  Peers translate timestamps using the difference between the two starts
  before updating the clock estimate. A new term with the same session
  therefore requires no decoder restart. Local clocks can drift while apart.
- If both players in an indefinite pair started independently, the joiner
  keeps rendering its local loop through PREPARE and READY. Once READY
  confirms a running session with matching media timing and a valid clock
  sample, it adopts the leader's session and clock together. It reuses the
  decoder and display, seeking if needed. The absolute frame in health logs
  follows the elected session and may move backwards at this transition.
  Display timestamps remain monotonic by mapping the target to the same
  clip position in the current or next decoder loop. A seek can still skip
  frames while the decoder catches up.
- Other elected configurations reopen the playback backend to join a
  different session. A replacement can share its local loop if it has
  already fallen back to local playback. Otherwise it creates a fresh session
  with a new READY barrier and start time. Players following the departed
  coordinator may see a playback gap. They fall back to local looping after at
  most one second of shared clock holdover, plus backend preparation time.
  Invalid clock samples leave the last good estimate and its expiry unchanged. Use
  `--continuous` for retries after backend failures or completed finite sessions.
- The playback values in the example are defaults. A positive `duration` sets
  a finite session and `"renew": true` lets the leader schedule subsequent
  sessions. Keep the peer list fixed while running.

Elections use Raft-style pre-voting, durable terms and votes, and
quorum-confirmed heartbeats. The coordinator stops serving when its short
quorum lease expires. A leader that started on a local loop can still play that
loop independently while it lacks quorum.
For a dedicated coordinator, use the standalone workflow above.

## GStreamer decoding

The optional `gstreamer` feature links native GStreamer libraries. The
`--backend gstreamer` mode decodes to an appsink and records
`decoded_frame_delivery` observations. `--backend kms` submits selected decoded
frames to HDMI through appsrc/kmssink and records `kms_frame_submission`.
See [hardware development](hardware.md#rust-hdmi-output) for output scheduling,
queue bounds and measurement limitations. The coordinator and simulation backend
still build without native libraries.

On Linux, install `pkg-config`, `libgstreamer1.0-dev`,
`libgstreamer-plugins-base1.0-dev`, FFmpeg (for ffprobe), and the GStreamer base,
good, bad, and libav plugin sets. Then run:

```sh
cargo build --locked --features gstreamer
cargo clippy --locked --features gstreamer --all-targets -- -D warnings
cargo test --locked --features gstreamer
# Requires the fixtures generated by make fixtures:
cargo test --locked --features gstreamer --test decode -- --ignored
python3 dev/simulation/run_lab.py --backend gstreamer --output artifacts/rust-native-decode
```

The same workflow is available on a Mac through Linux Docker, without installing
GStreamer on the host:

```sh
# Generate fixtures first if media/player-a.mp4 and player-b.mp4 are missing:
docker compose --profile tools run --build --rm fixtures
make rust-decode
```

The Docker build runs feature-enabled Clippy and unit tests, then builds a release
binary. `make rust-decode` generates/validates separate HEVC fixtures without replacing
existing assets, then runs H.264/HEVC decoder integration tests against the
mounted fixtures before launching a coordinator and two independent Rust player
processes in one Linux container, using the existing Python report gates. Each
run replaces its output in `artifacts/rust-decode/`. This is native Linux software
decoding, not Pi emulation or a hardware decoder test.

For manual runs, add `--backend gstreamer --media /path/to/video.mp4` to a player.
`--decoder avdec_h264` selects software decoding; `--decoder v4l2h264dec` explicitly
requests hardware decoding and fails if the element is absent. There is no silent
fallback. A build without the feature rejects the GStreamer backend immediately.

For HEVC, explicitly select `--decoder avdec_h265` for software tests or
`--decoder v4l2slh265dec` for Pi 5 hardware decoding. The selected decoder
chooses `h264parse` or `h265parse`, and a codec mismatch fails before READY.
Hardware factory absence always fails without a fallback. For HDMI, Pi HEVC
frames retain their SAND128 DMA-BUF memory across the appsink/appsrc bridge.
The KMS adapter translates packed tile strides into the column heights expected
by the updated Pi driver, without pixel conversion or modification of the
decoder's original metadata. Unsupported layouts fail before READY. Software
HEVC display tests use linear NV12; H.264 and decode-only behavior is unchanged.
See the [SAND metadata fix](archive/hardware-results.md#pi-5-sand-metadata-fix--3-november-2026)
and [Pi 5 setup](hardware.md#pi-5-setup) for details and prerequisites.

Generate HEVC fixtures with `python3 dev/media.py generate media --codec hevc`.
They use separate `player-a-hevc.mp4`/`player-b-hevc.mp4` names, 8-bit 4:2:0,
no B frames and the same 90-frame timeline as the H.264 fixtures.
The validator accepts mixed H.264/HEVC sets with matching dimensions and timing:

```sh
python3 dev/media.py validate media/player-a.mp4 media/player-b-hevc.mp4
# Same-host software decode lab, not a physical Pi synchronization test:
python3 dev/simulation/run_lab.py --backend gstreamer --player-b-decoder avdec_h265 \
  --output artifacts/mixed-codec
```

Run the full check when installing or replacing media. The Raspberry Pi service
installer does this before enabling or restarting the player. For manual installs,
pass the media path, decoder and expected frame count directly:

```sh
video-sync validate-media --media media/player-a.mp4 --decoder v4l2h264dec --frames 90
```

Use `--fps 24000/1001`, `24`, `25`, `30000/1001` or `30` (default).
The CLI also accepts 23.976 and 29.97. Cluster and session JSON encode
whole rates as numbers and fractional rates as strings such as `"30000/1001"`.
The installer checks all clips against the same rate and frame count.

The Zero 2 W image patches kmssink to compare pixel clocks and totals on
matching HDMI modes. It prefers progressive double rate, then other integer
multiples, then native rate. If none match, it logs `kms_refresh_fallback`
and preserves the media timeline. USB capture rate is independent of HDMI
scanout. A 60 fps recording alone cannot confirm the selected mode.

The install check uses ffprobe to validate the codec, frame count, first keyframe,
a maximum of two seconds per keyframe group (including the final group),
absence of B-frames and each timestamp at the selected rate. At startup the player probes just
the stream metadata, checks compatibility with the decoder and session, and
prerolls the first frame before sending READY. Each decoded sample is still
checked against the expected frame index during playback. If the decoder falls
a full keyframe interval behind within a loop, it seeks to the preceding keyframe
and decodes forward to the requested frame.

The [appsink](https://gstreamer.freedesktop.org/documentation/app/appsink.html)
queue holds at most two samples. After submitting the fifth-last frame, the
player starts a worker that passes the remaining four frames to playback as
they decode, then seeks and prepares frame zero on the same pipeline. Playback
discards skipped frames and waits for the worker only when it runs out of
queued frames. At 30 fps this gives about 167 ms for the remaining decode and
seek combined. A late join or skipped frames can shorten that window.

Cleanup joins the worker and returns the pipeline to NULL. The queue limits
exclude the decoder's internal buffers. Pi memory use and visible HDMI timing
still need hardware testing.

The checked-in `Cargo.lock` fixes application dependencies. Standard build/run
commands follow the [Cargo guide](https://doc.rust-lang.org/cargo/guide/creating-a-new-project.html).

[Earlier test results](archive/rust-results.md)

## Zero 2 W HDMI audio

With KMS and `v4l2h264dec`, the Zero 2 W plays a single embedded AAC or
MP3 track through `hdmi:CARD=vc4hdmi,DEV=0` at 48 kHz, stereo PCM. The
installer checks audio metadata while reading the video index. Silent MP4s
skip audio setup entirely. Audio device or decoder errors go to stderr and
leave video running.

The audio worker decodes separately from video and queues about 250 ms
of PCM ahead of the submitted video frame. At a normal loop boundary only
the decoder rewinds. HDMI keeps playing the queued samples on a continuous
clock. Loop boundaries use the absolute video frame number so rounding
to 48 kHz samples does not accumulate across fractional-rate loops.

The worker aligns to late starts and resets output when measured drift
exceeds 80 ms. It trims audio beyond the video duration and fills any
shortfall with silence. For a seamless loop, match the soundtrack length
to the video and check that the waveform joins cleanly. Display latency
varies. Use a single audio source for speakers in the same space.

Run `make rust-decode` for generated AAC and MP3 tests with a simulated sink.
For physical verification, connect an HDMI display with speakers before boot.
Use a clip with a flash and a simultaneous tone near each end. Check cold
start, several loop boundaries and a late join. Confirm the video keeps
playing with a silent clip and with an HDMI display without speakers.
Measure the flash and tone at the display before claiming lip sync.
