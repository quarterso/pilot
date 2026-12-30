//! A motor with no thrust data: the flight is said once to be not worked out, and nothing of a flight is told.

use pilot::rocket::fly::{self, Grade, NOT_WORKED_OUT};
use pilot::rocket::{ork, ready};

#[test]
fn with_no_thrust_data_nothing_of_a_flight_is_told() {
    let file = ork::open(ork::FIRST.as_bytes()).unwrap();
    let (r, mut motors, i, l) = ready(&file);
    let mut m = motors.swap_remove(i);
    (m.curve, m.propellant, m.total) = (vec![(0., 0.), (0.001, 0.)], 0., 0.);
    let t = fly::fly(&r, &m, &l);
    assert!(t.points.is_empty() && t.eject.is_none() && t.stable.is_some(), "{t:?}");
    let c = fly::check(&r, &m, &l, &t);
    assert_eq!(c.iter().filter(|c| c.title == NOT_WORKED_OUT).count(), 1, "{c:#?}");
    assert!(c.iter().all(|c| c.grade != Grade::Stop), "{c:#?}");
    for word in ["rod", "thrust-to-weight", "arachute", "anding", "delay"] {
        assert!(c.iter().all(|c| !c.title.contains(word)), "{word}: {c:#?}");
    }
}
