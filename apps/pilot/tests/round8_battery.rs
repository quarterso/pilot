//! Round 8, row 108: `pilot battery`. The missions and the log are MADE BY THIS TEST (a made-up drone).
//! Typed mission M1: takeoff 30 s at 40 A (1200 As), cruise 10 min at 15 A (9000 As), landing 60 s at 25 A (1500 As):
//!   11700 As = 3250 mAh (1 mAh = 3.6 As). With a cruise of 20 A: 14700 As = 4083.3333 mAh.
//!   Capacity 5000 mAh with a reserve of 20 % = 1000 mAh leaves 4000 mAh. M1 fits with 750 mAh to spare, 35 % of the capacity left.
//!   The version with 20 A is 83.3333 mAh too much.
//! Exactly on the edge: two phases of 1 h at 2 A each = 14400 As = 4000 mAh = what can be used; one of them at 2.001 A is over.
//! Energy: capacity 100 Wh, reserve 10 Wh: hover 30 min at 80 W = 40 Wh; a move of 30 min at 4 A with 22 V (88 W) = 44 Wh; 84 Wh used.
//! From a log: flight.csv has the current every second from 0 to 60 s: 10 A to 20 s, 20 A from 21 s on (a straight line between
//!   20 s and 21 s). The mean over 10 s to 50 s is 17.375 A (python3, trapezoids), which for 600 s is 10425 As = 2895.8333 mAh;
//!   with the takeoff (333.3333 mAh) 3229.1667 mAh, 770.8333 mAh to spare. The mean over the whole log is 16.5833 A.

use std::process::Command;

use serde_json::Value;

fn run(files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-battery-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("battery").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

fn close(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

fn mission(m: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    let mut a = vec!["m.txt"];
    a.extend_from_slice(args);
    run(&[("m.txt", m)], &a)
}

const M1: &str = "# made up\nPhase: takeoff | 30 s | 40 A\nPhase: cruise | 10 min | 15 A\nPhase: landing | 60 s | 25 A\n";

fn flight() -> String {
    let mut s = String::from("time,current (A)\n");
    for i in 0..=60 {
        s += &format!("{i},{}\n", if i <= 20 { 10 } else { 20 });
    }
    s
}

#[test]
fn a_mission_that_fits_by_hand() {
    let (code, words, j) = mission(M1, &["--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 3250.);
    close(&j["available"], 4000.);
    close(&j["reserve"], 1000.);
    close(&j["checks"][0]["margin"], 750.);
    close(&j["left_percent_of_capacity"], 35.);
    assert_eq!(j["unit"], "mAh");
    assert!(words.contains("PASS") && words.contains("750 mAh"), "{words}");
    assert!(words.contains("takeoff: 30 s, typed 40 A, uses 333.3333 mAh"), "{words}");
    assert!(words.contains("no correction is made for a high discharge current"), "{words}");
    // The same in amp hours, and the reserve as an amount.
    let (code, words, j) = mission(M1, &["--capacity", "5 Ah", "--reserve", "1000 mAh"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["checks"][0]["margin"], 0.75);
}

#[test]
fn a_mission_that_does_not_fit_fails_with_how_much() {
    let m = M1.replace("15 A", "20 A");
    let (code, words, j) = mission(&m, &["--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["needed"], 4083.3333333333);
    close(&j["checks"][0]["margin"], -83.3333333333);
    assert!(words.contains("FAIL"), "{words}");
}

#[test]
fn exactly_what_can_be_used_fits_a_little_more_does_not() {
    let m = "Phase: a | 1 h | 2 A\nPhase: b | 1 h | 2 A\n";
    let (code, words, j) = mission(m, &["--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["checks"][0]["margin"], 0.);
    let (code, words, j) = mission(&m.replace("| 2 A\nPhase: b | 1 h | 2 A", "| 2 A\nPhase: b | 1 h | 2.001 A"), &["--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["checks"][0]["margin"], -1.);
}

#[test]
fn power_and_current_are_changed_one_into_the_other_only_with_a_voltage() {
    let m = "Phase: hover | 30 min | 80 W\nPhase: move | 30 min | 4 A\n";
    let (code, words, j) = mission(m, &["--capacity", "100 Wh", "--reserve", "10 Wh", "--voltage", "22 V"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 84.);
    close(&j["checks"][0]["margin"], 6.);
    assert!(words.contains("nominal voltage of 22 V was used"), "{words}");
    let (code, words, _) = mission(m, &["--capacity", "100 Wh", "--reserve", "10 Wh"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("--voltage"), "{words}");
    // A power against a charge.
    let (code, words, j) = mission("Phase: x | 1 h | 44 W\n", &["--capacity", "5000 mAh", "--reserve", "20 %", "--voltage", "22 V"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 2000.);
    // A voltage that is not needed is said and not used.
    let (code, words, j) = mission(M1, &["--capacity", "5000 mAh", "--reserve", "20 %", "--voltage", "22 V"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["voltage_used"], false);
    assert!(words.contains("was not needed and was not used"), "{words}");
}

#[test]
fn a_phase_can_take_the_mean_of_a_column_of_the_log() {
    let m = "Phase: takeoff | 30 s | 40 A\nPhase: cruise | 10 min | log flight.csv | current (A) | 10 s to 50 s\n";
    let (code, words, j) = run(&[("m.txt", m), ("flight.csv", &flight())], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 3229.1666666667);
    close(&j["checks"][0]["margin"], 770.8333333333);
    close(&j["phases"][1]["used"], 2895.8333333333);
    assert!(words.contains("mean 17.375 A of \"current (A)\" in flight.csv over 10 s to 50 s"), "{words}");
    // No span: the whole log, and it says so.
    let m = "Phase: cruise | 10 min | log flight.csv | current\n";
    let (code, words, j) = run(&[("m.txt", m), ("flight.csv", &flight())], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 2763.8888888889);
    assert!(words.contains("the whole log: no span was written"), "{words}");
    // The unit after a comma, when the heading has none; and a power column.
    let f2 = flight().replace("current (A)", "cur");
    let m = "Phase: cruise | 10 min | log f2.csv | cur, A | 10 s to 50 s\n";
    let (code, words, j) = run(&[("m.txt", m), ("f2.csv", &f2)], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 2895.8333333333);
    let mut p = String::from("time,power (W)\n");
    for i in 0..=60 {
        p += &format!("{i},100\n");
    }
    let m = "Phase: cruise | 30 min | log p.csv | power (W)\n";
    let (code, words, j) = run(&[("m.txt", m), ("p.csv", &p)], &["m.txt", "--capacity", "100 Wh", "--reserve", "10 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 50.);
}

#[test]
fn a_gap_a_cut_log_and_a_log_too_short_are_not_checked_but_a_fail_stays() {
    let m = "Phase: cruise | 10 min | log flight.csv | current (A) | 10 s to 50 s\n";
    let mut g = String::from("time,current (A)\n");
    for i in (0..=60).filter(|i| !(25..40).contains(i)) {
        g += &format!("{i},{}\n", if i <= 20 { 10 } else { 20 });
    }
    let (code, words, _) = run(&[("m.txt", m), ("flight.csv", &g)], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap"), "{words}");
    let (code, _, _) = run(&[("m.txt", m), ("flight.csv", &g)], &["m.txt", "--capacity", "2000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(3));
    let f = flight();
    let (code, words, _) = run(&[("m.txt", m), ("flight.csv", f.trim_end())], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    // Two samples inside the span.
    let short = "time,current (A)\n0,10\n30,10\n60,10\n";
    let (code, words, _) = run(&[("m.txt", "Phase: c | 10 min | log s.csv | current (A) | 20 s to 40 s\n"), ("s.csv", short)], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("only 1 samples in the span"), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let good = ["--capacity", "5000 mAh", "--reserve", "20 %"];
    let nan = flight().replace("30,20", "30,nan");
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("no capacity", M1.into(), vec!["--reserve", "20 %"]),
        ("no reserve", M1.into(), vec!["--capacity", "5000 mAh"]),
        ("a capacity with no unit", M1.into(), vec!["--capacity", "5000", "--reserve", "20 %"]),
        ("a capacity in mA", M1.into(), vec!["--capacity", "5000 mA", "--reserve", "20 %"]),
        ("a capacity of zero", M1.into(), vec!["--capacity", "0 mAh", "--reserve", "20 %"]),
        ("a reserve of 100 %", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "100 %"]),
        ("a negative reserve", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "-5 %"]),
        ("a reserve in volts", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "20 V"]),
        ("a reserve in energy for a charge", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "10 Wh"]),
        ("a reserve as big as the capacity", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "5000 mAh"]),
        ("a voltage in amps", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "20 %", "--voltage", "22 A"]),
        ("a voltage of zero", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "20 %", "--voltage", "0 V"]),
        ("an unknown flag", M1.into(), vec!["--capacity", "5000 mAh", "--reserve", "20 %", "--wrong"]),
        ("a line that is not a phase", "Cruise: 10 min\n".into(), good.to_vec()),
        ("a line with no colon", "cruise 10 min 15 A\n".into(), good.to_vec()),
        ("a phase with two fields", "Phase: a | 30 s\n".into(), good.to_vec()),
        ("a phase with four fields typed", "Phase: a | 30 s | 40 A | 1 A\n".into(), good.to_vec()),
        ("a duration with no unit", "Phase: a | 30 | 40 A\n".into(), good.to_vec()),
        ("a duration of zero", "Phase: a | 0 s | 40 A\n".into(), good.to_vec()),
        ("a negative duration", "Phase: a | -30 s | 40 A\n".into(), good.to_vec()),
        ("a consumption with no unit", "Phase: a | 30 s | 40\n".into(), good.to_vec()),
        ("a consumption of zero", "Phase: a | 30 s | 0 A\n".into(), good.to_vec()),
        ("a negative consumption", "Phase: a | 30 s | -40 A\n".into(), good.to_vec()),
        ("a consumption in volts", "Phase: a | 30 s | 40 V\n".into(), good.to_vec()),
        ("a phase twice", "Phase: a | 30 s | 40 A\nPhase: A | 30 s | 40 A\n".into(), good.to_vec()),
        ("no phase", "# nothing\n".into(), good.to_vec()),
        ("an empty file", String::new(), good.to_vec()),
        ("a log phase with no column", "Phase: a | 30 s | log flight.csv\n".into(), good.to_vec()),
        ("a log that is not there", "Phase: a | 30 s | log nothere.csv | current (A)\n".into(), good.to_vec()),
        ("a column that is not in the log", "Phase: a | 30 s | log flight.csv | volts\n".into(), good.to_vec()),
        ("a span that is not written well", "Phase: a | 30 s | log flight.csv | current (A) | 10 to\n".into(), good.to_vec()),
        ("a span that ends before it begins", "Phase: a | 30 s | log flight.csv | current (A) | 50 s to 10 s\n".into(), good.to_vec()),
        ("a span past the end of the log", "Phase: a | 30 s | log flight.csv | current (A) | 10 s to 90 s\n".into(), good.to_vec()),
        ("a log column in volts", "Phase: a | 30 s | log v.csv | volts (V)\n".into(), good.to_vec()),
        ("a log column with no unit", "Phase: a | 30 s | log n.csv | cur\n".into(), good.to_vec()),
        ("a log with a nan", "Phase: a | 30 s | log nan.csv | current (A)\n".into(), good.to_vec()),
        ("a mission file that is not there", "".into(), vec![]),
    ];
    for (name, m, args) in cases {
        let files: Vec<(&str, String)> = vec![("m.txt", m), ("flight.csv", flight()), ("v.csv", "time,volts (V)\n0,12\n1,12\n2,12\n".into()), ("n.csv", flight().replace("current (A)", "cur")), ("nan.csv", nan.clone())];
        let f: Vec<(&str, &str)> = files.iter().map(|(a, b)| (*a, b.as_str())).collect();
        let first = if name == "a mission file that is not there" { "gone.txt" } else { "m.txt" };
        let mut a = vec![first];
        a.extend(args);
        let (code, words, _) = run(&f, &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}

#[test]
fn a_log_that_writes_the_draw_as_a_negative_number_is_refused_and_not_counted_as_charging() {
    let l = flight().replace(",10\n", ",-10\n").replace(",20\n", ",-20\n");
    let m = "Phase: takeoff | 30 s | 40 A\nPhase: cruise | 10 min | log flight.csv | current | 10 s to 50 s\n";
    let (code, words, _) = run(&[("m.txt", m), ("flight.csv", &l)], &["m.txt", "--capacity", "1000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(2), "2895 mAh are drawn from a battery of 1000: {words}");
    assert!(words.contains("-17.375") && words.contains("sign"), "{words}");
}

/// The same log written from 20 s on. A table keeps its own seconds: 30 to 70 s is the part that was 10 to 50 s, and the answer
/// says which clock that is, also in the JSON, where the words of stderr are not.
#[test]
fn a_table_that_begins_late_says_whose_clock_was_used() {
    let late: String = flight().lines().enumerate().map(|(k, l)| if k == 0 { format!("{l}\n") } else { let (t, a) = l.split_once(',').unwrap(); format!("{},{a}\n", t.parse::<u32>().unwrap() + 20) }).collect();
    let m = "Phase: cruise | 10 min | log late.csv | current (A) | 30 s to 70 s\n";
    let (code, words, j) = run(&[("m.txt", m), ("late.csv", &late)], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("mean 17.375 A"), "{words}");
    let notes = j["notes"].to_string();
    assert!(notes.contains("late.csv: as written in the table, which begins at 20 s"), "{notes}");
}
