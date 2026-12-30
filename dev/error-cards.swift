// Run with swift dev/error-cards.swift from the repository root on macOS.
import AppKit

let cards = [
    ("wifi", "Can’t join Wi-Fi", "Check the 2.4 GHz network name and password.", "Move the player closer to the router."),
    ("dhcp", "No IP address", "Wi-Fi is connected. Check that the router", "has DHCP enabled and addresses available."),
    ("network", "Waiting for other players", "Check that all players are powered on", "and connected to the same network."),
    ("setup", "Can’t load player settings", "Check that this is the correct SD card.", "Use the installer to recreate it if needed."),
    ("video", "Can’t play the video", "Check the original clip in the installer,", "then rewrite this player’s SD card."),
    ("display", "Can’t start HDMI output", "Check the HDMI cable and TV input.", "Try a resolution the display supports."),
]

func render(_ name: String, _ draw: () -> Void) throws {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 480, pixelsHigh: 270,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 1920, bitsPerPixel: 32)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    NSColor.black.setFill()
    NSRect(x: 0, y: 0, width: 480, height: 270).fill()
    draw()
    NSGraphicsContext.current = nil
    var ppm = Data("P6\n480 270\n255\n".utf8)
    for i in 0..<(480*270) { ppm.append(bitmap.bitmapData! + i*4, count: 3) }
    let gzip = Process()
    gzip.executableURL = URL(fileURLWithPath: "/usr/bin/gzip")
    gzip.arguments = ["-n", "-9", "-c"]
    let input = Pipe(), output = Pipe()
    gzip.standardInput = input
    gzip.standardOutput = output
    try gzip.run()
    input.fileHandleForWriting.write(ppm)
    input.fileHandleForWriting.closeFile()
    let data = output.fileHandleForReading.readDataToEndOfFile()
    gzip.waitUntilExit()
    precondition(gzip.terminationStatus == 0)
    try data.write(to: URL(fileURLWithPath: "image/common/rootfs/usr/share/video-sync/\(name).ppm.gz"))
}

func line(_ text: String, _ y: CGFloat, _ size: CGFloat, _ weight: NSFont.Weight, _ color: NSColor) {
    let style: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color]
    let width = (text as NSString).size(withAttributes: style).width
    precondition(width <= 472, text)
    (text as NSString).draw(at: NSPoint(x: round((480-width)/2), y: y), withAttributes: style)
}

try render("boot-splash") {
    let icon = NSImage(contentsOfFile: "installer/icons/icon.png")!
    icon.draw(in: NSRect(x: 168, y: 100, width: 144, height: 144))
    line("interlupe", 38, 48, .bold, .white)
}

for (name, title, first, second) in cards {
    try render("\(name)-error") {
        line("interlupe", 218, 15, .bold, .systemOrange)
        line(title, 158, 32, .bold, .white)
        line(first, 117, 20, .regular, .white)
        line(second, 89, 20, .regular, .white)
        line("Retrying automatically", 34, 16, .medium, .lightGray)
    }
}
