//! The voltage of each battery cell, when the log has it. One weak cell ends a flight, and the mean of the pack hides it: 3.60 V
//! for six cells can be five at 3.64 V and one at 3.38 V.
//!
//! PX4 has the cells of a pack in `battery_status.voltage_cell_v[0..]`, in volts, and writes 0 for one that it does not know.
//! ArduPilot has them in `BCL.V1` and on, in millivolts, and 0 for one that is not there. It adds 1 mV to each cell that it
//! writes, so a cell that the monitor gives as 0 is 1 mV in the log. Cell 13 and on are in `BCL2`. In older logs `BCL2.V1` is the
//! first cell of the second battery.
//!
//! A ROS recording has them in the `cell_voltage` list of a sensor_msgs/BatteryState, in volts. Its documentation: with the voltages
//! unknown and the number of cells known, each is NaN. So a cell in that list that has no number is one that nobody knows, and not one
//! that is not connected. A driver without a sensor for each cell writes the voltage of the whole pack into the first place of the list,
//! as MAVLink's BATTERY_STATUS does, and a bridge can have a list that is shorter or longer than the pack.

use crate::flight::{Flight, Span};
use crate::log::{FlightLog, Series};

/// The most cells that a pack is looked at for.
const MOST: usize = 32;
/// MAVLink writes 65.535 V for a cell that it does not know.
const NOT_KNOWN: f64 = 65.5;
/// No voltage: 0, or the 1 mV that ArduPilot writes for it.
const NOTHING: f64 = 0.0015;

/// The connected cells of one pack. A cell that is always 0 or no number is not connected: see [`listed`] for those of ROS.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cells {
    /// The number of each cell, from 1, and its signal.
    pub names: Vec<(usize, String)>,
    /// The lowest cell at each moment, and which of `names` it was.
    pub low: Series,
    pub lowest: Vec<usize>,
    /// The highest one.
    pub high: Series,
    pub highest: Vec<usize>,
    /// When each cell had a voltage. Cells with the same times are there once.
    pub clocks: Vec<Vec<f64>>,
    /// When a connected cell had a sample without a voltage, and the cells that this happened to.
    pub empty: Vec<f64>,
    pub holes: Vec<usize>,
    /// The highest voltage of every cell, added up.
    pub sum: f64,
}

/// The topic of the nth battery of a ROS recording, from 0.
pub(crate) fn recorded(log: &FlightLog, nth: usize) -> Option<&str> {
    let key = if nth == 0 { "battery signal".to_string() } else { format!("battery signal {}", nth + 1) };
    log.info.get(&key)?.strip_suffix(".voltage")
}

/// Whether it is the voltage of a cell.
fn good(v: f64) -> bool {
    v.is_finite() && v > NOTHING && v < NOT_KNOWN
}

/// The cell list of a ROS battery.
struct List {
    /// The highest voltage of each place, and 0 for one that never had a voltage.
    most: Vec<f64>,
    /// The highest voltage of the pack.
    pack: f64,
}

impl List {
    fn seen(&self) -> f64 {
        self.most.iter().filter(|v| **v > 0.).count() as f64
    }

    /// The most that a pack of the cells with a voltage has: half a cell over their sum.
    fn reach(&self) -> f64 {
        if self.seen() > 0. { self.most.iter().sum::<f64>() * (1. + 0.5 / self.seen()) } else { 0. }
    }
}

/// The cell list of the nth battery of a ROS recording. None when there is none, or when it has only the voltage of the whole pack.
fn list(log: &FlightLog, nth: usize) -> Option<List> {
    let topic = recorded(log, nth)?;
    let at = |i: usize| log.signals.get(&format!("{topic}.cell_voltage[{i}]"));
    let high = |s: &Series, ok: fn(f64) -> bool| s.v.iter().copied().filter(|v| ok(*v)).fold(0., f64::max);
    let pack = high(log.signals.get(&format!("{topic}.voltage"))?, f64::is_finite);
    let many = (0..MOST).rev().find(|i| at(*i).is_some())? + 1;
    let mut l = List { most: (0..many).map(|i| at(i).map_or(0., |s| high(s, good))).collect(), pack };
    // The whole pack is in the first place, or above 65.534 V in the first two of them.
    let first = at(0).map_or(0., |s| high(s, f64::is_finite));
    let two = pack > NOT_KNOWN && first > NOT_KNOWN;
    if first > 5. && l.most.iter().skip(if two { 2 } else { 1 }).all(|v| *v == 0.) {
        return None;
    }
    // Places at the end that are always 0, or 65.535 V, are no cells when the others make up the pack. NaN is a cell that nobody knows.
    let blank = |i: usize| at(i).is_some_and(|s| s.v.iter().all(|v| v.is_finite() && !good(*v)));
    while !l.most.is_empty() && blank(l.most.len() - 1) && (l.seen() == 0. || l.reach() >= l.pack) {
        l.most.pop();
    }
    (!l.most.is_empty()).then_some(l)
}

/// How many cells the nth battery of a ROS recording has by the length of its list, also those without a number. None when the pack
/// cannot have that many: then the list is shorter or longer than the pack.
pub(crate) fn listed(log: &FlightLog, nth: usize) -> Option<f64> {
    let l = list(log, nth)?;
    let (n, seen) = (l.most.len() as f64, l.seen());
    let fits = if seen == 0. {
        // No cell of a pack in use is under 2 V, and one place without a voltage is no count for a pack of several cells.
        l.pack >= 2. * n && (n > 1. || l.pack <= 5.)
    } else {
        // A place without a voltage can be a cell of up to 5 V.
        l.reach() + 5. * (n - seen) >= l.pack
    };
    fits.then_some(n)
}

/// The same for the page of one flight, which divides the pack by it: only the cells with a voltage when they make up the pack.
pub(crate) fn powered(log: &FlightLog, nth: usize) -> Option<f64> {
    let (n, l) = (listed(log, nth)?, list(log, nth)?);
    Some(if l.seen() > 0. && l.reach() >= l.pack { l.seen() } else { n })
}

/// The signals that can be the cells of the nth battery, from 0: the number of the cell, its signal, and what makes volts of it.
fn signals(log: &FlightLog, nth: usize) -> Vec<(usize, String, f64)> {
    let tail = if nth == 0 { String::new() } else { format!("_{nth}") };
    let mut out = vec![];
    if let Some(topic) = recorded(log, nth) {
        if list(log, nth).is_none() {
            return out;
        }
        let all = (1..=MOST).map(|i| (i, format!("{topic}.cell_voltage[{}]", i - 1), 1.));
        return all.filter(|c| log.signals.contains_key(&c.1)).collect();
    }
    for i in 1..=MOST {
        let px4 = format!("battery_status{tail}.voltage_cell_v[{}]", i - 1);
        if log.signals.contains_key(&px4) {
            out.push((i, px4, 1.));
            continue;
        }
        let mut names = vec![format!("BCL{tail}.V{i}")];
        if i > 12 {
            names.push(format!("BCL2{tail}.V{i}"));
        }
        if nth == 1 {
            names.push(format!("BCL2.V{i}"));
        }
        // For the second battery of an older log. BCL2.V13 belongs to the first one.
        if let Some(n) = names.into_iter().find(|n| log.signals.contains_key(n) && !(nth == 1 && i > 12 && n.starts_with("BCL2."))) {
            out.push((i, n, 1e-3));
        }
    }
    out
}

/// The cells of the nth battery, from 0. None when the log has the voltage of no cell.
pub fn read(f: &Flight, nth: usize) -> Option<Cells> {
    let mut all: Vec<Series> = vec![];
    let mut out = Cells::default();
    let found = signals(&f.log, nth);
    // When a ROS recording has a message with cells. One that has no number in such a message is not known then, also before its
    // first number: the recording does not show whether the vehicle was still on the ground.
    let mut said: Vec<f64> = vec![];
    if recorded(&f.log, nth).is_some() {
        said = found.iter().filter_map(|c| f.log.signals.get(&c.1)).flat_map(|s| s.t.iter().copied()).collect();
        said.sort_by(f64::total_cmp);
        said.dedup();
    }
    for (i, name, k) in found {
        let Some(s) = f.log.signals.get(&name) else { continue };
        let v: Vec<f64> = s.v.iter().map(|v| if good(v * k) { v * k } else { f64::NAN }).collect();
        let Some(first) = v.iter().position(|v| v.is_finite()) else { continue };
        let clock: Vec<f64> = s.t.iter().zip(&v).filter(|(_, v)| v.is_finite()).map(|(t, _)| *t).collect();
        // Before its first voltage, on the ground, nothing is lost.
        let flying = |t: f64| f.air.iter().any(|a| t >= a.from && t <= a.to);
        let mut lost: Vec<f64> = s.t.iter().zip(&v).enumerate().filter(|(j, (t, v))| !v.is_finite() && (*j > first || flying(**t))).map(|(_, (t, _))| *t).collect();
        if !said.is_empty() {
            lost = said.iter().copied().filter(|t| clock.binary_search_by(|c| c.total_cmp(t)).is_err()).collect();
        }
        if !lost.is_empty() {
            out.holes.push(i);
            out.empty.extend(lost);
        }
        if !out.clocks.contains(&clock) {
            out.clocks.push(clock);
        }
        out.sum += v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max);
        out.names.push((i, name));
        all.push(Series { t: s.t.clone(), v });
    }
    if all.is_empty() {
        return None;
    }
    out.empty.sort_by(f64::total_cmp);
    out.empty.dedup();
    // At each moment that one of them has a sample. Between its samples a cell keeps the last one.
    let mut at = vec![0usize; all.len()];
    loop {
        let t = all.iter().zip(&at).filter_map(|(s, i)| s.t.get(*i)).copied().fold(f64::INFINITY, f64::min);
        if !t.is_finite() {
            break;
        }
        let (mut low, mut high): (Option<(f64, usize)>, Option<(f64, usize)>) = (None, None);
        for (k, s) in all.iter().enumerate() {
            if s.t.get(at[k]) == Some(&t) {
                at[k] += 1;
            }
            if at[k] == 0 || !s.v[at[k] - 1].is_finite() {
                continue;
            }
            let v = s.v[at[k] - 1];
            if low.is_none_or(|l| v < l.0) {
                low = Some((v, k));
            }
            if high.is_none_or(|h| v > h.0) {
                high = Some((v, k));
            }
        }
        let (low, high) = (low.unwrap_or((f64::NAN, 0)), high.unwrap_or((f64::NAN, 0)));
        out.low.t.push(t);
        out.low.v.push(low.0);
        out.lowest.push(low.1);
        out.high.t.push(t);
        out.high.v.push(high.0);
        out.highest.push(high.1);
    }
    Some(out)
}

impl Cells {
    /// The signals that the channel is made of, for "Made from".
    pub fn from(&self) -> String {
        format!("{} (lowest connected cell)", self.names.iter().map(|n| n.1.as_str()).collect::<Vec<_>>().join(", "))
    }

    /// "cell 4 (battery_status.voltage_cell_v[3])".
    fn name(&self, k: usize) -> String {
        self.names.get(k).map_or(String::new(), |(i, n)| format!("cell {i} ({n})"))
    }

    /// Whose voltage this was at this time: "the lowest cell is cell 4 (battery_status.voltage_cell_v[3])".
    pub fn whose(&self, t: f64, v: f64) -> Option<String> {
        let i = self.low.t.partition_point(|x| *x < t);
        if self.low.t.get(i) != Some(&t) {
            return None;
        }
        if self.low.v[i] == v {
            return Some(format!("the lowest cell is {}", self.name(self.lowest[i])));
        }
        (self.high.v[i] == v).then(|| format!("the highest cell is {}", self.name(self.highest[i])))
    }

    /// Why samples are missing: "Cell 4 (battery_status.voltage_cell_v[3]) has no voltage".
    pub fn words(&self) -> String {
        let all: Vec<String> = self.names.iter().filter(|n| self.holes.contains(&n.0)).map(|(i, n)| format!("{i} ({n})")).collect();
        match all.as_slice() {
            [] => String::new(),
            [one] => format!("Cell {one} has no voltage"),
            more => format!("Cells {} have no voltage", more.join(", ")),
        }
    }

    /// The lowest voltage of a cell in these times, or in all of the log when there are none: how low and which cell.
    pub fn least(&self, air: &[Span]) -> Option<(f64, usize)> {
        let k = (0..self.low.t.len()).filter(|k| self.low.v[*k].is_finite() && (air.is_empty() || air.iter().any(|a| self.low.t[*k] >= a.from && self.low.t[*k] <= a.to))).min_by(|a, b| self.low.v[*a].total_cmp(&self.low.v[*b]))?;
        Some((self.low.v[k], self.names[self.lowest[k]].0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 s of a pack of 14.8 V, ten messages a second. `cell` gives the number of a cell at a time, or None where the message has
    /// none for it: a recording in JSON writes null, and that is no sample.
    fn json(cell: fn(usize, f64) -> Option<f64>) -> Flight {
        let mut log = FlightLog { stack: "ROS", ..FlightLog::default() };
        log.info.insert("battery signal".into(), "b.voltage".into());
        let t: Vec<f64> = (0..=100).map(|i| f64::from(i) / 10.).collect();
        for i in 0..4 {
            let (t, v) = t.iter().filter_map(|t| Some((*t, cell(i, *t)?))).unzip();
            log.signals.insert(format!("b.cell_voltage[{i}]"), Series { t, v });
        }
        log.signals.insert("b.voltage".into(), Series { v: vec![14.8; t.len()], t });
        Flight::new(log)
    }

    #[test]
    fn a_cell_that_a_message_leaves_out_is_not_known_then() {
        // Cell 3 is null for the first 4 s: 40 messages, at 0.0 to 3.9 s.
        let c = read(&json(|i, t| (i != 2 || t >= 4.).then_some(3.7)), 0).unwrap();
        assert_eq!((c.holes.as_slice(), c.empty.len(), c.empty[0]), (&[3][..], 40, 0.));
        // Nothing is lost when every message has all of them, or when a message has none.
        assert!(read(&json(|_, _| Some(3.7)), 0).unwrap().empty.is_empty());
        assert!(read(&json(|_, t| ((t * 10.).round() % 2. == 0.).then_some(3.7)), 0).unwrap().empty.is_empty());
    }
}
