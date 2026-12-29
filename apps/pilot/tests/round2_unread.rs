//! A log that ends in the middle of a message does not know what came after. For every command that holds a log against written
//! limits: a limit that holds on a whole log is Not checked on the cut one (exit 5); one that was crossed in what was read stays
//! FAIL (3); and one that is about a Span that ends before the last time read stands (0). A whole log keeps its answer.

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::ulog::write::{data, header, msg, param, subscribe};

const START: u64 = 1_000_000;

/// A made flight of 6 s in one ULog, every topic interleaved by time: 400 Hz `acc`, 50 Hz `rt` (rate and its setpoint), 100 Hz `st`
/// (a command that steps at 1 s and a response that rises to it by 2 s), 50 Hz `tr` (an angle and its setpoint), 5 Hz `gp`, and 10 Hz
/// the land detector, the height, the clipping count and the vehicle's status. Up at 1 s, 10 m at 2 s, down by 5 s, landed at 5 s.
fn bench() -> Vec<u8> {
    let topics: &[(&str, &str)] = &[
        ("acc", "uint64_t timestamp;float x;float y;float z;"),
        ("rt", "uint64_t timestamp;float m;float s;"),
        ("st", "uint64_t timestamp;float cmd;float y;"),
        ("tr", "uint64_t timestamp;float m;float s;"),
        ("gp", "uint64_t timestamp;float sats;float acc;float fix;"),
        ("vehicle_land_detected", "uint64_t timestamp;bool landed;"),
        ("vehicle_local_position", "uint64_t timestamp;float z;"),
        ("vehicle_imu_status", "uint64_t timestamp;uint32_t[3] accel_clipping;"),
        ("vehicle_status", "uint64_t timestamp;uint8_t nav_state;bool failsafe;"),
    ];
    let mut v = header(START);
    for (n, f) in topics {
        msg(&mut v, b'F', format!("{n}:{f}").as_bytes());
    }
    param(&mut v, "MC_ROLL_P", 6.5);
    param(&mut v, "MAV_TYPE", 2.);
    for (i, (n, _)) in topics.iter().enumerate() {
        subscribe(&mut v, 0, i as u16 + 1, n);
    }
    let id = |name: &str| topics.iter().position(|t| t.0 == name).map_or(0, |i| i as u16 + 1);
    let row = |v: &mut Vec<u8>, name: &str, t: f64, f: &[f32], small: &[u8]| {
        let mut b = (START + (t * 1e6) as u64).to_le_bytes().to_vec();
        b.extend(f.iter().flat_map(|x| x.to_le_bytes()));
        b.extend(small);
        data(v, id(name), &b);
    };
    let tau = std::f64::consts::TAU;
    for i in 0..2400u32 {
        let t = f64::from(i) * 0.0025;
        // Each axis vibrates: one that never changes is a sensor that says nothing, and `vibe` does not judge it.
        let shake = (tau * 60. * t).sin();
        row(&mut v, "acc", t, &[shake as f32, (0.8 * shake) as f32, (0.6 * shake) as f32], &[]);
        if i % 4 == 0 {
            row(&mut v, "st", t, &[f32::from(u8::from(t >= 1.)), (t - 1.).clamp(0., 1.) as f32], &[]);
        }
        if i % 8 == 0 {
            row(&mut v, "rt", t, &[(2. * (tau * t).sin()) as f32, 0.], &[]);
            row(&mut v, "tr", t, &[(2. * (tau * t).sin()) as f32, 0.], &[]);
        }
        if i % 80 == 0 {
            row(&mut v, "gp", t, &[14., 0.8, 3.], &[]);
        }
        if i % 40 == 0 {
            let up = if t < 1. { 0. } else if t < 2. { 10. * (t - 1.) } else if t < 4. { 10. } else if t < 5. { 10. * (5. - t) } else { 0. };
            row(&mut v, "vehicle_land_detected", t, &[], &[u8::from(!(1. ..5.).contains(&t))]);
            row(&mut v, "vehicle_local_position", t, &[-up as f32], &[]);
            row(&mut v, "vehicle_imu_status", t, &[], &[0; 12]);
            // A failsafe at 2 s, and the vehicle in Return (5) from 2.5 s.
            row(&mut v, "vehicle_status", t, &[], &[if t >= 2.5 { 5 } else { 3 }, u8::from((2. ..2.5).contains(&t) || t >= 2.)]);
        }
    }
    v
}

/// The first cut at `part` of the file, or after it, that leaves bytes at the end that were not read.
fn cut(whole: &[u8], part: f64) -> Vec<u8> {
    let from = (whole.len() as f64 * part) as usize;
    for n in from..whole.len() {
        if pilot::log::read_bytes(&whole[..n], None).is_ok_and(|l| l.unread.is_some()) {
            return whole[..n].to_vec();
        }
    }
    panic!("no cut inside a message after {from}");
}

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round2-unread-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs `pilot COMMAND x.ulg` with `limits` in `x.COMMAND.txt` beside it: the exit code and the words.
fn run(command: &str, log: &[u8], limits: &str) -> (Option<i32>, String) {
    let d = dir();
    std::fs::write(d.join("x.ulg"), log).unwrap();
    std::fs::write(d.join(format!("x.{command}.txt")), limits).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(command).arg(d.join("x.ulg")).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// (command, limits that hold on the whole flight, limits crossed in the first part, limits of a Span that ends at 2 s).
const CASES: &[(&str, &str, &str, &str)] = &[
    ("vibe", "Sensor: A | acc.x, m/s2 | acc.y, m/s2 | acc.z, m/s2\nSpan: whole record\nRMS <= 3 m/s2\n", "Sensor: A | acc.x, m/s2 | acc.y, m/s2 | acc.z, m/s2\nSpan: whole record\nRMS <= 0.1 m/s2\n", "Sensor: A | acc.x, m/s2 | acc.y, m/s2 | acc.z, m/s2\nSpan: 0 s to 2 s\nRMS <= 3 m/s2\n"),
    ("rate", "Axis: R | measured = rt.m, deg/s | setpoint = rt.s, deg/s\nSpan: whole record\nWorst error <= 30 deg/s\n", "Axis: R | measured = rt.m, deg/s | setpoint = rt.s, deg/s\nSpan: whole record\nWorst error <= 1 deg/s\n", "Axis: R | measured = rt.m, deg/s | setpoint = rt.s, deg/s\nSpan: 0 s to 2 s\nWorst error <= 30 deg/s\n"),
    ("track", "Axis: R | measured = tr.m, deg | setpoint = tr.s, deg\nSpan: whole record\nWorst error <= 10 deg\n", "Axis: R | measured = tr.m, deg | setpoint = tr.s, deg\nSpan: whole record\nWorst error <= 1 deg\n", "Axis: R | measured = tr.m, deg | setpoint = tr.s, deg\nSpan: 0 s to 2 s\nWorst error <= 10 deg\n"),
    ("gps", "Receiver: G | satellites = gp.sats | accuracy = gp.acc | fix = gp.fix\nSpan: whole record\nSatellites >= 8\nFix >= 3\n", "Receiver: G | satellites = gp.sats | accuracy = gp.acc | fix = gp.fix\nSpan: whole record\nSatellites >= 20\n", "Receiver: G | satellites = gp.sats | accuracy = gp.acc | fix = gp.fix\nSpan: 0 s to 2 s\nSatellites >= 8\n"),
    ("step", "Loop: L | st.cmd | st.y\nRise time <= 1 s\n", "Loop: L | st.cmd | st.y\nRise time <= 0.5 s\n", ""),
    ("sensors", "Span: whole record\nClipping events <= 0\n", "", "Span: 0 s to 2 s\nClipping events <= 0\n"),
    ("failsafe", "Rule: Link loss | trigger = any failsafe | mode = Return | within = 3 s\n", "Rule: Link loss | trigger = any failsafe | mode = Land | within = 0.1 s\n", ""),
    ("ending", "Longest gap <= 0.5 s\n", "", ""),
];

#[test]
fn a_limit_that_holds_on_a_whole_log_is_not_checked_on_one_that_ends_in_a_message() {
    let whole = bench();
    let half = cut(&whole, 0.6);
    for (command, holds, _, _) in CASES {
        let (code, out) = run(command, &whole, holds);
        assert_eq!(code, Some(0), "{command} whole: {out}");
        let (code, out) = run(command, &half, holds);
        assert_eq!(code, Some(5), "{command} cut: {out}");
        assert!(out.contains("ends in the middle of"), "{command}: {out}");
    }
}

#[test]
fn a_limit_crossed_in_what_was_read_stays_a_fail() {
    let half = cut(&bench(), 0.6);
    for (command, _, crossed, _) in CASES.iter().filter(|c| !c.2.is_empty()) {
        let (code, out) = run(command, &half, crossed);
        assert_eq!(code, Some(3), "{command}: {out}");
    }
}

#[test]
fn a_span_that_ends_before_the_last_time_read_stands() {
    let half = cut(&bench(), 0.6);
    for (command, _, _, span) in CASES.iter().filter(|c| !c.3.is_empty()) {
        let (code, out) = run(command, &half, span);
        assert_eq!(code, Some(0), "{command}: {out}");
    }
    // A Span that reaches past what was read is not settled.
    let (code, out) = run("vibe", &half, "Sensor: A | acc.x, m/s2 | acc.y, m/s2 | acc.z, m/s2\nSpan: 0 s to 5 s\nRMS <= 3 m/s2\n");
    assert_ne!(code, Some(0), "{out}");
}

/// The height at the end: over the limit stays FAIL (10 m in the air); within it is Not checked while the log does not say that the
/// vehicle had landed; and a cut after the landing (the land detector says landed from 5 s) stays a PASS.
#[test]
fn the_height_at_the_end_is_held_only_when_the_log_says_it_had_landed() {
    let whole = bench();
    let limit = "Ends within <= 2 m of the ground\n";
    assert_eq!(run("ending", &whole, limit).0, Some(0));
    let in_air = cut(&whole, 0.6);
    let (code, out) = run("ending", &in_air, limit);
    assert_eq!(code, Some(3), "10 m up and over the limit: {out}");
    let (code, out) = run("ending", &in_air, "Ends within <= 20 m of the ground\n");
    assert_eq!(code, Some(5), "10 m up and within 20 m, but nobody knows what came after: {out}");
    assert!(out.contains("the file ends in the middle of a message,") && out.contains("bytes not read: what came after is not known"), "{out}");
    let landed = cut(&whole, 0.95);
    let (code, out) = run("ending", &landed, limit);
    assert_eq!(code, Some(0), "landed before the cut: {out}");
}

/// A day: the folder holds the cut log, and the limit that holds on the whole one is Not checked on it.
#[test]
fn a_day_does_not_pass_a_log_that_ends_in_a_message_in_the_air() {
    let whole = bench();
    let d = dir();
    std::fs::write(d.join("limits.txt"), "over the whole log\nrt.m stays <= 30 no unit\n").unwrap();
    std::fs::write(d.join("a.ulg"), &whole).unwrap();
    let day = |d: &Path| {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("flights").arg(d).output().unwrap();
        (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    assert_eq!(day(&d).0, Some(0));
    std::fs::write(d.join("a.ulg"), cut(&whole, 0.6)).unwrap();
    let (code, out) = day(&d);
    assert_eq!(code, Some(5), "{out}");
}

/// A setting that did not change: held against a baseline, whole and cut.
#[test]
fn a_setting_that_did_not_change_is_not_checked_on_a_log_that_ends_in_a_message() {
    let whole = bench();
    let d = dir();
    std::fs::write(d.join("base.params"), "MC_ROLL_P 6.5\n").unwrap();
    std::fs::write(d.join("x.config.txt"), "Must not change: MC_ROLL_P\n").unwrap();
    let ask = |log: &[u8]| {
        std::fs::write(d.join("x.ulg"), log).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("config").arg(d.join("x.ulg")).arg("--baseline").arg(d.join("base.params")).output().unwrap();
        (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    assert_eq!(ask(&whole).0, Some(0));
    let (code, out) = ask(&cut(&whole, 0.6));
    assert_eq!(code, Some(5), "{out}");
}
