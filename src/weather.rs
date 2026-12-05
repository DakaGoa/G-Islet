//! Weather from Open-Meteo (free, no key, CC BY 4.0: attribution shown in the Weather tab).

use crate::store::City;
use eframe::egui;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const UA: &str = concat!("G-Islet/", env!("CARGO_PKG_VERSION"), " (open-source notch app for Windows)");

#[derive(Default)]
pub struct WState {
    pub city: Option<City>,
    pub now: Option<(f32, i32)>,
    pub days: Vec<Day>,
    pub err: Option<String>,
    pub busy: bool,
    /// US AQI from Open-Meteo's air-quality API.
    pub aqi: Option<i32>,
}

#[derive(Clone)]
pub struct Day {
    pub date: String,
    pub max: f32,
    pub min: f32,
    pub code: i32,
}

pub enum Cmd {
    Lookup(String),
    Refresh,
}

pub fn get_json(url: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let mut req = ureq::get(url).header("User-Agent", UA);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    req.config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())
}

/// Download a text file (an .ics calendar), at most 5 MB.
pub fn get_text(url: &str) -> Result<String, String> {
    ureq::get(url)
        .header("User-Agent", UA)
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(5 << 20)
        .read_to_string()
        .map_err(|e| e.to_string())
}

pub fn spawn(ctx: egui::Context, city: Option<City>) -> (Sender<Cmd>, Arc<Mutex<WState>>) {
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(Mutex::new(WState { city, ..Default::default() }));
    let shared = state.clone();
    std::thread::spawn(move || {
        let mut wait = Duration::ZERO;
        loop {
            match rx.recv_timeout(wait) {
                Ok(Cmd::Lookup(name)) => {
                    shared.lock().unwrap().busy = true;
                    let found = geocode(&name);
                    let mut s = shared.lock().unwrap();
                    match found {
                        Ok(Some(c)) => {
                            s.city = Some(c);
                            s.now = None;
                            s.days.clear();
                            s.err = None;
                        }
                        Ok(None) => s.err = Some(format!("No city called \"{name}\" was found.")),
                        Err(e) => s.err = Some(format!("Could not search: {e}")),
                    }
                    s.busy = false;
                }
                Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = Duration::from_secs(15 * 60);
            let Some(city) = shared.lock().unwrap().city.clone() else { continue };
            shared.lock().unwrap().busy = true;
            let result = forecast(&city);
            let aqi = air_quality(&city);
            let mut s = shared.lock().unwrap();
            s.aqi = aqi;
            match result {
                Ok((now, days)) => {
                    s.now = Some(now);
                    s.days = days;
                    s.err = None;
                }
                Err(e) => {
                    s.err = Some(format!("Weather is offline: {e}"));
                    wait = Duration::from_secs(60); // often the network is not up yet right after login
                }
            }
            s.busy = false;
            drop(s);
            ctx.request_repaint();
        }
    });
    (tx, state)
}

fn geocode(name: &str) -> Result<Option<City>, String> {
    let v = get_json("https://geocoding-api.open-meteo.com/v1/search", &[("name", name.trim()), ("count", "1")])?;
    let Some(r) = v["results"].get(0) else { return Ok(None) };
    let (Some(lat), Some(lon)) = (r["latitude"].as_f64(), r["longitude"].as_f64()) else { return Ok(None) };
    let mut label = r["name"].as_str().unwrap_or(name).to_owned();
    if let Some(country) = r["country"].as_str() {
        label = format!("{label}, {country}");
    }
    Ok(Some(City { name: label, lat, lon }))
}

fn forecast(c: &City) -> Result<((f32, i32), Vec<Day>), String> {
    let (lat, lon) = (c.lat.to_string(), c.lon.to_string());
    let v = get_json(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &lat),
            ("longitude", &lon),
            ("current", "temperature_2m,weather_code"),
            ("daily", "weather_code,temperature_2m_max,temperature_2m_min"),
            ("timezone", "auto"),
            ("forecast_days", "6"),
        ],
    )?;
    let num = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
    let now = (num(&v["current"]["temperature_2m"]) as f32, num(&v["current"]["weather_code"]) as i32);
    let d = &v["daily"];
    let days = d["time"]
        .as_array()
        .map(|t| {
            t.iter()
                .enumerate()
                .map(|(i, date)| Day {
                    date: date.as_str().unwrap_or_default().to_owned(),
                    max: num(&d["temperature_2m_max"][i]) as f32,
                    min: num(&d["temperature_2m_min"][i]) as f32,
                    code: num(&d["weather_code"][i]) as i32,
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((now, days))
}

fn air_quality(c: &City) -> Option<i32> {
    let (lat, lon) = (c.lat.to_string(), c.lon.to_string());
    let v = get_json("https://air-quality-api.open-meteo.com/v1/air-quality", &[("latitude", &lat), ("longitude", &lon), ("current", "us_aqi")]).ok()?;
    v["current"]["us_aqi"].as_f64().map(|x| x.round() as i32)
}

/// US AQI -> (label, rough colour as rgb)
pub fn aqi_label(aqi: i32) -> (&'static str, [u8; 3]) {
    match aqi {
        ..=50 => ("Good", [52, 199, 89]),
        51..=100 => ("Moderate", [255, 204, 0]),
        101..=150 => ("Unhealthy for some", [255, 149, 0]),
        151..=200 => ("Unhealthy", [255, 59, 48]),
        201..=300 => ("Very unhealthy", [175, 82, 222]),
        _ => ("Hazardous", [162, 40, 40]),
    }
}

/// WMO weather code -> (symbol, words)
pub fn describe(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", "Clear"),
        1..=3 => ("⛅", "Partly cloudy"),
        45 | 48 => ("🌫", "Fog"),
        51..=57 => ("🌦", "Drizzle"),
        61..=67 => ("🌧", "Rain"),
        71..=77 => ("❄", "Snow"),
        80..=82 => ("🌦", "Showers"),
        85 | 86 => ("🌨", "Snow showers"),
        95..=99 => ("⛈", "Thunderstorm"),
        _ => ("☁", "Cloudy"),
    }
}

/// "2026-12-05" -> "Sat" (Sakamoto's method)
pub fn weekday(date: &str) -> &'static str {
    const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut p = date.split('-').map(|x| x.parse::<i32>().unwrap_or(1));
    let (mut y, m, d) = (p.next().unwrap_or(2000), p.next().unwrap_or(1).clamp(1, 12), p.next().unwrap_or(1));
    if m < 3 {
        y -= 1;
    }
    NAMES[((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d).rem_euclid(7)) as usize]
}

#[cfg(test)]
mod tests {
    #[test]
    fn weekdays_and_codes() {
        assert_eq!(super::weekday("2026-12-05"), "Sat");
        assert_eq!(super::weekday("2024-02-29"), "Thu");
        assert_eq!(super::weekday("2000-01-01"), "Sat");
        assert_eq!(super::describe(63).1, "Rain");
        assert_eq!(super::describe(2).1, "Partly cloudy");
    }
}
