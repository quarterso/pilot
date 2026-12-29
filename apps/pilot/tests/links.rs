//! Board voltage, compass against throttle, and the radio link: each a finding with its limit, and Not checked when the
//! log has nothing for it. The logs are made here.

use pilot::flight::{Flight, Grade};
use pilot::log::{FlightLog, Message, Series};

fn series(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..600).map(|i| f64::from(i) * 0.1).collect();
    let v = t.iter().map(|t| f(*t)).collect();
    Series { t, v }
}

fn base() -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    l.signals.insert("ATT.Roll".into(), series(|_| 0.));
    l
}

fn look<'a>(f: &'a Flight, start: &str) -> Option<&'a pilot::flight::Look> {
    f.looks.iter().find(|l| l.title.starts_with(start))
}

#[test]
fn nothing_for_them_is_listed_as_not_checked() {
    let f = Flight::new(base());
    for w in ["Board voltage: not in this log.", "Compass against throttle: no magnetometer in this log.", "Radio link: the log has no radio input or link state."] {
        assert!(f.not_checked.iter().any(|n| n == w), "{w}: {:?}", f.not_checked);
    }
}

#[test]
fn the_board_voltage_has_its_limit_and_source() {
    let mut l = base();
    l.signals.insert("POWR.Vcc".into(), series(|t| 5.1 - if (20. ..25.).contains(&t) { 0.3 } else { 0. }));
    let f = Flight::new(l);
    let w = look(&f, "Board voltage swings by 0.30 V").unwrap_or_else(|| panic!("{:?}", f.looks));
    assert_eq!(w.grade, Grade::Watch);
    assert!(w.detail.contains("4.3 and 5.8 V") && w.detail.contains("ArduPilot's log guide"));
    assert_eq!(w.signals, ["POWR.Vcc"]);
    let mut l = base();
    l.signals.insert("POWR.Vcc".into(), series(|t| if t > 30. { 4.1 } else { 5.0 }));
    assert_eq!(look(&Flight::new(l), "Board voltage from").unwrap().grade, Grade::Bad);
    let mut l = base();
    l.signals.insert("POWR.Vcc".into(), series(|_| 5.02));
    let f = Flight::new(l);
    assert!(look(&f, "Board voltage").is_none() && !f.not_checked.iter().any(|n| n.starts_with("Board voltage")));
}

#[test]
fn a_compass_that_follows_the_throttle_is_found_with_both_curves() {
    let mut l = base();
    let thr = |t: f64| 0.2 + 0.6 * (0.5 + 0.5 * (t * 0.3).sin());
    l.signals.insert("CTUN.ThO".into(), series(thr));
    // 340 mGauss with no throttle and 300 more at full throttle: 300 / 340 = 88 %. Flown was 20 to 80 % of it.
    l.signals.insert("MAG.MagX".into(), series(|t| 400. + 300. * (thr(t) - 0.2)));
    l.signals.insert("MAG.MagY".into(), series(|_| 0.));
    l.signals.insert("MAG.MagZ".into(), series(|_| 0.));
    let f = Flight::new(l);
    let w = look(&f, "The compass field changes").unwrap_or_else(|| panic!("{:?} {:?}", f.looks, f.not_checked));
    assert!(w.title.contains("88 % at full throttle, extrapolated") && w.detail.contains("88.2 % extrapolated from 20 to 80 % throttle"), "{w:?}");
    assert_eq!((w.grade, w.signals.clone()), (Grade::Bad, vec!["MAG.MagX".to_string(), "CTUN.ThO".to_string()]));
    let mut l = base();
    l.signals.insert("CTUN.ThO".into(), series(thr));
    for a in ["X", "Y", "Z"] {
        l.signals.insert(format!("MAG.Mag{a}"), series(|_| 230.));
    }
    let f = Flight::new(l);
    assert!(look(&f, "The compass").is_none(), "a steady field is no finding");
    assert!(f.not_checked.iter().any(|n| n.starts_with("Compass at full throttle: it was not flown.")), "and no pass either: {:?}", f.not_checked);
}

#[test]
fn a_radio_failsafe_and_a_lost_link_have_their_time() {
    let mut l = base();
    l.signals.insert("RCIN.C1".into(), series(|_| 1500.));
    l.signals.insert("ERR.Subsys".into(), Series { t: vec![12.5, 40.], v: vec![5., 5.] });
    l.signals.insert("ERR.ECode".into(), Series { t: vec![12.5, 40.], v: vec![1., 0.] });
    l.messages.push(Message { t: 33., level: 2, text: "GCS Failsafe On".into() });
    let f = Flight::new(l);
    let r = look(&f, "Radio failsafe at 12 s").unwrap_or_else(|| panic!("{:?}", f.looks));
    assert_eq!((r.grade, r.at), (Grade::Bad, Some(12.5)));
    assert!(look(&f, "Ground station failsafe at 33 s").is_some(), "{:?}", f.looks);
    assert!(!f.not_checked.iter().any(|n| n.starts_with("Radio")));
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("input_rc.rc_lost".into(), series(|t| if (30. ..32.).contains(&t) { 1. } else { 0. }));
    assert!(look(&Flight::new(l), "Radio lost at 30 s").is_some());
}
