// Draws the Reclaimer app icon and writes every format we ship:
//   icon.png (1024 px, window/Dock icon), icon.icns (macOS), icon.ico (Windows).
//
// Usage (macOS):  swift icons/make-icon.swift icons
//
// Also writes .github/assets/banner.png (1280×640): the README banner and
// GitHub's social preview image. It shows the README's results screenshot,
// so regenerate that first:
//   RECLAIMER_README_SHOTS=.github/assets cargo test readme_screenshots -- --ignored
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
// Banner (README and GitHub's social preview): dark, so it stands out on a
// white page, with a headline on the left and the real app, from the README
// screenshot, running off the edge on the right.
func banner() -> CGImage {
    let (w, h) = (1280, 640)
    let ctx = CGContext(
        data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let background = CGColor(srgbRed: 0x0E / 255, green: 0x11 / 255, blue: 0x16 / 255, alpha: 1)
    let brightBlue = CGColor(srgbRed: 0x5B / 255, green: 0x9B / 255, blue: 0xFF / 255, alpha: 1)
    ctx.setFillColor(background)
    ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))

    let here = URL(fileURLWithPath: #filePath).deletingLastPathComponent()

    // The app, tilted out of the frame at the bottom right. CoreGraphics
    // counts y from the bottom.
    let shot = here.appendingPathComponent("../.github/assets/screenshot-results.png")
    if let source = CGImageSourceCreateWithURL(shot as CFURL, nil),
       let image = CGImageSourceCreateImageAtIndex(source, 0, nil) {
        let width: CGFloat = 820
        let frame = CGRect(x: 600, y: -90, width: width, height: width * CGFloat(image.height) / CGFloat(image.width))
        let window = CGPath(roundedRect: frame, cornerWidth: 18, cornerHeight: 18, transform: nil)
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -24), blur: 60, color: gray(0, 0.6))
        ctx.addPath(window)
        ctx.setFillColor(gray(255))
        ctx.fillPath()
        ctx.restoreGState()
        ctx.saveGState()
        ctx.addPath(window)
        ctx.clip()
        ctx.draw(image, in: frame)
        ctx.restoreGState()
        ctx.addPath(window)
        ctx.setStrokeColor(gray(255, 0.12))
        ctx.setLineWidth(2)
        ctx.strokePath()
    }

    // The system font, as in the app.
    func text(_ string: String, weight: NSFont.Weight, size: CGFloat, color: CGColor, x: CGFloat, baseline: CGFloat) {
        let attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): NSFont.systemFont(ofSize: size, weight: weight),
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): color,
        ]
        ctx.textPosition = CGPoint(x: x, y: baseline)
        CTLineDraw(CTLineCreateWithAttributedString(NSAttributedString(string: string, attributes: attributes)), ctx)
    }

    // The mark in white and blue, then the name.
    let x: CGFloat = 72
    let unit: CGFloat = 40 / 524
    for (col, row, color) in [(0, 0, gray(255)), (1, 0, gray(255)), (0, 1, gray(255)), (1, 1, brightBlue)] as [(CGFloat, CGFloat, CGColor)] {
        let shift: CGFloat = (col == 1 && row == 1) ? 60 : 0
        let left = x + (col * 260 + shift) * unit
        let top = 548 - (row * 260 + shift) * unit
        ctx.addPath(CGPath(roundedRect: CGRect(x: left, y: top - 204 * unit, width: 204 * unit, height: 204 * unit),
                           cornerWidth: 52 * unit, cornerHeight: 52 * unit, transform: nil))
        ctx.setFillColor(color)
        ctx.fillPath()
    }
    text("Reclaimer", weight: .semibold, size: 28, color: gray(255), x: x + 56, baseline: 518)

    text("Deleted it?", weight: .semibold, size: 76, color: gray(255), x: x - 4, baseline: 400)
    text("Get it back.", weight: .semibold, size: 76, color: brightBlue, x: x - 4, baseline: 312)
    text("Free recovery for photos, videos and files", weight: .regular, size: 23, color: gray(0xB4), x: x, baseline: 236)
    text("from SD cards, USB drives, disks and phones.", weight: .regular, size: 23, color: gray(0xB4), x: x, baseline: 202)
    text("Open source  ·  macOS  ·  Windows  ·  Linux", weight: .semibold, size: 18, color: gray(0x86), x: x, baseline: 96)
    return ctx.makeImage()!
}
let assets = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../.github/assets")
try png(banner()).write(to: assets.appendingPathComponent("banner.png"))

print("Wrote icon.png, icon.icns, icon.ico to \(out.path), and the README banner")
