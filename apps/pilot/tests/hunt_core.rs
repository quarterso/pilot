//! Faults found by reading the code on 23 December. Every input and every answer here was worked out by hand first.

mod round9_common;
use round9_common::*;

use pilot::log::{FlightLog, Series};
use pilot::rocket::fly::Grade;
use quarter_report::Answer;

// ---- motor-current: a stall is a matter of size, forward and reverse ----

/// 10 Hz. 0 to 1.0 s: `first`. 1.1 to 3.0 s: `second`. Each row is current (A), speed (rpm), command (%).
fn motor(first: (f64, f64, f64), second: (f64, f64, f64)) -> String {
    let mut s = String::from("time (s),current (A),speed (rpm),command (%)\n");
    for i in 0..=30 {
        let (a, v, c) = if i <= 10 { first } else { second };
        s += &format!("{},{a},{v},{c}\n", i as f64 / 10.);
    }
    s
}

fn motor_run(log: &str, command_min: &str, speed_low: &str) -> (Option<i32>, String, serde_json::Value) {
    run(&["motor-current"], &[("m.csv", log)], &["m.csv", "--current", "current", "--continuous", "20 A", "--i2t", "400 A2s", "--speed", "speed", "--command", "command", "--stall-current", "15 A", "--command-min", command_min, "--speed-low", speed_low, "--stall-time", "0.5 s"])
}

// The motor stands from 1.1 s to 3.0 s at 18 A under a command of -80 %: 1.9 s of stall against 0.5 s allowed.
#[test]
fn a_stall_under_a_reverse_command_is_a_fail() {
    let (code, words, j) = motor_run(&motor((5., 3000., 50.), (18., 0., -80.)), "20 %", "500 rpm");
    assert_eq!(code, Some(3), "{words}");
    let c = check(&j, "Stall");
    assert_eq!(c["result"], "FAIL", "{words}");
    close(&c["value"], 1.9, 1e-9);
}

// 3000 rpm backwards is not a low speed. No size below zero can be a limit on a size.
#[test]
fn a_motor_that_spins_fast_in_reverse_is_not_stalled() {
    let log = motor((5., 3000., 50.), (18., -3000., 50.));
    let (code, words, j) = motor_run(&log, "20 %", "500 rpm");
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(check(&j, "Stall")["result"], "PASS", "{words}");
    assert_eq!(motor_run(&log, "20 %", "-500 rpm").0, Some(2));
    assert_eq!(motor_run(&log, "-20 %", "500 rpm").0, Some(2));
}

// ---- stop: a hole in the log after the stop command ----

fn stop_run(log: &str, at_speed: &str, max_distance: &str, max_time: &str) -> (Option<i32>, String, serde_json::Value) {
    run(&["stop"], &[("l.csv", log)], &["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", at_speed, "--max-distance", max_distance, "--max-time", max_time])
}

// 100 Hz at 1.5 m/s up to 1.01 s, the stop command at 1.01 s, then no rows until 3.00 s. In the hole of 1.99 s the robot
// could have gone 3 m. The trapezoid over it gives 1.5075 m and 2.0 s, inside 2 m and 2.5 s: that is no PASS.
#[test]
fn a_hole_right_after_the_stop_command_is_seen_with_few_samples() {
    let mut s = String::from("time,speed (m/s),stop_cmd\n");
    for i in 0..=101 {
        s += &format!("{},1.5,{}\n", i as f64 / 100., i32::from(i == 101));
    }
    for i in 300..=350 {
        s += &format!("{},0,1\n", i as f64 / 100.);
    }
    let (code, words, j) = stop_run(&s, "1.5 m/s", "2 m", "2.5 s");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap of 1.99 s"), "{words}");
    close(&j["distance_m"], 1.5075, 1e-9);
    close(&j["time_s"], 2.0, 1e-9);
    assert_eq!(check(&j, "Stopping distance")["result"], "Not checked");
    assert_eq!(check(&j, "Stopping time")["result"], "Not checked");
}

// 10 Hz. Standstill at 1.0 s, then nothing until 1.5 s: the 0.2 s that it must stand were not logged. 0.35 m and 0.6 s.
// A limit that is beaten stays a FAIL.
#[test]
fn a_hole_in_the_hold_time_is_seen() {
    let v = [1., 1., 1., 1., 1., 1., 0.8, 0.6, 0.4, 0.2, 0.];
    let mut s = String::from("time,speed (m/s),stop_cmd\n");
    for (i, v) in v.iter().enumerate() {
        s += &format!("{},{v},{}\n", i as f64 / 10., i32::from(i >= 5));
    }
    for i in 15..=25 {
        s += &format!("{},0,1\n", i as f64 / 10.);
    }
    let (code, words, _) = stop_run(&s, "1 m/s", "0.4 m", "0.7 s");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap of 0.5 s from 1 s"), "{words}");
    assert_eq!(stop_run(&s, "1 m/s", "0.3 m", "0.7 s").0, Some(3));
}

// ---- mission: an item with no place still has an altitude ----

fn wpl(items: &[(i64, f64, f64, f64)]) -> String {
    let mut s = String::from("QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t47\t8\t400\t1\n");
    for (i, (cmd, lat, lon, alt)) in items.iter().enumerate() {
        s += &format!("{}\t0\t3\t{cmd}\t0\t0\t0\t0\t{lat}\t{lon}\t{alt}\t1\n", i + 1);
    }
    s
}

// A takeoff with latitude 0 and longitude 0 climbs to 150 m over a ceiling of 120 m.
#[test]
fn a_takeoff_with_no_place_is_held_to_the_altitude_limits() {
    let m = wpl(&[(22, 0., 0., 150.), (16, 47.001, 8., 50.), (21, 47.002, 8., 0.)]);
    let ask = |extra: &[&str]| {
        let mut a = vec!["check", "f.waypoints", "--alt-frame", "relative"];
        a.extend_from_slice(extra);
        run(&["mission"], &[("f.waypoints", &m)], &a)
    };
    let (code, words, j) = ask(&["--alt-max", "120 m"]);
    assert_eq!(code, Some(3), "{words}");
    let c = check(&j, "Altitude limits");
    assert_eq!(c["result"], "FAIL", "{words}");
    close(&c["value"], 150., 1e-9);
    close(&c["margin"], -30., 1e-9);
    assert!(words.contains("item 1 is at 150 m"), "{words}");
    assert_eq!(ask(&["--alt-max", "150 m", "--alt-min", "40 m"]).0, Some(0));
    assert_eq!(ask(&["--alt-min", "60 m"]).0, Some(3));
}

// ---- mission convert and compare: the geofence and the rally points of a plan ----

fn plan(fence: serde_json::Value, rally: serde_json::Value) -> String {
    let item = |id: i64, cmd: i64, lat: f64, alt: f64| serde_json::json!({"type": "SimpleItem", "command": cmd, "frame": 3, "autoContinue": true, "doJumpId": id, "params": [0, 0, 0, 0, lat, 20.0, alt]});
    serde_json::json!({"fileType": "Plan", "version": 1, "groundStation": "made up",
        "mission": {"items": [item(1, 22, 10.0, 30.0), item(2, 21, 10.001, 0.0)], "version": 2, "plannedHomePosition": [10.0, 20.0, 100.0]},
        "geoFence": fence, "rallyPoints": rally})
    .to_string()
}

fn no_fence() -> serde_json::Value {
    serde_json::json!({"circles": [], "polygons": [], "version": 2})
}

fn a_fence(east: f64) -> serde_json::Value {
    serde_json::json!({"circles": [], "polygons": [{"inclusion": true, "version": 1, "polygon": [[9.99, 19.99], [10.01, 19.99], [10.0, east]]}], "version": 2})
}

fn no_rally() -> serde_json::Value {
    serde_json::json!({"points": [], "version": 2})
}

fn a_rally() -> serde_json::Value {
    serde_json::json!({"points": [[10.0005, 20.0, 50.0]], "version": 2})
}

#[test]
fn a_plan_with_a_fence_or_rally_points_is_not_written_as_a_waypoint_file() {
    for (fence, rally, want) in [
        (a_fence(20.01), a_rally(), "geofence"),
        (no_fence(), a_rally(), "rally point"),
        (serde_json::json!({"circles": [], "polygons": [], "breachReturn": [10.0, 20.0, 40.0], "version": 2}), no_rally(), "geofence"),
    ] {
        let d = folder();
        put(&d, &[("m.plan", &plan(fence, rally))]);
        let (code, words, _) = once(&d, &["mission"], &["convert", "m.plan", "m.waypoints"]);
        assert_eq!(code, Some(2), "{words}");
        assert!(words.contains(want), "{want}: {words}");
        assert!(!d.join("m.waypoints").exists(), "a file was written");
        // A plan keeps them.
        let (code, words, _) = once(&d, &["mission"], &["convert", "m.plan", "n.plan"]);
        assert_eq!(code, Some(0), "{words}");
        assert_eq!(once(&d, &["mission"], &["compare", "m.plan", "n.plan"]).0, Some(0));
    }
}

#[test]
fn compare_names_a_fence_and_rally_points_that_differ() {
    let d = folder();
    put(&d, &[("a.plan", &plan(a_fence(20.01), a_rally())), ("b.plan", &plan(a_fence(20.02), no_rally())), ("e.plan", &plan(no_fence(), no_rally()))]);
    let (code, words, _) = once(&d, &["mission"], &["compare", "a.plan", "b.plan"]);
    assert_eq!(code, Some(1), "{words}");
    assert!(words.contains("geofence") && words.contains("rally points"), "{words}");
    // A waypoint file has no fence: it is not the same as a plan that has one, and it is the same as one that has none.
    assert_eq!(once(&d, &["mission"], &["convert", "e.plan", "e.waypoints"]).0, Some(0));
    assert_eq!(once(&d, &["mission"], &["compare", "a.plan", "e.waypoints"]).0, Some(1));
    assert_eq!(once(&d, &["mission"], &["compare", "e.plan", "e.waypoints"]).0, Some(0));
}

// ---- book: a vehicle.toml that cannot be read ----

#[test]
fn a_vehicle_file_that_is_not_utf8_is_said_and_ends_with_2() {
    let text = "[[part]]\nname = \"Propellers\"\nsince = \"2026-11-01\"\nhours = 1\n";
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let mut latin = text.replace("Propellers", "Propellers 5X4").into_bytes();
    let at = latin.iter().position(|b| *b == b'X').unwrap();
    latin[at] = 0xD7;
    for (i, bytes) in [utf16, latin].into_iter().enumerate() {
        let d = folder();
        std::fs::write(d.join("2026-11-10.ulg"), pilot::sample::flight(6.5, 18.5, true)).unwrap();
        std::fs::write(d.join("vehicle.toml"), bytes).unwrap();
        let o = ask(&d, &["book"], &["."]);
        let words = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "case {i}: {words}");
        assert!(words.contains("vehicle.toml"), "case {i}: {words}");
    }
    // With no vehicle.toml there is nothing to hold, as before.
    let d = folder();
    std::fs::write(d.join("2026-11-10.ulg"), pilot::sample::flight(6.5, 18.5, true)).unwrap();
    assert_eq!(ask(&d, &["book"], &["."]).status.code(), Some(0));
}

// ---- rocket: a motor with no ejection charge ----

#[test]
fn a_plugged_motor_opens_no_parachute() {
    let sample = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")).unwrap();
    assert!(sample.contains("<delay>5.0</delay>") && sample.contains("<deployevent>ejection</deployevent>"));
    let flown = |text: &str| pilot::rocket::flown(text.as_bytes()).unwrap();
    let (_, _, launch, trip, checks) = flown(&sample.replace("<delay>5.0</delay>", "<delay>none</delay>"));
    assert_eq!(launch.delay, None);
    assert!(trip.eject.is_none(), "{:?}", trip.eject);
    assert!(checks.iter().any(|c| c.grade == Grade::Stop && c.title == "No parachute is deployed"), "{checks:#?}");
    // The delay of the file is flown, and a file that says nothing of it gets one of the delays the motor is sold with.
    assert_eq!(flown(&sample).2.delay, Some(5.));
    assert!(flown(&sample.replace("<delay>5.0</delay>", "")).2.delay.is_some());
}

// ---- track: a unit in the heading of a table ----

fn table(head: &str, n: usize, rate: f64, row: impl Fn(f64) -> String) -> FlightLog {
    let mut s = format!("{head}\n");
    for i in 0..n {
        let t = i as f64 / rate;
        s += &format!("{t},{}\n", row(t));
    }
    pilot::log::read_bytes(s.as_bytes(), None).unwrap()
}

fn track_of(spec: &str, log: &FlightLog) -> (Answer, Option<f64>) {
    let spec = pilot::track::read(spec).unwrap();
    let v = pilot::track::verdicts(&spec, &pilot::track::run(&spec, log)).remove(0);
    (v.answer, v.value)
}

fn worst(measured: &str, setpoint: &str) -> String {
    format!("Axis: Roll | measured = {measured} | setpoint = {setpoint}\nSpan: whole record\nWorst error <= 10 deg\n")
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-6), "{a:?} is not {b}");
}

// A steady error of 0.5 rad is 28.6479 degrees, over a limit of 10.
#[test]
fn a_heading_in_radians_is_turned_into_degrees() {
    for (m, s) in [("roll (rad)", "roll_sp (rad)"), ("roll [rad]", "roll_sp [rad]")] {
        let l = table(&format!("time (s),{m},{s}"), 101, 10., |_| "0.5,0".into());
        let (answer, value) = track_of(&worst(m, s), &l);
        assert_eq!(answer.word(), "FAIL", "{m}: {answer:?}");
        near(value, 0.5 * 180. / std::f64::consts::PI);
    }
    // Degrees stay degrees, and a heading with a unit that is no angle is not judged.
    let l = table("time (s),roll (deg),roll_sp (deg)", 101, 10., |_| "0.5,0".into());
    near(track_of(&worst("roll (deg)", "roll_sp (deg)"), &l).1, 0.5);
    let l = table("time (s),roll (deg/s),roll_sp (deg/s)", 101, 10., |_| "0.5,0".into());
    let (answer, _) = track_of(&worst("roll (deg/s)", "roll_sp (deg/s)"), &l);
    assert!(matches!(&answer, Answer::NotChecked(w) if w.contains("not an angle")), "{answer:?}");
}

fn series(signals: &[(&str, Vec<f64>, Vec<f64>)]) -> FlightLog {
    let mut l = FlightLog::default();
    for (n, t, v) in signals {
        l.signals.insert(n.to_string(), Series { t: t.clone(), v: v.clone() });
    }
    l
}

// The setpoint goes from +179 to -179, two degrees through 180, and the measured angle goes with it: no error. The same
// in radians.
#[test]
fn a_setpoint_is_interpolated_the_short_way_round() {
    let (mt, mv) = (vec![0.025, 0.05, 0.075], vec![179.5, 180., -179.5]);
    let l = series(&[("yaw", mt.clone(), mv.clone()), ("yaw_sp", vec![0., 0.1], vec![179., -179.])]);
    let (answer, value) = track_of(&worst("yaw, deg", "yaw_sp, deg"), &l);
    assert_eq!(answer.word(), "PASS", "{answer:?}");
    near(value, 0.);
    let rad = |v: &[f64]| v.iter().map(|x| x.to_radians()).collect::<Vec<_>>();
    let mut l = series(&[("yaw", mt, rad(&mv)), ("yaw_sp", vec![0., 0.1], rad(&[179., -179.]))]);
    l.units.insert("yaw".into(), "rad".into());
    l.units.insert("yaw_sp".into(), "rad".into());
    near(track_of(&worst("yaw", "yaw_sp"), &l).1, 0.);
}

// The setpoint is silent from 10 s to 40 s while the angle goes on at 10 samples a second.
#[test]
fn a_hole_in_the_setpoint_is_not_checked() {
    let all: Vec<f64> = (0..=500).map(|i| i as f64 / 10.).collect();
    let sp: Vec<f64> = all.iter().copied().filter(|t| *t <= 10. || *t >= 40.).collect();
    let zeros = |n: usize| vec![0.; n];
    let l = series(&[("roll", all.clone(), zeros(all.len())), ("want", sp.clone(), zeros(sp.len()))]);
    let (answer, _) = track_of(&worst("roll, deg", "want, deg"), &l);
    assert!(matches!(&answer, Answer::NotChecked(w) if w.contains("setpoint has a gap of 30 s from 10 s")), "{answer:?}");
    // A Span before the hole does not use it.
    let spec = worst("roll, deg", "want, deg").replace("whole record", "0 s to 9 s");
    assert_eq!(track_of(&spec, &l).0.word(), "PASS");
}

// ---- vibe: a unit in the heading of a table ----

fn vibe_of(sensor: &str, limit: &str, log: &FlightLog) -> (Answer, Option<f64>) {
    let spec = pilot::vibe::read(&format!("Sensor: Accel | {sensor}\nSpan: whole record\n{limit}\n")).unwrap();
    let v = pilot::vibe::verdicts(&spec, &pilot::vibe::run(&spec, log)).remove(0);
    (v.answer, v.value)
}

// 400 samples a second, a sine of 50 Hz and 0.5 g: the RMS is 0.5 g / sqrt 2 = 0.35355 g = 3.46717 m/s2, over 0.1 g.
#[test]
fn a_heading_in_g_is_turned_into_metres_a_second_squared() {
    let sine = |head: &str| table(&format!("time (s),{head}"), 1600, 400., |t| format!("{}", 0.5 * (std::f64::consts::TAU * 50. * t).sin()));
    let rms = 0.5 * 9.80665 / 2f64.sqrt();
    for (head, name) in [("az (g)", "az (g)"), ("az [G]", "az [G]"), ("\"az, g\"", "az, g")] {
        let l = sine(head);
        let (answer, value) = vibe_of(name, "RMS <= 0.1 g", &l);
        assert_eq!(answer.word(), "FAIL", "{head}: {answer:?}");
        near(value, rms);
        near(vibe_of(name, "Peak <= 1 g", &l).1, 0.5 * 9.80665);
    }
    // m/s2 in the heading is the number as it stands.
    near(vibe_of("az (m/s2)", "RMS <= 0.1 g", &sine("az (m/s2)")).1, 0.5 / 2f64.sqrt());
    // Another unit is not judged.
    for name in ["az (cm/s2)", "az (deg/s)"] {
        let (answer, _) = vibe_of(name, "RMS <= 0.1 g", &sine(name));
        assert!(matches!(&answer, Answer::NotChecked(w) if w.contains("not an acceleration")), "{name}: {answer:?}");
    }
}

// A field name that ends in its unit, as a PX4 or ROS topic has it.
#[test]
fn a_unit_at_the_end_of_a_field_name_is_read() {
    let l = table("time (s),roll_rad,roll_sp_rad", 101, 10., |_| "0.5,0".into());
    let (answer, value) = track_of(&worst("roll_rad", "roll_sp_rad"), &l);
    assert_eq!(answer.word(), "FAIL", "{answer:?}");
    near(value, 0.5 * 180. / std::f64::consts::PI);
    let l = table("time (s),az_g", 1600, 400., |t| format!("{}", 0.5 * (std::f64::consts::TAU * 50. * t).sin()));
    let (answer, value) = vibe_of("az_g", "RMS <= 0.1 g", &l);
    assert_eq!(answer.word(), "FAIL", "{answer:?}");
    near(value, 0.5 * 9.80665 / 2f64.sqrt());
}

#[test]
fn a_note_in_brackets_is_no_unit() {
    let l = table("time (s),roll (estimated),roll_sp (setpoint)", 101, 10., |_| "0.5,0".into());
    near(track_of(&worst("roll (estimated), deg", "roll_sp (setpoint), deg"), &l).1, 0.5);
}

#[test]
fn a_loiter_here_at_altitude_0_is_not_under_a_minimum() {
    let m = wpl(&[(22, 0., 0., 50.), (17, 0., 0., 0.), (16, 47.001, 8., 50.)]);
    let (_, words, j) = run(&["mission"], &[("f.waypoints", &m)], &["check", "f.waypoints", "--alt-frame", "relative", "--alt-min", "40 m"]);
    assert_eq!(check(&j, "Altitude limits")["result"], "PASS", "{words}");
    assert!(!words.contains("item 2 is at 0 m"), "{words}");
}
