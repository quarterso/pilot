//! Round 2, rows 20, 86 and 90, and the motor curve that a rocket file keeps, on the command line. Numbers are worked out by hand
//! in the comment above each test.

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round2-rows-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(d: &Path, name: &str, text: &str) -> PathBuf {
    let f = d.join(name);
    std::fs::write(&f, text).unwrap();
    f
}

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

// ---------- row 90: the step response of a loop, from a log, on the command line

/// 600 rows at 100 Hz: the command is 0 and 1 from 1.0 s on, and the response is `y(t)`.
fn run(y: impl Fn(f64) -> f64) -> String {
    (0..=600).fold("time,cmd,y\n".to_string(), |a, i| {
        let t = f64::from(i) / 100.;
        a + &format!("{t},{},{}\n", u8::from(t >= 1.), y(t))
    })
}

fn step(d: &Path, limits: &str) -> (Option<i32>, serde_json::Value, String) {
    put(d, "step.txt", limits);
    let (code, out, err) = pilot(&["step", s(&d.join("run.csv")), "--json"]);
    (code, serde_json::from_str(&out).unwrap_or(serde_json::Value::Null), err)
}

fn num(v: &serde_json::Value, key: &str) -> f64 {
    v["loops"][0][key]["value"].as_f64().unwrap_or_else(|| panic!("{key}: {v}"))
}

/// A response that rises in a straight line from 1.0 s to 1 at 2.0 s: rise (10 to 90 %) 0.8 s, overshoot 0, settling to 2 % at
/// 0.98 s after the step, final error 0. The same numbers as the library test, now from the file to the JSON.
#[test]
fn a_straight_rise_gives_its_numbers_from_the_log_and_the_exit_code_follows_the_limits() {
    let d = dir();
    put(&d, "run.csv", &run(|t| (t - 1.).clamp(0., 1.)));
    let (code, v, err) = step(&d, "Loop: L | cmd | y\nRise time <= 1 s\nOvershoot <= 10 %\nSettling time <= 1 s\nFinal error <= 1 %\n");
    assert_eq!(code, Some(0), "{v} {err}");
    assert!((num(&v, "rise_time_s") - 0.8).abs() < 1e-6 && num(&v, "overshoot_percent").abs() < 1e-9, "{v}");
    assert!((num(&v, "settling_time_s") - 0.98).abs() < 1e-6 && num(&v, "final_error_percent").abs() < 1e-9, "{v}");
    // A limit of 0.5 s on the rise is crossed (0.8 s): exit 3 and the verdict says FAIL.
    let (code, v, _) = step(&d, "Loop: L | cmd | y\nRise time <= 0.5 s\n");
    assert_eq!(code, Some(3), "{v}");
    assert_eq!(v["checks"][0]["result"], "FAIL");
}

/// The response goes up to 1.2 at 1.5 s and back to 1 at 2.0 s: overshoot 20 %, rise 0.8 / 2.4 = 0.3333 s, settling 0.95 s.
#[test]
fn an_overshoot_of_20_percent_is_found_and_held_against_its_limit() {
    let d = dir();
    let over = |t: f64| if t < 1. { 0. } else if t < 1.5 { 2.4 * (t - 1.) } else if t < 2. { 1.2 - 0.4 * (t - 1.5) } else { 1. };
    put(&d, "run.csv", &run(over));
    let (code, v, _) = step(&d, "Loop: L | cmd | y\nOvershoot <= 10 %\nRise time <= 1 s\nSettling time <= 1 s\n");
    assert_eq!(code, Some(3), "{v}");
    assert!((num(&v, "overshoot_percent") - 20.).abs() < 1e-6 && (num(&v, "rise_time_s") - 1. / 3.).abs() < 1e-6 && (num(&v, "settling_time_s") - 0.95).abs() < 1e-6, "{v}");
    let result = |what: &str| v["checks"].as_array().unwrap().iter().find(|c| c["check"].as_str().unwrap().starts_with(what)).unwrap_or_else(|| panic!("{what}: {v}"))["result"].as_str().unwrap().to_string();
    assert_eq!((result("Overshoot").as_str(), result("Rise").as_str(), result("Settling").as_str()), ("FAIL", "PASS", "PASS"), "{v}");
}

/// A signal the log does not have, a response that is still moving at the end, and a log with no step at all: Not checked, exit 5.
#[test]
fn what_cannot_be_judged_is_not_checked_and_never_pass() {
    let d = dir();
    put(&d, "run.csv", &run(|t| (t - 1.).clamp(0., 1.)));
    let (code, v, _) = step(&d, "Loop: L | cmd | nothing\nRise time <= 1 s\n");
    assert_eq!(code, Some(5), "{v}");
    // A lag of 2 s time constant and 5 s after the step: still at 92 % and moving.
    put(&d, "run.csv", &run(|t| if t < 1. { 0. } else { 1. - (-(t - 1.) / 2.).exp() }));
    let (code, v, _) = step(&d, "Loop: L | cmd | y\nRise time <= 5 s\nFinal error <= 99 %\n");
    assert_eq!(code, Some(5), "{v}");
    // The command never steps.
    put(&d, "run.csv", &(0..=600).fold("time,cmd,y\n".to_string(), |a, i| a + &format!("{},0,{}\n", f64::from(i) / 100., f64::from(i) / 600.)));
    let (code, v, _) = step(&d, "Loop: L | cmd | y\nRise time <= 5 s\n");
    assert_eq!(code, Some(5), "{v}");
    // An empty log and a wrong kind of file are refused (2), not passed.
    put(&d, "run.csv", "");
    assert_eq!(pilot(&["step", s(&d.join("run.csv"))]).0, Some(2));
}

// ---------- row 86: thrust to weight and rod exit speed, from a rocket file


/// A longer rod gives a higher exit speed: v squared is 2 a L for a push that does not change much, so 2 m is about 1.4 times
/// the speed of 1 m (the push grows along the way, so up to 1.7 here). And what the rod was is said.
#[test]
fn a_longer_rod_gives_a_faster_exit_and_the_rod_is_said() {
    let d = dir();
    let f = put(&d, "first.ork", pilot::rocket::ork::FIRST);
    let speed = |rod: &str| {
        let (code, out, err) = pilot(&["rocket", s(&f), "--json", "--rod", rod]);
        assert_eq!(code, Some(0), "{out}{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["rod_m"].as_f64(), rod.parse::<f64>().ok());
        v["off_the_rod_m_s"].as_f64().unwrap()
    };
    let (one, two) = (speed("1"), speed("2"));
    assert!(one > 0. && (1.2..1.7).contains(&(two / one)), "{one} and {two}");
    let (_, words, _) = pilot(&["rocket", s(&f), "--rod", "2"]);
    assert!(words.contains("Launch      2.0 m rod") && !words.contains("assumed"), "{words}");
    // A rod that is no length, and a flag that is not one, are refused, not ignored.
    for bad in [&["--rod", "0"][..], &["--rod", "-1"], &["--rod", "nan"], &["--rod"], &["--jsn"]] {
        let mut args = vec!["rocket", s(&f)];
        args.extend(bad);
        assert_eq!(pilot(&args).0, Some(2), "{bad:?}");
    }
}

/// 5.0 is enough (the text says "minimum is 5") and 4.99 is not; 13.0 m/s is enough and 12.99 is not; under 3 is a stop.
#[test]
fn the_two_limits_hold_on_the_number_and_not_a_hair_under() {
    use pilot::rocket::fly::{Grade, Trip, check};
    let (r, m, l, t, _) = pilot::rocket::flown(pilot::rocket::ork::FIRST.as_bytes()).unwrap();
    let grade = |lift: f64, rod: f64, start: &str| check(&r, &m, &l, &Trip { lift, rod_speed: rod, ..t.clone() }).into_iter().find(|c| c.title.starts_with(start)).unwrap().grade;
    assert_eq!(grade(5., 13., "Average thrust"), Grade::Fine);
    assert_eq!(grade(4.99, 13., "Average thrust"), Grade::Look);
    assert_eq!(grade(3., 13., "Average thrust"), Grade::Look);
    assert_eq!(grade(2.99, 13., "Average thrust"), Grade::Stop);
    assert_eq!(grade(5., 13., "Rod exit"), Grade::Fine);
    assert_eq!(grade(5., 12.99, "Low rod exit"), Grade::Look);
    assert_eq!(grade(5., 0., "Does not leave"), Grade::Stop);
}

// ---------- the motor curve of a rocket file that does not end at zero thrust

/// The first rocket with an own motor Z99 and one simulation of OpenRocket's in it: 20 N from 0.1 s on. `to` is where the rows of
/// the flight data stop; a whole burn ends with a row of 0 N.
fn with_curve(to: f64, end_at_zero: bool) -> String {
    let mut rows = String::from("<datapoint>0.0,0.0,0.044,0.2,0.3,0.35,0.0,0.5</datapoint>");
    let mut t = 0.1;
    while t <= to + 1e-9 {
        rows += &format!("<datapoint>{t:.2},20.0,0.034,0.19,0.3,0.35,{},0.5</datapoint>", if t > 0.5 { 30.0 } else { 0.0 });
        t += 0.1;
    }
    if end_at_zero {
        rows += &format!("<datapoint>{:.2},0.0,0.024,0.18,0.3,0.35,30.0,0.5</datapoint>", to + 0.1);
    }
    let sim = format!("<simulations><simulation status=\"outdated\"><name>Z99 flight</name><conditions><configid>c6-5</configid><launchrodlength>1.0</launchrodlength><windaverage>2.0</windaverage></conditions><flightdata maxaltitude=\"100\" maxvelocity=\"50\" launchrodvelocity=\"15\" groundhitvelocity=\"5\"><databranch name=\"Sustainer\" types=\"time,thrust_force,motor_mass,mass,cg_location,cp_location,velocity_total,drag_coeff\">{rows}</databranch></flightdata></simulation></simulations>");
    pilot::rocket::ork::FIRST.replace("<designation>D12</designation>", "<designation>Z99</designation>").replace("</rocket>", &format!("</rocket>{sim}"))
}

/// The motor of the file is no motor of the list: its curve is the one in the file's results. A whole burn (ending at 0 N) is
/// flown (20 Ns by hand: 1 + 18 + 1). A burn cut at 0.9 s (the rows stop at 20 N, 17 of the 20 Ns) flew with a zero put behind it
/// and 17 Ns, in silence: now the
/// results say they are not for this rocket, with the reason, and the command ends 1.
#[test]
fn a_motor_curve_in_the_file_that_does_not_end_at_zero_thrust_is_said_and_not_flown_in_silence() {
    let d = dir();
    let whole = put(&d, "whole.ork", &with_curve(1.0, true));
    let (code, out, err) = pilot(&["rocket", s(&whole)]);
    assert!(!out.contains("NOT FOR THIS ROCKET") && !out.contains("does not end at zero thrust"), "{out}{err}");
    assert_eq!(code, Some(0), "{out}{err}");
    let cut = put(&d, "cut.ork", &with_curve(0.9, false));
    let (code, out, err) = pilot(&["rocket", s(&cut)]);
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(out.contains("THESE RESULTS ARE NOT FOR THIS ROCKET") && out.contains("does not end at zero thrust"), "{out}");
    assert!(out.contains("[stop] These results are not for this rocket"), "{out}");
    // The library says it too, with the same words: a window opened on the file uses `ready`.
    let (r, ..) = pilot::rocket::ready(&pilot::rocket::ork::open(with_curve(0.9, false).as_bytes()).unwrap());
    assert!(r.not_this().iter().any(|l| l.contains("does not end at zero thrust")));
    // A burn that stops at exactly 0 N is whole, however short.
    let (r, ..) = pilot::rocket::ready(&pilot::rocket::ork::open(with_curve(0.9, true).as_bytes()).unwrap());
    assert!(r.not_this().is_empty(), "{:?}", r.not_this());
}

// ---------- row 20: every flight of a day against the same limits

fn alt_table(top: f64, speed: Option<f64>) -> String {
    (0..=10).fold(if speed.is_some() { "time,alt_m,speed\n" } else { "time,alt_m\n" }.to_string(), |a, t| {
        a + &format!("{t},{}{}\n", top * f64::from(t) / 10., speed.map_or(String::new(), |v| format!(",{v}")))
    })
}

fn tags(out: &str) -> (usize, usize, usize) {
    let n = |t: &str| out.lines().filter(|l| l.starts_with(t)).count();
    (n("[PASS]"), n("[FAIL]"), n("[not checked]"))
}

/// Three flights, two limits for all of them: altitude at most 100 m and speed at most 10 (a and b 5; c has no speed column). a
/// tops at 20 m, b at exactly 100 m, c at 101 m. By hand: altitude PASS for a, FAIL for c, and for b Not checked (it is on the
/// limit and the log's steps are 0.5 m, too close to call); speed PASS, PASS and, for c, Not checked. That is 3 PASS, 1 FAIL
/// and 2 not checked, and the day ends 3 (a crossed limit comes before a limit not checked).
#[test]
fn every_flight_of_a_day_is_held_against_the_same_limits_one_line_each() {
    let d = dir();
    put(&d, "a.csv", &alt_table(20., Some(5.)));
    put(&d, "b.csv", &alt_table(100., Some(5.)));
    put(&d, "c.csv", &alt_table(101., None));
    put(&d, "limits.txt", "over the whole log\nalt_m stays <= 100 m\nspeed stays <= 10 no unit\n");
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(3), "{out}{err}");
    assert_eq!(tags(&out), (3, 1, 2), "{out}");
    assert!(out.lines().any(|l| l.starts_with("[FAIL]") && l.contains("c.csv") && l.contains("alt_m")), "{out}");
    assert!(out.lines().any(|l| l.starts_with("[not checked]") && l.contains("c.csv") && l.contains("speed")), "{out}");
    assert!(out.lines().any(|l| l.starts_with("[not checked]") && l.contains("b.csv") && l.contains("Too close")), "on the limit: {out}");
    // c is brought under the limit, b stays on it: nothing crossed, and the day says 5.
    put(&d, "c.csv", &alt_table(99., None));
    let (code, out, _) = pilot(&["flights", s(&d)]);
    assert_eq!((code, tags(&out)), (Some(5), (4, 0, 2)), "{out}");
    // b under it too, and c with its speed: all PASS and exit 0.
    put(&d, "b.csv", &alt_table(98., Some(5.)));
    put(&d, "c.csv", &alt_table(99., Some(5.)));
    let (code, out, _) = pilot(&["flights", s(&d)]);
    assert_eq!((code, tags(&out)), (Some(0), (6, 0, 0)), "{out}");
    // A flight that is no log (cut to nothing) is said as not read, and the day is not a clean one.
    put(&d, "d.csv", "");
    let (code, out, _) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("d.csv"), "{out}");
    // Limits that cannot be read stop the whole day: nothing is held against half of them.
    put(&d, "limits.txt", "alt_m stays <= 100 m\nthis is no limit at all\n");
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(2), "{out}{err}");
}
