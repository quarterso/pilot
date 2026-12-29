//! Round 4, row 70: `pilot wind`. By hand (wind FROM, course 360 = north, airspeed 100 kt):
//!   Wind from 090 at 20: the wind pushes west. sin(correction) = 20/100 * sin(90) = 0.2, correction 11.5370 deg, heading 011.5,
//!     ground speed = 100 cos(11.537) - 20 cos(90) = 97.9796 kt.
//!   Wind from 360 at 30: no correction, heading 000, ground speed 100 - 30 = 70. Wind from 180 at 20: ground speed 120.
//!   Wind from 090 at 120: sin = 1.2, cannot be held. Wind from 360 at 120: ground speed 100 - 120 < 0, cannot make the course.
//!   Wind from 090T at 20, course 360M, variation 10E: the course is 010 true, the wind is 80 deg off it, sin = 0.2 sin 80 =
//!     0.19696, correction 11.3593, heading 021.359 true = 011.359 magnetic, ground speed 100 cos(11.3593) - 20 cos 80 = 94.568.
//!   In m/s: 50 m/s with a wind of 10 m/s from 090: the same 11.537 deg, ground speed 48.9898 m/s.
//!   Back: airspeed 100 on heading 11.536959 true, track 360, ground speed 97.97959: wind east -20 north 0, from 090 at 20 kt.
//!   Heading 090, track 090, airspeed 100, ground speed 120: wind toward the east at 20, so FROM 270.

use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("wind").args(args).args(extra).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

fn close(a: &serde_json::Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < tol, "{a} is not {b}");
}

#[test]
fn forward_gives_the_heading_and_the_ground_speed() {
    let (code, words, j) = run(&["--wind-from", "090T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360T"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["heading_deg"]["true"], 11.5370, 1e-4);
    close(&j["correction_deg"], 11.5370, 1e-4);
    close(&j["ground_speed"], 97.9796, 1e-4);
    assert!(words.contains("fly heading 011.5T") && words.contains("to the right") && words.contains("blows FROM"), "{words}");
    let (_, _, j) = run(&["--wind-from", "360T", "--wind-speed", "30 kt", "--tas", "100 kt", "--course", "360T"]);
    close(&j["heading_deg"]["true"], 0., 1e-9);
    close(&j["ground_speed"], 70., 1e-9);
    let (_, _, j) = run(&["--wind-from", "180T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360T"]);
    close(&j["ground_speed"], 120., 1e-9);
    // From the west the correction is to the left and the heading is west of the course.
    let (_, words, j) = run(&["--wind-from", "270T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360T"]);
    close(&j["heading_deg"]["true"], 360. - 11.5370, 1e-4);
    assert!(words.contains("to the left"), "{words}");
    // In metres per second the answer is in metres per second.
    let (_, _, j) = run(&["--wind-from", "090T", "--wind-speed", "10 m/s", "--tas", "50 m/s", "--course", "360T"]);
    close(&j["ground_speed"], 48.9898, 1e-4);
    assert_eq!(j["unit"], "m/s");
}

#[test]
fn a_wind_that_cannot_be_held_is_said_and_ends_3() {
    for (from, speed, said) in [("090T", "120 kt", "cannot be held: the wind across the course is 120 kt"), ("090T", "100 kt", "cannot be held"), ("360T", "120 kt", "leaves no ground speed")] {
        let (code, words, j) = run(&["--wind-from", from, "--wind-speed", speed, "--tas", "100 kt", "--course", "360T"]);
        assert_eq!(code, Some(3), "{words}");
        assert!(words.contains(said), "{said} not in {words}");
        assert_eq!(j["checks"][0]["result"], "FAIL");
        assert!(j["ground_speed"].is_null(), "no speed is given for a course that cannot be held: {j}");
    }
}

#[test]
fn true_against_magnetic_is_stated_and_converted_with_the_variation() {
    let (code, words, j) = run(&["--wind-from", "090T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360M", "--variation", "10E"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["heading_deg"]["magnetic"], 11.3593, 1e-4);
    close(&j["heading_deg"]["true"], 21.3593, 1e-4);
    close(&j["ground_speed"], 94.5682, 1e-4);
    // West variation goes the other way: 10W makes the course 350 true.
    let (_, _, w) = run(&["--wind-from", "090T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360M", "--variation", "10W"]);
    close(&w["heading_deg"]["true"], (350. + w["correction_deg"].as_f64().unwrap()).rem_euclid(360.), 1e-9);
    // Mixed with no variation is refused, not guessed.
    let (code, words, _) = run(&["--wind-from", "090T", "--wind-speed", "20 kt", "--tas", "100 kt", "--course", "360M"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("--variation"), "{words}");
}

#[test]
fn back_gives_the_wind_from_heading_track_and_ground_speed() {
    let (code, words, j) = run(&["--tas", "100 kt", "--heading", "11.536959032815489T", "--track", "360T", "--gs", "97.97958971132712 kt"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["wind_from_deg"]["true"], 90., 1e-6);
    close(&j["wind_speed"], 20., 1e-6);
    assert!(words.contains("wind FROM 090.0T at 20 kt"), "{words}");
    let (_, _, j) = run(&["--tas", "100 kt", "--heading", "090T", "--track", "090T", "--gs", "120 kt"]);
    close(&j["wind_from_deg"]["true"], 270., 1e-9);
    close(&j["wind_speed"], 20., 1e-9);
    // Calm: no direction is made up.
    let (code, words, j) = run(&["--tas", "100 kt", "--heading", "090T", "--track", "090T", "--gs", "100 kt"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("calm") && j["wind_from_deg"].is_null(), "{words}");
    // Heading in magnetic, track in true, with the variation: heading 080M is 090T for 10E, so this is the case above.
    let (_, _, j) = run(&["--tas", "100 kt", "--heading", "080M", "--track", "090T", "--gs", "120 kt", "--variation", "10E"]);
    close(&j["wind_from_deg"]["magnetic"], 260., 1e-9);
    close(&j["wind_from_deg"]["true"], 270., 1e-9);
}

#[test]
fn back_without_the_ground_speed_is_refused_and_so_is_everything_unstated() {
    let bad = |args: &[&str], said: &str| {
        let (code, words, _) = run(args);
        assert_eq!(code, Some(2), "{args:?}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    bad(&["--tas", "100 kt", "--heading", "090T", "--track", "095T"], "ground speed is needed");
    bad(&["--tas", "100 kt", "--wind-from", "090", "--wind-speed", "20 kt", "--course", "360T"], "true or magnetic");
    bad(&["--tas", "100", "--wind-from", "090T", "--wind-speed", "20 kt", "--course", "360T"], "unit");
    bad(&["--wind-from", "090T", "--wind-speed", "20 kt", "--course", "360T"], "--tas");
    bad(&["--tas", "100 kt", "--wind-from", "090T", "--wind-speed", "20", "--course", "360T"], "no unit");
    bad(&["--tas", "100 kt", "--wind-from", "400T", "--wind-speed", "20 kt", "--course", "360T"], "0 to 360");
    bad(&["--tas", "100 kt", "--wind-from", "NaNT", "--wind-speed", "20 kt", "--course", "360T"], "not a direction");
    bad(&["--tas", "0 kt", "--wind-from", "090T", "--wind-speed", "20 kt", "--course", "360T"], "above 0");
    bad(&["--tas", "100 kt", "--wind-from", "090T", "--wind-speed", "-5 kt", "--course", "360T"], "0 or more");
    bad(&["--tas", "100 kt", "--wind-from", "090T", "--wind-speed", "5 kt", "--course", "360T", "--gs", "90 kt"], "not both");
    bad(&["--tas", "100 kt", "--wind-from", "090T", "--course", "360T"], "--wind-speed");
    bad(&["--tas", "100 kt"], "give the wind");
    bad(&["--tas", "100 kt", "--heading", "090T", "--track", "090T", "--gs", "100 kt", "--variation", "10"], "east or west");
}
