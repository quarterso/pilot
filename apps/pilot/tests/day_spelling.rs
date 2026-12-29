//! Limits as people type them who have not read the guide: units as words, other names for a channel, and a missing unit. What
//! can mean one thing only is read. For anything else the answer shows the line to write.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, limits, written};
use pilot::{day_out, sample};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-spelling-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    files.iter().for_each(|(n, b)| std::fs::write(f.0.join(n), b).unwrap());
    day(&f.0, limits(text).unwrap()).unwrap()
}

/// The sample flight goes up to 18 m and has one battery.
fn flight(text: &str) -> Day {
    held(&[("1.ulg", sample::flight(6.5, 18., false))], text)
}

fn why(d: &Day) -> &str {
    assert_eq!(d.verdicts.len(), 1, "{:?}", d.verdicts);
    d.verdicts[0].answer.why()
}

#[test]
fn units_are_read_as_words() {
    for (typed, plain) in [
        ("Altitude max <= 50 meters", "Altitude max <= 50 m"),
        ("Altitude max <= 50 metres", "Altitude max <= 50 m"),
        ("Altitude 1 meter..50 Meters", "Altitude 1..50 m"),
        ("Battery voltage >= 14 volts", "Battery voltage >= 14 V"),
        ("Battery voltage >= 14 v", "Battery voltage >= 14 V"),
        ("Roll -30..30 degrees", "Roll -30..30 deg"),
        ("Ground speed <= 20 meters per second", "Ground speed <= 20 m/s"),
        ("Ground speed <= 20 meters/second", "Ground speed <= 20 m/s"),
        ("Never: Altitude > 50 meters", "Never: Altitude > 50 m"),
        ("Never: Battery voltage < 14 v", "Never: Battery voltage < 14 V"),
        ("Never: Ground speed > 20 meters per second", "Never: Ground speed > 20 m/s"),
    ] {
        let (a, b) = (written(typed), written(plain));
        assert!(a.bad.is_empty() && b.bad.is_empty(), "{typed}: {:?} {:?}", a.bad, b.bad);
        let of = |w: &pilot::day::Written| { let l = &w.limits.all[0]; (l.of.clone(), l.what, l.least, l.most, l.unit.clone()) };
        assert_eq!(of(&a), of(&b), "{typed}");
    }
    for rule in ["Altitude < 50 meters for 2 seconds", "Never: Battery voltage < 14 volts while Altitude > 3 meters"] {
        assert!(written(rule).bad.is_empty(), "{rule}: {:?}", written(rule).bad);
    }
    // In the heading of a log "(v)" can be a speed.
    assert_eq!(pilot::day::unit("v"), None);
}

#[test]
fn a_line_that_is_not_read_shows_what_to_write() {
    for (bad, says) in [
        ("Roll <= 30", "\"30\" has no unit. Write the unit behind the number, such as \"Roll <= 30 deg\""),
        ("Battery voltage 14..16", "such as \"Battery voltage 14..16 V\""),
        ("in Loiter: Altitude max <= 50 for 2 s", "such as \"in Loiter: Altitude max <= 50 m for 2 s\""),
        ("Altitude max <= 50 [ALT-1]", "such as \"Altitude max <= 50 m [ALT-1]\""),
        ("vehicle_attitude.q[0] <= 1", "or \"no unit\" for a signal without one"),
        ("Altitude max <= 9 furlongs", "the unit \"furlongs\" is not recognized. Altitude is in m. Write for example \"Altitude max <= 50 m\""),
        ("Clipping max <= 3 furlongs", "Clipping has no unit. Write for example \"Clipping max <= 0\""),
        ("Speed >= 3", "Write for example \"Ground speed max <= 20 m/s\" for the speed over the ground"),
        ("Max altitude < 50 m", "Write \"Altitude max < 50 m\""),
    ] {
        let w = written(bad);
        assert!(w.limits.all.is_empty() && w.bad.len() == 1 && w.bad[0].1.contains(says), "{bad}: {:?}", w.bad);
    }
    // Every example in a message can be read itself.
    for (channel, _) in pilot::day::CHANNELS {
        let e = written(&format!("{channel} max <= 9 furlongs")).bad.remove(0).1;
        let example = e.rsplit('"').nth(1).unwrap();
        let w = written(example);
        assert!(w.bad.is_empty() && w.limits.all[0].of == channel, "{example}: {:?}", w.bad);
    }
}

#[test]
fn voltage_is_the_battery_only_when_it_can_be_nothing_else() {
    let (a, b) = (flight("Voltage >= 14 V"), flight("Battery voltage >= 14 V"));
    let of = |d: &Day| d.verdicts.iter().map(|v| (v.channel, v.value, v.answer.clone())).collect::<Vec<_>>();
    assert_eq!(of(&a), of(&b));
    assert_eq!(day_out::channel(&a, &a.verdicts[0]).map(|c| c.name.as_str()), Some("Battery voltage"), "the answer says what was checked");
    // 3.5 V can be meant for one cell, and the whole battery would pass it.
    let says = "Write \"Battery voltage >= 3.5 V\" for the whole battery, or use Cell voltage for one cell.";
    assert!(why(&flight("Voltage >= 3.5 V")).ends_with(says), "{:?}", flight("Voltage >= 3.5 V").verdicts);
    assert!(why(&flight("Voltage > 14 V")).contains("Write \"Battery voltage > 14 V\""));
    // With a second battery the person says which one.
    let mut d = b;
    let j = d.files[0].channels.iter().position(|c| c.name == "Battery voltage").unwrap();
    let second = pilot::day::Channel { name: "Battery voltage 2".into(), ..d.files[0].channels[j].clone() };
    let n = d.numbers[0][j];
    d.files[0].channels.push(second);
    d.numbers[0].push(n);
    d.hold(limits("Voltage >= 14 V").unwrap());
    assert!(why(&d).contains("Write \"Battery voltage >= 14 V\""), "{:?}", d.verdicts);
    // A column of the log with that name goes first.
    let t: String = (0..60).map(|i| format!("{i},5.0,15.0\n")).collect();
    let d = held(&[("a.csv", format!("time,Voltage,battery_voltage_v\n{t}").into_bytes())], "over the whole log\nVoltage >= 14 no unit");
    assert_eq!(day_out::channel(&d, &d.verdicts[0]).map(|c| c.name.as_str()), Some("Voltage"));
    assert_ne!(d.verdicts[0].answer, Answer::Held);
    // Also with its unit in the heading: the battery is not taken in its place.
    let d = held(&[("a.csv", format!("time,Voltage (V),battery_voltage_v\n{t}").into_bytes())], "over the whole log\nVoltage >= 14 V");
    assert!(matches!(d.verdicts[0].answer, Answer::NotChecked(_)), "{:?}", d.verdicts);
}

#[test]
fn a_name_that_is_not_sure_is_not_checked_and_shows_the_line() {
    for (typed, line) in [("Speed <= 20 m/s", "Write \"Ground speed <= 20 m/s\" for the speed over the ground."), ("Max altitude <= 50 m", "Write \"Altitude max <= 50 m\"."), ("Maximum altitude <= 50 meters", "Write \"Altitude max <= 50 meters\".")] {
        assert_eq!(why(&flight(typed)), format!("No log has a signal with this name. {line}"), "{typed}");
    }
}

/// The limit is for one log, and a different log has a signal of that name. "No log has a signal with this name" would be wrong.
#[test]
fn a_name_that_another_log_has_shows_the_line_and_says_so() {
    let table: String = (0..20).map(|i| format!("{:.1},3\n", f64::from(i) / 10.)).collect();
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("2.csv", format!("time (s),Speed\n{table}").into_bytes())], "1.ulg: Speed <= 20 m/s");
    let why = why(&d);
    assert!(why.starts_with("1.ulg has no signal with this name. Another log in the folder has one. Write ") && why.contains("Ground speed <= 20 m/s"), "{why}");
}

/// `Altitude < 50 m` is held as a time, and gave "0 s" alone. The person asked about a height.
#[test]
fn a_strict_limit_on_one_signal_names_its_highest_value() {
    let below = |text: &str| { let d = flight(text); (d.verdicts[0].answer.clone(), day_out::below(&d, &d.verdicts[0])) };
    for line in ["Altitude < 50 m", "Never: Altitude >= 50 m"] {
        let (answer, says) = below(line);
        assert!(answer == Answer::Held && says.starts_with("Highest 18") && says.contains(" m at ") && says.contains("samples"), "{line}: {answer:?} {says}");
    }
    let (answer, says) = below("Altitude < 10 m");
    assert!(answer == Answer::Crossed && says.starts_with("Highest 18") && says.contains("Out of limits "), "{says}");
    let (_, says) = below("Battery voltage > 5 V");
    assert!(says.starts_with("Lowest ") && says.contains(" V at "), "{says}");
    assert!(day_out::words(&flight("Altitude < 50 m")).contains("ighest 18"), "the command line has it too");
    // With a second condition the highest value of the whole flight says nothing about the answer.
    assert!(!below("Altitude < 50 m while Ground speed > 1 m/s").1.contains("ighest"));
}
