//! A limit for one flight mode. The motors may work harder in the climb by hand than in the survey, and a limit for the survey is
//! not about the climb.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, extras, limits, written};
use pilot::day_out;
use pilot::ulog::write::{data, header, info_str, msg, subscribe};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(log: Vec<u8>, text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-day-modes-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    std::fs::write(f.0.join("a.ulg"), log).unwrap();
    day(&f.0, limits(text).unwrap()).unwrap()
}

/// 60 s with ten samples a second, in the air from 10 to 50 s: Takeoff, Mission from 15 to 25 s, Position, Mission from 35 to
/// 45 s, Return.
fn px4(motor: fn(f64) -> f32) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "vehicle_status:uint64_t timestamp;uint8_t nav_state;", "actuator_motors:uint64_t timestamp;float[1] control;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    for (i, n) in ["vehicle_land_detected", "vehicle_status", "actuator_motors"].iter().enumerate() {
        subscribe(&mut v, 0, i as u16, n);
    }
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let mode: u8 = if t < 15. { 17 } else if t < 25. { 3 } else if t < 35. { 2 } else if t < 45. { 3 } else { 5 };
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        data(&mut v, 1, &[&stamp[..], &[mode]].concat());
        data(&mut v, 2, &[&stamp[..], &motor(t).to_le_bytes()[..]].concat());
    }
    v
}

/// 0.98 in the climb, and 0.8 after it.
fn climb(t: f64) -> f32 {
    if t < 13. { 0.98 } else { 0.8 }
}

/// The same, and 0.9 for half a second in the second stretch of the mission.
fn gust(t: f64) -> f32 {
    if (40. ..40.5).contains(&t) { 0.9 } else { climb(t) }
}

#[test]
fn a_limit_in_mission_is_not_about_the_climb() {
    let text = "actuator_motors.control[0] max <= 0.85 in Mission\nactuator_motors.control[0] max <= 0.85 no unit";
    let d = held(px4(climb), text);
    assert_eq!((&d.verdicts[0].answer, &d.verdicts[1].answer), (&Answer::Held, &Answer::Crossed), "{:?}", d.verdicts);
    let words = day_out::words(&d);
    assert!(words.contains("in Mission for 20.0 s, 2 stretches"), "{words}");
    let j = day_out::json(&d);
    assert_eq!((j["limits"][0]["in_mode"]["mode"].as_str(), j["limits"][0]["in_mode"]["stretches"].as_u64()), (Some("Mission"), Some(2)));
    assert!(j["limits"][1]["in_mode"].is_null(), "{j}");
}

#[test]
fn the_second_stretch_counts_too() {
    let d = held(px4(gust), "actuator_motors.control[0] max <= 0.85 no unit in mission\nactuator_motors.control[0] max <= 0.85 no unit for 1 s in Mission\nactuator_motors.control[0] max <= 0.85 no unit in Mission for 0.2 s");
    let v = &d.verdicts[0];
    assert!(v.answer == Answer::Crossed && v.at == Some(40.) && v.crossings.len() == 1, "{v:?}");
    // Half a second beyond it: 1 s allows that, and 0.2 s does not.
    assert_eq!((&d.verdicts[1].answer, &d.verdicts[2].answer), (&Answer::Held, &Answer::Crossed), "{:?}", d.verdicts);
    assert!(day_out::words(&d).contains("In Mission for 20.0 s, 2 stretches."), "{}", day_out::words(&d));
}

#[test]
fn a_mode_that_was_never_flown_is_not_checked() {
    let d = held(px4(climb), "actuator_motors.control[0] max <= 0.85 in Orbit");
    assert!(matches!(&d.verdicts[0].answer, Answer::NotChecked(w) if w.contains("never in Orbit") && w.contains("Its modes are: Takeoff, Mission, Position, Return.")), "{:?}", d.verdicts);
    assert_eq!(d.exit(), 5);
}

#[test]
fn the_mode_is_read_only_behind_the_limit() {
    assert_eq!(extras("Altitude max <= 50 m in Position slow"), (Some("Position slow".to_string()), None, "Altitude max <= 50 m"));
    assert_eq!(extras("Roll -30..30 deg for 2 s in Mission"), (Some("Mission".to_string()), Some(2.), "Roll -30..30 deg"));
    assert_eq!(extras("Roll -30..30 deg in Mission for 2 s"), (Some("Mission".to_string()), Some(2.), "Roll -30..30 deg"));
    assert_eq!(extras("air in tank <= 5 V"), (None, None, "air in tank <= 5 V"));
    // Two modes in one line are no limit that anybody can mean.
    assert_eq!(written("in Loiter: Altitude max <= 50 m in Mission").bad.len(), 1);
}
