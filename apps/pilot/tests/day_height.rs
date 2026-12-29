//! What height is, and what stands behind a limit that held: the resets of the autopilot, a second flight from another
//! place, a height that stands still, a second way to know it, a takeoff inside a gap, and samples that were lost.

use std::path::PathBuf;

use pilot::dataflash::write::{fmt, message};
use pilot::day::{day, limits, Answer, Day};
use pilot::day_out;
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-height-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    files.iter().for_each(|(n, b)| std::fs::write(f.0.join(n), b).unwrap());
    day(&f.0, limits(text).unwrap()).unwrap()
}

fn answers(d: &Day) -> Vec<(Option<f64>, Answer)> {
    d.verdicts.iter().map(|v| (v.value, v.answer.clone())).collect()
}

#[track_caller]
fn open_because(a: &Answer, word: &str) {
    assert!(matches!(a, Answer::NotChecked(w) if w.contains(word)), "{word}: {a:?}");
}

type Row<'a> = &'a dyn Fn(f64) -> Option<Vec<u8>>;

/// A PX4 log, ten times a second: the topics with their fields behind the time, and a row for each time they have one.
fn px4(seconds: f64, topics: &[(&str, &str, Row)]) -> Vec<u8> {
    let mut v = header(0);
    for (n, f, _) in topics {
        msg(&mut v, b'F', format!("{n}:uint64_t timestamp;{f}").as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "MAV_TYPE", 2.);
    topics.iter().enumerate().for_each(|(i, t)| subscribe(&mut v, 0, i as u16, t.0));
    for i in 0..=(seconds * 10.) as u64 {
        for (id, (_, _, row)) in topics.iter().enumerate() {
            if let Some(b) = row(i as f64 / 10.) {
                data(&mut v, id as u16, &[&(i * 100_000).to_le_bytes()[..], &b].concat());
            }
        }
    }
    v
}

fn f(x: &[f64]) -> Vec<u8> {
    x.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect()
}

const LAND: (&str, &str) = ("vehicle_land_detected", "bool landed;");
const PLACE: (&str, &str) = ("vehicle_local_position", "float x;float y;float z;float vx;float vy;float vz;uint8_t z_reset_counter;float delta_z;float dist_bottom;bool dist_bottom_valid;");
const PACK: (&str, &str) = ("battery_status", "float voltage_v;");

/// A row of the position: height, speed upwards, resets so far and the size of the last, and what the distance sensor says.
fn place(h: f64, up: f64, n: u8, delta: f64, bottom: Option<f64>) -> Option<Vec<u8>> {
    Some([f(&[0., 0., -h, 1., 2., -up]), vec![n], f(&[delta]), f(&[bottom.unwrap_or(0.)]), vec![u8::from(bottom.is_some())]].concat())
}

/// Up to `top` from 10 to 20 s, and down from 40 to 50 s.
fn hill(t: f64, top: f64) -> f64 {
    top * ((t - 10.) / 10.).clamp(0., 1.) * ((50. - t) / 10.).clamp(0., 1.)
}

fn up(t: f64) -> Option<Vec<u8>> {
    Some(vec![u8::from(!(t >= 10. && t < 50.))])
}

#[test]
fn a_takeoff_inside_a_gap_is_not_seen() {
    let log = |from: f64, to: f64| {
        let there = move |t: f64| t <= from || t >= to;
        let h = |t: f64| if t < 30. { ((t - 10.) * 2.5).max(0.) } else { ((50. - t) * 2.5).clamp(0., 50.) };
        px4(60., &[(LAND.0, LAND.1, &|t| there(t).then(|| up(t)).flatten()), (PLACE.0, PLACE.1, &|t| there(t).then(|| place(h(t) + t / 1e3, 1. + t / 1e3, 0, 0., None)).flatten()), (PACK.0, PACK.1, &|t| there(t).then(|| f(&[15. - t / 100.])))])
    };
    let text = "Height highest <= 40 m\nBattery stays >= 14 V\nBattery stays >= 14.6 V";
    let a = answers(&held(&[("a.ulg", log(9.9, 18.)), ("b.ulg", log(2., 7.))], text));
    open_because(&a[0].1, "takeoff altitude is unknown");
    open_because(&a[2].1, "gap of 8.1 s starting at 9.9 s");
    assert_eq!(a[4].1, Answer::Crossed, "what was crossed stays crossed");
    // A gap on the ground, long before the takeoff, hides nothing.
    assert!(a[1].1 == Answer::Crossed && (a[1].0.unwrap() - 50.).abs() < 0.1 && a[3].1 == Answer::Held, "{a:?}");
}

/// Up to 30 m. At 25 s the autopilot sets its height 10 m lower.
#[test]
fn a_reset_of_height_is_not_a_descent() {
    let log = |size: f64, steps: u8, at: f64| px4(60., &[(LAND.0, LAND.1, &|t| up(t)), (PLACE.0, PLACE.1, &move |t| {
        let h = if at < 10. { hill(t, 30.) } else { hill(t, 30. / 20. * (t - 10.).clamp(0., 20.)) };
        if t < at { place(h, 0.01 * t.sin(), 255, 0., None) } else { place(h - size, 0.01 * t.sin(), steps.wrapping_sub(1), size, None) }
    })]);
    let d = held(&[("1.ulg", log(10., 1, 25.))], "Height highest <= 25 m\nHeight highest <= 40 m\nHeight highest <= 15 m");
    let a = answers(&d);
    open_because(&a[0].1, "reset its altitude");
    assert!(a[1].1 == Answer::Held && a[2].1 == Answer::Crossed, "{a:?}");
    let words = day_out::words(&d);
    assert!(words.contains("reset its altitude estimate by 10 m at 25.0 s"), "{words}");
    // Two resets between two samples: the log has the size of the last one only.
    open_because(&answers(&held(&[("1.ulg", log(10., 2, 25.))], "Height highest <= 40 m"))[0].1, "more than once between two samples");
    // On the ground, before the takeoff, it changes nothing.
    let d = held(&[("1.ulg", log(10., 1, 5.))], "Height highest <= 31 m");
    assert!(answers(&d)[0].1 == Answer::Held && (answers(&d)[0].0.unwrap() - 30.).abs() < 0.1 && !day_out::words(&d).contains("reset its altitude"), "{}", day_out::words(&d));
}

/// Two flights in one log: the second one begins 40 m further down and climbs 130 m.
#[test]
fn every_flight_counts_its_height_from_its_own_place() {
    let log = |off: bool, back: f64| px4(130., &[
        (LAND.0, LAND.1, &|t| if t < 60. { up(t) } else { up(t - 60.) }),
        ("vehicle_status", "uint8_t arming_state;", &move |t| Some(vec![if off && t > 52. && t < 65. { 1 } else { 2 }])),
        (PLACE.0, PLACE.1, &move |t| place(if t < 55. { hill(t, 50.) } else { back + hill(t - 60., 130.) }, 0.01 * t.sin(), 0, 0., None)),
    ]);
    let d = held(&[("1.ulg", log(true, -40.)), ("2.ulg", log(false, -40.)), ("3.ulg", log(false, -0.5))], "Height highest <= 120 m\nHeight highest <= 140 m");
    let a = answers(&d);
    assert!(a[0].1 == Answer::Crossed && (a[0].0.unwrap() - 130.).abs() < 0.1, "{a:?}");
    // Never switched off: a landing detector that was wrong in the air would look the same.
    open_because(&a[1].1, "from the takeoff of each flight");
    assert!(a[2].1 == Answer::Crossed && a[3..].iter().all(|a| a.1 == Answer::Held), "{a:?}");
    assert!(day_out::words(&d).contains("took off 40 m lower"), "{}", day_out::words(&d));
}

#[test]
fn a_height_that_stands_still_is_not_believed() {
    // A plane: its barometer stops at 60 s, and the GPS goes on climbing.
    let plane = |climb: f32| {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 1, 11 + 64, "MSG", "QZ", "TimeUS,Message");
        fmt(&mut v, 2, 11 + 1, "STAT", "QB", "TimeUS,isFlying");
        fmt(&mut v, 3, 11 + 4, "BARO", "Qf", "TimeUS,Alt");
        fmt(&mut v, 4, 11 + 9, "GPS", "QBff", "TimeUS,NSats,Spd,VZ");
        let mut m = b"ArduPlane V4.4.4 (16b78382)".to_vec();
        m.resize(64, 0);
        message(&mut v, 1, &[1u64.to_le_bytes().to_vec(), m].concat());
        for i in 0..=1500u64 {
            let (t, b) = (i as f32 / 10., (i * 100_000).to_le_bytes());
            let flying = (10. ..140.).contains(&t);
            message(&mut v, 2, &[&b[..], &[u8::from(flying)]].concat());
            message(&mut v, 3, &[&b[..], &(if t > 60. && flying { 40. } else if flying { (t - 10.) * 0.8 } else { 0. }).to_le_bytes()].concat());
            message(&mut v, 4, &[&b[..], &[12], &(15. + t.sin()).to_le_bytes(), &(if t < 60. { -0.8 } else { -climb } + 0.02 * t.sin()).to_le_bytes()].concat());
        }
        v
    };
    let d = held(&[("1.bin", plane(1.5)), ("2.bin", plane(0.))], "Height highest <= 120 m\nBARO.Alt stays <= 130 no unit");
    let a = answers(&d);
    open_because(&a[0].1, "stayed at 40 m");
    // In level flight it may stand still. That is said.
    assert!(a[1].1 == Answer::Held && day_out::words(&d).contains("Altitude did not change"), "{}", day_out::words(&d));
    open_because(&a[2].1, "stayed at 40");
    assert_eq!(a[3].1, Answer::Held);
    // The same shaking under its name in the log as under its plain one, and a state that may stay as long as it likes.
    let l = px4(120., &[
        (LAND.0, LAND.1, &|t| Some(vec![u8::from(!(t >= 10. && t < 110.))])),
        ("vehicle_imu_status", "float accel_vibration_metric;uint8_t state;float setpoint;", &|t| Some([f(&[if t > 60. { 8.1 } else { 5. + t.sin() }]), vec![u8::from(t > 30.)], f(&[if t < 30. { 1.5 + t / 100. } else { 2.5 }])].concat())),
        ("vehicle_attitude", "float[4] q;", &|t| Some(f(&[1., 0.1 * t.sin(), 0.1 * (t * 1.3).sin(), 0.]))),
    ]);
    let d = held(&[("1.ulg", l)], "vehicle_imu_status.accel_vibration_metric stays <= 30 no unit\nvehicle_imu_status.state stays <= 1 no unit\nvehicle_imu_status.setpoint stays <= 3 no unit");
    let (a, words) = (answers(&d), day_out::words(&d));
    open_because(&a[0].1, "stayed at 8.1");
    assert!(a[1].1 == Answer::Held && a[2].1 == Answer::Held, "{a:?}");
    assert!(words.contains("setpoint did not change") && !words.contains("state did not change"), "{words}");
}

/// A rover that stands has a climb of nothing at all, and that is no broken sensor.
#[test]
fn a_vehicle_that_stands_climbs_nothing() {
    let rover = |speed: f32| {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 4, 11 + 10, "GPS", "QBBff", "TimeUS,Status,NSats,Spd,VZ");
        fmt(&mut v, 6, 11 + 4, "BARO", "Qf", "TimeUS,Alt");
        fmt(&mut v, 5, 11 + 4, "ATT", "Qcc", "TimeUS,Roll,Pitch");
        for i in 0..=600u64 {
            let b = (i * 100_000).to_le_bytes();
            message(&mut v, 4, &[&b[..], &[3, 12], &speed.to_le_bytes(), &(-0f32).to_le_bytes()].concat());
            message(&mut v, 6, &[&b[..], &((i % 5) as f32 / 10.).to_le_bytes()].concat());
            message(&mut v, 5, &[&b[..], &((i % 9) as i16).to_le_bytes(), &((i % 7) as i16).to_le_bytes()].concat());
        }
        v
    };
    let a = answers(&held(&[("1.bin", rover(0.)), ("2.bin", rover(3.))], "over the whole log\nClimb stays -1..1 m/s"));
    assert_eq!(a[0].1, Answer::Held);
    open_because(&a[1].1, "stayed at 0 m/s");
}

#[test]
fn a_second_way_to_know_the_height_is_asked() {
    // The distance sensor says up to 33 m where the autopilot says 19 m. At 100 m it sees nothing any more.
    let log = |top: f64, bottom: fn(f64) -> Option<f64>, gps: fn(f64) -> f64| px4(60., &[
        (LAND.0, LAND.1, &|t| up(t)),
        (PLACE.0, PLACE.1, &move |t| place(hill(t, top) + t / 1e3, 1. + t / 1e3, 0, 0., bottom(t))),
        ("vehicle_gps_position", "double altitude_msl_m;float epv;float eph;uint8_t satellites_used;", &move |t| Some([(200. + gps(t)).to_le_bytes().to_vec(), f(&[0.6, 0.5]), vec![14]].concat())),
    ]);
    let d = held(&[("1.ulg", log(19., |t| Some(0.1 + hill(t, 33.)), |t| hill(t, 19.)))], "Height highest <= 25 m\nHeight highest <= 40 m\nHeight highest <= 15 m");
    let (a, words) = (answers(&d), day_out::words(&d));
    open_because(&a[0].1, "distance sensor");
    assert!(a[1].1 == Answer::Held && a[2].1 == Answer::Crossed, "{a:?}");
    assert!(words.contains("The distance sensor reads up to 33 m, the autopilot up to 19") && words.contains("; distance sensor up to 33 m"), "{words}");
    // The GPS is 12 m off, which is more than it is usually wrong by. Two metres are not.
    let d = held(&[("1.ulg", log(19., |_| None, |t| hill(t, 31.))), ("2.ulg", log(19., |_| None, |t| hill(t, 21.)))], "Height highest <= 25 m");
    let a = answers(&d);
    open_because(&a[0].1, "The GPS reads");
    assert!(a[1].1 == Answer::Held && d.notes(1).iter().all(|n| !n.contains("GPS reads up to")), "{:?}", d.notes(1));
    // It looks no further than 10 m, and over a hill it says less. Neither is a fault, and what was crossed stays so.
    let d = held(&[("1.ulg", log(90., |t| Some(hill(t, 90.)).filter(|h| *h < 10.), |t| hill(t, 90.))), ("2.ulg", log(90., |t| Some(hill(t, 60.)), |t| hill(t, 90.)))], "Height highest <= 95 m\nHeight highest <= 80 m");
    assert_eq!(answers(&d).into_iter().map(|a| a.1).collect::<Vec<_>>(), [Answer::Held, Answer::Held, Answer::Crossed, Answer::Crossed]);
}

#[test]
fn two_samples_are_no_usual_step() {
    let table = |there: fn(i32) -> bool| (0..=600).fold("time,voltage_v,n\n".to_string(), |a, t| a + &if there(t) { format!("{t},15.{:02},{t}\n", t % 7) } else { format!("{t},,{t}\n") }).into_bytes();
    let d = held(&[("1.csv", table(|t| t == 0 || t == 100)), ("2.csv", table(|t| t % 30 == 0 && t <= 480)), ("3.csv", table(|t| t % 30 == 0))], "over the whole log\nvoltage_v stays >= 14 V");
    let a = answers(&d);
    open_because(&a[0].1, "gap of 500.0 s");
    // One every 30 s, and nothing for the last two minutes.
    open_because(&a[1].1, "gap of 120.0 s starting at 480.0 s");
    assert_eq!(a[2].1, Answer::Held);
    // What stands behind a limit that held is on the page.
    let page = quarter_report::page::page(&day_out::report(&d, ""));
    assert!(page.contains("21 samples, longest gap 30.0 s"), "{page}");
    assert!(day_out::words(&d).contains("21 samples, longest gap 30.0 s"));
}

#[test]
fn px4_samples_with_one_time_are_counted() {
    let log = |second: f64, head: u64| {
        let mut v = px4(60., &[(LAND.0, LAND.1, &|t| up(t)), ("thing", "float far;float other;", &|t| Some(f(&[1., t])))]);
        v[8..16].copy_from_slice(&head.to_le_bytes());
        // Another message of the topic with the time of the last one.
        data(&mut v, 1, &[&60_000_000u64.to_le_bytes()[..], &f(&[second, 99.])].concat());
        v
    };
    let text = "over the whole log\nthing.far stays <= 5 no unit";
    open_because(&answers(&held(&[("1.ulg", log(9., 0))], text))[0].1, "same timestamp");
    // The other field differs, and this one does not.
    assert_eq!(answers(&held(&[("1.ulg", log(1., 0))], text))[0].1, Answer::Held);
    // Old messages from before the log began are cut off, so nothing of them is lost.
    let mut v = header(40_000_000);
    msg(&mut v, b'F', b"thing:uint64_t timestamp;float far;");
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 1, "thing");
    for i in 0..300u64 {
        data(&mut v, 1, &[&(if i < 50 { 1_000_000 } else { 35_000_000 + i * 100_000 }).to_le_bytes()[..], &f(&[if i < 50 { i as f64 } else { 1. }])].concat());
    }
    let d = held(&[("1.ulg", v)], text);
    assert_eq!(answers(&d)[0].1, Answer::Held, "{}", day_out::words(&d));
}
