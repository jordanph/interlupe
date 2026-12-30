import AppKit

let icon = NSImage(contentsOfFile: "website/public/icon.svg")!
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1024, pixelsHigh: 1024,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
// Leave a transparent margin so the tile matches the size of adjacent Dock icons.
icon.draw(in: NSRect(x: 100, y: 100, width: 824, height: 824))
NSGraphicsContext.current = nil
try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "installer/icons/icon.png"))
