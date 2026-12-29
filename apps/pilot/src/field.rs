//! What the eight field commands share (joints, arm, path, loop, stop, thrust, battery, noise): quantities that must carry a
//! unit, the arguments in the order they were written, a log's signal found by name with its unit from the heading, the log or
//! the command line (never guessed, and two that disagree are refused), a signal that must have a number at every sample,
//! the gaps of a signal and the doubt a cut log leaves. The answers are the ones of calc.rs: PASS, FAIL, Not checked.

use std::path::Path;

use quarter_report::gaps;

use crate::calc::{self, num, Check, Res};
use crate::log::{read_path, FlightLog, Series};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dim {
    Angle,
    AngVel,
    Length,
    Speed,
    Torque,
    Force,
    Time,
    Current,
    Power,
    Charge,
    Energy,
    Voltage,
    Ratio,
}

impl Dim {
    pub fn word(self) -> &'static str {
        match self {
            Dim::Angle => "an angle (rad, deg)",
            Dim::AngVel => "an angular speed (rad/s, deg/s, rpm)",
            Dim::Length => "a length (m, mm, cm, in, ft)",
            Dim::Speed => "a speed (m/s, mm/s, cm/s, km/h, in/s, ft/s)",
            Dim::Torque => "a torque (Nm, mNm)",
            Dim::Force => "a force (N, kN, gf, kgf, lbf)",
            Dim::Time => "a time (s, ms, us, min, h)",
            Dim::Current => "a current (A, mA)",
            Dim::Power => "a power (W, mW, kW)",
            Dim::Charge => "a charge (Ah, mAh)",
            Dim::Energy => "an energy (Wh, kWh, J)",
            Dim::Voltage => "a voltage (V, mV)",
            Dim::Ratio => "a ratio (% or fraction)",
        }
    }
}

/// The text of a unit in small plain letters: no spaces, a dot for a product, "deg" for the degree sign.
pub fn clean(u: &str) -> String {
    u.trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '·' | '*' => '.',
            'µ' | 'μ' => 'u',
            '−' => '-',
            c => c,
        })
        .collect::<String>()
        .replace('°', "deg")
        // ArduPilot's word for the unit of a yaw (UNIT 'h' in LogStructure.h of AP_Logger, Copter-4.5, opened 2026-12-24).
        .replace("degheading", "deg")
}

/// The kind of a unit and how many of the base unit (rad, m, m/s, N m, N, s, A, W, coulomb, joule, V, 1) it is.
pub fn unit(u: &str) -> Option<(Dim, f64)> {
    use Dim::*;
    let pi = std::f64::consts::PI;
    Some(match clean(u).as_str() {
        "rad" => (Angle, 1.),
        "deg" => (Angle, pi / 180.),
        "rad/s" => (AngVel, 1.),
        "deg/s" | "dps" => (AngVel, pi / 180.),
        "rpm" => (AngVel, 2. * pi / 60.),
        "m" => (Length, 1.),
        "mm" => (Length, 1e-3),
        "um" => (Length, 1e-6),
        "cm" => (Length, 1e-2),
        "km" => (Length, 1e3),
        "in" => (Length, 0.0254),
        "ft" => (Length, 0.3048),
        "m/s" => (Speed, 1.),
        "mm/s" => (Speed, 1e-3),
        "cm/s" => (Speed, 1e-2),
        "km/h" => (Speed, 1. / 3.6),
        "in/s" => (Speed, 0.0254),
        "ft/s" => (Speed, 0.3048),
        "n.m" | "nm" => (Torque, 1.),
        "mn.m" | "mnm" => (Torque, 1e-3),
        "n" => (Force, 1.),
        "kn" => (Force, 1e3),
        "gf" => (Force, 9.80665e-3),
        "kgf" => (Force, 9.80665),
        "lbf" => (Force, 4.448_221_615_260_5),
        "s" => (Time, 1.),
        "ms" => (Time, 1e-3),
        "us" => (Time, 1e-6),
        "min" => (Time, 60.),
        "h" => (Time, 3600.),
        "a" => (Current, 1.),
        "ma" => (Current, 1e-3),
        "w" => (Power, 1.),
        "mw" => (Power, 1e-3),
        "kw" => (Power, 1e3),
        "ah" => (Charge, 3600.),
        "mah" => (Charge, 3.6),
        "wh" => (Energy, 3600.),
        "kwh" => (Energy, 3.6e6),
        "j" => (Energy, 1.),
        "v" => (Voltage, 1.),
        "mv" => (Voltage, 1e-3),
        "%" => (Ratio, 0.01),
        "fraction" => (Ratio, 1.),
        _ => return None,
    })
}

fn show_unit(u: &str) -> String {
    match clean(u).as_str() {
        "nm" | "n.m" => "N·m".into(),
        "deg" if u.to_lowercase().contains("heading") => "deg".into(),
        _ => u.trim().to_string(),
    }
}

/// A unit that may not be one of the table: a sensor reads in g or in uT, and then only the same text is the same unit.
#[derive(Clone, Debug, PartialEq)]
pub struct U {
    pub dim: Option<Dim>,
    pub per: f64,
    pub text: String,
}

pub fn unit_any(u: &str) -> U {
    match unit(u) {
        Some((d, f)) => U { dim: Some(d), per: f, text: show_unit(u) },
        None => U { dim: None, per: 1., text: u.trim().to_string() },
    }
}

/// Whether two units are the same: the same text, or the same kind with the same size.
pub fn agree(a: &U, b: &U) -> bool {
    clean(&a.text) == clean(&b.text) || (a.dim.is_some() && a.dim == b.dim && (a.per - b.per).abs() <= 1e-12 * a.per.abs())
}

/// Whether one can be turned into the other: the same kind of unit (N and gf), or the very same text for a unit that is not in the table.
pub fn same_kind(a: &U, b: &U) -> bool {
    match (a.dim, b.dim) {
        (Some(x), Some(y)) => x == y,
        (None, None) => clean(&a.text) == clean(&b.text),
        _ => false,
    }
}

/// A typed quantity: its value in the base unit, how many base units one of its unit is, and its unit as it was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Q {
    pub si: f64,
    pub per: f64,
    pub unit: String,
    pub dim: Option<Dim>,
}

impl Q {
    /// A value in the base unit, as numbers in this quantity's own unit.
    pub fn user(&self, si: f64) -> f64 {
        si / self.per
    }

    pub fn show(&self, si: f64) -> String {
        format!("{} {}", num(self.user(si)), self.unit)
    }

    pub fn as_u(&self) -> U {
        U { dim: self.dim, per: self.per, text: self.unit.clone() }
    }
}

fn split_quantity(t: &str, what: &str) -> Result<(f64, String), String> {
    if let Some(n) = t.strip_suffix('%') {
        let v = calc::number(n).ok_or_else(|| format!("{what}: \"{t}\" should be a number and its unit, such as 20 %"))?;
        return Ok((v, "%".into()));
    }
    let (v, low) = calc::quantity(t).map_err(|e| format!("{what}: {e}"))?;
    if low.is_empty() {
        return Err(format!("{what}: \"{t}\" has no unit"));
    }
    // The unit as it was written (mAh, not mah): the shortest end of the text that reads as the unit that calc gave.
    let written = t.char_indices().map(|(i, _)| t[i..].trim()).find(|s| s.to_lowercase() == low).unwrap_or(&low);
    Ok((v, written.to_string()))
}

/// A number with a unit of one of the kinds in `want`.
pub fn qty(s: &str, want: &[Dim], what: &str) -> Result<Q, String> {
    let t = s.trim();
    let (v, u) = split_quantity(t, what)?;
    let (d, f) = unit(&u).ok_or_else(|| format!("{what}: the unit \"{u}\" of \"{t}\" is not known"))?;
    if !want.contains(&d) {
        let names: Vec<&str> = want.iter().map(|d| d.word()).collect();
        return Err(format!("{what}: \"{t}\" is {}, but {} is wanted", d.word(), names.join(" or ")));
    }
    Ok(Q { si: v * f, per: f, unit: show_unit(&u), dim: Some(d) })
}

/// A number with any unit: a sensor's own (g, uT) is kept as it is.
pub fn qty_any(s: &str, what: &str) -> Result<Q, String> {
    let t = s.trim();
    let (v, u) = split_quantity(t, what)?;
    let q = unit_any(&u);
    Ok(Q { si: v * q.per, per: q.per, unit: q.text, dim: q.dim })
}

pub fn positive(q: Q, what: &str) -> Result<Q, String> {
    if !(q.si > 0.) {
        return Err(format!("{what}: the value must be above 0"));
    }
    Ok(q)
}

pub fn over(v: f64, limit: f64) -> bool {
    v > limit + 1e-9 * limit.abs()
}

pub fn under(v: f64, limit: f64) -> bool {
    v < limit - 1e-9 * limit.abs()
}

/// Units that the commands take beyond those of [`unit`], in small letters.
const MORE_UNITS: [&str; 48] = [
    "kt", "kts", "knot", "knots", "mph", "mi/h", "kph", "mps", "fps", "ft/min", "feet", "meters", "sm", "mi", "miles", "kg", "lb", "lbs", "oz", "m2", "dm2", "cm2", "ft2", "in2", "kg/m2", "g/dm2",
    "kg/m3", "pa", "hpa", "kpa", "mpa", "gpa", "mbar", "psi", "inhg", "degc", "°c", "degf", "°f", "hz", "khz", "db", "dbm", "ns", "a2s", "a^2s", "a²s", "m/s2",
];

/// Whether a word is a unit and nothing else. One letter only as the unit is written: `a` and `v` can be files, `A` and `V` are not.
fn is_unit(w: &str) -> bool {
    let mut c = w.chars();
    match (c.next(), c.next()) {
        (Some(one), None) => "msghAWNJVCFK%°".contains(one),
        _ => unit(w).is_some() || MORE_UNITS.contains(&w.to_lowercase().as_str()),
    }
}

/// The command line with each value and its unit as one word: `--reserve 20 %` is written so in the help, and a shell makes two
/// words of the value. Only a number right behind a flag takes the unit behind it, and never the name of a file that is there.
pub fn with_units(args: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(args.len());
    for w in args {
        let value = out.len() > 1 && out[out.len() - 2].starts_with("--") && out.last().is_some_and(|n| calc::number(n).is_some());
        if value && is_unit(&w) && !Path::new(&w).exists() {
            if let Some(n) = out.last_mut() {
                *n = format!("{n} {w}");
            }
        } else {
            out.push(w);
        }
    }
    out
}

/// The arguments, in the order they were written, so that a flag can belong to the last `--joint` before it.
pub struct Args {
    pub pos: Vec<String>,
    pub opts: Vec<(String, String)>,
    pub flags: Vec<String>,
}

impl Args {
    pub fn parse(args: &[String], valued: &[&str], plain: &[&str]) -> Result<Args, String> {
        let mut a = Args { pos: vec![], opts: vec![], flags: vec![] };
        let mut it = args.iter();
        while let Some(x) = it.next() {
            if plain.contains(&x.as_str()) {
                if a.flags.contains(x) {
                    return Err(format!("{x} is written twice"));
                }
                a.flags.push(x.clone());
            } else if valued.contains(&x.as_str()) {
                let v = it.next().ok_or_else(|| format!("{x} needs a value"))?;
                if v.starts_with("--") {
                    return Err(format!("{x} needs a value, and {v} is a flag"));
                }
                a.opts.push((x.clone(), v.clone()));
            } else if x.starts_with("--") || (x.starts_with('-') && x.len() > 1 && calc::number(x).is_none()) {
                return Err(format!("unknown flag {x}"));
            } else {
                a.pos.push(x.clone());
            }
        }
        Ok(a)
    }

    pub fn all(&self, k: &str) -> Vec<&str> {
        self.opts.iter().filter(|(n, _)| n == k).map(|(_, v)| v.as_str()).collect()
    }

    /// One value, or none. Written twice is refused: which one did the person mean?
    pub fn one(&self, k: &str) -> Result<Option<&str>, String> {
        let v = self.all(k);
        if v.len() > 1 {
            return Err(format!("{k} is written twice"));
        }
        Ok(v.first().copied())
    }

    pub fn has(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }

    pub fn file(&self, what: &str) -> Result<&str, String> {
        match self.pos.as_slice() {
            [f] => Ok(f),
            [] => Err(what.to_string()),
            _ => Err(format!("want one file, and there are {}: {}. A value of more than one word needs quotes, such as \"20 A\"", self.pos.len(), self.pos.join(", "))),
        }
    }

    /// A quantity of one of the kinds in `want`.
    pub fn q(&self, k: &str, want: &[Dim]) -> Result<Option<Q>, String> {
        self.one(k)?.map(|s| qty(s, want, k)).transpose()
    }

    pub fn q_any(&self, k: &str) -> Result<Option<Q>, String> {
        self.one(k)?.map(|s| qty_any(s, k)).transpose()
    }

    /// A whole number of at least `least`.
    pub fn whole(&self, k: &str, least: f64) -> Result<Option<usize>, String> {
        match self.one(k)? {
            None => Ok(None),
            Some(s) => calc::number(s).filter(|n| n.fract() == 0. && *n >= least).map(|n| Some(n as usize)).ok_or_else(|| format!("{k} is a whole number, {least} or more")),
        }
    }
}

/// A log with the clock that the window, `flight`, `track` and the rest use: 0 is the start of the log. A table keeps the time
/// that is written in it. Which of the two it is goes to stderr, once, when it makes a difference, and for a table also into the answer.
pub fn open(file: &str, time: Option<&str>) -> Result<FlightLog, String> {
    let mut log = read_path(Path::new(file), time).map_err(|e| format!("{file}: {e}"))?;
    static SAID: std::sync::Once = std::sync::Once::new();
    if matches!(log.stack, "PX4" | "ArduPilot" | "MAVLink" | "ROS") {
        if crate::flight::from_start(&mut log).abs() > 1e-3 {
            SAID.call_once(|| eprintln!("Time: seconds from the start of the log, as in the window."));
        }
    } else if let Some((first, _)) = crate::usable::extent(&log).filter(|(first, _)| log.stack.is_empty() && first.abs() > 1e-3) {
        SAID.call_once(|| eprintln!("Time: as written in the table. The window counts from its first row."));
        let words = format!("Time in {file}: as written in the table, which begins at {} s. The window counts from its first row", num(first));
        let mut all = CLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        if !all.contains(&words) {
            all.push(words);
        }
    }
    Ok(log)
}

/// Where the seconds of a check are counted from: the same in every command that checks a flight, and in the window.
pub const ZERO: &str = "Times are in seconds from the start of the log. For a table, that is its first row.";

/// Puts the clock of a log at its start, and says so once. A table that begins at another second is told how to get back to it.
pub fn begin(log: &mut FlightLog) -> String {
    let shift = crate::flight::from_start(log);
    let moved = moved(log, shift);
    if moved.is_empty() { ZERO.into() } else { moved }
}

/// What has to be added to a time to find it in the table. Nothing for a table that begins at 0, and for a log.
pub(crate) fn moved(log: &FlightLog, shift: f64) -> String {
    if !log.stack.is_empty() || shift.abs() <= 1e-3 {
        return String::new();
    }
    format!("Times are in seconds from the first row of the table, which is at {} s in the file. Add {} s to a time to find it there.", num(shift), num(shift))
}

/// The tables that were opened and whose seconds are not those of the window. A report is read without the words that went to
/// stderr, so `calc::show` puts these into it.
static CLOCKS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn clocks() -> Vec<String> {
    CLOCKS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Which joint each place of a JointState topic is, for a recording of a robot.
pub fn joint_names(log: &FlightLog) -> Vec<String> {
    log.info.iter().filter(|(k, _)| k.starts_with("joints of ")).map(|(k, v)| format!("{k}: {v}")).collect()
}

/// "elbow_pos (rad)" is the name "elbow_pos" and the unit "rad". The number of "position[0]" is a place in a list and no unit.
pub fn strip_unit(name: &str) -> (String, Option<String>) {
    let n = name.trim();
    for (a, b) in [('(', ')'), ('[', ']')] {
        if n.ends_with(b) {
            if let Some(i) = n.rfind(a).filter(|i| !n[i + 1..n.len() - 1].trim().bytes().all(|c| c.is_ascii_digit())) {
                return (n[..i].trim().to_string(), Some(n[i + 1..n.len() - 1].trim().to_string()));
            }
        }
    }
    (n.to_string(), None)
}

/// The unit that a signal's name states: in brackets at its end, after its last comma when what stands there is a unit, or
/// at the end of its field name, as "roll_rad" and "az_g" do. A note in brackets, such as "(estimated)", is no unit.
pub fn heading_unit(name: &str) -> Option<String> {
    const NOTES: [&str; 14] = ["estimated", "estimate", "measured", "setpoint", "filtered", "unfiltered", "raw", "ekf", "demand", "desired", "actual", "target", "command", "body"];
    let note = |u: &str| u.split_whitespace().all(|w| NOTES.contains(&w.to_lowercase().as_str()));
    let (bare, stated) = strip_unit(name);
    if let Some(u) = stated.filter(|u| !u.is_empty() && !note(u)) {
        return Some(u);
    }
    if let Some(u) = name.rsplit_once(',').map(|x| x.1.trim()) {
        if unit(u).is_some() || ["g", "radian", "radians", "degree", "degrees", "m/s2", "m/s^2", "m/s²", "m/s/s"].contains(&u.to_lowercase().as_str()) {
            return Some(u.to_string());
        }
    }
    // The index of an array stands after the unit: "accelerometer_m_s2[0]".
    let bare = bare.rsplit_once('[').filter(|_| bare.ends_with(']')).map_or(bare.as_str(), |x| x.0);
    let field = bare.rsplit('.').next().unwrap_or(bare).to_lowercase();
    const ENDS: [(&str, &str); 7] = [("_m_s2", "m/s2"), ("_rad_s", "rad/s"), ("_deg_s", "deg/s"), ("_radps", "rad/s"), ("_rad", "rad"), ("_deg", "deg"), ("_g", "g")];
    ENDS.iter().find(|(e, _)| field.ends_with(e)).map(|x| x.1.to_string())
}

/// The unit of a signal whose log and name do not say it, where the autopilot fixes it. PX4: VehicleLocalPosition.msg
/// VehicleLocalPositionSetpoint.msg, TrajectorySetpoint.msg and VehicleAcceleration.msg (v1.14.0, opened 2026-12-24). vehicle_attitude_setpoint.msg gives its three angles no unit;
/// mc_att_control_main.cpp (v1.14.0) fills them from an Euler angle, in radians. sensor_accel in m/s2 is from memory. ArduPilot: ATT in degrees, IMU and ACC in m/s2
/// (LogStructure.h of AP_AHRS and AP_InertialSensor, Copter-4.5, opened 2026-12-24).
pub(crate) fn known_unit(log: &FlightLog, name: &str) -> Option<&'static str> {
    let (topic, field) = name.split_once('.')?;
    // "vehicle_local_position_1" is the second one of its kind.
    let topic = topic.rsplit_once('_').filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map_or(topic, |x| x.0);
    match (log.stack, topic, field) {
        ("PX4", "vehicle_attitude_setpoint", "roll_body" | "pitch_body" | "yaw_body") | ("PX4", "vehicle_local_position", "heading") | ("PX4", "vehicle_local_position_setpoint" | "trajectory_setpoint", "yaw") => Some("rad"),
        ("PX4", "sensor_accel", "x" | "y" | "z") | ("PX4", "vehicle_acceleration", "xyz[0]" | "xyz[1]" | "xyz[2]") => Some("m/s2"),
        ("ArduPilot" | "PX4" | "MAVLink", "ATT", "Roll" | "Pitch" | "Yaw" | "DesRoll" | "DesPitch" | "DesYaw") => Some("deg"),
        ("ArduPilot", "IMU" | "ACC", "AccX" | "AccY" | "AccZ") => Some("m/s2"),
        _ => None,
    }
}

/// What is said of a name that no signal has: the names that exist, those that are like it first.
pub(crate) fn missing(log: &FlightLog, want: &str) -> String {
    let last = want.rsplit('.').next().unwrap_or(want).trim().to_lowercase();
    let all: Vec<&str> = log.signals.iter().filter(|(_, s)| !s.v.is_empty()).map(|(k, _)| k.as_str()).collect();
    let (like, others): (Vec<&str>, Vec<&str>) = all.iter().copied().partition(|n| last.len() > 1 && n.to_lowercase().contains(&last));
    let more = if all.len() > 12 { format!(", and {} more", all.len() - 12) } else { String::new() };
    let names: Vec<&str> = like.into_iter().chain(others).take(12).collect();
    format!("the log has no signal named \"{want}\". It has: {}{more}", if names.is_empty() { "none".to_string() } else { names.join(", ") })
}

/// A signal and its name in the log: exactly, else without regard to case, else without the unit in brackets behind the name.
fn named<'a>(log: &'a FlightLog, name: &str) -> Result<(&'a Series, &'a str), String> {
    if let Some((k, s)) = log.signals.get_key_value(name).filter(|(_, s)| !s.v.is_empty()) {
        return Ok((s, k.as_str()));
    }
    let some: Vec<(&'a String, &'a Series)> = log.signals.iter().filter(|(_, s)| !s.v.is_empty()).collect();
    let mut same: Vec<(&'a String, &'a Series)> = some.iter().copied().filter(|(k, _)| k.eq_ignore_ascii_case(name)).collect();
    if same.is_empty() {
        same = some.into_iter().filter(|(k, _)| { let (bare, unit) = strip_unit(k); unit.is_some() && bare.eq_ignore_ascii_case(name) }).collect();
    }
    match same.as_slice() {
        [(k, s)] => Ok((*s, k.as_str())),
        [] => Err(missing(log, name)),
        _ => Err(format!("more than one signal is named \"{name}\": {}", same.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// A signal as a check file writes it: "name", or "name, unit" for one whose log does not say the unit. The whole text is
/// tried as a name first, since some logs put the unit in the name. With the signal: its name in the log, and the unit that was
/// written.
pub(crate) fn written<'a, 'b>(log: &'a FlightLog, text: &'b str) -> Result<(&'a Series, &'a str, Option<&'b str>), String> {
    match (named(log, text), text.rsplit_once(',')) {
        (Ok((s, k)), _) => Ok((s, k, None)),
        (Err(_), Some((n, u))) if !n.trim().is_empty() && !u.trim().is_empty() => {
            let (s, k) = named(log, n.trim())?;
            Ok((s, k, Some(u.trim())))
        }
        (Err(e), _) => Err(e),
    }
}

/// A signal by the name written: exactly, else without regard to case, else without the unit that stands after the name in the
/// heading, when only one fits.
pub fn find<'a>(log: &'a FlightLog, name: &str) -> Result<(&'a String, &'a Series), String> {
    let want = name.trim();
    if let Some((k, s)) = log.signals.get_key_value(want).filter(|(_, s)| !s.v.is_empty()) {
        return Ok((k, s));
    }
    let same: Vec<(&String, &Series)> = log.signals.iter().filter(|(k, s)| !s.v.is_empty() && (k.eq_ignore_ascii_case(want) || strip_unit(k).0.eq_ignore_ascii_case(want))).collect();
    match same.as_slice() {
        [(k, s)] => Ok((*k, *s)),
        [] => Err(missing(log, want)),
        _ => Err(format!("more than one signal fits \"{want}\": {}", same.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// The unit of a signal: what the command line says, what its heading says in brackets, what the log records. With none of
/// them it is asked for; two that differ are refused.
pub fn signal_unit(log: &FlightLog, key: &str, said: Option<&str>) -> Result<U, String> {
    let mut found: Vec<(&str, String)> = vec![];
    if let Some(s) = said.map(str::trim).filter(|s| !s.is_empty()) {
        found.push(("the command line", s.to_string()));
    }
    if let Some(s) = strip_unit(key).1.filter(|s| !s.is_empty()) {
        found.push(("its heading", s));
    }
    if let Some(s) = log.units.get(key).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        found.push(("the log", s));
    }
    let Some((_, first)) = found.first() else {
        return Err(format!("the unit of \"{key}\" is not stated. Put it in the heading, such as \"{key} (rad)\", or on the command line"));
    };
    let u = unit_any(first);
    for (who, other) in &found[1..] {
        if !agree(&u, &unit_any(other)) {
            return Err(format!("\"{key}\": {} says {first} and {who} says {other}: different units, so nothing is judged. Correct one of them", found[0].0));
        }
    }
    Ok(u)
}

/// A signal that has a number at every sample, in time that rises.
pub fn sound(key: &str, s: &Series) -> Result<(), String> {
    if s.t.len() != s.v.len() {
        return Err(format!("\"{key}\" is damaged: its times and values differ in number"));
    }
    if let Some(i) = s.v.iter().position(|v| !v.is_finite()) {
        return Err(format!("\"{key}\" has no number at {} s (blank, nan or inf): nothing is judged", num(s.t[i])));
    }
    if s.t.iter().any(|t| !t.is_finite()) || s.t.windows(2).any(|w| w[1] <= w[0]) {
        return Err(format!("the times of \"{key}\" do not rise"));
    }
    Ok(())
}

/// The usual step, by the rule that every app shares.
pub fn median_step(t: &[f64]) -> Option<f64> {
    gaps::usual_step(t)
}

/// The first hole, by the rule that every app shares: where it begins and how long it is.
pub fn first_gap(t: &[f64]) -> Option<(f64, f64)> {
    gaps::first(t).map(|h| (h.from, h.to - h.from))
}

/// The first hole that takes something away from the span `from` to `to`, also one that begins before it or ends after it. Give
/// the times of the whole signal: the samples inside the span alone do not show a hole at its edge.
pub fn gap_over(t: &[f64], from: f64, to: f64) -> Option<(f64, f64)> {
    gaps::in_span(t, from, to).map(|h| (h.from, h.to - h.from))
}

/// What a signal lacks of the span that was typed: an end of the signal inside it, or a hole. An edge that nobody typed is infinite.
pub fn lacks_span(t: &[f64], from: f64, to: f64, what: &str) -> Option<String> {
    let (first, last) = (*t.first()?, *t.last()?);
    let near = 1.5 * median_step(t).unwrap_or(0.);
    if from.is_finite() && first > from + near {
        return Some(format!("{what} begins after --from, at {} s", num(first)));
    }
    if to.is_finite() && last < to - near {
        return Some(format!("{what} ends before --to, at {} s", num(last)));
    }
    gap_over(t, from, to).map(|g| gap_words(g, what))
}

pub fn gap_words(g: (f64, f64), what: &str) -> String {
    format!("{what} has a gap of {} s from {} s: what happened in it is not known", num(g.1), num(g.0))
}

/// Why a signal does not speak for the whole record: it begins late or stops early, as a column does whose sensor was lost. An
/// edge that was typed (`from`, `to`, else infinite) is for `lacks_span`. A recorder starts its topics one after another, so
/// there a second is allowed.
pub fn partial(log: &FlightLog, key: &str, s: &Series, from: f64, to: f64) -> Option<String> {
    let (first, last) = crate::usable::extent(log)?;
    let (begins, ends) = (*s.t.first()?, *s.t.last()?);
    let allowed = crate::usable::step_allowed(s).max(if log.stack.is_empty() { 0. } else { 1. }) * (1. + 1e-9);
    let late = !from.is_finite() && begins - first > allowed;
    let early = !to.is_finite() && last - ends > allowed;
    (late || early).then(|| format!("\"{key}\" has numbers from {} to {} s only, and the log runs from {} to {} s: what happened in the rest is not known", num(begins), num(ends), num(first), num(last)))
}

/// Why a PASS cannot stand when the log may be cut at its end: for the signals named, or when bytes were not read. So too when
/// one of them has two different numbers at one time: the second was not read, and it can be the one beyond a limit.
pub fn doubt(log: &FlightLog, keys: &[&str]) -> Option<String> {
    doubt_in(log, keys, f64::NEG_INFINITY, f64::INFINITY)
}

/// The same for a check that reads the log from `from` to `to` only: two numbers at a time outside of that change nothing.
pub fn doubt_in(log: &FlightLog, keys: &[&str], from: f64, to: f64) -> Option<String> {
    if let Some(c) = &log.cut {
        if keys.iter().any(|k| c.touches(k)) {
            let what = if log.holes { "the log is not whole" } else { "the log may be cut at its end" };
            return Some(format!("{what} ({}). {}", c.why.trim_end_matches('.'), c.fix.trim_end_matches('.')));
        }
    }
    if let Some(u) = &log.unread {
        return Some(format!("the file ends in the middle of a message ({} of {} bytes not read): what came after is not known", u.bytes, u.of));
    }
    keys.iter().find_map(|k| crate::usable::doubled_in(log, k, from, to))
}

/// One check. A limit that is beaten is FAIL whatever else is in doubt. With no doubt the answer is PASS, else Not checked.
pub fn make(name: &str, beaten: bool, doubts: &[String], text: String, vals: Option<(f64, f64, f64, &str)>) -> Check {
    let res = if beaten {
        Res::Fail
    } else if doubts.is_empty() {
        Res::Pass
    } else {
        Res::Not
    };
    let text = if res == Res::Not { format!("{text}. Not checked, because {}", doubts.join("; ")) } else { text };
    let c = Check::new(name, res, text);
    match vals {
        Some((v, l, m, u)) => c.numbers(v, l, m, u),
        None => c,
    }
}

pub fn pct(x: f64) -> String {
    format!("{} %", num(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The logger of a PX4 began 20 s after boot. Second 60 is the same moment here and in the window.
    #[test]
    fn a_second_is_the_same_moment_as_in_the_window() {
        let raw = || {
            let mut l = FlightLog { stack: "PX4", began: Some(20.), ..FlightLog::default() };
            l.signals.insert("battery_status.current_a".into(), Series { t: (0..400).map(|i| 20. + f64::from(i)).collect(), v: (0..400).map(f64::from).collect() });
            l.changed.push(crate::log::Setting { t: 25., name: "MC_ROLL_P".into(), from: 6.5, to: 7. });
            l.twice.insert("battery_status.current_a".into(), vec![19., 25.]);
            l
        };
        let mut log = raw();
        assert_eq!(crate::flight::from_start(&mut log), 20.);
        assert_eq!((log.signals["battery_status.current_a"].at(60.), log.changed[0].t), (Some(60.), 5.));
        // Two values at 25 s after boot are at 5 s, and those from before the log are gone.
        assert_eq!(log.twice["battery_status.current_a"], [5.]);
        // A second time changes nothing, and the window has the same clock.
        assert_eq!(crate::flight::from_start(&mut log), 0.);
        let window = crate::flight::Flight::new(raw()).log;
        assert_eq!(window.signals["battery_status.current_a"], log.signals["battery_status.current_a"]);
        assert_eq!(crate::flight::Flight::new(log).log.signals["battery_status.current_a"], window.signals["battery_status.current_a"]);
    }

    #[test]
    fn units_and_quantities() {
        assert_eq!(unit("N·m"), Some((Dim::Torque, 1.)));
        assert_eq!(unit("°/s").map(|u| u.0), Some(Dim::AngVel));
        assert_eq!((unit("degheading"), unit_any("degheading").text.as_str()), (unit("deg"), "deg"));
        let q = qty("1.5 rad", &[Dim::Angle], "x").unwrap();
        assert_eq!(q.si, 1.5);
        let q = qty("20 %", &[Dim::Ratio], "x").unwrap();
        assert!((q.si - 0.2).abs() < 1e-15);
        assert!(qty("5", &[Dim::Angle], "x").is_err());
        assert!(qty("5 kg", &[Dim::Angle], "x").is_err());
        assert!(qty("5 m", &[Dim::Angle], "x").is_err());
        assert_eq!(strip_unit("joints.position[12]"), ("joints.position[12]".to_string(), None));
        assert_eq!(strip_unit("elbow (rad)"), ("elbow".to_string(), Some("rad".to_string())));
    }
}
