//! Background watchers: finished downloads, apps using the mic or camera, and the global shortcut.

use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------- downloads ----------

/// A file still downloading: its name without the browser's temporary extension, bytes so far, bytes/s.
#[derive(Clone, PartialEq)]
pub struct Progress {
    pub name: String,
    pub bytes: u64,
    pub speed: u64,
}

/// Sends each file that finishes downloading into the Downloads folder, and keeps a list of
/// the ones still downloading. Browsers don't tell other apps a download's full size, so
/// there is no percentage: only bytes so far and speed.
pub fn downloads(ctx: egui::Context) -> (Receiver<PathBuf>, Arc<Mutex<Vec<Progress>>>) {
    let (tx, rx) = mpsc::channel();
    let active = Arc::new(Mutex::new(Vec::new()));
    let out = active.clone();
    std::thread::spawn(move || {
        let Some(dir) = crate::win::downloads_dir() else { return };
        let scan = || -> HashMap<PathBuf, u64> {
            std::fs::read_dir(&dir)
                .map(|it| {
                    it.flatten()
                        .filter_map(|e| {
                            let m = e.metadata().ok()?;
                            m.is_file().then(|| (e.path(), m.len()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut known = scan();
        // A new file is reported once its size has stayed the same for one round.
        let mut pending: HashMap<PathBuf, u64> = HashMap::new();
        let mut prev = known.clone();
        let mut grew: HashMap<PathBuf, Instant> = HashMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let now = scan();
            let list = in_progress(&now, &prev, &mut grew, Instant::now());
            let mut cur = active.lock().unwrap();
            if *cur != list {
                *cur = list;
                ctx.request_repaint();
            }
            drop(cur);
            prev = now.clone();
            for (p, size) in &now {
                if known.contains_key(p) || partial(p) {
                    continue;
                }
                match pending.get(p) {
                    Some(prev) if prev == size && *size > 0 => {
                        pending.remove(p);
                        known.insert(p.clone(), *size);
                        if tx.send(p.clone()).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    _ => {
                        pending.insert(p.clone(), *size);
                    }
                }
            }
            known.retain(|p, _| now.contains_key(p));
            pending.retain(|p, _| now.contains_key(p));
        }
    });
    (rx, out)
}

/// Partial files that grew in the last 30 s. A leftover `.crdownload` from a cancelled or crashed
/// download never grows, so it drops off instead of showing "downloading" forever.
fn in_progress(
    now: &HashMap<PathBuf, u64>,
    prev: &HashMap<PathBuf, u64>,
    grew: &mut HashMap<PathBuf, Instant>,
    t: Instant,
) -> Vec<Progress> {
    grew.retain(|p, _| now.contains_key(p));
    let mut list: Vec<Progress> = now
        .iter()
        .filter(|(p, size)| partial(p) && **size > 0)
        .filter_map(|(p, &bytes)| {
            let before = prev.get(p).copied();
            if before != Some(bytes) {
                grew.insert(p.clone(), t);
            }
            let fresh = grew.get(p).is_some_and(|g| t.duration_since(*g) < Duration::from_secs(30));
            fresh.then(|| Progress {
                name: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                bytes,
                speed: bytes.saturating_sub(before.unwrap_or(bytes)) / 2,
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Browsers write here first and rename when done.
fn partial(p: &std::path::Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "crdownload" | "part" | "partial" | "tmp" | "download" | "opdownload")
}

// ---------- microphone / camera ----------

#[derive(Default, Clone, PartialEq)]
pub struct Privacy {
    /// Names of apps using the microphone / camera right now.
    pub mic: Vec<String>,
    pub cam: Vec<String>,
}

/// Windows records, per app, when it last started and stopped using the mic or camera.
/// A start time with a zero stop time means "in use now".
pub fn privacy(ctx: egui::Context) -> Arc<Mutex<Privacy>> {
    let shared = Arc::new(Mutex::new(Privacy::default()));
    let out = shared.clone();
    std::thread::spawn(move || {
        loop {
            let now = Privacy { mic: in_use("microphone"), cam: in_use("webcam") };
            let mut cur = shared.lock().unwrap();
            if *cur != now {
                *cur = now;
                ctx.request_repaint();
            }
            drop(cur);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    out
}

fn in_use(what: &str) -> Vec<String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let path = format!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{what}");
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path) else { return Vec::new() };
    let mut out = Vec::new();
    let mut check = |key: &RegKey, name: &str| {
        let start: u64 = key.get_value("LastUsedTimeStart").unwrap_or(0);
        let stop: u64 = key.get_value("LastUsedTimeStop").unwrap_or(1);
        if start > 0 && stop == 0 {
            // "C:#Program Files#App#app.exe" -> "app"; "Microsoft.WindowsCamera_8wekyb3d8bbwe" -> "Microsoft.WindowsCamera"
            let short = name.rsplit('#').next().unwrap_or(name);
            let short = short.split('_').next().unwrap_or(short).trim_end_matches(".exe");
            out.push(short.to_owned());
        }
    };
    for name in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&name) else { continue };
        if name == "NonPackaged" {
            for sub in k.enum_keys().flatten() {
                if let Ok(s) = k.open_subkey(&sub) {
                    check(&s, &sub);
                }
            }
        } else {
            check(&k, &name);
        }
    }
    out
}

// ---------- global shortcut ----------

/// Global keyboard shortcuts. Each is `(id, modifiers, virtual key)`; `rx` gets the id when pressed.
/// Dropping this unregisters them all.
pub struct Hotkeys {
    thread: u32,
    pub rx: Receiver<u32>,
    /// Ids another app already owns.
    pub failed: Vec<u32>,
}

impl Hotkeys {
    pub fn new(ctx: egui::Context, keys: Vec<(u32, u32, u32)>) -> Self {
        use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
        use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            // Hotkeys belong to the thread that registers them, so this thread owns them all.
            let failed: Vec<u32> = keys
                .iter()
                .filter(|(id, mods, vk)| RegisterHotKey(None, *id as i32, HOT_KEY_MODIFIERS(*mods) | MOD_NOREPEAT, *vk).is_err())
                .map(|k| k.0)
                .collect();
            let _ = ready_tx.send((windows::Win32::System::Threading::GetCurrentThreadId(), failed));
            let mut msg = MSG::default();
            // GetMessage returns 0 on WM_QUIT (sent by Drop) and -1 on error.
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message == WM_HOTKEY {
                    let _ = tx.send(msg.wParam.0 as u32);
                    ctx.request_repaint();
                }
            }
            for (id, ..) in keys {
                let _ = UnregisterHotKey(None, id as i32);
            }
        });
        let (thread, failed) = ready_rx.recv().unwrap_or_default();
        Self { thread, rx, failed }
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn partial_downloads_are_skipped() {
        assert!(super::partial(std::path::Path::new("a.zip.crdownload")));
        assert!(super::partial(std::path::Path::new("b.PART")));
        assert!(!super::partial(std::path::Path::new("c.zip")));
    }

    use super::*;

    #[test]
    fn stale_partial_files_drop_off() {
        let stale = PathBuf::from("old.crdownload");
        let live = PathBuf::from("new.crdownload");
        let start = HashMap::from([(stale.clone(), 500), (live.clone(), 100)]);
        let mut grew = HashMap::new();
        let t0 = Instant::now();
        // Present at startup and unchanged: never listed.
        let next = HashMap::from([(stale.clone(), 500), (live.clone(), 300)]);
        let list = in_progress(&next, &start, &mut grew, t0);
        assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(list[0].speed, 100);
        // The live one stops growing: gone after 30 s.
        let list = in_progress(&next, &next, &mut grew, t0 + Duration::from_secs(31));
        assert!(list.is_empty());
    }
}
