//! Numbers that the vehicle itself does not trust, and another way to know the height that goes beyond a limit: neither
//! may stand behind a limit that held without a word.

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
    let f = Folder(std::env::temp_dir().join(format!("pilot-trust-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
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

#[track_caller]
fn says(d: &Day, words: &str) {
    assert!(day_out::words(d).contains(words), "{words}\n{}", day_out::words(d));
}

type Row<'a> = &'a dyn Fn(f64) -> Option<Vec<u8>>;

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

/// Up to `top` from 10 to 20 s, and down from 40 to 50 s.
fn hill(t: f64, top: f64) -> f64 {
    top * ((t - 10.) / 10.).clamp(0., 1.) * ((50. - t) / 10.).clamp(0., 1.)
}

fn landed(t: f64) -> Option<Vec<u8>> {
    Some(vec![u8::from(!(t >= 10. && t < 50.))])
}

const LAND: (&str, &str) = ("vehicle_land_detected", "bool landed;");

/// A flight whose height the autopilot, the distance sensor, the GPS and the barometer see each in its own way.
fn seen(auto: f64, bottom: fn(f64) -> f64, gps: f64, baro: f64) -> Vec<u8> {
    px4(60., &[
        (LAND.0, LAND.1, &|t| landed(t)),
        ("vehicle_local_position", "float z;float vz;float dist_bottom;bool dist_bottom_valid;", &move |t| Some([f(&[-hill(t, auto) - t.sin() / 1e3, 0.01 * t.sin(), 0.1 + bottom(t)]), vec![1]].concat())),
        ("vehicle_gps_position", "double altitude_msl_m;float epv;float eph;uint8_t satellites_used;uint8_t fix_type;", &move |t| Some([(200. + hill(t, gps)).to_le_bytes().to_vec(), f(&[0.67, 0.5]), vec![14, 4]].concat())),
        ("vehicle_air_data", "float baro_alt_meter;", &move |t| Some(f(&[300. + hill(t, baro)]))),
    ])
}

#[test]
fn the_gps_may_not_go_beyond_a_limit_that_held() {
    let d = held(&[("1.ulg", seen(5.9, |t| hill(t, 5.9), 8.3, 9.2))], "Height highest <= 7 m\nHeight highest <= 8 m\nHeight highest <= 9 m\nHeight highest <= 5 m\nHeight stays <= 12 m");
    let a = answers(&d);
    open_because(&a[0].1, "The GPS reads up to 8.3 m");
    assert!(a[1].1 == Answer::Held && a[2].1 == Answer::Held && a[3].1 == Answer::Crossed && a[4].1 == Answer::Held, "{a:?}");
    says(&d, "limit ≤ 8 m. 401 samples, longest gap 0.10 s; distance sensor up to 5.9 m; GPS up to 8.3 m, within the GPS vertical accuracy of 0.67 m; barometer up to 9.2 m, shown only, because it drifts with the weather.");
    says(&d, "limit ≤ 12 m. 401 samples, longest gap 0.10 s; distance sensor up to 5.9 m; GPS up to 8.3 m; barometer up to 9.2 m.");
    // The other way round: whether it got there.
    let d = held(&[("1.ulg", seen(100., |t| hill(t, 100.).min(9.), 80., 100.))], "Height highest >= 95 m\nHeight highest >= 79 m");
    open_because(&answers(&d)[0].1, "The GPS reads up to 80 m");
    assert_eq!(answers(&d)[1].1, Answer::Held, "a distance sensor sees only as far as it can");
}

#[test]
fn the_distance_sensor_may_not_go_beyond_a_limit_that_held() {
    // Never a metre apart at the top. Below that it is for 5 s, and then over the limit for 0.4 s only.
    let d = held(&[("1.ulg", seen(7.6, |t| hill(t, 8.2), 7.6, 7.6)), ("2.ulg", seen(7.6, |t| if (25. ..25.45).contains(&t) { 8.2 } else if t > 30. && t < 35. { 5. } else { hill(t, 7.6) }, 7.6, 7.6))], "Height highest <= 8 m");
    let a = answers(&d);
    open_because(&a[0].1, "The distance sensor reads up to 8.2 m");
    assert_eq!(a[1].1, Answer::Held);
    says(&d, "distance sensor up to 8.2 m, outside the limit for only 0.4 s");
}

#[test]
fn a_speed_that_the_autopilot_does_not_trust_is_no_speed() {
    let log = |bad: fn(f64) -> bool, speed: f64| px4(60., &[
        (LAND.0, LAND.1, &|t| landed(t)),
        ("vehicle_local_position", "float z;float vx;float vy;float vz;bool v_xy_valid;bool v_z_valid;bool z_valid;", &move |t| {
            let ok = u8::from(!bad(t));
            Some([f(&[-hill(t, 20.) - t.sin() / 1e3, if t > 30. && t < 32. { speed } else { 0.04 }, 0.01 * t.sin(), 0.01 * t.sin()]), vec![ok, ok, ok]].concat())
        }),
    ]);
    let text = "Ground speed stays <= 12 m/s\nClimb stays -3..3 m/s\nHeight highest <= 30 m\nvehicle_local_position.vx stays <= 12 no unit";
    let d = held(&[("1 never.ulg", log(|_| true, 0.)), ("2 for a while.ulg", log(|t| (20. ..25.).contains(&t), 0.)), ("3 on the ground.ulg", log(|t| t < 8., 0.)), ("4 crossed.ulg", log(|t| (20. ..25.).contains(&t), 15.))], text);
    let a = answers(&d);
    open_because(&a[0].1, "The autopilot marks its ground speed as not valid for 40");
    open_because(&a[1].1, "not valid for 5.0 s");
    assert_eq!((&a[2].1, &a[3].1), (&Answer::Held, &Answer::Crossed), "{a:?}");
    open_because(&a[4].1, "climb rate as not valid");
    open_because(&a[5].1, "climb rate as not valid for 5.0 s");
    open_because(&a[9].1, "altitude as not valid for 5.0 s");
    assert!(a[6].1 == Answer::Held && a[10].1 == Answer::Held, "{a:?}");
    // The signal by its name is not better than the channel.
    open_because(&a[13].1, "not valid for 5.0 s");
    // Over the whole log, what came before the first valid one is no loss.
    let d = held(&[("1.ulg", log(|t| t < 8., 0.)), ("2.ulg", log(|t| (3. ..8.).contains(&t), 0.))], "over the whole log\nGround speed stays <= 12 m/s");
    assert_eq!(answers(&d)[0].1, Answer::Held);
    open_because(&answers(&d)[1].1, "not valid for 5.0 s");
}

/// ArduPilot messages by name, ten rows a second, from 0 to 60 s.
struct Kind<'a> {
    name: &'a str,
    types: &'a str,
    fields: &'a str,
    rows: &'a dyn Fn(f64) -> Vec<Vec<u8>>,
}

fn ardu(kinds: &[Kind]) -> Vec<u8> {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 1, 11 + 64, "MSG", "QZ", "TimeUS,Message");
    let mut m = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
    m.resize(64, 0);
    for (i, k) in kinds.iter().enumerate() {
        let size: u8 = k.types.bytes().map(|t| match t { b'Q' => 8, b'f' => 4, b'B' => 1, _ => 2 }).sum();
        fmt(&mut v, i as u8 + 2, 3 + size, k.name, k.types, &format!("TimeUS,{}", k.fields));
    }
    message(&mut v, 1, &[1u64.to_le_bytes().to_vec(), m].concat());
    for i in 0..=600u64 {
        for (n, k) in kinds.iter().enumerate() {
            for r in (k.rows)(i as f64 / 10.) {
                message(&mut v, n as u8 + 2, &[&(i * 100_000).to_le_bytes()[..], &r].concat());
            }
        }
    }
    v
}

const FLEW: Kind = Kind { name: "EV", types: "QB", fields: "Id", rows: &|t| if t == 10. { vec![vec![28]] } else if t == 50. { vec![vec![18]] } else { vec![] } };

fn tuned(top: f64) -> impl Fn(f64) -> Vec<Vec<u8>> {
    move |t| vec![f(&[hill(t, top) + t.sin() / 1e3])]
}

#[test]
fn a_gps_without_a_fix_knows_no_speed() {
    let alt = tuned(60.);
    let log = |gps: &dyn Fn(f64) -> Vec<Vec<u8>>, sure: u8| ardu(&[FLEW, Kind { name: "CTUN", types: "Qf", fields: "Alt", rows: &alt }, Kind { name: "GPS", types: "QBBBffB", fields: "I,Status,NSats,Spd,VZ,U", rows: gps }, Kind { name: "GPA", types: "QBffB", fields: "I,HAcc,VAcc,VV", rows: &|_| vec![[vec![0], f(&[0.5, 0.7]), vec![sure]].concat()] }]);
    let row = |i: u8, status: u8, speed: f64, down: f64, used: u8| [vec![i, status, 12], f(&[speed, down]), vec![used]].concat();
    let text = "Ground speed stays <= 12 m/s\nClimb stays -3..3 m/s";
    let dead = log(&|_| vec![row(0, 1, 0., 0., 1)], 1);
    let lost = log(&|t| vec![row(0, if (20. ..25.).contains(&t) { 1 } else { 3 }, 4. + t.sin(), 0.5 * t.sin(), 1)], 1);
    let late = log(&|t| vec![row(0, if t < 8. { 1 } else { 3 }, 4. + t.sin(), 0.5 * t.sin(), 1)], 1);
    // The receiver says that it is sure, and writes nothing but zeros while the barometer climbs.
    let zeros = log(&|_| vec![row(0, 3, 0., 0., 1)], 1);
    let flat = log(&|t| vec![row(0, 3, 4. + t.sin(), 0., 1)], 0);
    // The first one died at 20 s, and from then on it flew with the second one, 15 m/s fast.
    let two = log(&|t| vec![row(0, if t < 20. { 3 } else { 1 }, if t < 20. { 4. } else { 0. }, 0.1 * t.sin(), u8::from(t < 20.)), row(1, 3, 15., 0.1 * t.sin(), u8::from(t >= 20.))], 1);
    let a = answers(&held(&[("1.bin", dead), ("2.bin", lost), ("3.bin", late), ("4.bin", zeros), ("5.bin", flat), ("6.bin", two)], text));
    open_because(&a[0].1, "The GPS had no fix for 40");
    open_because(&a[1].1, "The GPS had no fix for 5.0 s");
    assert_eq!(a[2].1, Answer::Held);
    assert_eq!((a[5].1.clone(), a[5].0.map(f64::round)), (Answer::Crossed, Some(15.)), "the one that it flew with");
    open_because(&a[6].1, "The GPS had no fix for 40");
    open_because(&a[7].1, "The GPS had no fix for 5.0 s");
    assert_eq!(a[8].1, Answer::Held);
    open_because(&a[9].1, "stayed at 0 m/s");
    open_because(&a[10].1, "does not report vertical speed");
    assert_eq!(a[11].1, Answer::Held);
}

#[test]
fn an_error_of_nothing_at_all_is_not_known() {
    let log = |error: &dyn Fn(f64) -> f64| ardu(&[FLEW, Kind { name: "GPA", types: "Qff", fields: "HAcc,VAcc", rows: &|t| vec![f(&[error(t), 0.])] }]);
    let d = held(&[("1.bin", log(&|_| 0.)), ("2.bin", log(&|t| if t < 2. { 0. } else { 0.8 + t / 1e3 })), ("3.bin", log(&|t| if (20. ..22.).contains(&t) { 0. } else { 0.8 + t / 1e3 }))], "GPS error stays <= 1.5 m");
    let a = answers(&d);
    open_because(&a[0].1, "GPA.HAcc never exceeds 0, so the receiver does not report its accuracy");
    assert_eq!(a[1].1, Answer::Held, "before the first fix it may say nothing");
    open_because(&a[2].1, "The receiver did not report its accuracy for 2.0 s");
}

#[test]
fn a_distance_sensor_that_sees_nothing_on_the_ground_is_asked_all_the_same() {
    let alt = tuned(9.);
    // 2 is too close for the sensor, and 4 is good.
    let log = |from: f64| ardu(&[FLEW, Kind { name: "CTUN", types: "Qf", fields: "Alt", rows: &alt }, Kind { name: "RFND", types: "QBfBB", fields: "Instance,Dist,Stat,Orient", rows: &|t| {
        let h = hill(t, 13.);
        vec![[vec![0], f(&[0.1 + h]), vec![if h > 0.2 && t > from { 4 } else { 2 }, 25]].concat()]
    } }]);
    let d = held(&[("1.bin", log(0.)), ("2.bin", log(30.))], "Height highest <= 10 m\nHeight highest <= 14 m");
    let a = answers(&d);
    open_because(&a[0].1, "The distance sensor reads up to 13");
    assert_eq!(a[2].1, Answer::Held);
    // Its first good reading comes 20 s after the takeoff, far up. Nobody knows what it would have said on the ground.
    assert_eq!(a[1].1, Answer::Held);
    says(&d, "2.bin: The distance sensor had no valid reading on the ground, so the altitude was not compared with it");
}

#[test]
fn a_sensor_that_looks_ahead_measures_no_height() {
    let alt = tuned(8.);
    let log = |down: f64| ardu(&[FLEW, Kind { name: "CTUN", types: "Qf", fields: "Alt", rows: &alt }, Kind { name: "RFND", types: "QBfBB", fields: "Instance,Dist,Stat,Orient", rows: &|t| {
        let mut v = vec![[vec![0], f(&[if t < 15. { 12. } else { 40. }]), vec![4, 0]].concat()];
        if down > 0. {
            v.push([vec![1], f(&[0.1 + hill(t, down)]), vec![4, 25]].concat());
        }
        v
    } }]);
    let d = held(&[("1.bin", log(0.)), ("2.bin", log(12.))], "Height highest <= 10 m");
    let a = answers(&d);
    assert!(a[0].1 == Answer::Held && d.notes(0).iter().all(|n| !n.contains("distance sensor")), "{:?}", d.notes(0));
    open_because(&a[1].1, "The distance sensor reads up to 12 m");
}

/// Logs come in one after the other. What is shown before anybody picked one is the first of the list as it is by then.
#[test]
fn the_first_of_the_list_is_shown_until_somebody_picks() {
    let d = held(&[("knepp-log_594_2026-4-24-06-04-18.ulg", seen(5.9, |t| hill(t, 5.9), 5.9, 5.9)), ("knepp-log_600_2026-4-24-11-19-30.ulg", seen(9., |t| hill(t, 9.), 9., 9.))], "Climb stays <= 3 m/s\nHeight highest <= 7 m");
    let at = |d: &Day| day_out::first(d).map(|(f, c, t)| (f, d.files[f].channels[c].name.clone(), t.map(|t| (t * 10.).round() / 10.)));
    assert_eq!(at(&d), Some((1, "Altitude".into(), Some(26.7))), "{}", day_out::words(&d));
    // With the first log alone everything held, so its first answer is shown.
    let mut one = d.clone();
    (one.files, one.numbers) = (vec![d.files[0].clone()], vec![d.numbers[0].clone()]);
    one.hold(limits("Climb stays <= 3 m/s\nHeight highest <= 7 m").unwrap());
    assert_eq!(at(&one).map(|a| (a.0, a.1)), Some((0, "Climb rate".into())));
    one.hold(limits("").unwrap());
    assert_eq!(at(&one), Some((0, "Altitude".into(), None)));
    assert_eq!(day_out::both_ends(&d.files[1].name), "knepp-log_600…4-11-19-30.ulg");
    assert_eq!(day_out::both_ends("skyhunter-00000006.BIN"), "skyhunter-00000006.BIN");
    let below: Vec<String> = day_out::order(&d).iter().map(|i| day_out::below(&d, &d.verdicts[*i])).collect();
    assert!(below[0].starts_with("Out of limits from 17.8 s to ") && below[0].ends_with(" s.") && below[1].starts_with("401 samples, longest gap 0.10 s"), "{below:?}");
}

/// One early sample that the autopilot marks as not valid, on the ground, and later numbers that are no numbers at all,
/// in flight at the top: those are not read, so a limit on the height cannot have held.
#[test]
fn numbers_that_are_missing_count_also_beside_marks() {
    let log = px4(60., &[
        (LAND.0, LAND.1, &|t| landed(t)),
        ("vehicle_local_position", "float z;bool z_valid;", &|t| {
            let z = if (29.0..29.6).contains(&t) { f64::NAN } else { -hill(t, 10.) };
            Some([f(&[z]), vec![u8::from(t >= 1.)]].concat())
        }),
    ]);
    let d = held(&[("1.ulg", log)], "Height highest <= 12 m");
    open_because(&answers(&d)[0].1, "NaN");
}

/// Seen on a real flight: the satellites were lost, and the autopilot's own speed ran away to -40 m/s. The answer stays a FAIL,
/// and beside it stands from when on the speed is an estimate, and the largest one before that.
#[test]
fn a_speed_after_the_gps_was_lost_is_said_to_be_an_estimate() {
    // The speed is 2 m/s down at 20 s and 30 m/s down at 45 s. The GPS is without satellites from `from` to `to`.
    let log = |from: f64, to: f64, by_fix: bool| px4(60., &[
        (LAND.0, LAND.1, &|t| landed(t)),
        ("vehicle_local_position", "float z;float vx;float vy;float vz;", &|t| Some(f(&[-hill(t, 9.) - t.sin() / 1e3, if t == 20. { 3. } else { 0.5 + t.sin() / 1e3 }, 0., if t == 20. { 2. } else if t == 45. { 30. } else { 0.01 * t.sin() }]))),
        ("vehicle_gps_position", "float eph;uint8_t satellites_used;uint8_t fix_type;", &move |t| {
            let gone = t >= from && t <= to;
            Some([f(&[0.5]), vec![if gone && !by_fix { 0 } else { 14 }, if gone && by_fix { 1 } else { 3 }]].concat())
        }),
    ]);
    let run = |l: Vec<u8>| held(&[("1.ulg", l)], "Climb rate -5..5 m/s");
    for by_fix in [false, true] {
        let d = run(log(40., 48., by_fix));
        assert_eq!(answers(&d)[0].1, Answer::Crossed, "a note never turns a FAIL");
        says(&d, "The GPS had no fix in flight, from 40.0 s to 48.0 s. Climb rate is the autopilot's own estimate from then on: its largest value, -30 m/s at 45.0 s, may not be what the vehicle did. Before that, the largest is -2 m/s at 20.0 s.");
        assert!(!day_out::words(&d).contains("Ground speed is the autopilot's own"), "the ground speed was largest before: {}", day_out::words(&d));
    }
    // Not lost, lost after the largest value, lost on the ground only, for half a second, or never there at all: nothing is said.
    for l in [log(70., 80., true), log(46., 49., true), log(52., 58., true), log(44.8, 45.2, true), log(0., 60., true)] {
        let d = run(l);
        assert!(answers(&d)[0].1 == Answer::Crossed && !day_out::words(&d).contains("own estimate"), "{}", day_out::words(&d));
    }
}

/// Seen on a real flight: the vehicle lay on the ground and its GPS, with a good fix, measured 0 m/s, while the autopilot's own
/// speed ran away to 62 m/s. The other way round is worse: a speed that the autopilot has too low must not pass.
#[test]
fn a_speed_that_the_gps_does_not_measure_is_said_and_never_passes() {
    // The speeds of the autopilot (north, down), then those of the GPS (over the ground, down), its own error and its fix.
    type Of = fn(f64) -> [f64; 2];
    let log = |auto: Of, gps: Of, error: f64, fix: u8| px4(60., &[
        (LAND.0, LAND.1, &|t| landed(t)),
        ("vehicle_local_position", "float z;float vx;float vy;float vz;", &move |t| Some(f(&[-hill(t, 9.) - t.sin() / 1e3, auto(t)[0] + t.sin() / 1e3, 0., auto(t)[1] + t.sin() / 1e3]))),
        ("vehicle_gps_position", "float eph;float s_variance_m_s;float vel_m_s;float vel_d_m_s;uint8_t satellites_used;uint8_t fix_type;", &move |t| Some([f(&[0.5, error, gps(t)[0], gps(t)[1]]), vec![14, fix]].concat())),
    ]);
    let run = |l: Vec<u8>, limit: &str| held(&[("1.ulg", l)], limit);
    let slow: Of = |_| [2., 0.];
    let burst: Of = |t| if (30. ..=35.).contains(&t) { [30., 30.] } else { [2., 0.] };
    let (ground, climb) = ("Ground speed <= 15 m/s", "Climb rate -5..5 m/s");
    // The autopilot says 30 and the GPS 2: crossed all the same, and said.
    for (limit, words) in [(ground, "The GPS and the autopilot do not agree about the ground speed for"), (climb, "The GPS and the autopilot do not agree about the climb rate for")] {
        let d = run(log(burst, slow, 0.3, 3), limit);
        assert_eq!(answers(&d)[0].1, Answer::Crossed, "the GPS never turns a FAIL");
        says(&d, words);
        says(&d, "The log does not show which is right.");
    }
    // The GPS says 30 and the autopilot 2: it does not pass.
    open_because(&answers(&run(log(slow, burst, 0.3, 3), ground))[0].1, "The GPS reads up to 30 m/s, outside the limit for 5.0 s, the autopilot 2");
    open_because(&answers(&run(log(slow, burst, 0.3, 3), climb))[0].1, "The GPS reads from -30 m/s");
    // A speed that has to be reached, and that the GPS never saw.
    open_because(&answers(&run(log(burst, slow, 0.3, 3), "Ground speed max >= 20 m/s"))[0].1, "The GPS reads up to 2 m/s");
    // Without a fix, with an error of its own that is large, for a moment, or a little late: the GPS says nothing against it.
    let blip: Of = |t| if (30. ..30.4).contains(&t) { [30., 0.] } else { [2., 0.] };
    let ramp: Of = |t| [2. + 12. * ((t - 30.) / 2.).clamp(0., 1.) * ((40. - t) / 2.).clamp(0., 1.), 0.];
    let late: Of = |t| [2. + 12. * ((t - 30.3) / 2.).clamp(0., 1.) * ((40.3 - t) / 2.).clamp(0., 1.), 0.];
    for l in [log(slow, burst, 0.3, 1), log(slow, burst, 20., 3), log(slow, blip, 0.3, 3), log(ramp, late, 0.3, 3), log(slow, slow, 0.3, 3)] {
        let d = run(l, ground);
        assert!(answers(&d)[0].1 == Answer::Held && !day_out::words(&d).contains("do not agree"), "{:?} {}", answers(&d), day_out::words(&d));
    }
}
