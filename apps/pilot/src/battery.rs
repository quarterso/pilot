//! `pilot battery MISSION.txt --capacity 5000 mAh --reserve 20 %` (row 108): does a mission fit the battery, with a reserve that
//! the person types. The consumption of each phase is typed, or is the mean of a column of the person's own log.
//!
//! ```text
//! # mission.txt (made up). One line for each phase: its name, how long it lasts, and what it draws.
//! Phase: takeoff | 30 s | 40 A
//! Phase: cruise  | 12 min | log flight.csv | current (A) | 60 s to 400 s
//! Phase: landing | 45 s | 150 W
//! ```
//! A phase draws a current (A, mA) or a power (W, kW). From a log it is the time-weighted mean (trapezoid rule) of the column over
//! the span written (the whole log when no span is written, said in the output), and that mean is taken for the whole duration of
//! the phase. The column's unit is in its heading, in the log, or after a comma in the file ("current, A"); never guessed. A log
//! named in the file is found beside the mission file.
//! The battery is --capacity (Ah, mAh, Wh, kWh) and --reserve, which is typed and always needed: a percent of the capacity, or an
//! amount in the unit of the capacity. The mission needs what its phases add up to (current times time, or power times time);
//! it fits when that is at most the capacity less the reserve (exactly equal fits). A phase in current against a capacity in
//! energy, or a power against a charge, needs --voltage, one nominal voltage that is typed (a real battery's voltage falls while
//! it is used, so this is only a rough change of unit; said in the output). It is not used otherwise, and then it is said.
//! The capacity is taken as typed: Pilot makes no correction for a high discharge current, cold, an old battery or a voltage
//! that sags. Weather, wind, and a landing that must be repeated are not modelled; the consumption is what is typed or logged.
//! A mean from a log that is 0 or negative is refused: many loggers write a draw with a minus sign, and it would seem to fill the battery.
//! A phase from a log with a gap of more than three usual steps in its span, fewer than 3 samples there, or a log that may be cut,
//! makes a PASS Not checked; a mission that does not fit with the phases as read stays FAIL.

use std::path::Path;

use crate::calc::{self, num};
use crate::field::{self, Args, Dim, Q};
use serde_json::json;

pub const HELP: &str = "pilot battery MISSION.txt --capacity 5000 mAh --reserve 20 % [--voltage 22.2 V] [--json]
  MISSION.txt: lines `Phase: NAME | 30 s | 40 A` (a typed current or power) or `Phase: NAME | 12 min | log FILE | COLUMN [| 60 s to 400 s]` (the mean of a column of your own log over a span, in seconds from the start of the log as in the window; a table keeps its own time). The mission fits when the charge or energy of the phases is at most the capacity less the reserve you type (a percent or an amount). --voltage is needed to change between current and power, one nominal voltage. No correction for discharge rate, cold or age is made.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

enum Source {
    Typed(Q),
    Log { file: String, column: String, span: Option<(f64, f64)> },
}

struct Phase {
    name: String,
    seconds: f64,
    duration_text: String,
    source: Source,
}

fn read(text: &str) -> Result<Vec<Phase>, String> {
    let mut out: Vec<Phase> = vec![];
    for (i, raw) in text.lines().enumerate() {
        let at = |m: String| format!("line {}: {m}", i + 1);
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(at(format!("cannot read \"{line}\". A line is: Phase: NAME | 30 s | 40 A"))) };
        if !key.trim().eq_ignore_ascii_case("phase") {
            return Err(at(format!("\"{}\" is not known. Only Phase lines are read", key.trim())));
        }
        let f: Vec<&str> = rest.split('|').map(str::trim).collect();
        if f.len() < 3 || f.iter().any(|x| x.is_empty()) {
            return Err(at("a phase is written as: Phase: NAME | 30 s | 40 A, or Phase: NAME | 12 min | log FILE | COLUMN | 60 s to 400 s".into()));
        }
        if out.iter().any(|p| p.name.eq_ignore_ascii_case(f[0])) {
            return Err(at(format!("the phase \"{}\" is written twice", f[0])));
        }
        let d = field::qty(f[1], &[Dim::Time], "the duration").map_err(&at)?;
        if !(d.si > 0.) {
            return Err(at(format!("the duration of {} must be above 0", f[0])));
        }
        let third = f[2];
        let is_log = third.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("log")) && third[3..].starts_with(char::is_whitespace);
        let source = if is_log {
            if f.len() < 4 || f.len() > 5 {
                return Err(at("a phase from a log is: Phase: NAME | 12 min | log FILE | COLUMN, and a span may follow: | 60 s to 400 s".into()));
            }
            let span = match f.get(4) {
                None => None,
                Some(s) => {
                    let (x, y) = s.split_once(" to ").ok_or_else(|| at(format!("\"{s}\": a span is written as 60 s to 400 s")))?;
                    let y = field::qty(y, &[Dim::Time], "the span").map_err(&at)?;
                    // A first time with no unit takes the unit of the second.
                    let x = if calc::number(x).is_some() { format!("{} {}", x.trim(), y.unit) } else { x.to_string() };
                    let x = field::qty(&x, &[Dim::Time], "the span").map_err(&at)?;
                    if x.si >= y.si {
                        return Err(at("the span ends before it begins".into()));
                    }
                    Some((x.si, y.si))
                }
            };
            Source::Log { file: third[3..].trim().to_string(), column: f[3].to_string(), span }
        } else {
            if f.len() != 3 {
                return Err(at("too many fields: a typed phase is Phase: NAME | 30 s | 40 A".into()));
            }
            let c = field::qty(third, &[Dim::Current, Dim::Power], "the consumption").map_err(&at)?;
            if !(c.si > 0.) {
                return Err(at(format!("the consumption of {} must be above 0", f[0])));
            }
            Source::Typed(c)
        };
        out.push(Phase { name: f[0].to_string(), seconds: d.si, duration_text: d.show(d.si), source });
    }
    if out.is_empty() {
        return Err("it has no phase. Write a line such as: Phase: takeoff | 30 s | 40 A".into());
    }
    Ok(out)
}

/// The mean of a column over a span, with the doubts about it.
fn from_log(dir: &Path, file: &str, column: &str, span: Option<(f64, f64)>) -> Result<(f64, Dim, String, Vec<String>), String> {
    let path = quarter_engine::reach::beside(dir, file);
    let log = field::open(&path.display().to_string(), None)?;
    // "current, A": the unit after a comma, when the whole text is not a name.
    let (name, said) = match field::find(&log, column) {
        Ok(_) => (column.to_string(), None),
        Err(e) => match column.rsplit_once(',') {
            Some((n, u)) if !n.trim().is_empty() => (n.trim().to_string(), Some(u.trim().to_string())),
            _ => return Err(format!("{file}: {e}")),
        },
    };
    let (key, s) = field::find(&log, &name).map_err(|e| format!("{file}: {e}"))?;
    field::sound(key, s)?;
    let u = field::signal_unit(&log, key, said.as_deref())?;
    let Some(dim) = u.dim.filter(|d| matches!(d, Dim::Current | Dim::Power)) else {
        return Err(format!("{file}: \"{key}\" is in {}, which is not a current (A, mA) or a power (W, kW)", u.text));
    };
    let (a, b) = span.unwrap_or((s.t[0], s.t[s.t.len() - 1]));
    if a < s.t[0] - 1e-9 || b > s.t[s.t.len() - 1] + 1e-9 {
        return Err(format!("{file}: the log covers {} s to {} s, but the span is {} s to {} s", num(s.t[0]), num(s.t[s.t.len() - 1]), num(a), num(b)));
    }
    if !(b > a) {
        return Err(format!("{file}: the log has no time to take a mean over"));
    }
    let v: Vec<f64> = s.v.iter().map(|x| x * u.per).collect();
    let val = |t: f64| -> f64 {
        let i = s.t.partition_point(|x| *x < t);
        if i < s.t.len() && s.t[i] == t { v[i] } else { v[i - 1] + (v[i] - v[i - 1]) * (t - s.t[i - 1]) / (s.t[i] - s.t[i - 1]) }
    };
    let mut pts = vec![(a, val(a))];
    pts.extend(s.t.iter().zip(&v).filter(|(t, _)| **t > a && **t < b).map(|(t, x)| (*t, *x)));
    pts.push((b, val(b)));
    let integral: f64 = pts.windows(2).map(|w| (w[1].0 - w[0].0) * (w[0].1 + w[1].1) / 2.).sum();
    let mean = integral / (b - a);
    // Many loggers write a discharge as a negative number. Counted as it stands it would fill the battery up.
    if !(mean > 0.) {
        return Err(format!("{file}: the mean of \"{key}\" over {} s to {} s is {} {}, which is not a draw. If the log writes a draw with a minus sign, change the sign of the column", num(a), num(b), num(mean / u.per), u.text));
    }
    let mut doubts = vec![];
    let inside: Vec<f64> = s.t.iter().copied().filter(|t| *t >= a && *t <= b).collect();
    if inside.len() < 3 {
        doubts.push(format!("{file}: only {} samples in the span", inside.len()));
    }
    let around: Vec<f64> = pts.iter().map(|p| p.0).collect();
    // The span alone does not show the whole of a hole at its edge.
    if let Some(g) = field::first_gap(&around).filter(|_| inside.len() >= 3).or_else(|| field::gap_over(&s.t, a, b)) {
        doubts.push(field::gap_words(g, &format!("\"{key}\" in {file}")));
    }
    if let Some(w) = field::partial(&log, key, s, f64::NEG_INFINITY, f64::INFINITY).filter(|_| span.is_none()) {
        doubts.push(format!("{file}: {w}. Write the span that is meant"));
    }
    if let Some(w) = field::doubt_in(&log, &[key.as_str()], a, b) {
        doubts.push(format!("{file}: {w}"));
    }
    let how = format!("mean {} {} of \"{key}\" in {file} over {} s to {} s{}", num(mean / u.per), u.text, num(a), num(b), if span.is_none() { " (the whole log: no span was written)" } else { "" });
    Ok((mean, dim, how, doubts))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--capacity", "--reserve", "--voltage"], &["--json"])?;
    let file = a.file("battery needs a mission file")?.to_string();
    let cap_q = a.q("--capacity", &[Dim::Charge, Dim::Energy])?.ok_or("give the capacity of the battery: --capacity 5000 mAh (or Wh)")?;
    let cap = field::positive(cap_q, "--capacity")?;
    let reserve_text = a.one("--reserve")?.ok_or("give the reserve to keep: --reserve 20 % (or an amount in the unit of the capacity). It is always typed by you")?;
    let reserve = field::qty(reserve_text, &[Dim::Ratio, Dim::Charge, Dim::Energy], "--reserve")?;
    let reserve_si = if reserve.dim == Some(Dim::Ratio) {
        if reserve.si < 0. || reserve.si >= 1. {
            return Err("--reserve as a percent is from 0 % up to, not including, 100 %".into());
        }
        cap.si * reserve.si
    } else if reserve.dim == cap.dim && reserve.si >= 0. {
        reserve.si
    } else {
        return Err(format!("--reserve is {}, and the capacity is {}: write the reserve in the same kind of unit, or as a percent", reserve.unit, cap.unit));
    };
    if reserve_si >= cap.si {
        return Err("--reserve is as large as the capacity: nothing is left to fly with".into());
    }
    let volt = a.q("--voltage", &[Dim::Voltage])?.map(|q| field::positive(q, "--voltage")).transpose()?;
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let phases = read(&text).map_err(|e| format!("{file}: {e}"))?;
    let dir = Path::new(&file).parent().map(Path::to_path_buf).unwrap_or_default();
    let want_charge = cap.dim == Some(Dim::Charge);
    let mut doubts: Vec<String> = vec![];
    let mut used_voltage = false;
    let mut rows = vec![];
    let mut total = 0.;
    for p in &phases {
        let (value, dim, how, d) = match &p.source {
            Source::Typed(c) => (c.si, c.dim.unwrap_or(Dim::Current), format!("typed {} {}", num(c.user(c.si)), c.unit), vec![]),
            Source::Log { file, column, span } => from_log(&dir, file, column, *span)?,
        };
        let drawn_current = dim == Dim::Current;
        // The charge (coulomb) or energy (joule) of this phase.
        let used = match (want_charge, drawn_current) {
            (true, true) | (false, false) => value * p.seconds,
            (want, _) => {
                let v = volt.as_ref().ok_or_else(|| format!("the phase {} draws a {} and the capacity is in {}: give one nominal voltage, --voltage 22.2 V, to change from one to the other", p.name, if drawn_current { "current" } else { "power" }, if want { "charge" } else { "energy" }))?;
                used_voltage = true;
                if want { value / v.si * p.seconds } else { value * v.si * p.seconds }
            }
        };
        total += used;
        doubts.extend(d.into_iter().map(|x| format!("phase {}: {x}", p.name)));
        rows.push((p.name.clone(), p.duration_text.clone(), how, used, total));
    }
    let available = cap.si - reserve_si;
    let (margin, left) = (available - total, (cap.si - total) / cap.si * 100.);
    let mut notes = vec![
        format!("{file}: {} phase(s); capacity {}, reserve {} ({}), so {} can be used", phases.len(), cap.show(cap.si), cap.show(reserve_si), if reserve.dim == Some(Dim::Ratio) { format!("typed as {}", reserve_text.trim()) } else { "typed".to_string() }, cap.show(available)),
    ];
    for (name, dur, how, used, cum) in &rows {
        notes.push(format!("{name}: {dur}, {how}, uses {}; {} of the capacity used so far", cap.show(*used), field::pct(cum / cap.si * 100.)));
    }
    match (&volt, used_voltage) {
        (Some(v), true) => notes.push(format!("a nominal voltage of {} was used to change between current and power: a real battery's voltage falls while it is used, so this is a rough change of unit", v.show(v.si))),
        (Some(v), false) => notes.push(format!("--voltage {} was not needed and was not used", v.show(v.si))),
        _ => {}
    }
    notes.push("the capacity is taken as typed: no correction is made for a high discharge current, cold, an old battery or a sagging voltage; wind, weather and a landing that must be repeated are not modelled".to_string());
    let beaten = field::over(total, available);
    let text = format!("the mission needs {}, and {} can be used (capacity {} less the reserve {}): margin {}; {} of the capacity is left at the end", cap.show(total), cap.show(available), cap.show(cap.si), cap.show(reserve_si), cap.show(margin), field::pct(left));
    let check = field::make("Mission fits the battery", beaten, &doubts, text, Some((cap.user(total), cap.user(available), cap.user(margin), cap.unit.as_str())));
    let extra = json!({"file": file, "unit": cap.unit, "capacity": cap.user(cap.si), "reserve": cap.user(reserve_si), "available": cap.user(available), "needed": cap.user(total), "left_percent_of_capacity": left, "phases": rows.iter().map(|r| json!({"phase": r.0, "duration": r.1, "consumption": r.2, "used": cap.user(r.3), "cumulative": cap.user(r.4)})).collect::<Vec<_>>(), "voltage_used": used_voltage});
    Ok(calc::show("Mission against battery", &notes, &[check], extra, a.has("--json")))
}
