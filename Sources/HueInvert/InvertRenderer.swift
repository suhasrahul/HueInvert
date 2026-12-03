import AppKit
import Metal
import QuartzCore

/// Hue-preserving inversion: flips HSL lightness while keeping hue and saturation.
///   rgb' = rgb + (1 - max(rgb) - min(rgb))
/// White <-> black, greys mirror, and a red stays red (unlike a plain 1 - rgb invert).
///
/// "Keep pictures original": the `classify` kernel analyses 4×4-pixel cells, PictureFinder
/// turns that into up to 16 picture rectangles, and the fragment shader leaves pixels inside
/// them untouched. (Same shaders as windows/src/gpu.rs, in MSL.)
private let shaderSource = """
#include <metal_stdlib>
using namespace metal;

struct VOut { float4 pos [[position]]; float2 uv; float2 local; };
// crop = (u0, v0, du, dv); opts.x = strength, opts.y = rect count;
// rects = pictures to keep, (x0, y0, x1, y1) in content-relative 0..1
struct Params { float4 crop; float4 opts; float4 rects[16]; };

vertex VOut vmain(uint vid [[vertex_id]], constant Params& p [[buffer(0)]]) {
    const float2 pos[4] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, 1) };
    const float2 uv[4]  = { float2(0, 1),   float2(1, 1),  float2(0, 0),  float2(1, 0) };
    VOut o;
    o.pos = float4(pos[vid], 0, 1);
    o.uv = p.crop.xy + uv[vid] * p.crop.zw;
    o.local = uv[vid];
    return o;
}

fragment float4 fmain(VOut in [[stage_in]],
                      texture2d<float> tex [[texture(0)]],
                      constant Params& p [[buffer(0)]]) {
    constexpr sampler s(filter::linear, address::clamp_to_edge);
    float4 c = tex.sample(s, in.uv);
    uint n = uint(p.opts.y);
    for (uint k = 0; k < n; k++) {
        float4 r = p.rects[k];
        if (all(in.local >= r.xy) && all(in.local < r.zw)) { return c; }   // picture: keep as is
    }
    if (c.a <= 0.0) { return float4(0); }
    float3 rgb = c.rgb / c.a;                                  // un-premultiply
    float mx = max(rgb.r, max(rgb.g, rgb.b));
    float mn = min(rgb.r, min(rgb.g, rgb.b));
    float3 inv = clamp(rgb + (1.0 - mx - mn), 0.0, 1.0);
    rgb = mix(rgb, inv, p.opts.x);
    return float4(rgb * c.a, c.a);                             // re-premultiply
}

// ---- picture detection ----------------------------------------------------------------
// Output (n = cells): [class uint × n][vertical edges 4×u8 × n][horizontal edges 4×u8 × n]
struct CParams { uint2 origin; uint2 cells; uint2 size; uint2 pad; };

static float3 px(texture2d<float, access::read> t, constant CParams& p, int2 q) {
    q = clamp(q, int2(0), int2(p.size) - 1);
    float4 c = t.read(uint2(q) + p.origin);
    return c.a > 0.0 ? c.rgb / c.a : float3(0);
}
static float lum(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
static float cdiff(float3 a, float3 b) { float3 d = abs(a - b); return max(d.r, max(d.g, d.b)); }

kernel void classify(texture2d<float, access::read> t [[texture(0)]],
                     device uint* out [[buffer(0)]],
                     constant CParams& p [[buffer(1)]],
                     uint2 id [[thread_position_in_grid]]) {
    if (id.x >= p.cells.x || id.y >= p.cells.y) return;
    int2 base = int2(id) * 4;

    // pass 1 over the 8×8 neighbourhood: luminance range + its darkest / brightest colours
    float lmin = 2.0, lmax = -1.0, lsum = 0.0;
    float3 cmin = 0, cmax = 0;
    for (int i = 0; i < 64; i++) {
        float3 c = px(t, p, base + int2(i & 7, i >> 3));
        float l = lum(c);
        lsum += l;
        if (l < lmin) { lmin = l; cmin = c; }
        if (l > lmax) { lmax = l; cmax = c; }
    }

    // 0 flat bright, 1 flat dark, 2 text / crisp UI, 3 photo-like, 4 mixed
    uint cls;
    float contrast = lmax - lmin;
    if (contrast < 0.06) {
        cls = (lsum / 64.0 < 0.35) ? 1 : 0;
    } else {
        // Text is two colours plus anti-aliasing between them: pixels sit near the extremes
        // and on the line between them. Photos have mid-tones and colours off that line.
        float3 axis = cmax - cmin;
        float len2 = max(dot(axis, axis), 1e-5);
        uint ext = 0, off = 0;
        for (int j = 0; j < 64; j++) {
            float3 c = px(t, p, base + int2(j & 7, j >> 3));
            float l = lum(c);
            if (abs(l - lmin) < 0.15 * contrast || abs(l - lmax) < 0.15 * contrast) ext++;
            float tt = saturate(dot(c - cmin, axis) / len2);
            if (length(c - (cmin + tt * axis)) > 0.1) off++;
        }
        float e = ext / 64.0, o = off / 64.0;
        if (e >= 0.6 && o < 0.15) cls = 2;
        else if (e < 0.5 && (o > 0.15 || e < 0.35)) cls = 3;
        else cls = 4;
    }

    // edge strength along this cell's 4 pixel columns / rows (for pixel-exact borders)
    uint ev = 0, eh = 0;
    for (int k = 0; k < 4; k++) {
        float sv = 0, sh = 0;
        for (int r = 0; r < 4; r++) {
            sv += cdiff(px(t, p, base + int2(k, r)), px(t, p, base + int2(k - 1, r)));
            sh += cdiff(px(t, p, base + int2(r, k)), px(t, p, base + int2(r, k - 1)));
        }
        ev |= min(255u, uint(sv * 63.75)) << (8 * k);
        eh |= min(255u, uint(sh * 63.75)) << (8 * k);
    }

    uint n = p.cells.x * p.cells.y;
    uint idx = id.y * p.cells.x + id.x;
    out[idx] = cls;
    out[n + idx] = ev;
    out[2 * n + id.x * p.cells.y + id.y] = eh;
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
    private let classifier: MTLComputePipelineState?

    private struct Params {
        var crop: SIMD4<Float>
        var opts: SIMD4<Float>
        var rects: (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                    SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                    SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>,
                    SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)
    }

    private struct ClassifyParams {
        var origin: SIMD2<UInt32>
        var cells: SIMD2<UInt32>
        var size: SIMD2<UInt32>
        var pad: SIMD2<UInt32> = .zero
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
        classifier = library.makeFunction(name: "classify").flatMap { try? device.makeComputePipelineState(function: $0) }
    }

    /// Finds picture rectangles inside `crop` (normalized texture coords) of `texture`.
    /// Blocks briefly on the GPU; called on the session's render queue.
    func findPictures(in texture: MTLTexture, crop: CGRect, finder: PictureFinder) -> [SIMD4<Float>] {
        guard let classifier else { return [] }
        let texW = texture.width, texH = texture.height
        let x0 = Int((crop.minX * CGFloat(texW)).rounded()), y0 = Int((crop.minY * CGFloat(texH)).rounded())
        let pixW = min(Int((crop.width * CGFloat(texW)).rounded()), texW - x0)
        let pixH = min(Int((crop.height * CGFloat(texH)).rounded()), texH - y0)
        let cw = pixW / PictureFinder.cell, ch = pixH / PictureFinder.cell
        guard cw >= 16, ch >= 16 else { return [] }

        let bytes = cw * ch * 12
        if finder.buffer == nil || finder.bufferCells != (cw, ch) {
            finder.buffer = device.makeBuffer(length: bytes, options: .storageModeShared)
            finder.bufferCells = (cw, ch)
        }
        guard let buffer = finder.buffer,
              let cmd = queue.makeCommandBuffer(),
              let enc = cmd.makeComputeCommandEncoder() else { return [] }

        var params = ClassifyParams(origin: SIMD2(UInt32(x0), UInt32(y0)),
                                    cells: SIMD2(UInt32(cw), UInt32(ch)),
                                    size: SIMD2(UInt32(pixW), UInt32(pixH)))
        enc.setComputePipelineState(classifier)
        enc.setTexture(texture, index: 0)
        enc.setBuffer(buffer, offset: 0, index: 0)
        enc.setBytes(&params, length: MemoryLayout<ClassifyParams>.stride, index: 1)
        enc.dispatchThreadgroups(MTLSize(width: (cw + 7) / 8, height: (ch + 7) / 8, depth: 1),
                                 threadsPerThreadgroup: MTLSize(width: 8, height: 8, depth: 1))
        enc.endEncoding()
        cmd.commit()
        cmd.waitUntilCompleted()
        guard cmd.status == .completed else { return [] }

        return finder.update(data: buffer.contents(), w: cw, h: ch, pixW: pixW, pixH: pixH)
    }

    /// Draws `surface` (BGRA) inverted into `layer`. `crop` is in normalized texture coordinates.
    /// With a `pictures` finder, photos and video inside the window stay un-inverted.
    func render(surface: IOSurfaceRef, crop: CGRect, strength: Float, pictures: PictureFinder?,
                into layer: CAMetalLayer) {
        let texDesc = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm,
            width: IOSurfaceGetWidth(surface),
            height: IOSurfaceGetHeight(surface),
            mipmapped: false)
        texDesc.usage = .shaderRead
        guard let texture = device.makeTexture(descriptor: texDesc, iosurface: surface, plane: 0) else { return }

        // Keep the captured surface alive until the GPU is done reading it.
        IOSurfaceIncrementUseCount(surface)
        var keep: [SIMD4<Float>] = []
        if let pictures {
            keep = findPictures(in: texture, crop: crop, finder: pictures)
        }

        guard let drawable = layer.nextDrawable(),
              let cmd = queue.makeCommandBuffer() else {
            IOSurfaceDecrementUseCount(surface)
            return
        }

        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = drawable.texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store

        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else {
            IOSurfaceDecrementUseCount(surface)
            return
        }
        let zero = SIMD4<Float>(repeating: 0)
        var params = Params(
            crop: SIMD4(Float(crop.minX), Float(crop.minY), Float(crop.width), Float(crop.height)),
            opts: SIMD4(strength, Float(min(keep.count, PictureFinder.maxRects)), 0, 0),
            rects: (zero, zero, zero, zero, zero, zero, zero, zero,
                    zero, zero, zero, zero, zero, zero, zero, zero))
        withUnsafeMutableBytes(of: &params.rects) { raw in
            let slots = raw.bindMemory(to: SIMD4<Float>.self)
            for (i, r) in keep.prefix(PictureFinder.maxRects).enumerated() { slots[i] = r }
        }
        enc.setRenderPipelineState(pipeline)
        enc.setVertexBytes(&params, length: MemoryLayout<Params>.stride, index: 0)
        enc.setFragmentBytes(&params, length: MemoryLayout<Params>.stride, index: 0)
        enc.setFragmentTexture(texture, index: 0)
        enc.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
        enc.endEncoding()

        cmd.addCompletedHandler { _ in IOSurfaceDecrementUseCount(surface) }
        cmd.present(drawable)
        cmd.commit()
    }
}
