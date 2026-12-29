//! Adversarial review of the log readers and the findings of a flight (lane audit-a).

use pilot::flight::{Flight, Grade};
use pilot::log::{FlightLog, Series};

/// 30 s at 10 Hz, from 100 s on.
fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..300).map(|i| 100. + i as f64 * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t - 100.)).collect(), t }
}

fn copter() -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7 (2a3dc4b7)".into());
    l
}

fn titles(f: &Flight) -> Vec<String> {
    f.looks.iter().map(|l| l.title.clone()).collect()
}

/// An ArduCopter whose ESCs are calibrated to 1100 to 1900 us (MOT_PWM_MIN / MOT_PWM_MAX). Motor 1 sits at 1900 us,
/// the top of its range, for 10 s. Read as 1000 to 2000 us it is only at 90 %, and the saturation was never said.
#[test]
fn a_motor_at_mot_pwm_max_is_at_its_limit() {
    let mut l = copter();
    l.params.insert("MOT_PWM_MIN".into(), 1100.);
    l.params.insert("MOT_PWM_MAX".into(), 1900.);
    for i in 1..=4 {
        l.signals.insert(format!("RCOU.C{i}"), every(move |t| if i == 1 && (10. ..20.).contains(&t) { 1900. } else { 1500. }));
    }
    let f = Flight::new(l);
    assert!(titles(&f).iter().any(|t| t.starts_with("Motor 1 at its limit")), "{:?}", titles(&f));
}

/// ArduCopter's full thrust is MOT_SPIN_MAX of the range (0.95 by default): 1950 us on a 1000 to 2000 us range.
/// A motor held there has no reserve left, and must be said.
#[test]
fn a_motor_at_mot_spin_max_is_at_its_limit() {
    let mut l = copter();
    l.params.insert("MOT_SPIN_MAX".into(), 0.95);
    for i in 1..=4 {
        l.signals.insert(format!("RCOU.C{i}"), every(move |t| if i == 2 && (10. ..20.).contains(&t) { 1950. } else { 1500. }));
    }
    let f = Flight::new(l);
    assert!(titles(&f).iter().any(|t| t.starts_with("Motor 2 at its limit")), "{:?}", titles(&f));
}

/// ArduPilot logs its battery failsafe as ERR subsystem 6, code 1. Nothing on the page said it, and nothing was listed as
/// not checked: a battery failsafe read as a clean flight.
#[test]
fn an_ardupilot_battery_failsafe_in_err_is_said() {
    let mut l = copter();
    l.signals.insert("ATT.Roll".into(), every(|_| 0.));
    l.signals.insert("ERR.Subsys".into(), Series { t: vec![112.], v: vec![6.] });
    l.signals.insert("ERR.ECode".into(), Series { t: vec![112.], v: vec![1.] });
    let f = Flight::new(l);
    assert!(f.looks.iter().any(|l| l.grade == Grade::Bad && l.title.to_lowercase().contains("failsafe")), "{:?}", titles(&f));
}

/// The same for a crash (ERR subsystem 12) and an EKF failsafe (17).
#[test]
fn an_ardupilot_crash_and_ekf_failsafe_in_err_are_said() {
    let mut l = copter();
    l.signals.insert("ATT.Roll".into(), every(|_| 0.));
    l.signals.insert("ERR.Subsys".into(), Series { t: vec![110., 115.], v: vec![17., 12.] });
    l.signals.insert("ERR.ECode".into(), Series { t: vec![110., 115.], v: vec![1., 1.] });
    let f = Flight::new(l);
    let bad = f.looks.iter().filter(|l| l.grade == Grade::Bad).count();
    assert!(bad >= 2, "{:?}", titles(&f));
}

/// compassmot gives the interference at full throttle, as a share of the field. Here the field grows by 80 % from no
/// throttle to full (|B| = 400 (1 + 0.8 th)), a problem by the cited guide. The flight only used 0.3 to 0.6 of the throttle.
/// Pilot does not invent a number for a throttle that was not flown (the first version of this test wanted one, and an
/// earlier check showed 19 % from the span flown): the answer is Not checked, with the way to get one.
#[test]
fn compass_interference_is_taken_at_full_throttle() {
    let mut l = copter();
    let th = |t: f64| 0.45 + 0.15 * (t * 0.7).sin();
    l.signals.insert("CTUN.ThO".into(), every(th));
    l.signals.insert("MAG.MagX".into(), every(move |t| 400. * (1. + 0.8 * th(t))));
    l.signals.insert("MAG.MagY".into(), every(|_| 0.));
    l.signals.insert("MAG.MagZ".into(), every(|_| 0.));
    let f = Flight::new(l);
    assert!(!titles(&f).iter().any(|t| t.starts_with("The compass field changes")), "{:?}", titles(&f));
    assert!(f.not_checked.iter().any(|n| n.starts_with("Compass against throttle") && n.contains("did not reach full throttle; fly a compassmot run")), "{:?}", f.not_checked);
}
