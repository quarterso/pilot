//! The quality of the GPS fix in a log, held against limits that somebody wrote. The receivers and the limits are plain text
//! beside the log, so that Git shows who changed a limit:
//!
//! ```text
//! # gps.txt, beside the log
//! Receiver: GPS | satellites = vehicle_gps_position.satellites_used | accuracy = vehicle_gps_position.eph | fix = vehicle_gps_position.fix_type
//! Span: 30 s to 90 s              (the flight; "Span: whole record" when the whole record is the test)
//! Satellites >= 10
//! Accuracy <= 2 m
//! HDOP <= 1.5
//! Fix >= 3
//! Gap <= 1 s
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! Each limit is held against the worst value in the Span: the fewest satellites, the largest accuracy figure or HDOP, the lowest
//! fix type (3 is a 3D fix), the longest time between two samples. Nothing is averaged: one bad second is a bad second.
//!
//! An accuracy is in metres unless the log, the heading or the check file ("accuracy = eph, mm") says cm or mm.
//!
//! A number that cannot be told with confidence is Not checked, with the reason, and never PASS: a signal that is missing, one
//! that stops before the Span ends or begins after it starts, too few samples, a unit that is not a length. A worst value that
//! is beyond its limit with no Span written can only be Not checked: it may be the minute on the ground before the receiver had
//! a fix. A value inside its limit over the whole record is inside it in the flight too, so that is a PASS.
//!
//! A hole in the signal (a step longer than 3 usual steps, and longer than 0.1 s) may be the dropout itself. So the values that
//! are there cannot PASS a limit on satellites, fix type, HDOP or accuracy. A value beyond its limit still fails.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::log::FlightLog;
use crate::signoff::{self, Names};
use crate::field::{heading_unit, written};
use crate::step::{ROLES, r9};
use crate::vibe::{seconds, split};

pub const FILE: &str = "gps.txt";

pub const FIRST: &str = "# GPS quality. One line per receiver: its name and the signals it has, as the log names them.\n# Write the Span of the flight, so that the minutes before the receiver has a fix do not count against it.\n# PX4 names are below. ArduPilot: satellites = GPS.NSats, hdop = GPS.HDop, accuracy = GPA.HAcc, fix = GPS.Status\nReceiver: GPS | satellites = vehicle_gps_position.satellites_used | accuracy = vehicle_gps_position.eph | fix = vehicle_gps_position.fix_type\nSpan: 30 s to 90 s\nSatellites >= 10\nAccuracy <= 2 m\nFix >= 3\nGap <= 1 s\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

/// The four signals a receiver can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Satellites,
    Hdop,
    Accuracy,
    Fix,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::Satellites, Kind::Hdop, Kind::Accuracy, Kind::Fix];

    fn key(self) -> &'static str {
        match self {
            Kind::Satellites => "satellites",
            Kind::Hdop => "hdop",
            Kind::Accuracy => "accuracy",
            Kind::Fix => "fix",
        }
    }

    fn of(word: &str) -> Option<Kind> {
        match word.trim().to_lowercase().as_str() {
            "satellites" | "sats" => Some(Kind::Satellites),
            "hdop" => Some(Kind::Hdop),
            "accuracy" | "eph" | "haccuracy" => Some(Kind::Accuracy),
            "fix" | "fix type" => Some(Kind::Fix),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Satellites,
    Fix,
    Hdop,
    Accuracy,
    Gap,
}

impl Metric {
    pub fn name(self) -> &'static str {
        match self {
            Metric::Satellites => "Satellites, fewest",
            Metric::Fix => "Fix type, lowest",
            Metric::Hdop => "HDOP, worst",
            Metric::Accuracy => "Accuracy, worst",
            Metric::Gap => "Longest gap",
        }
    }

    /// The signal the metric is read from. The gap is read from whichever signal the receiver has first.
    fn kind(self) -> Option<Kind> {
        match self {
            Metric::Satellites => Some(Kind::Satellites),
            Metric::Fix => Some(Kind::Fix),
            Metric::Hdop => Some(Kind::Hdop),
            Metric::Accuracy => Some(Kind::Accuracy),
            Metric::Gap => None,
        }
    }

    /// Whether the limit is a least (satellites, fix type) and not a most.
    fn is_least(self) -> bool {
        matches!(self, Metric::Satellites | Metric::Fix)
    }

    fn unit(self) -> &'static str {
        match self {
            Metric::Accuracy => "m",
            Metric::Gap => "s",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// In the base unit: a count, a fix type, a plain HDOP, metres, seconds.
    pub bound: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Receiver {
    pub name: String,
    /// The signal of each kind it has, in the order of `Kind::ALL`.
    pub signals: [Option<String>; 4],
}

impl Receiver {
    fn of(&self, k: Kind) -> Option<&String> {
        self.signals[Kind::ALL.iter().position(|x| *x == k).unwrap_or(0)].as_ref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub receivers: Vec<Receiver>,
    pub limits: Vec<Limit>,
    /// Seconds on the clock of the log. None for the whole record.
    pub span: Option<(f64, f64)>,
    /// Whether the file said which: "Span: whole record" counts.
    pub spanned: bool,
    pub names: Names,
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

fn length(s: &str) -> Result<f64, String> {
    let (v, u) = split(s)?;
    match u.as_str() {
        "m" | "" => Ok(v),
        "cm" => Ok(v / 100.),
        "mm" => Ok(v / 1000.),
        _ => Err(format!("\"{}\": the unit {u} is not a length (m, cm or mm)", s.trim())),
    }
}

fn plain(s: &str, allowed: &[&str]) -> Result<f64, String> {
    let (v, u) = split(s)?;
    if allowed.contains(&u.as_str()) { Ok(v) } else { Err(format!("\"{}\": the unit {u} does not belong here", s.trim())) }
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_lowercase();
    let words: [(Metric, &str); 9] = [
        (Metric::Satellites, "satellites"),
        (Metric::Satellites, "sats"),
        (Metric::Fix, "fix type"),
        (Metric::Fix, "fix"),
        (Metric::Hdop, "hdop"),
        (Metric::Accuracy, "horizontal accuracy"),
        (Metric::Accuracy, "accuracy"),
        (Metric::Gap, "longest gap"),
        (Metric::Gap, "gap"),
    ];
    let (m, w) = words.into_iter().find(|(_, w)| low.starts_with(w))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    let out = (|| {
        let (op, v) = if let Some(v) = rest.strip_prefix(">=") {
            (">=", v)
        } else if let Some(v) = rest.strip_prefix("<=") {
            ("<=", v)
        } else {
            return Err(format!("\"{rest}\": a limit is written with >= (a least) or <= (a most), such as 10"));
        };
        if m.is_least() != (op == ">=") {
            return Err(format!("\"{rest}\": {} is held to a {}, written with {}", w, if m.is_least() { "least" } else { "most" }, if m.is_least() { ">=" } else { "<=" }));
        }
        let bound = match m {
            Metric::Satellites => plain(v, &["", "sats", "satellites"])?,
            Metric::Fix | Metric::Hdop => plain(v, &[""])?,
            Metric::Accuracy => length(v)?,
            Metric::Gap => seconds(v)?,
        };
        if bound < 0. || (matches!(m, Metric::Accuracy | Metric::Gap | Metric::Hdop) && bound == 0.) {
            return Err(format!("\"{rest}\": the limit must be more than 0"));
        }
        Ok(Limit { metric: m, bound, text: line.to_string() })
    })();
    Some(out)
}

fn receiver(v: &str) -> Result<Receiver, String> {
    let p: Vec<&str> = v.split('|').map(str::trim).collect();
    let form = "a Receiver is written as: Receiver: GPS | satellites = signal | accuracy = signal | hdop = signal | fix = signal (one or more)";
    if p.len() < 2 || p.iter().any(|x| x.is_empty()) {
        return Err(form.into());
    }
    let mut r = Receiver { name: p[0].into(), signals: [None, None, None, None] };
    for item in &p[1..] {
        let (k, s) = item.split_once('=').ok_or_else(|| format!("\"{item}\": {form}"))?;
        let kind = Kind::of(k).ok_or_else(|| format!("\"{}\" is not a kind of signal: satellites, hdop, accuracy or fix", k.trim()))?;
        let at = Kind::ALL.iter().position(|x| *x == kind).unwrap_or(0);
        if r.signals[at].is_some() {
            return Err(format!("{} is written twice for {}", kind.key(), r.name));
        }
        if s.trim().is_empty() {
            return Err(format!("\"{}\" has no signal name", k.trim()));
        }
        r.signals[at] = Some(s.trim().to_string());
    }
    Ok(r)
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { receivers: vec![], limits: vec![], span: None, spanned: false, names: signoff::read_as(&ROLES, text) };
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
            Some(("receiver", v)) => {
                let r = receiver(v).map_err(&at)?;
                if s.receivers.iter().any(|x| x.name.eq_ignore_ascii_case(&r.name)) {
                    return Err(at(format!("the receiver \"{}\" is written twice", r.name)));
                }
                s.receivers.push(r);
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
    if s.receivers.is_empty() {
        return Err("it has no receiver. Write a line such as: Receiver: GPS | satellites = signal | fix = signal".into());
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Satellites >= 10".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// What was seen of one signal in the span.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub min: f64,
    pub max: f64,
    /// The longest time between two samples, in seconds.
    pub gap: f64,
    /// Whether that time is a hole: longer than 3 usual steps and than 0.1 s (log::allowed_gap).
    pub hole: bool,
    pub samples: usize,
    pub first: f64,
    pub last: f64,
}

/// Works out one signal between two times, each value times `scale`. `Err` when nothing of it can be told, with the reason.
pub fn measure(t: &[f64], v: &[f64], span: Option<(f64, f64)>, scale: f64) -> Result<Seen, String> {
    if t.len() != v.len() {
        return Err("the signal is damaged: its times and values differ in number".into());
    }
    let (from, to) = span.unwrap_or((f64::MIN, f64::MAX));
    let at: Vec<(f64, f64)> = t.iter().zip(v).filter(|(t, _)| **t >= from && **t <= to).map(|(t, v)| (*t, *v * scale)).collect();
    if at.iter().any(|(t, v)| !t.is_finite() || !v.is_finite()) {
        return Err("the signal has a value that is not a number".into());
    }
    if at.len() < 3 {
        return Err(format!("only {} samples in the span", at.len()));
    }
    let mut steps: Vec<f64> = at.windows(2).map(|w| w[1].0 - w[0].0).collect();
    if steps.iter().any(|d| *d <= 0.) {
        return Err("the times of the signal do not rise".into());
    }
    let mut gap = steps.iter().copied().fold(0., f64::max);
    // An outage that touches an end of the Span counts whole: from the last sample before the Span to the first in it, and
    // from the last in it to the first after. With no sample beyond the end, the time from the end to the nearest sample.
    if let Some((a, b)) = span {
        let first = at[0].0;
        let last = at[at.len() - 1].0;
        let before = t.iter().copied().filter(|x| x.is_finite() && *x < a).fold(f64::NAN, f64::max);
        let after = t.iter().copied().filter(|x| x.is_finite() && *x > b).fold(f64::NAN, f64::min);
        let lead = if before.is_nan() { first - a } else { first - before };
        let tail = if after.is_nan() { b - last } else { after - last };
        gap = gap.max(lead).max(tail);
    }
    steps.sort_by(f64::total_cmp);
    let usual = steps[steps.len() / 2];
    let (first, last) = (at[0].0, at[at.len() - 1].0);
    if let Some((a, b)) = span {
        // The signal must reach the ends of the span, give or take a few of its own steps.
        let slack = crate::log::allowed_gap(usual);
        if first - a > slack {
            return Err(format!("the signal begins at {} s, but the Span begins at {} s", crate::plane::balance::fmt(r9(first)), crate::plane::balance::fmt(a)));
        }
        if b - last > slack {
            return Err(format!("the signal ends at {} s, but the Span ends at {} s", crate::plane::balance::fmt(r9(last)), crate::plane::balance::fmt(b)));
        }
    }
    let min = at.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    let max = at.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
    Ok(Seen { min: r9(min), max: r9(max), gap: r9(gap), hole: gap > crate::log::allowed_gap(usual), samples: at.len(), first, last })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub receiver: String,
    /// What was found for each signal the receiver has: its kind, its name, what was seen.
    pub seen: Vec<(Kind, String, Result<Seen, String>)>,
}

impl Done {
    fn of(&self, k: Kind) -> Option<&Result<Seen, String>> {
        self.seen.iter().find(|s| s.0 == k).map(|s| &s.2)
    }
}

/// What one of the unit of an accuracy is in metres: the unit after a comma in the check file, that of the log, and that of the
/// heading. With none of them it is metres, as the autopilots write it.
fn metres(log: &FlightLog, name: &str, said: Option<&str>) -> Result<f64, String> {
    let mut size: Option<f64> = None;
    for (who, unit) in [("the check file gives", said.map(str::to_string)), ("the log gives", log.units.get(name).cloned()), ("its heading says", heading_unit(name))] {
        let Some(u) = unit.map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty()) else { continue };
        let k = match u.as_str() {
            "m" => 1.,
            "cm" => 0.01,
            "mm" => 0.001,
            _ => return Err(format!("{who} the unit {u} for this signal, not a length in m, cm or mm")),
        };
        if size.is_some_and(|s| s != k) {
            return Err("the units given for this signal are different, so nothing is judged".into());
        }
        size = Some(k);
    }
    Ok(size.unwrap_or(1.))
}

/// Every signal of every receiver of the spec, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    let mut out = vec![];
    for r in &spec.receivers {
        let mut seen = vec![];
        for k in Kind::ALL {
            let Some(name) = r.of(k) else { continue };
            let mut real = name.clone();
            let found = written(log, name).and_then(|(x, key, said)| {
                real = key.to_string();
                let scale = if k == Kind::Accuracy { metres(log, key, said)? } else { 1. };
                measure(&x.t, &x.v, spec.span, scale)
            });
            seen.push((k, real, found));
        }
        out.push(Done { receiver: r.name.clone(), seen });
    }
    out
}

/// A limit held against what was found. Never a PASS for a number that is not there. A worst value beyond its limit with no
/// span written is not a FAIL: it may be from the ground.
pub fn judge(l: &Limit, seen: Option<&Result<Seen, String>>, spanned: bool, first: Option<&Result<Seen, String>>, why_none: &str) -> (Option<f64>, Answer) {
    let found = if l.metric == Metric::Gap { first } else { seen };
    let Some(found) = found else { return (None, Answer::NotChecked(why_none.to_string())) };
    match found {
        Err(e) => (None, Answer::NotChecked(e.clone())),
        Ok(s) => {
            let v = match l.metric {
                Metric::Satellites | Metric::Fix => s.min,
                Metric::Hdop | Metric::Accuracy => s.max,
                Metric::Gap => s.gap,
            };
            let beyond = if l.metric.is_least() { v < l.bound } else { v > l.bound };
            if !beyond && s.hole && l.metric != Metric::Gap {
                (Some(v), Answer::NotChecked(format!("the signal has a gap of {} s: what it did there is not known", crate::plane::balance::fmt(s.gap))))
            } else if !beyond {
                (Some(v), Answer::Held)
            } else if !spanned {
                (Some(v), Answer::NotChecked("no Span is written: the worst value may be from the time on the ground before the receiver had a fix, so it proves nothing. Write Span: 30 s to 90 s, or Span: whole record".into()))
            } else {
                (Some(v), Answer::Crossed)
            }
        }
    }
}

pub fn verdicts(spec: &Spec, done: &[Done]) -> Vec<Verdict> {
    let mut out = vec![];
    for (d, r) in done.iter().zip(&spec.receivers) {
        // The gap is read from the first signal the receiver has.
        let first = d.seen.first().map(|s| &s.2);
        for l in &spec.limits {
            let kind = l.metric.kind();
            let seen = kind.and_then(|k| d.of(k));
            let none = match kind {
                Some(k) => format!("the Receiver line of {} names no {} signal", r.name, k.key()),
                None => format!("the Receiver line of {} names no signal", r.name),
            };
            let (value, answer) = judge(l, seen, spec.spanned, first, &none);
            let unit = l.metric.unit();
            let (least, most) = if l.metric.is_least() { (Some(l.bound), None) } else { (None, Some(l.bound)) };
            out.push(Verdict { place: vec![d.receiver.clone()], what: l.metric.name().into(), value, found: value.map_or(String::new(), |v| quarter_report::text(v, unit)), least, most, unit: unit.into(), answer });
        }
    }
    out
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "GPS quality".into(),
        head: ["Receiver", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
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
        title: format!("{title}: GPS quality"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Receiver".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It checks the fix the receiver reported, not the sky at the field on another day. The decision to fly is for the engineer.".into(),
        how: vec![
            "Each limit is compared with the worst value in the Span: the fewest satellites, the lowest fix type, the largest HDOP or accuracy figure, the longest time between two samples. Nothing is averaged.".into(),
            "A signal that stops before the Span ends, or begins after it starts, is Not checked: what it did in the missing time is not known. A signal with a gap longer than 3 of its usual steps, and longer than 0.1 s, cannot be PASS for the same reason. So is a signal with fewer than 3 samples in the Span, or one in a unit that is not a length.".into(),
            "A worst value beyond its limit with no Span written is Not checked, not FAIL: it may be from the ground, before the receiver had a fix. A value inside its limit over a whole record that has no such gap is a PASS.".into(),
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
        r.summary = format!("{} receivers.", done.len());
    }
    r.settings = vec![("Span".into(), match spec.span { Some((a, b)) => format!("{} s to {} s", crate::plane::balance::fmt(a), crate::plane::balance::fmt(b)), None if spec.spanned => "whole record".into(), None => "not written".into() })];
    for d in done {
        for (k, name, found) in &d.seen {
            if let Ok(s) = found {
                r.settings.push((format!("{} {}", d.receiver, k.key()), format!("{name}: {} samples, {} s to {} s", s.samples, crate::plane::balance::fmt(r9(s.first)), crate::plane::balance::fmt(r9(s.last)))));
            }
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

/// The report of a log and its gps file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Vec<Done>, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    // A last record that may be cut is minded in one place for every check of one log.
    let (spec, done, mut r) = crate::log::mind_cut(log, table, |s: &Spec, _, _, last| { let on = s.span.is_some_and(|(_, to)| to < last); (on, on) }, |log| {
        let done = run(&spec, log);
        let mut r = report(&spec, &done, sources.clone(), company, &title);
        crate::log::mind_doubts(&mut r, table, |v| {
            let d = done.iter().find(|d| d.receiver == v.place[0])?;
            // The gap is read from the first signal of the receiver.
            let kind = spec.limits.iter().find(|l| l.metric.name() == v.what).and_then(|l| l.metric.kind());
            let (_, name, _) = match kind {
                Some(k) => d.seen.iter().find(|s| s.0 == k)?,
                None => d.seen.first()?,
            };
            crate::usable::hides(log, name, spec.span)
        });
        if spec.span.is_none() {
            let names: Vec<(String, String)> = done.iter().flat_map(|d| d.seen.iter().map(|s| (s.1.clone(), s.1.clone()))).collect();
            crate::usable::tell(&mut r, log, &names);
        }
        Ok((spec.clone(), done, r))
    })?;
    if let (Some((why, all)), Some(l)) = (crate::log::half_written(text, &["accuracy", "gap"]), spec.limits.last()) {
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
        "signals": done.iter().flat_map(|d| d.seen.iter().map(move |(k, name, found)| match found {
            Ok(s) => json!({"receiver": d.receiver, "kind": k.key(), "signal": name, "min": s.min, "max": s.max, "gap_s": s.gap, "samples": s.samples}),
            Err(e) => json!({"receiver": d.receiver, "kind": k.key(), "signal": name, "not_checked": e}),
        })).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"receiver": v.place[0], "check": v.what, "value": v.value, "unit": v.unit, "least": v.least, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}

/// The longest step of a signal, in seconds, that its curve is drawn across: 3 usual steps, and never under 1 s. A limit is
/// judged by the stricter `log::allowed_gap`.
pub fn longest_step(usual: f64) -> f64 {
    (3. * usual).max(1.)
}

/// Whether a signal ("ERR.Subsys", "vehicle_command_1.command") is written when something happens or changes, and not at a
/// steady rate. A long time without a sample of it is no hole.
pub fn on_change(signal: &str) -> bool {
    let topic = signal.split(['.', '[']).next().unwrap_or(signal);
    let topic = topic.trim_end_matches(|c: char| c.is_ascii_digit()).strip_suffix('_').unwrap_or(topic);
    matches!(topic, "ERR" | "EV" | "MODE" | "MSG" | "ARM" | "CMD" | "PARM" | "event" | "vehicle_command" | "vehicle_command_ack" | "mission_result" | "geofence_result" | "parameter_update")
}
