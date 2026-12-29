//! The ending check: the height at the end of the last flight, the longest gap, the damaged bytes and the dropped messages,
//! against written limits, and never a PASS where the number cannot be told with confidence. Every answer below was worked out
//! by hand first. No real crash log is in the tree: the ends here are made, and the check says "ends N m above takeoff", never a
//! cause.

use pilot::ending::{self, Seen};
use pilot::flight::Flight;
use pilot::log::{FlightLog, Gap, Series, Unread};
use quarter_report::{Answer, book, page};

/// A signal every 0.1 s for `n` samples, from 100 s: `f` gets the seconds since 100.
fn every(n: usize, f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..n).map(|i| 100. + i as f64 * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t - 100.)).collect(), t }
}

fn line(p: &[(f64, f64)]) -> Series {
    Series { t: p.iter().map(|x| x.0).collect(), v: p.iter().map(|x| x.1).collect() }
}

/// 30 s of a PX4 flight: it takes off at 5 s, is `high` metres up, and if `land_at` is given it is down at that second,
/// `after` metres from where it took off. The log has a height, and a landing detector unless `air` is false.
fn flown(land_at: Option<f64>, high: f64, after: f64, air: bool) -> FlightLog {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    if air {
        let mut p = vec![(100., 1.), (105., 0.)];
        if let Some(t) = land_at {
            p.push((100. + t, 1.));
        }
        l.signals.insert("vehicle_land_detected.landed".into(), line(&p));
    }
    // PX4's z points down.
    l.signals.insert("vehicle_local_position.z".into(), every(300, move |t| -(if t < 5. { 0. } else if land_at.is_some_and(|l| t >= l) { after } else { high })));
    l
}

fn seen(l: FlightLog) -> Seen {
    ending::run(&Flight::new(l))
}

/// (what, answer, value, margin) of the one limit of a file, held against a log.
fn one(file: &str, l: FlightLog) -> (String, Answer, Option<f64>, Option<f64>, String) {
    let spec = ending::read(file).unwrap();
    let v = ending::verdicts(&spec, &seen(l)).remove(0);
    (v.what.clone(), v.answer.clone(), v.value, v.margin().map(|m| m.amount), v.found.clone())
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

const NEAR: &str = "Ends within <= 2 m of the ground\n";

// Case A. The log ends 12 m up, with no landing: the height 12 m is 10 m beyond the limit of 2, FAIL, margin -10. Said as a
//   height, not as a crash.
#[test]
fn a_log_that_ends_12_m_up_fails_by_10() {
    let (_, a, v, m, found) = one(NEAR, flown(None, 12., 0., true));
    assert_eq!(a.word(), "FAIL", "{a:?}");
    near(v, 12.);
    near(m, -10.);
    assert!(found.contains("above takeoff") && !found.to_lowercase().contains("crash"), "{found}");
}

// Case B. It lands at 25 s and the log runs to 29.9 s: it ends at the ground, 0 m, PASS, margin +2.
#[test]
fn a_log_that_ends_on_the_ground_passes() {
    let (_, a, v, m, _) = one(NEAR, flown(Some(25.), 12., 0., true));
    assert_eq!(a.word(), "PASS", "{a:?}");
    near(v, 0.);
    near(m, 2.);
}

// Case C. It says it landed, but it ends 5 m from the height it took off at. A landing on a hill looks the same: Not checked.
#[test]
fn a_landing_at_another_height_is_not_judged() {
    let (_, a, v, m, _) = one(NEAR, flown(Some(25.), 12., 5., true));
    assert_eq!(a.word(), "Not checked", "{a:?}");
    assert!(a.why().contains("landed"), "{a:?}");
    near(v, 5.);
    assert_eq!(m, None);
}

// Case D. No height signal in the log: Not checked, never PASS.
#[test]
fn no_height_is_not_checked() {
    let mut l = flown(Some(25.), 12., 0., true);
    l.signals.remove("vehicle_local_position.z");
    l.signals.insert("battery_status.voltage_v".into(), every(300, |_| 16.));
    let (_, a, v, ..) = one(NEAR, l);
    assert_eq!(a.word(), "Not checked");
    assert!(a.why().contains("no height"), "{a:?}");
    assert_eq!(v, None);
}

// Case E. The log does not say when it was in the air. Ending at the height it began at (0): PASS. Ending 6 m from it: it may be
//   a landing somewhere else, so Not checked, not FAIL and not PASS.
#[test]
fn a_log_without_air_time_is_held_only_when_it_ends_where_it_began() {
    let (_, a, ..) = one(NEAR, flown(Some(25.), 6., 0., false));
    assert_eq!(a.word(), "PASS", "{a:?}");
    let (_, a, v, ..) = one(NEAR, flown(None, 6., 0., false));
    assert_eq!(a.word(), "Not checked", "{a:?}");
    near(v, 6.);
    assert!(a.why().contains("does not say when it was airborne"), "{a:?}");
}

// Case F. The height stops at 19.9 s and the battery goes on to 29.9 s: nobody knows how it ended. Not checked.
#[test]
fn a_height_that_stops_before_the_log_does_is_not_checked() {
    let mut l = flown(Some(25.), 12., 0., true);
    l.signals.get_mut("vehicle_local_position.z").unwrap().t.truncate(200);
    l.signals.get_mut("vehicle_local_position.z").unwrap().v.truncate(200);
    l.signals.insert("battery_status.voltage_v".into(), every(300, |_| 16.));
    let (_, a, ..) = one(NEAR, l);
    assert_eq!(a.word(), "Not checked", "{a:?}");
    assert!(a.why().contains("stops at"), "{a:?}");
}

// Case G. Two flights in one log. The second takes off from a platform 3 m up and ends there: against ITS ground it ends at
//   0 m, PASS, and the first flight's ground (0 m) would have made it 3 m, FAIL. The last flight is judged, and says so.
#[test]
fn the_last_flight_is_judged_against_its_own_ground() {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("vehicle_land_detected.landed".into(), line(&[(100., 1.), (105., 0.), (115., 1.), (120., 0.), (125., 1.)]));
    // z is up positive here after the sign: 0, 8, 3, 12, 3.
    l.signals.insert("vehicle_local_position.z".into(), every(300, |t| -(if t < 5. { 0. } else if t < 15. { 8. } else if t < 20. { 3. } else if t < 25. { 12. } else { 3. })));
    let flight = Flight::new(l);
    let s = ending::run(&flight);
    assert_eq!(s.flights, 2);
    let spec = ending::read(NEAR).unwrap();
    let v = ending::verdicts(&spec, &s).remove(0);
    assert_eq!(v.answer.word(), "PASS", "{v:?}");
    near(v.value, 0.);
    assert!(v.what.contains("last flight"), "{}", v.what);
    let (.., r) = ending::make(&flight, b"x", "run.csv", NEAR, "ending.txt", "").unwrap();
    assert!(r.settings.iter().any(|x| x.1.contains("2, the last one judged")), "{:?}", r.settings);
}

fn gaps(stack: &'static str, g: &[(Option<f64>, u64)]) -> FlightLog {
    FlightLog { stack, gaps: g.iter().enumerate().map(|(i, (s, c))| Gap { t: i as f64, seconds: *s, count: *c }).collect(), ..FlightLog::default() }
}

// Case H. Dropouts of 0.3 s and 0.8 s: the longest is 0.8. Limit 0.5: FAIL, margin -0.3. Limit 1: PASS, margin +0.2.
//   No dropout in a PX4 log is none: 0 s, PASS, margin +0.5.
#[test]
fn the_longest_gap_is_the_longest_dropout() {
    let f = |lim: f64| format!("Longest gap <= {lim} s\n");
    let (_, a, v, m, _) = one(&f(0.5), gaps("PX4", &[(Some(0.3), 1), (Some(0.8), 1)]));
    assert_eq!(a.word(), "FAIL");
    near(v, 0.8);
    near(m, -0.3);
    let (_, a, _, m, _) = one(&f(1.), gaps("PX4", &[(Some(0.3), 1), (Some(0.8), 1)]));
    assert_eq!(a.word(), "PASS");
    near(m, 0.2);
    let (_, a, v, m, _) = one(&f(0.5), gaps("PX4", &[]));
    assert_eq!(a.word(), "PASS");
    near(v, 0.);
    near(m, 0.5);
    // 500 ms written in ms is the same limit.
    let (_, a, ..) = one("Longest gap <= 500 ms\n", gaps("PX4", &[(Some(0.8), 1)]));
    assert_eq!(a.word(), "FAIL");
}

// Case I. A log kind that records no dropouts, with none seen, is Not checked: ArduPilot with an empty list. A log that only
//   counts missing messages (40 of them, no time) cannot give its longest gap, Not checked, but 40 against a limit of 10 is
//   beyond it however they were spread: FAIL, margin -30. Against 50: PASS, margin +10.
#[test]
fn what_a_log_does_not_record_is_not_a_pass() {
    let (_, a, ..) = one("Longest gap <= 1 s\n", gaps("ArduPilot", &[]));
    assert_eq!(a.word(), "Not checked");
    let (_, a, ..) = one("Dropped messages <= 10\n", gaps("ArduPilot", &[]));
    assert_eq!(a.word(), "Not checked");
    let counted = || gaps("ArduPilot", &[(None, 40)]);
    let (_, a, ..) = one("Longest gap <= 1 s\n", counted());
    assert_eq!(a.word(), "Not checked", "{a:?}");
    let (_, a, v, m, _) = one("Dropped messages <= 10\n", counted());
    assert_eq!(a.word(), "FAIL");
    near(v, 40.);
    near(m, -30.);
    let (_, a, _, m, _) = one("Dropped messages <= 50\n", counted());
    assert_eq!(a.word(), "PASS");
    near(m, 10.);
}

// Case J. PX4 gives the time of a dropout and not the messages in it. Two dropouts lost at least 2 messages: limit 1 is beyond
//   (FAIL, "at least 2"); limit 5 cannot be judged (Not checked). No dropout at all: 0 messages, PASS.
#[test]
fn a_dropout_lost_at_least_one_message() {
    let two = || gaps("PX4", &[(Some(0.3), 1), (Some(0.8), 1)]);
    let (_, a, v, _, found) = one("Dropped messages <= 1\n", two());
    assert_eq!(a.word(), "FAIL");
    near(v, 2.);
    assert!(found.contains("at least"), "{found}");
    let (_, a, ..) = one("Dropped messages <= 5\n", two());
    assert_eq!(a.word(), "Not checked", "{a:?}");
    let (_, a, v, ..) = one("Dropped messages <= 5\n", gaps("PX4", &[]));
    assert_eq!(a.word(), "PASS");
    near(v, 0.);
}

// Case K. 300 bytes of 1000 at the end not read and 20 inside that belong to no message: 320 damaged bytes against 0, FAIL,
//   margin -320, and the words say 300 of 1000. Nothing damaged: PASS. A ROS log does not tell: Not checked.
#[test]
fn damaged_bytes_are_those_not_read() {
    let l = FlightLog { stack: "PX4", torn: 20, unread: Some(Unread { bytes: 300, of: 1000, damaged: true }), ..FlightLog::default() };
    let (_, a, v, m, found) = one("Damaged bytes = 0\n", l);
    assert_eq!(a.word(), "FAIL");
    near(v, 320.);
    near(m, -320.);
    assert!(found.contains("300 of 1000"), "{found}");
    let (_, a, v, ..) = one("Damaged bytes = 0\n", FlightLog { stack: "PX4", ..FlightLog::default() });
    assert_eq!(a.word(), "PASS");
    near(v, 0.);
    let (_, a, ..) = one("Damaged bytes = 0\n", FlightLog { stack: "ROS", ..FlightLog::default() });
    assert_eq!(a.word(), "Not checked");
    // Within a written most, 320 of them are held.
    let l = FlightLog { stack: "PX4", torn: 20, unread: Some(Unread { bytes: 300, of: 1000, damaged: false }), ..FlightLog::default() };
    let (_, a, _, m, _) = one("Damaged bytes <= 400\n", l);
    assert_eq!(a.word(), "PASS");
    near(m, 80.);
}

// Case L. The file is read as the reader of ULog reads it, from bytes. Pilot's own made flight (sample::flight, 18 m, it lands
//   at 85 s) ends on the ground with no damage. The same file cut by one byte: the file size less one is the "of", and the bytes
//   not read are 1 or more. Cut at 45 % of its bytes it stops in the air, at about 18 m.
#[test]
fn a_made_ulog_whole_cut_by_a_byte_and_cut_in_the_air() {
    let whole = pilot::sample::flight(6.5, 18., false);
    let file = "Ends within <= 2 m of the ground\nDamaged bytes = 0\n";
    let judged = |bytes: &[u8]| {
        let flight = Flight::new(pilot::log::read_bytes(bytes, None).unwrap());
        let spec = ending::read(file).unwrap();
        (ending::run(&flight), ending::verdicts(&spec, &ending::run(&flight)))
    };
    let (_, v) = judged(&whole);
    assert_eq!((v[0].answer.word(), v[1].answer.word()), ("PASS", "PASS"), "{v:?}");
    near(v[1].value, 0.);

    let cut = &whole[..whole.len() - 1];
    let (s, v) = judged(cut);
    let (bytes, of) = s.unread.expect("the last message is not whole");
    assert_eq!(of, cut.len(), "the whole size is the file's size");
    assert!(bytes >= 1 && bytes < 100, "{bytes}");
    assert_eq!(v[1].answer.word(), "FAIL", "{v:?}");
    near(v[1].value, bytes as f64);
    assert!(v[1].found.contains(&format!("{bytes} of {of}")), "{}", v[1].found);

    let (_, v) = judged(&whole[..whole.len() * 45 / 100]);
    assert_eq!(v[0].answer.word(), "FAIL", "{v:?}");
    assert!(v[0].value.is_some_and(|x| x > 10. && x < 18.5), "{v:?}");
}

// Case M. Real PX4 logs of Kernel's drone. The limit is held against the height that is worked out here from the raw signal:
//   the last z, up positive, less the z a second or more before it left the ground. The engine's own number is not used.
#[test]
fn real_logs_end_at_the_height_of_their_own_signal() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kernel/sample-quad/made/flight-011.ulg", "kernel/sample-quad/made/flight-012.ulg"] {
        let bytes = std::fs::read(root.join(f)).unwrap();
        let log = pilot::log::read_bytes(&bytes, None).unwrap();
        let z = &log.signals["vehicle_local_position.z"];
        let spec = ending::read(NEAR).unwrap();
        let s = ending::run(&Flight::new(log.clone()));
        let h = s.height.as_ref().unwrap_or_else(|e| panic!("{f}: {e}"));
        let by_hand = -z.v.last().unwrap() + z.v[0];
        assert!((h.above - by_hand).abs() < 0.5, "{f}: {} against {by_hand}", h.above);
        let v = ending::verdicts(&spec, &s).remove(0);
        if by_hand.abs() <= 2. {
            assert_eq!(v.answer.word(), "PASS", "{f}: {v:?}");
        }
    }
}

// Case N. A file that cannot be read refuses all of it with its line; a limit is never lost, and nothing panics.
#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    for (text, says) in [
        ("", "no limit"),
        ("# only a note\nTested by: Ana\n", "no limit"),
        ("Ends within <= 2 m\nLongest gap <= 0\n", "line 2"),
        ("Ends within <= 2 km\n", "not a length"),
        ("Damaged bytes = 5\n", "none at all"),
        ("Damaged bytes <= 1.5\n", "whole number"),
        ("Dropped messages >= 3\n", "<="),
        ("Ends within <= 2 m\nEnds within <= 3 m\n", "twice"),
        ("Flight went well\n", "cannot read"),
        ("Ends within <= NaN m\n", "line 1"),
        ("Ends within <= é m of the ground\n", "line 1"),
        ("É\n", "cannot read"),
    ] {
        let e = ending::read(text).unwrap_err();
        assert!(e.contains(says), "{text:?} gave {e:?}");
    }
    let s = ending::read("Ends within <= 2 m above the ground # a note\nLongest gap: <= 500 ms\nDamaged = 0\nDropped <= 3 messages\n").unwrap();
    assert_eq!(s.limits.iter().map(|l| l.bound).collect::<Vec<_>>(), [2., 0.5, 0., 3.]);
}

// Case O. The page, the table, the json and the sheet agree, and the exit code tells FAIL from Not checked.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let flight = Flight::new(flown(None, 12., 0., true));
    let file = "Ends within <= 2 m of the ground\nLongest gap <= 1 s\nTested by: Ana Ruiz | 2026-12-20\n";
    let (_, s, r) = ending::make(&flight, b"x", "run.ulg", file, "ending.txt", "").unwrap();
    let w = pilot::plane::balance::words(&r, &ending::table(&r.verdicts));
    assert!(w.contains("FAIL") && w.contains("PASS"), "{w}");
    let j = ending::json(&s, &r);
    assert_eq!(j["checks"][0]["result"], "FAIL");
    assert_eq!(j["checks"][0]["value"], 12.);
    assert_eq!(j["exit"], 3);
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Checked by") && html.contains("Approved by") && html.contains("Height at the end"));
    assert!(book::book(&r).is_ok());
    let (.., ok) = ending::make(&Flight::new(flown(Some(25.), 12., 0., true)), b"x", "run.ulg", NEAR, "ending.txt", "").unwrap();
    assert_eq!(ok.exit_code(), 0);
    let mut open = flown(Some(25.), 12., 0., true);
    open.signals.remove("vehicle_local_position.z");
    open.signals.insert("battery_status.voltage_v".into(), every(300, |_| 16.));
    let (.., open) = ending::make(&Flight::new(open), b"x", "run.ulg", NEAR, "ending.txt", "").unwrap();
    assert_eq!(open.exit_code(), 5);
}

// Case P. Hostile logs: no signals at all, a height of NaN and of infinity, a dropout with no number for its time. No panic, and never a PASS.
#[test]
fn hostile_logs_are_refused_not_crashed_on() {
    let file = "Ends within <= 2 m\nLongest gap <= 1 s\nDamaged bytes = 0\nDropped messages <= 0\n";
    let spec = ending::read(file).unwrap();
    let mut bad = flown(Some(25.), 12., 0., true);
    bad.signals.get_mut("vehicle_local_position.z").unwrap().v.iter_mut().for_each(|v| *v = f64::NAN);
    let mut inf = flown(None, 12., 0., true);
    inf.signals.get_mut("vehicle_local_position.z").unwrap().v.iter_mut().for_each(|v| *v = f64::INFINITY);
    let mut huge = flown(None, 12., 0., true);
    huge.gaps.push(Gap { t: 1., seconds: Some(f64::NAN), count: u64::MAX });
    for l in [FlightLog::default(), bad, inf, huge] {
        let s = ending::run(&Flight::new(l));
        let v = ending::verdicts(&spec, &s);
        assert_eq!(v.len(), 4);
        assert_ne!(v[0].answer.word(), "PASS", "{:?}", v[0]);
    }
}

// Case Q1. A log that begins in the air and ends in the air at the height it began at has no takeoff in it: the first height is
//   not the ground, so "0 m above takeoff" is nothing. Not checked, never PASS. A log that does show its takeoff, and ends 12 m
//   up, still fails (case A), so a limit is still held where the ground is known.
#[test]
fn a_log_with_no_takeoff_in_it_is_not_checked_for_its_ending() {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("vehicle_land_detected.landed".into(), line(&[(100., 0.), (129.9, 0.)]));
    l.signals.insert("vehicle_local_position.z".into(), every(300, |_| -10.));
    let (_, a, _, _, found) = one(NEAR, l);
    assert_eq!(a.word(), "Not checked", "{a:?} {found}");
    assert!(a.why().contains("takeoff"), "{a:?}");
}
