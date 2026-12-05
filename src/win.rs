//! Small wrappers over the Windows APIs G-Islet needs: windows and monitors, keys, the shell,
//! icons, the taskbar, time zones and the file picker. Everything here is plain Win32/COM.

use eframe::egui::ColorImage;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDIBits,
    GetMonitorInfoW, GetObjectW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, IShellItem, IShellItemImageFactory, SHAppBarMessage, SHCreateItemFromParsingName,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetCursorPos, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible,
    SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SetWindowPos, ShowWindow,
};
use windows::core::{BOOL, HSTRING, PCWSTR, w};

// ---------- monitors ----------

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    /// Whole screen and the part not covered by the taskbar, in physical pixels.
    pub rect: RECT,
    pub work: RECT,
    pub primary: bool,
}

fn monitor_info(h: HMONITOR) -> Option<Monitor> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(h, &mut mi) }.as_bool().then_some(())?;
    Some(Monitor { rect: mi.rcMonitor, work: mi.rcWork, primary: mi.dwFlags & 1 != 0 })
}

/// All displays, main display first.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        if let Some(m) = monitor_info(h) {
            list.push(m);
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    list
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// The display to use: the one under the mouse, or display `index` (0 = main display).
pub fn pick_monitor(index: usize, follow_mouse: bool) -> Monitor {
    if follow_mouse {
        let (x, y) = cursor();
        if let Some(m) = monitor_info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }) {
            return m;
        }
    }
    let all = monitors();
    all.get(index).or(all.first()).copied().unwrap_or(Monitor {
        rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        work: RECT { left: 0, top: 0, right: 1920, bottom: 1040 },
        primary: true,
    })
}

// ---------- our own windows ----------

/// A top-level window of this thread (G-Islet's windows all belong to the UI thread) with this exact title.
pub fn own_window(title: &str) -> Option<HWND> {
    struct Find {
        title: Vec<u16>,
        pid: u32,
        tid: u32,
        out: Option<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
        let f = unsafe { &mut *(data.0 as *mut Find) };
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        // Only this thread's windows: reading the title of a window owned by another of our
        // threads sends it a message, which hangs if that thread never checks its messages.
        if pid == f.pid && tid == f.tid {
            let mut buf = [0u16; 64];
            let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
            if buf[..n] == f.title[..] {
                f.out = Some(h);
                return false.into();
            }
        }
        true.into()
    }
    let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    let mut f = Find { title: title.encode_utf16().collect(), pid: std::process::id(), tid, out: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut _ as isize));
    }
    f.out
}

/// Move a window (physical pixels) if it is not already there. Keeps it above other windows.
pub fn move_window(h: HWND, x: i32, y: i32) {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h, &mut r) }.is_ok() && r.left == x && r.top == y {
        return;
    }
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
}

/// Place and size a window (physical pixels), above other windows.
pub fn set_window_rect(h: HWND, x: i32, y: i32, w: i32, hgt: i32) {
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), x, y, w, hgt, SWP_NOACTIVATE) };
}

/// Place a window and keep it under all other windows, just above the desktop (desktop widgets).
pub fn set_window_rect_bottom(h: HWND, x: i32, y: i32, w: i32, hgt: i32) {
    use windows::Win32::UI::WindowsAndMessaging::HWND_BOTTOM;
    let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), x, y, w, hgt, SWP_NOACTIVATE) };
}

/// Limit a window (clicks and drawing) to these rectangles, relative to the window, in physical
/// pixels: the rest is click-through. None takes the limit away. `round` > 0 rounds the corners.
pub fn set_region(h: HWND, rects: Option<&[[i32; 4]]>, round: i32) {
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, RGN_OR, SetWindowRgn};
    unsafe {
        let Some(rects) = rects else {
            SetWindowRgn(h, None, true);
            return;
        };
        let all = CreateRectRgn(0, 0, 0, 0);
        for r in rects {
            let one = if round > 0 { CreateRoundRectRgn(r[0], r[1], r[2] + 1, r[3] + 1, 2 * round, 2 * round) } else { CreateRectRgn(r[0], r[1], r[2], r[3]) };
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(HGDIOBJ(one.0));
        }
        SetWindowRgn(h, Some(all), true); // Windows owns the region from here on
    }
}

/// Reserve (Some: left, top, right, bottom in physical pixels) or give back (None) a strip at the
/// top of the screen, like the taskbar does, so maximised windows stay clear of it.
pub fn appbar(h: HWND, rect: Option<[i32; 4]>) {
    use windows::Win32::UI::Shell::{ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage};
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: 0x8000 + 7, uEdge: ABE_TOP, ..Default::default() };
    unsafe {
        let Some([l, t, r, b]) = rect else {
            SHAppBarMessage(ABM_REMOVE, &mut d);
            return;
        };
        SHAppBarMessage(ABM_NEW, &mut d); // fails harmlessly when already registered
        d.rc = RECT { left: l, top: t, right: r, bottom: b };
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.bottom = d.rc.top + (b - t);
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

/// Blur what is behind the window (the glass theme). Uses the same undocumented call Windows'
/// own transparent surfaces use; it follows the window's region.
pub fn blur(h: HWND, on: bool) {
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Data {
        attribute: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetAttr = unsafe extern "system" fn(HWND, *mut Data) -> i32;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    // Not in user32.lib (undocumented), so it is looked up at run time; skipped if missing.
    let Some(f) = (unsafe { GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, windows::core::s!("SetWindowCompositionAttribute"))) }) else { return };
    let set: SetAttr = unsafe { std::mem::transmute(f) };
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    let mut a = Accent { state: if on { ACCENT_ENABLE_BLURBEHIND } else { 0 }, flags: 0, color: 0, animation: 0 };
    let mut d = Data { attribute: WCA_ACCENT_POLICY, data: &mut a as *mut Accent as *mut _, size: size_of::<Accent>() };
    unsafe { set(h, &mut d) };
}

/// Clicks on this window no longer take the focus away from the app in front (for the Dock).
pub fn no_activate(h: HWND, on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE};
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let flag = WS_EX_NOACTIVATE.0 as isize;
        SetWindowLongPtrW(h, GWL_EXSTYLE, if on { ex | flag } else { ex & !flag });
    }
}

/// No Windows 11 rounded corners or border on our own frameless windows; G-Islet draws its own shape.
pub fn plain_frame(h: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::Foundation::{LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOZORDER, WM_NCCALCSIZE};
    // winit gives frameless windows a drop-shadow hack that leaves a 1px non-client line on top.
    // Answering WM_NCCALCSIZE ourselves makes the whole window client area (we draw no shadow).
    unsafe extern "system" fn all_client(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        if msg == WM_NCCALCSIZE && wp.0 != 0 { LRESULT(0) } else { unsafe { DefSubclassProc(h, msg, wp, lp) } }
    }
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    unsafe {
        let _ = SetWindowSubclass(h, Some(all_client), 1, 0);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY, &DWMNCRP_DISABLED as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE as *const _ as _, 4);
    }
}

// ---------- fullscreen, idle ----------

/// True while a fullscreen app, game or presentation is in front.
pub fn fullscreen_app() -> bool {
    use windows::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(s) if s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
}

/// Seconds since the last key press or mouse move.
pub fn idle_secs() -> u32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        return 0;
    }
    unsafe { GetTickCount() }.wrapping_sub(li.dwTime) / 1000
}

// ---------- keys ----------

/// Press and release a key combination, e.g. `[VK_LWIN, VK_A]`.
pub fn send_keys(keys: &[VIRTUAL_KEY]) {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    };
    let mut inputs: Vec<INPUT> = keys.iter().map(|&k| key(k, false)).collect();
    inputs.extend(keys.iter().rev().map(|&k| key(k, true)));
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

pub mod keys {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    pub const START: &[VIRTUAL_KEY] = &[VK_LWIN];
    pub const QUICK_SETTINGS: &[VIRTUAL_KEY] = &[VK_LWIN, VK_A];
    pub const NOTIFICATIONS: &[VIRTUAL_KEY] = &[VK_LWIN, VK_N];
    pub const DESKTOP: &[VIRTUAL_KEY] = &[VK_LWIN, VK_D];
    pub const RECORD: &[VIRTUAL_KEY] = &[VK_LWIN, VK_SHIFT, VK_R];
    pub const RUN: &[VIRTUAL_KEY] = &[VK_LWIN, VK_R];
    pub const SEARCH: &[VIRTUAL_KEY] = &[VK_LWIN, VK_S];
}

/// Starting G-Islet again while it runs asks the running copy to open Settings, through this event.
pub mod show_settings {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject};
    use windows::core::w;
    const NAME: windows::core::PCWSTR = w!("Local\\G-Islet.ShowSettings");

    /// For the running copy: the event to watch (auto-reset, so each request is seen once).
    pub fn listen() -> Option<isize> {
        unsafe { CreateEventW(None, false, false, NAME) }.ok().map(|h| h.0 as isize)
    }
    pub fn requested(h: isize) -> bool {
        let r = unsafe { WaitForSingleObject(HANDLE(h as _), 0) };
        r == WAIT_OBJECT_0
    }
    /// For a second copy: tell the running one.
    pub fn request() {
        use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // We were just started by the user, so we may let the running copy come to the front.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        if let Ok(h) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, NAME) } {
            let _ = unsafe { SetEvent(h) };
        }
    }
}

/// Lock, sleep, sign out, restart and shut down, as on the Start menu. Apps with unsaved work can
/// still stop a sign-out or shutdown, like they can from Start (no forcing).
pub mod power {
    pub fn lock() {
        let _ = unsafe { windows::Win32::System::Shutdown::LockWorkStation() };
    }
    pub fn sleep() {
        let _ = unsafe { windows::Win32::System::Power::SetSuspendState(0, 0, 0) /* not hibernate, not forced, wake events on */ };
    }
    pub fn sign_out() {
        run(&["/l"]);
    }
    pub fn restart() {
        run(&["/r", "/t", "0"]);
    }
    pub fn shut_down() {
        run(&["/s", "/t", "0"]);
    }
    fn run(args: &[&str]) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("shutdown.exe").args(args).creation_flags(CREATE_NO_WINDOW).spawn();
    }
}

// ---------- shell ----------

/// Open a file, folder, program, shortcut or URI the way Explorer would.
pub fn open(target: &str) -> bool {
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}

pub fn reveal(p: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
}

/// The Downloads folder.
pub fn downloads_dir() -> Option<PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads)
}

pub fn pictures_dir() -> Option<PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures)
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// An app that is running with an icon in the Windows notification area (system tray).
pub struct TrayApp {
    pub name: String,
    pub exe: String,
    /// The icon Windows last saw, as PNG.
    pub png: Vec<u8>,
}

/// Apps with a tray icon that are running now. Windows 11 keeps every tray icon it has seen,
/// with a snapshot of the icon, under HKCU\Control Panel\NotifyIconSettings; only those whose
/// program is running are returned. Windows 10 has no such list, so it gets an empty one.
pub fn tray_apps() -> Vec<TrayApp> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let running = running_exes();
    let me = std::env::current_exe().map(|p| p.display().to_string().to_lowercase()).unwrap_or_default();
    let mut out: Vec<TrayApp> = Vec::new();
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings") else { return out };
    for key in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&key) else { continue };
        let Ok(raw) = k.get_value::<String, _>("ExecutablePath") else { continue };
        let exe = expand_known_folder(&raw);
        let low = exe.to_lowercase();
        if !running.contains(&low) || low == me || low.ends_with(r"\explorer.exe") || out.iter().any(|a| a.exe.to_lowercase() == low) {
            continue;
        }
        let tip: String = k.get_value("InitialTooltip").unwrap_or_default();
        let stem = std::path::Path::new(&exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = match tip.lines().next().map(str::trim) {
            Some(t) if !t.is_empty() => t.to_owned(),
            _ => stem,
        };
        let png = k.get_raw_value("IconSnapshot").map(|v| v.bytes.into_owned()).unwrap_or_default();
        out.push(TrayApp { name, exe, png });
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// "{6D809377-…}\VLC\vlc.exe" -> "C:\Program Files\VLC\vlc.exe".
fn expand_known_folder(path: &str) -> String {
    if let Some(rest) = path.strip_prefix('{')
        && let Some((id, tail)) = rest.split_once('}')
        && let Ok(guid) = windows::core::GUID::try_from(id)
        && let Some(dir) = known_folder(&guid)
    {
        return format!("{}{}", dir.display(), tail);
    }
    path.to_owned()
}

/// Full paths (lower case) of every program running now.
fn running_exes() -> std::collections::HashSet<String> {
    pids().into_iter().filter_map(crate::apps::exe_path).map(|p| p.to_lowercase()).collect()
}

/// Ids of every running process.
fn pids() -> Vec<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            out.push(e.th32ProcessID);
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out
}

/// Ends every process started from `exe` (like Task Manager's End task: unsaved work is lost).
pub fn end_task(exe: &str) {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    for pid in pids() {
        if crate::apps::exe_path(pid).is_some_and(|p| p.eq_ignore_ascii_case(exe)) {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(h, 1);
                    let _ = windows::Win32::Foundation::CloseHandle(h);
                }
            }
        }
    }
}

/// Two-letter country code from the Windows region, e.g. "SI".
pub fn country() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) } as usize;
    let s = String::from_utf16_lossy(&buf[..n.saturating_sub(1)]);
    s.rsplit('-').next().filter(|c| c.len() == 2).unwrap_or("US").to_uppercase()
}

/// An icon (or thumbnail) for a file, program, folder or `shell:AppsFolder\…` app, as RGBA.
/// Call from a thread that has COM initialised.
pub fn icon(target: &str, size: i32) -> Option<ColorImage> {
    use windows::Win32::Foundation::SIZE;
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(target), None).ok()?;
        let factory: IShellItemImageFactory = windows::core::Interface::cast(&item).ok()?;
        let bmp = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let img = bitmap_rgba(bmp, false);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        img
    }
}

/// What is on screen in this rectangle (physical pixels, virtual-desktop coordinates).
pub fn grab(left: i32, top: i32, w: i32, h: i32) -> Option<ColorImage> {
    use windows::Win32::Graphics::Gdi::{BitBlt, CAPTUREBLT, CreateCompatibleBitmap, GetDC, ReleaseDC, SRCCOPY, SelectObject};
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, HGDIOBJ(bmp.0));
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), left, top, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(mem, old);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let img = if ok { bitmap_rgba(bmp, true) } else { None };
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        img
    }
}

/// opaque ignores the alpha channel (screen captures have none worth keeping).
unsafe fn bitmap_rgba(bmp: HBITMAP, opaque: bool) -> Option<ColorImage> {
    let mut bm = BITMAP::default();
    if unsafe { GetObjectW(HGDIOBJ(bmp.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) } == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 || w > 16384 || h > 16384 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let dc = unsafe { CreateCompatibleDC(None) };
    let rows = unsafe { GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS) };
    let _ = unsafe { DeleteDC(dc) };
    if rows == 0 {
        return None;
    }
    let has_alpha = !opaque && px.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    // The shell hands back premultiplied or straight alpha depending on the icon; a colour brighter
    // than its alpha can only be straight. Reading straight as premultiplied gives bright jagged edges.
    let straight = has_alpha && px.as_chunks::<4>().0.iter().any(|p| p[0].max(p[1]).max(p[2]) > p[3]);
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // BGRA -> RGBA
        if !has_alpha {
            p[3] = 255;
        }
    }
    let size = [w as usize, h as usize];
    Some(if straight { ColorImage::from_rgba_unmultiplied(size, &px) } else { ColorImage::from_rgba_premultiplied(size, &px) })
}

/// What a `.lnk` shortcut points at, if anything.
pub fn shortcut_target(lnk: &Path) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = windows::core::Interface::cast(&link).ok()?;
        file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
    }
}

/// Let the user pick files. Runs a modal dialog; call from the UI thread.
pub fn pick_files(title: &str, filter_name: &str, pattern: &str) -> Vec<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    let mut out = Vec::new();
    unsafe {
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return out };
        let (name, spec) = (HSTRING::from(filter_name), HSTRING::from(pattern));
        let _ = dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }]);
        let _ = dlg.SetTitle(&HSTRING::from(title));
        if let Ok(o) = dlg.GetOptions() {
            let _ = dlg.SetOptions(o | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST);
        }
        if dlg.Show(None).is_err() {
            return out;
        }
        let Ok(items) = dlg.GetResults() else { return out };
        for i in 0..items.GetCount().unwrap_or(0) {
            if let Ok(p) = items.GetItemAt(i).and_then(|it| it.GetDisplayName(SIGDN_FILESYSPATH)) {
                if let Ok(s) = p.to_string() {
                    out.push(PathBuf::from(s));
                }
                CoTaskMemFree(Some(p.0 as _));
            }
        }
    }
    out
}

/// Drag a file out to Explorer, a mail, a chat… Runs the drag on its own OLE thread so the
/// app's window loop is never re-entered while the drag is going on.
pub fn drag_out(file: PathBuf) {
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::IDataObject;
        use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, OleInitialize, OleUninitialize};
        use windows::Win32::UI::Shell::{BHID_DataObject, SHDoDragDrop};
        if OleInitialize(None).is_err() {
            return;
        }
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file.as_os_str()), None)
            && let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)
        {
            let _ = SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
        }
        OleUninitialize();
    });
}

pub fn beep() {
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK);
    }
}

// ---------- the Windows taskbar ----------

fn taskbars() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
        let mut buf = [0u16; 32];
        let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "Shell_SecondaryTrayWnd" {
            unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(h);
        }
        true.into()
    }
    let mut v = Vec::new();
    if let Ok(h) = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) } {
        v.push(h);
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
        }
    }
    v
}

/// Window class of the window in front, e.g. "Shell_TrayWnd" for the taskbar.
pub fn foreground_class() -> String {
    let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// The Start menu, search or the taskbar itself is in use, so the taskbar must not be hidden now.
pub fn shell_ui_in_front() -> bool {
    matches!(foreground_class().as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow")
}

pub fn taskbar_autohide() -> bool {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) } as u32;
    state & ABS_AUTOHIDE != 0
}

fn set_taskbar_autohide(on: bool) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    if let Some(&h) = taskbars().first() {
        d.hWnd = h;
    }
    d.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

/// Hide the Windows taskbar (auto-hide + hidden, so the screen's full height is free) or bring
/// it back. `restore_autohide` is what auto-hide was before G-Islet changed it.
pub fn set_taskbar_hidden(hidden: bool, restore_autohide: bool) {
    if hidden {
        if !taskbar_autohide() {
            set_taskbar_autohide(true);
        }
        for h in taskbars() {
            if unsafe { IsWindowVisible(h) }.as_bool() {
                let _ = unsafe { ShowWindow(h, SW_HIDE) };
            }
        }
    } else {
        for h in taskbars() {
            let _ = unsafe { ShowWindow(h, SW_SHOW) };
        }
        set_taskbar_autohide(restore_autohide);
    }
}

// ---------- time zones ----------

#[derive(Clone)]
pub struct Zone {
    pub key: String,
    pub display: String,
}

/// Every Windows time zone, with its display name, e.g. "(UTC+09:00) Osaka, Sapporo, Tokyo".
pub fn zones() -> Vec<Zone> {
    let base = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones");
    let Ok(base) = base else { return Vec::new() };
    let mut v: Vec<Zone> = base
        .enum_keys()
        .flatten()
        .filter_map(|k| {
            let display: String = base.open_subkey(&k).ok()?.get_value("Display").ok()?;
            Some(Zone { key: k, display })
        })
        .collect();
    v.sort_by_key(|z| (zone_offset(&z.display), z.display.clone()));
    v
}

/// "(UTC+05:30) …" -> 330; "(UTC) …" -> 0.
fn zone_offset(display: &str) -> i32 {
    let s = display.get(4..10).unwrap_or("");
    let sign = if s.starts_with('-') { -1 } else { 1 };
    let h: i32 = s.get(1..3).and_then(|x| x.parse().ok()).unwrap_or(0);
    let m: i32 = s.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
    sign * (h * 60 + m)
}

/// The time now in a Windows time zone: (hour, minute). Daylight saving included.
pub fn time_in(zone_key: &str) -> Option<(u16, u16)> {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    use windows::Win32::System::Time::{DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx};
    let want: Vec<u16> = zone_key.encode_utf16().collect();
    for i in 0..1000 {
        let mut tz = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut tz) } != 0 {
            return None;
        }
        let n = tz.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(0);
        if tz.TimeZoneKeyName[..n] == want[..] {
            let utc = unsafe { GetSystemTime() };
            let mut local = Default::default();
            unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&tz), &utc, &mut local) }.ok()?;
            return Some((local.wHour, local.wMinute));
        }
    }
    None
}

/// Convert a UTC date-time to local time: (y, m, d, h, min).
pub fn utc_to_local(y: u16, m: u16, d: u16, h: u16, min: u16) -> (u16, u16, u16, u16, u16) {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let utc = SYSTEMTIME { wYear: y, wMonth: m, wDay: d, wHour: h, wMinute: min, ..Default::default() };
    let mut l = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTime(None, &utc, &mut l) }.is_err() {
        return (y, m, d, h, min);
    }
    (l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute)
}

/// Minutes the local clock is ahead of UTC right now (daylight saving included).
pub fn utc_offset_min() -> i32 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let mins = |t: &windows::Win32::Foundation::SYSTEMTIME| t.wHour as i32 * 60 + t.wMinute as i32;
    let mut d = mins(&l) - mins(&u);
    if l.wDay != u.wDay {
        // crossed midnight one way or the other
        d += if (l.wYear, l.wMonth, l.wDay) > (u.wYear, u.wMonth, u.wDay) { 1440 } else { -1440 };
    }
    d
}

/// Ask a window to close, minimise it, or bring it to the front.
pub mod window {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    fn hwnd(h: isize) -> HWND {
        HWND(h as _)
    }
    pub fn activate(h: isize) {
        let h = hwnd(h);
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
    }
    pub fn minimize(h: isize) {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)) };
    }
    pub fn close(h: isize) {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow() }.0 as isize
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tray_paths_expand_known_folders() {
        let p = super::expand_known_folder(r"{6D809377-6AF0-444B-8957-A3773F02200E}\VLC\vlc.exe");
        assert!(!p.starts_with('{') && p.ends_with(r"\VLC\vlc.exe"), "{p}");
        assert_eq!(super::expand_known_folder(r"C:\a\b.exe"), r"C:\a\b.exe");
    }

    #[test]
    fn zone_offsets_parse() {
        assert_eq!(super::zone_offset("(UTC+05:30) Chennai"), 330);
        assert_eq!(super::zone_offset("(UTC-03:00) Brasilia"), -180);
        assert_eq!(super::zone_offset("(UTC) Coordinated Universal Time"), 0);
    }
}
