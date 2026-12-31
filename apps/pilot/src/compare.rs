//! Compare two flights signal by signal.
//!
//! Each signal of flight B is interpolated onto flight A's sample times, inside the
//! time range both cover: a direction the short way round, a state such as a flight mode
//! by its last value ([`How`]), and q and -q of a quaternion as one attitude. Per signal: max absolute difference (and when), RMS
//! difference, samples compared, and limit exceedances in each flight.
//! The result is an engine [`Report`]: `removed` = signals only in A, `added` =
//! signals only in B, `changed` = signals whose max difference is over the tolerance
//! or whose exceedance counts differ. Exit codes follow the engine: 2 refused,
//! 3 a limit was exceeded in B, 1 differs, 5 a shared signal had no overlap or a part of a log was not read and may
//! differ, 0 same.
//!
//! A limit is never passed in silence. B has to have the signal, or the compare is refused; A does not. Samples that
//! are no number are held against no limit, and that is said, with code 5 where it would have been 1 or 0.
//!
//! Two logs of an autopilot are laid over each other from their takeoff ([`lined_up`]), as in the window.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{json, Value};

use quarter_engine::{ExitCode, Report, ReportError};

use crate::flight::Flight;
use crate::log::{FlightLog, ReadError, Series};

/// A limit on one signal. Either bound may be absent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Limit {
    pub signal: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Limit {
    /// Parse `signal:min:max`; an empty bound is open (`alt_m::120`).
    pub fn parse(s: &str) -> Result<Limit, String> {
        let parts: Vec<&str> = s.rsplitn(3, ':').collect();
        if parts.len() != 3 {
            return Err(format!("limit {s:?}: want signal:min:max"));
        }
        let bound = |p: &str| -> Result<Option<f64>, String> {
            if p.trim().is_empty() {
                Ok(None)
            } else {
                p.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("limit {s:?}: {p:?} is not a number"))
            }
        };
        Ok(Limit { signal: parts[2].to_string(), min: bound(parts[1])?, max: bound(parts[0])? })
    }

    fn breached(&self, v: f64) -> bool {
        self.min.is_some_and(|m| v < m) || self.max.is_some_and(|m| v > m)
    }
}

/// Exceedances of one limit in one flight.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Exceedance {
    pub samples: usize,
    pub first_t: Option<f64>,
    pub worst: Option<f64>,
    /// Samples that are no number: no limit says anything about them.
    pub no_number: usize,
    /// Where the signal has no sample, from and to: no limit says anything about that time either.
    pub blind: Vec<(f64, f64)>,
    /// When the log has two different numbers at one time. Only the first was read, so no limit says anything about the other.
    pub twice: Vec<f64>,
}

/// The name of a limit's signal in this log. "vehicle_attitude.roll" also finds "vehicle_attitude.roll, °".
fn named<'a>(log: &'a FlightLog, name: &str) -> Option<&'a str> {
    log.signals.get_key_value(name).or_else(|| log.signals.iter().find(|(k, _)| k.split_once(", ").is_some_and(|(n, _)| n == name))).map(|(k, _)| k.as_str())
}

/// The limits by the signals of B. Two on one signal are the tighter of both. An error names each one that B cannot answer.
fn limits_of(b: &FlightLog, limits: &[Limit]) -> Result<Vec<Limit>, String> {
    let mut out: Vec<Limit> = vec![];
    let mut missing = vec![];
    for l in limits {
        let Some(name) = named(b, &l.signal).filter(|n| b.signals[*n].v.iter().any(|v| !v.is_nan())) else {
            let last = l.signal.rsplit('.').next().unwrap_or(&l.signal).to_lowercase();
            let first = l.signal.split('.').next().unwrap_or(&l.signal);
            let near = |k: &&String| k.to_lowercase().contains(&last) || k.split('.').next() == Some(first);
            let mut like: Vec<&String> = b.signals.keys().filter(near).collect();
            like.sort_by_key(|k| (!k.to_lowercase().contains(&last), (*k).clone()));
            let like = like.iter().take(5).map(|k| k.as_str()).collect::<Vec<_>>().join("; ");
            missing.push(format!("{} is not in the new flight{}", l.signal, if like.is_empty() { String::new() } else { format!(" (it has {like})") }));
            continue;
        };
        let tighter = |x: Option<f64>, y: Option<f64>, f: fn(f64, f64) -> f64| match (x, y) { (Some(x), Some(y)) => Some(f(x, y)), (x, y) => x.or(y) };
        match out.iter_mut().find(|o| o.signal == name) {
            Some(o) => (o.min, o.max) = (tighter(o.min, l.min, f64::max), tighter(o.max, l.max, f64::min)),
            None => out.push(Limit { signal: name.into(), ..l.clone() }),
        }
    }
    // A signal that is not there may be one that a cut file lost: say so, so that nobody looks for a wrong name.
    let cut = b.cut.as_ref().map(|c| format!(" The new flight is incomplete: {}. {}", c.why, c.fix)).unwrap_or_default();
    if missing.is_empty() { Ok(out) } else { Err(format!("A limit could not be checked: {}.{cut}", missing.join(", and "))) }
}

/// Where a signal of a log has no samples: gaps, and a beginning or an end that the rest of the log goes beyond.
fn blind(name: &str, s: &Series, log: Option<(f64, f64)>) -> Vec<(f64, f64)> {
    let (Some(first), Some(last)) = (s.t.first().copied(), s.t.last().copied()) else { return vec![] };
    let long = crate::day::usual(&s.t);
    // A state is written when it changes, so its samples have no even step.
    let most = match crate::field::median_step(&s.t) {
        Some(m) if !is_state(name) => crate::log::allowed_gap(m),
        _ => long,
    };
    let mut out: Vec<(f64, f64)> = s.t.windows(2).filter(|w| w[1] - w[0] > most).map(|w| (w[0], w[1])).collect();
    if let Some((from, to)) = log {
        if first - from > long {
            out.insert(0, (from, first));
        }
        if to - last > long {
            out.push((last, to));
        }
    }
    out
}

/// When a signal has two different numbers at one time, also one that Pilot works out from others, such as the roll.
fn doubled(log: &FlightLog, name: &str) -> Vec<f64> {
    let plain = name.split_once(", ").map_or(name, |x| x.0);
    let mut t: Vec<f64> = std::iter::once(name.to_string()).chain(crate::day::sources(plain)).filter_map(|n| log.twice.get(&n)).flatten().copied().collect();
    t.sort_by(f64::total_cmp);
    t.dedup();
    t
}

fn exceedances(s: &Series, lim: &Limit) -> Exceedance {
    let mut e = Exceedance { no_number: s.v.iter().filter(|v| v.is_nan()).count(), ..Exceedance::default() };
    for (&t, &v) in s.t.iter().zip(&s.v) {
        if lim.breached(v) {
            e.samples += 1;
            e.first_t.get_or_insert(t);
            // Worst = furthest past the bound that was crossed.
            let past = |x: f64| {
                lim.max.map(|m| x - m).unwrap_or(f64::NEG_INFINITY).max(lim.min.map(|m| m - x).unwrap_or(f64::NEG_INFINITY))
            };
            if e.worst.is_none_or(|w| past(v) > past(w)) {
                e.worst = Some(v);
            }
        }
    }
    e
}

/// The numbers for one signal present in both flights.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignalStats {
    pub signal: String,
    /// Samples of A that fell inside B's time range and were compared.
    pub compared: usize,
    /// Samples with a number in one flight only. They are a difference of no size, so they are not in the RMS.
    pub no_number: usize,
    pub max_abs_diff: f64,
    pub max_diff_t: Option<f64>,
    pub rms_diff: f64,
    /// From the lowest to the highest value in both flights: what a difference is large or small against.
    pub spread: f64,
    pub limit: Option<Limit>,
    pub exceed_a: Option<Exceedance>,
    pub exceed_b: Option<Exceedance>,
    /// Samples of A where B has no sample near enough: outside its time, or in a gap of B that is too long to draw a
    /// straight line across. They were not compared.
    pub uncovered: usize,
    /// Of those, the ones in a gap of B.
    pub in_gaps: usize,
    /// Samples of B at a time when A has none, further from the line (or the state) that A has there than the tolerance: a
    /// short spike that a slower log cannot show. The numbers above are at the times of A and say nothing of them.
    pub between: usize,
}

impl SignalStats {
    /// Only a part of A was compared: B has a gap, or covers less than nine tenths of it.
    pub fn partly(&self) -> bool {
        self.met() > 0 && (self.in_gaps > 0 || self.uncovered * 10 > self.met() + self.uncovered)
    }

    /// Samples of A where B has a sample too, with a number or without.
    fn met(&self) -> usize {
        self.compared + self.no_number
    }

    fn differs(&self, tol: f64) -> bool {
        self.max_abs_diff > tol
            || self.exceed_a.as_ref().map(|e| e.samples) != self.exceed_b.as_ref().map(|e| e.samples)
    }
}

/// Options for one compare.
#[derive(Debug, Clone, Default)]
pub struct CompareOptions {
    /// Differences at or under this are "same". Default 0.
    pub tolerance: f64,
    pub limits: Vec<Limit>,
}

/// What a note on kinds of message that were not read has behind the name of the log. It is found again by this.
const NOT_READ: &str = ": not read, so not compared: ";
/// How a note on topics of a recording begins that have more than was compared.
const IN_PART: &str = "topics that were compared only in part: ";

/// The full result: the engine report plus every signal's numbers and the exit code.
#[derive(Debug, Clone)]
pub struct FlightCompare {
    pub report: Report,
    pub signals: Vec<SignalStats>,
    /// Shared signals with no overlapping time: not checked.
    pub not_checked: Vec<String>,
    /// Signals of which only a part was compared: B has a gap there, or does not cover A.
    pub partly: Vec<String>,
    /// Where the clock of both flights begins.
    pub clock: Clock,
    /// The signals that people look at, with their names: "Roll, wanted". None for a table, where all count the same.
    pub main: Vec<(String, String)>,
    /// Kinds of message of the new log that could not be read, with why. A limit can then never pass.
    pub unread: Vec<String>,
    /// Signals of the new log whose last number may be cut: a limit on one of them is never passed.
    pub cut_b: Vec<String>,
    /// Why, and how to get a whole log.
    pub cut_why: String,
    /// Words about a last row that may be cut, in the old or the new log, and what that did to the answer.
    pub cut_notes: Vec<String>,
    /// A part of one of the logs was not read (a topic of a recording, a kind of message), and nothing shows that it is the
    /// same in both: without another difference, not everything was compared.
    pub parts_open: bool,
    /// From the first to the last time of any signal of each flight, as compared (after the clocks were laid over each other).
    pub old_range: Option<(f64, f64)>,
    pub new_range: Option<(f64, f64)>,
    pub exit: ExitCode,
}

/// The first and the last time of all signals of a log that have any.
fn range_of(log: &FlightLog) -> Option<(f64, f64)> {
    let all = log.signals.values().flat_map(|s| s.t.iter().copied()).filter(|t| t.is_finite());
    let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    (lo <= hi).then_some((lo, hi))
}

/// Whether the new flight begins before the old one or goes on after it: nothing was held against it there. A millionth
/// of a second is the rounding of two clocks that were lined up, and no more of a flight.
fn runs_longer(old: Option<(f64, f64)>, new: Option<(f64, f64)>) -> bool {
    old.zip(new).is_some_and(|(a, b)| b.0 < a.0 - 1e-6 || b.1 > a.1 + 1e-6)
}

/// Where the time of two flights begins when they are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// As it stands in the files.
    #[default]
    AsWritten,
    LogStart,
    Takeoff,
    /// At least one log begins in flight, so when it took off is not known and the two are not aligned.
    InFlight,
}

impl Clock {
    fn words(self) -> &'static str {
        match self { Clock::AsWritten => "as written", Clock::LogStart => "from the start of each log", Clock::Takeoff => "from takeoff", Clock::InFlight => "from the start of each log. Not aligned: a log begins in flight, so its takeoff is not known" }
    }
}

/// Two logs of an autopilot count from when each vehicle was switched on, so the same flight after a longer wait would
/// look like another one. Here both begin at takeoff, or with the log when one does not say when that was. Roll, pitch
/// and height are there as signals too, as in the window. A table keeps the time that somebody wrote in it.
///
/// Last come the signals that people look at in B, and what they are called.
pub fn lined_up(a: FlightLog, b: FlightLog) -> (FlightLog, FlightLog, Clock, Vec<(String, String)>) {
    let auto = |l: &FlightLog| matches!(l.stack, "PX4" | "ArduPilot");
    if !auto(&a) || !auto(&b) {
        return (a, b, Clock::AsWritten, vec![]);
    }
    let (mut a, mut b) = (Flight::new(a), Flight::new(b));
    let main = b.views.iter().filter(|v| !crate::rateloop::is_view(v.name) && !crate::plots::is_extra(v.name) && !crate::spectrogram::is_view(v.name)).flat_map(|v| v.curves.iter().map(|c| (c.0.clone(), if c.1.eq_ignore_ascii_case(v.name) { v.name.to_string() } else { format!("{}, {}", v.name, c.1) }))).collect();
    let (Some(x), Some(y)) = (a.air.first().map(|s| s.from), b.air.first().map(|s| s.from)) else { return (a.log, b.log, Clock::LogStart, main) };
    // Airborne at the first sample is no takeoff: that flight is 0 s old in the log and any age in the air.
    if !a.seen().0 || !b.seen().0 {
        return (a.log, b.log, Clock::InFlight, main);
    }
    for (f, up) in [(&mut a, x), (&mut b, y)] {
        f.log.signals.values_mut().for_each(|s| s.t.iter_mut().for_each(|t| *t -= up));
        f.log.twice.values_mut().for_each(|v| v.iter_mut().for_each(|t| *t -= up));
    }
    (a.log, b.log, Clock::Takeoff, main)
}

/// How a signal is read between two of its samples, and how two of its values are apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// A straight line, and the plain difference.
    Line,
    /// A direction: the short way round, with this many of its unit in a turn. 359 and 1 degrees are 2 apart.
    Turn(f64),
    /// A state, such as a flight mode: the last value counts until the next one. Between Hold (4) and Takeoff (17) there is
    /// no mode 10.5.
    Hold,
}

impl How {
    /// The value of B at a time inside its samples.
    fn at(self, s: &Series, x: f64) -> Option<f64> {
        if self == How::Line {
            return s.at(x);
        }
        s.at(x)?;
        let i = s.t.partition_point(|t| *t <= x);
        let (t0, v0) = (*s.t.get(i.checked_sub(1)?)?, *s.v.get(i - 1)?);
        match (self, s.t.get(i).zip(s.v.get(i))) {
            (How::Turn(turn), Some((t1, v1))) if x > t0 => Some(v0 + short_way(v1 - v0, turn) * (x - t0) / (t1 - t0)),
            _ => Some(v0),
        }
    }
}

fn short_way(d: f64, turn: f64) -> f64 {
    d - (d / turn).round() * turn
}

/// The last part of a signal's name in small letters, without its unit: "roll" of "vehicle_attitude.roll, °".
fn field_of(name: &str) -> String {
    let plain = name.split_once(", ").map_or(name, |x| x.0);
    crate::field::strip_unit(plain).0.rsplit('.').next().unwrap_or(plain).to_lowercase()
}

/// Whether a signal is named as a state: a mode, armed, landed, a kind of fix, or a flag. Every field of PX4's
/// vehicle_control_mode begins with flag_ (but its source), and every one of vehicle_land_detected is a bool (v1.14.0, opened 2026-12-24).
fn is_state(name: &str) -> bool {
    const STATES: [&str; 14] = ["nav_state", "nav_state_user_intention", "modenum", "mode", "armstate", "arming_state", "main_state", "landed", "maybe_landed", "armed", "fix_type", "failsafe", "vehicle_type", "system_type"];
    let field = field_of(name);
    let topic = name.split('.').next().unwrap_or(name).trim_end_matches(|c: char| c.is_ascii_digit() || c == '_');
    STATES.contains(&field.as_str()) || field.starts_with("flag_") || topic == "vehicle_land_detected" || name.starts_with("GPS") && field == "status" || field.ends_with("_state") || field.ends_with("_mode")
}

/// How this signal is read, by its name, its unit and its numbers. A direction whose unit is not known is only turned round
/// when its numbers can be nothing but degrees: turning too much would hide a difference.
fn how(name: &str, a: &FlightLog, b: &FlightLog) -> How {
    use crate::field::{Dim, heading_unit, known_unit, unit};
    let (sa, sb) = (&a.signals[name], &b.signals[name]);
    let field = field_of(name);
    let all = |f: &dyn Fn(f64) -> bool| sa.v.iter().chain(&sb.v).filter(|v| v.is_finite()).all(|v| f(*v));
    if is_state(name) && all(&|v| v.fract() == 0.) {
        return How::Hold;
    }
    let turns = crate::usable::heading(&field) || field == "cog" || field.starts_with("cog_") || field.starts_with("roll") || field == "desroll";
    if !turns || ["rate", "speed", "acc", "var", "torque", "thrust", "bias", "reset", "delta"].iter().any(|w| field.contains(w)) {
        return How::Line;
    }
    let of = |l: &FlightLog| l.units.get(name).cloned().or_else(|| heading_unit(name)).or_else(|| known_unit(l, name).map(str::to_string));
    match (of(a).and_then(|u| unit(&u)), of(b).and_then(|u| unit(&u))) {
        (Some((Dim::Angle, x)), Some((Dim::Angle, y))) if x == y => How::Turn(std::f64::consts::TAU / x),
        (None, None) if of(a).is_none() && of(b).is_none() && crate::usable::heading(&field) && all(&|v| v.abs() <= 360.) && !all(&|v| v.abs() <= std::f64::consts::TAU) => How::Turn(360.),
        _ => How::Line,
    }
}

/// q and -q are one attitude. The quaternions of both logs with the signs chosen so that the numbers follow each other: B
/// from sample to sample, and A as B is at that time. Then what is left of a difference is a difference of attitude.
fn same_signs(a: &FlightLog, b: &FlightLog) -> std::collections::BTreeMap<String, (Series, Series)> {
    let mut out = std::collections::BTreeMap::new();
    for base in a.signals.keys().filter_map(|k| k.strip_suffix("[0]")).filter(|k| k.ends_with(".q") || k.ends_with(".q_d")) {
        let four = |l: &FlightLog| (0..4).map(|i| l.signals.get(&format!("{base}[{i}]")).cloned()).collect::<Option<Vec<Series>>>().filter(|q| q.iter().all(|s| s.t == q[0].t && s.v.len() == q[0].t.len()));
        let (Some(mut qa), Some(mut qb)) = (four(a), four(b)) else { continue };
        for k in 1..qb[0].v.len() {
            if qb.iter().map(|s| s.v[k] * s.v[k - 1]).sum::<f64>() < 0. {
                qb.iter_mut().for_each(|s| s.v[k] = -s.v[k]);
            }
        }
        for k in 0..qa[0].v.len() {
            let t = snap(&qb[0].t, qa[0].t[k]);
            let dot: Option<f64> = qa.iter().zip(&qb).map(|(x, y)| y.at(t).map(|v| v * x.v[k])).sum();
            if dot.is_some_and(|d| d < 0.) {
                qa.iter_mut().for_each(|s| s.v[k] = -s.v[k]);
            }
        }
        for (i, pair) in qa.into_iter().zip(qb).enumerate() {
            out.insert(format!("{base}[{i}]"), pair);
        }
    }
    out
}

pub fn stats(name: &str, a: &Series, b: &Series, limit: Option<&Limit>) -> SignalStats {
    stats_as(name, a, b, limit, How::Line)
}

/// The time of a sample of `t` that is no more than a millionth of a second from `x`, else `x`. Two clocks that were lined up
/// differ by their rounding, and a mode or an end of the log must not be missed by that.
fn snap(t: &[f64], x: f64) -> f64 {
    let i = t.partition_point(|t| *t < x);
    [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|i| t.get(i)).copied().filter(|t| (t - x).abs() <= 1e-6).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap_or(x)
}

fn stats_as(name: &str, a: &Series, b: &Series, limit: Option<&Limit>, how: How) -> SignalStats {
    let (mut compared, mut no_number) = (0usize, 0usize);
    let mut max_abs = 0.0f64;
    let mut max_t = None;
    let mut sum_sq = 0.0f64;
    let (mut uncovered, mut in_gaps) = (0usize, 0usize);
    // As for a limit. Of a few samples nobody can say what is usual.
    let most = match crate::field::median_step(&b.t) {
        Some(m) if b.t.len() > 3 && !is_state(name) && !crate::gps::on_change(name) => crate::log::allowed_gap(m),
        _ => crate::day::usual(&b.t),
    };
    for (&at, &va) in a.t.iter().zip(&a.v) {
        let t = snap(&b.t, at);
        let Some(vb) = how.at(b, t) else {
            uncovered += 1;
            continue;
        };
        // Between two samples of B that are far apart nothing is known.
        let i = b.t.partition_point(|x| *x < t);
        if b.t.get(i) != Some(&t) && i > 0 && b.t[i] - b.t[i - 1] > most {
            (uncovered, in_gaps) = (uncovered + 1, in_gaps + 1);
            continue;
        }
        // No number in both is the same. A number in one and none in the other differs by more than any tolerance.
        let d = if va == vb || (va.is_nan() && vb.is_nan()) { 0.0 } else if let How::Turn(turn) = how { short_way(vb - va, turn).abs() } else { (vb - va).abs() };
        let d = if d.is_nan() { f64::INFINITY } else { d };
        if d.is_finite() {
            compared += 1;
            sum_sq += d * d;
        } else {
            no_number += 1;
        }
        if max_t.is_none() || d > max_abs {
            max_abs = d;
            max_t = Some(at);
        }
    }
    let rms = if compared > 0 { (sum_sq / compared as f64).sqrt() } else { 0.0 };
    let of = |f: fn(f64, f64) -> f64, from: f64| a.v.iter().chain(&b.v).copied().filter(|v| v.is_finite()).fold(from, f);
    let spread = of(f64::max, f64::NEG_INFINITY) - of(f64::min, f64::INFINITY);
    SignalStats {
        signal: name.to_string(),
        spread: if spread.is_finite() { spread } else { 0. },
        compared,
        no_number,
        max_abs_diff: max_abs,
        max_diff_t: max_t,
        rms_diff: rms,
        limit: limit.cloned(),
        exceed_a: limit.map(|l| exceedances(a, l)),
        exceed_b: limit.map(|l| exceedances(b, l)),
        uncovered,
        in_gaps,
        between: 0,
    }
}

/// How many samples of B lie between two of A and are further from A there than the tolerance.
fn between(a: &Series, b: &Series, how: How, tolerance: f64) -> usize {
    let far = |at: f64, vb: f64| {
        let t = snap(&a.t, at);
        let i = a.t.partition_point(|x| *x < t);
        if a.t.get(i) == Some(&t) {
            return false;
        }
        let Some(va) = how.at(a, t) else { return false };
        if va.is_nan() && vb.is_nan() {
            return false;
        }
        let d = if let How::Turn(turn) = how { short_way(vb - va, turn).abs() } else { (vb - va).abs() };
        // The rounding of a straight line is no difference.
        d.is_nan() || d > tolerance.max(1e-9 * va.abs().max(vb.abs()))
    };
    b.t.iter().zip(&b.v).filter(|(t, v)| far(**t, **v)).count()
}

/// Compare two logs that were read.
pub fn compare(a: &FlightLog, b: &FlightLog, opts: &CompareOptions) -> FlightCompare {
    compare_as(a, b, opts, false)
}

/// The same, knowing whether the two files are the same, byte for byte. Two such files that may both be cut lost the same
/// record: they are the same, with a note that both may be cut.
pub fn compare_as(a: &FlightLog, b: &FlightLog, opts: &CompareOptions, same_bytes: bool) -> FlightCompare {
    compare_with(a, b, opts, same_bytes, None)
}

/// `other`: of the topics that were not read or only in part, those whose messages are not the same in both files, byte for byte.
/// None when nobody looked, or when it cannot be known.
fn compare_with(a: &FlightLog, b: &FlightLog, opts: &CompareOptions, same_bytes: bool, other: Option<&[String]>) -> FlightCompare {
    let same_topics = other.is_some_and(|o| o.is_empty());
    let limits = match limits_of(b, &opts.limits) {
        Ok(l) => l,
        Err(why) => return refused(&a.source, &b.source, &ReadError::new("no_signal", why)),
    };
    let mut report = Report { a: a.source.clone(), b: b.source.clone(), key: vec!["time".into()], ..Report::default() };
    let mut signals = Vec::new();
    let mut not_checked = Vec::new();

    for name in a.signals.keys().filter(|k| !b.signals.contains_key(*k)) {
        report.removed.push(json!({ "signal": name }));
    }
    for name in b.signals.keys().filter(|k| !a.signals.contains_key(*k)) {
        report.added.push(json!({ "signal": name }));
    }
    let turned = same_signs(a, b);
    for (name, sa) in &a.signals {
        let Some(sb) = b.signals.get(name) else { continue };
        let limit = limits.iter().find(|l| &l.signal == name);
        let st = match turned.get(name) {
            // A limit is about the numbers as they are in the log.
            Some((qa, qb)) => SignalStats { limit: limit.cloned(), exceed_a: limit.map(|l| exceedances(sa, l)), exceed_b: limit.map(|l| exceedances(sb, l)), ..stats(name, qa, qb, None) },
            None => stats_as(name, sa, sb, limit, how(name, a, b)),
        };
        let between = match turned.get(name) {
            Some((qa, qb)) => between(qa, qb, How::Line, opts.tolerance),
            None => between(sa, sb, how(name, a, b), opts.tolerance),
        };
        let st = SignalStats { between, ..st };
        if st.met() == 0 {
            not_checked.push(name.clone());
        } else if st.differs(opts.tolerance) {
            report.changed.push(serde_json::to_value(&st).unwrap_or(Value::Null));
        }
        signals.push(st);
    }

    // A limit asks about the new flight. That the old one has no such signal changes nothing about the answer.
    for l in limits.iter().filter(|l| !a.signals.contains_key(&l.signal)) {
        signals.push(SignalStats { exceed_a: None, ..stats(&l.signal, &Series::default(), &b.signals[&l.signal], Some(l)) });
    }

    // Where the new flight has no samples of a limited signal, a limit that was met says nothing.
    let whole = range_of(b);
    for s in &mut signals {
        if let (Some(e), Some(sb)) = (s.exceed_b.as_mut(), b.signals.get(&s.signal)) {
            e.blind = blind(&s.signal, sb, whole);
            e.twice = doubled(b, &s.signal);
        }
    }

    let mut codes = vec![report.exit_code()];
    let partly: Vec<String> = signals.iter().filter(|s| s.partly()).map(|s| s.signal.clone()).collect();
    if !not_checked.is_empty() || !partly.is_empty() || runs_longer(range_of(a), range_of(b)) || signals.iter().any(|s| s.between > 0) {
        codes.push(ExitCode::Unchecked);
    }
    let held = |f: fn(&Exceedance) -> bool| signals.iter().any(|s| s.exceed_b.as_ref().is_some_and(f));
    // With a part of the new log unread, a limit that held may have held only on what was read: it is not checked.
    // The same when its last line has no line end: that number may be cut inside (125 written, 12 kept), and a limit on
    // that column is not checked. A column written whole is not touched by it.
    let unread: Vec<String> = b.skipped.iter().map(|(t, why)| format!("{t}: {why}")).collect();
    // Every reader says the same of a last record that may be cut (CSV, ULog, DataFlash, telemetry, ROS): which signals it
    // could change. A limit on one of them is Not checked, and a record that was lost leaves no clean same.
    let touched = |log: &FlightLog| -> Vec<String> { log.cut.as_ref().map(|c| log.signals.keys().filter(|s| c.touches(s)).cloned().collect()).unwrap_or_default() };
    let cut_b: Vec<String> = touched(b);
    let lost = |log: &FlightLog| log.cut.as_ref().is_some_and(|c| c.dropped) && !touched(log).is_empty();
    let (old_lost, new_lost) = (lost(a), lost(b));
    // A last record that may be cut and was kept as written still cannot be called the same as a whole copy.
    let may_cut = |log: &FlightLog| log.cut.is_some() && !touched(log).is_empty();
    let (old_may, new_may) = (may_cut(a), may_cut(b));
    let changed: Vec<&str> = signals.iter().filter(|s| s.met() > 0 && s.differs(opts.tolerance)).map(|s| s.signal.as_str()).collect();
    let mut cut_notes = Vec::new();
    for (log, which, gone) in [(a, "old", old_lost), (b, "new", new_lost)] {
        let Some(c) = &log.cut else { continue };
        if same_bytes {
            if which == "new" {
                let limit = if gone && !limits.is_empty() { " A limit on what it could change is not checked." } else { "" };
                cut_notes.push(format!("both logs are the same file, byte for byte, so they are the same, but both may be cut in the same way: {}.{limit} {}", c.why, c.fix));
            }
            continue;
        }
        if gone {
            let limit = if which == "new" { " and a limit on it is not checked" } else { "" };
            let what = if log.holes { "what is missing" } else { "its last record" };
            cut_notes.push(format!("the {which} log: {}, so {what} was not compared{limit}. {}", c.why, c.fix));
            continue;
        }
        let hit: Vec<&str> = changed.iter().copied().filter(|x| c.touches(x)).collect();
        if hit.is_empty() && changed.is_empty() && (old_may != new_may) && may_cut(log) {
            cut_notes.push(format!("the {which} log: {}, so its last record is not known and the two logs cannot be called the same. {}", c.why, c.fix));
        }
        // Two different files that both may be cut read the same: the last record of each is not known, so no clean same.
        if hit.is_empty() && changed.is_empty() && old_may && new_may && which == "new" {
            cut_notes.push(format!("both logs may be cut (the new one: {}), so the last record of each is not known and the two logs cannot be called the same. {}", c.why, c.fix));
        }
        if !hit.is_empty() {
            cut_notes.push(format!("the {which} log: {}, and the difference in {} may come from that. {}", c.why, hit.join(", "), c.fix));
        }
    }
    // Of two numbers at one time only the first was read. The same of both logs is then not known, unless they are one file.
    let mut twice = false;
    if !same_bytes {
        for (log, which) in [(a, "old"), (b, "new")] {
            let of: Vec<String> = signals.iter().filter(|s| s.met() > 0).filter_map(|s| doubled(log, &s.signal).first().map(|t| format!("{} at {} s", s.signal, crate::calc::num(*t)))).collect();
            if let Some(first) = of.first() {
                twice = true;
                let more = if of.len() > 1 { format!(" and of {} more signals", of.len() - 1) } else { String::new() };
                cut_notes.push(format!("the {which} log has two different numbers of {first}{more}, and only the first of them was compared"));
            }
        }
    }
    // The same numbers in two units are not the same flight. Only where both logs name a unit.
    for (name, x) in &a.units {
        let Some(y) = b.units.get(name).filter(|_| !same_bytes && a.signals.contains_key(name) && b.signals.contains_key(name)) else { continue };
        if !crate::field::agree(&crate::field::unit_any(x), &crate::field::unit_any(y)) {
            twice = true;
            cut_notes.push(format!("{name} is in {x} in the old log and in {y} in the new one, so its numbers cannot be compared. Write both in one unit"));
        }
    }
    // Topics that nobody here can decode were not compared. No signal shows it.
    let mut parts_open = !same_bytes && !same_topics && !(a.undecoded.is_empty() && b.undecoded.is_empty());
    for (log, which) in [(a, "old"), (b, "new")] {
        if !(same_bytes || same_topics) || which == "new" && !limits.is_empty() {
            cut_notes.extend(log.topics_not_read(3).map(|s| format!("the {which} log: {}", s.trim_end_matches('.'))));
        }
        // Nor were the kinds of message that an autopilot log has and that could not be read, or a topic of a recording of
        // which no number was read.
        let silent = log.silent.iter().map(|t| format!("{t} (no number of it was read: its messages are not built as the recording says)"));
        let of: Vec<String> = log.skipped.iter().map(|(t, why)| format!("{t} ({why})")).chain(silent).collect();
        if !same_bytes && !of.is_empty() {
            parts_open = true;
            let more = if of.len() > 3 { format!(" and {} more", of.len() - 3) } else { String::new() };
            cut_notes.push(format!("the {which} log{NOT_READ}{}{more}", of[..of.len().min(3)].join(", ")));
        }
    }
    // Nor was what has no signal in a topic that was read.
    let in_part: BTreeSet<&String> = a.partly.iter().chain(&b.partly).filter(|t| other.is_none_or(|o| o.contains(t))).collect();
    if !same_bytes && !in_part.is_empty() {
        parts_open = true;
        // Before the bytes were compared these can be most topics of a recording.
        let most = if other.is_some() { 20 } else { 3 };
        let named: Vec<&str> = in_part.iter().take(most).map(|t| t.as_str()).collect();
        let more = if in_part.len() > most { format!(" and {} more", in_part.len() - most) } else { String::new() };
        let bytes = if other.is_some() { ", and the messages of these topics are not the same in both logs, byte for byte" } else { "" };
        cut_notes.push(format!("{IN_PART}{}{more}. Pilot does not compare text, lists of more than 32 values, or numbers that are not in a signal, such as those after the first 20,000 signals and the first of two at one moment{bytes}. Compare these topics in a program that shows the messages", named.join(", ")));
    }
    if same_topics && !same_bytes && !b.undecoded.is_empty() {
        let of: Vec<&str> = b.undecoded.iter().take(3).map(|u| u.0.as_str()).collect();
        let more = if b.undecoded.len() > 3 { format!(" and {} more", b.undecoded.len() - 3) } else { String::new() };
        cut_notes.push(format!("{}{more} cannot be read, and the messages are the same in both logs, byte for byte", of.join(", ")));
    }
    let limit_cut = signals.iter().any(|s| s.exceed_b.is_some() && cut_b.contains(&s.signal));
    let exit = if held(|e| e.samples > 0) {
        ExitCode::Condition
    } else if held(|e| e.no_number > 0 || !e.blind.is_empty() || !e.twice.is_empty()) || (!unread.is_empty() && held(|_| true)) || limit_cut {
        ExitCode::Unchecked
    } else {
        let c = ExitCode::combine(&codes);
        if (old_lost || new_lost || old_may || new_may || twice || parts_open) && c == ExitCode::Fine && !same_bytes { ExitCode::Unchecked } else { c }
    };
    let cut_why = b.cut.as_ref().map(|c| format!("{}. {}", c.why, c.fix)).unwrap_or_default();
    FlightCompare { report, signals, not_checked, partly, clock: Clock::AsWritten, main: vec![], unread, cut_b, cut_why, cut_notes, parts_open, old_range: range_of(a), new_range: range_of(b), exit }
}

/// A refused compare, in the engine's shape.
pub fn refused(a: &str, b: &str, err: &ReadError) -> FlightCompare {
    let report = Report {
        a: a.to_string(),
        b: b.to_string(),
        key: vec!["time".into()],
        error: Some(ReportError { kind: err.kind.to_string(), message: err.message.clone() }),
        ..Report::default()
    };
    FlightCompare { exit: report.exit_code(), report, signals: vec![], not_checked: vec![], partly: vec![], clock: Clock::AsWritten, main: vec![], unread: vec![], cut_b: vec![], cut_why: String::new(), cut_notes: vec![], parts_open: false, old_range: None, new_range: None }
}

/// Read both paths and compare them. A read failure is a refused report, never a panic.
pub fn compare_paths(
    a: &std::path::Path,
    b: &std::path::Path,
    time_column: Option<&str>,
    opts: &CompareOptions,
) -> FlightCompare {
    let (sa, sb) = (a.display().to_string(), b.display().to_string());
    let were = (crate::log::stamp(a), crate::log::stamp(b));
    let la = match crate::log::read_path(a, time_column) {
        Ok(l) => l,
        Err(e) => return refused(&sa, &sb, &e),
    };
    let lb = match crate::log::read_path(b, time_column) {
        Ok(l) => l,
        Err(e) => return refused(&sa, &sb, &e),
    };
    // Two files that are the same, byte for byte, lost the same last record if they lost one.
    // By their hashes: a recording can be larger than the memory.
    let size = |p: &std::path::Path| std::fs::metadata(p).ok().map(|m| m.len());
    let same_bytes = size(a) == size(b) && matches!((quarter_report::sha256_file(a), quarter_report::sha256_file(b)), (Ok(x), Ok(y)) if x == y);
    let (la, lb, clock, main) = lined_up(la, lb);
    let mut found = compare_as(&la, &lb, opts, same_bytes);
    // Only when it can change the answer: both files are read once more for this.
    if found.parts_open && found.exit == ExitCode::Unchecked && !la.holes && !lb.holes {
        let also: BTreeSet<String> = la.partly.iter().chain(&lb.partly).cloned().collect();
        if let Some(other) = other_messages((a, &were.0), (b, &were.1), &also) {
            found = compare_with(&la, &lb, opts, same_bytes, Some(other.as_slice()));
        }
    }
    FlightCompare { clock, main, ..found }
}

/// Of the topics that cannot be read and those in `also`, the ones that do not have the same messages at the same times in both
/// recordings. None when there is no such topic, when one of the files is not what it was when its numbers were read, or when
/// a part of it is missing.
fn other_messages(a: (&std::path::Path, &crate::log::Stamp), b: (&std::path::Path, &crate::log::Stamp), also: &BTreeSet<String>) -> Option<Vec<String>> {
    let of = |(path, was): (&std::path::Path, &crate::log::Stamp)| {
        let _held = crate::log::hold(path).ok()?;
        let prints = crate::log::is_recording(path).then(|| quarter_bag::passed_over(path, crate::bag::HELPERS, also).ok()).flatten()?;
        crate::log::unchanged(path, was).ok()?;
        // Two channels can have one name.
        let mut topics: BTreeMap<String, Vec<quarter_bag::Print>> = BTreeMap::new();
        prints.into_iter().for_each(|p| topics.entry(p.topic.clone()).or_default().push(p));
        Some(topics)
    };
    let (x, y) = (of(a)?, of(b)?);
    if x.is_empty() && y.is_empty() {
        return None;
    }
    let all: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
    Some(all.into_iter().filter(|t| x.get(*t) != y.get(*t)).cloned().collect())
}

/// "from 10 to 40 s and 2 more times".
fn spans(v: &[(f64, f64)], num: &dyn Fn(f64) -> String) -> String {
    let first = v.first().map(|(a, b)| format!("from {} to {} s", num(*a), num(*b))).unwrap_or_default();
    if v.len() > 1 { format!("{first} and in {} more gaps", v.len() - 1) } else { first }
}

impl FlightCompare {
    /// One JSON document: the engine report, plus `signals`, `not_checked`, `exit_code`, `verdict`.
    pub fn to_json(&self) -> Value {
        let mut v = serde_json::to_value(&self.report).unwrap_or(Value::Null);
        if let Value::Object(m) = &mut v {
            m.insert("signals".into(), serde_json::to_value(&self.signals).unwrap_or(Value::Null));
            m.insert("not_checked".into(), json!(self.not_checked));
            m.insert("partly_checked".into(), json!(self.partly));
            m.insert("not_read".into(), json!(self.unread));
            m.insert("cut_notes".into(), json!(self.cut_notes));
            m.insert("time".into(), json!(self.clock.words()));
            m.insert("old_covers_s".into(), json!(self.old_range));
            m.insert("new_covers_s".into(), json!(self.new_range));
            m.insert("compared_s".into(), json!(self.old_range.zip(self.new_range).map(|(a, b)| [a.0.max(b.0), a.1.min(b.1)])));
            m.insert("exit_code".into(), json!(self.exit.code()));
            m.insert("verdict".into(), json!(self.verdict()));
        }
        v
    }

    /// The answer for a person: the limits first, then the signals that were apart the most for what they do.
    pub fn words(&self) -> String {
        if self.report.error.is_some() {
            return String::new();
        }
        let num = |v: f64| if v == 0. || (1e-3..1e6).contains(&v.abs()) { format!("{}", (v * 1e4).round() / 1e4) } else { format!("{v:.3e}") };
        let mut s = format!("Old  {}\nNew  {}\nTime {}", self.report.a, self.report.b, self.clock.words());
        // Equal spans go on the line of the time, so that the answer stays short.
        let covers = self.covered(&num);
        if !covers.starts_with("; ") {
            s.push('\n');
        }
        s += &covers;
        if covers.is_empty() {
            s.push('\n');
        }
        for x in &self.signals {
            let (Some(l), Some(e)) = (&x.limit, &x.exceed_b) else { continue };
            let range = format!("{} to {}", l.min.map_or("any".into(), num), l.max.map_or("any".into(), num));
            s += &match (e.worst, e.first_t) {
                (Some(w), Some(t)) => format!("\n[failed] {}: {} samples outside {range}. First at {} s, worst {}.\n", x.signal, e.samples, num(t), num(w)),
                _ if e.no_number > 0 => format!("\n[not checked] {}: all valid samples are inside {range}.\n", x.signal),
                _ if !e.blind.is_empty() => format!("\n[not checked] {}: all samples are inside {range}, but there are none {}.\n", x.signal, spans(&e.blind, &num)),
                _ if !e.twice.is_empty() => format!("\n[not checked] {}: what was read is inside {range}, but the log has two different numbers at {} s, and only the first was read.\n", x.signal, num(e.twice[0])),
                _ if self.cut_b.contains(&x.signal) => format!("\n[not checked] {}: what was read is inside {range}, but {}.\n", x.signal, self.cut_why),
                _ if !self.unread.is_empty() => format!("\n[not checked] {}: what was read is inside {range}, but a part of the log could not be read: {}.\n", x.signal, self.unread.join("; ")),
                _ => format!("\n[passed] {}: inside {range}.\n", x.signal),
            };
            if e.no_number > 0 {
                s += &format!("  {} samples are invalid (NaN) and were not checked.\n", e.no_number);
            }
        }
        let mut apart: Vec<(f64, &SignalStats)> = self.signals.iter().filter(|x| x.met() > 0 && x.max_abs_diff > 0.).map(|x| (if x.spread > 0. { x.rms_diff / x.spread } else { f64::INFINITY }, x)).collect();
        apart.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.signal.cmp(&b.1.signal)));
        let shared = self.signals.iter().filter(|x| x.met() > 0).count();
        s += &format!("\n{} of {shared} shared signals are different.\n", apart.len());
        let name = |x: &SignalStats| self.main.iter().find(|m| m.0 == x.signal).map(|m| m.1.as_str());
        // An autopilot writes a thousand signals, most of them counters and flags. Here are the ones that people look at.
        let shown: Vec<(&str, &SignalStats)> = apart.iter().filter_map(|(_, x)| if self.main.is_empty() { Some((x.signal.as_str(), *x)) } else { name(x).map(|n| (n, *x)) }).take(12).collect();
        if !shown.is_empty() {
            s += "Largest differences, relative to the range of the signal:\n";
        }
        for (n, x) in shown {
            s += &format!("  {n:<28} difference {:>10} at {} s\n", if x.max_abs_diff.is_finite() { num(x.max_abs_diff) } else { "no number".into() }, x.max_diff_t.map_or("?".into(), num));
            if x.no_number > 0 {
                s += &format!("  {:<28} {} of {} samples have a number in one flight only and are not in the RMS\n", "", x.no_number, x.met());
            }
        }
        let count = |n: usize, what: &str| if n > 0 { format!("{n} {what}\n") } else { String::new() };
        s += &count(self.report.removed.len(), "signals are only in the old flight.");
        s += &self.only("old", &self.report.removed);
        s += &count(self.report.added.len(), "signals are only in the new flight.");
        s += &self.only("new", &self.report.added);
        s += &count(self.not_checked.len(), "signals do not overlap in time and were not checked.");
        s += &count(self.partly.len(), "signals were checked only in part: the new flight has a gap there, or does not cover the old one.");
        s += &count(self.signals.iter().filter(|x| x.between > 0).count(), "signals have samples in the new flight between those of the old one that are further from it than the tolerance. The differences above do not include them.");
        for n in &self.cut_notes {
            s += &format!("Note: {n}.\n");
        }
        s + "Use --json for all numbers.\n"
    }

    /// The names of the signals that only one flight has, so that nobody has to look for them. Twenty at most.
    fn only(&self, which: &str, v: &[Value]) -> String {
        let names: Vec<&str> = v.iter().filter_map(|x| x["signal"].as_str()).collect();
        if names.is_empty() {
            return String::new();
        }
        let more = if names.len() > 20 { format!(" and {} more", names.len() - 20) } else { String::new() };
        format!("  Only in the {which} flight: {}{more}.\n", names.iter().take(20).copied().collect::<Vec<_>>().join(", "))
    }

    /// Whether a log has two different numbers at one time, of which only the first was compared.
    pub fn doubled(&self) -> Option<&String> {
        self.cut_notes.iter().find(|n| n.contains(" log has two different numbers of "))
    }

    /// The topics of each recording and the kinds of message of each log that were not read, or only in part, so not compared.
    pub fn undecoded(&self) -> impl Iterator<Item = &String> {
        self.cut_notes.iter().filter(|n| n.contains(crate::log::TOPICS) || n.contains(NOT_READ) || n.starts_with(IN_PART))
    }

    /// Every sample of both flights was compared, from one known moment: only then can "no difference" be "the same".
    pub fn all_compared(&self) -> bool {
        self.report.error.is_none() && self.clock != Clock::InFlight && self.not_checked.is_empty() && self.unread.is_empty() && self.doubled().is_none() && self.undecoded().next().is_none() && !self.parts_open && self.signals.iter().all(|s| s.uncovered == 0 && s.between == 0) && !runs_longer(self.old_range, self.new_range)
    }

    /// What part of each flight was compared: the time that both cover.
    pub fn covered(&self, num: &dyn Fn(f64) -> String) -> String {
        let (Some(a), Some(b)) = (self.old_range, self.new_range) else { return String::new() };
        let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
        if hi < lo {
            return format!("Covers  the old flight {} to {} s, the new flight {} to {} s: they do not overlap, so nothing was compared.\n", num(a.0), num(a.1), num(b.0), num(b.1));
        }
        if a == b {
            return format!("; both flights cover {} to {} s\n", num(a.0), num(a.1));
        }
        format!("Covers  the old flight {} to {} s, the new flight {} to {} s. Compared: {} to {} s only. Not compared: {} s of the old flight and {} s of the new one.\n", num(a.0), num(a.1), num(b.0), num(b.1), num(lo), num(hi), num((a.1 - a.0) - (hi - lo)), num((b.1 - b.0) - (hi - lo)))
    }

    pub fn verdict(&self) -> String {
        let mut s = self.report.verdict();
        if s == "same" && runs_longer(self.old_range, self.new_range) {
            s = "not checked: the new flight runs longer than the old one".to_string();
        }
        if s == "same" && (self.doubled().is_some() || self.parts_open) {
            s = "not checked: no difference was seen in what was compared".to_string();
        }
        let between: Vec<&str> = self.signals.iter().filter(|x| x.between > 0).map(|x| x.signal.as_str()).collect();
        if !between.is_empty() {
            if s == "same" {
                s = "not checked: the new flight has samples between those of the old one that differ from it".to_string();
            }
            s.push_str(&format!("; further from the old flight between its samples: {}", between.join(", ")));
        }
        let over: Vec<&str> = self
            .signals
            .iter()
            .filter(|x| x.exceed_b.as_ref().is_some_and(|e| e.samples > 0))
            .map(|x| x.signal.as_str())
            .collect();
        if !over.is_empty() {
            s.push_str(&format!("; limits exceeded in B: {}", over.join(", ")));
        }
        let blind: Vec<String> = self.signals.iter().filter_map(|x| x.exceed_b.as_ref().filter(|e| e.no_number > 0).map(|e| format!("{} samples of {} are invalid (NaN)", e.no_number, x.signal))).collect();
        if !blind.is_empty() {
            s.push_str(&format!("; not checked against the limit: {}", blind.join(", ")));
        }
        let gaps: Vec<String> = self.signals.iter().filter_map(|x| x.exceed_b.as_ref().filter(|e| !e.blind.is_empty()).map(|e| format!("{} has no samples {}", x.signal, spans(&e.blind, &crate::calc::num)))).collect();
        if !gaps.is_empty() {
            s.push_str(&format!("; not checked against the limit: {}", gaps.join(", ")));
        }
        let twice: Vec<String> = self.signals.iter().filter_map(|x| x.exceed_b.as_ref().filter(|e| !e.twice.is_empty()).map(|e| format!("{} has two different numbers at {} s", x.signal, crate::calc::num(e.twice[0])))).collect();
        if !twice.is_empty() {
            s.push_str(&format!("; not checked against the limit: {}", twice.join(", ")));
        }
        if !self.unread.is_empty() && self.signals.iter().any(|x| x.exceed_b.is_some()) {
            s.push_str(&format!("; limits not checked, a part of B could not be read: {}", self.unread.join("; ")));
        }
        for n in &self.cut_notes {
            s.push_str(&format!("; {n}"));
        }
        let cut_limits: Vec<&str> = self.signals.iter().filter(|x| x.exceed_b.is_some() && self.cut_b.contains(&x.signal)).map(|x| x.signal.as_str()).collect();
        if !cut_limits.is_empty() {
            s.push_str(&format!("; limits not checked, the last number of {} may be cut", cut_limits.join(", ")));
        }
        if !self.not_checked.is_empty() {
            s.push_str(&format!("; not checked (no overlap): {}", self.not_checked.join(", ")));
        }
        if !self.partly.is_empty() {
            s.push_str(&format!("; partly checked (gap or short cover in B): {}", self.partly.join(", ")));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csv_log::parse;

    /// A synthetic climb: altitude ramps, airspeed holds, pitch oscillates.
    fn flight(n: usize, dt: f64, t0: f64, alt_bias: f64, pitch_gain: f64) -> String {
        let mut s = String::from("time,alt_m,airspeed_mps,pitch_deg\n");
        for i in 0..n {
            let t = t0 + i as f64 * dt;
            let alt = 100.0 + 2.5 * t + alt_bias;
            let pitch = pitch_gain * (t * 1.3).sin();
            s.push_str(&format!("{t:.3},{alt:.4},22.0,{pitch:.5}\n"));
        }
        s
    }

    #[test]
    fn same_flight_is_same() {
        let a = parse(&flight(50, 0.1, 0.0, 0.0, 5.0), None).unwrap();
        let r = compare(&a, &a.clone(), &CompareOptions::default());
        assert_eq!(r.exit, ExitCode::Fine);
        assert_eq!(r.verdict(), "same");
        assert!(r.signals.iter().all(|s| s.max_abs_diff == 0.0 && s.compared == 50));
    }

    #[test]
    fn offset_signal_reports_max_and_rms() {
        let a = parse(&flight(50, 0.1, 0.0, 0.0, 5.0), None).unwrap();
        let b = parse(&flight(50, 0.1, 0.0, 3.0, 5.0), None).unwrap();
        let r = compare(&a, &b, &CompareOptions { tolerance: 0.01, limits: vec![] });
        assert_eq!(r.exit, ExitCode::Different);
        let alt = r.signals.iter().find(|s| s.signal == "alt_m").unwrap();
        assert!((alt.max_abs_diff - 3.0).abs() < 1e-6);
        assert!((alt.rms_diff - 3.0).abs() < 1e-6);
        assert_eq!(r.report.changed.len(), 1);
        assert_eq!(r.report.changed[0]["signal"], "alt_m");
    }

    #[test]
    fn aligns_on_time_with_different_rates() {
        // B is sampled at 4x the rate over the same span; a linear signal interpolates exactly.
        let a = parse(&flight(21, 0.2, 0.0, 0.0, 0.0), None).unwrap();
        let b = parse(&flight(81, 0.05, 0.0, 0.0, 0.0), None).unwrap();
        let r = compare(&a, &b, &CompareOptions { tolerance: 1e-3, limits: vec![] });
        let alt = r.signals.iter().find(|s| s.signal == "alt_m").unwrap();
        assert_eq!(alt.compared, 21);
        assert!(alt.max_abs_diff < 1e-3, "{}", alt.max_abs_diff);
        assert_eq!(r.exit, ExitCode::Fine);
    }

    /// The new log is ten times as fast, and climbs to 500 m between two samples of the old one. At the times of the old
    /// log both are 100 m, which was called the same.
    #[test]
    fn a_spike_between_the_samples_of_a_slower_log_is_not_called_the_same() {
        let slow = parse("time,alt_m\n0,100\n1,100\n2,100\n3,100\n", None).unwrap();
        let fast = |spike: bool| parse(&(0..=30).fold(String::from("time,alt_m\n"), |s, i| s + &format!("{:.1},{}\n", f64::from(i) / 10., if spike && i == 15 { 500 } else { 100 })), None).unwrap();
        let r = compare(&slow, &fast(true), &CompareOptions::default());
        assert_eq!((r.signals[0].max_abs_diff, r.signals[0].between, r.exit), (0., 1, ExitCode::Unchecked));
        assert!(r.verdict().starts_with("not checked") && r.verdict().contains("alt_m") && !r.all_compared(), "{}", r.verdict());
        assert_eq!(compare(&slow, &fast(true), &CompareOptions { tolerance: 400., limits: vec![] }).exit, ExitCode::Fine, "400 is within the tolerance");
        let r = compare(&slow, &fast(false), &CompareOptions::default());
        assert_eq!((r.exit, r.verdict().as_str()), (ExitCode::Fine, "same"));
    }

    #[test]
    fn only_overlap_is_compared() {
        let a = parse(&flight(50, 0.1, 0.0, 0.0, 0.0), None).unwrap();
        let b = parse(&flight(50, 0.1, 2.5, 0.0, 0.0), None).unwrap();
        let r = compare(&a, &b, &CompareOptions::default());
        let alt = r.signals.iter().find(|s| s.signal == "alt_m").unwrap();
        assert_eq!(alt.compared, 25); // t = 2.5 .. 4.9
    }

    #[test]
    fn limit_exceeded_in_b_is_a_condition() {
        let a = parse(&flight(50, 0.1, 0.0, 0.0, 5.0), None).unwrap();
        let b = parse(&flight(50, 0.1, 0.0, 0.0, 12.0), None).unwrap();
        let lim = Limit::parse("pitch_deg:-10:10").unwrap();
        let r = compare(&a, &b, &CompareOptions { tolerance: 0.0, limits: vec![lim] });
        assert_eq!(r.exit, ExitCode::Condition);
        let p = r.signals.iter().find(|s| s.signal == "pitch_deg").unwrap();
        assert_eq!(p.exceed_a.as_ref().unwrap().samples, 0);
        let eb = p.exceed_b.as_ref().unwrap();
        assert!(eb.samples > 0);
        assert!(eb.worst.unwrap().abs() > 10.0);
        assert!(r.verdict().contains("limits exceeded in B: pitch_deg"));
    }

    fn with_limits(a: &FlightLog, b: &FlightLog, limits: &[&str]) -> FlightCompare {
        compare(a, b, &CompareOptions { tolerance: 0.0, limits: limits.iter().map(|l| Limit::parse(l).unwrap()).collect() })
    }

    /// Each of these was passed in silence before.
    #[test]
    fn a_limit_that_cannot_be_held_is_never_passed() {
        let old = parse("time,alt_m\n0,1\n1,2\n", None).unwrap();
        let new = parse("time,alt_m,temp_c\n0,1,20\n1,2,95\n", None).unwrap();
        // A name that the new flight does not have, with what it may have meant.
        let r = with_limits(&old, &new, &["alt::100"]);
        assert_eq!(r.exit, ExitCode::Error);
        assert!(r.verdict().contains("alt is not in the new flight (it has alt_m)"), "{}", r.verdict());
        // A signal that only the new flight has.
        let r = with_limits(&old, &new, &["temp_c::80"]);
        assert_eq!(r.exit, ExitCode::Condition);
        assert_eq!(r.signals.iter().find(|s| s.signal == "temp_c").unwrap().exceed_b.as_ref().unwrap().worst, Some(95.));
        assert_eq!(with_limits(&old, &new, &["temp_c::100"]).exit, ExitCode::Different);
        // The second limit on one signal.
        assert_eq!(with_limits(&new, &new, &["temp_c:0:", "temp_c::80"]).exit, ExitCode::Condition);
        assert_eq!(with_limits(&new, &new, &["temp_c::80", "temp_c::300"]).exit, ExitCode::Condition);
        // Samples that are no number.
        let mut gap = new.clone();
        gap.signals.get_mut("temp_c").unwrap().v[1] = f64::NAN;
        let r = with_limits(&new, &gap, &["temp_c::300"]);
        assert_eq!(r.exit, ExitCode::Unchecked);
        assert!(r.verdict().contains("not checked against the limit: 1 samples of temp_c are invalid (NaN)"), "{}", r.verdict());
        gap.signals.get_mut("temp_c").unwrap().v[0] = f64::NAN;
        assert_eq!(with_limits(&new, &gap, &["temp_c::300"]).exit, ExitCode::Error);
    }

    /// A flight of an autopilot: switched on at `on`, in the air at `up` after that, for 20 s, rolled by `roll` degrees.
    fn autopilot(on: f64, up: f64, roll: f64) -> FlightLog {
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        let t: Vec<f64> = (0..600).map(|i| on + i as f64 * 0.1).collect();
        let mut put = |n: &str, f: &dyn Fn(f64) -> f64| drop(l.signals.insert(n.into(), Series { v: t.iter().map(|t| f(t - on - up)).collect(), t: t.clone() }));
        put("vehicle_land_detected.landed", &|t| f64::from(u8::from(!(0. ..20.).contains(&t))));
        put("vehicle_local_position.z", &|t| if (0. ..20.).contains(&t) { -t.min(20. - t) } else { 0. });
        let half = roll.to_radians() / 2.;
        for (i, v) in [half.cos(), half.sin(), 0., 0.].into_iter().enumerate() {
            put(&format!("vehicle_attitude.q[{i}]"), &|_| v);
        }
        l
    }

    #[test]
    fn two_flights_of_an_autopilot_begin_at_their_takeoff() {
        let (a, b) = (autopilot(100., 5., 10.), autopilot(220., 31., 10.));
        assert_eq!(compare(&a, &b, &CompareOptions::default()).not_checked.len(), 6, "as written they share no moment");
        let (x, y, clock, main) = lined_up(a, b);
        assert_eq!(clock, Clock::Takeoff);
        assert!(main.iter().any(|m| m.1 == "Roll") && main.iter().any(|m| m.1 == "Altitude"), "{main:?}");
        let r = compare(&x, &y, &CompareOptions { tolerance: 0.11, limits: vec![] });
        let height = r.signals.iter().find(|s| s.signal == "vehicle_local_position.height, m").unwrap();
        assert!(height.compared > 200 && height.max_abs_diff < 0.11, "{height:?}");
        // Roll in degrees, as a person says it.
        assert_eq!(with_limits(&x, &y, &["vehicle_attitude.roll:-30:30"]).exit, with_limits(&x, &y, &[]).exit);
        assert_eq!(with_limits(&x, &y, &["vehicle_attitude.roll:-5:5"]).exit, ExitCode::Condition);
        // A log that begins in the air: when it took off is not known, so nothing is called aligned.
        let mut late = autopilot(100., 5., 10.);
        for s in late.signals.values_mut() {
            let from = s.t.partition_point(|t| *t < 110.);
            (s.t, s.v) = (s.t.split_off(from), s.v.split_off(from));
        }
        let (_, _, clock, _) = lined_up(late, autopilot(220., 31., 10.));
        assert_eq!(clock, Clock::InFlight);
        assert!(clock.words().contains("Not aligned"));
        // A table keeps its time.
        let t = parse("time,alt_m\n5,1\n6,2\n", None).unwrap();
        assert_eq!(lined_up(t.clone(), t).2, Clock::AsWritten);
    }

    #[test]
    fn a_person_reads_the_limits_first_and_then_what_was_apart() {
        let old = parse("time,alt_m,temp_c,hum\n0,0,20,50\n1,100,20,50\n2,0,20,50\n", None).unwrap();
        let new = parse("time,alt_m,temp_c,hum\n0,0,20,50\n1,99,60,50\n2,0,60,50\n", None).unwrap();
        let w = with_limits(&old, &new, &["temp_c::40", "alt_m:0:120"]).words();
        assert!(w.contains("[failed] temp_c: 2 samples outside any to 40. First at 1 s, worst 60."), "{w}");
        assert!(w.contains("[passed] alt_m: inside 0 to 120."), "{w}");
        assert!(w.contains("2 of 3 shared signals are different."), "{w}");
        assert!(w.find("temp_c    ").unwrap() < w.find("alt_m    ").unwrap(), "a metre of a hundred is less than 40 degrees of 40: {w}");
        assert!(w.lines().count() < 14, "{w}");
    }

    #[test]
    fn added_removed_and_no_overlap() {
        let a = parse("time,alt_m,gps_fix\n0,1,3\n1,2,3\n", None).unwrap();
        let b = parse("time,alt_m,baro_hpa\n5,1,1013\n6,2,1013\n", None).unwrap();
        let r = compare(&a, &b, &CompareOptions::default());
        assert_eq!(r.report.removed, vec![json!({"signal": "gps_fix"})]);
        assert_eq!(r.report.added, vec![json!({"signal": "baro_hpa"})]);
        assert_eq!(r.not_checked, vec!["alt_m".to_string()]);
        // Added and removed signals make it differ; 1 beats 5.
        assert_eq!(r.exit, ExitCode::Different);
    }

    fn of(stack: &'static str, signals: &[(&str, &[f64], &[f64])]) -> FlightLog {
        FlightLog { stack, signals: signals.iter().map(|(n, t, v)| (n.to_string(), Series { t: t.to_vec(), v: v.to_vec() })).collect(), ..FlightLog::default() }
    }

    fn furthest(a: &FlightLog, b: &FlightLog, name: &str) -> f64 {
        compare(a, b, &CompareOptions::default()).signals.iter().find(|s| s.signal == name).unwrap().max_abs_diff
    }

    /// 3.13 and -3.13 rad are 0.0232 rad apart, 359 and 1 degrees are 2, and halfway from 179 to -179 is 180 and not 0.
    #[test]
    fn a_heading_is_compared_the_short_way_round() {
        let t = [0., 1.];
        let px = |v: f64| of("PX4", &[("vehicle_local_position.heading", &t, &[v, v])]);
        assert!((furthest(&px(3.13), &px(-3.13), "vehicle_local_position.heading") - (std::f64::consts::TAU - 6.26)).abs() < 1e-9);
        let ap = |v: &[f64], t: &[f64]| of("ArduPilot", &[("ATT.Yaw", t, v)]);
        assert!((furthest(&ap(&[359., 359.], &t), &ap(&[1., 1.], &t), "ATT.Yaw") - 2.).abs() < 1e-9);
        assert!(furthest(&ap(&[180.], &[0.5]), &ap(&[179., -179.], &t), "ATT.Yaw") < 1e-9);
        // A real log of ArduPilot names the unit, and calls it "degheading".
        let named = |v: f64| { let mut l = ap(&[v, v], &t); l.units.insert("ATT.Yaw".into(), "degheading".into()); l };
        assert!((furthest(&named(359.), &named(1.), "ATT.Yaw") - 2.).abs() < 1e-9);
        // The yaw setpoints of PX4 are in radians, from -pi to pi.
        for name in ["vehicle_local_position_setpoint.yaw", "trajectory_setpoint.yaw"] {
            let sp = |v: f64| of("PX4", &[(name, &t, &[v, v])]);
            assert!((furthest(&sp(3.13), &sp(-3.13), name) - 0.023_185_307_179_586).abs() < 1e-9, "{name}");
        }
        // A rate is no direction, and neither is a yaw of small numbers whose unit nobody gives: 3 and -3 may be degrees.
        let rate = |v: f64| of("", &[("yaw_rate_deg_s", &t, &[v, v]), ("yaw", &t, &[v, v])]);
        assert_eq!((furthest(&rate(359.), &rate(1.), "yaw_rate_deg_s"), furthest(&rate(3.), &rate(-3.), "yaw")), (358., 6.));
    }

    /// Hold (4) until 1 s, then Takeoff (17). Halfway it is still in Hold, and not in a mode 10.5.
    #[test]
    fn a_mode_keeps_its_last_value() {
        let (a, b) = (of("PX4", &[("vehicle_status.nav_state", &[0.5], &[4.])]), of("PX4", &[("vehicle_status.nav_state", &[0., 1.], &[4., 17.])]));
        assert_eq!(furthest(&a, &b, "vehicle_status.nav_state"), 0.);
        let late = of("PX4", &[("vehicle_status.nav_state", &[1.], &[4.])]);
        assert_eq!(furthest(&late, &b, "vehicle_status.nav_state"), 13.);
        // A flag that is set at 1 s was not half set before.
        for flag in ["vehicle_control_mode.flag_armed", "vehicle_land_detected.ground_contact", "vehicle_land_detected_1.freefall"] {
            let (a, b) = (of("PX4", &[(flag, &[0.5], &[0.])]), of("PX4", &[(flag, &[0., 1.], &[0., 1.])]));
            assert_eq!(furthest(&a, &b, flag), 0., "{flag}");
        }
    }

    /// Lined up at takeoff, one clock is a rounding error early. The landing and the end of the log are still the same.
    #[test]
    fn a_rounding_error_of_the_clock_is_no_difference() {
        let v = [1., 0., 1.];
        let (a, b) = (of("PX4", &[("vehicle_land_detected.landed", &[-1e-14, 1. - 1e-14, 2. + 1e-14], &v)]), of("PX4", &[("vehicle_land_detected.landed", &[0., 1., 2.], &v)]));
        let r = compare(&a, &b, &CompareOptions::default());
        assert_eq!((r.signals[0].max_abs_diff, r.signals[0].uncovered, r.exit), (0., 0, ExitCode::Fine));
    }

    /// q and -q are the same attitude, also when the sign changes from one sample to the next.
    #[test]
    fn a_quaternion_and_its_negative_are_no_difference() {
        let q = |signs: [f64; 3], roll: f64| {
            let (w, x) = ((roll / 2.).cos(), (roll / 2.).sin());
            let t = vec![0., 1., 2.];
            let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
            for (i, v) in [w, x, 0., 0.].into_iter().enumerate() {
                l.signals.insert(format!("vehicle_attitude.q[{i}]"), Series { t: t.clone(), v: signs.iter().map(|s| s * v).collect() });
            }
            l
        };
        let far = |a: &FlightLog, b: &FlightLog| compare(a, b, &CompareOptions::default()).signals.iter().map(|s| s.max_abs_diff).fold(0., f64::max);
        assert_eq!(far(&q([1., 1., 1.], 0.4), &q([-1., 1., -1.], 0.4)), 0.);
        assert!((far(&q([1.; 3], 0.), &q([-1.; 3], 0.4)) - 0.2f64.sin()).abs() < 1e-12, "a real difference stays");
    }

    #[test]
    fn limit_parsing() {
        assert_eq!(Limit::parse("alt_m::120").unwrap(), Limit { signal: "alt_m".into(), min: None, max: Some(120.0) });
        assert_eq!(Limit::parse("ns:x:1:2").unwrap().signal, "ns:x");
        assert!(Limit::parse("alt").is_err());
        assert!(Limit::parse("alt:a:1").is_err());
    }

    #[test]
    fn refused_report_on_read_error() {
        let dir = std::env::temp_dir().join(format!("pilot-refuse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("a.csv");
        std::fs::write(&good, flight(5, 0.1, 0.0, 0.0, 1.0)).unwrap();
        let r = compare_paths(&good, &dir.join("missing.csv"), None, &CompareOptions::default());
        assert_eq!(r.exit, ExitCode::Error);
        assert_eq!(r.report.error.as_ref().unwrap().kind, "read_error");
        let j = r.to_json();
        assert_eq!(j["exit_code"], 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_number_in_one_flight_and_none_in_the_other_is_a_difference() {
        // A's altitude is 100 m all the way. B's sensor gives no number at 2 s. That is not "same".
        let a = parse("time,alt_m\n0,100\n1,100\n2,100\n3,100\n", None).unwrap();
        for b in ["time,alt_m\n0,100\n1,100\n2,NaN\n3,100\n", "time,alt_m\n0,NaN\n1,100\n2,100\n3,100\n"] {
            let b = parse(b, None).unwrap();
            let r = compare(&a, &b, &CompareOptions::default());
            assert_eq!(r.exit, ExitCode::Different, "{}", r.verdict());
            assert_eq!(r.report.changed.len(), 1);
            let r = compare(&b, &a, &CompareOptions { tolerance: 1e9, limits: vec![] });
            assert_eq!(r.exit, ExitCode::Different, "no tolerance covers a number that is not there");
        }
        // No number in both at the same time is the same in both.
        let b = parse("time,alt_m\n0,100\n1,100\n2,NaN\n3,100\n", None).unwrap();
        assert_eq!(compare(&b, &b.clone(), &CompareOptions::default()).exit, ExitCode::Fine);
    }

    /// Nothing from 10 to 40 s, in both logs alike: the limit held on the rest, and what happened in the gap is not known.
    #[test]
    fn a_limit_is_not_passed_over_a_gap() {
        let rows = |step: f64, from: f64, to: f64| (0..=(50. / step).round() as usize).map(|i| i as f64 * step).filter(|t| !(*t > from + 1e-9 && *t < to - 1e-9)).fold(String::from("time,alt\n"), |s, t| s + &format!("{t:.3},100\n"));
        let hole = parse(&rows(0.5, 10., 40.), None).unwrap();
        let r = with_limits(&hole, &hole, &["alt::120"]);
        assert_eq!(r.exit, ExitCode::Unchecked);
        assert!(r.words().contains("[not checked] alt") && r.words().contains("from 10 to 40 s") && !r.words().contains("[passed]"), "{}", r.words());
        // 0.9 s without a sample at 50 Hz are 44 lost ones. An even log passes, and a limit that was exceeded still fails.
        let short = parse(&rows(0.02, 10., 10.9), None).unwrap();
        assert_eq!(with_limits(&short, &short, &["alt::120"]).exit, ExitCode::Unchecked);
        assert_eq!(with_limits(&short, &short, &["alt::90"]).exit, ExitCode::Condition);
        let even = parse(&rows(0.02, 60., 60.), None).unwrap();
        assert_eq!(with_limits(&even, &even, &["alt::120"]).exit, ExitCode::Fine);
        // Without a limit, the 44 samples of the old log in that gap were not compared, so it is not "the same".
        let r = compare(&even, &short, &CompareOptions::default());
        assert_eq!((r.signals[0].in_gaps, r.exit), (44, ExitCode::Unchecked));
    }

    /// 20 samples 3 apart, 10 of them with no number in the new log: the RMS is 3 over 10 samples, not 2.12 over 20.
    #[test]
    fn samples_with_no_number_do_not_lower_the_rms() {
        let row = |new: bool| (0..20).fold(String::from("time,alt\n"), |s, t| s + &format!("{t},{}\n", if !new { "100" } else if t % 2 == 0 { "103" } else { "NaN" }));
        let r = compare(&parse(&row(false), None).unwrap(), &parse(&row(true), None).unwrap(), &CompareOptions::default());
        let alt = &r.signals[0];
        assert_eq!((alt.compared, alt.no_number, alt.rms_diff), (10, 10, 3.));
        assert!(r.exit == ExitCode::Different && r.words().contains("10 of 20 samples have a number in one flight only"), "{}", r.words());
    }

    #[test]
    fn a_gap_in_b_is_not_filled_in_and_called_the_same() {
        // B has nothing from 5 to 35 s: whatever it did there is not known, and a straight line across the gap is no sample.
        let rows = |skip: bool| (0..=40).filter(|t| !(skip && (6..35).contains(t))).fold(String::from("time,alt\n"), |s, t| s + &format!("{t},1\n"));
        let (a, b) = (parse(&rows(false), None).unwrap(), parse(&rows(true), None).unwrap());
        let r = compare(&a, &b, &CompareOptions::default());
        assert_eq!(r.exit, ExitCode::Unchecked, "{}", r.verdict());
        assert!(r.verdict().contains("partly"), "{}", r.verdict());
        // B shorter than a tenth of A is no compare of the whole flight either.
        let short = parse("time,alt\n0,1\n1,1\n2,1\n", None).unwrap();
        assert!(compare(&a, &short, &CompareOptions::default()).verdict().contains("partly"));
    }
}

