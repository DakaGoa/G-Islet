//! Running app windows for the Dock, app icons, and screen time per app.

use eframe::egui::{self, ColorImage};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, GUID};

#[derive(Clone, Debug)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// What to open or ask an icon for: an exe path, or `shell:AppsFolder\<app id>` for Store apps.
    pub target: String,
}

impl Win {
    /// Short app name for screen time, e.g. "chrome" or the Store app's window title.
    pub fn app_name(&self) -> String {
        if self.target.starts_with("shell:") {
            return self.title.rsplit(" - ").next().unwrap_or(&self.title).to_owned();
        }
        std::path::Path::new(&self.target).file_stem().map_or_else(|| self.title.clone(), |s| s.to_string_lossy().into_owned())
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
pub struct ScreenTime {
    /// Local date "YYYY-MM-DD" the counts are for.
    pub day: String,
    pub secs: HashMap<String, u64>,
}

pub struct Apps {
    pub windows: Arc<Mutex<Vec<Win>>>,
    pub screen_time: Arc<Mutex<ScreenTime>>,
}

fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

impl Apps {
    /// `track` says whether screen time is counted (it can be turned off in Settings).
    pub fn spawn(ctx: egui::Context, track: Arc<std::sync::atomic::AtomicBool>) -> Self {
        let windows: Arc<Mutex<Vec<Win>>> = Arc::default();
        let mut st: ScreenTime = crate::store::load("screentime.json");
        if st.day != today() {
            st = ScreenTime { day: today(), ..Default::default() };
        }
        let screen_time = Arc::new(Mutex::new(st));
        let (w, s) = (windows.clone(), screen_time.clone());
        std::thread::spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
            let mut n = 0u64;
            loop {
                n += 1;
                let list = list_windows();
                let fg = crate::win::window::foreground();
                if track.load(std::sync::atomic::Ordering::Relaxed) && crate::win::idle_secs() < 120 {
                    let mut st = s.lock().unwrap();
                    if st.day != today() {
                        *st = ScreenTime { day: today(), ..Default::default() };
                    }
                    if let Some(app) = list.iter().find(|x| x.hwnd == fg) {
                        *st.secs.entry(app.app_name()).or_default() += 1;
                    }
                    if n.is_multiple_of(60) {
                        crate::store::save("screentime.json", &*st);
                    }
                }
                let changed = {
                    let mut cur = w.lock().unwrap();
                    let same = cur.len() == list.len() && cur.iter().zip(&list).all(|(a, b)| a.hwnd == b.hwnd && a.title == b.title);
                    *cur = list;
                    !same
                };
                if changed {
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        Self { windows, screen_time }
    }

    pub fn save(&self) {
        crate::store::save("screentime.json", &*self.screen_time.lock().unwrap());
    }
}

/// App windows a person would see on a taskbar, in Z order.
pub fn list_windows() -> Vec<Win> {
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
        let out = unsafe { &mut *(data.0 as *mut Vec<Win>) };
        if let Some(w) = unsafe { app_window(h) } {
            out.push(w);
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

unsafe fn app_window(h: HWND) -> Option<Win> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return None;
        }
        if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        if cloaked != 0 {
            return None;
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf) as usize;
        if n == 0 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let exe = exe_path(pid).unwrap_or_default();
        let target = match aumid(h) {
            Some(id) if exe.is_empty() || exe.to_lowercase().contains("applicationframehost") || exe.to_lowercase().contains("\\windowsapps\\") => {
                format!("shell:AppsFolder\\{id}")
            }
            _ => exe,
        };
        Some(Win { hwnd: h.0 as isize, title: String::from_utf16_lossy(&buf[..n]), target })
    }
}

pub fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = windows::Win32::Foundation::CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The Store app id a window belongs to, if it has one.
fn aumid(h: HWND) -> Option<String> {
    const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = store.GetValue(&PKEY_APPUSERMODEL_ID).ok()?;
        let s = v.to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// Loads app and file icons on a COM thread. Ask with `want`, collect with `take`.
pub struct Icons {
    tx: Sender<String>,
    rx: Receiver<(String, Option<ColorImage>)>,
    pub cache: HashMap<String, Option<egui::TextureHandle>>,
}

impl Icons {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (tx, req) = mpsc::channel::<String>();
        let (done, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
            while let Ok(t) = req.recv() {
                let img = crate::win::icon(&t, 128); // big enough for magnified icons on high-DPI screens
                if done.send((t, img)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { tx, rx, cache: HashMap::new() }
    }

    /// The icon for `target`, loading it in the background the first time.
    pub fn get(&mut self, ctx: &egui::Context, target: &str) -> Option<egui::TextureHandle> {
        while let Ok((t, img)) = self.rx.try_recv() {
            // Mipmaps keep the 128px icons smooth when drawn small.
            let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            let tex = img.map(|i| ctx.load_texture(format!("icon:{t}"), i, opts));
            self.cache.insert(t, tex);
        }
        match self.cache.get(target) {
            Some(t) => t.clone(),
            None => {
                self.cache.insert(target.to_owned(), None);
                let _ = self.tx.send(target.to_owned());
                None
            }
        }
    }
}
