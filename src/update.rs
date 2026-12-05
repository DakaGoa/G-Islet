//! Updates from GitHub releases: find the latest release, download its g-islet.exe, check its SHA-256
//! against the digest GitHub reports, swap it in next to the running exe, and let the app restart.

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REPO: &str = "DakaGoa/G-Islet";
const ASSET: &str = "g-islet.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Downloading this version (tag).
    Downloading(String),
    /// This version is in place; the app restarts into it.
    Ready(String),
    Failed(String),
}

impl State {
    pub fn busy(&self) -> bool {
        matches!(self, State::Checking | State::Downloading(_) | State::Ready(_))
    }
}

/// Check for a newer release in the background; when there is one, install it.
pub fn check(state: &Arc<Mutex<State>>, ctx: &egui::Context) {
    if state.lock().unwrap().busy() {
        return;
    }
    *state.lock().unwrap() = State::Checking;
    let (state, ctx) = (state.clone(), ctx.clone());
    std::thread::spawn(move || {
        let result = run(&|s| {
            *state.lock().unwrap() = s;
            ctx.request_repaint();
        });
        *state.lock().unwrap() = match result {
            Ok(None) => State::UpToDate,
            Ok(Some(tag)) => State::Ready(tag),
            Err(e) => State::Failed(e),
        };
        ctx.request_repaint();
    });
}

/// Ok(Some(tag)) when a newer version was installed next to the running exe.
fn run(set: &dyn Fn(State)) -> Result<Option<String>, String> {
    let latest = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .and_then(|mut r| r.body_mut().read_json::<serde_json::Value>().map_err(|e| e.to_string()))
        .map_err(|e| if e.contains("404") { "No release has been published yet.".to_owned() } else { format!("Could not reach GitHub: {e}") })?;
    let tag = latest["tag_name"].as_str().unwrap_or_default().to_owned();
    if !newer(&tag, VERSION) {
        return Ok(None);
    }
    let asset = latest["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == ASSET)).ok_or(format!("Release {tag} has no {ASSET}."))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    let size = asset["size"].as_u64().unwrap_or(0);
    // Without GitHub's digest there is nothing to check the download against: don't install it.
    let digest = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or(format!("Release {tag} has no checksum."))?.to_lowercase();
    set(State::Downloading(tag.clone()));
    let bytes = get(url)?.body_mut().with_config().limit(200 << 20).read_to_vec().map_err(|e| format!("Download failed: {e}"))?;
    if bytes.len() as u64 != size || hex(&sha256(&bytes).ok_or("Could not check the download.")?) != digest {
        return Err("The download didn't match its checksum, so it was not installed.".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    swap(&exe, &bytes).map_err(|e| format!("Could not install the update: {e}"))?;
    Ok(Some(tag))
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    ureq::get(url)
        .header("User-Agent", concat!("G-Islet/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .config()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .call()
        .map_err(|e| e.to_string())
}

/// A running exe can't be overwritten but can be renamed: move it aside, put the new one in its place.
fn swap(exe: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = exe.with_extension("new");
    std::fs::write(&new, bytes)?;
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe); // put the working copy back
        return Err(e);
    }
    Ok(())
}

pub fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Start the updated exe, which waits for this process to quit before it takes over.
pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--after-update").arg(std::process::id().to_string()).spawn();
    }
}

/// In the new copy: wait (up to 20 s) for the old process to quit, then remove its exe.
pub fn after_update(pid: Option<u32>) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    if let Some(pid) = pid {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(h, 20_000);
                let _ = CloseHandle(h);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

/// "v1.2.3" newer than "1.2.0"? Anything after a '-' (pre-release) is ignored.
fn newer(tag: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<(u64, u64, u64)> {
        let mut it = v.trim_start_matches('v').split('-').next()?.split('.').map(|n| n.parse::<u64>().ok());
        Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
    };
    matches!((parse(tag), parse(current)), (Some(a), Some(b)) if a > b)
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok().ok()?;
    Some(out)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(newer("v1.0", "0.9.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("v0.1.0-beta", "0.1.0"));
        assert!(!newer("garbage", "0.1.0"));
    }

    #[test]
    fn hashes_sha256() {
        assert_eq!(hex(&sha256(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn swaps_files_in_place() {
        let dir = std::env::temp_dir().join(format!("g-islet-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("app.exe");
        std::fs::write(&exe, b"old").unwrap();
        swap(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
