//! App state, hidden message window, hotkey, tray menu, WinEvent routing.
//! (Port of AppDelegate.swift + WindowLocator.swift + HotKey.swift.)

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{NIN_SELECT, NINF_KEY};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::gpu::Gpu;
use crate::session::{self, Session, WM_APP_SESSION_ENDED, WM_APP_SESSION_READY};
use crate::tray::{self, MenuCommand, Tray, WM_APP_TRAY};
use crate::{onboarding, settings};

pub const APP_CLASS: PCWSTR = w!("HueInvert.App");
/// Sent by a second launch: "show the setup guide".
pub const WM_APP_SHOW_GUIDE: u32 = WM_APP + 4;

const HOTKEY_ID: i32 = 1;
const SYNC_TIMER: usize = 1;
/// Retries adding the tray icon while the taskbar isn't up yet (early at sign-in).
const TRAY_RETRY_TIMER: usize = 2;
const TRAY_RETRY_MS: u32 = 2000;
/// Safety net for z-order changes no WinEvent tells us about.
const SYNC_INTERVAL_MS: u32 = 250;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the app state. Returns None if the state is already borrowed further up
/// the stack (re-entrant message dispatch); callers treat that as "skip this one".
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

pub struct App {
    hwnd: HWND,
    gpu: Option<Arc<Gpu>>,
    tray: Tray,
    sessions: HashMap<isize, Session>,
    /// Last foreground window that isn't ours: what "Toggle" in the tray menu acts on.
    last_target: Option<HWND>,
    fg_hook: HWINEVENTHOOK,
    hotkey_ok: bool,
    taskbar_created: u32,
}

fn key(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn beep() {
    unsafe {
        let _ = MessageBeep(MB_OK);
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The top-level window to invert for `hwnd`, or None if it's ours, the desktop, the taskbar,
/// or too small to matter.
fn pick_target(hwnd: HWND) -> Option<HWND> {
    if hwnd.is_invalid() {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_invalid() || !unsafe { IsWindowVisible(root) }.as_bool() {
        return None;
    }
    if window_pid(root) == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let class = class_name(root);
    const SHELL: [&str; 6] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow", // Start, Search, Action Center
        "XamlExplorerHostIslandWindow",
    ];
    if SHELL.contains(&class.as_str()) {
        return None;
    }
    let rect = session::frame_bounds(root)?;
    if rect.right - rect.left <= 40 || rect.bottom - rect.top <= 40 {
        return None;
    }
    Some(root)
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    with_app(|app| app.on_win_event(event, hwnd, id_object, id_child));
}

impl App {
    pub fn create() -> Result<HWND> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(app_proc),
                hInstance: instance.into(),
                lpszClassName: APP_CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc);
            // A hidden top-level window (not HWND_MESSAGE: those miss the TaskbarCreated broadcast).
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                APP_CLASS,
                w!("HueInvert"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;

            let gpu = match Gpu::new() {
                Ok(g) => Some(Arc::new(g)),
                Err(e) => {
                    crate::log(&format!("GPU setup failed: {e}"));
                    None
                }
            };

            let hotkey_ok =
                RegisterHotKey(Some(hwnd), HOTKEY_ID, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 'I' as u32).is_ok();
            let fg_hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );

            let app = App {
                hwnd,
                gpu,
                tray: Tray::new(hwnd),
                sessions: HashMap::new(),
                last_target: pick_target(GetForegroundWindow()),
                fg_hook,
                hotkey_ok,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            };
            if !hotkey_ok {
                app.tray.notify(
                    "Alt + Shift + I is taken",
                    "Another app already uses that shortcut. You can still invert from the ◐ tray menu.",
                );
            }
            if !app.tray.added {
                SetTimer(Some(hwnd), TRAY_RETRY_TIMER, TRAY_RETRY_MS, None);
            }
            if app.gpu.is_none() {
                app.tray.notify(
                    "HueInvert can't start the GPU",
                    "Direct3D 11 isn't available on this PC.",
                );
            }
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            Ok(hwnd)
        }
    }

    /// Tells the user the app is running (the tray icon is often hidden in the ^ overflow).
    pub fn announce_running(&self) {
        let body = if self.hotkey_ok {
            "Press Alt + Shift + I to invert the window in front. Find ◐ in the tray (click ^ if it's hidden)."
        } else {
            "Find ◐ in the tray (click ^ if it's hidden) to invert a window."
        };
        self.tray.notify("HueInvert is running", body);
    }

    fn update_tip(&self) {
        let n = self.sessions.len();
        let tip = match n {
            0 => "HueInvert".to_string(),
            1 => "HueInvert: 1 window inverted".to_string(),
            n => format!("HueInvert: {n} windows inverted"),
        };
        self.tray.set_tip(&tip);
    }

    pub fn toggle(&mut self, hwnd: Option<HWND>) {
        let Some(target) = hwnd.and_then(pick_target) else {
            beep();
            return;
        };
        if let Some(mut s) = self.sessions.remove(&key(target)) {
            s.stop();
            self.after_sessions_changed();
            return;
        }
        let Some(gpu) = self.gpu.clone() else {
            beep();
            return;
        };
        match Session::start(&gpu, self.hwnd, target, window_pid(target), Some(win_event_proc)) {
            Ok(s) => {
                self.sessions.insert(key(target), s);
                self.after_sessions_changed();
                onboarding::notify_inverted();
            }
            Err(e) => {
                crate::log(&format!("failed to start capture: {e}"));
                beep();
                self.tray.notify("Couldn't invert that window", &e.message());
            }
        }
    }

    fn end(&mut self, target: isize) {
        if let Some(mut s) = self.sessions.remove(&target) {
            s.stop();
            self.after_sessions_changed();
        }
    }

    pub fn restore_all(&mut self) {
        for (_, mut s) in self.sessions.drain() {
            s.stop();
        }
        self.after_sessions_changed();
    }

    fn after_sessions_changed(&mut self) {
        unsafe {
            if self.sessions.is_empty() {
                let _ = KillTimer(Some(self.hwnd), SYNC_TIMER);
            } else {
                SetTimer(Some(self.hwnd), SYNC_TIMER, SYNC_INTERVAL_MS, None);
            }
        }
        self.update_tip();
    }

    fn sync_all(&mut self) {
        let gone: Vec<isize> = self
            .sessions
            .iter_mut()
            .filter_map(|(k, s)| (!s.sync()).then_some(*k))
            .collect();
        for k in gone {
            self.end(k);
        }
    }

    fn on_win_event(&mut self, event: u32, hwnd: HWND, id_object: i32, id_child: i32) {
        if event == EVENT_SYSTEM_FOREGROUND {
            if let Some(t) = pick_target(hwnd) {
                self.last_target = Some(t);
            }
            self.sync_all(); // something new is on top: restack overlays
            return;
        }
        if event == EVENT_OBJECT_REORDER {
            self.sync_all();
            return;
        }
        if id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
            return;
        }
        let k = key(hwnd);
        if !self.sessions.contains_key(&k) {
            return;
        }
        if event == EVENT_OBJECT_DESTROY {
            if self.last_target == Some(hwnd) {
                self.last_target = None;
            }
            self.end(k);
            return;
        }
        let alive = self.sessions.get_mut(&k).map(|s| s.sync()).unwrap_or(true);
        if !alive {
            self.end(k);
        }
    }

    fn shutdown(&mut self) {
        self.restore_all();
        self.tray.remove();
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
            if !self.fg_hook.is_invalid() {
                let _ = UnhookWinEvent(self.fg_hook);
            }
        }
    }
}

fn open_tray_menu(hwnd: HWND) {
    // Gather what the menu needs, then release the borrow: the menu runs a modal loop.
    let Some((count, can_toggle)) = with_app(|a| {
        let can = a.last_target.is_some_and(|t| unsafe { IsWindow(Some(t)) }.as_bool());
        (a.sessions.len(), can)
    }) else {
        return;
    };
    let launch = settings::launch_at_login();
    match tray::show_menu(hwnd, count, can_toggle, launch) {
        Some(MenuCommand::Toggle) => {
            with_app(|a| {
                let t = a.last_target;
                a.toggle(t)
            });
        }
        Some(MenuCommand::RestoreAll) => {
            with_app(|a| a.restore_all());
        }
        Some(MenuCommand::Guide) => onboarding::show(Some(0)),
        Some(MenuCommand::LaunchAtLogin) => {
            settings::set_launch_at_login(!launch);
            onboarding::refresh();
        }
        Some(MenuCommand::Quit) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        None => {}
    }
}

unsafe extern "system" fn app_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wp.0 as i32 == HOTKEY_ID => {
            let fg = unsafe { GetForegroundWindow() };
            with_app(|a| a.toggle(Some(fg)));
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = (lp.0 & 0xFFFF) as u32;
            if event == WM_CONTEXTMENU || event == NIN_SELECT || event == (NIN_SELECT | NINF_KEY) {
                open_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_APP_SESSION_READY => {
            with_app(|a| {
                if let Some(s) = a.sessions.get_mut(&(wp.0 as isize)) {
                    s.mark_ready();
                }
            });
            LRESULT(0)
        }
        WM_APP_SESSION_ENDED => {
            with_app(|a| a.end(wp.0 as isize));
            LRESULT(0)
        }
        WM_APP_SHOW_GUIDE => {
            onboarding::show(Some(0));
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TRAY_RETRY_TIMER => {
            with_app(|a| {
                if a.tray.add() {
                    a.tray.added = true;
                    unsafe {
                        let _ = KillTimer(Some(a.hwnd), TRAY_RETRY_TIMER);
                    }
                    a.update_tip();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == SYNC_TIMER => {
            with_app(|a| a.sync_all());
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            with_app(|a| {
                a.tray.refresh_icon();
                a.sync_all();
            });
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DESTROY => {
            with_app(|a| a.shutdown());
            onboarding::close();
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            let is_taskbar_created = with_app(|a| msg == a.taskbar_created && a.taskbar_created != 0).unwrap_or(false);
            if is_taskbar_created {
                with_app(|a| {
                    a.tray.added = a.tray.add();
                    a.update_tip();
                });
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }
}

/// Whether the hotkey is registered (the guide shows a warning if not).
pub fn hotkey_ok() -> bool {
    with_app(|a| a.hotkey_ok).unwrap_or(true)
}
