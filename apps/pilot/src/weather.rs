//! `pilot weather LIMITS.txt --wind 12 kt --gust 18 kt --ceiling 1500 ft --visibility 5 sm ...` (row 44): the weather held
//! against written limits.
//!
//! The limits file has one limit on a line: `Wind <= 15 kt`, `Gust max 20 kt`, `Ceiling >= 1000 ft`, `Visibility min: 3 statute
//! miles`, `Crosswind <= 10 kt`, `Age <= 60 min` (":" and "=" and the words max and min stand in for the signs; a wind, gust,
//! crosswind or age limit is a maximum, a ceiling or visibility limit a minimum). The values come from flags or a values file
//! (`Wind: 12 kt`, `Wind direction: 270`, `Runway: 31`, `Time: 2026-12-22T09:00Z`), never from a default: a value that is not
//! given is Not checked, and never 0 or "no limit". Every value carries its unit. The crosswind is the component of the wind
//! (and of the gust, when given; the larger counts) across the runway: speed x sin(wind direction - runway heading). The
//! wind direction is where the wind blows FROM and must be in the same reference as the runway heading (Pilot does not
//! convert true and magnetic here). The runway heading is its number x 10 (31 is 310), or 3 digits of degrees.

use std::collections::BTreeMap;

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot weather LIMITS.txt [--values FILE] [--wind 12 kt] [--gust 18 kt] [--ceiling 1500 ft] [--visibility 5 sm]
                     [--wind-direction 270] [--runway 31] [--time 2026-12-22T09:00Z] [--now 2026-12-22T09:30Z] [--json]
  LIMITS.txt: one limit a line: Wind <= 15 kt, Gust <= 20 kt, Ceiling >= 1000 ft, Visibility >= 3 statute miles,
  Crosswind <= 10 kt, Age <= 60 min. Units: speeds kt, m/s, mph; heights ft, m; visibility m, km, sm (statute miles), ft.
  A value that is not given is Not checked, never 0. The crosswind is only found when the runway and the wind direction
  (FROM, in the same reference as the runway) are given; a gust is needed with it (write 0 if none was reported). The time of the
  observation is shown (UTC, ending in Z); an Age limit needs it and compares with --now (default the clock of this computer).
  The values file has lines like Wind: 12 kt, Wind direction: 270, Runway: 31, Time: 2026-12-22T09:00Z.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Max,
    Min,
}

struct Limit {
    name: String,
    op: Op,
    /// In SI (m/s, m, seconds) and the unit it was written in, with how many SI units make one of it.
    si: f64,
    unit: String,
    per: f64,
}

fn per_unit(name: &str, unit: &str) -> Result<f64, String> {
    match name {
        "wind" | "gust" | "crosswind" => calc::speed(&format!("1 {unit}")),
        "ceiling" | "visibility" => calc::length(&format!("1 {unit}")),
        _ => match unit {
            "s" | "sec" | "second" | "seconds" => Ok(1.),
            "min" | "mins" | "minute" | "minutes" => Ok(60.),
            "h" | "hr" | "hour" | "hours" => Ok(3600.),
            "" => Err("an age needs a unit: s, min or h".into()),
            _ => Err(format!("the unit \"{unit}\" of an age is not known: s, min or h")),
        },
    }
}

fn split_line(line: &str) -> Result<Limit, String> {
    let l = line.trim().to_lowercase();
    let sym = if l.contains("<=") { Some(Op::Max) } else if l.contains(">=") { Some(Op::Min) } else { None };
    let cleaned = l.replace("<=", " ").replace(">=", " ").replace([':', '='], " ");
    let toks: Vec<&str> = cleaned.split_whitespace().collect();
    let at = toks.iter().position(|t| t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))).ok_or_else(|| format!("\"{}\": no number in this limit", line.trim()))?;
    let words: Vec<&str> = toks[..at].iter().copied().filter(|t| *t != "max" && *t != "min").collect();
    let word = match (toks[..at].contains(&"max"), toks[..at].contains(&"min")) {
        (true, false) => Some(Op::Max),
        (false, true) => Some(Op::Min),
        (false, false) => None,
        _ => return Err(format!("\"{}\": both max and min", line.trim())),
    };
    let op = match (sym, word) {
        (Some(a), Some(b)) if a != b => return Err(format!("\"{}\": the sign and the word max or min say different things", line.trim())),
        (Some(a), _) | (None, Some(a)) => a,
        (None, None) => return Err(format!("\"{}\": say <= or max (a most), >= or min (a least)", line.trim())),
    };
    let name = words.join(" ");
    let want = match name.as_str() {
        "wind" | "gust" | "crosswind" | "age" => Op::Max,
        "ceiling" | "visibility" => Op::Min,
        _ => return Err(format!("\"{}\": \"{name}\" is not a limit of weather. It takes wind, gust, ceiling, visibility, crosswind and age", line.trim())),
    };
    if op != want {
        return Err(format!("\"{}\": a limit of {name} is a {}", line.trim(), if want == Op::Max { "most (<=)" } else { "least (>=)" }));
    }
    let (v, unit) = calc::quantity(&toks[at..].join(" "))?;
    if v < 0. {
        return Err(format!("\"{}\": a limit is not below 0", line.trim()));
    }
    let per = per_unit(&name, &unit).map_err(|e| format!("\"{}\": {e}", line.trim()))?;
    Ok(Limit { name, op, si: v * per, unit, per })
}

/// Splits "Wind direction: 270" or "Wind 12 kt" into the key and the rest; the key ends at ":" or "=" or at the first word that begins like a number.
fn key_value(line: &str) -> Option<(String, String)> {
    let mut key_end = line.len();
    let mut start = 0;
    for (i, c) in line.char_indices() {
        if c == ':' || c == '=' {
            key_end = i;
            break;
        }
        if c.is_whitespace() {
            start = i + 1;
        } else if i == start && start > 0 && (c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) {
            key_end = start;
            break;
        }
    }
    let key = line[..key_end].trim().to_lowercase();
    let val = line[key_end..].trim().trim_start_matches([':', '=']).trim().to_string();
    if key.is_empty() { None } else { Some((key, val)) }
}

fn clock(s: &str) -> Result<chrono::NaiveDateTime, String> {
    let t = s.trim();
    let body = t.strip_suffix('Z').or_else(|| t.strip_suffix('z')).ok_or_else(|| format!("time \"{t}\": end it with Z, for UTC (2026-12-22T09:00Z)"))?;
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(d) = chrono::NaiveDateTime::parse_from_str(body.trim(), f) {
            return Ok(d);
        }
    }
    Err(format!("time \"{t}\" should look like 2026-12-22T09:00Z"))
}

fn runway(s: &str) -> Result<f64, String> {
    let d: String = s.trim().trim_end_matches(|c: char| matches!(c.to_ascii_uppercase(), 'L' | 'R' | 'C')).trim().to_string();
    let n = calc::number(&d).filter(|n| n.fract() == 0.).ok_or_else(|| format!("runway \"{s}\": a number like 31, 09L or 310"))?;
    // One or two digits are the runway number (31 is 310 degrees), three are degrees.
    if d.len() == 3 && (1. ..=360.).contains(&n) {
        Ok(n)
    } else if d.len() <= 2 && (1. ..=36.).contains(&n) {
        Ok(n * 10.)
    } else {
        Err(format!("runway \"{s}\": a number like 31, 09L or 310"))
    }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let w = judge(args)?;
    Ok(calc::show("Weather against limits", &w.notes, &w.checks, w.out, w.json))
}

/// The weather held against the limits, not yet printed (also used by `pilot gonogo`).
pub(crate) struct Judged {
    pub(crate) notes: Vec<String>,
    pub(crate) checks: Vec<Check>,
    out: serde_json::Value,
    json: bool,
    /// The names of the limits that the file has, in small letters.
    pub(crate) limits: Vec<String>,
}

pub(crate) fn judge(args: &[String]) -> Result<Judged, String> {
    let (mut file, mut values_file, mut json) = (None, None, false);
    let mut v: BTreeMap<String, String> = BTreeMap::new();
    let mut now = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        let key = match a.as_str() {
            "--json" => {
                json = true;
                continue;
            }
            "--values" => {
                values_file = Some(val()?.clone());
                continue;
            }
            "--now" => {
                now = Some(clock(val()?)?);
                continue;
            }
            "--wind" | "--gust" | "--ceiling" | "--visibility" | "--runway" | "--time" => &a[2..],
            "--wind-direction" => "wind direction",
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ if file.is_some() => return Err("want one limits file".into()),
            _ => {
                file = Some(a.clone());
                continue;
            }
        };
        let x = val()?.clone();
        if v.insert(key.to_string(), x).is_some() {
            return Err(format!("{key} is given twice"));
        }
    }
    let file = file.ok_or("weather needs a limits file")?;
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    // "3 miles" cut to "3 m" is another limit: a file whose last line has no line end passes nothing.
    let cut_file = |f: &str, t: &str| (!t.is_empty() && !t.ends_with('\n') && !t.lines().last().is_some_and(|l| l.trim().is_empty() || l.trim().starts_with('#'))).then(|| f.to_string());
    let mut cut = cut_file(&file, &text);
    let mut limits: Vec<Limit> = vec![];
    for (n, l) in text.lines().enumerate() {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let lim = split_line(t).map_err(|e| format!("{file}: line {}: {e}", n + 1))?;
        if limits.iter().any(|x| x.name == lim.name) {
            return Err(format!("{file}: line {}: the limit of {} is written twice", n + 1, lim.name));
        }
        limits.push(lim);
    }
    if limits.is_empty() {
        return Err(format!("{file}: no limits in it"));
    }
    if let Some(f) = values_file {
        let t = quarter_report::read_text(&f, crate::LARGEST_FILE).map_err(|e| format!("{f}: {e}"))?;
        cut = cut.or(cut_file(&f, &t));
        for (n, l) in t.lines().enumerate() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let (k, x) = key_value(l).ok_or_else(|| format!("{f}: line {}: a name and a value, like Wind: 12 kt", n + 1))?;
            let k = match k.as_str() {
                "wind" | "gust" | "ceiling" | "visibility" | "runway" | "time" | "wind direction" => k,
                "wind dir" | "wind from" | "direction" => "wind direction".into(),
                _ => return Err(format!("{f}: line {}: \"{k}\" is not a value of weather: wind, gust, ceiling, visibility, wind direction, runway, time", n + 1)),
            };
            if x.is_empty() {
                return Err(format!("{f}: line {}: {k} has no value (a blank is not 0)", n + 1));
            }
            if v.insert(k.clone(), x).is_some() {
                return Err(format!("{f}: line {}: {k} is given twice (also by a flag or an earlier line)", n + 1));
            }
        }
    }
    for k in ["wind", "gust"] {
        if let Some(x) = v.get(k) {
            if calc::speed(x)? < 0. {
                return Err(format!("{k} is 0 or more"));
            }
        }
    }
    for k in ["ceiling", "visibility"] {
        if let Some(x) = v.get(k) {
            if calc::length(x)? < 0. {
                return Err(format!("{k} is 0 or more"));
            }
        }
    }
    let seen = match v.get("time") {
        Some(t) => Some(clock(t)?),
        None => None,
    };
    let now_used = now.unwrap_or_else(|| chrono::Utc::now().naive_utc());
    let mut notes = vec![match seen {
        Some(t) => format!("observation time: {}Z (UTC)", t.format("%Y-%m-%d %H:%M:%S")),
        None => "observation time: not given".to_string(),
    }];
    notes.push("a value that is not given is not checked, and is never 0 or \"no limit\"".into());
    let dir = match v.get("wind direction") {
        Some(d) if ["variable", "vrb"].contains(&d.trim().to_lowercase().as_str()) => Some(None),
        Some(d) => {
            let (x, u) = calc::quantity(d)?;
            if !(u.is_empty() || u == "°" || u == "deg" || u == "degrees") || !(0. ..=360.).contains(&x) {
                return Err(format!("wind direction \"{d}\": degrees from 0 to 360, where the wind blows FROM"));
            }
            Some(Some(x))
        }
        None => None,
    };
    let rwy = match v.get("runway") {
        Some(r) => Some(runway(r)?),
        None => None,
    };
    if rwy.is_some() && limits.iter().any(|l| l.name == "crosswind") {
        notes.push("a runway number is magnetic; the wind of a written report (METAR) is true. Give both the same way: nothing is converted here".into());
    }
    let mut checks = vec![];
    for lim in &limits {
        let name = lim.name.as_str();
        let title = format!("{}{}", &name[..1].to_uppercase(), &name[1..]);
        let shown = format!("{} {}", num(lim.si / lim.per), lim.unit);
        // The value in SI, or why there is none.
        let got: Result<f64, String> = match name {
            "wind" | "gust" => match v.get(name) {
                // A wind that blows steadily above the gust limit is above it too.
                Some(x) => calc::speed(x).and_then(|g| if name == "gust" { Ok(v.get("wind").map_or(Ok(0.), |w| calc::speed(w))?.max(g)) } else { Ok(g) }),
                None if name == "gust" => Err("no gust value given (write --gust 0 kt when none was reported: a blank is not 0)".into()),
                None => Err("no wind value given".into()),
            },
            "ceiling" | "visibility" => match v.get(name) {
                Some(x) => calc::length(x),
                None => Err(format!("no {name} value given (a blank is not \"no limit\": when there is none, give a value above your limit)")),
            },
            "age" => match (seen, v.get("time")) {
                (Some(t), _) => {
                    let age = (now_used - t).num_seconds() as f64;
                    if age < 0. { Err(format!("the observation time is after now ({}Z)", now_used.format("%Y-%m-%d %H:%M:%S"))) } else { Ok(age) }
                }
                (None, _) => Err("no observation time given (--time 2026-12-22T09:00Z)".into()),
            },
            _ => {
                // Crosswind.
                let mut missing = vec![];
                if rwy.is_none() {
                    missing.push("runway");
                }
                if dir.is_none() {
                    missing.push("wind direction");
                }
                if !v.contains_key("wind") {
                    missing.push("wind");
                }
                if !v.contains_key("gust") {
                    missing.push("gust (0 if none)");
                }
                if !missing.is_empty() {
                    Err(format!("a crosswind needs the {}", missing.join(", ")))
                } else if dir == Some(None) {
                    Err("the wind direction is variable, so the crosswind cannot be found".into())
                } else {
                    let (d, r) = (dir.flatten().unwrap_or(0.), rwy.unwrap_or(0.));
                    let s = (d - r).to_radians().sin().abs();
                    let (w, g) = (calc::speed(&v["wind"])?, calc::speed(&v["gust"])?);
                    Ok(w.max(g) * s)
                }
            }
        };
        match got {
            Err(why) => checks.push(Check::new(&title, Res::Not, why)),
            Ok(x) => {
                let ok = match lim.op {
                    Op::Max => x <= lim.si + 1e-9 * lim.si.abs().max(1e-3),
                    Op::Min => x >= lim.si - 1e-9 * lim.si.abs().max(1e-3),
                };
                let (val, limv) = (x / lim.per, lim.si / lim.per);
                let margin = if lim.op == Op::Max { limv - val } else { val - limv };
                let how = if lim.op == Op::Max { "at most" } else { "at least" };
                let extra = if name == "crosswind" { format!(" (worst of wind and gust across runway {} with the wind from {})", num(rwy.unwrap_or(0.)), num(dir.flatten().unwrap_or(0.))) } else { String::new() };
                if let Some(f) = cut.as_ref().filter(|_| ok) {
                    checks.push(Check::new(&title, Res::Not, format!("{f} ends with no line end, so its last line may be cut and nothing passes. As it stands: {} {}{extra}, limit {how} {shown}", num(val), lim.unit)));
                    continue;
                }
                checks.push(Check::new(&title, if ok { Res::Pass } else { Res::Fail }, format!("{} {}{extra}, limit {how} {shown}, {} {} {}", num(val), lim.unit, num(margin.abs()), lim.unit, if ok { "to spare" } else { "beyond" })).numbers(val, limv, margin, &lim.unit));
            }
        }
    }
    let out = serde_json::json!({"file": file, "observation_time": seen.map(|t| format!("{}Z", t.format("%Y-%m-%dT%H:%M:%S"))), "now": format!("{}Z", now_used.format("%Y-%m-%dT%H:%M:%S"))});
    let limits = limits.iter().map(|l| l.name.clone()).collect();
    Ok(Judged { notes, checks, out, json, limits })
}
