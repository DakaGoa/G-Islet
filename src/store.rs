//! Local storage in %APPDATA%\G-Islet. No account, nothing leaves the PC.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct City {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// Cream with orange and black.
    Cream,
    /// Espresso brown with cream text and orange.
    DarkCream,
    /// Frosted glass: the desktop shows through, blurred.
    Glass,
}

/// An app or file pinned to the Dock.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Pin {
    /// What is opened: an exe, a shortcut, a folder or `shell:AppsFolder\<app id>`.
    pub path: String,
    pub name: String,
    /// The program its windows belong to, to show it as running (lower case).
    pub exe: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    // look
    pub theme: Theme,
    pub accent: [u8; 3],
    /// Corner roundness 0 (square) ..= 30 (pill).
    pub radius: u8,
    pub ears: bool,
    pub eyes: bool,
    /// What the closed island shows on the left: 0 network speed, 1 clock, 2 nothing, 3 battery (or CPU) ring.
    pub closed_left: u8,
    pub name: String,
    /// Background opacity of the notch and Dock, 30..=100 percent.
    pub opacity: u8,
    /// A .ttf/.otf file for text; empty = Segoe UI.
    pub font: String,
    /// Size of everything, 75..=200 percent.
    pub zoom: u8,
    /// The notch glows for a moment when a notification arrives.
    pub glow: bool,
    /// Check GitHub for a new version every few hours and install it without asking.
    pub auto_update: bool,
    /// Show the notch at all (General: notch, Dock or both).
    pub notch: bool,
    /// The notch as a full-width bar across the top of the screen instead of an island.
    pub notch_bar: bool,
    /// Shape of the island: 0 square, 1 round (both hang from the screen edge), 2 bubble, 3 pill (both float).
    pub notch_shape: u8,
    /// AI agent usage: 0 off, 1 notch page, 2 Dock, 3 both.
    pub usage_where: u8,
    /// Download progress: 0 off, 1 notch, 2 Dock, 3 both.
    pub progress_where: u8,
    /// Search box in the Dock (and Win+G).
    pub search: bool,
    /// True: Google AI Mode (answers at once). False: the Gemini app, with the question copied.
    pub search_ai_mode: bool,
    /// Desktop widgets that are on, by id, and where each sits (points from the top-left of the work area).
    pub widgets: Vec<String>,
    pub widget_pos: std::collections::HashMap<String, [f32; 2]>,
    // island
    pub open_on_click: bool,
    pub hover_ms: u32,
    pub hide_fullscreen: bool,
    /// 0 = main display.
    pub monitor: usize,
    pub follow_mouse: bool,
    /// Names of keyboard shortcuts that are turned off.
    pub keys_off: Vec<String>,
    pub scroll_volume: bool,
    pub volume_osd: bool,
    pub privacy_dot: bool,
    /// Names of hidden pages.
    pub hidden: Vec<String>,
    // alerts
    pub downloads: bool,
    pub downloads_to_shelf: bool,
    pub charging: bool,
    pub battery_alert: bool,
    pub battery_low: u8,
    pub water_min: u32,
    pub event_alert: bool,
    pub agents: bool,
    // music, calendar, weather
    pub lyrics: bool,
    pub ics_url: String,
    /// Two-letter country for public holidays; empty = off.
    pub holidays: String,
    pub city: Option<City>,
    pub celsius: bool,
    pub aqi: bool,
    // tools
    /// Windows time zone keys for the world clock.
    pub clocks: Vec<String>,
    pub prayer: bool,
    pub prayer_method: crate::prayer::Method,
    pub hanafi: bool,
    pub screen_time: bool,
    pub clip_images: bool,
    pub stations: Vec<crate::player::Station>,
    pub focus_min: u32,
    pub break_min: u32,
    /// Screenshots: seconds to wait, last mode (part of the screen or all), copy and save.
    pub shot_delay: u8,
    pub shot_region: bool,
    pub shot_clipboard: bool,
    pub shot_save: bool,
    // dock
    pub dock: bool,
    pub dock_autohide: bool,
    pub dock_size: u32,
    pub dock_magnify: bool,
    pub dock_running: bool,
    pub tray_volume: bool,
    pub tray_net: bool,
    pub tray_cpu: bool,
    pub tray_weather: bool,
    pub tray_clock: bool,
    pub tray_desktop: bool,
    /// The arrow that lists apps running in the Windows system tray.
    pub tray_windows: bool,
    /// The Dock in three parts: Start bottom-left, apps in the middle, tray bottom-right.
    pub dock_split: bool,
    /// Rounded corners for the left, middle and right part.
    pub dock_round: [bool; 3],
    /// Clicking the Dock's volume opens G-Islet's sound mixer (else Windows quick settings).
    pub sound_mixer: bool,
    pub hide_taskbar: bool,
    pub pins: Vec<Pin>,
    /// False until the default pins were added once.
    pub pins_set: bool,
    /// The taskbar's auto-hide state before G-Islet hid it, and whether G-Islet has it hidden now.
    pub taskbar_was_autohide: bool,
    pub taskbar_hidden_by_us: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent: [10, 132, 255],
            radius: 16,
            ears: true,
            eyes: true,
            closed_left: 0,
            name: std::env::var("USERNAME").unwrap_or_default(),
            opacity: 100,
            font: String::new(),
            zoom: 100,
            glow: true,
            auto_update: true,
            notch: true,
            notch_bar: false,
            notch_shape: 3,
            usage_where: 1,
            progress_where: 3,
            search: true,
            search_ai_mode: true,
            widgets: Vec::new(),
            widget_pos: Default::default(),
            open_on_click: false,
            hover_ms: 150,
            hide_fullscreen: true,
            monitor: 0,
            follow_mouse: false,
            keys_off: Vec::new(),
            scroll_volume: true,
            volume_osd: true,
            privacy_dot: true,
            hidden: Vec::new(),
            downloads: true,
            downloads_to_shelf: false,
            charging: true,
            battery_alert: true,
            battery_low: 15,
            water_min: 0,
            event_alert: true,
            agents: true,
            lyrics: true,
            ics_url: String::new(),
            holidays: crate::win::country(),
            city: None,
            celsius: true,
            aqi: true,
            clocks: Vec::new(),
            prayer: false,
            prayer_method: Default::default(),
            hanafi: false,
            screen_time: true,
            clip_images: true,
            stations: Vec::new(),
            focus_min: 25,
            break_min: 5,
            shot_delay: 0,
            shot_region: true,
            shot_clipboard: true,
            shot_save: true,
            dock: true,
            dock_autohide: true,
            dock_size: 44,
            dock_magnify: true,
            dock_running: true,
            tray_volume: true,
            tray_net: true,
            tray_cpu: true,
            tray_weather: true,
            tray_clock: true,
            tray_desktop: true,
            tray_windows: true,
            dock_split: false,
            dock_round: [true; 3],
            sound_mixer: true,
            hide_taskbar: false,
            pins: Vec::new(),
            pins_set: false,
            taskbar_was_autohide: false,
            taskbar_hidden_by_us: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Clip {
    pub text: String,
    pub pinned: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Note {
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Task {
    pub text: String,
    pub done: bool,
    /// Unix seconds to remind at; 0 = no reminder.
    pub remind_at: u64,
    pub reminded: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Agent {
    pub state: String,
    pub text: String,
    pub at: u64,
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn dir() -> PathBuf {
    let d = std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("G-Islet");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Write to a temp file, then rename, so a crash mid-write never loses the previous file.
/// Returns false if the file could not be written (disk full, no access).
fn write_atomic(name: &str, bytes: &[u8]) -> bool {
    let path = dir().join(name);
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &path).is_ok()
}

/// Read a file; if it exists but cannot be decoded, keep it as `.bad` instead of overwriting it later.
fn read_or_quarantine<T: Default>(name: &str, decode: impl FnOnce(&[u8]) -> Option<T>) -> T {
    let path = dir().join(name);
    let Ok(bytes) = std::fs::read(&path) else { return T::default() };
    decode(&bytes).unwrap_or_else(|| {
        let _ = std::fs::rename(&path, path.with_extension("bad"));
        T::default()
    })
}

pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    read_or_quarantine(name, |b| serde_json::from_slice(b).ok())
}

pub fn save<T: Serialize>(name: &str, v: &T) -> bool {
    serde_json::to_vec_pretty(v).is_ok_and(|b| write_atomic(name, &b))
}

/// Like `load`, for data encrypted with DPAPI (only this Windows user can read it).
pub fn load_secret<T: DeserializeOwned + Default>(name: &str) -> T {
    read_or_quarantine(name, |b| serde_json::from_slice(&dpapi(b, false)?).ok())
}

pub fn save_secret<T: Serialize>(name: &str, v: &T) -> bool {
    serde_json::to_vec(v).ok().and_then(|b| dpapi(&b, true)).is_some_and(|b| write_atomic(name, &b))
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let r = if protect {
            CryptProtectData(&input, windows::core::PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        r.ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart() -> bool {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("G-Islet"))
        .is_ok()
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if on {
        key.set_value("G-Islet", &format!("\"{}\"", std::env::current_exe()?.display()))
    } else {
        match key.delete_value("G-Islet") {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Called from `g-islet --agent <state> [name]`. Unknown states are ignored.
pub fn write_agent(state: &str, text: &str) {
    let state = match state {
        "busy" | "ask" | "done" => state,
        "clear" => "",
        _ => return,
    };
    let text: String = text.chars().filter(|c| !c.is_control()).take(40).collect();
    save("agent.json", &Agent { state: state.into(), text, at: unix_now() });
}

#[cfg(test)]
mod tests {
    #[test]
    fn dpapi_round_trip() {
        let secret = b"copied password-free text";
        let enc = super::dpapi(secret, true).unwrap();
        assert_ne!(enc.as_slice(), secret.as_slice());
        assert_eq!(super::dpapi(&enc, false).unwrap(), secret);
        assert!(super::dpapi(b"not encrypted", false).is_none());
    }

    #[test]
    fn damaged_file_is_kept_as_bad_not_overwritten() {
        let path = super::dir().join("test-damaged.json");
        let bad = path.with_extension("bad");
        let _ = std::fs::remove_file(&bad);
        std::fs::write(&path, b"{not json").unwrap();
        let v: Vec<String> = super::load("test-damaged.json");
        assert!(v.is_empty());
        assert!(!path.exists());
        assert_eq!(std::fs::read(&bad).unwrap(), b"{not json");
        std::fs::remove_file(bad).unwrap();
    }
}
