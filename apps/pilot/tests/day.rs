//! A folder of flights against limits. What cannot be judged is never passed. Real logs are held against a second reader
//! in tools/check/flights.py.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, held_over, limits, list, open};
use pilot::ulog::write::{data, header, info_str, info_u32, msg, param, subscribe};
use pilot::{dataflash, day_out, sample};

struct Folder(PathBuf);

impl Folder {
    fn new(files: &[(&str, Vec<u8>)]) -> Folder {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pilot-day-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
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

/// A made flight of 60 s, ten samples a second, in the air from 10 to 50 s. The battery is not written in `silent`.
struct Made {
    volts: fn(f64) -> f32,
    roll: fn(f64) -> f64,
    silent: (f64, f64),
    land: f64,
    height: fn(f64) -> f32,
}

const CALM: Made = Made { volts: |_| 15.05, roll: |_| 5., silent: (0., 0.), land: 50., height: |t| if t >= 10. && t < 50. { 20. } else { 0. } };

impl Made {
    fn log(&self) -> Vec<u8> {
        let mut v = header(0);
        for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "vehicle_attitude:uint64_t timestamp;float[4] q;", "battery_status:uint64_t timestamp;float voltage_v;float load;", "vehicle_local_position:uint64_t timestamp;float x;float y;float z;float vx;float vy;float vz;"] {
            msg(&mut v, b'F', f.as_bytes());
        }
        info_str(&mut v, "sys_name", "PX4");
        param(&mut v, "BAT1_N_CELLS", 4.);
        for (i, n) in ["vehicle_land_detected", "vehicle_attitude", "battery_status", "vehicle_local_position"].iter().enumerate() {
            subscribe(&mut v, 0, i as u16, n);
        }
        for i in 0..=600u64 {
            let t = i as f64 / 10.;
            let mut row = |id: u16, f: &[f32], small: &[u8]| {
                let mut b = (i * 100_000).to_le_bytes().to_vec();
                f.iter().for_each(|x| b.extend(x.to_le_bytes()));
                b.extend(small);
                data(&mut v, id, &b);
            };
            row(0, &[], &[u8::from(!(t >= 10. && t < self.land))]);
            let half = (self.roll)(t).to_radians() / 2.;
            row(1, &[half.cos() as f32, half.sin() as f32, 0., 0.], &[]);
            if !(t >= self.silent.0 && t < self.silent.1) {
                row(2, &[(self.volts)(t), 0.5], &[]);
            }
            // It takes off from 7 m above where it was switched on.
            row(3, &[0., 0., -7. - (self.height)(t), 3., 4., 0.], &[]);
        }
        v
    }
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    day(&Folder::new(files).0, limits(text).unwrap()).unwrap()
}

/// The answer to one limit on one log.
fn one(m: &Made, text: &str) -> (Option<f64>, Answer) {
    let d = held(&[("a.ulg", m.log())], text);
    assert_eq!(d.verdicts.len(), 1, "{:?}", d.verdicts);
    (d.verdicts[0].value, d.verdicts[0].answer.clone())
}

fn open_because(a: &Answer, word: &str) {
    assert!(matches!(a, Answer::NotChecked(w) if w.contains(word)), "{word}: {a:?}");
}

#[test]
fn limits_are_read_as_people_write_them() {
    let (l, whole) = limits("# Day 12\nover the whole log:\nRoll stays -30..30 deg\nflight-0*.ulg: ground speed highest <= 36 km/h\nestimator_status.mag_test_ratio stays <= 1 no unit\n").unwrap();
    assert!(whole && l.title == "Day 12" && l.all.len() == 3);
    assert_eq!((l.all[0].least, l.all[0].most, l.all[0].unit.as_str()), (Some(-30.), Some(30.), "°"));
    assert!((l.all[1].most.unwrap() - 10.).abs() < 1e-9 && l.all[2].unit.is_empty());
    assert!(limits("# Only a title\n").unwrap().0.all.is_empty() && !limits("").unwrap().1);
    // The number of the line is right behind the line about the time, and one bad line refuses them all.
    for bad in ["Roll stays 30", "Roll stays <= 30 degs", "Roll tays <= 30 deg", "* stays <= 3 V", "Battery stays >= 14,5 V"] {
        let e = limits(&format!("Roll stays <= 3 deg\nover the whole log\n{bad}\n")).unwrap_err();
        assert!(e.starts_with("line 3,") || e.contains("\"* stays"), "{e}");
    }
    assert!(limits("over the whole log\nfrom takeoff to landing\n").unwrap_err().starts_with("line 2,"));
    let t = held_over("# A\nRoll stays <= 3 deg\n", true);
    assert_eq!(t, "# A\nover the whole log\nRoll stays <= 3 deg\n");
    assert_eq!(held_over(&t, false), "# A\nfrom takeoff to landing\nRoll stays <= 3 deg\n");
}

/// 35 degrees from 20 to 22 s, 40 the other way from 30 to 30.5 s, and 60 degrees on the ground.
#[test]
fn a_crossing_has_its_moment_and_its_length() {
    let m = Made { roll: |t| if t < 5. { 60. } else if t >= 20. && t < 22. { 35. } else if t >= 30. && t < 30.5 { -40. } else { 5. }, ..CALM };
    let d = held(&[("a.ulg", m.log())], "Roll stays -30..30 deg\nRoll highest <= 30 deg\nRoll lowest >= -30 deg\nRoll mean <= 30 deg");
    let v = &d.verdicts[0];
    assert!(v.answer == Answer::Crossed && (v.value.unwrap() + 40.).abs() < 1e-3 && v.at == Some(30.), "{v:?}");
    let c: Vec<(f64, f64, f64)> = v.crossings.iter().map(|c| (c.from, ((c.to - c.from) * 100.).round() / 100., c.worst.round())).collect();
    assert_eq!(c, [(20., 2., 35.), (30., 0.5, -40.)]);
    assert_eq!((d.verdicts[1].crossings.len(), d.verdicts[2].crossings.len(), &d.verdicts[3].answer), (1, 1, &Answer::Held));
    // Over the whole log the 60 degrees on the ground count too.
    let d = held(&[("a.ulg", m.log())], "over the whole log\nRoll stays -30..30 deg");
    assert!((d.verdicts[0].value.unwrap() - 60.).abs() < 1e-3 && d.verdicts[0].crossings.len() == 3 && d.verdicts[0].crossings[0].from == 0., "{:?}", d.verdicts[0]);
}

#[test]
fn what_is_missing_is_never_passed() {
    // Three seconds without the battery, in the air and on the ground.
    let hole = Made { silent: (30., 33.), ..CALM };
    open_because(&one(&hole, "Battery stays >= 14 V").1, "gap of 3.1 s starting at 29.9 s");
    assert_eq!(one(&Made { silent: (53., 56.), ..CALM }, "Battery stays >= 14 V").1, Answer::Held);
    // It begins or ends in the air.
    open_because(&one(&Made { silent: (0., 20.), ..CALM }, "Battery stays >= 14 V").1, "gap of 10.0 s");
    open_because(&one(&Made { silent: (40., 61.), ..CALM }, "Battery stays >= 14 V").1, "gap of 10.1 s");
    open_because(&one(&Made { silent: (0., 61.), ..CALM }, "Battery stays >= 14 V").1, "no voltage");
    // What was crossed stays crossed, and what was reached stays reached.
    assert_eq!(one(&hole, "Battery stays >= 16 V").1, Answer::Crossed);
    assert_eq!(one(&hole, "Battery highest >= 15 V").1, Answer::Held);
    open_because(&one(&hole, "Battery highest >= 16 V").1, "gap of");
    open_because(&one(&hole, "Battery mean >= 16 V").1, "gap of");
    // Samples that are no number.
    open_because(&one(&Made { volts: |t| if t == 25. { f32::NAN } else { 15. }, ..CALM }, "Battery stays >= 14 V").1, "1 of 401 samples are invalid (NaN)");
    // No landing: the log ends 20 m up.
    let up = Made { land: 99., height: |t| if t > 10. { 20. } else { 0. }, ..CALM };
    open_because(&one(&up, "Battery stays >= 14 V").1, "ends in flight, 20 m above");
    assert_eq!(one(&up, "Battery stays >= 16 V").1, Answer::Crossed);
}

#[test]
fn units_are_those_of_the_log() {
    open_because(&one(&CALM, "Battery stays <= 20 A").1, "The log has this signal in V, but the limit is in A");
    open_because(&one(&CALM, "battery_status.load stays <= 1 V").1, "gives no unit");
    assert_eq!(one(&CALM, "battery_status.load stays <= 1 no unit").1, Answer::Held);
    assert_eq!(one(&CALM, "Battery stays >= 14500 mV").1, Answer::Held);
    assert_eq!(one(&CALM, "BATTERY_STATUS.voltage* stays >= 14 V").1, Answer::Held);
    let (v, a) = one(&CALM, "Cell lowest >= 3.7 V");
    assert!((v.unwrap() - 3.7625).abs() < 1e-6, "{v:?}");
    open_because(&a, "only the pack: one weak cell cannot be seen");
    let (v, a) = one(&CALM, "Ground speed stays <= 17 km/h");
    assert!((v.unwrap() - 5.).abs() < 1e-9 && a == Answer::Crossed);
    let (v, a) = one(&CALM, "Height highest <= 25 m");
    assert!(v == Some(20.) && a == Answer::Held, "{v:?} {a:?}: height counts from the place of takeoff");
    // A name that is not there says what is.
    open_because(&one(&CALM, "battery.voltage stays >= 14 V").1, "battery_status.voltage_v");
    open_because(&one(&CALM, "Vibration stays <= 30 m/s2").1, "no vibration");
    open_because(&one(&CALM, "b*.ulg: Roll stays <= 30 deg").1, "No log matches this name");
}

/// 15.05 is not a number of 32 bits. The log has 15.0500002, and that is no crossing of 15.05.
#[test]
fn too_close_is_not_called() {
    open_because(&one(&CALM, "Battery stays <= 15.05 V").1, "Too close to the limit to call");
    open_because(&one(&CALM, "Battery stays >= 15.05 V").1, "Too close to the limit to call");
    assert_eq!(one(&CALM, "Battery stays <= 15.0499 V").1, Answer::Crossed);
    // A table in whole metres cannot tell 120 from 120.4.
    let t: String = (0..50).map(|i| format!("{i},{}\n", 100 + i % 21)).collect();
    let d = held(&[("a.csv", format!("time,alt_m\n{t}").into_bytes())], "over the whole log\nalt_m stays <= 120 m\nalt_m stays <= 121 m\nalt_m stays <= 119 m");
    open_because(&d.verdicts[0].answer, "The resolution of the log is 0.5 m");
    assert_eq!((&d.verdicts[1].answer, &d.verdicts[2].answer), (&Answer::Held, &Answer::Crossed));
}

#[test]
fn files_that_are_no_flights_are_named() {
    let mut cut = CALM.log();
    cut.truncate(cut.len() / 2);
    let mut torn = CALM.log();
    let at = torn.len() * 2 / 3;
    torn[at..at + 3000].fill(0xff);
    let files = [
        ("2026-12-14/flight 10.ulg", CALM.log()),
        ("2026-12-14/flight 9.ulg", cut),
        ("broken.ulg", torn),
        ("empty.ulg", vec![]),
        ("photo.ulg", b"\x89PNG\r\n\x1a\n0000000000000000".to_vec()),
        ("firmware.bin", vec![7; 4000]),
        ("notes.csv", b"who,what\nAna,new motor\n".to_vec()),
        ("a & 'b'.csv", b"time,roll_deg\n0,1\n1,2\n2,3\n".to_vec()),
        ("2.tlog", vec![1; 50]),
        ("photo.jpg", vec![1]),
        ("limits.txt", b"x".to_vec()),
        (".hidden.ulg", vec![1]),
    ];
    let f = Folder::new(&files);
    let d = day(&f.0, limits("Battery stays >= 14 V").unwrap()).unwrap();
    let names: Vec<String> = d.files.iter().map(|f| f.name.replace('\\', "/")).collect();
    assert_eq!(names[..3], ["2.tlog", "2026-12-14/flight 9.ulg", "2026-12-14/flight 10.ulg"], "9 comes before 10");
    let why = |n: &str| d.files.iter().find(|f| f.name.ends_with(n)).unwrap().refused.clone().unwrap_or_default();
    assert!(why("empty.ulg") == "it is empty" && why("2.tlog").contains("MAVLink") && !why("photo.ulg").is_empty() && !why("firmware.bin").is_empty() && why("notes.csv").contains("no time column"), "{:?}", d.files.iter().map(|f| &f.refused).collect::<Vec<_>>());
    assert_eq!((d.refused(), d.others.clone(), d.files.len()), (5, vec!["photo.jpg".to_string()], 9));
    let answer = |n: &str| d.verdicts.iter().find(|v| v.file.is_some_and(|i| d.files[i].name.ends_with(n))).unwrap().answer.clone();
    assert_eq!(answer("flight 10.ulg"), Answer::Held);
    open_because(&answer("flight 9.ulg"), "ends in flight");
    open_because(&answer("broken.ulg"), "");
    open_because(&answer("'b'.csv"), "no voltage");
    let r = day_out::report(&d, "A & B");
    assert_eq!((r.not_read.len(), r.sources.len(), r.exit_code(), d.exit()), (5, 9, 5, 5));
    let page = quarter_report::page::page(&r);
    assert!(page.contains("<h2>Not checked</h2>") && page[page.find("<h2>Not checked</h2>").unwrap()..].contains("10 of them by one drone"), "the page names what was not checked");
    for part in ["empty.ulg: it is empty.", "a &amp; 'b'", "photo.jpg", "from takeoff to landing", r.sources[2].sha256.as_str(), env!("CARGO_PKG_VERSION"), "Not read"] {
        assert!(page.contains(part), "{part}");
    }
    quarter_report::book::book(&r).unwrap();
    // A folder without logs, and one that is not there.
    assert!(list(&Folder::new(&[("a.jpg", vec![1])]).0).unwrap_err().contains("No flight logs found"));
    assert!(list(&f.0.join("nowhere")).is_err());
}

/// An ArduPilot log names its units. A roll in radians is held against no limit in degrees, and a number that still has to
/// be multiplied is not in the unit that stands beside it.
#[test]
fn an_ardupilot_log_names_its_units_and_when_it_flew() {
    use dataflash::write::{fmt, message};
    let log = |angle: u8, fly: bool| {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 1, 3 + 8 + 4, "ATT", "Qcc", "TimeUS,Roll,Pitch");
        fmt(&mut v, 2, 3 + 8 + 1 + 64, "UNIT", "QbZ", "TimeUS,Id,Label");
        fmt(&mut v, 3, 3 + 8 + 1 + 32, "FMTU", "QBNN", "TimeUS,FmtType,UnitIds,MultIds");
        fmt(&mut v, 4, 3 + 8 + 1, "EV", "QB", "TimeUS,Id");
        fmt(&mut v, 5, 3 + 8 + 8, "XX", "Qff", "TimeUS,Far,Wide");
        let text = |s: &str, n: usize| {
            let mut b = s.as_bytes().to_vec();
            b.resize(n, 0);
            b
        };
        for (c, l) in [(b'd', "deg"), (b'r', "rad"), (b'm', "m")] {
            message(&mut v, 2, &[0u64.to_le_bytes().to_vec(), vec![c], text(l, 64)].concat());
        }
        for (k, u, m) in [(1, format!("s{0}{0}", angle as char), "FBB"), (5, "smm".to_string(), "F0B")] {
            message(&mut v, 3, &[0u64.to_le_bytes().to_vec(), vec![k], text(&u, 16), text(m, 16)].concat());
        }
        for i in 1..=300u64 {
            let t = (i * 100_000).to_le_bytes().to_vec();
            if fly && (i == 100 || i == 200) {
                message(&mut v, 4, &[t.clone(), vec![if i == 100 { 28 } else { 18 }]].concat());
            }
            message(&mut v, 1, &[t.clone(), 1234i16.to_le_bytes().to_vec(), (-250i16).to_le_bytes().to_vec()].concat());
            message(&mut v, 5, &[t, 7f32.to_le_bytes().to_vec(), 7f32.to_le_bytes().to_vec()].concat());
        }
        v
    };
    let d = held(&[("a.bin", log(b'd', true)), ("b.bin", log(b'r', true)), ("c.bin", log(b'd', false))], "Roll stays <= 12 deg\nXX.Far stays <= 8 m\nXX.Wide stays <= 8 m");
    assert!(d.verdicts[0].answer == Answer::Crossed && d.verdicts[0].value == Some(12.34), "{:?}", d.verdicts[0]);
    assert!((d.files[0].air[0].from - 9.9).abs() < 1e-6 && (d.files[0].air[0].to - 19.9).abs() < 1e-6, "{:?}", d.files[0].air);
    open_because(&d.verdicts[1].answer, "in \"rad\"");
    open_because(&d.verdicts[2].answer, "does not show when the vehicle was airborne");
    assert_eq!(d.verdicts[3].answer, Answer::Held);
    open_because(&d.verdicts[6].answer, "gives no unit");
}

#[test]
fn a_signal_that_is_asked_for_later_is_read_then() {
    let f = Folder::new(&[("a.ulg", CALM.log())]);
    let mut d = day(&f.0, limits("Roll stays <= 30 deg").unwrap()).unwrap();
    let l = limits("battery_status.load stays <= 1 no unit").unwrap();
    assert_eq!(d.to_read_again(&l.0), [0]);
    d.hold(l.clone());
    open_because(&d.verdicts[0].answer, "still being read");
    let file = open(&d.files[0].path.clone(), "a.ulg", &pilot::day::asked(&l.0));
    let numbers = file.numbers(false);
    d.put(Some(0), file, (numbers, false));
    assert!(d.to_read_again(&l.0).is_empty());
    d.hold(l);
    assert_eq!((d.verdicts[0].answer.clone(), d.exit()), (Answer::Held, 0));
}

/// The two flights that come with Pilot: the table of numbers has what was put into them.
#[test]
fn the_table_has_the_numbers_of_every_flight() {
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true)), ("3.ulg", vec![])], "Height highest <= 20 m\nRoll stays -15..15 deg\nClipping stays <= 0 times\nSatellites lowest >= 10 satellites");
    let words = day_out::words(&d);
    assert!(words.contains("\n2 logs read, flight time 2 min 36 s, 1 not read. Checks: 6 passed, 2 failed, 0 not checked. Checked from takeoff to landing."), "{words}");
    let t = day_out::numbers(&d);
    let at = |h: &str| t.head.iter().position(|x| x == h).unwrap_or_else(|| panic!("{h}: {:?}", t.head));
    let quarter_report::Cell::Value(h, _) = t.rows[0][at("Altitude max (m)")] else { panic!() };
    assert!((h - 18.).abs() < 0.1, "{h}");
    assert!(t.rows.iter().all(|r| r.len() == t.head.len()) && t.rows.len() == 3, "every flight has its row, also one that was not read");
    let r = day_out::report(&d, "");
    let board = r.parts.iter().find_map(|p| match p { quarter_report::Part::Table(t) if t.title.starts_with("Results by flight") => Some(t), _ => None }).unwrap();
    assert_eq!((board.rows.len(), board.head.len()), (3, 5));
    let cell = |y: usize, x: usize| match &board.rows[y][x] { quarter_report::Cell::Text(s) => s.clone(), _ => String::new() };
    assert!(cell(0, 2).starts_with("PASS: ") && cell(1, 2).starts_with("FAIL: ") && cell(1, 2).contains("first at 5") && cell(2, 2) == "Not read", "{} {}", cell(0, 2), cell(1, 2));
}

/// Two sensors, one sample a second each and not at the same moment. Then one of them stops, and the other goes on.
#[test]
fn a_sensor_that_stops_does_not_hide_behind_another() {
    let log = |stops: u64| {
        let mut v = header(0);
        msg(&mut v, b'F', b"vehicle_land_detected:uint64_t timestamp;bool landed;");
        msg(&mut v, b'F', b"vehicle_imu_status:uint64_t timestamp;float accel_vibration_metric;");
        info_str(&mut v, "sys_name", "PX4");
        info_u32(&mut v, "ver_sw_release", 0x010e_00ff);
        subscribe(&mut v, 0, 0, "vehicle_land_detected");
        subscribe(&mut v, 0, 1, "vehicle_imu_status");
        subscribe(&mut v, 1, 2, "vehicle_imu_status");
        for i in 0..60u64 {
            let t = i * 1_000_000;
            data(&mut v, 0, &[&t.to_le_bytes()[..], &[u8::from(!(10..50).contains(&i))]].concat());
            data(&mut v, 1, &[t.to_le_bytes().to_vec(), 2f32.to_le_bytes().to_vec()].concat());
            if i < stops {
                data(&mut v, 2, &[(t + 10_000).to_le_bytes().to_vec(), (if i == 20 { 9f32 } else { 3. }).to_le_bytes().to_vec()].concat());
            }
        }
        v
    };
    let d = held(&[("1.ulg", log(60)), ("2.ulg", log(30))], "Vibration stays <= 20 m/s2\nVibration stays <= 8 m/s2");
    assert!(d.verdicts[0].answer == Answer::Held && d.verdicts[0].value == Some(9.), "{:?}", d.verdicts[0]);
    open_because(&d.verdicts[1].answer, "One of the sensors has a gap of 21.0 s starting at 29.0 s");
    let c = &d.verdicts[2].crossings;
    assert!(c.len() == 1 && (c[0].from - 20.01).abs() < 1e-9 && (c[0].to - 21.01).abs() < 1e-9, "{c:?}");
}

/// A limit that may be crossed for some seconds: a roll of 40° for 1 s holds "for 2 s", one for 3 s does not.
#[test]
fn a_limit_may_be_crossed_for_the_seconds_it_allows() {
    const SHORT: Made = Made { roll: |t| if (20. ..21.).contains(&t) { 40. } else { 5. }, ..CALM };
    const LONG: Made = Made { roll: |t| if (20. ..23.).contains(&t) { 40. } else { 5. }, ..CALM };
    assert_eq!(one(&SHORT, "Roll -30..30 deg for 2 s").1, Answer::Held, "1 s beyond, 2 s allowed");
    assert_eq!(one(&LONG, "Roll -30..30 deg for 2 s").1, Answer::Crossed, "3 s beyond, 2 s allowed");
    assert_eq!(one(&SHORT, "Roll -30..30 deg").1, Answer::Crossed, "without seconds every sample counts, as before");
    let d = held(&[("a.ulg", LONG.log())], "Roll -30..30 deg for 2 s");
    assert!(d.verdicts[0].crossings.iter().all(|x| x.to - x.from > 2.), "only the long crossing is named: {:?}", d.verdicts[0].crossings);
    let (l, _) = limits("Roll -30..30 deg for 2 s\nin Mission: Altitude max <= 10 m\n").unwrap();
    assert_eq!(l.all.len(), 2, "both lines are read");
    assert_eq!(pilot::day::extras(&l.all[1].text), (Some("Mission".into()), None, "Altitude max <= 10 m"));
    assert_eq!(pilot::day::extras("flight-2.ulg: Roll stays -30..30 deg for 1.5 s").1, Some(1.5));
}

/// A limit in one flight mode holds over the times in that mode only; a mode never flown is not checked, never passed.
#[test]
fn a_limit_in_one_mode_holds_over_that_mode_only() {
    // The made flight with a failsafe climbs to 18 m in Mission and comes down in Return.
    let d = held(&[("f.ulg", sample::flight(6.5, 18., true))], "in Mission: Altitude max <= 10 m\nin Takeoff: Altitude max <= 30 m\nin Loiter: Altitude max <= 50 m\nAltitude max <= 30 m");
    let answer = |k: usize| d.verdicts.iter().find(|v| v.limit == k).map(|v| v.answer.clone()).unwrap();
    assert_eq!(answer(0), Answer::Crossed, "18 m in Mission is over 10 m");
    assert_eq!(answer(1), Answer::Held, "under 30 m while taking off");
    open_because(&answer(2), "never in Loiter");
    assert_eq!(answer(3), Answer::Held, "a limit without a mode holds over the whole flight, as before");
    open_because(&answer(2), "Its modes are: ");
}
