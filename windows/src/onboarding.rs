//! The lo-fi setup guide, drawn with Direct2D/DirectWrite.
//! (Port of OnboardingView.swift + LofiTheme.swift.)
//!
//! Windows needs no permission for window capture, so the guide is three steps:
//! welcome → privacy → try it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2 as D2D_POINT_2F};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::settings;

const W: f32 = 760.0;
const H: f32 = 540.0;
const STEPS: usize = 3;
const ANIM_TIMER: usize = 1;
const CLASS: PCWSTR = w!("HueInvert.Guide");

// ── lo-fi palette (matches LofiTheme.swift and the README art) ─────────────────────────────
const NIGHT: u32 = 0x1A1230;
const CREAM: u32 = 0xFFF4E6;
const PINK: u32 = 0xFF9CC2;
const HOT_PINK: u32 = 0xFF7AC6;
const PEACH: u32 = 0xFFB36B;
const MINT: u32 = 0x9CFFB0;
const LILAC: u32 = 0xC4A7FF;

fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}
fn rgb(hex: u32) -> D2D1_COLOR_F {
    rgba(hex, 1.0)
}
const DIM: (u32, f32) = (0xFFFFFF, 0.62);

/// The same hue-preserving inversion the GPU shader does, blended by `amount`.
fn hue_invert(hex: u32, amount: f32) -> D2D1_COLOR_F {
    let c = rgb(hex);
    let k = 1.0 - c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
    let mix = |v: f32| v + ((v + k).clamp(0.0, 1.0) - v) * amount;
    D2D1_COLOR_F {
        r: mix(c.r),
        g: mix(c.g),
        b: mix(c.b),
        a: 1.0,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { X: x, Y: y }
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Font {
    Mono,
    Ui,
    Icons,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Leading,
    Center,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Back,
    Next,
    ToggleLaunch,
}

/// (font, size × 100, weight, alignment, wraps)
type FormatKey = (Font, u32, i32, u8, bool);

/// Device-dependent resources (recreated if the render target is lost).
struct Res {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    sky: ID2D1LinearGradientBrush,
    ground: ID2D1LinearGradientBrush,
    sun: ID2D1LinearGradientBrush,
    glow: ID2D1RadialGradientBrush,
    keycap: ID2D1LinearGradientBrush,
    icon: Option<ID2D1Bitmap>,
}

struct Guide {
    hwnd: HWND,
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    families: HashMap<Font, String>,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    res: Option<Res>,
    start: Instant,
    step: usize,
    from_step: Option<usize>,
    transition_start: Instant,
    dir: f32,
    inverted_once: bool,
    launch_at_login: bool,
    hits: RefCell<Vec<(D2D_RECT_F, Action)>>,
    hot: Option<Action>,
    pressed: Option<Action>,
    tracking_mouse: bool,
}

thread_local! {
    static GUIDE: RefCell<Option<Guide>> = const { RefCell::new(None) };
}

fn with_guide<R>(f: impl FnOnce(&mut Guide) -> R) -> Option<R> {
    GUIDE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

// ── public API used by the app ──────────────────────────────────────────────────────────────

/// Opens (or focuses) the guide. `step` = None resumes at the first step.
pub fn show(step: Option<usize>) {
    let existing = with_guide(|g| {
        if let Some(s) = step {
            g.go_to(s.min(STEPS - 1));
        }
        g.launch_at_login = settings::launch_at_login();
        g.hwnd
    });
    let hwnd = match existing {
        Some(h) => h,
        None => match Guide::create(step.unwrap_or(0)) {
            Ok(h) => h,
            Err(e) => {
                crate::log(&format!("guide failed to open: {e}"));
                return;
            }
        },
    };
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
}

/// A window was just inverted: celebrate on the "try it" step.
pub fn notify_inverted() {
    with_guide(|g| {
        g.inverted_once = true;
        g.invalidate();
    });
}

/// Settings changed elsewhere (tray menu): re-read them.
pub fn refresh() {
    with_guide(|g| {
        g.launch_at_login = settings::launch_at_login();
        g.invalidate();
    });
}

pub fn close() {
    if let Some(hwnd) = with_guide(|g| g.hwnd) {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

// ── window ─────────────────────────────────────────────────────────────────────────────────

fn font_exists(dwrite: &IDWriteFactory, name: &str) -> bool {
    unsafe {
        let mut coll = None;
        if dwrite.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let mut index = 0;
        let mut exists = windows::core::BOOL(0);
        coll.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}

fn pick_font(dwrite: &IDWriteFactory, names: &[&str]) -> String {
    names
        .iter()
        .find(|n| font_exists(dwrite, n))
        .unwrap_or(&names[names.len() - 1])
        .to_string()
}

fn set_dwm_attr<T>(hwnd: HWND, attr: i32, value: &T) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(attr),
            value as *const T as *const _,
            std::mem::size_of::<T>() as u32,
        );
    }
}

fn colorref(hex: u32) -> u32 {
    // 0x00BBGGRR
    ((hex & 0xFF) << 16) | (hex & 0xFF00) | ((hex >> 16) & 0xFF)
}

impl Guide {
    fn create(step: usize) -> Result<HWND> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let big_icon = LoadImageW(Some(instance.into()), PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)
                .ok()
                .map(|h| HICON(h.0));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(guide_proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: big_icon.unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                w!("HueInvert: welcome"),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                100,
                100,
                None,
                None,
                Some(instance.into()),
                None,
            )?;

            // Night-coloured title bar (Windows 11; ignored on 10).
            set_dwm_attr(hwnd, 20, &1i32); // DWMWA_USE_IMMERSIVE_DARK_MODE
            set_dwm_attr(hwnd, 35, &colorref(0x150E29)); // DWMWA_CAPTION_COLOR
            set_dwm_attr(hwnd, 36, &colorref(CREAM)); // DWMWA_TEXT_COLOR

            // Size the client area to 760×540 DIPs and centre on the monitor under the cursor.
            let dpi = GetDpiForWindow(hwnd).max(96);
            let scale = dpi as f32 / 96.0;
            let mut r = RECT {
                left: 0,
                top: 0,
                right: (W * scale) as i32,
                bottom: (H * scale) as i32,
            };
            let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let mon = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let work = mi.rcWork;
            let x = work.left + ((work.right - work.left) - ww) / 2;
            let y = work.top + ((work.bottom - work.top) - wh) / 2;
            let _ = SetWindowPos(hwnd, None, x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);

            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut families = HashMap::new();
            families.insert(Font::Mono, pick_font(&dwrite, &["Cascadia Mono", "Consolas"]));
            families.insert(Font::Ui, pick_font(&dwrite, &["Segoe UI Variable Text", "Segoe UI"]));
            families.insert(
                Font::Icons,
                pick_font(&dwrite, &["Segoe Fluent Icons", "Segoe MDL2 Assets"]),
            );

            let now = Instant::now();
            let guide = Guide {
                hwnd,
                factory,
                dwrite,
                families,
                formats: RefCell::new(HashMap::new()),
                res: None,
                start: now,
                step,
                from_step: None,
                transition_start: now,
                dir: 1.0,
                inverted_once: false,
                launch_at_login: settings::launch_at_login(),
                hits: RefCell::new(Vec::new()),
                hot: None,
                pressed: None,
                tracking_mouse: false,
            };
            GUIDE.with(|cell| *cell.borrow_mut() = Some(guide));
            SetTimer(Some(hwnd), ANIM_TIMER, 33, None); // ~30 fps, like the SwiftUI TimelineView
            Ok(hwnd)
        }
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn go_to(&mut self, step: usize) {
        if step == self.step {
            return;
        }
        self.dir = if step > self.step { 1.0 } else { -1.0 };
        self.from_step = Some(self.step);
        self.step = step;
        self.transition_start = Instant::now();
        self.hot = None;
        self.invalidate();
    }

    fn next(&mut self) {
        if self.step + 1 < STEPS {
            self.go_to(self.step + 1);
        } else {
            settings::set_onboarding_done();
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    fn back(&mut self) {
        if self.step > 0 {
            self.go_to(self.step - 1);
        }
    }

    fn perform(&mut self, action: Action) {
        match action {
            Action::Back => self.back(),
            Action::Next => self.next(),
            Action::ToggleLaunch => {
                settings::set_launch_at_login(!self.launch_at_login);
                self.launch_at_login = settings::launch_at_login();
                self.invalidate();
            }
        }
    }

    fn dip_point(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
        let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
        (x / scale, y / scale)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|(_, a)| *a)
    }

    // ── device resources ──

    fn ensure_res(&mut self) -> Result<()> {
        if self.res.is_some() {
            return Ok(());
        }
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(self.hwnd, &mut rc)?;
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: rc.right as u32,
                    height: rc.bottom as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.factory.CreateHwndRenderTarget(&props, &hprops)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let brush = rt.CreateSolidColorBrush(&rgb(CREAM), None)?;
            let horizon = H - 92.0;
            let linear = |stops: &[(f32, u32)], a: D2D_POINT_2F, b: D2D_POINT_2F| -> Result<ID2D1LinearGradientBrush> {
                let s: Vec<D2D1_GRADIENT_STOP> = stops
                    .iter()
                    .map(|&(p, c)| D2D1_GRADIENT_STOP {
                        position: p,
                        color: rgb(c),
                    })
                    .collect();
                let coll = rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                rt.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: a,
                        endPoint: b,
                    },
                    None,
                    &coll,
                )
            };
            let sky = linear(
                &[(0.0, 0x150E29), (0.33, 0x2A1A4A), (0.66, 0x5A2468), (1.0, 0xB04F7C)],
                pt(0.0, 0.0),
                pt(0.0, horizon),
            )?;
            let ground = linear(&[(0.0, 0x2A1640), (1.0, 0x0C0818)], pt(0.0, horizon), pt(0.0, H))?;
            let sun_c = pt(W - 120.0, horizon + 18.0);
            let sun = linear(
                &[(0.0, 0xFFE29A), (0.5, 0xFF8A8A), (1.0, 0xD9488F)],
                pt(0.0, sun_c.Y - 92.0),
                pt(0.0, sun_c.Y),
            )?;
            let keycap = linear(&[(0.0, 0x3A2A5C), (1.0, 0x221838)], pt(0.0, 0.0), pt(0.0, 44.0))?;
            let glow_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(HOT_PINK, 0.45),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(HOT_PINK, 0.0),
                },
            ];
            let glow_coll = rt.CreateGradientStopCollection(&glow_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let glow = rt.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: pt(0.0, 0.0),
                    gradientOriginOffset: pt(0.0, 0.0),
                    radiusX: 72.0,
                    radiusY: 72.0,
                },
                None,
                &glow_coll,
            )?;
            let icon = load_icon_bitmap(&rt);
            self.res = Some(Res {
                rt,
                brush,
                sky,
                ground,
                sun,
                glow,
                keycap,
                icon,
            });
        }
        Ok(())
    }

    fn format(&self, font: Font, size: f32, weight: DWRITE_FONT_WEIGHT, align: Align, wrap: bool) -> IDWriteTextFormat {
        let key = (font, (size * 100.0) as u32, weight.0, align as u8, wrap);
        if let Some(f) = self.formats.borrow().get(&key) {
            return f.clone();
        }
        let family = HSTRING::from(self.families[&font].as_str());
        let fmt = unsafe {
            self.dwrite
                .CreateTextFormat(
                    &family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )
                .expect("CreateTextFormat")
        };
        unsafe {
            let _ = fmt.SetTextAlignment(match align {
                Align::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            });
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
        self.formats.borrow_mut().insert(key, fmt.clone());
        fmt
    }

    /// Width/height of a single line.
    fn measure(&self, text: &str, font: Font, size: f32, weight: DWRITE_FONT_WEIGHT) -> (f32, f32) {
        let fmt = self.format(font, size, weight, Align::Leading, false);
        let w = wide(text);
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&w, &fmt, 4000.0, 1000.0) else {
                return (0.0, size);
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            (m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    /// Height of `text` wrapped to `width`.
    fn measure_wrapped(&self, text: &str, font: Font, size: f32, weight: DWRITE_FONT_WEIGHT, width: f32) -> f32 {
        let fmt = self.format(font, size, weight, Align::Leading, true);
        let w = wide(text);
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&w, &fmt, width, 1000.0) else {
                return size * 1.4;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.height
        }
    }
}

fn load_icon_bitmap(rt: &ID2D1HwndRenderTarget) -> Option<ID2D1Bitmap> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let handle = LoadImageW(
            Some(instance.into()),
            PCWSTR(1 as _),
            IMAGE_ICON,
            256,
            256,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        let icon = HICON(handle.0);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bmp = wic.CreateBitmapFromHICON(icon).ok();
        let _ = DestroyIcon(icon);
        let bmp = bmp?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &bmp,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
        rt.CreateBitmapFromWicBitmap(&conv, None).ok()
    }
}

// ── drawing ────────────────────────────────────────────────────────────────────────────────

/// Draw context for one frame.
struct Dc<'a> {
    g: &'a Guide,
    r: &'a Res,
    t: f32,
    /// Hit rects are only registered for the live (non-outgoing) step.
    interactive: bool,
    /// Current translation, so hit rects land in window coordinates.
    ox: f32,
}

impl Dc<'_> {
    fn color(&self, c: D2D1_COLOR_F) -> &ID2D1Brush {
        unsafe { self.r.brush.SetColor(&c) };
        &self.r.brush
    }
    fn fill(&self, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        unsafe { self.r.rt.FillRectangle(&r, self.color(c)) };
    }
    fn fill_round(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.r.rt.FillRoundedRectangle(&rr, self.color(c)) };
    }
    fn stroke_round(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F, width: f32) {
        let inset = width / 2.0;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: r.left + inset,
                top: r.top + inset,
                right: r.right - inset,
                bottom: r.bottom - inset,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.r.rt.DrawRoundedRectangle(&rr, self.color(c), width, None) };
    }
    fn circle(&self, cx: f32, cy: f32, radius: f32, c: D2D1_COLOR_F) {
        let e = D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.r.rt.FillEllipse(&e, self.color(c)) };
    }
    fn line(&self, a: D2D_POINT_2F, b: D2D_POINT_2F, c: D2D1_COLOR_F, width: f32) {
        unsafe { self.r.rt.DrawLine(a, b, self.color(c), width, None) };
    }
    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        s: &str,
        r: D2D_RECT_F,
        font: Font,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        c: D2D1_COLOR_F,
        align: Align,
        wrap: bool,
    ) {
        let fmt = self.g.format(font, size, weight, align, wrap);
        let w = wide(s);
        unsafe {
            self.r.rt.DrawText(
                &w,
                &fmt,
                &r,
                self.color(c),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            )
        };
    }
    fn hit(&self, r: D2D_RECT_F, a: Action) {
        if self.interactive {
            let shifted = D2D_RECT_F {
                left: r.left + self.ox,
                right: r.right + self.ox,
                ..r
            };
            self.g.hits.borrow_mut().push((shifted, a));
        }
    }
    fn is_hot(&self, a: Action) -> bool {
        self.interactive && self.g.hot == Some(a)
    }

    /// Soft drop shadow (stacked translucent rounded rects).
    fn shadow(&self, r: D2D_RECT_F, radius: f32, dy: f32, spread: f32, alpha: f32) {
        let layers = 6;
        for i in 0..layers {
            let k = (i + 1) as f32 / layers as f32 * spread;
            let rr = D2D_RECT_F {
                left: r.left - k,
                top: r.top - k + dy,
                right: r.right + k,
                bottom: r.bottom + k + dy,
            };
            self.fill_round(rr, radius + k, rgba(0x000000, alpha / layers as f32));
        }
    }

    fn glass_card(&self, r: D2D_RECT_F) {
        self.fill_round(r, 16.0, rgba(0xFFFFFF, 0.075));
        self.stroke_round(r, 16.0, rgba(0xFFFFFF, 0.12), 1.0);
    }

    fn keycap(&self, x: f32, y: f32, label: &str, wide_key: bool) -> f32 {
        let (tw, _) = self.g.measure(label, Font::Mono, 17.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let w = (tw + 24.0).max(if wide_key { 74.0 } else { 44.0 });
        let r = rect(x, y, w, 44.0);
        self.fill_round(rect(x, y + 3.0, w, 44.0), 9.0, rgba(0x000000, 0.5));
        unsafe {
            self.r.keycap.SetStartPoint(pt(0.0, y));
            self.r.keycap.SetEndPoint(pt(0.0, y + 44.0));
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 9.0,
                radiusY: 9.0,
            };
            self.r.rt.FillRoundedRectangle(&rr, &self.r.keycap);
        }
        self.stroke_round(r, 9.0, rgba(0xFFFFFF, 0.18), 1.0);
        self.text(
            label,
            rect(x, y + 10.0, w, 26.0),
            Font::Mono,
            17.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            rgb(CREAM),
            Align::Center,
            false,
        );
        w
    }

    fn button(&self, r: D2D_RECT_F, label: &str, primary: bool, action: Action) {
        let hot = self.is_hot(action);
        let pressed = hot && self.g.pressed == Some(action);
        let fill = match (primary, hot) {
            (true, false) => rgb(HOT_PINK),
            (true, true) => rgb(0xFF92D1),
            (false, false) => rgba(0xFFFFFF, 0.12),
            (false, true) => rgba(0xFFFFFF, 0.2),
        };
        let r2 = if pressed {
            D2D_RECT_F {
                top: r.top + 1.0,
                bottom: r.bottom + 1.0,
                ..r
            }
        } else {
            r
        };
        self.fill_round(r2, 7.0, fill);
        self.stroke_round(r2, 7.0, rgba(0xFFFFFF, if primary { 0.25 } else { 0.14 }), 1.0);
        let fg = if primary { rgb(0x1A0F24) } else { rgb(CREAM) };
        let (_, th) = self.g.measure(label, Font::Ui, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let ty = r2.top + (r2.bottom - r2.top - th) / 2.0;
        self.text(
            label,
            D2D_RECT_F {
                top: ty,
                bottom: r2.bottom,
                ..r2
            },
            Font::Ui,
            14.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            fg,
            Align::Center,
            false,
        );
        self.hit(r, action);
    }

    // ── background: night sky, twinkling stars, striped sun, scrolling retro grid ──

    fn background(&self) {
        let t = self.t;
        let horizon = H - 92.0;
        let rt = &self.r.rt;
        unsafe { rt.FillRectangle(&rect(0.0, 0.0, W, H), &self.r.sky) };

        // stars (same LCG + constants as the SwiftUI version, so they land in the same places)
        let mut seed: u64 = 0xC0FFEE;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 10_000) as f32 / 10_000.0
        };
        for _ in 0..70 {
            let x = rnd() * W;
            let y = rnd() * horizon * 0.8;
            let r = 0.5 + rnd() * 1.4;
            let speed = 0.4 + rnd();
            let phase = rnd() * 6.0;
            let twinkle = 0.35 + 0.65 * (t * speed + phase).sin().abs();
            self.circle(x, y, r, rgba(CREAM, twinkle));
        }

        // striped sun sinking into the horizon
        let sun_r = 92.0;
        let (sx, sy) = (W - 120.0, horizon + 18.0);
        unsafe {
            rt.PushAxisAlignedClip(&rect(0.0, 0.0, W, horizon), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let e = D2D1_ELLIPSE {
                point: pt(sx, sy),
                radiusX: sun_r,
                radiusY: sun_r,
            };
            rt.FillEllipse(&e, &self.r.sun);
        }
        let mut gap = 2.0;
        let mut y = sy - sun_r * 0.45;
        while y < sy {
            // chord of the circle at this height, so the stripe stays inside the sun
            let dy = (sy - (y + gap / 2.0)).abs();
            let half = (sun_r * sun_r - dy * dy).max(0.0).sqrt();
            self.fill(rect(sx - half, y, half * 2.0, gap), rgb(0xB04F7C));
            y += 13.0;
            gap += 1.6;
        }
        unsafe { rt.PopAxisAlignedClip() };

        // ground + scrolling perspective grid
        unsafe { rt.FillRectangle(&rect(0.0, horizon, W, H - horizon), &self.r.ground) };
        unsafe { rt.PushAxisAlignedClip(&rect(0.0, horizon, W, H - horizon), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        let grid = rgba(HOT_PINK, 0.38);
        let vp = pt(W / 2.0, horizon);
        for i in -14..=14 {
            self.line(vp, pt(vp.X + i as f32 * 110.0, H + 40.0), grid, 1.0);
        }
        let phase = (t % 1.6) / 1.6;
        for i in 0..9 {
            let k = (i as f32 + phase) / 9.0;
            let gy = horizon + (H - horizon) * k * k;
            self.line(pt(0.0, gy), pt(W, gy), grid, 1.0);
        }
        unsafe { rt.PopAxisAlignedClip() };
        self.line(pt(0.0, horizon), pt(W, horizon), rgba(HOT_PINK, 0.6), 1.0);

        // CRT scanlines
        let mut sy2 = 0.0;
        while sy2 < H {
            self.fill(rect(0.0, sy2, W, 1.0), rgba(0x000000, 0.07));
            sy2 += 4.0;
        }
    }

    // ── step 1: welcome ──

    fn welcome(&self) {
        let (x0, y0) = (52.0, 74.0);
        let t = self.t;

        // floating icon with a pink glow
        let float = (t * std::f32::consts::TAU / 5.2).sin() * 4.0;
        let (ix, iy) = (x0, y0 + float);
        unsafe {
            self.r.glow.SetCenter(pt(ix + 48.0, iy + 52.0));
            let e = D2D1_ELLIPSE {
                point: pt(ix + 48.0, iy + 52.0),
                radiusX: 72.0,
                radiusY: 72.0,
            };
            self.r.rt.FillEllipse(&e, &self.r.glow);
        }
        match &self.r.icon {
            Some(bmp) => unsafe {
                self.r.rt.DrawBitmap(
                    bmp,
                    Some(&rect(ix, iy, 96.0, 96.0)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            },
            None => {
                self.circle(ix + 48.0, iy + 48.0, 40.0, rgb(CREAM));
                unsafe {
                    self.r
                        .rt
                        .PushAxisAlignedClip(&rect(ix + 48.0, iy, 48.0, 96.0), D2D1_ANTIALIAS_MODE_ALIASED);
                }
                self.circle(ix + 48.0, iy + 48.0, 40.0, rgb(0x15111F));
                unsafe { self.r.rt.PopAxisAlignedClip() };
            }
        }

        let mut y = y0 + 96.0 + 14.0;
        self.text(
            "HueInvert",
            rect(x0, y, 340.0, 54.0),
            Font::Mono,
            42.0,
            DWRITE_FONT_WEIGHT_BOLD,
            rgb(CREAM),
            Align::Leading,
            false,
        );
        y += 56.0;
        self.text(
            "flip the light. keep the colour.",
            rect(x0, y, 340.0, 24.0),
            Font::Mono,
            17.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgb(PINK),
            Align::Leading,
            false,
        );
        y += 38.0;

        let lines = [
            ("$ hueinvert --vibe lofi", rgb(MINT)),
            ("> dark mode for any single window", rgba(CREAM, 0.85)),
            ("> white → black. red stays red.", rgba(CREAM, 0.85)),
            ("> photos & videos keep their colours", rgba(CREAM, 0.85)),
            ("> one key: win + shift + I", rgba(CREAM, 0.85)),
        ];
        let box_r = rect(x0, y, 330.0, 14.0 * 2.0 + lines.len() as f32 * 20.0);
        self.fill_round(box_r, 10.0, rgba(0x000000, 0.35));
        self.stroke_round(box_r, 10.0, rgba(0xFFFFFF, 0.1), 1.0);
        for (i, (s, c)) in lines.iter().enumerate() {
            self.text(
                s,
                rect(x0 + 14.0, y + 14.0 + i as f32 * 20.0, 310.0, 20.0),
                Font::Mono,
                12.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                *c,
                Align::Leading,
                false,
            );
        }

        self.demo_window(x0 + 330.0 + 36.0, 118.0);
    }

    /// A mock window that keeps flipping between normal and hue-inverted.
    fn demo_window(&self, x: f32, y: f32) {
        let cycle = self.t % 4.8;
        let amount = if cycle < 2.4 {
            1.0 - ease(cycle / 0.6)
        } else {
            ease((cycle - 2.4) / 0.6)
        };
        let c = |hex: u32| hue_invert(hex, amount);
        let w = 290.0;
        let h = 260.0;
        let frame = rect(x, y, w, h);

        self.shadow(frame, 11.0, 12.0, 24.0, 0.5);

        // clip everything to the rounded window shape
        let geo = unsafe {
            self.g
                .factory
                .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: frame,
                    radiusX: 11.0,
                    radiusY: 11.0,
                })
                .ok()
        };
        let pushed = if let Some(geo) = &geo {
            let geo: ID2D1Geometry = geo.clone().into();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 2e6, 2e6),
                geometricMask: ManuallyDrop::new(Some(geo)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            unsafe { self.r.rt.PushLayer(&params, None) };
            let _ = ManuallyDrop::into_inner(params.geometricMask);
            true
        } else {
            false
        };

        // title bar (Windows-style caption buttons on the right)
        self.fill(rect(x, y, w, 32.0), c(0xECE8E1));
        self.text(
            "notes.txt",
            rect(x, y + 8.0, w, 18.0),
            Font::Ui,
            11.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            c(0x6B6B6B),
            Align::Center,
            false,
        );
        for (i, glyph) in ["\u{E921}", "\u{E922}", "\u{E8BB}"].iter().enumerate() {
            let gx = x + w - 3.0 * 30.0 + i as f32 * 30.0;
            self.text(
                glyph,
                rect(gx, y + 10.0, 30.0, 14.0),
                Font::Icons,
                9.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                c(0x6B6B6B),
                Align::Center,
                false,
            );
        }

        // body
        self.fill(rect(x, y + 32.0, w, h - 32.0), c(0xFBF8F3));
        let (bx, mut by) = (x + 16.0, y + 32.0 + 16.0);
        self.text(
            "Release checklist",
            rect(bx, by, w - 32.0, 22.0),
            Font::Ui,
            16.0,
            DWRITE_FONT_WEIGHT_BOLD,
            c(0x1C1C1C),
            Align::Leading,
            false,
        );
        by += 32.0;
        for f in [0.95, 0.8, 0.88] {
            self.fill_round(rect(bx, by, 220.0 * f, 7.0), 3.0, c(0xC9C4BC));
            by += 17.0;
        }
        by += 3.0;
        let mut px = bx;
        for (label, hex) in [("failed", 0xE5484D), ("passing", 0x30A46C), ("pending", 0xF5A524)] {
            let (tw, _) = self.g.measure(label, Font::Ui, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            let pr = rect(px, by, tw + 16.0, 19.0);
            self.fill_round(pr, 9.5, c(hex));
            self.text(
                label,
                rect(px, by + 2.5, tw + 16.0, 16.0),
                Font::Ui,
                10.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                c(0xFFFFFF),
                Align::Center,
                false,
            );
            px += tw + 16.0 + 8.0;
        }
        by += 30.0;
        let link = "docs.example.com/guide";
        let (lw, lh) = self.g.measure(link, Font::Ui, 12.0, DWRITE_FONT_WEIGHT_NORMAL);
        self.text(
            link,
            rect(bx, by, w, 18.0),
            Font::Ui,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            c(0x2F6FEB),
            Align::Leading,
            false,
        );
        self.line(pt(bx, by + lh - 1.0), pt(bx + lw, by + lh - 1.0), c(0x2F6FEB), 1.0);
        by += 28.0;
        let (sw, _) = self.g.measure("Ship it", Font::Ui, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let br = rect(x + w - 16.0 - (sw + 28.0), by, sw + 28.0, 28.0);
        self.fill_round(br, 6.0, c(0x2F6FEB));
        self.text(
            "Ship it",
            rect(br.left, by + 6.0, sw + 28.0, 18.0),
            Font::Ui,
            12.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            c(0xFFFFFF),
            Align::Center,
            false,
        );

        if pushed {
            unsafe { self.r.rt.PopLayer() };
        }
        self.stroke_round(frame, 11.0, rgba(0xFFFFFF, 0.15), 1.0);

        // status badge hanging off the bottom-right corner
        let label = if amount > 0.5 {
            "◐ HueInvert on"
        } else {
            "○ original"
        };
        let (tw, _) = self.g.measure(label, Font::Mono, 11.0, DWRITE_FONT_WEIGHT_MEDIUM);
        let bw = tw + 20.0;
        let badge = rect(x + w + 14.0 - bw, y + h + 14.0 - 24.0, bw, 24.0);
        self.fill_round(badge, 12.0, rgba(0x2A1E44, 0.92));
        self.stroke_round(badge, 12.0, rgba(0xFFFFFF, 0.16), 1.0);
        self.text(
            label,
            rect(badge.left, badge.top + 5.0, bw, 16.0),
            Font::Mono,
            11.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            rgb(CREAM),
            Align::Center,
            false,
        );
    }

    // ── step 2: privacy ──

    fn privacy(&self) {
        let (x0, w) = (44.0, W - 88.0);
        let mut y = 52.0;
        self.text(
            "// privacy.md",
            rect(x0, y, w, 18.0),
            Font::Mono,
            13.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgb(MINT),
            Align::Leading,
            false,
        );
        y += 30.0;
        self.text(
            "zero data. zero network.",
            rect(x0, y, w, 36.0),
            Font::Mono,
            28.0,
            DWRITE_FONT_WEIGHT_BOLD,
            rgb(CREAM),
            Align::Leading,
            false,
        );
        y += 50.0;
        let para = "On Windows, HueInvert doesn't even need a permission. It uses Windows' own window-capture API, the one screen-sharing apps use, to see just the window you pick. Here's what happens with those pixels:";
        let ph = self
            .g
            .measure_wrapped(para, Font::Ui, 13.5, DWRITE_FONT_WEIGHT_NORMAL, w);
        self.text(
            para,
            rect(x0, y, w, ph + 4.0),
            Font::Ui,
            13.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgba(CREAM, 0.8),
            Align::Leading,
            true,
        );
        y += ph + 18.0;

        let facts: [(&str, u32, &str, &str, bool); 4] = [
            (
                "\u{E774}",
                MINT,
                "No network code",
                "Nothing can be sent anywhere. There's no networking in the app at all.",
                true,
            ),
            (
                "\u{E74E}",
                PEACH,
                "Nothing saved",
                "Frames live in GPU memory for a few milliseconds, then vanish.",
                false,
            ),
            (
                "\u{E8A7}",
                LILAC,
                "Only your pick",
                "Captures just the window you press win + shift + I on, never the whole screen.",
                false,
            ),
            (
                "\u{E943}",
                PINK,
                "Open source",
                "A small Rust codebase. Read every line on GitHub.",
                false,
            ),
        ];
        let cw = (w - 14.0) / 2.0;
        let ch = 96.0;
        for (i, (glyph, tint, title, body, slash)) in facts.iter().enumerate() {
            let cx = x0 + (i % 2) as f32 * (cw + 14.0);
            let cy = y + (i / 2) as f32 * (ch + 14.0);
            self.glass_card(rect(cx, cy, cw, ch));
            let ib = rect(cx + 18.0, cy + 18.0, 34.0, 34.0);
            self.fill_round(ib, 8.0, rgba(*tint, 0.15));
            self.text(
                glyph,
                rect(ib.left, ib.top + 8.0, 34.0, 20.0),
                Font::Icons,
                17.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgb(*tint),
                Align::Center,
                false,
            );
            if *slash {
                self.line(
                    pt(ib.left + 8.0, ib.bottom - 8.0),
                    pt(ib.right - 8.0, ib.top + 8.0),
                    rgb(*tint),
                    2.0,
                );
            }
            let tx = cx + 18.0 + 34.0 + 12.0;
            let tw = cw - (tx - cx) - 16.0;
            self.text(
                title,
                rect(tx, cy + 18.0, tw, 20.0),
                Font::Mono,
                13.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                rgb(CREAM),
                Align::Leading,
                false,
            );
            self.text(
                body,
                rect(tx, cy + 40.0, tw, ch - 44.0),
                Font::Ui,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgba(DIM.0, DIM.1),
                Align::Leading,
                true,
            );
        }
        y += ch * 2.0 + 14.0 + 16.0;
        self.text(
            "Windows 10 draws a thin yellow border around a window while it's captured, so you can always see when HueInvert is on. Windows 11 lets HueInvert skip it.",
            rect(x0, y, w, 40.0),
            Font::Ui,
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgba(DIM.0, DIM.1),
            Align::Leading,
            true,
        );
    }

    // ── step 3: try it ──

    fn try_it(&self) {
        let (x0, w) = (44.0, W - 88.0);
        let mut y = 44.0;
        self.text(
            "// try it",
            rect(x0, y, w, 18.0),
            Font::Mono,
            13.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgb(MINT),
            Align::Leading,
            false,
        );
        y += 28.0;
        self.text(
            "one key. any window.",
            rect(x0, y, w, 36.0),
            Font::Mono,
            28.0,
            DWRITE_FONT_WEIGHT_BOLD,
            rgb(CREAM),
            Align::Leading,
            false,
        );
        y += 52.0;

        let mut kx = x0;
        for (i, (label, wide_key)) in [("⊞ win", true), ("⇧ shift", true), ("I", false)].iter().enumerate() {
            if i > 0 {
                self.text(
                    "+",
                    rect(kx, y + 10.0, 30.0, 26.0),
                    Font::Mono,
                    20.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    rgba(DIM.0, DIM.1),
                    Align::Center,
                    false,
                );
                kx += 30.0;
            }
            kx += self.keycap(kx, y, label, *wide_key);
        }
        let ix = kx + 26.0;
        let steps = [
            "1. click any bright window (not this one)",
            "2. press win + shift + I. lights out, colours stay.",
            "3. press it again to bring it back",
        ];
        for (i, s) in steps.iter().enumerate() {
            self.text(
                s,
                rect(ix, y - 4.0 + i as f32 * 19.0, x0 + w - ix, 19.0),
                Font::Mono,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgba(CREAM, 0.85),
                Align::Leading,
                false,
            );
        }
        y += 44.0 + 22.0;

        // status card
        let card = rect(x0, y, w, 58.0);
        self.glass_card(card);
        let cy = y + 29.0;
        if self.g.inverted_once {
            self.text(
                "\u{E930}",
                rect(x0 + 18.0, cy - 12.0, 26.0, 26.0),
                Font::Icons,
                20.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgb(MINT),
                Align::Center,
                false,
            );
            self.text(
                "nice. that's the vibe ☾",
                rect(x0 + 54.0, cy - 10.0, w - 70.0, 22.0),
                Font::Mono,
                14.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                rgb(CREAM),
                Align::Leading,
                false,
            );
        } else if !crate::app::hotkey_ok() {
            self.text(
                "\u{E7BA}",
                rect(x0 + 18.0, cy - 11.0, 26.0, 24.0),
                Font::Icons,
                18.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgb(PEACH),
                Align::Center,
                false,
            );
            self.text(
                "another app already uses win + shift + I. use the ◐ tray menu → Toggle last window.",
                rect(x0 + 54.0, cy - 17.0, w - 70.0, 40.0),
                Font::Mono,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgb(PEACH),
                Align::Leading,
                true,
            );
        } else {
            // spinner: 8 dots chasing each other
            let (sx, sy) = (x0 + 31.0, cy);
            for i in 0..8 {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                let head = (self.t * 1.25).fract() * 8.0;
                let age = (head - i as f32).rem_euclid(8.0) / 8.0;
                self.circle(
                    sx + a.cos() * 8.0,
                    sy + a.sin() * 8.0,
                    1.8,
                    rgba(CREAM, 1.0 - age * 0.8),
                );
            }
            self.text(
                "waiting for your first win + shift + I…",
                rect(x0 + 54.0, cy - 9.0, w - 70.0, 20.0),
                Font::Mono,
                13.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                rgba(DIM.0, DIM.1),
                Align::Leading,
                false,
            );
        }
        y += 58.0 + 12.0;

        // launch at sign-in
        let card = rect(x0, y, w, 64.0);
        self.glass_card(card);
        self.text(
            "\u{E7E8}",
            rect(x0 + 16.0, y + 21.0, 24.0, 22.0),
            Font::Icons,
            16.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgb(PEACH),
            Align::Center,
            false,
        );
        self.text(
            "Launch at sign-in",
            rect(x0 + 52.0, y + 13.0, 400.0, 20.0),
            Font::Ui,
            13.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            rgb(CREAM),
            Align::Leading,
            false,
        );
        self.text(
            "Keep ◐ in your tray after restarts.",
            rect(x0 + 52.0, y + 33.0, 400.0, 18.0),
            Font::Ui,
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgba(DIM.0, DIM.1),
            Align::Leading,
            false,
        );
        let on = self.g.launch_at_login;
        let sw = rect(x0 + w - 18.0 - 44.0, y + 21.0, 44.0, 22.0);
        let hot = self.is_hot(Action::ToggleLaunch);
        let track = if on {
            rgb(HOT_PINK)
        } else {
            rgba(0xFFFFFF, if hot { 0.32 } else { 0.22 })
        };
        self.fill_round(sw, 11.0, track);
        let kx = if on { sw.right - 11.0 } else { sw.left + 11.0 };
        self.circle(kx, sw.top + 11.0, 8.0, rgb(CREAM));
        self.hit(rect(card.left, card.top, w, 64.0), Action::ToggleLaunch);
        y += 64.0 + 16.0;

        self.text(
            "tip: everything lives in the ◐ tray icon (it may hide under the ^ arrow). reopen this guide from there anytime.",
            rect(x0, y, w, 34.0),
            Font::Mono,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgba(DIM.0, DIM.1),
            Align::Leading,
            true,
        );
    }

    fn step(&self, step: usize) {
        match step {
            0 => self.welcome(),
            1 => self.privacy(),
            _ => self.try_it(),
        }
    }

    fn footer(&self) {
        let y = H - 22.0 - 36.0;
        let step = self.g.step;
        let mut x = 28.0;
        for i in 0..STEPS {
            let active = i == step;
            let w = if active { 22.0 } else { 7.0 };
            self.fill_round(
                rect(x, y + 14.5, w, 7.0),
                3.5,
                if active { rgb(HOT_PINK) } else { rgba(0xFFFFFF, 0.28) },
            );
            x += w + 8.0;
        }
        self.text(
            &format!("step {}/{}", step + 1, STEPS),
            rect(x + 4.0, y + 10.0, 120.0, 16.0),
            Font::Mono,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            rgba(DIM.0, DIM.1),
            Align::Leading,
            false,
        );

        let last = step == STEPS - 1;
        let label = if last { "Start inverting  ☾" } else { "Continue" };
        let (tw, _) = self.g.measure(label, Font::Ui, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let bw = (tw + 40.0).max(110.0);
        let next = rect(W - 28.0 - bw, y, bw, 36.0);
        self.button(next, label, true, Action::Next);
        if step > 0 {
            self.button(
                rect(next.left - 10.0 - 86.0, y, 86.0, 36.0),
                "Back",
                false,
                Action::Back,
            );
        }
    }
}

impl Guide {
    fn paint(&mut self) {
        if self.ensure_res().is_err() {
            return;
        }
        self.hits.borrow_mut().clear();
        let res = self.res.as_ref().unwrap();
        let t = self.start.elapsed().as_secs_f32();
        let result = unsafe {
            res.rt.BeginDraw();
            res.rt.SetTransform(&Matrix3x2::identity());
            res.rt.Clear(Some(&rgb(NIGHT)));

            let base = Dc {
                g: self,
                r: res,
                t,
                interactive: true,
                ox: 0.0,
            };
            base.background();

            // slide + fade between steps
            let p = ease(self.transition_start.elapsed().as_secs_f32() / 0.42);
            let slide = 46.0;
            if let Some(from) = self.from_step.filter(|_| p < 1.0) {
                let ox = -self.dir * slide * p;
                let dc = Dc {
                    g: self,
                    r: res,
                    t,
                    interactive: false,
                    ox,
                };
                draw_with(&res.rt, ox, 1.0 - p, || dc.step(from));
            }
            let ox = if p < 1.0 && self.from_step.is_some() {
                self.dir * slide * (1.0 - p)
            } else {
                0.0
            };
            let opacity = if self.from_step.is_some() { p } else { 1.0 };
            let dc = Dc {
                g: self,
                r: res,
                t,
                interactive: true,
                ox,
            };
            draw_with(&res.rt, ox, opacity, || dc.step(self.step));

            base.footer();
            res.rt.EndDraw(None, None)
        };
        if result.is_err() {
            // D2DERR_RECREATE_TARGET (device lost, driver update...): rebuild next frame
            self.res = None;
        }
    }
}

/// Draws `f` translated by `ox` at the given opacity.
fn draw_with(rt: &ID2D1HwndRenderTarget, ox: f32, opacity: f32, f: impl FnOnce()) {
    unsafe {
        rt.SetTransform(&Matrix3x2::translation(ox, 0.0));
        let layered = opacity < 0.999;
        if layered {
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 2e6, 2e6),
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.max(0.0),
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            rt.PushLayer(&params, None);
        }
        f();
        if layered {
            rt.PopLayer();
        }
        rt.SetTransform(&Matrix3x2::identity());
    }
}

unsafe extern "system" fn guide_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe { BeginPaint(hwnd, &mut ps) };
            with_guide(|g| g.paint());
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wp.0 == ANIM_TIMER => {
            // Skip work while minimised.
            if !unsafe { IsIconic(hwnd) }.as_bool() {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            with_guide(|g| {
                if let Some(res) = &g.res {
                    let w = (lp.0 & 0xFFFF) as u32;
                    let h = ((lp.0 >> 16) & 0xFFFF) as u32;
                    unsafe {
                        let _ = res.rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = unsafe { &*(lp.0 as *const RECT) };
            with_guide(|g| g.res = None); // rebuild at the new DPI
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_guide(|g| {
                if !g.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    g.tracking_mouse = true;
                }
                let (x, y) = g.dip_point(lp);
                let hot = g.hit(x, y);
                if hot != g.hot {
                    g.hot = hot;
                    g.invalidate();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_guide(|g| {
                g.tracking_mouse = false;
                g.hot = None;
                g.pressed = None;
                g.invalidate();
            });
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let hot = with_guide(|g| g.hot.is_some()).unwrap_or(false);
            unsafe {
                let cursor = LoadCursorW(None, if hot { IDC_HAND } else { IDC_ARROW }).unwrap_or_default();
                SetCursor(Some(cursor));
            }
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            with_guide(|g| {
                let (x, y) = g.dip_point(lp);
                g.pressed = g.hit(x, y);
                g.invalidate();
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let action = with_guide(|g| {
                let (x, y) = g.dip_point(lp);
                let up = g.hit(x, y);
                let pressed = g.pressed.take();
                g.invalidate();
                up.filter(|a| Some(*a) == pressed)
            })
            .flatten();
            if let Some(a) = action {
                with_guide(|g| g.perform(a));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            with_guide(|g| match vk {
                VK_RETURN | VK_RIGHT => g.next(),
                VK_LEFT | VK_BACK => g.back(),
                VK_ESCAPE => {
                    if g.step > 0 {
                        g.back()
                    } else {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                }
                _ => {}
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            // There's no permission step on Windows, so closing the guide counts as done.
            settings::set_onboarding_done();
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), ANIM_TIMER);
            }
            GUIDE.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    *g = None;
                } else {
                    // Destroyed from inside a with_guide call: clear right after it returns.
                    DEFERRED_CLEAR.with(|d| d.set(true));
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

thread_local! {
    static DEFERRED_CLEAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Called from the message loop: finishes a teardown that couldn't happen mid-borrow.
pub fn pump() {
    if DEFERRED_CLEAR.with(|d| d.replace(false)) {
        GUIDE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                *g = None;
            }
        });
    }
}
