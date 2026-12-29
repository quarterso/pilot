//! Round 8, row 98: `pilot noise`. The logs are MADE BY THIS TEST (a made-up gyro). The values come from a small generator that
//! python3 runs the same way (a linear congruential generator, s = (s * 1103515245 + 12345) mod 2^31, w = 2 s / 2^31 - 1, two
//! draws for each sample: value = bias + white * w + drift, drift += walk * w2), 400 samples at 100 Hz.
//! Log A: white 0.05, walk 0, bias 0.3, seed 7. Worked a second way (python3):
//!   mean 0.30234397696889936, standard deviation (n - 1) 0.029249461833786985, median 0.30221097348257897, the farthest sample from
//!   the median 0.05198710793629291. Allan deviation, non-overlapping, tau 0.01 0.02 0.04 0.08 0.16 0.32 s:
//!   0.028320231684035205 (400 clusters) 0.020417783918104167 (200) 0.013837795598240062 (100) 0.010700316661597379 (50)
//!   0.009460581132915029 (25) 0.0055372543954958905 (12). It falls all the way: no minimum is seen.
//! Log B: the same with a random walk of 0.03 in the drift. mean 0.13989609814640147, sd 0.1368938238939048, median
//!   0.11482407784555126, the farthest from the median 0.33921624672133466. Allan: 0.03048060670806174 0.02407050324152492
//!   0.022569720349385577 (tau 0.04 s, the minimum) 0.026211116847580655 0.036934693321373606 0.04760782690183953: it has turned up;
//!   the minimum divided by 0.664 is 0.033990542694857795.

use std::process::Command;

use serde_json::Value;

fn run(file: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-noise-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("g.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("noise").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

fn data(n: usize, white: f64, walk: f64, bias: f64, seed: u64) -> Vec<f64> {
    let mut s = seed;
    let mut d = 0.0;
    let mut out = vec![];
    for _ in 0..n {
        s = (s * 1103515245 + 12345) % 2147483648;
        let w = 2.0 * (s as f64 / 2147483648.0) - 1.0;
        s = (s * 1103515245 + 12345) % 2147483648;
        let w2 = 2.0 * (s as f64 / 2147483648.0) - 1.0;
        d += walk * w2;
        out.push(bias + white * w + d);
    }
    out
}

fn csv(head: &str, v: &[f64]) -> String {
    let mut s = format!("{head}\n");
    for (i, x) in v.iter().enumerate() {
        s += &format!("{},{x}\n", i as f64 / 100.);
    }
    s
}

fn a() -> Vec<f64> {
    data(400, 0.05, 0., 0.3, 7)
}

fn b() -> Vec<f64> {
    data(400, 0.05, 0.03, 0.3, 7)
}

const HEAD: &str = "time,gyro (deg/s)";

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

#[test]
fn noise_bias_and_the_allan_curve_of_a_still_log_by_hand() {
    let (code, words, j) = run(&csv(HEAD, &a()), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--noise-max", "0.03 deg/s", "--bias-max", "0.01 deg/s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["mean"], 0.30234397696889936, 1e-12);
    close(&j["std"], 0.029249461833786985, 1e-12);
    close(&j["median"], 0.30221097348257897, 1e-12);
    close(&j["largest_distance_from_median"], 0.05198710793629291, 1e-12);
    close(&j["bias"], 0.30234397696889936 - 0.3, 1e-12);
    close(&j["rate_hz"], 100., 1e-9);
    close(&check(&j, "Noise")["margin"], 0.03 - 0.029249461833786985, 1e-12);
    close(&check(&j, "Bias")["margin"], 0.01 - 0.00234397696889936, 1e-12);
    let want = [(0.01, 0.028320231684035205, 400), (0.02, 0.020417783918104167, 200), (0.04, 0.013837795598240062, 100), (0.08, 0.010700316661597379, 50), (0.16, 0.009460581132915029, 25), (0.32, 0.0055372543954958905, 12)];
    let got = j["allan"].as_array().unwrap();
    assert_eq!(got.len(), 6);
    for (g, (tau, dev, k)) in got.iter().zip(want) {
        close(&g["tau_s"], tau, 1e-12);
        close(&g["deviation"], dev, 1e-12);
        assert_eq!(g["clusters"].as_u64(), Some(k));
    }
    assert_eq!(j["allan_minimum"]["passed"], false);
    assert!(words.contains("no minimum is seen"), "{words}");
    assert_eq!(check(&j, "Still log")["result"], "PASS");
}

#[test]
fn a_curve_that_turns_up_gives_the_bias_instability() {
    let (code, words, j) = run(&csv(HEAD, &b()), &["g.csv", "--signal", "gyro", "--motion-max", "0.4 deg/s"]);
    assert_eq!(code, Some(5), "no reference, so the bias is not checked: {words}");
    close(&j["mean"], 0.13989609814640147, 1e-12);
    close(&j["std"], 0.1368938238939048, 1e-12);
    assert_eq!(j["allan_minimum"]["passed"], true);
    close(&j["allan_minimum"]["tau_s"], 0.04, 1e-12);
    close(&j["allan_minimum"]["deviation"], 0.022569720349385577, 1e-12);
    close(&j["allan_minimum"]["bias_instability"], 0.033990542694857795, 1e-12);
    assert!(words.contains("bias instability is about 0.034 deg/s") && words.contains("IEEE 952 was not opened"), "{words}");
    assert_eq!(check(&j, "Bias")["result"], "Not checked");
    assert_eq!(check(&j, "Allan deviation")["result"], "PASS");
}

#[test]
fn a_log_that_is_not_still_is_not_checked_and_at_the_edge_it_is() {
    // B wanders 0.339 from its median: 0.3 is too tight.
    let (code, words, j) = run(&csv(HEAD, &b()), &["g.csv", "--signal", "gyro", "--motion-max", "0.3 deg/s", "--reference", "0 deg/s", "--noise-max", "1 deg/s"]);
    assert_eq!(code, Some(5), "{words}");
    for n in ["Still log", "Noise", "Bias", "Allan deviation"] {
        assert_eq!(check(&j, n)["result"], "Not checked", "{n}");
    }
    assert!(words.contains("the log is not still") && !words.contains("PASS"), "{words}");
    // Exactly the farthest sample: still. A hair less: not.
    let (code, words, _) = run(&csv(HEAD, &b()), &["g.csv", "--signal", "gyro", "--motion-max", "0.33921624672133466 deg/s", "--reference", "0 deg/s", "--noise-max", "1 deg/s"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, _, _) = run(&csv(HEAD, &b()), &["g.csv", "--signal", "gyro", "--motion-max", "0.3392 deg/s", "--reference", "0 deg/s", "--noise-max", "1 deg/s"]);
    assert_eq!(code, Some(5));
    // A spike in a still log makes it not still.
    let mut s = a();
    s[200] = 2.;
    let (code, words, _) = run(&csv(HEAD, &s), &["g.csv", "--signal", "gyro", "--motion-max", "0.5 deg/s"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("the sample at 2 s is"), "{words}");
}

#[test]
fn the_limits_pass_at_the_edge_and_fail_just_past_it() {
    let sd = 0.029249461833786985;
    let bias = 0.30234397696889936 - 0.3;
    let args = |n: f64, b: f64| -> Vec<String> { ["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--noise-max", &format!("{n} deg/s"), "--bias-max", &format!("{b} deg/s")].iter().map(|s| s.to_string()).collect() };
    let go = |n: f64, b: f64| {
        let v = args(n, b);
        let a: Vec<&str> = v.iter().map(String::as_str).collect();
        run(&csv(HEAD, &a_data()), &a)
    };
    assert_eq!(go(sd, bias).0, Some(0));
    let (code, words, j) = go(sd * 0.999, bias);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Noise")["result"], "FAIL");
    let (code, words, j) = go(sd, bias * 0.999);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Bias")["result"], "FAIL");
}

fn a_data() -> Vec<f64> {
    a()
}

#[test]
fn units_are_converted_between_known_ones_and_kept_for_unknown_ones() {
    // The limits and the reference in rad/s against a gyro in deg/s: 0.3 deg/s = 0.005235987755982988 rad/s, 0.1 rad/s = 5.73 deg/s.
    let (code, words, j) = run(&csv(HEAD, &a()), &["g.csv", "--signal", "gyro", "--motion-max", "0.01 rad/s", "--reference", "0.005235987755982988 rad/s", "--noise-max", "0.001 rad/s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bias"], 0.30234397696889936 - 0.3, 1e-9);
    // An accelerometer in m/s^2, a unit that is not in Pilot's table: the limits must say the same unit.
    let acc = csv("time,accel (m/s^2)", &a());
    let (code, words, _) = run(&acc, &["g.csv", "--signal", "accel", "--motion-max", "0.1 m/s^2", "--noise-max", "0.03 m/s^2"]);
    assert_eq!(code, Some(5), "the bias has no reference: {words}");
    let (code, words, _) = run(&acc, &["g.csv", "--signal", "accel", "--motion-max", "0.1 m/s^2", "--reference", "0.3 m/s^2", "--noise-max", "0.03 m/s^2"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, _, _) = run(&acc, &["g.csv", "--signal", "accel", "--motion-max", "0.1 g"]);
    assert_eq!(code, Some(2));
    // The unit on the command line, for a heading that has none.
    let (code, words, _) = run(&csv("time,gyro", &a()), &["g.csv", "--signal", "gyro", "--unit", "deg/s", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn a_short_log_an_uneven_log_and_a_cut_log_are_not_checked_where_they_cannot_be() {
    // 60 samples: noise and bias are told, the Allan curve is too short.
    let (code, words, j) = run(&csv(HEAD, &a()[..60]), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Allan deviation")["result"], "Not checked");
    assert_eq!(check(&j, "Noise")["result"], "PASS");
    assert!(words.contains("the log is too short"), "{words}");
    // --min-clusters moves the end of the curve.
    let (code, _, j) = run(&csv(HEAD, &a()), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--min-clusters", "20"]);
    assert_eq!(code, Some(0));
    assert_eq!(j["allan"].as_array().unwrap().len(), 5);
    let (code, words, _) = run(&csv(HEAD, &a()), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--min-clusters", "100"]);
    assert_eq!(code, Some(5), "{words}");
    // A hole in the samples: the rate is not even.
    let mut hole = String::from("time,gyro (deg/s)\n");
    for (i, x) in a().iter().enumerate().filter(|(i, _)| !(100..103).contains(i)) {
        hole += &format!("{},{x}\n", i as f64 / 100.);
    }
    let (code, words, j) = run(&hole, &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Allan deviation")["result"], "Not checked");
    assert!(words.contains("the samples are not even"), "{words}");
    for name in ["Still log", "Noise"] {
        assert_eq!(check(&j, name)["result"], "Not checked", "{name}: {words}");
    }
    assert!(words.contains("the log has a gap of"), "{words}");
    // The part judged begins inside a hole from 1 s to 1.5 s, or ends after the log does.
    let mut hole = String::from("time,gyro (deg/s)\n");
    for (i, x) in a().iter().enumerate().filter(|(i, _)| !(101..150).contains(i)) {
        hole += &format!("{},{x}\n", i as f64 / 100.);
    }
    for (file, part) in [(&hole, ["--from", "1.2 s"]), (&hole, ["--to", "1.2 s"]), (&csv(HEAD, &a()), ["--to", "9 s"])] {
        let (code, words, j) = run(file, &[&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s"][..], &part[..]].concat());
        assert_eq!(code, Some(5), "{part:?}: {words}");
        assert_eq!(check(&j, "Noise")["result"], "Not checked", "{part:?}: {words}");
    }
    // The file ends with no line end.
    let s = csv(HEAD, &a());
    let (code, words, _) = run(s.trim_end(), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    // Only part of the log.
    let (code, _, j) = run(&csv(HEAD, &a()), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--from", "1 s", "--to", "3 s"]);
    assert!(code == Some(0) || code == Some(5));
    assert_eq!(j["samples"].as_u64(), Some(201));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = csv(HEAD, &a());
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let nan = {
        let mut l: Vec<String> = ok.lines().map(String::from).collect();
        l[10] = "0.09,nan".into();
        l.join("\n") + "\n"
    };
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no signal", ok.clone(), v(&["g.csv", "--motion-max", "0.1 deg/s"])),
        ("no motion limit", ok.clone(), v(&["g.csv", "--signal", "gyro"])),
        ("a motion limit with no unit", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1"])),
        ("a motion limit of zero", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0 deg/s"])),
        ("a negative motion limit", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "-1 deg/s"])),
        ("a motion limit in the wrong kind of unit", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 m"])),
        ("a reference in another kind of unit", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "1 m"])),
        ("a reference with no unit", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0"])),
        ("a noise limit of zero", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--noise-max", "0 deg/s"])),
        ("a bias limit with no reference", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--bias-max", "0.1 deg/s"])),
        ("a signal that is not there", ok.clone(), v(&["g.csv", "--signal", "gyroscope", "--motion-max", "0.1 deg/s"])),
        ("no unit anywhere", ok.replace(" (deg/s)", ""), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("the heading and --unit differ", ok.clone(), v(&["g.csv", "--signal", "gyro", "--unit", "rad/s", "--motion-max", "0.1 deg/s"])),
        ("a number that is nan", nan, v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("a word in a number cell", ok.replace("0.09,", "0.09,quiet\n0.095,"), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("a decimal comma", ok.replace("0.09,", "0,09,"), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("an empty file", String::new(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("only 9 samples", csv(HEAD, &a()[..9]), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("a part that ends before it begins", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--from", "3 s", "--to", "1 s"])),
        ("clusters of fewer than 3", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--min-clusters", "2"])),
        ("clusters that are not whole", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--min-clusters", "10.5"])),
        ("the same flag twice", ok.clone(), v(&["g.csv", "--signal", "gyro", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
        ("an unknown flag", ok.clone(), v(&["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--wrong"])),
        ("a file that is not there", ok.clone(), v(&["gone.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s"])),
    ];
    for (name, file, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&file, &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}

#[test]
fn a_sensor_that_never_changes_has_no_noise_figure() {
    let (code, words, j) = run(&csv(HEAD, &[0.3; 400]), &["g.csv", "--signal", "gyro", "--motion-max", "0.1 deg/s", "--reference", "0.3 deg/s", "--noise-max", "0.03 deg/s", "--bias-max", "0.01 deg/s"]);
    assert_eq!(code, Some(5), "a dead sensor has no noise: {words}");
    assert!(words.contains("every sample is the same") && j["checks"].as_array().unwrap().iter().all(|c| c["result"] != "PASS"), "{words}");
}
