//! The vibration of an accelerometer, held against limits that somebody wrote. The sensors and the limits are plain text beside
//! the log, so that Git shows who changed a limit:
//!
//! ```text
//! # vibe.txt, beside the log
//! Sensor: Accel | sensor_combined.accelerometer_m_s2[0] | sensor_combined.accelerometer_m_s2[1] | sensor_combined.accelerometer_m_s2[2]
//! Span: 30 s to 90 s              (the flight; "Span: whole record" when the whole record is the test)
//! Block: 1 s                      (the default)
//! Least rate: 200 Hz              (the default)
//! RMS <= 3 m/s2
//! Peak <= 15 m/s2
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! A signal whose log and name give no unit has it after a comma ("ax, g"); without one it is Not checked.
//! Each axis is cut into blocks of a second. The mean of each block is taken off (that is gravity and the slow movement of the
//! vehicle, not vibration) and what is left is the vibration. RMS is the root of the mean square of all of it. Peak is the
//! largest single value of it, either way. A limit in g is 9.80665 m/s2.
//!
//! Only whole blocks go into the RMS. The Peak is taken over every value in the Span: one in a block that was left out is
//! measured from the mean of the nearest whole block. An RMS cannot PASS when the RMS with those blocks is beyond the limit.
//!
//! A number that cannot be calculated with confidence is Not checked, with the reason, and never PASS: a log written too slowly
//! to see the motors, a log that drops samples, a unit that is not an acceleration (a unit in the heading of a table, such as "az (g)", is read), a span with no whole block, a signal that
//! is missing. An RMS with no Span written can only FAIL: the ground time before and after the flight lowers it, so a value
//! within the limit proves nothing.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::log::FlightLog;
use crate::signoff::{self, Names};
use crate::field::written;
use crate::step::{ROLES, r9};

pub const FILE: &str = "vibe.txt";
/// A metre a second squared in a g.
pub const G: f64 = 9.80665;
/// Below this many samples a second the motors' band is not seen.
pub const LEAST_RATE: f64 = crate::spectrum::MOTOR_BAND_RATE;

pub const FIRST: &str = "# Vibration of an accelerometer. One line per sensor: its name and the signals of its axes, as the log names them.\n# Write the Span of the flight, so that time on the ground does not lower the RMS. Limits: RMS and Peak, in m/s2 or g.\nSensor: Accel | sensor_combined.accelerometer_m_s2[0] | sensor_combined.accelerometer_m_s2[1] | sensor_combined.accelerometer_m_s2[2]\nSpan: 30 s to 90 s\nRMS <= 3 m/s2\nPeak <= 15 m/s2\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Rms,
    Peak,
}

impl Metric {
    pub fn name(self) -> &'static str {
        match self {
            Metric::Rms => "Vibration RMS",
            Metric::Peak => "Vibration peak",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// In m/s2.
    pub most: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub name: String,
    pub axes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub sensors: Vec<Sensor>,
    pub limits: Vec<Limit>,
    /// Seconds on the clock of the log. None for the whole record.
    pub span: Option<(f64, f64)>,
    /// Whether the file said which: "Span: whole record" counts.
    pub spanned: bool,
    pub block: f64,
    pub least_rate: f64,
    pub names: Names,
}

/// A number and its unit, split at the first letter.
pub(crate) fn split(s: &str) -> Result<(f64, String), String> {
    let t = s.trim();
    let at = t.find(|c: char| c.is_alphabetic()).unwrap_or(t.len());
    let v: f64 = t[..at].trim().parse().map_err(|_| format!("\"{t}\" is not a number with a unit"))?;
    if !v.is_finite() {
        return Err(format!("\"{t}\" is not a number"));
    }
    Ok((v, t[at..].replace(' ', "").to_lowercase()))
}

pub(crate) fn seconds(s: &str) -> Result<f64, String> {
    let (v, u) = split(s)?;
    match u.as_str() {
        "s" | "sec" | "" => Ok(v),
        "ms" => Ok(v / 1e3),
        _ => Err(format!("\"{}\": the unit {u} is not a time (s or ms)", s.trim())),
    }
}

fn acceleration(s: &str) -> Result<f64, String> {
    let (v, u) = split(s)?;
    match u.as_str() {
        "m/s2" | "m/s^2" | "m/s²" | "m/s/s" | "ms-2" => Ok(v),
        "g" => Ok(v * G),
        "" => Err(format!("\"{}\" needs a unit: m/s2 or g", s.trim())),
        _ => Err(format!("\"{}\": the unit {u} is not an acceleration (m/s2 or g)", s.trim())),
    }
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_lowercase();
    let (m, w) = [(Metric::Rms, "vibration rms"), (Metric::Peak, "vibration peak"), (Metric::Rms, "rms"), (Metric::Peak, "peak")].into_iter().find(|(_, w)| low.starts_with(w))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    let out = (|| {
        let v = rest.strip_prefix("<=").or_else(|| rest.strip_prefix('<')).ok_or_else(|| format!("\"{rest}\": a vibration limit is a most, written with <= such as 3 m/s2"))?;
        let most = acceleration(v)?;
        if most <= 0. {
            return Err(format!("\"{rest}\": the limit must be more than 0"));
        }
        Ok(Limit { metric: m, most, text: line.to_string() })
    })();
    Some(out)
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { sensors: vec![], limits: vec![], span: None, spanned: false, block: 1., least_rate: LEAST_RATE, names: signoff::read_as(&ROLES, text) };
    let (mut span_seen, mut block_seen, mut rate_seen) = (false, false, false);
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
            Some(("sensor", v)) => {
                let p: Vec<&str> = v.split('|').map(str::trim).collect();
                if !(2..=4).contains(&p.len()) || p.iter().any(|x| x.is_empty()) {
                    return Err(at("a Sensor is written as: Sensor: Accel | x signal | y signal | z signal (one to three axes)".into()));
                }
                if s.sensors.iter().any(|x| x.name.eq_ignore_ascii_case(p[0])) {
                    return Err(at(format!("the sensor \"{}\" is written twice", p[0])));
                }
                s.sensors.push(Sensor { name: p[0].into(), axes: p[1..].iter().map(|x| x.to_string()).collect() });
            }
            Some(("span", v)) => {
                if std::mem::replace(&mut span_seen, true) {
                    return Err(at("Span is written twice".into()));
                }
                if v.eq_ignore_ascii_case("whole record") || v.eq_ignore_ascii_case("whole") {
                    s.spanned = true;
                } else {
                    let (a, b) = v.split_once(" to ").or_else(|| v.split_once("..")).ok_or_else(|| at("a Span is written as 30 s to 90 s, or whole record".into()))?;
                    // "30..90 s": the unit stands at the end and is for both.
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
            Some(("block", v)) => {
                if std::mem::replace(&mut block_seen, true) {
                    return Err(at("Block is written twice".into()));
                }
                s.block = seconds(v).map_err(&at)?;
                if s.block < 0.1 || s.block > 60. {
                    return Err(at("a block is from 0.1 s to 60 s".into()));
                }
            }
            Some(("least rate", v)) => {
                if std::mem::replace(&mut rate_seen, true) {
                    return Err(at("Least rate is written twice".into()));
                }
                let (x, u) = split(v).map_err(&at)?;
                if x <= 0. || !["hz", ""].contains(&u.as_str()) {
                    return Err(at("Least rate is a number of Hz, such as 200 Hz".into()));
                }
                s.least_rate = x;
            }
            _ => match limit(line) {
                Some(Ok(l)) => s.limits.push(l),
                Some(Err(e)) => return Err(at(e)),
                None => return Err(at(format!("cannot read \"{line}\""))),
            },
        }
    }
    if s.sensors.is_empty() {
        return Err("it has no sensor. Write a line such as: Sensor: Accel | x signal | y signal | z signal".into());
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: RMS <= 3 m/s2".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// What was found on one axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// m/s2.
    pub rms: f64,
    pub peak: f64,
    pub rate: f64,
    pub blocks: usize,
    pub samples: usize,
    /// The RMS of every sample in the Span, the blocks that are not whole too. It never makes a FAIL; it can stop a PASS.
    pub rms_all: f64,
}

impl Measured {
    pub fn of(&self, m: Metric) -> f64 {
        match m {
            Metric::Rms => self.rms,
            Metric::Peak => self.peak,
        }
    }
}

/// The factor from the unit that a log or a heading gives to m/s2, when it is an acceleration.
fn to_m_s2(unit: &str) -> Option<f64> {
    match unit.to_lowercase().replace(' ', "").as_str() {
        "m/s2" | "m/s^2" | "m/s²" | "m/s/s" | "ms-2" => Some(1.),
        "g" => Some(G),
        _ => None,
    }
}

/// Works out one axis between two times. `Err` when nothing of it can be told, with the reason.
pub fn measure(t: &[f64], v: &[f64], span: Option<(f64, f64)>, block: f64, least_rate: f64) -> Result<Measured, String> {
    if t.len() != v.len() {
        return Err("the signal is damaged: its times and values differ in number".into());
    }
    // A damaged time stamp is never left out quietly: a time that is not a number would fall out of the span unseen.
    if t.iter().any(|t| !t.is_finite()) {
        return Err("the signal has a time that is not a number".into());
    }
    let (from, to) = span.unwrap_or((f64::MIN, f64::MAX));
    let at: Vec<(f64, f64)> = t.iter().zip(v).filter(|(t, _)| **t >= from && **t <= to).map(|(t, v)| (*t, *v)).collect();
    if at.iter().any(|(_, v)| !v.is_finite()) {
        return Err("the signal has a value that is not a number".into());
    }
    if at.len() < 32 {
        return Err(format!("only {} samples in the span", at.len()));
    }
    // An accelerometer that works always shows some noise. One that has stopped gives an RMS of 0, which is within every limit.
    if at.windows(2).all(|w| w[0].1 == w[1].1) {
        return Err("the signal never changes in the span, as of a sensor that has stopped, so it shows no vibration to judge".into());
    }
    let mut steps: Vec<f64> = at.windows(2).map(|w| w[1].0 - w[0].0).collect();
    if steps.iter().any(|d| *d <= 0.) {
        return Err("the times of the signal do not rise".into());
    }
    let gaps = steps.iter().filter(|d| **d > 0.).count();
    steps.sort_by(f64::total_cmp);
    let dt = steps[steps.len() / 2];
    let rate = 1. / dt;
    if rate < least_rate {
        return Err(format!("the signal is written at {rate:.0} samples a second, under the {least_rate:.0} needed: a log this slow does not show the vibration of the motors"));
    }
    let dropped = steps.iter().filter(|d| **d > 3. * dt).count();
    if dropped * 20 > gaps {
        return Err(format!("the log drops samples: {dropped} of {gaps} steps are more than three times the usual step, so the vibration is not all in it"));
    }
    // Gaps by time, not by count: one long hole is one step. The ends of the span count too, so a span the log does not cover
    // is a gap. Time missing is any step beyond three usual steps.
    let (first, last) = (at[0].0, at[at.len() - 1].0);
    let mut holes: Vec<f64> = at.windows(2).map(|w| w[1].0 - w[0].0).filter(|d| *d > 3. * dt).collect();
    if let Some((a, b)) = span {
        holes.extend([first - a, b - last].into_iter().filter(|d| *d > 3. * dt));
    }
    let length = span.map_or(last - first, |(a, b)| b - a);
    let longest = holes.iter().copied().fold(0., f64::max);
    if longest > block {
        return Err(format!("the log has a gap of {} s in the span, longer than one block of {block} s: the vibration in it is not known", crate::plane::balance::fmt(r9(longest))));
    }
    let missing: f64 = holes.iter().sum();
    if missing > 0.05 * length {
        return Err(format!("the log misses {} s of the {} s span, more than 5 %: the vibration is not all in it", crate::plane::balance::fmt(r9(missing)), crate::plane::balance::fmt(r9(length))));
    }
    // A record far longer than any flight is a damaged time stamp; it would also overflow the count of blocks.
    if !(length / block < 1e8) {
        return Err("the times of the signal span more than any flight: a time stamp is damaged".into());
    }
    // The blocks. One that has fewer than nine tenths of its samples is not whole.
    let t0 = at[0].0;
    let mut blocks: Vec<Vec<f64>> = vec![];
    for (t, x) in &at {
        let b = ((t - t0) / block + 1e-9).floor() as usize;
        if blocks.len() <= b {
            blocks.resize(b + 1, vec![]);
        }
        blocks[b].push(*x);
    }
    let need = (0.9 * block * rate).ceil() as usize;
    let means: Vec<Option<f64>> = blocks.iter().map(|b| (b.len() >= need).then(|| b.iter().sum::<f64>() / b.len() as f64)).collect();
    let whole: Vec<(usize, f64)> = means.iter().enumerate().filter_map(|(i, m)| m.map(|m| (i, m))).collect();
    if whole.is_empty() {
        return Err(format!("the span holds no whole block of {block} s"));
    }
    // The RMS is of the whole blocks. The peak is of every sample: a block that is not whole (the last part of a second, a
    // second with rows missing) is measured from the mean of the nearest whole block, since its own few samples are no mean.
    let (mut sum, mut n, mut peak) = (0., 0usize, 0f64);
    let mut mean_of = vec![0.; blocks.len()];
    for (i, b) in blocks.iter().enumerate() {
        let k = whole.partition_point(|w| w.0 < i);
        let near = [k.checked_sub(1), Some(k)].into_iter().flatten().filter_map(|k| whole.get(k)).min_by_key(|w| w.0.abs_diff(i));
        let m = means[i].unwrap_or_else(|| near.map_or(0., |w| w.1));
        mean_of[i] = m;
        for x in b {
            let d = x - m;
            peak = peak.max(d.abs());
            if means[i].is_some() {
                sum += d * d;
                n += 1;
            }
        }
    }
    // For every sample: each counts by the time to the next one, not as one row. Loud time that lost half its rows is no
    // shorter for it. A hole counts 3 steps at most.
    let (mut sum_all, mut time_all) = (0., 0.);
    for (i, (t, x)) in at.iter().enumerate() {
        let covers = at.get(i + 1).map_or(1. / rate, |next| (next.0 - t).min(3. / rate));
        let d = x - mean_of[((t - t0) / block + 1e-9).floor() as usize];
        sum_all += covers * d * d;
        time_all += covers;
    }
    // By blocks as well: a hole in a loud block has no rows to count, and the block still lasted as long. The larger of the
    // two stands against the limit; it can only stop a PASS.
    let end = at[at.len() - 1].0 - t0 + 1. / rate;
    let (mut sum_blocks, mut time_blocks) = (0., 0.);
    for (i, b) in blocks.iter().enumerate().filter(|(_, b)| !b.is_empty()) {
        let covers = (end - i as f64 * block).clamp(0., block);
        sum_blocks += covers * b.iter().map(|x| (x - mean_of[i]).powi(2)).sum::<f64>() / b.len() as f64;
        time_blocks += covers;
    }
    let all = (sum_all / time_all).max(sum_blocks / time_blocks).sqrt();
    Ok(Measured { rms: r9((sum / n as f64).sqrt()), peak: r9(peak), rate, blocks: whole.len(), samples: n, rms_all: r9(all) })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub sensor: String,
    pub axis: String,
    pub found: Result<Measured, String>,
}

/// Every axis of every sensor of the spec, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    let mut out = vec![];
    for s in &spec.sensors {
        for a in &s.axes {
            let found = written(log, a).and_then(|(x, name, unit)| {
                // The unit that the check file writes after a comma, the one of the log and the one in the name, such as "az (g)".
                // With none of them it is asked for: 0.5 g read as 0.5 m/s2 would pass a limit of 3 m/s2.
                let mut per: Option<f64> = None;
                for (who, unit) in [("the check file gives", unit.map(str::to_string)), ("the log gives", log.units.get(name).cloned()), ("its heading says", crate::field::heading_unit(name))] {
                    let Some(u) = unit.filter(|u| !u.trim().is_empty()) else { continue };
                    let f = to_m_s2(&u).ok_or_else(|| format!("{who} the unit {u} for this signal, not an acceleration in m/s2 or g"))?;
                    if per.is_some_and(|p| p != f) {
                        return Err("the units given for this signal are different, so nothing is judged".to_string());
                    }
                    per = Some(f);
                }
                let per = per.or_else(|| crate::field::known_unit(log, name).and_then(to_m_s2)).ok_or_else(|| format!("the unit of \"{name}\" is not in the log or the file. Write it after a comma, such as {name}, m/s2"))?;
                let v: Vec<f64> = x.v.iter().map(|v| v * per).collect();
                measure(&x.t, &v, spec.span, spec.block, spec.least_rate)
            });
            out.push(Done { sensor: s.name.clone(), axis: a.clone(), found });
        }
    }
    out
}

/// A limit held against what was found. Never a PASS for a number that is not there, nor for an RMS with no span.
pub fn judge(l: &Limit, v: &Result<Measured, String>, spanned: bool) -> (Option<f64>, Answer) {
    match v {
        Err(e) => (None, Answer::NotChecked(e.clone())),
        Ok(m) => {
            let v = m.of(l.metric);
            if v > l.most {
                (Some(v), Answer::Crossed)
            } else if l.metric == Metric::Rms && !spanned {
                (Some(v), Answer::NotChecked("no Span is written: the time on the ground before and after the flight lowers the RMS, so a value within the limit proves nothing. Write Span: 30 s to 90 s, or Span: whole record".into()))
            } else if l.metric == Metric::Rms && m.rms_all > l.most {
                (Some(v), Answer::NotChecked(format!("with the blocks that the RMS leaves out, it is {} m/s2, beyond the limit", crate::plane::balance::fmt(m.rms_all))))
            } else {
                (Some(v), Answer::Held)
            }
        }
    }
}

pub fn verdicts(spec: &Spec, done: &[Done]) -> Vec<Verdict> {
    let mut out = vec![];
    for d in done {
        for l in &spec.limits {
            let (value, answer) = judge(l, &d.found, spec.spanned);
            out.push(Verdict { place: vec![d.sensor.clone(), d.axis.clone()], what: l.metric.name().into(), value, found: value.map_or(String::new(), |v| quarter_report::text(v, "m/s²")), least: None, most: Some(l.most), unit: "m/s²".into(), answer });
        }
    }
    out
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Vibration".into(),
        head: ["Sensor", "Axis", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place[0].clone()), Cell::from(v.place[1].clone()), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(v.range()), Cell::from(if v.value.is_some() { v.margin_text() } else { String::new() }), Cell::from(result)]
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
        title: format!("{title}: vibration"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Sensor".into(), "Axis".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It checks the vibration the log holds, not the airframe in every condition. The decision to fly is for the engineer.".into(),
        how: vec![
            format!("Each axis is cut into blocks of {} s. A block with fewer than nine tenths of its samples is not used for the RMS. The mean of each block is taken off, which removes gravity and the slow movement of the vehicle, and what is left is the vibration.", crate::plane::balance::fmt(spec.block)),
            "RMS is the root of the mean square of all that is left. Peak is the largest single value of it, up or down, over every sample in the Span: one in a block that the RMS does not use is measured from the mean of the nearest block that it does use. An RMS is not PASS when those samples would put it beyond its limit. A g is 9.80665 m/s2, in a limit and in a signal whose heading says g.".into(),
            format!("A log written under {} samples a second, or one that drops samples, is Not checked: it would hide the vibration of the motors. An RMS with no Span can only FAIL, never PASS.", crate::plane::balance::fmt(spec.least_rate)),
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
    r.settings = vec![
        ("Span".into(), match spec.span { Some((a, b)) => format!("{} s to {} s", crate::plane::balance::fmt(a), crate::plane::balance::fmt(b)), None if spec.spanned => "whole record".into(), None => "not written".into() }),
        ("Block".into(), format!("{} s", crate::plane::balance::fmt(spec.block))),
    ];
    for d in done {
        if let Ok(m) = &d.found {
            r.settings.push((format!("{} {}", d.sensor, d.axis), format!("{} blocks, {} samples at {:.0} a second", m.blocks, m.samples, m.rate)));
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

/// The report of a log and its vibe file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Vec<Done>, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    // A last record that may be cut is minded in one place for every check of one log.
    let (spec, done, mut r) = crate::log::mind_cut(log, table, |s: &Spec, _, _, last| { let on = s.span.is_some_and(|(_, to)| to < last); (on, on) }, |log| {
        let done = run(&spec, log);
        let mut r = report(&spec, &done, sources.clone(), company, &title);
        // The place of a verdict is the sensor and its signal.
        crate::log::mind_doubts(&mut r, table, |v| crate::usable::hides(log, v.place.get(1)?, spec.span));
        if spec.span.is_none() {
            let names: Vec<(String, String)> = r.verdicts.iter().filter_map(|v| v.place.get(1)).map(|n| (n.clone(), n.clone())).collect();
            crate::usable::tell(&mut r, log, &names);
        }
        Ok((spec.clone(), done, r))
    })?;
    if let Some((why, true)) = crate::log::half_written(text, &[]) {
        crate::log::mind_doubts(&mut r, table, |_| Some(why.clone()));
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
        "block_s": spec.block,
        "axes": done.iter().map(|d| match &d.found {
            Ok(m) => json!({"sensor": d.sensor, "axis": d.axis, "rms_m_s2": m.rms, "peak_m_s2": m.peak, "rate_hz": m.rate, "blocks": m.blocks}),
            Err(e) => json!({"sensor": d.sensor, "axis": d.axis, "not_checked": e}),
        }).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"sensor": v.place[0], "axis": v.place[1], "check": v.what, "value": v.value, "unit": v.unit, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
