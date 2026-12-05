//! AI coding agent usage, read from the logs the agents keep on this PC (nothing is sent anywhere):
//! Claude Code writes every reply's token counts to ~/.claude/projects/**/*.jsonl, and Codex writes
//! its plan limits ("rate_limits") to ~/.codex/sessions/**/*.jsonl.

use crate::cal::local_midnight;
use eframe::egui;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

#[derive(Clone, Default, PartialEq)]
pub struct Usage {
    pub claude: Option<Claude>,
    pub codex: Option<Codex>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Claude {
    /// Tokens (input, output and cache) in the current 5-hour block, today and in the last 7 days.
    pub block: u64,
    pub today: u64,
    pub week: u64,
    pub replies_today: u32,
    /// When the current 5-hour block started and ends (unix seconds); None when no block is running.
    pub block_span: Option<(u64, u64)>,
    pub model: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct Codex {
    pub today: u64,
    /// The short (usually 5-hour) and long (usually weekly) plan limits.
    pub primary: Option<Limit>,
    pub secondary: Option<Limit>,
}

#[derive(Clone, PartialEq)]
pub struct Limit {
    pub used_percent: f32,
    pub window_min: u32,
    /// Unix seconds.
    pub resets_at: u64,
}

const BLOCK: u64 = 5 * 3600;
const WEEK: u64 = 7 * 86400;

pub fn spawn(ctx: egui::Context) -> Arc<Mutex<Usage>> {
    let shared = Arc::new(Mutex::new(Usage::default()));
    let out = shared.clone();
    std::thread::spawn(move || {
        // The first read goes through every log of the past week: keep it out of the way of games and apps.
        unsafe {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        }
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let mut claude = ClaudeLogs::default();
        let mut codex_seen = CodexSeen::default();
        loop {
            let now = crate::store::unix_now();
            let u = Usage { claude: claude.read(&home.join(".claude").join("projects"), now), codex: codex(&home.join(".codex").join("sessions"), now, &mut codex_seen) };
            let mut cur = shared.lock().unwrap();
            if *cur != u {
                *cur = u;
                ctx.request_repaint();
            }
            drop(cur);
            std::thread::sleep(Duration::from_secs(30));
        }
    });
    out
}

/// Replies seen so far, read incrementally: each file is read from where it was last read.
#[derive(Default)]
struct ClaudeLogs {
    read_to: HashMap<PathBuf, u64>,
    /// message id + request id -> (unix time, tokens). Claude Code can log a reply more than once.
    replies: HashMap<String, (u64, u64)>,
    model: String,
}

impl ClaudeLogs {
    fn read(&mut self, dir: &Path, now: u64) -> Option<Claude> {
        let mut files = Vec::new();
        jsonl_files(dir, now.saturating_sub(WEEK + 86400), &mut files);
        if files.is_empty() && self.replies.is_empty() {
            return None;
        }
        for f in files {
            let from = self.read_to.get(&f).copied().unwrap_or(0);
            let Some((text, to)) = read_from(&f, from) else { continue };
            self.read_to.insert(f, to);
            for line in text.lines().filter(|l| l.contains("\"usage\"")) {
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                let msg = &v["message"];
                let u = &msg["usage"];
                let tokens: u64 = ["input_tokens", "output_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum();
                let Some(at) = v["timestamp"].as_str().and_then(parse_time) else { continue };
                if tokens == 0 {
                    continue;
                }
                let key = format!("{}:{}", msg["id"].as_str().unwrap_or(""), v["requestId"].as_str().unwrap_or(""));
                self.replies.insert(key, (at, tokens));
                if let Some(m) = msg["model"].as_str().filter(|m| !m.starts_with('<')) {
                    self.model = m.to_owned();
                }
            }
        }
        self.replies.retain(|_, (at, _)| *at + WEEK + 86400 > now);
        let mut all: Vec<(u64, u64)> = self.replies.values().copied().collect();
        all.sort_unstable();
        let midnight = local_midnight(now);
        let today: Vec<_> = all.iter().filter(|r| r.0 >= midnight).collect();
        let span = current_block(&all, now);
        Some(Claude {
            block: span.map_or(0, |(s, e)| all.iter().filter(|r| r.0 >= s && r.0 < e).map(|r| r.1).sum()),
            today: today.iter().map(|r| r.1).sum(),
            week: all.iter().filter(|r| r.0 + WEEK > now).map(|r| r.1).sum(),
            replies_today: today.len() as u32,
            block_span: span,
            model: self.model.clone(),
        })
    }
}

/// Claude plans count usage in 5-hour blocks: a block starts at the hour of the first message
/// after the previous block ended, and lasts 5 hours. Returns the block running now, if any.
fn current_block(sorted: &[(u64, u64)], now: u64) -> Option<(u64, u64)> {
    let mut block: Option<(u64, u64)> = None;
    for &(at, _) in sorted {
        if block.is_none_or(|(_, end)| at >= end) {
            let start = at - at % 3600;
            block = Some((start, start + BLOCK));
        }
    }
    block.filter(|&(_, end)| now < end)
}

/// The last Codex result, with what the logs looked like then: (file count, newest change, midnight).
type CodexSeen = Option<((usize, u64, u64), Codex)>;

/// Codex logs its plan limits with every reply; the newest log has the current numbers.
/// Logs are only read again when a file was added or changed, or the day rolled over.
fn codex(dir: &Path, now: u64, seen: &mut CodexSeen) -> Option<Codex> {
    let mut files = Vec::new();
    jsonl_files(dir, now.saturating_sub(WEEK), &mut files);
    if files.is_empty() {
        return None;
    }
    let modified = |f: &PathBuf| std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    files.sort_by_key(modified);
    let midnight = local_midnight(now);
    let key = (files.len(), files.last().map_or(0, modified), midnight);
    if let Some((k, c)) = seen
        && *k == key
    {
        return Some(c.clone());
    }
    let mut out = Codex::default();
    for (i, f) in files.iter().enumerate().rev() {
        let changed = modified(f);
        let newest = i + 1 == files.len();
        if !newest && changed < midnight {
            break; // older files only matter for today's total
        }
        let Some((text, _)) = read_from(f, 0) else { continue };
        let Some(last) = text.lines().rev().filter(|l| l.contains("\"token_count\"")).find_map(|l| serde_json::from_str::<Value>(l).ok()) else { continue };
        let p = &last["payload"];
        if changed >= midnight {
            out.today += p["info"]["total_token_usage"]["total_tokens"].as_u64().unwrap_or(0);
        }
        if newest {
            let at = last["timestamp"].as_str().and_then(parse_time).unwrap_or(now);
            out.primary = limit(&p["rate_limits"]["primary"], at);
            out.secondary = limit(&p["rate_limits"]["secondary"], at);
        }
    }
    *seen = Some((key, out.clone()));
    Some(out)
}

fn limit(v: &Value, logged_at: u64) -> Option<Limit> {
    let used_percent = v["used_percent"].as_f64()? as f32;
    // Newer Codex logs the reset time; older ones how many seconds were left when it logged.
    let resets_at = v["resets_at"].as_u64().or_else(|| v["resets_in_seconds"].as_u64().map(|s| logged_at + s)).unwrap_or(0);
    Some(Limit { used_percent, window_min: v["window_minutes"].as_u64().unwrap_or(0) as u32, resets_at })
}

/// *.jsonl files under `dir` changed since `since` (unix seconds).
fn jsonl_files(dir: &Path, since: u64, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            jsonl_files(&p, since, out);
        } else if p.extension().is_some_and(|x| x == "jsonl")
            && m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).is_some_and(|d| d.as_secs() >= since)
        {
            out.push(p);
        }
    }
}

/// The complete lines added to a file since byte `from`, and where they end.
fn read_from(path: &Path, from: u64) -> Option<(String, u64)> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = if len < from { 0 } else { from }; // file was rewritten
    if len == from {
        return None;
    }
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    f.take(len - from).read_to_end(&mut buf).ok()?;
    let end = buf.iter().rposition(|&b| b == b'\n')? + 1; // a half-written last line waits for next time
    buf.truncate(end);
    Some((String::from_utf8_lossy(&buf).into_owned(), from + end as u64))
}

/// "2026-12-05T01:01:38.520Z" -> unix seconds (UTC).
fn parse_time(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + h * 3600 + mi * 60 + sec).ok()
}

/// 1234567 -> "1.2M".
pub fn short(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.0}K", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.2}B", n as f64 / 1e9),
    }
}

/// Seconds -> "2h 14m".
pub fn left(secs: u64) -> String {
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    if h >= 24 {
        format!("{}d {}h", h / 24, h % 24)
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_log_times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-05T01:01:38.520Z"), Some(1796432498));
    }

    #[test]
    fn blocks_start_on_the_hour_and_last_five_hours() {
        let h = 3600;
        // Activity at 10:20 and 12:00 is one block (10:00-15:00); 16:10 starts a new one.
        let r = [(10 * h + 1200, 1), (12 * h, 1), (16 * h + 600, 1)];
        assert_eq!(current_block(&r[..2], 13 * h), Some((10 * h, 15 * h)));
        assert_eq!(current_block(&r[..2], 15 * h), None);
        assert_eq!(current_block(&r, 17 * h), Some((16 * h, 21 * h)));
    }

    #[test]
    fn short_numbers() {
        assert_eq!((short(950), short(12_400), short(3_240_000)), ("950".into(), "12K".into(), "3.2M".into()));
    }
}
