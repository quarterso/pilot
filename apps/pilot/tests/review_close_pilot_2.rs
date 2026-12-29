//! Independent re-check of qa/close-pilot-2 (compass measured from motors off). Each test tries to break one claim.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series, read_bytes};
use pilot::sensors::{self, Done, Kind, Limit, Seen, compass, judge};
use quarter_report::limits::Answer;

fn verdict(c: &pilot::sensors::Compass, limit: f64) -> Answer {
    let d = Done { kind: Kind::Compass, sensor: "MAG".into(), of: "", found: Ok(Seen::Compass(c.clone(), "CTUN.ThO".into())) };
    judge(&Limit { kind: Kind::Compass, bound: limit, allowed: None }, &d, true).answer
}

/// The explanation printed in every sensor report still says the old rule: "within 5 % of the lowest throttle flown", and that
/// the full-throttle number is a line through two medians. Both are no longer true; a reader of the report is told the wrong
/// method.
#[test]
fn the_report_explains_the_new_baseline_not_the_old_one() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/sensors");
    let bytes = std::fs::read(d.join("quad-climb.csv")).unwrap();
    let text = std::fs::read_to_string(d.join("quad-climb.sensors.txt")).unwrap();
    let f = Flight::new(read_bytes(&bytes, None).unwrap());
    let (_, _, r) = sensors::make(&f.log, &bytes, "quad-climb.csv", &text, "quad-climb.sensors.txt", "").unwrap();
    let how = r.how.join("\n");
    assert!(!how.contains("lowest throttle flown"), "{how}");
    assert!(how.contains("motors off") || how.contains("motors-off"), "{how}");
}

/// Motors-off samples that disagree among themselves (a ground disturbed before take-off and a magnetised airframe after a hard
/// landing: 400 and 460) must not give a PASS for a field that really changes 25 % from the clean 400. The median of the two
/// piles sits at one of them and the other is ignored.
#[test]
fn two_disagreeing_motors_off_baselines_do_not_pass() {
    let mut pts: Vec<(f64, f64)> = vec![];
    for i in 0..30 {
        pts.push((0.0, 400. + i as f64 * 0.01)); // before take-off, clean
    }
    for i in 0..40 {
        pts.push((0.0, 460. + i as f64 * 0.01)); // after the hard landing, magnetised
    }
    for i in 0..60 {
        let t = 0.3 + 0.7 * i as f64 / 59.;
        pts.push((t, 400. * (1. + 0.25 * t)));
    }
    for _ in 0..10 {
        pts.push((1.0, 500.));
    }
    // From the clean 400 the change is 25 %, beyond a 20 % limit. From the magnetised 460 it is 8.7 %.
    let r = compass(&pts);
    let held = r.as_ref().is_ok_and(|c| verdict(c, 20.) == Answer::Held);
    assert!(!held, "baselines 400 and 460 gave a PASS against 20 %: {r:?}");
}

/// Five samples at throttle 0 in the middle of a flight (a logging drop-out, a flip, a motor cut) and no ground samples: the
/// five become the baseline. Here they read 450, the field of the flight at that moment, not the field with the motors off.
/// A field that truly changes 50 % from 400 reads 33 % and passes a 40 % limit.
#[test]
fn five_zero_throttle_samples_in_flight_are_not_a_baseline() {
    let mut pts: Vec<(f64, f64)> = vec![];
    for i in 0..300 {
        let t = 0.3 + 0.7 * i as f64 / 299.;
        pts.push((t, 400. * (1. + 0.5 * t)));
    }
    for _ in 0..5 {
        pts.push((0.0, 450.));
    }
    let r = compass(&pts);
    let held = r.as_ref().is_ok_and(|c| verdict(c, 40.) == Answer::Held);
    assert!(!held, "five stray samples gave a baseline and a PASS against 40 % for a field that changes 50 %: {r:?}");
}

fn copter() -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    l
}

fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

/// The size of the field is used, not the vector. Motor wires that bend the field at right angles to the earth's (40 % of it
/// on the Y axis at full throttle, 400 on X) change its size by 7 %: the finding is missing. Pre-existing (the change keeps the
/// magnitude), and compassmot works per axis.
#[test]
fn interference_at_right_angles_to_the_earth_field_is_seen() {
    let mut l = copter();
    let th = |t: f64| (t / 10.).clamp(0., 1.); // 0 at the start, full from 10 s, 40 s long in all
    l.signals.insert("CTUN.ThO".into(), every(th));
    l.signals.insert("MAG.MagX".into(), every(|_| 400.));
    l.signals.insert("MAG.MagY".into(), every(move |t| 400. * 0.7 * th(t)));
    l.signals.insert("MAG.MagZ".into(), every(|_| 0.));
    let f = Flight::new(l);
    assert!(f.looks.iter().any(|l| l.title.starts_with("The compass field changes")), "a 70 % sideways field passed unseen: {:?} {:?}", f.looks.iter().map(|l| &l.title).collect::<Vec<_>>(), f.not_checked);
}
