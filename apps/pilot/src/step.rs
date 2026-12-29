//! The step response of a control loop, held against limits that somebody wrote. The loop is a command and the signal that
//! follows it: a roll setpoint and the roll, a joint command and the joint, a speed demand and the speed. The limits and the
//! loops are plain text beside the log, so that Git shows who changed a limit:
//!
//! ```text
//! # step.txt, beside the log
//! Loop: Roll | vehicle_attitude_setpoint.roll, ° | vehicle_attitude.roll, °
//! Step at: 12.5 s                 (only when the command steps more than once)
//! Settling band: 2 %              (the default)
//! Rise time <= 0.30 s
//! Overshoot <= 10 %
//! Settling time <= 1.2 s
//! Final error <= 2 %
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! Rise time is from 10 to 90 % of the way from where the response was to where it ended. Overshoot is the part of the
//! peak beyond the end value, in percent of that way. Settling time is from the step until the response stays within the
//! band of the end value. Final error is the distance of the end value from the command, in percent of the step: it is only
//! meant for a loop whose response is in the unit of its command.
//!
//! A number that cannot be calculated with confidence is Not checked, with the reason, and never PASS: a command that does not
//! make one clean step, a response that is still moving when the record ends, a gap in the response, noise as large as the step. A response that
//! moves the other way from its command gets no rise, overshoot or settling time: those are Not checked, and its final error
//! is the distance from the command, which a written limit then FAILs.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::field;
use crate::log::{FlightLog, Series};
use crate::signoff::{self, Names};

/// The file beside the log. `NAME.step.txt` for `NAME.ulg` is read first, when there is one.
pub const FILE: &str = "step.txt";

pub const ROLES: [&str; 3] = ["Tested by", "Checked by", "Approved by"];

/// Where the rise begins and ends, as a part of the way.
const LO: f64 = 0.1;
const HI: f64 = 0.9;

/// What a new file starts with.
pub const FIRST: &str = "# Step response of a control loop. One line per loop: its name, its command and its response, as the log names them.\n# Limits: Rise time, Overshoot, Settling time, Final error. A limit that is not written is not checked.\nLoop: Roll | vehicle_attitude_setpoint.roll, ° | vehicle_attitude.roll, °\nSettling band: 2 %\nRise time <= 0.3 s\nOvershoot <= 10 %\nSettling time <= 1.5 s\nFinal error <= 2 %\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Rise,
    Overshoot,
    Settling,
    Error,
}

impl Metric {
    pub const ALL: [Metric; 4] = [Metric::Rise, Metric::Overshoot, Metric::Settling, Metric::Error];

    pub fn name(self) -> &'static str {
        match self {
            Metric::Rise => "Rise time (10 to 90 %)",
            Metric::Overshoot => "Overshoot",
            Metric::Settling => "Settling time",
            Metric::Error => "Final error",
        }
    }

    fn words(self) -> &'static [&'static str] {
        match self {
            Metric::Rise => &["rise time"],
            Metric::Overshoot => &["overshoot"],
            Metric::Settling => &["settling time"],
            Metric::Error => &["final error", "steady-state error", "steady state error"],
        }
    }

    pub fn unit(self) -> &'static str {
        if matches!(self, Metric::Rise | Metric::Settling) { "s" } else { "%" }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// In seconds or percent.
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub name: String,
    pub command: String,
    pub response: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub loops: Vec<Loop>,
    pub limits: Vec<Limit>,
    /// Percent of the way. 2 unless written.
    pub band: f64,
    /// Seconds on the clock of the log.
    pub at: Option<f64>,
    pub names: Names,
}

/// A number with its unit: "0.3 s", "300ms", "10 %". The unit is lower case, "" when there is none.
fn number(s: &str) -> Result<(f64, String), String> {
    let t = s.trim();
    let ulen: usize = t.chars().rev().take_while(|c| c.is_alphabetic() || *c == '%' || *c == 'µ').map(char::len_utf8).sum();
    let (n, u) = t.split_at(t.len() - ulen);
    let v: f64 = n.trim().parse().map_err(|_| format!("\"{t}\" is not a number with a unit"))?;
    if !v.is_finite() {
        return Err(format!("\"{t}\" is not a number"));
    }
    Ok((v, u.trim().to_lowercase()))
}

fn quantity(s: &str, m: Metric) -> Result<f64, String> {
    let (v, u) = number(s)?;
    if m.unit() == "%" {
        return match u.as_str() {
            "%" => Ok(v),
            "" => Err(format!("\"{}\" needs a unit: %", s.trim())),
            _ => Err(format!("\"{}\": {} is a percent of the step, so write %", s.trim(), m.name().to_lowercase())),
        };
    }
    match u.as_str() {
        "s" | "sec" => Ok(v),
        "ms" => Ok(v / 1e3),
        "us" | "µs" => Ok(v / 1e6),
        "" => Err(format!("\"{}\" needs a unit: s or ms", s.trim())),
        _ => Err(format!("\"{}\": the unit {u} is not a time (s or ms)", s.trim())),
    }
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_lowercase();
    let (m, rest) = Metric::ALL.iter().find_map(|m| m.words().iter().find(|w| low.starts_with(**w)).map(|w| (*m, line[w.len()..].trim_start_matches([' ', ':']).trim())))?;
    let both = |a: &str, b: &str| -> Result<(Option<f64>, Option<f64>), String> {
        let (a, b) = (quantity(a, m)?, quantity(b, m)?);
        if a > b { Err(format!("\"{rest}\": the least is more than the most")) } else { Ok((Some(a), Some(b))) }
    };
    let out = (|| {
        let (least, most) = if let Some(v) = rest.strip_prefix("<=").or_else(|| rest.strip_prefix('<')) {
            (None, Some(quantity(v, m)?))
        } else if let Some(v) = rest.strip_prefix(">=").or_else(|| rest.strip_prefix('>')) {
            (Some(quantity(v, m)?), None)
        } else if let Some((a, b)) = rest.split_once("..") {
            // "0.1..0.3 s": the unit stands at the end and is for both.
            let u = number(b)?.1;
            let a = if number(a).is_ok_and(|x| x.1.is_empty()) { format!("{a}{u}") } else { a.to_string() };
            both(&a, b)?
        } else {
            return Err(format!("\"{rest}\" needs <= or >= or a range such as 0.1..0.3 s"));
        };
        Ok(Limit { metric: m, least, most, text: line.to_string() })
    })();
    Some(out)
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { loops: vec![], limits: vec![], band: 2., at: None, names: signoff::read_as(&ROLES, text) };
    let (mut command, mut response): (Option<String>, Option<String>) = (None, None);
    let (mut band_seen, mut at_seen) = (false, false);
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let at = |m: String| format!("line {n}: {m}");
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
            Some(("loop", v)) => {
                let p: Vec<&str> = v.split('|').map(str::trim).collect();
                if p.len() != 3 || p.iter().any(|x| x.is_empty()) {
                    return Err(at("a Loop is written as: Loop: Roll | command signal | response signal".into()));
                }
                if s.loops.iter().any(|l| l.name.eq_ignore_ascii_case(p[0])) {
                    return Err(at(format!("the loop \"{}\" is written twice", p[0])));
                }
                s.loops.push(Loop { name: p[0].into(), command: p[1].into(), response: p[2].into() });
            }
            Some(("command", v)) if !v.is_empty() => command = Some(v.into()),
            Some(("response", v)) if !v.is_empty() => response = Some(v.into()),
            Some(("step at", v)) => {
                if std::mem::replace(&mut at_seen, true) {
                    return Err(at("Step at is written twice".into()));
                }
                let (x, u) = number(v).map_err(at)?;
                s.at = Some(match u.as_str() {
                    "s" | "" => x,
                    "ms" => x / 1e3,
                    _ => return Err(format!("line {n}: the unit {u} is not a time (s or ms)")),
                });
            }
            Some(("settling band", v)) => {
                if std::mem::replace(&mut band_seen, true) {
                    return Err(at("the settling band is written twice".into()));
                }
                let (x, u) = number(v).map_err(at)?;
                if u != "%" || x <= 0. || x > 50. {
                    return Err(format!("line {n}: the settling band is a percent of the step, more than 0 and at most 50, such as 2 %"));
                }
                s.band = x;
            }
            _ => match limit(line) {
                Some(Ok(l)) => s.limits.push(l),
                Some(Err(e)) => return Err(at(e)),
                None => return Err(at(format!("cannot read \"{line}\""))),
            },
        }
    }
    match (command, response) {
        (Some(c), Some(r)) => {
            if s.loops.iter().any(|l| l.name == "Step") {
                return Err("the loop \"Step\" is written twice".into());
            }
            s.loops.push(Loop { name: "Step".into(), command: c, response: r });
        }
        (None, None) => {}
        _ => return Err("Command and Response go together: write both".into()),
    }
    if s.loops.is_empty() {
        return Err("it has no loop. Write a line such as: Loop: Roll | command signal | response signal".into());
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Rise time <= 0.3 s".into());
    }
    Ok(s)
}

/// The file with the names written into it: in the lines that are there, else at the end. Everything else stays.
pub fn with_names(text: &str, n: &Names) -> String {
    let lines: Vec<String> = signoff::write_as(&ROLES, n).lines().map(String::from).collect();
    let (mut out, mut done) = (vec![], [false; 3]);
    for l in text.lines() {
        let t = l.trim_start();
        let at = if t.starts_with('#') { None } else { ROLES.iter().position(|r| t.split_once(':').is_some_and(|(a, _)| a.trim().eq_ignore_ascii_case(r))) };
        match at {
            Some(i) if !done[i] => {
                out.push(lines[i].clone());
                done[i] = true;
            }
            Some(_) => {}
            None => out.push(l.to_string()),
        }
    }
    out.extend((0..3).filter(|i| !done[*i]).map(|i| lines[i].clone()));
    out.join("\n") + "\n"
}

/// What was found in one loop. Each number is the value or the reason it could not be worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// When the command stepped, on the clock of the log.
    pub at: f64,
    /// The command before and after.
    pub from: f64,
    pub to: f64,
    /// The response before the step, and where it ended.
    pub start: f64,
    pub end: f64,
    pub rise: Result<f64, String>,
    /// Percent of the way.
    pub overshoot: Result<f64, String>,
    pub settling: Result<f64, String>,
    /// Percent of the step.
    pub error: Result<f64, String>,
}

impl Measured {
    pub fn of(&self, m: Metric) -> &Result<f64, String> {
        match m {
            Metric::Rise => &self.rise,
            Metric::Overshoot => &self.overshoot,
            Metric::Settling => &self.settling,
            Metric::Error => &self.error,
        }
    }
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn spread(v: &[f64]) -> f64 {
    let m = mean(v);
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / v.len() as f64).sqrt()
}

/// Whether a stretch of the response stands still: its two halves agree to half the band, or to what its noise allows.
fn at_rest(v: &[f64], band_abs: f64) -> bool {
    let (h1, h2) = v.split_at(v.len() / 2);
    if h1.is_empty() || h2.is_empty() {
        return false;
    }
    let allowed = (0.5 * band_abs).max(4. * spread(v) * (2. / h1.len().min(h2.len()) as f64).sqrt());
    (mean(h2) - mean(h1)).abs() <= allowed
}

/// Whether the last part of the response, `v`, is its end value. A slow drift goes on after the record, so the part of the same length
/// before it, `prev`, may differ by only an eighth of the band, and by twice what the noise explains. The response may not still swing
/// either. `rest` is how much it moved before the step: a loop that shakes all the time has not to stand more still at the end.
fn ended(prev: &[f64], v: &[f64], band_abs: f64, rest: f64) -> bool {
    if prev.is_empty() || v.len() < 2 {
        return false;
    }
    // The noise from sample to sample, or that before the step: a drift or a new swing is hardly in it, as it is in the spread.
    let jitter = (v.windows(2).map(|w| (w[1] - w[0]) * (w[1] - w[0])).sum::<f64>() / (v.len() - 1) as f64 / 2.).sqrt().max(rest);
    let noise = jitter * (2. / prev.len().min(v.len()) as f64).sqrt();
    (mean(v) - mean(prev)).abs() <= 0.125 * band_abs + 2. * noise && spread(v) <= 0.5 * band_abs + 1.5 * jitter
}

/// To a billionth, so that a sum of floats that ought to be exactly the limit is not one ten-billionth beyond it.
pub(crate) fn r9(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

/// Works out the step of one loop. `Err` when nothing of it can be told, with the reason.
pub fn measure(cmd: &Series, resp: &Series, at: Option<f64>, band: f64) -> Result<Measured, String> {
    if cmd.t.len() < 3 || cmd.t.len() != cmd.v.len() {
        return Err("the command has fewer than 3 samples".into());
    }
    if resp.t.len() != resp.v.len() {
        return Err("the response is damaged: its times and values differ in number".into());
    }
    if cmd.v.iter().chain(&resp.v).any(|v| !v.is_finite()) {
        return Err("the command or the response has a value that is not a number".into());
    }
    let n = cmd.t.len();
    // Where the command steps: the sample at which its value is new.
    let k = match at {
        Some(t) => {
            let k = cmd.t.partition_point(|x| *x < t);
            if k == 0 || k >= n {
                return Err(format!("the command has no samples on both sides of {t} s"));
            }
            // A command that changes a little before the written time: the nearer of the two samples of the step.
            if cmd.v[k] == cmd.v[k - 1] {
                return Err(format!("the command does not change at {t} s"));
            }
            k
        }
        None => {
            let jumps: Vec<(usize, f64)> = (1..n).map(|i| (i, (cmd.v[i] - cmd.v[i - 1]).abs())).collect();
            let (k, big) = jumps.iter().copied().fold((0, 0.), |a, b| if b.1 > a.1 { b } else { a });
            if big <= 0. {
                return Err("the command never changes".into());
            }
            let (lo, hi) = cmd.v.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
            if big < 0.5 * (hi - lo) {
                return Err("the command does not make one clean step: it moves in small parts".into());
            }
            let more: Vec<String> = jumps.iter().filter(|j| j.0 != k && j.1 >= 0.5 * big).map(|j| format!("{:.3} s", cmd.t[j.0])).collect();
            if !more.is_empty() {
                return Err(format!("the command steps more than once (at {:.3} s and at {}). Write which one: Step at: {:.3} s", cmd.t[k], more.join(", "), cmd.t[k]));
            }
            k
        }
    };
    let (ts, c0, c1) = (cmd.t[k], cmd.v[k - 1], cmd.v[k]);
    let a = c1 - c0;
    // The step is over when the command leaves its new level, or when the response ends.
    let last = *resp.t.last().ok_or("the response has no samples")?;
    let stop = (k + 1..n).find(|j| (cmd.v[*j] - c1).abs() > 0.05 * a.abs()).map_or(last, |j| cmd.t[j].min(last));
    // Where the response began: the last quarter of the time before the step, so that an earlier step does not count.
    let first = resp.t.first().copied().unwrap_or(ts);
    let since = ts - 0.25 * (ts - first);
    let before: Vec<f64> = resp.t.iter().zip(&resp.v).filter(|(t, _)| **t < ts && **t >= since).map(|(_, v)| *v).collect();
    let (wt, wv): (Vec<f64>, Vec<f64>) = resp.t.iter().zip(&resp.v).filter(|(t, _)| **t >= ts && **t <= stop).map(|(t, v)| (*t, *v)).unzip();
    if before.len() < 3 {
        return Err(format!("the response has fewer than 3 samples before the step at {ts:.3} s, so where it started is not known"));
    }
    if wt.len() < 20 {
        return Err(format!("the response has {} samples after the step at {ts:.3} s: it needs 20", wt.len()));
    }
    // What the response did where the log has no samples is not known: an overshoot in a dropout would be left out of the peak,
    // and a straight line across it would give a rise time that nobody measured.
    let seen: Vec<f64> = resp.t.iter().copied().filter(|t| *t >= since && *t <= stop).collect();
    let most = crate::log::allowed_gap(crate::field::median_step(&seen).unwrap_or(0.));
    if let Some(w) = seen.windows(2).find(|w| w[1] - w[0] > most) {
        return Err(format!("the response has no samples from {:.3} s to {:.3} s, so what it did there is not known", w[0], w[1]));
    }
    let y0 = mean(&before);
    let noise = spread(&before);
    // The last fifth of the time after the step is where it should have settled.
    let from = wt[wt.len() - 1] - 0.2 * (wt[wt.len() - 1] - ts);
    let tail: Vec<f64> = wt.iter().zip(&wv).filter(|(t, _)| **t >= from).map(|(_, v)| *v).collect();
    if tail.len() < 5 {
        return Err("the response has fewer than 5 samples at the end of the step".into());
    }
    let fifth = wt[wt.len() - 1] - from;
    let prev: Vec<f64> = wt.iter().zip(&wv).filter(|(t, _)| **t >= from - fifth && **t < from).map(|(_, v)| *v).collect();
    let yf = mean(&tail);
    let dy = yf - y0;
    if dy.abs() < 1e-12 {
        return Err("the response did not move".into());
    }
    let beyond = wv.iter().map(|v| (v - y0).abs()).fold(0., f64::max);
    if beyond > 5. * dy.abs() {
        return Err("the response goes far beyond where it ends and comes back: that is a disturbance, not a step response".into());
    }
    let band_abs = band / 100. * dy.abs();
    if !at_rest(&before, band_abs) {
        return Err("the response is not at rest before the step, so where it started is not known".into());
    }
    // Is the end value an end value? The tail must stand still and agree with the fifth before it, and the way to 90 % must be short
    // against the time before the tail: a record that ends at a crest stands still for a moment too.
    let sigma = spread(&tail);
    let arrived = wt.iter().zip(&wv).find(|(_, v)| (**v - y0) / dy >= HI).map_or(last, |(t, _)| *t);
    if !ended(&prev, &tail, band_abs, noise) || from - ts < 2. * (arrived - ts) {
        return Err("the response is still moving or swinging when the record ends, or the record is too short after the step, so its end value is not known".into());
    }
    // The response must move the way it was commanded. A loop that moves against its command has no rise, overshoot or
    // settling to speak of, however clean its curve: those are measured against the commanded direction or not at all.
    if dy * a < 0. {
        let why = format!("the response moves the wrong way: the command steps by {:.3}, the response by {:.3}", a, dy);
        let error = Ok(r9((c1 - yf).abs() / a.abs() * 100.));
        return Ok(Measured { at: ts, from: c0, to: c1, start: y0, end: yf, rise: Err(why.clone()), overshoot: Err(why.clone()), settling: Err(why), error });
    }
    let r: Vec<f64> = wv.iter().map(|v| (v - y0) / dy).collect();
    let loud = || (3. * noise > 0.05 * dy.abs()).then(|| format!("the noise before the step (3 sigma {:.3}) is large against the step ({:.3})", 3. * noise, dy.abs()));
    let rise = (|| {
        if let Some(e) = loud() {
            return Err(e);
        }
        let i = r.iter().position(|x| *x >= LO).ok_or("the response never reaches 10 %")?;
        if i == 0 {
            return Err("the response is past 10 % at the first sample after the step".into());
        }
        let cross = |i: usize, level: f64| wt[i - 1] + (wt[i] - wt[i - 1]) * (level - r[i - 1]) / (r[i] - r[i - 1]);
        let j = (i..r.len()).find(|j| r[*j] >= HI).ok_or("the response never reaches 90 %")?;
        Ok(r9(cross(j, HI) - cross(i, LO)))
    })();
    let overshoot = match loud() {
        Some(e) => Err(e),
        None => Ok(r9(((r.iter().copied().fold(f64::MIN, f64::max) - 1.).max(0.)) * 100.)),
    };
    let settling = (|| {
        if 3. * sigma > band_abs {
            return Err(format!("the noise at the end (3 sigma {:.3}) is larger than the settling band ({:.3})", 3. * sigma, band_abs));
        }
        let out = |x: f64| (x - 1.).abs() > band / 100.;
        let Some(i) = r.iter().rposition(|x| out(*x)) else { return Ok(0.) };
        if i + 1 >= r.len() {
            return Err("the response is still outside the band at the end of the record".into());
        }
        let bound = if r[i] > 1. { 1. + band / 100. } else { 1. - band / 100. };
        let t = wt[i] + (wt[i + 1] - wt[i]) * (r[i] - bound) / (r[i] - r[i + 1]);
        Ok(r9(t - ts))
    })();
    let error = Ok(r9((c1 - yf).abs() / a.abs() * 100.));
    Ok(Measured { at: ts, from: c0, to: c1, start: y0, end: yf, rise, overshoot, settling, error })
}

/// A signal by the name that the file gives it: exactly, else without regard to case when only one fits.
pub(crate) fn signal<'a>(log: &'a FlightLog, name: &str) -> Result<&'a Series, String> {
    if let Some(s) = log.signals.get(name).filter(|s| !s.v.is_empty()) {
        return Ok(s);
    }
    let same: Vec<_> = log.signals.iter().filter(|(n, s)| !s.v.is_empty() && n.eq_ignore_ascii_case(name)).collect();
    match same.as_slice() {
        [(_, s)] => Ok(s),
        [] => Err(crate::field::missing(log, name)),
        _ => Err(format!("more than one signal is named \"{name}\" when case is not told apart")),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub name: String,
    pub command: String,
    pub response: String,
    pub found: Result<Measured, String>,
}

/// The command and the response of a loop, each as "name" or "name, unit". A unit that is written has to be the one of the
/// log, and the two of a loop have to be the same: the final error holds one against the other.
fn both<'a>(log: &'a FlightLog, l: &Loop) -> Result<(&'a Series, &'a Series), String> {
    let ((c, cn, cu), (r, rn, ru)) = (field::written(log, &l.command)?, field::written(log, &l.response)?);
    if std::ptr::eq(c, r) {
        return Err(format!("\"{}\" is named as the command and as the response, so the response always follows it and proves nothing. Name the response that the log holds", l.response));
    }
    if cu.is_some() || ru.is_some() {
        let unit = |name: &str, written: Option<&str>| match (written, field::signal_unit(log, name, written)) {
            (Some(_), Err(e)) => Err(e.replace("the command line", "the check file")),
            (_, u) => Ok(u.ok()),
        };
        if let (Some(a), Some(b)) = (unit(cn, cu)?, unit(rn, ru)?) {
            if !field::agree(&a, &b) {
                return Err(format!("the command is in {} and the response in {}: a loop needs both in one unit", a.text, b.text));
            }
        }
    }
    Ok((c, r))
}

/// Why the end of a step is not known: the response stops while the command still holds its new level and the log goes on.
fn unseen(c: &Series, r: &Series, m: &Measured) -> Option<String> {
    let (last, end) = (r.t.last().copied()?, c.t.last().copied()?);
    let left = c.t.iter().zip(&c.v).find(|(t, v)| **t > m.at && (**v - m.to).abs() > 0.05 * (m.to - m.from).abs()).map_or(end, |x| *x.0);
    let most = crate::log::allowed_gap(field::median_step(&r.t).unwrap_or(0.)).max(1.);
    (left - last > most).then(|| format!("the response stops at {last:.3} s and the command holds its level to {left:.3} s, so what the response did in the rest is not known"))
}

/// The part of the log that a step was read in: from the last quarter of the time before it, where the start of the response is
/// taken, to where the command leaves its new level.
fn window(c: &Series, r: &Series, m: &Measured) -> (f64, f64) {
    let first = r.t.first().copied().unwrap_or(m.at);
    let left = c.t.iter().zip(&c.v).find(|(t, v)| **t > m.at && (**v - m.to).abs() > 0.05 * (m.to - m.from).abs()).map_or(f64::INFINITY, |x| *x.0);
    (m.at - 0.25 * (m.at - first), left)
}

/// Every loop of the spec, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    spec.loops
        .iter()
        .map(|l| {
            let found = both(log, l).and_then(|(c, r)| measure(c, r, spec.at, spec.band));
            Done { name: l.name.clone(), command: l.command.clone(), response: l.response.clone(), found }
        })
        .collect()
}

/// A limit held against what was found: the value, and the answer. Never a PASS for a number that is not there.
pub fn judge(l: &Limit, v: &Result<f64, String>) -> (Option<f64>, Answer) {
    match v {
        Err(e) => (None, Answer::NotChecked(e.clone())),
        Ok(v) => {
            let over = l.most.is_some_and(|m| *v > m);
            let under = l.least.is_some_and(|m| *v < m);
            (Some(*v), if over || under { Answer::Crossed } else { Answer::Held })
        }
    }
}

pub fn verdicts(spec: &Spec, done: &[Done]) -> Vec<Verdict> {
    let mut out = vec![];
    for d in done {
        for l in &spec.limits {
            let (value, answer) = match &d.found {
                Err(e) => (None, Answer::NotChecked(e.clone())),
                Ok(m) => judge(l, m.of(l.metric)),
            };
            let unit = l.metric.unit();
            out.push(Verdict { place: vec![d.name.clone()], what: l.metric.name().into(), value, found: value.map_or(String::new(), |v| quarter_report::text(v, unit)), least: l.least, most: l.most, unit: unit.into(), answer });
        }
    }
    out
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Step response".into(),
        head: ["Loop", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place.join(" ")), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(v.range()), Cell::from(if v.value.is_some() { v.margin_text() } else { String::new() }), Cell::from(result)]
            })
            .collect(),
    }
}

/// The report: the verdicts in the shared words, the table, and the block to sign.
pub fn report(spec: &Spec, done: &[Done], sources: Vec<Source>, company: &str, title: &str) -> Report {
    let mut r = Report {
        title: format!("{title}: step response"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Loop".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It checks the step the log holds, not the loop in every condition. The decision to fly is for the engineer.".into(),
        how: vec![
            "The step is where the command changes most. The response before it gives the start, and the last fifth of the time after it gives the end value. Both are averages.".into(),
            format!("Rise time is the time from {:.0} % to {:.0} % of the way from the start to the end value, with the crossings found by a straight line between samples.", LO * 100., HI * 100.),
            format!("Overshoot is the peak beyond the end value, in percent of that way. Settling time is from the step until the response stays within {} % of the way around the end value. Final error is the end value against the command, in percent of the step.", spec.band),
            "A margin is how far a value is inside its limit: positive holds, negative is beyond it. A value that cannot be calculated with confidence is Not checked, with the reason, and is never PASS.".into(),
            "Values are compared to a billionth.".into(),
            crate::field::ZERO.into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} loop{}.", done.len(), if done.len() == 1 { "" } else { "s" });
    }
    r.settings = vec![("Settling band".into(), format!("{} %", crate::plane::balance::fmt(spec.band)))];
    if let Some(t) = spec.at {
        r.settings.push(("Step at".into(), format!("{} s", crate::plane::balance::fmt(t))));
    }
    for d in done {
        r.settings.push((format!("{} command", d.name), d.command.clone()));
        r.settings.push((format!("{} response", d.name), d.response.clone()));
        if let Ok(m) = &d.found {
            r.settings.push((format!("{} step", d.name), format!("at {:.3} s, command {} to {}, response {:.4} to {:.4}", m.at, crate::plane::balance::fmt(m.from), crate::plane::balance::fmt(m.to), m.start, m.end)));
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

pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

/// The report of a log and its step file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Vec<Done>, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    // A last record that may be cut is minded in one place for every check of one log.
    crate::log::mind_cut(log, table, |_, _, _, _| (false, false), |log| {
        let done = run(&spec, log);
        let mut r = report(&spec, &done, sources.clone(), company, &title);
        crate::log::mind_doubts(&mut r, table, |v| {
            let (d, l) = done.iter().zip(&spec.loops).find(|(d, _)| d.name == v.place[0])?;
            let (c, r) = both(log, l).ok()?;
            let m = d.found.as_ref().ok()?;
            let part = window(c, r, m);
            // With no "Step at" the command was searched all through, and a second number anywhere could be another step.
            let searched = if spec.at.is_none() { (f64::NEG_INFINITY, f64::INFINITY) } else { part };
            crate::usable::hides(log, &l.command, Some(searched)).or_else(|| crate::usable::hides(log, &l.response, Some(part))).or_else(|| unseen(c, r, m))
        });
        Ok((spec.clone(), done, r))
    })
}

pub fn json(spec: &Spec, done: &[Done], r: &Report) -> Value {
    let val = |x: &Result<f64, String>| match x {
        Ok(v) => json!({"value": v}),
        Err(e) => json!({"not_checked": e}),
    };
    json!({
        "result": r.result(),
        "headline": r.headline(),
        "worst_margin": r.worst_margin_line(),
        "exit": r.exit_code(),
        "summary": r.summary,
        "times": crate::field::ZERO,
        "settling_band_percent": spec.band,
        "loops": done.iter().map(|d| match &d.found {
            Ok(m) => json!({"name": d.name, "command": d.command, "response": d.response, "step_at_s": m.at, "command_from": m.from, "command_to": m.to, "response_start": m.start, "response_end": m.end,
                "rise_time_s": val(&m.rise), "overshoot_percent": val(&m.overshoot), "settling_time_s": val(&m.settling), "final_error_percent": val(&m.error)}),
            Err(e) => json!({"name": d.name, "command": d.command, "response": d.response, "not_checked": e}),
        }).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"loop": v.place.join(" "), "check": v.what, "value": v.value, "unit": v.unit, "least": v.least, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
