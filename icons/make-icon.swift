// Draws the Reclaimer app icon and writes every format we ship:
//   icon.png (1024 px, window/Dock icon), icon.icns (macOS), icon.ico (Windows).
//
// Usage (macOS):  swift icons/make-icon.swift icons
//
// Also writes .github/assets/banner.png (2560×1280), the social preview for
// GitHub and LinkedIn.
//
// The mark, "Fragments": four blocks, the last one sliding back into place,
// which is what Reclaimer does: it puts files back together from the
// disk's blocks. Drawn on a 1024-unit grid and rendered fresh at each size
// so small icons stay crisp.

import AppKit
import CoreGraphics
import CoreText
import Foundation
import ImageIO
import UniformTypeIdentifiers

let ink = CGColor(srgbRed: 0x1D / 255, green: 0x1D / 255, blue: 0x1F / 255, alpha: 1)
let accent = CGColor(srgbRed: 0x0B / 255, green: 0x5F / 255, blue: 0xCC / 255, alpha: 1) // the app's accent

func gray(_ v: CGFloat, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: v / 255, green: v / 255, blue: v / 255, alpha: alpha)
}

/// The macOS icon shape: straight sides, corners ~22% of the width.
func squircle(_ r: CGRect) -> CGPath {
    CGPath(roundedRect: r, cornerWidth: r.width * 0.2237, cornerHeight: r.width * 0.2237, transform: nil)
}

func render(_ size: Int) -> CGImage {
    let ctx = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let s = CGFloat(size) / 1024
    ctx.scaleBy(x: s, y: s)
    ctx.translateBy(x: 0, y: 1024)
    ctx.scaleBy(x: 1, y: -1) // top-down coordinates from here on

    // Body: white squircle on Apple's 824-unit icon grid, with a soft shadow.
    let body = squircle(CGRect(x: 100, y: 100, width: 824, height: 824))
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -10 * s), blur: 24 * s, color: gray(0, 0.30))
    ctx.addPath(body)
    ctx.setFillColor(gray(255))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(body)
    ctx.clip()
    let shade = CGGradient(colorsSpace: nil, colors: [gray(255), gray(236)] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(shade, start: CGPoint(x: 0, y: 100), end: CGPoint(x: 0, y: 924), options: [])
    ctx.restoreGState()
    ctx.addPath(body)
    ctx.setStrokeColor(gray(0, 0.08))
    ctx.setLineWidth(2)
    ctx.strokePath()

    // The mark: three blocks in place and a fourth, in the accent colour,
    // a little out of line, on its way back. Block 204, gap 56, corners 52.
    let block: CGFloat = 204, gap: CGFloat = 56, offset: CGFloat = 60
    let span = 2 * block + gap + offset          // the mark's width and height
    let origin = (1024 - span) / 2
    func square(_ col: CGFloat, _ row: CGFloat, shift: CGFloat = 0) -> CGPath {
        let rect = CGRect(x: origin + col * (block + gap) + shift, y: origin + row * (block + gap) + shift, width: block, height: block)
        return CGPath(roundedRect: rect, cornerWidth: 52, cornerHeight: 52, transform: nil)
    }
    ctx.setFillColor(ink)
    for (col, row) in [(0, 0), (1, 0), (0, 1)] as [(CGFloat, CGFloat)] {
        ctx.addPath(square(col, row))
    }
    ctx.fillPath()
    ctx.addPath(square(1, 1, shift: offset))
    ctx.setFillColor(accent)
    ctx.fillPath()
    return ctx.makeImage()!
}

func png(_ image: CGImage) -> Data {
    let data = NSMutableData()
    let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, image, nil)
    CGImageDestinationFinalize(dest)
    return data as Data
}

let out = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")
try png(render(1024)).write(to: out.appendingPathComponent("icon.png"))

// macOS: an .iconset folder, packed by iconutil.
let iconset = FileManager.default.temporaryDirectory.appendingPathComponent("Reclaimer.iconset")
try? FileManager.default.removeItem(at: iconset)
try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for base in [16, 32, 128, 256, 512] {
    try png(render(base)).write(to: iconset.appendingPathComponent("icon_\(base)x\(base).png"))
    try png(render(base * 2)).write(to: iconset.appendingPathComponent("icon_\(base)x\(base)@2x.png"))
}
let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", out.appendingPathComponent("icon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()

// Windows: an .ico holding PNGs (supported since Vista).
let sizes = [16, 24, 32, 48, 64, 128, 256]
let images = sizes.map { png(render($0)) }
var ico = Data([0, 0, 1, 0, UInt8(sizes.count), 0])
var offset = 6 + 16 * sizes.count
func le<T: FixedWidthInteger>(_ v: T) -> Data { withUnsafeBytes(of: v.littleEndian) { Data($0) } }
for (size, image) in zip(sizes, images) {
    let side = UInt8(size == 256 ? 0 : size) // 0 means 256
    ico.append(contentsOf: [side, side, 0, 0])
    ico.append(le(UInt16(1)) + le(UInt16(32)) + le(UInt32(image.count)) + le(UInt32(offset)))
    offset += image.count
}
images.forEach { ico.append($0) }
try ico.write(to: out.appendingPathComponent("icon.ico"))

// Banner (social preview): the mark, the name and one line, over the app's map
// of the drive. Sites crop it differently (LinkedIn even to a square), so
// everything that matters stays in the central 640×640; only map squares are
// lost. Laid out on 1280×640 points and drawn at twice that, to stay sharp.
func banner() -> CGImage {
    let (w, h) = (1280, 640)
    let ctx = CGContext(
        data: nil, width: w * 2, height: h * 2, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.scaleBy(x: 2, y: 2)
    let background = CGColor(srgbRed: 0x0E / 255, green: 0x11 / 255, blue: 0x16 / 255, alpha: 1)
    let brightBlue = CGColor(srgbRed: 0x5B / 255, green: 0x9B / 255, blue: 0xFF / 255, alpha: 1)
    ctx.setFillColor(background)
    ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))

    // The map: 32 × 16 squares, left clear behind the text. Each run is a
    // recovered file: row from the bottom, first column, length.
    let runs = [(14, 3, 9), (13, 0, 5), (10, 1, 5), (6, 0, 4), (3, 2, 6), (1, 8, 11),
                (14, 21, 6), (11, 26, 6), (8, 25, 4), (5, 27, 5), (2, 24, 7), (1, 24, 3)]
    let pitch: CGFloat = 40
    let clear = CGRect(x: 320, y: 80, width: 640, height: 480)
    for row in 0..<16 {
        for column in 0..<32 {
            let square = CGRect(x: CGFloat(column) * pitch + 4, y: CGFloat(row) * pitch + 4, width: 32, height: 32)
            if square.intersects(clear) { continue }
            let found = runs.contains { $0.0 == row && ($0.1..<($0.1 + $0.2)).contains(column) }
            ctx.addPath(CGPath(roundedRect: square, cornerWidth: 8, cornerHeight: 8, transform: nil))
            ctx.setFillColor(found ? brightBlue : gray(255, 0.07))
            ctx.fillPath()
        }
    }

    // The mark in white and blue, on the icon's 524-unit grid. CoreGraphics
    // counts y from the bottom.
    let markSize: CGFloat = 164
    let unit = markSize / 524
    let markLeft = (CGFloat(w) - markSize) / 2
    let markTop: CGFloat = 520
    for (col, row, color) in [(0, 0, gray(255)), (1, 0, gray(255)), (0, 1, gray(255)), (1, 1, brightBlue)] as [(CGFloat, CGFloat, CGColor)] {
        let shift: CGFloat = (col == 1 && row == 1) ? 60 : 0
        let left = markLeft + (col * 260 + shift) * unit
        let top = markTop - (row * 260 + shift) * unit
        ctx.addPath(CGPath(roundedRect: CGRect(x: left, y: top - 204 * unit, width: 204 * unit, height: 204 * unit),
                           cornerWidth: 52 * unit, cornerHeight: 52 * unit, transform: nil))
        ctx.setFillColor(color)
        ctx.fillPath()
    }

    // The system font, as in the app.
    func centered(_ string: String, weight: NSFont.Weight, size: CGFloat, color: CGColor, baseline: CGFloat) {
        let attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): NSFont.systemFont(ofSize: size, weight: weight),
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): color,
        ]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: string, attributes: attributes))
        let width = CTLineGetTypographicBounds(line, nil, nil, nil)
        ctx.textPosition = CGPoint(x: (CGFloat(w) - width) / 2, y: baseline)
        CTLineDraw(line, ctx)
    }
    centered("Reclaimer", weight: .semibold, size: 104, color: gray(255), baseline: 238)
    centered("Get your deleted photos,", weight: .medium, size: 42, color: gray(0xC8), baseline: 172)
    centered("videos and files back.", weight: .medium, size: 42, color: gray(0xC8), baseline: 120)
    return ctx.makeImage()!
}
let assets = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../.github/assets")
try png(banner()).write(to: assets.appendingPathComponent("banner.png"))

print("Wrote icon.png, icon.icns, icon.ico to \(out.path), and banner.png")
