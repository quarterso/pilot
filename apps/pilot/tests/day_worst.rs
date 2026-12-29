//! Where several sensors share one place on a page, the worst of them has it, with its name and how many there are.

use pilot::day::{Answer, Channel, Day, File, day, limits};
use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::{day_out, sample};
use quarter_report::{Cell, Part};

/// Three receivers with these fewest satellites, each with samples that are never better than 30.
fn day_with(of: &[f64], more: &str) -> Day {
    // A folder of its own for each call: two tests with the same numbers ran at once, and one removed the other's.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-worst-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1.ulg"), sample::flight(6.5, 18., false)).unwrap();
    let mut d = day(&dir, limits("Satellites min >= 10").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let f: &mut File = &mut d.files[0];
    let first = f.channels.iter().position(|c| c.name == "Satellites").unwrap();
    let made: Vec<Channel> = of.iter().enumerate().map(|(k, least)| {
        let mut c = f.channels[first].clone();
        c.name = if k == 0 { "Satellites".into() } else { format!("Satellites {}", k + 1) };
        let n = c.series.v.len();
        c.series.v = (0..n).map(|i| if least.is_nan() { f64::NAN } else if i == n / 2 { *least } else { 30. }).collect();
        c
    }).collect();
    f.channels.remove(first);
    f.channels.extend(made);
    d.numbers = vec![d.files[0].numbers(false)];
    d.hold(limits(&format!("Satellites min >= 10{more}")).unwrap());
    d
}

fn cell(d: &Day, limit: usize) -> String {
    let r = day_out::report(d, "");
    let t = r.parts.iter().find_map(|p| match p { Part::Table(t) if t.title == "Results by flight" => Some(t), _ => None }).unwrap();
    match &t.rows[0][limit + 1] { Cell::Text(s) => s.clone(), c => panic!("{c:?}") }
}

#[test]
fn the_cell_of_three_receivers_says_the_worst() {
    // As in a public log: 20, 12 and 20, and the first one is not the one to show.
    let c = cell(&day_with(&[20., 12., 20.], ""), 0);
    assert!(c.starts_with("PASS: 12 (Satellites 2, worst of 3, ") && c.contains("longest gap"), "{c}");
    // Of two that failed, the one that is further out. The others are counted.
    let c = cell(&day_with(&[9., 20., 4.], ""), 0);
    assert!(c.starts_with("FAIL: 4, Satellites 3, worst of 3, out of limits ") && c.ends_with(", 2 of 3 failed"), "{c}");
    let c = cell(&day_with(&[20., f64::NAN, 4.], ""), 0);
    assert!(c.starts_with("FAIL: 4, Satellites 3") && c.ends_with(", 1 of 3 failed, 1 not checked"), "{c}");
    // One that is open is never hidden behind two that passed.
    assert_eq!(cell(&day_with(&[20., f64::NAN, 11.], ""), 0), "Not checked: 1 of 3");
    // A limit on one receiver is about that one, and needs no count.
    let d = day_with(&[20., 12., 20.], "\nSatellites 3 min >= 10\nSatellites 8..21");
    assert!(cell(&d, 1).starts_with("PASS: 20 (") && !cell(&d, 1).contains("worst of"), "{}", cell(&d, 1));
    // Between two limits the nearer one counts: 30 is 9 over 21.
    assert!(cell(&d, 2).starts_with("FAIL: 30, Satellites"), "{}", cell(&d, 2));
}

#[test]
fn a_day_without_limits_says_the_lowest_of_all_batteries() {
    let mut d = day_with(&[20., 12., 17.], "");
    assert_eq!(day_out::extreme(&d, 0, "Satellites", true).as_deref(), Some("satellites min 12 (2 of 3)"));
    assert_eq!(day_out::extreme(&d, 0, "Altitude", false).as_deref(), Some("altitude max 18 m"));
    d.files[0].channels.retain(|c| !c.name.starts_with("Satellites"));
    d.numbers = vec![d.files[0].numbers(false)];
    assert_eq!(day_out::extreme(&d, 0, "Satellites", true), None);
}

#[test]
fn a_curve_with_two_failed_limits_names_both() {
    let d = day_with(&[20.], "\nAltitude max <= 10 m\nAltitude <= 15 m");
    assert_eq!(d.verdicts.iter().filter(|v| v.answer == Answer::Crossed).count(), 2);
    let r = day_out::report(&d, "");
    let aside = r.parts.iter().find_map(|p| match p { Part::Curve(c) if c.title == "Altitude" => Some(c.aside.clone()), _ => None }).unwrap();
    assert!(aside.contains("max ≤ 10 m: out of limits from ") && aside.contains("; ≤ 15 m: out of limits from "), "{aside}");
}

#[test]
fn values_have_the_three_digits_of_the_chart() {
    let d = day_with(&[20.], "\nAltitude max <= 10 m\nAltitude max <= 18 m\nRoll <= 5 deg");
    let all = day_out::verdicts(&d);
    // 18.01 beside a limit of 18 needs its fourth digit, and else there are three. The limit stays as it was written.
    assert_eq!(all.iter().map(|v| (v.found.as_str(), v.range())).collect::<Vec<_>>()[1..3], [("18 m", "≤ 10 m".to_string()), ("18.01 m", "≤ 18 m".into())]);
    for v in &all {
        let digits = v.found.chars().filter(char::is_ascii_digit).count();
        assert!(digits <= 4, "{v:?}");
    }
    let f = day_out::facts(&d, 0, d.files[0].channels.iter().position(|c| c.name == "Altitude").unwrap());
    assert!(f[2].1.starts_with("18 m at "), "{f:?}");
}

/// The page of one flight looks at every receiver, every vibration sensor and every core, and says which it was.
#[test]
fn the_second_sensor_is_looked_at_too() {
    let s = |v: f64| Series { t: (0..400).map(|i| f64::from(i) / 10.).collect(), v: vec![v; 400] };
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.0".into());
    for (n, v) in [("GPS.NSats", 14.), ("GPS_1.NSats", 4.), ("VIBE.VibeX", 3.), ("VIBE_1.VibeX", 70.), ("XKF4.SM", 0.1), ("XKF4_1.SM", 1.8), ("BAT.Volt", 16.4), ("BAT_1.Volt", 12.), ("CTUN.ThO", 0.4)] {
        l.signals.insert(n.into(), s(v));
    }
    let f = Flight::new(l);
    let t: Vec<&str> = f.looks.iter().map(|l| l.title.as_str()).collect();
    assert!(t.iter().any(|t| t.starts_with("Too few satellites for 40 s, receiver 2 of 2") ) && t.iter().any(|t| t.starts_with("VIBE_1.VibeX over 30")) && t.iter().any(|t| t.starts_with("Compass innovation") && t.ends_with("EKF core 2 of 2")), "{t:?}");
    assert!(f.not_checked.iter().any(|n| n.contains("first of 2 batteries")), "{:?}", f.not_checked);
}
