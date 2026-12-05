//! Clipboard history. Watches the clipboard sequence number and skips copies that password
//! managers and other apps mark as private.

use crate::store::Clip;
use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use windows::Win32::System::DataExchange::{GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW};
use windows::core::w;

/// Bigger copies are skipped: the whole history is encrypted and saved on every copy, and searched every frame.
const MAX_LEN: usize = 20_000;

pub enum Event {
    Text(String),
    /// RGBA pixels. Kept in memory only, never written to disk.
    Image(arboard::ImageData<'static>),
}

/// `images` says whether copied pictures are kept too (a setting).
pub fn spawn(ctx: egui::Context, images: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let private = unsafe {
            [
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
            ]
        };
        let mut seq = unsafe { GetClipboardSequenceNumber() };
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let now = unsafe { GetClipboardSequenceNumber() };
            if now == seq {
                continue;
            }
            seq = now;
            if private.iter().any(|&f| f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()) {
                continue;
            }
            let Ok(mut cb) = arboard::Clipboard::new() else { continue };
            let ev = match cb.get_text() {
                Ok(text) if text.len() <= MAX_LEN => Event::Text(text),
                Ok(_) => continue,
                Err(_) if images.load(std::sync::atomic::Ordering::Relaxed) => match cb.get_image() {
                    Ok(img) if img.width * img.height <= 4096 * 4096 => Event::Image(img.to_owned_img()),
                    _ => continue,
                },
                Err(_) => continue,
            };
            if tx.send(ev).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    rx
}

pub fn copy(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_owned())).is_ok()
}

pub fn copy_image(img: &arboard::ImageData<'static>) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_image(img.clone())).is_ok()
}

/// Newest first. A repeat moves to the top and keeps its pin. Only unpinned items count toward `cap`.
pub fn push(list: &mut Vec<Clip>, text: String, cap: usize) {
    if text.trim().is_empty() {
        return;
    }
    let pinned = list.iter().position(|c| c.text == text).is_some_and(|i| list.remove(i).pinned);
    list.insert(0, Clip { text, pinned });
    let mut unpinned = 0;
    list.retain(|c| {
        if !c.pinned {
            unpinned += 1;
        }
        c.pinned || unpinned <= cap
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_dedupes_keeps_pins_and_caps() {
        let mut l = Vec::new();
        push(&mut l, "a".into(), 2);
        push(&mut l, "b".into(), 2);
        l[1].pinned = true; // pin "a"
        push(&mut l, "c".into(), 2);
        push(&mut l, "d".into(), 2);
        let texts: Vec<_> = l.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["d", "c", "a"]); // "b" dropped, pinned "a" kept
        push(&mut l, "a".into(), 2);
        assert_eq!((l[0].text.as_str(), l[0].pinned), ("a", true));
        push(&mut l, "   ".into(), 2);
        assert_eq!(l.len(), 3);
    }
}
