//! G-Islet's own screenshot tool: whole screen or a dragged part of it, after an optional delay.
//! The picture is copied to the clipboard and/or saved to Pictures\Screenshots.

use super::App;
use crate::{clip, store, win};
use eframe::egui::{self, Align2, Color32, ColorImage, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, pos2, vec2};
use std::time::{Duration, Instant};

/// A screenshot waiting for its moment.
pub struct Pending {
    region: bool,
    at: Instant,
    /// When G-Islet hid itself; the grab happens a moment later so the screen has redrawn.
    hidden_since: Option<Instant>,
}

/// The frozen screen while the user drags out the part they want.
pub struct Select {
    img: ColorImage,
    tex: TextureHandle,
    /// Monitor position and size in physical pixels.
    px: (i32, i32, i32, i32),
    drag: Option<(Pos2, Pos2)>,
    hwnd: Option<isize>,
}

impl App {
    pub(super) fn start_shot(&mut self, region: bool, now: Instant) {
        self.open = false;
        self.pinned_open = false;
        let delay = Duration::from_secs(u64::from(self.cfg.shot_delay));
        self.shot = Some(Pending { region, at: now + delay, hidden_since: None });
    }

    /// True while G-Islet keeps out of the picture.
    pub(super) fn shot_hidden(&self) -> bool {
        self.select.is_some() || self.shot.as_ref().is_some_and(|s| s.hidden_since.is_some())
    }

    /// Whole seconds left before a delayed screenshot.
    pub(super) fn shot_countdown(&self, now: Instant) -> Option<u64> {
        let s = self.shot.as_ref().filter(|s| s.hidden_since.is_none())?;
        let left = s.at.saturating_duration_since(now);
        (left > Duration::ZERO).then(|| left.as_secs() + 1)
    }

    /// Run the screenshot steps; called every frame.
    pub(super) fn capture_tick(&mut self, ctx: &egui::Context, now: Instant) {
        if let Some(s) = &mut self.shot {
            ctx.request_repaint_after(Duration::from_millis(50));
            if now >= s.at {
                match s.hidden_since {
                    None => s.hidden_since = Some(now),
                    Some(t) if now.duration_since(t) >= Duration::from_millis(300) => {
                        let region = s.region;
                        self.shot = None;
                        let m = win::pick_monitor(0, true).rect; // the display the mouse is on
                        let px = (m.left, m.top, m.right - m.left, m.bottom - m.top);
                        match win::grab(px.0, px.1, px.2, px.3) {
                            None => self.notify("Could not take a screenshot", now),
                            Some(img) if region => {
                                let tex = ctx.load_texture("screen-select", img.clone(), egui::TextureOptions::LINEAR);
                                self.select = Some(Select { img, tex, px, drag: None, hwnd: None });
                            }
                            Some(img) => self.finish_shot(&img, now),
                        }
                    }
                    Some(_) => {}
                }
            }
        }
        if self.select.is_some() {
            ctx.request_repaint(); // follow the drag smoothly
            self.select_window(ctx, now);
        }
    }

    fn finish_shot(&mut self, img: &ColorImage, now: Instant) {
        let [w, h] = img.resolution();
        let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
        let mut done = Vec::new();
        if self.cfg.shot_clipboard && clip::copy_image(&arboard::ImageData { width: w, height: h, bytes: bytes.clone().into() }) {
            done.push("copied");
        }
        if self.cfg.shot_save {
            match save_png(w as u32, h as u32, bytes) {
                Some(_) => done.push("saved to Pictures\\Screenshots"),
                None => done.push("not saved (no access to Pictures)"),
            }
        }
        let msg = if done.is_empty() { "Screenshot taken (copy and save are off)".to_owned() } else { format!("Screenshot {}", done.join(" and ")) };
        self.notify(msg, now);
    }

    /// A borderless window over the display showing the frozen screen; drag to pick, Esc to cancel.
    fn select_window(&mut self, ctx: &egui::Context, now: Instant) {
        let vp = egui::ViewportId::from_hash_of("g-islet-select");
        let Some(sel) = &self.select else { return };
        let ppp = ctx.pixels_per_point();
        let size = vec2(sel.px.2 as f32 / ppp, sel.px.3 as f32 / ppp);
        let builder = egui::ViewportBuilder::default()
            .with_title("G-Islet Capture")
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size(size)
            .with_position([-30000.0, -30000.0]);
        let pal = self.pal;
        let mut result: Option<Option<ColorImage>> = None; // Some(None) = cancelled
        ctx.show_viewport_immediate(vp, builder, |ui, _| {
            let Some(sel) = &mut self.select else { return };
            let full = ui.max_rect();
            let p = ui.painter();
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(sel.tex.id(), full, uv, Color32::WHITE);
            p.rect_filled(full, 0.0, Color32::from_black_alpha(110));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let resp = ui.interact(full, ui.scope_id().with("select"), Sense::click_and_drag());
            if let Some(pos) = resp.interact_pointer_pos() {
                if resp.drag_started() {
                    sel.drag = Some((pos, pos));
                } else if let Some(d) = &mut sel.drag {
                    d.1 = pos;
                }
            }
            if let Some((a, b)) = sel.drag {
                let r = Rect::from_two_pos(a, b);
                // The chosen part at full brightness, outlined, with its size in pixels.
                let sub = Rect::from_min_max(((r.min - full.min) / full.size()).to_pos2(), ((r.max - full.min) / full.size()).to_pos2());
                p.image(sel.tex.id(), r, sub, Color32::WHITE);
                p.rect_stroke(r, 0.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
                // Crop by fraction of the frozen picture, so it is right whatever this display's scale.
                let [iw, ih] = sel.img.resolution();
                let px = |f: f32, n: usize| ((f.clamp(0.0, 1.0) * n as f32).round() as usize).min(n);
                let (x0, y0) = (px(sub.min.x, iw), px(sub.min.y, ih));
                let (cw, ch) = (px(sub.max.x, iw) - x0, px(sub.max.y, ih) - y0);
                p.text(r.left_top() - vec2(0.0, 6.0), Align2::LEFT_BOTTOM, format!("{cw} × {ch}"), FontId::proportional(13.0), Color32::WHITE);
                if resp.drag_stopped() {
                    result = Some((cw > 4 && ch > 4).then(|| sel.img.region_by_pixels([x0, y0], [cw, ch])));
                }
            }
            let hint = Rect::from_center_size(pos2(full.center().x, full.min.y + 40.0), vec2(330.0, 34.0));
            p.rect_filled(hint, CornerRadius::same(17), Color32::from_black_alpha(190));
            p.text(hint.center(), Align2::CENTER_CENTER, "Drag to choose · Esc or right-click to cancel", FontId::proportional(14.0), Color32::WHITE);
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) || resp.secondary_clicked() {
                result = Some(None);
            }
        });
        if let Some(sel) = &mut self.select
            && sel.hwnd.is_none()
            && let Some(h) = win::own_window("G-Islet Capture")
        {
            win::plain_frame(h);
            win::set_window_rect(h, sel.px.0, sel.px.1, sel.px.2, sel.px.3);
            win::window::activate(h.0 as isize); // so Esc reaches it
            sel.hwnd = Some(h.0 as isize);
        }
        match result {
            Some(Some(img)) => {
                self.select = None;
                self.finish_shot(&img, now);
            }
            Some(None) => self.select = None,
            None => {}
        }
    }
}

/// Save as Pictures\Screenshots\G-Islet YYYY-MM-DD HHMMSS.png.
fn save_png(w: u32, h: u32, rgba: Vec<u8>) -> Option<std::path::PathBuf> {
    let dir = win::pictures_dir()?.join("Screenshots");
    std::fs::create_dir_all(&dir).ok()?;
    let (y, mo, d) = crate::cal::today();
    let mins = crate::cal::now_minutes();
    let name = format!("G-Islet {y}-{mo:02}-{d:02} {:02}{:02}{:02}.png", mins / 60, mins % 60, store::unix_now() % 60);
    let path = dir.join(name);
    image::RgbaImage::from_raw(w, h, rgba)?.save(&path).ok()?;
    Some(path)
}
