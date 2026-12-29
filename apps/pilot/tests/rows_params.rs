//! Rows 18, 115 and 116, on the command line: `pilot params`. A file goes in, the words (or the file written) come out, and
//! the test reads them back. Every expected number was worked out by hand from the file written here.
//!   18  `pilot params LOG`            which settings changed while the log ran
//!   115 `pilot params A B`            two settings files (or logs) side by side
//!   116 `pilot params SRC --write OUT.param|OUT.params`   the file for ArduPilot or for QGroundControl

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rows-params-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(d: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let f = d.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// (exit code, stdout, stderr)
fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// An ArduPilot log that holds only PARM messages: (microseconds, name, value).
fn bin(parms: &[(u64, &str, f32)]) -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
    for (t, n, x) in parms {
        let mut b = t.to_le_bytes().to_vec();
        let mut name = n.as_bytes().to_vec();
        name.resize(16, 0);
        b.extend(name);
        b.extend(x.to_le_bytes());
        message(&mut v, 11, &b);
    }
    v
}

const LOG: &[(u64, &str, f32)] = &[
    (1_000_000, "ATC_RAT_RLL_P", 0.25),
    (1_000_000, "BATT_CAPACITY", 5200.),
    (2_000_000, "ATC_RAT_RLL_P", 0.5),
    (3_000_000, "ATC_RAT_RLL_P", 0.25),
    (4_000_000, "WPNAV_SPEED", 1000.),
    (5_000_000, "BATT_CAPACITY", 4800.),
];

// ---------------------------------------------------------------- row 18

/// ATC_RAT_RLL_P: 0.25 at the start, 0.5 at 2 s, back to 0.25 at 3 s. BATT_CAPACITY 5200 to 4800 at 5 s. WPNAV_SPEED is first
/// written at 4 s, which is no change. So three changes, in the order they happened, and nothing else.
#[test]
fn row_18_the_settings_changed_while_the_log_ran_are_listed_with_both_values_and_the_time() {
    let d = dir();
    let f = put(&d, "flight.bin", &bin(LOG));
    let (code, out, err) = pilot(&["params", s(&f)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, ["3 settings changed while the log ran:", "  ATC_RAT_RLL_P: 0.25 -> 0.5 at 2 s", "  ATC_RAT_RLL_P: 0.5 -> 0.25 at 3 s", "  BATT_CAPACITY: 5200 -> 4800 at 5 s"], "{out}");

    let (code, out, _) = pilot(&["params", s(&f), "--json"]);
    assert_eq!(code, Some(0));
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let c = j["changed_in_log"].as_array().unwrap();
    assert_eq!(c.len(), 3);
    assert_eq!((c[0]["name"].as_str(), c[0]["from"].as_f64(), c[0]["to"].as_f64(), c[0]["at_s"].as_f64()), (Some("ATC_RAT_RLL_P"), Some(0.25), Some(0.5), Some(2.)));
    assert_eq!((c[2]["name"].as_str(), c[2]["from"].as_f64(), c[2]["to"].as_f64(), c[2]["at_s"].as_f64()), (Some("BATT_CAPACITY"), Some(5200.), Some(4800.), Some(5.)));
}

#[test]
fn row_18_a_log_with_settings_and_no_change_says_so_and_a_log_without_settings_says_it_cannot_tell() {
    let d = dir();
    let same = put(&d, "same.bin", &bin(&[(1_000_000, "A_ONE", 1.), (2_000_000, "A_ONE", 1.), (2_000_000, "B_TWO", 2.)]));
    let (code, out, _) = pilot(&["params", s(&same)]);
    assert_eq!((code, out.trim()), (Some(0), "No setting changed while the log ran (2 settings recorded)."));
    // A table of numbers records no settings: "nothing changed" would be a guess. Not checked, exit 5.
    let table = put(&d, "flight.csv", b"time,alt_m\n0,1\n1,2\n2,3\n");
    let (code, out, _) = pilot(&["params", s(&table)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("Not checked") && out.contains("holds no settings"), "{out}");
}

/// The file stops inside its last message, which was the change of BATT_CAPACITY at 5 s. It is not in the list, and the
/// answer says that a later change may be missing and ends 5, never "2 settings changed" as if that were all.
#[test]
fn row_18_a_cut_log_lists_what_it_has_and_says_the_rest_may_be_missing() {
    let d = dir();
    let whole = bin(LOG);
    let f = put(&d, "cut.bin", &whole[..whole.len() - 3]);
    let (code, out, _) = pilot(&["params", s(&f)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("ATC_RAT_RLL_P: 0.25 -> 0.5 at 2 s") && !out.contains("BATT_CAPACITY: 5200 -> 4800"), "{out}");
    assert!(out.contains("end of the file could not be read") && out.contains("may be missing"), "{out}");
}

#[test]
fn row_18_an_empty_file_junk_a_missing_file_and_a_settings_file_alone_are_refused() {
    let d = dir();
    for (name, bytes) in [("empty.bin", &b""[..]), ("junk.bin", &[0xff, 0xfe, 0x00, 0x41][..])] {
        let f = put(&d, name, bytes);
        let (code, out, err) = pilot(&["params", s(&f)]);
        assert_eq!(code, Some(2), "{name}: {out}");
        assert!(!err.trim().is_empty() && out.trim().is_empty(), "{name}: {err}");
    }
    let (code, _, err) = pilot(&["params", s(&d.join("nowhere.bin"))]);
    assert_eq!(code, Some(2));
    assert!(err.contains("nowhere.bin"), "{err}");
    let p = put(&d, "a.param", b"A_ONE,1\n");
    let (code, _, err) = pilot(&["params", s(&p)]);
    assert_eq!(code, Some(2));
    assert!(err.contains("settings file") && err.contains("log"), "{err}");
}

// ---------------------------------------------------------------- row 115

const A: &str = "# a note\nATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\nOLD_ONE,1\nSAME,7\nFLOATY,0.15\n";
// QGroundControl: ATC 0.15 (a float: 0.150000005960464478), BATT 4800 as an integer, NEW_ONE 3, SAME 7, FLOATY 0.15 as a float.
const B: &str = "# Onboard parameters for Vehicle 1\n#\n# Vehicle-Id Component-Id Name Value Type\n1\t1\tATC_RAT_RLL_P\t0.150000005960464478\t9\n1\t1\tBATT_CAPACITY\t4800\t6\n1\t1\tNEW_ONE\t3\t9\n1\t1\tSAME\t7\t6\n1\t1\tFLOATY\t0.150000005960464478\t9\n";

/// Hand count: ATC 0.135 to 0.15 and BATT 5200 to 4800 changed; OLD_ONE only in a; NEW_ONE only in b; SAME and FLOATY are the
/// same (FLOATY: a vehicle keeps 0.15 as 0.150000005960464478, which is no change).
#[test]
fn row_115_two_settings_files_of_two_programs_are_compared() {
    let d = dir();
    let (a, b) = (put(&d, "a.param", A.as_bytes()), put(&d, "b.params", B.as_bytes()));
    let (code, out, err) = pilot(&["params", s(&a), s(&b)]);
    assert_eq!(code, Some(1), "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        ["changed: ATC_RAT_RLL_P 0.135 -> 0.15", "changed: BATT_CAPACITY 5200 -> 4800", "only in a.param: OLD_ONE 1", "only in b.params: NEW_ONE 3", "2 changed, 1 only in a.param, 1 only in b.params, 2 the same."],
        "{out}"
    );
    let (code, out, _) = pilot(&["params", s(&a), s(&b), "--json"]);
    assert_eq!(code, Some(1));
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((j["changed"].as_array().unwrap().len(), j["only_in_a"][0]["name"].as_str(), j["only_in_b"][0]["name"].as_str(), j["same"].as_u64()), (2, Some("OLD_ONE"), Some("NEW_ONE"), Some(2)));
    assert_eq!((j["changed"][1]["name"].as_str(), j["changed"][1]["a"].as_f64(), j["changed"][1]["b"].as_f64()), (Some("BATT_CAPACITY"), Some(5200.), Some(4800.)));
}

#[test]
fn row_115_the_same_settings_in_two_formats_are_the_same_and_a_log_can_stand_for_a_file() {
    let d = dir();
    let a = put(&d, "a.param", b"ATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\n");
    let b = put(&d, "b.params", b"# Onboard parameters for Vehicle 1\n1\t1\tBATT_CAPACITY\t5200\t6\n1\t1\tATC_RAT_RLL_P\t0.135\t9\n");
    let (code, out, _) = pilot(&["params", s(&a), s(&b)]);
    assert_eq!((code, out.trim()), (Some(0), "The two files have the same settings (2 settings)."));
    // A log is held by the settings it began with: 0.25 at the start, 0.5 in the file.
    let log = put(&d, "flight.bin", &bin(LOG));
    let other = put(&d, "c.param", b"ATC_RAT_RLL_P,0.5\nBATT_CAPACITY,5200\nWPNAV_SPEED,1000\n");
    let (code, out, _) = pilot(&["params", s(&log), s(&other)]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(out.lines().next(), Some("changed: ATC_RAT_RLL_P 0.25 -> 0.5"), "{out}");
    assert!(out.contains("3 the same") || out.contains("2 the same"), "{out}");
}

#[test]
fn row_115_huge_values_are_shown_whole_enough_to_tell_apart() {
    let d = dir();
    let (a, b) = (put(&d, "a.param", b"BIG,1e300\nSMALL,1e-12\n"), put(&d, "b.param", b"BIG,2e300\nSMALL,1e-12\n"));
    let (code, out, _) = pilot(&["params", s(&a), s(&b)]);
    assert_eq!(code, Some(1));
    assert_eq!(out.lines().next(), Some("changed: BIG 1e300 -> 2e300"), "{out}");
    assert!(out.contains("1 the same"), "{out}");
}

#[test]
fn row_115_a_file_that_is_no_settings_file_is_refused_with_its_line() {
    let d = dir();
    let ok = put(&d, "ok.param", b"A_ONE,1\n");
    let cases: [(&str, &[u8], &str); 8] = [
        ("empty.param", b"", "there is no setting in it"),
        ("comments.param", b"# nothing\n\n", "there is no setting in it"),
        ("junk.param", b"A_ONE,1\nhello world\n", "line 2"),
        ("nan.param", b"A_ONE,NaN\n", "line 1"),
        ("inf.param", b"A_ONE,1e400\n", "line 1"),
        ("table.param", b"time,alt_m\n0,1\n", "line 1"),
        ("twice.param", b"A_ONE,1\nB_TWO,2\nA_ONE,3\n", "A_ONE is written twice"),
        ("binary.param", &[0xff, 0xfe, 0x00, 0x41], "binary.param"),
    ];
    for (name, bytes, why) in cases {
        let f = put(&d, name, bytes);
        for args in [[s(&ok), s(&f)], [s(&f), s(&ok)]] {
            let (code, out, err) = pilot(&["params", args[0], args[1]]);
            assert_eq!(code, Some(2), "{name}: {out}{err}");
            assert!(err.contains(why) && err.contains(name), "{name}: {err}");
            assert!(!out.contains("same"), "{name}: no verdict was given: {out}");
        }
    }
    // The same value written twice is no conflict.
    let twice = put(&d, "again.param", b"A_ONE,1\nA_ONE,1\n");
    assert_eq!(pilot(&["params", s(&ok), s(&twice)]).0, Some(0));
}

// ---------------------------------------------------------------- row 116

/// What QGroundControl reads: five columns with tabs. Parsed here by hand, not by the reader of the app.
fn qgc(text: &str) -> Vec<(String, f64, u32)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            assert_eq!(c.len(), 5, "{l:?}");
            assert_eq!((c[0], c[1]), ("1", "1"), "{l:?}");
            (c[2].to_string(), c[3].parse::<f64>().unwrap(), c[4].parse::<u32>().unwrap())
        })
        .collect()
}

/// What ArduPilot and Mission Planner read: NAME,VALUE.
fn ardu(text: &str) -> Vec<(String, f64)> {
    text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| {
        let (n, v) = l.split_once(',').unwrap_or_else(|| panic!("{l:?}"));
        (n.to_string(), v.parse::<f64>().unwrap())
    }).collect()
}

/// A vehicle keeps a float32. A value that a float32 holds exactly must come back as that float32; any other must come back
/// as the same f64, bit for bit.
fn exact(orig: f64, back: f64) -> bool {
    if f64::from(orig as f32) == orig { (back as f32).to_bits() == (orig as f32).to_bits() } else { back.to_bits() == orig.to_bits() }
}

const TRICKY: &str = "ATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\nBIG_F32,340282350000000000000000000000000000000\nHUGE,123456789012.5\nINT_STORED,3\nNEG,-0.1\nODD_INT,16777217\nPI,3.141592653589793\nTINY,0.000000000001\nZERO,0\n";

#[test]
fn row_116_a_file_for_ardupilot_and_one_for_qgroundcontrol_are_written_in_their_own_forms() {
    let d = dir();
    let src = put(&d, "src.param", b"ATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\n");
    let (qf, af) = (d.join("out.params"), d.join("out.param"));
    // Changed 2026-12-24: this wrote both as floats (type 9). QGroundControl ignores a setting whose type does not match, and
    // a .param file does not say the types, so the file is refused.
    let (code, out, err) = pilot(&["params", s(&src), "--write", s(&qf)]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(err.contains("the type of 2 parameter(s) is not known") && err.contains(".param file"), "{err}");
    assert!(!qf.exists());
    // With the types of a file that QGroundControl saved, for vehicle 2.
    let typed = put(&d, "typed.params", b"2\t1\tATC_RAT_RLL_P\t0.135\t9\n2\t1\tBATT_CAPACITY\t5200\t6\n");
    let (code, out, err) = pilot(&["params", s(&typed), "--write", s(&qf)]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("Wrote 2 settings to") && out.contains("QGroundControl"), "{out}");
    assert_eq!(std::fs::read_to_string(&qf).unwrap(), "# Onboard parameters for Vehicle 2\n#\n# Vehicle-Id Component-Id Name Value Type\n2\t1\tATC_RAT_RLL_P\t0.135\t9\n2\t1\tBATT_CAPACITY\t5200\t6\n");
    let (code, out, err) = pilot(&["params", s(&src), "--write", s(&af)]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("Wrote 2 settings to") && out.contains("ArduPilot"), "{out}");
    assert_eq!(std::fs::read_to_string(&af).unwrap(), "ATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\n");
}

#[test]
fn row_116_every_value_comes_back_exact_in_both_forms() {
    let d = dir();
    let src = put(&d, "tricky.param", TRICKY.as_bytes());
    let want = ardu(TRICKY);
    assert_eq!(want.len(), 10);
    let (qf, af) = (d.join("t.params"), d.join("t.param"));
    // The same settings as a file of QGroundControl, which gives each its type.
    let typed: String = TRICKY.lines().map(|l| l.split_once(',').unwrap()).map(|(n, v)| format!("1\t1\t{n}\t{v}\t9\n")).collect();
    let typed = put(&d, "tricky.params", typed.as_bytes());
    for (from, f) in [(&typed, &qf), (&src, &af)] {
        let (code, out, err) = pilot(&["params", s(from), "--write", s(f)]);
        assert_eq!(code, Some(0), "{out}{err}");
    }
    let text = std::fs::read_to_string(&af).unwrap();
    let back = ardu(&text);
    assert_eq!(back.len(), want.len());
    for (w, b) in want.iter().zip(&back) {
        assert_eq!(w.0, b.0);
        assert!(exact(w.1, b.1), "{} was {:e} and came back {:e}", w.0, w.1, b.1);
    }
    for line in ["ODD_INT,16777217", "TINY,0.000000000001", "NEG,-0.1", "HUGE,123456789012.5", "ZERO,0"] {
        assert!(text.lines().any(|l| l == line), "{line} is not in {text}");
    }
    let q = qgc(&std::fs::read_to_string(&qf).unwrap());
    assert_eq!(q.len(), want.len());
    for (w, b) in want.iter().zip(&q) {
        assert_eq!(w.0, b.0);
        assert!(exact(w.1, b.1), "{} was {:e} and came back {:e}", w.0, w.1, b.1);
        assert_eq!(b.2, 9);
    }
}

/// Settings that a log holds as float32: 0.1, 1e-12, the largest float32, 2^24 and the smallest denormal. Each must come
/// back as the same float32. The log does not say the type of a setting, so no file is written for QGroundControl.
#[test]
fn row_116_float32_settings_of_a_log_come_back_as_the_same_float32() {
    let d = dir();
    let vals: [(&str, f32); 5] = [("A_ONE", 0.1), ("B_TINY", 1e-12), ("C_MAX", f32::MAX), ("D_INT", 16_777_216.), ("E_DEN", f32::from_bits(1))];
    let parms: Vec<(u64, &str, f32)> = vals.iter().enumerate().map(|(i, (n, v))| (1_000_000 + i as u64, *n, *v)).collect();
    let log = put(&d, "flight.bin", &bin(&parms));
    let (qf, af) = (d.join("l.params"), d.join("l.param"));
    let (code, out, err) = pilot(&["params", s(&log), "--write", s(&af)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let (code, out, err) = pilot(&["params", s(&log), "--write", s(&qf)]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(err.contains("type of 5 parameter(s) is not known") && !qf.exists(), "{err}");
    let a = ardu(&std::fs::read_to_string(&af).unwrap());
    assert_eq!(a.len(), 5);
    for (i, (n, v)) in vals.iter().enumerate() {
        assert_eq!(a[i].0.as_str(), *n);
        assert_eq!((a[i].1 as f32).to_bits(), v.to_bits(), "{n} in the ArduPilot file: {}", a[i].1);
    }
    // Written again from the file that was written, nothing moves: the second file is the first.
    let again = d.join("again.param");
    assert_eq!(pilot(&["params", s(&af), "--write", s(&again)]).0, Some(0));
    assert_eq!(std::fs::read(&again).unwrap(), std::fs::read(&af).unwrap());
}

/// A QGroundControl file says which settings are integers (type 6). That is kept, and a float stays a float.
#[test]
fn row_116_integers_stay_integers_between_two_files_of_qgroundcontrol() {
    let d = dir();
    let src = put(&d, "in.params", "# Onboard parameters for Vehicle 1\n#\n# Vehicle-Id Component-Id Name Value Type\n1\t1\tBAT1_N_CELLS\t4\t6\n1\t1\tMC_ROLLRATE_P\t0.150000005960464478\t9\n".as_bytes());
    let (qf, af) = (d.join("out.params"), d.join("out.param"));
    assert_eq!(pilot(&["params", s(&src), "--write", s(&qf)]).0, Some(0));
    assert_eq!(pilot(&["params", s(&src), "--write", s(&af)]).0, Some(0));
    assert_eq!(std::fs::read_to_string(&qf).unwrap().lines().skip(3).collect::<Vec<_>>(), ["1\t1\tBAT1_N_CELLS\t4\t6", "1\t1\tMC_ROLLRATE_P\t0.15\t9"]);
    assert_eq!(std::fs::read_to_string(&af).unwrap(), "BAT1_N_CELLS,4\nMC_ROLLRATE_P,0.15\n");
}

#[test]
fn row_116_what_cannot_be_written_whole_is_refused_and_no_file_is_made() {
    let d = dir();
    let ok = put(&d, "ok.param", b"A_ONE,1\n");
    // No overwrite: a file that is there may have been handed in.
    let there = put(&d, "there.param", b"keep");
    let (code, _, err) = pilot(&["params", s(&ok), "--write", s(&there)]);
    assert_eq!(code, Some(2));
    assert!(err.contains("there.param"), "{err}");
    assert_eq!(std::fs::read(&there).unwrap(), b"keep");
    // An ending that is neither form.
    let txt = d.join("out.txt");
    let (code, _, err) = pilot(&["params", s(&ok), "--write", s(&txt)]);
    assert_eq!(code, Some(2));
    assert!(err.contains(".param") && err.contains(".params"), "{err}");
    assert!(!txt.exists());
    // A value that is not a number cannot be written as one. Nor can a name that the other program would not read back.
    let nan = put(&d, "nan.bin", &bin(&[(1_000_000, "A_NAN", f32::NAN), (1_000_000, "B_TWO", 2.)]));
    let inf = put(&d, "inf.bin", &bin(&[(1_000_000, "A_INF", f32::INFINITY)]));
    let low = put(&d, "low.bin", &bin(&[(1_000_000, "bad_name", 1.)]));
    for (log, why) in [(&nan, "A_NAN"), (&inf, "A_INF"), (&low, "bad_name")] {
        for ext in ["param", "params"] {
            let out = d.join(format!("{why}.{ext}"));
            let (code, stdout, err) = pilot(&["params", s(log), "--write", s(&out)]);
            assert_eq!(code, Some(2), "{why}: {stdout}{err}");
            assert!(err.contains(why), "{err}");
            assert!(!out.exists(), "{why}: a file with a setting missing was written");
        }
    }
    // A log with no settings, an empty file and a file of junk write nothing.
    for (name, bytes) in [("t.csv", &b"time,alt_m\n0,1\n1,2\n"[..]), ("e.param", &b""[..]), ("j.param", &b"hello world\n"[..])] {
        let f = put(&d, name, bytes);
        let out = d.join(format!("{name}.out.param"));
        let (code, _, err) = pilot(&["params", s(&f), "--write", s(&out)]);
        assert_eq!(code, Some(2), "{name}: {err}");
        assert!(!out.exists() && !err.trim().is_empty(), "{name}");
    }
}
