//! Prayer times, worked out here from the sun's position (standard approximate solar formulas,
//! accurate to about a minute). No library and no network needed.

use crate::cal::Date;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize, Default)]
pub enum Method {
    #[default]
    Mwl,
    Isna,
    Egypt,
    Makkah,
    Karachi,
}

impl Method {
    pub const ALL: [Method; 5] = [Method::Mwl, Method::Isna, Method::Egypt, Method::Makkah, Method::Karachi];

    pub fn name(self) -> &'static str {
        match self {
            Method::Mwl => "Muslim World League",
            Method::Isna => "ISNA (North America)",
            Method::Egypt => "Egyptian Authority",
            Method::Makkah => "Umm al-Qura, Makkah",
            Method::Karachi => "Karachi",
        }
    }

    /// (Fajr angle, Isha angle, or minutes after Maghrib for Isha)
    fn angles(self) -> (f64, Isha) {
        match self {
            Method::Mwl => (18.0, Isha::Angle(17.0)),
            Method::Isna => (15.0, Isha::Angle(15.0)),
            Method::Egypt => (19.5, Isha::Angle(17.5)),
            Method::Makkah => (18.5, Isha::Minutes(90.0)),
            Method::Karachi => (18.0, Isha::Angle(18.0)),
        }
    }
}

enum Isha {
    Angle(f64),
    Minutes(f64),
}

pub const NAMES: [&str; 6] = ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"];

/// Local clock times in hours (e.g. 13.5 = 13:30). None where the sun never reaches the angle
/// (far north in summer).
pub fn times(date: Date, lat: f64, lon: f64, utc_offset_h: f64, method: Method, hanafi: bool) -> [Option<f64>; 6] {
    let (sin, cos, tan) = (|d: f64| d.to_radians().sin(), |d: f64| d.to_radians().cos(), |d: f64| d.to_radians().tan());
    // Days from J2000, at local noon.
    let d = crate::cal::day_number(date) as f64 + 2_440_587.5 - 2_451_545.0 + 0.5 - lon / 360.0;
    let g = (357.529 + 0.985_600_28 * d).rem_euclid(360.0);
    let q = (280.459 + 0.985_647_36 * d).rem_euclid(360.0);
    let l = (q + 1.915 * sin(g) + 0.020 * sin(2.0 * g)).rem_euclid(360.0);
    let e = 23.439 - 0.000_000_36 * d;
    let ra = (cos(e) * sin(l)).atan2(cos(l)).to_degrees().rem_euclid(360.0) / 15.0;
    let decl = (sin(e) * sin(l)).asin().to_degrees();
    let mut eqt = q / 15.0 - ra;
    eqt -= 24.0 * (eqt / 24.0).round();
    let noon = 12.0 + utc_offset_h - lon / 15.0 - eqt;

    // Hours between noon and the moment the sun is `angle` degrees below the horizon.
    let span = |angle: f64| -> Option<f64> {
        let c = (-sin(angle) - sin(lat) * sin(decl)) / (cos(lat) * cos(decl));
        (-1.0..=1.0).contains(&c).then(|| c.acos().to_degrees() / 15.0)
    };
    let asr = {
        let factor = if hanafi { 2.0 } else { 1.0 };
        let alt = (1.0 / (factor + tan((lat - decl).abs()))).atan().to_degrees(); // sun altitude at Asr
        let c = (sin(alt) - sin(lat) * sin(decl)) / (cos(lat) * cos(decl));
        (-1.0..=1.0).contains(&c).then(|| noon + c.acos().to_degrees() / 15.0)
    };
    let (fajr, isha) = method.angles();
    let sunset = span(0.833).map(|t| noon + t);
    let isha = match isha {
        Isha::Angle(a) => span(a).map(|t| noon + t),
        Isha::Minutes(m) => sunset.map(|s| s + m / 60.0),
    };
    [span(fajr).map(|t| noon - t), span(0.833).map(|t| noon - t), Some(noon + 1.0 / 60.0), asr, sunset, isha]
}

/// 13.51 -> "13:31"
pub fn clock(h: Option<f64>) -> String {
    match h {
        Some(h) => {
            let m = (h.rem_euclid(24.0) * 60.0).round() as u32 % 1440;
            format!("{:02}:{:02}", m / 60, m % 60)
        }
        None => "—".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equator_equinox_is_sane() {
        // On the equator at the March equinox the day is ~12 h and noon is ~12:07 (equation of time).
        let t = times((2026, 3, 20), 0.0, 0.0, 0.0, Method::Mwl, false);
        let all: Vec<f64> = t.iter().map(|x| x.unwrap()).collect();
        assert!(all.windows(2).all(|w| w[0] < w[1]), "times in order: {all:?}");
        assert!((all[2] - 12.14).abs() < 0.1, "noon {}", all[2]);
        assert!((all[4] - all[1] - 12.1).abs() < 0.15, "day length {}", all[4] - all[1]);
        assert_eq!(clock(Some(13.5)), "13:30");
    }

    #[test]
    fn far_north_summer_has_no_isha_by_angle() {
        let t = times((2026, 6, 21), 64.0, 10.0, 2.0, Method::Mwl, false);
        assert!(t[5].is_none() && t[0].is_none());
        assert!(t[1].is_some() && t[4].is_some());
    }
}
