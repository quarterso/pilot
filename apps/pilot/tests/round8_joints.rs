//! Round 8, row 159: `pilot joints`. The log is MADE BY THIS TEST (a made-up arm, not a real flight or robot log).
//! 11 samples, t = 0.0 to 1.0 s in steps of 0.1 s:
//!   pos (rad)    = 0 1 2 1 0 1 2 1 0 1 2
//!   vel (deg/s)  = 0 10 20 30 -40 30 20 10 0 -10 -20
//!   torque (Nm)  = 0 5 10 15 20 25 30 25 20 15 10
//! Worked a second way (python3):
//!   pos-max 1.5 rad: closest (largest) 2, margin -0.5; beyond on samples 2, 6 and 10 = 3 runs of one sample, each of 0.1 s
//!   (the last sample counts one usual step), 0.3 s in all, longest 0.1 s.
//!   pos-min 0.5 rad: smallest 0, margin -0.5; beyond on samples 0, 4 and 8 = 3 runs.
//!   speed-max 0.6 rad/s = 34.37746770784939 deg/s: the largest size is 40 deg/s = 0.6981317007977318 rad/s, margin
//!   -0.09813170079773181 rad/s, 116.35528346628865 % of the limit used (one sample beyond, index 4).
//!   torque-max 30 Nm: the largest is 30, at the limit, margin 0, 100 % used.

use std::process::Command;

use serde_json::Value;

fn run(files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-joints-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("joints").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

const HEAD: &str = "time,elbow_pos (rad),elbow_vel (deg/s),elbow_tq (Nm)\n";

fn log() -> String {
    let pos = [0., 1., 2., 1., 0., 1., 2., 1., 0., 1., 2.];
    let vel = [0., 10., 20., 30., -40., 30., 20., 10., 0., -10., -20.];
    let tq = [0., 5., 10., 15., 20., 25., 30., 25., 20., 15., 10.];
    let mut s = HEAD.to_string();
    for i in 0..11 {
        s += &format!("{},{},{},{}\n", i as f64 / 10., pos[i], vel[i], tq[i]);
    }
    s
}

fn one<'a>(j: &'a Value, joint: &str, q: &str, bound: &str) -> &'a Value {
    j["joints"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|x| x["joint"] == joint && x["quantity"] == q && x["bound"] == bound).unwrap_or_else(|| panic!("no {joint} {q} {bound}: {j}"))
}

fn close(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

#[test]
fn how_close_how_often_how_long_by_hand() {
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "1.5 rad"]);
    assert_eq!(code, Some(3), "{words}");
    let p = one(&j, "elbow", "position", "max");
    close(&p["closest"], 2.);
    close(&p["limit"], 1.5);
    close(&p["margin"], -0.5);
    assert_eq!((p["times_beyond"].as_u64(), p["samples_beyond"].as_u64()), (Some(3), Some(3)));
    close(&p["seconds_beyond"], 0.3);
    close(&p["longest_run_s"], 0.1);
    assert_eq!(p["result"], "FAIL");
    assert!(words.contains("FAIL") && words.contains("3 time(s)") && words.contains("0.3 s in all"), "{words}");
    let (code, _, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-min", "0.5 rad"]);
    assert_eq!(code, Some(3));
    let p = one(&j, "elbow", "position", "min");
    close(&p["closest"], 0.);
    close(&p["margin"], -0.5);
    assert_eq!(p["times_beyond"].as_u64(), Some(3));
}

#[test]
fn exactly_at_a_limit_passes_and_just_past_it_fails() {
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "2 rad", "--pos-min", "0 rad"]);
    assert_eq!(code, Some(0), "{words}");
    close(&one(&j, "elbow", "position", "max")["margin"], 0.);
    close(&one(&j, "elbow", "position", "min")["margin"], 0.);
    assert_eq!(one(&j, "elbow", "position", "max")["times_beyond"].as_u64(), Some(0));
    assert!(words.contains("never beyond it"), "{words}");
    let (code, _, _) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "1.99999 rad"]);
    assert_eq!(code, Some(3));
    let (code, _, _) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-min", "0.00001 rad"]);
    assert_eq!(code, Some(3));
    // The same limit in degrees: 2 rad is 114.59155902616465 deg, and a sample at 2 rad is not beyond it.
    let (code, words, _) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "114.59155902616465 deg"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn a_run_beyond_that_is_not_longer_than_the_time_allowed_passes() {
    let a = ["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "1.5 rad"];
    let (code, words, _) = run(&[("l.csv", &log())], &[&a[..], &["--allow", "0.1 s"]].concat());
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("not longer than the 0.1 s allowed"), "{words}");
    let (code, _, _) = run(&[("l.csv", &log())], &[&a[..], &["--allow", "100 ms"]].concat());
    assert_eq!(code, Some(0));
    let (code, words, _) = run(&[("l.csv", &log())], &[&a[..], &["--allow", "0.05 s"]].concat());
    assert_eq!(code, Some(3), "{words}");
}

#[test]
fn speed_in_degrees_against_a_limit_in_radians_and_torque_at_its_limit() {
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--speed", "elbow_vel", "--speed-max", "0.6 rad/s"]);
    assert_eq!(code, Some(3), "{words}");
    let s = one(&j, "elbow", "speed", "max");
    close(&s["closest"], 0.6981317007977318);
    close(&s["margin"], -0.09813170079773181);
    assert_eq!(s["samples_beyond"].as_u64(), Some(1));
    assert!(words.contains("116.3553 % of the limit used"), "{words}");
    // A speed of exactly the limit, by its size: -40 deg/s is 40.
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--speed", "elbow_vel", "--speed-max", "40 deg/s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&one(&j, "elbow", "speed", "max")["margin"], 0.);
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--torque", "elbow_tq", "--torque-max", "30 Nm"]);
    assert_eq!(code, Some(0), "{words}");
    close(&one(&j, "elbow", "torque", "max")["margin"], 0.);
    assert!(words.contains("100 % of the limit used"), "{words}");
    let (code, _, _) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--torque", "elbow_tq", "--torque-max", "29.9 Nm"]);
    assert_eq!(code, Some(3));
    let (code, words, _) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--torque", "elbow_tq", "--torque-max", "30000 mNm"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn two_joints_are_each_judged_and_a_fail_beats_a_pass() {
    let (code, words, j) = run(&[("l.csv", &log())], &["l.csv", "--joint", "elbow", "--pos", "elbow_pos", "--pos-max", "2 rad", "--joint", "wrist", "--torque", "elbow_tq", "--torque-max", "25 Nm"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(one(&j, "elbow", "position", "max")["result"], "PASS");
    assert_eq!(one(&j, "wrist", "torque", "max")["result"], "FAIL");
}

#[test]
fn a_gap_a_short_log_and_a_cut_log_are_not_checked() {
    // The log jumps from 0.4 s to 3.0 s: what happened in between is not known.
    let mut g = String::from(HEAD);
    for (t, p) in [(0.0, 0.0), (0.1, 0.5), (0.2, 1.0), (0.3, 0.5), (0.4, 0.0), (3.0, 0.5), (3.1, 1.0), (3.2, 0.5), (3.3, 0.0)] {
        g += &format!("{t},{p},0,0\n");
    }
    let (code, words, _) = run(&[("g.csv", &g)], &["g.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap of 2.6 s from 0.4 s") && words.contains("Not checked"), "{words}");
    // A limit that was beaten stays FAIL even with the gap.
    let (code, _, _) = run(&[("g.csv", &g)], &["g.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "0.9 rad"]);
    assert_eq!(code, Some(3));
    // Two samples are not enough.
    let (code, words, _) = run(&[("s.csv", "time,elbow_pos (rad)\n0,0\n0.1,0.5\n")], &["s.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("only 2 sample"), "{words}");
    // The file ends with no line end: the last number of the last column may be cut. Only a limit on that column is in doubt.
    let cut = log().trim_end().to_string();
    let (code, words, _) = run(&[("c.csv", &cut)], &["c.csv", "--joint", "j", "--torque", "elbow_tq", "--torque-max", "40 Nm"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    let (code, words, _) = run(&[("c.csv", &cut)], &["c.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = log();
    let base = ["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"];
    let with = |bad: &[&str]| -> Vec<String> { bad.iter().map(|s| s.to_string()).collect() };
    let nan = ok.replace(",1,10,5", ",nan,10,5");
    let inf = ok.replace(",1,10,5", ",inf,10,5");
    let words = ok.replace(",1,10,5", ",one,10,5");
    let comma = ok.replace(",1,10,5", ",1,5,10,5");
    let twice = "time,elbow_pos (rad),elbow_pos (rad)\n0,0,0\n0.1,1,1\n0.2,1,1\n";
    let nounit = ok.replace("elbow_pos (rad)", "elbow_pos");
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no joint at all", ok.clone(), with(&["l.csv", "--pos", "elbow_pos", "--pos-max", "2 rad"])),
        ("nothing but the file", ok.clone(), with(&["l.csv"])),
        ("a limit with no unit", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2"])),
        ("a limit of the wrong kind", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 m/s"])),
        ("a limit of a unit not known", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 parsec"])),
        ("a signal the log does not have", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "knee", "--pos-max", "2 rad"])),
        ("a signal with no unit anywhere", nounit, with(&base)),
        ("the unit in the heading and on the line differ", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-unit", "deg", "--pos-max", "2 rad"])),
        ("the signal is a speed but the limit is an angle", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_vel", "--pos-max", "2 rad"])),
        ("a number that is nan", nan, with(&base)),
        ("a number that is inf", inf, with(&base)),
        ("a word in a number cell", words, with(&base)),
        ("a decimal comma", comma, with(&base)),
        ("two columns of one name", twice.to_string(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"])),
        ("an empty file", String::new(), with(&base)),
        ("a signal with no limit", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos"])),
        ("a minimum above the maximum", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-min", "3 rad", "--pos-max", "2 rad"])),
        ("a speed limit of zero", ok.clone(), with(&["l.csv", "--joint", "j", "--speed", "elbow_vel", "--speed-max", "0 rad/s"])),
        ("a negative speed limit", ok.clone(), with(&["l.csv", "--joint", "j", "--speed", "elbow_vel", "--speed-max", "-1 rad/s"])),
        ("a speed minimum", ok.clone(), with(&["l.csv", "--joint", "j", "--speed", "elbow_vel", "--speed-min", "1 rad/s"])),
        ("the same joint twice", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad", "--joint", "j"])),
        ("the same limit twice", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad", "--pos-max", "3 rad"])),
        ("a negative time allowed", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad", "--allow", "-1 s"])),
        ("an unknown flag", ok.clone(), with(&["l.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad", "--wrong"])),
        ("a flag with no value", ok.clone(), with(&["l.csv", "--joint", "j", "--pos"])),
        ("a file that is not there", ok.clone(), with(&["nothere.csv", "--joint", "j", "--pos", "elbow_pos", "--pos-max", "2 rad"])),
    ];
    for (name, file, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&[("l.csv", &file)], &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}
