//! Since the last good flight: a flight failed, which flight of the same aircraft was the last one that passed everything
//! held against it, and what is different between the two. The window, the report and the command line all read this.
//!
//! Pilot says what is different. It never says that a difference was the cause.
//!
//! A good flight is one that began before this one, of the same aircraft (or of one that the logs do not name), read whole,
//! not a copy, with at least one answer and every answer PASS. Another aircraft is never used. When the order of two flights
//! is not known, the flight is not used, and that is said.

use std::collections::BTreeSet;

use quarter_report::{Cell, Part, Table};
use serde_json::{json, Value};

use crate::day::{Answer, Day, File, Verdict};
use crate::log::{FlightLog, Series};
use crate::{day_out, params};

/// 1980-01-06 00:00:00 UTC, the beginning of GPS time, in seconds since 1970.
pub const GPS_EPOCH_UNIX_S: f64 = 315_964_800.;
/// GPS time is ahead of UTC by this many seconds since the leap second of 2016-12-31 (IERS Bulletin C 52, in use from
/// 2017-01-01). A log from before that is out by up to a second, which orders no two flights wrongly that are hours apart.
pub const GPS_MINUS_UTC_S: f64 = 18.;
const WEEK_S: f64 = 604_800.;
/// A time before 2010 or after 2100 is no time of a flight: 1970 is a receiver that does not know the date.
const FIRST_S: f64 = 1_262_304_000.;
const LAST_S: f64 = 4_102_444_800.;

/// The end of the line about a flight whose place in the order is not known.
pub const ORDER_UNKNOWN: &str = "not used, because the logs do not say which flew first.";

/// The settings that the vehicle writes itself, by name: PX4's landing detector adds up the time in the air (LND_FLIGHT_T_HI and
/// LND_FLIGHT_T_LO, which wrap: a bit pattern, never summed here), the commander counts each flight (COM_FLIGHT_UUID), and the
/// estimator keeps the magnetometer bias and declaration it learned. ArduPilot's statistics are all STAT_*.
pub const COUNTED: [&str; 7] = ["LND_FLIGHT_T_HI", "LND_FLIGHT_T_LO", "COM_FLIGHT_UUID", "EKF2_MAGBIAS_X", "EKF2_MAGBIAS_Y", "EKF2_MAGBIAS_Z", "EKF2_MAG_DECL"];
pub const COUNTED_PREFIX: &str = "STAT_";
/// PX4's own counter of flights.
pub const FLIGHT_COUNTER: &str = "COM_FLIGHT_UUID";

/// More settings than this are not on the page of the report: the rest is in the workbook.
pub const MOST: usize = 40;

pub const FIRMWARE_NOTE: &str = "The firmware differs as well, so a value may have come with it.";

pub const LAST_LINE: &str = "Pilot shows what is different. It does not say what caused the failure.";

/// When a flight began.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    /// From the GPS of the log: seconds since 1970, UTC.
    Utc(f64),
    /// From the name of the file, as it is written there (no time zone is known). Without a time of the day it is a date alone.
    Named { at: f64, time: bool },
}

impl Start {
    fn key(self) -> f64 {
        match self {
            Start::Utc(x) | Start::Named { at: x, .. } => x,
        }
    }
}

fn plausible(s: f64) -> Option<f64> {
    (FIRST_S..LAST_S).contains(&s).then_some(s)
}

/// The value of a series at exactly this time.
fn exactly(s: &Series, t: f64) -> Option<f64> {
    let i = s.t.partition_point(|x| *x < t);
    (s.t.get(i) == Some(&t)).then(|| s.v[i])
}

/// The first UTC time of a PX4 GPS with a fix, and when it was (on the clock of the log).
fn px4_time(log: &FlightLog) -> Option<(f64, f64)> {
    for topic in ["vehicle_gps_position", "sensor_gps"] {
        let (Some(us), Some(fix)) = (log.signals.get(&format!("{topic}.time_utc_usec")), log.signals.get(&format!("{topic}.fix_type"))) else { continue };
        for (t, v) in us.t.iter().zip(&us.v) {
            if v.is_finite() && *v > 0. && exactly(fix, *t).is_some_and(|f| f >= 3.) {
                return Some((v * 1e-6, *t));
            }
        }
    }
    None
}

/// The same for ArduPilot: the GPS week and the millisecond of the week, in GPS time.
fn ardupilot_time(log: &FlightLog) -> Option<(f64, f64)> {
    let (status, week, ms) = (log.signals.get("GPS.Status")?, log.signals.get("GPS.GWk")?, log.signals.get("GPS.GMS")?);
    for (t, s) in status.t.iter().zip(&status.v) {
        if *s < 3. {
            continue;
        }
        if let (Some(w), Some(m)) = (exactly(week, *t), exactly(ms, *t)) {
            if w > 0. && m >= 0. {
                return Some((GPS_EPOCH_UNIX_S + w * WEEK_S + m * 1e-3 - GPS_MINUS_UTC_S, *t));
            }
        }
    }
    None
}

/// When the log began, in UTC seconds since 1970, from its GPS: the first sample with a fix, minus how long after the beginning
/// of the log it was. None when the log has no GPS time, or when the time cannot be true (before 2010, or 1970).
pub fn log_start_utc(log: &FlightLog) -> Option<f64> {
    let began = log.began.or_else(|| log.signals.values().filter_map(|s| s.t.first().copied()).reduce(f64::min))?;
    let (utc, at) = match log.stack {
        "PX4" => px4_time(log)?,
        "ArduPilot" => ardupilot_time(log)?,
        _ => return None,
    };
    plausible(utc - (at - began))
}

fn named(y: &str, mo: &str, d: &str, time: Option<(&str, &str, &str)>) -> Option<Start> {
    let date = chrono::NaiveDate::from_ymd_opt(y.parse().ok()?, mo.parse().ok()?, d.parse().ok()?)?;
    let at = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp() as f64;
    plausible(at)?;
    let clock = time.and_then(|(h, m, s)| date.and_hms_opt(h.parse().ok()?, m.parse().ok()?, s.parse().ok()?)).map(|t| t.and_utc().timestamp() as f64);
    Some(match clock {
        Some(at) => Start::Named { at, time: true },
        None => Start::Named { at, time: false },
    })
}

/// A date, and when there is one a time, in the name of a file or its folder: 2026-12-12_09-30-00, 20261212_093000,
/// 20261212093000, 2026-12-12/09_30_00, or a date alone.
pub fn name_start(name: &str) -> Option<Start> {
    let runs: Vec<&str> = name.split(|c: char| !c.is_ascii_digit()).filter(|r| !r.is_empty()).collect();
    for (i, r) in runs.iter().copied().enumerate() {
        let nth = |k: usize| runs.get(i + k).copied().unwrap_or("");
        let found = match r.len() {
            14 => named(&r[0..4], &r[4..6], &r[6..8], Some((&r[8..10], &r[10..12], &r[12..14]))),
            8 => {
                let t = nth(1);
                named(&r[0..4], &r[4..6], &r[6..8], (t.len() == 6).then(|| (&t[0..2], &t[2..4], &t[4..6])))
            }
            4 if nth(1).len() == 2 && nth(2).len() == 2 => {
                let time = (nth(3).len() == 2 && nth(4).len() == 2 && nth(5).len() == 2).then(|| (nth(3), nth(4), nth(5)));
                named(r, nth(1), nth(2), time)
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// When a flight began by its name alone, whatever its GPS says.
pub fn by_name(f: &File) -> Option<Start> {
    match name_start(f.name.rsplit(['/', '\\']).next().unwrap_or(&f.name)) {
        own @ Some(Start::Named { time: true, .. }) => own,
        own => name_start(&f.name).or(own),
    }
}

/// When a flight began: by its GPS, else by its name. A date and time in the name of the file itself go before what its folder
/// adds: "20261223/2026-12-24_09-30-00.ulg" is of the 24th.
pub fn start_of(f: &File) -> Option<Start> {
    f.utc.map(Start::Utc).or_else(|| by_name(f))
}

fn day_of(x: f64) -> f64 {
    (x / 86_400.).floor()
}

/// Whether `a` began before `b`. None when that is not known: two GPS times that are equal, a time of the day against a date
/// alone on the same day, or a time from a GPS against one from a name (the name has no time zone).
pub fn before(a: Start, b: Start) -> Option<bool> {
    match (a, b) {
        (Start::Utc(x), Start::Utc(y)) | (Start::Named { at: x, time: true }, Start::Named { at: y, time: true }) => (x != y).then(|| x < y),
        (Start::Named { at: x, .. }, Start::Named { at: y, .. }) => {
            let (p, q) = (day_of(x), day_of(y));
            (p != q).then(|| p < q)
        }
        _ => None,
    }
}

fn seconds_between(a: Start, b: Start) -> f64 {
    let date_alone = |s: Start| matches!(s, Start::Named { time: false, .. });
    if date_alone(a) || date_alone(b) { (day_of(b.key()) - day_of(a.key())) * 86_400. } else { b.key() - a.key() }
}

fn ago(secs: f64) -> String {
    let n = |x: f64, one: &str| {
        let n = x.round() as i64;
        if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
    };
    if secs < 60. {
        "under a minute".into()
    } else if secs < 3_600. {
        n(secs / 60., "minute")
    } else if secs < 2. * 86_400. {
        n(secs / 3_600., "hour")
    } else {
        n(secs / 86_400., "day")
    }
}

/// One setting that is not the same in the two logs. None: it is not in that log.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub name: String,
    pub was: Option<f64>,
    pub now: Option<f64>,
}

const MISSING: &str = "not in that log";

fn value_text(v: Option<f64>) -> String {
    v.map_or(MISSING.into(), params::shown)
}

impl Change {
    pub fn was_text(&self) -> String {
        value_text(self.was)
    }

    pub fn now_text(&self) -> String {
        value_text(self.now)
    }
}

/// A setting that changed while a flight ran, as the log records it.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub flight: String,
    pub at: f64,
    pub name: String,
    pub from: f64,
    pub to: f64,
}

/// One limit of this flight, with the answer of the good flight to the same limit.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitRow {
    pub limit: String,
    pub was: String,
    pub was_answer: String,
    pub now: String,
    pub now_answer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Since {
    pub picked: usize,
    pub flight: String,
    pub good: Option<usize>,
    pub good_flight: Option<String>,
    /// This flight passed everything itself, so there is nothing to explain.
    pub itself_good: bool,
    /// The one plain sentence at the top.
    pub sentence: String,
    /// When the good flight is from the folder of an earlier day: which one, and against which limits it was checked.
    pub from: Option<String>,
    /// How the order in time was known.
    pub ordered_by: String,
    pub limits: Vec<LimitRow>,
    /// Flights of this aircraft between the good one and this one, that did not pass everything, each with its reason.
    pub between: Vec<String>,
    /// What the logbook of the vehicle has from the day of the good flight to the day of this one: the date and what was done.
    pub work: Vec<(String, String)>,
    /// What has to be said beside it, or why there is nothing.
    pub work_note: Option<String>,
    /// Was and now, when they differ.
    pub firmware: Option<(String, String)>,
    pub hardware: Option<(String, String)>,
    /// Settings that differ, in both logs, except the groups below. The log cannot say who changed them, or whether a new firmware did.
    pub settings: Vec<Change>,
    /// Written by the vehicle itself.
    pub counted: Vec<Change>,
    /// Sensor calibration values: one line with the count, and the list behind it.
    pub calibrated: Vec<Change>,
    /// In one log only.
    pub only_in_one: Vec<Change>,
    /// What can be said of why they are in one log only. Never which.
    pub only_note: Option<String>,
    /// Said once beside the settings that differ, when the firmware differs too: a value may have come with it.
    pub firmware_note: Option<String>,
    /// What the drone's own flight counter says about flights that are not in the folder.
    pub counter: Option<String>,
    pub changed_in_flight: Vec<Moved>,
    /// "All 812 settings are the same.", said only when firmware, hardware and settings were all there and all equal.
    pub same: Option<String>,
    /// Why the settings may not be complete.
    pub incomplete: Option<String>,
    /// What could not be compared, and every flight that was left out, each with its reason.
    pub not_compared: Vec<String>,
}

fn verdicts_of(d: &Day, i: usize) -> Vec<&Verdict> {
    d.verdicts.iter().filter(|v| v.file == Some(i)).collect()
}

fn limit_set(d: &Day, i: usize) -> BTreeSet<usize> {
    verdicts_of(d, i).iter().map(|v| v.limit).collect()
}

fn all_held(d: &Day, i: usize) -> bool {
    let v = verdicts_of(d, i);
    !v.is_empty() && v.iter().all(|v| v.answer == Answer::Held)
}

/// "2.ulg passed all 3 limits". A limit that no log has a signal for was not checked on this flight, and the words say so.
fn passed(d: &Day, i: usize) -> String {
    // In days that are joined for a comparison, a flight of the earlier day may have an answer of its own to such a limit.
    let own = limit_set(d, i);
    let more = if crate::day_rows::nowhere(d, i).iter().all(|k| own.contains(&d.verdicts[*k].limit)) { "" } else { " that could be checked" };
    format!("{} passed all {}{more}", d.files[i].name, plural(own.len(), "limit", "limits"))
}

/// What is said of a flight that passed everything itself. A failsafe that no limit asked about is something to explain.
fn good_itself(d: &Day, i: usize) -> String {
    match crate::day_rows::in_it(&d.files[i]) {
        None => format!("{}, so there is nothing to explain.", passed(d, i)),
        Some(found) => format!("{}, but Pilot found {found}.", passed(d, i)),
    }
}

fn is_counted(name: &str) -> bool {
    COUNTED.contains(&name) || name.starts_with(COUNTED_PREFIX)
}

/// A value that PX4 itself writes: not a STAT_ of ArduPilot.
pub fn px4_writes(name: &str) -> bool {
    COUNTED.contains(&name)
}

/// A value of a sensor calibration, PX4's CAL_* and ArduPilot's compass, accelerometer and gyro offsets, scales and diagonals,
/// and the zero of the airspeed sensor (PX4 v1.14.0 sensor_params.c, ArduPilot Copter-4.5 AP_Airspeed.cpp, opened 2026-12-24).
pub(crate) fn is_calibration(n: &str) -> bool {
    n.starts_with("CAL_")
        || ["SENS_BOARD_X_OFF", "SENS_BOARD_Y_OFF", "SENS_BOARD_Z_OFF", "SENS_DPRES_OFF", "ARSPD_OFFSET", "ARSPD2_OFFSET"].contains(&n)
        || ["COMPASS_OFS", "COMPASS_DIA", "COMPASS_ODI"].iter().any(|p| n.starts_with(p))
        || n.starts_with("INS_ACC") && (n.contains("OFFS") || n.contains("SCAL"))
        || n.starts_with("INS_GYR") && n.contains("OFFS")
}

fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn plural(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// The two settings are the same for the vehicle: a whole number exactly, anything else as a single float keeps it.
fn same_setting(a: &File, b: &File, name: &str, x: f64, y: f64) -> bool {
    if a.whole.contains(name) || b.whole.contains(name) { x == y } else { params::same(x, y) }
}

/// What differs between the settings of two logs, and how many are the same.
#[derive(Default)]
struct Groups {
    shown: Vec<Change>,
    counted: Vec<Change>,
    calibrated: Vec<Change>,
    only: Vec<Change>,
    same: usize,
}

fn compare_settings(a: &File, b: &File) -> Groups {
    let names: BTreeSet<&String> = a.params.keys().chain(b.params.keys()).collect();
    let mut g = Groups::default();
    for n in names {
        let (x, y) = (a.params.get(n).copied(), b.params.get(n).copied());
        if let (Some(p), Some(q)) = (x, y) {
            if same_setting(a, b, n, p, q) {
                g.same += 1;
                continue;
            }
        }
        let c = Change { name: n.clone(), was: x, now: y };
        if is_counted(n) { g.counted.push(c) } else if is_calibration(n) { g.calibrated.push(c) } else if x.is_none() || y.is_none() { g.only.push(c) } else { g.shown.push(c) }
    }
    g
}

/// What the drone's own flight counter says: flights between the two logs that are not in the folder. Nothing when either log has
/// no counter, when it does not go forward by more than one, or when the folder holds as many as the counter says.
fn counter_note(d: &Day, good: usize, picked: usize, gstart: Start, pstart: Start) -> Option<String> {
    let (a, b) = (d.files[good].params.get(FLIGHT_COUNTER)?, d.files[picked].params.get(FLIGHT_COUNTER)?);
    let gap = b - a;
    if !(gap > 1. && a.is_finite() && b.is_finite() && a.fract() == 0. && b.fract() == 0.) {
        return None;
    }
    let between = d.files.iter().enumerate().filter(|(j, f)| {
        *j != good && *j != picked && f.refused.is_none() && d.copy_of(*j).is_none() && match (&f.aircraft, &d.files[picked].aircraft) { (Some(x), Some(y)) => x == y, _ => true }
            && start_of(f).is_some_and(|s| before(gstart, s) == Some(true) && before(s, pstart) == Some(true))
    }).count();
    let n = gap as i64 - 1 - between as i64;
    (n > 0).then(|| if n == 1 { "The drone's own counter says 1 flight between these two is not in this folder.".to_string() } else { format!("The drone's own counter says {n} flights between these two are not in this folder.") })
}

fn known_software(s: &str) -> bool {
    s.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

/// Two builds as they are shown: the first 10 characters, or all of them when those are the same.
fn builds<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    let short = |s: &'a str| s.char_indices().nth(10).map_or(s, |(i, _)| &s[..i]);
    if short(a) == short(b) { (a, b) } else { (short(a), short(b)) }
}

fn shown_found(found: &str) -> String {
    if found.is_empty() { "no value".into() } else { found.into() }
}

/// What changed since the last good flight before flight `picked`. All of the work is here, and none in the drawing.
pub fn since(d: &Day, picked: usize) -> Since {
    let p = &d.files[picked];
    let me = start_of(p);
    let mut out = Since {
        picked,
        flight: p.name.clone(),
        good: None,
        good_flight: None,
        itself_good: p.refused.is_none() && p.skipped.is_empty() && all_held(d, picked),
        sentence: String::new(),
        from: None,
        ordered_by: String::new(),
        limits: vec![],
        between: vec![],
        work: vec![],
        work_note: None,
        firmware: None,
        hardware: None,
        settings: vec![],
        counted: vec![],
        calibrated: vec![],
        only_in_one: vec![],
        only_note: None,
        counter: None,
        changed_in_flight: vec![],
        same: None,
        incomplete: None,
        firmware_note: None,
        not_compared: vec![],
    };
    // A flight can be good on every limit while topics of it were not read. That is said of the two flights that are compared.
    let unread_topics = |f: &File| f.undecoded.as_ref().map(|s| format!("{}: {s}", f.name));
    out.not_compared.extend(unread_topics(p));
    let (mut another, mut best): (usize, Option<(usize, Start)>) = (0, None);
    // Each reason with the beginning of its flight, when that is known.
    let (mut unordered, mut reasons): (Vec<String>, Vec<(Option<Start>, String)>) = (vec![], vec![]);
    for (j, f) in d.files.iter().enumerate().filter(|(j, _)| *j != picked) {
        if let (Some(a), Some(b)) = (&f.aircraft, &p.aircraft) {
            if a != b {
                another += 1;
                continue;
            }
        }
        if let Some(e) = &f.refused {
            // A flight that is known to be later is no reason for anything.
            if start_of(f).zip(me).and_then(|(a, b)| before(a, b)) != Some(false) {
                out.not_compared.push(format!("{}: could not be read: {e}.", f.name));
            }
            continue;
        }
        if let Some(k) = d.copy_of(j) {
            reasons.push((None, format!("{}: the same file as {}, so it is one flight.", f.name, d.files[k].name)));
            continue;
        }
        if d.copy_of(picked) == Some(j) {
            reasons.push((None, format!("{}: the same file as this flight.", f.name)));
            continue;
        }
        let start = match (start_of(f), me) {
            (Some(a), Some(b)) => match before(a, b) {
                Some(true) => a,
                // A later flight is no reason for anything.
                Some(false) => continue,
                None => {
                    unordered.push(f.name.clone());
                    continue;
                }
            },
            _ => {
                unordered.push(f.name.clone());
                continue;
            }
        };
        let v = verdicts_of(d, j);
        if !f.skipped.is_empty() {
            reasons.push((Some(start), format!("{}: a part of the log was not read ({}), so it cannot be called good.", f.name, f.skipped.join("; "))));
        } else if v.is_empty() {
            reasons.push((Some(start), format!("{}: no limit was checked on it.", f.name)));
        } else if let Some(c) = v.iter().find(|v| v.answer == Answer::Crossed) {
            reasons.push((Some(start), format!("{}: failed {}.", f.name, day_out::limit(d, c.limit))));
        } else if let Some(n) = v.iter().find(|v| matches!(v.answer, Answer::NotChecked(_))) {
            reasons.push((Some(start), format!("{}: no limit failed, but {} is Not checked: {}", f.name, day_out::limit(d, n.limit), n.answer.why())));
        } else if best.is_none_or(|(_, s)| s.key() <= start.key()) {
            best = Some((j, start));
        }
    }
    if another > 0 {
        out.not_compared.push(format!("{} of another aircraft {} not used.", plural(another, "flight", "flights"), if another == 1 { "was" } else { "were" }));
    }
    out.not_compared.extend(unordered.iter().map(|n| format!("{n}: {ORDER_UNKNOWN}")));
    let Some((g, gstart)) = best else {
        out.not_compared.extend(reasons.into_iter().map(|r| r.1));
        out.sentence = if out.itself_good {
            format!("{} No earlier good flight was found for comparison.", good_itself(d, picked))
        } else {
            format!("No good flight before {} was found.", p.name)
        };
        out.changed_in_flight = moved(&[p]);
        return out;
    };
    let (gf, mine) = (&d.files[g], p);
    out.not_compared.extend(unread_topics(gf));
    let mut between: Vec<(f64, String)> = reasons.into_iter().filter_map(|(s, why)| s.filter(|s| before(gstart, *s) == Some(true)).map(|s| (s.key(), why))).collect();
    between.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.between = between.into_iter().map(|b| b.1).collect();
    (out.work, out.work_note) = work(d, gstart, me.unwrap_or(gstart), &mut out.not_compared);
    out.good = Some(g);
    out.good_flight = Some(gf.name.clone());
    out.ordered_by = match me {
        Some(Start::Utc(_)) => "Order of the flights: by the GPS time in the logs.".into(),
        Some(Start::Named { time: true, .. }) => "Order of the flights: by the date and time in the file names.".into(),
        Some(Start::Named { time: false, .. }) => "Order of the flights: by the date in the file names. Days only.".into(),
        None => String::new(),
    };
    if gf.aircraft.is_none() || mine.aircraft.is_none() {
        out.not_compared.push(format!("The logs do not say whether {} was the same aircraft. It is used all the same.", gf.name));
    }
    // The limits of this flight beside those of the good one.
    let all = day_out::verdicts(d);
    for (k, v) in d.verdicts.iter().enumerate().filter(|(_, v)| v.file == Some(picked)) {
        let twin = d.verdicts.iter().enumerate().find(|(j, w)| w.file == Some(g) && w.limit == v.limit && all[*j].place[1] == all[k].place[1]).map(|(j, _)| j);
        out.limits.push(LimitRow {
            limit: day_out::limit(d, v.limit),
            was: twin.map_or("no value".into(), |j| shown_found(&all[j].found)),
            was_answer: twin.map_or("Not checked".into(), |j| all[j].answer.word().into()),
            now: shown_found(&all[k].found),
            now_answer: v.answer.word().into(),
        });
    }
    let (theirs, ours) = (limit_set(d, g), limit_set(d, picked));
    let text = |set: Vec<&usize>| set.into_iter().map(|k| day_out::limit(d, *k)).collect::<Vec<_>>().join("; ");
    let never: Vec<&usize> = ours.difference(&theirs).collect();
    if !never.is_empty() {
        out.not_compared.push(format!("{} was never checked on: {}. Those limits are not compared.", gf.name, text(never)));
    }
    let only: Vec<&usize> = theirs.difference(&ours).collect();
    if !only.is_empty() {
        out.not_compared.push(format!("{} was checked on limits that this flight never had: {}.", gf.name, text(only)));
    }
    // Firmware and hardware.
    let mut both_same = true;
    for (what, was, now, known) in [("firmware", &gf.software, &mine.software, known_software as fn(&str) -> bool), ("hardware", &gf.hardware, &mine.hardware, (|s: &str| !s.is_empty()) as fn(&str) -> bool)] {
        if known(was) && known(now) {
            if was != now {
                let pair = Some((was.clone(), now.clone()));
                if what == "firmware" { out.firmware = pair } else { out.hardware = pair }
                both_same = false;
            } else if what == "firmware" {
                // One version can be built many times, from code that is not the same.
                match (&gf.build, &mine.build) {
                    (Some(a), Some(b)) if a == b => {}
                    (Some(a), Some(b)) => {
                        let (x, y) = builds(a, b);
                        out.firmware = Some((format!("{was}, build {x}"), format!("{now}, build {y}")));
                        both_same = false;
                    }
                    // The software line of ArduPilot has the build in it.
                    _ if !was.starts_with("PX4") => {}
                    (a, b) => {
                        both_same = false;
                        for (f, _) in [(gf, a), (mine, b)].into_iter().filter(|(_, v)| v.is_none()) {
                            out.not_compared.push(format!("The log of {} does not say which build of the firmware it is, so only the version was compared.", f.name));
                        }
                    }
                }
            }
        } else {
            both_same = false;
            for (f, v) in [(gf, was), (mine, now)].into_iter().filter(|(_, v)| !known(v)) {
                out.not_compared.push(format!("The {what} is not in the log of {}{}, so it was not compared.", f.name, if v.is_empty() { "" } else { " with a version" }));
            }
        }
    }
    // Settings.
    let have = |f: &File| !f.params.is_empty();
    let settings_there = have(gf) && have(mine);
    for f in [gf, mine].into_iter().filter(|f| !have(f)) {
        out.not_compared.push(format!("The log of {} holds no settings, so its settings were not compared.", f.name));
    }
    let mut flaws = vec![];
    for f in [gf, mine] {
        if f.cut.is_some() {
            flaws.push(format!("the log of {} may be cut", f.name));
        }
        if !f.skipped.is_empty() {
            flaws.push(format!("a part of the log of {} was not read", f.name));
        }
    }
    if !flaws.is_empty() {
        out.incomplete = Some(format!("{}, so the settings may not be complete.", upper(&flaws.join(", and "))));
    }
    let mut n_same = 0;
    if settings_there {
        let grp = compare_settings(gf, mine);
        (out.settings, out.counted, out.calibrated, out.only_in_one, n_same) = (grp.shown, grp.counted, grp.calibrated, grp.only, grp.same);
        out.counter = me.and_then(|m| counter_note(d, g, picked, gstart, m));
    }
    if out.firmware.is_some() && !out.settings.is_empty() {
        out.firmware_note = Some(FIRMWARE_NOTE.into());
    }
    if !out.only_in_one.is_empty() {
        out.only_note = Some(if out.firmware.is_some() { "These came or went with the firmware, or were not logged.".into() } else { "These are in one log only. They may not have been logged in the other.".into() });
    }
    if settings_there && out.settings.is_empty() && out.counted.is_empty() && out.calibrated.is_empty() && out.only_in_one.is_empty() && out.incomplete.is_none() && both_same {
        out.same = Some(format!("All {n_same} settings are the same."));
    }
    out.changed_in_flight = moved(&[gf, mine]);
    // The sentence.
    let mut items: Vec<(String, bool)> = vec![];
    if !out.settings.is_empty() {
        let n = out.settings.len();
        items.push((plural(n, "setting", "settings"), n != 1));
    }
    if out.firmware.is_some() {
        items.push(("the firmware".into(), false));
    }
    if out.hardware.is_some() {
        items.push(("the hardware".into(), false));
    }
    let (nc, ncal, nonly) = (out.counted.len(), out.calibrated.len(), out.only_in_one.len());
    let others = !out.counted.is_empty() || !out.calibrated.is_empty() || !out.only_in_one.is_empty();
    let mut diff = if !items.is_empty() {
        let words: Vec<&str> = items.iter().map(|i| i.0.as_str()).collect();
        let list = match words.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => words.join(""),
        };
        format!("{} {} different.", upper(&list), if items.len() > 1 || items[0].1 { "are" } else { "is" })
    } else if out.same.is_some() {
        format!("Nothing is different. The firmware and the hardware are the same. All {n_same} settings are the same.")
    } else if !settings_there {
        "The settings could not be compared.".into()
    } else if others {
        "No other setting is different.".into()
    } else {
        "No difference was found in what could be read, but not everything could be compared.".into()
    };
    if others {
        let value = |n: usize| plural(n, "value", "values");
        if nc > 0 {
            diff += &if items.is_empty() { format!(" {} the vehicle writes itself {}.", value(nc), if nc == 1 { "is" } else { "are" }) } else { format!(" {} the vehicle writes itself {} different.", value(nc), if nc == 1 { "is" } else { "are" }) };
        }
        if ncal > 0 {
            diff += &format!(" {} of the sensor calibration {} different.", value(ncal), if ncal == 1 { "is" } else { "are" });
        }
        if nonly > 0 {
            diff += &format!(" {} {} in one log only.", plural(nonly, "setting", "settings"), if nonly == 1 { "is" } else { "are" });
        }
    }
    if out.incomplete.is_some() {
        diff += " The settings may not be complete.";
    }
    let before_now = ago(seconds_between(gstart, me.unwrap_or(gstart)));
    let since_then = match out.between.len() {
        0 => String::new(),
        n => format!(" {} between them did not pass everything.", plural(n, "flight", "flights")),
    };
    if !out.work.is_empty() {
        diff += &format!(" The logbook has {} from that time.", plural(out.work.len(), "entry", "entries"));
    }
    // It passed its limits, so it is the good one, and what Pilot found in it is never left out.
    let also = crate::day_rows::in_it(gf).map_or(String::new(), |found| format!(" Pilot also found {found}."));
    let good_says = format!("{}, {before_now} before.{also}{since_then}", passed(d, g));
    out.sentence = if out.itself_good {
        format!("{} For comparison, {good_says} {diff}", good_itself(d, picked))
    } else {
        format!("{good_says} {diff}")
    };
    out
}

/// What the logbook has from the day of the good flight to the day of this one. It has days and no times, in the time zone of the
/// person who wrote it, so what stands on the edge may be from before the one or after the other, and that is said.
fn work(d: &Day, good: Start, now: Start, open: &mut Vec<String>) -> (Vec<(String, String)>, Option<String>) {
    let book = match &d.book {
        None => return (vec![], Some("There is no logbook (vehicle.toml) in this folder, so work on the vehicle is not known.".into())),
        Some(Err(e)) => {
            open.push(format!("The logbook was not used: vehicle.toml, {e}."));
            return (vec![], None);
        }
        Some(Ok(b)) => b,
    };
    // The day that a GPS time was on the clock of a person: up to 12 hours behind UTC and 14 ahead of it. A name has its own day.
    let on = |s: Start, zone: f64| day_of(match s { Start::Utc(x) => x + zone * 3_600., Start::Named { at, .. } => at }) as i64;
    let (from, to) = (on(good, -12.), on(now, 14.));
    let mut rows: Vec<(i64, String)> = vec![];
    for w in &book.did {
        match crate::vehicle::find_day(&w.when) {
            Some(day) => rows.push((day, w.what.clone())),
            None => open.push(format!("The logbook entry \"{}\" has no date that can be read.", w.what)),
        }
    }
    rows.extend(book.parts.iter().filter_map(|p| Some((crate::vehicle::find_day(&p.since)?, format!("{}: new, or its hours count from here", p.name)))));
    rows.retain(|r| (from..=to).contains(&r.0));
    rows.sort_by_key(|r| r.0);
    let craft: BTreeSet<&str> = d.files.iter().filter_map(|f| f.aircraft.as_deref()).collect();
    let whose = if craft.len() > 1 { format!(" The folder has flights of {} aircraft, and the logbook does not say which one it is about.", craft.len()) } else { String::new() };
    let date = crate::vehicle::date;
    let note = if rows.is_empty() {
        format!("The logbook has no entry from {} to {}. Work that was not written down is not known.{whose}", date(from), date(to))
    } else {
        format!("The logbook has days and no times: an entry on the day of a flight, or the day beside it, may be from before or after it.{whose}")
    };
    (rows.into_iter().map(|(day, what)| (date(day), what)).collect(), Some(note))
}

fn moved(files: &[&File]) -> Vec<Moved> {
    files.iter().flat_map(|f| f.changed.iter().map(|c| Moved { flight: f.name.clone(), at: c.t, name: c.name.clone(), from: c.from, to: c.to })).collect()
}

/// The flight that `--since` names: by its name with its folder, or by its name alone when only one has it.
pub fn resolve(d: &Day, name: &str) -> Result<usize, String> {
    // On Windows people type "a\flight.ulg", and the names here have a "/".
    let name = quarter_report::place::shown(std::path::Path::new(name.trim()));
    let name = name.as_str();
    if name.is_empty() {
        return Err("--since needs the name of a flight".into());
    }
    let i = match d.files.iter().position(|f| f.name == name) {
        Some(i) => i,
        None => {
            let found: Vec<usize> = (0..d.files.len()).filter(|i| d.files[*i].name.rsplit(['/', '\\']).next() == Some(name)).collect();
            match found.as_slice() {
                [] => return Err(format!("no flight called {name} in this folder")),
                [i] => *i,
                more => return Err(format!("more than one flight is called {name}: {}. Give its name with its folder", more.iter().map(|i| d.files[*i].name.as_str()).collect::<Vec<_>>().join(", "))),
            }
        }
    };
    match &d.files[i].refused {
        Some(e) => Err(format!("{} was not read: {e}", d.files[i].name)),
        None => Ok(i),
    }
}

fn change_line(c: &Change) -> String {
    format!("  {}  {}  {}", c.name, c.was_text(), c.now_text())
}

/// The page for a terminal.
pub fn words(s: &Since) -> String {
    let mut out = format!("{}\n", s.sentence);
    if let Some(f) = &s.from {
        out += &format!("{f}\n");
    }
    if !s.ordered_by.is_empty() {
        out += &format!("{}\n", s.ordered_by);
    }
    if !s.limits.is_empty() {
        out += "\nLimits of this flight, with the good flight beside:\n";
        for r in &s.limits {
            out += &format!("  {}  {} {}  {} {}\n", r.limit, r.was, r.was_answer, r.now, r.now_answer);
        }
    }
    if !s.between.is_empty() {
        out += "\nFlights between the two that did not pass everything:\n";
        s.between.iter().for_each(|l| out += &format!("  {l}\n"));
    }
    if !s.work.is_empty() {
        out += "\nLogbook of the vehicle:\n";
        s.work.iter().for_each(|(day, what)| out += &format!("  {day}  {what}\n"));
    }
    if let Some(n) = &s.work_note {
        out += &if s.work.is_empty() { format!("\n{n}\n") } else { format!("  {n}\n") };
    }
    let pairs = [("Firmware", &s.firmware), ("Hardware", &s.hardware)];
    if pairs.iter().any(|p| p.1.is_some()) {
        out += "\nFirmware and hardware, was and now:\n";
        for (n, p) in pairs {
            if let Some((was, now)) = p {
                out += &format!("  {n}  {was}  {now}\n");
            }
        }
    }
    if !s.settings.is_empty() {
        out += "\nSettings that differ, was and now:\n";
        if let Some(n) = &s.firmware_note {
            out += &format!("  {n}\n");
        }
        s.settings.iter().for_each(|c| out += &(change_line(c) + "\n"));
    }
    if !s.calibrated.is_empty() {
        out += &format!("\nSensor calibration, different: {}. Was and now:\n", plural(s.calibrated.len(), "value", "values"));
        s.calibrated.iter().for_each(|c| out += &(change_line(c) + "\n"));
    }
    if !s.only_in_one.is_empty() {
        out += &format!("\nOnly in one log: {}. {}\n", plural(s.only_in_one.len(), "setting", "settings"), s.only_note.clone().unwrap_or_default());
        s.only_in_one.iter().for_each(|c| out += &(change_line(c) + "\n"));
    }
    if !s.counted.is_empty() {
        out += "\nWritten by the vehicle itself, was and now:\n";
        if s.counted.iter().any(|c| px4_writes(&c.name)) {
            out += "  PX4 writes these itself.\n";
        }
        s.counted.iter().for_each(|c| out += &(change_line(c) + "\n"));
    }
    if let Some(c) = &s.counter {
        out += &format!("\n{c}\n");
    }
    if !s.changed_in_flight.is_empty() {
        out += "\nSettings that changed during a flight:\n";
        for m in &s.changed_in_flight {
            out += &format!("  {}: {} {} to {} at {} s\n", m.flight, m.name, params::shown(m.from), params::shown(m.to), params::shown((m.at * 1e3).round() / 1e3));
        }
    }
    if let Some(w) = &s.incomplete {
        out += &format!("\n{w}\n");
    }
    out += "\nWhat could not be compared:\n";
    if s.not_compared.is_empty() {
        out += "  Nothing was set aside.\n";
    }
    s.not_compared.iter().for_each(|l| out += &format!("  {l}\n"));
    out += &format!("\n{LAST_LINE}\n");
    out
}

pub fn json(s: &Since) -> Value {
    let pair = |p: &Option<(String, String)>| p.as_ref().map(|(was, now)| json!({"was": was, "now": now}));
    let change = |c: &Change| json!({"name": c.name, "was": c.was, "now": c.now});
    json!({
        "flight": s.flight,
        "good_flight": s.good_flight,
        "this_flight_is_good": s.itself_good,
        "sentence": s.sentence,
        "from_an_earlier_folder": s.from,
        "order": s.ordered_by,
        "limits": s.limits.iter().map(|r| json!({"limit": r.limit, "good": r.was, "good_answer": r.was_answer, "this": r.now, "this_answer": r.now_answer})).collect::<Vec<_>>(),
        "between": s.between,
        "logbook": s.work.iter().map(|(day, what)| json!({"day": day, "what": what})).collect::<Vec<_>>(),
        "logbook_note": s.work_note,
        "firmware": pair(&s.firmware),
        "hardware": pair(&s.hardware),
        "settings": s.settings.iter().map(change).collect::<Vec<_>>(),
        "settings_note": s.firmware_note,
        "written_by_the_vehicle": s.counted.iter().map(change).collect::<Vec<_>>(),
        "sensor_calibration": s.calibrated.iter().map(change).collect::<Vec<_>>(),
        "only_in_one_log": s.only_in_one.iter().map(change).collect::<Vec<_>>(),
        "only_in_one_log_note": s.only_note,
        "flights_not_in_the_folder": s.counter,
        "changed_during_a_flight": s.changed_in_flight.iter().map(|m| json!({"flight": m.flight, "at_s": m.at, "name": m.name, "from": m.from, "to": m.to})).collect::<Vec<_>>(),
        "all_the_same": s.same,
        "settings_may_be_incomplete": s.incomplete,
        "not_compared": s.not_compared,
        "last_word": LAST_LINE,
    })
}

fn text(s: impl Into<String>) -> Cell {
    Cell::Text(s.into())
}

/// The same content for the report: at most 40 settings on the page, and all of them in a sheet of the workbook.
pub fn parts(s: &Since) -> Vec<Part> {
    let mut v = vec![Part::Head(format!("Since the last good flight: {}", s.flight)), Part::Text(s.sentence.clone())];
    if !s.ordered_by.is_empty() {
        v.push(Part::Text(s.ordered_by.clone()));
    }
    if !s.limits.is_empty() {
        let head = ["Limit", "Good flight", "Answer of the good flight", "This flight", "Answer of this flight"].map(String::from).to_vec();
        let rows = s.limits.iter().map(|r| vec![text(&r.limit), text(&r.was), text(&r.was_answer), text(&r.now), text(&r.now_answer)]).collect();
        v.push(Part::Table(Table { title: format!("Limits: {}", s.flight), head, rows }));
    }
    if !s.between.is_empty() {
        v.push(Part::Text("Flights between the two that did not pass everything:".into()));
        v.push(Part::List(s.between.clone()));
    }
    if !s.work.is_empty() {
        let head = ["Day", "What was done"].map(String::from).to_vec();
        v.push(Part::Table(Table { title: format!("Logbook of the vehicle: {}", s.flight), head, rows: s.work.iter().map(|(day, what)| vec![text(day), text(what)]).collect() }));
    }
    v.extend(s.work_note.clone().map(Part::Text));
    let rows: Vec<Vec<Cell>> = [("Firmware", &s.firmware), ("Hardware", &s.hardware)].into_iter().filter_map(|(n, p)| p.as_ref().map(|(was, now)| vec![text(n), text(was), text(now)])).collect();
    if !rows.is_empty() {
        v.push(Part::Table(Table { title: format!("Firmware and hardware: {}", s.flight), head: ["", "Good flight", "This flight"].map(String::from).to_vec(), rows }));
    }
    let row = |c: &Change| vec![text(&c.name), text(c.was_text()), text(c.now_text())];
    let head = ["Setting", "Good flight", "This flight"].map(String::from).to_vec();
    if !s.settings.is_empty() {
        v.push(Part::Table(Table { title: format!("Settings that differ: {}", s.flight), head: head.clone(), rows: s.settings.iter().take(MOST).map(row).collect() }));
        v.extend(s.firmware_note.clone().map(Part::Text));
        if s.settings.len() > MOST {
            v.push(Part::Text(format!("And {} more in the workbook.", s.settings.len() - MOST)));
        }
    }
    if !s.calibrated.is_empty() {
        v.push(Part::Table(Table { title: format!("Sensor calibration that differs: {}", s.flight), head: head.clone(), rows: s.calibrated.iter().map(row).collect() }));
    }
    if !s.only_in_one.is_empty() {
        v.push(Part::Table(Table { title: format!("Only in one log: {}", s.flight), head: head.clone(), rows: s.only_in_one.iter().take(MOST).map(row).collect() }));
        v.extend(s.only_note.clone().map(Part::Text));
    }
    if !s.counted.is_empty() {
        v.push(Part::Table(Table { title: format!("Written by the vehicle itself: {}", s.flight), head: head.clone(), rows: s.counted.iter().map(row).collect() }));
    }
    v.extend(s.counter.clone().map(Part::Text));
    if !s.settings.is_empty() || !s.counted.is_empty() || !s.calibrated.is_empty() || !s.only_in_one.is_empty() {
        let mut head = head;
        head.push("Kind".into());
        let rows = s.settings.iter().map(|c| (c, "differs")).chain(s.calibrated.iter().map(|c| (c, "calibration"))).chain(s.only_in_one.iter().map(|c| (c, "in one log only"))).chain(s.counted.iter().map(|c| (c, "written by the vehicle"))).map(|(c, k)| vec![text(&c.name), text(c.was_text()), text(c.now_text()), text(k)]).collect();
        v.push(Part::Sheet(Table { title: format!("Settings since {}", s.flight), head, rows }));
    }
    if !s.changed_in_flight.is_empty() {
        let head = ["Flight", "Setting", "From", "To", "At (s)"].map(String::from).to_vec();
        let rows = s.changed_in_flight.iter().map(|m| vec![text(&m.flight), text(&m.name), text(params::shown(m.from)), text(params::shown(m.to)), text(params::shown((m.at * 1e3).round() / 1e3))]).collect();
        v.push(Part::Table(Table { title: format!("Settings that changed during a flight: {}", s.flight), head, rows }));
    }
    if let Some(w) = &s.incomplete {
        v.push(Part::Text(w.clone()));
    }
    v.push(Part::Text("What could not be compared:".into()));
    v.push(Part::List(if s.not_compared.is_empty() { vec!["Nothing was set aside.".into()] } else { s.not_compared.clone() }));
    v.push(Part::Text(LAST_LINE.into()));
    v
}
