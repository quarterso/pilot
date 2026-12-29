//! Round 9, row 161: `pilot motor-current`. Every log is MADE BY THIS TEST (a made-up motor). Worked by hand and a second way
//! (python3, a numeric integral with 20000 steps for each segment, a separate script):
//! Log A, 15 samples at 1 s, current 10 10 10 30 30 30 30 30 10 10 10 10 10 10 10 A, continuous limit 20 A: |I| is above 20 A
//!   from 2.5 s to 7.5 s, 5 s. The overload (I^2 - 400) is 116.6667 (2.5 s to 3 s: (20^2+20*30+30^2)/3 - 400 = 233.33, half a
//!   second) + 4 x 500 (3 s to 7 s) + 116.6667 (7 s to 7.5 s) = 2233.3333 A2s. Limit 2300 passes with 66.6667 to spare; 2200 fails by 33.3333.
//! Log B: 30 40 30 40 ... 30 A, 11 samples, 0 s to 10 s: every segment is above 20 A, (900 + 1200 + 1600) / 3 - 400 = 833.3333 each,
//!   10 segments: 8333.3333 A2s. A limit of 8333.333333333 passes (margin 0), 8333.3 fails.
//! Log C: 0 0 0 -30 30 30 30 0 0 0 0 0 (12 samples): the line from 0 to -30 is above 20 A (in size) for the last third of its
//!   second, -30 to 30 for 1/6 at each end: 77.7778 + 77.7778 + 1000 + 77.7778 = 1233.3333 A2s. The signs do not matter: Log A with
//!   every sign changed, and in mA, gives 2233.3333 too.
//! Stall log S: 10 Hz, 61 samples, 0 s to 6 s. The command is 0 % before 0.5 s and 50 % after; the speed is 0 rpm before 0.5 s,
//!   3000 rpm after, and 0 rpm from sample 20 to 29 (2.0 s to 2.9 s); the current is 8 A, and 25 A in samples 20 to 29. With a stall
//!   current of 15 A, command 20 % and speed 500 rpm the stall runs from 2.0 s to 2.9 s: 0.9 s. The true stall can be up to 2 steps
//!   (0.2 s) longer: 1.1 s at most. --stall-time 0.5 s: FAIL by 0.4. 1.2 s: PASS with 0.3 to spare. 1.0 s: the step cannot tell, Not checked.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["motor-current"];

fn one_column(head: &str, v: &[f64]) -> String {
    let mut s = format!("time,{head}\n");
    for (i, x) in v.iter().enumerate() {
        s += &format!("{i},{x}\n");
    }
    s
}

const A: [f64; 15] = [10., 10., 10., 30., 30., 30., 30., 30., 10., 10., 10., 10., 10., 10., 10.];

fn args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec!["t.csv", "--current", "current", "--continuous", "20 A"];
    v.extend_from_slice(extra);
    v
}

fn thermal(log: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(CMD, &[("t.csv", log)], &args(extra))
}

#[test]
fn the_overload_by_hand_and_the_limit_on_each_side() {
    let log = one_column("current (A)", &A);
    let (code, words, j) = thermal(&log, &["--i2t", "2300 A2s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["overload_a2s"], 2233.3333333, 1e-6);
    close(&j["seconds_above_continuous"], 5., 1e-9);
    close(&j["peak_current_a"], 30., 1e-9);
    let c = check(&j, "Thermal rating");
    assert_eq!(c["result"], "PASS");
    close(&c["margin"], 66.6666667, 1e-6);
    assert_eq!(c["unit"], "A2s");
    assert!(words.contains("PASS") && words.contains("no cooling is counted") && words.contains("no speed"), "{words}");
    let (code, words, j) = thermal(&log, &["--i2t", "2200 A2s"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Thermal rating")["margin"], -33.3333333, 1e-6);
    assert!(words.contains("FAIL"), "{words}");
}

#[test]
fn exactly_the_limit_passes_a_little_less_fails() {
    let v: Vec<f64> = (0..11).map(|i| if i % 2 == 0 { 30. } else { 40. }).collect();
    let log = one_column("current (A)", &v);
    let (code, words, j) = thermal(&log, &["--i2t", "8333.333333333 A2s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Thermal rating")["margin"], 0., 1e-6);
    let (code, words, _) = thermal(&log, &["--i2t", "8333.3 A2s"]);
    assert_eq!(code, Some(3), "{words}");
    // The same limit when the unit is written another way.
    for u in ["8334 A^2s", "8334 a2s"] {
        assert_eq!(thermal(&log, &["--i2t", u]).0, Some(0), "{u}");
    }
}

#[test]
fn a_current_through_zero_the_sign_and_the_unit_of_the_log_do_not_change_the_answer() {
    let c = [0., 0., 0., -30., 30., 30., 30., 0., 0., 0., 0., 0.];
    let (code, words, j) = thermal(&one_column("current (A)", &c), &["--i2t", "1300 A2s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["overload_a2s"], 1233.3333333, 1e-6);
    let neg: Vec<f64> = A.iter().map(|x| -x).collect();
    let (_, _, j) = thermal(&one_column("current (A)", &neg), &["--i2t", "2300 A2s"]);
    close(&j["overload_a2s"], 2233.3333333, 1e-6);
    let ma: Vec<f64> = A.iter().map(|x| x * 1000.).collect();
    let (code, words, j) = thermal(&one_column("current (mA)", &ma), &["--i2t", "2300 A2s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["overload_a2s"], 2233.3333333, 1e-6);
    // A continuous limit in mA is the same as 20 A.
    let (_, _, j) = run(CMD, &[("t.csv", &one_column("current (A)", &A))], &["t.csv", "--current", "current", "--continuous", "20000 mA", "--i2t", "2300 A2s"]);
    close(&j["overload_a2s"], 2233.3333333, 1e-6);
}

#[test]
fn a_name_with_an_index_and_a_unit_on_the_command_line() {
    let log = one_column("motor[0].current (A)", &A);
    let (code, words, j) = run(CMD, &[("t.csv", &log)], &["t.csv", "--current", "motor[0].current", "--continuous", "20 A", "--i2t", "2300 A2s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["overload_a2s"], 2233.3333333, 1e-6);
    let log = one_column("amps", &A);
    let (code, _, _) = run(CMD, &[("t.csv", &log)], &["t.csv", "--current", "amps", "--continuous", "20 A", "--i2t", "2300 A2s"]);
    assert_eq!(code, Some(2), "no unit anywhere");
    let (code, _, _) = run(CMD, &[("t.csv", &log)], &["t.csv", "--current", "amps", "--current-unit", "A", "--continuous", "20 A", "--i2t", "2300 A2s"]);
    assert_eq!(code, Some(0));
}

fn stall_log(stalled_speed: f64, run_speed: f64, speed_head: &str, command_after: f64) -> String {
    let mut s = format!("time,current (A),command (%),speed ({speed_head})\n");
    for i in 0..=60 {
        let on = i >= 5;
        let stall = (20..=29).contains(&i);
        s += &format!("{},{},{},{}\n", i as f64 / 10., if stall { 25 } else { 8 }, if on { command_after } else { 0. }, if stall || !on { stalled_speed * if stall { 1. } else { 0. } } else { run_speed });
    }
    s
}

fn stall(log: &str, time: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = vec!["s.csv", "--current", "current", "--continuous", "30 A", "--i2t", "100 A2s", "--speed", "speed", "--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", time];
    a.extend_from_slice(extra);
    run(CMD, &[("s.csv", log)], &a)
}

#[test]
fn a_stall_by_hand_with_the_step_of_the_log_in_the_verdict() {
    let log = stall_log(0., 3000., "rpm", 50.);
    let (code, words, j) = stall(&log, "0.5 s", &[]);
    assert_eq!(code, Some(3), "{words}");
    let c = check(&j, "Stall");
    assert_eq!(c["result"], "FAIL");
    close(&c["value"], 0.9, 1e-9);
    close(&c["margin"], -0.4, 1e-9);
    assert!(words.contains("from 2 s to 2.9 s"), "{words}");
    assert_eq!(check(&j, "Thermal rating")["result"], "PASS");
    let (code, words, j) = stall(&log, "1.2 s", &[]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Stall")["margin"], 0.3, 1e-9);
    // 0.9 s lasted, the limit is 1 s: the stall could have been 1.1 s. Not checked, and not a PASS.
    let (code, words, j) = stall(&log, "1 s", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Stall")["result"], "Not checked");
    assert!(words.contains("too coarse"), "{words}");
    // Just past the limit fails, at the limit it is not known.
    assert_eq!(stall(&log, "0.89 s", &[]).0, Some(3));
    assert_eq!(stall(&log, "0.9 s", &[]).0, Some(5));
}

#[test]
fn the_speed_may_be_in_another_unit_than_the_limit() {
    // 40 rad/s is 382 rpm: low. 60 rad/s is 573 rpm: not low, so a stall of 60 rad/s is no stall.
    let (code, words, j) = stall(&stall_log(40., 300., "rad/s", 50.), "0.5 s", &[]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Stall")["value"], 0.9, 1e-9);
    let (code, words, j) = stall(&stall_log(60., 300., "rad/s", 50.), "0.5 s", &[]);
    assert_eq!(code, Some(0), "{words}");
    assert!(check(&j, "Stall")["detail"].as_str().unwrap().contains("no sample has a current of 15 A"), "{words}");
    // A command in fractions against a limit in percent.
    let log = stall_log(0., 3000., "rpm", 0.5).replace("command (%)", "command (fraction)");
    assert_eq!(stall(&log, "0.5 s", &[]).0, Some(3));
}

#[test]
fn a_motor_never_asked_to_turn_or_a_speed_that_never_moves_is_not_checked() {
    // The command stays at 10 %, under the 20 % that asks the motor to turn: no stall can be seen, so no PASS.
    let (code, words, j) = stall(&stall_log(0., 3000., "rpm", 10.), "5 s", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Stall")["detail"].as_str().unwrap().contains("never commanded"), "{words}");
    // A speed sensor that reads 3000 all the time.
    let frozen: String = stall_log(0., 3000., "rpm", 50.).lines().enumerate().map(|(i, l)| if i == 0 { l.to_string() } else { let c: Vec<&str> = l.split(',').collect(); format!("{},{},{},3000", c[0], c[1], c[2]) }).collect::<Vec<_>>().join("\n") + "\n";
    let (code, words, _) = stall(&frozen, "5 s", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("dead or frozen"), "{words}");
    // A current that is the same all the time: thermal is Not checked.
    let (code, words, j) = thermal(&one_column("current (A)", &[5.; 20]), &["--i2t", "100 A2s"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Thermal rating")["result"], "Not checked");
}

#[test]
fn a_gap_a_cut_file_and_a_short_log_never_pass_but_a_fail_stays() {
    let mut rows: Vec<String> = one_column("current (A)", &A).lines().map(String::from).collect();
    rows.drain(7..10);
    let gap = rows.join("\n") + "\n";
    let (code, words, _) = thermal(&gap, &["--i2t", "9999 A2s"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap"), "{words}");
    let (code, _, _) = thermal(&gap, &["--i2t", "100 A2s"]);
    assert_eq!(code, Some(3), "a limit that is beaten stays a FAIL");
    // The last line has no line end: it may be cut.
    let cut = one_column("current (A)", &A).trim_end().to_string();
    let (code, words, _) = thermal(&cut, &["--i2t", "9999 A2s"]);
    assert_eq!(code, Some(5), "{words}");
    // Fewer than 10 samples.
    let (code, words, _) = thermal(&one_column("current (A)", &A[..9]), &["--i2t", "9999 A2s"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("only 9 samples"), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = one_column("current (A)", &A);
    let base = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["t.csv"];
        v.extend_from_slice(x);
        v
    };
    let s = stall_log(0., 3000., "rpm", 50.);
    let full = ["--current", "current", "--continuous", "20 A", "--i2t", "2300 A2s"];
    let with = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = base(&full);
        v.extend_from_slice(x);
        v
    };
    let nan = ok.replacen("\n3,30", "\n3,nan", 1);
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("no current signal", ok.clone(), base(&["--continuous", "20 A", "--i2t", "1 A2s"])),
        ("no continuous limit", ok.clone(), base(&["--current", "current", "--i2t", "1 A2s"])),
        ("no i2t limit", ok.clone(), base(&["--current", "current", "--continuous", "20 A"])),
        ("an i2t with no unit", ok.clone(), base(&["--current", "current", "--continuous", "20 A", "--i2t", "100"])),
        ("an i2t in amps", ok.clone(), base(&["--current", "current", "--continuous", "20 A", "--i2t", "100 A"])),
        ("an i2t of zero", ok.clone(), base(&["--current", "current", "--continuous", "20 A", "--i2t", "0 A2s"])),
        ("a negative continuous current", ok.clone(), base(&["--current", "current", "--continuous", "-20 A", "--i2t", "1 A2s"])),
        ("a continuous current in volts", ok.clone(), base(&["--current", "current", "--continuous", "20 V", "--i2t", "1 A2s"])),
        ("a signal that is not there", ok.clone(), base(&["--current", "amps", "--continuous", "20 A", "--i2t", "1 A2s"])),
        ("a current in volts", ok.replace("(A)", "(V)"), with(&[])),
        ("no unit", ok.replace(" (A)", ""), with(&[])),
        ("a number that is nan", nan, with(&[])),
        ("a blank cell", ok.replacen("\n3,30", "\n3,", 1), with(&[])),
        ("a decimal comma", ok.replacen("\n3,30", "\n3,30,5", 1), with(&[])),
        ("a word in a number cell", ok.replacen("\n3,30", "\n3,high", 1), with(&[])),
        ("an empty file", String::new(), with(&[])),
        ("only a heading", "time,current (A)\n".to_string(), with(&[])),
        ("times that go back", ok.replacen("\n4,30", "\n2,30", 1), with(&[])),
        ("a flag twice", ok.clone(), with(&["--continuous", "20 A"])),
        ("an unknown flag", ok.clone(), with(&["--wrong"])),
        ("a stall flag with no speed", ok.clone(), with(&["--stall-time", "1 s"])),
        ("a file that is not there", ok.clone(), vec!["gone.csv", "--current", "current", "--continuous", "20 A", "--i2t", "1 A2s"]),
    ];
    refused(CMD, "t.csv", cases);
    // The stall flags that are not all there, and units that do not fit the signal.
    let st = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["s.csv", "--current", "current", "--continuous", "30 A", "--i2t", "100 A2s", "--speed", "speed"];
        v.extend_from_slice(x);
        v
    };
    let all = ["--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "1 s"];
    let drop = |name: &str| -> Vec<&'static str> {
        let mut v = st(&[]);
        let mut i = 0;
        while i < all.len() {
            if all[i] != name {
                v.push(all[i]);
                v.push(all[i + 1]);
            }
            i += 2;
        }
        v
    };
    let mut cases: Vec<(&str, String, Vec<&str>)> = vec![];
    for (what, name) in [("no command", "--command"), ("no stall current", "--stall-current"), ("no command minimum", "--command-min"), ("no speed limit", "--speed-low"), ("no stall time", "--stall-time")] {
        cases.push((what, s.clone(), drop(name)));
    }
    cases.push(("a command minimum in volts", s.clone(), st(&["--command", "command", "--stall-current", "15 A", "--command-min", "20 V", "--speed-low", "500 rpm", "--stall-time", "1 s"])));
    cases.push(("a speed limit in metres", s.clone(), st(&["--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 m", "--stall-time", "1 s"])));
    cases.push(("a stall time of zero", s.clone(), st(&["--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "0 s"])));
    cases.push(("a stall time with no unit", s.clone(), st(&["--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "1"])));
    cases.push(("a speed that is not there", s.clone(), vec!["s.csv", "--current", "current", "--continuous", "30 A", "--i2t", "100 A2s", "--speed", "rpm", "--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "1 s"]));
    cases.push(("the heading and --speed-unit differ", s.clone(), st(&["--speed-unit", "m/s", "--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "1 s"])));
    cases.push(("a stall current of zero", s.clone(), st(&["--command", "command", "--stall-current", "0 A", "--command-min", "20 %", "--speed-low", "500 rpm", "--stall-time", "1 s"])));
    refused(CMD, "s.csv", cases);
}
