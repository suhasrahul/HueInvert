//! "Keep pictures original": finds photo / video rectangles in a captured window so the
//! shader can leave them un-inverted while everything else flips.
//!
//! The GPU does the per-pixel work (see `gpu.rs`): it splits the window into 4×4-pixel cells,
//! classifies each from an 8×8 neighbourhood, and measures edge strength along every pixel
//! column / row. This module does the cheap, branchy part on the CPU:
//!
//!   1. group photo-like cells into connected regions (with a small dilation to bridge gaps),
//!   2. keep regions that are big, dense with photo cells and nearly free of text,
//!   3. snap each rectangle's sides to the strongest straight edge nearby (pixel accurate),
//!   4. keep rectangles alive for a moment through dark / flat video frames (no flashing).
//!
//! The same algorithm lives in Swift in `Sources/HueInvert/PictureFinder.swift`.
//! Platform-independent so it's unit-tested on any host.

/// Pixels per cell side.
pub const CELL: usize = 4;
/// Most rectangles the shader takes.
pub const MAX_RECTS: usize = 16;

/// Cell classes written by the GPU.
pub const FLAT_BRIGHT: u8 = 0;
#[allow(dead_code)] // tests + documentation of the GPU's classes
pub const FLAT_DARK: u8 = 1;
pub const TEXT: u8 = 2;
pub const PHOTO: u8 = 3;
#[allow(dead_code)]
pub const MIXED: u8 = 4;

const MIN_CELLS: usize = 16; // 64 px: smaller things (icons, emoji) just invert
const DILATE: usize = 2; // bridge 8 px gaps inside a picture
const MIN_PHOTO_DENSITY: f32 = 0.3;
const MAX_TEXT: f32 = 0.12;
const KEEP_MAX_TEXT: f32 = 0.1;
const KEEP_MAX_BRIGHT: f32 = 0.3;
const TTL_FRAMES: u32 = 45;
const EDGE_SEARCH: i32 = 6;
/// Mean edge value per cell along a side for it to count as a real border.
const EDGE_MIN: u32 = 24;
/// Per-cell edge value that means this cell sits on the border line.
const EDGE_CELL: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32, // exclusive
    pub y1: i32, // exclusive
}

impl Rect {
    fn area(&self) -> i64 {
        ((self.x1 - self.x0).max(0) as i64) * ((self.y1 - self.y0).max(0) as i64)
    }
    fn iou(&self, o: &Rect) -> f32 {
        let ix = (self.x1.min(o.x1) - self.x0.max(o.x0)).max(0) as i64;
        let iy = (self.y1.min(o.y1) - self.y0.max(o.y0)).max(0) as i64;
        let inter = ix * iy;
        let union = self.area() + o.area() - inter;
        if union <= 0 { 0.0 } else { inter as f32 / union as f32 }
    }
}

/// One frame of GPU analysis.
///   cls: w*h classes            (row-major)
///   ev:  h rows × (4w) bytes    vertical-edge strength at pixel column x, per cell row
///   eh:  w rows × (4h) bytes    horizontal-edge strength at pixel row y, per cell column
pub struct Grid<'a> {
    pub w: usize,
    pub h: usize,
    pub cls: &'a [u8],
    pub ev: &'a [u8],
    pub eh: &'a [u8],
    pub pix_w: usize,
    pub pix_h: usize,
}

struct Tracked {
    rect: Rect,
    ttl: u32,
}

#[derive(Default)]
pub struct PictureFinder {
    tracked: Vec<Tracked>,
    size: (usize, usize),
    i_photo: Vec<u32>,
    i_text: Vec<u32>,
    i_bright: Vec<u32>,
    visited: Vec<bool>,
    stack: Vec<usize>,
}

/// Summed-area table of cells equal to `class`, (w+1)×(h+1).
fn integral(out: &mut Vec<u32>, cls: &[u8], w: usize, h: usize, class: u8) {
    let stride = w + 1;
    out.clear();
    out.resize(stride * (h + 1), 0);
    for y in 0..h {
        let mut row = 0u32;
        for x in 0..w {
            row += (cls[y * w + x] == class) as u32;
            out[(y + 1) * stride + x + 1] = out[y * stride + x + 1] + row;
        }
    }
}

/// Count in the inclusive cell rect.
fn rect_sum(ii: &[u32], w: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
    let s = w + 1;
    ii[(y1 + 1) * s + x1 + 1] + ii[y0 * s + x0] - ii[y0 * s + x1 + 1] - ii[(y1 + 1) * s + x0]
}

impl PictureFinder {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns rectangles normalised to the content size: [x0, y0, x1, y1] in 0..1.
    pub fn update(&mut self, g: &Grid) -> Vec<[f32; 4]> {
        let (w, h) = (g.w, g.h);
        if w == 0 || h == 0 || g.cls.len() < w * h || g.ev.len() < w * h * 4 || g.eh.len() < w * h * 4 {
            self.tracked.clear();
            return Vec::new();
        }
        if (w, h) != self.size {
            self.tracked.clear(); // resized: old positions mean nothing
            self.size = (w, h);
        }
        integral(&mut self.i_photo, g.cls, w, h, PHOTO);
        integral(&mut self.i_text, g.cls, w, h, TEXT);
        integral(&mut self.i_bright, g.cls, w, h, FLAT_BRIGHT);

        let fresh = self.find_regions(g);

        // Temporal: new rects win; unmatched old ones survive a while if their area still
        // looks like a picture (e.g. a dark scene in a video) rather than text / page.
        let mut next: Vec<Tracked> = fresh
            .into_iter()
            .map(|rect| Tracked { rect, ttl: TTL_FRAMES })
            .collect();
        for old in std::mem::take(&mut self.tracked) {
            if old.ttl == 0 || next.iter().any(|n| n.rect.iou(&old.rect) > 0.5) {
                continue;
            }
            if self.still_picture_like(&old.rect, w, h) {
                next.push(Tracked {
                    rect: old.rect,
                    ttl: old.ttl - 1,
                });
            }
        }
        next.sort_by_key(|t| -t.rect.area());
        next.truncate(MAX_RECTS);

        let (pw, ph) = (g.pix_w as f32, g.pix_h as f32);
        let out = next
            .iter()
            .map(|t| {
                [
                    t.rect.x0 as f32 / pw,
                    t.rect.y0 as f32 / ph,
                    t.rect.x1 as f32 / pw,
                    t.rect.y1 as f32 / ph,
                ]
            })
            .collect();
        self.tracked = next;
        out
    }

    fn still_picture_like(&self, r: &Rect, w: usize, h: usize) -> bool {
        let x0 = (r.x0.max(0) as usize / CELL).min(w - 1);
        let y0 = (r.y0.max(0) as usize / CELL).min(h - 1);
        let x1 = ((r.x1.max(1) as usize - 1) / CELL).min(w - 1);
        let y1 = ((r.y1.max(1) as usize - 1) / CELL).min(h - 1);
        if x1 < x0 || y1 < y0 {
            return false;
        }
        let area = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
        let text = rect_sum(&self.i_text, w, x0, y0, x1, y1) as f32 / area;
        let bright = rect_sum(&self.i_bright, w, x0, y0, x1, y1) as f32 / area;
        text <= KEEP_MAX_TEXT && bright <= KEEP_MAX_BRIGHT
    }

    fn find_regions(&mut self, g: &Grid) -> Vec<Rect> {
        let (w, h) = (g.w, g.h);
        let i_photo = &self.i_photo;
        let dilated = |x: usize, y: usize| {
            let x0 = x.saturating_sub(DILATE);
            let y0 = y.saturating_sub(DILATE);
            let x1 = (x + DILATE).min(w - 1);
            let y1 = (y + DILATE).min(h - 1);
            rect_sum(i_photo, w, x0, y0, x1, y1) > 0
        };

        self.visited.clear();
        self.visited.resize(w * h, false);
        let mut rects = Vec::new();

        for start in 0..w * h {
            if self.visited[start] || !dilated(start % w, start / w) {
                continue;
            }
            // flood fill one region of the dilated mask; bbox over real photo cells only
            let (mut bx0, mut by0, mut bx1, mut by1) = (usize::MAX, usize::MAX, 0usize, 0usize);
            self.visited[start] = true;
            self.stack.clear();
            self.stack.push(start);
            while let Some(i) = self.stack.pop() {
                let (x, y) = (i % w, i / w);
                if g.cls[i] == PHOTO {
                    bx0 = bx0.min(x);
                    by0 = by0.min(y);
                    bx1 = bx1.max(x);
                    by1 = by1.max(y);
                }
                let mut visit = |nx: usize, ny: usize| {
                    let j = ny * w + nx;
                    if !self.visited[j] && dilated(nx, ny) {
                        self.visited[j] = true;
                        self.stack.push(j);
                    }
                };
                if x > 0 {
                    visit(x - 1, y);
                }
                if x + 1 < w {
                    visit(x + 1, y);
                }
                if y > 0 {
                    visit(x, y - 1);
                }
                if y + 1 < h {
                    visit(x, y + 1);
                }
            }
            if bx0 == usize::MAX {
                continue;
            }
            let (bw, bh) = (bx1 - bx0 + 1, by1 - by0 + 1);
            if bw < MIN_CELLS || bh < MIN_CELLS {
                continue;
            }
            let area = (bw * bh) as f32;
            let photo = rect_sum(&self.i_photo, w, bx0, by0, bx1, by1) as f32 / area;
            let text = rect_sum(&self.i_text, w, bx0, by0, bx1, by1) as f32 / area;
            if photo < MIN_PHOTO_DENSITY || text > MAX_TEXT {
                continue;
            }
            rects.push(refine(g, &self.i_text, bx0, by0, bx1, by1));
        }
        rects
    }
}

/// Snaps a cell-aligned box to the real picture border, to the pixel.
///
/// Each side first looks for the strongest straight edge within ±EDGE_SEARCH pixels. If there
/// is none (the picture fades out: a smooth sky, a soft vignette), it walks outward up to half
/// the picture's size to the first edge that is strong along the *whole* side, as long as no
/// text lies in between. Otherwise the side stays where the cells put it.
fn refine(g: &Grid, i_text: &[u32], x0: usize, y0: usize, x1: usize, y1: usize) -> Rect {
    let (w, h) = (g.w, g.h);
    let ev_w = 4 * w; // pixel columns covered by ev rows
    let eh_w = 4 * h;
    let pix_w = g.pix_w.min(ev_w) as i32;
    let pix_h = g.pix_h.min(eh_w) as i32;
    let rows = (y1 - y0 + 1) as u32;
    let cols = (x1 - x0 + 1) as u32;

    // Strength of a vertical border between pixel columns xs-1 and xs, and how many cell rows
    // it spans; the same for horizontal borders.
    let v_score = |xs: i32| -> u32 { (y0..=y1).map(|y| g.ev[y * ev_w + xs as usize] as u32).sum() };
    let h_score = |ys: i32| -> u32 { (x0..=x1).map(|x| g.eh[x * eh_w + ys as usize] as u32).sum() };
    let v_cover = |xs: i32| -> u32 { (y0..=y1).filter(|&y| g.ev[y * ev_w + xs as usize] >= EDGE_CELL).count() as u32 };
    let h_cover = |ys: i32| -> u32 { (x0..=x1).filter(|&x| g.eh[x * eh_w + ys as usize] >= EDGE_CELL).count() as u32 };

    // No text in the cells between the box and a farther border.
    let text_free = |cx0: usize, cy0: usize, cx1: usize, cy1: usize| -> bool {
        let (cx1, cy1) = (cx1.min(w - 1), cy1.min(h - 1));
        if cx1 < cx0 || cy1 < cy0 {
            return true;
        }
        let area = ((cx1 - cx0 + 1) * (cy1 - cy0 + 1)) as f32;
        rect_sum(i_text, w, cx0, cy0, cx1, cy1) as f32 / area <= 0.05
    };
    // Cells whose 8 px window lies entirely past / before border pixel `s` (the ones that
    // straddle it see two colours and look like text, so they don't count).
    let after = |s: i32| (s.max(0) as usize).div_ceil(CELL);
    let before = |s: i32| ((s - 8).max(0) as usize) / CELL;

    let local = |base: i32, limit: i32, need: u32, score: &dyn Fn(i32) -> u32| -> Option<i32> {
        let mut best = None;
        let mut best_score = need.saturating_sub(1);
        for s in (base - EDGE_SEARCH).max(1)..=(base + EDGE_SEARCH).min(limit - 1) {
            let sc = score(s);
            if sc > best_score {
                best_score = sc;
                best = Some(s);
            }
        }
        best
    };
    let extend = |base: i32,
                  dir: i32,
                  limit: i32,
                  max_ext: i32,
                  need: u32,
                  len: u32,
                  score: &dyn Fn(i32) -> u32,
                  cover: &dyn Fn(i32) -> u32,
                  clear_until: &dyn Fn(i32) -> bool|
     -> Option<i32> {
        let mut s = base + dir * (EDGE_SEARCH + 1);
        for _ in 0..max_ext {
            if s < 1 || s > limit - 1 {
                return None;
            }
            if score(s) >= need && cover(s) * 100 >= len * 85 {
                return clear_until(s).then_some(s);
            }
            s += dir;
        }
        None
    };

    let c = CELL as i32;
    let (v_need, h_need) = (EDGE_MIN * rows, EDGE_MIN * cols);
    let ext_x = ((cols as i32 * c) / 2).clamp(16, 400);
    let ext_y = ((rows as i32 * c) / 2).clamp(16, 400);
    let (lb, rb, tb, bb) = (x0 as i32 * c, x1 as i32 * c + 6, y0 as i32 * c, y1 as i32 * c + 6);

    let left = local(lb, pix_w, v_need, &v_score)
        .or_else(|| {
            let clear = |s: i32| x0 == 0 || text_free(after(s), y0, x0 - 1, y1);
            extend(lb, -1, pix_w, ext_x, v_need, rows, &v_score, &v_cover, &clear)
        })
        .unwrap_or(lb.clamp(0, pix_w));
    let right = local(rb, pix_w, v_need, &v_score)
        .or_else(|| {
            let clear = |s: i32| s < 8 || text_free(x1 + 1, y0, before(s), y1);
            extend(rb, 1, pix_w, ext_x, v_need, rows, &v_score, &v_cover, &clear)
        })
        .unwrap_or(rb.clamp(0, pix_w));
    let top = local(tb, pix_h, h_need, &h_score)
        .or_else(|| {
            let clear = |s: i32| y0 == 0 || text_free(x0, after(s), x1, y0 - 1);
            extend(tb, -1, pix_h, ext_y, h_need, cols, &h_score, &h_cover, &clear)
        })
        .unwrap_or(tb.clamp(0, pix_h));
    let bottom = local(bb, pix_h, h_need, &h_score)
        .or_else(|| {
            let clear = |s: i32| s < 8 || text_free(x0, y1 + 1, x1, before(s));
            extend(bb, 1, pix_h, ext_y, h_need, cols, &h_score, &h_cover, &clear)
        })
        .unwrap_or(bb.clamp(0, pix_h));
    Rect {
        x0: left,
        y0: top,
        x1: right.max(left + 1),
        y1: bottom.max(top + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scene {
        w: usize,
        h: usize,
        cls: Vec<u8>,
        ev: Vec<u8>,
        eh: Vec<u8>,
    }

    impl Scene {
        fn new(w: usize, h: usize, fill: u8) -> Self {
            Scene {
                w,
                h,
                cls: vec![fill; w * h],
                ev: vec![0; w * h * 4],
                eh: vec![0; w * h * 4],
            }
        }
        fn fill(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, c: u8) {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.cls[y * self.w + x] = c;
                }
            }
        }
        /// A crisp picture border at these pixel coordinates.
        fn border(&mut self, px0: usize, py0: usize, px1: usize, py1: usize) {
            for y in py0 / 4..=(py1 - 1) / 4 {
                self.ev[y * 4 * self.w + px0] = 200;
                self.ev[y * 4 * self.w + px1] = 200;
            }
            for x in px0 / 4..=(px1 - 1) / 4 {
                self.eh[x * 4 * self.h + py0] = 200;
                self.eh[x * 4 * self.h + py1] = 200;
            }
        }
        fn grid(&self) -> Grid<'_> {
            Grid {
                w: self.w,
                h: self.h,
                cls: &self.cls,
                ev: &self.ev,
                eh: &self.eh,
                pix_w: self.w * 4,
                pix_h: self.h * 4,
            }
        }
    }

    fn px(r: [f32; 4], s: &Scene) -> [i32; 4] {
        let (pw, ph) = ((s.w * 4) as f32, (s.h * 4) as f32);
        [
            (r[0] * pw).round() as i32,
            (r[1] * ph).round() as i32,
            (r[2] * pw).round() as i32,
            (r[3] * ph).round() as i32,
        ]
    }

    #[test]
    fn finds_photo_and_snaps_to_its_edges() {
        let mut s = Scene::new(200, 150, FLAT_BRIGHT);
        s.fill(5, 5, 60, 8, TEXT); // a heading
        // photo at pixels (41..283, 62..222): cells 10..70 × 15..55 (edge cells are mixed)
        s.fill(11, 16, 69, 54, PHOTO);
        s.fill(30, 30, 40, 36, FLAT_DARK); // dark patch inside the picture
        s.border(41, 62, 283, 222);
        let rects = PictureFinder::new().update(&s.grid());
        assert_eq!(rects.len(), 1);
        assert_eq!(px(rects[0], &s), [41, 62, 283, 222]);
    }

    #[test]
    fn extends_through_a_smooth_sky_to_the_real_border() {
        let mut s = Scene::new(200, 150, FLAT_BRIGHT);
        // the picture really spans pixels (40..280, 60..220), but its top 40 px are a smooth
        // sky that classifies as flat, so photo cells only start at cell row 25 (pixel 100)
        s.fill(11, 25, 69, 54, PHOTO);
        s.border(40, 60, 280, 220);
        let rects = PictureFinder::new().update(&s.grid());
        assert_eq!(px(rects[0], &s), [40, 60, 280, 220]);

        // ...but never across text: a caption line in between stops the extension
        s.fill(11, 18, 69, 19, TEXT);
        let rects = PictureFinder::new().update(&s.grid());
        assert_eq!(px(rects[0], &s)[1], 100);
    }

    #[test]
    fn ignores_small_icons_and_coloured_text() {
        let mut s = Scene::new(200, 150, FLAT_BRIGHT);
        s.fill(10, 10, 20, 20, PHOTO); // 44 px icon
        // syntax-highlighted code: text with scattered "photo" cells where colours meet
        s.fill(30, 60, 190, 140, TEXT);
        for y in (60..140).step_by(3) {
            for x in (30..190).step_by(5) {
                s.cls[y * 200 + x] = PHOTO;
            }
        }
        assert!(PictureFinder::new().update(&s.grid()).is_empty());
    }

    #[test]
    fn keeps_video_through_a_dark_scene_but_not_after_scrolling_away() {
        let mut f = PictureFinder::new();
        let mut s = Scene::new(200, 150, FLAT_BRIGHT);
        s.fill(20, 20, 120, 80, PHOTO);
        assert_eq!(f.update(&s.grid()).len(), 1);

        // fade to black: the region turns flat-dark, rectangle must stay
        s.fill(20, 20, 120, 80, FLAT_DARK);
        assert_eq!(f.update(&s.grid()).len(), 1);

        // scrolled away: page text where the video was, rectangle must go
        s.fill(20, 20, 120, 80, TEXT);
        assert!(f.update(&s.grid()).is_empty());
    }

    #[test]
    fn survives_bad_input() {
        let mut f = PictureFinder::new();
        let g = Grid {
            w: 10,
            h: 10,
            cls: &[0; 5],
            ev: &[],
            eh: &[],
            pix_w: 40,
            pix_h: 40,
        };
        assert!(f.update(&g).is_empty());
    }
}
