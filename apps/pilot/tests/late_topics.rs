//! The topics of a flight log begin and end at different moments. A signal that is there from takeoff to landing gets an
//! answer, and one that lacks a part of the flight does not.

mod round9_common;
use pilot::ulog::write::{data, header, info_str, msg, subscribe};
use round9_common::*;

/// 30 s of a PX4, 10 samples a second. In the air from 10 s to 25 s. The receiver has 12 satellites, or `low` of them at 9 s,
/// and is in the log in the seconds `from` to `to`. The angle follows its setpoint to 0.01 rad, 0.573 degrees, and the
/// setpoint begins 7 s after the angle.
fn px4(from: u64, to: u64, low: f32) -> Vec<u8> {
    let mut v = header(0);
    msg(&mut v, b'F', b"vehicle_land_detected:uint64_t timestamp;bool landed;");
    msg(&mut v, b'F', b"sensor_gps:uint64_t timestamp;float satellites_used;");
    msg(&mut v, b'F', b"angle:uint64_t timestamp;float roll;");
    msg(&mut v, b'F', b"angle_setpoint:uint64_t timestamp;float roll;");
    info_str(&mut v, "sys_name", "PX4");
    for (id, name) in [(0, "vehicle_land_detected"), (1, "sensor_gps"), (2, "angle"), (3, "angle_setpoint")] {
        subscribe(&mut v, 0, id, name);
    }
    for i in 0..=300u64 {
        let stamp = (1_000_000 + i * 100_000).to_le_bytes();
        let one = |x: f32| [&stamp[..], &x.to_le_bytes()[..]].concat();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(100..250).contains(&i))]].concat());
        if (from * 10..=to * 10).contains(&i) {
            data(&mut v, 1, &one(if i == 90 { low } else { 12. }));
        }
        data(&mut v, 2, &one(0.01));
        if i >= 70 {
            data(&mut v, 3, &one(0.));
        }
    }
    v
}

const GPS: &str = "Receiver: GPS | satellites = sensor_gps.satellites_used\nSpan: whole record\nSatellites >= 10\n";

/// The code, the words and the JSON of a check of that log.
fn sheet(cmd: &str, log: &[u8], text: &str) -> (Option<i32>, String, serde_json::Value) {
    let d = folder();
    std::fs::write(d.join("a.ulg"), log).unwrap();
    put(&d, &[(&format!("{cmd}.txt"), text)]);
    once(&d, &[cmd], &["a.ulg"])
}

#[test]
fn a_receiver_that_is_there_for_the_flight_is_judged() {
    // From 8 s to 27 s: nothing of the flight is missing.
    let (code, words, j) = sheet("gps", &px4(8, 27, 12.), GPS);
    assert_eq!(code, Some(0), "{words}");
    let said = "The flight is covered. Not in the log, on the ground: sensor_gps.satellites_used before 8 s and after 27 s.";
    assert!(words.contains(said), "{words}");
    assert!(j["summary"].as_str().unwrap().contains(said), "{j}");
    // Too few on the ground were seen in the record, so they still count.
    assert_eq!(sheet("gps", &px4(8, 27, 6.), GPS).0, Some(3));
    // All of the record: nothing to say.
    let (code, words, _) = sheet("gps", &px4(0, 30, 12.), GPS);
    assert_eq!(code, Some(0), "{words}");
    assert!(!words.contains("The flight is covered"), "{words}");
}

#[test]
fn a_receiver_that_lacks_a_part_of_the_flight_does_not_pass() {
    // It begins 2 s after the takeoff, or stops 5 s before the landing.
    for (from, to) in [(12, 30), (0, 20), (12, 20)] {
        let (code, words, _) = sheet("gps", &px4(from, to, 12.), GPS);
        assert_eq!(code, Some(5), "{from} to {to}: {words}");
        assert!(!words.contains("The flight is covered"), "{from} to {to}: {words}");
    }
}

#[test]
fn an_angle_whose_setpoint_begins_before_the_takeoff_is_judged() {
    let text = |most: &str| format!("Axis: Roll | measured = angle.roll, rad | setpoint = angle_setpoint.roll, rad\nSpan: whole record\nWorst error <= {most} deg\n");
    let log = px4(0, 30, 12.);
    let (code, words, _) = sheet("track", &log, &text("1"));
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("angle_setpoint.roll before 7 s"), "{words}");
    // 0.573 degrees are more than half a degree.
    assert_eq!(sheet("track", &log, &text("0.5")).0, Some(3));
}

#[test]
fn find_answers_for_the_flight() {
    let ask = |log: &[u8]| {
        let d = folder();
        put(&d, &[("logs/note.txt", "x\n")]);
        std::fs::write(d.join("logs/a.ulg"), log).unwrap();
        once(&d, &["find"], &["logs", "--where", "sensor_gps.satellites_used < 10"])
    };
    let (code, words, j) = ask(&px4(8, 27, 12.));
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["flights"][0]["answer"], "no");
    close(&j["flights"][0]["from_s"], 8., 1e-6);
    close(&j["flights"][0]["to_s"], 27., 1e-6);
    let (code, words, j) = ask(&px4(12, 30, 12.));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["flights"][0]["answer"], "not checked");
    let (_, _, j) = ask(&px4(8, 27, 6.));
    assert_eq!(j["flights"][0]["answer"], "FOUND");
}
