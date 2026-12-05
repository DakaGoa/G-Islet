//! Quick maths and unit conversion for the Tools page: "2*(3+4)^2", "sqrt 2", "10 km to mi", "72 f in c".

pub fn eval(input: &str) -> Result<String, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(String::new());
    }
    if let Some(r) = convert(s) {
        return r;
    }
    let mut p = Parser { s: s.as_bytes(), i: 0 };
    let v = p.expr()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("Did not understand \"{}\"", &s[p.i..]));
    }
    if !v.is_finite() {
        return Err("Not a number".into());
    }
    Ok(fmt(v))
}

/// Up to 10 significant digits, no trailing zeros.
pub fn fmt(v: f64) -> String {
    if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-6) {
        return format!("{v:.6e}");
    }
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            return true;
        }
        false
    }
    // expr = term (('+'|'-') term)*
    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        loop {
            if self.eat(b'+') {
                v += self.term()?;
            } else if self.eat(b'-') {
                v -= self.term()?;
            } else {
                return Ok(v);
            }
        }
    }
    // term = unary (('*'|'/'|'%'|'x') unary)*
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat(b'*') || self.eat(b'x') {
                v *= self.unary()?;
            } else if self.eat(b'/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return Err("Can't divide by zero".into());
                }
                v /= d;
            } else if self.eat(b'%') {
                v %= self.unary()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn unary(&mut self) -> Result<f64, String> {
        if self.eat(b'-') {
            return Ok(-self.unary()?);
        }
        if self.eat(b'+') {
            return self.unary();
        }
        self.power()
    }
    // power = atom ('^' unary)?   (right-associative)
    fn power(&mut self) -> Result<f64, String> {
        let b = self.atom()?;
        if self.eat(b'^') {
            return Ok(b.powf(self.unary()?));
        }
        Ok(b)
    }
    fn atom(&mut self) -> Result<f64, String> {
        self.ws();
        if self.eat(b'(') {
            let v = self.expr()?;
            if !self.eat(b')') {
                return Err("Missing )".into());
            }
            return Ok(v);
        }
        let start = self.i;
        if self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                self.i += 1;
            }
            let t = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
            return t.parse().map_err(|_| format!("Bad number {t}"));
        }
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let name = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("").to_lowercase();
        let f: fn(f64) -> f64 = match name.as_str() {
            "pi" => return Ok(std::f64::consts::PI),
            "e" => return Ok(std::f64::consts::E),
            "sqrt" => f64::sqrt,
            "abs" => f64::abs,
            "ln" => f64::ln,
            "log" => f64::log10,
            "sin" => |x: f64| x.to_radians().sin(),
            "cos" => |x: f64| x.to_radians().cos(),
            "tan" => |x: f64| x.to_radians().tan(),
            "round" => f64::round,
            "" => return Err("Expected a number".into()),
            other => return Err(format!("Unknown word \"{other}\"")),
        };
        Ok(f(self.unary()?))
    }
}

// ---------- units ----------

/// (names, kind, how many base units one of these is)
const UNITS: &[(&[&str], &str, f64)] = &[
    (&["mm"], "len", 0.001),
    (&["cm"], "len", 0.01),
    (&["m", "meter", "meters", "metre", "metres"], "len", 1.0),
    (&["km"], "len", 1000.0),
    (&["in", "inch", "inches"], "len", 0.0254),
    (&["ft", "foot", "feet"], "len", 0.3048),
    (&["yd", "yard", "yards"], "len", 0.9144),
    (&["mi", "mile", "miles"], "len", 1609.344),
    (&["g", "gram", "grams"], "mass", 0.001),
    (&["kg", "kilo", "kilos"], "mass", 1.0),
    (&["t", "tonne", "tonnes"], "mass", 1000.0),
    (&["oz", "ounce", "ounces"], "mass", 0.028_349_523_125),
    (&["lb", "lbs", "pound", "pounds"], "mass", 0.453_592_37),
    (&["ml"], "vol", 0.001),
    (&["l", "liter", "liters", "litre", "litres"], "vol", 1.0),
    (&["gal", "gallon", "gallons"], "vol", 3.785_411_784),
    (&["cup", "cups"], "vol", 0.236_588_236_5),
    (&["kmh", "kph", "km/h"], "speed", 1.0 / 3.6),
    (&["mph"], "speed", 0.447_04),
    (&["m/s", "ms"], "speed", 1.0),
    (&["kn", "knot", "knots"], "speed", 0.514_444),
    (&["b", "byte", "bytes"], "data", 1.0),
    (&["kb"], "data", 1e3),
    (&["mb"], "data", 1e6),
    (&["gb"], "data", 1e9),
    (&["tb"], "data", 1e12),
    (&["kib"], "data", 1024.0),
    (&["mib"], "data", 1_048_576.0),
    (&["gib"], "data", 1_073_741_824.0),
    (&["s", "sec", "secs", "second", "seconds"], "time", 1.0),
    (&["min", "mins", "minute", "minutes"], "time", 60.0),
    (&["h", "hr", "hrs", "hour", "hours"], "time", 3600.0),
    (&["day", "days"], "time", 86400.0),
    (&["week", "weeks"], "time", 604_800.0),
];

fn unit(name: &str) -> Option<(&'static str, f64)> {
    let n = name.to_lowercase();
    UNITS.iter().find(|u| u.0.contains(&n.as_str())).map(|u| (u.1, u.2))
}

fn temp(name: &str) -> Option<char> {
    match name.to_lowercase().trim_start_matches('°') {
        "c" | "celsius" => Some('c'),
        "f" | "fahrenheit" => Some('f'),
        "k" | "kelvin" => Some('k'),
        _ => None,
    }
}

/// "<number expr> <unit> to|in <unit>"
fn convert(s: &str) -> Option<Result<String, String>> {
    let lower = s.to_lowercase();
    let (left, to) = lower.split_once(" to ").or_else(|| lower.split_once(" in "))?;
    let to = to.trim();
    let left = left.trim();
    // "10 km", "10km", "(2+3) mi": the unit is the trailing run of letters.
    let from_start = left.char_indices().rev().take_while(|(_, c)| c.is_alphabetic() || *c == '/' || *c == '°').last()?.0;
    let (num, from) = (left[..from_start].trim(), &left[from_start..]);
    let v = match eval(num) {
        Ok(v) => v.parse::<f64>().ok()?,
        Err(_) => return None,
    };
    if let (Some(a), Some(b)) = (temp(from), temp(to)) {
        let c = match a {
            'c' => v,
            'f' => (v - 32.0) * 5.0 / 9.0,
            _ => v - 273.15,
        };
        let r = match b {
            'c' => c,
            'f' => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        };
        return Some(Ok(format!("{} °{}", fmt((r * 100.0).round() / 100.0), b.to_ascii_uppercase())));
    }
    let (ka, fa) = unit(from)?;
    let Some((kb, fb)) = unit(to) else { return Some(Err(format!("Unknown unit \"{to}\""))) };
    if ka != kb {
        return Some(Err(format!("Can't turn {from} into {to}")));
    }
    Some(Ok(format!("{} {to}", fmt(v * fa / fb))))
}

#[cfg(test)]
mod tests {
    use super::eval;

    #[test]
    fn maths() {
        assert_eq!(eval("2*(3+4)^2").unwrap(), "98");
        assert_eq!(eval("-2^2").unwrap(), "-4");
        assert_eq!(eval("2^3^2").unwrap(), "512");
        assert_eq!(eval("10 / 4").unwrap(), "2.5");
        assert_eq!(eval("sqrt 16 + 1").unwrap(), "5");
        assert_eq!(eval("0.1+0.2").unwrap(), "0.3");
        assert!(eval("1/0").is_err());
        assert!(eval("2 +").is_err());
        assert!(eval("hello").is_err());
    }

    #[test]
    fn units() {
        assert_eq!(eval("10 km to mi").unwrap(), "6.2137119224 mi");
        assert_eq!(eval("212 f in c").unwrap(), "100 °C");
        assert_eq!(eval("1 gib to mb").unwrap(), "1073.741824 mb");
        assert_eq!(eval("2 lb to kg").unwrap(), "0.90718474 kg");
        assert!(eval("3 kg to km").is_err());
    }
}
