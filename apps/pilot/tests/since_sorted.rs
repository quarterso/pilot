//! The differences between two logs are sorted, so that the few settings that differ are not lost among the many that the vehicle
//! writes or that a calibration changes. All numbers here are made up.

use std::collections::{BTreeMap, BTreeSet};

use pilot::day::{Answer, Day, File, Verdict, limits};
use pilot::since::since;

fn utc(day: u32) -> f64 {
    chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc().timestamp() as f64
}

fn flight(name: &str, day: u32, p: &[(&str, f64)]) -> File {
    File {
        path: name.into(),
        name: name.into(),
        sha256: format!("sha-{name}"),
        software: "PX4 1.14.3".into(),
        build: Some("0123456789abcdef".into()),
        hardware: "Board 1".into(),
        aircraft: Some("a".into()),
        utc: Some(utc(day)),
        params: p.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>(),
        whole: BTreeSet::new(),
        ..File::default()
    }
}

fn made(files: Vec<File>, bad_last: bool) -> Day {
    let mut d = Day::default();
    let n = files.len();
    d.files = files;
    d.limits = limits("Altitude max <= 20 m\n").unwrap().0;
    for i in 0..n {
        let a = if bad_last && i == n - 1 { Answer::Crossed } else { Answer::Held };
        d.verdicts.push(Verdict { limit: 0, file: Some(i), channel: None, value: Some(10.), at: None, answer: a, crossings: vec![] });
    }
    d
}

fn names(c: &[pilot::since::Change]) -> Vec<&str> {
    c.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn what_the_vehicle_writes_itself_is_apart_and_only_px4_names_say_px4() {
    let g = flight("g.ulg", 12, &[("MC_ROLL_P", 6.5), ("COM_FLIGHT_UUID", 10.), ("LND_FLIGHT_T_LO", 5.), ("EKF2_MAGBIAS_X", 0.1), ("EKF2_MAG_DECL", 3.), ("STAT_RUNTIME", 7.)]);
    let n = flight("now.ulg", 14, &[("MC_ROLL_P", 6.5), ("COM_FLIGHT_UUID", 11.), ("LND_FLIGHT_T_LO", -9.), ("EKF2_MAGBIAS_X", 0.2), ("EKF2_MAG_DECL", 4.), ("STAT_RUNTIME", 9.)]);
    let s = since(&made(vec![g, n], true), 1);
    assert!(s.settings.is_empty());
    assert_eq!(names(&s.counted), ["COM_FLIGHT_UUID", "EKF2_MAGBIAS_X", "EKF2_MAG_DECL", "LND_FLIGHT_T_LO", "STAT_RUNTIME"]);
    assert!(s.sentence.contains("No other setting is different. 5 values the vehicle writes itself are."), "{}", s.sentence);
    let w = pilot::since::words(&s);
    assert!(w.contains("Written by the vehicle itself") && w.contains("PX4 writes these itself."), "{w}");
    // ArduPilot's own values alone do not say PX4.
    let a = flight("a.bin", 12, &[("STAT_RUNTIME", 7.)]);
    let b = flight("b.bin", 14, &[("STAT_RUNTIME", 9.)]);
    assert!(!pilot::since::words(&since(&made(vec![a, b], true), 1)).contains("PX4 writes"));
}

#[test]
fn calibrations_are_one_line_with_a_count_and_each_is_still_listed() {
    let g = flight("g.ulg", 12, &[("CAL_GYRO0_XOFF", 0.1), ("CAL_ACC0_XOFF", 0.2), ("COMPASS_OFS2_X", 5.), ("INS_ACC2_SCAL_X", 1.), ("MC_ROLL_P", 6.5)]);
    let n = flight("now.ulg", 14, &[("CAL_GYRO0_XOFF", 0.3), ("CAL_ACC0_XOFF", 0.4), ("COMPASS_OFS2_X", 6.), ("INS_ACC2_SCAL_X", 1.5), ("MC_ROLL_P", 7.)]);
    let s = since(&made(vec![g, n], true), 1);
    assert_eq!(names(&s.settings), ["MC_ROLL_P"], "a calibration is its own group");
    assert_eq!(s.calibrated.len(), 4);
    let c = s.calibrated.iter().find(|c| c.name == "CAL_GYRO0_XOFF").unwrap();
    assert_eq!((c.was_text().as_str(), c.now_text().as_str()), ("0.1", "0.3"), "both values stay");
    assert!(s.sentence.contains("4 values of the sensor calibration are different."), "{}", s.sentence);
    assert!(pilot::since::words(&s).contains("Sensor calibration, different: 4 values."));
}

#[test]
fn a_setting_in_one_log_only_does_not_say_which_log_changed_it_and_names_the_firmware() {
    let g = flight("g.ulg", 12, &[("MC_ROLL_P", 6.5), ("OLD_ONE", 1.)]);
    let mut n = flight("now.ulg", 14, &[("MC_ROLL_P", 6.5), ("NEW_ONE", 2.)]);
    let s = since(&made(vec![g.clone(), n.clone()], true), 1);
    assert_eq!(names(&s.only_in_one), ["NEW_ONE", "OLD_ONE"]);
    let note = s.only_note.clone().unwrap();
    assert!(note.contains("one log only") && !note.contains("firmware"), "{note}");
    n.software = "PX4 1.15.0".into();
    let s = since(&made(vec![g, n], true), 1);
    assert_eq!(s.only_note.as_deref(), Some("These came or went with the firmware, or were not logged."));
    assert!(s.sentence.contains("The firmware is different") && s.sentence.contains("2 settings are in one log only"), "{}", s.sentence);
}

#[test]
fn everything_else_is_the_settings_that_differ_and_comes_first() {
    let g = flight("g.ulg", 12, &[("MC_ROLL_P", 6.5), ("CAL_ACC0_XOFF", 0.2), ("COM_FLIGHT_UUID", 10.)]);
    let n = flight("now.ulg", 14, &[("MC_ROLL_P", 8.), ("CAL_ACC0_XOFF", 0.4), ("COM_FLIGHT_UUID", 11.)]);
    let s = since(&made(vec![g, n], true), 1);
    assert_eq!(names(&s.settings), ["MC_ROLL_P"]);
    let at = |w: &str| s.sentence.find(w).unwrap_or_else(|| panic!("{w}: {}", s.sentence));
    assert!(at("1 setting is different") < at("the vehicle writes itself") && at("the vehicle writes itself") < at("sensor calibration"), "{}", s.sentence);
}

#[test]
fn the_drones_own_counter_says_how_many_flights_are_not_in_the_folder() {
    let counter = |c: f64| [("COM_FLIGHT_UUID", c)];
    // Counter 28, then 33: 4 flights in between. One of them is in the folder (the middle one), so 3 are not.
    let files = |a: f64, b: f64| vec![flight("g.ulg", 10, &counter(a)), flight("mid.ulg", 12, &counter(30.)), flight("now.ulg", 14, &counter(b))];
    let mut d = made(files(28., 33.), true);
    d.verdicts[1].answer = Answer::Crossed;
    let s = since(&d, 2);
    assert_eq!(s.good, Some(0), "{s:#?}");
    assert_eq!(s.counter.as_deref(), Some("The drone's own counter says 3 flights between these two are not in this folder."));
    // Worked by hand: 33 - 28 - 1 = 4, minus 1 in the folder = 3. One missing flight is said in the singular.
    let mut d = made(files(28., 31.), true);
    d.verdicts[1].answer = Answer::Crossed;
    assert_eq!(since(&d, 2).counter.as_deref(), Some("The drone's own counter says 1 flight between these two is not in this folder."));
    // The folder holds all of them, the counter goes backwards, or it stands still: nothing is said.
    let mut d = made(files(28., 30.), true);
    d.verdicts[1].answer = Answer::Crossed;
    assert_eq!(since(&d, 2).counter, None, "30 - 28 - 1 = 1 and 1 is in the folder: 0 are missing");
    for (a, b) in [(33., 28.), (28., 28.), (28., 29.)] {
        assert_eq!(since(&made(files(a, b), true), 2).counter, None, "{a} then {b}");
    }
    // A log without the counter says nothing of it.
    let g = flight("g.ulg", 10, &[]);
    assert_eq!(since(&made(vec![g, flight("now.ulg", 14, &counter(40.))], true), 1).counter, None);
}

#[test]
fn a_gap_in_the_logging_does_not_make_the_settings_incomplete() {
    // Dropouts are not a cut: the settings stand at the start of the log.
    let g = flight("g.ulg", 12, &[("MC_ROLL_P", 6.5)]);
    let n = flight("now.ulg", 14, &[("MC_ROLL_P", 6.5)]);
    let s = since(&made(vec![g, n], true), 1);
    assert!(s.incomplete.is_none() && s.same.as_deref() == Some("All 1 settings are the same."), "{s:#?}");
}

#[test]
fn the_level_calibration_values_are_calibration_not_settings() {
    let g = flight("g.ulg", 12, &[("SENS_BOARD_X_OFF", 0.1), ("SENS_BOARD_Y_OFF", 0.2), ("SENS_BOARD_Z_OFF", 0.3), ("MC_ROLL_P", 6.5)]);
    let n = flight("now.ulg", 14, &[("SENS_BOARD_X_OFF", 0.2), ("SENS_BOARD_Y_OFF", 0.3), ("SENS_BOARD_Z_OFF", 0.4), ("MC_ROLL_P", 6.5)]);
    let s = since(&made(vec![g, n], true), 1);
    assert!(s.settings.is_empty(), "{s:#?}");
    assert_eq!(names(&s.calibrated), ["SENS_BOARD_X_OFF", "SENS_BOARD_Y_OFF", "SENS_BOARD_Z_OFF"]);
    assert!(s.sentence.contains("3 values of the sensor calibration are different."), "{}", s.sentence);
    // The words never say that somebody changed them.
    let all = (pilot::since::words(&s) + &s.sentence).to_lowercase();
    assert!(!all.contains("a person") && !all.contains("you changed") && !all.contains("nobody changed") && !all.contains("somebody"), "{all}");
}

#[test]
fn when_the_firmware_differs_too_a_value_may_have_come_with_it_and_that_is_said_once() {
    let g = flight("g.ulg", 12, &[("MC_ROLL_P", 6.5)]);
    let mut n = flight("now.ulg", 14, &[("MC_ROLL_P", 8.)]);
    let s = since(&made(vec![g.clone(), n.clone()], true), 1);
    assert_eq!(s.firmware_note, None, "same firmware: no note");
    n.software = "PX4 1.15.0".into();
    let s = since(&made(vec![g, n], true), 1);
    let note = "The firmware differs as well, so a value may have come with it.";
    assert_eq!(s.firmware_note.as_deref(), Some(note));
    let w = pilot::since::words(&s);
    assert_eq!(w.matches(note).count(), 1, "{w}");
    assert!(!s.sentence.contains(note));
}

/// A good flight can have topics that were not read. They are named beside it: of the flight that is picked, of the good one
/// before it, and also of a good one from the folder of an earlier day.
#[test]
fn topics_that_were_not_read_are_named_beside_the_good_flight() {
    let said = "Topics not read: /camera (it is odd). Damage in them can go unnoticed, and no result covers them.";
    let with = |name: &str, day: u32| File { undecoded: Some(said.into()), ..flight(name, day, &[]) };
    let s = since(&made(vec![with("a.db3", 12), with("now.db3", 14)], false), 1);
    assert_eq!(s.good, Some(0));
    for name in ["a.db3", "now.db3"] {
        assert!(s.not_compared.contains(&format!("{name}: {said}")), "{:?}", s.not_compared);
    }
    assert!(pilot::since::words(&s).contains("a.db3: Topics not read: /camera"));
    // With no flight before it.
    let s = since(&made(vec![with("now.db3", 14)], false), 0);
    assert!(s.itself_good && s.not_compared.contains(&format!("now.db3: {said}")), "{:?}", s.not_compared);
    // The good flight is in the folder of an earlier day.
    let back = pilot::earlier::Back { name: "day-12".into(), day: made(vec![with("a.db3", 12)], false) };
    let s = pilot::earlier::since(&made(vec![with("now.db3", 14)], false), &[back], 0);
    assert_eq!(s.good_flight.as_deref(), Some("day-12/a.db3"));
    assert!(s.not_compared.contains(&format!("day-12/a.db3: {said}")), "{:?}", s.not_compared);
}
