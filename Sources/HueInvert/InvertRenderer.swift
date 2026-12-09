import AppKit
import Metal
import QuartzCore

/// Hue-preserving inversion: flips HSL lightness while keeping hue and saturation.
///   rgb' = rgb + (1 - max(rgb) - min(rgb))
/// White <-> black, greys mirror, and a red stays red (unlike a plain 1 - rgb invert).
private let shaderSource = """
#include <metal_stdlib>
using namespace metal;

struct VOut { float4 pos [[position]]; float2 uv; };
struct Params { float4 crop; float4 opts; };   // crop = (u0, v0, du, dv); opts.x = strength

vertex VOut vmain(uint vid [[vertex_id]], constant Params& p [[buffer(0)]]) {
    const float2 pos[4] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, 1) };
    const float2 uv[4]  = { float2(0, 1),   float2(1, 1),  float2(0, 0),  float2(1, 0) };
    VOut o;
    o.pos = float4(pos[vid], 0, 1);
    o.uv = p.crop.xy + uv[vid] * p.crop.zw;
    return o;
}

fragment float4 fmain(VOut in [[stage_in]],
                      texture2d<float> tex [[texture(0)]],
                      constant Params& p [[buffer(0)]]) {
    constexpr sampler s(filter::linear, address::clamp_to_edge);
    float4 c = tex.sample(s, in.uv);
    if (c.a <= 0.0) { return float4(0); }
    float3 rgb = c.rgb / c.a;                                  // un-premultiply
    float mx = max(rgb.r, max(rgb.g, rgb.b));
    float mn = min(rgb.r, min(rgb.g, rgb.b));
    float3 inv = clamp(rgb + (1.0 - mx - mn), 0.0, 1.0);
    rgb = mix(rgb, inv, p.opts.x);
    return float4(rgb * c.a, c.a);                             // re-premultiply
}
"""

final class InvertRenderer {
    static let shared: InvertRenderer? = {
        do { return try InvertRenderer() } catch {
            NSLog("HueInvert: Metal setup failed: \(error)")
            return nil
        }
    }()

    let device: MTLDevice
    private let queue: MTLCommandQueue
    private let pipeline: MTLRenderPipelineState

    private struct Params {
        var crop: SIMD4<Float>
        var opts: SIMD4<Float>
    }

    private init() throws {
        guard let device = MTLCreateSystemDefaultDevice(),
              let queue = device.makeCommandQueue() else {
            throw NSError(domain: "HueInvert", code: 1,
                          userInfo: [NSLocalizedDescriptionKey: "No Metal device"])
        }
        self.device = device
        self.queue = queue
        let library = try device.makeLibrary(source: shaderSource, options: nil)
        let desc = MTLRenderPipelineDescriptor()
        desc.vertexFunction = library.makeFunction(name: "vmain")
        desc.fragmentFunction = library.makeFunction(name: "fmain")
        desc.colorAttachments[0].pixelFormat = .bgra8Unorm
        pipeline = try device.makeRenderPipelineState(descriptor: desc)
    }

    /// Draws `surface` (BGRA) inverted into `layer`. `crop` is in normalized texture coordinates.
    /// `done` runs exactly once, when the GPU has finished or the frame was skipped.
    func render(surface: IOSurfaceRef, crop: CGRect, strength: Float, into layer: CAMetalLayer,
                done: @escaping () -> Void = {}) {
        let texDesc = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm,
            width: IOSurfaceGetWidth(surface),
            height: IOSurfaceGetHeight(surface),
            mipmapped: false)
        texDesc.usage = .shaderRead
        guard layer.drawableSize.width >= 1, layer.drawableSize.height >= 1,   // not sized yet
              let texture = device.makeTexture(descriptor: texDesc, iosurface: surface, plane: 0),
              let drawable = layer.nextDrawable(),
              let cmd = queue.makeCommandBuffer() else { done(); return }

        encode(texture: texture, crop: crop, strength: strength, into: drawable.texture, cmd: cmd)

        // Keep the captured surface alive until the GPU is done reading it.
        IOSurfaceIncrementUseCount(surface)
        cmd.addCompletedHandler { _ in
            IOSurfaceDecrementUseCount(surface)
            done()
        }
        cmd.present(drawable)
        cmd.commit()
    }

    private func encode(texture: MTLTexture, crop: CGRect, strength: Float,
                        into target: MTLTexture, cmd: MTLCommandBuffer) {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store

        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return }
        var params = Params(
            crop: SIMD4(Float(crop.minX), Float(crop.minY), Float(crop.width), Float(crop.height)),
            opts: SIMD4(strength, 0, 0, 0))
        enc.setRenderPipelineState(pipeline)
        enc.setVertexBytes(&params, length: MemoryLayout<Params>.stride, index: 0)
        enc.setFragmentBytes(&params, length: MemoryLayout<Params>.stride, index: 0)
        enc.setFragmentTexture(texture, index: 0)
        enc.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
        enc.endEncoding()
    }

    /// Runs the shader on BGRA pixels and returns the result (used by the tests).
    func invert(bgra: [UInt8], width: Int, height: Int, strength: Float = 1) -> [UInt8]? {
        let desc = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        desc.usage = [.shaderRead, .renderTarget]
        desc.storageMode = .shared
        guard let src = device.makeTexture(descriptor: desc),
              let dst = device.makeTexture(descriptor: desc),
              let cmd = queue.makeCommandBuffer() else { return nil }
        let region = MTLRegionMake2D(0, 0, width, height)
        bgra.withUnsafeBytes { src.replace(region: region, mipmapLevel: 0, withBytes: $0.baseAddress!, bytesPerRow: width * 4) }
        encode(texture: src, crop: CGRect(x: 0, y: 0, width: 1, height: 1), strength: strength, into: dst, cmd: cmd)
        cmd.commit()
        cmd.waitUntilCompleted()
        var out = [UInt8](repeating: 0, count: width * height * 4)
        out.withUnsafeMutableBytes { dst.getBytes($0.baseAddress!, bytesPerRow: width * 4, from: region, mipmapLevel: 0) }
        return out
    }
}
