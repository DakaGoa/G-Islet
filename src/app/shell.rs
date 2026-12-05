//! The notch window. It never changes size (resizing a window flashes white before it redraws);
//! instead the island grows and shrinks inside it, and only the island's shape takes clicks.
//! Also the top-bar style, and the right-click menu.

use super::widgets::{self, icon};
use super::{App, CLOSED_H, GLOW, OPEN, Page};
use crate::media::Track;
use crate::{sys, win};
use eframe::egui::{self, Align2, CornerRadius, FontFamily, FontId, Rect, Stroke, Ui, pos2, vec2};
use std::time::Instant;

/// Ease out: fast start, gentle stop.
pub(super) fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl App {
    /// Size and place the window, then draw the island (or bar) at its current shape.
    pub(super) fn notch(&mut self, ui: &mut Ui, now: Instant, track: Option<&Track>) {
        let ctx = ui.ctx().clone();
        let pal = self.pal;
        let bar = self.cfg.notch_bar;
        // Bubble and pill float a little below the screen edge; square and round hang from it.
        let floating = !bar && self.cfg.notch_shape >= 2;
        let gap = if floating { 8.0 } else { 0.0 };
        let glass = self.cfg.theme == crate::store::Theme::Glass;
        let er = if bar || floating { 0.0 } else { self.ear_r() };
        let m = self.monitor(now);
        let ppp = ctx.pixels_per_point();
        let size = if bar {
            vec2((m.rect.right - m.rect.left) as f32 / ppp, CLOSED_H + 6.0 + OPEN.y + 2.0)
        } else {
            vec2(OPEN.x + 2.0 * (er + GLOW), OPEN.y + GLOW + 2.0 + gap)
        };
        self.place(&ctx, size, now);
        self.appbar(bar && self.cfg.notch, ppp);
        if !self.cfg.notch {
            self.notch_hot.clear();
            return; // `place` keeps the window out of sight
        }
        let full = ui.max_rect();
        let cx = full.center().x;
        let t = ease(ctx.animate_bool_with_time(ui.scope_id().with("notch-open"), self.open, 0.26));
        let busy = self.activity(now, track).is_some();
        let cw = ctx.animate_value_with_time(ui.scope_id().with("notch-w"), if busy { 420.0 } else { 280.0 }, 0.2);
        let p = ui.painter().clone();
        let mut region: Vec<Rect> = Vec::new();
        let mut hot: Vec<Rect> = Vec::new();
        let (r_closed, r_open): (f32, f32) = match self.cfg.notch_shape {
            0 => (3.0, 6.0),
            1 => (14.0, 24.0),
            2 => (12.0, 24.0),
            _ => (CLOSED_H / 2.0, 30.0),
        };
        // The open panel is laid out at full size and revealed as the shape grows, so nothing reflows.
        let open_rect = Rect::from_min_size(pos2(cx - OPEN.x / 2.0, full.min.y + if bar { CLOSED_H + 6.0 } else { gap }), OPEN);
        let shape;
        if bar {
            let strip = Rect::from_min_size(full.min, vec2(full.width(), CLOSED_H));
            p.rect_filled(strip, 0.0, pal.bg);
            region.push(strip);
            hot.push(Rect::from_center_size(strip.center(), vec2(420.0, CLOSED_H)));
            self.top_bar(ui, strip, now, track);
            shape = strip;
            if t > 0.002 {
                let drop = Rect::from_min_size(open_rect.min, vec2(OPEN.x, OPEN.y * t));
                p.rect_filled(drop, CornerRadius::same(r_open.min(drop.height() / 2.0) as u8), pal.bg);
                region.push(drop);
                hot.push(drop);
                self.panel_reveal(ui, open_rect, drop, t, now, track);
            }
        } else {
            let w = lerp(cw, OPEN.x, t);
            let h = lerp(CLOSED_H, OPEN.y, t);
            shape = Rect::from_min_size(pos2(cx - w / 2.0, full.min.y + gap), vec2(w, h));
            let r = lerp(r_closed, r_open, t) as u8;
            let corners = if floating { CornerRadius::same(r) } else { CornerRadius { nw: 0, ne: 0, sw: r, se: r } };
            if let Some(a) = self.glow(now) {
                let shadow = egui::epaint::Shadow { offset: [0, 0], blur: GLOW as u8, spread: 1, color: pal.accent.gamma_multiply(a) };
                p.add(shadow.as_shape(shape, corners));
                region.push(shape.expand(GLOW));
                ctx.request_repaint();
            } else if floating && !glass {
                // A soft shadow under the floating island; the click shape grows to keep it unclipped.
                let shadow = egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: egui::Color32::from_black_alpha(120) };
                p.add(shadow.as_shape(shape, corners));
                region.push(Rect::from_min_max(shape.min - vec2(10.0, 0.0), shape.max + vec2(10.0, 14.0)));
            }
            p.rect_filled(shape, corners, pal.bg);
            if floating {
                p.rect_stroke(shape, corners, Stroke::new(1.0, pal.fg.gamma_multiply(0.14)), egui::StrokeKind::Inside);
            }
            widgets::ear(&p, shape.left_top(), er, true, pal.bg);
            widgets::ear(&p, shape.right_top(), er, false, pal.bg);
            region.push(shape.expand2(vec2(er, 0.0)));
            // Flinging the mouse to the screen edge still opens a floating island: the gap above it counts.
            let reach = Rect::from_min_max(pos2(shape.min.x, full.min.y), shape.max);
            if floating && !glass {
                region.push(reach);
            }
            hot.push(reach);
            if t < 0.3 {
                ui.scope_builder(egui::UiBuilder::new().max_rect(shape), |ui| {
                    ui.multiply_opacity(1.0 - t / 0.3);
                    self.closed(ui, now, track);
                });
            }
            self.panel_reveal(ui, open_rect, shape, t, now, track);
        }
        if (0.002..0.998).contains(&t) {
            ctx.request_repaint();
        }
        if let Some(r) = self.notch_menu(ui, shape) {
            region.push(r);
        }
        self.notch_hot = hot;
        // Glass: rounded click/blur shape, so the blur follows the island's corners.
        let round = if glass { (lerp(r_closed, r_open, t) * ppp) as i32 } else { 0 };
        self.set_notch_region(&region, full, ppp, round);
    }

    /// The open panel, fading in once the island is about half open.
    fn panel_reveal(&mut self, ui: &mut Ui, layout: Rect, clip: Rect, t: f32, now: Instant, track: Option<&Track>) {
        if t <= 0.5 {
            return;
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(layout), |ui| {
            ui.set_clip_rect(clip.intersect(ui.clip_rect()));
            ui.multiply_opacity((t - 0.5) / 0.5);
            self.panel(ui, now, track);
        });
    }

    /// Only the island (and its menu) takes clicks; the rest of the window lets them through.
    fn set_notch_region(&mut self, rects: &[Rect], full: Rect, ppp: f32, round: i32) {
        let mut want: Vec<[i32; 4]> = rects
            .iter()
            .map(|r| {
                let r = r.translate(-full.min.to_vec2());
                // Shapes touching the top edge start above it, so only their bottom corners are rounded.
                let top = if r.min.y <= 0.5 { -round } else { (r.min.y * ppp).floor() as i32 };
                [(r.min.x * ppp).floor() as i32, top, (r.max.x * ppp).ceil() as i32, (r.max.y * ppp).ceil() as i32]
            })
            .collect();
        want.push([round, 0, 0, 0]); // not a rectangle: remembers the rounding, so a change is applied
        if let Some(h) = self.hwnd
            && want != self.notch_region
        {
            let hwnd = windows::Win32::Foundation::HWND(h as _);
            win::set_region(hwnd, Some(&want[..want.len() - 1]), round);
            win::blur(hwnd, round > 0 || self.cfg.theme == crate::store::Theme::Glass);
            self.notch_region = want;
        }
    }

    /// Top-bar style: reserve the strip at the top of the display so maximised windows stay below it.
    fn appbar(&mut self, on: bool, ppp: f32) {
        let Some(h) = self.hwnd else { return };
        let m = self.mon;
        let want = on.then(|| [m.rect.left, m.rect.top, m.rect.right, m.rect.top + (CLOSED_H * ppp).round() as i32]);
        if want != self.appbar_at {
            win::appbar(windows::Win32::Foundation::HWND(h as _), want);
            self.appbar_at = want;
        }
    }

    /// Give the top strip back to other windows (on quit).
    pub(super) fn appbar_off(&mut self) {
        if let (Some(h), Some(_)) = (self.hwnd, self.appbar_at) {
            win::appbar(windows::Win32::Foundation::HWND(h as _), None);
            self.appbar_at = None;
        }
    }

    /// The closed notch as a bar across the top: app in front on the left, what's happening in the
    /// middle, system status and the clock on the right.
    fn top_bar(&mut self, ui: &mut Ui, strip: Rect, now: Instant, track: Option<&Track>) {
        let pal = self.pal;
        let p = ui.painter().clone();
        let mid = strip.center().y;
        let small = FontId::proportional(11.5);
        // Left: the app in front, then network speed.
        let fg = win::window::foreground();
        let last = self.dock.last_fg();
        let app = self.apps.windows.lock().unwrap().iter().find(|w| w.hwnd == fg || w.hwnd == last).map(|w| w.app_name());
        let name = app.unwrap_or_else(|| "Desktop".into());
        let r = p.text(pos2(strip.min.x + 16.0, mid), Align2::LEFT_CENTER, widgets::truncate(&name, 28), FontId::proportional(13.5), pal.fg);
        let st = self.stats.lock().unwrap().clone();
        p.text(pos2(r.max.x + 18.0, mid), Align2::LEFT_CENTER, format!("↓ {}/s  ↑ {}/s", sys::human(st.down), sys::human(st.up)), small.clone(), pal.weak);
        // Middle: the same live line the island shows, or music bars.
        let centre = Rect::from_center_size(strip.center(), vec2(420.0, CLOSED_H));
        let act = match self.activity(now, track) {
            Some(super::Act::Download(d)) => Some((format!("⇣ {}  ·  {}  ·  {}/s", widgets::truncate(&d.name, 30), sys::human(d.bytes), sys::human(d.speed)), pal.accent)),
            Some(super::Act::Text(text, color)) => Some((text, color)),
            _ => None,
        };
        if let Some((text, color)) = act {
            widgets::text_in(ui, centre, egui::Layout::centered_and_justified(egui::Direction::LeftToRight), egui::RichText::new(text).color(color));
        } else if track.is_some_and(|t| t.playing) {
            widgets::eq_bars(&p, centre.center(), ui.input(|i| i.time) as f32, pal.accent);
        }
        // Right, from the edge inwards: clock (click for the calendar), battery, volume, CPU, mic/camera.
        let (h, m, date) = widgets::local_time();
        let clock = p.text(pos2(strip.max.x - 16.0, mid), Align2::RIGHT_CENTER, format!("{date}   {h:02}:{m:02}"), FontId::proportional(13.0), pal.fg);
        if ui.interact(clock.expand(4.0), ui.scope_id().with("bar-clock"), egui::Sense::click()).on_hover_text("Calendar").clicked() {
            self.show_page(Page::Calendar);
        }
        let mut x = clock.min.x - 18.0;
        if let Some((pct, plugged)) = st.battery {
            let r = p.text(pos2(x, mid), Align2::RIGHT_CENTER, format!("{}{pct}%", if plugged { "⚡" } else { "" }), small.clone(), pal.fg);
            x = r.min.x - 14.0;
        }
        let muted = self.volume.muted();
        let vol = if muted { "muted".to_owned() } else { format!("{:.0}%", self.volume.level() * 100.0) };
        let r = p.text(pos2(x, mid), Align2::RIGHT_CENTER, vol, small.clone(), pal.fg);
        let r = p.text(pos2(r.min.x - 4.0, mid), Align2::RIGHT_CENTER, if muted { icon::MUTE } else { icon::VOLUME }, FontId::new(12.0, FontFamily::Name("icons".into())), pal.fg);
        let r = p.text(pos2(r.min.x - 14.0, mid), Align2::RIGHT_CENTER, format!("CPU {:.0}%", st.cpu), small, pal.weak);
        let mut x = r.min.x - 12.0;
        let pv = self.privacy.lock().unwrap().clone();
        for (on, color) in [(!pv.cam.is_empty(), egui::Color32::from_rgb(48, 209, 88)), (!pv.mic.is_empty(), egui::Color32::from_rgb(255, 159, 10))] {
            if on {
                p.circle_filled(pos2(x, mid), 3.5, color);
                x -= 10.0;
            }
        }
        self.scroll_volume(ui, strip);
    }

    /// Right-click on the notch: Settings, give the taskbar back, quit. Returns where the menu is.
    fn notch_menu(&mut self, ui: &mut Ui, shape: Rect) -> Option<Rect> {
        let right_click = ui.input(|i| i.pointer.secondary_clicked() && i.pointer.interact_pos().is_some_and(|p| shape.contains(p)));
        if right_click && !self.open {
            self.notch_menu_fg = Some(win::window::foreground());
            self.notch_menu_x = ui.input(|i| i.pointer.interact_pos()).map_or(shape.center().x, |p| p.x);
        }
        let fg = self.notch_menu_fg?;
        // Clicking anywhere else brings another window to the front: that closes the menu.
        if win::window::foreground() != fg || self.open {
            self.notch_menu_fg = None;
            return None;
        }
        let pal = self.pal;
        let items: Vec<(char, &str)> = [
            Some(('\u{E713}', "G-Islet settings")),
            self.cfg.hide_taskbar.then_some(('\u{E7C4}', "Bring back the Windows taskbar")),
            Some(('\u{E7E8}', "Quit G-Islet")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let size = vec2(250.0, items.len() as f32 * 28.0 + 14.0);
        let full = ui.max_rect();
        let x = (self.notch_menu_x - size.x / 2.0).clamp(full.min.x + 4.0, full.max.x - size.x - 4.0);
        let r = Rect::from_min_size(pos2(x, shape.max.y + 6.0), size);
        let radius = self.cfg.radius;
        let mut picked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            egui::Frame::new().fill(pal.bg).corner_radius(radius.min(12)).stroke(Stroke::new(1.0, pal.weak.gamma_multiply(0.3))).inner_margin(6).show(ui, |ui| {
                ui.set_width(size.x - 12.0);
                for (glyph, name) in &items {
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(row, CornerRadius::same(radius.min(8)), pal.tile);
                    }
                    ui.painter().text(pos2(row.min.x + 14.0, row.center().y), Align2::CENTER_CENTER, *glyph, FontId::new(13.0, FontFamily::Name("icons".into())), pal.fg);
                    ui.painter().text(pos2(row.min.x + 32.0, row.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(13.5), pal.fg);
                    if resp.clicked() {
                        picked = Some(*name);
                    }
                }
            });
        });
        match picked {
            Some("G-Islet settings") => self.open_settings(ui.ctx()),
            Some("Bring back the Windows taskbar") => {
                self.cfg.hide_taskbar = false; // `taskbar()` gives it back within a second
                self.save_cfg();
            }
            Some(_) => ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close),
            None => return Some(r),
        }
        self.notch_menu_fg = None;
        None
    }
}
