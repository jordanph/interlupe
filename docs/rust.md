# Rust application

The production application starts here as a Cargo package with a library and
one `video-sync` binary. Install stable Rust with Cargo, rustfmt, and Clippy.
The current application targets macOS and Linux; Pi builds target 32-bit Linux
(`armv7-unknown-linux-gnueabihf`) and need a matching linker/sysroot. Cross-compilation
and physical Pi execution have not yet been validated.

```sh
cargo run -- --help
make rust-check
make rust-lab
```

`make rust-lab` builds the Rust binary and launches its coordinator plus two
independent simulated players. It reuses the Python lab/report utilities (Python
3.9+) and writes logs, observations, and `report.json` to `artifacts/rust/`.
It exercises five three-second loops with +350/-800 ms initial offsets and
+80/-120 ppm drift. Rust currently uses real TCP without injected message faults;
the Python lab retains the delay/jitter/loss and GStreamer modes.

For a shorter run or coordinator-outage check:

```sh
python3 tools/run_lab.py --implementation rust --duration 6 --output artifacts/rust-short
python3 tools/run_lab.py --implementation rust --duration 6 --outage-at 4 --outage-for 2 --output artifacts/rust-outage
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
and observation schema match the Python prototype, allowing mixed-language runs.
On macOS, use Python 3.10+ for mixed-language reports: Python 3.9's
`time.monotonic()` uses a per-process epoch, so its oracle timestamps cannot be
compared directly with the Rust observations. The Rust-only lab works with 3.9+.
Requests are bounded to 64 KiB and connections have read/write timeouts. This is
an unauthenticated LAN development protocol; the coordinator binds to localhost
by default. Use an explicit `--listen` address to expose it to other machines.
Stop the coordinator with Ctrl-C; players finish after the session duration.

Source layout:

- `src/main.rs`: CLI subcommands.
- `src/coordinator.rs`: session validation, readiness barrier, TCP server.
- `src/protocol.rs`: typed wire messages and bounded JSON-line I/O.
- `src/timeline.rs`: absolute frame calculations and loop positions.
- `src/clock.rs`: monotonic clock, injected oscillator, bounded clock estimator.
- `src/player.rs`: startup, polling/holdover, simulated dispatch, JSONL metrics.

The player skips obsolete indices when behind and holds when ahead. A polling
thread updates clock estimates without blocking the frame loop. Temporary socket
failures retain the last estimate; changed sessions fail explicitly. Startup is
bounded by `--startup-timeout`. The estimator is the prototype's minimum-RTT
algorithm, not Chrony integration or a production clock-quality guarantee.

The only backend is simulation: no media is opened or decoded yet. Same-host
native monotonic observations measure scheduler dispatch, not display presentation
(`CLOCK_UPTIME_RAW` on macOS to match Python, `CLOCK_MONOTONIC` on Linux).
Do not compare these oracle timestamps across physical hosts. Next steps are a
GStreamer backend with media validation/preroll before READY, Chrony clock quality,
Pi hardware decode/KMS verification, and measured presentation feedback. Docker,
`test-sync.sh`, and Pi deployment still run the Python prototype.

The checked-in `Cargo.lock` fixes application dependencies. Standard build/run
commands follow the [Cargo guide](https://doc.rust-lang.org/cargo/guide/creating-a-new-project.html).

## Initial verification

Verified on the development Mac with Rust 1.98.0:

- Formatting, Clippy with warnings denied, and all five Rust unit tests passed.
- All 11 existing Python tests and a two-second Python lab regression passed.
- A six-second Rust run with one-second loops and a two-second coordinator pause
  recorded 180/180 corresponding frames, no drops or 33 ms violations, and
  3.04 ms maximum scheduler-dispatch skew (`artifacts/rust-final/report.json`).
- Mixed Rust/Python 3.11 players passed against both coordinator implementations,
  with 60/60 corresponding frames in each two-second check.

These are short same-host simulation checks. Hardware decoding, HDMI output,
physical synchronization, and ARM cross-compilation remain unverified.
