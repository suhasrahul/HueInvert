//! One inverted window: Windows.Graphics.Capture → D3D11 shader → click-through overlay.
//! (Port of InvertSession.swift + OverlayWindow.swift.)
//!
//! Threading: frames arrive on a thread-pool thread (free-threaded frame pool) and are
//! rendered + presented right there. Window tracking (position, z-order, visibility) runs
//! on the UI thread, driven by WinEvent hooks instead of polling.

use std::sync::{Arc, Mutex, Once};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_FLAG, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{IInspectable, Interface, Result, w};

use crate::gpu::{Analyzer, Gpu};

pub const WM_APP_SESSION_READY: u32 = WM_APP + 2;
pub const WM_APP_SESSION_ENDED: u32 = WM_APP + 3;

const PIXEL_FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const OVERLAY_CLASS: windows::core::PCWSTR = w!("HueInvert.Overlay");

/// State shared with the capture thread.
struct Shared {
    swap_chain: IDXGISwapChain1,
    swap_size: (u32, u32),
    pool_size: SizeInt32,
    stopped: bool,
    ready_posted: bool,
    analyzer: Analyzer,
}
unsafe impl Send for Shared {}

/// HWNDs are plain handles; safe to pass between threads as integers.
#[derive(Clone, Copy)]
struct SendHwnd(isize);
unsafe impl Send for SendHwnd {}
unsafe impl Sync for SendHwnd {}
impl SendHwnd {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

pub struct Session {
    target: HWND,
    overlay: HWND,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    capture: GraphicsCaptureSession,
    frame_token: i64,
    closed_token: i64,
    shared: Arc<Mutex<Shared>>,
    _dcomp_target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    hooks: Vec<HWINEVENTHOOK>,
    has_frame: bool,
    shown: bool,
    last_rect: RECT,
    ended: bool,
}

fn register_overlay_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: OVERLAY_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    });
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Visible bounds in physical pixels (excludes the invisible resize borders).
pub fn frame_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some(rect)
}

pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0 }
}

fn is_topmost(hwnd: HWND) -> bool {
    unsafe { (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0 }
}

impl Session {
    pub fn start(
        gpu: &Arc<Gpu>,
        notify: HWND,
        target: HWND,
        pid: u32,
        hook_proc: windows::Win32::UI::Accessibility::WINEVENTPROC,
    ) -> Result<Session> {
        register_overlay_class();

        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(target)? };
        let size = item.Size()?;

        // Transparent, click-through, never-activating, not in the taskbar or Alt+Tab.
        let overlay = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                OVERLAY_CLASS,
                w!("HueInvert overlay"),
                WS_POPUP,
                0,
                0,
                size.Width.max(1),
                size.Height.max(1),
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        let result = Self::start_with_overlay(gpu, notify, target, pid, hook_proc, item, size, overlay);
        if result.is_err() {
            unsafe {
                let _ = DestroyWindow(overlay);
            }
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn start_with_overlay(
        gpu: &Arc<Gpu>,
        notify: HWND,
        target: HWND,
        pid: u32,
        hook_proc: windows::Win32::UI::Accessibility::WINEVENTPROC,
        item: GraphicsCaptureItem,
        size: SizeInt32,
        overlay: HWND,
    ) -> Result<Session> {
        unsafe {
            let _ = SetLayeredWindowAttributes(overlay, COLORREF(0), 255, LWA_ALPHA);
            // Keep the overlay out of screenshots / recordings (like sharingType = .none on macOS).
            let _ = SetWindowDisplayAffinity(overlay, WDA_EXCLUDEFROMCAPTURE);
        }

        let swap_chain = gpu.create_swap_chain(size.Width as u32, size.Height as u32)?;
        let (dcomp_target, visual) = unsafe {
            let t = gpu.dcomp.CreateTargetForHwnd(overlay, true)?;
            let v = gpu.dcomp.CreateVisual()?;
            v.SetContent(&swap_chain)?;
            t.SetRoot(&v)?;
            gpu.dcomp.Commit()?;
            (t, v)
        };

        let shared = Arc::new(Mutex::new(Shared {
            swap_chain,
            swap_size: (size.Width.max(1) as u32, size.Height.max(1) as u32),
            pool_size: size,
            stopped: false,
            ready_posted: false,
            analyzer: Analyzer::default(),
        }));

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&gpu.winrt_device, PIXEL_FORMAT, 2, size)?;
        let capture = pool.CreateCaptureSession(&item)?;
        // Newer-Windows niceties; harmless if unsupported.
        let _ = capture.SetIsCursorCaptureEnabled(false);
        let _ = capture.SetIsBorderRequired(false);

        let frame_token = {
            let shared = shared.clone();
            let gpu = gpu.clone();
            let notify = SendHwnd(notify.0 as isize);
            let target_id = target.0 as isize;
            pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                move |pool, _| {
                    if let Some(pool) = pool.as_ref() {
                        on_frame(pool, &gpu, &shared, notify, target_id);
                    }
                    Ok(())
                },
            ))?
        };
        let closed_token = {
            let notify = SendHwnd(notify.0 as isize);
            let target_id = target.0 as isize;
            item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(
                move |_, _| {
                    unsafe {
                        let _ = PostMessageW(
                            Some(notify.hwnd()),
                            WM_APP_SESSION_ENDED,
                            WPARAM(target_id as usize),
                            LPARAM(0),
                        );
                    }
                    Ok(())
                },
            ))?
        };

        capture.StartCapture()?;

        // Follow the target via WinEvents from its process (delivered on our UI thread).
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let ranges = [
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER), // destroy, show, hide, reorder
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        let hooks = ranges
            .iter()
            .map(|&(min, max)| unsafe { SetWinEventHook(min, max, None, hook_proc, pid, 0, flags) })
            .filter(|h| !h.is_invalid())
            .collect();

        let mut session = Session {
            target,
            overlay,
            item,
            pool,
            capture,
            frame_token,
            closed_token,
            shared,
            _dcomp_target: dcomp_target,
            _visual: visual,
            hooks,
            has_frame: false,
            shown: false,
            last_rect: RECT::default(),
            ended: false,
        };
        session.sync();
        Ok(session)
    }

    /// First frame is on screen: show the overlay.
    pub fn mark_ready(&mut self) {
        self.has_frame = true;
        self.sync();
    }

    /// Puts the overlay exactly over the target and directly above it in z-order.
    /// Returns false if the target window is gone.
    pub fn sync(&mut self) -> bool {
        if self.ended {
            return false;
        }
        unsafe {
            if !IsWindow(Some(self.target)).as_bool() {
                return false;
            }
            let visible =
                IsWindowVisible(self.target).as_bool() && !IsIconic(self.target).as_bool() && !is_cloaked(self.target);
            let Some(rect) = frame_bounds(self.target).filter(|_| visible && self.has_frame) else {
                if self.shown {
                    let _ = ShowWindow(self.overlay, SW_HIDE);
                    self.shown = false;
                }
                return true;
            };

            // Match the target's always-on-top band first.
            let target_top = is_topmost(self.target);
            if target_top != is_topmost(self.overlay) {
                let band = if target_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
                let _ = SetWindowPos(
                    self.overlay,
                    Some(band),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }

            // SetWindowPos(insert_after = X) places us directly *below* X, so use the window
            // that is currently directly above the target.
            let above = GetWindow(self.target, GW_HWNDPREV).ok();
            let insert_after = match above {
                Some(h) if h == self.overlay => None, // already in place
                Some(h) if is_topmost(h) && !target_top => Some(HWND_TOP),
                Some(h) => Some(h),
                None => Some(if target_top { HWND_TOPMOST } else { HWND_TOP }),
            };

            let moved = rect != self.last_rect;
            if !moved && insert_after.is_none() && self.shown {
                return true;
            }
            let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            if insert_after.is_none() {
                flags |= SWP_NOZORDER;
            }
            let _ = SetWindowPos(
                self.overlay,
                insert_after,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                flags,
            );
            self.last_rect = rect;
            self.shown = true;
        }
        true
    }

    pub fn stop(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        if let Ok(mut s) = self.shared.lock() {
            s.stopped = true;
        }
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            let _ = ShowWindow(self.overlay, SW_HIDE);
        }
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.capture.Close();
        let _ = self.pool.Close();
        unsafe {
            let _ = DestroyWindow(self.overlay);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

fn on_frame(pool: &Direct3D11CaptureFramePool, gpu: &Gpu, shared: &Mutex<Shared>, notify: SendHwnd, target_id: isize) {
    let Ok(frame) = pool.TryGetNextFrame() else { return };
    let Ok(mut st) = shared.lock() else { return };
    if st.stopped {
        return;
    }
    let result = (|| -> Result<SizeInt32> {
        let content = frame.ContentSize()?;
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };

        // The pool texture can be larger than the window right after a shrink.
        let w = (content.Width.max(1) as u32).min(desc.Width);
        let h = (content.Height.max(1) as u32).min(desc.Height);
        if (w, h) != st.swap_size {
            unsafe {
                st.swap_chain
                    .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?
            };
            st.swap_size = (w, h);
        }
        let crop = [0.0, 0.0, w as f32 / desc.Width as f32, h as f32 / desc.Height as f32];
        let keep = if crate::settings::keep_pictures() {
            gpu.find_pictures(&mut st.analyzer, &texture, w, h).unwrap_or_else(|e| {
                crate::log(&format!("picture detection failed: {e}"));
                Vec::new()
            })
        } else {
            Vec::new()
        };
        gpu.render(&texture, crop, &keep, &st.swap_chain)?;
        Ok(content)
    })();
    let _ = frame.Close();

    match result {
        Ok(content) => {
            if !st.ready_posted {
                st.ready_posted = true;
                unsafe {
                    let _ = PostMessageW(
                        Some(notify.hwnd()),
                        WM_APP_SESSION_READY,
                        WPARAM(target_id as usize),
                        LPARAM(0),
                    );
                }
            }
            if content.Width > 0
                && content.Height > 0
                && (content.Width != st.pool_size.Width || content.Height != st.pool_size.Height)
            {
                st.pool_size = content;
                let _ = pool.Recreate(&gpu.winrt_device, PIXEL_FORMAT, 2, content);
            }
        }
        Err(e) => {
            crate::log(&format!("render failed: {e}"));
            if !st.ready_posted {
                // Never got going: tell the UI thread to tear the session down.
                st.stopped = true;
                unsafe {
                    let _ = PostMessageW(
                        Some(notify.hwnd()),
                        WM_APP_SESSION_ENDED,
                        WPARAM(target_id as usize),
                        LPARAM(0),
                    );
                }
            }
        }
    }
}
