//! A small built-in player: music files from this PC, and internet radio (MP3 streams).
//! Decoding is rodio + Symphonia (MPL-2.0). AAC/MP4 is left out on purpose (patent-encumbered).

use eframe::egui;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player as Sink};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const FILE_TYPES: &str = "*.mp3;*.flac;*.ogg;*.wav";

pub enum Cmd {
    /// Play these files, starting at index.
    Files(Vec<PathBuf>, usize),
    Radio { name: String, url: String },
    Toggle,
    Next,
    Prev,
    Seek(Duration),
    Stop,
}

#[derive(Clone, Default)]
pub struct Status {
    pub title: String,
    pub playing: bool,
    pub radio: bool,
    pub pos: Duration,
    pub len: Option<Duration>,
    pub error: String,
    pub index: usize,
}

impl Status {
    pub fn active(&self) -> bool {
        !self.title.is_empty()
    }
}

pub struct Player {
    tx: Sender<Cmd>,
    pub status: Arc<Mutex<Status>>,
}

impl Player {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        std::thread::spawn(move || {
            // The sound device is opened on first use, so G-Islet holds no audio device while idle.
            let mut out: Option<(MixerDeviceSink, Sink)> = None;
            let (mut files, mut index): (Vec<PathBuf>, usize) = (Vec::new(), 0);
            let set = |f: &dyn Fn(&mut Status)| {
                f(&mut shared.lock().unwrap());
                ctx.request_repaint();
            };
            loop {
                let cmd = match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                if out.is_none() && matches!(cmd, Some(Cmd::Files(..) | Cmd::Radio { .. })) {
                    match DeviceSinkBuilder::open_default_sink() {
                        Ok(mut dev) => {
                            dev.log_on_drop(false);
                            let sink = Sink::connect_new(dev.mixer());
                            out = Some((dev, sink));
                        }
                        Err(e) => set(&|s| s.error = format!("No sound device: {e}")),
                    }
                }
                let Some((_, sink)) = &out else { continue };
                let play_file = |i: usize, files: &[PathBuf]| {
                    sink.stop();
                    let Some(p) = files.get(i) else { return };
                    let title = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    match open_file(p) {
                        Ok(d) => {
                            let len = rodio::Source::total_duration(&d);
                            sink.append(d);
                            sink.play();
                            set(&|s| *s = Status { title: title.clone(), playing: true, len, index: i, ..Default::default() });
                        }
                        Err(e) => set(&|s| *s = Status { title: title.clone(), error: e.clone(), index: i, ..Default::default() }),
                    }
                };
                match cmd {
                    Some(Cmd::Files(f, i)) => {
                        files = f;
                        index = i;
                        play_file(index, &files);
                    }
                    Some(Cmd::Radio { name, url }) => {
                        files.clear();
                        sink.stop();
                        set(&|s| *s = Status { title: name.clone(), radio: true, ..Default::default() });
                        match open_stream(&url) {
                            Ok(d) => {
                                sink.append(d);
                                sink.play();
                                set(&|s| s.playing = true);
                            }
                            Err(e) => set(&|s| s.error = e.clone()),
                        }
                    }
                    Some(Cmd::Toggle) => {
                        if sink.is_paused() {
                            sink.play()
                        } else {
                            sink.pause()
                        }
                    }
                    Some(Cmd::Next) if !files.is_empty() => {
                        index = (index + 1) % files.len();
                        play_file(index, &files);
                    }
                    Some(Cmd::Prev) if !files.is_empty() => {
                        index = if sink.get_pos() > Duration::from_secs(3) { index } else { (index + files.len() - 1) % files.len() };
                        play_file(index, &files);
                    }
                    Some(Cmd::Seek(t)) => {
                        let _ = sink.try_seek(t);
                    }
                    Some(Cmd::Stop) => {
                        sink.stop();
                        files.clear();
                        set(&|s| *s = Status::default());
                    }
                    _ => {}
                }
                // A song ended: play the next one, stop after the last.
                if sink.empty() && !files.is_empty() && shared.lock().unwrap().playing {
                    if index + 1 < files.len() {
                        index += 1;
                        play_file(index, &files);
                    } else {
                        set(&|s| s.playing = false);
                    }
                }
                let (playing, pos) = (!sink.is_paused() && !sink.empty(), sink.get_pos());
                let mut s = shared.lock().unwrap();
                if s.playing != playing || s.pos.as_secs() != pos.as_secs() {
                    s.playing = playing;
                    s.pos = pos;
                    ctx.request_repaint();
                }
            }
        });
        Self { tx, status }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

fn open_file(p: &std::path::Path) -> Result<Decoder<File>, String> {
    let f = File::open(p).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut b = Decoder::builder().with_data(f).with_byte_len(len);
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        b = b.with_hint(ext);
    }
    b.build().map_err(|e| format!("Can't play this file: {e}"))
}

/// A network stream can't seek; the decoder only needs `Seek` to ask where it is.
struct NoSeek(Mutex<Box<dyn Read + Send>>, u64);

impl Read for NoSeek {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.get_mut().unwrap().read(buf)?;
        self.1 += n as u64;
        Ok(n)
    }
}

impl Seek for NoSeek {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match pos {
            SeekFrom::Current(0) => Ok(self.1),
            _ => Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "live stream")),
        }
    }
}

fn open_stream(url: &str) -> Result<Decoder<NoSeek>, String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("Not a web address".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(10))).build().into();
    let resp = agent.get(url).header("User-Agent", "G-Islet/0.1").call().map_err(|e| format!("Station not reachable: {e}"))?;
    let reader: Box<dyn Read + Send> = Box::new(resp.into_body().into_reader());
    Decoder::builder()
        .with_data(NoSeek(Mutex::new(reader), 0))
        .with_seekable(false)
        .with_hint("mp3")
        .build()
        .map_err(|e| format!("Can't play this station: {e}"))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub country: String,
}

/// Search the free Radio Browser directory (radio-browser.info) for MP3 stations.
pub fn search_stations(query: &str) -> Result<Vec<Station>, String> {
    let v = crate::weather::get_json(
        "https://all.api.radio-browser.info/json/stations/search",
        &[("name", query), ("limit", "40"), ("hidebroken", "true"), ("order", "votes"), ("reverse", "true"), ("codec", "MP3")],
    )
    .map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let url = s["url_resolved"].as_str().filter(|u| !u.is_empty()).or(s["url"].as_str())?;
                    Some(Station { name: s["name"].as_str()?.trim().to_owned(), url: url.to_owned(), country: s["countrycode"].as_str().unwrap_or("").to_owned() })
                })
                .filter(|s| !s.name.is_empty())
                .collect()
        })
        .unwrap_or_default())
}
