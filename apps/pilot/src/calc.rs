//! What the small calculators share (margins, parachute, wind, airspeed, kml, weather, robot): one answer for each check, the
//! exit codes (0 fine, 2 bad input, 3 a check FAILS, 5 something not checked), words or JSON, numbers with their units and a
//! table of numbers that is read strictly. Nothing here fills in a number that was not given.

use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Res {
    Pass,
    Fail,
    Not,
}

impl Res {
    pub fn word(self) -> &'static str {
        match self {
            Res::Pass => "PASS",
            Res::Fail => "FAIL",
            Res::Not => "Not checked",
        }
    }
}

/// One check: its name, the answer, the number and its limit and how far inside the limit it is (negative: beyond), and the words.
pub struct Check {
    pub name: String,
    pub res: Res,
    pub value: Option<f64>,
    pub limit: Option<f64>,
    pub margin: Option<f64>,
    pub unit: String,
    pub text: String,
}

impl Check {
    pub fn new(name: &str, res: Res, text: impl Into<String>) -> Check {
        Check { name: name.into(), res, value: None, limit: None, margin: None, unit: String::new(), text: text.into() }
    }

    pub fn numbers(mut self, value: f64, limit: f64, margin: f64, unit: &str) -> Check {
        self.value = Some(value);
        self.limit = Some(limit);
        self.margin = Some(margin);
        self.unit = unit.into();
        self
    }
}

/// 3 when a check FAILS (also when another is not checked), 5 when one is not checked, else 0.
pub fn exit_code(checks: &[Check]) -> i32 {
    if checks.iter().any(|c| c.res == Res::Fail) {
        3
    } else if checks.iter().any(|c| c.res == Res::Not) {
        5
    } else {
        0
    }
}

/// A number for people: 4 decimals (4 figures when it is under 0.01, so that 0.00003 m is not shown as 0), no trailing zeros, and never "-0".
pub fn num(x: f64) -> String {
    let a = x.abs();
    let places = if a > 0. && a < 0.01 { (3. - a.log10().floor()).min(12.) as usize } else { 4 };
    let s = format!("{x:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// Prints the answer and returns the exit code. `extra` is merged into the JSON object.
pub fn show(title: &str, notes: &[String], checks: &[Check], extra: Value, json_out: bool) -> i32 {
    let code = exit_code(checks);
    let notes = [notes, &crate::field::clocks()].concat();
    if json_out {
        let mut o = json!({
            "title": title,
            "result": match code { 0 => "PASS", 3 => "FAIL", _ => "Not checked" },
            "exit": code,
            "notes": notes,
            "checks": checks.iter().map(|c| json!({"name": c.name, "result": c.res.word(), "value": c.value, "limit": c.limit, "margin": c.margin, "unit": c.unit, "detail": c.text})).collect::<Vec<_>>(),
        });
        if let (Some(m), Value::Object(e)) = (o.as_object_mut(), extra) {
            m.extend(e);
        }
        println!("{o:#}");
    } else {
        println!("{title}");
        for n in &notes {
            println!("  {n}");
        }
        for c in checks {
            println!("{:<12} {}: {}", c.res.word(), c.name, c.text);
        }
    }
    code
}

/// A finite number, nothing else: no "nan", "inf", blank, or comma for a point.
pub fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// "12 kt", "12kt", "-3.5 m/s", "1e3 m": the number and the unit as written (lower case, may be empty).
pub fn quantity(s: &str) -> Result<(f64, String), String> {
    let s = s.trim();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let exp = (c == 'e' || c == 'E')
            && i > 0
            && (b[i - 1].is_ascii_digit() || b[i - 1] == '.')
            && b.get(i + 1).is_some_and(|n| n.is_ascii_digit() || ((*n == '+' || *n == '-') && b.get(i + 2).is_some_and(|m| m.is_ascii_digit())));
        if (c.is_alphabetic() || c == '°') && !exp {
            break;
        }
        i += 1;
    }
    let n: String = b[..i].iter().collect();
    let u: String = b[i..].iter().collect();
    let v = number(&n).ok_or_else(|| format!("\"{s}\" should be a number and its unit, such as 12 kt"))?;
    Ok((v, u.trim().to_lowercase()))
}

/// A quantity that must carry a unit, in metres per second.
pub fn speed(s: &str) -> Result<f64, String> {
    let (v, u) = quantity(s)?;
    let per = match u.as_str() {
        "kt" | "kts" | "kn" | "knot" | "knots" => 1852. / 3600.,
        "m/s" | "mps" => 1.,
        "mph" | "mi/h" => 0.44704,
        "km/h" | "kph" | "kmh" | "kmph" => 1. / 3.6,
        "ft/s" | "fps" => 0.3048,
        "" => return Err(format!("\"{}\" has no unit. Write kt, m/s, mph, km/h or ft/s", s.trim())),
        _ => return Err(format!("\"{}\": the unit \"{u}\" of a speed is not known. Write kt, m/s, mph, km/h or ft/s", s.trim())),
    };
    Ok(v * per)
}

/// A length in metres: m, km, ft, statute miles.
pub fn length(s: &str) -> Result<f64, String> {
    let (v, u) = quantity(s)?;
    let per = match u.as_str() {
        "m" | "meter" | "meters" => 1.,
        "km" => 1000.,
        "ft" | "feet" | "foot" => 0.3048,
        "sm" | "mi" | "mile" | "miles" | "statute mile" | "statute miles" => 1609.344,
        "" => return Err(format!("\"{}\" has no unit. Write m, km, ft or statute miles", s.trim())),
        _ => return Err(format!("\"{}\": the unit \"{u}\" of a length is not known. Write m, km, ft or statute miles", s.trim())),
    };
    Ok(v * per)
}

/// A number with one unit that must be said (or none when `want` is empty), for dB, degrees and the like.
pub fn plain(s: &str, want: &str) -> Result<f64, String> {
    let (v, u) = quantity(s)?;
    if u.is_empty() || u == want {
        Ok(v)
    } else {
        Err(format!("\"{}\": this is in {want}, not {u}", s.trim()))
    }
}

/// A table of numbers as people write them: an optional heading, comments with #, commas, semicolons or tabs.
pub struct Table {
    pub head: Option<Vec<String>>,
    pub rows: Vec<Vec<f64>>,
    /// The line of each row, counted from 1.
    pub at: Vec<usize>,
    pub comments: Vec<String>,
    /// The last line had no line end and held data: it was not used, and the file may be cut.
    pub cut: bool,
}

fn cells(line: &str, sep: char) -> Vec<String> {
    if sep == ' ' { line.split_whitespace().map(str::to_string).collect() } else { line.split(sep).map(|c| c.trim().to_string()).collect() }
}

/// Reads the table. A first line whose cells are all numbers is data, one with none is a heading, a mix is refused; a row
/// with another number of cells than the first (a decimal comma) refuses the file; a blank cell is refused, not read as 0.
pub fn table(text: &str) -> Result<Table, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut pieces: Vec<&str> = text.split('\n').collect();
    // The text after the last line end: empty when the file ends with one.
    let tail = pieces.pop().unwrap_or("");
    let mut cut = false;
    let mut lines: Vec<(usize, &str)> = pieces.iter().enumerate().map(|(i, l)| (i + 1, l.trim_end_matches('\r'))).collect();
    if !tail.trim().is_empty() && !tail.trim_start().starts_with('#') {
        cut = true;
    } else if tail.trim_start().starts_with('#') {
        lines.push((pieces.len() + 1, tail));
    }
    let mut comments = vec![];
    let mut data: Vec<(usize, &str)> = vec![];
    for (n, l) in lines {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            comments.push(c.trim().to_string());
        } else {
            data.push((n, t));
        }
    }
    let Some(&(_, first)) = data.first() else {
        return Err(if cut { "the file has no complete line: it ends with no line end, so its only line may be cut".into() } else { "the file has no rows".into() });
    };
    let sep = if first.contains(',') { ',' } else if first.contains(';') { ';' } else if first.contains('\t') { '\t' } else { ' ' };
    let width = cells(first, sep).len();
    let mut head = None;
    let mut rows = vec![];
    let mut at = vec![];
    for (k, &(n, l)) in data.iter().enumerate() {
        let c = cells(l, sep);
        if c.len() != width {
            return Err(format!("line {n} has {} cells and the first line has {width} (a decimal comma, or a cut line?)", c.len()));
        }
        let nums: Vec<Option<f64>> = c.iter().map(|x| number(x)).collect();
        if k == 0 {
            let good = nums.iter().filter(|x| x.is_some()).count();
            if good == 0 {
                head = Some(c);
                continue;
            }
        }
        if let Some(bad) = nums.iter().position(|x| x.is_none()) {
            let what = if c[bad].is_empty() { "is blank (a blank is not 0)".to_string() } else { format!("\"{}\" is not a number", c[bad]) };
            return Err(format!("line {n}: cell {} {what}", bad + 1));
        }
        rows.push(nums.into_iter().flatten().collect());
        at.push(n);
    }
    Ok(Table { head, rows, at, comments, cut })
}
