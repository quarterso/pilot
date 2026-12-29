//! One number of each flight, in their order of time, and a rule for how it may change.

mod round9_common;

use std::path::PathBuf;

use pilot::day::{day, limits, written, Answer, Day};
use pilot::day_out;
use pilot::trends::{deviation, line, read};
use pilot::ulog::write::{data, header, info_str, msg, subscribe};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(files: &[(String, Vec<u8>)], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-day-trends-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    for (n, b) in files {
        std::fs::write(f.0.join(n), b).unwrap();
    }
    day(&f.0, limits(text).unwrap()).unwrap()
}

/// 10 s with ten samples a second of one value.
fn flat(v: f64) -> Vec<u8> {
    ("time,load\n".to_string() + &(0..=100).map(|i| format!("{:.1},{v}\n", f64::from(i) / 10.)).collect::<String>()).into_bytes()
}

/// One flight a day at ten o'clock, with these values.
fn days(v: &[f64]) -> Vec<(String, Vec<u8>)> {
    v.iter().enumerate().map(|(i, v)| (format!("2026-12-{:02}_10-00-00.csv", i + 1), flat(*v))).collect()
}

fn one(files: &[(String, Vec<u8>)], text: &str) -> (Option<f64>, Answer) {
    let d = held(files, text);
    assert_eq!(d.verdicts.len(), 1, "{:?}", d.verdicts);
    (d.verdicts[0].value, d.verdicts[0].answer.clone())
}

fn open_because(a: &Answer, word: &str) {
    assert!(matches!(a, Answer::NotChecked(w) if w.contains(word)), "{word}: {a:?}");
}

fn near(v: f64, want: f64, by: f64) {
    assert!((v - want).abs() <= by, "{v} is not {want}");
}

/// The first set of F. J. Anscombe, Graphs in Statistical Analysis, The American Statistician 27 (1973), sorted by its x of 4 to
/// 14. He prints the line y = 3 + 0.5 x, the standard error 0.118 of its slope, and from the sum of squares 13.75 of what is
/// left a scatter of 1.24. Here x is 1 to 11, so the line begins 3 steps later, at 4.50.
const ANSCOMBE: [f64; 11] = [4.26, 5.68, 7.24, 4.82, 6.95, 8.81, 8.04, 8.33, 10.84, 7.58, 9.96];

#[test]
fn the_line_is_the_printed_one() {
    let x: Vec<f64> = (1..=11).map(f64::from).collect();
    let l = line(&x, &ANSCOMBE, 0.).unwrap();
    near(l.slope, 0.5, 0.0005);
    near(l.start, 4.5, 0.005);
    near(l.scatter, (13.75f64 / 9.).sqrt(), 0.005);
    // Student's t for 9 degrees of freedom is 2.262 in every table.
    near(l.off, 2.262 * 0.118, 0.001);
    assert!(line(&x[..2], &ANSCOMBE, 0.).is_none() && line(&[1., 1., 1.], &[1., 2., 3.], 0.).is_none());
}

/// The slope is 0.500 ± 0.267 per flight, so 0.8 is kept for sure, 0.2 is not for sure, and of 0.5 nobody can say.
#[test]
fn a_rule_is_held_against_the_whole_range_of_the_slope() {
    let f = days(&ANSCOMBE);
    let (v, a) = one(&f, "Trend: load mean rises <= 0.8 no unit per flight");
    near(v.unwrap(), 0.5, 0.0005);
    assert_eq!(a, Answer::Held);
    assert_eq!(one(&f, "Trend: load mean rises <= 0.77 no unit per flight").1, Answer::Held);
    open_because(&one(&f, "Trend: load mean rises <= 0.76 no unit per flight").1, "It takes more flights to tell");
    open_because(&one(&f, "Trend: load mean rises <= 0.24 no unit per flight").1, "from 11 flights");
    assert_eq!(one(&f, "Trend: load mean rises <= 0.23 no unit per flight").1, Answer::Crossed);
    assert_eq!(one(&f, "Trend: load mean falls <= 0.1 no unit per flight").1, Answer::Held);
    assert_eq!(one(&f, "Trend: load mean changes <= 0.2 no unit per flight").1, Answer::Crossed);
}

/// One more flight at 16 lies in 12.50 ± 3.96, worked out by hand with the formula of a single new observation.
#[test]
fn a_limit_for_the_flights_to_come() {
    let f = days(&ANSCOMBE);
    let (v, a) = one(&f, "Trend: load max <= 16.5 no unit for 5 more flights");
    near(v.unwrap(), 12.502, 0.001);
    assert_eq!(a, Answer::Held);
    open_because(&one(&f, "Trend: load max <= 16.4 no unit for 5 more flights").1, "may be beyond the limit");
    // It is there already: 10.84 on the ninth flight.
    let d = held(&f, "Trend: load max <= 10.5 no unit for 5 more flights");
    assert!(d.verdicts[0].answer == Answer::Crossed && day_out::below(&d, &d.verdicts[0]).contains("light 9 of 11"), "{:?}", d.trends);
    // 1, 2, 3 and so on to 6: 9 on the ninth flight.
    let up = days(&[1., 2., 3., 4., 5., 6.]);
    assert_eq!(one(&up, "Trend: load max <= 10 no unit for 3 more flights with 10 % to spare").1, Answer::Held);
    assert_eq!(one(&up, "Trend: load max <= 10 no unit for 3 more flights with 11 % to spare").1, Answer::Crossed);
    assert_eq!(one(&up, "Trend: load max <= 8.9 no unit for 3 more flights").1, Answer::Crossed);
    open_because(&one(&up, "Trend: load max <= 100 no unit for 7 more flights").1, "further than 6 flights can tell");
}

#[test]
fn few_flights_say_nothing() {
    open_because(&one(&days(&[1., 2., 3., 4.]), "Trend: load mean rises <= 5 no unit per flight").1, "needs 5 flights with a value, and there are 4");
    assert_eq!(one(&days(&[1., 2., 3., 4., 5.]), "Trend: load mean rises <= 5 no unit per flight").1, Answer::Held);
    // A copy is no flight of its own.
    let mut f = days(&[1., 2., 3., 4.]);
    f.push(("2026-12-05_10-00-00.csv".into(), flat(4.)));
    open_because(&one(&f, "Trend: load mean rises <= 5 no unit per flight").1, "there are 4");
}

#[test]
fn the_order_is_that_of_time_or_not_known() {
    // By their names the last one comes first.
    let mut f: Vec<(String, Vec<u8>)> = (1..=6).map(|i| (format!("{}_2026-12-{i:02}_10-00-00.csv", ["f", "e", "d", "c", "b", "a"][i - 1]), flat(i as f64))).collect();
    let d = held(&f, "Trend: load mean rises <= 2 no unit per flight");
    near(d.verdicts[0].value.unwrap(), 1., 1e-9);
    // A mean over time is a sum of 100 pieces, so its last digit can be off.
    assert_eq!(d.trends[0].points.len(), 6);
    d.trends[0].points.iter().zip([1., 2., 3., 4., 5., 6.]).for_each(|(p, want)| near(p.value.unwrap(), want, 1e-12));
    f[2].0 = "third.csv".into();
    open_because(&one(&f, "Trend: load mean rises <= 2 no unit per flight").1, "When third.csv flew is not known");
    // The same moment twice.
    f[2].0 = "g_2026-12-02_10-00-00.csv".into();
    open_because(&one(&f, "Trend: load mean rises <= 2 no unit per flight").1, "flew first is not known");
}

#[test]
fn a_flight_with_a_hole_makes_no_pass() {
    let mut f = days(&[1., 1.1, 1.2, 1.3, 1.4, 1.5]);
    // Nothing from 3 to 8 s in the fourth flight, where it may have been anything.
    f[3].1 = String::from_utf8(flat(1.3)).unwrap().lines().filter(|l| !["3.", "4.", "5.", "6.", "7."].iter().any(|s| l.starts_with(s))).map(|l| format!("{l}\n")).collect::<String>().into_bytes();
    let d = held(&f, "Trend: load mean rises <= 1 no unit per flight\nTrend: load mean rises <= 0.05 no unit per flight");
    open_because(&d.verdicts[0].answer, "2026-12-04_10-00-00.csv does not count: The signal has a gap");
    assert_eq!(d.verdicts[1].answer, Answer::Crossed);
    assert_eq!(d.exit(), 3);
    // A file that is no log at all.
    f[3].1 = b"\0\0\0".to_vec();
    open_because(&one(&f, "Trend: load mean rises <= 1 no unit per flight").1, "2026-12-04_10-00-00.csv could not be read");
}

/// 80 W is 80000 mW, and as numbers it is less than 800. Pilot knows neither unit, so a rule for them says "no unit".
#[test]
fn a_flight_in_another_unit_makes_no_pass() {
    let log = |unit: &str, v: f64| (format!("time,power\ns,{unit}\n") + &(0..=100).map(|i| format!("{:.1},{v}\n", f64::from(i) / 10.)).collect::<String>()).into_bytes();
    let f = |last: &str, v: f64| (1..=5).map(|i| (format!("2026-12-{i:02}_10-00-00.csv"), if i < 5 { log("mW", 799. + f64::from(i)) } else { log(last, v) })).collect::<Vec<_>>();
    let text = "Trend: power mean rises <= 500 no unit per flight";
    open_because(&one(&f("W", 80.), text).1, "2026-12-05_10-00-00.csv does not count: The log has power in W, and 2026-12-01_10-00-00.csv has it in mW");
    // One log that gives no unit may be in any.
    open_because(&one(&f("-", 80.), text).1, "2026-12-05_10-00-00.csv does not count: The log gives no unit for power, and 2026-12-01_10-00-00.csv has it in mW");
    // The same unit in each.
    assert_eq!(one(&f("mW", 804.), text).1, Answer::Held);
}

/// The sixth flight has its load of 90 at 80 W. Read as 80 mW it was never over 100, and the flight was left out.
#[test]
fn a_condition_in_another_unit_leaves_no_flight_out() {
    let log = |unit: &str, load: f64, power: f64| (format!("time,load,power\ns,-,{unit}\n") + &(0..=100).map(|i| format!("{:.1},{load},{power}\n", f64::from(i) / 10.)).collect::<String>()).into_bytes();
    let f = |unit: &str, load: f64, power: f64| (1..=6).map(|i| (format!("2026-12-{i:02}_10-00-00.csv"), if i < 6 { log("mW", f64::from(i), 800.) } else { log(unit, load, power) })).collect::<Vec<_>>();
    let text = "Trend: load mean while power > 100 no unit rises <= 2 no unit per flight";
    open_because(&one(&f("W", 90., 80.), text).1, "The log has power in W");
    assert_eq!(one(&f("mW", 6., 800.), text).1, Answer::Held);
}

/// 20 A from 2 to 6 s with a load of its own, and 1 A else with a load of 99.
fn pull(v: f64, amps: f64) -> Vec<u8> {
    ("time,current_a,load\n".to_string() + &(0..=100).map(|i| { let on = (20..=60).contains(&i); format!("{:.1},{},{}\n", f64::from(i) / 10., if on { amps } else { 1. }, if on { v } else { 99. }) }).collect::<String>()).into_bytes()
}

#[test]
fn only_a_part_of_the_flight_counts() {
    let mut f: Vec<(String, Vec<u8>)> = (1..=6).map(|i| (format!("2026-12-{i:02}_10-00-00.csv"), pull(f64::from(i), 20.))).collect();
    // The third one never drew that much. It needs no number, and it stays the third.
    f[2].1 = pull(50., 2.);
    let text = "Trend: load max while current_a > 10 A rises <= 1.5 no unit per flight";
    let d = held(&f, text);
    assert_eq!(d.verdicts[0].answer, Answer::Held, "{:?}", d.trends);
    near(d.verdicts[0].value.unwrap(), 1., 1e-9);
    let p = &d.trends[0].points;
    assert!(p[2].value.is_none() && p[2].without.contains("no such time") && p[3].value == Some(4.) && p[3].number == 4, "{p:?}");
    near(p[0].seconds, 4., 1e-6);
    // A hole in the current: nobody knows whether more of the flight belongs to it.
    f[4].1 = String::from_utf8(pull(5., 20.)).unwrap().lines().filter(|l| !["7.", "8."].iter().any(|s| l.starts_with(s))).map(|l| format!("{l}\n")).collect::<String>().into_bytes();
    open_because(&one(&f, text).1, "current_a has a gap");
}

/// 60 s with ten samples a second, in the air from 10 to 50 s, with two batteries at 15 V and 5 A. Battery 1 gives 30 A from 20 to
/// 30 s and keeps its voltage. Battery 2 gives 40 A from 35 to 40 s and falls to `low` meanwhile.
fn two_packs(low: f32) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;float current_a;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "battery_status");
    subscribe(&mut v, 1, 2, "battery_status");
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let (first, second) = ((20. ..30.).contains(&t), (35. ..40.).contains(&t));
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        for (id, volts, amps) in [(1, 15f32, if first { 30f32 } else { 5. }), (2, if second { low } else { 15. }, if second { 40. } else { 5. })] {
            data(&mut v, id, &[&stamp[..], &volts.to_le_bytes()[..], &amps.to_le_bytes()[..]].concat());
        }
    }
    v
}

/// The voltage of battery 2 was taken from the times when battery 1 gave its current, 15 V in every flight, and passed.
#[test]
fn a_battery_goes_with_its_own_current() {
    // 13.8 V, 13.6 V and so on: 0.2 V less in each flight.
    let f: Vec<(String, Vec<u8>)> = (1..=6).map(|i| (format!("2026-12-{i:02}_10-00-00.ulg"), two_packs(14. - 0.2 * i as f32))).collect();
    let d = held(&f, "Trend: Battery voltage min while Battery current > 20 A falls <= 0.1 V per flight");
    assert_eq!(d.verdicts.iter().map(|v| v.answer.clone()).collect::<Vec<_>>(), [Answer::Held, Answer::Crossed], "{:?}", d.trends);
    near(d.trends[0].points[0].value.unwrap(), 15., 1e-5);
    near(d.trends[1].points[0].value.unwrap(), 13.8, 1e-5);
    // With a number behind one name only, nothing says which battery the other one is.
    open_because(&one(&f, "Trend: Battery voltage 2 min while Battery current > 20 A falls <= 0.1 V per flight").1, "\"Battery current\" does not say which one");
    assert_eq!(one(&f, "Trend: Battery voltage 2 min while Battery current 2 > 20 A falls <= 0.1 V per flight").1, Answer::Crossed);
}

/// 60 s with ten samples a second, in the air from 10 to 50 s: a climb to 14 s, a cruise at 12 m/s from 20 to 30 s, else a hover.
fn px4(hover: f32, cruise: f32) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "vehicle_local_position:uint64_t timestamp;float vx;float vy;float vz;", "actuator_motors:uint64_t timestamp;float[1] control;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    for (i, n) in ["vehicle_land_detected", "vehicle_local_position", "actuator_motors"].iter().enumerate() {
        subscribe(&mut v, 0, i as u16, n);
    }
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let (fast, up) = ((20. ..30.).contains(&t), (10. ..14.).contains(&t));
        let vx = (if fast { 12. } else { 0.2 } + 0.05 * (t * 1.7).sin()) as f32;
        let vz = (if up { -2. } else { 0. } + 0.05 * (t * 1.3).cos()) as f32;
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        data(&mut v, 1, &[&stamp[..], &vx.to_le_bytes()[..], &0f32.to_le_bytes()[..], &vz.to_le_bytes()[..]].concat());
        data(&mut v, 2, &[&stamp[..], &(if fast || up { cruise } else { hover }).to_le_bytes()[..]].concat());
    }
    v
}

#[test]
fn hover_is_told_from_cruise_and_climb() {
    // 0.50, 0.51 and so on in the hover, and anything in between.
    let f: Vec<(String, Vec<u8>)> = [0.9, 0.7, 0.8, 0.6, 0.95].iter().enumerate().map(|(i, c)| (format!("2026-12-{:02}_10-00-00.ulg", i + 1), px4(0.5 + i as f32 / 100., *c))).collect();
    let d = held(&f, "Trend: actuator_motors.control[0] mean in hover rises <= 0.012 no unit per flight\nTrend: actuator_motors.control[0] mean in hover rises <= 0.008 no unit per flight");
    assert_eq!((&d.verdicts[0].answer, &d.verdicts[1].answer), (&Answer::Held, &Answer::Crossed), "{:?}", d.trends);
    near(d.verdicts[0].value.unwrap(), 0.01, 1e-5);
    // 14 to 20 s and 30 to 50 s.
    near(d.trends[0].points[0].seconds, 26., 0.5);
}

/// The speed of light in air by A. A. Michelson, 1879, as the Statistical Reference Datasets of NIST have it, with the mean
/// 299.852400000000 and the standard deviation 0.0790105478190518 that NIST certifies.
const MICHELSON: [f64; 100] = [
    299.85, 299.74, 299.90, 300.07, 299.93, 299.85, 299.95, 299.98, 299.98, 299.88, 300.00, 299.98, 299.93, 299.65, 299.76, 299.81, 300.00, 300.00, 299.96, 299.96,
    299.96, 299.94, 299.96, 299.94, 299.88, 299.80, 299.85, 299.88, 299.90, 299.84, 299.83, 299.79, 299.81, 299.88, 299.88, 299.83, 299.80, 299.79, 299.76, 299.80,
    299.88, 299.88, 299.88, 299.86, 299.72, 299.72, 299.62, 299.86, 299.97, 299.95, 299.88, 299.91, 299.85, 299.87, 299.84, 299.84, 299.85, 299.84, 299.84, 299.84,
    299.89, 299.81, 299.81, 299.82, 299.80, 299.77, 299.76, 299.74, 299.75, 299.76, 299.91, 299.92, 299.89, 299.86, 299.88, 299.72, 299.84, 299.85, 299.85, 299.78,
    299.89, 299.84, 299.78, 299.81, 299.76, 299.81, 299.79, 299.81, 299.82, 299.85, 299.87, 299.87, 299.81, 299.74, 299.81, 299.94, 299.95, 299.80, 299.81, 299.87,
];

#[test]
fn the_standard_deviation_is_the_certified_one() {
    near(MICHELSON.iter().sum::<f64>() / 100., 299.8524, 1e-9);
    near(deviation(&MICHELSON).unwrap(), 0.0790105478190518, 1e-12);
    assert!(deviation(&[1.]).is_none() && deviation(&[2., 2.]) == Some(0.));
    // And out of a log. Without a rule it is shown, and nothing is held against it.
    let t = "time,light\n".to_string() + &MICHELSON.iter().enumerate().map(|(i, v)| format!("{:.1},{v}\n", i as f64 / 10.)).collect::<String>();
    let d = held(&[("2026-12-01.csv".into(), t.into_bytes())], "Trend: light standard deviation");
    assert!(d.verdicts.is_empty() && d.trends.len() == 1, "{:?}", d.trends);
    near(d.trends[0].points[0].value.unwrap(), 0.0790105478190518, 1e-9);
}

#[test]
fn a_line_is_read_or_refused_with_what_to_write() {
    for good in ["Trend: Vibration mean in hover rises <= 0.5 m/s² per flight", "a*.ulg: Trend: Battery voltage min while Battery current > 20 A falls at most 0.05 V per flight [PWR-2]", "trend: Clipping max changes no more than 3 per flight", "Trend: Vibration max in Mission <= 30 m/s² after 5 more flights with 10 % to spare", "Trend: Roll worst"] {
        assert!(matches!(read(good), Ok(Some(_))), "{good}: {:?}", read(good));
    }
    let l = read("a*.ulg: Trend: Vibration max in Mission <= 30 m/s² for 5 more flights with 10 % to spare [VIB-1]").unwrap().unwrap().1;
    assert_eq!((l.file.as_deref(), l.of.as_str(), l.most, l.unit.as_str(), l.requirement.as_deref()), (Some("a*.ulg"), "Vibration max in Mission", Some(27.), "m/s²", Some("VIB-1")));
    assert_eq!(read("Vibration max <= 30 m/s²"), Ok(None));
    for (bad, why) in [
        ("Trend: Vibration rises <= 0.5 m/s² per flight", "write mean, max, min"),
        ("Trend: Vibration mean rises <= 0.5 per flight", "has no unit"),
        ("Trend: Vibration mean rises <= 0.5 m/s²", "per flight"),
        ("Trend: Vibration mean rises <= -0.5 m/s² per flight", "not below 0"),
        ("Trend: Vibration mean rises 0.5 m/s² per flight", "how much it rises at most"),
        ("Trend: Vibration mean <= 30 m/s²", "for 5 more flights"),
        ("Trend: Vibration mean <= 30 m/s² for many more flights", "not a number of flights"),
        ("Trend: Vibration mean <= 30 furlongs for 5 more flights", "not recognized"),
        ("Trend: Vibration mean rises <= 0,5 m/s² per flight", "comma"),
    ] {
        let w = written(bad);
        assert!(w.bad.len() == 1 && w.bad[0].1.contains(why), "{bad}: {w:?}");
    }
    // In volts, held against amperes.
    let t = |i: u32| ("time,cell_volt_v\n".to_string() + &(0..=100).map(|k| format!("{:.1},{}\n", f64::from(k) / 10., 3. + f64::from(i) / 100.)).collect::<String>()).into_bytes();
    let f: Vec<(String, Vec<u8>)> = (1..=5).map(|i| (format!("2026-12-{i:02}.csv"), t(i))).collect();
    open_because(&one(&f, "Trend: cell_volt_v mean rises <= 1 A per flight").1, "in V, and the trend is in A");
    assert_eq!(one(&f, "Trend: cell_volt_v mean rises <= 0.02 V per flight").1, Answer::Held);
}

#[test]
fn the_command_the_page_and_the_json_say_it() {
    let f = days(&[1., 2., 3., 4., 5., 6.]);
    let text = "Trend: load mean rises <= 0.5 no unit per flight\nload max <= 100 no unit";
    let d = held(&f, text);
    let html = quarter_report::page::page(&day_out::report(&d, ""));
    assert!(html.contains("Trend: load mean") && html.contains("<circle") && html.contains("by the date and time in their names"), "{html}");
    let brief = quarter_report::page::page(&day_out::brief(&d, "", &Default::default()));
    assert!(brief.contains("Failed trends"), "{brief}");
    // Each flight kept its own limit, and stays a PASS.
    assert!(pilot::day_rows::rows(&d).iter().all(|r| r.word == "PASS"));
    assert!(pilot::day_rows::loose(&d)[0].starts_with("FAIL: load mean trend"), "{:?}", pilot::day_rows::loose(&d));
    let folder = round9_common::folder();
    let files: Vec<(String, String)> = f.into_iter().map(|(n, b)| (format!("d/{n}"), String::from_utf8(b).unwrap())).chain([("d/limits.txt".to_string(), text.to_string())]).collect();
    round9_common::put(&folder, &files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
    let (code, _, j) = round9_common::once(&folder, &["flights"], &["d"]);
    assert_eq!(code, Some(3), "{j}");
    round9_common::close(&j["trends"][0]["flights"][5]["value"], 6., 1e-12);
    round9_common::close(&j["trends"][0]["line"]["per_flight"], 1., 1e-9);
    assert!(j["limits"].as_array().unwrap().iter().any(|l| l["file"] == "All flights" && l["verdict"] == "FAIL"), "{j}");
    std::fs::remove_dir_all(folder).ok();
}
