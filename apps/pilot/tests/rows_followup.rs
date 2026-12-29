//! The review of the eight rows: a settings file or a curve that may be cut, a log that could not be read whole, which value a
//! log gives, and one try with each kind of real file that is in the repository.

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rows-follow-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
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

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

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

// ---------------------------------------------------------------- 1: a settings file that stops inside its last row

#[test]
fn a_param_file_with_no_line_end_may_be_cut_in_its_value_and_is_never_the_same() {
    let d = dir();
    // The whole row is 0.25. Cut, it would read 0.2: the numbers look alike and nothing else shows it.
    let cut = put(&d, "cut.param", b"B_TWO,1\nA_ONE,0.2");
    let whole = put(&d, "whole.param", b"B_TWO,1\nA_ONE,0.2\n");
    let (code, out, _) = pilot(&["params", s(&cut), s(&whole)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(!out.contains("have the same settings"), "{out}");
    assert!(out.contains("Not checked: cut.param") && out.contains("value may be cut (0.25 would read as 0.2)"), "{out}");
    // With other differences it ends 1 and still says it.
    let other = put(&d, "other.param", b"B_TWO,2\nA_ONE,0.2\n");
    let (code, out, _) = pilot(&["params", s(&cut), s(&other)]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("changed: B_TWO 1 -> 2") && out.contains("Not checked: cut.param"), "{out}");
    let (_, j, _) = pilot(&["params", s(&cut), s(&other), "--json"]);
    assert!(j.contains("\"not_checked\"") && j.contains("may be cut"), "{j}");
    // The same file with its line end is read as it always was.
    assert_eq!(pilot(&["params", s(&whole), s(&whole)]).0, Some(0));
}

/// In a QGroundControl row only the last cell, the type, can be cut: the value stands before a tab. A type 10 (a float of 64
/// bits) cut to 1 would read as a whole number. That is what is at risk, and it is said.
#[test]
fn a_params_file_cut_in_its_type_says_what_is_at_risk() {
    let d = dir();
    let cut = put(&d, "cut.params", b"1\t1\tA_ONE\t4\t1");
    let whole = put(&d, "whole.params", b"1\t1\tA_ONE\t4\t1\n");
    let (code, out, _) = pilot(&["params", s(&cut), s(&whole)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("type may be cut") && out.contains("would read as 1") && out.contains("value before it is whole"), "{out}");
    assert!(!out.contains("have the same settings"), "{out}");
}

#[test]
fn a_file_that_may_be_cut_is_not_written_into_an_aircraft() {
    let d = dir();
    for (name, bytes) in [("c.param", &b"A_ONE,0.25"[..]), ("c.params", &b"1\t1\tA_ONE\t0.25\t9"[..])] {
        let src = put(&d, name, bytes);
        for ext in ["param", "params"] {
            let out = d.join(format!("{name}.out.{ext}"));
            let (code, _, err) = pilot(&["params", s(&src), "--write", s(&out)]);
            assert_eq!(code, Some(2), "{name}");
            assert!(err.contains("may be cut") && err.contains("nothing was written"), "{err}");
            assert!(!out.exists());
        }
    }
}

// ---------------------------------------------------------------- 2: a log that could not be read whole

#[test]
fn a_log_that_was_not_read_to_its_end_is_never_a_clean_same_and_is_never_written() {
    let d = dir();
    let whole = bin(LOG);
    let cut = put(&d, "cut.bin", &whole[..whole.len() - 3]);
    // What the cut log began with: the same as this file.
    let same = put(&d, "same.param", b"ATC_RAT_RLL_P,0.25\nBATT_CAPACITY,5200\nWPNAV_SPEED,1000\n");
    let (code, out, _) = pilot(&["params", s(&cut), s(&same)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(!out.contains("have the same settings") && out.contains("may miss settings"), "{out}");
    let diff = put(&d, "diff.param", b"ATC_RAT_RLL_P,0.5\nBATT_CAPACITY,5200\nWPNAV_SPEED,1000\n");
    let (code, out, _) = pilot(&["params", s(&cut), s(&diff)]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("changed: ATC_RAT_RLL_P 0.25 -> 0.5") && out.contains("may miss settings"), "{out}");
    for ext in ["param", "params"] {
        let o = d.join(format!("o.{ext}"));
        let (code, _, err) = pilot(&["params", s(&cut), "--write", s(&o)]);
        assert_eq!(code, Some(2));
        assert!(err.contains("may miss settings") && err.contains("nothing was written"), "{err}");
        assert!(!o.exists());
    }
}

/// log.params holds what the log began with; what changed while it ran is in log.changed. The output says which one is used.
#[test]
fn a_log_gives_the_value_it_began_with_and_says_what_changed_after() {
    let d = dir();
    let log = put(&d, "flight.bin", &bin(LOG));
    let o = d.join("o.param");
    // Changed 2026-12-24: this wrote the values of the start, exit 0. BATT_CAPACITY ended as 4800, so a person has to choose.
    let (code, out, err) = pilot(&["params", s(&log), "--write", s(&o)]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(err.contains("BATT_CAPACITY from 5200 to 4800") && err.contains("--values start or --values end") && !o.exists(), "{err}");
    let end = d.join("end.param");
    assert_eq!(pilot(&["params", s(&log), "--write", s(&end), "--values", "end"]).0, Some(0));
    assert_eq!(std::fs::read_to_string(&end).unwrap(), "ATC_RAT_RLL_P,0.25\nBATT_CAPACITY,4800\nWPNAV_SPEED,1000\n");
    let (code, out, err) = pilot(&["params", s(&log), "--write", s(&o), "--values", "start"]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(std::fs::read_to_string(&o).unwrap(), "ATC_RAT_RLL_P,0.25\nBATT_CAPACITY,5200\nWPNAV_SPEED,1000\n");
    assert!(out.contains("the values are those the log began with, not those at its end"), "{out}");
    assert!(out.contains("Changed while it ran: ATC_RAT_RLL_P (ended as 0.25), BATT_CAPACITY (ended as 4800)"), "{out}");
    let same = put(&d, "same.param", b"ATC_RAT_RLL_P,0.25\nBATT_CAPACITY,5200\nWPNAV_SPEED,1000\n");
    let (code, out, _) = pilot(&["params", s(&log), s(&same)]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("Note: flight.bin: the values are those the log began with"), "{out}");
}

// ---------------------------------------------------------------- 3: a thrust curve that may be cut

const HEAD: &str = "F50 29 124 6-10 0.03 0.1 Acme Rocketry\n 0.0 0\n 0.2 50\n 1.0 50\n";

#[test]
fn a_curve_that_does_not_end_at_zero_is_not_vouched_for() {
    let d = dir();
    let f = put(&d, "cut.eng", HEAD.as_bytes());
    let (code, out, _) = pilot(&["motor", s(&f)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("Not checked") && out.contains("does not end at zero thrust"), "{out}");
    for word in ["Ns", "total impulse:", "class", "burn time:", "average thrust:", "peak thrust:"] {
        assert!(!out.replace("Not checked: burn time, total impulse, class, average thrust and peak thrust", "").contains(word), "{word} is printed as an answer: {out}");
    }
    assert!(out.starts_with("F50, Acme Rocketry"), "{out}");
}

#[test]
fn a_curve_that_ends_at_zero_is_whole_only_with_a_line_end() {
    let d = dir();
    // Changed in round 2: this test said that "1.2 0" with no line end is whole, because the time stands before the thrust. It is
    // not: "1.2 0.448" cut after its first digit reads as "1.2 0", ends at zero thrust and looks whole (found by the cut-files
    // test on motors.eng). Without a line end the last row may be cut, and the motor is not vouched for (5).
    let f = put(&d, "noline.eng", format!("{HEAD} 1.2 0").as_bytes());
    let (code, out, _) = pilot(&["motor", s(&f)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("may be cut") && !out.contains("total impulse:"), "{out}");
    // Cut inside the time, or right after it: that is a line without a thrust, and is refused or not vouched for.
    for end in [" 1.", " 1.2", " 1.2 "] {
        let f = put(&d, &format!("cut{}.eng", end.len()), format!("{HEAD}{end}").as_bytes());
        let (code, out, _) = pilot(&["motor", s(&f)]);
        assert!(matches!(code, Some(2 | 5)) && !out.contains("total impulse:"), "{end:?} {code:?} {out}");
    }
    let whole = put(&d, "whole.eng", format!("{HEAD} 1.2 0\n").as_bytes());
    let (code, out, _) = pilot(&["motor", s(&whole)]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("total impulse: 50.0 Ns, class F"), "{out}");
}

#[test]
fn in_a_file_of_two_motors_only_the_cut_one_is_not_vouched_for() {
    let d = dir();
    let f = put(&d, "two.eng", format!("{HEAD}G100 29 124 - 0.05 0.12 Acme\n 0 0\n 1 100\n 2 0\n").as_bytes());
    let (code, out, _) = pilot(&["motor", s(&f)]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("Not checked") && out.contains("total impulse: 100.0 Ns, class G"), "{out}");
    assert_eq!(out.matches("total impulse:").count(), 1, "{out}");
}

// ---------------------------------------------------------------- the real files of the repository

fn apps() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The two settings files of Kernel's sample quad: only the roll and pitch gains differ (5 settings in each, counted by hand: 2 differ, 3 the same).
#[test]
fn real_params_before_and_after_differ_in_two_gains() {
    let (a, b) = (apps().join("kernel/sample-quad/before/config/quad.params"), apps().join("kernel/sample-quad/after/config/quad.params"));
    let (code, out, err) = pilot(&["params", s(&a), s(&b)]);
    assert_eq!(code, Some(1), "{out}{err}");
    // Both files have one name, so each is told by its path.
    let sum = format!("2 changed, 0 only in {}, 0 only in {}, 3 the same.", a.display(), b.display());
    assert_eq!(out.lines().collect::<Vec<_>>(), ["changed: MC_PITCH_P 6.5 -> 7.2", "changed: MC_ROLL_P 6.5 -> 7.2", sum.as_str()], "{out}");
}


#[test]
fn real_rockets_are_read_and_the_same_file_has_no_difference() {
    for f in [apps().join("pilot/samples/first-rocket.ork"), apps().join("hub/start/rocket/rocket/rocket.ork")] {
        let (code, out, err) = pilot(&["rocket", s(&f)]);
        assert!(matches!(code, Some(0) | Some(1)) && !out.trim().is_empty(), "{}: {out}{err}", f.display());
        let (code, out, err) = pilot(&["rocket", s(&f), "--against", s(&f)]);
        assert_eq!(code, Some(0), "{}: {out}{err}", f.display());
    }
}

#[test]
fn real_logs_give_their_settings_to_both_files() {
    let d = dir();
    for n in ["flight-011.ulg", "flight-012.ulg"] {
        let f = apps().join("kernel/sample-quad/made").join(n);
        let (code, out, err) = pilot(&["params", s(&f)]);
        assert!(matches!(code, Some(0) | Some(5)), "{n}: {out}{err}");
        let (q, a) = (d.join(format!("{n}.params")), d.join(format!("{n}.param")));
        for o in [&q, &a] {
            let (code, out, err) = pilot(&["params", s(&f), "--write", s(o)]);
            assert_eq!(code, Some(0), "{n}: {out}{err}");
        }
        let names = |t: &str, q: bool| -> Vec<String> { t.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split(if q { '\t' } else { ',' }).nth(if q { 2 } else { 0 }).unwrap().to_string()).collect() };
        let (nq, na) = (names(&std::fs::read_to_string(&q).unwrap(), true), names(&std::fs::read_to_string(&a).unwrap(), false));
        assert!(!na.is_empty() && nq == na, "{n}: {nq:?} {na:?}");
        // The file written reads back as the log's own settings: nothing differs.
        let (code, out, _) = pilot(&["params", s(&f), s(&q)]);
        assert_eq!(code, Some(0), "{n}: {out}");
    }
}

/// A download that stopped: the real sample cut at every byte. Each cut is refused in words, and none of them ends the program.
#[test]
fn a_rocket_file_cut_at_any_byte_is_refused_and_does_not_crash() {
    let whole = std::fs::read(apps().join("pilot/samples/first-rocket.ork")).unwrap();
    assert!(pilot::rocket::ork::open(&whole).is_ok());
    let end = whole.trim_ascii_end().len();
    for n in 0..end {
        assert!(pilot::rocket::ork::open(&whole[..n]).is_err(), "cut at byte {n}");
    }
    let d = dir();
    let (a, b) = (put(&d, "a.ork", &whole), put(&d, "cut.ork", b"<openrocket version=\"1.9\"><rocket><na"));
    let (code, out, err) = pilot(&["rocket", s(&a), "--against", s(&b)]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(err.contains("cut.ork") && !err.contains("panicked"), "{err}");
}
