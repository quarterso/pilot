//! Independent re-check of the compass as a vector (qa/close-pilot-3). Tests that fail name a confirmed break.

use pilot::sensors::{self, Done, Kind, Limit, Sample, Seen, compass_of, judge};
use quarter_report::limits::Answer;

fn verdict(c: &sensors::Compass, limit: f64) -> Answer {
    let d = Done { kind: Kind::Compass, sensor: "MAG".into(), of: "", found: Ok(Seen::Compass(c.clone(), "CTUN.ThO".into())) };
    judge(&Limit { kind: Kind::Compass, bound: limit, allowed: None }, &d, true).answer
}

/// From the body to the earth, level, turned to `deg` east of north.
fn heading(deg: f64) -> [[f64; 3]; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]]
}

fn into_body(r: &[[f64; 3]; 3], e: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| r[0][j] * e[0] + r[1][j] * e[1] + r[2][j] * e[2])
}

const EARTH: [f64; 3] = [200., 0., 400.];
const SIZE: f64 = 447.213_595_499_957_9;

fn ground(n: usize, field: [f64; 3]) -> Vec<Sample> {
    (0..n).map(|i| Sample { t: i as f64, throttle: 0., field, ground: true, turn: Some(heading(0.)) }).collect()
}

/// A vehicle that points north all the time. At full throttle the motors add `side` on Y of the body, in proportion to the
/// throttle. The autopilot's heading (`turn_of`) is what the log's ATT would say.
fn flown(side: f64, turn_of: impl Fn(f64) -> f64) -> Vec<Sample> {
    (0..200)
        .map(|i| {
            let th = f64::from(i) / 199.;
            let field = [EARTH[0], side * th, EARTH[2]];
            Sample { t: 100. + f64::from(i), throttle: th, field, ground: false, turn: Some(heading(turn_of(th))) }
        })
        .collect()
}

/// The admitted weakness, made real. The motors push 240 on Y: 54 % of the earth's 447, a FAIL by compassmot. A compass-based
/// heading swings to put the body's field back to the north (-atan(240/200) = -50 degrees), and the earth's field turned into
/// the body with that heading hides most of the push: the check measures 25 % and PASSES. The attitude is the autopilot's own
/// and says nothing of how it got its yaw, so the number is no proof. It must not PASS: Not checked, or a FAIL.
#[test]
fn a_heading_that_followed_the_interference_is_not_a_pass() {
    let side = 240.;
    let mut s = ground(20, EARTH);
    s.extend(flown(side, |th| -(side * th / EARTH[0]).atan().to_degrees()));
    let c = compass_of(&s).unwrap();
    let true_pct = side / SIZE * 100.;
    let v = verdict(&c, 30.);
    assert!(v != Answer::Held, "the push is {true_pct:.0} % but the check says {:.1} % and holds: {c:?}", c.measured.unwrap());
}

/// Same with a push that is 45 % of the field.
#[test]
fn a_smaller_hidden_push_of_45_percent_is_not_a_pass() {
    let side = 200.;
    let mut s = ground(20, EARTH);
    s.extend(flown(side, |th| -(side * th / EARTH[0]).atan().to_degrees()));
    let c = compass_of(&s).unwrap();
    assert!(verdict(&c, 30.) != Answer::Held, "{c:?}");
}

/// The take-off pad has iron under it: the motors-off field on the ground (before and after, the same pad, so the times agree)
/// reads 80 higher on Z than the air does. The motors add the same 80 on Z at full throttle, and the two cancel: 0 % measured,
/// PASS, though the airframe's push is 18 % and the ground read is the one that is wrong. One pad cannot be told from a
/// clean one by the times agreeing. The air's own field at low throttle (the climb-out) could be held against the ground.
#[test]
fn iron_under_the_pad_that_cancels_the_motors_is_not_a_pass() {
    let mut s = ground(20, [EARTH[0], 0., EARTH[2] + 80.]);
    s.extend((0..200).map(|i| {
        let th = f64::from(i) / 199.;
        Sample { t: 100. + f64::from(i), throttle: th, field: [EARTH[0], 0., EARTH[2] + 80. * th], ground: false, turn: Some(heading(0.)) }
    }));
    s.extend((0..20).map(|i| Sample { t: 400. + f64::from(i), ..ground(1, [EARTH[0], 0., EARTH[2] + 80.])[0] }));
    let c = compass_of(&s).unwrap();
    assert!(verdict(&c, 10.) != Answer::Held, "{c:?}");
}

/// Units: the same flight in gauss, milligauss and microtesla gives one number.
#[test]
fn the_unit_of_the_field_does_not_change_the_answer() {
    let make = |k: f64| {
        let mut s = ground(20, EARTH.map(|v| v * k));
        s.extend(flown(100., |_| 0.).into_iter().map(|x| Sample { field: x.field.map(|v| v * k), ..x }));
        compass_of(&s).unwrap().measured.unwrap()
    };
    let (a, b, c) = (make(1e-3), make(1.), make(1e3));
    assert!((a - b).abs() < 1e-6 && (b - c).abs() < 1e-6, "{a} {b} {c}");
    let _ = into_body;
}
