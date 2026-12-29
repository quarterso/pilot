//! Round 8, row 160: `pilot path`. The plan and the log are MADE BY THIS TEST (a made-up robot on a made-up floor, in metres in a
//! flat frame; no GPS position of anywhere). The plan has corners (0,0), (10,0), (10,10): 20 m long.
//! The log has 10 samples, one a second, at these (x, y):
//!   (0,0.1) (2,-0.2) (4,0.3) (6,0) (8,-0.1) (10,0) (10.1,4) (9.8,6) (10,8) (10.05,9.95)
//! Worked a second way (python3), the distance of each point to the nearest of the two lines:
//!   0.1 0.2 0.3 0 0.1 0 0.1 0.2 0 0.05  -> worst 0.3, RMS 0.14230249470757697.
//!   The progress along the plan (the arc length of the nearest point) reaches 19.95 m of 20 m (99.75 %).
//!   The end-point error is the last point to (10,10): hypot(0.05, 0.05) = 0.07071067811865575.
//!   The first 7 points only: progress 14 m of 20 m = 70 %, the last of them 6.000833275470999 m from the end, worst 0.3.

use std::process::Command;

use serde_json::Value;

fn run(files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-path-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("path").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

const P: [(f64, f64); 10] = [(0., 0.1), (2., -0.2), (4., 0.3), (6., 0.), (8., -0.1), (10., 0.), (10.1, 4.), (9.8, 6.), (10., 8.), (10.05, 9.95)];
const PLAN: &str = "x (m),y (m)\n0,0\n10,0\n10,10\n";

fn log(points: &[(f64, f64)], scale: f64) -> String {
    let mut s = String::from("time,x (m),y (m)\n");
    for (i, (x, y)) in points.iter().enumerate() {
        s += &format!("{i},{},{}\n", x * scale, y * scale);
    }
    s
}

fn base<'a>() -> Vec<&'a str> {
    vec!["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv"]
}

fn go(l: &str, plan: &str, extra: &[&str]) -> (Option<i32>, String, Value) {
    let mut a: Vec<&str> = base();
    a.extend_from_slice(extra);
    run(&[("l.csv", l), ("plan.csv", plan)], &a)
}

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

#[test]
fn cross_track_and_end_point_by_hand() {
    let (code, words, j) = go(&log(&P, 1.), PLAN, &["--cross-max", "0.4 m", "--rms-max", "0.15 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["cross_track_worst"], 0.3);
    close(&j["cross_track_rms"], 0.14230249470757697);
    close(&j["end_point_error"], 0.07071067811865575);
    close(&j["plan_length"], 20.);
    close(&j["along_fraction"], 0.9975);
    assert_eq!(j["reaches_end"], true);
    close(&check(&j, "Cross-track worst")["margin"], 0.1);
    close(&check(&j, "Cross-track RMS")["margin"], 0.15 - 0.14230249470757697);
    close(&check(&j, "End-point error")["margin"], 0.15 - 0.07071067811865575);
}

#[test]
fn exactly_at_a_limit_passes_and_just_past_it_fails() {
    let (code, words, j) = go(&log(&P, 1.), PLAN, &["--cross-max", "0.3 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Cross-track worst")["margin"], 0.);
    let (code, words, j) = go(&log(&P, 1.), PLAN, &["--cross-max", "0.299 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Cross-track worst")["margin"], -0.001);
    let (code, _, _) = go(&log(&P, 1.), PLAN, &["--rms-max", "0.14 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(3));
    let (code, words, _) = go(&log(&P, 1.), PLAN, &["--cross-max", "0.3 m", "--end-max", "0.07071067811865575 m"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = go(&log(&P, 1.), PLAN, &["--cross-max", "0.3 m", "--end-max", "0.0707 m"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "End-point error")["result"], "FAIL");
}

#[test]
fn units_are_converted_the_plan_in_mm_the_log_in_cm_the_limits_in_cm() {
    let plan = "x (mm),y (mm)\n0,0\n10000,0\n10000,10000\n";
    let l = "time,x,y\n".to_string() + &log(&P, 100.).replacen("time,x (m),y (m)\n", "", 1);
    let (code, words, j) = go(&l, plan, &["--unit", "cm", "--cross-max", "30 cm", "--end-max", "15 cm"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["cross_track_worst"], 30.);
    close(&j["plan_length"], 2000.);
    assert_eq!(j["unit"], "cm");
    let (code, _, _) = go(&l, plan, &["--unit", "cm", "--cross-max", "29.9 cm", "--end-max", "15 cm"]);
    assert_eq!(code, Some(3));
}

#[test]
fn a_log_that_does_not_reach_the_end_is_told_and_nothing_passes() {
    let short = log(&P[..7], 1.);
    let (code, words, j) = go(&short, PLAN, &["--cross-max", "0.4 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("does not reach the end of the path") && words.contains("70 %"), "{words}");
    assert_eq!(check(&j, "End-point error")["result"], "Not checked");
    assert_eq!(check(&j, "Cross-track worst")["result"], "Not checked");
    assert_eq!(j["reaches_end"], false);
    close(&j["along_fraction"], 0.7);
    close(&j["closest_to_end"], 6.000833275470999);
    // A limit that was beaten is still beaten.
    let (code, _, j) = go(&short, PLAN, &["--cross-max", "0.2 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(3));
    assert_eq!(check(&j, "End-point error")["result"], "Not checked");
    // A log that begins half way.
    let late = log(&P[3..], 1.);
    let (code, words, _) = go(&late, PLAN, &["--cross-max", "0.4 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("does not begin at the start of the path"), "{words}");
}

#[test]
fn a_gap_a_short_log_and_a_cut_log_are_not_checked() {
    // The robot is not logged from 4 s to 20 s.
    let mut g = String::from("time,x (m),y (m)\n");
    for (i, (x, y)) in P.iter().enumerate() {
        let t = if i >= 5 { i + 20 } else { i };
        g += &format!("{t},{x},{y}\n");
    }
    // Make the steps even again except one: 0..4, then 25..29.
    let (code, words, _) = go(&g, PLAN, &["--cross-max", "0.4 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap"), "{words}");
    // The file ends with no line end.
    let l = log(&P, 1.);
    let (code, words, _) = go(l.trim_end(), PLAN, &["--cross-max", "0.4 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    // Two points.
    let (code, words, _) = go(&log(&[(0., 0.), (10., 0.)], 1.), PLAN, &["--cross-max", "0.4 m", "--end-max", "0.15 m"]);
    assert_eq!(code, Some(5), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let l = log(&P, 1.);
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let nan = l.replace("2,4,0.3", "2,nan,0.3");
    let cases: Vec<(&str, String, String, Vec<String>)> = vec![
        ("no --x", l.clone(), PLAN.into(), v(&["l.csv", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("no --y", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("no plan", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("no end limit", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m"])),
        ("no cross limit", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--end-max", "0.15 m"])),
        ("a limit with no unit", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4", "--end-max", "0.15 m"])),
        ("a limit of the wrong kind", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 s", "--end-max", "0.15 m"])),
        ("a limit of zero", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0 m", "--end-max", "0.15 m"])),
        ("a plan with no unit", l.clone(), "x,y\n0,0\n10,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with a unit on x only", l.clone(), "x (m),y\n0,0\n10,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan in a unit that is not a length", l.clone(), "x (s),y (s)\n0,0\n10,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan of one corner", l.clone(), "x (m),y (m)\n0,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with a corner twice", l.clone(), "x (m),y (m)\n0,0\n0,0\n10,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with a nan", l.clone(), "x (m),y (m)\n0,0\nnan,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with a word", l.clone(), "x (m),y (m)\n0,0\nten,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with a decimal comma", l.clone(), "x (m),y (m)\n0,0\n1,5,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan with no y column", l.clone(), "x (m),z (m)\n0,0\n10,0\n".into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("an empty plan", l.clone(), String::new(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a plan that is not there", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "gone.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a log signal that is not there", l.clone(), PLAN.into(), v(&["l.csv", "--x", "east", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("no unit in the log", l.replace(" (m)", ""), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("the log in an angle", l.replace(" (m)", " (rad)"), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("x and y in different units", l.replace("y (m)", "y (cm)"), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("the log and --unit differ", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--unit", "cm", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("a number that is nan", nan, PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("an empty log", String::new(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m"])),
        ("an unknown flag", l.clone(), PLAN.into(), v(&["l.csv", "--x", "x", "--y", "y", "--path", "plan.csv", "--cross-max", "0.4 m", "--end-max", "0.15 m", "--wrong"])),
    ];
    for (name, file, plan, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&[("l.csv", &file), ("plan.csv", &plan)], &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}

#[test]
fn a_robot_that_stays_at_the_start_of_a_closed_path_did_not_follow_it() {
    // A square of 5 m that ends where it starts. The robot only trembles around (0,0): it touches the first leg and the last one.
    let square = "x (m),y (m)\n0,0\n5,0\n5,5\n0,5\n0,0\n";
    let still: Vec<(f64, f64)> = (0..12).map(|i| if i % 2 == 0 { (0.05, 0.) } else { (0., 0.05) }).collect();
    let (code, words, j) = go(&log(&still, 1.), square, &["--cross-max", "0.1 m", "--end-max", "0.2 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Cross-track worst")["result"], "Not checked", "{words}");
    assert!(words.contains("no logged point") && words.contains("0.05 m to 19.95 m"), "{words}");
    // The same square driven in steps of 0.5 m passes.
    let mut round = vec![];
    for (a, b) in [((0., 0.), (5., 0.)), ((5., 0.), (5., 5.)), ((5., 5.), (0., 5.)), ((0., 5.), (0., 0.))] {
        round.extend((0..10).map(|i| (a.0 + (b.0 - a.0) * i as f64 / 10., a.1 + (b.1 - a.1) * i as f64 / 10.)));
    }
    round.push((0., 0.1));
    let (code, words, _) = go(&log(&round, 1.), square, &["--cross-max", "0.1 m", "--end-max", "0.2 m"]);
    assert_eq!(code, Some(0), "{words}");
}
