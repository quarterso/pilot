//! `pilot limits LOG_OR_FOLDER`: a first limits.txt for somebody who has none, from what the vehicle itself is set to.
//!
//! Every number comes from a setting in the log, and stands under the name and the value of that setting. A setting that is
//! off, missing, or not the same in all logs gives no line, and the text says so. Nothing is taken from what was flown: a
//! limit made from a flight would pass that flight whatever happened in it.
//!
//! The limits are an offer. A person reads the list (`--list`, or the list in the window) and says which of them count (`--take`).
//!
//! **What the settings mean** is from the descriptions that PX4 and ArduPilot give with them (the parameter reference of each). A
//! setting whose unit or whose special values are not certain has no rule. It is shown with its value instead, see `worth_a_look`.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;

use crate::day::{self, File};
use crate::field::Args;
use crate::params::{same, shown};

pub const HELP: &str = "pilot limits LOG_OR_FOLDER [--list] [--take 1,3] [--to limits.txt] [--json]
  a first limits.txt for `pilot flights`, from the vehicle's own settings in the log (PX4 or ArduPilot). Each limit stands under the setting and the value that it came from. A setting that is off, missing or not the same in all logs gives no limit, and neither does one for something that no log has, such as a GPS. The text says which limits are not filled. No number is made up, and none is taken from what was flown. A person has to read every line before it is used. --list shows the limits with a number and their settings, and writes nothing. --take keeps only those with these numbers, and the file names the others. Without --to it is printed; --to never writes over a file that is there.
  exit 0 at least one limit and every log read, 5 Not checked: no limit could be filled (then nothing is written), or a log was not read, 2 bad input";

/// The first line of the file, which is also the title of the reports made with it.
const TITLE: &str = "These are the vehicle's own settings. A person has to read every line before use";

/// How one setting becomes a limit. The names and the units are those that Pilot already uses elsewhere.
struct Rule {
    /// What the limit is on, in words.
    of: &'static str,
    /// A limit that is missing is not named when another one of its group is there.
    group: &'static str,
    /// The names of the setting. The first one that a log has counts.
    names: &'static [&'static str],
    /// The unit of its values, but for the names in `own_unit`.
    unit: &'static str,
    says: &'static str,
    /// The lines for a value in the unit of the limit. None when the value sets no limit, such as 0 for off.
    lines: fn(f64) -> Option<Vec<String>>,
    /// Why these logs cannot use such a limit.
    not_for: fn(&[&File]) -> Option<String>,
    /// What other settings add: words behind the limit (" for 10 s") and behind the setting (", BATT_LOW_TIMER = 10 s").
    with: fn(&[&File]) -> (String, String),
}

fn alone(_: &[&File]) -> (String, String) {
    Default::default()
}

/// What a PX4 vehicle calls itself: 1 is a plane, 2 a quad, 10 and 11 a rover and a boat, 19 to 25 are VTOLs.
fn mav_type(f: &File) -> Option<i64> {
    f.params.get("MAV_TYPE").map(|v| *v as i64)
}

/// The settings that begin with MPC_ are those of a multirotor, and a log of a PX4 plane can have them too.
fn hovers_not(files: &[&File]) -> Option<String> {
    let f = files.iter().find(|f| matches!(mav_type(f), Some(1 | 10 | 11 | 19..=25)))?;
    Some(format!("it is for a multirotor, and the MAV_TYPE in {} is that of a different vehicle", f.name))
}

/// Angle settings that ArduCopter has, and those that ArduPlane has. Their logs have no MAV_TYPE, so these say what kind of vehicle flew.
const OF_A_COPTER: [&str; 2] = ["ANGLE_MAX", "ATC_ANGLE_MAX"];
const OF_A_PLANE: [&str; 6] = ["ROLL_LIMIT_DEG", "PTCH_LIM_MAX_DEG", "PTCH_LIM_MIN_DEG", "LIM_ROLL_CD", "LIM_PITCH_MAX", "LIM_PITCH_MIN"];

/// Whether the log has this setting, also with a value that cannot be determined.
fn has(f: &File, name: &str) -> bool {
    f.params.contains_key(name) || f.params_unread.iter().any(|p| p.as_str() == name)
}

/// The angles of a plane are not held against a vehicle that says it is something else: its flight could pass on them.
fn wings_not(files: &[&File]) -> Option<String> {
    if let Some(f) = files.iter().find(|f| mav_type(f).is_some_and(|t| t != 1)) {
        return Some(format!("it is for a plane, and the MAV_TYPE in {} is that of a different vehicle", f.name));
    }
    let f = files.iter().find(|f| OF_A_COPTER.iter().any(|n| has(f, n)))?;
    Some(format!("it is for a plane, and {} has the angle setting of a multirotor", f.name))
}

/// The same the other way round, for the largest tilt of a multirotor.
fn tilt_not(files: &[&File]) -> Option<String> {
    let plane = || files.iter().find(|f| OF_A_PLANE.iter().any(|n| has(f, n))).map(|f| format!("it is for a multirotor, and {} has the angle settings of a plane", f.name));
    hovers_not(files).or_else(plane).or_else(|| lean_not(files))
}

/// The one value of a setting that a limit depends on, or why there is none.
fn needed(files: &[&File], names: &'static [&'static str]) -> Result<f64, String> {
    agreed(&values(files, names))?.map(|(_, v)| v).ok_or_else(|| format!("no log has {}, so it cannot be determined whether the vehicle uses it", names.join(" or ")))
}

/// Whether the highest altitude of the ArduPilot fence was on, or why not. FENCE_TYPE is a mask, and its first bit is that altitude.
fn fence_on(files: &[&File]) -> Result<(), String> {
    if needed(files, &["FENCE_ENABLE"])? == 0. {
        // The fence can switch itself on at the takeoff or when the vehicle is armed.
        let own = values(files, &["FENCE_AUTOENABLE"]).iter().any(|s| s.2 != Some(0.));
        return Err(if own { "FENCE_ENABLE is 0 and FENCE_AUTOENABLE is not, so it cannot be determined whether the fence was on".into() } else { "the fence is off (FENCE_ENABLE is 0)".into() });
    }
    let kind = needed(files, &["FENCE_TYPE"])?;
    if kind as i64 & 1 == 0 {
        return Err(format!("the fence has no highest altitude (FENCE_TYPE is {})", shown(kind)));
    }
    Ok(())
}

/// Whether the PX4 geofence does something. 0 is no action.
fn geofence_off(files: &[&File]) -> Option<String> {
    match needed(files, &["GF_ACTION"]) {
        Ok(v) if v == 0. => Some("the geofence does nothing (GF_ACTION is 0)".into()),
        Ok(_) => None,
        Err(e) => Some(e),
    }
}

/// How long the voltage has to be low before ArduPilot acts. 0 turns that check off.
fn low_timer(files: &[&File]) -> Result<Option<f64>, String> {
    match agreed(&values(files, &["BATT_LOW_TIMER"]))? {
        Some((_, v)) if v <= 0. => Err("BATT_LOW_TIMER is 0, which turns this check of the vehicle off".into()),
        other => Ok(other.map(|o| o.1)),
    }
}

fn low_with(files: &[&File]) -> (String, String) {
    let (mut behind, mut beside) = (String::new(), String::new());
    if let Ok(Some(v)) = low_timer(files) {
        behind = format!(" for {} s", shown(v));
        beside = format!(", BATT_LOW_TIMER = {} s", shown(v));
    }
    if values(files, &["BATT_FS_VOLTSRC"]).iter().any(|s| s.2 == Some(1.)) {
        beside += ", BATT_FS_VOLTSRC = 1 (the vehicle corrects the voltage for the load, and this limit is on the voltage as logged)";
    }
    (behind, beside)
}

fn pack_not(files: &[&File]) -> Option<String> {
    low_timer(files).err().or_else(|| one_battery(files)).or_else(|| no_curve(files, "Battery voltage"))
}

fn pack(v: f64) -> Option<Vec<String>> {
    (v > 1.).then(|| vec![format!("Battery voltage min >= {} V", shown(v))])
}

fn lean_not(files: &[&File]) -> Option<String> {
    no_curve(files, "Roll").or_else(|| no_curve(files, "Pitch"))
}

/// The angle between the vertical axis of the vehicle and that of the earth. A roll of 30 degrees with a pitch of 30 degrees is a tilt
/// of 41.4 degrees, so a limit on each of them alone would pass a tilt that is over the setting.
const TILT: &str = "deg(acos(cos(rad(Roll)) * cos(rad(Pitch))))";

/// An angle in degrees. Outside 1 to 90 it is not an angle in this unit, or it is off.
fn tilt(v: f64) -> Option<Vec<String>> {
    (1. ..=90.).contains(&v).then(|| vec![format!("{TILT} <= {} deg", shown(v))])
}

/// The same for a roll to both sides.
fn roll(v: f64) -> Option<Vec<String>> {
    (1. ..=90.).contains(&v).then(|| vec![format!("Roll -{0}..{0} deg", shown(v))])
}

fn up(v: f64) -> Option<Vec<String>> {
    (1. ..=90.).contains(&v).then(|| vec![format!("Pitch max <= {} deg", shown(v))])
}

fn down(v: f64) -> Option<Vec<String>> {
    (-90. ..=-1.).contains(&v).then(|| vec![format!("Pitch min >= {} deg", shown(v))])
}

const CENTI: &str = " hundredths of a degree";

/// The names whose values are in a finer unit than their limit: how many of it make one, and its words. ArduPlane has two names for
/// one angle, the old one in hundredths of a degree and the new one in degrees, so values are compared after this and not before.
fn own_unit(name: &str) -> Option<(f64, &'static str)> {
    match name {
        "ANGLE_MAX" | "LIM_ROLL_CD" | "LIM_PITCH_MAX" | "LIM_PITCH_MIN" => Some((100., CENTI)),
        "LOIT_SPEED" => Some((100., " cm/s")),
        _ => None,
    }
}

/// The value of a setting in the unit of its limit.
fn in_unit(name: &str, v: f64) -> f64 {
    own_unit(name).map_or(v, |u| v / u.0)
}

/// A setting, and a name that can be a newer one for it, with a unit that is not certain.
const NEWER: [(&str, &str); 2] = [("ANGLE_MAX", "ATC_ANGLE_MAX"), ("LOIT_SPEED", "LOIT_SPEED_MS")];

/// Why a setting is not used when a log of the folder has its newer name: the two values cannot be compared here, and a limit from one
/// of them would count for the logs with the other one too.
fn newer(files: &[&File], name: &str) -> Option<String> {
    let new = NEWER.iter().find(|n| n.0 == name)?.1;
    let f = files.iter().find(|f| has(f, new))?;
    Some(format!("{} has {new}, which can be a newer name of this setting, and Pilot does not know its unit. Compare the two values yourself", f.name))
}

const PLANE: &str = "The limit of the autopilot of a plane. Not every mode that a person flies uses it: Manual and Acro do not. Pilot checks it over the whole flight all the same. The vehicle can go a little over it for a moment.";
const FROM_HOME: &str = "The highest altitude that the fence allows, above the home. Altitude in a limit is above the takeoff: correct the number if the vehicle did not take off at its home.";

/// The mode that LOIT_SPEED is about.
const LOITER: &str = "Loiter";

fn loiter_not(files: &[&File]) -> Option<String> {
    let f = files.iter().find(|f| day::in_mode(&f.spans(false), &f.modes, LOITER).is_empty());
    f.map(|f| format!("{} has no flight in {LOITER}", f.name)).or_else(|| no_curve(files, "Ground speed"))
}

/// Why no log has a curve of this channel. A vehicle without a GPS has the settings of one too, and a limit on it could never
/// be checked.
fn no_curve(files: &[&File], name: &str) -> Option<String> {
    let all: Vec<&day::Channel> = files.iter().flat_map(|f| f.channels.iter()).filter(|c| day::kind(&c.name) == name).collect();
    if all.iter().any(|c| c.why.is_empty()) {
        return None;
    }
    Some(all.first().map_or_else(|| format!("no log has the channel {name}"), |c| c.why.trim_end_matches('.').to_string()))
}

/// A setting of the first battery says nothing of a second one, and `Battery voltage` in a limit means all of them.
fn one_battery(files: &[&File]) -> Option<String> {
    let two = files.iter().find(|f| f.channels.iter().any(|c| c.name == "Battery voltage 2"))?;
    Some(format!("{} has more than one battery, and this setting is for the first one only", two.name))
}

/// The signal that the guide uses for the charge that is left, from 0 to 1.
pub const REMAINING: &str = "battery_status.remaining";

fn charge_logged(files: &[&File]) -> Option<String> {
    if let Some(f) = files.iter().find(|f| f.no_charge) {
        return Some(format!("{REMAINING} in {} is never above 0, as if the vehicle did not know its charge", f.name));
    }
    let there = files.iter().any(|f| f.signals.iter().any(|s| s == REMAINING));
    if there { None } else { Some(format!("no log has {REMAINING}, the charge that is left")) }
}

fn charge(v: f64) -> Option<Vec<String>> {
    (v > 0. && v < 1.).then(|| vec![format!("{REMAINING} min >= {} no unit", shown(v))])
}

static RULES: [Rule; 18] = [
    Rule {
        of: "Roll and pitch",
        group: "lean",
        names: &["ANGLE_MAX"],
        unit: " degrees",
        says: "The largest lean angle that the autopilot asks for. It is the tilt of roll and pitch together, so the limit is on the angle calculated from both. The vehicle can go a little over it for a moment.",
        lines: tilt,
        not_for: tilt_not,
        with: alone,
    },
    Rule {
        of: "Roll and pitch",
        group: "lean",
        names: &["MPC_TILTMAX_AIR"],
        unit: " degrees",
        says: "The largest tilt that the autopilot asks for while it holds a speed or a position. Stabilized, Altitude and Acro do not use it. It is the tilt of roll and pitch together, so the limit is on the angle calculated from both. The vehicle can go a little over it for a moment.",
        lines: tilt,
        not_for: tilt_not,
        with: alone,
    },
    Rule { of: "Roll", group: "lean", names: &["FW_R_LIM", "ROLL_LIMIT_DEG", "LIM_ROLL_CD"], unit: " degrees", says: PLANE, lines: roll, not_for: |f| wings_not(f).or_else(|| no_curve(f, "Roll")), with: alone },
    Rule { of: "Pitch up", group: "lean", names: &["FW_P_LIM_MAX", "PTCH_LIM_MAX_DEG", "LIM_PITCH_MAX"], unit: " degrees", says: PLANE, lines: up, not_for: |f| wings_not(f).or_else(|| no_curve(f, "Pitch")), with: alone },
    Rule { of: "Pitch down", group: "lean", names: &["FW_P_LIM_MIN", "PTCH_LIM_MIN_DEG", "LIM_PITCH_MIN"], unit: " degrees", says: PLANE, lines: down, not_for: |f| wings_not(f).or_else(|| no_curve(f, "Pitch")), with: alone },
    Rule {
        of: "Altitude",
        group: "altitude",
        names: &["FENCE_ALT_MAX"],
        unit: " m",
        says: FROM_HOME,
        lines: |v| (v > 0.).then(|| vec![format!("Altitude max <= {} m", shown(v))]),
        not_for: |f| fence_on(f).err().or_else(|| no_curve(f, "Altitude")),
        with: alone,
    },
    Rule {
        of: "Altitude",
        group: "altitude",
        names: &["GF_MAX_VER_DIST"],
        unit: " m",
        says: FROM_HOME,
        // 0 turns it off.
        lines: |v| (v > 0.).then(|| vec![format!("Altitude max <= {} m", shown(v))]),
        not_for: |f| geofence_off(f).or_else(|| no_curve(f, "Altitude")),
        with: alone,
    },
    Rule {
        of: "Climb rate",
        group: "climb",
        names: &["MPC_Z_VEL_MAX_UP"],
        unit: " m/s",
        says: "The fastest climb that the autopilot asks for. The vehicle can go a little over it for a moment.",
        lines: |v| (v > 0.).then(|| vec![format!("Climb rate max <= {} m/s", shown(v))]),
        not_for: |f| hovers_not(f).or_else(|| no_curve(f, "Climb rate")),
        with: alone,
    },
    Rule {
        of: "Rate of descent",
        group: "descent",
        names: &["MPC_Z_VEL_MAX_DN"],
        unit: " m/s",
        says: "The fastest descent that the autopilot asks for. In a limit, a descent is a climb rate below 0. The vehicle can go a little over it for a moment.",
        lines: |v| (v > 0.).then(|| vec![format!("Climb rate min >= -{} m/s", shown(v))]),
        not_for: |f| hovers_not(f).or_else(|| no_curve(f, "Climb rate")),
        with: alone,
    },
    Rule {
        of: "Ground speed",
        group: "speed",
        names: &["MPC_XY_VEL_MAX"],
        unit: " m/s",
        says: "The highest speed that the autopilot asks for. The vehicle can go a little over it for a moment.",
        lines: |v| (v > 0.).then(|| vec![format!("Ground speed max <= {} m/s", shown(v))]),
        not_for: |f| hovers_not(f).or_else(|| no_curve(f, "Ground speed")),
        with: alone,
    },
    Rule {
        of: "Ground speed in Loiter",
        group: "speed",
        names: &["LOIT_SPEED"],
        unit: " m/s",
        says: "The highest speed that the autopilot allows in Loiter. The limit counts in Loiter only. The vehicle can go a little over it for a moment.",
        lines: |v| (v > 0.).then(|| vec![format!("Ground speed max <= {} m/s in {LOITER}", shown(v))]),
        not_for: loiter_not,
        with: alone,
    },
    Rule {
        of: "Battery voltage",
        group: "battery",
        names: &["BATT_LOW_VOLT"],
        unit: " V",
        says: "The voltage of the whole battery that the vehicle calls low. At full throttle a good battery can go below it for a moment.",
        lines: pack,
        not_for: pack_not,
        with: low_with,
    },
    Rule {
        of: "Critical battery voltage",
        group: "battery",
        names: &["BATT_CRT_VOLT"],
        unit: " V",
        says: "The voltage of the whole battery that the vehicle calls critical.",
        lines: pack,
        not_for: pack_not,
        with: low_with,
    },
    Rule {
        of: "Cell voltage",
        group: "battery",
        names: &["BAT1_V_EMPTY", "BAT_V_EMPTY"],
        unit: " V",
        says: "The voltage of one cell that the vehicle calls empty. At full throttle a good battery can go below it for a moment. When a log has only the pack, this limit can fail but not pass: one weak cell cannot be seen.",
        lines: |v| (v > 1.).then(|| vec![format!("Cell voltage min >= {} V", shown(v))]),
        not_for: |f| one_battery(f).or_else(|| no_curve(f, "Cell voltage")),
        with: alone,
    },
    Rule {
        of: "Low battery charge",
        group: "battery",
        names: &["BAT_LOW_THR"],
        unit: "",
        says: "The charge that the vehicle calls low, where 1 is full. The line is for the first battery only.",
        lines: charge,
        not_for: charge_logged,
        with: alone,
    },
    Rule {
        of: "Critical battery charge",
        group: "battery",
        names: &["BAT_CRIT_THR"],
        unit: "",
        says: "The charge that the vehicle calls critical, where 1 is full. The line is for the first battery only.",
        lines: charge,
        not_for: charge_logged,
        with: alone,
    },
    Rule {
        of: "Satellites",
        group: "satellites",
        names: &["EKF2_REQ_NSATS"],
        unit: "",
        says: "How many satellites the vehicle asks for before it uses the GPS.",
        lines: |v| (v >= 1.).then(|| vec![format!("Satellites min >= {}", shown(v))]),
        not_for: |f| no_curve(f, "Satellites"),
        with: alone,
    },
    Rule {
        of: "GPS horizontal accuracy",
        group: "gps",
        names: &["EKF2_REQ_EPH"],
        unit: " m",
        says: "The GPS horizontal accuracy that the vehicle asks for before it uses the GPS.",
        lines: |v| (v > 0.).then(|| vec![format!("GPS horizontal accuracy max <= {} m", shown(v))]),
        not_for: |f| no_curve(f, "GPS horizontal accuracy"),
        with: alone,
    },
];

/// A limit that many flyers want and that no rule fills.
const NEVER: (&str, &str) = ("Distance from takeoff", "limits.txt has no channel for it");

/// Settings that a rule reads beside its own.
const BESIDE: [&str; 6] = ["BATT_LOW_TIMER", "BATT_FS_VOLTSRC", "FENCE_ENABLE", "FENCE_AUTOENABLE", "FENCE_TYPE", "GF_ACTION"];

/// Settings of an angle or of a speed without a rule: a speed that is flown and not a limit, an airspeed, which has no channel with a
/// plain name, and an angle for some modes or with a name that not every version has.
const BY_HAND: [&str; 7] = ["ATC_ANGLE_MAX", "LOIT_SPEED_MS", "Q_ANGLE_MAX", "MPC_MAN_TILT_MAX", "WPNAV_SPEED", "AIRSPEED_MAX", "ARSPD_FBW_MAX"];

/// Settings that can hold a limit and that no rule reads. They are shown with their values, for the person who writes the line.
fn worth_a_look(f: &File, name: &str) -> bool {
    if RULES.iter().flat_map(|r| r.names).chain(&BESIDE).any(|n| *n == name) {
        return false;
    }
    name.starts_with("GF_") || name.starts_with("FENCE_") || name == "BAT_EMERGEN_THR" || BY_HAND.contains(&name) || name == "FW_AIRSPD_MAX" && mav_type(f) == Some(1) || name.starts_with("BATT") && (name.contains("_LOW_") || name.contains("_CRT_"))
}

/// One limit, and the setting that it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Filled {
    pub line: String,
    pub setting: &'static str,
    pub value: f64,
    /// "BATT_LOW_VOLT = 14.2 V. The voltage of ...".
    pub from: String,
}

/// What the settings of some logs give.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Start {
    pub limits: Vec<Filled>,
    /// The limits that are not filled, each with the reason.
    pub open: Vec<(String, String)>,
    /// Other settings that can hold a limit: "GF_ACTION = 2".
    pub others: Vec<String>,
    /// What may be missing or wrong in the settings themselves.
    pub notes: Vec<String>,
}

/// One value of a setting: the log, the name of the setting, and the value. None when it cannot be determined.
type Seen<'a> = (&'a str, &'static str, Option<f64>);

/// Every value that a setting has in these logs, also those that it was changed to while a log ran. A setting that begins with FW_
/// is that of a plane, and counts only in the log of one.
fn values<'a>(files: &[&'a File], names: &'static [&'static str]) -> Vec<Seen<'a>> {
    let mut out: Vec<Seen<'a>> = vec![];
    for f in files.iter().copied() {
        let lost = |n: &str| f.params_unread.iter().any(|p| p.as_str() == n);
        let Some(n) = names.iter().copied().find(|n| (f.params.contains_key(*n) || lost(*n)) && (!n.starts_with("FW_") || mav_type(f) == Some(1))) else { continue };
        let first = if lost(n) { None } else { f.params.get(n).copied() };
        out.push((f.name.as_str(), n, first));
        for c in f.changed.iter().filter(|c| c.name.as_str() == n) {
            out.push((f.name.as_str(), n, Some(c.to)));
        }
    }
    out
}

/// The one value that a setting has in all of these logs, as the log has it, with the name that it has there. None when no log has it. An
/// old and a new name in different units are one setting, so the values are compared in one unit.
fn agreed(seen: &[Seen]) -> Result<Option<(&'static str, f64)>, String> {
    let mut different: Vec<(&str, &'static str, f64)> = vec![];
    for (file, name, value) in seen.iter().copied() {
        let Some(v) = value else { return Err(format!("the value of {name} in {file} cannot be determined")) };
        if !different.iter().any(|d| same(in_unit(d.1, d.2), in_unit(name, v))) {
            different.push((file, name, v));
        }
    }
    if different.len() > 1 {
        let all: Vec<String> = different.iter().take(4).map(|(file, name, v)| format!("{name} = {}{} in {file}", shown(*v), own_unit(name).map_or("", |u| u.1))).collect();
        return Err(format!("the setting has more than one value: {}{}. Decide which one counts", all.join(", "), if different.len() > 4 { " and more" } else { "" }));
    }
    Ok(different.first().map(|d| (d.1, d.2)))
}

/// The limits of one rule, or why there are none.
fn fill(r: &'static Rule, seen: &[Seen], files: &[&File]) -> Result<Vec<Filled>, String> {
    let Some((name, v)) = agreed(seen)? else { return Err("no log has a value".into()) };
    let unit = own_unit(name).map_or(r.unit, |u| u.1);
    let lines = Some(in_unit(name, v)).filter(|v| v.is_finite()).and_then(r.lines).ok_or_else(|| format!("{name} is {}, which sets no limit", shown(v)))?;
    if let Some(why) = newer(files, name).or_else(|| (r.not_for)(files)) {
        return Err(format!("{name} is {}{unit}, and it cannot be used: {why}", shown(v)));
    }
    let with: BTreeSet<&str> = seen.iter().map(|s| s.0).collect();
    let part = if with.len() < files.len() { format!(" (only {} of the {} logs have it)", with.len(), files.len()) } else { String::new() };
    let (behind, beside) = (r.with)(files);
    let from = format!("{name} = {}{unit}{beside}{part}. {}", shown(v), r.says);
    Ok(lines.into_iter().map(|line| Filled { line: line + &behind, setting: name, value: v, from: from.clone() }).collect())
}

/// The limits that the settings in these logs give. A log that could not be read gives none, and a note says so.
pub fn starting(files: &[&File]) -> Start {
    let mut s = Start::default();
    for f in files {
        s.notes.extend(f.params_doubts.iter().cloned());
        s.notes.extend(f.refused.iter().map(|e| not_read(&format!("{}: {e}", f.name))));
    }
    let files: Vec<&File> = files.iter().copied().filter(|f| f.refused.is_none()).collect();
    if files.iter().all(|f| f.params.is_empty() && f.params_unread.is_empty()) {
        s.open.push(("Every limit".into(), "no log here has the settings of a vehicle".into()));
        return s;
    }
    // The settings that no log has, in the groups of the limits that they are for: the group, its limit in words, the names.
    let mut absent: Vec<(&str, &str, Vec<&str>)> = vec![];
    let mut said: Vec<&str> = vec![];
    for r in RULES.iter() {
        let seen = values(&files, r.names);
        if seen.is_empty() {
            match absent.iter_mut().find(|a| a.0 == r.group) {
                Some(a) => a.2.extend(r.names),
                None => absent.push((r.group, r.of, r.names.to_vec())),
            }
            continue;
        }
        said.push(r.group);
        match fill(r, &seen, &files) {
            Ok(l) => s.limits.extend(l),
            Err(why) => s.open.push((r.of.into(), why)),
        }
    }
    absent.retain(|a| !said.contains(&a.0));
    // One line for the two that nearly every log lacks together.
    let place = |all: &[(&str, &str, Vec<&str>)], g: &str| all.iter().position(|a| a.0 == g);
    if let (Some(_), Some(k)) = (place(&absent, "altitude"), place(&absent, "descent")) {
        let descent = absent.remove(k);
        if let Some(a) = absent.iter_mut().find(|a| a.0 == "altitude") {
            a.1 = "Altitude and rate of descent";
            a.2.extend(descent.2);
        }
    }
    for (_, of, names) in absent {
        s.open.push((of.into(), format!("no log here has a setting that Pilot reads for it ({})", names.join(" or "))));
    }
    s.open.push((NEVER.0.into(), NEVER.1.into()));
    let others: BTreeSet<String> = files.iter().flat_map(|f| f.params.iter().filter(move |(n, _)| worth_a_look(f, n))).map(|(n, v)| format!("{n} = {}", shown(*v))).collect();
    s.others = others.into_iter().collect();
    s
}

fn not_read(what: &str) -> String {
    format!("not read, so its settings are not known: {what}")
}

/// A line that `pilot flights` does not read as a limit, whatever stands in the name of a file or of a setting.
fn comment(words: &str) -> String {
    format!("# {}\n", words.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>())
}

impl Start {
    /// The same with only these limits, by their places in `limits`. The others are named as not filled.
    pub fn only(mut self, keep: &[usize]) -> Start {
        for (i, l) in std::mem::take(&mut self.limits).into_iter().enumerate() {
            if keep.contains(&i) {
                self.limits.push(l);
            } else {
                self.open.push((l.line, format!("it was offered from {} and not included", l.setting)));
            }
        }
        self
    }

    /// What could not be filled, one line each.
    pub fn missing(&self) -> Vec<String> {
        let mut v: Vec<String> = self.open.iter().map(|(of, why)| format!("Not filled: {of}. Reason: {why}.")).collect();
        if !self.others.is_empty() {
            v.push(format!("These settings can hold a limit too. Pilot did not turn them into one, so read them yourself: {}.", self.others.join(", ")));
        }
        v.extend(self.notes.iter().map(|n| format!("Note: {n}.")));
        v
    }

    /// The text of a limits.txt. `from` says which logs it was made from.
    pub fn text(&self, from: &str) -> String {
        let mut out = comment(TITLE);
        out += &comment(&format!("Made by Pilot from {from}. Each limit stands under the setting that it came from."));
        for l in &self.limits {
            out += &format!("\n{}{}\n", comment(&l.from), l.line);
        }
        out += "\n";
        for m in self.missing() {
            out += &comment(&m);
        }
        out
    }
}

fn is_there(to: &str) -> String {
    format!("{to} is there already, and Pilot never writes over it. Nothing was written. Give another name after --to")
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--to", "--take"], &["--json", "--list"])?;
    let src = a.file("limits needs a log or a folder of logs: pilot limits LOG_OR_FOLDER [--to limits.txt]")?;
    let (to, take) = (a.one("--to")?, a.all("--take"));
    if a.has("--list") && (to.is_some() || !take.is_empty()) {
        return Err("--list writes nothing. Run it alone, then give the numbers after --take and the file after --to".into());
    }
    if let Some(t) = to.filter(|t| Path::new(t).exists()) {
        return Err(is_there(t));
    }
    let path = std::path::absolute(src).map_err(|e| format!("{src}: {e}"))?;
    let mut skipped: Vec<String> = vec![];
    let files: Vec<File> = if path.is_dir() {
        let l = day::list(&path)?;
        skipped.extend(l.skipped.iter().cloned());
        l.logs.iter().map(|(p, n)| day::open(p, n, &[])).collect()
    } else {
        let name = path.file_name().map_or_else(|| src.to_string(), |n| n.to_string_lossy().into_owned());
        vec![day::open(&path, &name, &[])]
    };
    let refused: Vec<String> = files.iter().filter_map(|f| f.refused.as_ref().map(|e| format!("{}: {e}", f.name))).collect();
    if refused.len() == files.len() {
        return Err(format!("no log could be read, so there are no settings: {}", refused.join("; ")));
    }
    let all: Vec<&File> = files.iter().collect();
    let mut s = starting(&all);
    s.notes.extend(skipped.iter().map(|n| not_read(n)));
    if !take.is_empty() {
        let there = s.limits.len();
        let keep = take.iter().flat_map(|t| t.split(',')).map(str::trim).filter(|n| !n.is_empty()).map(|n| n.parse::<usize>().ok().filter(|n| (1..=there).contains(n)).map(|n| n - 1).ok_or_else(|| format!("there is no limit {n}. --list shows {there}, with their numbers"))).collect::<Result<Vec<usize>, String>>()?;
        if keep.is_empty() {
            return Err("--take needs the numbers that --list shows, such as --take 1,3".into());
        }
        s = s.only(&keep);
    }

    let from = path.file_name().map_or_else(|| src.to_string(), |n| n.to_string_lossy().into_owned());
    let text = s.text(&from);
    // The file has to be one that `pilot flights` reads, line for line.
    let (read, _) = day::limits(&text).map_err(|e| format!("Pilot made a limit that it cannot read, so nothing was written. This is a fault of Pilot: {e}"))?;
    if read.all.len() != s.limits.len() {
        return Err("Pilot made a file that it does not read as it was meant, so nothing was written. This is a fault of Pilot".into());
    }
    let code = if s.limits.is_empty() || !skipped.is_empty() || !refused.is_empty() { 5 } else { 0 };
    let written = to.filter(|_| !s.limits.is_empty());
    if let Some(t) = written {
        std::fs::File::create_new(t).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { is_there(t) } else { format!("{t} was not written: {e}") })?;
    }
    if a.has("--json") {
        let limits: Vec<serde_json::Value> = s.limits.iter().enumerate().map(|(i, l)| json!({"number": i + 1, "limit": l.line, "setting": l.setting, "value": l.value, "from": l.from})).collect();
        let open: Vec<serde_json::Value> = s.open.iter().map(|(of, why)| json!({"limit": of, "why": why})).collect();
        println!("{:#}", json!({"title": TITLE, "limits": limits, "not_filled": open, "other_settings": s.others, "notes": s.notes, "written_to": written, "text": if s.limits.is_empty() { None } else { Some(&text) }, "exit_code": code}));
        return Ok(code);
    }
    if s.limits.is_empty() {
        println!("Not checked: the settings in {from} give no limit, so nothing was written.");
        s.missing().iter().for_each(|m| println!("{m}"));
    } else if a.has("--list") {
        println!("The settings in {from} give {}. Nothing is written yet.", if s.limits.len() == 1 { "1 limit".to_string() } else { format!("{} limits", s.limits.len()) });
        s.limits.iter().enumerate().for_each(|(i, l)| println!("{:>3}  {}    from {}", i + 1, l.line, l.from));
        s.missing().iter().for_each(|m| println!("{m}"));
        println!("Write the ones that you accept: pilot limits \"{src}\" --take 1 --to limits.txt. More than one: --take 1,2");
    } else if let Some(t) = written {
        println!("Wrote {} to {t}. {TITLE}.", if s.limits.len() == 1 { "1 limit".to_string() } else { format!("{} limits", s.limits.len()) });
        s.limits.iter().for_each(|l| println!("  {}    from {}", l.line, l.from));
        s.missing().iter().for_each(|m| println!("{m}"));
        println!("Then `pilot flights FOLDER --limits {t}` holds a folder of logs against them.");
    } else {
        print!("{text}");
    }
    Ok(code)
}
