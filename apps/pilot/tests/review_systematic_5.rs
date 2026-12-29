//! Independent re-check of Pilot round five. Every single-log check (vibe, gps, track, step, rate, sensors, ending) is run on a
//! log whose last record may be cut, and must not say PASS (exit 0): the last record could change its verdict. `pilot compare`
//! and the limits of `pilot check` are held in cut_binary and review_systematic_4. Each test first runs the same log WHOLE
//! (a line end at the end) and wants the PASS, so that a failure below is the cut and not the fixture.

use std::process::Command;

fn dir() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rs5-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `pilot <cmd> <log>` with the sheet written beside it as `<cmd>.txt`.
fn run(cmd: &str, name: &str, log: &[u8], sheet: &str) -> (Option<i32>, String) {
    let d = dir();
    std::fs::write(d.join(name), log).unwrap();
    std::fs::write(d.join(format!("{cmd}.txt")), sheet).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(cmd).arg(d.join(name)).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// The whole log passes (the fixture is sound), the log with its line end taken off must not.
fn cut_must_not_pass(cmd: &str, whole: &str, sheet: &str) {
    let (c, out) = run(cmd, "a.csv", whole.as_bytes(), sheet);
    assert_eq!(c, Some(0), "FIXTURE: the whole log should pass: {out}");
    let (c, out) = run(cmd, "a.csv", whole.trim_end_matches('\n').as_bytes(), sheet);
    assert_ne!(c, Some(0), "FALSE PASS: {cmd} passed a log whose last row may be cut: {out}");
}

fn csv5(head: &str, last: usize, f: impl Fn(usize) -> String) -> String {
    let mut s = format!("{head}\n");
    for i in 0..=last {
        s += &format!("{},{}\n", i as f64 / 5., f(i));
    }
    s
}

#[test]
fn vibe_passes_a_log_whose_last_sample_may_be_cut() {
    let mut s = String::from("time,ax,ay,az\n");
    for i in 0..=3000 {
        let t = i as f64 / 1000.;
        let v = 2. * (std::f64::consts::TAU * 50. * t).sin();
        s += &format!("{t},{v},{v},{}\n", if i == 3000 { "0".to_string() } else { v.to_string() });
    }
    cut_must_not_pass("vibe", &s, "Sensor: Accel | ax, m/s2 | ay, m/s2 | az, m/s2\nSpan: whole record\nPeak <= 3 m/s2\n");
}

#[test]
fn gps_passes_a_log_whose_last_fix_may_be_cut() {
    let s = csv5("time,sats,hdop,acc,fix", 50, |_| "12,0.8,1,3".into());
    cut_must_not_pass("gps", &s, "Receiver: GPS | satellites = sats | hdop = hdop | accuracy = acc | fix = fix\nSpan: whole record\nFix >= 3\n");
}

#[test]
fn gps_passes_a_log_whose_last_row_lost_its_fix_cell() {
    // The last row ends after the accuracy: the fix cell is not there, and the line has no end.
    let mut s = csv5("time,sats,hdop,acc,fix", 49, |_| "12,0.8,1,3".into());
    let spec = "Receiver: GPS | satellites = sats | hdop = hdop | accuracy = acc | fix = fix\nSpan: whole record\nFix >= 3\nSatellites >= 8\n";
    let (c, out) = run("gps", "a.csv", s.as_bytes(), spec);
    assert_eq!(c, Some(0), "FIXTURE: {out}");
    s += "10,12,0.8,1";
    let (c, out) = run("gps", "a.csv", s.as_bytes(), spec);
    assert_ne!(c, Some(0), "FALSE PASS: {out}");
}

#[test]
fn track_passes_a_log_whose_last_row_may_be_cut() {
    let s = csv5("time,roll,want", 50, |_| "0,0".into());
    cut_must_not_pass("track", &s, "Axis: Roll | measured = roll, deg | setpoint = want, deg\nSpan: whole record\nWorst error <= 5 deg\n");
}

#[test]
fn track_passes_a_log_whose_last_measured_value_may_be_cut() {
    // The measured value is the last column of the last row: 4 may be 45.
    let s = csv5("time,want,roll", 50, |i| if i == 50 { "0,4".into() } else { "0,0".into() });
    cut_must_not_pass("track", &s, "Axis: Roll | measured = roll, deg | setpoint = want, deg\nSpan: whole record\nWorst error <= 5 deg\n");
}

#[test]
fn rate_passes_a_log_whose_last_row_may_be_cut() {
    let s = csv5("time,want,gyro", 50, |_| "0,0".into());
    cut_must_not_pass("rate", &s, "Axis: Roll | measured = gyro, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 30 deg/s\n");
}

#[test]
fn step_passes_a_log_whose_last_response_may_be_cut() {
    let mut s = String::from("time,cmd,y\n");
    for i in 0..=400 {
        let t = i as f64 / 100.;
        let (c, y) = if t < 1. { (0., 0.) } else { (1., 1. - (-(t - 1.) / 0.2).exp()) };
        s += &format!("{t},{c},{y}\n");
    }
    cut_must_not_pass("step", &s, "Loop: L | cmd | y\nFinal error <= 2 %\n");
}

#[test]
fn sensors_passes_a_log_whose_last_clip_count_may_be_cut() {
    let mut s = String::from("time,CTUN.ThO,VIBE.Clip\n");
    for i in 0..=300 {
        s += &format!("{},0.5,0\n", i as f64 / 10.);
    }
    cut_must_not_pass("sensors", &s, "Span: whole record\nClipping events <= 0\n");
}

#[test]
fn ending_passes_a_log_whose_last_height_may_be_cut() {
    // 4 m up at the end would be 45 m cut: the last field is the height.
    let mut s = String::from("time,CTUN.ThO,CTUN.Alt\n");
    for i in 0..=300 {
        let t = i as f64 / 10.;
        let (landed, h) = if !(5. ..25.).contains(&t) { (0, 0) } else { (1, 20) };
        s += &format!("{t},{landed},{}\n", if i == 300 { 2 } else { h });
    }
    cut_must_not_pass("ending", &s, "Ends within <= 2 m of the ground\n");
}

// A binary log: the last message is lost whole when the file is cut inside it.
mod binary {
    use super::*;
    use pilot::dataflash::write::{fmt, message};

    /// 51 messages of one kind at 5 a second, `last` the values of the last one. Cut 3 bytes off the end when `cut`.
    fn bin(name: &str, fields: &str, types: &str, rows: &dyn Fn(usize) -> Vec<f32>, last: Vec<f32>, cut: bool) -> Vec<u8> {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 10, (3 + 8 + 4 * (types.len() - 1)) as u8, name, types, fields);
        for i in 0..=50usize {
            let mut b = (i as u64 * 200_000).to_le_bytes().to_vec();
            for x in if i == 50 { last.clone() } else { rows(i) } {
                b.extend(x.to_le_bytes());
            }
            message(&mut v, 10, &b);
        }
        if cut {
            v.truncate(v.len() - 3);
        }
        v
    }

    fn both(cmd: &str, whole: Vec<u8>, cut: Vec<u8>, sheet: &str) {
        let (c, out) = run(cmd, "a.bin", &whole, sheet);
        assert_eq!(c, Some(0), "FIXTURE: {out}");
        let (c, out) = run(cmd, "a.bin", &cut, sheet);
        assert_ne!(c, Some(0), "FALSE PASS: {cmd} passed a log whose last message was lost: {out}");
    }

    #[test]
    fn gps_passes_a_binary_log_whose_last_message_was_lost() {
        let r = |_: usize| vec![12.];
        // The last message held 3 satellites; the file ends inside it. Whole, it is 12 (the fixture); cut, the 3 is lost.
        let sheet = "Receiver: GPS | satellites = GPS.NSats\nSpan: whole record\nSatellites >= 8\n";
        both("gps", bin("GPS", "TimeUS,NSats", "Qf", &r, vec![12.], false), bin("GPS", "TimeUS,NSats", "Qf", &r, vec![3.], true), sheet);
    }

    #[test]
    fn track_passes_a_binary_log_whose_last_message_was_lost() {
        let r = |_: usize| vec![0., 0.];
        let sheet = "Axis: Roll | measured = ATT.Roll | setpoint = ATT.DesRoll\nSpan: whole record\nWorst error <= 5 deg\n";
        both("track", bin("ATT", "TimeUS,Roll,DesRoll", "Qff", &r, vec![0., 0.], false), bin("ATT", "TimeUS,Roll,DesRoll", "Qff", &r, vec![40., 0.], true), sheet);
    }

    #[test]
    fn rate_passes_a_binary_log_whose_last_message_was_lost() {
        let r = |_: usize| vec![0., 0.];
        let sheet = "Axis: Roll | measured = RATE.R | setpoint = RATE.RDes, deg/s\nSpan: whole record\nWorst error <= 30 deg/s\n";
        let sheet = sheet.replace("RATE.R |", "RATE.R, deg/s |");
        both("rate", bin("RATE", "TimeUS,R,RDes", "Qff", &r, vec![0., 0.], false), bin("RATE", "TimeUS,R,RDes", "Qff", &r, vec![200., 0.], true), &sheet);
    }
}

// The other side of the design: a whole log with no final newline is not wrongly refused when nothing is compared with it.
#[test]
fn two_identical_logs_with_no_line_end_and_a_repeated_last_time_are_the_same() {
    let mut s = String::from("time,alt_m,speed\n");
    for i in 0..30 {
        s += &format!("{i},50,1\n");
    }
    s += "29,50,1"; // the last time again, as autopilots write it
    let d = dir();
    std::fs::write(d.join("a.csv"), &s).unwrap();
    std::fs::write(d.join("b.csv"), &s).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(d.join("a.csv")).arg(d.join("b.csv")).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "identical files, no limit: {}", String::from_utf8_lossy(&o.stdout));
}
