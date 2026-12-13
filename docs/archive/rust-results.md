# Earlier Rust verification

These results describe the builds tested at the time. See the [current guide](../rust.md) for setup.

## Initial verification (before Python prototype retirement)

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

## Decode-backend verification (before tooling cleanup)

The Linux ARM64 Docker build passed feature-enabled Clippy and eight unit tests.
All three decoder integration tests passed: repeated prefetched loops/skipped
frames, media mismatch, and failed preparation never announcing READY.
The host simulation regression and all 11 Python unit tests also passed.

A 15-second two-player software decode run recorded 450/450 corresponding frames
across five loops, with no dropped indices or 33 ms violations. Maximum
decoded-frame delivery skew was **1.76 ms**, maximum loop-boundary skew **1.13 ms**,
and maximum individual delivery error **2.85 ms**. Evidence is in
`artifacts/rust-decode/report.json` and the accompanying JSONL/process logs;
`artifacts/rust-build.log` retains the build checks.

This run used `avdec_h264` with real TCP and no injected network faults. It
measured decoded samples delivered to the application, not HDMI presentation.
V4L2 hardware decoding, physical Pi operation, Chrony integration, and KMS output
remain future work.

## Python cleanup verification

The duplicate Python application and its clock/timeline/protocol tests are
removed. The report and fixture validator now live in `tools/`, alongside the
remaining development and Pi diagnostic utilities. Rust is the default for both
local and Compose coordinator/player processes. Python application-message fault
injection has been retired; the optional kernel netem profile is retained.

`make test` passed eight Rust tests and five Python utility tests. The default
local lab passed with 90/90 corresponding frames. A six-second Compose decode
run passed with 180/180 frames and 1.93 ms maximum delivery skew. The isolated
netem setup and the moved diagnostic tools in the existing Pi OS 32-bit image
also passed smoke checks. The updated Pi OS Dockerfile itself was not rebuilt.
