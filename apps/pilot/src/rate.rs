//! How well a turn rate followed its setpoint in a log, held against limits that somebody wrote: the rate loop's counterpart of
//! track.rs, with the same limits, Span and sign-off. The axes and limits are plain text beside the log:
//!
//! ```text
//! # rate.txt, beside the log
//! Axis: Roll | measured = vehicle_angular_velocity.xyz[0], rad/s | setpoint = vehicle_rates_setpoint.roll, rad/s
//! Span: 30 s to 90 s
//! Worst error <= 30 deg/s
//! RMS error <= 8 deg/s
//! Time beyond 20 deg/s <= 1 s
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! The error is the measured rate minus the setpoint at the same time (the setpoint is interpolated). A rate is not an angle:
//! there is no turning at 360, so 350 deg/s against -350 deg/s is 700 deg/s. The unit comes from the text after the comma in
//! the signal, else from the log; with neither, or one that is not a rate (deg/s or rad/s), the axis is Not checked.
//!
//! Not checked, with the reason, and never PASS: a missing signal, one that stops before the Span ends or begins after it starts,
//! a gap in the measured rate or in the setpoint (what happened in it is not known), too few samples, a setpoint that does not
//! cover the samples, a signal that is not a number, and a unit that is not a rate. Without a Span a value beyond its limit, and an
//! RMS inside it, are Not checked, as in track.rs.
//!
//! Names: PX4 vehicle_angular_velocity.xyz (rad/s, body FRD) and vehicle_rates_setpoint.roll, .pitch, .yaw (rad/s) are from
//! PX4's message pages, opened 2026-12-21. ArduPilot RATE.R, RATE.RDes, RATE.P, RATE.PDes, RATE.Y, RATE.YDes (deg/s) are from
//! its log message page, opened the same day. No real log of this tree has a rate signal: PX4 sets the frame of the gyro and of
//! the setpoint, and a log that mixes frames would give a wrong margin that Pilot cannot see.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::log::{FlightLog, Series};
use crate::plane::balance::fmt;
use crate::signoff::{self, Names};
use crate::step::{ROLES, r9, signal};
use crate::track::Seen;
use crate::vibe::{seconds, split};

pub const FILE: &str = "rate.txt";

pub const FIRST: &str = "# Rate tracking: how far a turn rate was from its setpoint. One line per axis: the rate and its setpoint, as the log names them, with the unit after a comma if the log does not say it.\n# Write the Span of the part flown with a rate setpoint.\n# ArduPilot (deg/s): measured = RATE.R, deg/s | setpoint = RATE.RDes, deg/s. PX4 roll is below; pitch is xyz[1] and .pitch, yaw is xyz[2] and .yaw.\nAxis: Roll | measured = vehicle_angular_velocity.xyz[0], rad/s | setpoint = vehicle_rates_setpoint.roll, rad/s\nSpan: 30 s to 90 s\nWorst error <= 30 deg/s\nRMS error <= 8 deg/s\nTime beyond 20 deg/s <= 1 s\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Metric {
    Worst,
    Rms,
    /// Time with the error beyond this many deg/s.
    Beyond(f64),
}

impl Metric {
    pub fn name(self) -> String {
        match self {
            Metric::Worst => "Worst error".into(),
            Metric::Rms => "RMS error".into(),
            Metric::Beyond(d) => format!("Time beyond {} deg/s", fmt(d)),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Metric::Beyond(_) => "s",
            _ => "deg/s",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// deg/s, or seconds for the time.
    pub bound: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub name: String,
    pub measured: String,
    pub setpoint: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub axes: Vec<Axis>,
    pub limits: Vec<Limit>,
    pub span: Option<(f64, f64)>,
    pub spanned: bool,
    pub names: Names,
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

/// The factor from a unit to deg/s, or why it is not a rate.
pub fn to_deg_s(unit: &str) -> Result<f64, String> {
    match unit.replace(' ', "").to_lowercase().as_str() {
        "deg/s" | "°/s" | "deg/sec" | "degree/s" | "degrees/s" | "dps" => Ok(1.),
        "rad/s" | "rad/sec" | "radian/s" | "radians/s" => Ok(180. / std::f64::consts::PI),
        u => Err(format!("the unit {u} is not a rate (deg/s or rad/s)")),
    }
}

/// A rate in deg/s. A unit is needed: a bare number could be either.
fn rate(s: &str) -> Result<f64, String> {
    let (v, u) = split(&s.replace('°', "deg"))?;
    if u.is_empty() {
        return Err(format!("\"{}\" needs a unit: deg/s or rad/s", s.trim()));
    }
    Ok(v * to_deg_s(&u).map_err(|e| format!("\"{}\": {e}", s.trim()))?)
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_lowercase();
    let words = ["worst error", "max error", "worst", "rms error", "rms", "time beyond"];
    let w = words.into_iter().find(|w| low.starts_with(w))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    let out = (|| {
        let (left, v) = rest.split_once("<=").ok_or_else(|| format!("\"{rest}\": a limit is written with <= (a most), such as 30 deg/s"))?;
        let m = match w {
            "worst error" | "max error" | "worst" | "rms error" | "rms" => {
                if !left.trim().is_empty() {
                    return Err(format!("\"{rest}\": nothing stands between {w} and <="));
                }
                if w.starts_with("rms") { Metric::Rms } else { Metric::Worst }
            }
            _ => {
                if left.trim().is_empty() {
                    return Err("a Time beyond limit is written as: Time beyond 20 deg/s <= 1 s".into());
                }
                let d = rate(left)?;
                if d <= 0. {
                    return Err(format!("\"{}\": the band must be more than 0", left.trim()));
                }
                Metric::Beyond(d)
            }
        };
        let bound = if matches!(m, Metric::Beyond(_)) { seconds(v)? } else { rate(v)? };
        if bound < 0. || (matches!(m, Metric::Worst | Metric::Rms) && bound == 0.) {
            return Err(format!("\"{rest}\": the limit must be more than 0"));
        }
        Ok(Limit { metric: m, bound, text: line.to_string() })
    })();
    Some(out)
}

fn axis(v: &str) -> Result<Axis, String> {
    let p: Vec<&str> = v.split('|').map(str::trim).collect();
    let form = "an Axis is written as: Axis: Roll | measured = signal, rad/s | setpoint = signal, rad/s";
    if p.len() != 3 || p.iter().any(|x| x.is_empty()) {
        return Err(form.into());
    }
    let (mut m, mut s) = (None, None);
    for item in &p[1..] {
        let (k, n) = item.split_once('=').ok_or_else(|| format!("\"{item}\": {form}"))?;
        let slot = match k.trim().to_lowercase().as_str() {
            "measured" | "rate" | "gyro" => &mut m,
            "setpoint" | "command" | "wanted" => &mut s,
            other => return Err(format!("\"{other}\" is not measured or setpoint")),
        };
        if slot.is_some() {
            return Err(format!("{} is written twice for {}", k.trim(), p[0]));
        }
        if n.trim().is_empty() {
            return Err(format!("\"{}\" has no signal name", k.trim()));
        }
        *slot = Some(n.trim().to_string());
    }
    match (m, s) {
        (Some(measured), Some(setpoint)) => Ok(Axis { name: p[0].into(), measured, setpoint }),
        _ => Err(form.into()),
    }
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { axes: vec![], limits: vec![], span: None, spanned: false, names: signoff::read_as(&ROLES, text) };
    let mut span_seen = false;
    for (i, raw) in text.lines().enumerate() {
        let at = |m: String| format!("line {}: {m}", i + 1);
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.split(" #").next().unwrap_or(line).trim();
        if role_of(line) {
            continue;
        }
        let key = line.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v.trim()));
        match key.as_ref().map(|(k, v)| (k.as_str(), *v)) {
            Some(("axis", v)) => {
                let a = axis(v).map_err(&at)?;
                if s.axes.iter().any(|x| x.name.eq_ignore_ascii_case(&a.name)) {
                    return Err(at(format!("the axis \"{}\" is written twice", a.name)));
                }
                s.axes.push(a);
            }
            Some(("span", v)) => {
                if std::mem::replace(&mut span_seen, true) {
                    return Err(at("Span is written twice".into()));
                }
                if v.eq_ignore_ascii_case("whole record") || v.eq_ignore_ascii_case("whole") {
                    s.spanned = true;
                } else {
                    let (a, b) = v.split_once(" to ").or_else(|| v.split_once("..")).ok_or_else(|| at("a Span is written as 30 s to 90 s, or whole record".into()))?;
                    let u = split(b).map_err(&at)?.1;
                    let a = if split(a).is_ok_and(|x| x.1.is_empty()) { format!("{a}{u}") } else { a.to_string() };
                    let (a, b) = (seconds(&a).map_err(&at)?, seconds(b).map_err(&at)?);
                    if a >= b {
                        return Err(at("the span ends before it begins".into()));
                    }
                    s.span = Some((a, b));
                    s.spanned = true;
                }
            }
            _ => match limit(line) {
                Some(Ok(l)) => s.limits.push(l),
                Some(Err(e)) => return Err(at(e)),
                None => return Err(at(format!("cannot read \"{line}\""))),
            },
        }
    }
    if s.axes.is_empty() {
        return Err("it has no axis. Write a line such as: Axis: Roll | measured = signal, rad/s | setpoint = signal, rad/s".into());
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Worst error <= 30 deg/s".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// The error of a rate against its setpoint between two times, in deg/s, with no turning at 360. `Err` when nothing of it can be
/// told, with the reason. `fm` and `fs` turn the units of the two signals into deg/s.
pub fn measure(m: (&[f64], &[f64]), sp: &Series, span: Option<(f64, f64)>, fm: f64, fs: f64) -> Result<Seen, String> {
    if m.0.len() != m.1.len() || sp.t.len() != sp.v.len() {
        return Err("a signal is damaged: its times and values differ in number".into());
    }
    let (from, to) = span.unwrap_or((f64::MIN, f64::MAX));
    let at: Vec<(f64, f64)> = m.0.iter().zip(m.1).filter(|(t, _)| **t >= from && **t <= to).map(|(t, v)| (*t, *v)).collect();
    if at.iter().any(|(t, v)| !t.is_finite() || !v.is_finite()) || sp.v.iter().chain(&sp.t).any(|v| !v.is_finite()) {
        return Err("a signal has a value that is not a number".into());
    }
    if at.len() < 3 {
        return Err(format!("only {} samples in the span", at.len()));
    }
    let steps: Vec<f64> = at.windows(2).map(|w| w[1].0 - w[0].0).collect();
    if steps.iter().any(|d| *d <= 0.) || sp.t.windows(2).any(|w| w[1] <= w[0]) {
        return Err("the times of a signal do not rise".into());
    }
    let mut sorted = steps.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted[sorted.len() / 2];
    let slack = crate::log::allowed_gap(usual);
    // An outage that touches an end of the Span counts whole, to the sample outside it.
    let mut big = steps.iter().copied().fold(0., f64::max);
    if let Some((a, b)) = span {
        let (first, last) = (at[0].0, at[at.len() - 1].0);
        let before = m.0.iter().copied().filter(|x| x.is_finite() && *x < a).fold(f64::NAN, f64::max);
        let after = m.0.iter().copied().filter(|x| x.is_finite() && *x > b).fold(f64::NAN, f64::min);
        if !before.is_nan() {
            big = big.max(first - before);
        }
        if !after.is_nan() {
            big = big.max(after - last);
        }
    }
    if big > slack {
        return Err(format!("the rate has a gap of {} s in the span: what it did there is not known", fmt(r9(big))));
    }
    let (first, last) = (at[0].0, at[at.len() - 1].0);
    if let Some((a, b)) = span {
        if first - a > slack {
            return Err(format!("the rate begins at {} s, but the Span begins at {} s", fmt(r9(first)), fmt(a)));
        }
        if b - last > slack {
            return Err(format!("the rate ends at {} s, but the Span ends at {} s", fmt(r9(last)), fmt(b)));
        }
    }
    // The setpoint is interpolated, so a hole in it would be bridged by a straight line: it must not have one where it is used.
    let (ts, sorted_sp) = (&sp.t, {
        let mut d: Vec<f64> = sp.t.windows(2).map(|w| w[1] - w[0]).collect();
        d.sort_by(f64::total_cmp);
        d
    });
    if let Some(usual_sp) = sorted_sp.get(sorted_sp.len() / 2) {
        let allowed = crate::log::allowed_gap(*usual_sp);
        if let Some(w) = ts.windows(2).find(|w| w[1] - w[0] > allowed && w[1] > first && w[0] < last) {
            return Err(format!("the setpoint has a gap of {} s from {} s: what it asked for there is not known", fmt(r9(w[1] - w[0])), fmt(r9(w[0]))));
        }
    }
    let mut err = Vec::with_capacity(at.len());
    for (t, v) in &at {
        let Some(w) = sp.at(*t) else {
            let (a, b) = (sp.t.first().copied().unwrap_or(0.), sp.t.last().copied().unwrap_or(0.));
            return Err(format!("the setpoint covers {} s to {} s, but the rate is sampled at {} s", fmt(r9(a)), fmt(r9(b)), fmt(r9(*t))));
        };
        err.push((*t, (v * fm - w * fs).abs()));
    }
    Ok(Seen { err, first, last })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub axis: String,
    pub measured: String,
    pub setpoint: String,
    pub found: Result<Seen, String>,
}

/// A signal and its unit as a file writes it: "name, unit" or just the name. The whole text is tried as a name first, since
/// some logs put the unit in the name. The unit is the one written, else the log's, else what follows the last comma of the name.
fn find<'a>(log: &'a FlightLog, text: &str) -> Result<(&'a Series, f64), String> {
    let (name, written) = match signal(log, text) {
        Ok(_) => (text, None),
        Err(e) => match text.rsplit_once(',') {
            Some((n, u)) if !n.trim().is_empty() => (n.trim(), Some(u.trim())),
            _ => return Err(e),
        },
    };
    let s = signal(log, name)?;
    if let (Some(w), Some(l)) = (written, log.units.get(name)) {
        if !l.trim().is_empty() && !matches!((to_deg_s(w), to_deg_s(l)), (Ok(a), Ok(b)) if a == b) {
            return Err(format!("\"{name}\": the file says {w} but the log records {}: different units, so nothing is judged. Take the unit out of the file or correct it", l.trim()));
        }
    }
    // The heading of a column may name a unit too: "gyro (rad/s)" that the file calls deg/s is judged 57 times too small.
    if let (Some(w), Some(h)) = (written, crate::field::heading_unit(name)) {
        if let (Ok(a), Ok(b)) = (to_deg_s(w), to_deg_s(&h)) {
            if a != b {
                return Err(format!("\"{name}\": the file says {w} but the name of the signal says {h}: different units, so nothing is judged. Take the unit out of the file or correct it"));
            }
        }
    }
    let unit = written.map(str::to_string).or_else(|| log.units.get(name).cloned()).or_else(|| name.rsplit_once(',').map(|(_, u)| u.trim().to_string()));
    match unit {
        Some(u) if !u.is_empty() => to_deg_s(&u).map(|f| (s, f)).map_err(|e| format!("\"{name}\": {e}")),
        _ => Err(format!("the unit of \"{name}\" is not in the log or the file: write it after a comma, such as {name}, rad/s")),
    }
}

/// Every axis of the spec, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    spec.axes
        .iter()
        .map(|a| {
            let found = (|| {
                let ((m, fm), (s, fs)) = (find(log, &a.measured)?, find(log, &a.setpoint)?);
                if std::ptr::eq(m, s) {
                    return Err(format!("\"{}\" is named as the measured signal and as its setpoint, so the error is always 0 and proves nothing. Name the setpoint that the log holds", a.setpoint));
                }
                let span = spec.span.or_else(|| crate::usable::part(log, &[m, s]));
                measure((&m.t, &m.v), s, span, fm, fs)
            })();
            Done { axis: a.name.clone(), measured: a.measured.clone(), setpoint: a.setpoint.clone(), found }
        })
        .collect()
}

/// A limit held against what was found. Never a PASS for a number that is not there.
pub fn judge(l: &Limit, found: &Result<Seen, String>, spanned: bool) -> (Option<f64>, Answer) {
    let s = match found {
        Err(e) => return (None, Answer::NotChecked(e.clone())),
        Ok(s) => s,
    };
    let v = match l.metric {
        Metric::Worst => s.worst(),
        Metric::Rms => s.rms(),
        Metric::Beyond(b) => s.beyond(b),
    };
    let beyond = v > l.bound;
    let answer = match (l.metric, beyond, spanned) {
        (Metric::Rms, true, _) => Answer::Crossed,
        (Metric::Rms, false, false) => Answer::NotChecked("no Span is written: the time on the ground lowers an RMS, so a value inside its limit proves nothing. Write Span: 30 s to 90 s, or Span: whole record".into()),
        (_, true, false) => Answer::NotChecked("no Span is written: the worst value may be from the ground or from a mode with no rate setpoint, so it proves nothing. Write Span: 30 s to 90 s, or Span: whole record".into()),
        (_, true, true) => Answer::Crossed,
        (_, false, _) => Answer::Held,
    };
    (Some(v), answer)
}

pub fn verdicts(spec: &Spec, done: &[Done]) -> Vec<Verdict> {
    let mut out = vec![];
    for d in done {
        for l in &spec.limits {
            let (value, answer) = judge(l, &d.found, spec.spanned);
            let unit = l.metric.unit();
            out.push(Verdict { place: vec![d.axis.clone()], what: l.metric.name(), value, found: value.map_or(String::new(), |v| quarter_report::text(v, unit)), least: None, most: Some(l.bound), unit: unit.into(), answer });
        }
    }
    out
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Rate tracking".into(),
        head: ["Axis", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place[0].clone()), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(v.range()), Cell::from(if v.value.is_some() { v.margin_text() } else { String::new() }), Cell::from(result)]
            })
            .collect(),
    }
}

pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

/// The report: the verdicts in the shared words, the table, and the block to sign.
pub fn report(spec: &Spec, done: &[Done], sources: Vec<Source>, company: &str, title: &str) -> Report {
    let mut r = Report {
        title: format!("{title}: rate tracking"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Axis".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It says how the turn rate followed its setpoint in the flight, not how it would in other wind or with another load. It does not check that the rate and its setpoint are in the same frame. The decision to fly again is for the engineer.".into(),
        how: vec![
            "The error is the rate minus its setpoint at the same time (the setpoint is interpolated between its samples), in deg/s, with no turning at 360: 350 against -350 is 700. Worst error is the largest size of it; RMS error is the root of the mean of its squares over the samples; Time beyond is the time of the intervals that start at a sample whose error is larger than the band.".into(),
            "A signal that stops before the Span ends, or begins after it starts, a gap of more than three usual steps and more than 0.1 s in the rate or in the setpoint, a setpoint that does not cover the samples, fewer than 3 samples in the Span, or a unit that is not a rate, is Not checked: what happened in the missing time is not known.".into(),
            "With no Span written, a worst error or a time beyond its limit is Not checked, not FAIL: it may be the ground, or a mode that has no rate setpoint. An RMS inside its limit is Not checked, because time on the ground lowers it.".into(),
            "A margin is how far a value is inside its limit: positive holds, negative is beyond it. A value that cannot be calculated with confidence is Not checked, with the reason, and is never PASS.".into(),
            "Values are compared to a billionth.".into(),
            crate::field::ZERO.into(),
            crate::usable::WHOLE.into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} axes.", done.len());
    }
    r.settings = vec![("Span".into(), match spec.span { Some((a, b)) => format!("{} s to {} s", fmt(a), fmt(b)), None if spec.spanned => "whole record".into(), None => "not written".into() })];
    for d in done {
        if let Ok(s) = &d.found {
            r.settings.push((d.axis.clone(), format!("{} against {}: {} samples, {} s to {} s", d.measured, d.setpoint, s.err.len(), fmt(r9(s.first)), fmt(r9(s.last)))));
        }
    }
    r.parts.push(Part::Table(table(&r.verdicts)));
    r.parts.push(Part::Sheet(Table {
        title: "Sign-off".into(),
        head: ["Role", "Name", "Signature", "Date"].map(String::from).to_vec(),
        rows: ROLES.iter().zip(&spec.names).map(|(role, (name, date))| vec![Cell::from(*role), Cell::from(name.as_str()), Cell::Empty, Cell::from(date.as_str())]).collect(),
    }));
    r
}

/// The report of a log and its rate file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Vec<Done>, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    // A last record that may be cut is minded in one place for every check of one log.
    let (spec, done, mut r) = crate::log::mind_cut(log, table, |s: &Spec, _, _, last| { let on = s.span.is_some_and(|(_, to)| to < last); (on, on) }, |log| {
        let done = run(&spec, log);
        let mut r = report(&spec, &done, sources.clone(), company, &title);
        crate::log::mind_doubts(&mut r, table, |v| {
            let d = done.iter().find(|d| d.axis == v.place[0])?;
            crate::usable::hides(log, &d.measured, spec.span).or_else(|| crate::usable::hides(log, &d.setpoint, spec.span))
        });
        if spec.span.is_none() {
            let names: Vec<(String, String)> = done.iter().flat_map(|d| [d.measured.clone(), d.setpoint.clone()]).map(|n| (n.clone(), n)).collect();
            crate::usable::tell(&mut r, log, &names);
        }
        Ok((spec.clone(), done, r))
    })?;
    if let (Some((why, all)), Some(l)) = (crate::log::half_written(text, &["time beyond"]), spec.limits.last()) {
        crate::log::mind_doubts(&mut r, table, |v| (all || v.what == l.metric.name() && (v.least == Some(l.bound) || v.most == Some(l.bound))).then(|| why.clone()));
    }
    Ok((spec, done, r))
}

pub fn json(spec: &Spec, done: &[Done], r: &Report) -> Value {
    json!({
        "result": r.result(),
        "headline": r.headline(),
        "worst_margin": r.worst_margin_line(),
        "exit": r.exit_code(),
        "summary": r.summary,
        "times": crate::field::ZERO,
        "span": spec.span.map(|(a, b)| json!([a, b])),
        "axes": done.iter().map(|d| match &d.found {
            Ok(s) => json!({"axis": d.axis, "measured": d.measured, "setpoint": d.setpoint, "worst_deg_s": s.worst(), "rms_deg_s": s.rms(), "samples": s.err.len()}),
            Err(e) => json!({"axis": d.axis, "measured": d.measured, "setpoint": d.setpoint, "not_checked": e}),
        }).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"axis": v.place[0], "check": v.what, "value": v.value, "unit": v.unit, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
