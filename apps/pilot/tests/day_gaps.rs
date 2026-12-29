//! What a log does not show, or shows somewhere else: a second battery, a second core, a flight that begins or ends
//! outside the log, a sensor that writes nothing or always the same. Nothing of it may pass as held.

use std::path::{Path, PathBuf};

use pilot::dataflash::write::{fmt, message};
use pilot::day::{day, limits, offers, written, Answer, Day};
use pilot::day_out;
use pilot::ulog::write::{data, header, info_str, info_u32, msg, param, subscribe};

struct Folder(PathBuf);

impl Folder {
    fn new(files: &[(&str, Vec<u8>)]) -> Folder {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pilot-gaps-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        for (n, b) in files {
            std::fs::create_dir_all(dir.join(n).parent().unwrap()).unwrap();
            std::fs::write(dir.join(n), b).unwrap();
        }
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held_in(dir: &Path, text: &str) -> Day {
    day(dir, limits(text).unwrap()).unwrap()
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    held_in(&Folder::new(files).0, text)
}

/// The channel of each answer, its value and the answer.
fn answers(d: &Day) -> Vec<(String, Option<f64>, Answer)> {
    d.verdicts.iter().map(|v| (day_out::channel(d, v).map(|c| c.name.clone()).unwrap_or_default(), v.value, v.answer.clone())).collect()
}

#[track_caller]
fn open_because(a: &Answer, word: &str) {
    assert!(matches!(a, Answer::NotChecked(w) if w.contains(word)), "{word}: {a:?}");
}

/// A PX4 log out of its topics: name, instance, fields behind the time, and a row for each time it has one.
type Row<'a> = &'a dyn Fn(f64) -> Option<Vec<u8>>;

/// PX4 1.14.0, a release: major, minor, patch, kind.
const NEW: Option<u32> = Some(0x010e_00ff);

fn px4(seconds: f64, hz: f64, topics: &[(&str, u8, &str, Row)]) -> Vec<u8> {
    px4_of(NEW, seconds, hz, topics)
}

fn px4_of(release: Option<u32>, seconds: f64, hz: f64, topics: &[(&str, u8, &str, Row)]) -> Vec<u8> {
    let mut v = header(0);
    let mut known: Vec<&str> = vec![];
    for (n, _, f, _) in topics {
        if !known.contains(n) {
            known.push(n);
            msg(&mut v, b'F', format!("{n}:uint64_t timestamp;{f}").as_bytes());
        }
    }
    info_str(&mut v, "sys_name", "PX4");
    release.into_iter().for_each(|r| info_u32(&mut v, "ver_sw_release", r));
    param(&mut v, "MAV_TYPE", 2.);
    for (i, (n, k, ..)) in topics.iter().enumerate() {
        subscribe(&mut v, *k, i as u16, n);
    }
    for i in 0..=(seconds * hz) as u64 {
        let t = i as f64 / hz;
        for (id, (.., row)) in topics.iter().enumerate() {
            if let Some(b) = row(t) {
                data(&mut v, id as u16, &[&((t * 1e6).round() as u64).to_le_bytes()[..], &b].concat());
            }
        }
    }
    v
}

fn f(x: &[f64]) -> Option<Vec<u8>> {
    Some(x.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect())
}

fn landed(t: f64, up: f64, down: f64) -> Option<Vec<u8>> {
    Some(vec![u8::from(!(t >= up && t < down))])
}

const PLACE: &str = "float x;float y;float z;float vx;float vy;float vz;";
const PACK: &str = "float voltage_v;float current_a;bool connected;uint8_t cell_count;";

fn pack(v: f64, a: f64, connected: bool, cells: u8) -> Option<Vec<u8>> {
    Some([f(&[v, a])?, vec![u8::from(connected), cells]].concat())
}

struct Ardu(Vec<u8>);

impl Ardu {
    fn new() -> Ardu {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 2, 3 + 8 + 1 + 64, "UNIT", "QbZ", "TimeUS,Id,Label");
        fmt(&mut v, 3, 3 + 8 + 1 + 32, "FMTU", "QBNN", "TimeUS,FmtType,UnitIds,MultIds");
        Ardu(v)
    }

    fn kind(&mut self, id: u8, name: &str, types: &str, fields: &str) {
        let size: u8 = types.bytes().map(|t| match t { b'Q' => 8, b'f' | b'I' => 4, b'B' => 1, _ => 2 }).sum();
        fmt(&mut self.0, id, 3 + size, name, types, &format!("TimeUS,{fields}"));
    }

    fn units(&mut self, id: u8, units: &str) {
        let text = |s: &str| { let mut b = s.as_bytes().to_vec(); b.resize(16, 0); b };
        message(&mut self.0, 3, &[0u64.to_le_bytes().to_vec(), vec![id], text(units), text(&"-".repeat(units.len()))].concat());
    }

    fn put(&mut self, id: u8, t: f64, rest: &[u8]) {
        message(&mut self.0, id, &[&((t * 1e6).round() as u64).to_le_bytes()[..], rest].concat());
    }
}

/// In the air from 10 to 50 s, with a signal of the kind that the test is about.
fn copter(id: u8, name: &str, types: &str, fields: &str, rows: &dyn Fn(f64) -> Vec<Vec<u8>>) -> Ardu {
    let mut a = Ardu::new();
    a.kind(4, "EV", "QB", "Id");
    a.kind(id, name, types, fields);
    for i in 0..=600 {
        let t = 1. + f64::from(i) / 10.;
        if i == 100 || i == 500 {
            a.put(4, t, &[if i == 100 { 28 } else { 18 }]);
        }
        rows(t).iter().for_each(|r| a.put(id, t, r));
    }
    a
}

#[test]
fn every_battery_is_judged() {
    let log = |second: bool| px4(60., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 50.)),
        ("battery_status", 0, PACK, &|t| pack(23. + t / 1e3, 5. + t / 1e3, true, 6)),
        ("battery_status", 1, PACK, &move |t| pack(49. + t / 1e3, 9. + t / 1e3, second, 12)),
    ]);
    let d = held(&[("a.ulg", log(true))], "Battery stays <= 30 V\nCell stays >= 3.9 V\nCurrent stays <= 8 A\nBattery 2 stays >= 40 V");
    let a = answers(&d);
    assert_eq!(a.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["Battery voltage", "Battery voltage 2", "Cell voltage", "Cell voltage 2", "Battery current", "Battery current 2", "Battery voltage 2"], "{a:?}");
    assert_eq!((&a[0].2, &a[1].2, &a[4].2, &a[5].2, &a[6].2), (&Answer::Held, &Answer::Crossed, &Answer::Held, &Answer::Crossed, &Answer::Held));
    // 49.01 V for 12 cells is 4.08 V, 23.01 V for 6 is 3.84 V: each is divided by its own.
    // Both are only packs, so the mean can fail and never pass.
    open_because(&a[3].2, "only the pack");
    assert!(a[2].2 == Answer::Crossed && (a[3].1.unwrap() - 4.084).abs() < 1e-3, "{a:?}");
    // The page and the table name it.
    assert!(day_out::numbers(&d).head.iter().any(|h| h == "Battery voltage 2 min (V)"));
    // One that is not connected is not judged, and that is said.
    let d = held(&[("a.ulg", log(false))], "Battery stays <= 30 V");
    assert_eq!(answers(&d).iter().map(|a| a.2.clone()).collect::<Vec<_>>(), [Answer::Held]);
    assert!(day_out::words(&d).contains("battery_status_1 is logged as not connected"), "{}", day_out::words(&d));
}

#[test]
fn the_second_gps_of_an_ardupilot_log_is_judged_and_that_of_px4_is_named() {
    let a = copter(6, "GPS", "QBB", "I,NSats", &|_| vec![vec![0, 14], vec![1, 4]]);
    let d = held(&[("a.bin", a.0)], "Satellites lowest >= 8 satellites");
    let a = answers(&d);
    assert_eq!(a.iter().map(|a| (a.0.as_str(), a.1, a.2.clone())).collect::<Vec<_>>(), [("Satellites", Some(14.), Answer::Held), ("Satellites 2", Some(4.), Answer::Crossed)]);
    let sats = "float eph;uint8_t satellites_used;";
    let row = |n: u8| move |_: f64| Some([f(&[0.8]).unwrap(), vec![n]].concat());
    let l = px4(60., 5., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 50.)),
        ("vehicle_gps_position", 0, sats, &row(14)),
        ("sensor_gps", 0, sats, &row(14)),
        ("sensor_gps", 1, sats, &row(3)),
    ]);
    let d = held(&[("a.ulg", l)], "Satellites lowest >= 8 satellites");
    assert!(answers(&d)[0].2 == Answer::Held && day_out::words(&d).contains("sensor_gps_1"), "{}", day_out::words(&d));
}

/// ArduPilot writes both cores of its estimator with one time.
#[test]
fn every_core_of_the_estimator_has_its_own_signal() {
    let rows = |t: f64| vec![[&[0u8][..], &0.3f32.to_le_bytes()].concat(), [&[1u8][..], &(if t > 30. { 2.5f32 } else { 0.4 }).to_le_bytes()].concat()];
    // Once without the units, once with them behind the first messages of the kind.
    let plain = copter(7, "XKF4", "QBf", "C,SV", &rows);
    let mut told = copter(7, "XKF4", "QBf", "C,SV", &rows);
    told.units(7, "s#-");
    // Another field with that mark, under a name that nobody knows.
    let mut other = copter(8, "WHAT", "QBf", "Bay,Heat", &rows);
    other.units(8, "s#-");
    let d = held(&[("a.bin", plain.0), ("b.bin", told.0), ("c.bin", other.0)], "XKF4*.SV stays <= 1 no unit\nc.bin: WHAT*.Heat stays <= 1 no unit");
    let a = answers(&d);
    let of = |n: &str, file: usize| d.verdicts.iter().zip(&a).filter(|(v, a)| v.file == Some(file) && a.0 == n).map(|(_, a)| a.2.clone()).next();
    for file in [0, 1] {
        assert_eq!((of("XKF4.SV", file), of("XKF4_1.SV", file)), (Some(Answer::Held), Some(Answer::Crossed)), "{file}: {a:?}");
    }
    assert_eq!(of("WHAT_1.Heat", 2), Some(Answer::Crossed), "{a:?}");
    // A limit on one of them says that there is another.
    let d = held(&[("a.bin", copter(7, "XKF4", "QBf", "C,SV", &rows).0)], "XKF4.SV stays <= 1 no unit");
    assert!(day_out::words(&d).contains("XKF4_1.SV"), "{}", day_out::words(&d));
    // Two messages with one time that nothing tells apart: the second one is lost, and that is said.
    let d = held(&[("a.bin", copter(9, "TWIN", "Qf", "Far", &|_| vec![1f32.to_le_bytes().to_vec(), 9f32.to_le_bytes().to_vec()]).0)], "TWIN.Far stays <= 5 no unit");
    open_because(&answers(&d)[0].2, "same timestamp");
}

#[test]
fn a_flight_that_begins_in_the_air_has_no_takeoff() {
    let log = |up: f64| px4(60., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &move |t| landed(t, up, 50.)),
        ("vehicle_local_position", 0, PLACE, &|t| f(&[0., 0., -80. - t * 2., 1., t / 100., 0.1])),
        ("battery_status", 0, PACK, &|t| pack(15. - t / 100., 5. + t / 100., true, 4)),
    ]);
    let d = held(&[("a.ulg", log(0.))], "Height highest <= 120 m\nBattery stays >= 14 V\nBattery stays >= 14.8 V\nBattery mean >= 14 V");
    let a = answers(&d);
    open_because(&a[0].2, "starts in flight");
    open_because(&a[1].2, "starts in flight");
    assert_eq!(a[2].2, Answer::Crossed, "what was crossed stays crossed");
    open_because(&a[3].2, "starts in flight");
    let t = day_out::numbers(&d);
    assert_eq!(t.rows[0][t.head.iter().position(|h| h == "Takeoff at (s)").unwrap()], quarter_report::Cell::Empty);
    // With the takeoff in the log it is judged.
    assert_eq!(answers(&held(&[("a.ulg", log(5.))], "Battery stays >= 14 V"))[0].2, Answer::Held);
    // Switched on and standing on the ground, some detectors need a moment before they say so.
    let l = px4(60., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| Some(vec![u8::from((1. ..10.).contains(&t) || t >= 50.)])),
        ("vehicle_status", 0, "uint8_t arming_state;", &|t| Some(vec![if t < 8. { 1 } else { 2 }])),
        ("vehicle_local_position", 0, PLACE, &|t| f(&[0., 0., if t > 10. && t < 50. { -20. } else { 0. }, 1., t / 100., 0.01 * t.sin()])),
        ("battery_status", 0, PACK, &|t| pack(15. - t / 100., 5. + t / 100., true, 4)),
    ]);
    assert_eq!(answers(&held(&[("a.ulg", l)], "Battery stays >= 14 V\nHeight highest <= 25 m")).iter().map(|a| a.2.clone()).collect::<Vec<_>>(), [Answer::Held, Answer::Held]);
}

#[test]
fn a_log_that_stops_below_the_height_of_takeoff_did_not_land() {
    let log = |end: f64| px4(60., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 99.)),
        ("vehicle_local_position", 0, PLACE, &move |t| f(&[0., 0., if t < 10. { 0. } else { -end }, 1., t / 100., 0.1])),
        ("battery_status", 0, PACK, &|t| pack(15. - t / 100., 5. + t / 100., true, 4)),
    ]);
    let d = held(&[("a.ulg", log(-30.))], "Battery stays >= 14 V");
    open_because(&answers(&d)[0].2, "30 m below takeoff");
    let d = held(&[("a.ulg", log(1.5))], "Battery stays >= 14 V");
    assert!(answers(&d)[0].2 == Answer::Held && day_out::words(&d).contains("does not show a landing"), "{}", day_out::words(&d));
    let t = day_out::numbers(&d);
    assert_eq!(t.rows[0][t.head.iter().position(|h| h == "Landing at (s)").unwrap()], quarter_report::Cell::Empty);
}

#[test]
fn half_a_column_is_not_the_whole_log() {
    let table = |from: i32| (0..=600).fold("time,voltage_v,n\n".to_string(), |a, t| a + &if t < from { format!("{t},,{t}\n") } else { format!("{t},{},{t}\n", 15. + f64::from(t % 7) / 100.) }).into_bytes();
    let d = held(&[("a.csv", table(300)), ("b.csv", table(4))], "over the whole log\nvoltage_v stays >= 14 V");
    let a = answers(&d);
    open_because(&a[0].2, "300.0 s starting at 0.0 s");
    assert_eq!(a[1].2, Answer::Held, "a few seconds at the start are usual");
}

#[test]
fn an_ardupilot_log_that_was_cut_says_so() {
    let mut a = copter(6, "XX", "Qf", "Far", &|t| vec![(t as f32).to_le_bytes().to_vec()]);
    a.0.truncate(a.0.len() - 5);
    let d = held(&[("a.bin", a.0)], "XX.Far stays <= 99 no unit");
    // The lost message was of XX: what it held is not known, so the limit on XX is Not checked (systematic QA round 5).
    open_because(&answers(&d)[0].2, "middle of its last message, of XX");
    assert!(day_out::words(&d).contains("ends in the middle of a message"), "{}", day_out::words(&d));
    // A rover does not say when it drives. Moving at the end, or standing and switched off.
    let rover = |fast: f32, off: bool| {
        let mut a = Ardu::new();
        a.kind(5, "GPS", "QBf", "NSats,Spd");
        a.kind(6, "XX", "Qf", "Far");
        a.kind(7, "ARM", "QB", "ArmState");
        a.put(7, 1., &[1]);
        for i in 0..600 {
            let t = 1. + f64::from(i) / 10.;
            a.put(5, t, &[&[12u8][..], &(if i > 500 { fast } else { 5. }).to_le_bytes()].concat());
            a.put(6, t, &(t as f32).to_le_bytes());
        }
        if off {
            a.put(7, 61., &[0]);
        }
        a.put(6, 61.1, &61f32.to_le_bytes());
        a.0.truncate(a.0.len() - 2);
        a.0
    };
    let d = held(&[("1 drives.bin", rover(5., false)), ("2 stands.bin", rover(0.1, false)), ("3 off.bin", rover(5., true))], "over the whole log\nXX.Far stays <= 99 no unit");
    let a = answers(&d);
    open_because(&a[0].2, "ends in the middle of a message");
    // Standing or switched off, the flight is whole, but its last XX message was lost: the limit on XX is Not checked.
    open_because(&a[1].2, "middle of its last message, of XX");
    open_because(&a[2].2, "middle of its last message, of XX");
}

const SHAKE: &str = "float accel_vibration_metric;uint32_t[3] accel_clipping;";

#[test]
fn a_sensor_without_a_number_does_not_hide_behind_another() {
    let imu = |v: f64| [f(&[v]).unwrap(), vec![0; 12]].concat();
    let log = |bad: f64| px4(60., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 50.)),
        ("vehicle_imu_status", 0, SHAKE, &move |t| Some(imu(5. + t.sin()))),
        ("vehicle_imu_status", 1, SHAKE, &move |t| Some(imu(if t >= bad { f64::NAN } else { 4. + t.sin() }))),
    ]);
    let d = held(&[("1 never.ulg", log(0.)), ("2 at once.ulg", log(49.8)), ("3 good.ulg", log(99.)), ("4 on the ground.ulg", log(52.))], "Vibration stays <= 30 m/s2");
    let a = answers(&d);
    open_because(&a[0].2, "invalid (NaN)");
    open_because(&a[1].2, "invalid (NaN)");
    assert_eq!((&a[2].2, &a[3].2), (&Answer::Held, &Answer::Held));
}

/// PX4 1.11 and 1.12 log the change of speed between two samples: 0.02 m/s there is 5 m/s² and more. It must not pass.
#[test]
fn vibration_of_a_px4_that_logs_it_as_a_speed_is_not_held_against_a_limit() {
    let run = |release: Option<u32>, limit: &str| {
        let l = px4_of(release, 60., 10., &[
            ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 50.)),
            ("vehicle_imu_status", 0, SHAKE, &|t| Some([f(&[0.02 + t.sin() / 1e3]).unwrap(), vec![0; 12]].concat())),
        ]);
        answers(&held(&[("1.ulg", l)], limit))[0].2.clone()
    };
    let limit = "Vibration <= 30 m/s2";
    for (release, why) in [(Some(0x010b_00ff), "PX4 1.11 logs vibration as a change of speed in m/s"), (Some(0x010c_03ff), "PX4 1.12 logs vibration"), (Some(0x010d_0040), "early build of PX4 1.13"), (Some(0x010d_0000), "early build of PX4 1.13"), (None, "does not say which PX4 version")] {
        open_because(&run(release, limit), why);
        // The count of the clipping is the same in all of them.
        assert_eq!(run(release, "Clipping max <= 0"), Answer::Held, "{release:x?}");
    }
    for release in [0x010d_00c0, 0x010d_00ff, 0x010d_0300, 0x010e_0000, 0x0200_0000] {
        assert_eq!(run(Some(release), limit), Answer::Held, "{release:x}");
    }
}

#[test]
fn clipping_is_counted_over_the_flight() {
    let log = |hz: f64| px4(80., hz, &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 70.)),
        // 50 of them before takeoff, then 20 a second on one axis and one in all on another sensor. It starts again at 40 s.
        ("vehicle_imu_status", 0, SHAKE, &|t| {
            let n = 50. + (t - 10.).clamp(0., 60.) * 20.;
            Some([f(&[5. + t.sin()])?, (if t > 40. { n - 650. } else { n } as u32).to_le_bytes().to_vec(), vec![0; 8]].concat())
        }),
        ("vehicle_imu_status", 1, SHAKE, &|t| Some([f(&[5. + t.cos()])?, u32::from(t > 30.).to_le_bytes().to_vec(), vec![0; 8]].concat())),
    ]);
    let d = held(&[("1.ulg", log(10.)), ("2.ulg", log(1.))], "Clipping highest <= 100 times\nClipping stays <= 2000 times");
    for v in &d.verdicts {
        assert!((1195. ..=1205.).contains(&v.value.unwrap()), "{v:?}");
    }
    assert_eq!(answers(&d).iter().map(|a| a.2.clone()).collect::<Vec<_>>(), [Answer::Crossed, Answer::Crossed, Answer::Held, Answer::Held]);
    // It was over 100 five seconds after takeoff, and it does not come back.
    assert!((d.verdicts[0].crossings[0].from - 15.1).abs() < 0.11 && d.verdicts[0].crossings.len() == 1, "{:?}", d.verdicts[0].crossings);
}

#[test]
fn a_sensor_that_stands_still_is_not_believed() {
    let log = |stuck: f64| px4(300., 10., &[
        ("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 290.)),
        ("vehicle_attitude", 0, "float[4] q;", &|t| f(&[1., 0.1 * t.sin(), 0.1 * (t * 1.3).sin(), 0.])),
        ("vehicle_imu_status", 0, SHAKE, &move |t| Some([f(&[if t > stuck { 8.1 } else { 5. + t.sin() }]).unwrap(), vec![0; 12]].concat())),
        ("battery_status", 0, PACK, &move |t| pack(if t > stuck { 15.2 } else { 16. - t / 1e3 }, 5. + t.sin(), true, 4)),
    ]);
    let d = held(&[("1.ulg", log(60.)), ("2.ulg", log(999.))], "Vibration stays <= 30 m/s2\nBattery stays >= 14 V\nVibration stays <= 7 m/s2");
    let a = answers(&d);
    open_because(&a[0].2, "stayed at 8.1 m/s²");
    assert_eq!(a[1].2, Answer::Held);
    // A battery may well stay where it is. It is said, and not refused.
    assert!(a[2].2 == Answer::Held && day_out::words(&d).contains("It stayed at 15.2 V"), "{}", day_out::words(&d));
    assert_eq!(a[4].2, Answer::Crossed);
}

/// ArduCopter 3.1 and 3.2 wrote hundredths there, as whole numbers.
#[test]
fn hundredths_in_an_old_log_are_not_whole_volts() {
    let row = |t: f64| vec![[(((7.4 - t / 100.) * 100.).round() as i16).to_le_bytes(), 2500i16.to_le_bytes()].concat()];
    let d = held(&[("a.bin", copter(6, "CURR", "Qhh", "Volt,Curr", &row).0)], "Battery stays >= 7 V\nCurrent highest <= 40 A");
    let a = answers(&d);
    assert!((a[0].1.unwrap() - 6.89).abs() < 0.011 && a[0].2 == Answer::Crossed, "{a:?}");
    assert_eq!((a[1].1, &a[1].2), (Some(25.), &Answer::Held));
    let big = |_: f64| vec![[12.6f32.to_le_bytes(), 2500f32.to_le_bytes()].concat()];
    let d = held(&[("a.bin", copter(6, "CURR", "Qff", "Volt,Curr", &big).0)], "Current highest <= 40 A");
    open_because(&answers(&d)[0].2, "exceeds 1000");
}

#[test]
fn what_was_not_looked_into_is_named() {
    let log = || px4(60., 10., &[("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 10., 50.)), ("battery_status", 0, PACK, &|t| pack(15. - t / 100., 5. + t / 100., true, 4))]);
    let f = Folder::new(&[("a.ulg", log()), ("quad2/limits.txt", b"Battery stays >= 15 V\n".to_vec()), ("1/2/3/4/5/deep.ulg", log())]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let away = Folder::new(&[("b.ulg", log())]);
        symlink(&away.0, f.0.join("afternoon")).unwrap();
        std::fs::create_dir(f.0.join("shut")).unwrap();
        std::fs::set_permissions(f.0.join("shut"), PermissionsExt::from_mode(0o000)).unwrap();
    }
    let d = held_in(&f.0, "Battery stays >= 14 V");
    #[cfg(unix)]
    std::fs::set_permissions(f.0.join("shut"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let words = day_out::words(&d).replace('\\', "/");
    assert!(words.contains("quad2/limits.txt") && words.contains("1/2/3/4/5"), "{words}");
    #[cfg(unix)]
    assert!(words.contains("afternoon: it is a link") && words.contains("shut: "), "{words}");
    let r = day_out::report(&d, "");
    assert_eq!((d.exit(), r.exit_code()), (5, 5));
    assert!(quarter_report::page::page(&r).contains("afternoon") || cfg!(windows));
}

#[test]
fn a_copy_is_no_second_flight() {
    let log = || px4(130., 10., &[("vehicle_land_detected", 0, "bool landed;", &|t| landed(t, 5., 125.)), ("battery_status", 0, PACK, &|t| pack(15. - t / 100., 5. + t / 100., true, 4))]);
    let d = held(&[("flight 7.ulg", log()), ("flight 7 copy.ulg", log())], "Battery stays >= 14 V");
    let words = day_out::words(&d);
    assert!(words.contains("\n1 log read, flight time 2 min 00 s, 1 is a copy. Checks: 0 passed, 1 failed, 0 not checked."), "{words}");
    assert_eq!(d.verdicts.len(), 2, "both names have their answer");
    let quarter_report::Cell::Text(t) = day_out::numbers(&d).rows[1].last().unwrap().clone() else { panic!() };
    assert!(words.contains("the same file as flight 7") && t.contains("the same file as flight 7") && day_out::json(&d).to_string().contains("the same file as"), "{words}\n{t}");
}

/// PX4 begins a log with what it still knew, up to minutes old, sometimes over and over. The head of the file says when the
/// log began, and every time counts from there, as in the tools of PX4.
#[test]
fn a_px4_log_begins_where_its_head_says() {
    let log = || px4(60., 10., &[
        ("event", 0, "uint32_t id;", &|t| (t < 3.).then(|| vec![1, 0, 0, 0])),
        ("vehicle_land_detected", 0, "bool landed;", &|t| (t >= 40.).then(|| landed(t, 45., 55.)).flatten()),
        ("battery_status", 0, PACK, &|t| (t >= 40.).then(|| pack(15. - t / 1e3, 5. + t / 1e3, true, 4)).flatten()),
    ]);
    let mut late = log();
    late[8..16].copy_from_slice(&40_000_000u64.to_le_bytes());
    let d = held(&[("a.ulg", late)], "over the whole log\nBattery stays >= 14 V");
    assert!((d.files[0].length - 20.).abs() < 0.11 && (d.files[0].air[0].from - 5.).abs() < 1e-6, "{} {:?}", d.files[0].length, d.files[0].air);
    assert_eq!(answers(&d)[0].2, Answer::Held);
    // A head that cannot be true is not believed.
    let mut wrong = log();
    wrong[8..16].copy_from_slice(&9_000_000_000u64.to_le_bytes());
    assert!((held(&[("a.ulg", wrong)], "").files[0].length - 60.).abs() < 0.11);
}

/// Somebody types their first limits, and one line is wrong. The others count, and the wrong one is named by its place.
#[test]
fn one_bad_line_leaves_the_others_in_force() {
    let text = "# Day 3\n\nRoll stays -30..30 deg\nRoll tays <= 3 deg\nover the whole log\nBattery stays >= 14,5 V\n* stays <= 3 V\nfrom takeoff to landing\nCell lowest >= 3.5 V";
    let w = written(text);
    assert_eq!((w.limits.title.as_str(), w.whole, w.limits.all.len(), w.lines.clone()), ("Day 3", true, 2, vec![3, 9]));
    assert_eq!(w.bad.iter().map(|b| b.0).collect::<Vec<_>>(), [4, 6, 7, 8]);
    assert!(w.bad[0].1.starts_with("\"tays\" is not recognized") && w.bad[1].1.contains("comma") && w.bad.iter().all(|b| !b.1.contains("line 1")), "{:?}", w.bad);
    // A command and a report take all of them or none.
    let e = limits(text).unwrap_err();
    assert!(e.starts_with("line 4, \"Roll tays <= 3 deg\": ") && e.lines().count() == 4, "{e}");
}

#[test]
fn names_are_offered_while_a_limit_is_typed() {
    let signals = ["battery_status.voltage_v".to_string(), "vehicle_attitude.roll, \u{b0}".into()];
    let at = |t: &str, asked| offers(t, t.len(), asked, &signals).into_iter().map(|o| (o.0, o.2)).collect::<Vec<_>>();
    let s = |x: &str, n: usize| (x.to_string(), n);
    assert_eq!(at("# a\nro", false), [s("Roll", 4), s("vehicle_attitude.roll", 4)]);
    assert_eq!(at("a*.ulg: volt", false), [s("Battery voltage", 8), s("Cell voltage", 8), s("battery_status.voltage_v", 8)]);
    assert_eq!(at("Ground speed ma", false), [s("max", 13)]);
    assert_eq!(at("battery_status.voltage_v ", false).len(), 3);
    for none in ["r", "# ro", "Roll max", "Roll max <= ro", ""] {
        assert!(at(none, false).is_empty(), "{none}");
    }
    assert_eq!(at("", true).len(), 12);
}

/// 50 samples a second and none from 10.0 to 10.9 s: 44 are lost, and the vehicle may have been above 120 m in them. Four lost
/// ones are a hiccup, and a height beyond the limit is a FAIL all the same.
#[test]
fn most_of_a_second_without_a_sample_is_not_passed_over() {
    let table = |lost: std::ops::Range<i32>| (0..=1500).filter(|i| !lost.contains(i)).fold("time,alt_m\n".to_string(), |a, i| a + &format!("{:.2},{}\n", f64::from(i) / 50., 100. + f64::from(i % 7))).into_bytes();
    let d = held(&[("a.csv", table(501..545)), ("b.csv", table(501..505))], "over the whole log\nalt_m stays <= 120 m\nalt_m stays <= 101 m");
    let a = answers(&d);
    assert_eq!(a.len(), 4);
    let all = day_out::verdicts(&d);
    let of = |n: &str, most: f64| all.iter().find(|v| v.place[0] == n && v.most == Some(most)).unwrap().answer.clone();
    open_because(&of("a.csv", 120.), "gap of 0.9 s starting at 10.0 s");
    assert_eq!((of("b.csv", 120.), of("a.csv", 101.)), (Answer::Held, Answer::Crossed));
}
