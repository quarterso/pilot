//! Round 8, row 162: `pilot stop`. The log is MADE BY THIS TEST (a made-up robot). 21 samples, t = 0.0 to 2.0 s in steps of 0.1 s.
//! speed (m/s) = 1 1 1 1 1 | 1 0.8 0.6 0.4 0.2 0 | then ten zeros (indices 0 to 20).
//! stop_cmd = 0 for indices 0 to 4, 1 from index 5 on.
//! The command rises above 0.5 at index 5 (0.5 s), so it is taken to have begun at index 4 (0.4 s), with the speed 1 m/s then.
//! Standstill (speed at most 0.01 m/s for 0.2 s, the default): index 10 (1.0 s).
//! Worked a second way (python3): the trapezoids from 0.4 s: 0.1 (1 and 1), 0.09 (1 and 0.8), 0.07, 0.05, 0.03, 0.01 = 0.35 m;
//! the time is 1.0 - 0.4 = 0.6 s. With a bounce (speed 0.3 at index 11, standstill again from index 12): 0.35 + 0.015 + 0.015
//! = 0.38 m and 0.8 s. Cut at index 8 (0.8 s): 0.1 + 0.09 + 0.07 + 0.05 = 0.31 m and 0.4 s so far.

use std::process::Command;

use serde_json::Value;

fn run(file: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-stop-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("l.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("stop").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

const SPEED: [f64; 21] = [1., 1., 1., 1., 1., 1., 0.8, 0.6, 0.4, 0.2, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.];

fn log_of(speed: &[f64], scale: f64, head: &str) -> String {
    let mut s = format!("{head}\n");
    for (i, v) in speed.iter().enumerate() {
        s += &format!("{},{},{}\n", i as f64 / 10., v * scale, i32::from(i >= 5));
    }
    s
}

fn log() -> String {
    log_of(&SPEED, 1., "time,speed (m/s),stop_cmd")
}

fn base<'a>() -> Vec<&'a str> {
    vec!["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1 m/s"]
}

fn go(file: &str, extra: &[&str]) -> (Option<i32>, String, Value) {
    let mut a: Vec<&str> = base();
    a.extend_from_slice(extra);
    run(file, &a)
}

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

#[test]
fn distance_and_time_by_hand_and_it_says_it_is_no_certificate() {
    let (code, words, j) = go(&log(), &["--max-distance", "0.4 m", "--max-time", "0.7 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["distance_m"], 0.35);
    close(&j["time_s"], 0.6);
    close(&j["speed_at_command"], 1.);
    assert_eq!(j["certificate"], false);
    assert_eq!(j["reached_standstill"], true);
    close(&check(&j, "Stopping distance")["margin"], 0.05);
    close(&check(&j, "Stopping time")["margin"], 0.1);
    assert!(words.contains("NOT A SAFETY CERTIFICATE"), "{words}");
    assert!(words.contains("taken as the time of the command") && words.contains("0.4 s"), "{words}");
}

#[test]
fn exactly_at_a_limit_passes_just_past_it_fails() {
    let (code, words, j) = go(&log(), &["--max-distance", "0.35 m", "--max-time", "0.6 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Stopping distance")["margin"], 0.);
    close(&check(&j, "Stopping time")["margin"], 0.);
    let (code, words, j) = go(&log(), &["--max-distance", "0.349 m"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Stopping distance")["margin"], -0.001);
    let (code, _, _) = go(&log(), &["--max-time", "0.59 s"]);
    assert_eq!(code, Some(3));
    // In other units: 35 cm and 600 ms.
    let (code, words, _) = go(&log(), &["--max-distance", "35 cm", "--max-time", "600 ms"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn the_unit_of_the_speed_is_the_heading_and_the_command_can_be_a_time() {
    let cm = log_of(&SPEED, 100., "time,speed (cm/s),stop_cmd");
    let (code, words, j) = go(&cm, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["distance_m"], 0.35);
    // Backwards is as fast as forwards.
    let back = log_of(&SPEED, -1., "time,speed (m/s),stop_cmd");
    let (code, words, j) = go(&back, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["distance_m"], 0.35);
    // A time typed by the person.
    let (code, words, j) = run(&log(), &["l.csv", "--speed", "speed", "--stop-at", "0.4 s", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["distance_m"], 0.35);
    close(&j["time_s"], 0.6);
    // The command at 0.45 s: the speed there is read between the samples.
    let (_, _, j) = run(&log(), &["l.csv", "--speed", "speed", "--stop-at", "0.45 s", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"]);
    close(&j["distance_m"], 0.05 * 1. + 0.09 + 0.07 + 0.05 + 0.03 + 0.01);
}

#[test]
fn a_bounce_after_standstill_is_not_standstill() {
    let mut s = SPEED;
    s[11] = 0.3;
    let (code, words, j) = go(&log_of(&s, 1., "time,speed (m/s),stop_cmd"), &["--max-distance", "0.4 m", "--max-time", "0.8 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["distance_m"], 0.38);
    close(&j["time_s"], 0.8);
    // And a hold that the log is too short for.
    let (code, words, _) = go(&log(), &["--max-distance", "0.4 m", "--hold", "1.5 s"]);
    assert_eq!(code, Some(5), "{words}");
    let (code, words, j) = go(&log(), &["--max-distance", "0.4 m", "--hold", "0.5 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["time_s"], 0.6);
}

#[test]
fn a_log_that_ends_before_standstill_is_not_checked_unless_a_limit_is_already_beaten() {
    let cut: Vec<f64> = SPEED[..9].to_vec();
    let l = log_of(&cut, 1., "time,speed (m/s),stop_cmd");
    let (code, words, j) = go(&l, &["--max-distance", "0.4 m", "--max-time", "0.5 s"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Stopping distance")["result"], "Not checked");
    assert!(words.contains("the log ends before standstill") && words.contains("not stopped yet"), "{words}");
    assert_eq!(j["reached_standstill"], false);
    close(&j["distance_m"], 0.31);
    close(&j["time_s"], 0.4);
    // 0.31 m so far is beyond 0.3 m: it had not stopped when the limit was gone.
    let (code, words, j) = go(&l, &["--max-distance", "0.3 m", "--max-time", "0.5 s"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Stopping distance")["result"], "FAIL");
    assert_eq!(check(&j, "Stopping time")["result"], "Not checked");
    // The log ends one sample into the hold.
    let l = log_of(&SPEED[..12], 1., "time,speed (m/s),stop_cmd");
    let (code, words, _) = go(&l, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
}

#[test]
fn a_command_that_cannot_be_placed_and_a_slow_start_are_not_checked() {
    // The command never comes.
    let never = log().replace(",1\n", ",0\n");
    let (code, words, _) = go(&never, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("never rises above 0.5"), "{words}");
    // The command is on at the first sample.
    let on = log().replace(",0\n", ",1\n");
    let (code, words, _) = go(&on, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("already above 0.5 at the first sample"), "{words}");
    // The requirement holds from 1.2 m/s, and the test began at 1.
    let (code, words, _) = run(&log(), &["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1.2 m/s", "--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("slower than the 1.2 m/s the requirement holds from"), "{words}");
    // A slow start that already failed is still a fail.
    let (code, _, _) = run(&log(), &["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1.2 m/s", "--max-distance", "0.3 m"]);
    assert_eq!(code, Some(3));
    // A robot that was standing when the command came.
    let still = log_of(&[0.; 21], 1., "time,speed (m/s),stop_cmd");
    let (code, words, _) = go(&still, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("already standing still"), "{words}");
}

#[test]
fn a_gap_and_a_cut_file_are_not_checked() {
    // The samples at 0.6, 0.7 and 0.8 s are missing: a gap of 0.4 s.
    let mut g = String::from("time,speed (m/s),stop_cmd\n");
    for (i, v) in SPEED.iter().enumerate().filter(|(i, _)| !(6..=8).contains(i)) {
        g += &format!("{},{v},{}\n", i as f64 / 10., i32::from(i >= 5));
    }
    let (code, words, _) = go(&g, &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap"), "{words}");
    let l = log();
    let (code, words, _) = go(l.trim_end(), &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    // Two samples only.
    let (code, _, _) = go("time,speed (m/s),stop_cmd\n0,1,0\n0.1,1,1\n", &["--max-distance", "0.4 m"]);
    assert_eq!(code, Some(2));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = log();
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let with = |extra: &[&str]| -> Vec<String> {
        let mut a = base();
        a.extend_from_slice(extra);
        a.iter().map(|s| s.to_string()).collect()
    };
    let nan = ok.replace("0.6,0.8,1", "0.6,nan,1");
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no speed", ok.clone(), v(&["l.csv", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("no standstill", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("no speed to hold from", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--max-distance", "0.4 m"])),
        ("standstill above the speed", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "2 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("no requirement", ok.clone(), with(&[])),
        ("neither a signal nor a time", ok.clone(), v(&["l.csv", "--speed", "speed", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("both a signal and a time", ok.clone(), with(&["--stop-at", "0.4 s", "--max-distance", "0.4 m"])),
        ("a stop signal with no level", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("a level that is not a number", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "high", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("a level that is nan", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "nan", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("a time outside the log", ok.clone(), v(&["l.csv", "--speed", "speed", "--stop-at", "9 s", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("a limit with no unit", ok.clone(), with(&["--max-distance", "0.4"])),
        ("a distance in seconds", ok.clone(), with(&["--max-distance", "0.4 s"])),
        ("a limit of zero", ok.clone(), with(&["--max-time", "0 s"])),
        ("a hold of zero", ok.clone(), with(&["--max-time", "1 s", "--hold", "0 s"])),
        ("a signal that is not there", ok.clone(), v(&["l.csv", "--speed", "velocity", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
        ("no unit for the speed", ok.replace("speed (m/s)", "speed"), with(&["--max-distance", "0.4 m"])),
        ("a speed in a unit that is not a speed", ok.replace("speed (m/s)", "speed (m)"), with(&["--max-distance", "0.4 m"])),
        ("the unit and --speed-unit differ", ok.clone(), with(&["--max-distance", "0.4 m", "--speed-unit", "cm/s"])),
        ("a speed that is nan", nan, with(&["--max-distance", "0.4 m"])),
        ("a word for a speed", ok.replace("0.6,0.8,1", "0.6,fast,1"), with(&["--max-distance", "0.4 m"])),
        ("a decimal comma", ok.replace("0.6,0.8,1", "0,6,0,8,1"), with(&["--max-distance", "0.4 m"])),
        ("an empty file", String::new(), with(&["--max-distance", "0.4 m"])),
        ("an unknown flag", ok.clone(), with(&["--max-distance", "0.4 m", "--wrong"])),
        ("a file that is not there", ok.clone(), v(&["gone.csv", "--speed", "speed", "--stop-signal", "stop_cmd", "--stop-above", "0.5", "--standstill", "0.01 m/s", "--at-speed", "1 m/s", "--max-distance", "0.4 m"])),
    ];
    for (name, file, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&file, &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}
