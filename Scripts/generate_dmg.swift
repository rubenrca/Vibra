#!/usr/bin/env swift

// Render the Snake installer in Finder points. Finder draws the two live
// icons and their filenames. Keep their layout and the artwork in sync.
import AppKit
import CoreText
import ImageIO
import UniformTypeIdentifiers

guard CommandLine.arguments.count == 2 else {
    FileHandle.standardError.write(Data("usage: generate_dmg.swift <staging-directory>\n".utf8))
    exit(64)
}

let folder = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let width = 640
let height = 390
let iconSize = 112
let iconY = 195
let appX = 160
let applicationsX = 480
let space = CGColorSpace(name: CGColorSpace.sRGB)!

func rgb(_ hex: Int, alpha: CGFloat = 1) -> CGColor {
    let components = [16, 8, 0].map { CGFloat((hex >> $0) & 255) / 255 }
    return CGColor(colorSpace: space, components: components + [alpha])!
}

let chalk = rgb(0xf6f5ef)
let graphite = rgb(0x161919)
let apple = rgb(0xff625c)

func artwork(scale: Int) -> CGImage {
    let g = CGContext(
        data: nil, width: width * scale, height: height * scale,
        bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
    )!
    g.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    g.saveGState()
    g.translateBy(x: 0, y: CGFloat(height))
    g.scaleBy(x: 1, y: -1)

    func block(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, radius: CGFloat = 0) {
        let rect = CGRect(x: x, y: y, width: w, height: h)
        if radius == 0 {
            g.fill(rect)
        } else {
            g.addPath(CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil))
            g.fillPath()
        }
    }

    g.setFillColor(graphite)
    block(0, 0, CGFloat(width), CGFloat(height))
    // Keep the black app icon distinct from the dark canvas.
    let halo = CGGradient(
        colorsSpace: space,
        colors: [
            rgb(0x8d9b8e, alpha: 0.36), rgb(0x8d9b8e, alpha: 0),
        ] as CFArray, locations: nil)!
    let center = CGPoint(x: appX, y: iconY)
    g.drawRadialGradient(
        halo, startCenter: center, startRadius: 0, endCenter: center, endRadius: 134, options: [])
    g.setFillColor(rgb(0xb6cab7, alpha: 0.22))
    for y in stride(from: 6, to: height, by: 12) {
        for x in stride(from: 6, to: width, by: 12) {
            g.fillEllipse(in: CGRect(x: CGFloat(x) - 0.85, y: CGFloat(y) - 0.85, width: 1.7, height: 1.7))
        }
    }

    // A five-by-seven bitmap alphabet keeps the mark independent of installed fonts.
    let letters = [
        [17, 17, 17, 17, 17, 10, 4], [31, 4, 4, 4, 4, 4, 31],
        [30, 17, 17, 30, 17, 17, 30], [30, 17, 17, 30, 20, 18, 17],
        [14, 17, 17, 31, 17, 17, 17],
    ]
    for offset in [2, 0] {
        g.setFillColor(chalk.copy(alpha: offset == 0 ? 1 : 0.16)!)
        for (letter, rows) in letters.enumerated() {
            for (row, mask) in rows.enumerated() {
                for col in 0..<5 where mask & (16 >> col) != 0 {
                    block(
                        CGFloat(232 + letter * 36 + col * 6 + offset),
                        CGFloat(51 + row * 6 + offset * 2), 6, 6)
                }
            }
        }
    }

    let tail = [
        (0, 0), (1, 0), (2, 0), (3, 0), (3, -1), (3, -2), (3, -3), (4, -3), (5, -3), (6, -3),
        (7, -3), (7, -2), (7, -1), (7, 0), (7, 1), (7, 2), (8, 2), (9, 2), (10, 2), (10, 1), (10, 0),
        (11, 0),
    ]
    for (index, point) in tail.enumerated() {
        g.setFillColor(chalk.copy(alpha: min(1, 0.35 + 0.092 * CGFloat(index)))!)
        block(230 + 11.5 * CGFloat(point.0), 190 + 11.5 * CGFloat(point.1), 9.9, 9.9, radius: 1.1)
    }
    g.setFillColor(chalk)
    block(368, 186, 15, 19)
    block(383, 189, 3, 13)
    g.setFillColor(graphite)
    block(379, 189, 3.5, 4)
    block(379, 198, 3.5, 4)
    g.setFillColor(apple)
    block(387, 194, 6, 2)
    block(392, 192, 3, 2)
    block(392, 196, 3, 2)
    block(400, 192, 19, 9)
    block(402, 189, 6, 4)
    block(411, 189, 6, 4)
    block(402, 191, 15, 13)
    block(404, 204, 4, 2)
    block(410, 204, 4, 2)
    g.setFillColor(rgb(0xffd5b8))
    block(403, 193, 4, 2)
    block(403, 195, 2, 3)
    g.setFillColor(chalk)
    block(408, 184, 6, 4)
    block(411, 181, 6, 4)

    // Finder uses black filenames over custom backgrounds, even in dark mode.
    // Keep space for the .app extension and localized Applications names.
    g.setFillColor(rgb(0xd9dbd5))
    for (x, span) in [(appX, 96), (applicationsX, 126)] {
        let left = CGFloat(x - span / 2)
        let top = CGFloat(iconY + iconSize / 2 - 2)
        block(left + 3, top, CGFloat(span - 6), 30)
        block(left, top + 3, CGFloat(span), 24)
    }
    g.restoreGState()

    // Use an upright text matrix. The prompt and cursor are part of the artwork.
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(
            string: "drag Vibra to Applications",
            attributes: [
                .font: NSFont.monospacedSystemFont(ofSize: 14.6, weight: .medium),
                .kern: -0.65,
                .foregroundColor: NSColor(cgColor: chalk)!,
            ]
        ))
    let half = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil)) / 2
    let start = CGFloat(width / 2) - half
    g.textPosition = CGPoint(x: start, y: 43)
    CTLineDraw(line, g)
    g.setStrokeColor(chalk)
    g.setLineWidth(2.7)
    g.move(to: CGPoint(x: start - 15, y: 54))
    g.addLine(to: CGPoint(x: start - 10, y: 48.5))
    g.addLine(to: CGPoint(x: start - 15, y: 43))
    g.strokePath()
    g.setFillColor(chalk)
    block(start + 2 * half + 4, 41, 8, 15)
    return g.makeImage()!
}

let file = folder.appendingPathComponent("Snake.tiff")
let dest = CGImageDestinationCreateWithURL(file as CFURL, UTType.tiff.identifier as CFString, 2, nil)!
for scale in 1...2 {
    let properties: [CFString: Any] = [
        kCGImagePropertyDPIWidth: 72 * scale, kCGImagePropertyDPIHeight: 72 * scale,
        kCGImagePropertyTIFFDictionary: [kCGImagePropertyTIFFCompression: 5],
    ]
    CGImageDestinationAddImage(dest, artwork(scale: scale), properties as CFDictionary)
}
guard CGImageDestinationFinalize(dest) else {
    fatalError("Unable to write the installer background.")
}
let layout: [String: Any] = [
    "window_rect": [[240, 260], [width, height]],
    "icon_size": iconSize, "text_size": 13,
    "icon_locations": ["Vibra.app": [appX, iconY], "Applications": [applicationsX, iconY]],
]
try JSONSerialization.data(withJSONObject: layout, options: [.sortedKeys])
    .write(to: folder.appendingPathComponent("layout.json"), options: .atomic)
