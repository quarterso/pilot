//! The compass as a vector, from motors off on the ground (qa/close-pilot-3). Every number below was worked out by hand first.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::sensors::{self, Done, HIDDEN, Kind, Limit, Sample, Seen, UNTURNED, compass_of, judge};
use quarter_report::limits::Answer;

fn verdict(c: &sensors::Compass, limit: f64) -> Answer {
    let d = Done { kind: Kind::Compass, sensor: "MAG".into(), of: "", found: Ok(Seen::Compass(c.clone(), "CTUN.ThO".into())) };
    judge(&Limit { kind: Kind::Compass, bound: limit, allowed: None }, &d, true).answer
}

/// From the body to the earth, level and turned to `deg` east of north.
fn heading(deg: f64) -> [[f64; 3]; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]]
}

/// The earth's field turned into the body.
fn into_body(r: &[[f64; 3]; 3], e: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| r[0][j] * e[0] + r[1][j] * e[1] + r[2][j] * e[2])
}

const EARTH: [f64; 3] = [200., 0., 400.];

fn ground(t: f64, deg: f64, e: [f64; 3]) -> Sample {
    let r = heading(deg);
    Sample { t, throttle: 0., field: into_body(&r, e), ground: true, turn: Some(r) }
}

/// A flight of 200 samples from 0 to 100 % throttle while it turns a full circle, with `motors` (in the body, at full throttle)
/// added in proportion to the throttle.
fn flight(motors: [f64; 3]) -> Vec<Sample> {
    (0..200)
        .map(|i| {
            let th = f64::from(i) / 199.;
            let r = heading(f64::from(i) * 1.8);
            let b = into_body(&r, EARTH);
            Sample { t: 100. + f64::from(i), throttle: th, field: [0, 1, 2].map(|a| b[a] + motors[a] * th), ground: false, turn: Some(r) }
        })
        .collect()
}

fn earth_size() -> f64 {
    EARTH[0].hypot(EARTH[2])
}

/// Motors-off samples before take-off (to the north) and after landing (to the east) agree once the attitude takes the turn
/// out: one baseline. When the field after landing is 15 % stronger, they do not, and nothing is measured. Under the limit a
/// normal log is Not checked, not a PASS (close-pilot-4: its heading may lean on the compass).
#[test]
fn motors_off_times_must_agree_in_the_earth_frame() {
    let mut s: Vec<Sample> = (0..30).map(|i| ground(f64::from(i), 0., EARTH)).collect();
    s.extend(flight([0., 0., 0.]));
    s.extend((0..40).map(|i| ground(400. + f64::from(i), 90., EARTH)));
    let c = compass_of(&s).unwrap();
    assert!(c.measured.unwrap() < 1e-6 && c.ground == 70 && verdict(&c, 20.) == Answer::NotChecked(HIDDEN.into()), "{c:?}");
    let n = s.len();
    for x in &mut s[n - 40..] {
        *x = ground(x.t, 90., EARTH.map(|v| v * 1.15));
    }
    let e = compass_of(&s).unwrap_err();
    assert!(e.contains("the compass reads differently with motors off at different times"), "{e}");
}

/// The motors push the field sideways, on Y of the body, by 40 % of the earth's 447 at full throttle, while the vehicle turns:
/// the size of the field changes by 8 %, the vector by 40 %. The median of the ten samples from 95 % is the sixth, at 98 %: 39.2 %.
#[test]
fn a_sideways_field_is_measured_as_a_vector_while_it_turns() {
    let side = 0.4 * earth_size();
    let mut s: Vec<Sample> = (0..20).map(|i| ground(f64::from(i), 30., EARTH)).collect();
    s.extend(flight([0., side, 0.]));
    let c = compass_of(&s).unwrap();
    let full: Vec<f64> = s.iter().filter(|x| !x.ground && x.throttle >= 0.95).map(|x| x.throttle).collect();
    let want = 40. * full[full.len() / 2];
    assert!((c.measured.unwrap() - want).abs() < 0.3, "{c:?} {want}");
    assert_eq!(verdict(&c, 30.), Answer::Crossed);
}

/// Five samples at no throttle in the air, at 450, are no baseline when the ground says 447: the measured change is from the
/// ground, about 50 %, and FAILS 40 %.
#[test]
fn stray_zero_throttle_samples_in_the_air_are_left_out_of_the_baseline() {
    let mut s: Vec<Sample> = (0..20).map(|i| ground(f64::from(i), 0., EARTH)).collect();
    s.extend(flight(EARTH.map(|v| v * 0.5)));
    for i in 0..5 {
        s.push(Sample { t: 400. + f64::from(i), throttle: 0., field: [300., 0., 450.], ground: false, turn: Some(heading(0.)) });
    }
    let c = compass_of(&s).unwrap();
    assert!((c.measured.unwrap() - 49.).abs() < 1., "{c:?}");
    assert_eq!(verdict(&c, 40.), Answer::Crossed);
}

/// Without the attitude: the same flight flown straight to the north. A number over the limit FAILS; one under it is Not
/// checked and says why, for in the body frame a turn and the motors are one number.
#[test]
fn without_the_attitude_a_compass_can_fail_and_never_pass() {
    let still = |motors: [f64; 3]| -> Vec<Sample> {
        let mut s: Vec<Sample> = (0..20).map(|i| Sample { turn: None, ..ground(f64::from(i), 0., EARTH) }).collect();
        s.extend(flight(motors).into_iter().map(|x| {
            let b = into_body(&heading(0.), EARTH);
            Sample { field: [0, 1, 2].map(|a| b[a] + motors[a] * x.throttle), turn: None, ..x }
        }));
        s
    };
    let c = compass_of(&still([0., 0.1 * earth_size(), 0.])).unwrap();
    assert!(!c.attitude && (c.measured.unwrap() - 9.8).abs() < 0.3, "{c:?}");
    assert_eq!(verdict(&c, 30.), Answer::NotChecked(UNTURNED.into()));
    let c = compass_of(&still([0., 0.5 * earth_size(), 0.])).unwrap();
    assert_eq!(verdict(&c, 30.), Answer::Crossed);
}

fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

/// A log armed from its first record: no sample on the ground is disarmed, so there is no motors-off baseline, though the
/// throttle was 0 there. Without the arming record the same samples are the baseline: 400 to 600 at full throttle, 50 %.
#[test]
fn armed_on_the_ground_is_no_baseline() {
    let log = |armed: bool| {
        let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
        l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
        let th = |t: f64| ((t - 2.) / 10.).clamp(0., 1.);
        l.signals.insert("CTUN.ThO".into(), every(th));
        l.signals.insert("MAG.MagX".into(), every(move |t| 400. * (1. + 0.5 * th(t))));
        l.signals.insert("MAG.MagY".into(), every(|_| 0.));
        l.signals.insert("MAG.MagZ".into(), every(|_| 0.));
        for a in ["Roll", "Pitch", "Yaw"] {
            l.signals.insert(format!("ATT.{a}"), every(|_| 0.));
        }
        if armed {
            l.signals.insert("ARM.ArmState".into(), Series { t: vec![0.], v: vec![1.] });
        }
        Flight::new(l)
    };
    let f = log(true);
    assert!(f.not_checked.iter().any(|n| n.starts_with("Compass against throttle: no motors-off samples")), "{:?} {:?}", f.not_checked, f.looks.iter().map(|l| &l.title).collect::<Vec<_>>());
    let f = log(false);
    assert!(f.looks.iter().any(|l| l.title == "The compass field changes 50 % at full throttle"), "{:?} {:?}", f.looks.iter().map(|l| &l.title).collect::<Vec<_>>(), f.not_checked);
}
