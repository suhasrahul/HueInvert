import Metal
import Testing
@testable import HueInvert

@Suite("Hue-preserving invert")
struct InvertMathsTests {
    private func close(_ a: Double, _ b: Double, _ tol: Double = 1e-9) -> Bool { abs(a - b) <= tol }

    @Test func whiteAndBlackSwap() {
        let w = RGB(0xFFFFFF).hueInverted, k = RGB(0x000000).hueInverted
        #expect(close(w.r, 0) && close(w.g, 0) && close(w.b, 0))
        #expect(close(k.r, 1) && close(k.g, 1) && close(k.b, 1))
    }

    @Test func greysMirror() {
        let g = RGB(0x404040).hueInverted
        #expect(close(g.r, 1 - 0x40 / 255.0))
        #expect(close(g.r, g.g) && close(g.g, g.b))
    }

    @Test func redStaysRed() {
        let r = RGB(0xE5484D).hueInverted
        #expect(r.r > r.g && r.r > r.b)          // still red, not teal
        let plain = (1 - 0xE5 / 255.0)           // a plain invert would make red the weakest channel
        #expect(r.r > plain)
    }

    @Test func invertingTwiceGivesTheOriginal() {
        for hex: UInt32 in [0x2F6FEB, 0x30A46C, 0xF5A524, 0xFBF8F3, 0x1C1C1C, 0x7F3366] {
            let c = RGB(hex), back = c.hueInverted.hueInverted
            #expect(close(c.r, back.r) && close(c.g, back.g) && close(c.b, back.b), "0x\(String(hex, radix: 16))")
        }
    }
}

/// Skipped on machines without a GPU (some CI runners).
@Suite("Metal shader", .enabled(if: MTLCreateSystemDefaultDevice() != nil))
struct ShaderTests {
    /// BGRA bytes for an opaque colour.
    private func bgra(_ hex: UInt32) -> [UInt8] {
        [UInt8(hex & 0xFF), UInt8((hex >> 8) & 0xFF), UInt8((hex >> 16) & 0xFF), 255]
    }

    @Test func gpuMatchesTheCpuMaths() throws {
        let renderer = try #require(InvertRenderer.shared, "no Metal device")
        let colours: [UInt32] = [0xFFFFFF, 0x000000, 0x808080, 0xE5484D, 0x2F6FEB, 0x30A46C, 0xF5A524, 0xFBF8F3]
        // One pixel per colour in a row; nearest-neighbour sampling hits each pixel's centre.
        let input = colours.flatMap(bgra)
        let out = try #require(renderer.invert(bgra: input, width: colours.count, height: 1))
        for (i, hex) in colours.enumerated() {
            let want = RGB(hex).hueInverted
            let b = Double(out[i * 4]) / 255, g = Double(out[i * 4 + 1]) / 255, r = Double(out[i * 4 + 2]) / 255
            let tol = 1.5 / 255
            #expect(abs(r - want.r) <= tol && abs(g - want.g) <= tol && abs(b - want.b) <= tol,
                    "0x\(String(hex, radix: 16)) → r\(r) g\(g) b\(b)")
            #expect(out[i * 4 + 3] == 255)
        }
    }

    @Test func transparentPixelsStayTransparent() throws {
        let renderer = try #require(InvertRenderer.shared, "no Metal device")
        let out = try #require(renderer.invert(bgra: [255, 255, 255, 0], width: 1, height: 1))
        #expect(out == [0, 0, 0, 0])
    }

    @Test func strengthZeroLeavesPixelsAlone() throws {
        let renderer = try #require(InvertRenderer.shared, "no Metal device")
        let input = bgra(0x2F6FEB)
        let out = try #require(renderer.invert(bgra: input, width: 1, height: 1, strength: 0))
        #expect(zip(out, input).allSatisfy { abs(Int($0) - Int($1)) <= 1 })
    }
}
