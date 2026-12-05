//! Calendar: events from a private .ics link (Google, Outlook, iCloud all offer one) and public
//! holidays from Nager.Date (free, no key). Plus the date maths for the month grid.

use eframe::egui;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A local date: (year, month 1-12, day 1-31).
pub type Date = (i32, u32, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub date: Date,
    /// Local start time in minutes after midnight; None for all-day events.
    pub at: Option<u32>,
    pub title: String,
    pub place: String,
}

#[derive(Default)]
pub struct CalData {
    pub events: Vec<Event>,
    pub holidays: Vec<(Date, String)>,
    pub err: Option<String>,
}

pub struct Calendar {
    pub data: Arc<Mutex<CalData>>,
    tx: Sender<(String, String)>,
}

impl Calendar {
    /// Fetches now and every 30 minutes. `ics` may be empty; `country` is a two-letter code or empty.
    pub fn spawn(ctx: egui::Context, ics: String, country: String) -> Self {
        let (tx, rx) = mpsc::channel::<(String, String)>();
        let data = Arc::new(Mutex::new(CalData::default()));
        let shared = data.clone();
        std::thread::spawn(move || {
            let (mut ics, mut country) = (ics, country);
            let mut year_fetched = (0, String::new());
            loop {
                let mut err = None;
                let url = ics.trim().replacen("webcal://", "https://", 1);
                let events = if url.is_empty() {
                    Vec::new()
                } else if !url.starts_with("https://") && !url.starts_with("http://") {
                    err = Some("The calendar link should start with https:// or webcal://".to_owned());
                    Vec::new()
                } else {
                    match crate::weather::get_text(&url) {
                        Ok(t) => parse_ics(&t),
                        Err(e) => {
                            err = Some(format!("Calendar could not be loaded: {e}"));
                            shared.lock().unwrap().events.clone()
                        }
                    }
                };
                let year = today().0;
                let holidays = if country.len() != 2 {
                    Vec::new()
                } else if year_fetched == (year, country.clone()) {
                    shared.lock().unwrap().holidays.clone()
                } else {
                    let mut h = holidays(year, &country).unwrap_or_default();
                    h.extend(holidays(year + 1, &country).unwrap_or_default());
                    if !h.is_empty() {
                        year_fetched = (year, country.clone());
                    }
                    h
                };
                *shared.lock().unwrap() = CalData { events, holidays, err };
                ctx.request_repaint();
                match rx.recv_timeout(Duration::from_secs(30 * 60)) {
                    Ok((i, c)) => (ics, country) = (i, c),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self { data, tx }
    }

    /// New settings: fetch again now.
    pub fn update(&self, ics: &str, country: &str) {
        let _ = self.tx.send((ics.to_owned(), country.to_owned()));
    }
}

fn holidays(year: i32, country: &str) -> Option<Vec<(Date, String)>> {
    let v = crate::weather::get_json(&format!("https://date.nager.at/api/v3/PublicHolidays/{year}/{country}"), &[]).ok()?;
    Some(
        v.as_array()?
            .iter()
            .filter_map(|h| {
                let d = parse_date(h["date"].as_str()?.replace('-', "").as_str())?;
                Some((d, h["localName"].as_str().or(h["name"].as_str())?.to_owned()))
            })
            .collect(),
    )
}

// ---------- .ics ----------

/// Read VEVENTs from iCalendar text.
// shortcut: repeating events (RRULE) show only their first date; expand RRULE if people ask for it.
pub fn parse_ics(text: &str) -> Vec<Event> {
    // Long lines are folded: a line starting with a space or tab continues the previous one.
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        match raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            Some(rest) if !lines.is_empty() => lines.last_mut().unwrap().push_str(rest),
            _ => lines.push(raw.to_owned()),
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Event> = None;
    for l in &lines {
        if l == "BEGIN:VEVENT" {
            cur = Some(Event { date: (0, 0, 0), at: None, title: String::new(), place: String::new() });
            continue;
        }
        if l == "END:VEVENT" {
            if let Some(e) = cur.take().filter(|e| e.date.0 > 0) {
                out.push(e);
            }
            continue;
        }
        let Some(e) = cur.as_mut() else { continue };
        let Some((key, value)) = l.split_once(':') else { continue };
        let (name, params) = key.split_once(';').unwrap_or((key, ""));
        match name {
            "SUMMARY" => e.title = unescape(value),
            "LOCATION" => e.place = unescape(value),
            "DTSTART" => {
                if let Some((d, at)) = parse_start(value, params) {
                    e.date = d;
                    e.at = at;
                }
            }
            _ => {}
        }
    }
    out.sort_by_key(|e| (e.date, e.at));
    out
}

fn parse_date(s: &str) -> Option<Date> {
    let y = s.get(0..4)?.parse().ok()?;
    let m = s.get(4..6)?.parse().ok()?;
    let d = s.get(6..8)?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

/// `20250101` (all day), `20250101T090000Z` (UTC) or `20250101T090000` (local / TZID).
// shortcut: TZID times are taken as local time; right for calendars in your own time zone.
fn parse_start(v: &str, _params: &str) -> Option<(Date, Option<u32>)> {
    let date = parse_date(v)?;
    let Some(t) = v.split_once('T').map(|x| x.1) else { return Some((date, None)) };
    let (h, mi): (u32, u32) = (t.get(0..2)?.parse().ok()?, t.get(2..4)?.parse().ok()?);
    if t.ends_with('Z') {
        let (y, m, d, h, mi) = crate::win::utc_to_local(date.0 as u16, date.1 as u16, date.2 as u16, h as u16, mi as u16);
        return Some(((y as i32, m as u32, d as u32), Some(h as u32 * 60 + mi as u32)));
    }
    Some((date, Some(h * 60 + mi)))
}

fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

// ---------- dates ----------

pub fn today() -> Date {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
}

pub fn now_minutes() -> u32 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u32 * 60 + t.wMinute as u32
}

/// Unix time of the most recent local midnight.
pub fn local_midnight(now: u64) -> u64 {
    let off = i64::from(crate::win::utc_offset_min()) * 60;
    let local = now as i64 + off;
    (local - local.rem_euclid(86400) - off) as u64
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn day_number((y, m, d): Date) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday_mon(d: Date) -> u32 {
    ((day_number(d) + 3).rem_euclid(7)) as u32
}

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ics_parses_folded_lines_all_day_and_floating_times() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261224\r\nSUMMARY:Christmas \r\n Eve\r\nEND:VEVENT\r\n\
                   BEGIN:VEVENT\r\nDTSTART;TZID=Europe/Ljubljana:20261210T093000\r\nSUMMARY:Stand-up\\, team\r\nLOCATION:Room 1\r\nEND:VEVENT\r\n\
                   BEGIN:VEVENT\r\nSUMMARY:no date\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let e = parse_ics(ics);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].date, e[0].at, e[0].title.as_str()), ((2026, 12, 10), Some(9 * 60 + 30), "Stand-up, team"));
        assert_eq!(e[0].place, "Room 1");
        assert_eq!((e[1].date, e[1].at, e[1].title.as_str()), ((2026, 12, 24), None, "Christmas Eve"));
    }

    #[test]
    fn date_maths() {
        assert_eq!(day_number((1970, 1, 1)), 0);
        assert_eq!(weekday_mon((2026, 12, 5)), 5); // Saturday
        assert_eq!(weekday_mon((2024, 2, 29)), 3); // Thursday
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
    }
}
