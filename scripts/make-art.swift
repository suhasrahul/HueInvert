// Generates the app icon (Resources/AppIcon.icns) and README art (docs/*.png).
// Run: swift scripts/make-art.swift
import AppKit

let root = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")

func hex(_ v: UInt32, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat((v >> 16) & 0xFF) / 255, green: CGFloat((v >> 8) & 0xFF) / 255,
            blue: CGFloat(v & 0xFF) / 255, alpha: a)
}

func render(_ w: Int, _ h: Int, _ draw: (CGContext) -> Void) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    draw(NSGraphicsContext.current!.cgContext)
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

func save(_ rep: NSBitmapImageRep, _ path: String) {
    let url = root.appendingPathComponent(path)
    try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try! rep.representation(using: .png, properties: [:])!.write(to: url)
    print("wrote \(path)")
}

func linear(_ ctx: CGContext, _ colors: [NSColor], from: CGPoint, to: CGPoint) {
    let g = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
                       colors: colors.map(\.cgColor) as CFArray, locations: nil)!
    ctx.drawLinearGradient(g, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
}

func radial(_ ctx: CGContext, _ colors: [NSColor], at c: CGPoint, radius: CGFloat) {
    let g = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
                       colors: colors.map(\.cgColor) as CFArray, locations: nil)!
    ctx.drawRadialGradient(g, startCenter: c, startRadius: 0, endCenter: c, endRadius: radius, options: [])
}

/// Deterministic pseudo-random so the art is reproducible.
var seed: UInt64 = 0x5EED
func rnd() -> CGFloat {
    seed = seed &* 6364136223846793005 &+ 1442695040888963407
    return CGFloat((seed >> 33) % 10_000) / 10_000
}

func stars(_ ctx: CGContext, in rect: CGRect, count: Int, maxR: CGFloat) {
    for _ in 0..<count {
        let p = CGPoint(x: rect.minX + rnd() * rect.width, y: rect.minY + rnd() * rect.height)
        let r = 0.6 + rnd() * maxR
        ctx.setFillColor(hex(0xFFF4E0, 0.35 + rnd() * 0.6).cgColor)
        ctx.fillEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2))
    }
}

/// The mark: a full-spectrum hue ring around a disk that is half light, half dark,
/// with matching colour dots on each side -> "flip the light, keep the hue".
func drawMark(_ ctx: CGContext, center c: CGPoint, radius R: CGFloat) {
    // soft glow
    radial(ctx, [hex(0xFF8FB1, 0.35), hex(0xFF8FB1, 0)], at: c, radius: R * 1.45)

    // hue ring
    let ringW = R * 0.16
    let steps = 360
    for i in 0..<steps {
        let a0 = CGFloat(i) / CGFloat(steps) * 2 * .pi + .pi / 2
        let a1 = CGFloat(i + 1) / CGFloat(steps) * 2 * .pi + .pi / 2 + 0.01
        ctx.setFillColor(NSColor(hue: CGFloat(i) / CGFloat(steps), saturation: 0.62, brightness: 1, alpha: 1).cgColor)
        ctx.beginPath()
        ctx.addArc(center: c, radius: R, startAngle: a0, endAngle: a1, clockwise: false)
        ctx.addArc(center: c, radius: R - ringW, startAngle: a1, endAngle: a0, clockwise: true)
        ctx.closePath()
        ctx.fillPath()
    }

    // inner disk: a black & white yin-yang (light flips, the ring of hues stays)
    let r = R - ringW - R * 0.05
    let light = hex(0xF6EEE3).cgColor
    let dark = hex(0x15111F).cgColor
    func disk(_ x: CGFloat, _ y: CGFloat, _ rad: CGFloat, _ color: CGColor) {
        ctx.setFillColor(color)
        ctx.fillEllipse(in: CGRect(x: x - rad, y: y - rad, width: 2 * rad, height: 2 * rad))
    }
    ctx.saveGState()
    ctx.addEllipse(in: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
    ctx.clip()
    disk(c.x, c.y, r, dark)                                              // dark base
    ctx.setFillColor(light)
    ctx.fill(CGRect(x: c.x - r, y: c.y - r, width: r, height: 2 * r))    // light left half
    disk(c.x, c.y + r / 2, r / 2, light)                                 // upper lobe: light
    disk(c.x, c.y - r / 2, r / 2, dark)                                  // lower lobe: dark
    disk(c.x, c.y + r / 2, r * 0.15, dark)                               // dark eye in the light
    disk(c.x, c.y - r / 2, r * 0.15, light)                              // light eye in the dark
    ctx.restoreGState()
}

// MARK: - App icon

let icon = render(1024, 1024) { ctx in
    let body = CGRect(x: 100, y: 100, width: 824, height: 824)
    let shape = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)

    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: hex(0x000000, 0.45).cgColor)
    ctx.addPath(shape); ctx.setFillColor(hex(0x1A1230).cgColor); ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(shape); ctx.clip()
    linear(ctx, [hex(0x2E1E55), hex(0x1A1233), hex(0x0D0A1A)], from: CGPoint(x: 512, y: 924), to: CGPoint(x: 512, y: 100))
    radial(ctx, [hex(0xFF7A9C, 0.55), hex(0xFF7A9C, 0)], at: CGPoint(x: 260, y: 120), radius: 520)
    radial(ctx, [hex(0xFFB36B, 0.30), hex(0xFFB36B, 0)], at: CGPoint(x: 820, y: 140), radius: 380)
    stars(ctx, in: body.insetBy(dx: 30, dy: 30), count: 70, maxR: 2.6)
    drawMark(ctx, center: CGPoint(x: 512, y: 512), radius: 290)
    // subtle CRT scanlines
    ctx.setFillColor(hex(0x000000, 0.06).cgColor)
    var y: CGFloat = 100
    while y < 924 { ctx.fill(CGRect(x: 100, y: y, width: 824, height: 2)); y += 6 }
    ctx.restoreGState()

    ctx.addPath(shape); ctx.setStrokeColor(hex(0xFFFFFF, 0.10).cgColor); ctx.setLineWidth(3); ctx.strokePath()
}
save(icon, "docs/icon.png")

// .icns via iconutil
let iconset = root.appendingPathComponent("build/AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try! FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for mult in [1, 2] {
        let px = size * mult
        let rep = render(px, px) { ctx in
            ctx.interpolationQuality = .high
            ctx.draw(icon.cgImage!, in: CGRect(x: 0, y: 0, width: px, height: px))
        }
        let name = mult == 1 ? "icon_\(size)x\(size).png" : "icon_\(size)x\(size)@2x.png"
        try! rep.representation(using: .png, properties: [:])!.write(to: iconset.appendingPathComponent(name))
    }
}
let p = Process()
p.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
p.arguments = ["-c", "icns", iconset.path, "-o", root.appendingPathComponent("Resources/AppIcon.icns").path]
try! p.run(); p.waitUntilExit()
print("wrote Resources/AppIcon.icns")

// MARK: - Banner (1280x640, also works as the GitHub social preview)

func text(_ s: String, _ font: NSFont, _ color: NSColor, at p: CGPoint, kern: CGFloat = 0) {
    NSAttributedString(string: s, attributes: [.font: font, .foregroundColor: color, .kern: kern]).draw(at: p)
}

let banner = render(1280, 640) { ctx in
    let W: CGFloat = 1280, H: CGFloat = 640
    let sky = [hex(0x241845), hex(0x3A1F5C), hex(0x7A2E6E), hex(0xE0697A), hex(0xF7A66B)]
    linear(ctx, sky, from: CGPoint(x: 0, y: H), to: CGPoint(x: 0, y: 0))
    seed = 0xB4A2
    stars(ctx, in: CGRect(x: 0, y: H * 0.6, width: W, height: H * 0.4), count: 70, maxR: 1.8)

    // retro striped sun on the horizon
    let sunC = CGPoint(x: 1095, y: 150), sunR: CGFloat = 170
    ctx.saveGState()
    ctx.addEllipse(in: CGRect(x: sunC.x - sunR, y: sunC.y - sunR, width: 2 * sunR, height: 2 * sunR))
    ctx.clip()
    linear(ctx, [hex(0xFFE29A), hex(0xFF8A8A), hex(0xD9488F)], from: CGPoint(x: 0, y: sunC.y + sunR), to: CGPoint(x: 0, y: sunC.y - sunR))
    var gap: CGFloat = 3, y = sunC.y + sunR * 0.62
    while y > sunC.y - sunR {
        ctx.saveGState()
        ctx.clip(to: CGRect(x: sunC.x - sunR, y: y, width: 2 * sunR, height: gap))
        linear(ctx, sky, from: CGPoint(x: 0, y: H), to: CGPoint(x: 0, y: 0))
        ctx.restoreGState()
        y -= 22; gap += 2.4
    }
    ctx.restoreGState()

    // ground + perspective grid
    ctx.saveGState()
    ctx.clip(to: CGRect(x: 0, y: 0, width: W, height: 150))
    linear(ctx, [hex(0x2A1640), hex(0x0C0818)], from: CGPoint(x: 0, y: 150), to: CGPoint(x: 0, y: 0))
    ctx.setStrokeColor(hex(0xFF7AC6, 0.35).cgColor); ctx.setLineWidth(1.5)
    let vp = CGPoint(x: W / 2, y: 150)
    for i in -16...16 {
        ctx.move(to: vp); ctx.addLine(to: CGPoint(x: vp.x + CGFloat(i) * 140, y: -40))
    }
    var gy: CGFloat = 150, step: CGFloat = 6
    while gy > 0 { ctx.move(to: CGPoint(x: 0, y: gy)); ctx.addLine(to: CGPoint(x: W, y: gy)); gy -= step; step *= 1.35 }
    ctx.strokePath()
    ctx.restoreGState()

    // icon + text
    ctx.interpolationQuality = .high
    ctx.draw(icon.cgImage!, in: CGRect(x: 70, y: 250, width: 300, height: 300))
    text("HueInvert", NSFont.monospacedSystemFont(ofSize: 92, weight: .bold), hex(0xFFF4E6), at: CGPoint(x: 380, y: 410), kern: -2)
    text("flip the light. keep the colour.", NSFont.monospacedSystemFont(ofSize: 30, weight: .regular), hex(0xFFD7E4), at: CGPoint(x: 386, y: 360))
    text("// lo-fi dark mode for any macOS window  ·  option + shift + I", NSFont.monospacedSystemFont(ofSize: 22, weight: .regular), hex(0xFFFFFF, 0.65), at: CGPoint(x: 386, y: 318))

    // scanlines
    ctx.setFillColor(hex(0x000000, 0.07).cgColor)
    var sy: CGFloat = 0
    while sy < H { ctx.fill(CGRect(x: 0, y: sy, width: W, height: 2)); sy += 5 }
}
save(banner, "docs/banner.png")

// MARK: - Before/after strip showing the colour maths

let swatches = render(1280, 260) { ctx in
    linear(ctx, [hex(0x1A1230), hex(0x0D0A1A)], from: CGPoint(x: 0, y: 260), to: CGPoint(x: 0, y: 0))
    let colors: [(String, NSColor)] = [
        ("white", hex(0xFFFFFF)), ("paper", hex(0xF4EFE6)), ("red", hex(0xE5484D)),
        ("link", hex(0x2F6FEB)), ("leaf", hex(0x30A46C)), ("amber", hex(0xF5A524)), ("ink", hex(0x1C1C1C)),
    ]
    func trueInvert(_ c: NSColor) -> NSColor {
        let c = c.usingColorSpace(.sRGB)!
        let r = c.redComponent, g = c.greenComponent, b = c.blueComponent
        let k = 1 - max(r, g, b) - min(r, g, b)
        return NSColor(srgbRed: min(max(r + k, 0), 1), green: min(max(g + k, 0), 1), blue: min(max(b + k, 0), 1), alpha: 1)
    }
    func classicInvert(_ c: NSColor) -> NSColor {
        let c = c.usingColorSpace(.sRGB)!
        return NSColor(srgbRed: 1 - c.redComponent, green: 1 - c.greenComponent, blue: 1 - c.blueComponent, alpha: 1)
    }
    let label = NSFont.monospacedSystemFont(ofSize: 15, weight: .medium)
    let rows: [(String, (NSColor) -> NSColor)] = [("original", { $0 }), ("classic invert", classicInvert), ("HueInvert", trueInvert)]
    for (ri, row) in rows.enumerated() {
        let y = CGFloat(185 - ri * 75)
        text(row.0, label, ri == 2 ? hex(0xFF9CC2) : hex(0xFFFFFF, 0.7), at: CGPoint(x: 40, y: y + 18))
        for (ci, sw) in colors.enumerated() {
            let rect = CGRect(x: 220 + CGFloat(ci) * 148, y: y, width: 132, height: 56)
            ctx.setFillColor(row.1(sw.1).cgColor)
            ctx.addPath(CGPath(roundedRect: rect, cornerWidth: 12, cornerHeight: 12, transform: nil)); ctx.fillPath()
            ctx.setStrokeColor(hex(0xFFFFFF, 0.12).cgColor)
            ctx.addPath(CGPath(roundedRect: rect, cornerWidth: 12, cornerHeight: 12, transform: nil)); ctx.strokePath()
        }
    }
}
save(swatches, "docs/swatches.png")
