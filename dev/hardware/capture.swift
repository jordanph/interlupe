import AVFoundation
import CoreImage
import Foundation

struct Failure: LocalizedError {
    let message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}

func adapters() -> [AVCaptureDevice] {
    AVCaptureDevice.DiscoverySession(deviceTypes: [.external], mediaType: .video,
                                     position: .unspecified).devices
        .filter { $0.localizedName == "RØDE HDMI to USB-C" }
        .sorted { $0.uniqueID < $1.uniqueID }
}

// Each adapter has its own serial queue. Drain it before reading results.
final class Feed: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    let session = AVCaptureSession()
    let output = AVCaptureVideoDataOutput()
    let queue = DispatchQueue(label: "video-sync.capture")
    let directory: URL
    let device: AVCaptureDevice
    var writer: AVAssetWriter?
    var input: AVAssetWriterInput?
    var start: CMTime?
    var seconds = 0.0
    var snapshot: CVPixelBuffer?
    var previous = [UInt8]()
    var rows = "pts,mean_luma,change,encoded\n"
    var drops = 0
    var failure: Error?

    init(_ device: AVCaptureDevice, _ directory: URL) {
        self.device = device
        self.directory = directory
    }

    func open(record: Bool) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        try device.uniqueID.write(to: directory.appendingPathComponent("device.txt"),
                                  atomically: true, encoding: .utf8)
        let source = try AVCaptureDeviceInput(device: device)
        guard session.canAddInput(source) else { throw Failure("Cannot open \(device.uniqueID)") }
        session.addInput(source)
        let pixel = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        guard let format = device.formats.first(where: {
            let desc = $0.formatDescription
            return desc.dimensions.width == 1920 && desc.dimensions.height == 1080
                && CMFormatDescriptionGetMediaSubType(desc) == pixel
                && $0.videoSupportedFrameRateRanges.contains { abs($0.maxFrameRate - 60) < 0.01 }
        }), let rate = format.videoSupportedFrameRateRanges.first(where: {
            abs($0.maxFrameRate - 60) < 0.01
        }) else { throw Failure("No 1080p60 NV12 format on \(device.uniqueID)") }

        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: queue)
        guard session.canAddOutput(output) else { throw Failure("Cannot add video output") }
        session.addOutput(output)
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: pixel]
        session.startRunning()
        guard session.isRunning else { throw Failure("Capture failed to start") }
        // Starting the RØDE session resets the device to 20 fps. Use its exact interval.
        try device.lockForConfiguration()
        device.activeFormat = format
        device.activeVideoMinFrameDuration = rate.minFrameDuration
        device.activeVideoMaxFrameDuration = rate.minFrameDuration
        device.unlockForConfiguration()

        if record {
            let movie = try AVAssetWriter(outputURL: directory.appendingPathComponent("video.mp4"),
                                          fileType: .mp4)
            let track = AVAssetWriterInput(mediaType: .video, outputSettings: [
                AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 1920,
                AVVideoHeightKey: 1080, AVVideoCompressionPropertiesKey: [
                    AVVideoAverageBitRateKey: 8_000_000, AVVideoExpectedSourceFrameRateKey: 60
                ]
            ])
            track.expectsMediaDataInRealTime = true
            guard movie.canAdd(track) else { throw Failure("Cannot add movie track") }
            movie.add(track)
            guard movie.startWriting() else { throw movie.error ?? Failure("Cannot write movie") }
            writer = movie
            input = track
        }
    }

    func arm(at time: CMTime, duration: Double) {
        queue.sync {
            seconds = duration
            start = time
        }
    }

    func captureOutput(_ output: AVCaptureOutput, didDrop sample: CMSampleBuffer,
                       from connection: AVCaptureConnection) {
        guard let start else { return }
        let elapsed = (sample.presentationTimeStamp - start).seconds
        if elapsed >= 0 && elapsed < seconds { drops += 1 }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
                       from connection: AVCaptureConnection) {
        guard let start, failure == nil else { return }
        let pts = sample.presentationTimeStamp
        let elapsed = (pts - start).seconds
        guard elapsed >= 0, elapsed < seconds else { return }
        guard let frame = sample.imageBuffer, CVPixelBufferGetWidth(frame) == 1920,
              CVPixelBufferGetHeight(frame) == 1080, CVPixelBufferIsPlanar(frame),
              CVPixelBufferLockBaseAddress(frame, .readOnly) == kCVReturnSuccess else {
            failure = Failure("Invalid 1080p frame")
            return
        }
        // Sparse grid of video-range luma samples. Ignore tiny changes from noise.
        let strideBytes = CVPixelBufferGetBytesPerRowOfPlane(frame, 0)
        let base = CVPixelBufferGetBaseAddressOfPlane(frame, 0)!.assumingMemoryBound(to: UInt8.self)
        var grid = [UInt8]()
        grid.reserveCapacity(64 * 36)
        for y in stride(from: 15, to: 1080, by: 30) {
            for x in stride(from: 15, to: 1920, by: 30) {
                grid.append(base[y * strideBytes + x])
            }
        }
        CVPixelBufferUnlockBaseAddress(frame, .readOnly)
        let changed = zip(grid, previous).filter { abs(Int($0) - Int($1)) > 8 }.count
        let mean = grid.reduce(0) { $0 + Int($1) } / grid.count
        if snapshot == nil && elapsed >= seconds / 2 { snapshot = frame }
        var encoded = false
        // A leading edit list inserts a synthetic frame at zero on macOS.
        // Keep absolute timing in frames.csv and start each movie at its first sample.
        if previous.isEmpty { writer?.startSession(atSourceTime: pts) }
        if let input, input.isReadyForMoreMediaData {
            encoded = input.append(sample)
            if !encoded { failure = writer?.error ?? Failure("Movie append failed") }
        }
        previous = grid
        rows += "\(pts.seconds),\(mean),\(changed),\(encoded ? 1 : 0)\n"
    }

    func finish() throws {
        try rows.write(to: directory.appendingPathComponent("frames.csv"),
                       atomically: true, encoding: .utf8)
        try String(drops).write(to: directory.appendingPathComponent("drops.txt"),
                                atomically: true, encoding: .utf8)
        if let writer {
            guard !previous.isEmpty else {
                writer.cancelWriting()
                throw failure ?? Failure("No samples for \(device.uniqueID)")
            }
            input?.markAsFinished()
            let done = DispatchSemaphore(value: 0)
            writer.finishWriting { done.signal() }
            guard done.wait(timeout: .now() + 30) == .success, writer.status == .completed else {
                throw writer.error ?? Failure("Movie did not finish")
            }
        }
        if let failure { throw failure }
        guard let snapshot else { throw Failure("No midpoint snapshot for \(device.uniqueID)") }
        try CIContext().writeJPEGRepresentation(of: CIImage(cvPixelBuffer: snapshot),
            to: directory.appendingPathComponent("snapshot.jpg"), colorSpace: CGColorSpaceCreateDeviceRGB())
    }
}

func run() throws {
    let args = CommandLine.arguments
    let devices = adapters()
    for device in devices { print(device.uniqueID, device.localizedName) }
    if args.count == 2 && args[1] == "list" { return }
    guard args.count == 4, let duration = Double(args[2]), (1...3600).contains(duration),
          ["snapshot", "record"].contains(args[1]) else {
        throw Failure("Usage: capture list | {snapshot|record} SECONDS DIRECTORY")
    }
    guard devices.count == 2, devices[0].uniqueID != devices[1].uniqueID else {
        throw Failure("Expected two distinct RØDE HDMI adapters, found \(devices.count)")
    }
    let root = URL(fileURLWithPath: args[3], isDirectory: true)
    let feeds = zip(devices, ["A", "B"]).map { Feed($0, root.appendingPathComponent($1)) }
    defer { for feed in feeds where feed.session.isRunning { feed.session.stopRunning() } }
    for feed in feeds { try feed.open(record: args[1] == "record") }
    // Both default capture sessions use the Mac host clock. Exclude format negotiation.
    let start = CMClockGetTime(CMClockGetHostTimeClock()) + CMTime(value: 2, timescale: 1)
    try String(start.seconds).write(to: root.appendingPathComponent("start.txt"),
                                    atomically: true, encoding: .utf8)
    for feed in feeds { feed.arm(at: start, duration: duration) }
    print("Capturing both outputs for \(duration)s")
    Thread.sleep(forTimeInterval: duration + 2.3)
    for feed in feeds { feed.session.stopRunning(); feed.queue.sync {} }
    var errorFound: Error?
    for feed in feeds {
        do { try feed.finish() } catch { errorFound = error; print(error.localizedDescription) }
    }
    if let errorFound { throw errorFound }
}

setbuf(stdout, nil)
AVCaptureDevice.requestAccess(for: .video) { granted in
    guard granted else { print("Allow camera access in macOS Privacy & Security"); exit(1) }
    do { try run(); exit(0) } catch { print(error.localizedDescription); exit(1) }
}
dispatchMain()
