import Foundation
import Metal
import simd

/// "Keep pictures original": finds photo / video rectangles in a captured window so the
/// shader can leave them un-inverted while everything else flips.
///
/// The GPU (`classify` kernel in InvertRenderer.swift) splits the window into 4×4-pixel
/// cells, classifies each from an 8×8 neighbourhood and measures edge strength along every
/// pixel column / row. This class does the cheap, branchy part on the CPU:
///
///   1. group photo-like cells into connected regions (small dilation bridges gaps),
///   2. keep regions that are big, dense with photo cells and nearly free of text,
///   3. snap each rectangle's sides to the strongest straight edge nearby (pixel accurate),
///   4. keep rectangles alive for a moment through dark / flat video frames (no flashing).
///
/// Same algorithm as `windows/src/pictures.rs` (which has unit tests). One instance per
/// inverted window; used only on that window's render queue.
final class PictureFinder {
    static let cell = 4
    static let maxRects = 16

    // Cell classes written by the GPU.
    static let flatBright: UInt8 = 0
    static let flatDark: UInt8 = 1
    static let text: UInt8 = 2
    static let photo: UInt8 = 3

    private static let minCells = 16          // 64 px: icons and emoji just invert
    private static let dilate = 2             // bridge 8 px gaps inside a picture
    private static let minPhotoDensity: Float = 0.3
    private static let maxText: Float = 0.12
    private static let keepMaxText: Float = 0.1
    private static let keepMaxBright: Float = 0.3
    private static let ttlFrames = 45
    private static let edgeSearch = 6
    private static let edgeMin = 24           // mean edge value per cell along a side
    private static let edgeCell: UInt8 = 16   // per-cell edge value: this cell is on the border line

    struct Rect: Equatable {
        var x0, y0, x1, y1: Int   // pixels, max exclusive

        var area: Int { max(0, x1 - x0) * max(0, y1 - y0) }

        func iou(_ o: Rect) -> Float {
            let ix = max(0, min(x1, o.x1) - max(x0, o.x0))
            let iy = max(0, min(y1, o.y1) - max(y0, o.y0))
            let inter = ix * iy
            let union = area + o.area - inter
            return union <= 0 ? 0 : Float(inter) / Float(union)
        }
    }

    private struct Tracked { var rect: Rect; var ttl: Int }

    /// GPU output buffer, reused while the window keeps its size.
    var buffer: MTLBuffer?
    var bufferCells = (w: 0, h: 0)

    private var tracked: [Tracked] = []
    private var size = (w: 0, h: 0)
    private var iPhoto: [UInt32] = [], iText: [UInt32] = [], iBright: [UInt32] = []
    private var visited: [Bool] = []
    private var stack: [Int] = []
    private var cls: [UInt8] = []

    /// `data` layout (n = w*h cells): [class as UInt32 × n][vertical edges, h rows × 4w bytes]
    /// [horizontal edges, w rows × 4h bytes]. Returns rects normalised to the content size.
    func update(data: UnsafeRawPointer, w: Int, h: Int, pixW: Int, pixH: Int) -> [SIMD4<Float>] {
        guard w > 0, h > 0 else { tracked.removeAll(); return [] }
        if w != size.w || h != size.h {
            tracked.removeAll()          // resized: old positions mean nothing
            size = (w, h)
        }
        let n = w * h
        let words = data.assumingMemoryBound(to: UInt32.self)
        cls.removeAll(keepingCapacity: true)
        cls.reserveCapacity(n)
        for i in 0..<n { cls.append(UInt8(truncatingIfNeeded: words[i])) }
        let ev = data.advanced(by: n * 4).assumingMemoryBound(to: UInt8.self)
        let eh = data.advanced(by: n * 8).assumingMemoryBound(to: UInt8.self)

        integral(&iPhoto, w, h, Self.photo)
        integral(&iText, w, h, Self.text)
        integral(&iBright, w, h, Self.flatBright)

        let fresh = findRegions(w: w, h: h, ev: ev, eh: eh, pixW: pixW, pixH: pixH)

        // Temporal: new rects win; unmatched old ones survive a while if their area still
        // looks like a picture (e.g. a dark scene in a video) rather than text / page.
        var next = fresh.map { Tracked(rect: $0, ttl: Self.ttlFrames) }
        for old in tracked {
            if old.ttl == 0 || next.contains(where: { $0.rect.iou(old.rect) > 0.5 }) { continue }
            if stillPictureLike(old.rect, w: w, h: h) {
                next.append(Tracked(rect: old.rect, ttl: old.ttl - 1))
            }
        }
        next.sort { $0.rect.area > $1.rect.area }
        if next.count > Self.maxRects { next.removeLast(next.count - Self.maxRects) }
        tracked = next

        let pw = Float(pixW), ph = Float(pixH)
        return next.map {
            SIMD4(Float($0.rect.x0) / pw, Float($0.rect.y0) / ph, Float($0.rect.x1) / pw, Float($0.rect.y1) / ph)
        }
    }

    func reset() { tracked.removeAll() }

    // MARK: - Helpers

    /// Summed-area table of cells equal to `cls`, (w+1)×(h+1).
    private func integral(_ out: inout [UInt32], _ w: Int, _ h: Int, _ cls: UInt8) {
        let stride = w + 1
        out = [UInt32](repeating: 0, count: stride * (h + 1))
        self.cls.withUnsafeBufferPointer { c in
            out.withUnsafeMutableBufferPointer { o in
                for y in 0..<h {
                    var row: UInt32 = 0
                    for x in 0..<w {
                        if c[y * w + x] == cls { row += 1 }
                        o[(y + 1) * stride + x + 1] = o[y * stride + x + 1] + row
                    }
                }
            }
        }
    }

    /// Count in the inclusive cell rect.
    private func rectSum(_ ii: [UInt32], _ w: Int, _ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int) -> UInt32 {
        let s = w + 1
        return ii[(y1 + 1) * s + x1 + 1] &+ ii[y0 * s + x0] &- ii[y0 * s + x1 + 1] &- ii[(y1 + 1) * s + x0]
    }

    private func stillPictureLike(_ r: Rect, w: Int, h: Int) -> Bool {
        let x0 = min(max(r.x0, 0) / Self.cell, w - 1)
        let y0 = min(max(r.y0, 0) / Self.cell, h - 1)
        let x1 = min((max(r.x1, 1) - 1) / Self.cell, w - 1)
        let y1 = min((max(r.y1, 1) - 1) / Self.cell, h - 1)
        guard x1 >= x0, y1 >= y0 else { return false }
        let area = Float((x1 - x0 + 1) * (y1 - y0 + 1))
        let text = Float(rectSum(iText, w, x0, y0, x1, y1)) / area
        let bright = Float(rectSum(iBright, w, x0, y0, x1, y1)) / area
        return text <= Self.keepMaxText && bright <= Self.keepMaxBright
    }

    private func findRegions(w: Int, h: Int, ev: UnsafePointer<UInt8>, eh: UnsafePointer<UInt8>,
                             pixW: Int, pixH: Int) -> [Rect] {
        let d = Self.dilate
        let photoII = iPhoto
        func dilated(_ x: Int, _ y: Int) -> Bool {
            rectSum(photoII, w, max(0, x - d), max(0, y - d), min(x + d, w - 1), min(y + d, h - 1)) > 0
        }

        visited = [Bool](repeating: false, count: w * h)
        var rects: [Rect] = []

        for start in 0..<(w * h) where !visited[start] && dilated(start % w, start / w) {
            // flood fill one region of the dilated mask; bbox over real photo cells only
            var bx0 = Int.max, by0 = Int.max, bx1 = 0, by1 = 0
            visited[start] = true
            stack.removeAll(keepingCapacity: true)
            stack.append(start)
            while let i = stack.popLast() {
                let x = i % w, y = i / w
                if cls[i] == Self.photo {
                    bx0 = min(bx0, x); by0 = min(by0, y); bx1 = max(bx1, x); by1 = max(by1, y)
                }
                func visit(_ nx: Int, _ ny: Int) {
                    let j = ny * w + nx
                    if !visited[j] && dilated(nx, ny) { visited[j] = true; stack.append(j) }
                }
                if x > 0 { visit(x - 1, y) }
                if x + 1 < w { visit(x + 1, y) }
                if y > 0 { visit(x, y - 1) }
                if y + 1 < h { visit(x, y + 1) }
            }
            guard bx0 != Int.max else { continue }
            let bw = bx1 - bx0 + 1, bh = by1 - by0 + 1
            guard bw >= Self.minCells, bh >= Self.minCells else { continue }
            let area = Float(bw * bh)
            let photo = Float(rectSum(iPhoto, w, bx0, by0, bx1, by1)) / area
            let text = Float(rectSum(iText, w, bx0, by0, bx1, by1)) / area
            guard photo >= Self.minPhotoDensity, text <= Self.maxText else { continue }
            rects.append(refine(bx0, by0, bx1, by1, w: w, h: h, ev: ev, eh: eh, pixW: pixW, pixH: pixH))
        }
        return rects
    }

    /// Snaps a cell-aligned box to the real picture border, to the pixel.
    ///
    /// Each side first looks for the strongest straight edge within ±edgeSearch pixels. If
    /// there is none (the picture fades out: a smooth sky, a soft vignette), it walks outward
    /// up to half the picture's size to the first edge that is strong along the *whole* side,
    /// as long as no text lies in between. Otherwise the side stays where the cells put it.
    private func refine(_ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int, w: Int, h: Int,
                        ev: UnsafePointer<UInt8>, eh: UnsafePointer<UInt8>, pixW: Int, pixH: Int) -> Rect {
        let evW = 4 * w, ehW = 4 * h
        let limitX = min(pixW, evW), limitY = min(pixH, ehW)
        let rows = y1 - y0 + 1, cols = x1 - x0 + 1
        let textII = iText

        func vScore(_ xs: Int) -> Int { (y0...y1).reduce(0) { $0 + Int(ev[$1 * evW + xs]) } }
        func hScore(_ ys: Int) -> Int { (x0...x1).reduce(0) { $0 + Int(eh[$1 * ehW + ys]) } }
        func vCover(_ xs: Int) -> Int { (y0...y1).reduce(0) { $0 + (ev[$1 * evW + xs] >= Self.edgeCell ? 1 : 0) } }
        func hCover(_ ys: Int) -> Int { (x0...x1).reduce(0) { $0 + (eh[$1 * ehW + ys] >= Self.edgeCell ? 1 : 0) } }

        // No text in the cells between the box and a farther border.
        func textFree(_ cx0: Int, _ cy0: Int, _ cx1: Int, _ cy1: Int) -> Bool {
            let cx1 = min(cx1, w - 1), cy1 = min(cy1, h - 1)
            guard cx1 >= cx0, cy1 >= cy0 else { return true }
            let area = Float((cx1 - cx0 + 1) * (cy1 - cy0 + 1))
            return Float(rectSum(textII, w, cx0, cy0, cx1, cy1)) / area <= 0.05
        }
        // Cells whose 8 px window lies entirely past / before border pixel `s` (the ones that
        // straddle it see two colours and look like text, so they don't count).
        func after(_ s: Int) -> Int { (max(s, 0) + Self.cell - 1) / Self.cell }
        func before(_ s: Int) -> Int { max(s - 8, 0) / Self.cell }

        func local(_ base: Int, _ limit: Int, _ need: Int, _ score: (Int) -> Int) -> Int? {
            var best: Int?, bestScore = need - 1
            let lo = max(base - Self.edgeSearch, 1), hi = min(base + Self.edgeSearch, limit - 1)
            if lo <= hi {
                for s in lo...hi {
                    let sc = score(s)
                    if sc > bestScore { bestScore = sc; best = s }
                }
            }
            return best
        }
        func extend(_ base: Int, _ dir: Int, _ limit: Int, _ maxExt: Int, _ need: Int, _ len: Int,
                    _ score: (Int) -> Int, _ cover: (Int) -> Int, _ clearUntil: (Int) -> Bool) -> Int? {
            var s = base + dir * (Self.edgeSearch + 1)
            for _ in 0..<maxExt {
                if s < 1 || s > limit - 1 { return nil }
                if score(s) >= need && cover(s) * 100 >= len * 85 { return clearUntil(s) ? s : nil }
                s += dir
            }
            return nil
        }

        let c = Self.cell
        let vNeed = Self.edgeMin * rows, hNeed = Self.edgeMin * cols
        let extX = min(max(cols * c / 2, 16), 400), extY = min(max(rows * c / 2, 16), 400)
        let lb = x0 * c, rb = x1 * c + 6, tb = y0 * c, bb = y1 * c + 6
        func clamp(_ v: Int, _ limit: Int) -> Int { min(max(v, 0), limit) }

        let left = local(lb, limitX, vNeed, vScore)
            ?? extend(lb, -1, limitX, extX, vNeed, rows, vScore, vCover) { x0 == 0 || textFree(after($0), y0, x0 - 1, y1) }
            ?? clamp(lb, limitX)
        let right = local(rb, limitX, vNeed, vScore)
            ?? extend(rb, 1, limitX, extX, vNeed, rows, vScore, vCover) { $0 < 8 || textFree(x1 + 1, y0, before($0), y1) }
            ?? clamp(rb, limitX)
        let top = local(tb, limitY, hNeed, hScore)
            ?? extend(tb, -1, limitY, extY, hNeed, cols, hScore, hCover) { y0 == 0 || textFree(x0, after($0), x1, y0 - 1) }
            ?? clamp(tb, limitY)
        let bottom = local(bb, limitY, hNeed, hScore)
            ?? extend(bb, 1, limitY, extY, hNeed, cols, hScore, hCover) { $0 < 8 || textFree(x0, y1 + 1, x1, before($0)) }
            ?? clamp(bb, limitY)
        return Rect(x0: left, y0: top, x1: max(right, left + 1), y1: max(bottom, top + 1))
    }
}

/// The "Keep Pictures Original" preference (on by default). Read every frame on render
/// queues, written from the menu on the main thread; a Bool read/write is fine for that.
enum KeepPictures {
    private static let key = "keepPictures"
    static var isOn: Bool = UserDefaults.standard.object(forKey: key) as? Bool ?? true

    static func set(_ on: Bool) {
        isOn = on
        UserDefaults.standard.set(on, forKey: key)
    }
}
