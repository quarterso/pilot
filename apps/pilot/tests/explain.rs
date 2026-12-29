//! What changed between two versions of its files, as Pilot tells Kernel and Hub through `--explain`.

use std::path::Path;

use quarter_explain::{Sort, Told};

fn told(name: &str, a: &str, b: &str) -> Told {
    quarter_explain::told_by(pilot::explain::parts, Path::new(name), a.as_bytes(), b.as_bytes()).expect("the app knows this file")
}

#[allow(dead_code)]
fn has(t: &Told, sort: Sort, what: &str, before: &str, after: &str) -> bool {
    t.lines.iter().any(|l| l.sort == sort && l.what == what && l.before == before && l.after == after)
}

#[test]
fn pilot_tells_a_flight_log() {
    let t = told("flight.csv", "time_s,alt_m\n0,0\n1,50\n2,100\n", "time_s,alt_m,roll_deg\n0,0,1\n1,50,1\n2,140,2\n3,150,2\n");
    assert_eq!((t.by.as_str(), t.headline.as_str()), ("Pilot", "1 signal differs, 1 signal added"));
    assert!(has(&t, Sort::Changed, "The flight", "2 s", "3 s") && has(&t, Sort::Changed, "alt_m", "100", "150"), "{:?}", t.lines);
}

#[test]
fn an_aircraft_says_what_a_change_does_to_how_it_flies() {
    let a = pilot::plane::doc::FIRST;
    let b = a.replace("at = [270, 0, 0]", "at = [420, 0, 0]");
    let t = told("a/survey.plane", a, &b);
    assert_eq!((t.by.as_str(), t.file.as_str()), ("Pilot", "aircraft"));
    assert!(t.headline.starts_with("1 change: "), "{}", t.headline);
    let get = |f: &str| t.lines.iter().find(|l| l.field == f).unwrap_or_else(|| panic!("{f}: {:#?}", t.lines));
    assert_eq!((get("Center, x").before.as_str(), get("Center, x").after.as_str()), ("270 mm", "420 mm"));
    assert_eq!(get("Balance, from the front").before, "413 mm");
    assert!(get("Margin").after.ends_with('%'));
    let c = a.replace("at = [270, 0, 0]", "at = [920, 0, 0]");
    let t = told("a/survey.plane", a, &c);
    assert!(t.headline.contains("Unstable in pitch"), "{}", t.headline);
    assert!(told("a/survey.plane", a, "name = 3").refused.is_some());
}

#[test]
fn a_flight_that_cannot_be_read_is_said_and_never_the_same() {
    let t = told("flight.csv", "time_s,alt_m\n0,0\n1,50\n", "time_s,alt_m\n1,0\n0,50\n");
    assert!(t.refused.is_some() && t.headline.is_empty() && t.lines.is_empty());
}

/// The same numbers at 0 to 1 s and at 320 to 321 s: nothing overlaps, so nothing was compared, and it is not "the same".
#[test]
fn flights_that_share_no_moment_are_not_called_the_same() {
    let t = told("flight.csv", "time_s,alt_m\n0,0\n1,50\n", "time_s,alt_m\n320,0\n321,50\n");
    assert!(!t.headline.contains("same") && t.headline.starts_with("Not everything was compared"), "{}", t.headline);
    // Two files of the same bytes are never set side by side, so the same flight is one that was written another way.
    let t = told("flight.csv", "time_s,alt_m\n0,0\n1,50\n", "time_s,alt_m\n0.0,0\n1.0,50.0\n");
    assert_eq!(t.headline, "The same flight");
}

/// A PX4 that was switched on at 0 and logs from `begin` s. It takes off at `up` s, is in the air for 30 s and climbs to 15 m.
fn flown(begin: u64, up: u64) -> Vec<u8> {
    use pilot::ulog::write::{data, header, info_str, msg, subscribe};
    let mut v = header(begin * 1_000_000);
    msg(&mut v, b'F', b"vehicle_land_detected:uint64_t timestamp;bool landed;");
    msg(&mut v, b'F', b"vehicle_local_position:uint64_t timestamp;float z;");
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "vehicle_local_position");
    for i in 0..500u64 {
        // Tenths of a second, counted from 10 s before the takeoff.
        let t = ((up - 10) * 10 + i) * 100_000;
        let since = i as f32 / 10. - 10.;
        let air = (100..400).contains(&i);
        data(&mut v, 0, &[&t.to_le_bytes()[..], &[u8::from(!air)]].concat());
        data(&mut v, 1, &[&t.to_le_bytes()[..], &(if air { -since.min(30. - since) } else { 0. }).to_le_bytes()].concat());
    }
    v
}

/// One mission flown twice, with takeoff 20 s and 60 s after the vehicle was switched on. From takeoff nothing differs.
#[test]
fn two_flights_of_an_autopilot_are_laid_over_each_other_at_takeoff() {
    let t = quarter_explain::told_by(pilot::explain::parts, Path::new("flight.ulg"), &flown(10, 20), &flown(50, 60)).expect("a flight log");
    assert!(!t.lines.iter().any(|l| l.field == "furthest apart" && l.before.parse::<f64>().is_ok_and(|d| d > 0.01)), "{:?}", t.lines);
    assert!(!t.headline.contains("Not everything"), "{} {:?}", t.headline, t.not_checked);
}
