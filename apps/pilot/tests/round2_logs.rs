//! Round 2, rows 3, 4, 5, 7, 12 and 14, on the command line: a file is written, `pilot` is run on it, and the words and the
//! exit code are read. Every number is worked out by hand in the comment above its test.

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::dataflash::write::{fmt, message};
use pilot::tlog::write::packet;

fn put_as(bytes: &[u8], name: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-round2-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn run(args: &[&str], files: &[&Path]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).args(files).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn flight(f: &Path) -> (Option<i32>, String) {
    run(&["flight"], &[f])
}

fn compare(a: &Path, b: &Path, limit: &str) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(["--limit", limit]).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

// ---------- ArduPilot logs: motors (row 14), estimator (row 12), crash (row 7)

/// A copter log of 30 s at 10 Hz. `motors(t)` gives the four outputs in microseconds, `ratios(t)` the four innovation test
/// ratios (core 1), when there are some; `err` gives (time, subsystem, code) of the errors.
fn copter(motors: impl Fn(f64) -> [u16; 4], ratios: Option<&dyn Fn(f64) -> [f32; 4]>, err: &[(f64, u8, u8)]) -> Vec<u8> {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
    fmt(&mut v, 20, 3 + 8 + 8, "RCOU", "QHHHH", "TimeUS,C1,C2,C3,C4");
    if ratios.is_some() {
        fmt(&mut v, 21, 3 + 8 + 16, "XKF4", "Qffff", "TimeUS,SM,SP,SV,SH");
    }
    fmt(&mut v, 22, 3 + 8 + 2, "ERR", "QBB", "TimeUS,Subsys,ECode");
    let mut m = 1_000_000u64.to_le_bytes().to_vec();
    let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
    words.resize(64, 0);
    m.extend(words);
    message(&mut v, 12, &m);
    for i in 0..300u32 {
        let t = f64::from(i) / 10.;
        let us = (1_000_000 + u64::from(i) * 100_000).to_le_bytes();
        let mut b = us.to_vec();
        motors(t).iter().for_each(|x| b.extend(x.to_le_bytes()));
        message(&mut v, 20, &b);
        if let Some(r) = ratios {
            let mut b = us.to_vec();
            r(t).iter().for_each(|x| b.extend(x.to_le_bytes()));
            message(&mut v, 21, &b);
        }
    }
    for (t, sub, code) in err {
        let mut b = (1_000_000 + (t * 1e6) as u64).to_le_bytes().to_vec();
        b.extend([*sub, *code]);
        message(&mut v, 22, &b);
    }
    v
}

fn level(_: f64) -> [u16; 4] {
    [1500; 4]
}

/// Motor 1 is held at 2000 us (full) for 5 s, from second 10 to 15: its samples at 10.0 to 14.9 are 50, and each is worth the
/// 0.1 s to the next, so 5.0 s. The others stay at 1500 (50 %).
#[test]
fn a_motor_at_its_limit_is_named_with_its_seconds() {
    let f = put_as(&copter(|t| if (10. ..15.).contains(&t) { [2000, 1500, 1500, 1500] } else { level(t) }, None, &[]), "a.bin");
    let (code, out) = flight(&f);
    assert!(out.contains("Motor 1 at its limit for 5.0 s"), "{out}");
    assert!(!out.contains("Motor 2 at its limit") && !out.contains("Motor 3 at its limit") && !out.contains("above the average"), "{out}");
    assert_eq!(code, Some(0), "a watch is no problem of the flight: {out}");
}

/// The limit is 98 %: 1980 us is (1980 - 1000) / 1000 = 0.98 and counts, 1979 us is 0.979 and does not.
#[test]
fn a_motor_exactly_at_98_percent_counts_and_one_unit_under_does_not() {
    let at = |us: u16| flight(&put_as(&copter(move |t| if (10. ..15.).contains(&t) { [us, 1500, 1500, 1500] } else { level(t) }, None, &[]), "a.bin")).1;
    assert!(at(1980).contains("Motor 1 at its limit"), "{}", at(1980));
    assert!(!at(1979).contains("Motor 1 at its limit"), "{}", at(1979));
}

/// Motor 2 at 1650 (0.65) all flight, the others at 1500 (0.5): the mean of the four is 0.5375, and 0.65 / 0.5375 = 1.2093, so
/// "21 % above the average". At 1600 (0.6): mean 0.525, 0.6 / 0.525 = 1.1429, under the 15 % that Pilot reports: nothing.
#[test]
fn an_imbalance_of_21_percent_is_said_and_one_of_14_is_not() {
    let out = |us: u16| flight(&put_as(&copter(move |_| [1500, us, 1500, 1500], None, &[]), "a.bin")).1;
    assert!(out(1650).contains("Motor 2 output 21 % above the average"), "{}", out(1650));
    assert!(!out(1600).contains("above the average"), "{}", out(1600));
}

/// A log with two motor outputs, or with outputs that never left 0, is not "balanced": it says it did not look.
#[test]
fn fewer_than_three_motors_is_not_checked_and_not_balanced() {
    let (_, none) = flight(&put_as(&copter(|_| [0; 4], None, &[]), "a.bin"));
    assert!(none.contains("Not checked") && none.contains("Motors: the log does not have three or more readable motor outputs"), "{none}");
    let (_, two) = flight(&put_as(&copter(|_| [1500, 1500, 0, 0], None, &[]), "a.bin"));
    assert!(two.contains("Motors: the log does not have three or more readable motor outputs"), "{two}");
}

/// The GPS position ratio is 1.5 from second 10 to 13: 30 samples, 3 s, and the filter does not believe the GPS then.
/// The other three ratios stay at 0.2.
#[test]
fn an_innovation_ratio_over_1_is_named_with_its_seconds() {
    let r = |t: f64| [0.2, if (10. ..13.).contains(&t) { 1.5 } else { 0.2 }, 0.2, 0.2];
    let (code, out) = flight(&put_as(&copter(level, Some(&r), &[]), "a.bin"));
    assert!(out.contains("GPS position innovation test ratio over 1 for 3 s"), "{out}");
    assert!(!out.contains("Compass innovation") && !out.contains("GPS velocity innovation") && !out.contains("Altitude sensor innovation"), "{out}");
    assert_eq!(code, Some(0), "{out}");
}

/// A ratio of exactly 1.0 is "over 1" (the filter rejects at 1), 0.99 is not. 1.0 for 1.0 s only (10 samples) is under the
/// "more than 1 s" that Pilot reports.
#[test]
fn a_ratio_exactly_at_1_counts_and_one_under_does_not() {
    let at = |x: f32, secs: f64| flight(&put_as(&copter(level, Some(&move |t: f64| [if (10. ..10. + secs).contains(&t) { x } else { 0. }, 0., 0., 0.]), &[]), "a.bin")).1;
    assert!(at(1., 3.).contains("Compass innovation test ratio over 1 for 3 s"), "{}", at(1., 3.));
    assert!(!at(0.99, 3.).contains("innovation test ratio over 1"), "{}", at(0.99, 3.));
    assert!(!at(1., 1.).contains("innovation test ratio over 1"), "{}", at(1., 1.));
}

/// No ratios at all: Not checked. Only the compass ratio in the log: the other three are named as not checked, not skipped.
#[test]
fn missing_ratios_are_said() {
    let (_, none) = flight(&put_as(&copter(level, None, &[]), "a.bin"));
    assert!(none.contains("EKF innovation test ratios: not in this log"), "{none}");
    // A log that has the compass ratio only: the other three are named, not skipped.
    let mut b = copter(level, None, &[]);
    fmt(&mut b, 24, 3 + 8 + 4, "XKF4", "Qf", "TimeUS,SM");
    for i in 0..300u64 {
        let mut m = (1_000_000 + i * 100_000).to_le_bytes().to_vec();
        m.extend(0.3f32.to_le_bytes());
        message(&mut b, 24, &m);
    }
    let (_, some) = flight(&put_as(&b, "a.bin"));
    assert!(some.contains("EKF innovation test ratios: GPS position, GPS velocity, Altitude sensor not in this log"), "{some}");
    assert!(!some.contains("ratios: not in this log"), "{some}");
}

/// The vehicle's own crash check (ERR subsystem 12, code 1) at 20 s is a problem of the flight, exit 1, with the time. Code 0 is
/// "cleared" and is no crash. Nothing says "crashed".
#[test]
fn the_vehicles_own_crash_check_is_said_and_a_cleared_one_is_not() {
    let (code, out) = flight(&put_as(&copter(level, None, &[(20., 12, 1)]), "a.bin"));
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("Crash or loss of control at 20 s"), "{out}");
    let (code, out) = flight(&put_as(&copter(level, None, &[(20., 12, 0)]), "a.bin"));
    assert_eq!(code, Some(0), "{out}");
    assert!(!out.contains("Crash or loss of control"), "{out}");
}

/// A PX4 flight of the sample (up to 18 m, a square, down at 72 to 85 s) is whole: no problem. The same file cut in half ends in
/// the air at 18 m: exit 1, "The log ends 18 m above takeoff", and the words do not call it a crash: they give crash, power loss
/// and logger as causes, because the file cannot tell them apart.
#[test]
fn a_log_that_stops_in_the_air_says_so_and_does_not_say_crashed() {
    let whole = pilot::sample::flight(6.5, 18., false);
    let (code, out) = flight(&put_as(&whole, "whole.ulg"));
    assert_eq!(code, Some(0), "{out}");
    assert!(!out.contains("The log ends"), "{out}");
    let (code, out) = flight(&put_as(&whole[..whole.len() / 2], "half.ulg"));
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("The log ends 18 m above takeoff") && out.contains("does not show a landing") && out.contains("a power loss"), "{out}");
    assert!(!out.contains("crashed"), "{out}");
}

// ---------- row 3: a MAVLink telemetry log

const T0: u64 = 1_765_000_000_000_000;

/// 50 steps of 0.1 s of a copter: roll i degrees (0 to 49), 5.5 m/s over the ground, 16.2 V, 9.8 m at the end; a ground station's
/// heartbeat first, and a statustext at the end.
fn tlog(v2: bool) -> Vec<u8> {
    let mut v = vec![];
    packet(&mut v, T0, v2, 255, 190, 0, &[0, 0, 0, 0, 6, 8, 0, 0, 3]);
    for i in 0..50u64 {
        let t = T0 + 10_000 + i * 100_000;
        packet(&mut v, t, v2, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 128 | 1, 4, 3]].concat());
        let roll = (i as f32).to_radians();
        packet(&mut v, t + 1, v2, 1, 1, 30, &[&0u32.to_le_bytes()[..], &roll.to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
        let mut gps = vec![0u8; 30];
        gps[24..26].copy_from_slice(&550u16.to_le_bytes());
        (gps[28], gps[29]) = (3, 12);
        packet(&mut v, t + 2, v2, 1, 1, 24, &gps);
        let mut pos = vec![0u8; 28];
        pos[16..20].copy_from_slice(&((i as i32) * 200).to_le_bytes());
        packet(&mut v, t + 4, v2, 1, 1, 33, &pos);
    }
    let mut words = vec![4u8];
    words.extend(b"PreArm: Compass not calibrated");
    words.resize(51, 0);
    packet(&mut v, T0 + 6_000_000, v2, 1, 1, 253, &words);
    v
}

#[test]
fn a_telemetry_log_is_opened_from_the_command_line_in_both_versions() {
    for v2 in [false, true] {
        let (code, out) = flight(&put_as(&tlog(v2), "flight.tlog"));
        assert_eq!(code, Some(0), "v2 {v2}: {out}");
        assert!(out.contains("ArduCopter, from MAVLink telemetry") && out.contains("5.5 m/s"), "v2 {v2}: {out}");
        assert!(out.contains("PreArm: Compass not calibrated") || out.contains("Not checked"), "{out}");
    }
}

/// Roll is 0 to 49 degrees in the whole log: a limit of 60 holds, one of 30 is crossed. Cut 5 bytes off the end, in the last
/// statustext packet: the file ends in the middle of a packet, and any limit is Not checked, never a PASS.
#[test]
fn a_telemetry_log_is_held_against_a_limit_and_a_cut_one_is_not_passed() {
    let whole = put_as(&tlog(true), "a.tlog");
    assert_eq!(compare(&whole, &whole, "ATT.Roll:0:60").0, Some(0));
    let (code, out) = compare(&whole, &whole, "ATT.Roll:0:30");
    assert_eq!(code, Some(3), "{out}");
    let b = tlog(true);
    let cut = put_as(&b[..b.len() - 5], "b.tlog");
    let (code, out) = compare(&whole, &cut, "ATT.Roll:0:60");
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("cut") || out.contains("middle"), "{out}");
}

/// A log of a ground station only (no heartbeat of an autopilot), and a file of nothing but a stray start, are refused with a
/// reason and exit 2.
#[test]
fn a_telemetry_log_without_a_vehicle_is_refused_in_words() {
    let mut v = vec![];
    packet(&mut v, T0, true, 255, 190, 0, &[0, 0, 0, 0, 6, 8, 0, 0, 3]);
    let (code, out) = flight(&put_as(&v, "g.tlog"));
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("no heartbeat of a vehicle"), "{out}");
    let (code, out) = flight(&put_as(&T0.to_be_bytes(), "t.tlog"));
    assert_eq!(code, Some(2), "{out}");
}

// ---------- row 4: a flight CSV with quoted cells, and a very wide one

/// Names in quotes, a comma inside a quoted name, numbers in quotes; with `words`, a column of words with a comma and a doubled
/// quote inside quotes. The altitude is 50 m, then `last` in the last row.
fn quoted(last: &str, words: bool) -> String {
    let mut s = String::from(if words { "\"time\",\"alt, m\",\"note\"\n" } else { "\"time\",\"alt, m\"\n" });
    for i in 0..29 {
        s += &format!("{i},\"50\"{}\n", if words { ",\"a \"\"b\"\", c\"" } else { "" });
    }
    s + &format!("29,\"{last}\"{}\n", if words { ",\"x\"" } else { "" })
}

#[test]
fn a_csv_with_quoted_cells_is_held_against_a_limit_on_a_name_with_a_comma() {
    let ok = put_as(quoted("50", false).as_bytes(), "ok.csv");
    let high = put_as(quoted("150", false).as_bytes(), "high.csv");
    let (code, out) = compare(&ok, &ok, "alt, m:0:100");
    assert_eq!(code, Some(0), "{out}");
    let (code, out) = compare(&ok, &high, "alt, m:0:100");
    assert_eq!(code, Some(3), "{out}");
    // The same with a column of quoted words beside: the words are no numbers, the altitude is still held against its limit.
    let (okw, highw) = (put_as(quoted("50", true).as_bytes(), "okw.csv"), put_as(quoted("150", true).as_bytes(), "highw.csv"));
    assert_eq!(flight(&okw).0, Some(0));
    let (code, out) = compare(&okw, &highw, "alt, m:0:100");
    assert_eq!(code, Some(3), "{out}");
    // A cell that runs over several lines is not read, and the file says why instead of reading half of it.
    let lines = "time,alt,note\n0,1,\"two\nlines\"\n1,2,x\n";
    let (code, out) = flight(&put_as(lines.as_bytes(), "m.csv"));
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("quote"), "{out}");
}

/// 20,000 columns and 30 rows. The limit is on the last column, so a reader that stopped early would pass it: column c19999 is
/// 5 and then 500.
#[test]
fn a_very_wide_csv_is_read_to_its_last_column() {
    let wide = |last: &str| {
        let mut s = String::from("time");
        (0..20_000).for_each(|c| s += &format!(",c{c}"));
        s.push('\n');
        for r in 0..30 {
            s += &r.to_string();
            (0..19_999).for_each(|_| s += ",1");
            s += &format!(",{}\n", if r == 29 { last } else { "5" });
        }
        s
    };
    let (ok, high) = (put_as(wide("5").as_bytes(), "ok.csv"), put_as(wide("500").as_bytes(), "high.csv"));
    assert_eq!(compare(&ok, &ok, "c19999:0:100").0, Some(0));
    let (code, out) = compare(&ok, &high, "c19999:0:100");
    assert_eq!(code, Some(3), "{}", &out[..out.len().min(2000)]);
}

// ---------- row 5: an MCAP recording

fn text(s: &str) -> Vec<u8> {
    let mut v = (s.len() as u32).to_le_bytes().to_vec();
    v.extend(s.as_bytes());
    v
}

fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body: Vec<u8> = parts.concat();
    let mut v = vec![op];
    v.extend((body.len() as u64).to_le_bytes());
    v.extend(body);
    v
}

/// An MCAP file with one JSON topic, /nav, a message every 0.1 s: `{"alt": x}` with 50 m, and `last` in the last one.
fn mcap(last: f64) -> Vec<u8> {
    let magic = b"\x89MCAP0\r\n";
    let mut v = [magic.to_vec(), rec(1, &[&text(""), &text("round2")]), rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/nav"), &text("json"), &0u32.to_le_bytes()])].concat();
    for i in 0..30u64 {
        let t = 1_000_000_000 + i * 100_000_000;
        let body = format!("{{\"alt\": {}}}", if i == 29 { last } else { 50. });
        v.extend(rec(5, &[&1u16.to_le_bytes(), &0u32.to_le_bytes(), &t.to_le_bytes(), &t.to_le_bytes(), body.as_bytes()]));
    }
    v.extend(rec(15, &[&0u32.to_le_bytes()]));
    v.extend(rec(2, &[&[0; 20]]));
    v.extend(magic);
    v
}

#[test]
fn an_mcap_recording_is_opened_and_held_against_a_limit() {
    let (ok, high) = (put_as(&mcap(50.), "ok.mcap"), put_as(&mcap(150.), "high.mcap"));
    let (code, out) = flight(&ok);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("ROS recording, 1 topics"), "{out}");
    assert_eq!(compare(&ok, &ok, "nav.alt:0:100").0, Some(0));
    let (code, out) = compare(&ok, &high, "nav.alt:0:100");
    assert_eq!(code, Some(3), "the last message was 150 m: {out}");
}

/// A recording that was cut before its end (the footer and the end magic gone) does not pass: the last messages may be
/// missing, and the answer is Not checked with the reason.
#[test]
fn an_mcap_recording_cut_before_its_end_is_not_passed() {
    let ok = put_as(&mcap(50.), "ok.mcap");
    let b = mcap(50.);
    let cut = put_as(&b[..b.len() - 30], "cut.mcap");
    let (code, out) = compare(&ok, &cut, "nav.alt:0:100");
    assert_eq!(code, Some(5), "{out}");
    // A limit that was crossed in what is there stays a FAIL: the cut cannot take that back.
    let b = mcap(150.);
    let (code, out) = compare(&ok, &put_as(&b[..b.len() - 30], "cut2.mcap"), "nav.alt:0:100");
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains("incomplete") || out.contains("cut"), "{out}");
    let (code, out) = flight(&put_as(b"\x89MCAP0\r\n", "empty.mcap"));
    assert_ne!(code, Some(0), "an empty recording is no flight: {out}");
}
