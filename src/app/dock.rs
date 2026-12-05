//! The Dock: a bar at the bottom of the screen with a Start button, pinned and running apps,
//! and a small tray (volume, network, CPU/RAM, weather, clock, show desktop).

use super::App;
use super::widgets::{self, icon};
use crate::apps::Win;
use crate::store::{Config, Pin};
use crate::{sys, weather, win};
use eframe::egui::load::SizedTexture;
use eframe::egui::{self, Align2, CornerRadius, FontFamily, FontId, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct DockState {
    shown: bool,
    left_at: Option<Instant>,
    hwnd: Option<isize>,
    size: Option<Vec2>,
    /// The last app window in front, so a click can tell "bring to front" from "minimise".
    last_fg: isize,
    /// The open menu, and the window that was in front when it opened (it closes when that changes).
    menu: Option<Menu>,
    menu_fg: isize,
    hovered: bool,
    /// Apps in the Windows system tray, read when the arrow menu opens (None while reading).
    tray: Arc<Mutex<Option<Vec<win::TrayApp>>>>,
    tray_tex: HashMap<String, Option<egui::TextureHandle>>,
    /// The tray app whose right-click actions the tray menu shows instead of the list.
    tray_pick: Option<usize>,
    /// Click-through shape of the split Dock (physical pixels): wanted this frame, and applied.
    region_want: Vec<[i32; 4]>,
    region: Vec<[i32; 4]>,
    /// The search box's text, and whether the Dock window was allowed to take the keyboard for it.
    search: String,
    typing: bool,
    /// Where the empty-Dock right-click menu opens (x, top of the part).
    bar_x: f32,
    bar_top: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    /// Right-click menu of the Dock item at this index.
    App(usize),
    /// Right-click menu of the Start button.
    Start,
    /// Apps running in the Windows system tray, from the arrow.
    Tray,
    /// Output device, master and per-app volume, from the volume icon.
    Sound,
    /// Ask Google AI / Gemini, from the search icon or Win+G.
    Search,
    /// AI agent usage, from its tray item.
    Usage,
    /// Right-click on an empty part of the Dock.
    Bar,
}

enum Item {
    Start,
    App { target: String, name: String, pin: Option<usize>, windows: Vec<isize> },
}

const PAD: f32 = 8.0;
/// Gap between a split Dock's side parts and the screen edge.
const EDGE: f32 = 8.0;
const GAP: f32 = 6.0;
const ROW: f32 = 26.0;
const MAX_ROWS: usize = 14;
/// Start's right-click menu; "-" is a separator.
const START_MENU: [(char, &str); 12] = [
    ('\u{E756}', "Terminal"),
    ('\u{E9D9}', "Task Manager"),
    ('\u{E713}', "Settings"),
    ('\u{E8B7}', "File Explorer"),
    ('\u{E721}', "Search"),
    ('\u{E7C5}', "Run"),
    (' ', "-"),
    ('\u{E72E}', "Lock"),
    ('\u{E708}', "Sleep"),
    ('\u{E748}', "Sign out"),
    ('\u{E777}', "Restart"),
    ('\u{E7E8}', "Shut down"),
];

/// Width and height a menu needs inside the Dock window.
/// Rows the sound mixer needs: a heading, the devices, the master slider, the apps, the settings link.
fn sound_rows(mx: &crate::audio::Mixer) -> usize {
    1 + mx.devices.len().max(1) + 1 + mx.apps.len().min(MAX_ROWS) + 1
}

type Icon = Option<egui::TextureHandle>;

fn bar_h(s: f32) -> f32 {
    s + 2.0 * PAD + 6.0
}

/// Height of a split Dock's Start and tray parts: half the middle one.
fn side_h(s: f32) -> f32 {
    (bar_h(s) * 0.5).max(40.0)
}

fn png_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let c = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    Some(ctx.load_texture(name, c, egui::TextureOptions::LINEAR))
}

fn menu_size(m: Menu, items: &[Item], tray_apps: usize, sound: usize) -> Vec2 {
    let (rows, seps, w) = match m {
        Menu::App(i) => (3 + usize::from(matches!(items.get(i), Some(Item::App { windows, .. }) if !windows.is_empty())), 0, 190.0),
        Menu::Start => {
            let seps = START_MENU.iter().filter(|e| e.1 == "-").count();
            (START_MENU.len() - seps, seps, 190.0)
        }
        Menu::Tray => (tray_apps.clamp(1, MAX_ROWS), 0, 300.0),
        Menu::Sound => (sound, 3, 340.0),
        Menu::Search => (3, 0, 420.0),
        Menu::Usage => (7, 0, 300.0),
        Menu::Bar => (3, 1, 200.0),
    };
    vec2(w, rows as f32 * ROW + seps as f32 * 8.0 + 24.0)
}

/// One menu line: an app icon or a symbol, then the text.
fn menu_row(ui: &mut Ui, pal: widgets::Pal, radius: u8, tex: Option<&egui::TextureHandle>, glyph: char, text: &str, strong: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW - 2.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(radius.min(8)), pal.tile);
    }
    let icon_at = pos2(r.min.x + 16.0, r.center().y);
    match tex {
        Some(t) => {
            egui::Image::new(SizedTexture::new(t.id(), vec2(16.0, 16.0))).paint_at(ui, Rect::from_center_size(icon_at, vec2(16.0, 16.0)));
        }
        None => {
            p.text(icon_at, Align2::CENTER_CENTER, glyph, FontId::new(13.0, FontFamily::Name("icons".into())), pal.fg);
        }
    }
    let color = if strong { pal.accent } else { pal.fg };
    p.text(pos2(r.min.x + 32.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(13.0), color);
    resp
}

/// File Explorer, Edge, Chrome (when installed) and Settings, added once.
pub fn default_pins(cfg: &mut Config) {
    if cfg.pins_set {
        return;
    }
    cfg.pins_set = true;
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut add = |path: String, name: &str| cfg.pins.push(Pin { exe: path.to_lowercase(), path, name: name.into() });
    add(format!(r"{windir}\explorer.exe"), "File Explorer");
    for (exe, name) in [("msedge.exe", "Edge"), ("chrome.exe", "Chrome")] {
        if let Some(p) = app_path(exe) {
            add(p, name);
        }
    }
    add(r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel".into(), "Settings");
}

/// Where an installed program lives, from the "App Paths" registry key.
fn app_path(exe: &str) -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
        let p: String = RegKey::predef(root).open_subkey(&key).ok()?.get_value("").ok()?;
        let p = p.trim_matches('"').to_owned();
        std::path::Path::new(&p).exists().then_some(p)
    })
}

fn pin_for(path: &std::path::Path) -> Pin {
    let name = path.file_stem().map_or_else(|| path.display().to_string(), |s| s.to_string_lossy().into_owned());
    let is_lnk = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    let exe = if is_lnk { win::shortcut_target(path).unwrap_or_else(|| path.display().to_string()) } else { path.display().to_string() };
    Pin { path: path.display().to_string(), name, exe: exe.to_lowercase() }
}

impl DockState {
    /// The last app window that was in front.
    pub(super) fn last_fg(&self) -> isize {
        self.last_fg
    }
}

/// The two short lines of the Dock's usage item.
fn usage_lines(u: &crate::usage::Usage, now: u64) -> (String, String) {
    use crate::usage::{left, short};
    if let Some(c) = &u.claude
        && let Some((_, end)) = c.block_span
    {
        return (format!("AI {}", short(c.block)), format!("↻ {}", left(end.saturating_sub(now))));
    }
    if let Some(l) = u.codex.as_ref().and_then(|c| c.primary.as_ref()) {
        return (format!("AI {:.0}%", l.used_percent), format!("↻ {}", left(l.resets_at.saturating_sub(now))));
    }
    let today = u.claude.as_ref().map_or(0, |c| c.today) + u.codex.as_ref().map_or(0, |c| c.today);
    ("AI idle".into(), format!("today {}", short(today)))
}

/// Percent-encode a search for a URL query.
fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl App {
    fn dock_items(&self, windows: &[Win]) -> Vec<Item> {
        let mut items = vec![Item::Start];
        let mut used = vec![false; windows.len()];
        for (i, p) in self.cfg.pins.iter().enumerate() {
            let mut ws = Vec::new();
            for (k, w) in windows.iter().enumerate() {
                if w.target.to_lowercase() == p.exe {
                    ws.push(w.hwnd);
                    used[k] = true;
                }
            }
            items.push(Item::App { target: p.path.clone(), name: p.name.clone(), pin: Some(i), windows: ws });
        }
        if self.cfg.dock_running {
            for (k, w) in windows.iter().enumerate() {
                if used[k] || w.target.is_empty() {
                    continue;
                }
                let key = w.target.to_lowercase();
                let same = items.iter_mut().find(|it| matches!(it, Item::App { target, pin: None, .. } if target.to_lowercase() == key));
                match same {
                    Some(Item::App { windows, .. }) => windows.push(w.hwnd),
                    _ => items.push(Item::App { target: w.target.clone(), name: w.app_name(), pin: None, windows: vec![w.hwnd] }),
                }
            }
        }
        items
    }

    fn tray_width(&self) -> f32 {
        let c = &self.cfg;
        let downloading = c.progress_where & 2 != 0 && !self.downloading.lock().unwrap().is_empty();
        [
            (c.search, 30.0),
            (c.usage_where & 2 != 0, 64.0),
            (downloading, 92.0),
            (c.tray_windows, 22.0),
            (c.tray_volume, 34.0),
            (c.tray_net, 86.0),
            (c.tray_cpu, 78.0),
            (c.tray_weather, 70.0),
            (c.tray_clock, 74.0),
            (c.tray_desktop, 14.0),
        ]
            .iter()
            .filter(|x| x.0)
            .map(|x| x.1 + GAP)
            .sum()
    }

    /// Widths of the left (Start), middle (apps) and right (tray) parts. Not split: all in the middle.
    fn part_widths(&self, n_items: usize) -> (f32, f32, f32) {
        let s = self.cfg.dock_size as f32;
        // Room at both ends for the magnified icon pushing its neighbours aside.
        let mag = if self.cfg.dock_magnify { s * 0.5 } else { 0.0 };
        if self.cfg.dock_split {
            let apps = n_items.saturating_sub(1) as f32;
            let tray = self.tray_width();
            let right = if tray > 0.0 { 2.0 * PAD + tray - GAP } else { 0.0 };
            (side_h(s), (2.0 * PAD + apps * (s + GAP) - GAP + mag).max(s + 2.0 * PAD), right)
        } else {
            (0.0, 2.0 * PAD + n_items as f32 * (s + GAP) + 10.0 + self.tray_width() + mag, 0.0)
        }
    }

    /// Tray apps for the arrow menu, with their icons.
    fn tray_list(&mut self, ctx: &egui::Context) -> (Option<Vec<(String, String)>>, Vec<Icon>) {
        let arc = self.dock.tray.clone();
        let guard = arc.lock().unwrap();
        let Some(list) = guard.as_ref() else { return (None, Vec::new()) };
        let mut icons = Vec::new();
        for a in list {
            let t = match self.dock.tray_tex.get(&a.exe) {
                Some(t) => t.clone(),
                None => {
                    let t = png_texture(ctx, &a.exe, &a.png);
                    self.dock.tray_tex.insert(a.exe.clone(), t.clone());
                    t
                }
            };
            icons.push(t.or_else(|| self.icons.get(ctx, &a.exe)));
        }
        (Some(list.iter().map(|a| (a.name.clone(), a.exe.clone())).collect()), icons)
    }

    /// Show, place and draw the Dock window. Called once per frame from the island.
    pub(super) fn dock(&mut self, ctx: &egui::Context, now: Instant) {
        let vp = egui::ViewportId::from_hash_of("g-islet-dock");
        if !self.cfg.dock {
            return; // an immediate viewport that is not shown this frame is closed by egui
        }
        let windows = self.apps.windows.lock().unwrap().clone();
        let fg = win::window::foreground();
        if windows.iter().any(|w| w.hwnd == fg) {
            self.dock.last_fg = fg;
        }
        // The Dock never takes focus (except for the search box), so "clicked somewhere else"
        // shows up as a new window in front.
        if Some(fg) == self.dock.hwnd {
            self.dock.menu_fg = fg;
        }
        if self.dock.menu.is_some() && fg != self.dock.menu_fg {
            self.dock.menu = None;
        }
        let items = self.dock_items(&windows);
        let s = self.cfg.dock_size as f32;
        let (_, mid_w, _) = self.part_widths(items.len());
        // Room for magnified icons stays reserved while magnify is on: resizing the window on hover stutters.
        let headroom = if self.cfg.dock_magnify { s * 0.5 } else { 0.0 };
        let sound = self.dock.menu == Some(Menu::Sound);
        self.volume.watch.store(sound, std::sync::atomic::Ordering::Relaxed);
        let rows = sound_rows(&self.volume.mixer.lock().unwrap());
        let tray_n = if self.dock.tray_pick.is_some() { 6 } else { self.dock.tray.lock().unwrap().as_ref().map_or(1, Vec::len) };
        let menu = self.dock.menu.map_or(Vec2::ZERO, |m| menu_size(m, &items, tray_n, rows));
        let m = self.mon;
        let ppp = self.island_px.2;
        // Split, the window spans the display and only its three parts take clicks (see set_region).
        let width = if self.cfg.dock_split { (m.rect.right - m.rect.left) as f32 / ppp } else { mid_w.max(200.0).max(menu.x + 16.0) };
        let size = vec2(width, bar_h(s) + headroom.max(menu.y) + 2.0);

        // Auto-hide: appear when the mouse touches the bottom edge, go after it leaves.
        let (cx, cy) = win::cursor();
        let bottom = if self.cfg.hide_taskbar { m.rect.bottom } else { m.work.bottom };
        let (w_px, h_px) = ((size.x * ppp).round() as i32, (size.y * ppp).round() as i32);
        let x = m.rect.left + (m.rect.right - m.rect.left - w_px) / 2;
        let y = bottom - h_px - (4.0 * ppp) as i32;
        let over = if self.dock.region.len() < 2 {
            cx >= x && cx < x + w_px && cy >= y && cy < bottom
        } else {
            let (rx, ry) = (cx - x, cy - y);
            self.dock.region.iter().any(|r| rx >= r[0] && rx < r[2] && ry >= r[1] && ry < r[3])
        };
        let at_edge = cy >= m.rect.bottom - 2 && cx >= m.rect.left && cx < m.rect.right;
        if !self.cfg.dock_autohide || over || at_edge || self.dock.menu == Some(Menu::Search) {
            self.dock.shown = true;
            self.dock.left_at = None;
        } else if self.dock.shown {
            let t = *self.dock.left_at.get_or_insert(now);
            if now.duration_since(t) > Duration::from_millis(700) {
                self.dock.shown = false;
                self.dock.menu = None;
            }
        }
        let visible = self.dock.shown && !self.fullscreen && !self.shot_hidden();

        if self.dock.size != Some(size) {
            self.dock.size = Some(size);
            ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::InnerSize(size));
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("G-Islet Dock")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_has_shadow(false)
            .with_inner_size(size)
            .with_position([-30000.0, -30000.0]);
        ctx.show_viewport_immediate(vp, builder, |ui, _| self.dock_ui(ui, &items, now));
        if self.dock.hwnd.is_none() {
            self.dock.hwnd = win::own_window("G-Islet Dock").map(|h| {
                win::no_activate(h, true);
                win::plain_frame(h);
                h.0 as isize
            });
        }
        if let Some(h) = self.dock.hwnd {
            if self.dock.region != self.dock.region_want {
                self.dock.region = self.dock.region_want.clone();
                let hwnd = windows::Win32::Foundation::HWND(h as _);
                // The last entry is not a rectangle: it carries the corner rounding (see dock_ui).
                if let Some((last, rects)) = self.dock.region.split_last() {
                    win::set_region(hwnd, Some(rects), last[0]);
                    win::blur(hwnd, self.cfg.theme == crate::store::Theme::Glass);
                }
            }
            let (px, py) = if visible { (x, y) } else { (-30000, -30000) };
            win::move_window(windows::Win32::Foundation::HWND(h as _), px, py);
            // The search box needs the keyboard: let the Dock window be activated while it is open.
            let typing = visible && self.dock.menu == Some(Menu::Search);
            if typing != self.dock.typing {
                self.dock.typing = typing;
                win::no_activate(windows::Win32::Foundation::HWND(h as _), !typing);
                if typing {
                    win::window::activate(h);
                }
            }
        }
        if self.cfg.dock_autohide {
            ctx.request_repaint_after(Duration::from_millis(120)); // keep watching the bottom edge
        }
    }

    fn toggle_menu(&mut self, m: Menu) {
        self.dock.menu = if self.dock.menu == Some(m) { None } else { Some(m) };
        self.dock.tray_pick = None;
        self.dock.menu_fg = win::window::foreground();
    }

    /// Win+G: show the Dock with its search box open.
    pub(super) fn open_search(&mut self, now: Instant) {
        if !self.cfg.dock || !self.cfg.search {
            self.notify("Search lives in the Dock: turn on the Dock and its search in Settings", now);
            return;
        }
        self.dock.menu = Some(Menu::Search);
        self.dock.menu_fg = win::window::foreground();
        self.dock.shown = true;
        self.dock.left_at = None;
    }

    /// Ask Google AI Mode in the browser, or open the Gemini app with the question copied.
    fn run_search(&mut self, now: Instant) {
        let q = self.dock.search.trim().to_owned();
        if q.is_empty() {
            return;
        }
        if self.cfg.search_ai_mode {
            win::open(&format!("https://www.google.com/search?udm=50&q={}", url_encode(&q)));
        } else {
            // Gemini has no address that fills in a question, so it goes on the clipboard.
            crate::clip::copy(&q);
            win::open("https://gemini.google.com/app");
            self.banner = Some(("Question copied: press Ctrl+V in Gemini".into(), now));
        }
        self.dock.search.clear();
    }

    fn dock_ui(&mut self, ui: &mut Ui, items: &[Item], now: Instant) {
        let pal = self.pal;
        let s = self.cfg.dock_size as f32;
        let full = ui.max_rect();
        let split = self.cfg.dock_split;
        let (lw, mw, rw) = self.part_widths(items.len());
        let (bh, sh) = (bar_h(s), side_h(s));
        let mid_bar = Rect::from_min_size(pos2(full.center().x - mw / 2.0, full.max.y - bh), vec2(mw, bh));
        let left_bar = split.then(|| Rect::from_min_size(pos2(full.min.x + EDGE, full.max.y - sh), vec2(lw, sh)));
        let right_bar = (split && rw > 0.0).then(|| Rect::from_min_size(pos2(full.max.x - EDGE - rw, full.max.y - sh), vec2(rw, sh)));
        let p = ui.painter().clone();
        let (radius, round) = (self.cfg.radius as f32 * 1.3, self.cfg.dock_round);
        for (bar, on) in [(left_bar, round[0]), (Some(mid_bar), round[1]), (right_bar, round[2])] {
            if let Some(b) = bar {
                let r = if on { radius.min(b.height() / 2.0) as u8 } else { 0 };
                p.rect_filled(b, CornerRadius::same(r), pal.bg.gamma_multiply(0.94));
            }
        }
        let hover = ui.input(|i| i.pointer.hover_pos());
        self.dock.hovered = hover.is_some();
        // Right-click on an empty part of the Dock (icons, added later, take their own clicks first).
        let mut menu_at: Option<(f32, f32)> = None;
        for (k, b) in [left_bar, Some(mid_bar), right_bar].into_iter().enumerate() {
            let Some(b) = b else { continue };
            let resp = ui.interact(b, ui.scope_id().with(("bar", k)), Sense::click());
            if resp.secondary_clicked() {
                self.dock.bar_x = resp.interact_pointer_pos().map_or(b.center().x, |p| p.x);
                self.dock.bar_top = b.min.y;
                self.toggle_menu(Menu::Bar);
            }
        }
        if self.dock.menu == Some(Menu::Bar) {
            menu_at = Some((self.dock.bar_x, self.dock.bar_top));
        }

        // Files dropped on the Dock are pinned.
        let dropped: Vec<_> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            for d in dropped {
                let pin = pin_for(&d);
                if !self.cfg.pins.iter().any(|x| x.path == pin.path) {
                    self.cfg.pins.push(pin);
                }
            }
            self.save_cfg();
        }

        // Icons in the middle part, in order; Start is there too unless the Dock is split.
        let mag_on = self.cfg.dock_magnify;
        let pad0 = if mag_on { s * 0.25 } else { 0.0 };
        let in_mid: Vec<usize> = (0..items.len()).filter(|&i| !(split && matches!(items[i], Item::Start))).collect();
        let base_x = mid_bar.min.x + PAD + pad0;
        let base_cx = |j: usize| base_x + j as f32 * (s + GAP) + s / 2.0;
        // Only the icon under the mouse grows; its neighbours move aside so nothing overlaps.
        let hovered = hover
            .filter(|h| mag_on && h.y >= mid_bar.min.y - s * 0.5 && h.y <= mid_bar.max.y)
            .and_then(|h| (0..in_mid.len()).find(|&j| (h.x - base_cx(j)).abs() <= (s + GAP) / 2.0));
        let grow: Vec<f32> = (0..in_mid.len()).map(|j| s * 0.5 * ui.ctx().animate_bool_with_time(ui.scope_id().with(("zoom", j)), hovered == Some(j), 0.12)).collect();
        // What the app menu is about.
        let mut app_menu = None;
        for (i, item) in items.iter().enumerate() {
            let pos = in_mid.iter().position(|&k| k == i);
            let (cx, sz, bar, hit) = match (pos, left_bar) {
                (None, Some(lb)) => (lb.center().x, lb.height() - 14.0, lb, lb),
                _ => {
                    let j = pos.unwrap_or(0);
                    let shift = grow[..j].iter().sum::<f32>() / 2.0 - grow[j + 1..].iter().sum::<f32>() / 2.0;
                    let hit = Rect::from_min_max(pos2(base_cx(j) - (s + GAP) / 2.0, mid_bar.min.y), pos2(base_cx(j) + (s + GAP) / 2.0, mid_bar.max.y));
                    (base_cx(j) + shift, s + grow[j], mid_bar, hit)
                }
            };
            // Icons stand on a line near the bottom (the running dot goes below); Start alone is centred.
            let base_y = if bar == mid_bar { bar.max.y - PAD - 6.0 } else { bar.center().y + sz / 2.0 };
            let icon_rect = Rect::from_min_max(pos2(cx - sz / 2.0, base_y - sz), pos2(cx + sz / 2.0, base_y));
            let resp = ui.interact(hit, ui.scope_id().with(("dock", i)), Sense::click());
            match item {
                Item::Start => {
                    // A 3×3 grid of dots: "all apps".
                    let q = icon_rect.shrink(sz * 0.22);
                    for k in 0..9 {
                        let c = q.min + vec2((k % 3) as f32 * q.width() / 2.0, (k / 3) as f32 * q.height() / 2.0);
                        p.circle_filled(c, sz * 0.075, pal.accent);
                    }
                    let resp = resp.on_hover_text("Start — right-click for more");
                    if resp.clicked() {
                        self.dock.menu = None;
                        win::send_keys(win::keys::START);
                    }
                    if resp.secondary_clicked() {
                        self.toggle_menu(Menu::Start);
                    }
                    if self.dock.menu == Some(Menu::Start) {
                        menu_at = Some((cx, bar.min.y));
                    }
                }
                Item::App { target, name, pin, windows } => {
                    match self.icons.get(ui.ctx(), target) {
                        Some(tex) => {
                            egui::Image::new(SizedTexture::new(tex.id(), icon_rect.size())).paint_at(ui, icon_rect);
                        }
                        None => {
                            p.rect_filled(icon_rect.shrink(2.0), CornerRadius::same(self.cfg.radius.min(12)), pal.tile);
                            let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                            p.text(icon_rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(sz * 0.45), pal.fg);
                        }
                    }
                    if !windows.is_empty() {
                        let active = windows.contains(&self.dock.last_fg);
                        let w = if active { 12.0 } else { 5.0 };
                        let dot = Rect::from_center_size(pos2(cx, bar.max.y - 5.0), vec2(w, 4.0));
                        p.rect_filled(dot, CornerRadius::same(2), if active { pal.accent } else { pal.weak });
                    }
                    let resp = resp.on_hover_text(name);
                    if resp.clicked() {
                        self.dock.menu = None;
                        if windows.is_empty() {
                            win::open(target);
                        } else if windows.contains(&self.dock.last_fg) {
                            win::window::minimize(self.dock.last_fg);
                        } else {
                            win::window::activate(windows[0]);
                        }
                    }
                    if resp.secondary_clicked() {
                        self.toggle_menu(Menu::App(i));
                    }
                    if self.dock.menu == Some(Menu::App(i)) {
                        menu_at = Some((cx, bar.min.y));
                        app_menu = Some((target.clone(), *pin, windows.clone()));
                    }
                }
            }
        }

        // The tray: after a divider in the middle part, or in the right part when split.
        let tray_bar = right_bar.unwrap_or(mid_bar);
        let mut x = match right_bar {
            Some(r) => r.min.x + PAD,
            None => {
                let x = base_x + in_mid.len() as f32 * (s + GAP) + pad0 + 2.0;
                p.line_segment([pos2(x, mid_bar.min.y + 10.0), pos2(x, mid_bar.max.y - 10.0)], Stroke::new(1.0, pal.weak.gamma_multiply(0.4)));
                x + 8.0
            }
        };
        let mid = tray_bar.center().y;
        let font = FontId::proportional(11.5);
        let st = self.stats.lock().unwrap().clone();
        let mut slot = |w: f32, ui: &mut Ui, tip: &str| -> (Rect, egui::Response) {
            let r = Rect::from_min_size(pos2(x, tray_bar.min.y + 4.0), vec2(w, tray_bar.height() - 8.0));
            x += w + GAP;
            let resp = ui.interact(r, ui.scope_id().with(("tray", tip)), Sense::click()).on_hover_text(tip);
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(self.cfg.radius.min(10)), pal.tile);
            }
            (r, resp)
        };
        let (mut windows_clicked, mut sound_clicked, mut search_clicked, mut usage_clicked) = (false, false, false, false);
        let icons_font = |size: f32| FontId::new(size, FontFamily::Name("icons".into()));
        if self.cfg.search {
            let (r, resp) = slot(30.0, ui, "Ask Google AI (Win+G)");
            let on = self.dock.menu == Some(Menu::Search);
            p.text(r.center(), Align2::CENTER_CENTER, icon::SEARCH, icons_font(15.0), if on { pal.accent } else { pal.fg });
            search_clicked = resp.clicked();
            if on {
                menu_at = Some((r.center().x, tray_bar.min.y));
            }
        }
        if self.cfg.usage_where & 2 != 0 {
            let (r, resp) = slot(64.0, ui, "AI agent usage — click for details");
            let (top, bottom) = usage_lines(&self.usage.lock().unwrap(), crate::store::unix_now());
            p.text(pos2(r.min.x + 4.0, mid - 7.0), Align2::LEFT_CENTER, top, font.clone(), pal.fg);
            p.text(pos2(r.min.x + 4.0, mid + 7.0), Align2::LEFT_CENTER, bottom, font.clone(), pal.weak);
            usage_clicked = resp.clicked();
            if self.dock.menu == Some(Menu::Usage) {
                menu_at = Some((r.center().x, tray_bar.min.y));
            }
        }
        let download = self.downloading.lock().unwrap().first().cloned();
        if self.cfg.progress_where & 2 != 0
            && let Some(d) = download
        {
            let (r, _) = slot(92.0, ui, "Download in progress");
            p.text(pos2(r.min.x + 4.0, mid - 8.0), Align2::LEFT_CENTER, icon::DOWNLOAD, icons_font(11.0), pal.accent);
            p.text(pos2(r.min.x + 18.0, mid - 8.0), Align2::LEFT_CENTER, format!("{}/s", sys::human(d.speed)), font.clone(), pal.fg);
            p.text(pos2(r.min.x + 4.0, mid + 5.0), Align2::LEFT_CENTER, widgets::truncate(&d.name, 14), font.clone(), pal.weak);
            // No full size is known, so a short bar slides along the bottom.
            let track = Rect::from_min_max(pos2(r.min.x + 4.0, r.max.y - 4.0), pos2(r.max.x - 4.0, r.max.y - 2.0));
            widgets::sliding_bar(ui, track, pal.accent);
        }
        if self.cfg.tray_windows {
            let (r, resp) = slot(22.0, ui, "Apps in the system tray");
            let on = self.dock.menu == Some(Menu::Tray);
            p.text(r.center(), Align2::CENTER_CENTER, icon::UP, FontId::new(11.0, FontFamily::Name("icons".into())), if on { pal.accent } else { pal.fg });
            windows_clicked = resp.clicked();
            if on {
                menu_at = Some((r.center().x, tray_bar.min.y));
            }
        }
        if self.cfg.tray_volume {
            let tip = if self.cfg.sound_mixer { "Volume — scroll to change, click for the sound mixer" } else { "Volume — scroll to change, click for quick settings" };
            let (r, resp) = slot(34.0, ui, tip);
            let ch = if self.volume.muted() { icon::MUTE } else { icon::VOLUME };
            p.text(r.center(), Align2::CENTER_CENTER, ch, FontId::new(16.0, FontFamily::Name("icons".into())), pal.fg);
            let dy = ui.input(widgets::wheel);
            if resp.hovered() && dy != 0.0 {
                self.volume.send(crate::audio::Cmd::Step(if dy > 0.0 { 0.02 } else { -0.02 }));
            }
            if resp.clicked() {
                if self.cfg.sound_mixer {
                    sound_clicked = true;
                } else {
                    win::send_keys(win::keys::QUICK_SETTINGS);
                }
            }
            if self.dock.menu == Some(Menu::Sound) {
                menu_at = Some((r.center().x, tray_bar.min.y));
            }
        }
        if self.cfg.tray_net {
            let (r, _) = slot(86.0, ui, "Network speed");
            p.text(pos2(r.min.x + 4.0, mid - 7.0), Align2::LEFT_CENTER, format!("↓ {}/s", sys::human(st.down)), font.clone(), pal.fg);
            p.text(pos2(r.min.x + 4.0, mid + 7.0), Align2::LEFT_CENTER, format!("↑ {}/s", sys::human(st.up)), font.clone(), pal.weak);
        }
        if self.cfg.tray_cpu {
            let (r, resp) = slot(78.0, ui, "CPU and memory — click for Task Manager");
            p.text(pos2(r.min.x + 4.0, mid - 7.0), Align2::LEFT_CENTER, format!("CPU {:.0}%", st.cpu), font.clone(), pal.fg);
            let mem = widgets::frac(st.mem_used, st.mem_total) * 100.0;
            p.text(pos2(r.min.x + 4.0, mid + 7.0), Align2::LEFT_CENTER, format!("RAM {mem:.0}%"), font.clone(), pal.weak);
            if resp.clicked() {
                win::open("taskmgr.exe");
            }
        }
        if self.cfg.tray_weather {
            let (r, resp) = slot(70.0, ui, "Weather — click to open");
            let w = self.weather.lock().unwrap();
            if let Some((t, code)) = w.now {
                p.text(pos2(r.min.x + 4.0, mid - 7.0), Align2::LEFT_CENTER, format!("{} {}", weather::describe(code).0, widgets::temp(t, self.cfg.celsius)), font.clone(), pal.fg);
                if let Some(a) = w.aqi.filter(|_| self.cfg.aqi) {
                    let (_, c) = weather::aqi_label(a);
                    p.circle_filled(pos2(r.min.x + 8.0, mid + 7.0), 3.5, widgets::rgb(c));
                    p.text(pos2(r.min.x + 15.0, mid + 7.0), Align2::LEFT_CENTER, format!("AQI {a}"), font.clone(), pal.weak);
                }
            } else {
                p.text(r.center(), Align2::CENTER_CENTER, "—", font.clone(), pal.weak);
            }
            drop(w);
            if resp.clicked() {
                self.page = super::Page::Weather;
                self.open = true;
                self.pinned_open = true;
                self.was_inside = false;
            }
        }
        if self.cfg.tray_clock {
            let (r, resp) = slot(74.0, ui, "Notifications and calendar");
            let (h, m, date) = widgets::local_time();
            p.text(pos2(r.right() - 4.0, mid - 7.0), Align2::RIGHT_CENTER, format!("{h:02}:{m:02}"), FontId::proportional(13.0), pal.fg);
            p.text(pos2(r.right() - 4.0, mid + 8.0), Align2::RIGHT_CENTER, date, font.clone(), pal.weak);
            if resp.clicked() {
                win::send_keys(win::keys::NOTIFICATIONS);
            }
        }
        if self.cfg.tray_desktop {
            let (r, resp) = slot(14.0, ui, "Show desktop");
            p.line_segment([pos2(r.center().x, r.min.y + 6.0), pos2(r.center().x, r.max.y - 6.0)], Stroke::new(1.0, pal.weak));
            if resp.clicked() {
                win::send_keys(win::keys::DESKTOP);
            }
        }

        if windows_clicked {
            self.toggle_menu(Menu::Tray);
            if self.dock.menu == Some(Menu::Tray) {
                *self.dock.tray.lock().unwrap() = None;
                let (t, ctx) = (self.dock.tray.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let list = win::tray_apps();
                    *t.lock().unwrap() = Some(list);
                    ctx.request_repaint();
                });
            }
        }
        if sound_clicked {
            self.toggle_menu(Menu::Sound);
        }
        if search_clicked {
            self.toggle_menu(Menu::Search);
        }
        if usage_clicked {
            self.toggle_menu(Menu::Usage);
        }

        // The open menu, drawn above what opened it inside the Dock window (which grows to fit it).
        let mut menu_rect = None;
        if let (Some((cx, top)), Some(m)) = (menu_at, self.dock.menu) {
            let mixer = self.volume.mixer.lock().unwrap().clone();
            let (tray, tray_icons) = if m == Menu::Tray { self.tray_list(ui.ctx()) } else { (None, Vec::new()) };
            let tray_rows = if self.dock.tray_pick.is_some() { 6 } else { tray.as_ref().map_or(1, Vec::len) };
            let size = menu_size(m, items, tray_rows, sound_rows(&mixer));
            let r = Rect::from_min_size(pos2((cx - size.x / 2.0).clamp(full.min.x, full.max.x - size.x), top - size.y + 4.0), size - vec2(0.0, 10.0));
            menu_rect = Some(r);
            let (radius, row_w) = (self.cfg.radius, size.x - 12.0);
            // Icons for the window list, fetched before the menu borrows the UI.
            let icons: Vec<_> = match m {
                Menu::Tray => tray_icons,
                Menu::Sound => mixer.apps.iter().map(|a| self.icons.get(ui.ctx(), &a.exe)).collect(),
                _ => Vec::new(),
            };
            let mut close = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                egui::Frame::new().fill(pal.bg).corner_radius(radius.min(12)).stroke(Stroke::new(1.0, pal.weak.gamma_multiply(0.3))).inner_margin(6).show(ui, |ui| {
                    ui.set_width(row_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let row = |ui: &mut Ui, glyph: char, text: &str| menu_row(ui, pal, radius, None, glyph, text, false).clicked();
                    match m {
                        Menu::App(_) => {
                            let Some((target, pin, windows)) = &app_menu else { return };
                            if row(ui, '\u{E8A7}', "Open new window") {
                                win::open(target);
                                close = true;
                            }
                            match pin {
                                Some(k) => {
                                    if row(ui, '\u{E77A}', "Unpin from Dock") {
                                        if *k < self.cfg.pins.len() {
                                            self.cfg.pins.remove(*k);
                                            self.save_cfg();
                                        }
                                        close = true;
                                    }
                                }
                                None => {
                                    if row(ui, '\u{E718}', "Pin to Dock") {
                                        self.cfg.pins.push(pin_for(std::path::Path::new(target)));
                                        self.save_cfg();
                                        close = true;
                                    }
                                }
                            }
                            if !windows.is_empty() && row(ui, '\u{E711}', if windows.len() > 1 { "Close all windows" } else { "Close window" }) {
                                for h in windows {
                                    win::window::close(*h);
                                }
                                close = true;
                            }
                            close |= row(ui, '\u{E10A}', "Cancel");
                        }
                        Menu::Start => {
                            for (glyph, name) in START_MENU {
                                if name == "-" {
                                    ui.add(egui::Separator::default().spacing(6.0));
                                    continue;
                                }
                                if !row(ui, glyph, name) {
                                    continue;
                                }
                                close = true;
                                match name {
                                    "Terminal" => {
                                        if !win::open("wt.exe") {
                                            win::open("powershell.exe");
                                        }
                                    }
                                    "Task Manager" => _ = win::open("taskmgr.exe"),
                                    "Settings" => _ = win::open("ms-settings:"),
                                    "File Explorer" => _ = win::open("explorer.exe"),
                                    "Search" => win::send_keys(win::keys::SEARCH),
                                    "Run" => win::send_keys(win::keys::RUN),
                                    "Lock" => win::power::lock(),
                                    "Sleep" => win::power::sleep(),
                                    "Sign out" => win::power::sign_out(),
                                    "Restart" => win::power::restart(),
                                    "Shut down" => win::power::shut_down(),
                                    _ => {}
                                }
                            }
                        }
                        Menu::Tray => match &tray {
                            None => _ = ui.label(egui::RichText::new("Loading…").color(pal.weak)),
                            Some(list) if list.is_empty() => _ = ui.label(egui::RichText::new("No apps in the system tray").color(pal.weak)),
                            Some(list) => match self.dock.tray_pick.and_then(|i| list.get(i)) {
                                // Right-click actions for one tray app.
                                Some((name, exe)) => {
                                    ui.label(egui::RichText::new(widgets::truncate(name, 38)).strong().color(pal.fg));
                                    if row(ui, '\u{E8A7}', "Open") {
                                        win::open(exe);
                                        close = true;
                                    }
                                    let pin = pin_for(std::path::Path::new(exe));
                                    match self.cfg.pins.iter().position(|x| x.exe == pin.exe) {
                                        Some(k) => {
                                            if row(ui, '\u{E77A}', "Unpin from Dock") {
                                                self.cfg.pins.remove(k);
                                                self.save_cfg();
                                                close = true;
                                            }
                                        }
                                        None => {
                                            if row(ui, '\u{E718}', "Pin to Dock") {
                                                self.cfg.pins.push(pin);
                                                self.save_cfg();
                                                close = true;
                                            }
                                        }
                                    }
                                    if row(ui, '\u{E838}', "Open file location") {
                                        win::reveal(std::path::Path::new(exe));
                                        close = true;
                                    }
                                    if row(ui, '\u{E711}', "End task") {
                                        let exe = exe.clone();
                                        std::thread::spawn(move || win::end_task(&exe));
                                        close = true;
                                    }
                                    if row(ui, '\u{E72B}', "Back") {
                                        self.dock.tray_pick = None;
                                    }
                                }
                                None => {
                                    egui::ScrollArea::vertical().max_height(MAX_ROWS as f32 * ROW).show(ui, |ui| {
                                        for (i, ((name, exe), tex)) in list.iter().zip(&icons).enumerate() {
                                            let resp = menu_row(ui, pal, radius, tex.as_ref(), '\u{E737}', &widgets::truncate(name, 38), false);
                                            // Starting a tray app again brings its window back (they run once).
                                            let resp = resp.on_hover_text(format!("{exe}\nClick to open · right-click for more"));
                                            if resp.clicked() {
                                                win::open(exe);
                                                close = true;
                                            }
                                            if resp.secondary_clicked() {
                                                self.dock.tray_pick = Some(i);
                                            }
                                        }
                                    });
                                }
                            },
                        },
                        Menu::Sound => close |= self.sound_menu(ui, &mixer, &icons),
                        Menu::Search => {
                            let hint = if self.cfg.search_ai_mode { "Ask Google AI…" } else { "Ask Gemini…" };
                            let r = ui.add(egui::TextEdit::singleline(&mut self.dock.search).hint_text(hint).desired_width(f32::INFINITY));
                            if self.dock.typing && !r.has_focus() && !r.lost_focus() {
                                r.request_focus();
                            }
                            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            ui.horizontal(|ui| {
                                let before = self.cfg.search_ai_mode;
                                ui.selectable_value(&mut self.cfg.search_ai_mode, true, "Google AI Mode");
                                ui.selectable_value(&mut self.cfg.search_ai_mode, false, "Gemini app");
                                if before != self.cfg.search_ai_mode {
                                    self.save_cfg();
                                }
                            });
                            let note = if self.cfg.search_ai_mode { "Enter opens the answer in your browser" } else { "Enter opens Gemini with your question copied" };
                            ui.label(egui::RichText::new(note).small().color(pal.weak));
                            if go {
                                self.run_search(now);
                                close = true;
                            }
                            close |= ui.input(|i| i.key_pressed(egui::Key::Escape));
                        }
                        Menu::Usage => {
                            let u = self.usage.lock().unwrap().clone();
                            let t = crate::store::unix_now();
                            let line = |ui: &mut Ui, s: String, strong: bool| _ = ui.label(egui::RichText::new(s).color(if strong { pal.fg } else { pal.weak }));
                            match &u.claude {
                                Some(c) => {
                                    line(ui, "Claude Code".into(), true);
                                    match c.block_span {
                                        Some((_, end)) => line(ui, format!("5-hour block: {} tokens, resets in {}", crate::usage::short(c.block), crate::usage::left(end.saturating_sub(t))), false),
                                        None => line(ui, "No 5-hour block running".into(), false),
                                    }
                                    line(ui, format!("Today {} · 7 days {}", crate::usage::short(c.today), crate::usage::short(c.week)), false);
                                }
                                None => line(ui, "Claude Code: no logs on this PC".into(), false),
                            }
                            match &u.codex {
                                Some(c) => {
                                    line(ui, "Codex".into(), true);
                                    for l in [&c.primary, &c.secondary].into_iter().flatten() {
                                        line(ui, format!("{} h limit: {:.0}% used, resets in {}", l.window_min / 60, l.used_percent, crate::usage::left(l.resets_at.saturating_sub(t))), false);
                                    }
                                }
                                None => line(ui, "Codex: no logs on this PC".into(), false),
                            }
                        }
                        Menu::Bar => {
                            if row(ui, '\u{E718}', "Pin an app…") {
                                close = true;
                                for f in win::pick_files("Pin an app to the Dock", "Apps and shortcuts", "*.exe;*.lnk") {
                                    let pin = pin_for(&f);
                                    if !self.cfg.pins.iter().any(|x| x.path == pin.path) {
                                        self.cfg.pins.push(pin);
                                    }
                                }
                                self.save_cfg();
                            }
                            ui.add(egui::Separator::default().spacing(6.0));
                            if row(ui, icon::SETTINGS, "G-Islet settings") {
                                close = true;
                                let ctx = ui.ctx().clone();
                                self.open_settings(&ctx);
                            }
                            if row(ui, '\u{E7E8}', "Quit G-Islet") {
                                ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                            }
                        }
                    }
                });
            });
            if close {
                self.dock.menu = None;
            }
        }
        if hover.is_none() && self.dock.menu.is_some() && ui.input(|i| i.pointer.any_pressed()) {
            self.dock.menu = None;
        }
        // Only the parts (plus room above for magnified icons, tooltips and menus) take clicks.
        self.dock.region_want = {
            let ppp = ui.ctx().pixels_per_point();
            let up = if mag_on { s * 0.5 } else { 0.0 };
            let mut rects: Vec<Rect> = [left_bar, Some(mid_bar.with_min_y(mid_bar.min.y - up)), right_bar].into_iter().flatten().collect();
            if let Some(r) = hover.and_then(|h| rects.iter().find(|r| r.contains(h)).copied()) {
                rects.push(Rect::from_min_max(pos2(r.min.x - 220.0, full.min.y), pos2(r.max.x + 220.0, r.max.y)));
            }
            rects.extend(menu_rect);
            let mut px: Vec<[i32; 4]> = rects.iter().map(|r| [(r.min.x * ppp).floor() as i32, (r.min.y * ppp).floor() as i32, (r.max.x * ppp).ceil() as i32, (r.max.y * ppp).ceil() as i32]).collect();
            // Glass: round the blurred shape like the parts.
            let round = if self.cfg.theme == crate::store::Theme::Glass { (radius.min(sh / 2.0) * ppp) as i32 } else { 0 };
            px.push([round, 0, 0, 0]);
            px
        };
    }

    /// The sound mixer: pick the output device, then master and per-app volume. True = close the menu.
    fn sound_menu(&mut self, ui: &mut Ui, mixer: &crate::audio::Mixer, icons: &[Option<egui::TextureHandle>]) -> bool {
        use crate::audio::Cmd;
        let (pal, radius) = (self.pal, self.cfg.radius);
        let mut close = false;
        ui.label(egui::RichText::new("Output").small().color(pal.weak));
        if mixer.devices.is_empty() {
            ui.label(egui::RichText::new("Loading…").color(pal.weak));
        }
        for d in &mixer.devices {
            let glyph = if d.default { '\u{E73E}' } else { '\u{E767}' }; // check mark / speaker
            if menu_row(ui, pal, radius, None, glyph, &widgets::truncate(&d.name, 44), d.default).clicked() && !d.default {
                self.volume.send(Cmd::Device(d.id.clone()));
            }
        }
        ui.add(egui::Separator::default().spacing(6.0));
        // A slider line: mute button (icon), name, slider.
        let line = |ui: &mut Ui, tex: Option<&egui::TextureHandle>, name: &str, level: f32, muted: bool| -> (bool, Option<f32>) {
            let mut v = level;
            let mut mute = false;
            let mut set = None;
            ui.horizontal(|ui| {
                ui.set_height(ROW - 2.0);
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
                match tex {
                    Some(t) if !muted => _ = ui.painter().image(t.id(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE),
                    _ => _ = ui.painter().text(r.center(), Align2::CENTER_CENTER, if muted { icon::MUTE } else { icon::VOLUME }, FontId::new(14.0, FontFamily::Name("icons".into())), if muted { pal.weak } else { pal.fg }),
                }
                mute = resp.on_hover_text(if muted { "Unmute" } else { "Mute" }).clicked();
                ui.add_sized(vec2(110.0, 20.0), egui::Label::new(egui::RichText::new(widgets::truncate(name, 18)).color(if muted { pal.weak } else { pal.fg })).truncate());
                ui.spacing_mut().slider_width = (ui.available_width() - 40.0).max(60.0);
                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).changed() {
                    set = Some(v);
                }
                ui.label(egui::RichText::new(format!("{:.0}", v * 100.0)).small().color(pal.weak));
            });
            (mute, set)
        };
        let (mute, set) = line(ui, None, "Master", self.volume.level(), self.volume.muted());
        if mute {
            self.volume.send(Cmd::ToggleMute);
        }
        if let Some(v) = set {
            self.volume.send(Cmd::Set(v));
        }
        if !mixer.apps.is_empty() {
            ui.add(egui::Separator::default().spacing(6.0));
        }
        egui::ScrollArea::vertical().max_height(MAX_ROWS as f32 * ROW).show(ui, |ui| {
            for (a, tex) in mixer.apps.iter().zip(icons) {
                let (mute, set) = line(ui, tex.as_ref(), &a.name, a.level, a.muted);
                if mute {
                    self.volume.send(Cmd::AppMute(a.pid));
                }
                if let Some(v) = set {
                    // Show the new level at once; the audio thread confirms it a moment later.
                    if let Some(x) = self.volume.mixer.lock().unwrap().apps.iter_mut().find(|x| x.pid == a.pid) {
                        x.level = v;
                    }
                    self.volume.send(Cmd::AppSet(a.pid, v));
                }
            }
        });
        ui.add(egui::Separator::default().spacing(6.0));
        if menu_row(ui, pal, radius, None, '\u{E713}', "Windows sound settings", false).clicked() {
            win::open("ms-settings:sound");
            close = true;
        }
        close
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pins_from_paths() {
        let p = super::pin_for(std::path::Path::new(r"C:\Tools\My App.exe"));
        assert_eq!((p.name.as_str(), p.exe.as_str()), ("My App", r"c:\tools\my app.exe"));
    }

    #[test]
    fn search_text_is_url_encoded() {
        assert_eq!(super::url_encode("why is the sky blue? č&x"), "why+is+the+sky+blue%3F+%C4%8D%26x");
    }
}
