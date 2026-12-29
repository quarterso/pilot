//! Independent re-check of Pilot round six: the cut value (125 written as "12") holds a limit with it AND without it, while the
//! real value crossed it. Every single-log check must still not say PASS. Each test runs the log WHOLE first (a line end at
//! the end) and wants the PASS; then the same with the line end taken off, which must not pass. Compare: byte-identical rule.

use std::process::Command;

fn dir() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rs6-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(cmd: &str, name: &str, log: &[u8], sheet: &str) -> (Option<i32>, String) {
    let d = dir();
    std::fs::write(d.join(name), log).unwrap();
    std::fs::write(d.join(format!("{cmd}.txt")), sheet).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(cmd).arg(d.join(name)).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn cut_must_not_pass(cmd: &str, whole: &str, sheet: &str) {
    let (c, out) = run(cmd, "a.csv", whole.as_bytes(), sheet);
    assert_eq!(c, Some(0), "FIXTURE: the whole log should pass: {out}");
    let (c, out) = run(cmd, "a.csv", whole.trim_end_matches('\n').as_bytes(), sheet);
    assert_ne!(c, Some(0), "FALSE PASS: {cmd} passed a log whose last value 12 may be 125: {out}");
}

fn csv5(head: &str, last: usize, f: impl Fn(usize) -> String) -> String {
    let mut s = format!("{head}\n");
    for i in 0..=last {
        s += &format!("{},{}\n", i as f64 / 5., f(i));
    }
    s
}

#[test]
fn vibe_max_100_last_sample_12_may_be_125() {
    let mut s = String::from("time,ax,ay,az\n");
    for i in 0..=3000 {
        let t = i as f64 / 1000.;
        let v = 2. * (std::f64::consts::TAU * 50. * t).sin();
        s += &format!("{t},{v},{v},{}\n", if i == 3000 { "12".to_string() } else { v.to_string() });
    }
    cut_must_not_pass("vibe", &s, "Sensor: Accel | ax, m/s2 | ay, m/s2 | az, m/s2\nSpan: whole record\nPeak <= 100 m/s2\n");
}

#[test]
fn gps_hdop_last_12_may_be_125() {
    let s = csv5("time,sats,acc,fix,hdop", 50, |_| "12,1,3,12".into());
    cut_must_not_pass("gps", &s, "Receiver: GPS | satellites = sats | hdop = hdop | accuracy = acc | fix = fix\nSpan: whole record\nHdop <= 100\n");
}

#[test]
fn gps_accuracy_last_value_alone_decides() {
    let s = csv5("time,sats,hdop,fix,acc", 50, |i| if i == 50 { "12,0.8,3,2".into() } else { "12,0.8,3,1".into() });
    cut_must_not_pass("gps", &s, "Receiver: GPS | satellites = sats | hdop = hdop | accuracy = acc | fix = fix\nSpan: whole record\nAccuracy <= 100 m\n");
}

#[test]
fn track_error_last_measured_12_may_be_125() {
    let s = csv5("time,want,roll", 50, |i| if i == 50 { "0,12".into() } else { "0,0".into() });
    cut_must_not_pass("track", &s, "Axis: Roll | measured = roll, deg | setpoint = want, deg\nSpan: whole record\nWorst error <= 100 deg\n");
}

#[test]
fn rate_error_last_measured_12_may_be_125() {
    let s = csv5("time,want,gyro", 50, |i| if i == 50 { "0,12".into() } else { "0,0".into() });
    cut_must_not_pass("rate", &s, "Axis: Roll | measured = gyro, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 100 deg/s\n");
}

#[test]
fn step_final_value_last_12_may_be_125() {
    let mut s = String::from("time,cmd,y\n");
    for i in 0..=400 {
        let t = i as f64 / 100.;
        let (c, y) = if t < 1. { (0., 0.) } else { (1., 1. - (-(t - 1.) / 0.2).exp()) };
        s += &format!("{t},{c},{}\n", if i == 400 { "1.0".to_string() } else { y.to_string() });
    }
    cut_must_not_pass("step", &s, "Loop: L | cmd | y\nFinal error <= 20 %\n");
}

#[test]
fn sensors_clip_count_last_1_may_be_12() {
    let mut s = String::from("time,CTUN.ThO,VIBE.Clip\n");
    for i in 0..=300 {
        s += &format!("{},0.5,{}\n", i as f64 / 10., if i == 300 { 1 } else { 0 });
    }
    cut_must_not_pass("sensors", &s, "Span: whole record\nClipping events <= 100\n");
}

#[test]
fn ending_height_last_value_alone_decides() {
    // 12 m at the end may be 125 m; the limit is 200 m, so 12 and "nothing" both hold.
    let mut s = String::from("time,CTUN.ThO,CTUN.Alt\n");
    for i in 0..=300 {
        let t = i as f64 / 10.;
        let (landed, h) = if !(5. ..25.).contains(&t) { (0, 0) } else { (1, 20) };
        s += &format!("{t},{landed},{}\n", if i == 300 { 12 } else { h });
    }
    cut_must_not_pass("ending", &s, "Ends within <= 200 m of the ground\n");
}

fn put(bytes: &[u8], name: &str) -> std::path::PathBuf {
    let d = dir();
    std::fs::write(d.join(name), bytes).unwrap();
    d.join(name)
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn alt(n: usize, last: &str, nl: bool) -> String {
    let mut s = String::from("time,speed,alt_m\n");
    for i in 0..n {
        s += &format!("{i},1,50\n");
    }
    s += &format!("{n},1,{last}");
    if nl {
        s += "\n";
    }
    s
}

#[test]
fn compare_one_cut_one_whole_same_content_is_not_same() {
    let (a, b) = (put(alt(30, "50", true).as_bytes(), "a.csv"), put(alt(30, "50", false).as_bytes(), "b.csv"));
    let (c, out) = compare(&a, &b, &[]);
    assert_ne!(c, Some(0), "one cut, one whole, must not be a clean same: {out}");
    let (c, out) = compare(&b, &a, &[]);
    assert_ne!(c, Some(0), "old cut, new whole: {out}");
}

#[test]
fn compare_two_different_cut_files_are_not_same() {
    let (a, b) = (put(alt(30, "5", false).as_bytes(), "a.csv"), put(alt(30, "50", false).as_bytes(), "b.csv"));
    let (c, out) = compare(&a, &b, &[]);
    assert_ne!(c, Some(0), "two different cut files: {out}");
}

#[test]
fn compare_identical_cut_files_with_a_limit_the_cut_could_change_are_not_passed() {
    let f = alt(30, "12", false);
    let (a, b) = (put(f.as_bytes(), "a.csv"), put(f.as_bytes(), "b.csv"));
    let (c, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(c, Some(0), "identical cut files, but 12 may be 125 against a max of 100: {out}");
}

#[test]
fn compare_identical_cut_files_are_same_with_a_note() {
    let f = alt(30, "50", false);
    let (a, b) = (put(f.as_bytes(), "a.csv"), put(f.as_bytes(), "b.csv"));
    let (c, out) = compare(&a, &b, &[]);
    assert_eq!(c, Some(0), "{out}");
    assert!(out.to_lowercase().contains("cut"), "needs the note: {out}");
}
