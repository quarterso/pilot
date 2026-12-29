//! The words that people type: those of today, and those of every limit file that is already in use. Both have to give
//! the same answers.

use std::path::PathBuf;

use pilot::day::{ALL, Day, day, limits, offers, written};
use pilot::{day_out, sample};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-words-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    files.iter().for_each(|(n, b)| std::fs::write(f.0.join(n), b).unwrap());
    day(&f.0, limits(text).unwrap()).unwrap()
}

#[test]
fn old_limits_give_the_same_answers() {
    const OLD: &str = "Roll stays -15..15 deg\nPitch highest <= 5 deg\nHeight highest <= 20 m\nClimb stays -3..3 m/s\nBattery stays >= 14 V\nBattery 2 stays >= 14 V\nCell lowest >= 3.6 V\nCurrent mean <= 40 A\nClipping highest <= 0 times\nSatellites lowest >= 10 satellites\nGPS error stays <= 1.5 m\nBatt* stays >= 14 V\n*.accel_clipping[0] stays <= 1 no unit";
    const NEW: &str = "Roll -15..15 deg\nPitch max <= 5 deg\nAltitude max <= 20 m\nClimb rate -3..3 m/s\nBattery voltage >= 14 V\nBattery voltage 2 >= 14 V\nCell voltage min >= 3.6 V\nBattery current mean <= 40 A\nClipping max <= 0\nSatellites min >= 10\nGPS horizontal accuracy <= 1.5 m\nBatt* within >= 14 V\n*.accel_clipping[0] <= 1 no unit";
    let files = [("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true))];
    let (a, b) = (held(&files, OLD), held(&files, NEW));
    assert_eq!(a.verdicts.len(), b.verdicts.len());
    for (x, y) in a.verdicts.iter().zip(&b.verdicts) {
        assert_eq!((x.file, x.channel, x.value, x.at, &x.answer, &x.crossings), (y.file, y.channel, y.value, y.at, &y.answer, &y.crossings), "{}", a.limits.all[x.limit].text);
    }
    // Each word asks for its own value, and not only for the same one twice.
    let n = |k: usize, name: &str| { let j = a.files[0].channels.iter().position(|c| c.name == name).unwrap(); (a.verdicts.iter().find(|v| v.limit == k && v.file == Some(0)).unwrap().value.unwrap(), a.numbers[0][j].unwrap()) };
    let ((mean, c), (low, v), (high, h)) = (n(7, "Battery current"), n(6, "Cell voltage"), n(2, "Altitude"));
    assert!(mean == c.mean && mean != c.highest.0 && low == v.lowest.0 && low != v.highest.0 && high == h.highest.0 && high != h.lowest.0);
    // What is shown has the words of today, also for an old file. The file itself stays as it was written.
    let words = day_out::words(&a);
    assert!(words.contains("Altitude max is 18") && words.contains("Roll, all samples is") && words.contains("Battery voltage, all samples"), "{words}");
    assert!(!words.contains("stays") && !words.contains("Height") && !words.contains("highest"), "{words}");
    assert_eq!((day_out::limit(&a, 2), day_out::limit(&a, 0)), ("Altitude max ≤ 20 m".into(), "Roll, all samples: -15 to 15°".into()));
    assert_eq!(a.limits.all[2].text, "Height highest <= 20 m");
    // Battery 2 is the second one only, and a pattern asks for no more than it did.
    assert!(a.verdicts.iter().filter(|v| v.limit == 5).all(|v| v.channel.is_none()));
    let of = |d: &Day, k: usize| d.verdicts.iter().filter(|v| v.limit == k && v.file == Some(0)).filter_map(|v| day_out::channel(d, v)).map(|c| c.name.clone()).collect::<Vec<_>>();
    assert!(of(&a, 11).iter().filter(|n| !n.contains('.')).eq(["Battery voltage"]), "{:?}", of(&a, 11));
    assert!(words.contains("Battery voltage 2, all samples"), "{words}");
}

#[test]
fn a_limit_without_a_word_means_every_sample() {
    let w = written("Roll <= 30 deg\nRoll max <= 30 deg\nRoll maximum <= 30 deg\nRoll average -1..1 deg\na*.ulg: Ground speed within <= 12 m/s\nSatellites 8..20\nClipping <= 3 events\nvehicle_attitude.q[0] -1..1 no unit");
    assert!(w.bad.is_empty(), "{:?}", w.bad);
    assert_eq!(w.limits.all.iter().map(|l| (l.of.as_str(), l.what)).collect::<Vec<_>>(), [("Roll", ALL), ("Roll", "max"), ("Roll", "max"), ("Roll", "mean"), ("Ground speed", ALL), ("Satellites", ALL), ("Clipping", ALL), ("vehicle_attitude.q[0]", ALL)]);
    assert_eq!((w.limits.all[5].least, w.limits.all[5].most, w.limits.all[4].file.as_deref()), (Some(8.), Some(20.), Some("a*.ulg")));
    assert_eq!(w.limits.all[0].text, "Roll <= 30 deg");
    // The unit may stand at both numbers of a range, with a word and without one.
    let w = written("Battery stays 14 V..16 V\nBattery voltage 14 V..16 V\nBattery voltage 14000mV..16V\nRoll -3e1 .. +30 deg\nBattery voltage 2 14..16 V");
    assert!(w.bad.is_empty(), "{:?}", w.bad);
    assert_eq!(w.limits.all.iter().map(|l| (l.of.as_str(), l.what, l.least, l.most)).collect::<Vec<_>>(), [("Battery", ALL, Some(14.), Some(16.)), ("Battery voltage", ALL, Some(14.), Some(16.)), ("Battery voltage", ALL, Some(14.), Some(16.)), ("Roll", ALL, Some(-30.), Some(30.)), ("Battery voltage 2", ALL, Some(14.), Some(16.))]);
    // A slip of the pen is no signal of that name, a unit is never made up, and a limit needs something to check.
    let w = written("Roll tays <= 3 deg\nRoll <= 30\nvehicle_attitude.q[0] <= 1\n<= 3 V\nmax <= 3 V\nAltitude mex <= 120 m\nBattery two >= 3 V");
    assert_eq!(w.bad.iter().map(|b| b.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7], "{:?}", w.bad);
    assert!(w.bad[0].1.starts_with("\"tays\" is not recognized after \"Roll\"") && w.bad[1].1.contains("no unit") && w.bad[3].1.contains("Altitude max <= 120 m"), "{:?}", w.bad);
    // Only the words of today are offered.
    let names = |t: &str| offers(t, t.len(), false, &[]).into_iter().map(|o| o.0).collect::<Vec<_>>();
    assert_eq!((names("alt"), names("Altitude "), names("Height ma")), (vec!["Altitude".to_string()], vec!["max".into(), "min".into(), "mean".into()], vec!["max".into()]));
    assert!(names("heig").is_empty());
    // The name of a signal is not the name of a channel, though only a dot or a line is between them.
    for signal in ["battery.voltage", "battery_voltage", "climb_rate", "battery.current", "gps_horizontal_accuracy"] {
        let d = held(&[("1.ulg", sample::flight(6.5, 18., false))], &format!("{signal} <= 1000 V"));
        assert!(d.verdicts.iter().all(|v| v.channel.is_none() && v.answer.word() == "Not checked"), "{signal}: {:?}", d.verdicts);
    }
}

/// A table with altitude over the sea was held against that column, and Pilot had no channel of that name.
#[test]
fn a_column_called_altitude_is_the_one_that_is_meant() {
    let t: String = (0..60).map(|i| format!("{i},{},{}\n", 512.5 + f64::from(i) / 10., f64::from(i) / 10. + 0.05)).collect();
    let table = format!("time,altitude,alt_m\n{t}").into_bytes();
    let d = held(&[("a.csv", table)], "over the whole log\nAltitude max <= 120 no unit\nHeight highest <= 120 m");
    assert_eq!((d.verdicts[0].value.map(f64::round), d.verdicts[1].value.map(f64::round)), (Some(518.), Some(6.)), "{}", day_out::words(&d));
    assert!(day_out::words(&d).contains("checked against the log's own column \"altitude\", not against altitude above takeoff"), "{}", day_out::words(&d));
}

#[test]
fn the_result_stands_first() {
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true)), ("3.ulg", vec![])], "Altitude max <= 20 m\nRoll -15..15 deg");
    let words = day_out::words(&d);
    assert!(words.starts_with("1 of 4 checks failed, 1 not read. Failed: 2.ulg Roll all samples: 24.7°, limit -15 to 15°"), "{words}");
    assert!(words.contains("\n2 logs read, flight time 2 min 36 s, 1 not read. Checks: 3 passed, 1 failed, 0 not checked. Checked from takeoff to landing.\n"), "{words}");
    let page = quarter_report::page::page(&day_out::report(&d, ""));
    let text: Vec<&str> = page.split("above takeoff").collect();
    assert!(text.len() >= 2 && page.contains("1 of 4 checks failed") && page.contains("Exceedances by channel") && !page.contains("crossed"), "{}", &page[page.len() - 3000..]);
}
