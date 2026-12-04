//! HueInvert for Windows: hue-preserving per-window invert.
//!
//!   target window ──Windows.Graphics.Capture──▶ D3D11 texture ──HLSL──▶ overlay window
//!     (real app)       (GPU, zero-copy)                         shader   (click-through,
//!                                                                         stacked right above)

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod onboarding;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod tray;

#[cfg(not(windows))]
fn main() {
    eprintln!("HueInvert for Windows only builds for Windows targets (the macOS app lives in ../Sources).");
}

/// Debug log, visible in DebugView / a debugger. Never written to disk.
#[cfg(windows)]
pub fn log(msg: &str) {
    let text = windows::core::HSTRING::from(format!("HueInvert: {msg}\n"));
    unsafe { windows::Win32::System::Diagnostics::Debug::OutputDebugStringW(&text) };
}

#[cfg(windows)]
fn main() {
    use windows::Graphics::Capture::GraphicsCaptureSession;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    // Started by the sign-in entry (quiet) or by the user (show that we're running).
    let autostart = std::env::args().any(|a| a.eq_ignore_ascii_case(settings::AUTOSTART_ARG));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // One copy at a time; a second launch brings up the guide in the running one.
        let _mutex = CreateMutexW(None, false, w!("Local\\HueInvert.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !autostart {
                // The running copy may still be starting up: give it a few seconds.
                for _ in 0..30 {
                    if let Ok(existing) = FindWindowW(app::APP_CLASS, None) {
                        // Only the process the user launched may take the foreground; hand that
                        // right to the running copy so its guide window comes to the front.
                        let mut pid = 0;
                        GetWindowThreadProcessId(existing, Some(&mut pid));
                        let _ = AllowSetForegroundWindow(pid);
                        let _ = PostMessageW(Some(existing), app::WM_APP_SHOW_GUIDE, WPARAM(0), LPARAM(0));
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            return;
        }

        let _ = RoInitialize(RO_INIT_SINGLETHREADED);

        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            MessageBoxW(
                None,
                w!("HueInvert needs Windows 10 version 2004 or later (Windows 11 recommended)."),
                w!("HueInvert"),
                MB_OK | MB_ICONINFORMATION,
            );
            return;
        }

        // Windows 11: ask (once, silently for unpackaged apps) to capture without the yellow
        // border. Fire-and-forget; on Windows 10 this just fails and the border stays.
        if let Ok(op) = windows::Graphics::Capture::GraphicsCaptureAccess::RequestAccessAsync(
            windows::Graphics::Capture::GraphicsCaptureAccessKind::Borderless,
        ) {
            std::mem::forget(op);
        }

        if let Err(e) = app::App::create() {
            log(&format!("startup failed: {e}"));
            let text = windows::core::HSTRING::from(format!("HueInvert couldn't start.\n\n{}", e.message()));
            MessageBoxW(None, &text, w!("HueInvert"), MB_OK | MB_ICONERROR);
            return;
        }

        settings::repair_launch_at_login();

        if !settings::onboarding_done() {
            onboarding::show(None);
        } else if !autostart {
            app::with_app(|a| a.announce_running());
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            onboarding::pump();
        }
    }
}
