// Draws Minutely's icons: the 1024 px app icon (feed it to `npm run tauri icon`)
// and the 44 px (22 pt @2x) menu-bar icons.
//
//   swift app/scripts/draw-icons.swift <out-dir>
//
// The mark is a bar waveform whose tops trace an M, in the paper look's two
// colours (milestone 8): ink, with the two legs of the M in oxblood,
// on a tile of ruled paper.

import AppKit

// The tokens in app/src/styles.css.
let paper = NSColor(srgbRed: 0xFB / 255.0, green: 0xF8 / 255.0, blue: 0xF1 / 255.0, alpha: 1)
let ink = NSColor(srgbRed: 0x1E / 255.0, green: 0x3B / 255.0, blue: 0x2F / 255.0, alpha: 1)
let oxblood = NSColor(srgbRed: 0x8C / 255.0, green: 0x2F / 255.0, blue: 0x25 / 255.0, alpha: 1)
let lined = NSColor(srgbRed: 0xE9 / 255.0, green: 0xE0 / 255.0, blue: 0xCE / 255.0, alpha: 1)
let tileBorder = NSColor(srgbRed: 0xE4 / 255.0, green: 0xDB / 255.0, blue: 0xC9 / 255.0, alpha: 1)
// Recording in the menu bar: oxblood, lifted so it reads on a light or dark menu bar.
let red = NSColor(srgbRed: 0xC2 / 255.0, green: 0x48 / 255.0, blue: 0x3B / 255.0, alpha: 1)
let orange = NSColor(srgbRed: 0xF5 / 255.0, green: 0x9E / 255.0, blue: 0x0B / 255.0, alpha: 1)
let grey = NSColor(srgbRed: 0x8A / 255.0, green: 0x8A / 255.0, blue: 0x8E / 255.0, alpha: 1)

let outDir = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")

/// Renders `size` px square, with a top-left origin in `units` so drawings match the SVG drafts.
func render(_ name: String, size: Int, units: CGFloat, draw: (CGContext) -> Void) {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    let ns = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ns
    let cg = ns.cgContext
    cg.translateBy(x: 0, y: CGFloat(size))
    cg.scaleBy(x: CGFloat(size) / units, y: -CGFloat(size) / units)
    draw(cg)
    NSGraphicsContext.restoreGraphicsState()
    let data = rep.representation(using: .png, properties: [:])!
    try! data.write(to: outDir.appendingPathComponent(name))
}

func bar(_ cg: CGContext, x: CGFloat, height: CGFloat, width: CGFloat, centreY: CGFloat, color: NSColor) {
    let rect = CGRect(x: x - width / 2, y: centreY - height / 2, width: width, height: height)
    cg.setFillColor(color.cgColor)
    cg.addPath(CGPath(roundedRect: rect, cornerWidth: width / 2, cornerHeight: width / 2, transform: nil))
    cg.fillPath()
}

// MARK: App icon (100-unit tile inside Apple's 1024 grid: an 824 px tile, 100 px margin).

render("icon-1024.png", size: 1024, units: 1024) { cg in
    let tile = CGRect(x: 100, y: 100, width: 824, height: 824)
    let path = CGPath(roundedRect: tile, cornerWidth: 185, cornerHeight: 185, transform: nil)
    cg.saveGState()
    cg.setShadow(offset: CGSize(width: 0, height: 10), blur: 28, color: NSColor.black.withAlphaComponent(0.22).cgColor)
    cg.setFillColor(paper.cgColor)
    cg.addPath(path)
    cg.fillPath()
    cg.restoreGState()
    // Ruled lines, as on the vocabulary box, clipped to the tile.
    cg.saveGState()
    cg.addPath(path)
    cg.clip()
    cg.setFillColor(lined.cgColor)
    var y = tile.minY + 103
    while y < tile.maxY {
        cg.fill(CGRect(x: tile.minX, y: y, width: tile.width, height: 5))
        y += 103
    }
    cg.restoreGState()
    cg.setStrokeColor(tileBorder.cgColor)
    cg.setLineWidth(4)
    cg.addPath(CGPath(roundedRect: tile.insetBy(dx: 2, dy: 2), cornerWidth: 183, cornerHeight: 183, transform: nil))
    cg.strokePath()

    let xs: [CGFloat] = [18, 26, 34, 42, 50, 58, 66, 74, 82]
    let hs: [CGFloat] = [14, 56, 46, 34, 24, 34, 46, 56, 14]
    let k = tile.width / 100
    for (i, (x, h)) in zip(xs, hs).enumerated() {
        bar(cg, x: tile.minX + x * k, height: h * k, width: 5.5 * k, centreY: tile.minY + 50 * k,
            color: (i == 1 || i == 7) ? oxblood : ink)
    }
}

// MARK: Menu-bar icons (22-unit glyph). Templates are black with alpha; macOS tints them.

let glyphX: [CGFloat] = [3, 5.6, 8.2, 10.8, 13.4, 16, 18.6]
let glyphH: [CGFloat] = [4, 15, 10, 6, 10, 15, 4]

// Full strength on the tall bars (the legs of the M), half on the rest.
func glyph(_ cg: CGContext, color: NSColor, otherAlpha: CGFloat = 0.5) {
    for (i, (x, h)) in zip(glyphX, glyphH).enumerated() {
        bar(cg, x: x, height: h, width: 1.6, centreY: 11,
            color: i % 2 == 1 ? color : color.withAlphaComponent(otherAlpha))
    }
}

/// Clears a gap around a bottom-right badge, then draws the badge in it.
func badge(_ cg: CGContext, _ shape: CGPath, gap: CGFloat = 1.3, fill: NSColor, detail: (CGContext) -> Void = { _ in }) {
    cg.saveGState()
    cg.setBlendMode(.clear)
    cg.addPath(shape)
    cg.setLineWidth(gap * 2)
    cg.setLineJoin(.round)
    cg.drawPath(using: .fillStroke)
    cg.restoreGState()
    cg.setFillColor(fill.cgColor)
    cg.addPath(shape)
    cg.fillPath()
    detail(cg)
}

let triangle: CGPath = {
    let p = CGMutablePath()
    p.move(to: CGPoint(x: 16.5, y: 11))
    p.addLine(to: CGPoint(x: 21.6, y: 20.6))
    p.addLine(to: CGPoint(x: 11.4, y: 20.6))
    p.closeSubpath()
    return p
}()

func warningBadge(_ cg: CGContext) {
    badge(cg, triangle, fill: orange) { cg in
        cg.setFillColor(NSColor.white.cgColor)
        cg.fill(CGRect(x: 15.85, y: 14, width: 1.3, height: 3.6))
        cg.fill(CGRect(x: 15.85, y: 18.3, width: 1.3, height: 1.3))
    }
}

render("tray.png", size: 44, units: 22) { cg in glyph(cg, color: .black) }

render("tray-processing.png", size: 44, units: 22) { cg in
    glyph(cg, color: .black)
    let pill = CGPath(roundedRect: CGRect(x: 11.2, y: 16.6, width: 10.4, height: 4.2),
                      cornerWidth: 2.1, cornerHeight: 2.1, transform: nil)
    badge(cg, pill, fill: .clear) { cg in
        cg.setFillColor(NSColor.black.cgColor)
        for x in [13.2, 16.4, 19.6] as [CGFloat] {
            cg.fillEllipse(in: CGRect(x: x - 1.1, y: 17.6, width: 2.2, height: 2.2))
        }
    }
}

render("tray-recording.png", size: 44, units: 22) { cg in glyph(cg, color: red, otherAlpha: 0.55) }

render("tray-recording-warning.png", size: 44, units: 22) { cg in
    glyph(cg, color: red, otherAlpha: 0.55)
    warningBadge(cg)
}

render("tray-warning.png", size: 44, units: 22) { cg in
    glyph(cg, color: grey)
    warningBadge(cg)
}
