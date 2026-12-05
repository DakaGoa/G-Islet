//! The island: a notch at the top of the screen that opens into a panel, plus the Dock.

mod capture;
mod desk;
mod dock;
mod keys;
mod pages;
mod settings;
mod shell;
pub mod widgets;

use crate::apps::{Apps, Icons};
use crate::audio::Volume;
use crate::cal::Calendar;
use crate::media::{self, Media, Track};
use crate::player::{Player, Station};
use crate::store::{self, Agent, Clip, Config, Note, Task};
use crate::sys::{self, Stats};
use crate::timers::{self, Mode, Timer, mins};
use crate::watch::{self, Hotkeys, Privacy};
use crate::weather::{self, WState};
use crate::{clip, prayer, win};
use eframe::egui::load::SizedTexture;
use eframe::egui::{self, Align, Color32, CornerRadius, FontFamily, Layout, Rect, RichText, Sense, TextureHandle, Ui, Vec2, pos2, vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use widgets::{Pal, ic, icon};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Music,
    Calendar,
    Timers,
    Clipboard,
    Notes,
    Tasks,
    Usage,
    Shelf,
    System,
    Weather,
    Tools,
    Screen,
}

pub const PAGES: [(Page, &str, char); 13] = [
    (Page::Home, "Home", icon::HOME),
    (Page::Music, "Music", icon::MUSIC),
    (Page::Calendar, "Calendar", icon::CALENDAR),
    (Page::Timers, "Timers", icon::TIMER),
    (Page::Clipboard, "Clipboard", icon::PASTE),
    (Page::Notes, "Notes", icon::NOTE),
    (Page::Tasks, "Tasks", icon::TASKS),
    (Page::Usage, "AI usage", icon::USAGE),
    (Page::Shelf, "Shelf", icon::FOLDER),
    (Page::System, "System", icon::SYSTEM),
    (Page::Weather, "Weather", icon::CLOUD),
    (Page::Tools, "Tools", icon::TOOLS),
    (Page::Screen, "Screen time", icon::HISTORY),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MusicSrc {
    Now,
    Files,
    Radio,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolsTab {
    Clocks,
    Calc,
    Message,
    Prompter,
    Capture,
    Prayer,
}

const CLIP_CAP: usize = 200;
const OPEN: Vec2 = vec2(720.0, 440.0);
const CLOSED_H: f32 = 34.0;
/// Room round the closed notch for the alert glow.
const GLOW: f32 = 14.0;

/// Set while G-Islet has the Windows taskbar hidden: 1 = auto-hide was off before, 2 = it was on.
/// A panic hook reads it to bring the taskbar back even if G-Islet crashes.
static TASKBAR: AtomicU8 = AtomicU8::new(0);

/// (searching now, last result)
type RadioSearch = (bool, Result<Vec<Station>, String>);

enum Act {
    Text(String, Color32),
    Volume(f32, bool),
    Download(watch::Progress),
}

pub struct App {
    cfg: Config,
    style_key: Option<(store::Theme, [u8; 3], u8, u8)>,
    /// Font file and zoom last applied.
    look_key: Option<(String, u8)>,
    pal: Pal,
    // island
    open: bool,
    pinned_open: bool,
    was_inside: bool,
    page: Page,
    /// The Settings window is open, on this tab.
    settings_open: bool,
    settings_tab: usize,
    enter_at: Option<Instant>,
    left_at: Option<Instant>,
    hwnd: Option<isize>,
    size: Option<Vec2>,
    mon: win::Monitor,
    mon_at: Option<Instant>,
    island_px: (i32, i32, f32),
    /// Where the pupils were last drawn (in quarter steps), so the eyes only redraw quickly while they move.
    eyes_pupil: (i32, i32),
    fullscreen: bool,
    slow_at: Instant,
    /// Update check: its progress, and when the next automatic one is due.
    pub(crate) update: Arc<Mutex<crate::update::State>>,
    update_at: Instant,
    // music
    media: Media,
    lyrics_on: Arc<AtomicBool>,
    art: Option<(u64, TextureHandle)>,
    show_lyrics: bool,
    player: Player,
    music_src: MusicSrc,
    files: Vec<PathBuf>,
    radio_query: String,
    radio: Arc<Mutex<RadioSearch>>,
    // system
    stats: Arc<Mutex<Stats>>,
    volume: Volume,
    last_vol: Option<(f32, bool)>,
    osd_at: Option<Instant>,
    privacy: Arc<Mutex<Privacy>>,
    hotkeys: Option<Hotkeys>,
    /// The keys_off list the shortcuts were registered with.
    hotkeys_off: Option<Vec<String>>,
    /// Set when G-Islet is started again: open Settings.
    settings_event: Option<isize>,
    downloads: Receiver<PathBuf>,
    apps: Apps,
    icons: Icons,
    screen_on: Arc<AtomicBool>,
    battery_prev: Option<(u8, bool)>,
    charging_at: Option<Instant>,
    low_warned: bool,
    // calendar
    calendar: Calendar,
    cal_month: (i32, u32),
    // clipboard, notes, shelf
    clips: Vec<Clip>,
    clip_rx: Receiver<clip::Event>,
    clip_images: Arc<AtomicBool>,
    images: Vec<(arboard::ImageData<'static>, TextureHandle)>,
    query: String,
    notes: Vec<Note>,
    note: usize,
    notes_dirty: Option<Instant>,
    shelf: Vec<PathBuf>,
    // tasks: the list, the text being typed, and its reminder (0 none, 1 in 15 min, 2 in 1 h, 3 at a time)
    tasks: Vec<Task>,
    task_input: String,
    task_when: u8,
    task_at: (u32, u32),
    usage: Arc<Mutex<crate::usage::Usage>>,
    downloading: Arc<Mutex<Vec<watch::Progress>>>,
    // timers
    timer: Timer,
    countdown_min: u32,
    water_at: Instant,
    timer_saved: Instant,
    // weather
    weather: Arc<Mutex<WState>>,
    weather_tx: Sender<weather::Cmd>,
    city_input: String,
    city_edit: bool,
    // messages, agents
    banner: Option<(String, Instant)>,
    message: Option<(String, [u8; 3])>,
    msg_input: String,
    msg_color: [u8; 3],
    agent: Option<Agent>,
    agent_poll: Instant,
    agent_mtime: Option<SystemTime>,
    autostart: bool,
    // tools
    tools_tab: ToolsTab,
    calc_input: String,
    zones: Option<Vec<win::Zone>>,
    zone_filter: String,
    prompter_text: String,
    prompter_on: bool,
    prompter_pos: f32,
    prompter_speed: f32,
    // dock and desktop widgets
    dock: dock::DockState,
    desk: desk::DeskState,
    // screenshots
    shot: Option<capture::Pending>,
    select: Option<capture::Select>,
    /// When the notch started glowing for a new alert.
    glow_at: Option<Instant>,
    // notch window
    /// Where the pointer counts as "on the island" (last frame).
    notch_hot: Vec<Rect>,
    notch_region: Vec<[i32; 4]>,
    /// Screen strip reserved for the top-bar style.
    appbar_at: Option<[i32; 4]>,
    /// The right-click menu is open (and the window in front when it opened).
    notch_menu_fg: Option<isize>,
    notch_menu_x: f32,
    /// Page slide: the page shown last frame, when it changed and which way.
    page_prev: Page,
    page_at: Instant,
    page_dir: f32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = cc.egui_ctx.clone(); // fonts and zoom are applied on the first frame (see `style`)
        let mut cfg: Config = store::load("config.json");
        // G-Islet stopped last time while it had the taskbar hidden (crash, power cut): give it back.
        if cfg.taskbar_hidden_by_us && !cfg.hide_taskbar {
            win::set_taskbar_hidden(false, cfg.taskbar_was_autohide);
            cfg.taskbar_hidden_by_us = false;
            store::save("config.json", &cfg);
        }
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            match TASKBAR.load(Ordering::Relaxed) {
                0 => {}
                v => win::set_taskbar_hidden(false, v == 2),
            }
            prev(info);
        }));
        dock::default_pins(&mut cfg);
        let lyrics_on = Arc::new(AtomicBool::new(cfg.lyrics));
        let screen_on = Arc::new(AtomicBool::new(cfg.screen_time));
        let clip_images = Arc::new(AtomicBool::new(cfg.clip_images));
        let (weather_tx, weather) = weather::spawn(ctx.clone(), cfg.city.clone());
        let now = Instant::now();
        let timer = match store::load::<Option<timers::Saved>>("timer.json") {
            Some(s) => Timer::restore(&s, now, store::unix_now()),
            None => Timer::new(Mode::Focus, mins(cfg.focus_min)),
        };
        let today = crate::cal::today();
        let (downloads, downloading) = watch::downloads(ctx.clone());
        Self {
            pal: Pal::new(cfg.theme, cfg.accent, cfg.opacity),
            style_key: None,
            look_key: None,
            open: false,
            pinned_open: false,
            was_inside: false,
            page: Page::Home,
            settings_open: false,
            settings_tab: 0,
            enter_at: None,
            left_at: None,
            hwnd: None,
            size: None,
            mon: win::pick_monitor(cfg.monitor, cfg.follow_mouse),
            mon_at: None,
            island_px: (0, 0, 1.0),
            eyes_pupil: (0, 0),
            fullscreen: false,
            slow_at: now.checked_sub(Duration::from_secs(10)).unwrap_or(now),
            update: Arc::default(),
            update_at: now + Duration::from_secs(60),
            media: Media::spawn(ctx.clone(), lyrics_on.clone()),
            lyrics_on,
            art: None,
            show_lyrics: false,
            player: Player::spawn(ctx.clone()),
            music_src: MusicSrc::Now,
            files: Vec::new(),
            radio_query: String::new(),
            radio: Arc::new(Mutex::new((false, Ok(Vec::new())))),
            stats: sys::spawn(),
            volume: Volume::spawn(ctx.clone()),
            last_vol: None,
            osd_at: None,
            privacy: watch::privacy(ctx.clone()),
            hotkeys: None,
            hotkeys_off: None,
            settings_event: win::show_settings::listen(),
            downloads,
            apps: Apps::spawn(ctx.clone(), screen_on.clone()),
            icons: Icons::spawn(ctx.clone()),
            screen_on,
            battery_prev: None,
            charging_at: None,
            low_warned: false,
            calendar: Calendar::spawn(ctx.clone(), cfg.ics_url.clone(), cfg.holidays.clone()),
            cal_month: (today.0, today.1),
            clips: store::load_secret("clips.bin"),
            clip_rx: clip::spawn(ctx.clone(), clip_images.clone()),
            clip_images,
            images: Vec::new(),
            query: String::new(),
            notes: store::load("notes.json"),
            note: 0,
            notes_dirty: None,
            shelf: store::load("shelf.json"),
            tasks: store::load("tasks.json"),
            task_input: String::new(),
            task_when: 0,
            task_at: (9, 0),
            usage: crate::usage::spawn(ctx.clone()),
            downloading,
            timer,
            countdown_min: 10,
            water_at: now,
            timer_saved: now,
            weather,
            weather_tx,
            city_input: String::new(),
            city_edit: false,
            banner: None,
            message: None,
            msg_input: String::new(),
            msg_color: widgets::SWATCHES[0],
            agent: None,
            agent_poll: now.checked_sub(Duration::from_secs(5)).unwrap_or(now),
            agent_mtime: None,
            autostart: store::autostart(),
            tools_tab: ToolsTab::Clocks,
            calc_input: String::new(),
            zones: None,
            zone_filter: String::new(),
            prompter_text: store::load::<String>("prompter.json"),
            prompter_on: false,
            prompter_pos: 0.0,
            prompter_speed: 30.0,
            dock: dock::DockState::default(),
            desk: desk::DeskState::default(),
            shot: None,
            select: None,
            glow_at: None,
            notch_hot: Vec::new(),
            notch_region: Vec::new(),
            appbar_at: None,
            notch_menu_fg: None,
            notch_menu_x: 0.0,
            page_prev: Page::Home,
            page_at: now,
            page_dir: 0.0,
            cfg,
        }
    }

    fn save_cfg(&self) {
        store::save("config.json", &self.cfg);
    }

    fn notify(&mut self, msg: impl Into<String>, now: Instant) {
        self.banner = Some((msg.into(), now));
        self.glow_at = Some(now);
        win::beep();
    }

    fn copy(&mut self, text: &str, now: Instant) {
        let msg = if clip::copy(text) { "Copied" } else { "Could not copy" };
        self.banner = Some((msg.into(), now));
    }

    fn shown(&self, p: Page) -> bool {
        let name = PAGES.iter().find(|x| x.0 == p).map_or("", |x| x.1);
        (p != Page::Usage || self.cfg.usage_where & 1 != 0) && !self.cfg.hidden.iter().any(|h| h == name)
    }

    fn style(&mut self, ctx: &egui::Context) {
        let key = (self.cfg.theme, self.cfg.accent, self.cfg.radius, self.cfg.opacity);
        if self.style_key != Some(key) {
            self.style_key = Some(key);
            self.pal = Pal::new(self.cfg.theme, self.cfg.accent, self.cfg.opacity);
            widgets::apply_style(ctx, self.pal, self.cfg.radius);
        }
        if self.look_key.as_ref().is_none_or(|(f, z)| *f != self.cfg.font || *z != self.cfg.zoom) {
            widgets::fonts(ctx, &self.cfg.font);
            ctx.set_zoom_factor(f32::from(self.cfg.zoom.clamp(75, 200)) / 100.0);
            self.look_key = Some((self.cfg.font.clone(), self.cfg.zoom));
        }
    }

    /// Brightness of the alert glow round the closed notch, while it lasts (3 s, pulsing).
    fn glow(&self, now: Instant) -> Option<f32> {
        let t = now.duration_since(self.glow_at?).as_secs_f32();
        (self.cfg.glow && !self.open && t < 3.0).then(|| (0.55 + 0.45 * (t * std::f32::consts::TAU / 1.2).cos()) * (3.0 - t).min(1.0))
    }

    fn ear_r(&self) -> f32 {
        if self.cfg.ears { 10.0 } else { 0.0 }
    }

    // ---------- background work, once per frame ----------
    fn poll(&mut self, ctx: &egui::Context, now: Instant) {
        if self.settings_event.is_some_and(win::show_settings::requested) {
            self.open_settings(ctx);
        }
        let mut got = false;
        while let Ok(ev) = self.clip_rx.try_recv() {
            match ev {
                clip::Event::Text(t) => {
                    clip::push(&mut self.clips, t, CLIP_CAP);
                    got = true;
                }
                clip::Event::Image(img) => {
                    let color = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.bytes);
                    let tex = ctx.load_texture("clip-image", color, egui::TextureOptions::LINEAR);
                    self.images.insert(0, (img, tex));
                    self.images.truncate(12);
                }
            }
        }
        if got {
            store::save_secret("clips.bin", &self.clips);
        }
        if let Some(msg) = self.timer.tick(now, mins(self.cfg.focus_min), mins(self.cfg.break_min)) {
            self.notify(msg, now);
        }
        if self.timer.running() && now.duration_since(self.timer_saved) > Duration::from_secs(30) {
            self.save_timer(now);
        }
        if self.cfg.water_min > 0 && now.duration_since(self.water_at) >= mins(self.cfg.water_min) {
            self.water_at = now;
            self.notify("Time for a glass of water", now);
        }
        if self.notes_dirty.is_some_and(|t| now.duration_since(t) > Duration::from_millis(800)) {
            if store::save("notes.json", &self.notes) {
                self.notes_dirty = None;
            } else {
                self.notes_dirty = Some(now); // try again shortly; the banner stays up while it fails
                self.banner = Some(("Could not save notes".into(), now));
            }
        }
        if self.cfg.agents && now.duration_since(self.agent_poll) >= Duration::from_secs(1) {
            self.agent_poll = now;
            let m = std::fs::metadata(store::dir().join("agent.json")).and_then(|m| m.modified()).ok();
            if m != self.agent_mtime {
                self.agent_mtime = m;
                let a: Agent = store::load("agent.json");
                if matches!(a.state.as_str(), "ask" | "done") && self.agent.as_ref().is_none_or(|o| o.state != a.state) {
                    self.glow_at = Some(now);
                }
                self.agent = Some(a);
            }
        }
        let city = self.weather.lock().unwrap().city.clone();
        if city.is_some() && city != self.cfg.city {
            self.cfg.city = city;
            self.save_cfg();
        }
        while let Ok(p) = self.downloads.try_recv() {
            if !self.cfg.downloads {
                continue;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if self.cfg.downloads_to_shelf && !self.shelf.contains(&p) {
                self.shelf.insert(0, p);
                store::save("shelf.json", &self.shelf);
            }
            self.notify(format!("Downloaded {}", widgets::truncate(&name, 40)), now);
        }
        // Volume: show it on the island when it changes (not on start).
        if self.volume.ok.load(Ordering::Relaxed) {
            let v = (self.volume.level(), self.volume.muted());
            if self.last_vol.is_some_and(|l| l != v) && self.cfg.volume_osd {
                self.osd_at = Some(now);
            }
            self.last_vol = Some(v);
        }
        let battery = self.stats.lock().unwrap().battery;
        if let Some((pct, plugged)) = battery {
            if self.cfg.charging && plugged && self.battery_prev.is_some_and(|p| !p.1) {
                self.charging_at = Some(now);
            }
            if plugged || pct > self.cfg.battery_low.saturating_add(2) {
                self.low_warned = false;
            } else if self.cfg.battery_alert && pct <= self.cfg.battery_low && !self.low_warned {
                self.low_warned = true;
                self.notify(format!("Battery low: {pct}%. Plug in soon."), now);
            }
        }
        self.battery_prev = battery;

        if now.duration_since(self.slow_at) >= Duration::from_secs(1) {
            self.slow_at = now;
            self.fullscreen = self.cfg.hide_fullscreen && win::fullscreen_app();
            self.taskbar();
            self.remind(now);
            self.auto_update(ctx, now);
        }
        if self.prompter_on {
            self.prompter_pos += self.prompter_speed * ctx.input(|i| i.stable_dt).min(0.1);
        }
    }

    /// Look for a new version a minute after start and then every 6 hours. Once one is installed,
    /// restart into it as soon as the notch isn't open (a check started from Settings restarts at once).
    fn auto_update(&mut self, ctx: &egui::Context, now: Instant) {
        if self.cfg.auto_update && now >= self.update_at {
            self.update_at = now + Duration::from_secs(6 * 3600);
            crate::update::check(&self.update, ctx);
        }
        let ready = matches!(*self.update.lock().unwrap(), crate::update::State::Ready(_));
        if ready && !self.open {
            *self.update.lock().unwrap() = crate::update::State::Idle;
            crate::update::relaunch();
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
    }

    /// Task reminders that are due.
    fn remind(&mut self, now: Instant) {
        let t = store::unix_now();
        let due: Vec<String> = self.tasks.iter_mut().filter(|k| !k.done && !k.reminded && k.remind_at != 0 && k.remind_at <= t).map(|k| {
            k.reminded = true;
            k.text.clone()
        }).collect();
        if !due.is_empty() {
            store::save("tasks.json", &self.tasks);
            self.notify(format!("Reminder: {}", widgets::truncate(&due.join(" · "), 60)), now);
        }
    }

    fn save_timer(&mut self, now: Instant) {
        self.timer_saved = now;
        store::save("timer.json", &Some(self.timer.save(now, store::unix_now())));
    }

    /// Hide or bring back the Windows taskbar to match the setting.
    fn taskbar(&mut self) {
        if self.cfg.hide_taskbar {
            if !self.cfg.taskbar_hidden_by_us {
                self.cfg.taskbar_was_autohide = win::taskbar_autohide();
                self.cfg.taskbar_hidden_by_us = true;
                self.save_cfg();
            }
            TASKBAR.store(1 + self.cfg.taskbar_was_autohide as u8, Ordering::Relaxed);
            // Windows shows the taskbar again for Start and search; hide it once they are closed.
            if !win::shell_ui_in_front() {
                win::set_taskbar_hidden(true, self.cfg.taskbar_was_autohide);
            }
        } else if self.cfg.taskbar_hidden_by_us {
            win::set_taskbar_hidden(false, self.cfg.taskbar_was_autohide);
            self.cfg.taskbar_hidden_by_us = false;
            TASKBAR.store(0, Ordering::Relaxed);
            self.save_cfg();
        }
    }

    fn monitor(&mut self, now: Instant) -> win::Monitor {
        let every = if self.cfg.follow_mouse { 300 } else { 3000 };
        // While the island is open, stay on the display it opened on.
        if !self.open && self.mon_at.is_none_or(|t| now.duration_since(t) > Duration::from_millis(every)) {
            self.mon = win::pick_monitor(self.cfg.monitor, self.cfg.follow_mouse);
            self.mon_at = Some(now);
        }
        self.mon
    }

    // ---------- opening and closing ----------
    fn hover(&mut self, ctx: &egui::Context, now: Instant) {
        let hot = &self.notch_hot;
        let (inside, dragging_files, dropped, clicked, escape) = ctx.input(|i| {
            (
                i.pointer.hover_pos().is_some_and(|p| hot.iter().any(|r| r.contains(p))),
                !i.raw.hovered_files.is_empty(),
                i.raw.dropped_files.clone(),
                i.pointer.primary_clicked(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if !dropped.is_empty() {
            for p in dropped.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()) {
                if !self.shelf.contains(&p) {
                    self.shelf.push(p);
                }
            }
            store::save("shelf.json", &self.shelf);
            self.page = Page::Shelf;
        }
        self.shortcuts(ctx, now);

        if escape && self.open && !self.prompter_on {
            self.open = false;
            self.pinned_open = false;
        }
        if dragging_files {
            self.open = true;
            self.page = Page::Shelf;
        }
        if inside || dragging_files {
            self.left_at = None;
            if !self.open && self.notch_menu_fg.is_none() {
                let t = *self.enter_at.get_or_insert(now);
                if clicked || (!self.cfg.open_on_click && now.duration_since(t) >= Duration::from_millis(self.cfg.hover_ms as u64)) {
                    self.open = true;
                }
            }
            if self.open {
                self.was_inside = true;
            }
        } else {
            self.enter_at = None;
            if self.pinned_open && self.was_inside {
                self.pinned_open = false; // opened by shortcut, visited, left: close as usual
            }
            if self.open && !self.pinned_open && !self.prompter_on {
                let t = *self.left_at.get_or_insert(now);
                if now.duration_since(t) > Duration::from_millis(450) {
                    self.open = false;
                    self.left_at = None;
                }
            }
        }
    }

    /// Size the window and put it at the top centre of the chosen display (physical pixels).
    fn place(&mut self, ctx: &egui::Context, size: Vec2, now: Instant) {
        if self.hwnd.is_none() {
            self.hwnd = win::own_window("G-Islet").map(|h| {
                win::plain_frame(h);
                h.0 as isize
            });
        }
        if self.size != Some(size) {
            self.size = Some(size);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        let m = self.monitor(now);
        let ppp = ctx.pixels_per_point();
        let w = (size.x * ppp).round() as i32;
        let x = m.rect.left + (m.rect.right - m.rect.left - w) / 2;
        // Over a fullscreen app the island moves out of sight (a hidden window would stop updating).
        let y = if self.fullscreen || self.shot_hidden() || !self.cfg.notch { m.rect.top - 4000 } else { m.rect.top };
        self.island_px = (x, y, ppp);
        match self.hwnd {
            Some(h) => win::move_window(windows::Win32::Foundation::HWND(h as _), x, y),
            None => ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(x as f32 / ppp, y as f32 / ppp))),
        }
    }

    /// The most important live thing, shown in the closed island.
    fn activity(&self, now: Instant, track: Option<&Track>) -> Option<Act> {
        let pal = self.pal;
        if let Some(s) = self.shot_countdown(now) {
            return Some(Act::Text(format!("Screenshot in {s}…"), pal.accent));
        }
        if let Some(a) = self.agent.as_ref().filter(|_| self.cfg.agents) {
            let age = store::unix_now().saturating_sub(a.at);
            let who = if a.text.is_empty() { "Agent" } else { a.text.as_str() };
            match a.state.as_str() {
                "busy" if age < 1800 => return Some(Act::Text(format!("{who} is working…"), pal.accent)),
                "ask" if age < 1800 => return Some(Act::Text(format!("{who} needs you"), Color32::from_rgb(255, 159, 10))),
                "done" if age < 20 => return Some(Act::Text(format!("{who} finished"), Color32::from_rgb(48, 209, 88))),
                _ => {}
            }
        }
        if self.osd_at.is_some_and(|t| now.duration_since(t) < Duration::from_millis(1500)) {
            return Some(Act::Volume(self.volume.level(), self.volume.muted()));
        }
        if let Some((m, t)) = &self.banner
            && now.duration_since(*t) < Duration::from_secs(5)
        {
            return Some(Act::Text(m.clone(), pal.fg));
        }
        if self.cfg.progress_where & 1 != 0
            && let Some(d) = self.downloading.lock().unwrap().first()
        {
            return Some(Act::Download(d.clone()));
        }
        if self.charging_at.is_some_and(|t| now.duration_since(t) < Duration::from_secs(4))
            && let Some((p, _)) = self.stats.lock().unwrap().battery
        {
            return Some(Act::Text(format!("⚡ Charging  {p}%"), Color32::from_rgb(48, 209, 88)));
        }
        if let Some((m, c)) = &self.message {
            return Some(Act::Text(m.clone(), widgets::rgb(*c)));
        }
        if self.timer.running() {
            return Some(Act::Text(format!("{}  {}", self.timer.label(), timers::clock(self.timer.shown(now))), pal.accent));
        }
        if self.cfg.event_alert
            && let Some(t) = self.event_soon()
        {
            return Some(Act::Text(t, pal.accent));
        }
        if self.cfg.prayer
            && let Some(t) = self.prayer_soon()
        {
            return Some(Act::Text(t, pal.accent));
        }
        if let Some(t) = track.filter(|t| t.playing) {
            let line = media::line_index(&t.lyrics, t.pos_now(now)).map(|i| t.lyrics[i].1.as_str()).filter(|l| !l.is_empty());
            return Some(Act::Text(line.map_or_else(|| format!("{} — {}", t.title, t.artist), str::to_owned), pal.fg));
        }
        let p = self.player.status.lock().unwrap();
        p.playing.then(|| Act::Text(p.title.clone(), pal.fg))
    }

    /// "Stand-up in 5 min" for an event starting within 15 minutes.
    fn event_soon(&self) -> Option<String> {
        let (today, now) = (crate::cal::today(), crate::cal::now_minutes());
        let data = self.calendar.data.lock().unwrap();
        let e = data.events.iter().find(|e| e.date == today && e.at.is_some_and(|a| a >= now && a - now <= 15))?;
        let left = e.at? - now;
        Some(if left == 0 { format!("{} now", e.title) } else { format!("{} in {left} min", e.title) })
    }

    fn prayer_times(&self) -> Option<[Option<f64>; 6]> {
        let c = self.cfg.city.as_ref()?;
        Some(prayer::times(crate::cal::today(), c.lat, c.lon, win::utc_offset_min() as f64 / 60.0, self.cfg.prayer_method, self.cfg.hanafi))
    }

    fn prayer_soon(&self) -> Option<String> {
        let now = crate::cal::now_minutes() as f64 / 60.0;
        let t = self.prayer_times()?;
        let (i, at) = t.iter().enumerate().filter(|(i, _)| *i != 1).find_map(|(i, t)| t.filter(|t| *t >= now && t - now <= 10.0 / 60.0).map(|t| (i, t)))?;
        Some(format!("{} at {}", prayer::NAMES[i], prayer::clock(Some(at))))
    }

    /// Scrolling over the island's top bar changes the volume.
    fn scroll_volume(&self, ui: &Ui, area: Rect) {
        if !self.cfg.scroll_volume {
            return;
        }
        let (over, dy) = ui.input(|i| (i.pointer.hover_pos().is_some_and(|p| area.contains(p)), widgets::wheel(i)));
        if over && dy != 0.0 {
            self.volume.send(crate::audio::Cmd::Step(if dy > 0.0 { 0.02 } else { -0.02 }));
        }
    }

    // ---------- closed island ----------
    /// The closed island's contents, in `ui.max_rect()` (its background is drawn by `notch`).
    fn closed(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        let pal = self.pal;
        let rect = ui.max_rect();
        self.scroll_volume(ui, rect);

        let (h, m, date) = widgets::local_time();
        let left = Rect::from_min_size(rect.min + vec2(14.0, 0.0), vec2(74.0, rect.height()));
        let playing = track.is_some_and(|t| t.playing);
        match (&self.art, playing) {
            (Some((_, tex)), true) => {
                let a = Rect::from_center_size(pos2(left.min.x + 11.0, rect.center().y), vec2(22.0, 22.0));
                egui::Image::new(SizedTexture::new(tex.id(), a.size())).corner_radius(5).paint_at(ui, a);
            }
            _ => match self.cfg.closed_left {
                0 => {
                    let s = self.stats.lock().unwrap().clone();
                    let font = egui::FontId::proportional(10.5);
                    let p = ui.painter();
                    p.text(pos2(left.min.x, rect.center().y - 7.0), egui::Align2::LEFT_CENTER, format!("↓ {}/s", sys::human(s.down)), font.clone(), pal.fg);
                    p.text(pos2(left.min.x, rect.center().y + 7.0), egui::Align2::LEFT_CENTER, format!("↑ {}/s", sys::human(s.up)), font, pal.weak);
                }
                1 => widgets::text_in(ui, left, Layout::left_to_right(Align::Center), RichText::new(format!("{h:02}:{m:02}")).color(pal.fg).strong()),
                3 => {
                    // Battery ring, or CPU on a PC without a battery.
                    let s = self.stats.lock().unwrap().clone();
                    let (frac, text, color) = match s.battery {
                        Some((b, charging)) => {
                            let c = if charging { Color32::from_rgb(48, 209, 88) } else if b <= 20 { Color32::from_rgb(255, 69, 58) } else { pal.fg };
                            (f32::from(b) / 100.0, format!("{b}%"), c)
                        }
                        None => (s.cpu / 100.0, format!("CPU {:.0}%", s.cpu), pal.accent),
                    };
                    let p = ui.painter();
                    let c = pos2(left.min.x + 8.0, rect.center().y);
                    widgets::ring(p, c, 7.0, frac, color, pal.weak.gamma_multiply(0.35));
                    p.text(pos2(c.x + 14.0, c.y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.0), pal.fg);
                }
                _ => {}
            },
        }
        // Right side: mic/camera dots, then the eyes (or music bars).
        let c = pos2(rect.max.x - 30.0, rect.center().y);
        if playing {
            widgets::eq_bars(ui.painter(), c, ui.input(|i| i.time) as f32, pal.accent);
        } else if self.cfg.eyes {
            let (cx, cy) = win::cursor();
            let (wx, wy, ppp) = self.island_px;
            let me = ((c.x * ppp) as i32 + wx, (c.y * ppp) as i32 + wy);
            let d = vec2((cx - me.0) as f32, (cy - me.1) as f32);
            let look = d / (d.length() + 120.0); // close to 1 when the mouse is far away
            let t = ui.input(|i| i.time);
            widgets::eyes(ui.painter(), c, look, t, pal.fg, pal.bg);
            // Redraw quickly only while the pupils actually move (a far-away mouse barely moves them);
            // otherwise wake for the next blink. Nothing at all under a fullscreen app or game.
            let pupil = ((look.x * 4.0).round() as i32, (look.y * 4.0).round() as i32);
            let moved = std::mem::replace(&mut self.eyes_pupil, pupil) != pupil;
            if !self.fullscreen {
                ui.ctx().request_repaint_after(Duration::from_secs_f64(if moved { 0.08 } else { widgets::next_blink(t) }));
            }
        }
        if self.cfg.privacy_dot {
            let pv = self.privacy.lock().unwrap();
            let mut x = c.x - 24.0;
            for (on, color) in [(!pv.cam.is_empty(), Color32::from_rgb(48, 209, 88)), (!pv.mic.is_empty(), Color32::from_rgb(255, 159, 10))] {
                if on {
                    ui.painter().circle_filled(pos2(x, rect.center().y), 3.5, color);
                    x -= 10.0;
                }
            }
        }
        let mid = Rect::from_min_max(pos2(left.max.x + 4.0, rect.min.y), pos2(rect.max.x - 64.0, rect.max.y));
        match self.activity(now, track) {
            Some(Act::Text(text, color)) => {
                widgets::text_in(ui, mid, Layout::centered_and_justified(egui::Direction::LeftToRight), RichText::new(text).color(color));
            }
            Some(Act::Volume(v, muted)) => {
                let p = ui.painter();
                let i = if muted { icon::MUTE } else { icon::VOLUME };
                p.text(pos2(mid.min.x + 10.0, mid.center().y), egui::Align2::LEFT_CENTER, i, egui::FontId::new(14.0, FontFamily::Name("icons".into())), pal.fg);
                let bar = Rect::from_min_max(pos2(mid.min.x + 34.0, mid.center().y - 3.0), pos2(mid.max.x - 44.0, mid.center().y + 3.0));
                p.rect_filled(bar, CornerRadius::same(3), pal.tile.gamma_multiply(3.0));
                let mut fill = bar;
                fill.max.x = bar.min.x + bar.width() * if muted { 0.0 } else { v };
                p.rect_filled(fill, CornerRadius::same(3), pal.accent);
                p.text(pos2(mid.max.x - 4.0, mid.center().y), egui::Align2::RIGHT_CENTER, format!("{:.0}", v * 100.0), egui::FontId::proportional(12.0), pal.fg);
            }
            Some(Act::Download(d)) => {
                let p = ui.painter();
                let y = mid.center().y - 2.0;
                p.text(pos2(mid.min.x + 6.0, y), egui::Align2::LEFT_CENTER, icon::DOWNLOAD, egui::FontId::new(13.0, FontFamily::Name("icons".into())), pal.accent);
                let size = format!("{}  ·  {}/s", sys::human(d.bytes), sys::human(d.speed));
                p.text(pos2(mid.max.x - 4.0, y), egui::Align2::RIGHT_CENTER, &size, egui::FontId::proportional(11.5), pal.weak);
                let name_w = (mid.width() - 34.0 - size.len() as f32 * 6.0).max(20.0);
                let name = widgets::truncate(&d.name, (name_w / 6.5) as usize);
                p.text(pos2(mid.min.x + 26.0, y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.0), pal.fg);
                // The full size isn't known, so a short bar slides along under the text.
                let track = Rect::from_min_max(pos2(mid.min.x + 6.0, mid.max.y - 7.0), pos2(mid.max.x - 4.0, mid.max.y - 5.0));
                p.rect_filled(track, CornerRadius::same(1), pal.tile.gamma_multiply(3.0));
                widgets::sliding_bar(ui, track, pal.accent);
            }
            None => {
                if self.cfg.closed_left != 1 {
                    // "Sat 15:49": the day quiet, the time bigger and brighter.
                    let day = date.split(' ').next().unwrap_or_default();
                    let fmt = |size: f32, color: Color32| egui::TextFormat { font_id: egui::FontId::proportional(size), color, valign: Align::Center, ..Default::default() };
                    let mut job = egui::text::LayoutJob::default();
                    job.append(day, 0.0, fmt(12.5, pal.weak));
                    job.append(&format!("{h:02}:{m:02}"), 7.0, fmt(16.5, pal.fg));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(mid).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)), |ui| {
                        ui.add(egui::Label::new(job).selectable(false));
                    });
                }
            }
        }
    }

    // ---------- open island ----------
    fn panel(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        let rect = ui.max_rect(); // background drawn by `notch`
        if !self.shown(self.page) {
            self.page = PAGES.iter().map(|x| x.0).find(|&p| self.shown(p)).unwrap_or(Page::Home);
        }
        let inner = rect.shrink2(vec2(18.0, 10.0));
        let header = Rect::from_min_size(inner.min, vec2(inner.width(), 40.0));
        let footer = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 28.0), inner.max);
        let body = Rect::from_min_max(pos2(inner.min.x, header.max.y + 8.0), pos2(inner.max.x, footer.min.y - 6.0));
        self.scroll_volume(ui, header);
        ui.scope_builder(egui::UiBuilder::new().max_rect(header).layout(Layout::left_to_right(Align::Center)), |ui| self.header(ui));
        // A new page slides in from the side it is on and fades up.
        if self.page != self.page_prev {
            let idx = |p: Page| PAGES.iter().position(|x| x.0 == p).unwrap_or(0) as f32;
            self.page_dir = (idx(self.page) - idx(self.page_prev)).signum();
            self.page_prev = self.page;
            self.page_at = now;
        }
        let k = shell::ease(now.duration_since(self.page_at).as_secs_f32() / 0.25);
        if k < 1.0 {
            ui.ctx().request_repaint();
        }
        let slid = body.translate(vec2(self.page_dir * 36.0 * (1.0 - k), 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(slid).layout(Layout::top_down(Align::Min)), |ui| {
            ui.set_clip_rect(body.intersect(ui.clip_rect()));
            ui.multiply_opacity(0.2 + 0.8 * k);
            self.page(ui, now, track);
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer).layout(Layout::left_to_right(Align::Center)), |ui| self.footer(ui));
    }

    fn header(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 16.0, pal.accent);
        let initial = self.cfg.name.chars().next().map_or('·', |c| c.to_uppercase().next().unwrap_or(c));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(16.0), widgets::contrast(pal.accent));
        let hi = if self.cfg.name.trim().is_empty() { "hi there".to_owned() } else { format!("hi, {}", self.cfg.name.trim()) };
        ui.label(RichText::new(hi).family(FontFamily::Name("script".into())).size(20.0).color(pal.fg));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let gear = ui.add(egui::Button::new(ic(icon::SETTINGS, 16.0).color(if self.settings_open { pal.accent } else { pal.fg })).frame(false));
            if gear.on_hover_text("Settings").clicked() {
                self.open_settings(ui.ctx());
            }
            ui.add_space(6.0);
            let (h, m, date) = widgets::local_time();
            ui.label(RichText::new(format!("{h:02}:{m:02}")).size(20.0).strong().color(pal.fg));
            ui.label(RichText::new(date).color(pal.weak));
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let shown: Vec<Page> = PAGES.iter().map(|x| x.0).filter(|&p| self.shown(p)).collect();
        let cur = shown.iter().position(|&p| p == self.page).unwrap_or(0);
        let mut go = None;
        let icons_w = shown.len() as f32 * 34.0 + 2.0 * 30.0;
        ui.add_space(((ui.available_width() - icons_w) / 2.0).max(0.0));
        if widgets::icon_button(ui, icon::LEFT, 12.0, "Previous page").clicked() {
            go = Some((cur + shown.len() - 1) % shown.len());
        }
        for (i, &p) in shown.iter().enumerate() {
            let (_, name, ch) = PAGES.iter().find(|x| x.0 == p).copied().unwrap_or(PAGES[0]);
            let sel = p == self.page;
            let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
            if sel {
                ui.painter().rect_filled(rect, CornerRadius::same(self.cfg.radius.min(13)), pal.accent);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(self.cfg.radius.min(13)), pal.tile);
            }
            let color = if sel { widgets::contrast(pal.accent) } else { pal.weak };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ch, egui::FontId::new(14.0, FontFamily::Name("icons".into())), color);
            if resp.on_hover_text(name).clicked() {
                go = Some(i);
            }
        }
        if widgets::icon_button(ui, icon::RIGHT, 12.0, "Next page").clicked() {
            go = Some((cur + 1) % shown.len());
        }
        if let Some(i) = go {
            self.page = shown[i];
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        let now = Instant::now();
        self.style(ctx);
        self.poll(ctx, now);
        self.hover(ctx, now);
        self.capture_tick(ctx, now);
        let track = self.media.track.lock().unwrap().clone();
        match track.as_ref().and_then(|t| t.art.clone().map(|a| (t.art_id, a))) {
            Some((id, img)) if self.art.as_ref().map(|a| a.0) != Some(id) => {
                self.art = Some((id, ctx.load_texture("art", (*img).clone(), egui::TextureOptions::LINEAR)));
            }
            None => self.art = None,
            _ => {}
        }
        self.notch(ui, now, track.as_ref());
        self.dock(ctx, now);
        self.desk(ctx, now);
        self.settings_window(ctx, now);
        let on_battery = matches!(self.stats.lock().unwrap().battery, Some((_, false)));
        let busy = track.is_some_and(|t| t.playing) || self.timer.running() || self.open || self.prompter_on;
        ctx.request_repaint_after(Duration::from_millis(if busy && !on_battery { 100 } else { 500 }));
    }

    fn on_exit(&mut self) {
        let now = Instant::now();
        self.appbar_off();
        self.save_cfg();
        store::save("notes.json", &self.notes);
        store::save("shelf.json", &self.shelf);
        store::save_secret("clips.bin", &self.clips);
        self.save_timer(now);
        self.apps.save();
        if self.cfg.taskbar_hidden_by_us {
            win::set_taskbar_hidden(false, self.cfg.taskbar_was_autohide);
            self.cfg.taskbar_hidden_by_us = false;
            TASKBAR.store(0, Ordering::Relaxed);
            self.save_cfg();
        }
    }
}
