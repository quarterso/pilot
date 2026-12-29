//! A [`Day`] as a report: the page and the workbook of `quarter_report`, words for a terminal, and JSON.

use quarter_report::limits::range;
use quarter_report::{Cell, Curve, Part, Report, Source, Table};
use serde_json::{json, Value};

use quarter_report::limits::Limit;

use crate::day::{Answer, Beyond, Channel, Crossing, Day, File, Numbers, Verdict, AIR, ALL, MEAN, WHOLE};
use crate::flight::clock;
use crate::log::Series;

/// Where the seconds are counted from. Said once, in the words, on the page and in the JSON.
const TIMES: &str = "Times are in seconds from the start of each log. For a table, that is its first row.";

const HOW: &[&str] = &[
    TIMES,
    "A limit without max, min or mean is checked at every sample. The value shown is the one furthest outside the limit, or the closest to it. The mean is time-weighted, with linear interpolation between samples.",
    "An exceedance lasts from the first sample outside the limit until two samples in a row are inside it, and is timed to the first of them: one sample inside does not end it. A peak between two samples is not seen. Every passed check lists the number of samples and the longest gap.",
    "A gap is too long when it is over five times the usual sample interval and over a tenth of a second (over one second for a signal that is only written when it changes), or over two intervals and one second at the first or last sample of a signal. A gap that hides the takeoff or the landing counts too. Over the whole log, a signal may start up to five seconds late. A limit that passes on the remaining samples is then not checked. The same applies to a log that starts or ends in flight, to roll, pitch, climb rate or vibration that does not change for ten seconds or more while other signals do, and to an altitude that does not change while the climb rate adds up to more than two meters.",
    "Altitude is above takeoff: from the ground position one second before takeoff, measured again for each flight in a log if the vehicle was disarmed in between. If the autopilot reset its altitude in flight, the limit is checked with and without the resets, and is not checked if the results differ. The distance sensor, the GPS and the barometer are listed beside it if the log has them. A limit that passes is changed to not checked if the distance sensor is outside it for a second or more, or the GPS by more than its vertical accuracy and at least half a meter. The barometer drifts and is shown only. A failed limit stays failed, because a distance sensor measures to whatever is below.",
    "Ground speed is calculated from the north and east speeds, or comes from the GPS in use. Climb rate is positive upward. Samples that the autopilot marks as not valid, and GPS samples without a fix, are not used, and a limit that passes without them is not checked. A limit on the largest ground speed that passes is not checked either when the largest of the autopilot and that of the GPS are more than 1.5 times and more than 5 m/s apart. Such samples before the first valid one, on the ground, are ignored.",
    "Vibration is the autopilot's own value, the highest of its sensors and axes. PX4 and ArduPilot calculate it in different ways, so compare only flights of the same autopilot. Clipping is the total number of clipping events on all accelerometers since takeoff, or since the start of the log.",
    "Every battery is checked, and every GPS of an ArduPilot log: Battery voltage 2 is the second battery. For a PX4 log it is the GPS that the autopilot used. GPS horizontal accuracy is the receiver's own estimate. A limit on a log signal covers that signal only.",
    "Cell voltage is the lowest connected cell at each moment, and the highest one for an upper limit, when the log has a voltage for each cell. A cell that is always 0 is not connected. When the log has only the pack, it is the pack divided by the number of cells: such a limit can fail, but it is not checked when it holds, because one weak cell cannot be seen.",
    "Units come from the log, or from the autopilot documentation for the channels above. A signal without a unit is checked only against a limit without one.",
    "A limit with a formula, or with conditions joined by and, or, or while, is checked whenever one of its signals has a sample. The other signals are read there on a straight line between their two samples around it. A count or a state keeps its last value. That is done only across a gap that is not too long. A time at which a signal is not known, and that could hide a breach longer than the limit allows, makes the limit not checked. The five seconds for a late start do not count while the rest of the condition is so: then a signal that is missing for more than its usual gap has a gap. How long a breach lasts is counted from the first sample of a signal outside until two in a row are inside, also when another signal has samples in between. Where two signals with different times leave open how long it was, the limit is not checked. The value shown for joined conditions is the time of the longest breach.",
    "A trend takes one number of each flight, and one log is one flight. The flights stand in their order of time, and a copy counts once. The line through the numbers is that of least squares over the number of the flight, with the interval of 95 % confidence from the flights that are there. A trend passes when the whole interval is within its limit, fails when none of it is, and is not checked in between, with fewer than 5 flights, and when the number of one flight is not known. It assumes that the change goes on in a straight line. The standard deviation is that of the samples, with n - 1.",
    "Takeoff and landing come from the vehicle's own landing detector. For ArduPlane it is STAT.isFlying, the autopilot's own estimate, which can include the takeoff run. It can also stay on while the plane rolls out and taxis. The flight then ends where GPS speed stays under 5 m/s at constant altitude, and a note gives both times. For an ArduPilot copter log without a landing detector, flight time is when the throttle is over 15 %.",
];

/// Three digits, as the chart and every other Quarter app write a number.
pub fn short(v: f64, unit: &str) -> String {
    quarter_report::text(v, unit)
}

/// A value with as many digits as it takes to see that it is not its limit. The limit itself stays as somebody gave it.
pub fn beside(v: f64, limits: [Option<f64>; 2], unit: &str) -> String {
    quarter_report::beside(v, &limits.into_iter().flatten().collect::<Vec<_>>(), unit)
}

fn s(t: f64) -> String {
    format!("{t:.1} s")
}

pub fn summary(d: &Day) -> String {
    // The same flight twice is one flight.
    let once = |i: &usize| d.copy_of(*i).is_none();
    let copies = (0..d.files.len()).filter(|i| !once(i)).count();
    let read = d.files.len() - d.refused() - copies;
    let air: f64 = (0..d.files.len()).filter(once).flat_map(|i| &d.files[i].air).map(|s| s.to - s.from).sum();
    let mut t = format!("{read} {} read", if read == 1 { "log" } else { "logs" });
    if air > 0. {
        t += &format!(", flight time {}", clock(air));
    }
    if d.refused() > 0 {
        t += &format!(", {} not read", d.refused());
    }
    if !d.skipped.is_empty() {
        t += &format!(", {} not searched", d.skipped.len());
    }
    if copies > 0 {
        t += &if copies == 1 { ", 1 is a copy".to_string() } else { format!(", {copies} are copies") };
    }
    t + "."
}

/// The report without the copies of a log: the same flight twice is one flight. An answer to a limit that is written for the
/// copy alone ("b.ulg: Roll max <= 10 deg") stands: the flight it is a copy of has none, so it is counted nowhere else.
fn once(d: &Day) -> Report {
    Report { places: heads(&["Flight", "Channel"]), verdicts: verdicts(d).into_iter().zip(&d.verdicts).filter(|(_, v)| !twin(d, v)).map(|v| v.0).collect(), not_read: not_read(d), ..Report::default() }
}

/// Whether an answer of a copy stands at the log itself too.
pub(crate) fn twin(d: &Day, v: &Verdict) -> bool {
    v.file.and_then(|i| d.copy_of(i)).is_some_and(|k| d.verdicts.iter().any(|w| w.file == Some(k) && w.limit == v.limit))
}

fn not_read(d: &Day) -> Vec<String> {
    d.files.iter().filter_map(|f| f.refused.as_ref().map(|e| format!("{}: {e}.", f.name))).chain(d.skipped.iter().map(|s| format!("{s}."))).chain(d.unread.iter().map(|n| format!("Line {n} of the limits could not be read."))).collect()
}

/// The topics that were not read, of each recording that has any. They stand beside the result on both pages: every limit can
/// pass while a topic that no limit asks about is damaged.
fn undecoded(d: &Day) -> impl Iterator<Item = String> + '_ {
    d.files.iter().enumerate().filter(move |(i, _)| d.copy_of(*i).is_none()).filter_map(|(_, f)| f.undecoded.as_ref().map(|s| format!("{}: {s}", f.name)))
}

/// What stands first: how the checks came out, and with nothing failed also what Pilot found without a limit. "All 24 checks
/// passed" never stands alone over a day with a crash in it. A failed check stays the first thing that is said.
pub fn headline(d: &Day) -> String {
    let checks = checks_line(d);
    let Some(found) = crate::day_rows::found(d).filter(|_| d.crossed() == 0) else { return checks };
    let all_passed = !d.verdicts.is_empty() && d.open() + d.refused() + d.skipped.len() + d.unread.len() == 0;
    match checks.trim_end_matches('.') {
        "" => format!("Nothing was checked against a limit. Pilot found {found}"),
        c if all_passed => format!("{c}, but Pilot found {found}"),
        c => format!("{c}. Pilot also found {found}"),
    }
}

/// "9 of 92 checks failed, 1 not checked, 1 limit not read (line 4). Worst: ...". A line of the limits that could not be read is
/// an open check, so with one of them it never says that all passed.
fn checks_line(d: &Day) -> String {
    let mut r = once(d);
    let files = d.refused() + d.skipped.len();
    let mut not: Vec<String> = (files > 0).then(|| format!("{files} not read")).into_iter().collect();
    let lines: Vec<String> = d.unread.iter().map(|n| n.to_string()).collect();
    match lines.as_slice() {
        [] => {}
        [n] => not.push(format!("1 limit not read (line {n})")),
        [most @ .., last] => not.push(format!("{} limits not read (lines {} and {last})", lines.len(), most.join(", "))),
    }
    if d.limits.all.is_empty() && !lines.is_empty() {
        not.rotate_right(1);
        return format!("Nothing checked. {}.", not.join(", "));
    }
    r.not_read = not.clone();
    r.only_unread = true;
    r.headline().replace(&format!("{} not read", not.len()), &not.join(", "))
}

/// The files that were not read, with the reason, to stand right under the result.
pub fn unread_files(d: &Day) -> Option<String> {
    let all: Vec<String> = d.files.iter().filter_map(|f| f.refused.as_ref().map(|e| format!("{}. {}.", f.name, upper(e)))).chain(d.skipped.iter().map(|s| format!("{s}."))).collect();
    let more = all.len().saturating_sub(3);
    (!all.is_empty()).then(|| format!("Not read: {}{}", all[..all.len() - more].join(" "), if more > 0 { format!(" And {more} more, listed below the results.") } else { String::new() }))
}

pub fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// "Altitude max", "Roll, all samples": what a limit is on.
pub fn asked_of(name: &str, what: &str) -> String {
    if what == ALL { format!("{name}, {ALL}") } else { format!("{name} {what}") }
}

/// A limit in the words of today, whatever stands in the file.
pub fn limit(d: &Day, k: usize) -> String {
    let l: &Limit = &d.limits.all[k];
    // A column of the log itself keeps its own name.
    let own = d.verdicts.iter().filter(|v| v.limit == k).filter_map(|v| channel(d, v)).find(|c| c.from == c.name && !l.of.contains('*'));
    let name = own.map_or_else(|| crate::day::today(&l.of), |c| c.name.clone());
    format!("{}{} {}", l.file.as_ref().map_or(String::new(), |f| format!("{f}: ")), asked_of(&name, l.what) + if l.what == ALL { ":" } else { "" }, range(l.least, l.most, &l.unit)).trim_end().to_string()
}

/// Over what time the limits were held. A table without a vehicle in it is checked from its first row to its last.
fn over(d: &Day) -> String {
    let (tables, all) = (read(d).filter(|x| x.1.plain).count(), read(d).count());
    match () {
        () if d.whole => WHOLE.into(),
        () if tables == 0 => AIR.into(),
        () if tables == all => "over the whole table".into(),
        () => format!("{AIR}, and each table without a vehicle over all of it"),
    }
}

/// The line under it: what was read, how many checks came out how, and over what time.
pub fn line(d: &Day) -> String {
    let score = once(d).score();
    let over = if d.limits.all.is_empty() { String::new() } else { format!(" Checked {}.", over(d)) };
    format!("{} {score}{over}{}", summary(d), crate::marks::in_line(d))
}

pub(crate) fn place(d: &Day, v: &Verdict) -> Vec<String> {
    let l = &d.limits.all[v.limit];
    if let Some(t) = crate::trends::of(d, v) {
        return vec![l.file.clone().unwrap_or_else(|| "All flights".into()), t.title.clone()];
    }
    let file = v.file.map_or_else(|| l.file.clone().unwrap_or_default(), |i| d.files[i].name.clone());
    vec![file, channel(d, v).map_or_else(|| crate::day::today(&l.of), |c| c.name.clone())]
}

pub fn channel<'a>(d: &'a Day, v: &Verdict) -> Option<&'a Channel> {
    d.files[v.file?].channels.get(v.channel?)
}

/// The unit of the numbers of an answer: that of its limit, and that of its signal for a 0 without one, `Never: Climb rate < 0`.
pub fn unit<'a>(d: &'a Day, v: &Verdict) -> &'a str {
    let l = &d.limits.all[v.limit];
    let own = || channel(d, v).and_then(|c| c.unit.as_deref()).unwrap_or("");
    if crate::joined::bare_zero(l) { own() } else { &l.unit }
}

/// Every answer in the order of `Day::verdicts`.
pub fn verdicts(d: &Day) -> Vec<quarter_report::Verdict> {
    d.verdicts.iter().map(|v| {
        let l = &d.limits.all[v.limit];
        let found = v.value.map(|x| beside(x, [l.least, l.most], unit(d, v))).unwrap_or_default();
        // A limit held in one mode, or with seconds allowed, says so beside what it asks.
        let (mode, allow) = crate::day::mode_and_time(l);
        // There the seconds are the limit itself.
        let allow = allow.filter(|_| l.what != crate::joined::BREACH);
        // Short enough for the Limit column: "1 s allowed" stands for every sample, "max in Mission" for a mode.
        let base = if allow.is_some() && l.what == crate::day::ALL { String::new() } else { l.what.to_string() };
        let what = [base, mode.map(|m| format!("in {m}")).unwrap_or_default(), allow.map(|a| format!("{} s allowed", short(a, ""))).unwrap_or_default()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        quarter_report::Verdict { place: place(d, v), what, value: v.value, found, least: l.least, most: l.most, unit: unit(d, v).into(), answer: v.answer.clone() }
    }).collect()
}

/// When it was crossed, for a person: "3 times, the first at 61.2 s, the longest for 3.4 s".
pub fn when(v: &Verdict) -> String {
    let Some(first) = v.crossings.first() else { return String::new() };
    match v.crossings.len() {
        1 => format!("from {} to {}", s(first.from), s(first.to)),
        n => format!("{n} times, first at {}, longest {:.2} s", s(first.from), longest(&v.crossings)),
    }
}

/// When it was out of limits and when it was the worst, so that the value that is shown has its own moment beside it:
/// "out of limits 25 times, first at 32.5 s, longest 9.68 s", "worst at 388.0 s". A mean has neither.
fn moments(d: &Day, v: &Verdict) -> Vec<String> {
    let worst = v.at.filter(|t| t.is_finite()).map(s);
    if v.crossings.is_empty() { return furthest(d, v).into_iter().chain(worst.map(|t| format!("at {t}"))).chain(whose(d, v)).chain(mode_time(d, v)).collect() }
    furthest(d, v).into_iter().chain([format!("out of limits {}", when(v))]).chain(worst.map(|t| format!("worst at {t}"))).chain(whose(d, v)).chain(mode_time(d, v)).collect()
}

/// "highest 48.2 m at 12.3 s" for a limit on one signal whose answer is a time, `Altitude < 50 m`.
fn furthest(d: &Day, v: &Verdict) -> Option<String> {
    channel(d, v).filter(|c| c.made)?.notes.first().cloned()
}

/// How long a limit for one flight mode was judged, and in how many stretches.
fn in_mode(d: &Day, v: &Verdict) -> Option<(String, f64, usize)> {
    crate::day::mode_and_time(&d.limits.all[v.limit]).0?;
    let spans = d.spans_of(v);
    Some((spans.first()?.name.clone(), spans.iter().map(|p| p.to - p.from).sum(), spans.len()))
}

/// "in Mission for 212.0 s, 2 stretches".
fn mode_time(d: &Day, v: &Verdict) -> Option<String> {
    let (mode, long, n) = in_mode(d, v)?;
    Some(format!("in {mode} for {}, {n} {}", s(long), if n == 1 { "stretch" } else { "stretches" }))
}

/// Which battery cell a value is of: "the lowest cell is cell 4 (battery_status.voltage_cell_v[3])". None for everything else.
fn whose(d: &Day, v: &Verdict) -> Option<String> {
    channel(d, v)?.cells.as_ref()?.whose(v.at?, v.value?)
}

/// What stands behind an answer: how many samples, the longest gap between two, and where another way to know the same is
/// far from it.
pub fn behind(d: &Day, v: &Verdict) -> String {
    if let Some(t) = crate::trends::of(d, v) {
        return t.says.trim_end_matches('.').to_string();
    }
    let Some((c, n)) = v.file.zip(v.channel).and_then(|(i, j)| Some((d.files[i].channels.get(j)?, d.numbers_of(v)?))) else { return furthest(d, v).unwrap_or_default() };
    let mut t = furthest(d, v).map_or(String::new(), |f| format!("{f}; ")) + &format!("{} {}", n.samples, if n.samples == 1 { "sample" } else { "samples" });
    if n.samples > 1 {
        t += &format!(", longest gap {}", if n.gap < 1. { format!("{:.2} s", n.gap) } else { s(n.gap) });
    }
    if let Some(cell) = whose(d, v) {
        t += &format!("; {cell}");
    }
    if let Some(time) = mode_time(d, v) {
        t += &format!("; {time}");
    }
    for o in &c.others {
        if let Some(b) = o.beside {
            t += &format!("; with the resets removed up to {}", short(b, c.unit.as_deref().unwrap_or("")));
        }
    }
    // Every other number stands there, and where it is beyond the limit, why it does not count.
    let (l, spans) = (&d.limits.all[v.limit], d.spans_of(v));
    for w in &c.ways {
        let Some(says) = w.says(l, &spans) else { continue };
        let but = match w.beyond(l, &spans) {
            Beyond::Barely(Some(0.)) if w.margin.is_some() => ", outside the limit for a single sample".into(),
            Beyond::Barely(Some(s)) if w.margin.is_some() => format!(", outside the limit for only {s:.1} s"),
            Beyond::Barely(_) | Beyond::Yes(_) => format!(", {}", w.why),
            Beyond::No => String::new(),
        };
        t += &format!("; {} {says}{but}", w.name);
    }
    t
}

/// What stands under an answer: when it was crossed, what it was held with, or why it is open, and what a person said of it.
pub fn below(d: &Day, v: &Verdict) -> String {
    [reason(d, v), crate::marks::says(d, v)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn reason(d: &Day, v: &Verdict) -> String {
    let t = match &v.answer { Answer::Crossed if crate::trends::of(d, v).is_some() => behind(d, v), Answer::Crossed => return moments(d, v).iter().map(|m| format!("{}.", upper(m))).collect::<Vec<_>>().join(" "), Answer::Held => behind(d, v), Answer::NotChecked(why) => why.clone() };
    if t.is_empty() { t } else { format!("{}.", upper(t.trim_end_matches('.'))) }
}

/// The begin and the end of a long name: logs differ in their number and in their time, and those stand at both ends.
pub fn both_ends(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    if c.len() <= 28 { name.into() } else { c[..13].iter().chain(&['…']).chain(&c[c.len() - 14..]).collect() }
}

/// How near a value that held is to its limit, in the unit of both: 2 for 12 satellites where 10 are the least.
fn margin(l: &Limit, v: f64) -> f64 {
    l.least.map(|a| v - a).into_iter().chain(l.most.map(|b| b - v)).fold(f64::INFINITY, f64::min)
}

/// Of several answers to one limit the one to show: what failed, the furthest beyond it first, then what is open, then
/// what held, the nearest to its limit first.
fn worst<'a>(d: &Day, of: &[&'a Verdict]) -> Option<&'a Verdict> {
    let far = |v: &Verdict| {
        let l = &d.limits.all[v.limit];
        let x = quarter_report::Verdict { place: vec![], what: String::new(), value: v.value, found: String::new(), least: l.least, most: l.most, unit: String::new(), answer: v.answer.clone() };
        match (&v.answer, v.value) {
            (Answer::Crossed, _) => (0, -x.beyond()),
            (Answer::NotChecked(_), _) => (1, 0.),
            (Answer::Held, value) => (2, value.map_or(0., |x| margin(l, x))),
        }
    };
    of.iter().copied().min_by(|a, b| { let (a, b) = (far(a), far(b)); a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)) })
}

/// The places of the answers as a person reads them: crossed first, the worst of them at the top, then what was not checked.
pub fn order(d: &Day) -> Vec<usize> {
    let all = verdicts(d);
    let rank = |i: usize| match all[i].answer { Answer::Crossed => 0, Answer::NotChecked(_) => 1, Answer::Held => 2 };
    let far = |i: usize| if all[i].answer == Answer::Crossed { all[i].beyond() } else { 0. };
    let mut v: Vec<usize> = (0..all.len()).collect();
    // What the headline names as the worst stands first. Those that are as bad keep the order of the limits.
    v.sort_by(|a, b| rank(*a).cmp(&rank(*b)).then(far(*b).total_cmp(&far(*a))));
    v
}

/// The flight, the channel and the moment to show before anybody picked one: those of the first answer in the list that
/// has a curve. Without limits it is the height, which says the most about a flight.
pub fn first(d: &Day) -> Option<(usize, usize, Option<f64>)> {
    let has = |i: usize, j: usize| d.files[i].channels.get(j).is_some_and(|c| c.why.is_empty());
    order(d).into_iter().map(|i| &d.verdicts[i]).find_map(|v| Some((v.file?, v.channel.filter(|j| has(v.file.unwrap_or(0), *j))?, v.at.filter(|t| t.is_finite()))))
        .or_else(|| d.files.iter().enumerate().find_map(|(i, f)| Some((i, f.channels.iter().position(|c| c.name == "Altitude" && c.why.is_empty()).or_else(|| f.channels.iter().position(|c| c.why.is_empty()))?, None))))
}

fn longest(c: &[Crossing]) -> f64 {
    c.iter().map(|c| c.to - c.from).fold(0., f64::max)
}

fn heads(h: &[&str]) -> Vec<String> {
    h.iter().map(|h| h.to_string()).collect()
}

fn num(v: f64) -> Cell {
    if v.is_finite() { Cell::Value(v, "") } else { Cell::Empty }
}

fn remark(c: &Channel, n: Option<&Numbers>) -> String {
    let mut v = vec![c.why.clone()];
    if let Some(n) = n {
        v.extend(n.hole.map(|(t, l)| format!("Gap of {l:.1} s starting at {t:.1} s.")));
        v.extend((n.lost > 0).then(|| format!("{} samples are invalid.{}", n.lost, if c.words.is_empty() { String::new() } else { format!(" {}.", c.words) })));
    } else if c.why.is_empty() {
        v.push("It has no valid samples in the checked period.".into());
    }
    v.retain(|s| !s.is_empty());
    v.join(" ")
}

fn read(d: &Day) -> impl Iterator<Item = (usize, &File)> {
    d.files.iter().enumerate().filter(|(_, f)| f.refused.is_none())
}

/// One row for each flight, and for each channel its lowest, highest and mean.
pub fn numbers(d: &Day) -> Table {
    let mut cols: Vec<(&str, &str)> = vec![];
    for (i, f) in read(d) {
        for (j, c) in f.channels.iter().enumerate() {
            let k = (c.name.as_str(), c.unit.as_deref().unwrap_or("unit not known"));
            if d.numbers[i][j].is_some() && !cols.contains(&k) {
                cols.push(k);
            }
        }
    }
    // Plain channels first, in their order, whichever log had them first.
    cols.sort_by_key(|c| (crate::day::CHANNELS.iter().position(|k| k.0 == crate::day::kind(c.0)).unwrap_or(usize::MAX), c.0.len(), c.0));
    let mut head = heads(&["Flight", "Software", "Log (s)", "Flight time (s)", "Takeoff at (s)", "Landing at (s)"]);
    for (n, u) in &cols {
        head.extend(["min", "max", "mean"].map(|w| if u.is_empty() { format!("{n} {w}") } else { format!("{n} {w} ({u})") }));
    }
    head.push("Notes".into());
    let rows = d.files.iter().enumerate().map(|(i, f)| {
        let mut row: Vec<Cell> = vec![f.name.as_str().into(), f.software.as_str().into()];
        if let Some(e) = &f.refused {
            row.resize(head.len() - 1, Cell::Empty);
            row.push(format!("Not read: {e}.").into());
            return row;
        }
        row.push(num(f.length));
        row.push(if f.knows_air { num(f.air.iter().map(|s| s.to - s.from).sum()) } else { Cell::Empty });
        row.extend([f.air.first().map(|s| s.from).filter(|_| f.open_begin.is_none()), f.air.last().map(|s| s.to).filter(|_| f.landed && f.open_end.is_none())].map(|t| t.map_or(Cell::Empty, num)));
        let mut said = d.notes(i);
        for (n, u) in &cols {
            let j = f.channels.iter().position(|c| c.name == *n && c.unit.as_deref().unwrap_or("unit not known") == *u);
            let x = j.and_then(|j| d.numbers[i][j]);
            row.extend(match x { Some(x) => [num(x.lowest.0), num(x.highest.0), num(x.mean)], None => [Cell::Empty, Cell::Empty, Cell::Empty] });
            if let (Some(j), Some(x)) = (j, &x) {
                let r = remark(&f.channels[j], Some(x));
                said.extend((!r.is_empty()).then(|| format!("{n}: {r}")));
            }
        }
        row.push(said.join(" ").into());
        row
    }).collect();
    Table { title: "Flight statistics".into(), head, rows }
}

/// One row for each channel of each flight, with where it is from and the moments.
fn channels(d: &Day) -> Table {
    let mut rows = vec![];
    for (i, f) in read(d) {
        for (j, c) in f.channels.iter().enumerate() {
            let n = d.numbers[i][j].as_ref();
            let mut row: Vec<Cell> = vec![f.name.as_str().into(), c.name.as_str().into(), c.from.as_str().into(), c.unit.as_deref().unwrap_or("not given in the log").into()];
            match n {
                Some(n) => row.extend([num(n.samples as f64), num(n.gap), c.series.t.first().map_or(Cell::Empty, |t| num(*t)), num(n.lowest.0), num(n.lowest.1), num(n.highest.0), num(n.highest.1), num(n.mean)]),
                None => row.extend(vec![Cell::Empty; 8]),
            }
            row.push(remark(c, n).into());
            rows.push(row);
        }
    }
    Table { title: "Channels".into(), head: heads(&["Flight", "Channel", "Log signal", "Unit", "Samples", "Longest gap (s)", "First sample at (s)", "Min", "Time of min (s)", "Max", "Time of max (s)", "Mean", "Notes"]), rows }
}

/// Flights down, limits across: what a person looks for first. Four limits fit beside each other on a page.
fn board(d: &Day) -> Vec<Table> {
    let all: Vec<usize> = (0..d.limits.all.len()).filter(|k| d.verdicts.iter().any(|v| v.limit == *k && v.file.is_some())).collect();
    all.chunks(4).enumerate().map(|(n, part)| {
        let rows = d.files.iter().enumerate().map(|(i, f)| {
            std::iter::once(Cell::from(f.name.as_str())).chain(part.iter().map(|k| {
                if f.refused.is_some() {
                    return "Not read".into();
                }
                // A limit on "Satellites" is checked on every receiver, and a name with * on several signals. The cell has
                // room for one of them: the worst, with its name and how many there are.
                let of: Vec<&Verdict> = d.verdicts.iter().filter(|v| v.limit == *k && v.file == Some(i)).collect();
                let Some(v) = worst(d, &of) else { return Cell::Empty };
                let l = &d.limits.all[*k];
                let value = v.value.map(|x| beside(x, [l.least, l.most], unit(d, v))).unwrap_or_default();
                let count = |f: fn(&Answer) -> bool| of.iter().filter(|v| f(&v.answer)).count();
                let open = count(|a| matches!(a, Answer::NotChecked(_)));
                let which = if of.len() > 1 { vec![format!("{}, worst of {}", place(d, v)[1], of.len())] } else { vec![] };
                match v.answer {
                    Answer::Crossed => {
                        let others = (of.len() > 1).then(|| format!("{} of {} failed{}", count(|a| *a == Answer::Crossed), of.len(), if open > 0 { format!(", {open} not checked") } else { String::new() }));
                        std::iter::once(format!("FAIL: {value}")).chain(which).chain(moments(d, v)).chain(others).collect::<Vec<_>>().join(", ")
                    }
                    Answer::Held => format!("PASS: {value} ({})", which.into_iter().chain([behind(d, v)]).collect::<Vec<_>>().join(", ")),
                    Answer::NotChecked(_) if of.len() > 1 => format!("Not checked: {}", if open == of.len() { format!("all {open}") } else { format!("{open} of {}", of.len()) }),
                    Answer::NotChecked(_) => "Not checked".into(),
                }.into()
            })).collect()
        }).collect();
        Table { title: if n == 0 { "Results by flight".into() } else { format!("Results by flight, {}", n + 1) }, head: std::iter::once("Flight".into()).chain(part.iter().map(|k| limit(d, *k))).collect(), rows }
    }).collect()
}

/// One row for each limit that was crossed in a flight.
fn limit_words(l: &Limit) -> String {
    if l.what == ALL { range(l.least, l.most, &l.unit) } else { format!("{} {}", l.what, range(l.least, l.most, &l.unit)) }
}

fn crossed(d: &Day) -> Table {
    let rows = d.verdicts.iter().filter(|v| v.answer == Answer::Crossed).map(|v| {
        let (l, p) = (&d.limits.all[v.limit], place(d, v));
        let sec = |t: f64| Cell::Shown(t, format!("{t:.2} s"));
        let mut row: Vec<Cell> = vec![p[0].as_str().into(), p[1].as_str().into(), limit_words(l).into()];
        row.extend(match v.crossings.first() {
            Some(c) => [num(v.crossings.len() as f64), sec(c.from), sec(longest(&v.crossings)), sec(v.crossings.iter().map(|c| c.to - c.from).sum())],
            None => [Cell::Empty, Cell::Empty, Cell::Empty, Cell::Empty],
        });
        row.push(v.value.map_or(Cell::Empty, |x| Cell::Shown(x, beside(x, [l.least, l.most], unit(d, v)))));
        row.push(v.at.map_or(Cell::Empty, sec));
        row
    }).collect();
    Table { title: "Exceedances by channel".into(), head: heads(&["Flight", "Channel", "Limit", "Count", "First at", "Longest", "Total time", "Worst value", "Time of worst"]), rows }
}

fn every_crossing(d: &Day) -> Table {
    let rows = d.verdicts.iter().flat_map(|v| v.crossings.iter().map(move |c| (v, c))).map(|(v, c)| {
        let p = place(d, v);
        let up = v.file.and_then(|i| d.files[i].air.first()).map(|a| a.from);
        vec![p[0].as_str().into(), p[1].as_str().into(), limit(d, v.limit).into(), num(c.from), num(c.to), num(c.to - c.from), num(c.worst), num(c.at), unit(d, v).into(), up.map_or(Cell::Empty, |u| num(c.from - u))]
    }).collect();
    Table { title: "All exceedances".into(), head: heads(&["Flight", "Channel", "Limit", "From (s)", "To (s)", "Duration (s)", "Worst value", "Time of worst (s)", "Unit", "After takeoff (s)"]), rows }
}

/// A long curve with the lowest and the highest of every few samples, so that no peak is lost and the page stays small.
fn thin(s: &Series) -> (Vec<f64>, Vec<f64>) {
    let step = s.v.len().div_ceil(1500);
    if step < 3 {
        return (s.t.clone(), s.v.clone());
    }
    let (mut x, mut y) = (vec![], vec![]);
    for k in (0..s.v.len()).step_by(step) {
        let part = || (k..(k + step).min(s.v.len())).filter(|i| s.v[*i].is_finite());
        let (Some(a), Some(b)) = (part().min_by(|a, b| s.v[*a].total_cmp(&s.v[*b])), part().max_by(|a, b| s.v[*a].total_cmp(&s.v[*b]))) else { continue };
        for i in if a == b { vec![a] } else { vec![a.min(b), a.max(b)] } {
            x.push(s.t[i]);
            y.push(s.v[i]);
        }
    }
    (x, y)
}

/// What a channel is called where nothing else says above what an altitude is. A column of the log itself keeps its name.
pub fn full_name(c: &Channel) -> String {
    if c.name != "Altitude" || c.from == c.name { return c.name.clone() }
    if c.from.ends_with(", above takeoff") { "Altitude above takeoff".into() } else { "Altitude above log start".into() }
}

/// The time that the numbers are of, in words for a label.
pub fn period(d: &Day) -> String {
    upper(&over(d))
}

/// What is known of a channel, for under its curve.
pub fn facts(d: &Day, file: usize, channel: usize) -> Vec<(String, String)> {
    let c = &d.files[file].channels[channel];
    let Some(n) = &d.numbers[file][channel] else { return vec![] };
    let u = c.unit.as_deref().unwrap_or("");
    vec![("Period".into(), period(d)), ("Min".into(), format!("{} at {}", short(n.lowest.0, u), s(n.lowest.1))), ("Max".into(), format!("{} at {}", short(n.highest.0, u), s(n.highest.1))), ("Mean".into(), short(n.mean, u)), ("Samples".into(), n.samples.to_string())]
}

/// The lowest or the highest value of all channels of one kind: of both batteries and not of the first one only. With more
/// than one it says which and of how many: "battery voltage min 13.1 V (2 of 2)".
pub fn extreme(d: &Day, file: usize, name: &str, low: bool) -> Option<String> {
    let f = &d.files[file];
    let all: Vec<(&Channel, f64)> = f.channels.iter().enumerate().filter(|(_, c)| c.from != c.name && crate::day::kind(&c.name) == name).filter_map(|(j, c)| d.numbers[file][j].map(|n| (c, if low { n.lowest.0 } else { n.highest.0 }))).collect();
    let (c, v) = all.iter().min_by(|a, b| if low { a.1.total_cmp(&b.1) } else { b.1.total_cmp(&a.1) })?;
    let nth = c.name.strip_prefix(name).map(str::trim).filter(|n| !n.is_empty()).unwrap_or("1");
    Some(format!("{} {} {}{}", name.to_lowercase(), if low { "min" } else { "max" }, short(*v, c.unit.as_deref().unwrap_or("")), if all.len() > 1 { format!(" ({nth} of {})", all.len()) } else { String::new() }))
}

/// The limits that are lines in the curve of this channel.
pub fn lines(d: &Day, file: usize, channel: usize) -> Vec<f64> {
    let mut v: Vec<f64> = d.verdicts.iter().filter(|v| v.file == Some(file) && v.channel == Some(channel)).map(|v| (&d.limits.all[v.limit], unit(d, v))).filter(|(l, unit)| l.what != MEAN && d.files[file].channels[channel].unit.as_deref().unwrap_or("") == *unit).flat_map(|(l, _)| [l.least, l.most]).flatten().collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

/// Said at a curve that shows more than was checked.
fn outside(d: &Day, file: usize, channel: usize) -> String {
    let f = &d.files[file];
    if d.whole || f.air.is_empty() { return String::new() }
    if d.files[file].channels[channel].made { return "Calculated for the checked time only.".into() }
    format!("The curve shows the whole log. Checked: {}.", f.air.iter().map(|a| format!("{} to {}", s(a.from), s(a.to))).collect::<Vec<_>>().join(", "))
}

pub fn report(d: &Day, company: &str) -> Report {
    signed(d, company, &Default::default())
}

/// What a person wrote beside the logs, for the one page.
#[derive(Debug, Clone, Default)]
pub struct Typed {
    pub names: crate::signoff::Names,
    /// The next step, from the box or from signoff.txt.
    pub next: String,
    /// The notes of each flight that has some, by its place in `Day::files`, or why its notes could not be read.
    pub notes: Vec<(usize, Result<Vec<crate::notes::Note>, String>)>,
}

/// Reads the notes beside the logs of a day.
pub fn notes(d: &Day) -> Vec<(usize, Result<Vec<crate::notes::Note>, String>)> {
    // The page goes to other people: a reason names the file, and not the folder it lies in on this computer.
    let load = |f: &File| {
        let file = crate::notes::file_for(&f.path);
        crate::notes::load(&f.path).map_err(|e| e.replace(&file.display().to_string(), &format!("{}.notes.txt", f.name)))
    };
    d.files.iter().enumerate().map(|(i, f)| (i, load(f))).filter(|(_, n)| !n.as_ref().is_ok_and(|n| n.is_empty())).collect()
}

/// How many changed settings stand on the one page under a flight. The full report has the rest.
const FEW: usize = 5;

/// The last good flight before this one in few words, for the one page.
fn since_words(d: &Day, i: usize) -> String {
    let s = crate::since::since(d, i);
    let mut out = vec![if s.good.is_some() { s.sentence.clone() } else { "No good flight was found before it in this folder.".into() }];
    for (what, pair) in [("Firmware", &s.firmware), ("Hardware", &s.hardware)] {
        out.extend(pair.as_ref().map(|(was, now)| format!("{what}: {was}, now {now}")));
    }
    out.extend(s.settings.iter().take(FEW).map(|c| format!("{}: {}, now {}", c.name, c.was_text(), c.now_text())));
    if s.settings.len() > FEW {
        out.push(format!("and {} more in the full report", s.settings.len() - FEW));
    }
    out.extend(s.incomplete.clone());
    // A flight that was left out may be the last good one.
    if s.not_compared.iter().any(|l| l.ends_with(crate::since::ORDER_UNKNOWN)) {
        out.push("Some flights were not used, because the logs do not say which flew first. The full report names them.".into());
    }
    out.join("\n")
}

/// The one page that is handed over: the result, each failed flight in one row, what was not checked, the names of those that
/// passed, the next step and the box for the decision. The words of the result are those of the full report.
pub fn brief(d: &Day, company: &str, typed: &Typed) -> Report {
    use crate::day_rows::{problems_of, rows, State};
    let (all, rows) = (verdicts(d), rows(d));
    let mut r = base(d, company, &typed.names);
    let noted = |i: usize| -> Vec<String> {
        typed.notes.iter().filter(|n| n.0 == i).flat_map(|(_, n)| match n {
            Ok(n) => n.iter().map(|n| format!("Note at {}: {}", s(n.t), n.text)).collect::<Vec<String>>(),
            Err(e) => vec![format!("The notes of this flight could not be read: {}.", e.trim_end_matches('.'))],
        }).collect()
    };
    // Every check that failed, the furthest beyond its limit first.
    let failed = |i: usize| {
        let mut mine: Vec<usize> = (0..all.len()).filter(|k| d.verdicts[*k].file == Some(i) && d.verdicts[*k].answer == Answer::Crossed).collect();
        mine.sort_by(|a, b| all[*b].beyond().total_cmp(&all[*a].beyond()));
        mine.into_iter().map(|k| {
            let v = &all[k];
            let what = if v.what == ALL { "" } else { v.what.as_str() };
            let of = [v.place[1].as_str(), what, v.found.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            format!("{of}, limit {}. {}", v.range(), below(d, &d.verdicts[k])).trim_end().to_string()
        }).collect::<Vec<_>>().join("\n")
    };
    // A copy of a log has no row in the list. When a limit written for the copy alone failed, it has one here.
    let crossed = |i: usize, limit: usize| d.verdicts.iter().any(|v| v.file == Some(i) && v.limit == limit && v.answer == Answer::Crossed);
    let copies = (0..d.files.len()).filter(|i| d.copy_of(*i).is_some_and(|k| (0..d.limits.all.len()).any(|l| crossed(*i, l) && !crossed(k, l))));
    let bad: Vec<usize> = rows.iter().filter(|x| x.state == State::Failed).map(|x| x.file).chain(copies).collect();
    let table: Vec<Vec<Cell>> = bad.iter().map(|i| {
        let f = &d.files[*i];
        let found = f.looks.iter().map(|l| format!("{}.", upper(l.title.trim_end_matches('.')))).chain(noted(*i)).collect::<Vec<_>>().join("\n");
        let row: Vec<Cell> = vec![f.name.as_str().into(), failed(*i).into(), found.into(), since_words(d, *i).into()];
        row
    }).collect();
    if !table.is_empty() {
        r.parts.push(Part::Table(Table { title: "Failed flights".into(), head: heads(&["Flight", "Failed", "Found and noted", "Since the last good flight"]), rows: table }));
    }
    // A trend belongs to no flight, and one that failed has a table of its own.
    let trends: Vec<Vec<Cell>> = (0..all.len()).filter(|k| d.verdicts[*k].answer == Answer::Crossed && crate::trends::of(d, &d.verdicts[*k]).is_some()).map(|k| {
        let v = &all[k];
        vec![v.place[1].as_str().into(), format!("{}, limit {}", v.found, v.range()).into(), below(d, &d.verdicts[k]).into()]
    }).collect();
    if !trends.is_empty() {
        r.parts.push(Part::Table(Table { title: "Failed trends".into(), head: heads(&["Trend", "Failed", "From"]), rows: trends }));
    }
    let others = || rows.iter().filter(|x| x.state != State::Failed);
    r.also = others().filter(|x| x.problems > 0).flat_map(|x| problems_of(&d.files[x.file])).chain(undecoded(d)).collect();
    let mut after = vec![];
    let names = |of: &[&crate::day_rows::Row]| of.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
    let good: Vec<_> = others().filter(|x| x.state == State::Passed).collect();
    match good.len() {
        0 => {}
        1 => after.push(Part::Text(format!("1 flight passed every check, and Pilot found no problem in it: {}.", names(&good)))),
        n => after.push(Part::Text(format!("{n} flights passed every check, and Pilot found no problems in them: {}.", names(&good)))),
    }
    let bare: Vec<_> = others().filter(|x| x.checks == 0 && x.word == "Not checked").collect();
    if !bare.is_empty() {
        after.push(Part::Text(format!("Not checked, because no limit covers them: {}.", names(&bare))));
    }
    // A note on a flight that did not fail was typed for somebody to read too. A copy has no row, and its notes are its own.
    let rest: Vec<String> = (0..d.files.len()).filter(|i| !bad.contains(i)).flat_map(|i| noted(i).into_iter().map(move |n| format!("{}: {n}", d.files[i].name))).collect();
    if !rest.is_empty() {
        after.extend([Part::Head("Notes on the other flights".into()), Part::List(rest)]);
    }
    let read = d.files.len() - d.refused();
    r.last_word = format!("Made from {read} {}{}. The full report has every check, and the SHA-256 of every log. This page shows what the logs recorded. The decision to fly is for the engineer.", if read == 1 { "log" } else { "logs" }, if d.refused() > 0 { format!(", {} more could not be read", d.refused()) } else { String::new() });
    r.brief = Some(quarter_report::Brief { after, next: typed.next.trim().into() });
    r
}

/// The page with the names of those who sign it. The decision on it is a box that a person fills.
pub fn signed(d: &Day, company: &str, names: &crate::signoff::Names) -> Report {
    let mut r = base(d, company, names);
    // With a failed check the page is red already, and this table has the rest.
    if crate::day_rows::found(d).is_some() {
        r.parts.push(Part::Table(crate::day_rows::table(d)));
    }
    r.parts.extend(crate::marks::parts(d));
    r.parts.extend(crate::trends::parts(d));
    r.parts.push(Part::Sheet(numbers(d)));
    r.parts.extend(board(d).into_iter().map(Part::Table));
    if d.crossed() > 0 {
        r.parts.push(Part::Table(crossed(d)));
        r.parts.push(Part::Sheet(every_crossing(d)));
        // For each flight that failed: what is different since the last good one.
        for (i, f) in read(d).filter(|(i, _)| d.copy_of(*i).is_none()) {
            if d.verdicts.iter().any(|v| v.file == Some(i) && v.answer == Answer::Crossed) && !f.name.is_empty() {
                r.parts.extend(crate::since::parts(&crate::since::since(d, i)));
            }
        }
    }
    r.parts.push(Part::Sheet(channels(d)));
    r.parts.push(Part::Head("Flights".into()));
    for (i, f) in read(d) {
        let air = match (f.knows_air, f.air.first()) {
            (false, _) => "flight time not logged".into(),
            (true, None) => "never airborne".into(),
            (true, Some(a)) => format!("flight time {}, takeoff at {}", clock(f.air.iter().map(|s| s.to - s.from).sum()), s(a.from)),
        };
        let about = [f.software.clone(), format!("{} of log", clock(f.length)), air].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        r.parts.push(Part::Item { title: f.name.clone(), about, notes: d.notes(i) });
        for (j, c) in f.channels.iter().enumerate() {
            let failed: Vec<&Verdict> = d.verdicts.iter().filter(|v| v.file == Some(i) && v.channel == Some(j) && v.answer == Answer::Crossed).collect();
            if failed.is_empty() { continue }
            // Two limits on one channel are two answers, and the curve says both.
            let aside = failed.iter().map(|v| if failed.len() == 1 { moments(d, v).join(", ") } else { format!("{}: {}", limit_words(&d.limits.all[v.limit]), moments(d, v).join(", ")) }).collect::<Vec<_>>().join("; ");
            let (x, y) = thin(&c.shown(&f.spans(d.whole)));
            r.parts.push(Part::Curve(Curve { title: c.name.clone(), aside, x, y, lines: lines(d, i, j), facts: facts(d, i, j), note: outside(d, i, j), plot: None }));
        }
    }
    r
}

/// What both pages begin with: the result, the checks, and what the report is made of.
fn base(d: &Day, company: &str, names: &crate::signoff::Names) -> Report {
    let all = verdicts(d);
    let mut r = Report {
        title: if d.limits.title.is_empty() { d.folder.clone() } else { d.limits.title.clone() },
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        summary: line(d),
        places: heads(&["Flight", "Channel"]),
        verdicts: order(d).into_iter().map(|i| (all[i].clone(), &d.verdicts[i])).map(|(mut x, v)| {
            // A limit that held is worth as much as what it was held with.
            let b = if x.answer == Answer::Held { behind(d, v) } else { String::new() };
            if !b.is_empty() && !x.found.is_empty() {
                x.found += &format!(", {b}");
            }
            x
        }).collect(),
        not_read: not_read(d),
        only_unread: true,
        aside: d.others.clone(),
        how: heads(HOW),
        sources: d.files.iter().map(|f| Source { name: f.name.clone(), sha256: if f.sha256.is_empty() { "not read".into() } else { f.sha256.clone() } }).collect(),
        last_word: "This report shows what the logs recorded. The decision to fly is for the engineer.".into(),
        unproven: crate::unproven(),
        sign: Some(crate::signoff::block(names)),
        ..Report::default()
    };
    // What Pilot found without a limit makes the page amber, however well the limits came out.
    if crate::day_rows::found(d).is_some() {
        r.own = Some((quarter_report::Worst::Open, headline(d)));
        r.also = crate::day_rows::problems(d);
    }
    r.also.extend(undecoded(d));
    r.settings.push(("Limits checked".into(), over(d)));
    r.settings.extend(d.limits.all.iter().enumerate().map(|(i, l)| (format!("Limit {}, as written", i + 1), l.text.clone())));
    r
}

pub fn words(d: &Day) -> String {
    let times = if d.files.is_empty() { String::new() } else { TIMES.to_string() };
    let mut out = [headline(d), line(d), times].into_iter().filter(|l| !l.is_empty()).map(|l| l + "\n").collect::<String>();
    let all = verdicts(d);
    for i in order(d) {
        let (v, own) = (&all[i], &d.verdicts[i]);
        let tag = match v.answer { Answer::Crossed => "[FAIL]       ", Answer::NotChecked(_) => "[not checked]", Answer::Held => "[PASS]       " };
        let found = if v.found.is_empty() { String::new() } else { format!(" is {},", v.found) };
        let when = if v.answer == Answer::Crossed { format!(" {}", below(d, own)) } else { String::new() };
        let behind = if v.answer == Answer::Held { format!(" {}.", behind(d, own)) } else { String::new() };
        // That of a failed one is in `below` already.
        let why = if matches!(v.answer, Answer::NotChecked(_)) { crate::marks::why(d, own) } else { String::new() };
        let limit = if v.range().is_empty() { String::new() } else { format!(" limit {}.", v.range()) };
        out += format!("{tag} {} {}{found}{limit}{when}{behind} {why}", v.place[0], asked_of(&v.place[1], &v.what)).trim_end();
        out += "\n";
    }
    crate::marks::stale(d).iter().for_each(|s| out += &format!("[review]      {s}\n"));
    out += &crate::trends::words(d);
    for (i, f) in d.files.iter().enumerate() {
        if let Some(e) = &f.refused {
            out += &format!("[not read]    {}: {e}.\n", f.name);
        }
        d.notes(i).iter().for_each(|n| out += &format!("[note]        {}: {n}\n", f.name));
    }
    d.skipped.iter().for_each(|s| out += &format!("[not read]    {s}.\n"));
    if !d.others.is_empty() {
        out += &format!("Not used, because they are not flight logs: {}.\n", d.others.join(", "));
    }
    out
}

pub fn json(d: &Day) -> Value {
    let files: Vec<Value> = d.files.iter().enumerate().map(|(i, f)| {
        let channels: Vec<Value> = f.channels.iter().enumerate().map(|(j, c)| {
            let n = d.numbers[i][j];
            json!({"name": c.name, "from": c.from, "unit": c.unit, "why_not": c.why, "doubt": c.doubt, "stood_still": c.still, "samples": n.map(|n| n.samples), "lowest": n.map(|n| n.lowest.0), "lowest_at_s": n.map(|n| n.lowest.1), "highest": n.map(|n| n.highest.0), "highest_at_s": n.map(|n| n.highest.1), "mean": n.map(|n| n.mean), "no_number": n.map(|n| n.lost), "longest_gap_s": n.map(|n| n.gap), "ways": c.ways.iter().map(|w| json!({"name": w.name, "ends": w.ends(&f.spans(d.whole)), "margin": w.margin})).collect::<Vec<_>>(), "other_readings": c.others.iter().map(|o| json!({"says": o.says, "highest": o.beside})).collect::<Vec<_>>(), "hole": n.and_then(|n| n.hole)})
        }).collect();
        json!({"name": f.name, "sha256": f.sha256, "not_read": f.refused, "software": f.software, "began": crate::day_rows::began(f), "problems": f.looks.iter().map(|l| json!({"title": l.title, "detail": l.detail, "at_s": l.at, "warning": l.grade == crate::flight::Grade::Watch})).collect::<Vec<_>>(), "log_s": f.length, "knows_air": f.knows_air, "table_without_vehicle": f.plain, "in_the_air": f.air.iter().map(|s| [s.from, s.to]).collect::<Vec<_>>(), "open_begin": f.open_begin, "open_end": f.open_end, "landing_seen": f.landed, "notes": d.notes(i), "channels": channels})
    }).collect();
    let limits: Vec<Value> = d.verdicts.iter().zip(verdicts(d)).map(|(v, x)| json!({"limit": d.limits.all[v.limit].text, "file": x.place[0], "channel": x.place[1], "what": x.what, "value": x.value, "at_s": v.at, "found": x.found, "least": x.least, "most": x.most, "unit": x.unit, "verdict": x.answer.word(), "why": x.answer.why(), "review": crate::marks::json_of(d, v), "cell": whose(d, v), "in_mode": in_mode(d, v).map(|(m, long, n)| json!({"mode": m, "seconds": long, "stretches": n})), "crossings": v.crossings.iter().map(|c| json!({"from_s": c.from, "to_s": c.to, "worst": c.worst, "at_s": c.at})).collect::<Vec<_>>()})).collect();
    json!({"made_by": format!("Pilot {}", env!("CARGO_PKG_VERSION")), "folder": d.folder, "times": TIMES, "held": over(d), "files": files, "limits": limits, "trends": crate::trends::json(d), "review": crate::marks::json(d), "no_logs": d.others, "not_looked_into": d.skipped, "exit_code": d.exit()})
}
