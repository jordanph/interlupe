Unattended playback, boot services and recovery: see [docs/unattended.md](docs/unattended.md). Players can also [elect their own coordinator](docs/rust.md#elected-coordinator).

Implemented hardware paths: **Zero 2 W / Pi 4: H.264, Lite 32-bit**; **Pi 5: HEVC/H.265, updated Lite 64-bit**. Zero 2 W and Pi 5 have physical decode/KMS evidence; Pi 4 still needs hardware validation. **Pi 5 4K30 HDMI playback passes with corrected SAND layout metadata and no pixel conversion**, including user-confirmed correct pictures and smooth motion. Physical inter-display synchronization remains unverified. See [4K fix and hardware results](docs/hardware.md#pi-5-sand-metadata-fix--3-november-2026) and [Pi 5 setup](docs/hardware.md#pi-5-setup). The original project brief below describes the Zero 2 W baseline.

**Two-Pi hardware-decode timing also passes:** two five-minute sessions delivered all 9,000 frames per player, with maximum measured delivery skew of 5.87 ms (video-a coordinator) and 2.64 ms (video-b coordinator). Including the recorded clock uncertainty, both stayed within 33 ms. This measures decoded-frame delivery, not HDMI presentation. See [measurement method and physical results](docs/hardware.md#two-pi-hardware-decode-synchronization--3-november-2026).

Rust application: see [docs/rust.md](docs/rust.md). Run `make test` and `./test-sync.sh local`. After generating media fixtures, `make rust-decode` builds and tests the optional GStreamer decoder in Docker.

Physical Pi development: see [docs/hardware.md](docs/hardware.md). Run `make hardware-build`, `make hardware-deploy HOST=user@video-a.local`, then `make hardware-test HOST=user@video-a.local` to verify the Rust hardware decoder on a real Pi. Use `make hardware-display HOST=user@video-a.local` for Rust DRM/KMS HDMI playback.

Build the experimental Zero 2 W appliance with `make boot-image`. See the [image build and provisioning guide](image/README.md) and the [minimal OS requirements](docs/minimal-os.md). The [macOS SD card installer](installer/README.md) prepares per-player images and assigns unique `.local` network names.

Development tools and Pi diagnostics: see [docs/development.md](docs/development.md). The coordinator and player are Rust; Python is retained only for development utilities and standalone hardware probes. `make pi` runs a single-device diagnostic in official Pi OS Lite 32-bit userspace.

Project: Frame-Synchronised Raspberry Pi Video Playback System
1. Project Overview
Develop a lightweight, distributed video playback system using multiple Raspberry Pi Zero 2 W devices. Each Raspberry Pi will play a different H.264 video stored locally on its SD card, outputting fullscreen video over HDMI.
All videos will have identical durations, frame rates and frame counts, and will loop continuously. Playback must remain synchronised across all devices, with a target maximum inter-display timing difference of 33 milliseconds (approximately one frame at 30 fps).
The system will use a shared playback timeline, synchronised clocks and frame-aware presentation scheduling to prevent timing drift, including across loop boundaries.
The solution should prioritise:
* Fast boot-to-video time.
* Hardware-accelerated H.264 decoding.
* Frame-level synchronisation across multiple devices.
* Seamless, continuous looping.
* Low CPU and memory overhead.
* Reliable unattended operation.
* Headless development, deployment and monitoring from a Mac.
* Minimal dependency on network connectivity during playback.
VLC is not required. The playback engine can be custom-built to achieve the performance and synchronisation requirements.
 
⸻
 
2. Hardware Requirements
Playback devices
* Raspberry Pi Zero 2 W (one per display).
* MicroSD card containing the operating system, playback application and video file.
* Mini-HDMI to HDMI connection.
* Wi-Fi for clock synchronisation and coordination.
* Reliable power supply.
Each Pi operates independently, decoding its own video using the onboard hardware H.264 decoder.
Development hardware
* Mac for development, deployment, monitoring and automated testing.
* USB HDMI capture devices for viewing Raspberry Pi output without switching monitor inputs.
* Optional HDMI dummy plugs for unattended headless testing.
HDMI capture devices will be used for visual inspection, not as the authoritative measurement of sub-33 ms synchronisation.
 
⸻
 
3. Technical Architecture
Operating system
Target: Buildroot Linux
Build a minimal 32-bit Linux image specifically for the Raspberry Pi Zero 2 W.
Requirements:
* Raspberry Pi-compatible kernel.
* V4L2 hardware H.264 decoder support.
* DRM/KMS HDMI output.
* Minimal init system.
* No desktop environment, X11 or Wayland.
* Automatic playback application startup.
* Unnecessary services disabled.
* Support for a read-only root filesystem where practical.
Development will initially use Raspberry Pi OS Lite 32-bit to simplify debugging and hardware validation. Migration to Buildroot will occur after playback and synchronisation are proven.
Playback engine
Proposed: GStreamer with custom scheduling logic
GStreamer will handle:
* Reading MP4 files from the SD card.
* H.264 demuxing and parsing.
* Hardware-accelerated decoding through V4L2.
* Buffer management.
* Integration with DRM/KMS video output.
The application will implement its own synchronised playback timeline.
A custom DRM/KMS renderer may replace GStreamer’s standard video sink if finer control over actual HDMI presentation timing is required.
Coordinator
Proposed: Rust
A lightweight coordinator will manage playback sessions across the Raspberry Pis.
Responsibilities:
* Discover and monitor playback nodes.
* Coordinate clock synchronisation.
* Verify node readiness.
* Establish a common playback start time.
* Publish playback session configuration.
* Collect timing and health metrics.
* Support recovery and late-joining devices.
The coordinator may run on a dedicated Raspberry Pi or another machine on the local network.
It will not stream video or issue commands for every frame.
 
⸻
 
4. Video Requirements
All videos participating in a synchronised playback session must have:
Property	Requirement
Codec	H.264
Resolution	Initially 720p, targeting up to 1080p
Frame rate	Constant 30 fps
Duration	Identical across all videos
Frame count	Identical across all videos
Keyframes	Aligned positions
B-frames	Preferably disabled initially
Storage	Local SD card
Output	Fullscreen HDMI
Playback	Continuous looping
A video validation and preparation utility should verify compatibility using FFmpeg/ffprobe.
Different Raspberry Pis will display different video content, but corresponding frame indices must represent the same point on the shared timeline.
 
⸻
 
5. Clock Synchronisation
Use Chrony to synchronise the clocks of all Raspberry Pis.
A designated master provides the reference clock over the local network.
Requirements:
* Operate without an internet connection.
* Maintain sufficiently accurate clock alignment for frame-level playback.
* Monitor and report clock offset and synchronisation quality.
* Avoid abrupt playback timeline changes when system clocks are adjusted.
* Continue playback temporarily if the master becomes unavailable.
An initial engineering target is less than 5 ms measured clock offset between nodes, subject to validation under real Wi-Fi conditions.
Clock synchronisation alone does not guarantee HDMI frame alignment. Presentation timing must also be controlled and measured.
 
⸻
 
6. Shared Playback Timeline
All devices use a common start timestamp and video frame count.
For a video with (N) frames at frame rate (f), the expected frame is:
[ F(t)=\left\lfloor(t-T_0)f\right\rfloor\bmod N ]
Where:
* (t) is the current synchronised time in seconds.
* (T_0) is the shared session start time.
* (f) is the frame rate.
* (N) is the total number of frames.
Each Raspberry Pi independently calculates the frame that should currently be visible.
This design ensures that:
* Playback does not depend on the arrival time of network commands.
* All devices share identical loop boundaries.
* Timing errors do not accumulate across loops.
* Nodes can recover their expected playback position after interruption.
* The master is not required to coordinate individual frames.
Playback startup protocol
1. Coordinator sends a PREPARE command.
2. Each Pi opens and validates its assigned video.
3. Each Pi initialises the hardware decoder and buffers initial frames.
4. Each Pi responds with READY.
5. Coordinator schedules a common start timestamp several seconds in the future.
6. Every Pi begins presenting frames against the shared timeline.
Session identifiers and command sequence numbers will prevent stale or duplicate commands from affecting playback.
 
⸻
 
7. Frame Presentation and Drift Correction
The playback engine must prioritise correct frame presentation time over uninterrupted sequential decoding.
Each player should:
* Decode frames ahead of their scheduled presentation time.
* Maintain a bounded queue of decoded frames.
* Determine the expected frame using the shared timeline.
* Schedule presentation through DRM/KMS.
* Record actual presentation feedback.
* Skip outdated frames when behind.
* Hold or repeat frames when ahead.
* Recover from significant timing errors without restarting the entire session.
DRM page-flip and vertical blanking feedback should be used to estimate actual presentation timing.
Synchronisation objective
Maintain less than 33 ms difference between corresponding video presentation events across all displays.
This must be measured across normal playback, loop transitions, long-running sessions and recovery events.
Independent HDMI refresh clocks and display processing introduce timing uncertainty. The 33 ms requirement is a target to validate experimentally, not an assumed guarantee of the proposed software architecture.
 
⸻
 
8. Seamless Looping
Videos will loop indefinitely without resetting the shared timeline.
For example, a 60-second video at 30 fps contains 1,800 frames.
The shared timeline cycles through frames 0–1799 continuously.
At every loop boundary, all devices should transition to frame 0 of their respective videos at the same scheduled time.
The playback engine must avoid:
* Accumulated timing drift.
* Visible pauses at loop boundaries.
* Decoder reinitialisation delays.
* Unnecessary file-opening or seeking overhead.
* Increasing frame latency over time.
Potential strategies include preloading the next loop, preparing a second decoding pipeline where hardware resources permit, or restarting the encoded input at a clean keyframe boundary.
The implementation should be selected through performance testing on the Zero 2 W’s 512 MB RAM and hardware decoder.
 
⸻
 
9. Headless Development and Testing
The entire development workflow should be controllable from a Mac without regularly connecting monitors or keyboards to the Raspberry Pis.
Remote access
Each Pi will:
* Connect to Wi-Fi automatically.
* Enable SSH.
* Expose a unique hostname.
* Support remote application deployment.
* Start and stop the player through a service manager.
* Export structured logs and performance metrics.
Player testing modes
Simulation mode
Run playback timeline and synchronisation algorithms without actual video hardware.
Used for fast development and unit testing on the Mac.
Decode-only mode
Exercise the Raspberry Pi’s hardware H.264 decoder without requiring an HDMI display.
Used to validate decoding throughput, buffering and resource usage.
Display mode
Use the actual DRM/KMS HDMI pipeline and collect presentation feedback.
Used to validate real playback timing and display behaviour.
Automated test runner
Provide a single Mac-side command, such as:
./test-sync.sh
The command should:
1. Build or cross-compile the playback application.
2. Deploy it to all configured Raspberry Pis.
3. Restart the relevant services.
4. Wait for all nodes to become ready.
5. Schedule a synchronised playback session.
6. Run for a configurable duration.
7. Collect metrics and logs.
8. Generate a synchronisation report.
9. Identify failures and timing regressions.
 
⸻
 
10. Monitoring and Diagnostics
Each Pi should report:
* Current session ID.
* Current loop number.
* Expected frame number.
* Actual displayed frame number.
* Clock synchronisation offset.
* Scheduled presentation timestamp.
* DRM page-flip timestamp.
* Frame presentation error.
* Decoder latency.
* Buffered frame count.
* Dropped and repeated frames.
* CPU and memory usage.
* Playback errors and recovery events.
A lightweight dashboard accessible from the Mac should display the state of all nodes.
Synchronisation metrics
Calculate inter-node presentation skew using timestamps converted to a common clock domain.
Report:
* Median skew.
* p95 skew.
* p99 skew.
* Maximum skew.
* Number of violations exceeding 33 ms.
* Errors occurring around loop boundaries.
* Recovery duration after interruptions.
For physical validation, use a high-frame-rate camera or calibrated photodiode measurement setup.
Independent USB HDMI capture devices may introduce variable latency and must not be treated as authoritative timing instruments.
 
⸻
 
11. Fast Boot Requirements
The final system should automatically begin playback after power is applied.
Boot sequence:
1. Raspberry Pi firmware initialisation.
2. Minimal Linux kernel startup.
3. HDMI and hardware decoder initialisation.
4. Player startup.
5. Clock synchronisation and session acquisition.
6. Video preparation.
7. Playback at the next scheduled start time or current shared timeline position.
Optimisations should include:
* Minimal Buildroot image.
* Reduced kernel modules and services.
* No desktop environment.
* No interactive login.
* Direct application startup.
* Local video assets.
* Minimal runtime dependencies.
* Reduced filesystem writes.
Boot-to-video latency should be measured and minimised, with a quantitative target established after initial hardware benchmarking.
 
⸻
 
12. Reliability and Recovery
The system is intended to operate continuously and unattended.
It should support:
* Automatic playback startup after power loss.
* Automatic restart after application crashes.
* Reconnection to the coordinator.
* Late-joining playback nodes.
* Temporary loss of network connectivity.
* Clock synchronisation recovery.
* Missing or corrupt video detection.
* Hardware decoder failure reporting.
* Recovery from buffer underruns.
* Continuous looping over multi-day operation.
A restarted node should calculate its correct position from the existing shared timeline rather than restarting its video from frame zero.
 
⸻
 
13. Implementation Phases
Phase 1 — Single-device playback
Establish hardware-accelerated H.264 playback on a Zero 2 W using Raspberry Pi OS Lite, GStreamer and DRM/KMS.
Validate CPU usage, memory consumption, decoder throughput and continuous looping.
Phase 2 — Multi-device coordination
Implement the master coordinator, Chrony synchronisation, readiness protocol and scheduled playback start.
Demonstrate two Pis playing different videos against the same timeline.
Phase 3 — Frame-level synchronisation
Implement timestamp-aware scheduling, DRM presentation feedback and frame correction.
Measure actual inter-device timing and work toward the 33 ms requirement.
Phase 4 — Seamless looping and recovery
Optimise loop transitions, eliminate accumulated drift, implement late joining and test prolonged playback.
Phase 5 — Automated testing
Create the Mac-side deployment and testing workflow, structured logging, synchronisation reports and monitoring dashboard.
Phase 6 — Buildroot optimisation
Port the validated player to a minimal Buildroot image and optimise boot-to-video time.
Phase 7 — Production validation
Test multiple devices under realistic operating conditions, including Wi-Fi interruptions, power cycling, SD card performance variation and extended playback.
 
⸻
 
14. Success Criteria
The project will be considered successful when:
* Multiple Raspberry Pi Zero 2 Ws play different local H.264 videos simultaneously.
* Hardware decoding is confirmed on every device.
* All videos share identical frame counts, frame rates and loop durations.
* Inter-display presentation skew remains within the 33 ms target under the agreed measurement methodology.
* Loop boundaries introduce no additional synchronisation error or visible playback pauses.
* Playback remains stable during extended unattended operation.
* Nodes recover automatically from application restarts and network interruptions.
* The system operates without a desktop environment.
* Development, deployment and diagnostics can be performed remotely from a Mac.
* The production image boots directly into synchronised playback with minimal overhead.
15. Proposed Technology Stack
Layer	Technology
Hardware	Raspberry Pi Zero 2 W
Development OS	Raspberry Pi OS Lite 32-bit
Production OS	Buildroot
Video framework	GStreamer
Video codec	H.264
Hardware decoding	V4L2 / bcm2835-codec
Display output	DRM/KMS over HDMI
Clock synchronisation	Chrony
Coordinator	Rust
Player	Rust or C/C++
Control protocol	TCP
Video storage	Local SD card
Deployment	SSH + rsync
Metrics	Structured logs + lightweight dashboard
Development machine	macOS
 
⸻
 
Core Design Principle
Every Raspberry Pi follows the same absolute playback timeline, rather than attempting to synchronise independent video players.
The master establishes the timeline and maintains clock synchronisation. Each player independently decodes its assigned video, calculates the correct frame, schedules HDMI presentation and corrects timing deviations.
This architecture is intended to provide scalable, reliable and frame-synchronised playback across multiple Raspberry Pi Zero 2 W devices while keeping runtime overhead and boot time as low as practical.
