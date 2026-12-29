//! The compass from a normal flight log can FAIL and never PASS; a PASS needs a heading that is not from the compass and a
//! ground that agrees with the air (qa/close-pilot-4). Every number below was worked out by hand first.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::sensors::{self, Done, HIDDEN, Kind, Limit, Sample, Seen, compass_of, heading_of, judge, trust};
use quarter_report::Verdict;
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

fn into_body(r: &[[f64; 3]; 3], e: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| r[0][j] * e[0] + r[1][j] * e[1] + r[2][j] * e[2])
}

const EARTH: [f64; 3] = [200., 0., 400.];
const SIZE: f64 = 447.213_595_499_957_9;

/// 20 motors-off samples on the ground with `pad` added to the earth's field there, then 200 in the air from 0 to full
/// throttle while it turns a full circle, the motors adding `motors` in the body at full throttle.
fn flown(pad: [f64; 3], motors: [f64; 3]) -> Vec<Sample> {
    let mut s: Vec<Sample> = (0..20).map(|i| Sample { t: f64::from(i), throttle: 0., field: into_body(&heading(0.), [0, 1, 2].map(|a| EARTH[a] + pad[a])), ground: true, turn: Some(heading(0.)) }).collect();
    s.extend((0..200).map(|i| {
        let th = f64::from(i) / 199.;
        let r = heading(f64::from(i) * 1.8);
        let b = into_body(&r, EARTH);
        Sample { t: 100. + f64::from(i), throttle: th, field: [0, 1, 2].map(|a| b[a] + motors[a] * th), ground: false, turn: Some(r) }
    }));
    s
}

/// A clean flight with a push of 10 %: from the samples alone (no heading source) it is Not checked and says why; with a
/// heading that is not from the compass and a ground that agrees with the air (0 % apart) it PASSES 30 % and FAILS 5 %.
#[test]
fn a_clean_flight_passes_only_with_a_heading_not_from_the_compass() {
    let c = compass_of(&flown([0.; 3], [0., 0.1 * SIZE, 0.])).unwrap();
    assert!(c.pad.unwrap() < 1e-6 && c.heading.is_none(), "{c:?}");
    assert_eq!(verdict(&c, 30.), Answer::NotChecked(HIDDEN.into()));
    assert_eq!(verdict(&c, 5.), Answer::Crossed);
    let c = trust(c, Some("GPS yaw".into()));
    assert!(c.no_pass.is_none() && c.heading.as_deref() == Some("GPS yaw"), "{c:?}");
    assert_eq!(verdict(&c, 30.), Answer::Held);
    assert_eq!(verdict(&c, 5.), Answer::Crossed);
}

/// Iron under the pad: the ground reads 80 more on Z (18 % of the field) and the motors add 80 on Z: 0 % measured. The air
/// gives the earth's field 80 from the ground's 520, 15.4 %, so even a GPS heading does not PASS it, and the reason names the pad.
#[test]
fn iron_under_the_pad_is_seen_from_the_air() {
    let c = compass_of(&flown([0., 0., 80.], [0., 0., 80.])).unwrap();
    assert!(c.measured.unwrap() < 1. && (c.pad.unwrap() - 80. / 200f64.hypot(480.) * 100.).abs() < 0.1, "{c:?}");
    let c = trust(c, Some("GPS yaw".into()));
    match verdict(&c, 10.) {
        Answer::NotChecked(why) => assert!(why.contains("iron is under the take-off pad"), "{why}"),
        a => panic!("{a:?} {c:?}"),
    }
}

/// A trusted heading does not lift a number without the attitude, nor one that is extrapolated.
#[test]
fn a_heading_source_does_not_lift_what_cannot_pass() {
    let s: Vec<Sample> = flown([0.; 3], [0., 0.1 * SIZE, 0.]).into_iter().map(|x| Sample { turn: None, ..x }).collect();
    let c = trust(compass_of(&s).unwrap(), Some("GPS yaw".into()));
    assert!(c.no_pass.is_some() && verdict(&c, 30.) != Answer::Held, "{c:?}");
    let s: Vec<Sample> = flown([0.; 3], [0., 0.1 * SIZE, 0.]).into_iter().filter(|x| x.throttle < 0.8).collect();
    let c = compass_of(&s).map(|c| trust(c, Some("GPS yaw".into())));
    assert!(c.as_ref().is_err() || c.as_ref().is_ok_and(|c| c.measured.is_none() && verdict(c, 30.) != Answer::Held), "{c:?}");
}

fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..400).map(|i| f64::from(i) * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

/// An ArduPilot log: on the ground for 2 s, then up to full throttle by 12 s, turning 9 degrees a second all the while. The
/// motors add 10 % of the field on Y. With `gps` the EKF3 takes its yaw from a GPS that logs one.
fn ardupilot(gps: bool, pad: f64) -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    let th = |t: f64| ((t - 2.) / 10.).clamp(0., 1.);
    let yaw = |t: f64| 9. * t;
    let field = move |t: f64, a: usize| {
        let e = if th(t) == 0. { [EARTH[0], EARTH[1], EARTH[2] + pad] } else { EARTH };
        into_body(&heading(yaw(t)), e)[a] + if a == 1 { 0.1 * SIZE * th(t) } else { 0. }
    };
    l.signals.insert("CTUN.ThO".into(), every(th));
    for (a, n) in ["MagX", "MagY", "MagZ"].iter().enumerate() {
        l.signals.insert(format!("MAG.{n}"), every(move |t| field(t, a)));
    }
    l.signals.insert("ATT.Roll".into(), every(|_| 0.));
    l.signals.insert("ATT.Pitch".into(), every(|_| 0.));
    l.signals.insert("ATT.Yaw".into(), every(move |t| yaw(t) % 360.));
    if gps {
        l.signals.insert("GPS.Yaw".into(), every(move |t| yaw(t) % 360. + 0.5));
        for (p, v) in [("AHRS_EKF_TYPE", 3.), ("EK3_SRC1_YAW", 2.), ("EK3_SRC2_YAW", 0.), ("EK3_SRC3_YAW", 0.)] {
            l.params.insert(p.into(), v);
        }
    }
    l
}

fn check(l: &FlightLog, file: &str) -> Vec<Verdict> {
    let spec = sensors::read(file).unwrap();
    sensors::verdicts(&spec, &sensors::run(&spec, l))
}

const FILE: &str = "Span: whole record\nCompass change <= 30 %\nCompass change <= 5 %\n";

/// The same flight: with the GPS heading it PASSES 30 % and FAILS 5 %; without it, Not checked and a FAIL. A source set that
/// falls back on the compass, or a GPS yaw of 0 (none) at one sample, takes the PASS away. Iron under the pad does too.
#[test]
fn an_ardupilot_log_passes_only_with_gps_yaw() {
    let words = |v: &[Verdict]| v.iter().map(|v| v.answer.word()).collect::<Vec<_>>();
    let v = check(&ardupilot(true, 0.), FILE);
    assert_eq!(words(&v), ["PASS", "FAIL"], "{v:?}");
    let v = check(&ardupilot(false, 0.), FILE);
    assert_eq!(words(&v), ["Not checked", "FAIL"], "{v:?}");
    assert!(v[0].answer.why().contains("cannot rule out hidden interference"), "{v:?}");
    let mut l = ardupilot(true, 0.);
    l.params.insert("EK3_SRC2_YAW".into(), 3.);
    assert_eq!(words(&check(&l, FILE)), ["Not checked", "FAIL"]);
    let mut l = ardupilot(true, 0.);
    l.signals.get_mut("GPS.Yaw").unwrap().v[200] = 0.;
    assert_eq!(words(&check(&l, FILE)), ["Not checked", "FAIL"]);
    let v = check(&ardupilot(true, 80.), FILE);
    assert!(words(&v)[0] == "Not checked" && v[0].answer.why().contains("take-off pad"), "{v:?}");
}

/// The page of a flight says the same: under 30 % from a normal log proves nothing, and with the GPS heading it says nothing.
#[test]
fn the_flight_page_says_a_normal_log_proves_nothing() {
    let f = Flight::new(ardupilot(false, 0.));
    assert!(f.not_checked.iter().any(|n| n.starts_with("Compass at full throttle") && n.contains(HIDDEN)), "{:?}", f.not_checked);
    let f = Flight::new(ardupilot(true, 0.));
    assert!(!f.not_checked.iter().any(|n| n.starts_with("Compass")), "{:?}", f.not_checked);
}

/// PX4: every estimator must report GPS yaw and no magnetometer all through the span.
#[test]
fn px4_flags_name_the_heading() {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    for (n, v) in [("cs_gps_yaw", 1.), ("cs_mag_hdg", 0.), ("cs_mag_3d", 0.)] {
        l.signals.insert(format!("estimator_status_flags.{n}"), every(move |_| v));
    }
    assert!(heading_of(&l, (0., 39.)).is_some_and(|h| h.contains("estimator_status_flags")));
    let mut one = l.clone();
    one.signals.get_mut("estimator_status_flags.cs_mag_hdg").unwrap().v[100] = 1.;
    assert_eq!(heading_of(&one, (0., 39.)), None);
    let mut two = l.clone();
    two.signals.insert("estimator_status_flags_1.cs_gps_yaw".into(), every(|_| 0.));
    assert_eq!(heading_of(&two, (0., 39.)), None);
    l.signals.remove("estimator_status_flags.cs_mag_3d");
    assert_eq!(heading_of(&l, (0., 39.)), None);
}
