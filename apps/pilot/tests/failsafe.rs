//! The failsafe response check: after a trigger in the log (radio lost, battery warning), is the vehicle in the mode the test card
//! asked for within the seconds it allows. Every answer below was worked out by hand first. The logs are made: no real failsafe
//! test log is in the tree, and the codes of ArduPilot's ERR are Pilot's reading, not opened from a standard.

use pilot::failsafe;
use pilot::flight::Flight;
use pilot::log::{FlightLog, Message, Series};
use quarter_report::{Answer, book, page};

/// A signal every 0.1 s for `n` samples, from 100 s: it gives the log its clock, which begins at 100.
fn every(n: usize, f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..n).map(|i| 100. + i as f64 * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t - 100.)).collect(), t }
}

fn line(p: &[(f64, f64)]) -> Series {
    Series { t: p.iter().map(|x| x.0).collect(), v: p.iter().map(|x| x.1).collect() }
}

/// A PX4 log of 30 s. `nav` is the flight mode: 2 Position, 4 Hold, 5 Return, 18 Land, 20 Precision land. Seconds are 100 more
/// than on the page: 108 is 8 s.
fn px4(nav: &[(f64, f64)]) -> FlightLog {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("battery_status.voltage_v".into(), every(300, |_| 16.));
    if !nav.is_empty() {
        l.signals.insert("vehicle_status.nav_state".into(), line(nav));
    }
    l
}

fn lost(l: &mut FlightLog, p: &[(f64, f64)]) {
    l.signals.insert("input_rc.rc_lost".into(), line(p));
}

fn say(l: &mut FlightLog, t: f64, text: &str) {
    l.messages.push(Message { t, level: 4, text: text.into() });
}

const LINK: &str = "Rule: Link loss | trigger = radio lost | mode = Return | within = 3 s\n";

/// (answer, seconds, margin, found) of each rule of a file, held against a log.
fn check(file: &str, l: FlightLog) -> Vec<(Answer, Option<f64>, Option<f64>, String)> {
    let spec = failsafe::read(file).unwrap();
    let s = failsafe::run(&Flight::new(l));
    failsafe::verdicts(&spec, &s).into_iter().map(|v| (v.answer.clone(), v.value, v.margin().map(|m| m.amount), v.found.clone())).collect()
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

// Case A. The radio is lost at 8 s, and the mode is Return from 10 s: 2 s taken. Within 3 s: PASS, margin +1. Within 1.5 s:
//   FAIL by 0.5 s, margin -0.5.
#[test]
fn the_seconds_taken_are_held_against_the_seconds_allowed() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (110., 5.)]);
        lost(&mut l, &[(100., 0.), (108., 1.)]);
        l
    };
    let v = check(LINK, mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 2.);
    near(v[0].2, 1.);
    let v = check("Rule: Link loss | trigger = radio lost | mode = Return | within = 1.5 s\n", mk());
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    near(v[0].2, -0.5);
    // On the limit it is held: 2 s within 2 s.
    let v = check("Rule: Link loss | trigger = radio lost | mode = Return | within = 2000 ms\n", mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].2, 0.);
}

// The flag comes every 0.1 s and is lost from the log between 4 s and 8 s: the radio may be lost since 4 s, and then Return
//   at 10 s took 6 s. With 3 s allowed nobody knows, with 7 s it holds, and 2 s seen against 1.5 s is a FAIL all the same.
#[test]
fn a_trigger_behind_a_hole_may_have_come_earlier() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (110., 5.)]);
        let flag: Vec<(f64, f64)> = (0..200_i32).filter(|i| !(41..80).contains(i)).map(|i| (100. + f64::from(i) * 0.1, if i < 80 { 0. } else { 1. })).collect();
        lost(&mut l, &flag);
        l
    };
    for (within, word) in [("3 s", "Not checked"), ("7 s", "PASS"), ("1.5 s", "FAIL")] {
        let v = check(&format!("Rule: Link loss | trigger = radio lost | mode = Return | within = {within}\n"), mk());
        assert_eq!(v[0].0.word(), word, "{within}: {v:?}");
    }
}

// Case B. The radio is lost and the mode never changes: a FAIL, not Not checked. The words say where it stayed.
#[test]
fn a_mode_that_never_changes_fails() {
    let mut l = px4(&[(100., 2.)]);
    lost(&mut l, &[(100., 0.), (108., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    assert_eq!(v[0].1, None);
    assert!(v[0].3.contains("stayed in Position"), "{}", v[0].3);
}

// Case C. It went to Hold and not to Return: FAIL, and the words list the modes of the log, in case the name was written
//   differently.
#[test]
fn another_mode_is_a_fail_with_the_names_found() {
    let mut l = px4(&[(100., 2.), (110., 4.)]);
    lost(&mut l, &[(100., 0.), (108., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    assert!(v[0].3.contains("Position, Hold"), "{}", v[0].3);
}

// Case D. No trigger in the log: Not checked, even though the mode did change to Return. The test may not have been flown.
#[test]
fn no_trigger_is_not_checked_and_never_a_pass() {
    let mut l = px4(&[(100., 2.), (110., 5.)]);
    lost(&mut l, &[(100., 0.), (108., 0.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "Not checked", "{v:?}");
    assert!(v[0].0.why().contains("radio lost"), "{:?}", v[0].0);
    assert_eq!(v[0].2, None);
}

// Case E. The vehicle was in Return already when the radio was lost: it cannot be told that the failsafe did it. Not checked.
#[test]
fn a_vehicle_already_in_the_mode_is_not_judged() {
    let mut l = px4(&[(100., 5.)]);
    lost(&mut l, &[(100., 0.), (108., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "Not checked", "{v:?}");
    assert!(v[0].0.why().contains("already"), "{:?}", v[0].0);
}

// Case F. A message about the battery at 20 s and Land from 26 s: 6 s. Within 10 s: PASS, margin +4. Within 5 s: FAIL, -1.
#[test]
fn a_battery_warning_must_lead_to_land() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (126., 18.)]);
        say(&mut l, 120., "Low battery, returning");
        l
    };
    let v = check("Rule: Low battery | trigger = battery warning | mode = Land | within = 10 s\n", mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 6.);
    near(v[0].2, 4.);
    let v = check("Rule: Low battery | trigger = battery warning | mode = Land | within = 5 s\n", mk());
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    near(v[0].2, -1.);
}

// Case G. The log has no modes at all: Not checked, with the reason.
#[test]
fn a_log_without_modes_is_not_checked() {
    let mut l = px4(&[]);
    lost(&mut l, &[(100., 0.), (108., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "Not checked", "{v:?}");
    assert!(v[0].0.why().contains("no flight modes"), "{:?}", v[0].0);
}

// Case H. An ArduPilot copter. ERR subsystem 5 code 1 (radio failsafe) at 12 s, mode 5 (Loiter) to 6 (RTL) at 13.5 s: 1.5 s.
//   "Return or RTL" holds it (margin +1.5). "Return" alone is a FAIL, and the words say that the log's modes are Loiter, RTL.
#[test]
fn an_ardupilot_log_is_matched_with_its_own_names() {
    let mk = || {
        let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
        l.signals.insert("battery_status.voltage_v".into(), every(300, |_| 16.));
        l.signals.insert("ERR.Subsys".into(), line(&[(112., 5.)]));
        l.signals.insert("ERR.ECode".into(), line(&[(112., 1.)]));
        l.signals.insert("MODE.ModeNum".into(), line(&[(100., 5.), (113.5, 6.)]));
        l
    };
    let v = check("Rule: Radio | trigger = radio lost | mode = Return or RTL | within = 3 s\n", mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 1.5);
    near(v[0].2, 1.5);
    let v = check("Rule: Radio | trigger = radio lost | mode = Return | within = 3 s\n", mk());
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    assert!(v[0].3.contains("Loiter, RTL"), "{}", v[0].3);
}

// Case I. Land is not Precision land: the mode is matched as a whole name, so a different mode never passes for the asked one.
#[test]
fn a_part_of_a_name_is_not_the_name() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (110., 20.)]);
        lost(&mut l, &[(100., 0.), (108., 1.)]);
        l
    };
    let v = check("Rule: A | trigger = radio lost | mode = Land | within = 3 s\n", mk());
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    assert!(v[0].3.contains("Precision land"), "{}", v[0].3);
    let v = check("Rule: A | trigger = radio lost | mode = precision LAND | within = 3 s\n", mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 2.);
}

// Case J. A message of the vehicle can be the trigger, in any case: Geofence at 20 s, Return from 22 s. A flag of the vehicle can
//   be: failsafe on at 15 s, Hold from 16 s, 1 s. Two losses of the radio: the first one is judged, and the words say of how many.
#[test]
fn messages_flags_and_the_first_of_several() {
    let mut l = px4(&[(100., 2.), (122., 5.)]);
    say(&mut l, 120., "Geofence breach");
    let v = check("Rule: Fence | trigger = message: GEOFENCE | mode = Return | within = 3 s\n", l);
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 2.);

    let mut l = px4(&[(100., 2.), (116., 4.)]);
    l.signals.insert("vehicle_status.failsafe".into(), line(&[(100., 0.), (115., 1.)]));
    let v = check("Rule: Any | trigger = any failsafe | mode = Hold | within = 3 s\n", l);
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 1.);

    let mut l = px4(&[(100., 2.), (110., 5.)]);
    lost(&mut l, &[(100., 0.), (108., 1.), (109., 0.), (112., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    assert!(v[0].3.contains("first of 2"), "{}", v[0].3);
}

// Case K. A file that cannot be read refuses all of it with its line. Nothing panics.
#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    for (text, says) in [
        ("", "no rule"),
        ("# a note\nTested by: Ana\n", "no rule"),
        ("Rule: A | trigger = link loss | mode = Return | within = 3 s\n", "radio lost or ground station lost"),
        ("Rule: A | trigger = radio lost | mode = Return\n", "a Rule is written as"),
        ("Rule: A | trigger = radio lost | mode = Return | within = 3 s | extra\n", "a Rule is written as"),
        ("Rule: A | trigger = radio lost | mode = Return | within = 3\n", "needs a unit"),
        ("Rule: A | trigger = radio lost | mode = Return | within = 0 s\n", "more than 0"),
        ("Rule: A | trigger = radio lost | mode = Return | within = NaN s\n", "line 1"),
        ("Rule: A | trigger = radio lost | mode = Return | colour = red\n", "not trigger, mode or within"),
        ("Rule: A | trigger = radio lost | trigger = radio lost | within = 3 s\n", "twice"),
        ("Rule: A | trigger = radio lost | mode = | within = 3 s\n", "nothing after"),
        ("Rule: A | trigger = radio lost | mode = Return | within = 3 s\nRule: a | trigger = radio lost | mode = Land | within = 3 s\n", "twice"),
        ("Rule: A | trigger = message: | mode = Return | within = 3 s\n", "needs some words"),
        ("The vehicle must return\n", "cannot read"),
        ("Rule: É | trigger = é | mode = ü | within = 3 s\n", "line 1"),
    ] {
        let e = failsafe::read(text).unwrap_err();
        assert!(e.contains(says), "{text:?} gave {e:?}");
    }
    let s = failsafe::read("Rule: A | trigger = Radio Lost | mode = return/RTL | within = 500 ms # a note\nRule: B | trigger = battery warning | mode = Guided, no GPS or Land | within = 1 s\n").unwrap();
    assert_eq!(s.rules[0].modes, ["return", "RTL"]);
    assert_eq!(s.rules[0].within, 0.5);
    assert_eq!(s.rules[1].modes, ["Guided, no GPS", "Land"]);
}

// Case L. The page, the table, the words, the json and the sheet are the same answers; the exit code tells FAIL from Not checked.
//   The page has the mode timeline and the three names to sign.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (110., 5.)]);
        lost(&mut l, &[(100., 0.), (108., 1.)]);
        l
    };
    let file = "Rule: Link loss | trigger = radio lost | mode = Return | within = 1 s\nRule: Battery | trigger = battery warning | mode = Land | within = 5 s\nTested by: Ana Ruiz | 2026-12-20\n";
    let flight = Flight::new(mk());
    let (_, s, r) = failsafe::make(&flight, b"x", "run.ulg", file, "failsafe.txt", "").unwrap();
    let w = failsafe::words(&r, &s);
    assert!(w.contains("FAIL") && w.contains("Not checked") && w.contains("Flight modes") && w.contains("Return") && w.contains("Radio lost"), "{w}");
    let j = failsafe::json(&s, &r);
    assert_eq!(j["checks"][0]["result"], "FAIL");
    assert_eq!(j["checks"][0]["seconds"], 2.);
    assert_eq!(j["checks"][1]["result"], "Not checked");
    assert_eq!(j["exit"], 3, "a FAIL ends 3 before a Not checked 5");
    assert_eq!(j["modes"].as_array().unwrap().len(), 2);
    assert_eq!(j["triggers"][0]["t"], 8.);
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Checked by") && html.contains("Approved by") && html.contains("Flight modes") && html.contains("Triggers found"));
    assert!(book::book(&r).is_ok());
    let (.., ok) = failsafe::make(&flight, b"x", "run.ulg", LINK, "failsafe.txt", "").unwrap();
    assert_eq!(ok.exit_code(), 0);
    let (.., open) = failsafe::make(&flight, b"x", "run.ulg", "Rule: B | trigger = battery warning | mode = Land | within = 5 s\n", "failsafe.txt", "").unwrap();
    assert_eq!(open.exit_code(), 5);
}

// Case M. Hostile logs: no signals, a flag that is not a number, a mode that is not a number, a time that is not a number.
//   No panic, and no PASS from what is not there.
#[test]
fn hostile_logs_are_not_crashed_on_and_never_pass() {
    let mut nan_flag = px4(&[(100., 2.), (110., 5.)]);
    lost(&mut nan_flag, &[(100., 0.), (108., f64::NAN), (109., f64::NAN)]);
    let mut nan_mode = px4(&[(100., f64::NAN), (110., f64::INFINITY)]);
    lost(&mut nan_mode, &[(100., 0.), (108., 1.)]);
    let mut nan_time = px4(&[(100., 2.), (110., 5.)]);
    lost(&mut nan_time, &[(100., 0.), (f64::NAN, 1.)]);
    for l in [FlightLog::default(), nan_flag, nan_mode, nan_time] {
        let v = check(LINK, l);
        assert_ne!(v[0].0.word(), "PASS", "{v:?}");
    }
}

// Case Q2. Radio lost at 8 s and Return at 10 s (2 s, held), back to Position at 15 s, radio lost again at 25 s and nothing
//   after it: the second trigger got no response, so the rule FAILS. It must not read PASS because the first was answered.
#[test]
fn a_later_trigger_with_no_response_fails_the_rule() {
    let mut l = px4(&[(100., 2.), (110., 5.), (115., 2.)]);
    lost(&mut l, &[(100., 0.), (108., 1.), (112., 0.), (125., 1.)]);
    let v = check(LINK, l);
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    assert!(v[0].3.contains("second of 2"), "{}", v[0].3);
}

// Case Q3. Both triggers answered, at 2 s and at 4 s: the slower one is judged. Within 3 s it FAILS by 1 s; within 5 s it
//   PASSes with 1 s to spare.
#[test]
fn the_slowest_of_the_triggers_is_the_one_judged() {
    let mk = || {
        let mut l = px4(&[(100., 2.), (110., 5.), (115., 2.), (129., 5.)]);
        lost(&mut l, &[(100., 0.), (108., 1.), (112., 0.), (125., 1.)]);
        l
    };
    let v = check(LINK, mk());
    assert_eq!(v[0].0.word(), "FAIL", "{v:?}");
    near(v[0].1, 4.);
    let v = check("Rule: Link loss | trigger = radio lost | mode = Return | within = 5 s\n", mk());
    assert_eq!(v[0].0.word(), "PASS", "{v:?}");
    near(v[0].1, 4.);
}
