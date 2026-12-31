//! What happened in a flight, from either autopilot's log: the facts a person asks for first, the modes, what the
//! vehicle said, and what is worth a look. Every look names the limit it was held against and where that limit is
//! from: the vehicle's own settings where it has one, else a number written here.

use std::collections::BTreeMap;

use crate::log::{FlightLog, Series};
use crate::usable;

/// The position that a PX4 works out, and what it says of each number in it: 1 is valid.
const PLACE: &str = "vehicle_local_position";
const VALID: fn(f64) -> bool = |v| v != 0.;

#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    /// Something went wrong.
    Bad,
    /// It can go wrong, or it is why something else did.
    Watch,
    /// Worth knowing.
    Note,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub grade: Grade,
    pub title: String,
    pub detail: String,
    /// When it was first so, in seconds of the log.
    pub at: Option<f64>,
    /// Curves that show it.
    pub signals: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub t: f64,
    pub level: u8,
    pub text: String,
}

/// Curves that stand for one thing, whatever the autopilot calls them.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub name: &'static str,
    /// Signal, the name to show, and its unit.
    pub curves: Vec<(String, String, &'static str)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flight {
    pub log: FlightLog,
    pub facts: Vec<Fact>,
    pub modes: Vec<Span>,
    /// When it was off the ground.
    pub air: Vec<Span>,
    /// A table that was read as a rocket's, and does not show that it is one flight of a rocket: it can be a drone's. `air` and
    /// `modes` are then only for the eye, and no limit is held in them.
    pub unclear: bool,
    /// How high a rocket was over the pad when its log ended before the landing, or anything else in a table that went up fast.
    pub ends_at: Option<f64>,
    /// Whether a table begins on the way up, so that its first height is not that of the ground.
    pub begins_up: bool,
    /// Where a plane was on the ground although its autopilot still reported it as flying: since when, and until when it did.
    pub rolled: Vec<(f64, f64)>,
    pub events: Vec<Event>,
    pub looks: Vec<Look>,
    pub views: Vec<View>,
    /// What could not be looked at, and why. Always shown: silence would read as "fine".
    pub not_checked: Vec<String>,
}

/// The names of PX4's modes, from its vehicle_status message.
pub(crate) fn px4_mode(n: i64) -> String {
    match n {
        0 => "Manual",
        1 => "Altitude",
        2 => "Position",
        3 => "Mission",
        4 => "Hold",
        5 => "Return",
        6 => "Position slow",
        10 => "Acro",
        12 => "Descend",
        13 => "Termination",
        14 => "Offboard",
        15 => "Stabilized",
        17 => "Takeoff",
        18 => "Land",
        19 => "Follow",
        20 => "Precision land",
        21 => "Orbit",
        22 => "VTOL takeoff",
        _ => return format!("Mode {n}"),
    }
    .into()
}

/// ArduCopter's modes. Planes and rovers use other numbers, so there the number is shown.
fn copter_mode(n: i64) -> String {
    match n {
        0 => "Stabilize",
        1 => "Acro",
        2 => "AltHold",
        3 => "Auto",
        4 => "Guided",
        5 => "Loiter",
        6 => "RTL",
        7 => "Circle",
        9 => "Land",
        11 => "Drift",
        13 => "Sport",
        14 => "Flip",
        15 => "AutoTune",
        16 => "PosHold",
        17 => "Brake",
        18 => "Throw",
        20 => "Guided, no GPS",
        21 => "SmartRTL",
        22 => "FlowHold",
        23 => "Follow",
        24 => "ZigZag",
        27 => "Auto RTL",
        _ => return format!("Mode {n}"),
    }
    .into()
}

fn spans(s: &Series, end: f64, name: impl Fn(f64) -> Option<String>) -> Vec<Span> {
    let mut out: Vec<Span> = vec![];
    let mut now: Option<(f64, String)> = None;
    for (t, v) in s.t.iter().zip(&s.v) {
        let n = name(*v);
        if now.as_ref().map(|(_, o)| o) != n.as_ref() {
            if let Some((from, name)) = now.take() {
                out.push(Span { from, to: *t, name });
            }
            now = n.map(|n| (*t, n));
        }
    }
    if let Some((from, name)) = now {
        out.push(Span { from, to: end.max(from), name });
    }
    out
}

fn total(v: &[Span]) -> f64 {
    v.iter().map(|s| s.to - s.from).sum()
}

fn within(v: &[Span], t: f64) -> bool {
    v.iter().any(|s| t >= s.from && t <= s.to)
}

/// What stands behind a number when samples of the flight are left out of it.
pub(crate) fn part(lost: bool) -> &'static str {
    if lost { ", without the samples marked as not valid" } else { "" }
}

/// The largest speed of the GPS, when `most`, the largest of the autopilot's estimate in the same times, is far from it: more than
/// 1.5 times and more than 5 m/s apart. A GPS that is the faster one counts only with a speed that it has for a second.
pub(crate) fn far_from_gps(most: f64, gps: &Series, counts: impl Fn(f64) -> bool) -> Option<f64> {
    let far = |a: f64, b: f64| a > 1.5 * b && a - b > 5.;
    let all: Vec<(f64, f64)> = gps.t.iter().copied().zip(gps.v.iter().copied()).filter(|p| counts(p.0)).collect();
    let top = all.iter().map(|p| p.1).reduce(f64::max)?;
    if far(most, top) {
        return Some(top);
    }
    let kept = |i: usize| {
        let to = all[i..].iter().position(|p| p.0 >= all[i].0 + 1.)?;
        all[i..=i + to].iter().map(|p| p.1).reduce(f64::min)
    };
    (0..all.len()).filter_map(kept).reduce(f64::max).filter(|v| far(*v, most))
}

pub fn clock(s: f64) -> String {
    let s = s.max(0.);
    if s < 60. { format!("{s:.0} s") } else { format!("{} min {:02} s", (s / 60.) as u64, (s % 60.) as u64) }
}

/// How long and since when something held, from the points where it did. A hole in the data is not counted as time.
fn held(s: &Series, only: &[Span], yes: impl Fn(f64) -> bool) -> (f64, Option<f64>) {
    let (mut sum, mut first) = (0., None);
    for w in 0..s.t.len() {
        if yes(s.v[w]) && (only.is_empty() || within(only, s.t[w])) {
            first.get_or_insert(s.t[w]);
            if let Some(next) = s.t.get(w + 1) {
                sum += (next - s.t[w]).min(1.);
            }
        }
    }
    (sum, first)
}

/// Where a signal has no number between two times: before it begins, after it ends, and in every hole. A few of its own steps
/// without one is how it was logged, and no hole: at least 1 s, and 3 s at most, because of more than that nobody can say what
/// happened in between.
pub(crate) fn blind(s: &Series, from: f64, to: f64) -> Vec<(f64, f64)> {
    let t: Vec<f64> = s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite()).map(|(t, _)| *t).collect();
    let step = crate::day::median(t.windows(2).map(|w| w[1] - w[0]).collect()).unwrap_or(0.);
    let most = (3. * step).clamp(1., 3.);
    let (mut out, mut last) = (vec![], from);
    for x in t.into_iter().filter(|t| *t > from && *t < to).chain([to]) {
        if x - last > most {
            out.push((last, x));
        }
        last = x;
    }
    out
}

/// The value of a signal at a time that lies in none of its holes, which are in order. A line drawn over a hole is no value.
pub(crate) fn known(s: &Series, holes: &[(f64, f64)], t: f64) -> Option<f64> {
    if holes.get(holes.partition_point(|h| h.1 <= t)).is_some_and(|h| h.0 < t) { None } else { s.at(t) }
}

/// What is left of a time without these spans, which are in order.
fn without(hole: (f64, f64), spans: &[Span]) -> Vec<(f64, f64)> {
    let (mut out, mut from) = (vec![], hole.0);
    for s in spans.iter().filter(|s| s.to > hole.0 && s.from < hole.1) {
        if s.from > from {
            out.push((from, s.from));
        }
        from = from.max(s.to);
    }
    if from < hole.1 {
        out.push((from, hole.1));
    }
    out
}

/// Roll and pitch in degrees from a quaternion's four signals.
fn lean(l: &FlightLog, base: &str) -> Option<(Series, Series)> {
    let q: Vec<&Series> = (0..4).map(|i| l.signals.get(&format!("{base}[{i}]"))).collect::<Option<_>>()?;
    let n = q.iter().map(|s| s.v.len()).min()?;
    let (mut roll, mut pitch) = (Series::default(), Series::default());
    for i in 0..n {
        let [w, x, y, z] = [q[0].v[i], q[1].v[i], q[2].v[i], q[3].v[i]];
        if [w, x, y, z].iter().any(|v| !v.is_finite()) {
            continue;
        }
        // The formulas hold for a length of one. Another length is the same turn; four zeros are none.
        let n = w * w + x * x + y * y + z * z;
        if !(n > 0. && n.is_finite()) {
            continue;
        }
        let t = q[0].t[i];
        roll.t.push(t);
        roll.v.push((2. * (w * x + y * z)).atan2(n - 2. * (x * x + y * y)).to_degrees());
        pitch.t.push(t);
        pitch.v.push((2. * (w * y - z * x) / n).clamp(-1., 1.).asin().to_degrees());
    }
    Some((roll, pitch))
}

/// When the log began and ended, by the signals that were written over and over. PX4 begins a log with the last value of
/// each topic, at the time it was sent, which can be minutes before. Those few would make a log of 7 seconds one of 20 minutes.
/// Some topics come then with twenty old messages and more, so the head of the file counts where it can be true.
fn ran(log: &FlightLog) -> Option<(f64, f64)> {
    let over = |least: usize| {
        let of = || log.signals.values().filter(|s| s.t.len() >= least);
        let start = of().map(|s| s.t[0]).fold(f64::INFINITY, f64::min);
        (start.is_finite()).then(|| (start, of().map(|s| s.t[s.t.len() - 1]).fold(f64::NEG_INFINITY, f64::max)))
    };
    let (start, end) = over(20).or_else(|| over(1))?;
    Some((log.began.filter(|b| *b > start && *b < end).unwrap_or(start), end))
}

/// Puts the clock of a log at the start of the log, once. PX4 and ArduPilot count from when the vehicle was switched on, and a
/// telemetry log from 1970, so the same second would mean two moments: one in the window and one in a command. Returns how
/// much was taken off.
pub(crate) fn from_start(log: &mut FlightLog) -> f64 {
    let mut shift = 0.;
    if log.from_start {
        return shift;
    }
    // The clock starts where the log does, not when the vehicle was switched on.
    // A few messages can carry a time of another clock, such as the date. They are left out, not believed.
    let mut middle: Vec<f64> = log.signals.values().filter_map(|s| Some((s.t.first()? + s.t.last()?) / 2.)).collect();
    middle.sort_by(f64::total_cmp);
    if let Some(m) = middle.get(middle.len() / 2).copied() {
        log.signals.retain(|_, s| s.t.first().is_none_or(|t| (t - m).abs() < 86_400.) && s.t.last().is_none_or(|t| (t - m).abs() < 86_400.));
    }
    if let Some((start, end)) = ran(log) {
        log.signals.retain(|_, s| {
            // A signal with no sample at all stays: a limit on it is Not checked and says so, and it is never left out.
            let blank = s.t.is_empty();
            // An old value that still stood when the log began counts from there. One after the end is of another clock.
            let old = s.t.partition_point(|t| *t < start);
            if old > 0 {
                s.t[old - 1] = start;
                let twice = s.t.get(old) == Some(&start);
                s.t.drain(..if twice { old } else { old - 1 });
                s.v.drain(..if twice { old } else { old - 1 });
            }
            let keep = s.t.partition_point(|t| *t <= end + 1.);
            s.t.truncate(keep);
            s.v.truncate(keep);
            s.t.iter_mut().for_each(|t| *t -= start);
            keep > 0 || blank
        });
        log.messages.iter_mut().for_each(|m| m.t = (m.t - start).max(0.));
        log.changed.iter_mut().for_each(|m| m.t = (m.t - start).max(0.));
        log.gaps.iter_mut().for_each(|m| m.t -= start);
        log.began = log.began.map(|b| b - start);
        log.span = log.span.map(|(a, b)| (a - start, b - start));
        log.from_start = true;
        shift = start;
        // What is older than the log was cut off above, so nothing of it is lost.
        log.twice.retain(|_, t| {
            t.retain(|t| *t >= start);
            t.iter_mut().for_each(|t| *t -= start);
            !t.is_empty()
        });
    }
    shift
}

/// When a log was in the air, with its clock as it is, as Flight works it out. None when the log does not say.
pub(crate) fn air_of(log: &FlightLog) -> Option<Vec<(f64, f64)>> {
    let mut f = Flight { log: log.clone(), ..Flight::default() };
    if !f.knows_air() || f.log.stack == crate::altimeter::STACK {
        return None;
    }
    f.air = f.in_the_air(f.end());
    f.drop_false_start();
    f.end_on_the_ground();
    Some(f.air.iter().map(|s| (s.from, s.to)).collect())
}

/// From the first takeoff to the last landing. Where the log does not show one of them, from its start or to its end. None when
/// it does not say when it was in the air, or never was.
pub(crate) fn first_to_last(log: &FlightLog) -> Option<(f64, f64)> {
    let mut f = Flight { log: log.clone(), ..Flight::default() };
    if !f.knows_air() || f.log.stack == crate::altimeter::STACK {
        return None;
    }
    f.air = f.in_the_air(f.end());
    f.drop_false_start();
    f.end_on_the_ground();
    let (up, down) = (f.air.first()?.from, f.air.last()?.to);
    let (takeoff, landing) = f.seen();
    let (first, last) = crate::sensors::record(log);
    Some((if takeoff { up } else { up.min(first) }, if landing { down } else { down.max(last) }))
}

impl Flight {
    pub fn new(mut log: FlightLog) -> Flight {
        from_start(&mut log);
        // Curves that people ask for and no log has as such.
        for (base, as_) in [("vehicle_attitude.q", "vehicle_attitude"), ("vehicle_attitude_setpoint.q_d", "vehicle_attitude_setpoint")] {
            if let Some((r, p)) = lean(&log, base) {
                log.signals.entry(format!("{as_}.roll, °")).or_insert(r);
                log.signals.entry(format!("{as_}.pitch, °")).or_insert(p);
            }
        }
        for (from, to) in [("vehicle_local_position.z", "vehicle_local_position.height, m")] {
            if let Some(s) = log.signals.get(from).map(|s| Series { t: s.t.clone(), v: s.v.iter().map(|v| -v).collect() }) {
                log.signals.insert(to.into(), s);
            }
        }
        crate::launch::adopt(&mut log, false);
        let mut f = Flight { log, ..Flight::default() };
        if f.log.stack == crate::altimeter::STACK {
            crate::launch::tell(&mut f);
        } else {
            f.read();
        }
        f
    }

    /// The flight of a log that is the log of a flight already (its clock is begun, its curves are made): only what is read from it is
    /// worked out again. For a log that was taken a value away from.
    pub fn rerun(log: FlightLog) -> Flight {
        let mut f = Flight { log, ..Flight::default() };
        if f.log.stack == crate::altimeter::STACK {
            crate::launch::tell(&mut f);
        } else {
            f.read();
        }
        f
    }

    /// The points that could not be checked, without what is always said of a rocket.
    pub fn open_checks(&self) -> usize {
        self.not_checked.iter().filter(|n| *n != crate::launch::CAUTION).count()
    }

    /// What is said when there is no warning, and whether something is open. It is never more than that: a check that did
    /// not run is not a good one.
    pub fn no_warnings(&self) -> Option<(String, bool)> {
        self.looks.is_empty().then(|| match self.open_checks() {
            0 => ("No warnings from the checks on this page.".into(), false),
            n => (format!("No warnings from the checks that ran. {n} not checked, see below."), true),
        })
    }

    fn get(&self, names: &[&str]) -> Option<(&str, &Series)> {
        names.iter().find_map(|n| self.log.signals.get_key_value(*n)).filter(|(_, s)| !s.v.is_empty()).map(|(n, s)| (n.as_str(), s))
    }

    /// The same signal of every sensor of its kind: "GPS.NSats", "GPS_1.NSats". What is wrong with the second one is wrong.
    fn each(&self, name: &str) -> Vec<(&str, &Series)> {
        let Some((topic, field)) = name.split_once('.') else { return vec![] };
        let nth = |t: &str| t == topic || t.strip_prefix(topic).and_then(|r| r.strip_prefix('_')).is_some_and(|k| k.parse::<u32>().is_ok());
        self.log.signals.iter().filter(|(n, s)| !s.v.is_empty() && n.split_once('.').is_some_and(|(t, f)| f == field && nth(t))).map(|(n, s)| (n.as_str(), s)).collect()
    }

    /// The first of these settings that the vehicle has.
    fn set(&self, names: &[&'static str]) -> Option<(&'static str, f64)> {
        names.iter().find_map(|n| self.log.params.get(*n).map(|v| (*n, *v)))
    }

    /// Whether it hovers on its motors. The rules for how a multirotor leans and shares its thrust are not true for a
    /// plane, so without knowing, they are not used.
    fn hovers(&self) -> Option<bool> {
        if self.log.stack == "ArduPilot" {
            return self.log.info.get("firmware").map(|f| f.contains("Copter"));
        }
        if let Some(t) = self.set_of("MAV_TYPE") {
            // Quad, hexa, octo, tri and their kin; 1 is a plane, 19 to 25 are VTOLs.
            return Some(matches!(t as i64, 2 | 13 | 14 | 15 | 29 | 35));
        }
        self.get(&["vehicle_status.system_type"]).map(|(_, s)| matches!(s.v.last().copied().unwrap_or(0.) as i64, 2 | 13 | 14 | 15 | 29 | 35))
            .or_else(|| self.get(&["vehicle_status.vehicle_type"]).map(|(_, s)| s.v.iter().all(|v| *v == 1.)))
    }

    pub fn end(&self) -> f64 {
        self.log.signals.values().filter_map(|s| s.t.last().copied()).fold(0., f64::max)
    }

    fn read(&mut self) {
        let end = self.end();
        self.ends_at = self.log.info.get(crate::launch::END_HEIGHT).and_then(|h| h.parse().ok());
        self.begins_up = self.log.info.contains_key(crate::launch::BEGINS_UP);
        let px4 = self.log.stack == "PX4";
        let copter = self.log.info.get("firmware").is_none_or(|f| f.contains("Copter"));
        self.modes = match self.get(&["vehicle_status.nav_state", "MODE.ModeNum", "MODE.Mode"]) {
            Some((n, s)) => {
                let ardu = n.starts_with("MODE");
                spans(s, end, |v| Some(if !ardu { px4_mode(v as i64) } else if copter { copter_mode(v as i64) } else { format!("Mode {v:.0}") }))
            }
            None => vec![],
        };
        self.air = self.in_the_air(end);
        self.drop_false_start();
        self.end_on_the_ground();
        self.events = self.log.messages.iter().map(|m| Event { t: m.t, level: m.level, text: m.text.clone() }).chain(self.log.changed.iter().map(|s| Event { t: s.t, level: 5, text: format!("{} changed from {} to {}", s.name, short(s.from), short(s.to)) })).collect();
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        let (mut looks, mut not) = (vec![], vec![]);
        self.facts = self.the_facts(end, &mut not);
        self.views = self.the_views(px4);
        self.look(end, &mut looks, &mut not);
        looks.sort_by(|a: &Look, b| a.grade.cmp(&b.grade));
        (self.looks, self.not_checked) = (looks, not);
    }

    fn in_the_air(&self, end: f64) -> Vec<Span> {
        let name = || Some("Flight".to_string());
        if let Some((_, s)) = self.get(&["vehicle_land_detected.landed"]) {
            return spans(s, end, |v| if v == 0. { name() } else { None });
        }
        // ArduPilot says it itself: a copter as events, 28 in the air and 18 or 11 landed or switched off, a plane as a state.
        if self.told_takeoff().is_some() {
            let (t, v) = self.ups().unwrap_or_default().into_iter().map(|(t, up)| (t, f64::from(up))).unzip();
            return spans(&Series { t, v }, end, |v| if v == 1. { name() } else { None });
        }
        let (flying, over) = match self.air_from() { Some(n @ "STAT.isFlying") => (self.get(&[n]), 0.5), Some(n) => (self.get(&[n]), 0.15), None => (None, 0.) };
        // An older copter log: while it is armed and its motors push.
        if let Some((_, s)) = flying {
            let v = spans(s, end, |v| if v > over { name() } else { None });
            // A short drop of the throttle is no landing.
            let mut out: Vec<Span> = vec![];
            for s in v {
                match out.last_mut().filter(|o| s.from - o.to < 3.) {
                    Some(o) => o.to = s.to,
                    None => out.push(s),
                }
            }
            return out.into_iter().filter(|s| s.to - s.from > 2.).collect();
        }
        vec![]
    }

    /// Whether the log says at all when it was in the air. One of a robot, or one without a landing detector, does not. Nor does a
    /// table of time and height that can be a drone's.
    pub fn knows_air(&self) -> bool {
        if self.log.stack == crate::altimeter::STACK {
            return !self.unclear;
        }
        self.air_from().is_some() || self.told_takeoff().is_some()
    }

    /// The events of an ArduPilot copter, when one of them is that it took off.
    fn told_takeoff(&self) -> Option<&Series> {
        self.get(&["EV.Id"]).map(|(_, s)| s).filter(|s| s.v.contains(&28.))
    }

    /// What the log says at its samples: in the air or not. None when it does not say, and for a rocket.
    fn ups(&self) -> Option<Vec<(f64, bool)>> {
        if let Some(s) = self.told_takeoff() {
            let mut v: Vec<(f64, bool)> = s.t.iter().zip(&s.v).filter(|(_, e)| matches!(**e as i64, 11 | 18 | 28)).map(|(t, e)| (*t, *e == 28.)).collect();
            // Events tell of a change. A landing with no takeoff before it: it was in the air when the log began.
            v.insert(0, (0., s.v.iter().find(|e| matches!(**e as i64, 18 | 28)) == Some(&18.)));
            return Some(v);
        }
        let n = self.air_from()?;
        let (_, s) = self.get(&[n])?;
        let up = |v: f64| match n { "vehicle_land_detected.landed" => v == 0., "STAT.isFlying" => v > 0.5, _ => v > 0.15 };
        Some(s.t.iter().zip(&s.v).map(|(t, v)| (*t, up(*v))).collect())
    }

    /// When it was armed, if the log shows that it was not at first.
    fn armed_at(&self) -> Option<f64> {
        let (n, s) = self.get(&["actuator_armed.armed", "vehicle_status.arming_state", "ARM.ArmState"])?;
        let armed = |v: f64| if n == "vehicle_status.arming_state" { v == 2. } else { v > 0. };
        if armed(*s.v.first()?) { return None }
        Some(s.t.iter().zip(&s.v).find(|(_, v)| armed(**v)).map_or(f64::INFINITY, |(t, _)| *t))
    }

    /// Some landing detectors need a moment after the start before they say that it stands on the ground. Nothing that
    /// is not armed and keeps its height is in the air.
    fn drop_false_start(&mut self) {
        let (true, Some(armed), Some(a)) = (self.ups().and_then(|u| u.first().copied()).is_some_and(|u| u.1), self.armed_at(), self.air.first().cloned()) else { return };
        let till = armed.min(a.to);
        let flat = self.height().and_then(|(n, _)| self.log.signals.get(n)).is_none_or(|s| {
            let v: Vec<f64> = s.t.iter().zip(&s.v).filter(|(t, v)| **t <= till && v.is_finite()).map(|(_, v)| *v).collect();
            v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min) < 1.
        });
        if flat && armed > a.from {
            if armed >= a.to { _ = self.air.remove(0) } else { self.air[0].from = armed }
        }
    }

    /// The flying state of ArduPlane is an estimate, and it stays on while a plane rolls out and taxis. A flight ends where
    /// the GPS shows that it was down: under 5 m/s over the ground and at one altitude, from there until the autopilot
    /// noticed, for 5 seconds at least. Every doubt leaves the flight as long as the autopilot says.
    fn end_on_the_ground(&mut self) {
        const SLOW: f64 = 5.;
        const LEVEL: f64 = 1.5;
        if self.told_takeoff().is_some() || self.air_from() != Some("STAT.isFlying") || self.set_of("Q_ENABLE").is_some_and(|v| v != 0.) {
            return;
        }
        let (Some((_, speed)), Some((_, alt)), Some((_, fix))) = (self.get(&["GPS.Spd"]), self.get(&["GPS.Alt"]), self.get(&["GPS.Status"])) else { return };
        if speed.t != alt.t || speed.t != fix.t {
            return;
        }
        let end = self.end();
        let since: Vec<Option<f64>> = self.air.iter().map(|a| {
            // Without a landing in the log nobody knows how it went on.
            if a.to >= end - 0.5 { return None }
            let (from, to) = (speed.t.partition_point(|t| *t < a.from), speed.t.partition_point(|t| *t <= a.to));
            let last = speed.t[from..to].partition_point(|t| *t < a.to - 5.) + from;
            let level = crate::day::median(alt.v[last..to].iter().copied().filter(|v| v.is_finite()).collect())?;
            let mut next = a.to;
            let mut down = None;
            for i in (from..to).rev() {
                let still = speed.v[i] < SLOW && (alt.v[i] - level).abs() <= LEVEL && fix.v[i] >= 3. && next - speed.t[i] <= 1.;
                if !still { break }
                (next, down) = (speed.t[i], Some(speed.t[i]));
            }
            down.filter(|t| a.to - t >= 5.)
        }).collect();
        for (a, t) in self.air.iter_mut().zip(since) {
            if let Some(t) = t {
                self.rolled.push((t, a.to));
                a.to = t;
            }
        }
    }

    /// Whether the log has the first takeoff and the last landing in it. One that does not say is taken to have both, but
    /// the curve of a rocket shows whether it landed, and that of a table whether it begins on the way up.
    pub fn seen(&self) -> (bool, bool) {
        let (Some(u), Some(a)) = (self.ups(), self.air.first()) else { return (!self.begins_up, self.ends_at.is_none()) };
        let first = u.first().is_none_or(|(t, up)| !up || a.from > *t);
        (first, u.last().is_none_or(|u| !u.1))
    }

    /// The signal that says when it was in the air. The throttle says it for a copter only: a plane glides without.
    fn air_from(&self) -> Option<&'static str> {
        let plane = self.log.stack == "ArduPilot" && self.log.info.get("firmware").is_some_and(|f| !f.contains("Copter"));
        ["vehicle_land_detected.landed", if plane { "STAT.isFlying" } else { "CTUN.ThO" }].into_iter().find(|n| self.get(&[n]).is_some())
    }

    /// How high it was when the log ended, when it ended without a landing. None inside when the log has no height.
    pub(crate) fn ends_up(&self) -> Option<Option<(String, f64)>> {
        let end = self.end();
        self.air.last().filter(|a| a.to >= end - 0.5 && end > 5.)?;
        Some(self.height().and_then(|(n, _)| Some((n.to_string(), self.log.signals.get(n)?.v.last()? - self.last_ground(n)?))))
    }

    /// The height of the place where it took off, or of where the log began.
    pub(crate) fn ground(&self, height: &str) -> Option<f64> {
        let s = self.log.signals.get(height)?;
        let off = self.air.first().map(|a| a.from);
        // Without a sample right before the takeoff it is the first on the ground that the log trusts, or else the first of all.
        let first = || s.t.iter().zip(&s.v).take_while(|(t, _)| off.is_none_or(|o| **t < o)).find(|(t, _)| self.sure(height, **t)).map(|(_, v)| *v);
        off.and_then(|t| self.ground_before(height, t)).or_else(first).or(s.v.first().copied())
    }

    /// Whether the log trusts this sample. Only a PX4 marks its height.
    fn sure(&self, height: &str, t: f64) -> bool {
        usable::mark(height).is_none_or(|(flag, good)| usable::trusted(&self.log, &flag, t, good))
    }

    /// The same for the last flight in the log.
    pub(crate) fn last_ground(&self, height: &str) -> Option<f64> {
        self.air.last().and_then(|a| self.ground_before(height, a.from)).or_else(|| self.ground(height))
    }

    /// The height right before this takeoff: the last sample that is a second older, since the landing detector is a moment
    /// late. None when the log is silent there, or does not trust that sample. A line drawn over a gap would put the ground up in the air.
    pub(crate) fn ground_before(&self, height: &str, takeoff: f64) -> Option<f64> {
        let s = self.log.signals.get(height)?;
        let usual = crate::day::usual(&s.t);
        let rocket = self.log.stack == crate::altimeter::STACK && height == crate::altimeter::HEIGHT;
        match s.t.partition_point(|t| *t <= takeoff - 1.) {
            // This altimeter counts from the pad, and its log can begin after the launch.
            0 if rocket && self.log.info.get("heights").is_some_and(|h| h == "pad") => Some(0.),
            // With a second or less before the launch there are no three rows to take the middle one of. A rocket on its pad does not
            // fall, so a first row over 3 m above the next one is no ground.
            0 | 1 if rocket && s.v.iter().skip(1).find(|v| v.is_finite()).is_some_and(|v| s.v[0] > v + 3.) => None,
            // The log began less than a second before.
            0 => s.v.first().copied().filter(|_| s.t[0] <= takeoff && self.sure(height, s.t[0])),
            // One bad row on the pad is no ground: the middle one of this row and the two beside it.
            i if rocket && i > 1 && i < s.v.len() && takeoff - 1. - s.t[i - 1] <= usual && s.v[i - 2..=i].iter().all(|v| v.is_finite()) => {
                let mut near = [s.v[i - 2], s.v[i - 1], s.v[i]];
                near.sort_by(f64::total_cmp);
                Some(near[1])
            }
            i => (takeoff - 1. - s.t[i - 1] <= usual && self.sure(height, s.t[i - 1])).then(|| s.v[i - 1]),
        }.filter(|v| v.is_finite())
    }

    /// Whether the log shows that it was switched off at some time between these two.
    pub(crate) fn off_between(&self, a: f64, b: f64) -> bool {
        let off = |n: &str, is: fn(f64) -> bool| self.get(&[n]).is_some_and(|(_, s)| s.t.iter().zip(&s.v).any(|(t, v)| *t >= a && *t <= b && is(*v)));
        off("actuator_armed.armed", |v| v == 0.) || off("vehicle_status.arming_state", |v| v != 2.) || off("ARM.ArmState", |v| v == 0.) || off("EV.Id", |v| v == 11.)
    }

    /// Which of these samples the log itself trusts, by the mark beside them, whether some of the flight are left out, and whether
    /// none of the flight is left. What came before the first good one in a log without a takeoff is no loss.
    pub(crate) fn trusted(&self, t: &[f64], flag: &str, good: fn(f64) -> bool) -> (Vec<bool>, bool, bool) {
        let ok: Vec<bool> = t.iter().map(|t| usable::trusted(&self.log, flag, *t, good)).collect();
        let first = ok.iter().position(|o| *o).unwrap_or(0);
        let flown: Vec<bool> = t.iter().zip(&ok).enumerate().filter(|(i, (t, _))| if self.air.is_empty() { *i >= first } else { within(&self.air, **t) }).map(|(_, (_, ok))| *ok).collect();
        let lost = flown.contains(&false);
        (ok, lost, lost && !flown.contains(&true))
    }

    /// Above where it took off. The top is never a sample that the autopilot marks as not valid; without any other it is no number.
    pub(crate) fn height(&self) -> Option<(&str, f64)> {
        let (n, s) = self.get(&["vehicle_local_position.height, m", "CTUN.Alt", "BARO.Alt", "alt_m", "altitude_m"])?;
        let ground = self.ground(n)?;
        let own = n.starts_with(PLACE);
        let top = s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && (!own || usable::trusted(&self.log, "vehicle_local_position.z_valid", **t, VALID))).map(|(_, v)| *v).fold(f64::NEG_INFINITY, f64::max);
        Some((n, top - ground))
    }

    /// The speed over ground that the GPS of a PX4 measured itself, with a fix and where the receiver knows it to 1 m/s.
    fn gps_speed(&self) -> Option<Series> {
        let of = |n: &str| self.log.signals.get(&format!("vehicle_gps_position.{n}"));
        let (speed, fix, error) = (of("vel_m_s")?, of("fix_type")?, of("s_variance_m_s"));
        let at = |s: &Series, t: f64| s.t.partition_point(|x| *x <= t).checked_sub(1).map(|i| s.v[i]);
        let good = |t: f64| at(fix, t).is_some_and(|x| x >= 3.) && error.is_none_or(|e| at(e, t).is_some_and(|e| e <= 1.));
        let (t, v) = speed.t.iter().zip(&speed.v).filter(|(t, v)| v.is_finite() && good(**t)).map(|(t, v)| (*t, *v)).unzip();
        Some(Series { t, v })
    }

    pub(crate) fn battery(&self) -> Option<(&str, &Series, f64)> {
        let own = self.log.info.get("battery signal").and_then(|n| self.log.signals.get_key_value(n)).map(|(n, s)| (n.as_str(), s));
        let (n, s) = own.or_else(|| self.get(&["battery_status.voltage_v", "battery_status.voltage_filtered_v", "BAT.Volt", "CURR.Volt"]))?;
        let cells = self.get(&["battery_status.cell_count"]).and_then(|(_, s)| s.v.last().copied()).filter(|c| *c >= 1.).or_else(|| crate::cells::powered(&self.log, 0)).or_else(|| self.set(&["BAT1_N_CELLS", "BAT_N_CELLS"]).map(|(_, v)| v).filter(|v| *v >= 1.));
        // Without a count of cells, a full cell is 4.2 V: the fewest that can give the highest voltage seen.
        let top = s.v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max);
        let cells = cells.unwrap_or_else(|| (top / 4.25).ceil().max(1.));
        (top > 2.).then_some((n, s, cells))
    }

    /// Whether the log says how many cells the battery has.
    pub(crate) fn knows_cells(&self) -> bool {
        crate::cells::listed(&self.log, 0).is_some() || self.get(&["battery_status.cell_count"]).is_some_and(|(_, s)| s.v.iter().any(|v| *v >= 1.)) || self.set(&["BAT1_N_CELLS", "BAT_N_CELLS"]).is_some_and(|(_, v)| v >= 1.)
    }

    /// More volts than the cells can have: what a board without a battery sensor writes.
    pub(crate) fn no_battery(&self) -> Option<String> {
        let (_, s, cells) = self.battery()?;
        let top = s.v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max);
        // High voltage lithium polymer is full at 4.35 V.
        (top / cells > 5.).then(|| format!("Battery: {top:.1} V is not possible for {cells:.0} cells. The sensor is missing, or its scaling is wrong."))
    }

    fn the_facts(&self, end: f64, not: &mut Vec<String>) -> Vec<Fact> {
        let mut f = vec![];
        let mut add = |name, value: Option<String>| f.extend(value.map(|value| Fact { name, value }));
        let what = match self.log.stack {
            "" => None,
            s => Some(self.log.info.get("firmware").cloned().unwrap_or_else(|| match self.log.info.get("ver_sw_release").and_then(|v| v.parse::<f64>().ok()).map(|v| v as u32) {
                Some(v) if v > 0 => format!("{s} {}.{}.{}{}", v >> 24, v >> 16 & 255, v >> 8 & 255, match v & 255 { 255 => "", 192..=254 => " (release candidate)", _ => " (own build)" }),
                _ => s.to_string(),
            })),
        };
        add("Software", what);
        add("Hardware", self.log.info.get("ver_hw").cloned());
        add("Log", Some(clock(end)));
        add("Flight time", (!self.air.is_empty()).then(|| clock(total(&self.air))));
        // A number that the log itself does not trust is in none of these three.
        let gone = |name: &str| format!("{name}: the log marks every sample of the flight as not valid, or as made without a GPS fix. It is not given");
        let top = self.height();
        let own = top.and_then(|(n, _)| Some((n, self.log.signals.get(n)?))).filter(|(n, _)| n.starts_with(PLACE));
        let (_, lost, none) = own.map_or((vec![], false, false), |(_, s)| self.trusted(&s.t, "vehicle_local_position.z_valid", VALID));
        // The ground: whether the log trusts a sample from before the takeoff, when it has one.
        let before: Vec<bool> = own.zip(self.air.first()).map_or(vec![], |((n, s), a)| s.t.iter().take_while(|t| **t < a.from).map(|t| self.sure(n, *t)).collect());
        let open = !before.is_empty() && !before.contains(&true);
        if none {
            not.push(gone("Max altitude"));
        } else if open {
            not.push("Max altitude: the log marks every altitude from before the takeoff as not valid, so there is no ground to count from. It is not given".into());
        }
        add("Max altitude", top.filter(|(_, h)| h.is_finite() && !none && !open).map(|(_, h)| format!("{h:.1} m{}", part(lost))));
        // The autopilot's own speed, else that of the first GPS with a fix.
        let from: Vec<(&[f64], Vec<f64>, String, fn(f64) -> bool)> = match (self.get(&["vehicle_local_position.vx"]), self.get(&["vehicle_local_position.vy"])) {
            (Some((_, x)), Some((_, y))) => vec![(x.t.as_slice(), x.v.iter().zip(&y.v).map(|(a, b)| a.hypot(*b)).collect(), "vehicle_local_position.v_xy_valid".into(), VALID)],
            _ => self.each("GPS.Spd").into_iter().map(|(n, s)| (s.t.as_slice(), s.v.clone(), n.replace(".Spd", ".Status"), (|v| v >= 2.) as fn(f64) -> bool)).collect(),
        };
        // The GPS of a PX4 measures the speed itself. In a log that knows the flight it has to have one of that time.
        let gps = self.gps_speed().filter(|g| self.air.is_empty() || g.t.iter().any(|t| within(&self.air, *t)));
        let speed = from.iter().find_map(|(t, v, flag, good)| {
            let (ok, lost, none) = self.trusted(t, flag, *good);
            let most = v.iter().zip(&ok).filter(|(v, ok)| v.is_finite() && **ok).map(|(v, _)| *v).reduce(f64::max)?;
            let far = gps.as_ref().filter(|_| flag.starts_with(PLACE)).and_then(|g| far_from_gps(most, g, |_| true));
            let far = far.map_or(String::new(), |g| format!(", far from the {g:.1} m/s of the GPS: the log does not show which is right"));
            (!none).then(|| format!("{most:.1} m/s{}{far}", part(lost)))
        });
        if speed.is_none() && from.iter().any(|(t, _, flag, good)| self.trusted(t, flag, *good).2) {
            not.push(gone("Max ground speed"));
        }
        add("Max ground speed", speed);
        if let (Some((_, x)), Some((_, y))) = (self.get(&["vehicle_local_position.x"]), self.get(&["vehicle_local_position.y"])) {
            let (ok, lost, _) = self.trusted(&x.t, "vehicle_local_position.xy_valid", VALID);
            let steps: Vec<f64> = x.v.windows(2).zip(y.v.windows(2)).enumerate().filter(|(i, _)| ok[*i] && ok[*i + 1] && (self.air.is_empty() || within(&self.air, x.t[*i]))).map(|(_, (a, b))| (a[1] - a[0]).hypot(b[1] - b[0])).collect();
            let far: f64 = steps.iter().filter(|d| d.is_finite() && **d < 50.).sum();
            if lost && steps.is_empty() {
                not.push(gone("Distance"));
            } else {
                add("Distance", Some(format!("{}{}", if far >= 1000. { format!("{:.2} km", far / 1000.) } else { format!("{far:.0} m") }, part(lost))));
            }
        }
        add("Battery", self.battery().filter(|_| self.no_battery().is_none()).map(|(_, s, cells)| {
            // The first and the last value that are known.
            let mut known = s.v.iter().copied().filter(|v| v.is_finite());
            let first = known.next().unwrap_or(0.);
            let own = crate::cells::read(self, 0);
            // Without a count the number of cells is a guess from the voltage, and never fewer than the log has.
            let cells = own.as_ref().map_or(cells, |c| cells.max(c.names.len() as f64));
            let weakest = own.and_then(|c| c.least(&self.air)).map_or(String::new(), |(v, i)| format!(", lowest cell {v:.2} V (cell {i})"));
            format!("{first:.1} V to {:.1} V, {cells:.0} cells{weakest}", known.last().unwrap_or(first))
        }));
        f
    }

    fn motors(&self) -> Vec<(String, Series)> {
        // Outputs past the last motor drive something else, such as a camera.
        let most = match self.set_of("MAV_TYPE").map(|t| t as i64) {
            Some(2) => 4,
            Some(13) => 6,
            Some(14) => 8,
            Some(15) => 3,
            _ => 12,
        };
        // PX4 from 1.13 on says 0 to 1. Before that, and in ArduPilot, it is the pulse, in a range that the settings say.
        for base in ["actuator_motors.control", "actuator_outputs.output"] {
            let found: Vec<(String, Series)> = (0..most)
                .filter_map(|i| self.log.signals.get_key_value(&format!("{base}[{i}]")))
                .filter(|(_, s)| s.v.iter().any(|v| v.is_finite() && *v > 0.))
                .map(|(n, s)| (n.clone(), s.clone()))
                .collect();
            if base.ends_with("control") && !found.is_empty() {
                return found;
            }
            // Outputs that never move are not motors.
            let moving: Vec<_> = found.into_iter().filter(|(_, s)| s.v.iter().copied().fold(0., f64::max) - s.v.iter().copied().fold(f64::INFINITY, f64::min) > 50.).map(|(n, s)| {
                let range = self.pulse_range(&n, &s).unwrap_or(PULSE);
                (n, pulse(&s, range))
            }).collect();
            if moving.len() >= 3 {
                return moving;
            }
        }
        let count = (1..=8).take_while(|i| self.set_of(&format!("SERVO{i}_FUNCTION")).is_some_and(|f| (33. ..=40.).contains(&f))).count();
        (1..=if count > 0 { count } else { 4 }).filter_map(|i| self.log.signals.get_key_value(&format!("RCOU.C{i}"))).filter(|(_, s)| s.v.iter().any(|v| *v > 900.)).map(|(n, s)| {
            let (lo, hi) = self.pulse_range(n, s).unwrap_or(PULSE);
            // Full thrust of ArduCopter is MOT_SPIN_MAX of its range.
            let top = lo + (hi - lo) * self.set_of("MOT_SPIN_MAX").filter(|s| *s > 0.5 && *s <= 1.).unwrap_or(1.);
            (n.clone(), pulse(s, (lo, top)))
        }).collect()
    }

    /// The pulse widths of a motor output at no thrust and at full thrust, by the settings of the vehicle. None when the log
    /// does not have them, or when an output goes beyond them, so that they cannot be its own.
    ///
    /// PX4 (opened 2026-12-24): up to 1.11 PWM_MIN and PWM_MAX, 1.12 PWM_MAIN_MIN and PWM_MAIN_MAX, for the outputs that
    /// PWM_MAIN_OUT lists; PWM_MAIN_MINn and PWM_MAIN_MAXn of 0 and more go before them (rc.interface v1.11.0, PWMOut.cpp
    /// v1.12.3). rc.mc_defaults of both versions sets 1075 and 1950, so 1950 is full there and not 95 %. ArduCopter: MOT_PWM_MIN
    /// (else RC3_MIN) to MOT_PWM_MAX (else RC3_MAX).
    fn pulse_range(&self, name: &str, s: &Series) -> Option<(f64, f64)> {
        let p = |names: &[&str]| names.iter().find_map(|n| self.set_of(n).filter(|v| *v > 0.));
        let (lo, hi) = if self.log.stack == "PX4" {
            let digits = |t: &str| t.trim_end_matches(']').parse::<usize>().ok();
            let nth = name.rsplit_once('[').and_then(|x| digits(x.1)).map(|i| i + 1).or_else(|| name.rsplit_once(".C").and_then(|x| digits(x.1)))?;
            let listed = self.set_of("PWM_MAIN_OUT").filter(|v| *v > 0.).is_none_or(|v| format!("{v:.0}").contains(&nth.to_string()));
            let of = |end: &str| p(&[format!("PWM_MAIN_{end}{nth}").as_str()]).or_else(|| p(&[format!("PWM_MAIN_{end}").as_str(), format!("PWM_{end}").as_str()]).filter(|_| listed));
            (of("MIN")?, of("MAX")?)
        } else {
            (p(&["MOT_PWM_MIN", "RC3_MIN"])?, p(&["MOT_PWM_MAX", "RC3_MAX"])?)
        };
        let top = s.v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max);
        (hi - lo >= 100. && top <= hi + 5.).then_some((lo, hi))
    }

    /// The motor outputs whose full pulse width the log does not say.
    fn no_range(&self, motors: &[(String, Series)]) -> usize {
        motors.iter().filter(|(n, _)| !n.starts_with("actuator_motors")).filter(|(n, _)| self.log.signals.get(n).is_none_or(|s| self.pulse_range(n, s).is_none())).count()
    }

    fn set_of(&self, name: &str) -> Option<f64> {
        self.log.params.get(name).copied()
    }

    fn the_views(&self, _: bool) -> Vec<View> {
        let mut out = vec![];
        let mut view = |name: &'static str, list: &[(&str, &str, &'static str)]| {
            let curves: Vec<_> = list.iter().filter(|(s, ..)| self.log.signals.get(*s).is_some_and(|s| s.v.len() > 1)).map(|(s, n, u)| (s.to_string(), n.to_string(), *u)).collect();
            if !curves.is_empty() {
                out.push(View { name, curves });
            }
        };
        view("Altitude", &[("vehicle_local_position.height, m", "altitude", "m"), ("CTUN.Alt", "altitude", "m"), ("CTUN.DAlt", "setpoint", "m"), ("alt_m", "altitude", "m"), ("altitude_m", "altitude", "m")]);
        view("Roll", &[("vehicle_attitude.roll, °", "roll", "°"), ("vehicle_attitude_setpoint.roll, °", "setpoint", "°"), ("ATT.Roll", "roll", "°"), ("ATT.DesRoll", "setpoint", "°"), ("roll_deg", "roll", "°")]);
        view("Pitch", &[("vehicle_attitude.pitch, °", "pitch", "°"), ("vehicle_attitude_setpoint.pitch, °", "setpoint", "°"), ("ATT.Pitch", "pitch", "°"), ("ATT.DesPitch", "setpoint", "°"), ("pitch_deg", "pitch", "°")]);
        view("Speed", &[("vehicle_local_position.vx", "north", "m/s"), ("vehicle_local_position.vy", "east", "m/s"), ("vehicle_local_position.vz", "down", "m/s"), ("GPS.Spd", "over ground", "m/s"), ("GPS.VZ", "down", "m/s")]);
        view("Battery", &[("battery_status.voltage_v", "voltage", "V"), ("battery_status.current_a", "current", "A"), ("BAT.Volt", "voltage", "V"), ("BAT.Curr", "current", "A"), ("CURR.Volt", "voltage", "V"), ("CURR.Curr", "current", "A")]);
        let motors: Vec<(String, String)> = self.motors().iter().enumerate().map(|(i, (n, _))| (n.clone(), format!("motor {}", i + 1))).collect();
        view("Motors", &motors.iter().map(|(n, w)| (n.as_str(), w.as_str(), if n.contains("control") { "" } else { "µs" })).collect::<Vec<_>>());
        view("Vibration", &[("sensor_combined.accelerometer_m_s2[0]", "forward", "m/s²"), ("sensor_combined.accelerometer_m_s2[1]", "right", "m/s²"), ("sensor_combined.accelerometer_m_s2[2]", "down", "m/s²"), ("VIBE.VibeX", "x", "m/s²"), ("VIBE.VibeY", "y", "m/s²"), ("VIBE.VibeZ", "z", "m/s²")]);
        view("GPS", &[("vehicle_gps_position.satellites_used", "satellites", ""), ("sensor_gps.satellites_used", "satellites", ""), ("GPS.NSats", "satellites", ""), ("vehicle_gps_position.eph", "horizontal accuracy", "m"), ("sensor_gps.eph", "horizontal accuracy", "m"), ("GPA.HAcc", "horizontal accuracy", "m")]);
        // The spectrum of the fastest gyro and accelerometer data, after Vibration: the window draws it over frequency.
        let shake = crate::spectrum::sources(&self.log);
        if !shake.is_empty() {
            let at = out.iter().position(|v| v.name == "Vibration").map_or(out.len(), |i| i + 1);
            out.insert(at, View { name: "Spectrum", curves: shake });
        }
        if self.log.stack == "ROS" {
            self.robot_views(&mut out);
        }
        crate::plots::add(&self.log, &mut out);
        // Maps of the gyro noise: the window draws them in place of curves.
        for (name, signal) in crate::spectrogram::axes(&self.log) {
            out.push(View { name, curves: vec![(signal, "gyro".into(), "")] });
        }
        // The frequency response of each rate loop: the window draws these over frequency.
        for p in crate::rateloop::pairs(&self.log) {
            for name in [p.view, p.step] {
                out.push(View { name, curves: vec![(p.setpoint.into(), "setpoint".into(), ""), (p.rate.into(), "rate".into(), "")] });
            }
        }
        out
    }

    /// A robot has topics of any name. What each is for is seen from the fields that its kind has.
    fn robot_views(&self, out: &mut Vec<View>) {
        const SETS: &[(&str, &[(&str, &str, &str)])] = &[
            ("Position", &[(".position.x", "x", "m"), (".position.y", "y", "m"), (".position.z", "z", "m")]),
            ("Orientation", &[(".orientation.roll, °", "roll", "°"), (".orientation.pitch, °", "pitch", "°"), (".orientation.yaw, °", "yaw", "°")]),
            ("Speed", &[(".linear.x", "forward", "m/s"), (".linear.y", "left", "m/s"), (".angular.z", "turning", "rad/s")]),
            ("Acceleration", &[(".linear_acceleration.x", "x", "m/s²"), (".linear_acceleration.y", "y", "m/s²"), (".linear_acceleration.z", "z", "m/s²")]),
            ("Battery", &[(".voltage", "voltage", "V"), (".current", "current", "A")]),
        ];
        for (name, set) in SETS {
            // What was measured comes before what was ordered: an odometry has its speed in a "twist.twist". An acceleration
            // has the same fields and is no speed. Of the rest, the topic with the most of it is the one to begin with.
            let best = self.log.signals.iter().filter_map(|(n, s)| Some((n.strip_suffix(set[0].0)?, s.v.len()))).filter(|x| *name != "Speed" || !x.0.ends_with("accel")).max_by_key(|x| (x.0.ends_with(".twist.twist"), x.1)).map(|x| x.0);
            let Some(base) = best else { continue };
            // The name says which topic it is, since others may have the same.
            let topic = base.split('.').next().unwrap_or(base);
            let curves: Vec<_> = set.iter().map(|(end, n, u)| (format!("{base}{end}"), format!("{n}, {topic}"), *u)).filter(|c| self.log.signals.get(&c.0).is_some_and(|s| s.v.len() > 1)).collect();
            if !curves.is_empty() {
                out.push(View { name, curves });
            }
        }
    }

    fn look(&self, end: f64, out: &mut Vec<Look>, not: &mut Vec<String>) {
        let mut say = |grade, title: String, detail: String, at: Option<f64>, signals: Vec<String>| out.push(Look { grade, title, detail, at, signals });

        // The vehicle's own words come first: it knew something was wrong.
        if let Some((n, s)) = self.get(&["vehicle_status.failsafe"]) {
            let (long, at) = held(s, &[], |v| v == 1.);
            if let Some(at) = at {
                let mode = self.modes.iter().find(|m| m.from >= at - 1.).map(|m| format!(" Mode changed to {}.", m.name)).unwrap_or_default();
                say(Grade::Bad, format!("Failsafe at {}", clock(at)), format!("Failsafe active for {}.{mode} The list of events has the messages at that time.", clock(long)), Some(at), vec![n.into()]);
            }
        }
        // ArduPilot writes its other failsafes as ERR: 6 the battery, 9 the fence, 12 a crash, 17 the EKF, 25 a loss of
        // thrust. Code 0 is "cleared". The radio and the ground station (5 and 8) are under Radio link below.
        if let (Some((n, sub)), Some((_, code))) = (self.get(&["ERR.Subsys"]), self.get(&["ERR.ECode"])) {
            for (what, id) in [("Battery failsafe", 6), ("Fence breach", 9), ("Crash or loss of control", 12), ("EKF failsafe", 17), ("Thrust loss", 25)] {
                let at: Vec<f64> = sub.t.iter().zip(&sub.v).enumerate().filter(|(i, (_, s))| **s as i64 == id && code.v.get(*i).is_some_and(|c| *c != 0.)).map(|(_, (t, _))| *t).collect();
                if let Some(first) = at.first() {
                    let times = if at.len() == 1 { String::new() } else { format!(", {} times", at.len()) };
                    say(Grade::Bad, format!("{what} at {}{times}", clock(*first)), format!("ArduPilot logged it as an error (ERR subsystem {id}). The list of events has the messages at that time."), Some(*first), vec![n.into()]);
                }
            }
        }
        // What the logger says is about the log, not the vehicle.
        let shouted: Vec<&Event> = self.events.iter().filter(|e| e.level <= 3 && !e.text.starts_with("[logger]")).collect();
        if let Some(e) = shouted.first() {
            say(Grade::Bad, if shouted.len() == 1 { "The vehicle reported an error".into() } else { format!("The vehicle reported {} errors", shouted.len()) }, format!("First at {}: {}", clock(e.t), e.text), Some(e.t), vec![]);
        }
        match self.air.last() {
            Some(a) if self.ends_up().is_some() => {
                // Many loggers stop at the touch of the ground, before the landing is noticed.
                match self.ends_up().flatten() {
                    Some((n, h)) if h.abs() > 2. => say(Grade::Bad, format!("The log ends {:.0} m {} takeoff", h.abs(), if h > 0. { "above" } else { "below" }), "The log does not show a landing. Possible causes: a crash, a power loss, or the logger stopped.".into(), Some(a.to), vec![n]),
                    _ => say(Grade::Note, "The log ends before the landing".into(), "It ends close to the takeoff altitude, so this can be a normal end of the log.".into(), Some(a.to), vec![]),
                }
            }
            Some(_) => {}
            None if self.knows_air() => not.push("Flight: the log reports that the vehicle was never airborne.".into()),
            None => not.push("Flight time: the log does not show when the vehicle was airborne.".into()),
        }
        if self.modes.is_empty() {
            not.push("Flight modes and failsafes: not in this log.".into());
        }

        self.look_battery(&mut say, not);
        self.look_motors(&mut say, not);
        self.look_attitude(&mut say, not);
        self.look_shaking(&mut say, not);
        self.look_gps(&mut say, not);
        self.look_estimate(&mut say, not);
        // Pilot's own made-up example flight has no board, compass or radio: it is no real log.
        let mut quiet = vec![];
        let example = self.log.info.get("ver_hw").is_some_and(|h| h.contains("example data"));
        let not_here: &mut Vec<String> = if example { &mut quiet } else { &mut *not };
        self.look_power(&mut say, not_here);
        self.look_compass(&mut say, not_here);
        self.look_radio(&mut say, not_here);

        let lost: f64 = self.log.gaps.iter().filter_map(|g| g.seconds).sum();
        let count: u64 = self.log.gaps.iter().filter(|g| g.seconds.is_none()).map(|g| g.count).sum();
        let (first, many) = (self.log.gaps.first().map(|g| g.t), self.log.gaps.len());
        let times = if many == 1 { "once".to_string() } else { format!("{many} times") };
        if lost > end * 0.5 {
            // Gaps of several streams at once add up to more than there was time for.
            say(Grade::Watch, format!("The log has gaps: logging dropped out {times}"), "What happened in between cannot be determined. A slow memory card is a common cause.".into(), first, vec![]);
        } else if lost >= 0.1 || count > 0 {
            say(if lost > 2. { Grade::Watch } else { Grade::Note }, if count > 0 { format!("{count} messages are missing from the log") } else { format!("{lost:.1} s of the log are missing") }, format!("Logging dropped out {times}. What happened in between cannot be determined. A slow memory card is a common cause."), first, vec![]);
        }
        if let Some(u) = self.log.unread {
            let part = u.bytes as f64 / u.of.max(1) as f64 * 100.;
            let part = if part >= 1. { format!("{part:.0} % of the file") } else { format!("{} bytes of the file", u.bytes) };
            if u.damaged {
                say(Grade::Watch, format!("The file is damaged from {} on", clock(end)), format!("{part} could not be read. The flight may have continued after that, and nothing on this page covers it."), Some(end), vec![]);
            } else {
                say(Grade::Note, "The file ends in the middle of a message".into(), format!("As after a power loss or an incomplete copy. Nothing after {} is recorded.", clock(end)), Some(end), vec![]);
            }
        }
        for (ty, why) in &self.log.skipped {
            say(Grade::Watch, format!("The messages of {ty} were not read"), format!("{why}. The rest of the log was read. Whatever depends on {ty} is not checked."), None, vec![]);
        }
        not.extend(self.log.topics_not_read(usize::MAX));
        if self.log.torn > 0 {
            say(Grade::Note, "The file is damaged in places".into(), format!("{} bytes could not be read and were skipped.", self.log.torn), None, vec![]);
        }
        if !self.log.changed.is_empty() {
            let names: Vec<&str> = self.log.changed.iter().map(|c| c.name.as_str()).take(4).collect();
            say(Grade::Note, if self.log.changed.len() == 1 { "1 parameter was changed during the log".into() } else { format!("{} parameters were changed during the log", self.log.changed.len()) }, format!("{}{}.", names.join(", "), if self.log.changed.len() > 4 { " and more" } else { "" }), self.log.changed.first().map(|c| c.t), vec![]);
        }
    }

    fn look_battery(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        let Some((n, s, cells)) = self.battery() else {
            return not.push("Battery: the log has no voltage.".into());
        };
        if let Some(why) = self.no_battery() {
            return not.push(why);
        }
        let own = crate::cells::read(self, 0);
        let known = self.knows_cells() || own.is_some();
        let more = (1..10).filter(|k| [format!("battery_status_{k}.voltage_v"), format!("BAT_{k}.Volt"), crate::cells::recorded(&self.log, *k).map_or(String::new(), |t| format!("{t}.voltage"))].iter().any(|n| self.log.signals.get(n).is_some_and(|s| s.v.iter().any(|v| *v > 2.)))).count();
        if more > 0 {
            not.push(format!("Battery: this page looks at the first of {} batteries. Check a folder of logs against limits to check all of them.", more + 1));
        }
        // Without the count of cells nobody knows the voltage of one: 21 V is a full 5S or a drained 6S. ArduPilot's low
        // voltage is for the whole battery, and needs no count.
        if !known && self.set(&["BATT_LOW_VOLT"]).filter(|(_, v)| *v > 1.).is_none() {
            return not.push("Battery: the log does not give the number of cells, so the voltage of one cell is not known and the low battery check did not run. Set the cell count (BAT1_N_CELLS or BATT_LOW_VOLT) to check it.".into());
        }
        // ArduPilot's setting is for the whole battery, PX4's for a cell.
        let (low, from) = match (self.set(&["BATT_LOW_VOLT"]).filter(|(_, v)| *v > 1.), self.set(&["BAT1_V_EMPTY", "BAT_V_EMPTY"]).filter(|(_, v)| *v > 1.)) {
            (Some((p, v)), _) => (v / cells, format!("from the vehicle's {p}")),
            (_, Some((p, v))) => (v, format!("from the vehicle's {p}")),
            _ => (3.5, "assumed, usual for lithium polymer".into()),
        };
        // Where the log has every cell, the weakest one counts and not the mean of the pack. A limit for the pack stays one.
        if let Some(own) = own.filter(|_| from != "from the vehicle's BATT_LOW_VOLT") {
            let (long, at) = held(&own.low, &self.air, |v| v < low);
            if let (Some(at), true, Some((least, cell))) = (at, long > 2., own.least(&self.air)) {
                let names = own.names.iter().filter(|c| c.0 == cell).map(|c| c.1.clone()).collect();
                return say(Grade::Watch, format!("Battery low for {}", clock(long)), format!("Cell {cell} is down to {least:.2} V. Limit: {low:.2} V, {from}."), Some(at), names);
            }
        }
        // A guess at the cells is only good if a battery that just started looks charged with it.
        let start: f64 = s.v.iter().copied().filter(|v| *v > 1.).take(20).fold(0., f64::max) / cells;
        if !known && start < low + 0.1 {
            return not.push(format!("Battery: the log does not give the number of cells, and {:.1} V at the start does not match any number of charged cells.", start * cells));
        }
        let (long, at) = held(s, &self.air, |v| v > 1. && v / cells < low);
        let least = s.t.iter().zip(&s.v).filter(|(t, v)| **v > 1. && (self.air.is_empty() || within(&self.air, **t))).map(|(_, v)| *v / cells).fold(f64::INFINITY, f64::min);
        if let (Some(at), true) = (at, long > 2.) {
            say(Grade::Watch, format!("Battery low for {}", clock(long)), format!("Down to {least:.2} V per cell. Limit: {low:.2} V, {from}."), Some(at), vec![n.into()]);
        }
    }

    fn look_motors(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        if self.hovers() != Some(true) {
            return not.push("Motor balance: the vehicle is not known to be a multirotor.".into());
        }
        let m = self.motors();
        if m.len() < 3 {
            return not.push("Motors: the log does not have three or more readable motor outputs.".into());
        }
        let mean = |s: &Series| {
            let v: Vec<f64> = s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && (self.air.is_empty() || within(&self.air, **t))).map(|(_, v)| *v).collect();
            (v.len() > 20).then(|| v.iter().sum::<f64>() / v.len() as f64)
        };
        let work: Vec<Option<f64>> = m.iter().map(|(_, s)| mean(s)).collect();
        for (i, (n, s)) in m.iter().enumerate() {
            let (long, at) = held(s, &self.air, |v| v >= 0.98);
            if long > 0.5 {
                say(Grade::Watch, format!("Motor {} at its limit for {long:.1} s", i + 1), "Output was 98 % or more, so there was no reserve left for control. Possible causes: weight, a weak battery, wind or a worn propeller.".into(), at, vec![n.clone()]);
            }
        }
        // Time at the limit that was seen on 1000 to 2000 µs is said above. That there was none is not known without the range.
        let open = self.no_range(&m);
        if open > 0 {
            let names = if self.log.stack == "PX4" { "PWM_MAIN_MAX or PWM_MAX" } else { "MOT_PWM_MAX or RC3_MAX" };
            not.push(format!("Motors at their limit: the pulse width at full output is not known for {open} of {} motors (no usable {names} in the log). 1000 to 2000 µs assumed.", m.len()));
        }
        let known: Vec<f64> = work.iter().flatten().copied().collect();
        if known.len() == m.len() {
            let all = known.iter().sum::<f64>() / known.len() as f64;
            let hard = known.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
            if let Some((i, v)) = hard.filter(|(_, v)| all > 0.05 && **v > all * 1.15) {
                say(Grade::Note, format!("Motor {} output {:.0} % above the average", i + 1, (v / all - 1.) * 100.), "The CG is off center, or this motor or its propeller is worse than the others. Pilot reports more than 15 %.".into(), None, m.iter().map(|(n, _)| n.clone()).collect());
            }
        } else {
            not.push("Motor balance: too few samples of at least one motor.".into());
        }
    }

    fn look_attitude(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        const FAR: f64 = 10.;
        if self.hovers() != Some(true) {
            return not.push("Attitude tracking: the vehicle is not known to be a multirotor.".into());
        }
        // In these modes nobody asks for an angle.
        let free: Vec<Span> = self.modes.iter().filter(|m| matches!(m.name.as_str(), "Acro" | "Termination" | "Sport" | "Flip" | "Throw")).cloned().collect();
        let mut seen = false;
        // What is missing, and of which axes.
        let mut open: Vec<(String, Vec<&str>)> = vec![];
        let mut miss = |text: String, axis: &'static str| match open.iter_mut().find(|o| o.0 == text) {
            Some(o) => o.1.push(axis),
            None => open.push((text, vec![axis])),
        };
        for (axis, is, want) in [("roll", ["vehicle_attitude.roll, °", "ATT.Roll"], ["vehicle_attitude_setpoint.roll, °", "ATT.DesRoll"]), ("pitch", ["vehicle_attitude.pitch, °", "ATT.Pitch"], ["vehicle_attitude_setpoint.pitch, °", "ATT.DesPitch"])] {
            let (Some((a, is)), Some((b, want))) = (self.get(&is), self.get(&want)) else {
                miss("angle or setpoint not in this log".into(), axis);
                continue;
            };
            seen = true;
            // While it flew, or all the way when the log does not say when that was.
            let aloft: Vec<(f64, f64)> = if self.knows_air() { self.air.iter().map(|s| (s.from, s.to)).collect() } else { vec![(is.t[0], is.t[is.t.len() - 1])] };
            for (what, s) in [("setpoint", want), ("angle", is)] {
                let holes: Vec<(f64, f64)> = aloft.iter().flat_map(|p| blind(s, p.0, p.1)).flat_map(|h| without(h, &free)).filter(|h| h.1 - h.0 > 1.).collect();
                if let Some(first) = holes.first() {
                    let places = if holes.len() > 1 { format!(", in {} places", holes.len()) } else { String::new() };
                    miss(format!("{what} missing for {} from {}{places}", clock(holes.iter().map(|h| h.1 - h.0).sum()), clock(first.0)), axis);
                }
            }
            // Where there is no setpoint nobody knows the error: it is no number, and never 0.
            let blank = blind(want, is.t[0], is.t[is.t.len() - 1]);
            let d = Series { t: is.t.clone(), v: is.t.iter().zip(&is.v).map(|(t, v)| if within(&free, *t) { 0. } else { known(want, &blank, *t).map_or(f64::NAN, |w| ((v - w + 180.).rem_euclid(360.) - 180.).abs()) }).collect() };
            let (long, at) = held(&d, &self.air, |v| v > FAR);
            if long > 0.5 {
                let worst = d.t.iter().zip(&d.v).filter(|(t, _)| self.air.is_empty() || within(&self.air, **t)).map(|(_, v)| *v).fold(0., f64::max);
                say(if worst > 35. { Grade::Bad } else { Grade::Watch }, format!("Attitude tracking: {axis} off its setpoint for {long:.1} s"), format!("Up to {worst:.0}° from the setpoint. Pilot reports more than {FAR:.0}° for half a second."), at, vec![a.into(), b.into()]);
            }
        }
        if !seen {
            return not.push("Attitude tracking: the log has no roll and pitch setpoints.".into());
        }
        not.extend(open.iter().map(|(text, axes)| format!("Attitude tracking: {text} ({}).", axes.join(" and "))));
    }

    fn look_shaking(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        // A sensor that clips saw more than it can measure: no limit of ours is needed for that.
        let mut clipped = 0.;
        let mut first: Option<(f64, String)> = None;
        let mut seen = false;
        for (n, s) in self.log.signals.iter().filter(|(n, _)| (n.starts_with("vehicle_imu_status") && n.contains(".accel_clipping[")) || (n.starts_with("VIBE") && n.contains(".Clip"))) {
            seen = true;
            for (w, t) in s.v.windows(2).zip(&s.t[1..]).filter(|(_, t)| self.air.is_empty() || within(&self.air, **t)) {
                if w[1] > w[0] {
                    clipped += w[1] - w[0];
                    if first.as_ref().is_none_or(|(f, _)| t < f) {
                        first = Some((*t, n.clone()));
                    }
                }
            }
        }
        if let Some((t, n)) = first {
            say(if clipped > 1000. { Grade::Bad } else { Grade::Watch }, format!("The accelerometers recorded {clipped:.0} clipping events"), "Acceleration was beyond the range of the sensor, and altitude and position can then drift. Check for loose parts, bent propellers and the mounting of the flight controller.".into(), Some(t), vec![n]);
        }
        let vibe: Vec<(&str, &Series)> = ["VIBE.VibeX", "VIBE.VibeY", "VIBE.VibeZ"].iter().flat_map(|n| self.each(n)).collect();
        for (n, s) in vibe {
            let (long, at) = held(s, &self.air, |v| v > 30.);
            if long > 2. {
                say(Grade::Watch, format!("{n} over 30 m/s² for {}", clock(long)), "ArduPilot documentation: above 30 m/s² is a likely problem, above 60 m/s² almost always one.".into(), at, vec![n.into()]);
            }
        }
        if !seen && self.get(&["VIBE.VibeX"]).is_none() {
            not.push("Vibration: the log has no accelerometer clipping count.".into());
        }
        // Pilot's own made-up example flight is no real log: its rate says nothing of a vehicle.
        let example = self.log.info.get("ver_hw").is_some_and(|h| h.contains("example data"));
        if (self.log.stack == "ArduPilot" || self.log.stack == "PX4") && !example {
            if let Some(why) = crate::spectrum::too_slow(&self.log) {
                not.push(why);
            }
        }
    }

    /// The flight controller's own supply. Limits: Pilot's reading of ArduPilot's log guide (Diagnosing problems using
    /// logs): the board voltage between 4.3 and 5.8 V, and a swing of more than about 0.15 V points to a supply that
    /// sags under load.
    fn look_power(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        let Some((n, s)) = self.get(&["POWR.Vcc", "system_power.voltage5v_v"]) else { return not.push("Board voltage: not in this log.".into()) };
        let seen: Vec<(f64, f64)> = s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && **v > 0.5 && (self.air.is_empty() || within(&self.air, **t))).map(|(t, v)| (*t, *v)).collect();
        if seen.len() < 2 {
            return not.push(format!("Board voltage: {n} has too few readings while airborne."));
        }
        let lo = seen.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let hi = seen.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
        let source = "Limits from Pilot's reading of ArduPilot's log guide: the board voltage stays between 4.3 and 5.8 V, and changes by less than about 0.15 V.";
        if let Some((t, _)) = seen.iter().find(|x| x.1 < 4.3 || x.1 > 5.8) {
            say(Grade::Bad, format!("Board voltage from {lo:.2} to {hi:.2} V, outside 4.3 to 5.8 V"), format!("{source} A board supply out of range can reset or corrupt the flight controller."), Some(*t), vec![n.into()]);
        } else if hi - lo > 0.15 {
            let at = seen.iter().find(|x| x.1 == lo).map(|x| x.0);
            say(Grade::Watch, format!("Board voltage swings by {:.2} V", hi - lo), format!("From {lo:.2} to {hi:.2} V while airborne. {source} A supply that sags with the load of the servos or the radio is a common cause."), at, vec![n.into()]);
        }
    }

    /// How much the motors' current bends the compass at full throttle: the field the motors add, as a vector, in percent of
    /// the earth's field, as ArduPilot's compassmot measures it (see `sensors::compass_of`). Pilot's reading of ArduPilot's
    /// guide: under 30 % is fine, 30 to 60 % may do, over 60 % is a problem. A flight without full throttle has the number
    /// extrapolated, and one without the attitude has it in the body frame, and each says so.
    fn look_compass(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        use crate::sensors::{Basis, compass_of, compasses, heading_of, samples, throttle, trust};
        let Some((_, xyz)) = compasses(&self.log).into_iter().next() else { return not.push("Compass against throttle: no magnetometer in this log.".into()) };
        // All of the log, not only the air: the motors-off baseline is from the ground before take-off or after landing.
        let air: Vec<(f64, f64)> = self.air.iter().map(|s| (s.from, s.to)).collect();
        let known = self.knows_air().then_some(air.as_slice());
        // The heading is looked at over the time in the air, where the compass is measured.
        let flown = known.and_then(|a| Some((a.iter().map(|s| s.0).reduce(f64::min)?, a.iter().map(|s| s.1).reduce(f64::max)?)));
        let (tn, c) = match throttle(&self.log).and_then(|(n, thr)| Ok((n, trust(compass_of(&samples(&self.log, &xyz, &thr, None, known))?, flown.and_then(|s| heading_of(&self.log, s)))))) {
            Ok(x) => x,
            Err(why) => return not.push(format!("Compass against throttle: {why}.")),
        };
        let (pct, basis) = c.against(30.);
        let body = if c.attitude { "" } else { ", in the body frame" };
        if pct >= 30. {
            let how = if basis == Basis::Extrapolated { ", extrapolated" } else { "" };
            let turned = if c.attitude { "" } else { " The log has no attitude, so a turn of the vehicle is in this number too." };
            say(if pct >= 60. { Grade::Bad } else { Grade::Watch }, format!("The compass field changes {pct:.0} % at full throttle{how}{body}"), format!("The field of the motors at full throttle is {} of the earth's field.{turned} Pilot's reading of ArduPilot's guide to compass interference: under 30 % is fine, 30 to 60 % may do, over 60 % is a problem. Move the compass away from power wires, or calibrate with compassmot.", c.words(pct, basis)), self.log.signals[&xyz[0]].t.first().copied(), vec![xyz[0].clone(), tn]);
        } else if basis == Basis::Extrapolated {
            not.push(format!("Compass at full throttle: it was not flown. The field changes by {}, which is under 30 % and proves nothing.", c.words(pct, basis)));
        } else if let Some(why) = &c.no_pass {
            not.push(format!("Compass at full throttle: the field changes by {}{body}, which is under 30 % and proves nothing: {why}.", c.words(pct, basis)));
        }
    }

    /// Losses of the radio and of the ground station's link, and the failsafes they set off.
    fn look_radio(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        let mut found: Vec<(f64, &'static str, String)> = vec![];
        // ArduPilot's ERR: subsystem 5 is the radio failsafe, 8 the ground station's, 2 the radio (2 a late frame).
        if let (Some((_, sub)), Some((_, code))) = (self.get(&["ERR.Subsys"]), self.get(&["ERR.ECode"])) {
            for (i, t) in sub.t.iter().enumerate() {
                let c = code.v.get(i).copied().unwrap_or(0.);
                match (sub.v[i] as i64, c as i64) {
                    (5, 1) => found.push((*t, "Radio failsafe", "ERR.Subsys".into())),
                    (8, 1) => found.push((*t, "Ground station failsafe", "ERR.Subsys".into())),
                    (2, 2) => found.push((*t, "Radio frames came late", "ERR.Subsys".into())),
                    _ => {}
                }
            }
        }
        for (name, what) in [("input_rc.rc_lost", "Radio lost"), ("vehicle_status.rc_signal_lost", "Radio lost"), ("failsafe_flags.manual_control_signal_lost", "Radio lost"), ("vehicle_status.data_link_lost", "Ground station link lost"), ("failsafe_flags.gcs_connection_lost", "Ground station link lost")] {
            if let Some((n, s)) = self.get(&[name]) {
                for w in 1..s.v.len() {
                    if s.v[w] >= 0.5 && s.v[w - 1] < 0.5 {
                        found.push((s.t[w], what, n.to_string()));
                    }
                }
            }
        }
        for m in &self.log.messages {
            let l = m.text.to_lowercase();
            let what = if l.contains("radio failsafe") || l.contains("rc failsafe") || l.contains("manual control lost") { Some("Radio failsafe") } else if l.contains("gcs failsafe") || l.contains("data link lost") || l.contains("connection to ground station lost") || l.contains("telemetry lost") { Some("Ground station failsafe") } else { None };
            if let Some(w) = what.filter(|_| !l.contains("cleared") && !l.contains("resolved") && !l.contains("regained")) {
                found.push((m.t, w, String::new()));
            }
        }
        let data = !found.is_empty() || ["RCIN.C1", "RSSI.RXRSSI", "ERR.Subsys", "input_rc.rc_lost", "vehicle_status.rc_signal_lost", "failsafe_flags.manual_control_signal_lost"].iter().any(|n| self.get(&[n]).is_some());
        if !data {
            return not.push("Radio link: the log has no radio input or link state.".into());
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        for what in ["Radio failsafe", "Radio lost", "Ground station failsafe", "Ground station link lost", "Radio frames came late"] {
            let all: Vec<&(f64, &str, String)> = found.iter().filter(|f| f.1 == what).collect();
            let Some(first) = all.first() else { continue };
            let times = if all.len() == 1 { String::new() } else { format!(", {} times", all.len()) };
            let grade = if what.contains("late") { Grade::Watch } else { Grade::Bad };
            say(grade, format!("{what} at {}{times}", clock(first.0)), "The link to the pilot or the ground station was lost. What the vehicle did then depends on its failsafe settings: look at the flight mode after it.".into(), Some(first.0), if first.2.is_empty() { vec![] } else { vec![first.2.clone()] });
        }
    }

    fn look_gps(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        // PX4 says which receiver it flew with. Where no log says it, each of them is looked at.
        let all = ["vehicle_gps_position.satellites_used", "sensor_gps.satellites_used", "GPS.NSats"].iter().map(|n| self.each(n)).find(|v| !v.is_empty()).unwrap_or_default();
        if all.is_empty() {
            return not.push("GPS: not in this log.".into());
        }
        let (need, from) = match self.set(&["EKF2_REQ_NSATS"]) {
            Some((p, v)) => (v, format!("from the vehicle's {p}")),
            None if self.log.stack == "PX4" => (6., "assumed, the PX4 default".into()),
            // PX4's setting says nothing of another autopilot. Six is then Pilot's own number, and is called that.
            None => (6., format!("assumed by Pilot, because the {} names no limit for it", format!("{} log", self.log.stack).trim())),
        };
        for (k, (n, s)) in all.iter().enumerate() {
            let (long, at) = held(s, &self.air, |v| v < need);
            if long > 2. {
                let which = if all.len() > 1 { format!(", receiver {} of {}", k + 1, all.len()) } else { String::new() };
                say(Grade::Watch, format!("Too few satellites for {}{which}", clock(long)), format!("Fewer than {need:.0}. This limit is {from}."), at, vec![n.to_string()]);
            }
        }
        if let (Some((n, s)), Some((p, most))) = (self.get(&["vehicle_gps_position.eph", "sensor_gps.eph"]), self.set(&["EKF2_REQ_EPH"])) {
            let (long, at) = held(s, &self.air, |v| v > most);
            if long > 2. {
                say(Grade::Watch, format!("Estimated GPS horizontal accuracy over {most:.1} m for {}", clock(long)), format!("The receiver's own estimate. Limit from {p}."), at, vec![n.into()]);
            }
        } else {
            not.push(format!("GPS horizontal accuracy: the log has no value, or no limit for it{}.", if self.log.stack == "PX4" { " (EKF2_REQ_EPH)" } else { "" }));
        }
    }

    fn look_estimate(&self, say: &mut impl FnMut(Grade, String, String, Option<f64>, Vec<String>), not: &mut Vec<String>) {
        // At 1 the filter stops believing that sensor: the limit is the autopilot's own.
        let mut seen = false;
        let mut absent: Vec<&str> = vec![];
        for (names, what) in [(["estimator_status.mag_test_ratio", "XKF4.SM"], "Compass"), (["estimator_status.pos_test_ratio", "XKF4.SP"], "GPS position"), (["estimator_status.vel_test_ratio", "XKF4.SV"], "GPS velocity"), (["estimator_status.hgt_test_ratio", "XKF4.SH"], "Altitude sensor")] {
            let cores = names.iter().map(|n| self.each(n)).find(|v| !v.is_empty()).unwrap_or_default();
            seen |= !cores.is_empty();
            if cores.is_empty() {
                absent.push(what);
            }
            for (k, (n, s)) in cores.iter().enumerate() {
                let (long, at) = held(s, &self.air, |v| v >= 1.);
                if long > 1. {
                    let which = if cores.len() > 1 { format!(", EKF core {} of {}", k + 1, cores.len()) } else { String::new() };
                    say(Grade::Watch, format!("{what} innovation test ratio over 1 for {}{which}", clock(long)), "Above 1 the EKF rejects the measurement, because it does not agree with the rest. Possible causes: metal or current near the compass, a poor GPS fix, or wind on the barometer.".into(), at, vec![n.to_string()]);
                }
            }
        }
        if !seen {
            not.push("EKF innovation test ratios: not in this log.".into());
        } else if !absent.is_empty() {
            // One ratio in the log is not all four: what is not there was not checked.
            not.push(format!("EKF innovation test ratios: {} not in this log.", absent.join(", ")));
        }
    }
}

/// The range of a pulse in µs that is assumed when the log does not say it.
const PULSE: (f64, f64) = (1000., 2000.);

/// A pulse width as 0 to 1 of its range.
fn pulse(s: &Series, (lo, hi): (f64, f64)) -> Series {
    Series { t: s.t.clone(), v: s.v.iter().map(|v| ((v - lo) / (hi - lo)).clamp(0., 1.)).collect() }
}

pub fn short(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e9 { format!("{v:.0}") } else { format!("{v:.5}").trim_end_matches('0').trim_end_matches('.').to_string() }
}

/// What is different between the settings of two flights.
pub fn settings(a: &FlightLog, b: &FlightLog) -> Vec<(String, Option<f64>, Option<f64>)> {
    let names: std::collections::BTreeSet<&String> = a.params.keys().chain(b.params.keys()).collect();
    names.into_iter().filter(|n| a.params.get(*n) != b.params.get(*n)).map(|n| (n.clone(), a.params.get(n).copied(), b.params.get(n).copied())).collect()
}

/// [`settings`], or None when one of the two logs has no parameters: then nothing was compared, as the report says.
pub fn compared(a: &FlightLog, b: &FlightLog) -> Option<Vec<(String, Option<f64>, Option<f64>)>> {
    (!a.params.is_empty() && !b.params.is_empty()).then(|| settings(a, b))
}

/// Every topic with its signals, for a list to pick from.
pub fn topics(l: &FlightLog) -> BTreeMap<&str, Vec<&str>> {
    let mut m: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for n in l.signals.keys() {
        let (t, f) = n.split_once('.').unwrap_or(("", n));
        m.entry(t).or_default().push(f);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log without parameters is not one in which every parameter is different.
    #[test]
    fn a_log_without_parameters_is_not_compared() {
        let none = FlightLog::default();
        let one = FlightLog { params: BTreeMap::from([("MPC_XY_VEL_MAX".to_string(), 12.)]), ..FlightLog::default() };
        assert_eq!([compared(&none, &one), compared(&one, &none), compared(&none, &none)], [None, None, None]);
        assert_eq!(compared(&one, &one), Some(vec![]));
    }

    fn line(points: &[(f64, f64)]) -> Series {
        Series { t: points.iter().map(|p| p.0).collect(), v: points.iter().map(|p| p.1).collect() }
    }

    fn every(n: usize, f: impl Fn(f64) -> f64) -> Series {
        let t: Vec<f64> = (0..n).map(|i| 100. + i as f64 * 0.1).collect();
        Series { v: t.iter().map(|t| f(*t - 100.)).collect(), t }
    }

    /// 30 seconds: up at 5, a fall of the battery at 20, and a landing at 28.
    fn flight(land: bool) -> Flight {
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        let mut put = |n: &str, s: Series| drop(l.signals.insert(n.into(), s));
        put("vehicle_land_detected.landed", line(&[(100., 1.), (105., 0.), (if land { 128. } else { 129.9 }, if land { 1. } else { 0. })]));
        put("vehicle_status.nav_state", line(&[(100., 0.), (105., 17.), (110., 2.), (120., 5.)]));
        put("vehicle_status.failsafe", line(&[(100., 0.), (120., 1.), (125., 0.)]));
        put("vehicle_local_position.z", every(300, |t| if t < 5. { 0. } else { -12. }));
        put("battery_status.voltage_v", every(300, |t| if t < 20. { 16. } else { 13.2 }));
        for i in 0..4 {
            put(&format!("actuator_motors.control[{i}]"), every(300, move |t| if i == 2 && t > 22. && t < 24. { 1. } else if i == 1 { 0.6 } else { 0.45 }));
        }
        l.params.insert("BAT1_V_EMPTY".into(), 3.6);
        l.params.insert("BAT1_N_CELLS".into(), 4.);
        l.params.insert("MAV_TYPE".into(), 2.);
        l.messages.push(crate::log::Message { t: 120.1, level: 2, text: "Low battery, returning".into() });
        Flight::new(l)
    }

    #[test]
    fn a_robot_shows_the_speed_that_was_measured() {
        use crate::log::{FlightLog, Series};
        let s = |n: usize| Series { t: (0..n).map(|i| i as f64).collect(), v: vec![1.; n] };
        let log = |names: &[(&str, usize)]| FlightLog { stack: "ROS", signals: names.iter().map(|(n, k)| (n.to_string(), s(*k))).collect(), ..FlightLog::default() };
        let speed = |l| Flight::new(l).views.into_iter().find(|v| v.name == "Speed").map(|v| v.curves[0].clone());
        // The order that was given has more messages, and the acceleration most of all.
        let f = speed(log(&[("cmd_vel.linear.x", 90), ("imu.accel.linear.x", 200), ("odom.twist.twist.linear.x", 30)])).unwrap();
        assert_eq!((f.0.as_str(), f.1.as_str()), ("odom.twist.twist.linear.x", "forward, odom"));
        assert_eq!(speed(log(&[("cmd_vel.linear.x", 90), ("imu.accel.linear.x", 200)])).unwrap().1, "forward, cmd_vel");
        assert!(speed(log(&[("imu.accel.linear.x", 200)])).is_none());
        assert!(!Flight::new(log(&[("odom.twist.twist.linear.x", 30)])).knows_air());
    }

    /// PX4's own sample_log_small.ulg has 7 seconds, and a value from long before and one from long after them.
    #[test]
    fn old_values_do_not_make_a_log_longer() {
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        l.signals.insert("sensor_combined.accelerometer_m_s2[2]".into(), Series { t: (0..70).map(|i| 1000. + i as f64 * 0.1).collect(), v: vec![-9.8; 70] });
        l.signals.insert("vehicle_command.command".into(), line(&[(2., 400.), (8., 176.)]));
        l.signals.insert("safety.safety_off".into(), line(&[(999., 0.), (1000., 1.), (1003., 0.)]));
        l.signals.insert("mission.count".into(), line(&[(2194., 0.)]));
        l.messages.push(crate::log::Message { t: 12., level: 6, text: "ready".into() });
        let f = Flight::new(l);
        assert!((f.end() - 6.9).abs() < 1e-9, "{}", f.end());
        assert_eq!(f.facts.iter().find(|x| x.name == "Log").unwrap().value, "7 s");
        let s = |n: &str| (f.log.signals[n].t.clone(), f.log.signals[n].v.clone());
        assert_eq!(s("vehicle_command.command"), (vec![0.], vec![176.]));
        assert_eq!(s("safety.safety_off"), (vec![0., 3.], vec![1., 0.]));
        assert!(!f.log.signals.contains_key("mission.count"));
        assert_eq!(f.log.messages[0].t, 0.);
    }

    /// The first public log that a person tried had 175.1 V for three cells.
    #[test]
    fn more_volts_than_the_cells_can_have_are_no_battery() {
        let with = |v: f64| {
            let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
            l.signals.insert("battery_status.voltage_v".into(), every(300, move |_| v));
            l.params.insert("BAT1_N_CELLS".into(), 3.);
            Flight::new(l)
        };
        let f = with(175.1);
        assert!(!f.facts.iter().any(|x| x.name == "Battery"));
        assert!(f.not_checked.iter().any(|n| n.starts_with("Battery: 175.1 V is not possible for 3 cells")), "{:?}", f.not_checked);
        assert!(with(12.6).facts.iter().any(|x| x.name == "Battery" && x.value.contains("3 cells")));
    }

    /// A drained 6S pack, 21 V at the start, and no count of cells: as a full 5S it would never be low. The check cannot
    /// run, and says so.
    #[test]
    fn a_pack_of_unknown_cells_is_not_guessed_full() {
        let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
        l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
        l.signals.insert("BAT.Volt".into(), every(300, |t| 21. - t * 0.01));
        l.params.insert("BATT_LOW_VOLT".into(), 0.);
        let f = Flight::new(l);
        assert!(!f.looks.iter().any(|l| l.title.starts_with("Battery low")));
        assert!(f.not_checked.iter().any(|n| n.starts_with("Battery") && n.contains("number of cells")), "{:?}", f.not_checked);
    }

    #[test]
    fn a_flight_is_told_in_order_of_what_matters() {
        let f = flight(true);
        let fact = |n: &str| f.facts.iter().find(|x| x.name == n).map(|x| x.value.as_str());
        assert_eq!((fact("Flight time"), fact("Max altitude"), fact("Battery")), (Some("23 s"), Some("12.0 m"), Some("16.0 V to 13.2 V, 4 cells")));
        assert_eq!(f.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Manual", "Takeoff", "Position", "Return"]);
        let t: Vec<&str> = f.looks.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(t[0], "Failsafe at 20 s", "{t:?}");
        assert!(f.looks[0].detail.contains("Mode changed to Return"), "{}", f.looks[0].detail);
        assert!(t.contains(&"The vehicle reported an error") && t.contains(&"Battery low for 8 s"), "{t:?}");
        let b = f.looks.iter().find(|l| l.title.starts_with("Battery")).unwrap();
        assert!(b.detail.contains("3.30 V per cell") && b.detail.contains("from the vehicle's BAT1_V_EMPTY"), "{}", b.detail);
        assert!(t.iter().any(|t| t.starts_with("Motor 3 at its limit for 1.9")), "{t:?}");
        assert!(t.iter().any(|t| t.starts_with("Motor 2 output")), "{t:?}");
        assert!(!t.iter().any(|t| t.starts_with("The log ends")));
        assert!(f.not_checked.iter().any(|n| n.starts_with("GPS")) && f.not_checked.iter().any(|n| n.starts_with("Vibration")));
        assert_eq!(f.views.iter().map(|v| v.name).collect::<Vec<_>>(), ["Altitude", "Battery", "Motors"]);
    }

    #[test]
    fn a_log_that_stops_in_the_air_says_so() {
        assert!(flight(false).looks.iter().any(|l| l.grade == Grade::Bad && l.title == "The log ends 12 m above takeoff"));
    }

    /// PX4 1.11 and 1.12 end a multirotor's motors at 1950 µs. Motor 3 is held there for 5 s: it is full, not at 95 %.
    #[test]
    fn a_motor_at_the_1950_of_older_px4_is_at_its_limit() {
        let flown = |sets: &[(&str, f64)]| {
            let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
            l.params.insert("MAV_TYPE".into(), 2.);
            l.params.extend(sets.iter().map(|(n, v)| (n.to_string(), *v)));
            for i in 0..4 {
                l.signals.insert(format!("actuator_outputs.output[{i}]"), every(300, move |t| if t < 1. { 1100. } else if i == 2 && (10. ..15.).contains(&t) { 1950. } else { 1500. }));
            }
            let f = Flight::new(l);
            let told = |w: &str| f.not_checked.iter().any(|n| n.starts_with(w));
            (f.looks.iter().any(|l| l.title.starts_with("Motor 3 at its limit for 5.0 s")), told("Motors at their limit"))
        };
        assert_eq!(flown(&[("PWM_MIN", 1075.), ("PWM_MAX", 1950.)]), (true, false), "1.11");
        assert_eq!(flown(&[("PWM_MAIN_MIN", 1075.), ("PWM_MAIN_MAX", 1950.), ("PWM_MAIN_OUT", 1234.), ("PWM_MAIN_MAX3", -1.)]), (true, false), "1.12");
        assert_eq!(flown(&[("PWM_MAIN_MIN", 1000.), ("PWM_MAIN_MAX", 2000.)]), (false, false), "95 % of a range of 1000 to 2000");
        assert_eq!(flown(&[("PWM_MAIN_MIN", 1000.), ("PWM_MAIN_MAX", 2000.), ("PWM_MAIN_MAX3", 1950.)]).0, true, "its own maximum goes first");
        // Without the range, or with one that the outputs go beyond, it is not known.
        assert_eq!(flown(&[]), (false, true));
        assert_eq!(flown(&[("PWM_MIN", 1000.), ("PWM_MAX", 1900.)]), (false, true));
    }

    #[test]
    fn rules_for_multirotors_are_not_used_on_planes() {
        let mut l = flight(true).log;
        l.params.insert("MAV_TYPE".into(), 1.);
        let f = Flight::new(l);
        assert!(!f.looks.iter().any(|l| l.title.starts_with("Motor")) && f.not_checked.iter().filter(|n| n.contains("not known to be a multirotor")).count() == 2, "{:?}", f.not_checked);
    }

    #[test]
    fn a_lean_comes_out_of_a_quaternion() {
        let a = 30f64.to_radians() / 2.;
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        for (i, v) in [a.cos(), a.sin(), 0., 0.].into_iter().enumerate() {
            l.signals.insert(format!("vehicle_attitude.q[{i}]"), line(&[(0., v), (1., v)]));
        }
        let f = Flight::new(l);
        assert!((f.log.signals["vehicle_attitude.roll, °"].v[0] - 30.).abs() < 1e-9 && f.log.signals["vehicle_attitude.pitch, °"].v[0].abs() < 1e-9);
    }

    #[test]
    fn two_flights_settings_side_by_side() {
        let with = |v: &[(&str, f64)]| FlightLog { params: v.iter().map(|(n, v)| (n.to_string(), *v)).collect(), ..FlightLog::default() };
        assert_eq!(settings(&with(&[("A", 1.), ("B", 2.)]), &with(&[("A", 1.), ("B", 3.), ("C", 4.)])), [("B".to_string(), Some(2.), Some(3.)), ("C".to_string(), None, Some(4.))]);
    }

    #[test]
    fn a_quaternion_a_little_too_long_still_gives_its_angles() {
        // A turn of `roll` about x, then of `pitch` about y, with half angles: q = qy * qx =
        // (cp cr, cp sr, sp cr, -sp sr). A quaternion times a number is the same turn, so the angles must not move.
        let (roll, pitch) = (40f64, 85f64);
        let (r, p) = (roll.to_radians() / 2., pitch.to_radians() / 2.);
        let q = [p.cos() * r.cos(), p.cos() * r.sin(), p.sin() * r.cos(), -p.sin() * r.sin()];
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        for (i, v) in q.into_iter().enumerate() {
            // 1 % too long at the first point, right at the second, nothing at all at the third.
            l.signals.insert(format!("vehicle_attitude.q[{i}]"), line(&[(0., v * 1.01), (1., v), (2., 0.)]));
        }
        let f = Flight::new(l);
        let (got_r, got_p) = (&f.log.signals["vehicle_attitude.roll, °"], &f.log.signals["vehicle_attitude.pitch, °"]);
        for i in 0..2 {
            assert!((got_r.v[i] - roll).abs() < 1e-6 && (got_p.v[i] - pitch).abs() < 1e-6, "point {i}: {} and {}", got_r.v[i], got_p.v[i]);
        }
        // Four zeros are no turn at all: that is not "level".
        assert_eq!((got_r.t.as_slice(), got_p.v.len()), (&[0., 1.][..], 2));
    }

    #[test]
    fn a_flight_whose_end_could_not_be_read_says_so() {
        let flown = |unread: Option<crate::log::Unread>| {
            let mut l = FlightLog { stack: "PX4", unread, ..FlightLog::default() };
            l.signals.insert("vehicle_attitude.roll".into(), line(&[(5., 0.), (6., 0.), (47., 0.)]));
            Flight::new(l).looks
        };
        // The log goes from 5 s to 47 s, so it is 42 s long.
        let l = flown(Some(crate::log::Unread { bytes: 300, of: 1000, damaged: true }));
        let l = l.iter().find(|l| l.title == "The file is damaged from 42 s on").unwrap_or_else(|| panic!("{:?}", l.iter().map(|l| &l.title).collect::<Vec<_>>()));
        assert!(l.grade == Grade::Watch && l.at == Some(42.) && l.detail.starts_with("30 % of the file could not be read."), "{l:?}");
        let l = flown(Some(crate::log::Unread { bytes: 9, of: 1000, damaged: false }));
        assert!(l.iter().any(|l| l.title == "The file ends in the middle of a message" && l.grade == Grade::Note && l.detail.contains("after 42 s")));
        assert!(!flown(None).iter().any(|l| l.title.starts_with("The file")));
    }

    #[test]
    fn a_roll_of_179_is_two_degrees_from_one_of_minus_179() {
        // An angle goes around: 179° and -179° are the same lean but for 2°, on its back or not.
        let flown = |wanted: f64| {
            let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
            l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
            l.signals.insert("ATT.Roll".into(), every(100, |_| 179.));
            l.signals.insert("ATT.DesRoll".into(), every(100, move |_| wanted));
            l.signals.insert("ATT.Pitch".into(), every(100, |_| 0.));
            l.signals.insert("ATT.DesPitch".into(), every(100, |_| 0.));
            Flight::new(l)
        };
        let f = flown(-179.);
        assert!(!f.looks.iter().any(|l| l.title.contains("off its setpoint")), "{:?}", f.looks.iter().map(|l| (&l.title, &l.detail)).collect::<Vec<_>>());
        // And one that truly is 20° off, across the same seam, is still said, with its 20°.
        let f = flown(-161.);
        let off = f.looks.iter().find(|l| l.title.starts_with("Attitude tracking: roll off its setpoint")).expect("20° off for ten seconds");
        assert!(off.detail.starts_with("Up to 20° from the setpoint"), "{}", off.detail);
    }
}
