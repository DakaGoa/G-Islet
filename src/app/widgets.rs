//! Look and small drawing helpers shared by the island, its pages and the Dock.

use crate::store::Theme;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, Label, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

/// Colours for one theme.
#[derive(Clone, Copy)]
pub struct Pal {
    /// Background of the notch and Dock (see-through when transparency is set).
    pub bg: Color32,
    /// The same colour, always opaque (Settings window, menus).
    pub solid: Color32,
    pub tile: Color32,
    pub fg: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub dark: bool,
}

impl Pal {
    /// opacity is the background's, in percent.
    pub fn new(theme: Theme, accent: [u8; 3], opacity: u8) -> Self {
        let accent = rgb(accent);
        let mut pal = match theme {
            Theme::Dark => Pal {
                bg: Color32::from_rgb(8, 8, 10),
                solid: Color32::from_rgb(8, 8, 10),
                tile: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                fg: Color32::from_gray(240),
                weak: Color32::from_gray(150),
                accent,
                dark: true,
            },
            // Dark tinted glass; Windows blurs what is behind it (see win::blur).
            Theme::Glass => Pal {
                bg: Color32::from_rgba_unmultiplied(22, 26, 34, 150),
                solid: Color32::from_rgb(22, 26, 34),
                tile: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                fg: Color32::from_gray(246),
                weak: Color32::from_gray(185),
                accent,
                dark: true,
            },
            Theme::Light => Pal {
                bg: Color32::from_rgb(246, 246, 248),
                solid: Color32::from_rgb(246, 246, 248),
                tile: Color32::from_rgba_unmultiplied(0, 0, 0, 13),
                fg: Color32::from_gray(20),
                weak: Color32::from_gray(100),
                accent,
                dark: false,
            },
            Theme::Cream => Pal {
                bg: Color32::from_rgb(246, 236, 218),
                solid: Color32::from_rgb(246, 236, 218),
                tile: Color32::from_rgb(236, 222, 198),
                fg: Color32::from_rgb(18, 16, 14),
                weak: Color32::from_rgb(110, 96, 80),
                accent,
                dark: false,
            },
            Theme::DarkCream => Pal {
                bg: Color32::from_rgb(28, 22, 17),
                solid: Color32::from_rgb(28, 22, 17),
                tile: Color32::from_rgb(48, 39, 31),
                fg: Color32::from_rgb(246, 236, 218),
                weak: Color32::from_rgb(176, 158, 134),
                accent,
                dark: true,
            },
        };
        pal.bg = pal.bg.gamma_multiply(f32::from(opacity.clamp(30, 100)) / 100.0);
        pal
    }
}

/// The accent a theme starts with.
pub fn theme_accent(t: Theme) -> [u8; 3] {
    match t {
        Theme::Cream | Theme::DarkCream => [255, 122, 0],
        Theme::Glass => [120, 190, 255],
        _ => [10, 132, 255],
    }
}

pub const SWATCHES: [[u8; 3]; 7] = [[10, 132, 255], [48, 209, 88], [255, 122, 0], [255, 69, 58], [191, 90, 242], [100, 210, 255], [20, 20, 20]];

pub fn apply_style(ctx: &egui::Context, pal: Pal, radius: u8) {
    let mut v = if pal.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = pal.accent;
    v.selection.stroke = Stroke::new(1.0, contrast(pal.accent));
    v.hyperlink_color = pal.accent;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = pal.bg;
    v.extreme_bg_color = pal.tile;
    v.override_text_color = Some(pal.fg);
    let r = CornerRadius::same(radius.min(12));
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.inactive.weak_bg_fill = pal.tile;
    v.widgets.inactive.bg_fill = pal.tile;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 4.0);
        for (style, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 11.5),
            (egui::TextStyle::Heading, 22.0),
            (egui::TextStyle::Monospace, 13.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size;
            }
        }
    });
}

/// Black or white, whichever reads better on `c`.
pub fn contrast(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 150.0 { Color32::BLACK } else { Color32::WHITE }
}

/// Windows' own fonts, loaded from the system (not bundled): Segoe UI for text, Segoe Fluent/MDL2
/// icons for symbols, Segoe Script for the greeting. Families always exist, so a missing font
/// falls back to the default one instead of failing.
/// `custom` is a font file the user picked (empty = none); it goes first, Segoe UI fills in the rest.
pub fn fonts(ctx: &egui::Context, custom: &str) {
    let mut f = egui::FontDefinitions::default();
    let custom = !custom.is_empty()
        && std::fs::read(custom).is_ok_and(|bytes| {
            f.font_data.insert("custom".into(), Arc::new(egui::FontData::from_owned(bytes)));
            true
        });
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut load = |name: &str, files: &[&str]| -> bool {
        for file in files {
            if let Ok(bytes) = std::fs::read(format!(r"{dir}\Fonts\{file}")) {
                f.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let segoe = load("segoe", &["segoeui.ttf"]);
    let symbol = load("segoe-symbol", &["seguisym.ttf"]);
    let emoji = load("segoe-emoji", &["seguiemj.ttf"]);
    let icons = load("icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let script = load("script", &["segoesc.ttf"]);
    let base: Vec<String> = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let prop = f.families.entry(FontFamily::Proportional).or_default();
    if segoe {
        prop.insert(0, "segoe".into());
    }
    if custom {
        prop.insert(0, "custom".into());
    }
    if symbol {
        prop.push("segoe-symbol".into());
    }
    if emoji {
        prop.push("segoe-emoji".into());
    }
    let with = |first: bool, name: &str| -> Vec<String> { if first { std::iter::once(name.to_owned()).chain(base.clone()).collect() } else { base.clone() } };
    f.families.insert(FontFamily::Name("icons".into()), with(icons, "icons"));
    f.families.insert(FontFamily::Name("script".into()), with(script, "script"));
    ctx.set_fonts(f);
}

/// Segoe Fluent icon codepoints used here.
pub mod icon {
    pub const SETTINGS: char = '\u{E713}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const PREV: char = '\u{E892}';
    pub const NEXT: char = '\u{E893}';
    pub const UP: char = '\u{E70E}';
    pub const LEFT: char = '\u{E76B}';
    pub const RIGHT: char = '\u{E76C}';
    pub const CALENDAR: char = '\u{E787}';
    pub const MUSIC: char = '\u{E8D6}';
    pub const TIMER: char = '\u{E916}';
    pub const PASTE: char = '\u{E77F}';
    pub const NOTE: char = '\u{E70B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const SYSTEM: char = '\u{E9D9}';
    pub const CLOUD: char = '\u{E753}';
    pub const TOOLS: char = '\u{E90F}';
    pub const VOLUME: char = '\u{E767}';
    pub const MUTE: char = '\u{E74F}';
    pub const MIC: char = '\u{E720}';
    pub const CAMERA: char = '\u{E722}';
    pub const HOME: char = '\u{E80F}';
    pub const HISTORY: char = '\u{E81C}';
    pub const STOP: char = '\u{E71A}';
    pub const TASKS: char = '\u{E9D5}';
    pub const USAGE: char = '\u{EC4A}';
    pub const SEARCH: char = '\u{E721}';
    pub const DOWNLOAD: char = '\u{E896}';
}

pub fn ic(c: char, size: f32) -> RichText {
    RichText::new(c.to_string()).family(FontFamily::Name("icons".into())).size(size)
}

pub fn icon_button(ui: &mut Ui, c: char, size: f32, tip: &str) -> egui::Response {
    ui.add(egui::Button::new(ic(c, size)).frame(false)).on_hover_text(tip)
}

pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn frac(a: u64, b: u64) -> f32 {
    if b == 0 { 0.0 } else { (a as f64 / b as f64) as f32 }
}

pub fn temp(c: f32, celsius: bool) -> String {
    let v = (if celsius { c } else { c * 1.8 + 32.0 }).round();
    format!("{}°", v as i32) // as i32: -0.4 shows as 0°, not -0°
}

/// A short bar sliding along `track`, for progress whose total is unknown. Keeps itself animating.
pub fn sliding_bar(ui: &Ui, track: Rect, color: Color32) {
    let t = (ui.input(|i| i.time) as f32 * 0.6).fract();
    let w = track.width() * 0.25;
    let x0 = track.min.x + (track.width() + w) * t - w;
    let seg = Rect::from_min_max(pos2(x0.max(track.min.x), track.min.y), pos2((x0 + w).min(track.max.x), track.max.y));
    ui.painter().rect_filled(seg, CornerRadius::same(1), color);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

pub fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { s.chars().take(n.saturating_sub(1)).chain(['…']).collect() }
}

/// (hour, minute, "Sat 5 Dec")
pub fn local_time() -> (u16, u16, String) {
    const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wHour, t.wMinute, format!("{} {} {}", D[t.wDayOfWeek as usize % 7], t.wDay, M[(t.wMonth as usize + 11) % 12]))
}

pub fn text_in(ui: &mut Ui, r: Rect, layout: Layout, text: RichText) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(layout), |ui| {
        ui.add(Label::new(text).truncate().selectable(false));
    });
}

pub fn tile(ui: &mut Ui, fill: Color32, radius: u8, size: Vec2, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(fill).corner_radius(radius).inner_margin(12).show(ui, |ui| {
        ui.set_width(size.x - 24.0);
        ui.set_height(size.y - 24.0);
        ui.vertical(add); // tiles sit in a horizontal row; their content must stack
    });
}

pub fn meter(ui: &mut Ui, name: &str, value: f32, text: &str, accent: Color32) {
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 18.0], Label::new(name));
        // Right to left: the value text takes its width first, the bar fills what is left.
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(text);
            ui.add(egui::ProgressBar::new(value.clamp(0.0, 1.0)).desired_width(ui.available_width()).desired_height(8.0).fill(accent));
        });
    });
}

pub fn swatch(ui: &mut Ui, c: [u8; 3], selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    ui.painter().circle_filled(r.center(), 8.0, rgb(c));
    if selected {
        ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(2.0, ui.visuals().text_color()));
    }
    resp
}

/// A thin progress bar you can click or drag to jump. Returns the chosen fraction.
pub fn seek_bar(ui: &mut Ui, frac: f32, accent: Color32, track: Color32) -> Option<f32> {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::click_and_drag());
    let bar = Rect::from_center_size(r.center(), vec2(r.width(), if resp.hovered() || resp.dragged() { 6.0 } else { 4.0 }));
    ui.painter().rect_filled(bar, CornerRadius::same(3), track);
    let mut fill = bar;
    fill.max.x = bar.min.x + bar.width() * frac.clamp(0.0, 1.0);
    ui.painter().rect_filled(fill, CornerRadius::same(3), accent);
    if resp.hovered() || resp.dragged() {
        ui.painter().circle_filled(pos2(fill.max.x, bar.center().y), 6.0, accent);
    }
    let p = resp.interact_pointer_pos()?;
    (resp.clicked() || resp.drag_stopped()).then(|| ((p.x - bar.min.x) / bar.width()).clamp(0.0, 1.0))
}

/// The concave "shoulder" that blends the island into the top edge of the screen: the square
/// beside the island's top corner minus a quarter circle. `left` picks the side.
pub fn ear(p: &egui::Painter, corner: Pos2, r: f32, left: bool, color: Color32) {
    if r <= 0.0 {
        return;
    }
    let dir = if left { -1.0 } else { 1.0 };
    let center = pos2(corner.x + dir * r, corner.y + r);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(corner, color);
    const N: u32 = 12;
    for i in 0..=N {
        // From straight down the island's side to straight along the screen edge.
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / N as f32;
        mesh.colored_vertex(pos2(center.x - dir * r * a.cos(), center.y - r * a.sin()), color);
    }
    for i in 1..=N {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Two friendly eyes that look toward `look` (a direction, roughly -1..1) and blink now and then.
const BLINK_EVERY: f64 = 4.3;
const BLINK_FOR: f64 = 0.13;

/// Seconds until the eyes next close or open.
pub fn next_blink(t: f64) -> f64 {
    let phase = t % BLINK_EVERY;
    if phase < BLINK_FOR { BLINK_FOR - phase } else { BLINK_EVERY - phase }
}

/// A progress ring: a faint full circle with an arc over it for `frac` (0..1), starting at the top.
pub fn ring(p: &egui::Painter, center: Pos2, radius: f32, frac: f32, color: Color32, track: Color32) {
    p.circle_stroke(center, radius, Stroke::new(2.5, track));
    let n = (frac.clamp(0.0, 1.0) * 40.0).ceil() as usize;
    if n > 0 {
        let a = |i: usize| -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac.clamp(0.0, 1.0) * i as f32 / n as f32;
        let pts = (0..=n).map(|i| center + radius * vec2(a(i).cos(), a(i).sin())).collect();
        p.add(egui::Shape::line(pts, Stroke::new(2.5, color)));
    }
}

pub fn eyes(p: &egui::Painter, center: Pos2, look: Vec2, t: f64, color: Color32, bg: Color32) {
    let blink = (t % BLINK_EVERY) < BLINK_FOR;
    for dx in [-8.0, 8.0] {
        let c = center + vec2(dx, 0.0);
        if blink {
            p.line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], Stroke::new(2.0, color));
            continue;
        }
        p.rect_filled(Rect::from_center_size(c, vec2(9.0, 12.0)), CornerRadius::same(5), color);
        let pupil = c + vec2(look.x.clamp(-1.0, 1.0) * 1.8, look.y.clamp(-1.0, 1.0) * 2.5);
        p.circle_filled(pupil, 2.4, bg);
    }
}

/// Little animated bars for "music is playing".
pub fn eq_bars(p: &egui::Painter, center: Pos2, t: f32, color: Color32) {
    for k in 0..4 {
        let k = k as f32;
        let h = 4.0 + 10.0 * ((t * (5.0 + k * 1.7) + k).sin() * 0.5 + 0.5);
        let bar = Rect::from_center_size(pos2(center.x - 9.0 + k * 6.0, center.y), vec2(3.0, h));
        p.rect_filled(bar, CornerRadius::same(2), color);
    }
}

/// Mouse wheel movement this frame (positive = up), one value per notch, not smoothed.
pub fn wheel(i: &egui::InputState) -> f32 {
    i.raw.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum()
}
