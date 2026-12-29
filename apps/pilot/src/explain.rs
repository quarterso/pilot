//! What changed between two versions of a file of Pilot's: what Kernel and Hub show, asked through `--explain`.
#![allow(unused_imports)]

use std::path::Path;

use quarter_explain::{Line, Parts, Sort, count, headline, line, num, plain, with_unit};
use quarter_link::Kind;

/// A file's text, without the mark at its start. A file that is no UTF-8 is not compared.
fn text(b: &[u8]) -> Result<String, Parts> {
    String::from_utf8(b.to_vec()).map(|s| s.trim_start_matches('\u{feff}').to_string()).map_err(|_| Parts::no("it is not plain UTF-8 text"))
}

macro_rules! both {
    ($a:expr, $b:expr) => {
        match (text($a), text($b)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(p), _) | (_, Err(p)) => return Some(p),
        }
    };
}

/// Pilot's engine for [`quarter_explain::serve`].
pub fn parts(kind: Kind, _path: &Path, before: &[u8], after: &[u8]) -> Option<Parts> {
    Some(match kind {
        Kind::FlightLog => flight(before, after),
        Kind::Rocket => rocket(before, after),
        Kind::Aircraft => { let (a, b) = both!(before, after); aircraft(&a, &b) }
        _ => return None,
    })
}

/// The settings a flight log was flown with, for `--params`.
pub fn params(log: &[u8]) -> Option<std::collections::BTreeMap<String, f64>> {
    crate::log::read_bytes(log, None).ok().map(|l| l.params)
}

// ---------- Pilot

fn flight(a: &[u8], b: &[u8]) -> Parts {
    use crate::compare::{Clock, CompareOptions, FlightCompare, compare, lined_up};
    use crate::log::read_bytes;
    let (a, b) = match (read_bytes(a, None), read_bytes(b, None)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return Parts::no(e.message),
    };
    // Both from their takeoff, as `pilot compare` does: the clocks of two autopilots begin when each was switched on.
    let (a, b, clock, _) = lined_up(a, b);
    let mut gone: Vec<&String> = a.signals.keys().filter(|k| !b.signals.contains_key(*k)).collect();
    let mut new: Vec<&String> = b.signals.keys().filter(|k| !a.signals.contains_key(*k)).collect();
    gone.sort();
    new.sort();
    let d = FlightCompare { clock, ..compare(&a, &b, &CompareOptions::default()) };
    let differ: Vec<_> = d.signals.iter().filter(|s| s.max_abs_diff > 0.).collect();
    let mut lines: Vec<Line> = vec![];
    if let (Some(x), Some(y)) = (length(&a), length(&b)) {
        if (x - y).abs() > 1e-6 {
            lines.push(line(Sort::Changed, "The flight", "length", format!("{} s", num(x)), format!("{} s", num(y))));
        }
    }
    let top = |s: &crate::log::Series| s.v.iter().copied().filter(|v| v.is_finite()).fold(f64::NEG_INFINITY, f64::max);
    for s in &differ {
        let (x, y) = (&a.signals[&s.signal], &b.signals[&s.signal]);
        let low = |s: &crate::log::Series| s.v.iter().copied().filter(|v| v.is_finite()).fold(f64::INFINITY, f64::min);
        let (field, p, q) = if s.signal.ends_with("local_position.z") {
            // PX4 counts down from where it took off.
            ("height, m", -low(x), -low(y))
        } else if (top(x) - top(y)).abs() >= (low(x) - low(y)).abs() {
            ("highest", top(x), top(y))
        } else {
            ("lowest", low(x), low(y))
        };
        lines.push(line(Sort::Changed, &s.signal, field, num(p), num(q)));
        let at = s.max_diff_t.map(|t| format!("at {} s", num(t))).unwrap_or_default();
        lines.push(line(Sort::Look, &s.signal, "furthest apart", num(s.max_abs_diff), at));
    }
    // What the vehicle was set to: the reason two flights differ is often here.
    // The numbers are compared, not their text: 10682635 and 10682636 are both written 1.068e7.
    let moved = crate::params::changes(&a.params, &b.params);
    lines.extend(moved.iter().map(|(n, x, y)| {
        let short = |v: &Option<f64>| v.map(num).unwrap_or_default();
        let full = |v: &Option<f64>| v.map(crate::params::shown).unwrap_or_default();
        let (p, q) = if short(x) == short(y) { (full(x), full(y)) } else { (short(x), short(y)) };
        line(Sort::Changed, n.as_str(), "setting", p, q)
    }));
    lines.extend(new.iter().map(|n| line(Sort::Added, n.as_str(), "signal", "", "")));
    lines.extend(gone.iter().map(|n| line(Sort::Removed, n.as_str(), "signal", "", "")));
    Parts {
        headline: headline(&[(moved.len(), "setting changed", "settings changed"), (differ.len(), "signal differs", "signals differ"), (new.len(), "signal added", "signals added"), (gone.len(), "signal removed", "signals removed")], if d.all_compared() { "The same flight" } else { "Not everything was compared. No difference in the rest" }),
        lines,
        not_checked: d.not_checked.iter().map(|s| format!("{s}: the two logs share no moment in time."))
            .chain(d.partly.iter().map(|s| format!("{s}: compared only in part. The new log has a gap there, or does not cover the old one.")))
            .chain(d.doubled().map(|n| format!("{n}.")))
            .chain(d.undecoded().map(|n| format!("{n}.")))
            .chain((clock == Clock::InFlight).then(|| "The alignment of the two flights: a log begins in flight, so its takeoff is not known. Compared from the start of each log.".to_string()))
            .collect(),
        refused: None,
    }
}

fn length(l: &crate::log::FlightLog) -> Option<f64> {
    let first = l.signals.values().filter_map(|s| s.t.first().copied()).fold(f64::INFINITY, f64::min);
    let last = l.signals.values().filter_map(|s| s.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
    (last >= first).then_some(last - first)
}

/// What changed in a rocket, and what that does to its flight.
fn rocket(a: &[u8], b: &[u8]) -> Parts {
    let all = match crate::rocket::changes(a, b) {
        Ok(v) => v,
        Err(e) => return Parts::no(e),
    };
    let made = all.iter().filter(|c| c.0 != "The flight").count();
    let does = all.iter().filter(|c| c.0 == "The flight").map(|c| if c.2.is_empty() { c.3.clone() } else { format!("{} {} to {}", c.1.to_lowercase(), c.2, c.3) }).last();
    let count = format!("{made} {}", if made == 1 { "change" } else { "changes" });
    Parts {
        headline: match (made, does) { (0, None) => "The same rocket, written another way".into(), (_, Some(d)) => format!("{count}: {d}"), _ => count },
        lines: all.into_iter().map(|(what, field, before, after)| line(if before.is_empty() { Sort::Added } else if after.is_empty() { Sort::Removed } else { Sort::Changed }, what, field, before, after)).collect(),
        ..Parts::default()
    }
}

/// What changed in an aircraft, and what that does to how it flies.
fn aircraft(a: &str, b: &str) -> Parts {
    use crate::plane::{Foils, Plane, Study, changes};
    let (a, b) = match (Plane::read(a), Plane::read(b)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return Parts::no(e),
    };
    let mut lines: Vec<Line> = changes(&a, &b).into_iter().map(|(what, field, before, after)| line(if before.is_empty() { Sort::Added } else if after.is_empty() { Sort::Removed } else { Sort::Changed }, what, field, before, after)).collect();
    let made = lines.len();
    let mut foils = Foils::default();
    let mut not_checked = vec![];
    let mut does = vec![];
    match (Study::new(&a, &mut foils), Study::new(&b, &mut foils)) {
        (Ok(x), Ok(y)) => {
            for (what, p, q, unit, places) in [
                ("Mass", x.weight.mass * 1e3, y.weight.mass * 1e3, "g", 0),
                ("Balance, from the front", x.weight.at[0] * 1e3, y.weight.at[0] * 1e3, "mm", 0),
                ("Margin", x.margin() * 100., y.margin() * 100., "%", 1),
                ("Stall", x.stall, y.stall, "m/s", 1),
                ("Furthest", x.furthest.range / 1e3, y.furthest.range / 1e3, "km", 0),
            ] {
                if what == "Furthest" && (x.energy_beyond(&a) || y.energy_beyond(&b)) {
                    not_checked.push("How far it flies: no battery of this weight holds that much. Check battery under [power], in Wh.".into());
                    continue;
                }
                let (p, q) = (format!("{p:.places$} {unit}"), format!("{q:.places$} {unit}"));
                if p != q {
                    does.push(format!("{} {p} to {q}", what.split(',').next().unwrap_or(what).to_lowercase()));
                    lines.push(line(Sort::Changed, "How it flies", what, p, q));
                }
            }
            let bad = |s: &Study| s.checks.iter().filter(|c| c.grade == crate::plane::Grade::Stop).map(|c| c.title.clone()).collect::<Vec<_>>();
            let old = bad(&x);
            // The first one says the most, so it ends up in front.
            for t in bad(&y).into_iter().rev().filter(|t| !old.contains(t)) {
                does.insert(0, t.clone());
                lines.insert(0, line(Sort::Added, "How it flies", "", "", t));
            }
        }
        (Err(e), _) | (_, Err(e)) => not_checked.push(format!("What this does to how it flies: {e}.")),
    }
    let count = format!("{made} {}", if made == 1 { "change" } else { "changes" });
    Parts { headline: match (made, does.first()) { (0, _) => "The same aircraft, written another way".into(), (_, Some(d)) => format!("{count}: {d}"), _ => count }, lines, not_checked, refused: None }
}
