//! Now playing, for any app that uses Windows media controls (Spotify, browsers, VLC, ...),
//! plus synced lyrics from LRCLIB (free, open) when the user allows it.

use eframe::egui::{self, ColorImage};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;

pub type Lyrics = Vec<(Duration, String)>;

#[derive(Clone, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position: Duration,
    pub length: Duration,
    pub read_at: Option<Instant>,
    pub art: Option<Arc<ColorImage>>,
    pub art_id: u64,
    pub lyrics: Arc<Lyrics>,
}

impl Track {
    pub fn pos_now(&self, now: Instant) -> Duration {
        let mut p = self.position;
        if self.playing {
            p += self.read_at.map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        }
        if self.length > Duration::ZERO { p.min(self.length) } else { p }
    }
}

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Seek(Duration),
}

pub struct Media {
    pub track: Arc<Mutex<Option<Track>>>,
    tx: Sender<Cmd>,
}

impl Media {
    pub fn spawn(ctx: egui::Context, lyrics_on: Arc<AtomicBool>) -> Self {
        let (tx, rx) = mpsc::channel();
        let track = Arc::new(Mutex::new(None));
        let shared = track.clone();
        std::thread::spawn(move || {
            let Ok(mgr) = Manager::RequestAsync().and_then(|op| op.join()) else { return };
            let (mut key, mut art, mut art_id, mut art_tries) = (String::new(), None, 0u64, 0u8);
            let mut lyrics: Arc<Lyrics> = Arc::default();
            // Which song lyrics were asked for, so turning lyrics on mid-song still fetches them.
            let mut fetched_for = String::new();
            // Lyrics come from the network on their own thread, so a slow lookup never holds up the title or the buttons.
            let (lyr_tx, lyr_rx) = mpsc::channel::<(String, Lyrics)>();
            loop {
                match rx.recv_timeout(Duration::from_millis(700)) {
                    Ok(cmd) => {
                        if let Ok(s) = mgr.GetCurrentSession() {
                            let _ = match cmd {
                                Cmd::Toggle => s.TryTogglePlayPauseAsync(),
                                Cmd::Next => s.TrySkipNextAsync(),
                                Cmd::Prev => s.TrySkipPreviousAsync(),
                                Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t.as_nanos() / 100) as i64),
                            };
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let snap = mgr.GetCurrentSession().ok().and_then(|s| read(&s).ok().map(|t| (t, s)));
                let next = snap.map(|(mut t, s)| {
                    let k = format!("{}\u{1}{}", t.title, t.artist);
                    if k != key {
                        key = k;
                        art = None;
                        art_tries = 0;
                        art_id += 1;
                        lyrics = Arc::default();
                    }
                    if lyrics_on.load(Ordering::Relaxed) && fetched_for != key {
                        fetched_for = key.clone();
                        let (tx, k, title, artist, len) = (lyr_tx.clone(), key.clone(), t.title.clone(), t.artist.clone(), t.length);
                        std::thread::spawn(move || {
                            let _ = tx.send((k, fetch_lyrics(&title, &artist, len).unwrap_or_default()));
                        });
                    }
                    while let Ok((k, l)) = lyr_rx.try_recv() {
                        if k == key {
                            lyrics = Arc::new(l); // ignore lyrics for a song that already changed
                        }
                    }
                    // Players often publish the cover a moment after the title, so retry a few times.
                    if art.is_none() && art_tries < 5 {
                        art_tries += 1;
                        art = thumbnail(&s).map(Arc::new);
                        if art.is_some() {
                            art_id += 1;
                        }
                    }
                    t.art = art.clone();
                    t.art_id = art_id;
                    t.lyrics = lyrics.clone();
                    t
                });
                *shared.lock().unwrap() = next;
                ctx.request_repaint();
            }
        });
        Self { track, tx }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

fn ticks(t: i64) -> Duration {
    Duration::from_nanos(t.max(0) as u64 * 100)
}

/// Now as Windows FILETIME ticks (100 ns since 1601), the clock GSMTC uses.
fn filetime_now() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

fn read(s: &Session) -> windows::core::Result<Track> {
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    let tl = s.GetTimelineProperties()?;
    let mut position = ticks(tl.Position()?.duration);
    if playing {
        // The position is as of LastUpdatedTime; move it forward to now.
        let updated = tl.LastUpdatedTime()?.universal_time;
        if updated > 0 {
            position += ticks(filetime_now() - updated);
        }
    }
    Ok(Track {
        title: p.Title()?.to_string_lossy(),
        artist: p.Artist()?.to_string_lossy(),
        playing,
        position,
        length: ticks(tl.EndTime()?.duration),
        read_at: Some(Instant::now()),
        ..Default::default()
    })
}

fn thumbnail(s: &Session) -> Option<ColorImage> {
    let bytes = (|| -> windows::core::Result<Vec<u8>> {
        let stream = s.TryGetMediaPropertiesAsync()?.join()?.Thumbnail()?.OpenReadAsync()?.join()?;
        let size = stream.Size()?.min(20 << 20) as u32;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size)?.join()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(buf)
    })()
    .ok()?;
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(160, 160).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

fn fetch_lyrics(title: &str, artist: &str, length: Duration) -> Option<Lyrics> {
    if title.trim().is_empty() {
        return None;
    }
    let v = crate::weather::get_json("https://lrclib.net/api/search", &[("track_name", title), ("artist_name", artist)]).ok()?;
    let secs = length.as_secs_f64();
    let best = v.as_array()?.iter().filter(|x| x["syncedLyrics"].is_string()).min_by_key(|x| {
        let d = x["duration"].as_f64().unwrap_or(0.0);
        if secs > 0.0 { ((d - secs).abs() * 10.0) as i64 } else { 0 }
    })?;
    Some(parse_lrc(best["syncedLyrics"].as_str()?))
}

/// Parse LRC text: `[mm:ss.xx]line`, several time tags per line allowed, other tags ignored.
pub fn parse_lrc(text: &str) -> Lyrics {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        let mut times = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let Some(t) = parse_tag(&r[..end]) else { break };
            times.push(t);
            rest = &r[end + 1..];
        }
        for t in times {
            out.push((t, rest.trim().to_owned()));
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

fn parse_tag(tag: &str) -> Option<Duration> {
    let (m, s) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().parse().ok()?;
    (s >= 0.0).then(|| Duration::from_millis(m * 60_000 + (s * 1000.0) as u64))
}

/// Index of the line being sung at `t`.
pub fn line_index(l: &Lyrics, t: Duration) -> Option<usize> {
    l.partition_point(|x| x.0 <= t).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parses_and_finds_lines() {
        let l = parse_lrc("[ar:Someone]\n[00:01.50]first\n[00:05.00][00:20.00]chorus\nnot a tag\n[01:00.00]");
        let lines: Vec<_> = l.iter().map(|x| (x.0.as_millis(), x.1.as_str())).collect();
        assert_eq!(lines, [(1500, "first"), (5000, "chorus"), (20000, "chorus"), (60000, "")]);
        assert_eq!(line_index(&l, Duration::from_millis(500)), None);
        assert_eq!(line_index(&l, Duration::from_secs(6)), Some(1));
        assert_eq!(line_index(&l, Duration::from_secs(99)), Some(3));
    }

    #[test]
    fn position_moves_only_while_playing() {
        let t0 = Instant::now();
        let mut t = Track { position: Duration::from_secs(10), length: Duration::from_secs(12), read_at: Some(t0), ..Default::default() };
        assert_eq!(t.pos_now(t0 + Duration::from_secs(1)), Duration::from_secs(10));
        t.playing = true;
        assert_eq!(t.pos_now(t0 + Duration::from_secs(1)), Duration::from_secs(11));
        assert_eq!(t.pos_now(t0 + Duration::from_secs(9)), Duration::from_secs(12));
    }
}
