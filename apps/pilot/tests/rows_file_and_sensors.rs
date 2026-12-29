//! Rows 17 and 11, on the command line. A file goes in, the limits are written beside it as a person writes them, and the
//! answer is read from what `pilot ending` and `pilot sensors` print and from their exit codes.
//!   17  dropped logging and damaged files:  `pilot ending LOG`  (ending.txt beside it)
//!   11  accelerometer clipping check:       `pilot sensors LOG` (sensors.txt beside it)
//! Every number below was worked out by hand from the file that is built here.

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rows-fs-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The log, and the limits that stand beside it.
fn put(d: &Path, log: &str, bytes: &[u8], sheet: &str, text: &str) -> PathBuf {
    std::fs::write(d.join(sheet), text).unwrap();
    let f = d.join(log);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn json(cmd: &str, f: &Path) -> (Option<i32>, serde_json::Value, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(cmd).arg(f).arg("--json").output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    (o.status.code(), serde_json::from_str(&out).unwrap_or(serde_json::Value::Null), format!("{out}{}", String::from_utf8_lossy(&o.stderr)))
}

fn words(cmd: &str, f: &Path) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(cmd).arg(f).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn result(j: &serde_json::Value, i: usize) -> &str {
    j["checks"][i]["result"].as_str().unwrap_or("?")
}

// ---------------------------------------------------------------- row 17

/// An ArduPilot log whose logger dropped bytes: the counter Dp of the DSF message stands at 0, 12, then 30. That is 30
/// messages missing, with no time given for them.
fn dropped() -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 14, 3 + 8 + 4, "DSF", "QI", "TimeUS,Dp");
    for (t, dp) in [(1_000_000u64, 0u32), (2_000_000, 12), (3_000_000, 30)] {
        let mut b = t.to_le_bytes().to_vec();
        b.extend(dp.to_le_bytes());
        message(&mut v, 14, &b);
    }
    v
}

const LIMITS: &str = "Dropped messages <= 10\nDamaged bytes = 0\nLongest gap <= 0.5 s\n";

#[test]
fn row_17_a_log_that_dropped_30_messages_fails_the_limit_of_10_and_the_gap_is_not_made_up() {
    let d = dir();
    let f = put(&d, "dropped.bin", &dropped(), "ending.txt", LIMITS);
    let (code, j, said) = json("ending", &f);
    assert_eq!(code, Some(3), "{said}");
    assert_eq!((result(&j, 0), result(&j, 1), result(&j, 2)), ("FAIL", "PASS", "Not checked"), "{said}");
    assert!(j["checks"][0]["found"].as_str().unwrap().contains("at least 30"), "{said}");
    assert!(j["checks"][2]["why"].as_str().unwrap().contains("30 missing messages") && j["checks"][2]["why"].as_str().unwrap().contains("no time"), "{said}");
    assert_eq!(j["damaged_bytes"].as_u64(), Some(0));
    // The words a person reads say the same.
    let (code, out, _) = words("ending", &f);
    assert_eq!(code, Some(3));
    assert!(out.contains("FAIL") && out.contains("at least 30") && out.contains("Not checked"), "{out}");
}

#[test]
fn row_17_the_same_log_with_the_limit_raised_to_30_is_not_a_pass_for_the_gap_and_still_holds_the_count() {
    let d = dir();
    let f = put(&d, "dropped.bin", &dropped(), "ending.txt", "Dropped messages <= 30\n");
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0)), (Some(0), "PASS"), "{said}");
}

/// Junk bytes inside the file (6 that belong to no message) and a file cut inside its last message are both damage, and the
/// file that is whole has none.
#[test]
fn row_17_damaged_bytes_inside_and_at_the_end_are_counted_and_fail_a_limit_of_none() {
    let d = dir();
    let whole = dropped();
    let spec = "Damaged bytes = 0\n";
    let f = put(&d, "whole.bin", &whole, "ending.txt", spec);
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0), j["damaged_bytes"].as_u64()), (Some(0), "PASS", Some(0)), "{said}");

    let mut inside = whole.clone();
    // After the two FMT messages (89 bytes each) and the first DSF (15): a header of a kind that nobody defined.
    inside.splice(193..193, [0xA3, 0x95, 99, 1, 2, 3]);
    let f = put(&d, "inside.bin", &inside, "ending.txt", spec);
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0)), (Some(3), "FAIL"), "{said}");
    assert!(j["damaged_bytes"].as_u64().unwrap() >= 1 && j["checks"][0]["found"].as_str().unwrap().contains("bytes inside not read"), "{said}");

    let f = put(&d, "cut.bin", &whole[..whole.len() - 3], "ending.txt", spec);
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0)), (Some(3), "FAIL"), "{said}");
    assert!(j["checks"][0]["found"].as_str().unwrap().contains("bytes at the end not read"), "{said}");
}

/// A ULog of PX4 writes a mark for every dropout, so a whole one has none and passes; cut by one byte it fails.
#[test]
fn row_17_a_px4_log_whole_passes_and_the_same_log_cut_by_a_byte_fails() {
    let d = dir();
    let whole = pilot::sample::flight(6.5, 18., false);
    let spec = "Damaged bytes = 0\nDropped messages <= 10\n";
    let f = put(&d, "w.ulg", &whole, "ending.txt", spec);
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0), result(&j, 1)), (Some(0), "PASS", "PASS"), "{said}");
    let f = put(&d, "c.ulg", &whole[..whole.len() - 1], "ending.txt", spec);
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0)), (Some(3), "FAIL"), "{said}");
    assert!(j["damaged_bytes"].as_u64().unwrap() >= 1, "{said}");
}

/// A table of numbers does not say where a logger dropped out: that is Not checked and ends 5, never a clean PASS. A file with
/// nothing in it, a file of junk and a log without its limits do not start.
#[test]
fn row_17_what_a_log_cannot_say_is_not_checked_and_what_cannot_be_read_does_not_start() {
    let d = dir();
    let f = put(&d, "t.csv", b"time,alt_m\n0,1\n1,2\n2,3\n", "ending.txt", "Dropped messages <= 10\n");
    let (code, j, said) = json("ending", &f);
    assert_eq!((code, result(&j, 0)), (Some(5), "Not checked"), "{said}");
    assert!(j["checks"][0]["why"].as_str().unwrap().contains("does not say where the logger dropped out"), "{said}");
    for (name, bytes) in [("empty.bin", &b""[..]), ("junk.bin", &[0xff, 0xfe, 0x00][..])] {
        let f = put(&d, name, bytes, "ending.txt", LIMITS);
        let (code, out, err) = words("ending", &f);
        assert_eq!(code, Some(2), "{name}: {out}{err}");
        assert!(!err.trim().is_empty(), "{name}");
    }
    let lone = d.join("lone");
    std::fs::create_dir_all(&lone).unwrap();
    let f = lone.join("a.bin");
    std::fs::write(&f, dropped()).unwrap();
    let (code, _, err) = words("ending", &f);
    assert_eq!(code, Some(2));
    assert!(err.contains("ending.txt"), "{err}");
    // A limit that cannot be read is refused with its line, and nothing is checked.
    let f = put(&d, "bad.bin", &dropped(), "ending.txt", "Dropped messages <= 10\nDamaged bytes maybe\n");
    let (code, _, err) = words("ending", &f);
    assert_eq!(code, Some(2));
    assert!(err.contains("line 2"), "{err}");
}

// ---------------------------------------------------------------- row 11

/// An ArduPilot log with the VIBE message every 0.5 s for 10 s (21 samples). `clip(i)` is the counter of the accelerometer
/// at sample i.
fn vibe(clip: impl Fn(usize) -> u32) -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 14, 3 + 8 + 12 + 4, "VIBE", "QfffI", "TimeUS,VibeX,VibeY,VibeZ,Clip");
    for i in 0..=20usize {
        let mut b = (i as u64 * 500_000).to_le_bytes().to_vec();
        for x in [1f32, 1., 1.] {
            b.extend(x.to_le_bytes());
        }
        b.extend(clip(i).to_le_bytes());
        message(&mut v, 14, &b);
    }
    v
}

/// The counter: 0 up to 5 s, 3 from 5 s (3 events), 7 from 7 s (4 more). 7 events, from 5 s to 7 s.
fn counter(i: usize) -> u32 {
    match i { 0..=9 => 0, 10..=13 => 3, _ => 7 }
}

#[test]
fn row_11_clipping_is_counted_over_the_span_and_held_against_the_limit() {
    let d = dir();
    let log = vibe(counter);
    let f = put(&d, "clip0.bin", &log, "sensors.txt", "Span: whole record\nClipping events <= 0\n");
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0), j["checks"][0]["value"].as_f64()), (Some(3), "FAIL", Some(7.)), "{said}");
    let found = j["checks"][0]["found"].as_str().unwrap();
    assert!(found.starts_with('7') && found.contains("5 s") && found.contains("7 s"), "{found}");
    let (code, out, _) = words("sensors", &f);
    assert_eq!(code, Some(3));
    assert!(out.contains("FAIL") && out.contains("Clipping events"), "{out}");
    let f = put(&d, "clip10.bin", &log, "sensors.txt", "Span: whole record\nClipping events <= 10\n");
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0), j["checks"][0]["value"].as_f64()), (Some(0), "PASS", Some(7.)), "{said}");
}

/// A counter that starts anew counts from 0: 0, 3 (+3 at 5 s), 7 (+4 at 7 s), then 2 at 8 s (a restart: +2). 9 events.
#[test]
fn row_11_a_counter_that_restarts_is_not_read_as_fewer_events() {
    let d = dir();
    let log = vibe(|i| match i { 0..=9 => 0, 10..=13 => 3, 14 | 15 => 7, _ => 2 });
    let at = |n: u32| {
        let f = put(&d, &format!("r{n}.bin"), &log, "sensors.txt", &format!("Span: whole record\nClipping events <= {n}\n"));
        let (code, j, said) = json("sensors", &f);
        (code, result(&j, 0).to_string(), j["checks"][0]["value"].as_f64(), said)
    };
    let (code, r, v, said) = at(8);
    assert_eq!((code, r.as_str(), v), (Some(3), "FAIL", Some(9.)), "{said}");
    let (code, r, v, said) = at(9);
    assert_eq!((code, r.as_str(), v), (Some(0), "PASS", Some(9.)), "{said}");
}

#[test]
fn row_11_a_clean_log_passes_and_the_same_log_cut_inside_its_last_message_does_not() {
    let d = dir();
    let whole = vibe(|_| 0);
    let spec = "Span: whole record\nClipping events <= 0\n";
    let f = put(&d, "clean.bin", &whole, "sensors.txt", spec);
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0), j["checks"][0]["value"].as_f64()), (Some(0), "PASS", Some(0.)), "{said}");
    // The lost message may have held a clip: a PASS cannot stand.
    let f = put(&d, "cut.bin", &whole[..whole.len() - 3], "sensors.txt", spec);
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0)), (Some(5), "Not checked"), "{said}");
}

#[test]
fn row_11_a_log_with_no_clipping_count_is_not_checked_and_a_bad_file_does_not_start() {
    let d = dir();
    let f = put(&d, "t.csv", b"time,alt_m\n0,1\n1,2\n2,3\n", "sensors.txt", "Span: whole record\nClipping events <= 0\n");
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0)), (Some(5), "Not checked"), "{said}");
    assert!(j["checks"][0]["why"].as_str().unwrap().contains("no clipping count"), "{said}");
    // A span that the log does not reach is Not checked too, and not "0 events".
    let f = put(&d, "far.bin", &vibe(counter), "sensors.txt", "Span: 100 s to 200 s\nClipping events <= 0\n");
    let (code, j, said) = json("sensors", &f);
    assert_eq!((code, result(&j, 0)), (Some(5), "Not checked"), "{said}");
    for (name, bytes) in [("empty.bin", &b""[..]), ("junk.bin", &[0xff, 0xfe, 0x00][..])] {
        let f = put(&d, name, bytes, "sensors.txt", "Span: whole record\nClipping events <= 0\n");
        let (code, _, err) = words("sensors", &f);
        assert_eq!(code, Some(2), "{name}");
        assert!(!err.trim().is_empty(), "{name}");
    }
    let f = put(&d, "neg.bin", &vibe(|_| 0), "sensors.txt", "Span: whole record\nClipping events <= -1\n");
    assert_eq!(words("sensors", &f).0, Some(2));
}
