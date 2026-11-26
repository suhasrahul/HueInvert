import SwiftUI

/// Shared lo-fi palette + reusable bits (matches the README art).
enum Lofi {
    static let night = Color(hex: 0x1A1230)
    static let cream = Color(hex: 0xFFF4E6)
    static let pink = Color(hex: 0xFF9CC2)
    static let hotPink = Color(hex: 0xFF7AC6)
    static let peach = Color(hex: 0xFFB36B)
    static let mint = Color(hex: 0x9CFFB0)
    static let lilac = Color(hex: 0xC4A7FF)
    static let ink = Color(hex: 0x15111F)
    static let dim = Color.white.opacity(0.62)

    static func mono(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight, design: .monospaced)
    }
}

extension Color {
    init(hex: UInt32, opacity: Double = 1) {
        self.init(.sRGB,
                  red: Double((hex >> 16) & 0xFF) / 255,
                  green: Double((hex >> 8) & 0xFF) / 255,
                  blue: Double(hex & 0xFF) / 255,
                  opacity: opacity)
    }
}

/// RGB triple with the same hue-preserving inversion the Metal shader uses.
struct RGB {
    var r: Double, g: Double, b: Double

    init(_ hex: UInt32) {
        r = Double((hex >> 16) & 0xFF) / 255
        g = Double((hex >> 8) & 0xFF) / 255
        b = Double(hex & 0xFF) / 255
    }

    var hueInverted: RGB {
        let k = 1 - max(r, g, b) - min(r, g, b)
        var c = self
        c.r = min(max(r + k, 0), 1); c.g = min(max(g + k, 0), 1); c.b = min(max(b + k, 0), 1)
        return c
    }

    var color: Color { Color(.sRGB, red: r, green: g, blue: b) }
}

// MARK: - Background: night sky, twinkling stars, striped sun, scrolling retro grid

struct LofiBackground: View {
    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30)) { timeline in
            let t = timeline.date.timeIntervalSinceReferenceDate
            Canvas { ctx, size in
                let horizon = size.height - 92

                // sky
                ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .linearGradient(
                    Gradient(colors: [Color(hex: 0x150E29), Color(hex: 0x2A1A4A), Color(hex: 0x5A2468), Color(hex: 0xB04F7C)]),
                    startPoint: .zero, endPoint: CGPoint(x: 0, y: horizon)))

                // stars
                var seed: UInt64 = 0xC0FFEE
                func rnd() -> Double {
                    seed = seed &* 6364136223846793005 &+ 1442695040888963407
                    return Double((seed >> 33) % 10_000) / 10_000
                }
                for _ in 0..<70 {
                    let p = CGPoint(x: rnd() * size.width, y: rnd() * horizon * 0.8)
                    let r = 0.5 + rnd() * 1.4
                    let twinkle = 0.35 + 0.65 * abs(sin(t * (0.4 + rnd()) + rnd() * 6))
                    ctx.fill(Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r)),
                             with: .color(Lofi.cream.opacity(twinkle)))
                }

                // striped sun sinking into the horizon
                let sunR: CGFloat = 92
                let sunC = CGPoint(x: size.width - 120, y: horizon + 18)
                var sun = ctx
                sun.clip(to: Path(CGRect(x: 0, y: 0, width: size.width, height: horizon)))
                sun.clip(to: Path(ellipseIn: CGRect(x: sunC.x - sunR, y: sunC.y - sunR, width: 2 * sunR, height: 2 * sunR)))
                sun.fill(Path(CGRect(x: sunC.x - sunR, y: sunC.y - sunR, width: 2 * sunR, height: 2 * sunR)),
                         with: .linearGradient(Gradient(colors: [Color(hex: 0xFFE29A), Color(hex: 0xFF8A8A), Color(hex: 0xD9488F)]),
                                               startPoint: CGPoint(x: 0, y: sunC.y - sunR), endPoint: CGPoint(x: 0, y: sunC.y)))
                var gap: CGFloat = 2, y = sunC.y - sunR * 0.45
                while y < sunC.y {
                    sun.fill(Path(CGRect(x: sunC.x - sunR, y: y, width: 2 * sunR, height: gap)), with: .color(Color(hex: 0xB04F7C)))
                    y += 13; gap += 1.6
                }

                // ground + scrolling perspective grid
                let ground = CGRect(x: 0, y: horizon, width: size.width, height: size.height - horizon)
                ctx.fill(Path(ground), with: .linearGradient(
                    Gradient(colors: [Color(hex: 0x2A1640), Color(hex: 0x0C0818)]),
                    startPoint: CGPoint(x: 0, y: horizon), endPoint: CGPoint(x: 0, y: size.height)))
                var grid = Path()
                let vp = CGPoint(x: size.width / 2, y: horizon)
                for i in -14...14 {
                    grid.move(to: vp)
                    grid.addLine(to: CGPoint(x: vp.x + CGFloat(i) * 110, y: size.height + 40))
                }
                let phase = CGFloat(t.truncatingRemainder(dividingBy: 1.6) / 1.6)
                for i in 0..<9 {
                    let k = (CGFloat(i) + phase) / 9
                    let gy = horizon + (size.height - horizon) * k * k
                    grid.move(to: CGPoint(x: 0, y: gy)); grid.addLine(to: CGPoint(x: size.width, y: gy))
                }
                var gctx = ctx
                gctx.clip(to: Path(ground))
                gctx.stroke(grid, with: .color(Lofi.hotPink.opacity(0.38)), lineWidth: 1)
                ctx.stroke(Path { p in p.move(to: CGPoint(x: 0, y: horizon)); p.addLine(to: CGPoint(x: size.width, y: horizon)) },
                           with: .color(Lofi.hotPink.opacity(0.6)), lineWidth: 1)

                // CRT scanlines
                var sy: CGFloat = 0
                while sy < size.height {
                    ctx.fill(Path(CGRect(x: 0, y: sy, width: size.width, height: 1)), with: .color(.black.opacity(0.07)))
                    sy += 4
                }
            }
        }
        .ignoresSafeArea()
    }
}

// MARK: - Small components

/// A macOS-style keycap.
struct Keycap: View {
    let label: String
    var wide = false

    var body: some View {
        Text(label)
            .font(Lofi.mono(17, .semibold))
            .foregroundStyle(Lofi.cream)
            .frame(minWidth: wide ? 74 : 44, minHeight: 44)
            .padding(.horizontal, 6)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(LinearGradient(colors: [Color(hex: 0x3A2A5C), Color(hex: 0x221838)], startPoint: .top, endPoint: .bottom))
                    .shadow(color: .black.opacity(0.5), radius: 0, x: 0, y: 3)
            )
            .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(.white.opacity(0.18)))
    }
}

/// Frosted glass card.
struct GlassCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(18)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(.white.opacity(0.12)))
    }
}

/// The three macOS traffic-light dots, for mock windows.
struct TrafficLights: View {
    var body: some View {
        HStack(spacing: 6) {
            Circle().fill(Color(hex: 0xFF5F57))
            Circle().fill(Color(hex: 0xFEBC2E))
            Circle().fill(Color(hex: 0x28C840))
        }
        .frame(height: 11)
    }
}
