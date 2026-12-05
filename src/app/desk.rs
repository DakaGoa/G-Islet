//! Desktop widgets: cards that sit on the desktop, under every window. Drag a card by its title
//! to move it. One transparent window covers the main display; only the cards take clicks.

use super::App;
use super::widgets::{self, frac, icon, meter};
use crate::{cal, store, sys, weather, win};
use eframe::egui::{self, Align2, CornerRadius, FontFamily, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

/// Widget ids (stored in `Config::widgets`) and their titles.
pub const KINDS: [(&str, &str, char); 8] = [
    ("clock", "Clock", icon::HISTORY),
    ("weather", "Weather", icon::CLOUD),
    ("calendar", "Calendar", icon::CALENDAR),
    ("reminders", "Reminders", icon::TIMER),
    ("tasks", "Tasks", icon::TASKS),
    ("notes", "Notes", icon::NOTE),
    ("drives", "Drives", icon::FOLDER),
    ("system", "System", icon::SYSTEM),
];

const W: f32 = 250.0;
const HEAD: f32 = 30.0;
const MARGIN: f32 = 24.0;

#[derive(Default)]
pub struct DeskState {
    hwnd: Option<isize>,
    /// Main display work area (physical pixels) the window was last placed on, and when.
    placed: Option<[i32; 4]>,
    placed_at: Option<Instant>,
    region_want: Vec<[i32; 4]>,
    region: Vec<[i32; 4]>,
}

fn height(id: &str, drives: usize) -> f32 {
    match id {
        "clock" => 130.0,
        "weather" | "system" => 180.0,
        "drives" => HEAD + 20.0 + drives.max(1) as f32 * 42.0,
        _ => 210.0,
    }
}

/// Where cards without a saved place go: columns from the top-right corner.
fn default_spots(ids: &[String], area: Vec2, drives: usize) -> Vec<egui::Pos2> {
    let (mut x, mut y) = (area.x - MARGIN - W, MARGIN);
    ids.iter()
        .map(|id| {
            let h = height(id, drives);
            if y + h > area.y - MARGIN && y > MARGIN {
                (x, y) = (x - W - 16.0, MARGIN);
            }
            let p = pos2(x, y);
            y += h + 16.0;
            p
        })
        .collect()
}

impl App {
    pub(super) fn desk(&mut self, ctx: &egui::Context, now: Instant) {
        let vp = egui::ViewportId::from_hash_of("g-islet-widgets");
        if self.cfg.widgets.is_empty() {
            self.desk = DeskState::default(); // the window closes when it isn't shown
            return;
        }
        let m = win::pick_monitor(0, false).work;
        let ppp = self.island_px.2.max(0.5);
        let size = vec2((m.right - m.left) as f32 / ppp, (m.bottom - m.top) as f32 / ppp);
        let builder = egui::ViewportBuilder::default()
            .with_title("G-Islet Widgets")
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_has_shadow(false)
            .with_inner_size(size)
            .with_position([-30000.0, -30000.0]);
        ctx.show_viewport_immediate(vp, builder, |ui, _| self.desk_ui(ui));
        if self.desk.hwnd.is_none() {
            self.desk.hwnd = win::own_window("G-Islet Widgets").map(|h| {
                win::no_activate(h, true);
                win::plain_frame(h);
                h.0 as isize
            });
        }
        let Some(h) = self.desk.hwnd.map(|h| windows::Win32::Foundation::HWND(h as _)) else { return };
        if self.desk.region != self.desk.region_want {
            self.desk.region = self.desk.region_want.clone();
            if let Some((last, rects)) = self.desk.region.split_last() {
                win::set_region(h, Some(rects), last[0]);
                win::blur(h, self.cfg.theme == store::Theme::Glass);
            }
        }
        // Keep it on the main display and under every other window.
        let area = [m.left, m.top, m.right, m.bottom];
        if self.desk.placed != Some(area) || self.desk.placed_at.is_none_or(|t| now.duration_since(t) > Duration::from_secs(2)) {
            win::set_window_rect_bottom(h, m.left, m.top, m.right - m.left, m.bottom - m.top);
            self.desk.placed = Some(area);
            self.desk.placed_at = Some(now);
        }
        ctx.request_repaint_after(Duration::from_secs(1)); // clocks and meters
    }

    fn desk_ui(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let full = ui.max_rect();
        let stats = self.stats.lock().unwrap().clone();
        let ids = self.cfg.widgets.clone();
        let spots = default_spots(&ids, full.size(), stats.drives.len());
        let radius = (self.cfg.radius as f32 * 1.2).min(24.0);
        let mut rects = Vec::new();
        let mut moved = false;
        for (id, spot) in ids.iter().zip(spots) {
            let Some(&(_, title, glyph)) = KINDS.iter().find(|k| k.0 == id) else { continue };
            let size = vec2(W, height(id, stats.drives.len()));
            let at = self.cfg.widget_pos.get(id).map_or(spot, |p| pos2(p[0], p[1]));
            let at = pos2(at.x.clamp(0.0, (full.width() - size.x).max(0.0)), at.y.clamp(0.0, (full.height() - size.y).max(0.0)));
            let r = Rect::from_min_size(full.min + at.to_vec2(), size);
            // Drag the card by its title row.
            let head = Rect::from_min_size(r.min, vec2(W, HEAD));
            let drag = ui.interact(head, ui.scope_id().with(("desk", id.as_str())), Sense::drag());
            if drag.dragged() {
                let p = at + drag.drag_delta();
                self.cfg.widget_pos.insert(id.clone(), [p.x, p.y]);
            }
            moved |= drag.drag_stopped();
            if drag.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(radius as u8), pal.bg);
            p.rect_stroke(r, CornerRadius::same(radius as u8), Stroke::new(1.0, pal.weak.gamma_multiply(0.18)), egui::StrokeKind::Inside);
            p.text(pos2(r.min.x + 16.0, r.min.y + HEAD / 2.0 + 2.0), Align2::LEFT_CENTER, glyph, FontId::new(11.0, FontFamily::Name("icons".into())), pal.accent);
            p.text(pos2(r.min.x + 34.0, r.min.y + HEAD / 2.0 + 2.0), Align2::LEFT_CENTER, title.to_uppercase(), FontId::proportional(10.5), pal.weak);
            let body = Rect::from_min_max(pos2(r.min.x + 16.0, r.min.y + HEAD + 2.0), pos2(r.max.x - 16.0, r.max.y - 12.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(body).id_salt(("desk-body", id.as_str())), |ui| {
                ui.set_clip_rect(body);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.desk_card(ui, id, &stats);
            });
            rects.push(r);
        }
        if moved {
            self.save_cfg();
        }
        let ppp = ui.ctx().pixels_per_point();
        let mut px: Vec<[i32; 4]> = rects.iter().map(|r| [(r.min.x * ppp).floor() as i32, (r.min.y * ppp).floor() as i32, (r.max.x * ppp).ceil() as i32, (r.max.y * ppp).ceil() as i32]).collect();
        px.push([(radius * ppp) as i32, 0, 0, 0]); // the rounding (see set_region)
        self.desk.region_want = px;
    }

    fn desk_card(&mut self, ui: &mut Ui, id: &str, s: &sys::Stats) {
        let pal = self.pal;
        let weak = |t: String| RichText::new(t).color(pal.weak);
        match id {
            "clock" => {
                let (h, m, date) = widgets::local_time();
                ui.label(RichText::new(format!("{h:02}:{m:02}")).size(46.0).color(pal.fg));
                ui.label(weak(date));
            }
            "weather" => {
                let w = self.weather.lock().unwrap();
                let city = w.city.as_ref().map_or_else(|| "Set your city on the Weather page".to_owned(), |c| c.name.clone());
                match w.now {
                    Some((t, code)) => {
                        let (emoji, what) = weather::describe(code);
                        ui.label(RichText::new(format!("{emoji} {}", widgets::temp(t, self.cfg.celsius))).size(34.0).color(pal.fg));
                        ui.label(RichText::new(format!("{what} · {city}")).color(pal.fg));
                        if let Some(a) = w.aqi.filter(|_| self.cfg.aqi) {
                            ui.label(weak(format!("Air quality {a} · {}", weather::aqi_label(a).0)));
                        }
                        ui.horizontal(|ui| {
                            for d in w.days.iter().skip(1).take(3) {
                                ui.label(weak(format!("{} {}/{}", weather::describe(d.code).0, widgets::temp(d.max, self.cfg.celsius), widgets::temp(d.min, self.cfg.celsius))));
                            }
                        });
                    }
                    None => _ = ui.label(weak(city)),
                }
            }
            "calendar" => {
                let today = cal::today();
                let wd = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][cal::weekday_mon(today) as usize % 7];
                ui.label(RichText::new(format!("{wd}, {} {}", today.2, cal::MONTHS[today.1 as usize - 1])).size(17.0).color(pal.fg));
                let data = self.calendar.data.lock().unwrap();
                let mins = cal::now_minutes();
                let mut next: Vec<_> = data.events.iter().filter(|e| e.date > today || (e.date == today && e.at.is_none_or(|a| a + 60 >= mins))).collect();
                next.sort_by_key(|e| (e.date, e.at));
                if next.is_empty() {
                    ui.label(weak("No upcoming events".into()));
                }
                for e in next.into_iter().take(5) {
                    let day = if e.date == today { "Today".to_owned() } else { format!("{} {}", e.date.2, &cal::MONTHS[e.date.1 as usize - 1][..3]) };
                    let at = e.at.map_or_else(|| "all day".to_owned(), |a| format!("{:02}:{:02}", a / 60, a % 60));
                    ui.label(RichText::new(widgets::truncate(&e.title, 30)).color(pal.fg));
                    ui.label(weak(format!("{day} · {at}")).small());
                }
            }
            "reminders" => {
                let now = store::unix_now();
                let midnight = cal::local_midnight(now);
                let mut due: Vec<_> = self.tasks.iter().filter(|t| !t.done && t.remind_at != 0).collect();
                due.sort_by_key(|t| t.remind_at);
                if due.is_empty() {
                    ui.label(weak("No reminders. Add one on the notch's Tasks page.".into()));
                }
                for t in due.into_iter().take(6) {
                    ui.horizontal(|ui| {
                        let color = if t.remind_at <= now { pal.accent } else { pal.weak };
                        ui.label(RichText::new(super::pages::remind_label(t.remind_at, midnight)).small().color(color));
                        ui.label(RichText::new(widgets::truncate(&t.text, 24)).color(pal.fg));
                    });
                }
            }
            "tasks" => {
                let mut changed = false;
                let open = self.tasks.iter().filter(|t| !t.done).count();
                if open == 0 {
                    ui.label(weak("All done. Add tasks on the notch's Tasks page.".into()));
                }
                for t in self.tasks.iter_mut().filter(|t| !t.done).take(7) {
                    changed |= ui.checkbox(&mut t.done, widgets::truncate(&t.text, 28)).changed();
                }
                if open > 7 {
                    ui.label(weak(format!("+{} more", open - 7)).small());
                }
                if changed {
                    store::save("tasks.json", &self.tasks);
                }
            }
            "notes" => {
                let text = self.notes.iter().find(|n| !n.text.trim().is_empty()).map(|n| n.text.as_str()).unwrap_or("No notes yet.");
                let lines: Vec<&str> = text.lines().take(9).collect();
                ui.label(RichText::new(lines.join("\n")).color(pal.fg));
            }
            "drives" => {
                if s.drives.is_empty() {
                    ui.label(weak("Reading drives…".into()));
                }
                for (mount, used, total) in &s.drives {
                    let free = total.saturating_sub(*used);
                    let f = frac(*used, *total);
                    let color = if f > 0.9 { egui::Color32::from_rgb(255, 69, 58) } else { pal.accent };
                    meter(ui, mount.trim_end_matches('\\'), f, &format!("{} free", sys::human(free)), color);
                    ui.label(weak(format!("{} of {}", sys::human(*used), sys::human(*total))).small());
                }
            }
            _ => {
                meter(ui, "CPU", s.cpu / 100.0, &format!("{:.0}%", s.cpu), pal.accent);
                let ram = frac(s.mem_used, s.mem_total);
                meter(ui, "RAM", ram, &format!("{:.0}%", ram * 100.0), pal.accent);
                match s.gpu {
                    Some(g) => meter(ui, "GPU", g / 100.0, &format!("{g:.0}%"), pal.accent),
                    None => _ = ui.label(weak("GPU: no counters".into()).small()),
                }
                ui.label(RichText::new(format!("↓ {}/s   ↑ {}/s", sys::human(s.down), sys::human(s.up))).color(pal.fg));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_spots_fill_columns_from_the_top_right() {
        let ids: Vec<String> = ["clock", "weather", "system"].iter().map(|s| s.to_string()).collect();
        let s = super::default_spots(&ids, eframe::egui::vec2(1000.0, 400.0), 1);
        // clock (130) and weather (180) fit in the first column; system starts a second one.
        assert_eq!(s[0], eframe::egui::pos2(1000.0 - 24.0 - 250.0, 24.0));
        assert_eq!(s[1].x, s[0].x);
        assert_eq!(s[2], eframe::egui::pos2(s[0].x - 250.0 - 16.0, 24.0));
    }
}
