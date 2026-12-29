//! Four faults that once read as "fine", or named the wrong autopilot, or put an event at the wrong time. Each has a case here
//! that was worked out by hand. The fourth, the compass at full throttle, is in tests/sensors.rs.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series, read_bytes};
use pilot::ulog::write::{data, header, msg, param, subscribe};

/// Ten samples a second from 0 to 59.9 s, those that `keep` allows.
fn series(keep: impl Fn(f64) -> bool, f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..600).map(|i| f64::from(i) / 10.).filter(|t| keep(*t)).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

/// An ArduPilot copter that hangs level, with this setpoint for both angles.
fn copter(want: impl Fn() -> Series) -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    for a in ["Roll", "Pitch"] {
        l.signals.insert(format!("ATT.{a}"), series(|_| true, |_| 0.));
        l.signals.insert(format!("ATT.Des{a}"), want());
    }
    l
}

fn tracking(f: &Flight) -> Vec<&str> {
    f.not_checked.iter().map(String::as_str).filter(|n| n.starts_with("Attitude tracking")).collect()
}

fn off(f: &Flight) -> Vec<&str> {
    f.looks.iter().map(|l| l.title.as_str()).filter(|t| t.starts_with("Attitude tracking")).collect()
}

// Fault 1. The setpoint stops at 30 s and the angle goes on to 59.9 s. 29.9 s are missing: they are said, and are not a zero error.
#[test]
fn a_setpoint_that_stops_is_said_and_not_on_target() {
    let f = Flight::new(copter(|| series(|t| t <= 30., |_| 0.)));
    assert_eq!(tracking(&f), ["Attitude tracking: setpoint missing for 30 s from 30 s (roll and pitch)."]);
    // The other way round: it begins at 20 s.
    let f = Flight::new(copter(|| series(|t| t >= 20., |_| 0.)));
    assert_eq!(tracking(&f), ["Attitude tracking: setpoint missing for 20 s from 0 s (roll and pitch)."]);
    // One that is there all the time leaves nothing open.
    let f = Flight::new(copter(|| series(|_| true, |_| 0.)));
    assert!(tracking(&f).is_empty() && off(&f).is_empty(), "{:?} {:?}", f.not_checked, f.looks);
}

// A hole from 20 to 30 s between a setpoint of 0 and one of 40, with the vehicle at 0 before 30 s and at 40 after it. A line drawn
// over the hole would be up to 40 off for ten seconds. Nobody knows it: no finding, and 10 s missing. Values that are no number
// are a hole as well.
#[test]
fn a_hole_in_the_setpoint_is_neither_on_nor_off_target() {
    let step = |t: f64| if t < 25. { 0. } else { 40. };
    let holed = |l: &mut FlightLog| {
        for a in ["Roll", "Pitch"] {
            l.signals.insert(format!("ATT.{a}"), series(|_| true, |t| if t < 30. { 0. } else { 40. }));
        }
    };
    let mut l = copter(|| series(|t| !(t > 20. && t < 30.), step));
    holed(&mut l);
    let f = Flight::new(l);
    assert_eq!(tracking(&f), ["Attitude tracking: setpoint missing for 10 s from 20 s (roll and pitch)."]);
    assert!(off(&f).is_empty(), "{:?}", off(&f));
    let mut l = copter(|| series(|_| true, |t| if t > 20. && t < 30. { f64::NAN } else { step(t) }));
    holed(&mut l);
    let f = Flight::new(l);
    assert_eq!(tracking(&f), ["Attitude tracking: setpoint missing for 10 s from 20 s (roll and pitch)."]);
    // What is off its setpoint where there is one is still found: 20 off from 40 s on, 19.9 s of it.
    let mut l = copter(|| series(|t| !(t > 20. && t < 30.), |_| 0.));
    l.signals.insert("ATT.Roll".into(), series(|_| true, |t| if t < 40. { 0. } else { 20. }));
    let f = Flight::new(l);
    assert_eq!(off(&f), ["Attitude tracking: roll off its setpoint for 19.9 s"]);
    // One angle with no setpoint at all, beside one that has it.
    let mut l = copter(|| series(|_| true, |_| 0.));
    l.signals.remove("ATT.DesPitch");
    assert_eq!(tracking(&Flight::new(l)), ["Attitude tracking: angle or setpoint not in this log (pitch)."]);
}

// In Acro (PX4 mode 10) nobody asks for an angle, so its setpoint stops there and nothing is missing. After it, from 30 s on, it is.
#[test]
fn a_mode_without_an_angle_setpoint_misses_none() {
    let fly = |back: f64| {
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        l.params.insert("MAV_TYPE".into(), 2.);
        l.signals.insert("vehicle_status.nav_state".into(), series(|_| true, |t| if (20. ..30.).contains(&t) { 10. } else { 15. }));
        l.signals.insert("vehicle_land_detected.landed".into(), series(|_| true, |t| f64::from(!(5. ..55.).contains(&t))));
        for a in ["roll", "pitch"] {
            l.signals.insert(format!("vehicle_attitude.{a}, °"), series(|_| true, |_| 0.));
            // Before the takeoff and after the landing there is none either, and nobody misses it.
            l.signals.insert(format!("vehicle_attitude_setpoint.{a}, °"), series(|t| (t >= 5. && t < 20.) || (t >= back && t < 55.), |_| 0.));
        }
        Flight::new(l)
    };
    assert!(tracking(&fly(30.)).is_empty(), "{:?}", fly(30.).not_checked);
    assert_eq!(tracking(&fly(40.)), ["Attitude tracking: setpoint missing for 10 s from 30 s (roll and pitch)."]);
}

// Fault 2. Five satellites for a minute, under the six that are used when the log names no limit.
#[test]
fn an_ardupilot_log_is_not_held_against_a_px4_default() {
    let sats = |stack: &'static str, name: &str, set: Option<f64>| {
        let mut l = FlightLog { stack, ..FlightLog::default() };
        l.signals.insert(name.into(), series(|_| true, |_| 5.));
        l.params.extend(set.map(|v| ("EKF2_REQ_NSATS".to_string(), v)));
        let f = Flight::new(l);
        assert!(stack == "PX4" || f.not_checked.iter().chain(f.looks.iter().map(|l| &l.detail)).all(|w| !w.contains("PX4") && !w.contains("EKF2")), "{:?} {:?}", f.looks, f.not_checked);
        f.looks.into_iter().find(|l| l.title.starts_with("Too few satellites")).map(|l| l.detail)
    };
    let own = "Fewer than 6. This limit is assumed by Pilot, because the";
    assert_eq!(sats("ArduPilot", "GPS.NSats", None).unwrap(), format!("{own} ArduPilot log names no limit for it."));
    assert_eq!(sats("", "GPS.NSats", None).unwrap(), format!("{own} log names no limit for it."));
    assert_eq!(sats("PX4", "vehicle_gps_position.satellites_used", None).unwrap(), "Fewer than 6. This limit is assumed, the PX4 default.");
    assert_eq!(sats("PX4", "vehicle_gps_position.satellites_used", Some(8.)).unwrap(), "Fewer than 8. This limit is from the vehicle's EKF2_REQ_NSATS.");
}

/// 100 samples of a height, 0.1 s apart from 1.0 s on. Behind sample `far` comes one with a time 2^42 µs ahead, 51 days. Behind
/// each sample in `out` comes a dropout of 120 ms, and behind each in `set` a parameter that changed.
fn px4(far: Option<u64>, out: &[u64], set: &[u64]) -> Vec<u8> {
    let mut v = header(1_000_000);
    msg(&mut v, b'F', b"baro:uint64_t timestamp;float alt;");
    param(&mut v, "MC_ROLL_P", 6.5);
    subscribe(&mut v, 0, 1, "baro");
    let row = |v: &mut Vec<u8>, t: u64| data(v, 1, &[&t.to_le_bytes()[..], &1f32.to_le_bytes()[..]].concat());
    for i in 0..100 {
        row(&mut v, 1_000_000 + i * 100_000);
        if far == Some(i) {
            row(&mut v, 1 << 42);
        }
        if out.contains(&i) {
            msg(&mut v, b'O', &120u16.to_le_bytes());
        }
        if set.contains(&i) {
            param(&mut v, "MC_ROLL_P", 7. + i as f32);
        }
    }
    v
}

// Fault 3. Dropouts behind samples 10, 40, 41 and 99, at 2.0, 5.0, 5.1 and 10.9 s, and a changed parameter behind samples 40 and
// 70, at 5.0 and 8.0 s. The damaged message comes right before the second dropout. Every time is the one of the log without it.
#[test]
fn one_time_far_ahead_does_not_move_the_dropouts_after_it() {
    let read = |far| {
        let l = read_bytes(&px4(far, &[10, 40, 41, 99], &[40, 70]), None).unwrap();
        (l.gaps.iter().map(|g| (g.t * 10.).round() / 10.).collect::<Vec<_>>(), l.changed.iter().map(|c| (c.t * 10.).round() / 10.).collect::<Vec<_>>())
    };
    let whole = (vec![2., 5., 5.1, 10.9], vec![5., 8.]);
    assert_eq!(read(None), whole);
    for far in [0, 9, 10, 39, 40, 98, 99] {
        assert_eq!(read(Some(far)), whole, "damaged behind sample {far}");
    }
}

// A silence of ten seconds is true when the next messages come from behind it: a dropout there is at the time after the silence.
#[test]
fn a_true_silence_still_moves_the_clock() {
    let mut v = header(1_000_000);
    msg(&mut v, b'F', b"baro:uint64_t timestamp;float alt;");
    subscribe(&mut v, 0, 1, "baro");
    for t in [1_000_000u64, 1_100_000, 11_000_000] {
        data(&mut v, 1, &[&t.to_le_bytes()[..], &1f32.to_le_bytes()[..]].concat());
    }
    msg(&mut v, b'O', &120u16.to_le_bytes());
    data(&mut v, 1, &[&11_100_000u64.to_le_bytes()[..], &1f32.to_le_bytes()[..]].concat());
    msg(&mut v, b'O', &120u16.to_le_bytes());
    let l = read_bytes(&v, None).unwrap();
    assert_eq!(l.gaps.iter().map(|g| (g.t * 10.).round() / 10.).collect::<Vec<_>>(), [11., 11.1]);
}
