//! Settings, in their own window with a tab per area. Every feature can be turned on or off here.

use super::widgets::{self, SWATCHES};
use super::{App, PAGES};
use crate::store::{self, Theme};
use crate::{clip, prayer, timers, win};
use eframe::egui::{self, Align2, Color32, CornerRadius, DragValue, FontId, Label, Rect, RichText, Sense, TextEdit, Ui, pos2, vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

const TABS: [&str; 8] = ["Look", "Notch", "Dock", "Alerts", "Widgets", "Tools", "Shortcuts", "General"];

/// Fonts that come with Windows, offered in General → Font. Files live in %WINDIR%\Fonts.
const FONTS: [(&str, &str); 9] = [
    ("Segoe UI", "segoeui.ttf"),
    ("Arial", "arial.ttf"),
    ("Bahnschrift", "bahnschrift.ttf"),
    ("Calibri", "calibri.ttf"),
    ("Consolas", "consola.ttf"),
    ("Georgia", "georgia.ttf"),
    ("Tahoma", "tahoma.ttf"),
    ("Trebuchet", "trebuc.ttf"),
    ("Verdana", "verdana.ttf"),
];

impl App {
    pub(super) fn open_settings(&mut self, ctx: &egui::Context) {
        self.settings_open = true;
        ctx.send_viewport_cmd_to(settings_id(), egui::ViewportCommand::Focus);
    }

    /// The Settings window, while it is open. Called once per frame.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context, now: Instant) {
        if !self.settings_open {
            return; // an immediate viewport not shown this frame is closed by egui
        }
        static ICON: OnceLock<Arc<egui::IconData>> = OnceLock::new();
        let icon = ICON.get_or_init(|| Arc::new(egui::IconData { rgba: crate::icon::icon_rgba(256), width: 256, height: 256 }));
        let builder = egui::ViewportBuilder::default()
            .with_title("G-Islet Settings")
            .with_inner_size([780.0, 560.0])
            .with_min_inner_size([600.0, 420.0])
            .with_icon(icon.clone());
        ctx.show_viewport_immediate(settings_id(), builder, |ui, _| {
            if ui.input(|i| i.viewport().close_requested()) {
                self.settings_open = false;
            }
            self.settings(ui, now);
        });
    }

    fn settings(&mut self, ui: &mut Ui, now: Instant) {
        let pal = self.pal;
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.solid); // Settings stays opaque whatever the transparency
        let inner = full.shrink(16.0);
        let side = Rect::from_min_size(inner.min, vec2(160.0, inner.height()));
        let body = Rect::from_min_max(pos2(side.max.x + 20.0, inner.min.y), inner.max);

        // Tabs down the left side.
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            ui.label(RichText::new("Settings").size(22.0).strong().color(pal.fg));
            ui.add_space(10.0);
            for (i, name) in TABS.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(side.width(), 32.0), Sense::click());
                let sel = self.settings_tab == i;
                if sel {
                    ui.painter().rect_filled(r, CornerRadius::same(self.cfg.radius.min(10)), pal.accent);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(self.cfg.radius.min(10)), pal.tile);
                }
                let color = if sel { widgets::contrast(pal.accent) } else { pal.fg };
                ui.painter().text(pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(14.0), color);
                if resp.clicked() {
                    self.settings_tab = i;
                }
            }
        });
        ui.painter().vline(side.max.x + 10.0, inner.y_range(), egui::Stroke::new(1.0, pal.weak.gamma_multiply(0.25)));

        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.label(RichText::new(TABS[self.settings_tab.min(TABS.len() - 1)]).size(22.0).strong().color(pal.fg));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt(("settings", self.settings_tab)).auto_shrink(false).show(ui, |ui| self.settings_page(ui, now));
        });
    }

    fn settings_page(&mut self, ui: &mut Ui, now: Instant) {
        let pal = self.pal;
        let mut changed = false;
        let mut quit = false;
        let before = self.cfg.clone();
        let section = |ui: &mut Ui, title: &str| {
            ui.add_space(12.0);
            ui.label(RichText::new(title).strong().size(15.0).color(pal.accent));
        };
        let note = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).small().color(pal.weak));
        };
        match self.settings_tab {
            // ---------------- Look ----------------
            0 => {
                section(ui, "Theme");
                ui.horizontal(|ui| {
                    for (t, name) in [(Theme::Dark, "Dark"), (Theme::Light, "Light"), (Theme::Cream, "Cream"), (Theme::DarkCream, "Dark cream"), (Theme::Glass, "Glass")] {
                        if ui.selectable_label(self.cfg.theme == t, name).clicked() && self.cfg.theme != t {
                            self.cfg.theme = t;
                            self.cfg.accent = widgets::theme_accent(t);
                            changed = true;
                        }
                    }
                });
                section(ui, "Accent colour");
                ui.horizontal_wrapped(|ui| {
                    for s in SWATCHES {
                        if widgets::swatch(ui, s, self.cfg.accent == s).clicked() {
                            self.cfg.accent = s;
                            changed = true;
                        }
                    }
                    changed |= ui.color_edit_button_srgb(&mut self.cfg.accent).changed();
                });
                section(ui, "Shape");
                ui.horizontal(|ui| {
                    for (name, r) in [("Square", 0u8), ("Round", 16), ("Pill", 30)] {
                        if ui.selectable_label(self.cfg.radius == r, name).clicked() {
                            self.cfg.radius = r;
                            changed = true;
                        }
                    }
                });
                changed |= ui.add(egui::Slider::new(&mut self.cfg.radius, 0..=30).text("roundness")).changed();
                section(ui, "You");
                ui.horizontal(|ui| {
                    ui.label("Your name");
                    changed |= ui.add(TextEdit::singleline(&mut self.cfg.name).desired_width(180.0)).changed();
                });
                note(ui, "Shown as \"hi, name\" at the top of the open notch.");
            }

            // ---------------- Notch ----------------
            1 => {
                section(ui, "Style");
                ui.horizontal(|ui| {
                    changed |= ui.radio_value(&mut self.cfg.notch_bar, false, "Island").changed();
                    changed |= ui.radio_value(&mut self.cfg.notch_bar, true, "Bar across the top").changed();
                });
                note(ui, "The bar shows the app in front, what's playing, the clock, battery and volume, and keeps windows from covering the top of the screen.");
                section(ui, "Closed notch");
                changed |= ui.checkbox(&mut self.cfg.ears, "Curved edges where the notch meets the screen top").changed();
                changed |= ui.checkbox(&mut self.cfg.eyes, "Eyes on the notch (they follow the mouse)").changed();
                ui.horizontal(|ui| {
                    ui.label("Left side shows");
                    for (v, name) in [(0u8, "Net speed"), (1, "Clock"), (2, "Nothing")] {
                        changed |= ui.radio_value(&mut self.cfg.closed_left, v, name).changed();
                    }
                });
                changed |= ui.checkbox(&mut self.cfg.privacy_dot, "Dot when the microphone or camera is in use").changed();
                section(ui, "Opening");
                ui.horizontal(|ui| {
                    changed |= ui.radio_value(&mut self.cfg.open_on_click, false, "Open on hover").changed();
                    changed |= ui.radio_value(&mut self.cfg.open_on_click, true, "Open on click").changed();
                });
                if !self.cfg.open_on_click {
                    changed |= ui.add(egui::Slider::new(&mut self.cfg.hover_ms, 0..=1500).text("ms hover delay")).changed();
                }
                changed |= ui.checkbox(&mut self.cfg.hide_fullscreen, "Hide over fullscreen apps, games and slideshows").changed();
                section(ui, "Display");
                let monitors = win::monitors().len().max(1);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!self.cfg.follow_mouse, |ui| {
                        let name = |i: usize| if i == 0 { "Main".to_owned() } else { format!("Display {}", i + 1) };
                        egui::ComboBox::from_id_salt("monitor").selected_text(name(self.cfg.monitor)).show_ui(ui, |ui| {
                            for i in 0..monitors {
                                changed |= ui.selectable_value(&mut self.cfg.monitor, i, name(i)).changed();
                            }
                        });
                    });
                    changed |= ui.checkbox(&mut self.cfg.follow_mouse, "Follow the mouse").changed();
                });
                section(ui, "Volume");
                changed |= ui.checkbox(&mut self.cfg.scroll_volume, "Scroll on the notch to change the volume").changed();
                changed |= ui.checkbox(&mut self.cfg.volume_osd, "Show the volume on the notch when it changes").changed();
                section(ui, "Pages");
                ui.horizontal_wrapped(|ui| {
                    for (_, name, _) in PAGES {
                        let mut on = !self.cfg.hidden.iter().any(|h| h == name);
                        if ui.checkbox(&mut on, name).changed() {
                            self.cfg.hidden.retain(|h| h != name);
                            if !on {
                                self.cfg.hidden.push(name.to_owned());
                            }
                            changed = true;
                        }
                    }
                });
            }

            // ---------------- Dock ----------------
            2 => {
                section(ui, "Dock");
                changed |= ui.checkbox(&mut self.cfg.dock, "Show the Dock at the bottom of the screen").changed();
                ui.add_enabled_ui(self.cfg.dock, |ui| {
                    changed |= ui.checkbox(&mut self.cfg.dock_autohide, "Hide it until the mouse reaches the bottom edge").changed();
                    changed |= ui.checkbox(&mut self.cfg.dock_magnify, "Magnify icons under the mouse").changed();
                    changed |= ui.checkbox(&mut self.cfg.dock_running, "Show running apps that are not pinned").changed();
                    changed |= ui.add(egui::Slider::new(&mut self.cfg.dock_size, 28..=72).text("icon size")).changed();
                    section(ui, "Layout");
                    changed |= ui.checkbox(&mut self.cfg.dock_split, "Split in three: Start bottom-left, apps in the middle, tray bottom-right").changed();
                    ui.horizontal(|ui| {
                        ui.label("Rounded corners:");
                        if self.cfg.dock_split {
                            for (i, name) in ["Start", "Apps", "Tray"].into_iter().enumerate() {
                                changed |= ui.checkbox(&mut self.cfg.dock_round[i], name).changed();
                            }
                        } else {
                            changed |= ui.checkbox(&mut self.cfg.dock_round[1], "Dock").changed();
                        }
                    });
                    section(ui, "Right side");
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui.checkbox(&mut self.cfg.search, "Search (Google AI or Gemini, Win+G)").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_windows, "Tray apps (arrow)").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_volume, "Volume").changed();
                        if self.cfg.tray_volume {
                            changed |= ui.checkbox(&mut self.cfg.sound_mixer, "Click volume for the sound mixer").changed();
                        }
                        changed |= ui.checkbox(&mut self.cfg.tray_net, "Network").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_cpu, "CPU / RAM").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_weather, "Weather").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_clock, "Clock").changed();
                        changed |= ui.checkbox(&mut self.cfg.tray_desktop, "Show desktop").changed();
                    });
                    section(ui, "Pinned apps");
                    note(ui, "Drop an app, shortcut or folder on the Dock to pin it, or right-click an empty part of the Dock and choose \"Pin an app…\". Right-click a running app or a tray app to pin it, a pinned one to unpin it. Right-click Start for Terminal, Task Manager, Lock, Restart, Shut down and more.");
                    if ui.button("Reset pinned apps").clicked() {
                        self.cfg.pins.clear();
                        self.cfg.pins_set = false;
                        super::dock::default_pins(&mut self.cfg);
                        changed = true;
                    }
                });
                section(ui, "Windows taskbar");
                changed |= ui.checkbox(&mut self.cfg.hide_taskbar, "Hide the Windows taskbar (the Dock replaces it)").changed();
                note(ui, "It comes back when you turn this off or quit G-Islet. The Win key still opens Start.");
            }

            // ---------------- Alerts ----------------
            3 => {
                section(ui, "On the notch");
                changed |= ui.checkbox(&mut self.cfg.downloads, "Tell me when a download finishes").changed();
                ui.add_enabled_ui(self.cfg.downloads, |ui| {
                    changed |= ui.checkbox(&mut self.cfg.downloads_to_shelf, "…and put it on the Shelf").changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Downloads in progress on");
                    changed |= where_radio(ui, &mut self.cfg.progress_where);
                });
                note(ui, "Shows the size so far and the speed. Browsers don't tell other apps a download's full size, so there's no percentage.");
                changed |= ui.checkbox(&mut self.cfg.glow, "Glow round the notch when an alert arrives").changed();
                changed |= ui.checkbox(&mut self.cfg.charging, "Show when the charger is plugged in").changed();
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut self.cfg.battery_alert, "Warn when the battery is below").changed();
                    changed |= ui.add(DragValue::new(&mut self.cfg.battery_low).range(5..=50).suffix("%")).changed();
                });
                changed |= ui.checkbox(&mut self.cfg.event_alert, "Show calendar events 15 minutes before").changed();
                ui.horizontal(|ui| {
                    ui.label("Water reminder every");
                    changed |= ui.add(DragValue::new(&mut self.cfg.water_min).range(0..=240).suffix(" min")).changed();
                    note(ui, "0 = off");
                });
                section(ui, "AI agents");
                changed |= ui.checkbox(&mut self.cfg.agents, "Show AI agents (Claude Code, Codex…) on the notch").changed();
                if self.cfg.agents {
                    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "g-islet.exe".into());
                    ui.add(Label::new(RichText::new(format!("\"{exe}\" --agent busy|ask|done|clear \"Claude Code\"")).monospace().small()).wrap());
                    if ui.button("Copy the \"busy\" hook command").clicked() {
                        clip::copy(&format!("\"{exe}\" --agent busy \"Claude Code\""));
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Token and limit usage on");
                    changed |= where_radio(ui, &mut self.cfg.usage_where);
                });
                note(ui, "Read from Claude Code's and Codex's own logs on this PC; nothing is sent anywhere.");
            }

            // ---------------- Widgets ----------------
            4 => {
                section(ui, "Desktop widgets");
                note(ui, "Cards on the desktop, under your windows. Drag a card by its title to move it.");
                ui.horizontal_wrapped(|ui| {
                    for (id, name, _) in super::desk::KINDS {
                        let mut on = self.cfg.widgets.iter().any(|w| w == id);
                        if ui.checkbox(&mut on, name).changed() {
                            self.cfg.widgets.retain(|w| w != id);
                            if on {
                                self.cfg.widgets.push(id.to_owned());
                            }
                            changed = true;
                        }
                    }
                });
                if !self.cfg.widget_pos.is_empty() && ui.button("Put the cards back in place").clicked() {
                    self.cfg.widget_pos.clear();
                    changed = true;
                }
                section(ui, "Music");
                if ui.checkbox(&mut self.cfg.lyrics, "Look up synced lyrics online (lrclib.net)").changed() {
                    self.lyrics_on.store(self.cfg.lyrics, Ordering::Relaxed);
                    changed = true;
                }
                section(ui, "Calendar");
                note(ui, "Private .ics link (Google: Settings → your calendar → Secret address in iCal format)");
                let r = ui.add(TextEdit::singleline(&mut self.cfg.ics_url).hint_text("https://…/basic.ics").desired_width(f32::INFINITY));
                let mut refetch = r.lost_focus();
                ui.horizontal(|ui| {
                    ui.label("Public holidays for");
                    let r = ui.add(TextEdit::singleline(&mut self.cfg.holidays).char_limit(2).desired_width(34.0));
                    refetch |= r.lost_focus();
                    note(ui, "country code, empty = off (date.nager.at)");
                });
                if refetch {
                    self.cfg.holidays = self.cfg.holidays.trim().to_uppercase();
                    self.calendar.update(&self.cfg.ics_url, &self.cfg.holidays);
                    changed = true;
                }
                section(ui, "Weather");
                changed |= ui.checkbox(&mut self.cfg.celsius, "Celsius").changed();
                changed |= ui.checkbox(&mut self.cfg.aqi, "Show air quality").changed();
            }

            // ---------------- Tools ----------------
            5 => {
                section(ui, "Show on the Tools page");
                ui.horizontal_wrapped(|ui| {
                    for (_, name) in super::pages::TOOLS {
                        let mut on = !self.cfg.hidden.iter().any(|h| h == name);
                        if ui.checkbox(&mut on, name).changed() {
                            self.cfg.hidden.retain(|h| h != name);
                            if !on {
                                self.cfg.hidden.push(name.to_owned());
                            }
                            changed = true;
                        }
                    }
                });
                section(ui, "Screenshots");
                changed |= ui.checkbox(&mut self.cfg.shot_clipboard, "Copy to the clipboard").changed();
                changed |= ui.checkbox(&mut self.cfg.shot_save, "Save to Pictures\\Screenshots").changed();
                ui.horizontal(|ui| {
                    ui.label("Timer");
                    for d in [0u8, 3, 5, 10] {
                        changed |= ui.selectable_value(&mut self.cfg.shot_delay, d, if d == 0 { "None".to_owned() } else { format!("{d} s") }).changed();
                    }
                });
                note(ui, "Ctrl+Alt+Shift+S: part of the screen. Ctrl+Alt+Shift+F: whole screen. Esc or right-click cancels.");
                section(ui, "Tools");
                if ui.checkbox(&mut self.cfg.screen_time, "Count screen time per app (stays on this PC)").changed() {
                    self.screen_on.store(self.cfg.screen_time, Ordering::Relaxed);
                    changed = true;
                }
                if ui.checkbox(&mut self.cfg.clip_images, "Keep copied pictures in the clipboard history").changed() {
                    self.clip_images.store(self.cfg.clip_images, Ordering::Relaxed);
                    if !self.cfg.clip_images {
                        self.images.clear();
                    }
                    changed = true;
                }
                changed |= ui.checkbox(&mut self.cfg.prayer, "Prayer times (for your weather city)").changed();
                if self.cfg.prayer {
                    egui::ComboBox::from_id_salt("method").selected_text(self.cfg.prayer_method.name()).show_ui(ui, |ui| {
                        for m in prayer::Method::ALL {
                            changed |= ui.selectable_value(&mut self.cfg.prayer_method, m, m.name()).changed();
                        }
                    });
                    changed |= ui.checkbox(&mut self.cfg.hanafi, "Hanafi Asr").changed();
                }
                section(ui, "Focus timer");
                egui::Grid::new("focus").num_columns(2).show(ui, |ui| {
                    ui.label("Focus");
                    changed |= ui.add(DragValue::new(&mut self.cfg.focus_min).range(1..=180).suffix(" min")).changed();
                    ui.end_row();
                    ui.label("Break");
                    changed |= ui.add(DragValue::new(&mut self.cfg.break_min).range(1..=60).suffix(" min")).changed();
                    ui.end_row();
                });
            }

            // ---------------- Shortcuts ----------------
            6 => {
                section(ui, "Keyboard shortcuts");
                note(ui, "They work everywhere, even when G-Islet is not in front. Untick one to give its keys back to other apps.");
                egui::Grid::new("keys").num_columns(3).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                    for k in &super::keys::SHORTCUTS {
                        let mut on = !self.cfg.keys_off.iter().any(|x| x == k.id);
                        if ui.checkbox(&mut on, k.what).changed() {
                            self.cfg.keys_off.retain(|x| x != k.id);
                            if !on {
                                self.cfg.keys_off.push(k.id.to_owned());
                            }
                            changed = true;
                        }
                        ui.label(RichText::new(k.keys).monospace().color(pal.fg));
                        if on && self.shortcut_taken(k.id) {
                            let taken = ui.label(RichText::new("taken by another app").small().color(Color32::from_rgb(255, 159, 10)));
                            if k.id == "search" && taken.on_hover_text("Windows' Xbox Game Bar uses Win+G. Click to open its settings.").interact(Sense::click()).clicked() {
                                win::open("ms-settings:gaming-gamebar");
                            }
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
                note(ui, "Win+G belongs to the Xbox Game Bar unless you turn the Game Bar off (Windows Settings → Gaming → Game Bar). The Dock's search icon works either way.");
            }

            // ---------------- General ----------------
            _ => {
                section(ui, "Show");
                let mut mode = match (self.cfg.notch, self.cfg.dock) {
                    (true, false) => 1,
                    (false, true) => 2,
                    _ => 0,
                };
                ui.horizontal(|ui| {
                    for (v, name) in [(0u8, "Notch and Dock"), (1, "Notch only"), (2, "Dock only")] {
                        if ui.radio_value(&mut mode, v, name).changed() {
                            self.cfg.notch = mode != 2;
                            self.cfg.dock = mode != 1;
                            changed = true;
                        }
                    }
                });
                section(ui, "Appearance");
                changed |= ui.add(egui::Slider::new(&mut self.cfg.opacity, 30..=100).text("% opacity (notch and Dock)")).changed();
                changed |= ui.add(egui::Slider::new(&mut self.cfg.zoom, 75..=200).step_by(5.0).text("% size")).changed();
                note(ui, "Size scales everything on top of the Windows display scale; text stays sharp on 4K screens.");
                ui.horizontal(|ui| {
                    ui.label("Font");
                    let current = if self.cfg.font.is_empty() {
                        "Default".to_owned()
                    } else {
                        let file = std::path::Path::new(&self.cfg.font).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
                        FONTS.iter().find(|f| f.1 == file).map_or(file, |f| f.0.to_owned())
                    };
                    egui::ComboBox::from_id_salt("font").selected_text(current).show_ui(ui, |ui| {
                        if ui.selectable_label(self.cfg.font.is_empty(), "Default").clicked() {
                            self.cfg.font.clear();
                            changed = true;
                        }
                        let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
                        for (name, file) in FONTS {
                            let path = format!(r"{dir}\Fonts\{file}");
                            if std::path::Path::new(&path).exists() && ui.selectable_label(self.cfg.font.eq_ignore_ascii_case(&path), name).clicked() {
                                self.cfg.font = path;
                                changed = true;
                            }
                        }
                    });
                    if ui.button("Choose font file…").clicked()
                        && let Some(p) = win::pick_files("Choose a font", "Fonts", "*.ttf;*.otf").into_iter().next()
                    {
                        self.cfg.font = p.display().to_string();
                        changed = true;
                    }
                });
                section(ui, "Startup");
                let mut auto = self.autostart;
                if ui.checkbox(&mut auto, "Start with Windows").changed() {
                    match store::set_autostart(auto) {
                        Ok(()) => self.autostart = auto,
                        Err(e) => self.banner = Some((format!("Could not change startup: {e}"), now)),
                    }
                }
                section(ui, "About");
                note(ui, "G-Islet is free and open source (MIT). No account, no ads, no tracking. Your data stays in %APPDATA%\\G-Islet.");
                ui.add_space(12.0);
                quit = ui.add(egui::Button::new(RichText::new("Quit G-Islet").color(Color32::WHITE)).fill(Color32::from_rgb(200, 60, 50))).clicked();
            }
        }
        if changed {
            if self.cfg.focus_min != before.focus_min && !self.timer.running() && self.timer.mode == timers::Mode::Focus {
                self.timer.set(timers::Mode::Focus, timers::mins(self.cfg.focus_min));
            }
            if self.cfg.water_min != before.water_min {
                self.water_at = now;
            }
            if (self.cfg.monitor, self.cfg.follow_mouse) != (before.monitor, before.follow_mouse) {
                self.mon_at = None;
            }
            self.save_cfg();
        }
        if quit {
            ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
    }
}

/// Off / Notch / Dock / Both, stored as bits (1 notch, 2 Dock). True when changed.
fn where_radio(ui: &mut Ui, v: &mut u8) -> bool {
    let mut changed = false;
    for (bits, name) in [(0u8, "Off"), (1, "Notch"), (2, "Dock"), (3, "Both")] {
        changed |= ui.radio_value(v, bits, name).changed();
    }
    changed
}

fn settings_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("g-islet-settings")
}
