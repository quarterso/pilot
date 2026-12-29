//! `pilot limits`: a first limits.txt from the vehicle's own settings. Every log is made here, so every expected line was
//! worked out by hand from the settings that were written into it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-vehicle-limits-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(d: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let f = d.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// (exit code, stdout, stderr)
fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// The limit on the tilt of roll and pitch together, as Pilot writes it.
fn tilt(most: &str) -> String {
    format!("deg(acos(cos(rad(Roll)) * cos(rad(Pitch)))) <= {most} deg")
}

/// The lines of a limits file that are limits.
fn limits(text: &str) -> Vec<&str> {
    text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

/// An ArduPilot log: ten seconds of roll, pitch and the voltage of `packs` batteries, and settings at (microseconds).
fn bin(packs: u8, parms: &[(u64, &str, f32)]) -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 10, 3 + 8 + 4, "ATT", "Qcc", "TimeUS,Roll,Pitch");
    fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
    fmt(&mut v, 13, 3 + 8 + 1 + 4, "BAT", "QBf", "TimeUS,Instance,Volt");
    for (t, n, x) in parms {
        let mut b = t.to_le_bytes().to_vec();
        let mut name = n.as_bytes().to_vec();
        name.resize(16, 0);
        b.extend(name);
        b.extend(x.to_le_bytes());
        message(&mut v, 11, &b);
    }
    for i in 0..10u64 {
        let t = (10_000_000 + i * 1_000_000).to_le_bytes();
        let mut b = t.to_vec();
        for x in [100i16 * i as i16, -20] {
            b.extend(x.to_le_bytes());
        }
        message(&mut v, 10, &b);
        for n in 0..packs {
            let mut b = t.to_vec();
            b.push(n);
            b.extend((16.8f32 - i as f32 * 0.1).to_le_bytes());
            message(&mut v, 13, &b);
        }
    }
    v
}

/// A PX4 log: ten seconds of a battery with the charge that is left, from 0.9 down, at 5 m/s over the ground, and settings.
fn ulg(params: &[(&str, f32)]) -> Vec<u8> {
    ulg_as(params, 0.9, true)
}

/// The same with another charge at the start, and without a speed when it has no position.
fn ulg_as(params: &[(&str, f32)], charge: f32, moves: bool) -> Vec<u8> {
    use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};
    let mut v = header(0);
    msg(&mut v, b'F', b"battery_status:uint64_t timestamp;float voltage_v;float remaining;");
    msg(&mut v, b'F', b"vehicle_local_position:uint64_t timestamp;float vx;float vy;");
    info_str(&mut v, "sys_name", "PX4");
    for (n, x) in params {
        param(&mut v, n, *x);
    }
    subscribe(&mut v, 0, 1, "battery_status");
    if moves {
        subscribe(&mut v, 0, 2, "vehicle_local_position");
    }
    for i in 0..=10u64 {
        let mut b = (i * 1_000_000).to_le_bytes().to_vec();
        b.extend((16.4f32 - i as f32 * 0.05).to_le_bytes());
        b.extend((charge - i as f32 * 0.01).to_le_bytes());
        data(&mut v, 1, &b);
        if moves {
            let mut b = (i * 1_000_000).to_le_bytes().to_vec();
            b.extend(3f32.to_le_bytes());
            b.extend(4f32.to_le_bytes());
            data(&mut v, 2, &b);
        }
    }
    v
}

/// The normal example flight has 3 m/s, 4 cells, 3.5 V a cell, 6 satellites and 3 m in its settings: four limits, each under
/// its setting. The flight climbs 18 m in 10 s, at most 1.5 * 18 / 10 = 2.7 m/s. Its battery stays over 14.4 V, 3.6 V a cell,
/// with 14 satellites at about 0.8 m. So three pass. The log has only the pack, so one weak cell cannot be seen and the limit on
/// a cell is Not checked.
#[test]
fn a_px4_flight_gets_the_limits_of_its_settings_and_is_held_against_them() {
    let d = dir();
    let log = put(&d, "one.ulg", &pilot::sample::flight(6.5, 18., false));
    let to = d.join("limits.txt");
    let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let text = std::fs::read_to_string(&to).unwrap();
    assert_eq!(limits(&text), ["Climb rate max <= 3 m/s", "Cell voltage min >= 3.5 V", "Satellites min >= 6", "GPS horizontal accuracy max <= 3 m"], "{text}");
    let all: Vec<&str> = text.lines().collect();
    assert_eq!(all[0], "# These are the vehicle's own settings. A person has to read every line before use");
    let at = all.iter().position(|l| *l == "Climb rate max <= 3 m/s").unwrap();
    assert!(all[at - 1].starts_with("# MPC_Z_VEL_MAX_UP = 3 m/s. "), "{text}");
    let at = all.iter().position(|l| *l == "Cell voltage min >= 3.5 V").unwrap();
    assert!(all[at - 1].starts_with("# BAT1_V_EMPTY = 3.5 V. "), "{text}");
    for open in ["Roll and pitch", "Ground speed", "Altitude and rate of descent", "Distance from takeoff"] {
        assert!(text.contains(&format!("# Not filled: {open}. Reason: ")), "{open}: {text}");
    }
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(5), "{out}{err}");
    assert_eq!(out.lines().filter(|l| l.starts_with("[PASS]")).count(), 3, "{out}");
    assert!(out.lines().any(|l| l.starts_with("[not checked]") && l.contains("Cell voltage min") && l.contains("one weak cell cannot be seen")), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// The other example flight sags under 3.5 V a cell in the air, from about 59.5 s. The limit is that of the setting and not
/// of what was flown, so this flight fails it.
#[test]
fn a_flight_beyond_its_own_settings_fails_the_limits_made_from_it() {
    let d = dir();
    let log = put(&d, "bad.ulg", &pilot::sample::flight(6.5, 18., true));
    let to = d.join("limits.txt");
    assert_eq!(pilot(&["limits", s(&log), "--to", s(&to)]).0, Some(0));
    assert!(limits(&std::fs::read_to_string(&to).unwrap()).contains(&"Cell voltage min >= 3.5 V"));
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(3), "{out}{err}");
    assert!(out.lines().any(|l| l.starts_with("[FAIL]") && l.contains("Cell voltage")), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// 4500 hundredths of a degree are 45 degrees. 14.2 V is for the whole battery. A setting whose name begins with FENCE_ (this
/// name is made up) is shown with its value and becomes no limit.
#[test]
fn an_ardupilot_log_gets_its_lean_angle_and_battery_and_shows_its_fence() {
    let d = dir();
    let log = put(&d, "a.bin", &bin(1, &[(1, "ANGLE_MAX", 4500.), (1, "BATT_LOW_VOLT", 14.2), (1, "FENCE_MADE_UP", 120.)]));
    let (code, out, err) = pilot(&["limits", s(&log)]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(limits(&out), [tilt("45").as_str(), "Battery voltage min >= 14.2 V"], "{out}");
    assert_eq!(out.lines().filter(|l| l.starts_with("# ANGLE_MAX = 4500 hundredths of a degree. ")).count(), 1, "above its line: {out}");
    assert!(out.contains("# BATT_LOW_VOLT = 14.2 V. "), "{out}");
    assert!(out.lines().any(|l| l.starts_with("# These settings can hold a limit too.") && l.contains("FENCE_MADE_UP = 120")), "{out}");
    let (code, out, _) = pilot(&["limits", s(&log), "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, j["exit_code"].as_i64(), j["limits"].as_array().unwrap().len()), (Some(0), Some(0), 2));
    assert_eq!(j["limits"][0]["value"].as_f64(), Some(4500.), "the value as the log has it");
    assert_eq!((j["limits"][1]["setting"].as_str(), j["limits"][1]["limit"].as_str()), (Some("BATT_LOW_VOLT"), Some("Battery voltage min >= 14.2 V")));
    std::fs::remove_dir_all(&d).ok();
}

/// 0 V means that the failsafe is off, and 45 is no angle in hundredths of a degree that a vehicle flies with (0.45 degrees).
/// Nothing is left, so no file is written and the answer is Not checked.
#[test]
fn settings_that_are_off_give_no_limit_and_no_file() {
    let d = dir();
    let log = put(&d, "off.bin", &bin(1, &[(1, "ANGLE_MAX", 45.), (1, "BATT_LOW_VOLT", 0.)]));
    let to = d.join("limits.txt");
    let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
    assert_eq!(code, Some(5), "{out}{err}");
    assert!(out.starts_with("Not checked: ") && out.contains("BATT_LOW_VOLT is 0, which sets no limit") && out.contains("ANGLE_MAX is 45, which sets no limit"), "{out}");
    assert!(!to.exists(), "a file without a limit helps nobody");
    let (code, out, _) = pilot(&["limits", s(&log), "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(code == Some(5) && j["exit_code"] == 5 && j["limits"].as_array().unwrap().is_empty() && j["text"].is_null() && j["written_to"].is_null(), "{out}");
    // A table has no settings at all.
    let table = put(&d, "t.csv", b"time,alt_m\n0,1\n1,2\n2,3\n");
    let (code, out, _) = pilot(&["limits", s(&table)]);
    assert!(code == Some(5) && out.contains("no log here has the settings of a vehicle"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// 0.15 and 0.07 of the charge are left when PX4 warns. The log has the charge, and it does not have the number of cells (0 is
/// "not known"), so 3.6 V a cell cannot be used.
#[test]
fn the_charge_is_filled_and_a_cell_without_a_count_is_not() {
    let d = dir();
    let set = [("BAT1_N_CELLS", 0.), ("BAT1_V_EMPTY", 3.6), ("BAT_LOW_THR", 0.15), ("BAT_CRIT_THR", 0.07), ("MPC_XY_VEL_MAX", 12.)];
    let log = put(&d, "a.ulg", &ulg(&set));
    let (code, out, err) = pilot(&["limits", s(&log)]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(limits(&out), ["Ground speed max <= 12 m/s", "battery_status.remaining min >= 0.15 no unit", "battery_status.remaining min >= 0.07 no unit"], "{out}");
    assert!(out.lines().any(|l| l.starts_with("# Not filled: Cell voltage. Reason: BAT1_V_EMPTY is 3.6 V, and it cannot be used: ") && l.contains("number of battery cells")), "{out}");
    // With the count, 4, the cell is there too.
    let log = put(&d, "b.ulg", &ulg(&[("BAT1_N_CELLS", 4.), ("BAT1_V_EMPTY", 3.6)]));
    let (_, out, _) = pilot(&["limits", s(&log)]);
    assert_eq!(limits(&out), ["Cell voltage min >= 3.6 V"], "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// PX4 keeps the settings for a GPS and a speed also in a vehicle that has neither, and writes a charge of -1 when it does not
/// know it. A limit on those could never be checked, or would fail a good flight. The voltage of a cell is there, and is filled.
#[test]
fn a_setting_for_something_that_no_log_has_gives_no_limit() {
    let d = dir();
    let set = [("BAT1_N_CELLS", 4.), ("BAT1_V_EMPTY", 3.6), ("BAT_LOW_THR", 0.15), ("BAT_CRIT_THR", 0.07), ("EKF2_REQ_NSATS", 6.), ("EKF2_REQ_EPH", 3.), ("MPC_XY_VEL_MAX", 12.), ("MPC_Z_VEL_MAX_UP", 3.)];
    let log = put(&d, "indoors.ulg", &ulg_as(&set, -1., false));
    let (code, out, err) = pilot(&["limits", s(&log)]);
    assert_eq!((code, limits(&out)), (Some(0), vec!["Cell voltage min >= 3.6 V"]), "{out}{err}");
    for open in ["Satellites. Reason: EKF2_REQ_NSATS is 6, and it cannot be used: ", "GPS horizontal accuracy. Reason: EKF2_REQ_EPH is 3 m, and it", "Ground speed. Reason: MPC_XY_VEL_MAX is 12 m/s, and it", "Climb rate. Reason: MPC_Z_VEL_MAX_UP is 3 m/s, and it"] {
        assert!(out.contains(&format!("# Not filled: {open}")), "{open}: {out}");
    }
    assert!(out.contains("Low battery charge. Reason: BAT_LOW_THR is 0.15, and it cannot be used: battery_status.remaining in indoors.ulg is never above 0"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// One setting with two values: which one counts is for a person. In one log (14.2 V, then 13.8 V), and in a folder of three
/// example flights, where the last one has 4 m/s and the others 3 m/s. The settings that agree are filled.
#[test]
fn a_setting_with_two_values_gives_no_limit() {
    let d = dir();
    let log = put(&d, "a.bin", &bin(1, &[(1, "ANGLE_MAX", 3000.), (1, "BATT_LOW_VOLT", 14.2), (9_000_000, "BATT_LOW_VOLT", 13.8)]));
    let (code, out, _) = pilot(&["limits", s(&log)]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(limits(&out), [tilt("30").as_str()], "{out}");
    assert!(out.contains("more than one value: BATT_LOW_VOLT = 14.2 in a.bin, BATT_LOW_VOLT = 13.8 in a.bin"), "{out}");
    let day = pilot::examples::test_day(&d).unwrap();
    let (code, out, _) = pilot(&["limits", s(&day)]);
    assert_eq!((code, limits(&out)), (Some(0), vec!["Cell voltage min >= 3.5 V", "Satellites min >= 6", "GPS horizontal accuracy max <= 3 m"]), "{out}");
    assert!(out.contains("MPC_Z_VEL_MAX_UP = 3 in example-flight-1.ulg, MPC_Z_VEL_MAX_UP = 4 in example-flight-3.ulg"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// `Battery voltage` in a limit means every battery, and the setting is for the first.
#[test]
fn the_setting_of_one_battery_is_not_held_against_two() {
    let d = dir();
    let set = [(1, "ANGLE_MAX", 3000.), (1, "BATT_LOW_VOLT", 14.2)];
    let (_, out, _) = pilot(&["limits", s(&put(&d, "two.bin", &bin(2, &set)))]);
    assert_eq!(limits(&out), [tilt("30").as_str()], "{out}");
    assert!(out.contains("two.bin has more than one battery"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_file_that_is_there_is_never_written_over_and_bad_input_ends_with_2() {
    let d = dir();
    let log = put(&d, "a.bin", &bin(1, &[(1, "ANGLE_MAX", 3000.)]));
    let to = put(&d, "limits.txt", b"Roll -5..5 deg\n");
    let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
    assert!(code == Some(2) && out.is_empty() && err.contains("never writes over it"), "{out}{err}");
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "Roll -5..5 deg\n");
    assert_eq!(pilot(&["limits", s(&d.join("nowhere.bin"))]).0, Some(2));
    assert_eq!(pilot(&["limits", s(&log), "--what"]).0, Some(2));
    // A log in the folder that cannot be read: its settings are not known. The rest is written, and the answer is not clean.
    put(&d, "empty.ulg", b"");
    let other = d.join("other.txt");
    let (code, out, err) = pilot(&["limits", s(&d), "--to", s(&other)]);
    assert!(code == Some(5) && out.contains("empty.ulg"), "{out}{err}");
    let text = std::fs::read_to_string(&other).unwrap();
    assert_eq!(limits(&text), [tilt("30").as_str()]);
    assert!(text.lines().any(|l| l.starts_with("# Note: not read") && l.contains("empty.ulg")), "{text}");
    std::fs::remove_dir_all(&d).ok();
}

/// A folder without limits: `pilot flights` still ends with 5, and names the command. With a limits.txt it does not.
#[test]
fn a_day_without_limits_names_the_command() {
    let d = dir();
    put(&d, "a.bin", &bin(1, &[(1, "ANGLE_MAX", 3000.)]));
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert!(code == Some(5) && out.contains("There is no limits.txt in this folder.") && out.contains("pilot limits \""), "{out}{err}");
    let (code, out, _) = pilot(&["flights", s(&d), "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(code == Some(5) && j["next"].as_str().unwrap().contains("pilot limits \""), "{out}");
    // The question about one flight names it too.
    let (code, out, err) = pilot(&["flights", s(&d), "--since", "a.bin"]);
    assert!(code == Some(5) && out.contains("pilot limits \""), "{out}{err}");
    let (_, out, _) = pilot(&["flights", s(&d), "--since", "a.bin", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(j["next"].as_str().unwrap().contains("pilot limits \""), "{out}");
    put(&d, "limits.txt", b"over the whole log\nRoll -30..30 deg\n");
    let (_, out, _) = pilot(&["flights", s(&d)]);
    assert!(!out.contains("pilot limits"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// The example flight of a PX4 quad (made up) with more settings in it, and with another kind of vehicle in MAV_TYPE.
fn px4_with(more: &[(&str, f32)], mav_type: f32) -> Vec<u8> {
    use pilot::ulog::write::{header, param};
    let mut v = pilot::sample::flight(6.5, 18., false);
    let name = b"float MAV_TYPE";
    let at = v.windows(name.len()).position(|w| w == name).unwrap() + name.len();
    v[at..at + 4].copy_from_slice(&mav_type.to_le_bytes());
    let mut set = vec![];
    more.iter().for_each(|(n, x)| param(&mut set, n, *x));
    // Behind the header, where the settings of the flight are too. It has the same length for every start.
    let head = header(0).len();
    [&v[..head], &set[..], &v[head..]].concat()
}

/// An ArduPilot copter, made up: 60 s with ten rows a second, up at 10 s to 20 m, landed at 50 s, 4 m/s over the ground, all in one
/// flight mode. The battery has 16 V, and 13.9 V for `low` seconds from second 20.
fn copter(mode: u8, low: f64, parms: &[(&str, f32)]) -> Vec<u8> {
    leaning(mode, low, None, parms)
}

/// The same with this roll and pitch, in degrees, from 30 s to 31 s. Else it rolls by 5 degrees at most and pitches by 3.
fn leaning(mode: u8, low: f64, lean: Option<(i16, i16)>, parms: &[(&str, f32)]) -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 1, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
    fmt(&mut v, 2, 3 + 8 + 1, "EV", "QB", "TimeUS,Id");
    fmt(&mut v, 3, 3 + 8 + 2, "MODE", "QMB", "TimeUS,Mode,ModeNum");
    fmt(&mut v, 5, 3 + 8 + 4, "CTUN", "Qf", "TimeUS,Alt");
    fmt(&mut v, 6, 3 + 8 + 10, "GPS", "QBBff", "TimeUS,Status,NSats,Spd,VZ");
    fmt(&mut v, 10, 3 + 8 + 4, "ATT", "Qcc", "TimeUS,Roll,Pitch");
    fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
    fmt(&mut v, 13, 3 + 8 + 1 + 4, "BAT", "QBf", "TimeUS,Instance,Volt");
    let first = 1u64.to_le_bytes();
    let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
    words.resize(64, 0);
    message(&mut v, 1, &[&first[..], &words].concat());
    message(&mut v, 3, &[&first[..], &[mode, mode]].concat());
    for (n, x) in parms {
        let mut name = n.as_bytes().to_vec();
        name.resize(16, 0);
        message(&mut v, 11, &[&first[..], &name, &x.to_le_bytes()].concat());
    }
    for i in 0..=600u64 {
        let (t, us) = (i as f64 / 10., (i * 100_000).to_le_bytes());
        if i == 100 || i == 500 {
            message(&mut v, 2, &[&us[..], &[if i == 100 { 28 } else { 18 }]].concat());
        }
        let wave = t.sin() as f32;
        let high = ((t - 10.).min(50. - t) * 2.).clamp(0., 20.) as f32 + wave / 1000.;
        message(&mut v, 5, &[&us[..], &high.to_le_bytes()].concat());
        message(&mut v, 6, &[&us[..], &[3, 12], &(4. + wave).to_le_bytes(), &(wave / 10.).to_le_bytes()].concat());
        let (roll, pitch) = lean.filter(|_| (300..=310).contains(&i)).map_or(((500. * wave) as i16, (300. * wave) as i16), |(r, p)| (r * 100, p * 100));
        message(&mut v, 10, &[&us[..], &roll.to_le_bytes(), &pitch.to_le_bytes()].concat());
        let volt: f32 = if t >= 20. && t < 20. + low { 13.9 } else { 16. + wave / 100. };
        message(&mut v, 13, &[&us[..], &[0], &volt.to_le_bytes()].concat());
    }
    v
}

/// Tilt, height and descent of a PX4 quad. The meanings are those of the PX4 parameter reference: MPC_TILTMAX_AIR in degrees,
/// MPC_Z_VEL_MAX_DN in m/s and above 0, GF_MAX_VER_DIST in m above the home, GF_ACTION 2 is an action. The flight comes down 18 m in
/// 13 s, at most 1.5 * 18 / 13 = 2.08 m/s, so it fails 1.5 m/s, and it stays under 20 m.
#[test]
fn a_px4_quad_gets_its_tilt_its_height_and_its_descent() {
    let d = dir();
    let set = [("MPC_TILTMAX_AIR", 35.), ("MPC_Z_VEL_MAX_DN", 1.5), ("GF_ACTION", 2.), ("GF_MAX_VER_DIST", 20.)];
    let log = put(&d, "one.ulg", &px4_with(&set, 2.));
    let to = d.join("limits.txt");
    let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let text = std::fs::read_to_string(&to).unwrap();
    assert_eq!(limits(&text), [tilt("35").as_str(), "Altitude max <= 20 m", "Climb rate max <= 3 m/s", "Climb rate min >= -1.5 m/s", "Cell voltage min >= 3.5 V", "Satellites min >= 6", "GPS horizontal accuracy max <= 3 m"], "{text}");
    for from in ["# MPC_TILTMAX_AIR = 35 degrees. ", "# GF_MAX_VER_DIST = 20 m. ", "# MPC_Z_VEL_MAX_DN = 1.5 m/s. "] {
        assert!(text.contains(from), "{from}: {text}");
    }
    assert!(!text.contains("Not filled: Altitude") && !text.contains("Not filled: Roll and pitch"), "what is filled is not called missing: {text}");
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(3), "{out}{err}");
    assert_eq!(out.lines().filter(|l| l.starts_with("[FAIL]")).count(), 1, "{out}");
    assert!(out.lines().any(|l| l.starts_with("[FAIL]") && l.contains("Climb rate")) && out.lines().any(|l| l.starts_with("[PASS]") && l.contains("Altitude")), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// 0 in GF_ACTION is no action, 0 in GF_MAX_VER_DIST is no height, and without GF_ACTION it is not known.
#[test]
fn a_px4_geofence_that_does_nothing_gives_no_height() {
    let d = dir();
    for (n, set, why) in [
        (0, vec![("GF_ACTION", 0.), ("GF_MAX_VER_DIST", 20.)], "GF_MAX_VER_DIST is 20 m, and it cannot be used: the geofence does nothing (GF_ACTION is 0)"),
        (1, vec![("GF_ACTION", 2.), ("GF_MAX_VER_DIST", 0.)], "GF_MAX_VER_DIST is 0, which sets no limit"),
        (2, vec![("GF_MAX_VER_DIST", 20.)], "no log has GF_ACTION"),
    ] {
        let (_, out, err) = pilot(&["limits", s(&put(&d, &format!("{n}.ulg"), &px4_with(&set, 2.)))]);
        assert!(!limits(&out).iter().any(|l| l.contains("Altitude")) && out.contains(&format!("# Not filled: Altitude. Reason: {}", if n == 2 { "GF_MAX_VER_DIST is 20 m" } else { why })) && out.contains(why), "{why}: {out}{err}");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// MAV_TYPE 1 is a plane and 2 is a quad (MAVLink, MAV_TYPE). A plane has the settings of a multirotor in its log too, and a quad
/// those of a plane: neither uses them.
#[test]
fn a_plane_gets_the_limits_of_a_plane_and_a_quad_does_not() {
    let d = dir();
    let set = [("MPC_TILTMAX_AIR", 35.), ("FW_R_LIM", 50.), ("FW_P_LIM_MAX", 30.), ("FW_P_LIM_MIN", -15.)];
    let (_, out, _) = pilot(&["limits", s(&put(&d, "plane.ulg", &px4_with(&set, 1.)))]);
    let of = |out: &str| limits(out).into_iter().filter(|l| l.contains("Roll") || l.contains("Pitch") || l.starts_with("Climb")).map(String::from).collect::<Vec<_>>();
    assert_eq!(of(&out), ["Roll -50..50 deg", "Pitch max <= 30 deg", "Pitch min >= -15 deg"], "{out}");
    assert!(out.contains("MPC_TILTMAX_AIR is 35 degrees, and it cannot be used: it is for a multirotor"), "{out}");
    let (_, out, _) = pilot(&["limits", s(&put(&d, "quad.ulg", &px4_with(&set, 2.)))]);
    assert_eq!(of(&out), [tilt("35").as_str(), "Climb rate max <= 3 m/s"], "{out}");
    // Both logs in one folder: neither kind of angle counts for both, so the quad cannot pass on the angles of the plane.
    let (_, out, err) = pilot(&["limits", s(&d)]);
    assert_eq!(of(&out), Vec::<String>::new(), "{out}{err}");
    assert!(out.contains("it is for a plane, and the MAV_TYPE in quad.ulg"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// ArduPlane 4.4 wrote its angles in hundredths of a degree, and 4.5 writes them in degrees under other names: 4500 is 45.
#[test]
fn both_names_of_the_angles_of_an_arduplane_give_the_same_limits() {
    let d = dir();
    let old = bin(1, &[(1, "LIM_ROLL_CD", 4500.), (1, "LIM_PITCH_MAX", 2000.), (1, "LIM_PITCH_MIN", -2500.)]);
    let new = bin(1, &[(1, "ROLL_LIMIT_DEG", 45.), (1, "PTCH_LIM_MAX_DEG", 20.), (1, "PTCH_LIM_MIN_DEG", -25.)]);
    for (name, log) in [("old.bin", old), ("new.bin", new)] {
        let (code, out, err) = pilot(&["limits", s(&put(&d, name, &log))]);
        assert_eq!((code, limits(&out)), (Some(0), vec!["Roll -45..45 deg", "Pitch max <= 20 deg", "Pitch min >= -25 deg"]), "{name}: {out}{err}");
    }
    // A folder with both logs: the same value under two names is one limit, and every log has it.
    let (code, out, err) = pilot(&["limits", s(&d)]);
    assert_eq!((code, limits(&out)), (Some(0), vec!["Roll -45..45 deg", "Pitch max <= 20 deg", "Pitch min >= -25 deg"]), "{out}{err}");
    assert!(!out.contains("(only 1 of the 2 logs"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// The roll limit is 4500 hundredths of a degree in the older log and 30 degrees in the newer one. The first alone would pass a roll of
/// 40 degrees in the newer log. The pitch limits of 20 and -25 degrees agree, so they are offered.
#[test]
fn an_arduplane_with_two_values_under_its_old_and_its_new_name_gives_no_limit() {
    let d = dir();
    put(&d, "a.bin", &bin(1, &[(1, "LIM_ROLL_CD", 4500.), (1, "LIM_PITCH_MAX", 2000.), (1, "LIM_PITCH_MIN", -2500.)]));
    put(&d, "b.bin", &bin(1, &[(1, "ROLL_LIMIT_DEG", 30.), (1, "PTCH_LIM_MAX_DEG", 20.), (1, "PTCH_LIM_MIN_DEG", -25.)]));
    let (code, out, err) = pilot(&["limits", s(&d)]);
    assert_eq!((code, limits(&out)), (Some(0), vec!["Pitch max <= 20 deg", "Pitch min >= -25 deg"]), "{out}{err}");
    assert!(out.contains("# Not filled: Roll. Reason: the setting has more than one value: LIM_ROLL_CD = 4500 hundredths of a degree in a.bin, ROLL_LIMIT_DEG = 30 in b.bin"), "{out}");
    // The same for both angles of pitch.
    put(&d, "b.bin", &bin(1, &[(1, "ROLL_LIMIT_DEG", 45.), (1, "PTCH_LIM_MAX_DEG", 15.), (1, "PTCH_LIM_MIN_DEG", -20.)]));
    let (code, out, err) = pilot(&["limits", s(&d)]);
    assert_eq!((code, limits(&out)), (Some(0), vec!["Roll -45..45 deg"]), "{out}{err}");
    assert!(out.contains("LIM_PITCH_MAX = 2000 hundredths of a degree in a.bin, PTCH_LIM_MAX_DEG = 15 in b.bin") && out.contains("LIM_PITCH_MIN = -2500 hundredths of a degree in a.bin, PTCH_LIM_MIN_DEG = -20 in b.bin"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// ArduPilot logs have no MAV_TYPE. ANGLE_MAX is a setting of ArduCopter and ROLL_LIMIT_DEG one of ArduPlane. In a folder with both,
/// a copter that rolls by 40 degrees must not pass on the 45 of the plane, nor a plane on the tilt of the copter.
#[test]
fn an_arducopter_and_an_arduplane_in_one_folder_get_no_angle_limit() {
    let d = dir();
    put(&d, "copter.bin", &bin(1, &[(1, "ANGLE_MAX", 3000.)]));
    put(&d, "plane.bin", &bin(1, &[(1, "ROLL_LIMIT_DEG", 45.)]));
    let (code, out, err) = pilot(&["limits", s(&d)]);
    assert!(code == Some(5) && out.starts_with("Not checked:"), "{out}{err}");
    assert!(out.contains("it is for a multirotor, and plane.bin has the angle settings of a plane"), "{out}");
    assert!(out.contains("it is for a plane, and copter.bin has the angle setting of a multirotor"), "{out}");
    std::fs::remove_dir_all(&d).ok();
}

/// A log with a name that can be the newer one of a setting: its unit is not certain, so the values cannot be compared, and the setting
/// of the older log is not offered for both. Alone in its folder the older log gets its limit.
#[test]
fn a_setting_with_a_newer_name_in_a_different_log_gives_no_limit() {
    let d = dir();
    for (old, value, new, other, line) in [("ANGLE_MAX", 4500., "ATC_ANGLE_MAX", 30., tilt("45")), ("LOIT_SPEED", 1250., "LOIT_SPEED_MS", 8., "Ground speed max <= 12.5 m/s in Loiter".to_string())] {
        let a = put(&d, "a.bin", &copter(5, 0., &[(old, value)]));
        put(&d, "b.bin", &copter(5, 0., &[(new, other)]));
        // Without a limit the reasons are printed as they are, not as comments of a limits file.
        let (code, out, err) = pilot(&["limits", s(&d)]);
        assert!(code == Some(5) && out.starts_with("Not checked:") && !out.contains(&line), "{old}: {out}{err}");
        assert!(out.contains(&format!("b.bin has {new}, which can be a newer name of this setting")) && out.contains(&format!("{new} = {other}")), "{old}: {out}{err}");
        let (code, out, err) = pilot(&["limits", s(&a)]);
        assert_eq!((code, limits(&out)), (Some(0), vec![line.as_str()]), "{old}: {out}{err}");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// A tilt is acos(cos roll * cos pitch). For 30 and 30 degrees, to either side: cos 30 squared is 0.75, and acos 0.75 is 41.41 degrees.
/// That is over a setting of 35, although roll and pitch are each under it. It is under 45, and a roll of 30 alone is under 35.
#[test]
fn a_roll_and_a_pitch_together_are_held_against_the_largest_tilt() {
    for (lean, setting, value, fails) in [((30, 30), 3500., 41.41, true), ((30, -30), 3500., 41.41, true), ((30, 30), 4500., 41.41, false), ((-30, 0), 3500., 30., false)] {
        let d = dir();
        let log = put(&d, "a.bin", &leaning(5, 0., Some(lean), &[("ANGLE_MAX", setting)]));
        let to = d.join("limits.txt");
        let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
        assert_eq!(code, Some(0), "{out}{err}");
        let day = pilot::day::day(&d, pilot::day::limits(&std::fs::read_to_string(&to).unwrap()).unwrap()).unwrap();
        assert_eq!(day.verdicts.len(), 1, "one limit on both angles: {:?}", day.verdicts);
        let v = &day.verdicts[0];
        assert!((v.answer == pilot::day::Answer::Crossed) == fails && (v.answer == pilot::day::Answer::Held) != fails, "{lean:?}, {setting}: {v:?}");
        assert!(v.value.is_some_and(|x| (x - value).abs() < 0.01), "{lean:?}: {v:?}");
        let (code, out, err) = pilot(&["flights", s(&d)]);
        assert_eq!(code, Some(if fails { 3 } else { 0 }), "{out}{err}");
        std::fs::remove_dir_all(&d).ok();
    }
}

/// The same for a PX4 multirotor, whose attitude is a quaternion: MPC_TILTMAX_AIR is 35 degrees, with 30 degrees of roll and 30 of pitch
/// from second 4 to 6. The quaternion of a roll r and a pitch p without yaw is (cr cp, sr cp, cr sp, -sr sp), with c and s the cosine and
/// the sine of half the angle.
#[test]
fn a_px4_multirotor_that_tilts_over_its_setting_fails() {
    use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};
    let d = dir();
    let mut v = header(0);
    msg(&mut v, b'F', b"vehicle_attitude:uint64_t timestamp;float[4] q;");
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "MAV_TYPE", 2.);
    param(&mut v, "MPC_TILTMAX_AIR", 35.);
    subscribe(&mut v, 0, 1, "vehicle_attitude");
    for i in 0..=100u64 {
        let wave = (i as f32 / 10.).sin();
        let (r, p) = if (40..=60).contains(&i) { (30f32, 30f32) } else { (5. * wave, 3. * wave) };
        let ((sr, cr), (sp, cp)) = ((r.to_radians() / 2.).sin_cos(), (p.to_radians() / 2.).sin_cos());
        let mut b = (i * 100_000).to_le_bytes().to_vec();
        for x in [cr * cp, sr * cp, cr * sp, -sr * sp] {
            b.extend(x.to_le_bytes());
        }
        data(&mut v, 1, &b);
    }
    let (code, out, err) = pilot(&["limits", s(&put(&d, "a.ulg", &v))]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(limits(&out), [tilt("35").as_str()], "{out}{err}");
    let day = pilot::day::day(&d, pilot::day::limits(&format!("over the whole log\n{out}")).unwrap()).unwrap();
    let v = &day.verdicts[0];
    assert!(v.answer == pilot::day::Answer::Crossed && v.value.is_some_and(|x| (x - 41.41).abs() < 0.01), "{v:?}");
    std::fs::remove_dir_all(&d).ok();
}

const COPTER: [(&str, f32); 8] = [("ANGLE_MAX", 3000.), ("FENCE_ENABLE", 1.), ("FENCE_TYPE", 7.), ("FENCE_ALT_MAX", 100.), ("LOIT_SPEED", 1250.), ("BATT_LOW_VOLT", 14.2), ("BATT_LOW_TIMER", 10.), ("BATT_CRT_VOLT", 13.5)];

/// FENCE_TYPE 7 has bit 0, the highest altitude. LOIT_SPEED is in cm/s. ArduPilot acts on a low voltage that stays for more than
/// BATT_LOW_TIMER seconds (https://ardupilot.org/copter/docs/failsafe-battery.html: 10 s), so 9 s at 13.9 V pass and 11 s fail. The
/// critical voltage of 13.5 V is not reached.
#[test]
fn an_ardupilot_copter_gets_its_fence_its_loiter_speed_and_the_time_of_its_battery() {
    for (low, fails) in [(9., 0), (11., 1)] {
        let d = dir();
        let log = put(&d, "a.bin", &copter(5, low, &COPTER));
        let to = d.join("limits.txt");
        let (code, out, err) = pilot(&["limits", s(&log), "--to", s(&to)]);
        assert_eq!(code, Some(0), "{out}{err}");
        let text = std::fs::read_to_string(&to).unwrap();
        assert_eq!(limits(&text), [tilt("30").as_str(), "Altitude max <= 100 m", "Ground speed max <= 12.5 m/s in Loiter", "Battery voltage min >= 14.2 V for 10 s", "Battery voltage min >= 13.5 V for 10 s"], "{text}");
        assert!(text.contains("# BATT_LOW_VOLT = 14.2 V, BATT_LOW_TIMER = 10 s. "), "both settings are named: {text}");
        let (_, out, err) = pilot(&["flights", s(&d)]);
        let of = |mark: &str| out.lines().filter(|l| l.starts_with(mark) && l.contains("Battery voltage")).count();
        assert_eq!((of("[FAIL]"), of("[PASS]")), (fails, 2 - fails), "{low} s: {out}{err}");
        std::fs::remove_dir_all(&d).ok();
    }
}

/// Each setting beside the limit that turns it off or leaves it open. The last value written here takes the place of the one above.
#[test]
fn an_ardupilot_setting_that_is_off_beside_its_limit_gives_none() {
    let d = dir();
    let with = |change: &[(&str, f32)], without: &str| -> Vec<(&'static str, f32)> {
        let mut all: Vec<(&'static str, f32)> = COPTER.into_iter().filter(|p| p.0 != without).collect();
        for (n, v) in change {
            match all.iter_mut().find(|p| p.0 == *n) {
                Some(p) => p.1 = *v,
                None => all.push(("FENCE_AUTOENABLE", *v)),
            }
        }
        all
    };
    for (n, (mode, set, gone, why)) in [
        (5, with(&[("FENCE_ENABLE", 0.)], ""), "Altitude", "the fence is off (FENCE_ENABLE is 0)"),
        (5, with(&[("FENCE_ENABLE", 0.), ("FENCE_AUTOENABLE", 1.)], ""), "Altitude", "FENCE_ENABLE is 0 and FENCE_AUTOENABLE is not"),
        (5, with(&[("FENCE_TYPE", 6.)], ""), "Altitude", "the fence has no highest altitude (FENCE_TYPE is 6)"),
        (5, with(&[], "FENCE_TYPE"), "Altitude", "no log has FENCE_TYPE"),
        (5, with(&[("BATT_LOW_TIMER", 0.)], ""), "Battery voltage", "BATT_LOW_TIMER is 0, which turns this check of the vehicle off"),
        (3, with(&[], ""), "Ground speed", "has no flight in Loiter"),
    ].into_iter().enumerate() {
        let (code, out, err) = pilot(&["limits", s(&put(&d, &format!("{n}.bin"), &copter(mode, 0., &set)))]);
        assert_eq!(code, Some(0), "{why}: {out}{err}");
        assert!(!limits(&out).iter().any(|l| l.starts_with(gone)) && out.contains(why), "{why}: {out}");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// The list writes nothing. Two of three limits are taken by their numbers, and the file names the one between them and its setting.
#[test]
fn a_person_takes_the_limits_one_by_one() {
    let d = dir();
    let log = put(&d, "a.bin", &bin(1, &[(1, "ANGLE_MAX", 4500.), (1, "BATT_LOW_VOLT", 14.2), (1, "BATT_CRT_VOLT", 13.5)]));
    let (code, out, err) = pilot(&["limits", s(&log), "--list"]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.lines().any(|l| l.trim_start().starts_with("2  Battery voltage min >= 14.2 V") && l.contains("BATT_LOW_VOLT = 14.2 V")), "{out}");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "the list writes nothing");
    let to = d.join("limits.txt");
    let (code, out, err) = pilot(&["limits", s(&log), "--take", "1,3", "--to", s(&to)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let text = std::fs::read_to_string(&to).unwrap();
    assert_eq!(limits(&text), [tilt("45").as_str(), "Battery voltage min >= 13.5 V"], "{text}");
    assert!(text.contains("# Not filled: Battery voltage min >= 14.2 V. Reason: it was offered from BATT_LOW_VOLT and not included."), "{text}");
    let other = d.join("other.txt");
    for bad in [&["--take", "4"][..], &["--take", "0"], &["--take", "x"], &["--take", ","], &["--take", "1", "--list"], &["--list"]] {
        let (code, _, err) = pilot(&[&["limits", s(&log), "--to", s(&other)][..], bad].concat());
        assert!(code == Some(2) && !err.is_empty() && !other.exists(), "{bad:?}: {err}");
    }
    std::fs::remove_dir_all(&d).ok();
}
