//! How well an angle followed its setpoint in a log, held against limits that somebody wrote. The axes and the limits are plain
//! text beside the log, so that Git shows who changed a limit:
//!
//! ```text
//! # track.txt, beside the log
//! Axis: Roll | measured = vehicle_attitude.roll, ° | setpoint = vehicle_attitude_setpoint.roll, °
//! Span: 30 s to 90 s              (the part flown in an angle mode; "Span: whole record" when the whole record is the test)
//! Worst error <= 10 deg
//! RMS error <= 3 deg
//! Time beyond 5 deg <= 1 s
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! The error is the measured angle minus the setpoint at the same time (the setpoint is interpolated, the short way round the
//! circle), turned into -180 to 180
//! degrees, so that 359 against 1 is an error of 2 and not 358. Worst error is the largest size of it, RMS error the root of the
//! mean of its squares over the samples, Time beyond is the time of the intervals that start at a sample whose error is larger
//! than the band. Nothing is averaged away: one bad second is a bad second.
//!
//! A number that cannot be told with confidence is Not checked, with the reason, and never PASS: a signal that is missing, that
//! stops before the Span ends or begins after it starts, that has a gap (what happened in it is not known), a setpoint included, too few samples,
//! a setpoint that does not cover the measured samples, or a unit that is not an angle (a unit in the heading of a table, such
//! as "roll (rad)", is read). With no Span written a value beyond its
//! limit for the worst error and the time is Not checked (it may be the ground, or a mode with no angle setpoint), and an RMS
//! inside its limit is Not checked too, because time on the ground lowers it.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::log::FlightLog;
use crate::plane::balance::fmt;
use crate::signoff::{self, Names};
use crate::field::written;
use crate::step::{ROLES, r9};
use crate::vibe::{seconds, split};

pub const FILE: &str = "track.txt";

pub const FIRST: &str = "# Attitude tracking: how far an angle was from its setpoint. One line per axis: its name, the angle and its setpoint, as the log names them.\n# Write the Span of the part flown in an angle mode. Acro and other rate modes have no angle setpoint.\n# PX4 names are below. ArduPilot: measured = ATT.Roll, setpoint = ATT.DesRoll\nAxis: Roll | measured = vehicle_attitude.roll, ° | setpoint = vehicle_attitude_setpoint.roll, °\nAxis: Pitch | measured = vehicle_attitude.pitch, ° | setpoint = vehicle_attitude_setpoint.pitch, °\nSpan: 30 s to 90 s\nWorst error <= 10 deg\nRMS error <= 3 deg\nTime beyond 5 deg <= 1 s\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Metric {
    Worst,
    Rms,
    /// Time with the error beyond this many degrees.
    Beyond(f64),
}

impl Metric {
    pub fn name(self) -> String {
        match self {
            Metric::Worst => "Worst error".into(),
            Metric::Rms => "RMS error".into(),
            Metric::Beyond(d) => format!("Time beyond {}°", fmt(d)),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Metric::Beyond(_) => "s",
            _ => "°",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// Degrees, or seconds for the time.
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

/// An angle in degrees.
fn angle(s: &str) -> Result<f64, String> {
    let (v, u) = split(&s.replace('°', "deg"))?;
    match u.as_str() {
        "deg" | "degree" | "degrees" | "" => Ok(v),
        "rad" => Ok(v.to_degrees()),
        _ => Err(format!("\"{}\": the unit {u} is not an angle (deg or rad)", s.trim())),
    }
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_lowercase();
    let words = ["worst error", "max error", "worst", "rms error", "rms", "time beyond"];
    let w = words.into_iter().find(|w| low.starts_with(w))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    let out = (|| {
        let metric = |band: Option<&str>| match (w, band) {
            ("worst error" | "max error" | "worst", _) => Ok(Metric::Worst),
            ("rms error" | "rms", _) => Ok(Metric::Rms),
            (_, Some(b)) => {
                let d = angle(b)?;
                if d <= 0. {
                    return Err(format!("\"{b}\": the band must be more than 0"));
                }
                Ok(Metric::Beyond(d))
            }
            _ => Err("a Time beyond limit is written as: Time beyond 5 deg <= 1 s".to_string()),
        };
        let (left, v) = rest.split_once("<=").ok_or_else(|| format!("\"{rest}\": a limit is written with <= (a most), such as 10 deg"))?;
        let band = (w == "time beyond").then_some(left.trim());
        let m = metric(band)?;
        if w != "time beyond" && !left.trim().is_empty() {
            return Err(format!("\"{rest}\": nothing stands between {w} and <="));
        }
        let bound = if matches!(m, Metric::Beyond(_)) { seconds(v)? } else { angle(v)? };
        if bound < 0. || (matches!(m, Metric::Worst | Metric::Rms) && bound == 0.) {
            return Err(format!("\"{rest}\": the limit must be more than 0"));
        }
        Ok(Limit { metric: m, bound, text: line.to_string() })
    })();
    Some(out)
}

fn axis(v: &str) -> Result<Axis, String> {
    let p: Vec<&str> = v.split('|').map(str::trim).collect();
    let form = "an Axis is written as: Axis: Roll | measured = signal | setpoint = signal";
    if p.len() != 3 || p.iter().any(|x| x.is_empty()) {
        return Err(form.into());
    }
    let (mut m, mut s) = (None, None);
    for item in &p[1..] {
        let (k, n) = item.split_once('=').ok_or_else(|| format!("\"{item}\": {form}"))?;
        let slot = match k.trim().to_lowercase().as_str() {
            "measured" | "angle" | "attitude" => &mut m,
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
        return Err("it has no axis. Write a line such as: Axis: Roll | measured = signal | setpoint = signal".into());
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Worst error <= 10 deg".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// What was seen of one axis in the span: the size of the error at each sample, in degrees.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// Time and size of the error of each sample.
    pub err: Vec<(f64, f64)>,
    pub first: f64,
    pub last: f64,
}

impl Seen {
    pub fn worst(&self) -> f64 {
        r9(self.err.iter().map(|e| e.1).fold(0., f64::max))
    }

    pub fn rms(&self) -> f64 {
        r9((self.err.iter().map(|e| e.1 * e.1).sum::<f64>() / self.err.len() as f64).sqrt())
    }

    /// The time of the intervals from a sample to the next whose error is larger than the band.
    pub fn beyond(&self, band: f64) -> f64 {
        r9(self.err.windows(2).filter(|w| w[0].1 > band).map(|w| w[1].0 - w[0].0).sum())
    }
}

/// The error of an angle against its setpoint between two times. `Err` when nothing of it can be told, with the reason.
/// `to_deg` turns the unit of both signals into degrees.
pub fn measure(m: (&[f64], &[f64]), sp: &crate::log::Series, span: Option<(f64, f64)>, to_deg: f64) -> Result<Seen, String> {
    if m.0.len() != m.1.len() || sp.t.len() != sp.v.len() {
        return Err("a signal is damaged: its times and values differ in number".into());
    }
    let (from, to) = span.unwrap_or((f64::MIN, f64::MAX));
    let at: Vec<(f64, f64)> = m.0.iter().zip(m.1).filter(|(t, _)| **t >= from && **t <= to).map(|(t, v)| (*t, *v)).collect();
    if at.iter().any(|(t, v)| !t.is_finite() || !v.is_finite()) || sp.v.iter().any(|v| !v.is_finite()) {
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
    // An outage that touches an end of the Span counts whole, from the last sample before the Span to the first in it and from
    // the last in it to the first after: the edge slack below must not hide one.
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
        return Err(format!("the angle has a gap of {} s in the span: what it did there is not known", fmt(r9(big))));
    }
    let (first, last) = (at[0].0, at[at.len() - 1].0);
    if let Some((a, b)) = span {
        if first - a > slack {
            return Err(format!("the angle begins at {} s, but the Span begins at {} s", fmt(r9(first)), fmt(a)));
        }
        if b - last > slack {
            return Err(format!("the angle ends at {} s, but the Span ends at {} s", fmt(r9(last)), fmt(b)));
        }
    }
    // The setpoint is interpolated, so a hole in it would be bridged by a straight line: it must not have one where it is used.
    let mut sp_steps: Vec<f64> = sp.t.windows(2).map(|w| w[1] - w[0]).collect();
    sp_steps.sort_by(f64::total_cmp);
    if let Some(usual_sp) = sp_steps.get(sp_steps.len() / 2) {
        let allowed = crate::log::allowed_gap(*usual_sp);
        if let Some(w) = sp.t.windows(2).find(|w| w[1] - w[0] > allowed && w[1] > first && w[0] < last) {
            return Err(format!("the setpoint has a gap of {} s from {} s: what it asked for there is not known", fmt(r9(w[1] - w[0])), fmt(r9(w[0]))));
        }
    }
    // It is unwound by whole turns before it is interpolated: from +179 to -179 is 2 degrees through 180, not 358 through 0.
    let turn = 360. / to_deg;
    let mut off = 0.;
    let unwound = sp.v.iter().enumerate().map(|(k, x)| {
        if k > 0 {
            off -= ((x - sp.v[k - 1]) / turn).round() * turn;
        }
        x + off
    });
    let unwound = crate::log::Series { t: sp.t.clone(), v: unwound.collect() };
    let mut err = Vec::with_capacity(at.len());
    for (t, v) in &at {
        let Some(w) = unwound.at(*t) else {
            let (a, b) = (sp.t.first().copied().unwrap_or(0.), sp.t.last().copied().unwrap_or(0.));
            return Err(format!("the setpoint covers {} s to {} s, but the angle is sampled at {} s", fmt(r9(a)), fmt(r9(b)), fmt(r9(*t))));
        };
        // The difference turned into -180 to 180 degrees: 359 against 1 is 2 degrees.
        let d = (v - w) * to_deg;
        err.push((*t, ((d + 180.).rem_euclid(360.) - 180.).abs()));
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

/// The factor from the unit a signal is in to degrees, by what the log says of it and what its own name says, such as
/// "roll (rad)", or by the unit that the check file writes after a comma. With none of them the unit is asked for: PX4 logs
/// angles in radians and names no unit, and an error in radians is 57 times too small for a limit in degrees.
fn to_degrees(log: &FlightLog, name: &str, written: Option<&str>) -> Result<f64, String> {
    let mut found: Option<f64> = None;
    for (who, unit) in [("the check file gives", written.map(str::to_string)), ("the log gives", log.units.get(name).cloned()), ("its heading says", crate::field::heading_unit(name))] {
        let Some(u) = unit.map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty()) else { continue };
        let f = match u.as_str() {
            "deg" | "°" | "degree" | "degrees" | "degheading" => 1.,
            "rad" | "radian" | "radians" => 180. / std::f64::consts::PI,
            _ => return Err(format!("{who} the unit {u} for \"{name}\", not an angle in deg or rad")),
        };
        if found.is_some_and(|x| (x - f).abs() > 1e-9) {
            return Err(format!("\"{name}\": the units given for it are different, so nothing is judged"));
        }
        found = Some(f);
    }
    match (found, crate::field::known_unit(log, name)) {
        (Some(f), _) => Ok(f),
        (None, Some("rad")) => Ok(180. / std::f64::consts::PI),
        (None, Some("deg")) => Ok(1.),
        (None, _) => Err(format!("the unit of \"{name}\" is not in the log or the file. Write it after a comma, such as {name}, rad")),
    }
}

/// Every axis of the spec, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    spec.axes
        .iter()
        .map(|a| {
            let found = (|| {
                let ((m, mn, mu), (s, sn, su)) = (written(log, &a.measured)?, written(log, &a.setpoint)?);
                if std::ptr::eq(m, s) {
                    return Err(format!("\"{}\" is named as the measured signal and as its setpoint, so the error is always 0 and proves nothing. Name the setpoint that the log holds", a.setpoint));
                }
                let span = spec.span.or_else(|| crate::usable::part(log, &[m, s]));
                let (fm, fs) = (to_degrees(log, mn, mu)?, to_degrees(log, sn, su)?);
                if fm == fs {
                    return measure((&m.t, &m.v), s, span, fm);
                }
                // One in radians and one in degrees: both in degrees.
                let v: Vec<f64> = m.v.iter().map(|v| v * fm).collect();
                let s = crate::log::Series { t: s.t.clone(), v: s.v.iter().map(|v| v * fs).collect() };
                measure((&m.t, &v), &s, span, 1.)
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
        (_, true, false) => Answer::NotChecked("no Span is written: the worst value may be from the ground or from a mode with no angle setpoint, so it proves nothing. Write Span: 30 s to 90 s, or Span: whole record".into()),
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
        title: "Attitude tracking".into(),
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
        title: format!("{title}: attitude tracking"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Axis".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It says how the angle followed its setpoint in the flight, not how it would in other wind or with another load. The decision to fly again is for the engineer.".into(),
        how: vec![
            "The error is the angle minus its setpoint at the same time (the setpoint is interpolated between its samples, the short way round the circle), turned into -180 to 180 degrees. Worst error is the largest size of it; RMS error is the root of the mean of its squares over the samples; Time beyond is the time of the intervals that start at a sample whose error is larger than the band.".into(),
            "A signal that stops before the Span ends, or begins after it starts, one with a gap of more than three usual steps and more than 0.1 s (the setpoint too), a setpoint that does not cover the samples, fewer than 3 samples in the Span, a unit that is not an angle, or no unit at all, is Not checked: what happened in the missing time is not known.".into(),
            "With no Span written, a worst error or a time beyond its limit is Not checked, not FAIL: it may be the ground, or a rate mode that has no angle setpoint. An RMS inside its limit is Not checked, because time on the ground lowers it.".into(),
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

/// The report of a log and its track file, as the page, the window and the command make it.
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
            Ok(s) => json!({"axis": d.axis, "measured": d.measured, "setpoint": d.setpoint, "worst_deg": s.worst(), "rms_deg": s.rms(), "samples": s.err.len()}),
            Err(e) => json!({"axis": d.axis, "measured": d.measured, "setpoint": d.setpoint, "not_checked": e}),
        }).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"axis": v.place[0], "check": v.what, "value": v.value, "unit": v.unit, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
