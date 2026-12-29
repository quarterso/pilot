//! Faults closed after the 20 and 21 December reviews: compare of two files that may both be cut, a setpoint that stops or is
//! never a number, and the label of a satellite limit.

use pilot::compare::{CompareOptions, compare_as};
use pilot::flight::Flight;
use pilot::log::{Cut, FlightLog, Series};

fn rows(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..300).map(|i| f64::from(i) / 10.).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

fn maybe_cut(source: &str, cut: bool) -> FlightLog {
    let mut l = FlightLog { source: source.into(), ..FlightLog::default() };
    l.signals.insert("alt_m".into(), rows(|t| t));
    l.cut = cut.then(|| Cut { signals: None, dropped: false, why: "the file ends with no line end, so its last row may be cut".into(), fix: "Export the log again.".into() });
    l
}

// Two different files, both possibly cut, that read the same: not a clean same. A note says both may be cut, and the exit
// is Not checked (5) as it is for one cut log and one whole.
#[test]
fn two_different_files_that_may_both_be_cut_are_not_called_the_same() {
    let o = CompareOptions::default();
    let one = compare_as(&maybe_cut("a.csv", true), &maybe_cut("b.csv", false), &o, false);
    assert_eq!(one.exit.code(), 5, "{:?}", one.cut_notes);
    let both = compare_as(&maybe_cut("a.csv", true), &maybe_cut("b.csv", true), &o, false);
    assert_eq!(both.exit.code(), 5, "FALSE SAME: {:?}", both.cut_notes);
    assert!(both.cut_notes.iter().any(|n| n.contains("both logs may be cut") && n.contains("cannot be called the same")), "{:?}", both.cut_notes);
    // The same bytes in both files stay a same, with their own note. Two whole logs are a same.
    assert_eq!(compare_as(&maybe_cut("a.csv", true), &maybe_cut("b.csv", true), &o, true).exit.code(), 0);
    assert_eq!(compare_as(&maybe_cut("a.csv", false), &maybe_cut("b.csv", false), &o, false).exit.code(), 0);
}

fn level(want: Series) -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    for a in ["Roll", "Pitch"] {
        // 40 degrees off from 15 s on.
        l.signals.insert(format!("ATT.{a}"), rows(|t| if t < 15. { 0. } else { 40. }));
        l.signals.insert(format!("ATT.Des{a}"), want.clone());
    }
    l
}

// A setpoint that stops at 15 s, or is never a number, is no 0 error and no clean pass: it is said as not checked.
#[test]
fn a_setpoint_that_stops_or_is_never_a_number_is_not_on_target() {
    let ends = Series { t: (0..150).map(|i| f64::from(i) / 10.).collect(), v: vec![0.; 150] };
    let f = Flight::new(level(ends));
    assert!(f.not_checked.iter().any(|n| n.starts_with("Attitude tracking: setpoint missing")), "{:?}", f.not_checked);
    let nan = rows(|_| f64::NAN);
    let f = Flight::new(level(nan));
    assert!(f.not_checked.iter().any(|n| n.starts_with("Attitude tracking")), "{:?}", f.not_checked);
    // Where it is there, the 40 degrees off is found.
    let f = Flight::new(level(rows(|_| 0.)));
    assert!(f.looks.iter().any(|l| l.title.starts_with("Attitude tracking: roll off its setpoint")), "{:?}", f.looks);
}

// The satellite limit is never called the PX4 default on another stack, nor on a log with no stack.
#[test]
fn the_satellite_limit_names_its_firmware() {
    for (stack, name) in [("ArduPilot", "GPS.NSats"), ("", "GPS.NSats"), ("ROS", "GPS.NSats")] {
        let mut l = FlightLog { stack, ..FlightLog::default() };
        l.signals.insert(name.into(), rows(|_| 5.));
        let f = Flight::new(l);
        let d = f.looks.iter().find(|l| l.title.starts_with("Too few satellites")).map(|l| l.detail.clone()).unwrap_or_default();
        assert!(d.contains("assumed by Pilot") && !d.contains("PX4"), "{stack}: {d}");
    }
}
