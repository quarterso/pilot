//! What keeps a log from giving a clean answer, and a signal read at a time that is not its own.

use crate::log::{FlightLog, Series};

/// Every reason why something may be missing from this log.
pub fn doubts(log: &FlightLog) -> Vec<String> {
    let mut v = vec![];
    if let Some(c) = &log.cut {
        v.push(format!("the log may be cut: {}", c.why));
    }
    if let Some(u) = &log.unread {
        v.push(format!("{} of {} bytes at the end were not read", u.bytes, u.of));
    }
    if let Some(l) = log.perhaps_cut {
        v.push(format!("line {l} has no line end, so its last number may be cut"));
    }
    if !log.gaps.is_empty() {
        v.push(format!("the log has {} dropout(s)", log.gaps.len()));
    }
    if log.torn > 0 {
        v.push(format!("{} damaged bytes", log.torn));
    }
    v
}

/// Why messages are missing in this recording, when all of them are of topics that have none of these signals.
pub fn beside<S: AsRef<str>>(log: &FlightLog, signals: &[S]) -> Option<String> {
    let c = log.cut.as_ref().filter(|c| log.holes && c.signals.is_some())?;
    (!signals.iter().any(|s| c.touches(s.as_ref()))).then(|| c.why.clone())
}

/// The same as [`doubts`] for an answer that comes from these signals alone: what is missing in other topics does not touch it.
pub fn doubts_on<S: AsRef<str>>(log: &FlightLog, signals: &[S]) -> Vec<String> {
    let mut v = doubts(log);
    if beside(log, signals).is_some() {
        // The cut is the first of them.
        v.remove(0);
    }
    v
}

/// The first and last time of the whole log.
pub fn extent(log: &FlightLog) -> Option<(f64, f64)> {
    log.span.or_else(|| {
        let first = log.signals.values().filter_map(|s| s.t.first().copied()).fold(f64::INFINITY, f64::min);
        let last = log.signals.values().filter_map(|s| s.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
        (first <= last).then_some((first, last))
    })
}

/// Why a signal does not speak for the whole of its log: it begins late or stops early.
pub fn short(log: &FlightLog, name: &str, s: &Series) -> Option<String> {
    let (first, last) = extent(log)?;
    let allowed = step_allowed(s) * (1. + 1e-9);
    let (from, to) = (s.t.first().copied()?, s.t.last().copied()?);
    (from - first > allowed || last - to > allowed).then(|| format!("\"{name}\" runs from {} to {} s, and the log from {} to {} s", crate::calc::num(from), crate::calc::num(to), crate::calc::num(first), crate::calc::num(last)))
}

/// Why a signal has lost a number: two rows gave different ones for one time, and only the first was kept.
pub fn doubled(log: &FlightLog, name: &str) -> Option<String> {
    doubled_in(log, name, f64::NEG_INFINITY, f64::INFINITY)
}

/// The same for the part of the log that is judged, and the samples right beside it, since a value at its edge is read between two.
pub fn doubled_in(log: &FlightLog, name: &str, from: f64, to: f64) -> Option<String> {
    let near = log.signals.get(name).map_or(0., step_allowed);
    let t = log.twice.get(name)?.iter().find(|t| **t >= from - near && **t <= to + near)?;
    Some(format!("\"{name}\" has two different numbers at {} s, and only the first of them was read", crate::calc::num(*t)))
}

/// Why no PASS can come from the whole of these signals: one of them has two different numbers at one time, or a blank or a number that
/// is not finite between its first number and its last, or the file gives no unit for it and one was assumed.
pub fn lacks<S: AsRef<str>>(log: &FlightLog, signals: &[S]) -> Vec<String> {
    let missing = |name: &str| {
        let s = log.signals.get(name)?;
        let (first, last) = (s.v.iter().position(|v| v.is_finite())?, s.v.iter().rposition(|v| v.is_finite())?);
        let i = (first..last).find(|i| !s.v[*i].is_finite())?;
        Some(format!("\"{name}\" has a blank or an invalid number at {} s", crate::calc::num(s.t[i])))
    };
    let assumed = |name: &str| log.units.get(name).filter(|u| u.is_empty()).map(|_| format!("the file gives no unit for its {}", name.split(',').next().unwrap_or(name)));
    signals.iter().flat_map(|s| doubled(log, s.as_ref()).into_iter().chain(missing(s.as_ref())).chain(assumed(s.as_ref()))).collect()
}

/// Why a signal, as a check file writes it, may hide a worse value than the one that was found: it has two numbers at one time
/// and only the first was read, or, when all of the record is judged (no `span`), it begins late or stops while the log goes
/// on. The signals of a table have their rows in common; the topics of a flight log begin and end a little apart.
pub(crate) fn hides(log: &FlightLog, text: &str, span: Option<(f64, f64)>) -> Option<String> {
    let s = crate::field::written(log, text).ok()?.0;
    let name = log.signals.iter().find(|(_, x)| std::ptr::eq(*x, s))?.0;
    let (a, b) = span.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
    let twice = std::iter::once(name.clone()).chain(crate::day::sources(name)).find_map(|n| doubled_in(log, &n, a, b));
    if twice.is_some() || span.is_some() || crate::gps::on_change(name) {
        return twice;
    }
    let (first, last) = crate::sensors::record(log);
    let (from, to) = (s.t.first().copied()?, s.t.last().copied()?);
    let least = if log.stack.is_empty() { (0.1, 0.1) } else { (5., 2.) };
    let step = step_allowed(s) * (1. + 1e-9);
    if part(log, &[s]).is_some() {
        return None;
    }
    (from - first > step.max(least.0) || last - to > step.max(least.1)).then(|| format!("\"{name}\" runs from {} to {} s only, and the log from {} to {} s: what it did in the rest is not known. If you mean a part only, write it as the Span", crate::calc::num(from), crate::calc::num(to), crate::calc::num(first), crate::calc::num(last)))
}

/// How a check of the whole record takes a signal that does not have all of it. It stands on each page.
pub(crate) const WHOLE: &str = "The topics of a flight log do not all begin and end together. When the log says when the vehicle flew, a signal has to be there from the first takeoff to the last landing. What it lacks on the ground is named above and was not looked at. In a log that does not say so, a signal that begins more than 5 s late or stops more than 2 s early is Not checked.";

/// The part of a flight log in which all of these signals are there, when it is less than the log and has every flight in it,
/// from the first takeoff to the last landing. None for a table, and for a log that does not say when it flew.
pub(crate) fn part(log: &FlightLog, signals: &[&Series]) -> Option<(f64, f64)> {
    if log.stack.is_empty() || signals.iter().any(|s| s.t.is_empty()) {
        return None;
    }
    let (first, last) = crate::sensors::record(log);
    let from = signals.iter().map(|s| s.t[0]).fold(first, f64::max);
    let to = signals.iter().map(|s| s.t[s.t.len() - 1]).fold(last, f64::min);
    if from <= first && to >= last {
        return None;
    }
    let (up, down) = crate::flight::first_to_last(log)?;
    // A few of its own steps is how a signal is logged, and one second at the most.
    let near = signals.iter().map(|s| step_allowed(s)).fold(0., f64::max).min(1.);
    (from < to && from <= up + near && to >= down - near).then_some((from, to))
}

/// Says in the line under the title which part of the whole record was not looked at, when that is more than a second on the
/// ground. Each signal has the name for the reader and its name in the log.
pub(crate) fn tell(r: &mut quarter_report::Report, log: &FlightLog, names: &[(String, String)]) {
    let (first, last) = crate::sensors::record(log);
    let round = |x: f64| crate::calc::num((x * 1e3).round() / 1e3);
    let mut said: Vec<String> = vec![];
    for (name, key) in names {
        let Ok((s, _, _)) = crate::field::written(log, key) else { continue };
        if part(log, &[s]).is_none() {
            continue;
        }
        let (from, to) = (s.t[0], s.t[s.t.len() - 1]);
        let mut ends = vec![];
        if from - first > 1. {
            ends.push(format!("before {} s", round(from)));
        }
        if last - to > 1. {
            ends.push(format!("after {} s", round(to)));
        }
        // A sheet may name the unit behind the signal: "angle.roll, rad".
        let name = name.rsplit_once(", ").filter(|n| crate::day::unit(n.1).is_some()).map_or(name.as_str(), |n| n.0);
        let line = format!("{name} {}", ends.join(" and "));
        if !ends.is_empty() && !said.contains(&line) {
            said.push(line);
        }
    }
    if !said.is_empty() {
        r.summary = format!("{} The flight is covered. Not in the log, on the ground: {}.", r.summary, said.join("; ")).trim().to_string();
    }
}

/// The longest step between two samples that is still read across: three times the usual one.
pub fn step_allowed(s: &Series) -> f64 {
    crate::field::median_step(&s.t).map_or(0., |m| 3. * m)
}

/// The value at time `x`: a sample at that time, or a straight line between two samples that are no more than `gap` apart.
/// None outside the signal, across a gap, at a blank, and across the wrap of a heading: a step of more than `half` a turn
/// (from `half_turn`, None for a signal that is no heading).
pub fn at(s: &Series, x: f64, gap: f64, half: Option<f64>) -> Option<f64> {
    let i = s.t.partition_point(|t| *t < x);
    let n = s.t.len().min(s.v.len());
    if i < n && s.t[i] == x {
        return Some(s.v[i]).filter(|v| v.is_finite());
    }
    if i == 0 || i >= n {
        return None;
    }
    let (t0, t1, v0, v1) = (s.t[i - 1], s.t[i], s.v[i - 1], s.v[i]);
    if !(t1 > t0 && t1 - t0 <= gap * (1. + 1e-9) && v0.is_finite() && v1.is_finite()) {
        return None;
    }
    if half.is_some_and(|h| (v1 - v0).abs() > h) {
        return None;
    }
    Some(v0 + (v1 - v0) * (x - t0) / (t1 - t0))
}

/// Whether the log itself trusts the sample at `t`, by the last mark at or before it in the signal `flag`: a word such as
/// v_xy_valid, or the fix of a GPS. A log without the mark, and a sample before the first one, is trusted.
pub fn trusted(log: &FlightLog, flag: &str, t: f64, good: fn(f64) -> bool) -> bool {
    log.signals.get(flag).is_none_or(|g| g.t.partition_point(|x| *x <= t).checked_sub(1).is_none_or(|i| good(g.v[i])))
}

/// The signal with the mark that a log keeps beside this one, and which of its numbers say that a sample is good. None for a signal
/// without one.
pub(crate) fn mark(signal: &str) -> Option<(String, fn(f64) -> bool)> {
    if let Some(n) = signal.strip_prefix("vehicle_local_position.") {
        let flag = match n {
            "vx" | "vy" => "v_xy_valid",
            "vz" => "v_z_valid",
            "x" | "y" => "xy_valid",
            "z" | "height, m" => "z_valid",
            _ => return None,
        };
        return Some((format!("vehicle_local_position.{flag}"), (|v| v != 0.) as fn(f64) -> bool));
    }
    let gps = signal.strip_suffix(".Spd").filter(|t| t.starts_with("GPS"))?;
    Some((format!("{gps}.Status"), (|v| v >= 2.) as fn(f64) -> bool))
}

/// [`at`] for a signal with such a mark: None too when a sample that the value is made of is not trusted.
pub fn at_trusted(log: &FlightLog, name: &str, flag: &str, good: fn(f64) -> bool, x: f64) -> Option<f64> {
    let s = log.signals.get(name)?;
    let i = s.t.partition_point(|t| *t < x);
    let from = if s.t.get(i) == Some(&x) { i } else { i.checked_sub(1)? };
    let ok = s.t.iter().take(i + 1).skip(from).all(|t| trusted(log, flag, *t, good));
    at(s, x, step_allowed(s), None).filter(|_| ok)
}

/// Whether a signal is named as a direction, which jumps from one end of its range to the other.
pub fn heading(name: &str) -> bool {
    let n = name.to_lowercase();
    ["yaw", "heading", "course", "hdg"].iter().any(|w| n.contains(w))
}

/// Half a turn in the numbers of a signal that is named as a heading; None for any other signal. `per`: the radians in one
/// of its unit, when its unit is an angle. With no such unit it is 180 when a value is beyond 2 pi, and pi otherwise.
pub fn half_turn(name: &str, s: &Series, per: Option<f64>) -> Option<f64> {
    use std::f64::consts::{PI, TAU};
    heading(name).then(|| match per {
        Some(p) => PI / p,
        None if s.v.iter().any(|v| v.is_finite() && v.abs() > TAU) => 180.,
        None => PI,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_turn_is_in_the_unit_of_the_signal() {
        let of = |v: [f64; 2]| Series { t: vec![0., 1.], v: v.to_vec() };
        let (deg, rad) = (of([350., 354.]), of([1., 3.]));
        let pi = std::f64::consts::PI;
        assert_eq!(half_turn("yaw", &rad, Some(pi / 180.)), Some(180.));
        assert_eq!((half_turn("yaw", &deg, None), half_turn("yaw", &rad, None), half_turn("alt", &deg, None)), (Some(180.), Some(pi), None));
        // 4 degrees are read across, 4 radians are not.
        assert_eq!((at(&deg, 0.5, 1., Some(180.)), at(&of([-2., 2.]), 0.5, 1., Some(pi))), (Some(352.), None));
    }
}
