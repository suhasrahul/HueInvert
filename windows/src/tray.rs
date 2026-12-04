//! System-tray ◐ icon (the Windows equivalent of the macOS menu-bar item).

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_TRAY: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;

/// Draws "◐" (left half filled, ring around it) as an anti-aliased 32-bit icon.
pub fn half_circle_icon(size: i32, rgb: (u8, u8, u8)) -> Option<HICON> {
    let n = size as usize;
    let mut px = vec![0u32; n * n];
    let c = size as f32 / 2.0;
    let r_out = c - size as f32 * 0.06;
    let ring = (size as f32 * 0.1).max(1.25);
    const SS: usize = 4; // supersampling per axis
    for y in 0..n {
        for x in 0..n {
            let mut cover = 0.0f32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = x as f32 + (sx as f32 + 0.5) / SS as f32 - c;
                    let fy = y as f32 + (sy as f32 + 0.5) / SS as f32 - c;
                    let d = (fx * fx + fy * fy).sqrt();
                    let in_ring = d <= r_out && d >= r_out - ring;
                    let in_half = d <= r_out && fx <= 0.0;
                    if in_ring || in_half {
                        cover += 1.0;
                    }
                }
            }
            let a = cover / (SS * SS) as f32;
            if a > 0.0 {
                let pm = |v: u8| ((v as f32) * a).round() as u32; // premultiplied
                let alpha = (a * 255.0).round() as u32;
                px[y * n + x] = (alpha << 24) | (pm(rgb.0) << 16) | (pm(rgb.1) << 8) | pm(rgb.2);
            }
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, n * n);
        let mask = CreateBitmap(size, size, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

pub struct Tray {
    hwnd: HWND,
    icon: Option<HICON>,
    /// False until the taskbar accepted the icon.
    pub added: bool,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Self {
        let mut tray = Tray {
            hwnd,
            icon: None,
            added: false,
        };
        tray.added = tray.add();
        tray
    }

    fn make_icon(&mut self) -> HICON {
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd) }.max(96);
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
        let rgb = if crate::settings::taskbar_is_light() {
            (0x1A, 0x12, 0x30)
        } else {
            (0xFF, 0xF4, 0xE6)
        };
        if let Some(old) = self.icon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        self.icon = half_circle_icon(size, rgb);
        self.icon.unwrap_or_default()
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        nid
    }

    /// (Re-)adds the icon; also called when Explorer restarts ("TaskbarCreated").
    /// Returns false if the taskbar isn't ready yet (e.g. right after sign-in): retry later.
    pub fn add(&mut self) -> bool {
        let mut nid = self.data();
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.make_icon();
        copy_wide(&mut nid.szTip, "HueInvert");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                return false;
            }
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        }
        true
    }

    /// Theme or DPI changed: redraw the icon.
    pub fn refresh_icon(&mut self) {
        let mut nid = self.data();
        nid.uFlags = NIF_ICON;
        nid.hIcon = self.make_icon();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn set_tip(&self, tip: &str) {
        let mut nid = self.data();
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_wide(&mut nid.szTip, tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn notify(&self, title: &str, body: &str) {
        let mut nid = self.data();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, body);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn remove(&mut self) {
        let nid = self.data();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if let Some(icon) = self.icon.take() {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let mut i = 0;
    for u in s.encode_utf16() {
        if i + 1 >= dst.len() {
            break;
        }
        dst[i] = u;
        i += 1;
    }
    dst[i] = 0;
}

pub enum MenuCommand {
    Toggle,
    RestoreAll,
    Guide,
    LaunchAtLogin,
    Quit,
}

/// Shows the tray menu and returns the chosen command. Must not be called while holding
/// app state borrowed: TrackPopupMenu runs a modal message loop.
pub fn show_menu(hwnd: HWND, inverted: usize, can_toggle: bool, launch_at_login: bool) -> Option<MenuCommand> {
    use windows::core::HSTRING;
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let add = |id: usize, text: &str, flags: MENU_ITEM_FLAGS| {
            let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
        };
        let grey = |on: bool| if on { MF_STRING } else { MF_STRING | MF_GRAYED };
        add(1, "Toggle last window\tWin+Shift+I", grey(can_toggle));
        add(
            2,
            &format!("Restore all windows ({inverted} inverted)"),
            grey(inverted > 0),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add(3, "Welcome && setup guide…", MF_STRING);
        add(
            4,
            "Launch at sign-in",
            if launch_at_login {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add(5, "Quit HueInvert", MF_STRING);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match cmd.0 {
            1 => Some(MenuCommand::Toggle),
            2 => Some(MenuCommand::RestoreAll),
            3 => Some(MenuCommand::Guide),
            4 => Some(MenuCommand::LaunchAtLogin),
            5 => Some(MenuCommand::Quit),
            _ => None,
        }
    }
}
