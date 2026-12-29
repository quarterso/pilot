//! "Since the last good flight": which flight is the last good one, and what is different between it and the one that failed.
//! Days are built by hand here (a flight is a `File` and its answers), so that every edge has its own test. The test day that
//! Pilot writes is read at the end, from disk, through the same door as the window.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pilot::day::{Answer, Day, File, Verdict, day, limits};
use pilot::log::{Cut, FlightLog, Series, Setting};
use pilot::since::{self, Start, since};

fn utc(day: u32, hour: u32, minute: u32) -> f64 {
    chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(hour, minute, 0).unwrap().and_utc().timestamp() as f64
}

fn params(p: &[(&str, f64)]) -> BTreeMap<String, f64> {
    p.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

/// A flight of aircraft "a" with the firmware 1.14.3 and three settings, that began at `start`.
fn flight(name: &str, start: Option<f64>) -> File {
    File {
        path: name.into(),
        name: name.into(),
        sha256: format!("sha-{name}"),
        software: "PX4 1.14.3".into(),
        build: Some("0123456789abcdef".into()),
        hardware: "Pixhawk 6X".into(),
        aircraft: Some("uuid-aircraft-a".into()),
        utc: start,
        params: params(&[("BAT1_N_CELLS", 4.), ("MC_PITCH_P", 6.5), ("MC_ROLL_P", 6.5)]),
        whole: BTreeSet::from(["BAT1_N_CELLS".to_string()]),
        ..File::default()
    }
}

const HELD: Option<Answer> = Some(Answer::Held);
const CROSSED: Option<Answer> = Some(Answer::Crossed);

fn open(why: &str) -> Option<Answer> {
    Some(Answer::NotChecked(why.into()))
}

/// The three limits of every day here: altitude, roll and battery. `answers[i][k]` is the answer of flight i to limit k, or
/// None when that limit was not held against that flight.
fn made(files: Vec<File>, answers: &[[Option<Answer>; 3]]) -> Day {
    let mut d = Day::default();
    d.files = files;
    d.limits = limits("Altitude max <= 20 m\nRoll -15..15 deg\nBattery voltage >= 14 V\n").unwrap().0;
    assert_eq!(d.limits.all.len(), 3);
    for (i, a) in answers.iter().enumerate() {
        for (k, x) in a.iter().enumerate() {
            if let Some(x) = x {
                d.verdicts.push(Verdict { limit: k, file: Some(i), channel: None, value: Some(10. + k as f64), at: None, answer: x.clone(), crossings: vec![] });
            }
        }
    }
    d
}

const GOOD: [Option<Answer>; 3] = [HELD, HELD, HELD];
const BAD: [Option<Answer>; 3] = [HELD, CROSSED, HELD];

fn text(s: &since::Since) -> String {
    format!("{s:?}")
}

#[test]
fn the_last_good_flight_is_found_and_the_sentence_says_what_is_different() {
    let mut now = flight("flight-012.ulg", Some(utc(14, 9, 0)));
    now.software = "PX4 1.15.0".into();
    now.params.insert("MC_ROLL_P".into(), 8.);
    now.params.insert("MC_PITCH_P".into(), 8.);
    let d = made(vec![flight("flight-009.ulg", Some(utc(10, 9, 0))), flight("flight-011.ulg", Some(utc(12, 9, 0))), now], &[GOOD, GOOD, BAD]);
    let s = since(&d, 2);
    assert_eq!(s.good, Some(1), "{s:#?}");
    assert_eq!(s.sentence, "flight-011.ulg passed all 3 limits, 2 days before. 2 settings and the firmware are different.");
    assert_eq!(s.firmware, Some(("PX4 1.14.3".to_string(), "PX4 1.15.0".to_string())));
    assert_eq!(s.hardware, None);
    let names: Vec<&str> = s.settings.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["MC_PITCH_P", "MC_ROLL_P"]);
    assert_eq!((s.settings[1].was, s.settings[1].now), (Some(6.5), Some(8.)));
    assert_eq!((s.settings[1].was_text().as_str(), s.settings[1].now_text().as_str()), ("6.5", "8"));
    // The limits of this flight beside each other.
    assert_eq!(s.limits.len(), 3);
    assert_eq!((s.limits[1].was_answer.as_str(), s.limits[1].now_answer.as_str()), (Answer::Held.word(), Answer::Crossed.word()));
    assert_eq!(s.limits[1].limit, pilot::day_out::limit(&d, 1));
    assert!(!s.itself_good);
    assert!(s.same.is_none());
}

#[test]
fn of_two_good_flights_the_later_one_in_time_is_taken_not_the_later_in_the_list() {
    let d = made(vec![flight("b.ulg", Some(utc(12, 9, 0))), flight("a.ulg", Some(utc(10, 9, 0))), flight("c.ulg", Some(utc(14, 9, 0)))], &[GOOD, GOOD, BAD]);
    let s = since(&d, 2);
    assert_eq!(s.good, Some(0), "{s:#?}");
    assert!(s.sentence.starts_with("b.ulg passed all 3 limits, 2 days before."), "{}", s.sentence);
}

#[test]
fn a_flight_with_something_not_checked_is_not_a_good_flight() {
    let d = made(vec![flight("old.ulg", Some(utc(10, 9, 0))), flight("nearly.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, [HELD, open("The log has no such signal."), HELD], BAD]);
    let s = since(&d, 2);
    assert_eq!(s.good, Some(0), "the later flight had one limit not checked: {s:#?}");
    // Without an older good one, the nearly good flight is named, with its reason.
    let d = made(vec![flight("nearly.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[[HELD, open("The log has no such signal."), HELD], BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, None);
    assert!(s.sentence.starts_with("No good flight before now.ulg was found."), "{}", s.sentence);
    let line = s.not_compared.iter().find(|l| l.contains("nearly.ulg")).unwrap_or_else(|| panic!("{s:#?}"));
    assert!(line.contains("Not checked") && line.contains("The log has no such signal"), "{line}");
    assert!(s.limits.is_empty() && s.settings.is_empty() && s.firmware.is_none());
}

#[test]
fn flights_of_another_aircraft_are_left_out_and_counted_and_the_id_is_never_shown() {
    let mut x = flight("x.ulg", Some(utc(13, 9, 0)));
    let mut y = flight("y.ulg", Some(utc(12, 9, 0)));
    (x.aircraft, y.aircraft) = (Some("uuid-aircraft-b".into()), Some("uuid-aircraft-b".into()));
    let d = made(vec![x, y, flight("g.ulg", Some(utc(10, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, GOOD, GOOD, BAD]);
    let s = since(&d, 3);
    assert_eq!(s.good, Some(2), "{s:#?}");
    assert!(s.not_compared.iter().any(|l| l.contains("2 flights of another aircraft were not used")), "{:#?}", s.not_compared);
    let all = format!("{} {}", text(&s), since::words(&s));
    assert!(!all.contains("uuid-aircraft"), "the id of an aircraft is never printed");
    // One flight of another aircraft says it in the singular.
    let mut y = flight("y.ulg", Some(utc(12, 9, 0)));
    y.aircraft = Some("uuid-aircraft-b".into());
    let s = since(&made(vec![y, flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, BAD]), 1);
    assert!(s.not_compared.iter().any(|l| l.contains("1 flight of another aircraft was not used")), "{:#?}", s.not_compared);
}

#[test]
fn when_a_log_does_not_say_which_aircraft_it_is_the_page_says_so() {
    let mut g = flight("g.ulg", Some(utc(12, 9, 0)));
    g.aircraft = None;
    let s = since(&made(vec![g, flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, BAD]), 1);
    assert_eq!(s.good, Some(0), "one log without an id is still used");
    assert!(s.not_compared.iter().any(|l| l.contains("do not say whether") && l.contains("g.ulg") && l.contains("same aircraft")), "{:#?}", s.not_compared);
    // The same when neither has one (ArduPilot logs have none).
    let (mut g, mut n) = (flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0))));
    (g.aircraft, n.aircraft) = (None, None);
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    assert!(s.not_compared.iter().any(|l| l.contains("do not say whether")), "{:#?}", s.not_compared);
    // Both have the same id: nothing to say.
    let s = since(&made(vec![flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, BAD]), 1);
    assert!(!s.not_compared.iter().any(|l| l.contains("aircraft")), "{:#?}", s.not_compared);
}

#[test]
fn when_the_order_is_not_known_the_flight_is_not_used_and_it_is_said() {
    // No GPS time, and no date in the name.
    let d = made(vec![flight("old.ulg", Some(utc(10, 9, 0))), flight("flight-007.ulg", None), flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, GOOD, BAD]);
    let s = since(&d, 2);
    assert_eq!(s.good, Some(0), "the flight with no time is not guessed to be the latest: {s:#?}");
    assert!(s.not_compared.iter().any(|l| l.contains("flight-007.ulg") && l.contains("which flew first")), "{:#?}", s.not_compared);
    // The failed flight itself has no time: nothing is used.
    let d = made(vec![flight("old.ulg", Some(utc(10, 9, 0))), flight("now.ulg", None)], &[GOOD, BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, None);
    assert!(s.not_compared.iter().any(|l| l.contains("old.ulg") && l.contains("which flew first")), "{:#?}", s.not_compared);
}

#[test]
fn a_date_and_time_in_the_name_orders_flights_and_a_date_alone_orders_only_different_days() {
    let at = |d, h, m| Start::Named { at: utc(d, h, m), time: true };
    assert_eq!(since::name_start("flight_2026-12-12_09-30-00.ulg"), Some(at(12, 9, 30)));
    assert_eq!(since::name_start("2026-12-12/09_30_00.ulg"), Some(at(12, 9, 30)));
    assert_eq!(since::name_start("log_20261212_093000.ulg"), Some(at(12, 9, 30)));
    assert_eq!(since::name_start("run-20261212093000.bin"), Some(at(12, 9, 30)));
    assert_eq!(since::name_start("report-2026-12-12.ulg"), Some(Start::Named { at: utc(12, 0, 0), time: false }));
    for no in ["flight-011.ulg", "2026-13-45_10-00-00.ulg", "1999-01-01_10-00-00.ulg", "1970-01-01.ulg", "log_12_3_2026.ulg", "a1b2c3.ulg"] {
        assert_eq!(since::name_start(no), None, "{no}");
    }
    let day_only = |d| Start::Named { at: utc(d, 0, 0), time: false };
    assert_eq!(since::before(day_only(10), day_only(12)), Some(true));
    assert_eq!(since::before(day_only(12), day_only(10)), Some(false));
    assert_eq!(since::before(day_only(12), day_only(12)), None, "two flights of one day");
    assert_eq!(since::before(day_only(12), at(12, 9, 0)), None, "a date alone against a time of the same day");
    assert_eq!(since::before(at(12, 8, 0), at(12, 9, 0)), Some(true));
    assert_eq!(since::before(Start::Utc(utc(12, 8, 0)), at(12, 9, 0)), None, "a GPS time and a time from a name are not on one clock");
    // In a day, through the names.
    let d = made(vec![flight("2026-12-10-a.ulg", None), flight("2026-12-12-b.ulg", None)], &[GOOD, BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, Some(0), "{s:#?}");
    assert!(s.sentence.starts_with("2026-12-10-a.ulg passed all 3 limits, 2 days before."), "{}", s.sentence);
    let d = made(vec![flight("2026-12-12-a.ulg", None), flight("2026-12-12-b.ulg", None)], &[GOOD, BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, None, "two flights of one day with a date alone have no order");
    assert!(s.not_compared.iter().any(|l| l.contains("2026-12-12-a.ulg") && l.contains("which flew first")), "{:#?}", s.not_compared);
    let d = made(vec![flight("2026-12-12_08-00-00.ulg", None), flight("2026-12-12_10-00-00.ulg", None)], &[GOOD, BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, Some(0), "{s:#?}");
    assert!(s.sentence.starts_with("2026-12-12_08-00-00.ulg passed all 3 limits, 2 hours before."), "{}", s.sentence);
    // The GPS time wins over the name.
    let d = made(vec![flight("2026-12-14_08-00-00.ulg", Some(utc(10, 9, 0))), flight("2026-12-14_10-00-00.ulg", Some(utc(12, 9, 0)))], &[GOOD, BAD]);
    assert!(since(&d, 1).sentence.contains("2 days before"));
}

#[test]
fn a_setting_in_one_log_only_is_not_in_that_log_and_is_not_a_change_to_zero() {
    let mut g = flight("g.ulg", Some(utc(12, 9, 0)));
    g.params.insert("ONLY_THEN".into(), 1.);
    let mut n = flight("now.ulg", Some(utc(14, 9, 0)));
    n.params.insert("ONLY_NOW".into(), 0.);
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    // They are in their own group, and not among the settings that differ.
    assert!(s.settings.is_empty(), "{s:#?}");
    let then = s.only_in_one.iter().find(|c| c.name == "ONLY_THEN").unwrap();
    assert_eq!((then.was_text().as_str(), then.now_text().as_str()), ("1", "not in that log"));
    let now = s.only_in_one.iter().find(|c| c.name == "ONLY_NOW").unwrap();
    assert_eq!((now.was_text().as_str(), now.now_text().as_str()), ("not in that log", "0"));
    assert!(s.sentence.contains("2 settings are in one log only"), "{}", s.sentence);
}

#[test]
fn settings_are_compared_as_the_vehicle_keeps_them() {
    let (mut g, mut n) = (flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0))));
    // 0.15 and its single-float form are one setting. A whole number that differs by one is a change, however large.
    g.params.insert("MC_ROLL_P".into(), 0.15);
    n.params.insert("MC_ROLL_P".into(), f64::from(0.15f32));
    g.params.insert("BAT1_N_CELLS".into(), 100_000_000.);
    n.params.insert("BAT1_N_CELLS".into(), 100_000_001.);
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    let names: Vec<&str> = s.settings.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["BAT1_N_CELLS"], "{s:#?}");
}

#[test]
fn a_log_without_settings_is_not_checked_and_never_has_no_settings_changed() {
    let mut n = flight("now.ulg", Some(utc(14, 9, 0)));
    n.params.clear();
    let s = since(&made(vec![flight("g.ulg", Some(utc(12, 9, 0))), n], &[GOOD, BAD]), 1);
    assert_eq!(s.good, Some(0));
    assert!(s.settings.is_empty() && s.same.is_none());
    assert!(s.not_compared.iter().any(|l| l.contains("now.ulg") && l.contains("holds no settings")), "{:#?}", s.not_compared);
    let all = since::words(&s).to_lowercase() + &s.sentence.to_lowercase();
    assert!(!all.contains("nothing is different") && !all.contains("no settings changed") && !all.contains("same settings"), "{all}");
    assert!(s.sentence.contains("could not be compared"), "{}", s.sentence);
}

#[test]
fn what_the_vehicle_counts_itself_is_listed_apart() {
    let (mut g, mut n) = (flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0))));
    for (name, was, now) in [("LND_FLIGHT_T_HI", 0., 0.), ("LND_FLIGHT_T_LO", 1000., 5000.), ("COM_FLIGHT_UUID", 11., 12.), ("STAT_FLTTIME", 100., 400.), ("MC_ROLL_P", 6.5, 7.)] {
        g.params.insert(name.into(), was);
        n.params.insert(name.into(), now);
    }
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    assert_eq!(s.settings.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["MC_ROLL_P"]);
    assert_eq!(s.counted.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["COM_FLIGHT_UUID", "LND_FLIGHT_T_LO", "STAT_FLTTIME"]);
    assert!(s.sentence.contains("1 setting") && !s.sentence.contains("4 settings"), "{}", s.sentence);
    assert!(s.same.is_none());
}

#[test]
fn a_cut_log_may_have_settings_missing_and_nothing_is_then_the_same() {
    let mut n = flight("now.ulg", Some(utc(14, 9, 0)));
    n.cut = Some(Cut { why: "the file ends in the middle of its last message".into(), ..Cut::default() });
    let s = since(&made(vec![flight("g.ulg", Some(utc(12, 9, 0))), n], &[GOOD, BAD]), 1);
    assert!(s.same.is_none(), "{s:#?}");
    let why = s.incomplete.clone().unwrap_or_else(|| panic!("{s:#?}"));
    assert!(why.contains("now.ulg") && why.contains("may not be complete"), "{why}");
    assert!(!s.sentence.contains("Nothing is different"), "{}", s.sentence);
    assert!(s.sentence.contains("may not be complete"), "{}", s.sentence);
    // A part of the good flight that was not read is the same.
    let mut g = flight("g.ulg", Some(utc(12, 9, 0)));
    g.skipped = vec!["vehicle_gps_position: unsupported".into()];
    let s = since(&made(vec![g, flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, BAD]), 1);
    assert_eq!(s.good, None, "a log with a part that was not read is no good flight");
}

#[test]
fn nothing_is_different_is_said_only_with_everything_there_and_with_counts() {
    let many = |n: &str, start| {
        let mut f = flight(n, Some(start));
        f.params = (0..812).map(|i| (format!("P_{i}"), f64::from(i) * 0.1)).collect();
        f
    };
    let (g, mut n) = (many("g.ulg", utc(12, 9, 0)), many("now.ulg", utc(14, 9, 0)));
    // A value that went through a single float is the same value.
    n.params.insert("P_3".into(), f64::from((0.3f64) as f32));
    let s = since(&made(vec![g.clone(), n.clone()], &[GOOD, BAD]), 1);
    assert_eq!(s.same.as_deref(), Some("All 812 settings are the same."), "{s:#?}");
    assert!(s.sentence.contains("Nothing is different"), "{}", s.sentence);
    assert!(s.settings.is_empty() && s.counted.is_empty() && s.firmware.is_none());
    // The same, but the firmware of one log is not in it: that is not "nothing is different".
    n.software = "PX4".into();
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    assert!(s.same.is_none(), "{s:#?}");
    assert!(!s.sentence.contains("Nothing is different"), "{}", s.sentence);
    assert!(s.not_compared.iter().any(|l| l.contains("firmware") && l.contains("now.ulg")), "{:#?}", s.not_compared);
}

#[test]
fn a_gps_time_that_cannot_be_true_is_no_time() {
    let log = |utc_us: [f64; 3], fix: [f64; 3]| {
        let t = vec![5., 6., 7.];
        let mut l = FlightLog { stack: "PX4", began: Some(5.), ..FlightLog::default() };
        l.signals.insert("vehicle_gps_position.time_utc_usec".into(), Series { t: t.clone(), v: utc_us.to_vec() });
        l.signals.insert("vehicle_gps_position.fix_type".into(), Series { t, v: fix.to_vec() });
        l
    };
    let good = utc(12, 9, 0);
    // The first sample with a fix is the second one (6.0 s), a second after the log began.
    let l = log([0., good * 1e6, (good + 1.) * 1e6], [0., 3., 3.]);
    let got = since::log_start_utc(&l).unwrap();
    assert!((got - (good - 1.)).abs() < 1e-3, "{got} against {}", good - 1.);
    // A time written before the fix is not used: with no fix at all there is no time.
    assert_eq!(since::log_start_utc(&log([good * 1e6; 3], [0., 1., 2.])), None);
    // 1970 (a receiver that does not know the date), and a time before 2010 are no dates.
    assert_eq!(since::log_start_utc(&log([5e6, 6e6, 7e6], [3., 3., 3.])), None);
    assert_eq!(since::log_start_utc(&log([1.1e15; 3], [3., 3., 3.])), None, "before 2010");
    // And a flight with such a time takes its time from the name, or has none.
    let mut f = flight("2026-12-10_09-00-00.ulg", None);
    f.utc = since::log_start_utc(&log([5e6; 3], [3.; 3]));
    assert_eq!(f.utc, None);
    assert!(matches!(since::start_of(&f), Some(Start::Named { time: true, .. })));
}

#[test]
fn an_ardupilot_gps_week_and_millisecond_become_utc_with_the_leap_seconds_taken_off() {
    let wanted = utc(12, 9, 0);
    let gps = wanted + since::GPS_MINUS_UTC_S - since::GPS_EPOCH_UNIX_S;
    let week = (gps / 604_800.).floor();
    let ms = (gps - week * 604_800.) * 1e3;
    // Worked by hand (and with Python's datetime): 2026-12-12 09:00:00 UTC is 1797066000 s after 1970. Plus 18 s of leap seconds,
    // minus the 315964800 s from 1970 to 1980-01-06 gives 1481101218 s of GPS time: 2448 weeks and 550818 s into week 2448.
    assert_eq!((week, ms), (2_448., 550_818_000.), "the hand figure");
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    let t = vec![10., 11., 12.];
    l.signals.insert("GPS.Status".into(), Series { t: t.clone(), v: vec![1., 3., 3.] });
    l.signals.insert("GPS.GWk".into(), Series { t: t.clone(), v: vec![0., week, week] });
    l.signals.insert("GPS.GMS".into(), Series { t: t.clone(), v: vec![0., ms, ms + 1000.] });
    l.signals.insert("ATT.Roll".into(), Series { t: vec![9.5, 12.], v: vec![0., 0.] });
    // The log began with its first record, at 9.5 s: the fix came 1.5 s later.
    let got = since::log_start_utc(&l).unwrap();
    assert!((got - (wanted - 1.5)).abs() < 1e-3, "{got} against {}", wanted - 1.5);
    // Week 0 is no date.
    l.signals.insert("GPS.GWk".into(), Series { t, v: vec![0., 0., 0.] });
    assert_eq!(since::log_start_utc(&l), None);
}

#[test]
fn with_no_good_flight_every_flight_gets_its_own_reason() {
    let mut refused = flight("broken.ulg", Some(utc(8, 9, 0)));
    refused.refused = Some("it is empty".into());
    let mut copy = flight("copy.ulg", Some(utc(9, 9, 0)));
    copy.sha256 = "sha-failed-before".into();
    let mut first = flight("failed-before.ulg", Some(utc(9, 9, 0)));
    first.sha256 = "sha-failed-before".into();
    let d = made(
        vec![refused, first, copy, flight("nearly.ulg", Some(utc(10, 9, 0))), flight("empty.ulg", Some(utc(11, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))],
        &[[None, None, None], BAD, BAD, [HELD, open("Roll: a gap in the log."), HELD], [None, None, None], BAD],
    );
    let s = since(&d, 5);
    assert_eq!(s.good, None);
    let line = |name: &str| s.not_compared.iter().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("{name}: {:#?}", s.not_compared)).clone();
    assert!(line("broken.ulg").contains("could not be read"), "{}", line("broken.ulg"));
    assert!(line("failed-before.ulg").contains("failed"), "{}", line("failed-before.ulg"));
    assert!(line("copy.ulg").contains("same file as failed-before.ulg"), "{}", line("copy.ulg"));
    assert!(line("nearly.ulg").contains("Not checked") && line("nearly.ulg").contains("Roll: a gap in the log."), "{}", line("nearly.ulg"));
    assert!(line("empty.ulg").contains("no limit was checked on it"), "{}", line("empty.ulg"));
    assert!(s.sentence.starts_with("No good flight before now.ulg was found."), "{}", s.sentence);
    // A flight after this one is no reason: it is not before.
    assert!(!s.not_compared.iter().any(|l| l.starts_with("now.ulg")));
}

#[test]
fn a_flight_that_is_good_itself_has_nothing_to_explain_and_still_compares() {
    let mut n = flight("now.ulg", Some(utc(14, 9, 0)));
    n.params.insert("MC_ROLL_P".into(), 7.);
    let s = since(&made(vec![flight("g.ulg", Some(utc(12, 9, 0))), n], &[GOOD, GOOD]), 1);
    assert!(s.itself_good);
    assert!(s.sentence.contains("now.ulg passed all 3 limits, so there is nothing to explain."), "{}", s.sentence);
    assert_eq!(s.good, Some(0));
    assert!(s.sentence.contains("g.ulg passed all 3 limits, 2 days before"), "{}", s.sentence);
    assert_eq!(s.settings.len(), 1);
    assert_eq!(s.limits.len(), 3);
    // With no flight before it, it says so.
    let s = since(&made(vec![flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD]), 0);
    assert!(s.itself_good && s.good.is_none());
    assert!(s.sentence.contains("nothing to explain") && s.sentence.contains("No earlier good flight"), "{}", s.sentence);
}

#[test]
fn a_limit_that_the_good_flight_never_had_is_named() {
    // Limit 2 (battery) was held against this flight only, as when it is written for one log ("a*.csv: ...").
    let d = made(vec![flight("old.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[[HELD, HELD, None], BAD]);
    let s = since(&d, 1);
    assert_eq!(s.good, Some(0), "{s:#?}");
    let line = s.not_compared.iter().find(|l| l.contains("never")).unwrap_or_else(|| panic!("{:#?}", s.not_compared));
    assert!(line.contains("old.ulg") && line.contains(&pilot::day_out::limit(&d, 2)), "{line}");
    let row = &s.limits[2];
    assert_eq!((row.was.as_str(), row.was_answer.as_str()), ("no value", "Not checked"));
    assert!(s.sentence.starts_with("old.ulg passed all 2 limits"), "{}", s.sentence);
}

#[test]
fn settings_changed_during_a_flight_are_listed_with_the_flight() {
    let mut g = flight("g.ulg", Some(utc(12, 9, 0)));
    g.changed = vec![Setting { t: 30., name: "MC_ROLL_P".into(), from: 6.5, to: 7. }];
    let mut n = flight("now.ulg", Some(utc(14, 9, 0)));
    n.changed = vec![Setting { t: 12.5, name: "MPC_XY_P".into(), from: 0.95, to: 1.1 }];
    let s = since(&made(vec![g, n], &[GOOD, BAD]), 1);
    let at: Vec<(&str, &str)> = s.changed_in_flight.iter().map(|m| (m.flight.as_str(), m.name.as_str())).collect();
    assert_eq!(at, [("g.ulg", "MC_ROLL_P"), ("now.ulg", "MPC_XY_P")]);
    let w = since::words(&s);
    assert!(w.contains("MPC_XY_P") && w.contains("0.95") && w.contains("1.1") && w.contains("12.5 s"), "{w}");
}

#[test]
fn the_page_ends_with_the_line_that_says_what_it_does_not_say() {
    let s = since(&made(vec![flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0)))], &[GOOD, BAD]), 1);
    let w = since::words(&s);
    assert_eq!(w.lines().last(), Some("Pilot shows what is different. It does not say what caused the failure."));
    assert!(!w.contains('\u{2014}') && !w.contains('\u{2013}'), "no dashes: {w}");
    // And the same with no good flight.
    let s = since(&made(vec![flight("now.ulg", Some(utc(14, 9, 0)))], &[BAD]), 0);
    assert_eq!(since::words(&s).lines().last(), Some(since::LAST_LINE));
}

#[test]
fn a_flight_is_found_by_name_and_a_doubtful_name_is_refused() {
    let d = made(vec![flight("a/x.ulg", None), flight("b/x.ulg", None), flight("c/y.ulg", None)], &[GOOD, GOOD, GOOD]);
    assert_eq!(since::resolve(&d, "c/y.ulg"), Ok(2));
    assert_eq!(since::resolve(&d, "y.ulg"), Ok(2), "the name without its folder");
    assert_eq!(since::resolve(&d, "a/x.ulg"), Ok(0));
    assert!(since::resolve(&d, "x.ulg").unwrap_err().contains("more than one"), "two flights of that name");
    assert!(since::resolve(&d, "z.ulg").unwrap_err().contains("no flight"));
    assert!(since::resolve(&d, "").is_err());
}

// The test day that Pilot writes, read from disk.

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-since-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_test_day_tells_the_story_of_a_failed_flight_and_a_good_one_before_it() {
    let place = folder("story");
    let day_folder = pilot::examples::test_day(&place).unwrap();
    let d = day(&day_folder, limits(&std::fs::read_to_string(day_folder.join("limits.txt")).unwrap()).unwrap()).unwrap();
    assert_eq!(d.files.len(), 3);
    for f in &d.files {
        assert!(f.utc.is_some_and(|u| u > 1.7e9) && f.aircraft.is_some() && f.hardware.contains("example data"), "{f:#?}");
    }
    let failed = d.files.iter().position(|f| f.name == "example-flight-3.ulg").unwrap();
    let s = since(&d, failed);
    assert_eq!(s.good, d.files.iter().position(|f| f.name == "example-flight-2.ulg"), "{s:#?}");
    assert_eq!(s.sentence, "example-flight-2.ulg passed all 8 limits, 2 days before. 3 settings and the firmware are different. The logbook has 1 entry from that time.");
    assert_eq!(s.firmware, Some(("PX4 1.14.3".to_string(), "PX4 1.15.0".to_string())));
    let changed: Vec<(&str, String, String)> = s.settings.iter().map(|c| (c.name.as_str(), c.was_text(), c.now_text())).collect();
    assert_eq!(changed, [("MC_PITCH_P", "6.5".into(), "8".into()), ("MC_ROLL_P", "6.5".into(), "8".into()), ("MPC_Z_VEL_MAX_UP", "3".into(), "4".into())]);
    let alt = s.limits.iter().find(|r| r.limit.starts_with("Altitude")).unwrap();
    assert_eq!((alt.was_answer.as_str(), alt.now_answer.as_str()), ("PASS", "FAIL"), "{alt:?}");
    assert!(alt.was.contains("18.5") && alt.now.contains("24"), "{alt:?}");
    assert!(!s.not_compared.iter().any(|l| l.contains("another aircraft")), "{:#?}", s.not_compared);
    // The flight that passes has nothing to explain, and the first one has no good flight before it.
    let first = d.files.iter().position(|f| f.name == "example-flight-1.ulg").unwrap();
    let s = since(&d, first);
    assert!(s.itself_good && s.good.is_none(), "{s:#?}");
    std::fs::remove_dir_all(&place).ok();
}

/// A limit that no log has a signal for was checked on no flight, so none of them "passed all limits".
#[test]
fn a_limit_that_nothing_answers_is_not_counted_as_passed() {
    let place = folder("nowhere");
    let day_folder = pilot::examples::test_day(&place).unwrap();
    let text = std::fs::read_to_string(day_folder.join("limits.txt")).unwrap() + "\nXX.Far max <= 3 m\n";
    let d = day(&day_folder, limits(&text).unwrap()).unwrap();
    let failed = d.files.iter().position(|f| f.name == "example-flight-3.ulg").unwrap();
    let s = since(&d, failed);
    assert!(s.sentence.starts_with("example-flight-2.ulg passed all 8 limits that could be checked, 2 days before."), "{}", s.sentence);
    std::fs::remove_dir_all(&place).ok();
}

/// Seen on ten real flights: a new build with the version of the old one was told as no difference at all.
#[test]
fn two_builds_of_one_version_are_two_firmwares() {
    let day = |a: Option<&str>, b: Option<&str>| {
        let (mut g, mut n) = (flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0))));
        (g.build, n.build) = (a.map(String::from), b.map(String::from));
        since(&made(vec![g, n], &[GOOD, BAD]), 1)
    };
    let s = day(Some("aaaaaaaaaaaaaaaa"), Some("bbbbbbbbbbbbbbbb"));
    assert_eq!(s.firmware, Some(("PX4 1.14.3, build aaaaaaaaaa".into(), "PX4 1.14.3, build bbbbbbbbbb".into())));
    assert!(s.same.is_none() && s.sentence.ends_with("The firmware is different."), "{}", s.sentence);
    // The first characters are the same: the whole of both is shown.
    assert_eq!(day(Some("aaaaaaaaaaaaaaaa"), Some("aaaaaaaaaaaaaaab")).firmware.unwrap().1, "PX4 1.14.3, build aaaaaaaaaaaaaaab");
    let s = day(Some("aaaaaaaaaaaaaaaa"), Some("aaaaaaaaaaaaaaaa"));
    assert!(s.firmware.is_none() && s.same.is_some());
    // One log, or both, do not say it: never "the same".
    for (a, b, said) in [(None, Some("a1"), 1), (Some("a1"), None, 1), (None, None, 2)] {
        let s = day(a, b);
        assert!(s.firmware.is_none() && s.same.is_none() && !s.sentence.contains("are the same"), "{}", s.sentence);
        assert_eq!(s.not_compared.iter().filter(|l| l.contains("which build of the firmware")).count(), said, "{:#?}", s.not_compared);
    }
}

/// Also from the real flights: two later flights failed, and the page did not say why it went further back.
#[test]
fn flights_between_the_good_one_and_this_one_are_named_with_their_reasons() {
    let names = ["old.ulg", "g.ulg", "b.ulg", "a.ulg", "now.ulg", "later.ulg"];
    let mut files: Vec<File> = names.iter().zip([10, 11, 13, 12, 14, 15]).map(|(n, d)| flight(n, Some(utc(d, 9, 0)))).collect();
    let mut broken = flight("broken.ulg", None);
    broken.refused = Some("the file is empty".into());
    files.push(broken);
    let none: [Option<Answer>; 3] = [None, None, None];
    let s = since(&made(files, &[BAD, GOOD, BAD, [HELD, open("The log has no battery"), HELD], BAD, BAD, none]), 4);
    assert_eq!(s.good_flight.as_deref(), Some("g.ulg"));
    assert_eq!(s.between.len(), 2, "{:#?}", s.between);
    assert!(s.between[0].starts_with("a.ulg: no limit failed, but") && s.between[1].starts_with("b.ulg: failed Roll"), "{:#?}", s.between);
    assert!(s.sentence.starts_with("g.ulg passed all 3 limits, 3 days before. 2 flights between them did not pass everything."), "{}", s.sentence);
    assert!(since::words(&s).contains("Flights between the two that did not pass everything:\n  a.ulg"));
    assert!(s.not_compared.iter().any(|l| l.starts_with("broken.ulg: could not be read")), "{:#?}", s.not_compared);
}

/// The logbook of the vehicle beside the logs: what was done between the two flights, with its day, and nothing else of it.
#[test]
fn the_logbook_says_what_was_done_between_the_two_flights() {
    let of = |book: Option<Result<&str, &str>>, others: Vec<File>| {
        // 13:00 UTC on the 10th is the 10th or the 11th on the clock of a person, and 9:00 UTC on the 14th the 13th or the 14th.
        let mut d = made([vec![flight("good.ulg", Some(utc(10, 13, 0))), flight("bad.ulg", Some(utc(14, 9, 0)))], others].concat(), &[GOOD, BAD]);
        d.book = book.map(|b| b.map(|t| pilot::vehicle::Book::read(t).unwrap()).map_err(String::from));
        since(&d, 1)
    };
    let did = |when: &str, what: &str| format!("[[did]]\nwhen = \"{when}\"\nwhat = \"{what}\"\n");
    let book = [did("2026-12-13", "New motor"), did("2026-12-09", "Too early"), did("2026-12-10", "Same day"), did("2026-12-16", "Too late"), did("some day", "Nobody knows when"), "[[part]]\nname = \"Propellers\"\nsince = \"2026-12-12\"\n[[part]]\nname = \"Frame\"\nsince = \"2026-01-01\"\n".into()].concat();
    let s = of(Some(Ok(&book)), vec![]);
    let rows: Vec<(&str, &str)> = s.work.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(rows, [("2026-12-10", "Same day"), ("2026-12-12", "Propellers: new, or its hours count from here"), ("2026-12-13", "New motor")]);
    assert!(s.sentence.ends_with("The logbook has 3 entries from that time."), "{}", s.sentence);
    assert!(s.work_note.as_deref().unwrap().contains("may be from before or after it") && !s.work_note.as_deref().unwrap().contains("aircraft"), "{:?}", s.work_note);
    assert!(s.not_compared.iter().any(|l| l.contains("Nobody knows when") && l.contains("no date")), "{:?}", s.not_compared);
    // It stands on every page of it.
    assert!(since::words(&s).contains("2026-12-13  New motor") && since::json(&s)["logbook"][2]["what"] == "New motor" && format!("{:?}", since::parts(&s)).contains("New motor"));
    // Nothing written down is not nothing done. No logbook, one that cannot be read, and one for two aircraft say so.
    let s = of(Some(Ok(&did("2026-12-01", "Long ago"))), vec![]);
    assert!(s.work.is_empty() && s.work_note.as_deref().unwrap().starts_with("The logbook has no entry from 2026-12-10 to 2026-12-14. Work that was not written down"), "{:?}", s.work_note);
    assert!(!s.sentence.contains("logbook"), "{}", s.sentence);
    let s = of(None, vec![]);
    assert!(s.work.is_empty() && s.work_note.as_deref().unwrap().contains("no logbook (vehicle.toml)"), "{:?}", s.work_note);
    let s = of(Some(Err("line 3: broken")), vec![]);
    assert!(s.work_note.is_none() && s.not_compared.iter().any(|l| l.contains("line 3: broken")), "{:?}", s.not_compared);
    let mut other = flight("other.ulg", Some(utc(12, 9, 0)));
    other.aircraft = Some("uuid-aircraft-b".into());
    let s = of(Some(Ok(&did("2026-12-12", "New motor"))), vec![other]);
    assert!(s.work.len() == 1 && s.work_note.as_deref().unwrap().contains("flights of 2 aircraft"), "{:?}", s.work_note);
}

fn failsafe() -> pilot::flight::Look {
    pilot::flight::Look { grade: pilot::flight::Grade::Bad, title: "Failsafe at 1 min 04 s".into(), detail: "Failsafe active for 16 s.".into(), at: Some(64.), signals: vec![] }
}

/// A flight that passed its limits and had a failsafe is still the last good one, and it is never named without the failsafe.
#[test]
fn a_problem_in_the_good_flight_is_said_with_it() {
    let (mut g, mut n) = (flight("g.ulg", Some(utc(12, 9, 0))), flight("now.ulg", Some(utc(14, 9, 0))));
    g.looks = vec![failsafe()];
    let s = since(&made(vec![g.clone(), n.clone()], &[GOOD, BAD]), 1);
    assert!(s.sentence.starts_with("g.ulg passed all 3 limits, 2 days before. Pilot also found a problem in it: failsafe at 1 min 04 s."), "{}", s.sentence);
    // The flight that is picked passed its limits too. With a problem in it there is something to explain.
    g.looks.clear();
    n.looks = vec![failsafe(), failsafe()];
    let s = since(&made(vec![g, n.clone()], &[GOOD, GOOD]), 1);
    assert!(s.sentence.starts_with("now.ulg passed all 3 limits, but Pilot found 2 problems in it, the first: failsafe at 1 min 04 s. For comparison, g.ulg passed all 3 limits, 2 days before."), "{}", s.sentence);
    let s = since(&made(vec![n], &[GOOD]), 0);
    assert!(!s.sentence.contains("nothing to explain") && s.sentence.ends_with("No earlier good flight was found for comparison."), "{}", s.sentence);
}

/// No log of today has the signal of the third limit, and the flight of the earlier day has it and passed: that one was checked
/// on everything. A problem in it comes along from its folder.
#[test]
fn a_flight_of_an_earlier_day_is_told_by_its_own_answers() {
    let mut today = made(vec![flight("now.ulg", Some(utc(14, 9, 0)))], &[[HELD, CROSSED, None]]);
    today.verdicts.push(Verdict { limit: 2, file: None, channel: None, value: None, at: None, answer: Answer::NotChecked("No log has a signal with this name.".into()), crossings: vec![] });
    let mut g = flight("g.ulg", Some(utc(12, 9, 0)));
    g.looks = vec![failsafe()];
    let back = pilot::earlier::Back { name: "day-1".into(), day: made(vec![g], &[GOOD]) };
    let s = pilot::earlier::since(&today, &[back], 0);
    assert!(s.sentence.starts_with("day-1/g.ulg passed all 3 limits, 2 days before. Pilot also found a problem in it: failsafe at 1 min 04 s."), "{}", s.sentence);
}
