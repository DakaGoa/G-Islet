//! System volume and mute (the default speakers), output devices and per-app volume, through Core Audio.

use eframe::egui;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, eConsole, eRender,
};
use windows::core::Interface;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};

pub enum Cmd {
    /// Change by this much (0.0..1.0 scale), e.g. +0.02 for one scroll notch.
    Step(f32),
    Set(f32),
    ToggleMute,
    /// Per-app volume (process id, 0..1).
    AppSet(u32, f32),
    AppMute(u32),
    /// Make this output device the default (device id).
    Device(String),
}

/// What the sound mixer in the Dock shows. Filled only while `Volume::watch` is set.
#[derive(Clone, Default)]
pub struct Mixer {
    pub devices: Vec<Device>,
    pub apps: Vec<AppVolume>,
}

#[derive(Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Clone)]
pub struct AppVolume {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub level: f32,
    pub muted: bool,
}

pub struct Volume {
    /// Volume 0..=1000 (tenths of a percent), so it fits an atomic.
    level: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    pub ok: Arc<AtomicBool>,
    /// Set while the sound mixer is open.
    pub watch: Arc<AtomicBool>,
    pub mixer: Arc<Mutex<Mixer>>,
    tx: Sender<Cmd>,
}

impl Volume {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (level, muted, ok) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (l, m, o) = (level.clone(), muted.clone(), ok.clone());
        let (watch, mixer) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Mixer::default())));
        let (w, mx) = (watch.clone(), mixer.clone());
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut ep: Option<IAudioEndpointVolume> = None;
            let mut tick = 0u32;
            loop {
                // Re-open the default device now and then, so a headset plugged in later is followed.
                if ep.is_none() {
                    ep = endpoint();
                }
                let cmd = match rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let Some(e) = &ep else {
                    o.store(false, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };
                let read = unsafe { e.GetMasterVolumeLevelScalar().and_then(|v| e.GetMute().map(|mu| (v, mu.as_bool()))) };
                let Ok((v, mu)) = read else {
                    ep = None;
                    continue;
                };
                let mut reopen = false;
                unsafe {
                    match cmd {
                        Some(Cmd::Step(d)) => {
                            let _ = e.SetMasterVolumeLevelScalar((v + d).clamp(0.0, 1.0), std::ptr::null());
                            if mu && d > 0.0 {
                                let _ = e.SetMute(false, std::ptr::null());
                            }
                        }
                        Some(Cmd::Set(x)) => {
                            let _ = e.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        }
                        Some(Cmd::ToggleMute) => {
                            let _ = e.SetMute(!mu, std::ptr::null());
                        }
                        Some(Cmd::AppSet(pid, x)) => sessions(pid, |v| {
                            let _ = v.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                        }),
                        Some(Cmd::AppMute(pid)) => sessions(pid, |v| {
                            let _ = v.GetMute().map(|was| v.SetMute(!was.as_bool(), std::ptr::null()));
                        }),
                        Some(Cmd::Device(ref id)) => {
                            set_default(id);
                            reopen = true; // follow the new device
                        }
                        None => {}
                    }
                }
                tick += 1;
                if w.load(Ordering::Relaxed) && (cmd.is_some() || tick.is_multiple_of(4)) {
                    *mx.lock().unwrap() = read_mixer();
                    ctx.request_repaint();
                }

                let (v, mu) = if cmd.is_some() {
                    unsafe { (e.GetMasterVolumeLevelScalar().unwrap_or(v), e.GetMute().map_or(mu, |b| b.as_bool())) }
                } else {
                    (v, mu)
                };
                let lv = (v * 1000.0).round() as u32;
                let changed = l.swap(lv, Ordering::Relaxed) != lv || m.swap(mu, Ordering::Relaxed) != mu;
                o.store(true, Ordering::Relaxed);
                if changed {
                    ctx.request_repaint();
                }
                if reopen {
                    ep = None;
                }
            }
        });
        Self { level, muted, ok, watch, mixer, tx }
    }

    pub fn level(&self) -> f32 {
        self.level.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        dev.Activate(CLSCTX_ALL, None).ok()
    }
}

fn default_device() -> Option<IMMDevice> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        en.GetDefaultAudioEndpoint(eRender, eConsole).ok()
    }
}

/// Run `f` on each audio session of a process on the default speakers (`u32::MAX` = every session).
fn each_session(pid: u32, mut f: impl FnMut(u32, &IAudioSessionControl2, &ISimpleAudioVolume)) {
    unsafe {
        let Some(dev) = default_device() else { return };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return };
        let Ok(list) = mgr.GetSessionEnumerator() else { return };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(c) = list.GetSession(i) else { continue };
            if c.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            let (Ok(c2), Ok(v)) = (c.cast::<IAudioSessionControl2>(), c.cast::<ISimpleAudioVolume>()) else { continue };
            let p = c2.GetProcessId().unwrap_or(0);
            if pid == u32::MAX || p == pid {
                f(p, &c2, &v);
            }
        }
    }
}

fn sessions(pid: u32, mut f: impl FnMut(&ISimpleAudioVolume)) {
    each_session(pid, |_, _, v| f(v));
}

fn read_mixer() -> Mixer {
    let mut apps: Vec<AppVolume> = Vec::new();
    each_session(u32::MAX, |pid, _, v| {
        if apps.iter().any(|a| a.pid == pid) {
            return; // an app can have several sessions; one slider sets them all
        }
        let exe = if pid == 0 { String::new() } else { crate::apps::exe_path(pid).unwrap_or_default() };
        let name = if pid == 0 {
            "System sounds".to_owned()
        } else {
            std::path::Path::new(&exe).file_stem().map_or_else(|| format!("App {pid}"), |s| s.to_string_lossy().into_owned())
        };
        let (level, muted) = unsafe { (v.GetMasterVolume().unwrap_or(1.0), v.GetMute().is_ok_and(|m| m.as_bool())) };
        apps.push(AppVolume { pid, name, exe, level, muted });
    });
    apps.sort_by_key(|a| (a.pid == 0, a.name.to_lowercase()));
    Mixer { devices: devices(), apps }
}

fn devices() -> Vec<Device> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::System::Com::{CoTaskMemFree, STGM_READ};
    let mut out = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        let def = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| id_of(&d));
        let Ok(list) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(d) = list.Item(i) else { continue };
            let Some(id) = id_of(&d) else { continue };
            let name = d.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default();
            out.push(Device { default: def.as_ref() == Some(&id), name: if name.is_empty() { "Speakers".into() } else { name }, id });
        }
    }
    fn id_of(d: &IMMDevice) -> Option<String> {
        unsafe {
            let p = d.GetId().ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        }
    }
    out
}

/// Make an output device the default for every use (games, media, calls), as the Sound settings do.
/// Windows has no public call for this; IPolicyConfig is the one the Sound control panel itself uses,
/// unchanged since Windows 7. Called by vtable slot so no interface declaration is needed.
fn set_default(id: &str) -> bool {
    use std::ffi::c_void;
    use windows::core::{GUID, HRESULT, HSTRING, IUnknown, PCWSTR};
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    const SET_DEFAULT_ENDPOINT: usize = 13; // 3 IUnknown slots + 10 methods before it
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, IUnknown>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) else { return false };
        let mut p: *mut c_void = std::ptr::null_mut();
        if unk.query(&IID_POLICY_CONFIG, &mut p).is_err() || p.is_null() {
            return false;
        }
        let vtbl = *(p as *const *const usize);
        let set: unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT = std::mem::transmute(*vtbl.add(SET_DEFAULT_ENDPOINT));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        let w = HSTRING::from(id);
        let ok = (0..3).all(|role| set(p, PCWSTR(w.as_ptr()), role).is_ok()); // console, multimedia, communications
        release(p);
        ok
    }
}
