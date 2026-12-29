//! Independent re-check of close-pilot-4. Each test fails today if the rule has a hole.

use pilot::log::{FlightLog, Series, Setting};
use pilot::sensors::{self, heading_of};
use quarter_report::Verdict;

const EARTH: [f64; 3] = [200., 0., 400.];
const SIZE: f64 = 447.213_595_499_957_9;

fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

fn body(deg: f64, e: [f64; 3], a: usize) -> f64 {
    let (s, c) = deg.to_radians().sin_cos();
    let r = [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]];
    r[0][a] * e[0] + r[1][a] * e[1] + r[2][a] * e[2]
}

/// A clean ArduPilot flight with GPS yaw and the right parameters at the start.
fn gps_yaw_flight() -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    let th = |t: f64| ((t - 2.) / 10.).clamp(0., 1.);
    l.signals.insert("CTUN.ThO".into(), every(th));
    for (a, n) in ["MagX", "MagY", "MagZ"].iter().enumerate() {
        l.signals.insert(format!("MAG.{n}"), every(move |t| body(9. * t, EARTH, a) + if a == 1 { 0.1 * SIZE * th(t) } else { 0. }));
    }
    l.signals.insert("ATT.Roll".into(), every(|_| 0.));
    l.signals.insert("ATT.Pitch".into(), every(|_| 0.));
    l.signals.insert("ATT.Yaw".into(), every(|t| (9. * t) % 360.));
    l.signals.insert("GPS.Yaw".into(), every(|t| (9. * t) % 360. + 0.5));
    for (p, v) in [("AHRS_EKF_TYPE", 3.), ("EK3_SRC1_YAW", 2.), ("EK3_SRC2_YAW", 0.), ("EK3_SRC3_YAW", 0.)] {
        l.params.insert(p.into(), v);
    }
    l
}

fn first_word(l: &FlightLog) -> String {
    let spec = sensors::read("Span: whole record\nCompass change <= 30 %\n").unwrap();
    let v: Vec<Verdict> = sensors::verdicts(&spec, &sensors::run(&spec, l));
    v[0].answer.word().to_string()
}

#[test]
fn control_gps_yaw_flight_passes() {
    assert_eq!(first_word(&gps_yaw_flight()), "PASS");
}

/// `params` keeps the value the flight took off with; `changed` holds what was set while it was on. The rule reads only
/// `params`, so a yaw source moved onto the compass in the air still PASSES.
#[test]
fn yaw_source_changed_in_the_air_does_not_pass() {
    for (name, from, to) in [("EK3_SRC1_YAW", 2., 1.), ("EK3_SRC1_YAW", 2., 3.), ("EK3_SRC2_YAW", 0., 1.), ("EK3_SRC3_YAW", 0., 3.), ("AHRS_EKF_TYPE", 3., 2.)] {
        let mut l = gps_yaw_flight();
        l.changed.push(Setting { t: 20., name: name.into(), from, to });
        assert_eq!(heading_of(&l, (0., 39.9)), None, "{name} {from} -> {to}");
        assert_ne!(first_word(&l), "PASS", "{name} {from} -> {to}");
    }
}

// ---- close-pilot-5: the paths the reviewer did not try ----

fn px4_flight() -> FlightLog {
    let mut l = gps_yaw_flight();
    l.stack = "PX4";
    l.params.clear();
    l.signals.remove("GPS.Yaw");
    for (n, v) in [("cs_gps_yaw", 1.), ("cs_mag_hdg", 0.), ("cs_mag_3d", 0.)] {
        l.signals.insert(format!("estimator_status_flags.{n}"), every(move |_| v));
    }
    l
}

#[test]
fn px4_control_passes_heading() {
    assert!(heading_of(&px4_flight(), (0., 39.9)).is_some());
}

#[test]
fn px4_flag_lost_for_part_of_the_span_is_not_a_heading() {
    for (n, bad) in [("cs_gps_yaw", 0.), ("cs_mag_hdg", 1.), ("cs_mag_3d", 1.)] {
        let mut l = px4_flight();
        let good = if n == "cs_gps_yaw" { 1. } else { 0. };
        l.signals.insert(format!("estimator_status_flags.{n}"), every(move |t| if (20. ..25.).contains(&t) { bad } else { good }));
        assert_eq!(heading_of(&l, (0., 39.9)), None, "{n}");
        assert_ne!(first_word(&l), "PASS", "{n}");
    }
}

#[test]
fn px4_flags_missing_for_part_of_the_span_is_not_a_heading() {
    let mut l = px4_flight();
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).filter(|t| !(20. ..30.).contains(t)).collect();
    l.signals.insert("estimator_status_flags.cs_gps_yaw".into(), Series { v: vec![1.; t.len()], t });
    assert_eq!(heading_of(&l, (0., 39.9)), None);
}

#[test]
fn gps_yaw_zero_or_missing_for_part_of_the_span_is_not_a_heading() {
    let mut l = gps_yaw_flight();
    l.signals.insert("GPS.Yaw".into(), every(|t| if (20. ..22.).contains(&t) { 0. } else { (9. * t) % 360. + 0.5 }));
    assert_eq!(heading_of(&l, (0., 39.9)), None);
    assert_ne!(first_word(&l), "PASS");
    let mut l = gps_yaw_flight();
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).filter(|t| !(20. ..30.).contains(t)).collect();
    l.signals.insert("GPS.Yaw".into(), Series { v: t.iter().map(|t| (9. * t) % 360. + 0.5).collect(), t });
    assert_eq!(heading_of(&l, (0., 39.9)), None);
}

#[test]
fn ekf3_source_set_switched_in_the_air_is_not_a_heading() {
    let mut l = gps_yaw_flight();
    l.signals.insert("XKFS.SS".into(), every(|_| 0.));
    assert!(heading_of(&l, (0., 39.9)).is_some(), "set 1 all through holds");
    l.signals.insert("XKFS.SS".into(), every(|t| if t > 20. { 1. } else { 0. }));
    assert_eq!(heading_of(&l, (0., 39.9)), None);
    assert_ne!(first_word(&l), "PASS");
}

#[test]
fn a_setting_changed_to_the_same_value_or_after_the_span_still_ends_the_pass() {
    let mut l = gps_yaw_flight();
    l.changed.push(Setting { t: 20., name: "EK3_SRC1_YAW".into(), from: 2., to: 2. });
    assert_eq!(heading_of(&l, (0., 39.9)), None);
}

#[test]
fn logs_without_parameters_or_from_other_firmware_never_pass() {
    // ROS bag or CSV: signals only, no parameters, in the names an ArduPilot or PX4 log would use.
    for stack in ["ROS", "CSV", "MAVLink", "Other"] {
        let mut l = gps_yaw_flight();
        l.stack = Box::leak(stack.to_string().into_boxed_str());
        assert_eq!(heading_of(&l, (0., 39.9)), None, "{stack} with parameters");
        l.params.clear();
        assert_eq!(heading_of(&l, (0., 39.9)), None, "{stack} without");
        assert_ne!(first_word(&l), "PASS", "{stack}");
        let mut p = px4_flight();
        p.stack = l.stack;
        assert_eq!(heading_of(&p, (0., 39.9)), None, "{stack} flags");
    }
    let mut l = gps_yaw_flight();
    l.params.clear();
    assert_eq!(heading_of(&l, (0., 39.9)), None, "ArduPilot without parameters");
}
