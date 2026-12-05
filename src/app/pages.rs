//! The island's pages.

use super::widgets::{self, frac, ic, icon, meter, temp, tile, truncate};
use super::{App, MusicSrc, Page, ToolsTab};
use crate::cal::{self, MONTHS};
use crate::media::{self, Cmd, Track};
use crate::player::{self, Cmd as PCmd};
use crate::timers::{self, Mode, mins};
use crate::{calc, clip, prayer, store, sys, weather, win};
use eframe::egui::load::SizedTexture;
use eframe::egui::{self, Align, Align2, Button, Color32, CornerRadius, DragValue, FontId, Key, Label, Layout, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};
use std::time::{Duration, Instant};


/// "14:30", "tomorrow 09:00" or "in 3 days 18:00" for a reminder time (unix), given today's local midnight.
pub(super) fn remind_label(at: u64, midnight: u64) -> String {
    let local = (at as i64 + i64::from(win::utc_offset_min()) * 60).rem_euclid(86400) / 60;
    let day = match at.saturating_sub(midnight) / 86400 {
        0 => String::new(),
        1 => "tomorrow ".into(),
        d => format!("in {d} days "),
    };
    format!("{day}{:02}:{:02}", local / 60, local % 60)
}

/// Today at `hm` (hours, minutes), or tomorrow if that time has passed.
fn remind_at(now: u64, midnight: u64, hm: (u32, u32)) -> u64 {
    let at = midnight + u64::from(hm.0 * 3600 + hm.1 * 60);
    if at <= now { at + 86400 } else { at }
}

/// The Tools page tabs; their names are also what Settings stores to hide them.
pub(super) const TOOLS: [(ToolsTab, &str); 6] = [
    (ToolsTab::Clocks, "World clock"),
    (ToolsTab::Calc, "Calculator"),
    (ToolsTab::Message, "Message"),
    (ToolsTab::Prompter, "Teleprompter"),
    (ToolsTab::Capture, "Capture"),
    (ToolsTab::Prayer, "Prayer times"),
];
impl App {
    pub(super) fn page(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        match self.page {
            Page::Home => self.home(ui, now, track),
            Page::Music => self.music(ui, now, track),
            Page::Calendar => self.calendar(ui),
            Page::Timers => self.timers(ui, now),
            Page::Clipboard => self.clipboard(ui, now),
            Page::Notes => self.notes(ui, now),
            Page::Tasks => self.tasks(ui),
            Page::Usage => self.usage(ui),
            Page::Shelf => self.shelf(ui),
            Page::System => self.system(ui),
            Page::Weather => self.weather(ui),
            Page::Tools => self.tools(ui, now),
            Page::Screen => self.screen_time(ui),
        }
    }

    fn home(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        let pal = self.pal;
        let rad = self.cfg.radius;
        let gap = 8.0;
        let col = (ui.available_width() - 2.0 * gap) / 3.0;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        ui.horizontal(|ui| {
            tile(ui, pal.tile, rad, vec2(col * 2.0 + gap, 168.0), |ui| self.now_playing(ui, track, now, 100.0));
            tile(ui, pal.tile, rad, vec2(col, 168.0), |ui| self.timer_card(ui, now, false));
        });
        let s = self.stats.lock().unwrap().clone();
        ui.horizontal(|ui| {
            tile(ui, pal.tile, rad, vec2(col, 156.0), |ui| {
                ui.label(RichText::new("System").color(pal.weak));
                meter(ui, "CPU", s.cpu / 100.0, &format!("{:.0}%", s.cpu), pal.accent);
                meter(ui, "RAM", frac(s.mem_used, s.mem_total), &format!("{:.0}%", frac(s.mem_used, s.mem_total) * 100.0), pal.accent);
                ui.label(RichText::new(format!("↓ {}/s  ↑ {}/s", sys::human(s.down), sys::human(s.up))).small().color(pal.weak));
                if let Some((p, plugged)) = s.battery {
                    ui.label(RichText::new(format!("Battery {p}%{}", if plugged { " · charging" } else { "" })).small().color(pal.weak));
                }
            });
            let celsius = self.cfg.celsius;
            tile(ui, pal.tile, rad, vec2(col, 156.0), |ui| {
                let w = self.weather.lock().unwrap();
                ui.label(RichText::new("Weather").color(pal.weak));
                match (&w.city, w.now) {
                    (Some(c), Some((t, code))) => {
                        let (sym, words) = weather::describe(code);
                        ui.label(RichText::new(format!("{sym} {}", temp(t, celsius))).size(32.0).strong());
                        ui.add(Label::new(RichText::new(format!("{words} · {}", c.name)).color(pal.weak)).truncate());
                    }
                    (None, _) => {
                        ui.label(RichText::new("Set your city on the Weather page.").color(pal.weak));
                    }
                    _ => {
                        ui.spinner();
                    }
                }
            });
            tile(ui, pal.tile, rad, vec2(col, 156.0), |ui| {
                ui.label(RichText::new("Next up").color(pal.weak));
                let today = cal::today();
                let data = self.calendar.data.lock().unwrap();
                let next = data.events.iter().find(|e| e.date > today || (e.date == today && e.at.is_none_or(|a| a >= cal::now_minutes())));
                match next {
                    Some(e) => {
                        ui.add(Label::new(RichText::new(&e.title).strong()).truncate());
                        ui.label(RichText::new(when(e.date, e.at)).color(pal.weak));
                    }
                    None => {
                        ui.label(RichText::new("No upcoming events.").color(pal.weak));
                    }
                }
                if let Some((d, name)) = data.holidays.iter().find(|h| h.0 >= today) {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(format!("🎉 {name}")).small()).truncate());
                    ui.label(RichText::new(when(*d, None)).small().color(pal.weak));
                }
            });
        });
    }

    /// The system's now-playing card: art, title, seek bar, buttons.
    fn now_playing(&mut self, ui: &mut Ui, track: Option<&Track>, now: Instant, size: f32) {
        let pal = self.pal;
        let Some(t) = track else {
            ui.label(RichText::new("Music").color(pal.weak));
            ui.add_space(16.0);
            ui.label(RichText::new("Nothing playing. Start music in Spotify, a browser or any player, or play your own files on the Music page.").color(pal.weak));
            return;
        };
        ui.horizontal(|ui| {
            match &self.art {
                Some((_, tex)) => {
                    ui.add(egui::Image::new(SizedTexture::new(tex.id(), vec2(size, size))).corner_radius(self.cfg.radius.min(14)));
                }
                None => {
                    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(self.cfg.radius.min(14)), pal.tile);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::MUSIC, FontId::new(size * 0.35, egui::FontFamily::Name("icons".into())), pal.weak);
                }
            }
            ui.vertical(|ui| {
                ui.add(Label::new(RichText::new(&t.title).strong().size(17.0)).truncate());
                ui.add(Label::new(RichText::new(&t.artist).color(pal.weak)).truncate());
                if t.length > Duration::ZERO {
                    let p = t.pos_now(now);
                    if let Some(f) = widgets::seek_bar(ui, p.as_secs_f32() / t.length.as_secs_f32(), pal.accent, pal.tile) {
                        self.media.send(Cmd::Seek(t.length.mul_f32(f)));
                    }
                    ui.label(RichText::new(format!("{} / {}", timers::clock(p), timers::clock(t.length))).small().color(pal.weak));
                }
                ui.horizontal(|ui| {
                    if widgets::icon_button(ui, icon::PREV, 18.0, "Previous").clicked() {
                        self.media.send(Cmd::Prev);
                    }
                    if widgets::icon_button(ui, if t.playing { icon::PAUSE } else { icon::PLAY }, 22.0, "Play / pause").clicked() {
                        self.media.send(Cmd::Toggle);
                    }
                    if widgets::icon_button(ui, icon::NEXT, 18.0, "Next").clicked() {
                        self.media.send(Cmd::Next);
                    }
                });
            });
        });
    }

    fn music(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        let pal = self.pal;
        ui.horizontal(|ui| {
            for (src, name) in [(MusicSrc::Now, "Now playing"), (MusicSrc::Files, "My music"), (MusicSrc::Radio, "Radio")] {
                if ui.selectable_label(self.music_src == src, name).clicked() {
                    self.music_src = src;
                }
            }
            if self.music_src == MusicSrc::Now {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.checkbox(&mut self.show_lyrics, "Lyrics");
                });
            }
        });
        ui.add_space(6.0);
        match self.music_src {
            MusicSrc::Now => {
                if self.show_lyrics && track.is_some() {
                    self.lyrics(ui, track, now);
                } else {
                    self.now_playing(ui, track, now, 150.0);
                }
            }
            MusicSrc::Files => self.my_music(ui),
            MusicSrc::Radio => self.radio(ui),
        }
        let _ = pal;
    }

    fn lyrics(&mut self, ui: &mut Ui, track: Option<&Track>, now: Instant) {
        let pal = self.pal;
        let Some(t) = track else { return };
        ui.add(Label::new(RichText::new(format!("{} — {}", t.title, t.artist)).color(pal.weak)).truncate());
        ui.add_space(10.0);
        if t.lyrics.is_empty() {
            let why = if self.cfg.lyrics { "No synced lyrics found for this song (yet)." } else { "Online lyrics are off. Turn them on in Settings." };
            ui.label(RichText::new(why).color(pal.weak));
            return;
        }
        let i = media::line_index(&t.lyrics, t.pos_now(now));
        ui.vertical_centered(|ui| {
            let cur = i.unwrap_or(0);
            for k in cur.saturating_sub(2)..(cur + 4).min(t.lyrics.len()) {
                let line = if t.lyrics[k].1.is_empty() { "♪" } else { t.lyrics[k].1.as_str() };
                let text = if Some(k) == i { RichText::new(line).size(22.0).strong().color(pal.accent) } else { RichText::new(line).size(15.0).color(pal.weak) };
                ui.label(text);
            }
        });
    }

    fn my_music(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let st = self.player.status.lock().unwrap().clone();
        let pick = |title: &str| win::pick_files(title, "Music", player::FILE_TYPES);
        if self.files.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                let b = Button::new(ic(icon::PLAY, 34.0).color(widgets::contrast(pal.accent))).fill(pal.accent).corner_radius(40).min_size(vec2(72.0, 72.0));
                if ui.add(b).clicked() {
                    let f = pick("Pick songs to play");
                    if !f.is_empty() {
                        self.files = f.clone();
                        self.player.send(PCmd::Files(f, 0));
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Click ▶ to pick songs from your PC").color(pal.weak));
                ui.label(RichText::new("MP3, FLAC, OGG and WAV").small().color(pal.weak));
            });
            return;
        }
        let local = st.active() && !st.radio;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 150.0);
                ui.add(Label::new(RichText::new(if local { st.title.as_str() } else { "Pick a song" }).strong().size(17.0)).truncate());
                if local {
                    if let Some(len) = st.len.filter(|l| !l.is_zero()) {
                        if let Some(f) = widgets::seek_bar(ui, st.pos.as_secs_f32() / len.as_secs_f32(), pal.accent, pal.tile) {
                            self.player.send(PCmd::Seek(len.mul_f32(f)));
                        }
                        ui.label(RichText::new(format!("{} / {}", timers::clock(st.pos), timers::clock(len))).small().color(pal.weak));
                    }
                    if !st.error.is_empty() {
                        ui.colored_label(Color32::from_rgb(255, 99, 88), &st.error);
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, icon::NEXT, 18.0, "Next").clicked() {
                    self.player.send(PCmd::Next);
                }
                if widgets::icon_button(ui, if local && st.playing { icon::PAUSE } else { icon::PLAY }, 22.0, "Play / pause").clicked() {
                    if local {
                        self.player.send(PCmd::Toggle);
                    } else {
                        self.player.send(PCmd::Files(self.files.clone(), 0));
                    }
                }
                if widgets::icon_button(ui, icon::PREV, 18.0, "Previous").clicked() {
                    self.player.send(PCmd::Prev);
                }
            });
        });
        ui.separator();
        let mut play = None;
        ScrollArea::vertical().id_salt("queue").max_height(ui.available_height() - 34.0).auto_shrink(false).show(ui, |ui| {
            for (i, f) in self.files.iter().enumerate() {
                let name = f.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                let on = local && st.index == i;
                if ui.add(Button::selectable(on, truncate(&name, 80))).clicked() {
                    play = Some(i);
                }
            }
        });
        if let Some(i) = play {
            self.player.send(PCmd::Files(self.files.clone(), i));
        }
        ui.horizontal(|ui| {
            if ui.button("Add songs").clicked() {
                self.files.extend(pick("Add songs"));
            }
            if ui.button("Clear list").clicked() {
                self.files.clear();
                self.player.send(PCmd::Stop);
            }
        });
    }

    fn radio(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let st = self.player.status.lock().unwrap().clone();
        ui.horizontal(|ui| {
            let r = ui.add(TextEdit::singleline(&mut self.radio_query).hint_text("Search stations: jazz, news, a city…").desired_width(ui.available_width() - 190.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (ui.button("Search").clicked() || enter) && !self.radio_query.trim().is_empty() {
                let (q, out, ctx) = (self.radio_query.trim().to_owned(), self.radio.clone(), ui.ctx().clone());
                out.lock().unwrap().0 = true;
                std::thread::spawn(move || {
                    let r = player::search_stations(&q);
                    *out.lock().unwrap() = (false, r);
                    ctx.request_repaint();
                });
            }
            if st.radio && st.active() {
                if widgets::icon_button(ui, if st.playing { icon::PAUSE } else { icon::PLAY }, 18.0, "Play / pause").clicked() {
                    self.player.send(PCmd::Toggle);
                }
                if widgets::icon_button(ui, icon::STOP, 16.0, "Stop").clicked() {
                    self.player.send(PCmd::Stop);
                }
            }
        });
        if st.radio && st.active() {
            let text = if st.error.is_empty() { format!("📻 {}", st.title) } else { format!("📻 {} — {}", st.title, st.error) };
            ui.add(Label::new(RichText::new(text).color(if st.error.is_empty() { pal.accent } else { Color32::from_rgb(255, 99, 88) })).truncate());
        }
        let (busy, results) = self.radio.lock().unwrap().clone();
        let mut play = None;
        let mut fav = None;
        ScrollArea::vertical().id_salt("stations").auto_shrink(false).show(ui, |ui| {
            if !self.cfg.stations.is_empty() {
                ui.label(RichText::new("Favourites").color(pal.weak));
                for s in &self.cfg.stations {
                    ui.horizontal(|ui| {
                        if widgets::icon_button(ui, icon::PLAY, 14.0, "Play").clicked() {
                            play = Some(s.clone());
                        }
                        if ui.small_button("★").on_hover_text("Remove from favourites").clicked() {
                            fav = Some(s.clone());
                        }
                        ui.add(Label::new(format!("{}  {}", s.name, s.country)).truncate());
                    });
                }
                ui.add_space(6.0);
            }
            if busy {
                ui.spinner();
            }
            match &results {
                Ok(list) => {
                    for s in list {
                        ui.horizontal(|ui| {
                            if widgets::icon_button(ui, icon::PLAY, 14.0, "Play").clicked() {
                                play = Some(s.clone());
                            }
                            let saved = self.cfg.stations.contains(s);
                            if ui.small_button(if saved { "★" } else { "☆" }).on_hover_text("Favourite").clicked() {
                                fav = Some(s.clone());
                            }
                            ui.add(Label::new(format!("{}  {}", s.name, s.country)).truncate());
                        });
                    }
                    if list.is_empty() && !busy && self.cfg.stations.is_empty() {
                        ui.label(RichText::new("Internet radio from the free Radio Browser directory (radio-browser.info). MP3 stations only.").color(pal.weak));
                    }
                }
                Err(e) => {
                    ui.colored_label(Color32::from_rgb(255, 99, 88), format!("Search failed: {e}"));
                }
            }
        });
        if let Some(s) = play {
            self.player.send(PCmd::Radio { name: s.name, url: s.url });
        }
        if let Some(s) = fav {
            if let Some(i) = self.cfg.stations.iter().position(|x| *x == s) {
                self.cfg.stations.remove(i);
            } else {
                self.cfg.stations.push(s);
            }
            self.save_cfg();
        }
    }

    fn calendar(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let today = cal::today();
        let (y, m) = self.cal_month;
        let data = self.calendar.data.lock().unwrap();
        ui.horizontal_top(|ui| {
            // Month grid
            ui.vertical(|ui| {
                ui.set_width(270.0);
                ui.horizontal(|ui| {
                    if widgets::icon_button(ui, icon::LEFT, 12.0, "Previous month").clicked() {
                        self.cal_month = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                    }
                    ui.label(RichText::new(format!("{} {y}", MONTHS[(m - 1) as usize])).strong());
                    if widgets::icon_button(ui, icon::RIGHT, 12.0, "Next month").clicked() {
                        self.cal_month = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                    }
                    if (y, m) != (today.0, today.1) && ui.small_button("Today").clicked() {
                        self.cal_month = (today.0, today.1);
                    }
                });
                let cell = vec2(36.0, 34.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for d in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
                        let (r, _) = ui.allocate_exact_size(vec2(cell.x, 16.0), Sense::hover());
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, d, FontId::proportional(11.0), pal.weak);
                    }
                });
                let first = cal::weekday_mon((y, m, 1));
                let days = cal::days_in_month(y, m);
                for week in 0..6 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for wd in 0..7u32 {
                            let n = week * 7 + wd;
                            let (r, resp) = ui.allocate_exact_size(cell, Sense::hover());
                            if n < first || n - first >= days {
                                continue;
                            }
                            let d = n - first + 1;
                            let date = (y, m, d);
                            let hol = data.holidays.iter().find(|h| h.0 == date);
                            let has_event = data.events.iter().any(|e| e.date == date);
                            let p = ui.painter();
                            if date == today {
                                p.rect_filled(r.shrink(2.0), CornerRadius::same(self.cfg.radius.min(15)), pal.accent);
                            }
                            let color = if date == today { widgets::contrast(pal.accent) } else if hol.is_some() || wd >= 5 { pal.accent } else { pal.fg };
                            p.text(r.center() - vec2(0.0, 3.0), Align2::CENTER_CENTER, d.to_string(), FontId::proportional(13.0), color);
                            if has_event {
                                p.circle_filled(r.center() + vec2(0.0, 10.0), 2.0, if date == today { color } else { pal.weak });
                            }
                            if let Some(h) = hol {
                                resp.on_hover_text(&h.1);
                            }
                        }
                    });
                }
            });
            ui.separator();
            // Upcoming list
            ui.vertical(|ui| {
                ui.label(RichText::new("Coming up").color(pal.weak));
                if let Some(e) = &data.err {
                    ui.colored_label(Color32::from_rgb(255, 99, 88), e);
                }
                let horizon = cal::day_number(today) + 60;
                let mut items: Vec<(cal::Date, Option<u32>, String, String)> = data
                    .events
                    .iter()
                    .filter(|e| e.date >= today && cal::day_number(e.date) <= horizon)
                    .map(|e| (e.date, e.at, e.title.clone(), e.place.clone()))
                    .chain(data.holidays.iter().filter(|h| h.0 >= today && cal::day_number(h.0) <= horizon).map(|h| (h.0, None, format!("🎉 {}", h.1), String::new())))
                    .collect();
                items.sort_by_key(|i| (i.0, i.1));
                ScrollArea::vertical().id_salt("upcoming").auto_shrink(false).show(ui, |ui| {
                    for (d, at, title, place) in items.iter().take(40) {
                        ui.horizontal(|ui| {
                            ui.add_sized([96.0, 18.0], Label::new(RichText::new(when(*d, *at)).small().color(pal.weak)));
                            ui.add(Label::new(title).truncate()).on_hover_text(place);
                        });
                    }
                    if items.is_empty() {
                        let hint = if self.cfg.ics_url.is_empty() {
                            "Add your calendar's private .ics link in Settings → Calendar (Google, Outlook and iCloud all have one)."
                        } else {
                            "Nothing in the next 60 days."
                        };
                        ui.label(RichText::new(hint).color(pal.weak));
                    }
                });
            });
        });
    }

    fn timer_card(&mut self, ui: &mut Ui, now: Instant, big: bool) {
        let pal = self.pal;
        let timer = &mut self.timer;
        if big {
            ui.horizontal(|ui| {
                for (mode, name, len) in [
                    (Mode::Focus, "Focus", mins(self.cfg.focus_min)),
                    (Mode::Countdown, "Countdown", mins(self.countdown_min)),
                    (Mode::Stopwatch, "Stopwatch", Duration::ZERO),
                ] {
                    let sel = timer.mode == mode || (mode == Mode::Focus && timer.mode == Mode::Break);
                    if ui.selectable_label(sel, name).clicked() && !sel {
                        timer.set(mode, len);
                    }
                }
            });
        } else {
            ui.label(RichText::new(timer.label()).color(pal.weak));
        }
        ui.label(RichText::new(timers::clock(timer.shown(now))).size(if big { 64.0 } else { 34.0 }).strong());
        ui.horizontal(|ui| {
            if timer.running() {
                if ui.button("Pause").clicked() {
                    timer.pause(now);
                }
            } else if ui.button("Start").clicked() {
                timer.start(now);
            }
            if ui.button("Reset").clicked() {
                timer.reset();
            }
        });
        if big {
            if timer.mode == Mode::Countdown && !timer.running() && ui.add(DragValue::new(&mut self.countdown_min).range(1..=600).suffix(" min")).changed() {
                timer.set(Mode::Countdown, mins(self.countdown_min));
            }
            if matches!(timer.mode, Mode::Focus | Mode::Break) {
                ui.label(RichText::new(format!("Focus sessions done: {}", timer.sessions)).color(pal.weak));
            }
        }
    }

    fn timers(&mut self, ui: &mut Ui, now: Instant) {
        let weak = self.pal.weak;
        self.timer_card(ui, now, true);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Water reminder every").color(weak));
            if ui.add(DragValue::new(&mut self.cfg.water_min).range(0..=240).suffix(" min")).changed() {
                self.water_at = now;
                self.save_cfg();
            }
            ui.label(RichText::new("(0 = off)").small().color(weak));
        });
        ui.label(RichText::new("Timers keep running if you close G-Islet or restart the PC.").small().color(weak));
    }

    fn clipboard(&mut self, ui: &mut Ui, now: Instant) {
        let pal = self.pal;
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.query).hint_text("Search what you copied").desired_width(ui.available_width() - 130.0));
            if ui.button("Clear unpinned").clicked() {
                self.clips.retain(|c| c.pinned);
                self.images.clear();
                store::save_secret("clips.bin", &self.clips);
            }
        });
        if !self.images.is_empty() {
            let mut copy_img = None;
            ScrollArea::horizontal().id_salt("images").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, (_, tex)) in self.images.iter().enumerate() {
                        let sz = tex.resolution_vec2();
                        let s = 52.0 / sz.y.max(1.0);
                        let img = egui::Image::new(SizedTexture::new(tex.id(), sz * s)).corner_radius(6).sense(Sense::click());
                        if ui.add(img).on_hover_text("Click to copy this picture again").clicked() {
                            copy_img = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = copy_img {
                let ok = clip::copy_image(&self.images[i].0);
                self.banner = Some((if ok { "Picture copied" } else { "Could not copy" }.into(), now));
            }
        }
        ui.label(RichText::new("Click a row to copy it. Copies marked private by password managers are never saved. Pictures are kept only until G-Islet closes.").small().color(pal.weak));
        enum Act {
            Copy,
            Pin,
            Delete,
        }
        let mut act = None;
        let q = self.query.to_lowercase();
        ScrollArea::vertical().id_salt("clips").auto_shrink(false).show(ui, |ui| {
            let mut shown = 0;
            for pinned in [true, false] {
                for (i, c) in self.clips.iter().enumerate() {
                    if c.pinned != pinned || (!q.is_empty() && !c.text.to_lowercase().contains(&q)) {
                        continue;
                    }
                    shown += 1;
                    ui.horizontal(|ui| {
                        if ui.small_button(if c.pinned { "★" } else { "☆" }).on_hover_text("Pin").clicked() {
                            act = Some((i, Act::Pin));
                        }
                        if ui.small_button("✕").on_hover_text("Delete").clicked() {
                            act = Some((i, Act::Delete));
                        }
                        let first: String = c.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect();
                        let preview: String = c.text.chars().take(600).collect();
                        if ui.add(Label::new(first.trim()).truncate().sense(Sense::click())).on_hover_text(preview).clicked() {
                            act = Some((i, Act::Copy));
                        }
                    });
                }
            }
            if shown == 0 {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(if q.is_empty() { "Nothing copied yet." } else { "No matches." }).color(pal.weak)));
            }
        });
        match act {
            Some((i, Act::Copy)) => {
                let t = self.clips[i].text.clone();
                self.copy(&t, now);
            }
            Some((i, Act::Pin)) => {
                self.clips[i].pinned ^= true;
                store::save_secret("clips.bin", &self.clips);
            }
            Some((i, Act::Delete)) => {
                self.clips.remove(i);
                store::save_secret("clips.bin", &self.clips);
            }
            None => {}
        }
    }

    fn notes(&mut self, ui: &mut Ui, now: Instant) {
        let weak = self.pal.weak;
        if self.notes.is_empty() {
            self.notes.push(store::Note::default());
        }
        self.note = self.note.min(self.notes.len() - 1);
        let mut delete = false;
        let h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(170.0);
                if ui.button("＋ New note").clicked() {
                    self.notes.insert(0, store::Note::default());
                    self.note = 0;
                    self.notes_dirty = Some(now);
                }
                ScrollArea::vertical().id_salt("notes-list").max_height(h - 34.0).show(ui, |ui| {
                    for (i, n) in self.notes.iter().enumerate() {
                        let title = n.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Empty note");
                        if ui.add(Button::selectable(self.note == i, truncate(title, 22))).clicked() {
                            self.note = i;
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                let n = &mut self.notes[self.note];
                let size = vec2(ui.available_width(), h - 30.0);
                let edit = TextEdit::multiline(&mut n.text).hint_text("Write it down before it's gone…").desired_width(size.x);
                if ui.add_sized(size, edit).changed() {
                    self.notes_dirty = Some(now);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Saved automatically").small().color(weak));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| delete = ui.button("Delete note").clicked());
                });
            });
        });
        if delete {
            self.notes.remove(self.note);
            self.notes_dirty = Some(now);
        }
    }

    fn tasks(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let mut add = false;
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut self.task_input).hint_text("Add a task…").desired_width(ui.available_width() - 60.0);
            let r = ui.add(edit);
            add = (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) || ui.button("Add").clicked();
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Remind me").color(pal.weak));
            for (i, name) in ["Never", "In 15 min", "In 1 hour", "At"].iter().enumerate() {
                ui.selectable_value(&mut self.task_when, i as u8, *name);
            }
            if self.task_when == 3 {
                ui.add(DragValue::new(&mut self.task_at.0).range(0..=23).custom_formatter(|v, _| format!("{v:02}")));
                ui.label(":");
                ui.add(DragValue::new(&mut self.task_at.1).range(0..=59).speed(0.3).custom_formatter(|v, _| format!("{v:02}")));
            }
        });
        let now = store::unix_now();
        if add && !self.task_input.trim().is_empty() {
            let remind_at = match self.task_when {
                1 => now + 15 * 60,
                2 => now + 3600,
                3 => remind_at(now, cal::local_midnight(now), self.task_at),
                _ => 0,
            };
            self.tasks.insert(0, store::Task { text: self.task_input.trim().to_owned(), done: false, remind_at, reminded: false });
            self.task_input.clear();
            store::save("tasks.json", &self.tasks);
        }
        ui.separator();
        let (mut changed, mut remove) = (false, None);
        let midnight = cal::local_midnight(now);
        ScrollArea::vertical().id_salt("tasks").auto_shrink(false).max_height(ui.available_height() - 30.0).show(ui, |ui| {
            if self.tasks.is_empty() {
                ui.label(RichText::new("Nothing to do. Add a task above; G-Islet reminds you when it's due.").color(pal.weak));
            }
            for (i, t) in self.tasks.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut t.done, "").changed();
                    let text = if t.done { RichText::new(&t.text).strikethrough().color(pal.weak) } else { RichText::new(&t.text).color(pal.fg) };
                    // Leave room on the right for the reminder time and the delete button.
                    ui.allocate_ui(vec2((ui.available_width() - 150.0).max(60.0), 20.0), |ui| ui.add(Label::new(text).truncate()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("✕").on_hover_text("Delete").clicked() {
                            remove = Some(i);
                        }
                        if t.remind_at != 0 && !t.done {
                            let color = if t.reminded { pal.accent } else { pal.weak };
                            ui.label(RichText::new(format!("⏰ {}", remind_label(t.remind_at, midnight))).small().color(color));
                        }
                    });
                });
            }
        });
        if let Some(i) = remove {
            self.tasks.remove(i);
            changed = true;
        }
        ui.horizontal(|ui| {
            let left = self.tasks.iter().filter(|t| !t.done).count();
            ui.label(RichText::new(format!("{left} to do")).small().color(pal.weak));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.tasks.iter().any(|t| t.done) && ui.small_button("Clear done").clicked() {
                    self.tasks.retain(|t| !t.done);
                    changed = true;
                }
            });
        });
        if changed {
            store::save("tasks.json", &self.tasks);
        }
    }

    fn usage(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let rad = self.cfg.radius;
        let u = self.usage.lock().unwrap().clone();
        let now = store::unix_now();
        let gap = 8.0;
        let col = (ui.available_width() - gap) / 2.0;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        if u.claude.is_none() && u.codex.is_none() {
            ui.label(RichText::new("No AI agent logs found on this PC yet.").color(pal.fg));
            ui.label(RichText::new("G-Islet reads Claude Code's logs in %USERPROFILE%\\.claude\\projects and Codex's in %USERPROFILE%\\.codex\\sessions. Nothing is sent anywhere.").color(pal.weak));
            return;
        }
        ui.horizontal_top(|ui| {
            tile(ui, pal.tile, rad, vec2(col, 330.0), |ui| {
                ui.label(RichText::new("Claude Code").strong().color(pal.fg));
                let Some(c) = &u.claude else {
                    ui.label(RichText::new("Not used on this PC").color(pal.weak));
                    return;
                };
                if !c.model.is_empty() {
                    ui.label(RichText::new(&c.model).small().color(pal.weak));
                }
                ui.add_space(6.0);
                ui.label(RichText::new("This 5-hour block").color(pal.weak));
                match c.block_span {
                    Some((start, end)) => {
                        ui.label(RichText::new(format!("{} tokens", crate::usage::short(c.block))).size(22.0).color(pal.fg));
                        let f = (now.saturating_sub(start)) as f32 / (end - start) as f32;
                        meter(ui, "Time", f, &format!("resets in {}", crate::usage::left(end.saturating_sub(now))), pal.accent);
                    }
                    None => _ = ui.label(RichText::new("No block running: the next message starts one").small().color(pal.weak)),
                }
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Today  {} tokens · {} replies", crate::usage::short(c.today), c.replies_today)).color(pal.fg));
                ui.label(RichText::new(format!("Last 7 days  {} tokens", crate::usage::short(c.week))).color(pal.fg));
                ui.add_space(6.0);
                ui.label(RichText::new("Tokens include cache reads. Your plan's limit isn't in the logs, so there's no percentage.").small().color(pal.weak));
            });
            tile(ui, pal.tile, rad, vec2(col, 330.0), |ui| {
                ui.label(RichText::new("Codex").strong().color(pal.fg));
                let Some(c) = &u.codex else {
                    ui.label(RichText::new("Not used on this PC").color(pal.weak));
                    return;
                };
                ui.add_space(6.0);
                for (name, l) in [("Short limit", &c.primary), ("Weekly limit", &c.secondary)] {
                    let Some(l) = l else { continue };
                    let name = if l.window_min > 0 { format!("{} h limit", l.window_min / 60) } else { name.to_owned() };
                    let reset = if l.resets_at > now { format!("{:.0}% · resets in {}", l.used_percent, crate::usage::left(l.resets_at - now)) } else { format!("{:.0}%", l.used_percent) };
                    meter(ui, &name, l.used_percent / 100.0, &reset, pal.accent);
                }
                if c.primary.is_none() && c.secondary.is_none() {
                    ui.label(RichText::new("No limits logged yet").small().color(pal.weak));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Today  {} tokens", crate::usage::short(c.today))).color(pal.fg));
            });
        });
    }

    fn shelf(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        ui.label(RichText::new("Drop files on the island to park them here. Drag them out again to any app. They stay where they are on disk.").color(pal.weak));
        let mut remove = None;
        let mut drag = None;
        ScrollArea::vertical().id_salt("shelf").auto_shrink(false).max_height(ui.available_height() - 34.0).show(ui, |ui| {
            for (i, p) in self.shelf.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                    let missing = !p.exists();
                    if let Some(tex) = self.icons.get(ui.ctx(), &p.to_string_lossy()) {
                        ui.add(egui::Image::new(SizedTexture::new(tex.id(), vec2(20.0, 20.0))));
                    } else {
                        ui.label(if p.is_dir() { "📁" } else { "📄" });
                    }
                    let label = RichText::new(name).color(if missing { pal.weak } else { pal.fg });
                    let r = ui.add(Label::new(label).truncate().sense(Sense::click_and_drag())).on_hover_text(format!("{}\nDrag out to copy it somewhere", p.display()));
                    if r.drag_started() && !missing {
                        drag = Some(p.clone());
                    }
                    if r.double_clicked() && !missing {
                        win::open(&p.to_string_lossy());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                        if !missing {
                            if ui.small_button("Show in folder").clicked() {
                                win::reveal(p);
                            }
                            if ui.small_button("Open").clicked() {
                                win::open(&p.to_string_lossy());
                            }
                        } else {
                            ui.label(RichText::new("missing").small().color(pal.weak));
                        }
                    });
                });
            }
            if self.shelf.is_empty() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("⇩  Drop files here").size(20.0).color(pal.weak)));
            }
        });
        if let Some(p) = drag {
            win::drag_out(p);
        }
        if let Some(i) = remove {
            self.shelf.remove(i);
            store::save("shelf.json", &self.shelf);
        }
        if !self.shelf.is_empty() && ui.button("Clear shelf").clicked() {
            self.shelf.clear();
            store::save("shelf.json", &self.shelf);
        }
    }

    fn system(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let s = self.stats.lock().unwrap().clone();
        meter(ui, "CPU", s.cpu / 100.0, &format!("{:.0}%", s.cpu), pal.accent);
        meter(ui, "Memory", frac(s.mem_used, s.mem_total), &format!("{} of {}", sys::human(s.mem_used), sys::human(s.mem_total)), pal.accent);
        meter(ui, "Disk", frac(s.disk_used, s.disk_total), &format!("{} of {}", sys::human(s.disk_used), sys::human(s.disk_total)), pal.accent);
        match s.battery {
            Some((p, plugged)) => meter(ui, "Battery", f32::from(p) / 100.0, &format!("{p}%{}", if plugged { ", plugged in" } else { ", on battery" }), pal.accent),
            None => {
                ui.label(RichText::new("No battery").color(pal.weak));
            }
        }
        ui.label(RichText::new(format!("Network   ↓ {}/s    ↑ {}/s", sys::human(s.down), sys::human(s.up))).size(15.0));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_sized([62.0, 18.0], Label::new("Volume"));
            let muted = self.volume.muted();
            if widgets::icon_button(ui, if muted { icon::MUTE } else { icon::VOLUME }, 16.0, "Mute").clicked() {
                self.volume.send(crate::audio::Cmd::ToggleMute);
            }
            let mut v = self.volume.level() * 100.0;
            ui.spacing_mut().slider_width = ui.available_width() - 60.0;
            if ui.add(egui::Slider::new(&mut v, 0.0..=100.0).show_value(true).integer()).changed() {
                self.volume.send(crate::audio::Cmd::Set(v / 100.0));
            }
        });
        let pv = self.privacy.lock().unwrap().clone();
        ui.add_space(6.0);
        for (ch, what, list) in [(icon::MIC, "Microphone", &pv.mic), (icon::CAMERA, "Camera", &pv.cam)] {
            ui.horizontal(|ui| {
                ui.label(ic(ch, 14.0).color(if list.is_empty() { pal.weak } else { Color32::from_rgb(255, 159, 10) }));
                let text = if list.is_empty() { format!("{what}: not in use") } else { format!("{what} in use by {}", list.join(", ")) };
                ui.label(RichText::new(text).color(if list.is_empty() { pal.weak } else { pal.fg }));
            });
        }
    }

    fn weather(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let (city, now, days, err, busy, aqi) = {
            let w = self.weather.lock().unwrap();
            (w.city.clone(), w.now, w.days.clone(), w.err.clone(), w.busy, w.aqi)
        };
        if city.is_none() || self.city_edit {
            ui.label("Which city?");
            ui.horizontal(|ui| {
                let r = ui.add(TextEdit::singleline(&mut self.city_input).hint_text("e.g. Ljubljana"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.button("Search").clicked() || enter) && !self.city_input.trim().is_empty() {
                    let _ = self.weather_tx.send(weather::Cmd::Lookup(self.city_input.trim().to_owned()));
                    self.city_edit = false;
                }
                if city.is_some() && ui.button("Cancel").clicked() {
                    self.city_edit = false;
                }
                if busy {
                    ui.spinner();
                }
            });
        } else if let Some(c) = city {
            match now {
                Some((t, code)) => {
                    let (sym, words) = weather::describe(code);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(sym).size(50.0));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(temp(t, self.cfg.celsius)).size(38.0).strong());
                            ui.label(RichText::new(format!("{words} · {}", c.name)).color(pal.weak));
                        });
                        if let Some(a) = aqi.filter(|_| self.cfg.aqi) {
                            let (label, col) = weather::aqi_label(a);
                            ui.add_space(24.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Air quality").color(pal.weak));
                                ui.label(RichText::new(format!("{a}  {label}")).size(18.0).strong().color(widgets::rgb(col)));
                            });
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 4.0 * 8.0) / 5.0;
                        for d in days.iter().skip(1).take(5) {
                            tile(ui, pal.tile, self.cfg.radius, vec2(w, 108.0), |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.label(RichText::new(weather::weekday(&d.date)).color(pal.weak));
                                    ui.label(RichText::new(weather::describe(d.code).0).size(24.0));
                                    ui.label(format!("{}  {}", temp(d.max, self.cfg.celsius), temp(d.min, self.cfg.celsius)));
                                });
                            });
                        }
                    });
                }
                None => {
                    ui.spinner();
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Change city").clicked() {
                    self.city_edit = true;
                }
                if ui.button("Refresh").clicked() {
                    let _ = self.weather_tx.send(weather::Cmd::Refresh);
                }
            });
        }
        if let Some(e) = err {
            ui.colored_label(Color32::from_rgb(255, 99, 88), e);
        }
        ui.hyperlink_to(RichText::new("Weather and air quality by Open-Meteo.com (CC BY 4.0)").small(), "https://open-meteo.com/");
    }

    /// Tool tabs not hidden in Settings → Tools.
    fn tools_shown(&self) -> Vec<ToolsTab> {
        TOOLS.iter().filter(|(t, name)| !self.cfg.hidden.iter().any(|h| h == name) && (*t != ToolsTab::Prayer || self.cfg.prayer)).map(|x| x.0).collect()
    }

    fn tools(&mut self, ui: &mut Ui, now: Instant) {
        let shown = self.tools_shown();
        let Some(&first) = shown.first() else {
            ui.label(RichText::new("All tools are hidden. Turn some on in Settings → Tools.").color(self.pal.weak));
            return;
        };
        if !shown.contains(&self.tools_tab) {
            self.tools_tab = first;
        }
        ui.horizontal(|ui| {
            for (t, name) in TOOLS.iter().filter(|x| shown.contains(&x.0)) {
                if ui.selectable_label(self.tools_tab == *t, *name).clicked() {
                    self.tools_tab = *t;
                }
            }
        });
        ui.add_space(6.0);
        match self.tools_tab {
            ToolsTab::Clocks => self.clocks(ui),
            ToolsTab::Calc => self.calculator(ui, now),
            ToolsTab::Message => self.message(ui),
            ToolsTab::Prompter => self.prompter(ui),
            ToolsTab::Capture => self.capture(ui, now),
            ToolsTab::Prayer => self.prayer(ui),
        }
    }

    fn clocks(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, key) in self.cfg.clocks.iter().enumerate() {
                let (h, m) = win::time_in(key).unwrap_or((0, 0));
                tile(ui, pal.tile, self.cfg.radius, vec2(160.0, 96.0), |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Label::new(RichText::new(key.trim_end_matches(" Standard Time")).color(pal.weak)).truncate());
                        if ui.small_button("✕").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.label(RichText::new(format!("{h:02}:{m:02}")).size(30.0).strong());
                });
            }
        });
        if let Some(i) = remove {
            self.cfg.clocks.remove(i);
            self.save_cfg();
        }
        ui.add_space(6.0);
        let zones = self.zones.get_or_insert_with(win::zones);
        ui.horizontal(|ui| {
            ui.label("Add a clock:");
            ui.add(TextEdit::singleline(&mut self.zone_filter).hint_text("Search a city or zone").desired_width(220.0));
        });
        let q = self.zone_filter.to_lowercase();
        let mut add = None;
        if !q.is_empty() {
            ScrollArea::vertical().id_salt("zones").max_height(110.0).show(ui, |ui| {
                for z in zones.iter().filter(|z| z.display.to_lowercase().contains(&q) || z.key.to_lowercase().contains(&q)).take(30) {
                    if ui.selectable_label(false, &z.display).clicked() {
                        add = Some(z.key.clone());
                    }
                }
            });
        }
        if let Some(k) = add {
            if !self.cfg.clocks.contains(&k) {
                self.cfg.clocks.push(k);
                self.save_cfg();
            }
            self.zone_filter.clear();
        }
    }

    fn calculator(&mut self, ui: &mut Ui, now: Instant) {
        let pal = self.pal;
        ui.add(TextEdit::singleline(&mut self.calc_input).hint_text("2*(3+4)   ·   sqrt 2   ·   10 km to mi   ·   72 f in c").desired_width(f32::INFINITY).font(egui::TextStyle::Heading));
        match calc::eval(&self.calc_input) {
            Ok(v) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("= {v}")).size(30.0).strong().color(pal.accent));
                    if ui.small_button("Copy").clicked() {
                        self.copy(&v, now);
                    }
                });
            }
            Err(e) if !e.is_empty() => {
                ui.label(RichText::new(e).color(pal.weak));
            }
            Err(_) => {}
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Maths: + − × ÷ ^ % ( ), sqrt, sin, cos, tan (degrees), ln, log, abs, round, pi, e").small().color(pal.weak));
        ui.label(RichText::new("Units: length, weight, volume, speed, data, time and temperature — e.g. \"5 lb to kg\", \"1 gib in mb\"").small().color(pal.weak));
    }

    fn message(&mut self, ui: &mut Ui) {
        let weak = self.pal.weak;
        ui.label(RichText::new("Put a short note on the island, for example while you share your screen or step away.").color(weak));
        ui.add(TextEdit::singleline(&mut self.msg_input).hint_text("Back in 10 minutes").char_limit(60).desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            for s in widgets::SWATCHES {
                if widgets::swatch(ui, s, self.msg_color == s).clicked() {
                    self.msg_color = s;
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.msg_input.trim().is_empty(), Button::new("Show on island")).clicked() {
                self.message = Some((self.msg_input.trim().to_owned(), self.msg_color));
            }
            if ui.add_enabled(self.message.is_some(), Button::new("Clear")).clicked() {
                self.message = None;
            }
        });
    }

    fn prompter(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        if self.prompter_on {
            ui.horizontal(|ui| {
                if ui.button("Stop").clicked() {
                    self.prompter_on = false;
                }
                if ui.button("Restart").clicked() {
                    self.prompter_pos = 0.0;
                }
                ui.add(egui::Slider::new(&mut self.prompter_speed, 5.0..=120.0).text("speed"));
            });
            let area = ui.available_rect_before_wrap();
            let offset = self.prompter_pos;
            ScrollArea::vertical().id_salt("prompter").scroll_source(egui::scroll_area::ScrollSource::NONE).vertical_scroll_offset(offset).auto_shrink(false).show(ui, |ui| {
                ui.add_space(area.height() * 0.4);
                ui.label(RichText::new(&self.prompter_text).size(26.0).color(pal.fg));
                ui.add_space(area.height());
            });
            return;
        }
        ui.label(RichText::new("Paste your script. While it runs, the island stays open under your camera and the text scrolls by itself.").color(pal.weak));
        let h = ui.available_height() - 34.0;
        if ui.add_sized([ui.available_width(), h], TextEdit::multiline(&mut self.prompter_text).hint_text("Your script…")).changed() {
            store::save("prompter.json", &self.prompter_text);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.prompter_text.trim().is_empty(), Button::new("▶ Start")).clicked() {
                self.prompter_on = true;
                self.prompter_pos = 0.0;
            }
            ui.add(egui::Slider::new(&mut self.prompter_speed, 5.0..=120.0).text("speed"));
        });
    }

    fn capture(&mut self, ui: &mut Ui, now: Instant) {
        let pal = self.pal;
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui.radio_value(&mut self.cfg.shot_region, true, "Part of the screen").changed();
            changed |= ui.radio_value(&mut self.cfg.shot_region, false, "Whole screen").changed();
        });
        ui.horizontal(|ui| {
            ui.label("Timer");
            for d in [0u8, 3, 5, 10] {
                changed |= ui.selectable_value(&mut self.cfg.shot_delay, d, if d == 0 { "None".to_owned() } else { format!("{d} s") }).changed();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(Button::new(RichText::new("📷  Take screenshot").size(16.0)).min_size(vec2(180.0, 44.0))).clicked() {
                self.start_shot(self.cfg.shot_region, now);
            }
            if ui.add(Button::new(RichText::new("⏺  Record screen").size(16.0)).min_size(vec2(180.0, 44.0))).clicked() {
                self.open = false;
                win::send_keys(win::keys::RECORD);
            }
        });
        ui.add_space(6.0);
        let to = match (self.cfg.shot_clipboard, self.cfg.shot_save) {
            (true, true) => "Copied to the clipboard and saved to Pictures\\Screenshots.",
            (true, false) => "Copied to the clipboard.",
            (false, true) => "Saved to Pictures\\Screenshots.",
            (false, false) => "Copy and save are both off (Settings → Tools).",
        };
        ui.label(RichText::new(format!("{to} Shortcuts: Ctrl+Alt+Shift+S (part), Ctrl+Alt+Shift+F (whole). Recording uses the Snipping Tool.")).small().color(pal.weak));
        if changed {
            self.save_cfg();
        }
    }

    fn prayer(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let Some(t) = self.prayer_times() else {
            ui.label(RichText::new("Set your city on the Weather page first; prayer times are worked out for it.").color(pal.weak));
            return;
        };
        let nowh = cal::now_minutes() as f64 / 60.0;
        let next = t.iter().enumerate().filter(|(i, _)| *i != 1).find(|(_, x)| x.is_some_and(|x| x > nowh)).map(|(i, _)| i);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 5.0 * 8.0) / 6.0;
            for (i, name) in prayer::NAMES.iter().enumerate() {
                let fill = if Some(i) == next { pal.accent } else { pal.tile };
                let fg = if Some(i) == next { widgets::contrast(pal.accent) } else { pal.fg };
                tile(ui, fill, self.cfg.radius, vec2(w, 84.0), |ui| {
                    ui.label(RichText::new(*name).color(fg));
                    ui.label(RichText::new(prayer::clock(t[i])).size(22.0).strong().color(fg));
                });
            }
        });
        let city = self.cfg.city.as_ref().map_or("", |c| c.name.as_str());
        ui.label(RichText::new(format!("{city} · {} · Asr {}", self.cfg.prayer_method.name(), if self.cfg.hanafi { "Hanafi" } else { "standard" })).small().color(pal.weak));
        ui.label(RichText::new("Calculated on this PC from the sun's position; check your local mosque for exact times.").small().color(pal.weak));
    }

    fn screen_time(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        if !self.cfg.screen_time {
            ui.label(RichText::new("Screen time is off. Turn it on in Settings → Tools.").color(pal.weak));
            return;
        }
        let st = self.apps.screen_time.lock().unwrap().clone();
        let mut list: Vec<(String, u64)> = st.secs.into_iter().collect();
        list.sort_by_key(|x| std::cmp::Reverse(x.1));
        let total: u64 = list.iter().map(|x| x.1).sum();
        ui.label(RichText::new(format!("Today  {}", hm(total))).size(22.0).strong());
        ui.label(RichText::new("Time each app was in front while you were at the PC. Counted only here, never sent anywhere.").small().color(pal.weak));
        let max = list.first().map_or(1, |x| x.1.max(1));
        ScrollArea::vertical().id_salt("screen").auto_shrink(false).show(ui, |ui| {
            for (name, secs) in list.iter().take(20) {
                ui.horizontal(|ui| {
                    ui.add_sized([150.0, 18.0], Label::new(truncate(name, 22)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_sized([60.0, 18.0], Label::new(RichText::new(hm(*secs)).color(pal.weak)));
                        ui.add(egui::ProgressBar::new(*secs as f32 / max as f32).desired_width(ui.available_width()).desired_height(8.0).fill(pal.accent));
                    });
                });
            }
        });
    }
}

fn hm(secs: u64) -> String {
    if secs >= 3600 { format!("{}h {:02}m", secs / 3600, secs / 60 % 60) } else { format!("{}m", secs / 60) }
}

/// "Today 09:30", "Tue 9 Dec", …
fn when(d: cal::Date, at: Option<u32>) -> String {
    const W: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let today = cal::today();
    let day = match cal::day_number(d) - cal::day_number(today) {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        _ => format!("{} {} {}", W[cal::weekday_mon(d) as usize], d.2, &MONTHS[(d.1 - 1) as usize][..3]),
    };
    match at {
        Some(m) => format!("{day} {:02}:{:02}", m / 60, m % 60),
        None => day,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminders_roll_to_tomorrow() {
        // A UTC midnight shifted by the local offset, so the label reads in local time.
        let midnight = (1_796_428_800 - i64::from(win::utc_offset_min()) * 60) as u64;
        let now = midnight + 10 * 3600; // 10:00
        let at = remind_at(now, midnight, (9, 0));
        assert_eq!(at, midnight + 86400 + 9 * 3600);
        assert_eq!(remind_label(at, midnight), "tomorrow 09:00");
        let later = remind_at(now, midnight, (11, 30));
        assert_eq!(remind_label(later, midnight), "11:30");
    }
}
