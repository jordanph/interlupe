import AppKit

// Finder draws the real icons and labels over this artwork.
let artwork = NSImage(contentsOfFile: "dmg/background.png")!
let output = CommandLine.arguments[1]
for scale in [1, 2] {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 660 * scale,
        pixelsHigh: 440 * scale, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = NSSize(width: 660, height: 440)
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    NSGraphicsContext.current?.imageInterpolation = .high
    artwork.draw(in: NSRect(origin: .zero, size: bitmap.size))
    func line(_ text: String, top: CGFloat, size: CGFloat, weight: NSFont.Weight) {
        let label = NSAttributedString(string: text, attributes: [
            .font: NSFont.systemFont(ofSize: size, weight: weight),
            .foregroundColor: NSColor(srgbRed: 0, green: 0.21, blue: 0.16, alpha: 1)
        ])
        label.draw(at: NSPoint(x: (660 - label.size().width) / 2,
                               y: 440 - top - label.size().height))
    }
    line("Install interlupe", top: 46, size: 32, weight: .bold)
    line("Drag interlupe to the Applications folder.", top: 94, size: 16, weight: .regular)
    NSGraphicsContext.current = nil
    let name = scale == 1 ? "window.png" : "window@2x.png"
    try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: output + "/" + name))
}
