//! The configuration check: settings against a baseline, and the settings that must not change. Every case is a hand-made
//! baseline and log with one known difference; the expected words were worked out first. No vendor file was opened for these.

use pilot::config::{self, make};
use pilot::log::{FlightLog, Setting};
use pilot::vehicle::Book;
use quarter_report::{book, page};

fn log(p: &[(&str, f64)]) -> FlightLog {
    FlightLog { stack: "PX4", params: p.iter().map(|(n, v)| (n.to_string(), *v)).collect(), ..FlightLog::default() }
}

fn run(file: &str, base: Option<&str>, l: &FlightLog) -> (config::Done, quarter_report::Report) {
    let (_, d, r) = make(l, b"log", "a.ulg", file, "config.txt", base.map(|b| ("tested.params", b.as_bytes())), "").unwrap();
    (d, r)
}

fn words(r: &quarter_report::Report) -> Vec<(String, &'static str)> {
    r.verdicts.iter().map(|v| (v.place[0].clone(), v.answer.word())).collect()
}

// Case A. Baseline A 1, B 2; the log has A 1, B 3. B must not change: FAIL "was 2 now 3". A holds. FAIL ends 3.
#[test]
fn a_changed_setting_that_must_not_change_fails_with_both_values() {
    let (d, r) = run("Must not change: A, B\n", Some("A,1\nB,2\n"), &log(&[("A", 1.), ("B", 3.)]));
    assert_eq!(words(&r), [("A".into(), "PASS"), ("B".into(), "FAIL")]);
    assert_eq!(r.verdicts[1].found, "was 2 now 3");
    assert_eq!(d.diff.unwrap().changed, [("B".into(), 2., 3.)]);
    assert_eq!(r.exit_code(), 3);
}

// Case B. All the same: PASS, exit 0. A float that a vehicle keeps as 0.15 is no change from 0.150000006.
#[test]
fn the_same_settings_pass_and_a_float_is_no_change() {
    let (_, r) = run("Must not change: A\nMust not change: B\n", Some("A,0.15\nB,7\nC,9\n"), &log(&[("A", 0.150000006), ("B", 7.), ("C", 10.)]));
    assert_eq!(words(&r), [("A".into(), "PASS"), ("B".into(), "PASS")]);
    assert_eq!(r.exit_code(), 0);
}

// Case C. No baseline: Not checked (exit 5), never PASS. The changes made during the log are still found, and a change during
//   the log FAILS whatever the baseline says: C went from 1 to 2 at 12.5 s.
#[test]
fn no_baseline_is_not_checked_but_a_change_in_the_log_still_fails() {
    let mut l = log(&[("A", 1.), ("C", 1.)]);
    l.changed.push(Setting { t: 12.5, name: "C".into(), from: 1., to: 2. });
    let (d, r) = run("Must not change: A, C\n", None, &l);
    assert_eq!(words(&r), [("A".into(), "Not checked"), ("C".into(), "FAIL")]);
    assert_eq!(r.verdicts[1].found, "changed in the log: 1 to 2 at 12.5 s");
    assert_eq!(d.during.len(), 1);
    assert_eq!(r.exit_code(), 3, "a FAIL ends 3 before a Not checked 5");
    let (_, only) = run("Must not change: A\n", None, &log(&[("A", 1.)]));
    assert_eq!(only.exit_code(), 5);
}

// Case D. A setting the baseline has and the log has not is Not checked, not unchanged. One the log has and the baseline has
//   not is Not checked too. A name that neither has is Not checked, with its own words.
#[test]
fn a_missing_setting_is_never_read_as_unchanged() {
    let (_, r) = run("Must not change: GONE, FRESH, NOWHERE\n", Some("GONE,1\n"), &log(&[("FRESH", 2.)]));
    assert_eq!(words(&r), [("GONE".into(), "Not checked"), ("FRESH".into(), "Not checked"), ("NOWHERE".into(), "Not checked")]);
    assert!(r.verdicts[0].answer.why().contains("does not guess"));
    assert!(r.verdicts[2].answer.why().contains("neither") || r.verdicts[2].answer.why().contains("no setting"));
    assert_eq!(r.exit_code(), 5);
}

// Case E. A firmware update renames ATC_OLD_P to ATC_NEW_P and rescales nothing else: the name that is gone and the one that
//   is new are listed apart, and nothing pairs them. The unchanged one counts as the same.
#[test]
fn a_renaming_is_listed_as_gone_and_new_and_never_paired() {
    let (d, r) = run("Must not change: ATC_OLD_P\n", Some("ATC_OLD_P,0.15\nKEEP,4\nUP,1\n"), &log(&[("ATC_NEW_P", 0.15), ("KEEP", 4.), ("UP", 2.)]));
    let d = d.diff.unwrap();
    assert_eq!((d.gone, d.new, d.changed, d.same), (vec![("ATC_OLD_P".into(), 0.15)], vec![("ATC_NEW_P".into(), 0.15)], vec![("UP".into(), 1., 2.)], 1));
    assert_eq!(words(&r), [("ATC_OLD_P".into(), "Not checked")]);
    assert!(r.summary.starts_with("1 changed, 1 new in the log, 1 not in the log, 1 the same"), "{}", r.summary);
}

// Case F. A beginning stands for all that begin so: BATT_FS_* covers BATT_FS_A and BATT_FS_B but not BATT_X.
#[test]
fn a_beginning_covers_every_setting_that_begins_so() {
    let (_, r) = run("Must not change: BATT_FS_*\n", Some("BATT_FS_A,1\nBATT_FS_B,2\nBATT_X,3\n"), &log(&[("BATT_FS_A", 1.), ("BATT_FS_B", 5.), ("BATT_X", 9.)]));
    assert_eq!(words(&r), [("BATT_FS_A".into(), "PASS"), ("BATT_FS_B".into(), "FAIL")]);
}

// Case G. A line that cannot be read refuses the whole file, with its number; so does a baseline that is no parameter file.
#[test]
fn hostile_files_are_refused_with_a_reason() {
    for (text, why) in [("", "names no setting"), ("Must not change: a b\n", "line 1"), ("Must not change: A\nwhat is this\n", "line 2"), ("Must not change: *\n", "line 1"), ("Must not change: A**\n", "line 1")] {
        let e = config::read(text).unwrap_err();
        assert!(e.contains(why), "{text:?}: {e}");
    }
    let e = make(&log(&[]), b"", "a.ulg", "Must not change: A\n", "config.txt", Some(("t.params", &b"hello world\n"[..])), "").unwrap_err();
    assert!(e.starts_with("t.params: line 1"), "{e}");
    let e = make(&log(&[]), b"", "a.ulg", "Must not change: A\n", "config.txt", Some(("t.params", &[0xff_u8, 0xfe][..])), "").unwrap_err();
    assert!(e.contains("not text"), "{e}");
    // No setting at all in the log and the baseline: Not checked, no panic. NaN and inf cannot be read as settings.
    assert!(pilot::params::read("A,NaN\n").is_err() && pilot::params::read("A,inf\n").is_err());
    let (_, r) = run("Must not change: A\n", Some("B,1\n"), &log(&[]));
    assert_eq!(r.exit_code(), 5);
}

// Case H. The page, the sheet and the json agree, and the sign-off block is Track's.
#[test]
fn the_page_the_json_and_the_sign_off_agree() {
    let (d, r) = run("Must not change: B\nTested by: Ana Ruiz | 2026-12-21\n", Some("B,2\n"), &log(&[("B", 3.)]));
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Approved by") && html.contains("Checked by") && html.contains("was 2 now 3"));
    assert!(book::book(&r).is_ok());
    let j = config::json(&d, &r);
    assert_eq!((j["exit"].clone(), j["checks"][0]["result"].clone()), (3.into(), "FAIL".into()));
    assert_eq!(j["changed"][0]["name"], "B");
    assert!(config::FIRST.lines().filter(|l| !l.starts_with('#')).all(|l| !l.is_empty()));
    config::read(config::FIRST).unwrap();
}

// Case I. The record: firmware, log name and every changed value, as one line of the vehicle book. Book::read must take it,
//   and an old book keeps its comment and its parts.
#[test]
fn the_record_goes_into_the_vehicle_book_without_touching_the_rest() {
    let mut l = log(&[("A", 1.), ("B", 3.)]);
    l.info.insert("firmware".into(), "ArduCopter V4.5.7 (2a3dc4b7)".into());
    l.stack = "ArduPilot";
    let (d, _) = run("Must not change: A\n", Some("A,1\nB,2\n"), &l);
    let did = config::record(&d, "flight-3.bin");
    assert_eq!(did.what, "Configuration kept from flight-3.bin (ArduCopter V4.5.7 (2a3dc4b7)): B 2 to 3");
    let fresh = config::keep(None, "Quad 2", did.clone()).unwrap();
    assert_eq!(Book::read(&fresh).unwrap().did, [did.clone()]);
    let old = "# mine\nname = \"Quad 2\"  # keep\n\n[[part]]\nname = \"Props\"\nsince = \"2026-11-02\"\n";
    let out = config::keep(Some(old), "", did.clone()).unwrap();
    assert!(out.starts_with(old.trim_end()) && out.contains("# keep"), "{out}");
    let b = Book::read(&out).unwrap();
    assert_eq!((b.parts.len(), b.did.len()), (1, 1));
    // PX4 with only a hash: no version is invented.
    let mut p = log(&[]);
    p.info.insert("ver_sw".into(), "abc123".into());
    assert_eq!(config::firmware(&p), "PX4 build abc123");
    assert_eq!(config::firmware(&log(&[])), "PX4, version not recorded");
}

// Case J. The baseline was 6.55 and is cut to 6.5, which is what the log has: Not checked. With a line end it is 6.5: PASS. The
//   setting in the row before the last is whole. A changed one stays FAIL.
#[test]
fn a_baseline_that_may_be_cut_in_its_last_value_does_not_pass() {
    let l = log(&[("A", 1.), ("ROLL_P", 6.5)]);
    let (_, r) = run("Must not change: A, ROLL_P\n", Some("A,1\nROLL_P,6.5"), &l);
    assert_eq!(words(&r), [("A".into(), "PASS"), ("ROLL_P".into(), "Not checked")]);
    assert_eq!(r.exit_code(), 5);
    let (_, r) = run("Must not change: A, ROLL_P\n", Some("A,1\nROLL_P,6.5\n"), &l);
    assert_eq!(r.exit_code(), 0);
    // A note behind the value: the value is whole.
    let (_, r) = run("Must not change: A, ROLL_P\n", Some("A,1\nROLL_P,6.5 # tuned"), &l);
    assert_eq!(r.exit_code(), 0);
    let (_, r) = run("Must not change: ROLL_P\n", Some("A,1\nROLL_P,7"), &l);
    assert_eq!(r.exit_code(), 3);
}

// Case K. A log with a dropout: a change of A can be in it, so A is Not checked. B did change, and that is still a FAIL.
#[test]
fn a_change_can_be_in_a_dropout() {
    let mut l = log(&[("A", 1.), ("B", 3.)]);
    l.gaps.push(pilot::log::Gap { t: 20., seconds: Some(0.5), count: 0 });
    let (_, r) = run("Must not change: A\n", Some("A,1\nB,2\n"), &l);
    assert_eq!(words(&r), [("A".into(), "Not checked")]);
    assert_eq!(r.exit_code(), 5);
    let (_, r) = run("Must not change: A, B\n", Some("A,1\nB,2\n"), &l);
    assert_eq!(words(&r), [("A".into(), "Not checked"), ("B".into(), "FAIL")]);
}
