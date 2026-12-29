//! The health of the sensors in a flight, held against limits that somebody wrote: how far the motors bend the compass at full
//! throttle, how often an accelerometer clipped, and how well the estimator believed its sensors. The limits are plain text
//! beside the log, so that Git shows who changed one:
//!
//! ```text
//! # sensors.txt, beside the log
//! Span: 30 s to 90 s                       (the flight; "Span: whole record" when the whole record is the test)
//! Compass change at full throttle <= 30 %
//! Clipping events <= 0
//! Innovation ratio <= 1 for 1 s
//! Leave out: MAG_1                         (a sensor that the autopilot does not use)
//! Tested by: Ana Ruiz | 2026-12-21
//! ```
//!
//! The signals are found by the names that PX4 and ArduPilot give them, every sensor and every core of a kind.
//!
//! The compass is the one that can mislead. A flight that never had full throttle in it does not show what the field does there.
//! A line through what was flown can be carried on to full throttle, and that number is always called extrapolated, with the
//! throttle it came from. It can say FAIL. It never says PASS: the current of a motor grows faster than its throttle, so a line
//! from below tells too little of what comes.
//!
//! Full throttle flown is not enough either. A normal flight log cannot rule out hidden interference: a heading that leans on
//! the compass turns with the field of the motors and hides part of it, and iron under the take-off pad can cancel it. So the
//! compass can FAIL, and it PASSES only with a heading that does not come from the compass and a ground that agrees with the air
//! (`HIDDEN`, `trust`, `heading_of`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::flight::{blind, known};
use crate::log::{FlightLog, Series};
use crate::plane::balance::fmt;
use crate::signoff::{self, Names};
use crate::step::{ROLES, r9};
use crate::vibe::{seconds, split};

pub const FILE: &str = "sensors.txt";

pub const FIRST: &str = "# Sensor health. The signals are found by the names that PX4 and ArduPilot give them.\n# Write the Span of the flight. The compass needs 95 % throttle or more in it: climb hard for a few seconds. From a normal log it can FAIL and not PASS; a PASS needs a heading that does not use the compass (GPS yaw).\n# To skip a sensor that the autopilot does not use, write a line such as: Leave out: MAG_1\nSpan: 30 s to 90 s\nCompass change at full throttle <= 30 %\nClipping events <= 0\nInnovation ratio <= 1 for 1 s\nTested by:\nChecked by:\nApproved by:\n";

/// Throttle from here on is full throttle: a motor at 95 % takes 93 % of its full current, if the current goes with the thrust
/// to the power of 1.5 as momentum theory has it for a hovering rotor.
pub const FULL: f64 = 0.95;
/// A flight that used less of the throttle than this says nothing of full throttle. The error of a line grows by one part in the
/// range when it is carried on to the whole of it: 2.5 times at 40 %, 5 times at the 20 % of a calm hover. And by the same power
/// of 1.5 a line through 0 to 40 % shows 63 % of the change at full throttle, but one through 0 to 20 % only 45 %.
pub const NARROW: f64 = 0.4;
/// A line that explains less than half of how the field varies is not what makes it vary: turns and iron nearby do.
pub const FIT: f64 = 0.5;
/// Fewer samples than this make no line.
const POINTS: usize = 50;
/// A throttle counts as flown when this many samples have it or more: one odd sample is no full throttle.
const EACH: usize = 5;
/// Throttle at or under this is motors off: the baseline of the compass.
const ZERO: f64 = 0.05;

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Compass,
    Clipping,
    Estimator,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub kind: Kind,
    /// In percent, events, or as a plain ratio.
    pub bound: f64,
    /// How many seconds in all a ratio may be over its limit. None when the worst value itself is held against it.
    pub allowed: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub limits: Vec<Limit>,
    /// Topics or signals that are not judged. The page names them.
    pub left_out: Vec<String>,
    /// Seconds on the clock of the log. None for the whole record.
    pub span: Option<(f64, f64)>,
    /// Whether the file said which: "Span: whole record" counts.
    pub spanned: bool,
    pub names: Names,
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let words = [
        (Kind::Compass, "compass change at full throttle"),
        (Kind::Compass, "compass change"),
        (Kind::Clipping, "clipping events"),
        (Kind::Clipping, "clipping"),
        (Kind::Estimator, "innovation test ratio"),
        (Kind::Estimator, "innovation ratio"),
    ];
    let (kind, w) = words.into_iter().find(|(_, w)| line.get(..w.len()).is_some_and(|l| l.eq_ignore_ascii_case(w)))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    Some((|| {
        let v = rest.strip_prefix("<=").ok_or_else(|| format!("\"{rest}\": a limit is written with <= (a most), such as: {w} <= {}", match kind { Kind::Compass => "30 %", Kind::Clipping => "0", Kind::Estimator => "1 for 1 s" }))?.trim();
        let (bound, allowed) = match kind {
            Kind::Compass => (v.strip_suffix('%').and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.).ok_or_else(|| format!("\"{v}\": the change of the compass field is limited in %, and to more than 0, such as 30 %"))?, None),
            Kind::Clipping => (split(v).ok().filter(|(v, u)| *v >= 0. && v.fract() == 0. && ["", "event", "events", "times"].contains(&u.as_str())).ok_or_else(|| format!("\"{v}\": clipping is limited to a whole number of events, such as 0"))?.0, None),
            Kind::Estimator => {
                let (v, time) = v.split_once(" for ").map_or((v, None), |(v, t)| (v, Some(t)));
                let bound = split(v).ok().filter(|(v, u)| *v > 0. && u.is_empty()).ok_or_else(|| format!("\"{v}\": an innovation ratio is limited to a plain number over 0, such as 1"))?.0;
                let time = time.map(seconds).transpose()?;
                if time.is_some_and(|t| t < 0.) {
                    return Err(format!("\"{rest}\": the time over the limit must not be less than 0"));
                }
                (bound, time)
            }
        };
        Ok(Limit { kind, bound, allowed })
    })())
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { limits: vec![], left_out: vec![], span: None, spanned: false, names: signoff::read_as(&ROLES, text) };
    for (i, raw) in text.lines().enumerate() {
        let at = |m: String| format!("line {}: {m}", i + 1);
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.split(" #").next().unwrap_or(line).trim();
        let (key, v) = line.split_once(':').map_or((String::new(), ""), |(k, v)| (k.trim().to_lowercase(), v.trim()));
        if ROLES.iter().any(|r| r.eq_ignore_ascii_case(&key)) {
            continue;
        }
        match key.as_str() {
            "span" => {
                if s.spanned {
                    return Err(at("Span is written twice".into()));
                }
                s.spanned = true;
                if v.eq_ignore_ascii_case("whole record") || v.eq_ignore_ascii_case("whole") {
                    continue;
                }
                let (a, b) = v.split_once(" to ").or_else(|| v.split_once("..")).ok_or_else(|| at("a Span is written as 30 s to 90 s, or whole record".into()))?;
                let unit = split(b).map_err(&at)?.1;
                let a = if split(a).is_ok_and(|x| x.1.is_empty()) { format!("{a}{unit}") } else { a.to_string() };
                let (a, b) = (seconds(&a).map_err(&at)?, seconds(b).map_err(&at)?);
                if a >= b {
                    return Err(at("the span ends before it begins".into()));
                }
                s.span = Some((a, b));
            }
            "leave out" => {
                let names: Vec<String> = v.split(',').map(|n| n.trim().to_string()).collect();
                if names.iter().any(String::is_empty) {
                    return Err(at("Leave out names a sensor of the log, such as: Leave out: MAG_1, XKF4_1".into()));
                }
                s.left_out.extend(names);
            }
            _ => match limit(line) {
                Some(l) => s.limits.push(l.map_err(&at)?),
                None => return Err(at(format!("cannot read \"{line}\". The limits are: Compass change at full throttle, Clipping events, Innovation ratio"))),
            },
        }
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Clipping events <= 0".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// How much the motors bend the compass at full throttle, in percent of the earth's field.
#[derive(Debug, Clone, PartialEq)]
pub struct Compass {
    /// The throttle that was flown, as parts of full.
    pub from: f64,
    pub to: f64,
    pub samples: usize,
    /// How well a straight line fits, R squared: 1 is on the line.
    pub fit: f64,
    /// The field that the motors add at full throttle, as a vector, against the earth's field with the motors off on the
    /// ground. None when full throttle was not flown.
    pub measured: Option<f64>,
    /// The change from no throttle to full throttle by a straight line, carried on to where nothing was flown.
    pub extrapolated: f64,
    /// Whether the earth's field was taken out with the attitude of the vehicle. Without it the difference is in the body frame,
    /// where a turn of the vehicle counts as interference too: the number can FAIL and never PASS.
    pub attitude: bool,
    /// How many motors-off samples on the ground the earth's field is from. 0 when nothing was measured.
    pub ground: usize,
    /// How far the earth's field from the motors-off samples on the ground is from the one the air gives, in percent of it:
    /// the earth's field and the field of the motors fitted together to the samples in the air, with the attitude. Iron under
    /// the take-off pad shows here. None when nothing was measured, or the log has no attitude, or the fit cannot be made.
    pub pad: Option<f64>,
    /// Where the heading came from when it is not from the compass, as `trust` found it in the log. None: it may lean on it.
    pub heading: Option<String>,
    /// Why the number cannot PASS, though it can FAIL. None only when a PASS is allowed.
    pub no_pass: Option<String>,
}

/// Where a number is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    Measured,
    Extrapolated,
}

impl Compass {
    /// The number that a limit is held against. What was measured stands, unless the line, which also has the throttle under
    /// the lowest that was flown, is beyond the limit and the measured part is not: the worse of the two counts.
    pub fn against(&self, limit: f64) -> (f64, Basis) {
        match self.measured {
            Some(m) if m > limit || self.extrapolated <= limit => (m, Basis::Measured),
            _ => (self.extrapolated, Basis::Extrapolated),
        }
    }

    /// "20.0 % extrapolated from 0 to 50 % throttle". The word stands before any comma, so that no headline loses it.
    pub fn words(&self, v: f64, basis: Basis) -> String {
        format!("{} {} from {:.0} to {:.0} % throttle", quarter_report::text(v, "%"), match basis { Basis::Measured => "measured", Basis::Extrapolated => "extrapolated" }, self.from * 100., self.to * 100.)
    }
}

/// Why a number from a normal flight log does not PASS (interim, until a final rule is chosen; see the CHANGELOG). A heading that leans
/// on the compass turns with the field of the motors and hides part of it: a push of 54 % can measure 24 %. Iron under the
/// take-off pad can cancel the push. So the number can FAIL, for the interference is at least that, and never PASS.
pub const HIDDEN: &str = "a flight log cannot rule out hidden interference; fly a compassmot run or log a heading that does not use the compass";

/// The earth's field on the ground and the one the air gives agree within this part of it, or the noise of the ground.
const PAD: f64 = 0.03;

/// Why a number without the attitude does not PASS.
pub const UNTURNED: &str = "the log has no attitude (ATT, or vehicle_attitude), so the earth's field cannot be taken out of the compass: a turn of the vehicle and the field of the motors are one number. It can FAIL and never PASS; log the attitude";

/// One sample of a compass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t: f64,
    /// As a part of full.
    pub throttle: f64,
    /// The field in the body frame: X forward, Y right, Z down.
    pub field: [f64; 3],
    /// On the ground: outside the time in the air, and disarmed when the log records arming.
    pub ground: bool,
    /// From the body to the earth (north, east, down), by the autopilot's estimate. None when the log has no attitude.
    pub turn: Option<[[f64; 3]; 3]>,
}

/// With the motors off, the field of one time may move this much, as a part of the earth's field, and no more.
const SPREAD: f64 = 0.05;
/// Motors-off fields of different times agree within their noise, or within this part of the earth's field.
const AGREE: f64 = 0.01;

fn norm(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The matrix times a vector: from the body to the earth.
fn on(r: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    r.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// The transposed matrix times a vector: from the earth to the body.
fn back(r: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| r[0][j] * v[0] + r[1][j] * v[1] + r[2][j] * v[2])
}

/// The median of each axis.
fn middle(v: &[[f64; 3]]) -> [f64; 3] {
    [0, 1, 2].map(|a| crate::day::median(v.iter().map(|x| x[a]).collect()).unwrap_or(f64::NAN))
}

/// The change of the field at full throttle, from pairs of throttle (0 to 1) and size of the field. The pairs say nothing of the
/// ground, so all of them are taken as in the air: samples at no throttle among them are no motors-off baseline (the motors
/// may still turn, the vehicle points elsewhere), nothing is measured and only a line can be carried on. `Err` when nothing can
/// be told, with the reason.
pub fn compass(pts: &[(f64, f64)]) -> Result<Compass, String> {
    let s: Vec<Sample> = pts.iter().enumerate().map(|(i, p)| Sample { t: i as f64, throttle: p.0, field: [p.1, 0., 0.], ground: false, turn: None }).collect();
    compass_of(&s)
}

/// The change of the field at full throttle, from the samples of a compass in the order of time.
///
/// The method is the one of ArduPilot's compassmot (ardupilot.org, "Compass Motor Calibration (compassmot)"): the field of
/// the motors is an offset on each axis of the compass that grows with throttle or current, and the interference is that
/// offset at full throttle, as a vector, in percent of the earth's field; under 30 % is fine, 30 to 60 % may do, over 60 % is
/// a problem. compassmot holds the vehicle still on the ground. A flight log turns, so the earth's field is taken out of each
/// sample with the attitude: the earth's field is the median, axis by axis, of the motors-off samples on the ground turned
/// into the earth frame, and at each sample in the air it is turned back into the body and taken away. What is left at full
/// throttle is the interference; its median, axis by axis, is the number. A field at right angles to the earth's changes the
/// size of the field little and is seen all the same. Without the attitude the difference is taken in the body frame, and a
/// turn counts as interference: such a number can FAIL and never PASS (`UNTURNED`).
///
/// The motors-off baseline is from the ground only: outside the time in the air and at no throttle, and disarmed where the
/// log records arming. Samples at no throttle in the air are no baseline. When the motors-off samples of different times
/// (before take-off and after landing) disagree by more than their noise, or one time moves by more than 5 % of the field,
/// there is no one baseline and nothing is measured: which of them is the clean one cannot be told.
pub fn compass_of(s: &[Sample]) -> Result<Compass, String> {
    let air: Vec<&Sample> = s.iter().filter(|x| !x.ground).collect();
    let n = s.len();
    if n < POINTS {
        return Err(format!("only {n} samples have a field and a throttle, and {POINTS} are needed"));
    }
    let attitude = s.iter().all(|x| x.turn.is_some());
    // In the earth frame with the attitude, in the body frame without.
    let earth = |x: &Sample| match x.turn {
        Some(r) if attitude => on(&r, x.field),
        _ => x.field,
    };
    // The throttle flown and the line are from every sample, on the ground too: motors off is the low end of the line. Only
    // the baseline of a measured number is from the ground alone.
    let mut th: Vec<f64> = s.iter().map(|p| p.throttle).collect();
    th.sort_by(f64::total_cmp);
    let (from, to) = (r9(th[EACH - 1]), r9(th[n - EACH]));
    // A straight line on each axis against the throttle.
    let k = n as f64;
    let v: Vec<(f64, [f64; 3])> = s.iter().map(|p| (p.throttle, earth(p))).collect();
    let mt = v.iter().map(|p| p.0).sum::<f64>() / k;
    let mb = [0, 1, 2].map(|a| v.iter().map(|p| p.1[a]).sum::<f64>() / k);
    let stt = v.iter().map(|p| (p.0 - mt).powi(2)).sum::<f64>();
    let stb = [0, 1, 2].map(|a| v.iter().map(|p| (p.0 - mt) * (p.1[a] - mb[a])).sum::<f64>());
    let sbb = [0, 1, 2].map(|a| v.iter().map(|p| (p.1[a] - mb[a]).powi(2)).sum::<f64>());
    let all = sbb.iter().sum::<f64>();
    // A field that does not vary at all is on its line.
    let fit = if all <= 1e-18 * k * norm(mb).powi(2) {
        1.
    } else if stt > 0. {
        r9(1. - (0..3).map(|a| sbb[a] - stb[a] * stb[a] / stt).sum::<f64>() / all)
    } else {
        0.
    };
    // Full throttle was flown: the change is measured as compassmot defines it, from motors off on the ground to full.
    if to >= FULL {
        let off: Vec<&Sample> = s.iter().filter(|x| x.ground && x.throttle <= ZERO).collect();
        if off.is_empty() {
            let stray = air.iter().filter(|x| x.throttle <= ZERO).count();
            return Err(if stray > 0 {
                format!("no motors-off samples in this log on the ground; the {stray} at no throttle are airborne, where the motors may still turn and the vehicle points elsewhere, and are no baseline. Log the time on the ground before take-off (ArduPilot: LOG_DISARMED 1), or fly a compassmot run")
            } else {
                "no motors-off samples in this log; fly a compassmot run".into()
            });
        }
        if off.len() < EACH {
            return Err(format!("only {} motors-off samples on the ground, and {EACH} are needed for a baseline. Log more of the time on the ground before take-off (ArduPilot: LOG_DISARMED 1), or fly a compassmot run", off.len()));
        }
        // The times on the ground with the motors off, each its own: an air sample between two ends one.
        let mut runs: Vec<Vec<[f64; 3]>> = vec![];
        let mut open = false;
        for x in s {
            if x.ground && x.throttle <= ZERO {
                if !open {
                    runs.push(vec![]);
                    open = true;
                }
                runs.last_mut().expect("pushed").push(earth(x));
            } else if !x.ground {
                open = false;
            }
        }
        let e = middle(&runs.concat());
        let size = norm(e);
        if !(size > 0.) {
            return Err("the field is not above 0".into());
        }
        let centres: Vec<[f64; 3]> = runs.iter().map(|r| middle(r)).collect();
        // The noise: how far a sample is from the median of its own time, robustly, on each axis.
        let noise = norm([0, 1, 2].map(|a| 1.4826 * crate::day::median(runs.iter().zip(&centres).flat_map(|(r, c)| r.iter().map(move |x| (x[a] - c[a]).abs())).collect()).unwrap_or(0.)));
        let turned = if attitude { "" } else { "; the log has no attitude, so a turn of the vehicle counts as well" };
        if noise > SPREAD * size {
            return Err(format!("with the motors off the compass moves by {:.1} % of the field{turned}, so there is no one baseline. Keep the vehicle still on the ground away from iron before take-off, or fly a compassmot run", noise / size * 100.));
        }
        let apart = centres.iter().flat_map(|a| centres.iter().map(move |b| norm(sub(*a, *b)))).fold(0., f64::max);
        if apart > (4. * noise).max(AGREE * size) {
            return Err(format!("the compass reads differently with motors off at different times: {:.1} % of the field apart{turned}, as when iron was near at one of them or the airframe was magnetised. Which one is clean cannot be told; fly a compassmot run", apart / size * 100.));
        }
        let full: Vec<[f64; 3]> = air
            .iter()
            .filter(|p| p.throttle >= FULL)
            .map(|p| {
                let want = match p.turn {
                    Some(r) if attitude => back(&r, e),
                    _ => e,
                };
                sub(p.field, want)
            })
            .collect();
        if full.len() < EACH {
            return Err("no sample is at full throttle".into());
        }
        let m = r9(norm(middle(&full)) / size * 100.);
        let t0 = crate::day::median(off.iter().map(|x| x.throttle).collect()).unwrap_or(0.);
        let pad = if attitude { away(&air, e).map(|f| r9(norm(sub(f, e)) / size * 100.)) } else { None };
        let no_pass = Some(if attitude { HIDDEN } else { UNTURNED }.to_string());
        return Ok(Compass { from: r9(t0), to, samples: n, fit, measured: Some(m), extrapolated: m, attitude, ground: off.len(), pad, heading: None, no_pass });
    }
    // Full throttle was not flown: a line carried on from what was flown. Only here is a narrow range a problem, and the number
    // can show a FAIL and never a PASS.
    if r9(to - from) < NARROW {
        return Err(format!("only {:.0} to {:.0} % throttle was flown. Under {:.0} % of the throttle is too narrow to say what the field does at full throttle: the flight did not reach full throttle; fly a compassmot run", from * 100., to * 100., NARROW * 100.));
    }
    if fit < FIT {
        return Err(format!("the field does not follow the throttle closely enough to carry a line on to full throttle (R squared {fit:.2}, at least {FIT} is needed), and {:.0} % was the most that was flown", to * 100.));
    }
    // The line as its rise over the whole throttle, in percent of the field with no throttle. When the line turns over before
    // it gets to no throttle (the motors outweigh the earth there), the field at the lowest throttle flown stands for it, and
    // the change is no less than the number.
    let slope = stb.map(|b| b / stt);
    let zero = [0, 1, 2].map(|a| mb[a] - slope[a] * mt);
    let low = [0, 1, 2].map(|a| zero[a] + slope[a] * from);
    let along = |b: &[f64; 3]| (0..3).map(|a| b[a] * mb[a]).sum::<f64>() > 0.;
    let base = [zero, low].into_iter().find(along).ok_or_else(|| "the field is not above 0".to_string())?;
    Ok(Compass { from, to, samples: n, fit, measured: None, extrapolated: r9(norm(slope) / norm(base) * 100.), attitude, ground: 0, pad: None, heading: None, no_pass: Some(HIDDEN.into()) })
}

/// The earth's field as the air gives it, away from the pad: in the earth frame each sample is the earth's field and the field
/// of the motors (a fixed vector in the body, in proportion to the throttle) turned by the attitude, fitted to all of them by
/// least squares. None when they cannot tell the two apart (the throttle did not vary).
fn away(air: &[&Sample], e: [f64; 3]) -> Option<[f64; 3]> {
    let mut a = [[0.; 6]; 6];
    let mut y = [0.; 6];
    for p in air {
        let r = p.turn?;
        let f = on(&r, p.field);
        for ax in 0..3 {
            let mut row = [0.; 6];
            row[ax] = 1.;
            for j in 0..3 {
                row[3 + j] = r[ax][j] * p.throttle;
            }
            // Around the ground's field, so that the numbers stay near 0 in any unit.
            let v = f[ax] - e[ax];
            for i in 0..6 {
                y[i] += row[i] * v;
                for j in 0..6 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
    }
    let x = solve(a, y)?;
    Some([e[0] + x[0], e[1] + x[1], e[2] + x[2]])
}

/// Gaussian elimination with the largest pivot. None when the system is near singular.
fn solve(mut a: [[f64; 6]; 6], mut y: [f64; 6]) -> Option<[f64; 6]> {
    let scale = (0..6).map(|i| a[i][i].abs()).fold(0., f64::max);
    if !(scale > 0.) {
        return None;
    }
    for c in 0..6 {
        let p = (c..6).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs()))?;
        if !(a[p][c].abs() > 1e-9 * scale) {
            return None;
        }
        a.swap(c, p);
        y.swap(c, p);
        for r in c + 1..6 {
            let k = a[r][c] / a[c][c];
            for j in c..6 {
                a[r][j] -= k * a[c][j];
            }
            y[r] -= k * y[c];
        }
    }
    let mut x = [0.; 6];
    for c in (0..6).rev() {
        x[c] = (y[c] - (c + 1..6).map(|j| a[c][j] * x[j]).sum::<f64>()) / a[c][c];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// A PASS is allowed when the heading is not from the compass (`source`, from `heading_of`) and the earth's field on the ground
/// agrees with the one the air gives, away from the pad. Otherwise the reason stays, and the number can FAIL and never PASS.
pub fn trust(mut c: Compass, source: Option<String>) -> Compass {
    let Some(src) = source else { return c };
    if c.measured.is_none() || !c.attitude {
        return c;
    }
    c.no_pass = match c.pad {
        Some(p) if p <= PAD * 100. => None,
        Some(p) => Some(format!("the heading is from {src}, but the earth's field on the ground is {p:.1} % from the airborne one, as when iron is under the take-off pad. Take off from a place away from iron, or fly a compassmot run")),
        None => Some(format!("the heading is from {src}, but the earth's field on the ground could not be compared with the airborne one: the throttle did not vary enough. Fly a compassmot run")),
    };
    c.heading = Some(src);
    c
}

/// Where the log says the heading came from, when not from the compass, through all of the span. ArduPilot: the EKF3 is the one
/// in use (AHRS_EKF_TYPE 3), it takes its yaw from the GPS in every source set (EK3_SRC1_YAW 2, and EK3_SRC2_YAW and
/// EK3_SRC3_YAW neither 1, compass, nor 3, GPS with the compass to fall back on), and a GPS logs a yaw (GPS.Yaw, 0 when it has
/// none) all through the span. PX4: every estimator reports GPS yaw and no magnetometer heading nor 3-D fusion
/// (estimator_status_flags cs_gps_yaw 1, cs_mag_hdg 0, cs_mag_3d 0) all through the span. Only these two firmwares are read: a ROS bag, a CSV or any other log has no PASS. A setting changed in flight (`log.changed`) or an EKF3 source set other than the first (XKFS.SS) ends the ArduPilot PASS. None otherwise.
pub fn heading_of(log: &FlightLog, span: (f64, f64)) -> Option<String> {
    let inside = |n: &str| -> Option<Vec<f64>> {
        let s = log.signals.get(n)?;
        whole(n, s, span).ok()?;
        Some(s.t.iter().zip(&s.v).filter(|(t, _)| **t >= span.0 && **t <= span.1).map(|(_, v)| *v).collect())
    };
    let p = |n: &str| log.params.get(n).copied();
    let set = |n: &str| p(n).is_some_and(|v| v != 1. && v != 3.);
    // `params` holds the values at take-off. Anything set in flight (PARM, tlog) may have moved the yaw onto the compass, and
    // the log does not say for which part of the span: any change of these settings ends the PASS.
    let moved = log.changed.iter().any(|c| matches!(c.name.as_str(), "AHRS_EKF_TYPE" | "EK3_SRC1_YAW" | "EK3_SRC2_YAW" | "EK3_SRC3_YAW"));
    // The EKF3 source set in use (XKFS.SS, 0 is set 1): when it is logged it must be set 1 all through the span.
    let sets = topics(log, "XKFS", &["SS"]);
    let set_one = sets.iter().all(|t| inside(&format!("{t}.SS")).is_some_and(|v| v.iter().all(|x| *x == 0.)));
    if log.stack == "ArduPilot" && !moved && set_one && p("AHRS_EKF_TYPE") == Some(3.) && p("EK3_SRC1_YAW") == Some(2.) && set("EK3_SRC2_YAW") && set("EK3_SRC3_YAW") {
        if let Some(g) = topics(log, "GPS", &["Yaw"]).into_iter().find(|g| inside(&format!("{g}.Yaw")).is_some_and(|v| v.iter().all(|y| *y != 0.))) {
            return Some(format!("GPS yaw ({g}.Yaw), with EK3_SRC1_YAW 2"));
        }
    }
    let each = topics(log, "estimator_status_flags", &["cs_gps_yaw"]);
    let all = |t: &str, f: &str, want: f64| inside(&format!("{t}.{f}")).is_some_and(|v| v.iter().all(|x| *x == want));
    if log.stack == "PX4" && !each.is_empty() && each.iter().all(|t| all(t, "cs_gps_yaw", 1.) && all(t, "cs_mag_hdg", 0.) && all(t, "cs_mag_3d", 0.)) {
        return Some("GPS yaw, by the estimator's own flags (estimator_status_flags: cs_gps_yaw 1, cs_mag_hdg 0, cs_mag_3d 0)".into());
    }
    None
}

/// The attitude at a time, from the body to the earth: ArduPilot's ATT in degrees, or PX4's quaternion. The sample nearest
/// in time, half a second at most from it. None when the log has no attitude.
#[allow(clippy::type_complexity)]
pub(crate) fn attitude(log: &FlightLog) -> Option<Box<dyn Fn(f64) -> Option<[[f64; 3]; 3]> + '_>> {
    let get = |n: &str| log.signals.get(n).filter(|s| !s.v.is_empty());
    if let (Some(r), Some(p), Some(y)) = (get("ATT.Roll"), get("ATT.Pitch"), get("ATT.Yaw")) {
        return Some(Box::new(move |t| {
            let [r, p, y] = [nearest(r, t)?, nearest(p, t)?, nearest(y, t)?].map(f64::to_radians);
            let ((sr, cr), (sp, cp), (sy, cy)) = (r.sin_cos(), p.sin_cos(), y.sin_cos());
            Some([[cp * cy, sr * sp * cy - cr * sy, cr * sp * cy + sr * sy], [cp * sy, sr * sp * sy + cr * cy, cr * sp * sy - sr * cy], [-sp, sr * cp, cr * cp]])
        }));
    }
    let q: Vec<&Series> = (0..4).map(|i| get(&format!("vehicle_attitude.q[{i}]"))).collect::<Option<_>>()?;
    Some(Box::new(move |t| {
        let [w, x, y, z] = [nearest(q[0], t)?, nearest(q[1], t)?, nearest(q[2], t)?, nearest(q[3], t)?];
        let k = (w * w + x * x + y * y + z * z).sqrt();
        if !(k > 0.5) {
            return None;
        }
        let [w, x, y, z] = [w / k, x / k, y / k, z / k];
        Some([[1. - 2. * (y * y + z * z), 2. * (x * y - w * z), 2. * (x * z + w * y)], [2. * (x * y + w * z), 1. - 2. * (x * x + z * z), 2. * (y * z - w * x)], [2. * (x * z - w * y), 2. * (y * z + w * x), 1. - 2. * (x * x + y * y)]])
    }))
}

/// The value of the sample nearest in time, half a second at most away. An angle is not drawn across 360 this way.
fn nearest(s: &Series, t: f64) -> Option<f64> {
    let i = s.t.partition_point(|x| *x < t);
    let best = [i.checked_sub(1), (i < s.t.len()).then_some(i)].into_iter().flatten().min_by(|a, b| (s.t[*a] - t).abs().total_cmp(&(s.t[*b] - t).abs()))?;
    ((s.t[best] - t).abs() <= 0.5).then(|| s.v[best]).filter(|v| v.is_finite())
}

/// Whether it was armed at a time, by the log's own record. None when the log does not record arming. ArduPilot's ARM is a
/// record of a change, so before the first one it was the other way; PX4 records it all along, and before its first record
/// nothing is known, which counts as armed.
#[allow(clippy::type_complexity)]
pub(crate) fn armed(log: &FlightLog) -> Option<Box<dyn Fn(f64) -> bool + '_>> {
    let (n, s) = ["actuator_armed.armed", "vehicle_status.arming_state", "ARM.ArmState"].iter().find_map(|n| log.signals.get(*n).filter(|s| !s.v.is_empty()).map(|s| (*n, s)))?;
    let on = move |v: f64| if n == "vehicle_status.arming_state" { v == 2. } else { v > 0. };
    Some(Box::new(move |t| match s.t.partition_point(|x| *x <= t) {
        0 => n != "ARM.ArmState" || !on(s.v[0]),
        i => on(s.v[i - 1]),
    }))
}

/// The samples of a compass, in the order of time. In the air only those in the span count; on the ground all of the log, for
/// the motors-off baseline is from before take-off or after landing. `air` is None when the log does not say when it flew:
/// then nothing is on the ground. Where the log has the attitude, a sample without one near it is left out.
pub(crate) fn samples(log: &FlightLog, xyz: &[String; 3], thr: &Series, span: Option<(f64, f64)>, air: Option<&[(f64, f64)]>) -> Vec<Sample> {
    let [x, y, z] = xyz.each_ref().map(|n| &log.signals[n]);
    let (Some(a), Some(b)) = (thr.t.first(), thr.t.last()) else { return vec![] };
    let blank = blind(thr, *a, *b);
    let (turn, armed) = (attitude(log), armed(log));
    x.t.iter()
        .zip(&x.v)
        .filter_map(|(t, xv)| {
            let ground = air.is_some_and(|air| !air.iter().any(|s| *t >= s.0 && *t < s.1)) && armed.as_ref().is_none_or(|f| !f(*t));
            if !ground && span.is_some_and(|s| *t < s.0 || *t > s.1) {
                return None;
            }
            let field = [*xv, y.at(*t)?, z.at(*t)?];
            let turn = match &turn {
                Some(f) => Some(f(*t)?),
                None => None,
            };
            Some(Sample { t: *t, throttle: known(thr, &blank, *t)?, field, ground, turn })
        })
        .filter(|p| p.throttle.is_finite() && p.field.iter().all(|v| v.is_finite()))
        .collect()
}

/// The topics of a kind that have one of these fields: "MAG", "MAG_1".
fn topics(log: &FlightLog, kind: &str, fields: &[&str]) -> BTreeSet<String> {
    let nth = |t: &str| t == kind || t.strip_prefix(kind).and_then(|r| r.strip_prefix('_')).is_some_and(|k| k.parse::<u32>().is_ok());
    log.signals.iter().filter(|(_, s)| !s.v.is_empty()).filter_map(|(n, _)| n.split_once('.')).filter(|(t, f)| nth(t) && fields.contains(f)).map(|(t, _)| t.to_string()).collect()
}

/// Every compass of the log: its topic and its three signals.
pub(crate) fn compasses(log: &FlightLog) -> Vec<(String, [String; 3])> {
    [("MAG", ["MagX", "MagY", "MagZ"]), ("vehicle_magnetometer", ["magnetometer_ga[0]", "magnetometer_ga[1]", "magnetometer_ga[2]"])]
        .into_iter()
        .flat_map(|(kind, f)| topics(log, kind, &f[..1]).into_iter().map(move |t| (t.clone(), f.map(|f| format!("{t}.{f}")))))
        .filter(|(_, xyz)| xyz.iter().all(|n| log.signals.get(n).is_some_and(|s| !s.v.is_empty())))
        .collect()
}

/// The throttle as a part of full: the signal it is from, and 0 to 1.
pub(crate) fn throttle(log: &FlightLog) -> Result<(String, Series), String> {
    let (n, s) = ["CTUN.ThO", "vehicle_thrust_setpoint.xyz[2]", "actuator_controls_0.control[3]"].iter().find_map(|n| log.signals.get_key_value(*n).filter(|(_, s)| !s.v.is_empty())).ok_or("no throttle in this log")?;
    let top = s.v.iter().filter(|v| v.is_finite()).fold(0., |a: f64, v| a.max(v.abs()));
    let percent = log.units.get(n).is_some_and(|u| u.trim() == "%");
    // The thrust of PX4 points down, so up is negative. ArduPilot's planes log percent, and a glide at 1 % must not read as
    // full throttle; its old copters logged up to 1000. All of this is from memory, the sources were not opened.
    let k = if percent { 0.01 } else if n.contains("thrust_setpoint") { -1. } else { 1. };
    let copter = log.stack != "ArduPilot" || log.info.get("firmware").is_none_or(|f| f.contains("Copter"));
    if !percent && (!copter || top > 1.05) {
        return Err(format!("the log does not say how much of full throttle {n} is: it goes up to {}", fmt(top)));
    }
    Ok((n.clone(), Series { t: s.t.clone(), v: s.v.iter().map(|v| v * k).collect() }))
}

/// What was seen of one sensor.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    Compass(Compass, String),
    /// How often it clipped, and when first and last.
    Clips(f64, Option<(f64, f64)>),
    /// Time and ratio of each sample.
    Ratio(Vec<(f64, f64)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub kind: Kind,
    /// The topic: "MAG_1", "estimator_status".
    pub sensor: String,
    /// What a ratio is of: "compass". Empty for the others.
    pub of: &'static str,
    pub found: Result<Seen, String>,
}

const RATIOS: [(&str, &str, &str); 12] = [
    ("estimator_status", "mag_test_ratio", "compass"),
    ("estimator_status", "pos_test_ratio", "GPS position"),
    ("estimator_status", "vel_test_ratio", "GPS velocity"),
    ("estimator_status", "hgt_test_ratio", "altitude sensor"),
    ("XKF4", "SM", "compass"),
    ("XKF4", "SP", "GPS position"),
    ("XKF4", "SV", "GPS velocity"),
    ("XKF4", "SH", "altitude sensor"),
    ("NKF4", "SM", "compass"),
    ("NKF4", "SP", "GPS position"),
    ("NKF4", "SV", "GPS velocity"),
    ("NKF4", "SH", "altitude sensor"),
];

/// Whether a signal has a number all the way from one time to the other. Else why not.
fn whole(name: &str, s: &Series, (a, b): (f64, f64)) -> Result<(), String> {
    if s.t.len() != s.v.len() || s.t.windows(2).any(|w| !(w[1] > w[0])) {
        return Err(format!("{name} is damaged: its times do not rise, or it has not one for each value"));
    }
    let (i, j) = (s.t.partition_point(|t| *t < a), s.t.partition_point(|t| *t <= b));
    if j.saturating_sub(i) < 3 {
        return Err(format!("{name} has only {} samples in the span", j.saturating_sub(i)));
    }
    if s.v[i..j].iter().any(|v| !v.is_finite()) {
        return Err(format!("{name} has a value that is not a number"));
    }
    match blind(s, a, b).first() {
        Some(h) => Err(format!("{name} has nothing from {} s to {} s: what it did there is not known", fmt(h.0), fmt(h.1))),
        None => Ok(()),
    }
}

fn one_compass(log: &FlightLog, xyz: &[String; 3], span: (f64, f64)) -> Result<Seen, String> {
    let (name, thr) = throttle(log)?;
    whole(&name, &thr, span)?;
    for n in xyz {
        whole(n, &log.signals[n], span)?;
    }
    let air = crate::flight::air_of(log);
    let c = compass_of(&samples(log, xyz, &thr, Some(span), air.as_deref()))?;
    Ok(Seen::Compass(trust(c, heading_of(log, span)), name))
}

fn clips(log: &FlightLog, names: &[String], span: (f64, f64)) -> Result<Seen, String> {
    let (mut sum, mut when) = (0., None::<(f64, f64)>);
    for n in names {
        let s = &log.signals[n];
        whole(n, s, span)?;
        // It counts on from when it was switched on. What it had at the start of the span happened before it.
        let first = s.t.partition_point(|t| *t <= span.0).saturating_sub(1);
        let last = s.t.partition_point(|t| *t <= span.1);
        for i in first + 1..last {
            let more = if s.v[i] < s.v[i - 1] { s.v[i] } else { s.v[i] - s.v[i - 1] };
            if more > 0. {
                sum += more;
                when = Some(when.map_or((s.t[i], s.t[i]), |w| (w.0.min(s.t[i]), w.1.max(s.t[i]))));
            }
        }
    }
    Ok(Seen::Clips(r9(sum), when))
}

fn ratio(name: &str, s: &Series, span: (f64, f64)) -> Result<Seen, String> {
    whole(name, s, span)?;
    let v: Vec<(f64, f64)> = s.t.iter().zip(&s.v).filter(|(t, _)| **t >= span.0 && **t <= span.1).map(|(t, v)| (*t, *v)).collect();
    if v.iter().all(|x| x.1 == 0.) {
        return Err(format!("{name} is 0 all through, as when the estimator does not use that sensor"));
    }
    Ok(Seen::Ratio(v))
}

/// From when to when the log runs: the rows of a table, also those where every column is blank, and in a log of a vehicle the
/// signals that were written over and over.
pub(crate) fn record(log: &FlightLog) -> (f64, f64) {
    if let Some(rows) = log.span {
        return rows;
    }
    let over = |least: usize| log.signals.values().filter(|s| s.t.len() >= least).fold(None, |a: Option<(f64, f64)>, s| Some(a.map_or((s.t[0], s.t[s.t.len() - 1]), |a| (a.0.min(s.t[0]), a.1.max(s.t[s.t.len() - 1])))));
    over(20).or_else(|| over(1)).unwrap_or((0., 0.))
}

/// Every sensor that a limit of the spec is for, worked out in the log.
pub fn run(spec: &Spec, log: &FlightLog) -> Vec<Done> {
    let span = spec.span.unwrap_or_else(|| record(log));
    // Without a Span, a signal that has every flight in it is judged where it is there.
    let of = |names: &[String]| -> (f64, f64) {
        let signals: Vec<&Series> = names.iter().filter_map(|n| log.signals.get(n)).collect();
        if spec.span.is_some() { span } else { crate::usable::part(log, &signals).unwrap_or(span) }
    };
    let mut out = vec![];
    for kind in [Kind::Compass, Kind::Clipping, Kind::Estimator].into_iter().filter(|k| spec.limits.iter().any(|l| l.kind == *k)) {
        // What a sensor is called in "Leave out": its topic, or its one signal.
        let mut all: Vec<(String, String, &'static str, Box<dyn Fn() -> Result<Seen, String> + '_>)> = vec![];
        let (called, none) = match kind {
            Kind::Compass => {
                for (t, xyz) in compasses(log) {
                    let mut names = xyz.to_vec();
                    names.extend(throttle(log).ok().map(|x| x.0));
                    let span = of(&names);
                    all.push((t.clone(), t, "", Box::new(move || one_compass(log, &xyz, span))));
                }
                ("Compass", "no compass (MAG or vehicle_magnetometer) in this log")
            }
            Kind::Clipping => {
                for (topic, fields) in [("vehicle_imu_status", ["accel_clipping[0]", "accel_clipping[1]", "accel_clipping[2]", "accel_clipping"]), ("VIBE", ["Clip", "Clip0", "Clip1", "Clip2"])] {
                    for t in topics(log, topic, &fields) {
                        let names: Vec<String> = fields.iter().map(|f| format!("{t}.{f}")).filter(|n| log.signals.get(n).is_some_and(|s| !s.v.is_empty())).collect();
                        let span = of(&names);
                        all.push((t.clone(), t, "", Box::new(move || clips(log, &names, span))));
                    }
                }
                ("Accelerometer", "no clipping count (VIBE or vehicle_imu_status) in this log")
            }
            Kind::Estimator => {
                for (topic, field, kind_of) in RATIOS {
                    for t in topics(log, topic, &[field]) {
                        let n = format!("{t}.{field}");
                        let span = of(std::slice::from_ref(&n));
                        all.push((t, n.clone(), kind_of, Box::new(move || ratio(&n, &log.signals[&n], span))));
                    }
                }
                ("Estimator", "no innovation ratios (XKF4, NKF4 or estimator_status) in this log")
            }
        };
        let some = !all.is_empty();
        let left = |n: &str| spec.left_out.iter().any(|o| o.eq_ignore_ascii_case(n));
        let kept: Vec<Done> = all.into_iter().filter(|a| !left(&a.0) && !left(&a.1)).map(|(sensor, _, of, look)| Done { kind, sensor, of, found: look() }).collect();
        if kept.is_empty() {
            // A limit with nothing to hold it against must still stand on the page.
            out.push(Done { kind, sensor: called.into(), of: "", found: Err(if some { "Leave out names every one that the log has".into() } else { none.to_string() }) });
        }
        out.extend(kept);
    }
    out
}

/// The time of the intervals that begin at a sample over the bound.
fn over(v: &[(f64, f64)], bound: f64) -> f64 {
    r9(v.windows(2).filter(|w| w[0].1 > bound).map(|w| w[1].0 - w[0].0).sum())
}

/// A limit held against what was found. Never a PASS for a number that is not there, nor for one that is extrapolated.
pub fn judge(l: &Limit, d: &Done, spanned: bool) -> Verdict {
    let mut v = Verdict { place: vec![d.sensor.clone()], what: String::new(), value: None, found: String::new(), least: None, most: Some(l.bound), unit: String::new(), answer: Answer::Held };
    let of = if d.of.is_empty() { String::new() } else { format!(" of the {}", d.of) };
    (v.what, v.unit) = match (l.kind, l.allowed) {
        (Kind::Compass, _) => ("Compass change at full throttle".into(), "%".into()),
        (Kind::Clipping, _) => ("Clipping events".into(), String::new()),
        (_, None) => (format!("Innovation ratio{of}"), String::new()),
        (_, Some(_)) => (format!("Time with an innovation ratio{of} over {}", fmt(l.bound)), "s".into()),
    };
    v.most = l.allowed.or(v.most);
    let seen = match &d.found {
        Err(why) => {
            v.answer = Answer::NotChecked(why.clone());
            return v;
        }
        Ok(s) => s,
    };
    let mut basis = Basis::Measured;
    let unturned = match seen {
        Seen::Compass(c, _) => c.no_pass.clone(),
        _ => None,
    };
    let value = match seen {
        Seen::Compass(c, _) => {
            let (x, b) = c.against(l.bound);
            basis = b;
            if b == Basis::Extrapolated {
                v.what += " (extrapolated)";
            }
            v.found = c.words(x, b);
            x
        }
        Seen::Clips(n, when) => {
            v.found = fmt(*n) + &when.map_or(String::new(), |w| if w.0 == w.1 { format!(", at {} s", fmt(w.0)) } else { format!(", from {} s to {} s", fmt(w.0), fmt(w.1)) });
            *n
        }
        Seen::Ratio(all) => {
            let worst = all.iter().copied().fold((0., f64::NEG_INFINITY), |a, x| if x.1 > a.1 { x } else { a });
            let (long, shown) = (over(all, l.bound), quarter_report::beside(worst.1, &[l.bound], ""));
            v.found = match l.allowed {
                Some(_) => format!("{}, worst ratio {shown} at {} s", quarter_report::text(long, "s"), fmt(worst.0)),
                None => format!("{shown}, at {} s, over the limit for {}", fmt(worst.0), quarter_report::text(long, "s")),
            };
            if l.allowed.is_some() { long } else { r9(worst.1) }
        }
    };
    v.value = Some(value);
    let beyond = v.most.is_some_and(|m| value > m);
    let ground = "no Span is written, and the time on the ground is another thing: iron nearby bends the compass, a landing clips. Write Span: 30 s to 90 s, or Span: whole record";
    v.answer = match (l.kind, basis, beyond) {
        // On the ground the field is not the one of the flight, so without a Span neither answer is sure.
        (Kind::Compass, ..) if !spanned => Answer::NotChecked(ground.into()),
        (_, _, true) if !spanned => Answer::NotChecked(ground.into()),
        (_, _, true) => Answer::Crossed,
        (_, Basis::Extrapolated, false) => Answer::NotChecked(format!("it is extrapolated: full throttle ({:.0} % or more) was not flown in the span. A line carried on can show a FAIL and never a PASS", FULL * 100.)),
        (Kind::Compass, _, false) if unturned.is_some() => Answer::NotChecked(unturned.unwrap_or_default()),
        _ => Answer::Held,
    };
    v
}

pub fn verdicts(spec: &Spec, done: &[Done]) -> Vec<Verdict> {
    spec.limits.iter().flat_map(|l| done.iter().filter(|d| d.kind == l.kind).map(|d| judge(l, d, spec.spanned))).collect()
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Sensor health".into(),
        head: ["Sensor", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place[0].clone()), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(v.range()), Cell::from(v.margin_text()), Cell::from(result)]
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
        title: format!("{title}: sensor health"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Sensor".into()],
        verdicts: verdicts(spec, done),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It was not tried yet on a real flight with a known compass problem. The compass check takes the earth's field out with the autopilot's own attitude. Where that heading leans on the compass, a field of the motors that turned the heading is partly hidden in it, so from a normal flight log the compass can FAIL and is otherwise Not checked; ArduPilot's compassmot, on the ground, does not depend on that. The decision to fly is for the engineer.".into(),
        how: vec![
            "Compass change at full throttle is the field that the motors add at full throttle, as a vector, in percent of the earth's field, as ArduPilot's compassmot gives its interference. The earth's field is from the motors-off samples on the ground: outside the flight time, at 5 % throttle or less, and disarmed where the log records arming; airborne samples at no throttle are no baseline. Measured: with the attitude (ATT or vehicle_attitude) the earth's field is turned into the body at each sample of 95 % throttle or more and taken away, and the median of what is left, axis by axis, is the interference. Without the attitude the difference is taken in the body frame, where a turn of the vehicle counts as well: such a number can FAIL and never PASS. A normal flight log cannot rule out hidden interference either: when the heading leans on the compass, the field of the motors turns the heading and hides part of itself (a push of 54 % can measure 24 %), and iron under the take-off pad can cancel the push. So the number is a lower bound: it can FAIL, and under the limit it is Not checked. It can PASS only when the log shows a heading that does not come from the compass (ArduPilot: AHRS_EKF_TYPE 3, EK3_SRC1_YAW 2, no source set on the compass, and GPS.Yaw logged all through the Span; PX4: estimator_status_flags with cs_gps_yaw 1 and cs_mag_hdg and cs_mag_3d 0 all through the Span) and the earth's field on the ground agrees within 3 % with the one the air gives, fitted with the field of the motors to the airborne samples, away from the pad. A compassmot run is not read from a log. When the motors-off samples of different times (before take-off, after landing) are further apart than their noise and 1 % of the field, or one time moves by more than 5 % of it, there is no one baseline and the compass is Not checked.".into(),
            "Extrapolated: when full throttle was not flown, a straight line on each axis through all samples (in the earth frame when the log has the attitude), carried on to 0 and 100 % throttle; its rise in percent of its field at no throttle. An extrapolated number names the throttle it came from. It can FAIL a limit. It never gives a PASS, because the current of the motors grows faster than the throttle, and a line from below shows too little. It is not calculated when less than 40 % of the throttle was flown, or when the line explains less than half of how the field varies (R squared under 0.5).".into(),
            "Clipping events are how many more the counters of an accelerometer had at the end of the Span than at its beginning, all axes together. A counter that starts anew is counted from 0.".into(),
            "An innovation ratio over 1 means that the estimator rejected the measurement. The time over a limit is the sum of the intervals that begin at a sample over it.".into(),
            "A signal that is missing, begins after the Span starts, ends before it ends, has a hole of more than a few of its samples or a value that is no number is Not checked. With no Span written the compass is Not checked, and so is what is beyond its limit: it may be from the ground.".into(),
            "A margin is how far a value is inside its limit: positive holds, negative is beyond it. Values are compared to a billionth.".into(),
            crate::field::ZERO.into(),
            crate::usable::WHOLE.into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} sensors.", done.len());
    }
    r.settings = vec![("Span".into(), match spec.span { Some((a, b)) => format!("{} s to {} s", fmt(a), fmt(b)), None if spec.spanned => "whole record".into(), None => "not written".into() })];
    if !spec.left_out.is_empty() {
        r.settings.push(("Skipped by Leave out, not judged".into(), spec.left_out.join(", ")));
    }
    for d in done {
        if let Ok(Seen::Compass(c, thr)) = &d.found {
            let measured = c.measured.map_or("full throttle was not flown".into(), |m| c.words(m, Basis::Measured));
            let frame = if c.attitude { "earth's field taken out with the attitude" } else { "in the body frame, the log has no attitude" };
            let heading = c.heading.as_ref().map_or("the heading may lean on the compass".into(), |h| format!("heading from {h}"));
            let pad = c.pad.map_or(String::new(), |p| format!("; the ground's field is {p:.1} % from the air's"));
            r.settings.push((d.sensor.clone(), format!("throttle from {thr}, {} samples, {} of them motors-off on the ground; {measured}; {}; R squared {:.2}; {frame}; {heading}{pad}", c.samples, c.ground, c.words(c.extrapolated, Basis::Extrapolated), c.fit)));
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

/// The report of a log and its sensors file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Vec<Done>, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    // A last record that may be cut is minded in one place for every check of one log.
    let (spec, done, mut r) = crate::log::mind_cut(log, table, |s: &Spec, _, _, last| { let on = s.span.is_some_and(|(_, to)| to < last); (on, on) }, |log| {
        let done = run(&spec, log);
        let mut r = report(&spec, &done, sources.clone(), company, &title);
        // What a sensor is called is its topic ("MAG_1"), or its one signal ("XKF4.SM"). The compass is read with the throttle.
        crate::log::mind_doubts(&mut r, table, |v| {
            let (a, b) = spec.span.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
            let topic = format!("{}.", v.place[0]);
            let push = if v.what.starts_with("Compass") { throttle(log).ok().map(|t| t.0) } else { None };
            log.twice.keys().filter(|n| **n == v.place[0] || n.starts_with(&topic) || push.as_ref() == Some(*n)).find_map(|n| crate::usable::doubled_in(log, n, a, b))
        });
        if spec.span.is_none() {
            let names: Vec<(String, String)> = done
                .iter()
                .filter(|d| d.found.is_ok())
                .filter_map(|d| {
                    let topic = format!("{}.", d.sensor);
                    let key = log.signals.keys().find(|n| **n == d.sensor || n.starts_with(&topic))?;
                    Some((d.sensor.clone(), key.clone()))
                })
                .collect();
            crate::usable::tell(&mut r, log, &names);
        }
        Ok((spec.clone(), done, r))
    })?;
    if let (Some((why, all)), Some(l)) = (crate::log::half_written(text, &[" for "]), spec.limits.last()) {
        crate::log::mind_doubts(&mut r, table, |v| (all || v.what.starts_with("Time with") && l.allowed.is_some() && v.most == l.allowed).then(|| why.clone()));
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
        "left_out": spec.left_out,
        "sensors": done.iter().map(|d| match &d.found {
            Ok(Seen::Compass(c, thr)) => json!({"sensor": d.sensor, "kind": "compass", "throttle": thr, "throttle_from": c.from, "throttle_to": c.to, "samples": c.samples, "r_squared": c.fit, "measured_percent": c.measured, "extrapolated_percent": c.extrapolated, "attitude": c.attitude, "motors_off_samples": c.ground, "heading_not_from_compass": c.heading, "ground_from_air_percent": c.pad, "no_pass": c.no_pass}),
            Ok(Seen::Clips(n, when)) => json!({"sensor": d.sensor, "kind": "clipping", "events": n, "first_s": when.map(|w| w.0), "last_s": when.map(|w| w.1)}),
            Ok(Seen::Ratio(v)) => json!({"sensor": d.sensor, "kind": "innovation ratio", "of": d.of, "worst": v.iter().map(|x| x.1).fold(0., f64::max), "samples": v.len()}),
            Err(e) => json!({"sensor": d.sensor, "of": d.of, "not_checked": e}),
        }).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"sensor": v.place[0], "check": v.what, "value": v.value, "found": v.found, "unit": v.unit, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}

/// `pilot sensors LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]`. The code to end with, or why
/// it could not start.
pub fn cli(args: &[String]) -> Result<i32, String> {
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(PathBuf::from(val()?)),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.as_str()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("sensors needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let flight = crate::flight::Flight::new(crate::log::read_opened(path, &bytes, time).map_err(|e| format!("{}: {e}", path.display()))?);
    let sheet = file_for(path);
    let text = quarter_report::read_text(&sheet, crate::LARGEST_FILE).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound {
        format!("there is no file of limits for this log, so nothing was checked. Write {} (or LOG.{}, beside the log), for example:\n  Clipping events <= 0\n`pilot sensors --help` shows the rest", sheet.display(), sheet.file_name().unwrap_or_default().to_string_lossy())
    } else {
        format!("{}: {e}", sheet.display())
    })?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, r) = make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { quarter_report::book::book(&r).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { quarter_report::page::page(&r).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", self::json(&spec, &done, &r));
    } else {
        print!("{}", crate::plane::balance::words(&r, &table(&r.verdicts)));
    }
    Ok(r.exit_code())
}
