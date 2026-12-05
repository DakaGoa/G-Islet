//! Global keyboard shortcuts. Each one can be turned off in Settings → Shortcuts.
//! Ctrl+Alt+letter is AltGr+letter on many keyboards, so the letter shortcuts add Shift.

use super::{App, Page};
use crate::watch::Hotkeys;
use eframe::egui;
use std::time::Instant;

pub struct Shortcut {
    /// Stored in `Config::keys_off` when turned off.
    pub id: &'static str,
    pub what: &'static str,
    pub keys: &'static str,
    mods: u32,
    vk: u32,
}

const ALT: u32 = 1;
const CTRL: u32 = 2;
const SHIFT: u32 = 4;
const WIN: u32 = 8;
const CAS: u32 = CTRL | ALT | SHIFT;

const fn key(id: &'static str, what: &'static str, keys: &'static str, mods: u32, vk: u8) -> Shortcut {
    Shortcut { id, what, keys, mods, vk: vk as u32 }
}

pub const SHORTCUTS: [Shortcut; 10] = [
    key("notch", "Open or close the notch", "Ctrl+Alt+Space", CTRL | ALT, b' '),
    // Windows gives Win+G to the Xbox Game Bar; Settings explains how to free it if it's taken.
    key("search", "Ask Google AI from the Dock", "Win+G", WIN, b'G'),
    key("shot_part", "Screenshot of part of the screen", "Ctrl+Alt+Shift+S", CAS, b'S'),
    key("shot_full", "Screenshot of the whole screen", "Ctrl+Alt+Shift+F", CAS, b'F'),
    key("settings", "Open Settings", "Ctrl+Alt+Shift+O", CAS, b'O'),
    key("dock", "Show or hide the Dock", "Ctrl+Alt+Shift+D", CAS, b'D'),
    key("play", "Play or pause music", "Ctrl+Alt+Shift+P", CAS, b'P'),
    key("clipboard", "Clipboard history", "Ctrl+Alt+Shift+V", CAS, b'V'),
    key("notes", "Notes", "Ctrl+Alt+Shift+N", CAS, b'N'),
    key("timer", "Start or pause the timer", "Ctrl+Alt+Shift+T", CAS, b'T'),
];

impl App {
    /// Keep the registered shortcuts in step with Settings, and act on the ones pressed.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context, now: Instant) {
        if self.hotkeys_off.as_ref() != Some(&self.cfg.keys_off) {
            self.hotkeys = None; // unregister the old set first, or the new one would clash with it
            let on = SHORTCUTS.iter().enumerate().filter(|(_, s)| !self.cfg.keys_off.iter().any(|k| k == s.id));
            self.hotkeys = Some(Hotkeys::new(ctx.clone(), on.map(|(i, s)| (i as u32, s.mods, s.vk)).collect()));
            self.hotkeys_off = Some(self.cfg.keys_off.clone());
        }
        let pressed: Vec<u32> = self.hotkeys.as_ref().map(|h| h.rx.try_iter().collect()).unwrap_or_default();
        for i in pressed {
            match SHORTCUTS.get(i as usize).map(|s| s.id) {
                Some("notch") => {
                    self.open = !self.open;
                    self.pinned_open = self.open;
                    self.was_inside = false;
                    if self.open {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
                Some("search") => self.open_search(now),
                Some("shot_part") => self.start_shot(true, now),
                Some("shot_full") => self.start_shot(false, now),
                Some("settings") => self.open_settings(ctx),
                Some("dock") => {
                    self.cfg.dock = !self.cfg.dock;
                    // With "Dock only", hiding the Dock would leave nothing on screen to get back with.
                    self.cfg.notch |= !self.cfg.dock;
                    self.save_cfg();
                }
                Some("play") => {
                    if self.player.status.lock().unwrap().active() {
                        self.player.send(crate::player::Cmd::Toggle);
                    } else {
                        self.media.send(crate::media::Cmd::Toggle);
                    }
                }
                Some("clipboard") => self.show_page(Page::Clipboard),
                Some("notes") => self.show_page(Page::Notes),
                Some("timer") => {
                    if self.timer.running() {
                        self.timer.pause(now);
                    } else {
                        self.timer.start(now);
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether a shortcut is on but another app already took its keys.
    pub(super) fn shortcut_taken(&self, id: &str) -> bool {
        let i = SHORTCUTS.iter().position(|s| s.id == id).unwrap_or(usize::MAX) as u32;
        self.hotkeys.as_ref().is_some_and(|h| h.failed.contains(&i))
    }

    pub(super) fn show_page(&mut self, page: Page) {
        self.page = page;
        self.open = true;
        self.pinned_open = true;
        self.was_inside = false;
    }
}
