//! Limits on tables, hours of parts and the month of a flight, against numbers that are worked out here in another way. All data is
//! made by the tests.

mod round9_common;
use pilot::day::{day, limits, Answer, Day};
use pilot::sample::{flight, flight_as, Who};
use pilot::vehicle::{self, Book};
use round9_common::*;

/// The answers to these limits over the whole of one table.
fn judged(table: &str, text: &str) -> Day {
    let d = folder();
    put(&d, &[("a.csv", table)]);
    let all = day(&d, limits(&format!("over the whole log\n{text}")).unwrap()).unwrap();
    std::fs::remove_dir_all(&d).ok();
    all
}

fn answers(d: &Day) -> Vec<Answer> {
    d.verdicts.iter().map(|v| v.answer.clone()).collect()
}

/// A triangle in tenths of a volt: 7 V at the ends, 12 V at 5 s. `i` counts tenths of a second, from 0 to 100.
fn bus(i: i32) -> f64 {
    12. - f64::from((i - 50).abs()) / 10.
}

/// The area under two straight lines, by the formula of the trapezium: 0 to 2 V in 4 s is 4 Vs, 2 to 8 V in 6 s is 30 Vs. So the
/// mean over 10 s is 3.4 V. The first part has twice the samples per second, so the mean of the numbers alone would be 2.7 V.
#[test]
fn a_mean_is_over_the_time_and_not_over_the_samples() {
    let first = (0..=40).map(|i| (f64::from(i) / 10., f64::from(i) / 20.));
    let second = (1..=30).map(|i| (4. + f64::from(i) / 5., 2. + f64::from(i) / 5.));
    let table = first.chain(second).fold("time,bus\ns,V\n".to_string(), |s, (t, v)| s + &format!("{t:.1},{v:.2}\n"));
    // The table is in hundredths, so a value may be off by 0.005 V. The limits are 0.01 V away.
    let d = judged(&table, "bus mean <= 3.41 V\nbus mean <= 3.39 V\nbus mean >= 3.39 V\nbus mean >= 3.41 V\n");
    assert_eq!(answers(&d), [Answer::Held, Answer::Crossed, Answer::Held, Answer::Crossed]);
    let mean = (4. + 30.) / 10.;
    assert!((d.verdicts[0].value.unwrap() - mean).abs() < 1e-9, "{:?}", d.verdicts[0]);
}

/// One belt from 2.5 to 12.5 m/s and back, written in five units. The sizes are made of the international foot (0.3048 m), the
/// statute mile (1609.344 m) and the nautical mile (1852 m).
#[test]
fn one_speed_in_five_units_has_one_answer() {
    for (unit, size) in [("m/s", 1.), ("km/h", 1000. / 3600.), ("ft/s", 0.3048), ("mph", 1609.344 / 3600.), ("kn", 1852. / 3600.)] {
        let table = (0..=100i32).fold(format!("time,belt\ns,{unit}\n"), |s, i| s + &format!("{:.1},{:.4}\n", f64::from(i) / 10., (12.5 - f64::from((i - 50).abs()) / 5.) / size));
        // 12.5 m/s are 45 km/h.
        let d = judged(&table, "belt max <= 12.6 m/s\nbelt max <= 12.4 m/s\nbelt max <= 46 km/h\nbelt max <= 44 km/h\nbelt min >= 2.4 m/s\nbelt min >= 2.6 m/s\n");
        assert_eq!(answers(&d), [Answer::Held, Answer::Crossed, Answer::Held, Answer::Crossed, Answer::Held, Answer::Crossed], "{unit}");
        // Four decimals were written, and none of the units is larger than 1 m/s.
        for (k, v) in [(0, 12.5), (4, 2.5)] {
            assert!((d.verdicts[k].value.unwrap() - v).abs() < 1e-4, "{unit}: {:?}", d.verdicts[k]);
        }
    }
}

/// The triangle with a second column beside it, laid out as other programs write it.
fn laid(order: [usize; 3], sep: &str, end: &str, ms: bool) -> String {
    let line = |c: [String; 3]| order.map(|i| c[i].clone()).join(sep) + end;
    let mut s = line(["time", "bus", "load"].map(String::from)) + &line([if ms { "ms" } else { "s" }, "V", "-"].map(String::from));
    for i in 0..=100 {
        // In milliseconds the clock begins at 100 s.
        let t = if ms { (100_000 + i * 100).to_string() } else { format!("{:.1}", f64::from(i) / 10.) };
        s += &line([t, format!("{:.1}", bus(i)), (i % 7).to_string()]);
    }
    s
}

#[test]
fn the_layout_of_a_table_changes_no_answer() {
    let same = [
        ("plain", laid([0, 1, 2], ",", "\n", false)),
        ("line ends of Windows", laid([0, 1, 2], ",", "\r\n", false)),
        ("the time last, semicolons", laid([2, 1, 0], ";", "\n", false)),
        ("tabs, milliseconds, line ends of Windows", laid([1, 0, 2], "\t", "\r\n", true)),
        ("a byte order mark", format!("\u{feff}{}", laid([1, 2, 0], ",", "\r\n", false))),
    ];
    for (how, table) in same {
        let d = judged(&table, "bus max <= 12.1 V\nbus max <= 11.9 V\nbus min >= 7.1 V\n");
        assert_eq!(answers(&d), [Answer::Held, Answer::Crossed, Answer::Crossed], "{how}");
        assert_eq!(d.verdicts[0].value, Some(12.), "{how}");
        assert!((d.verdicts[0].at.unwrap() - 5.).abs() < 1e-9, "{how}: {:?}", d.verdicts[0]);
    }
}

/// 4 sin² of a wave of 5 s. Over whole periods the mean of sin² is 1/2, so this mean is 2 and the largest value 4, however long it
/// is recorded.
#[test]
fn a_longer_record_of_the_same_wave_has_the_same_answers() {
    for seconds in [10, 60] {
        let table = (0..=seconds * 10).fold("time,bus\ns,V\n".to_string(), |s, i| {
            let t = f64::from(i) / 10.;
            s + &format!("{t:.1},{:.4}\n", 4. * (std::f64::consts::PI * t / 5.).sin().powi(2))
        });
        let d = judged(&table, "bus mean <= 2.001 V\nbus mean <= 1.999 V\nbus max <= 4.001 V\nbus max <= 3.999 V\n");
        assert_eq!(answers(&d), [Answer::Held, Answer::Crossed, Answer::Held, Answer::Crossed], "{seconds} s");
        // Four decimals were written.
        assert!((d.verdicts[0].value.unwrap() - 2.).abs() < 1e-4 && (d.verdicts[2].value.unwrap() - 4.).abs() < 1e-4, "{seconds} s: {:?}", d.verdicts);
    }
}

/// The first row, one in the middle and the last one.
#[test]
fn one_bad_reading_turns_a_pass_into_a_fail() {
    let with = |bad: Option<i32>| (0..=100).fold("time,bus\ns,V\n".to_string(), |s, i| s + &format!("{:.1},{:.1}\n", f64::from(i) / 10., if bad == Some(i) { 12.2 } else { bus(i) }));
    let d = judged(&with(None), "bus max <= 12.1 V\n");
    assert_eq!((answers(&d), d.exit()), (vec![Answer::Held], 0));
    for i in [0, 37, 100] {
        let d = judged(&with(Some(i)), "bus max <= 12.1 V\n");
        assert_eq!((answers(&d), d.exit()), (vec![Answer::Crossed], 3), "row {i}");
        assert!(d.verdicts[0].value == Some(12.2) && (d.verdicts[0].at.unwrap() - f64::from(i) / 10.).abs() < 1e-9, "{:?}", d.verdicts[0]);
    }
}

/// Every value that is there is a volt inside the limit. What is missing decides.
#[test]
fn what_a_table_does_not_say_is_never_a_pass() {
    let rows: Vec<String> = (0..=100).map(|i| format!("{:.1},{},{:.1}\n", f64::from(i) / 10., i % 7, bus(i))).collect();
    let table = |units: &str, rows: &[String]| format!("time,load,bus\n{units}\n{}", rows.concat());
    let good = table("s,-,V", &rows);
    assert_eq!(judged(&good, "bus max <= 13 V\n").exit(), 0);
    // The row of 4.0 s is "4.0,5,11.0".
    let row = |new: &str| {
        let mut r = rows.clone();
        assert_eq!(r[40], "4.0,5,11.0\n");
        r[40] = format!("{new}\n");
        table("s,-,V", &r)
    };
    let hole: Vec<String> = [&rows[..35], &rows[46..]].concat();
    let stops: Vec<String> = rows.iter().enumerate().map(|(i, r)| if i < 60 { r.clone() } else { format!("{},\n", r.rsplit_once(',').unwrap().0) }).collect();
    // As a program of a country with a decimal comma writes it: in the voltage only, and in every number.
    let comma = |r: &String| {
        let c: Vec<&str> = r.trim().split(',').collect();
        format!("{};{};{}\n", c[0], c[1], c[2].replace('.', ","))
    };
    let semicolons = |r: Vec<String>| format!("time;load;bus\ns;-;V\n{}", r.concat());
    for (what, text) in [
        ("a blank cell", row("4.0,5,")),
        ("no number", row("4.0,5,nan")),
        ("a word", row("4.0,5,err")),
        ("a gap of 1.2 s", table("s,-,V", &hole)),
        ("a sensor that stops before the table does", table("s,-,V", &stops)),
        ("cut behind a digit", good.trim_end().to_string()),
        ("cut inside the last row", good.trim_end().rsplit_once(',').unwrap().0.to_string()),
        ("no unit", table("s,-,-", &rows)),
        ("a unit that nobody knows", table("s,-,quux", &rows)),
        ("a decimal comma in the voltage", semicolons(rows.iter().map(comma).collect())),
        ("a decimal comma in every number", semicolons(rows.iter().map(|r| comma(r).replace('.', ",")).collect())),
    ] {
        let d = judged(&text, "bus max <= 13 V\n");
        assert!(!d.verdicts.is_empty() && answers(&d).iter().all(|a| matches!(a, Answer::NotChecked(_))), "{what}: {:?}", d.verdicts);
        assert_eq!(d.exit(), 5, "{what}");
    }
}

/// A table of signals, and one with the names of an altimeter, which a different reader takes. A limit that the numbers hold: up to
/// 12 V, and up to 5 m over the first height.
const HEADS: [(&str, &str); 2] = [("time,bus\ns,V\n", "bus max <= 13 V\n"), ("Time (s),Altitude (m)\n", "height max <= 13 m\n")];

/// The only column has numbers up to 5.9 s, and the rows go on to 10 s. Nobody knows what the voltage did in the last 4 s.
#[test]
fn a_table_whose_only_sensor_stops_is_not_a_pass() {
    for (head, limit) in HEADS {
        let table = |rows: i32| (0..=100).fold(head.to_string(), |s, i| s + &format!("{:.1},{}\n", f64::from(i) / 10., if i < rows { format!("{:.1}", bus(i)) } else { String::new() }));
        let d = judged(&table(60), limit);
        assert!(answers(&d).iter().all(|a| matches!(a, Answer::NotChecked(_))) && d.exit() == 5, "{head}: {:?}", d.verdicts);
        let d = judged(&table(101), limit);
        assert_eq!((answers(&d), d.exit()), (vec![Answer::Held], 0), "{head}: {:?}", d.verdicts);
    }
}

/// The same at the beginning: the only column is blank for the first 20 s. Many sensors begin some seconds after the log, so 2 s are
/// no doubt.
#[test]
fn a_table_whose_only_sensor_begins_late_is_not_a_pass() {
    for (head, limit) in HEADS {
        for (blank, code) in [(200, 5), (20, 0)] {
            let table = (0..=400).fold(head.to_string(), |s, i| s + &format!("{:.1},{}\n", f64::from(i) / 10., if i < blank { String::new() } else { format!("{:.1}", bus(i % 101)) }));
            let d = judged(&table, limit);
            assert_eq!(d.exit(), code, "{head}{blank}: {:?}", d.verdicts);
        }
    }
}

/// Two peaks of 10 V that rise and fall by 1 V in a second. Each is over 8.5 V for 1.5 s on both sides: 3 s. A time that is read from
/// samples can be off by one step of 0.1 s, so the limits allow 0.2 s more and less.
#[test]
fn the_time_over_a_limit_is_that_of_one_peak() {
    let table = (0..=400i32).fold("time,bus\ns,V\n".to_string(), |s, i| s + &format!("{:.1},{:.1}\n", f64::from(i) / 10., 10. - f64::from((i - 100).abs().min((i - 300).abs())) / 10.));
    let d = judged(&table, "bus max <= 8.5 V for 3.2 s\nbus max <= 8.5 V for 2.8 s\nbus max <= 8.5 V\n");
    assert_eq!(answers(&d), [Answer::Held, Answer::Crossed, Answer::Crossed]);
    let long: Vec<f64> = d.verdicts[2].crossings.iter().map(|c| c.to - c.from).collect();
    assert!(long.len() == 2 && long.iter().all(|t| (t - 3.).abs() < 0.1 + 1e-6), "{long:?}");
}

/// The Span has both of its ends in it. What is before and after it does not count.
#[test]
fn a_bad_reading_counts_from_the_first_to_the_last_second_of_the_span() {
    let d = folder();
    put(&d, &[("gps.txt", "Receiver: GPS | satellites = sats\nSpan: 10 s to 90 s\nSatellites >= 10\n")]);
    for (bad, code) in [(9, 0), (10, 3), (90, 3), (91, 0)] {
        let table = (0..=100).fold("time,sats\n".to_string(), |s, i| s + &format!("{i},{}\n", if i == bad { 9 } else { 10 }));
        put(&d, &[("a.csv", &table)]);
        let (is, words, _) = once(&d, &["gps"], &["a.csv"]);
        assert_eq!(is, Some(code), "9 satellites at {bad} s: {words}");
    }
}

/// The made flight is in the air from 5 s to 86 s, so three of them are 243 s. The landing is logged every half second, so each can
/// be off by 0.5 s. 0.067 h are 241.2 s and 0.068 h are 244.8 s.
#[test]
fn the_hours_of_a_part_are_those_of_the_flights_since_it_is_there() {
    let d = folder();
    for (name, high) in [("2026-12-01.ulg", 16.), ("2026-12-03.ulg", 17.), ("2026-12-04.ulg", 18.), ("2026-12-05.ulg", 19.)] {
        std::fs::write(d.join(name), flight(6.5, high, false)).unwrap();
    }
    let part = |hours: f64| format!("[[part]]\nname = \"Propellers\"\nsince = \"2026-12-02\"\nhours = {hours}\n");
    let book = Book::read(&format!("name = \"Quad\"\n{}{}", part(0.067), part(0.068))).unwrap();
    let (flown, skipped) = vehicle::flights_told(&d, |_, _| {});
    let ages = book.ages_told(&flown, &skipped);
    assert_eq!(ages.iter().map(|a| a.due).collect::<Vec<_>>(), [true, false], "{ages:?}");
    assert!((ages[0].hours * 3600. - 243.).abs() <= 1.5 && ages[1].doubts.is_empty(), "{ages:?}");
}

/// The folder is named by the day when the vehicle was built, and the logs in it have only a number. Two flights are 162 s, and
/// 0.04 h are 144 s.
#[test]
fn the_day_of_a_folder_does_not_take_flights_from_a_part() {
    const QUAD: &str = "Quad built 2025-03-01";
    let d = folder();
    let q = d.join(QUAD);
    std::fs::create_dir_all(&q).unwrap();
    for (name, high) in [("LOG12.ulg", 17.), ("LOG13.ulg", 18.)] {
        std::fs::write(q.join(name), flight(6.5, high, false)).unwrap();
    }
    let book = |hours: &str| {
        std::fs::write(q.join("vehicle.toml"), format!("name = \"Quad\"\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"\nhours = {hours}\n")).unwrap();
        let o = ask(&d, &["book"], &[QUAD]);
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let (code, words) = book("0.04");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("2 flights are not counted, because the day comes only from a folder"), "{words}");
    // One flight before the part and one after it, by their own names. The one that is left can bring the part to 0.04 h, and not to 1 h.
    std::fs::write(q.join("2026-11-01.ulg"), flight(6.5, 19., false)).unwrap();
    std::fs::rename(q.join("LOG12.ulg"), q.join("2026-11-03.ulg")).unwrap();
    for (hours, is) in [("0.04", 5), ("1", 0)] {
        let (code, words) = book(hours);
        assert_eq!(code, Some(is), "{hours} h: {words}");
    }
    std::fs::rename(q.join("LOG13.ulg"), q.join("2026-11-04.ulg")).unwrap();
    let (code, words) = book("0.04");
    assert_eq!(code, Some(3), "{words}");
}

/// The logs were copied in January into a folder with that day. 1796904000 s since 1970 are 2026-12-10 12:00 UTC.
#[test]
fn the_day_of_a_copy_does_not_take_a_flight_out_of_its_month() {
    const COPY: &str = "copied 2027-01-03";
    let d = folder();
    put(&d, &[("n.txt", "Authorization: 2026-WSA-1 | Example University\nAircraft: quad | FA-TEST\nPlace: test field\nPilot: Ana | 2 h\nLost link: none\nMalfunction: none\nDeviation: none\nCoordination: none\nAccident: none\nEnd: 9\n")]);
    std::fs::create_dir_all(d.join(COPY)).unwrap();
    std::fs::write(d.join(COPY).join("2026-12-05.ulg"), flight(6.5, 18., false)).unwrap();
    let month = |log: Vec<u8>| {
        std::fs::write(d.join(COPY).join("LOG1.ulg"), log).unwrap();
        once(&d, &["monthly"], &[COPY, "n.txt", "--month", "2026-12", "--today", "2027-01-04"])
    };
    let (code, words, j) = month(flight(6.5, 19., false));
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Logs")["detail"].as_str().unwrap().contains("LOG1.ulg"), "{words}");
    // The GPS time in the log says December.
    let december = || flight_as(6.5, 19., false, &Who { utc_us: Some(1_796_904_000_000_000), ..Who::default() });
    let (code, words, j) = month(december());
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["flights"], 2);
    // Two flights of 81 s, each to half a second.
    close(&j["flight_hours"], 162. / 3600., 1. / 3600. + 1e-9);
    // So a lost link in it is one of December.
    let mut log = december();
    pilot::ulog::write::message(&mut log, 35_000_000, 4, "Connection to ground station lost");
    let (code, words, _) = month(log);
    assert_eq!(code, Some(3), "{words}");
    // Clocks on earth are up to 12 hours behind UTC and 14 ahead. So 12:00 UTC on 30 November is 1 December somewhere, and 11:59 UTC
    // on 1 December is still November somewhere. At 09:00 UTC on 30 November and at 12:00:10 UTC on 1 December the month is the same
    // everywhere, and the other flight of December is there too.
    for (utc_s, flights) in [(1_796_040_000, None), (1_796_126_340, None), (1_796_029_200, Some(1)), (1_796_126_410, Some(2))] {
        let (code, words, j) = month(flight_as(6.5, 19., false, &Who { utc_us: Some(utc_s * 1_000_000), ..Who::default() }));
        match flights {
            Some(n) => assert_eq!((code, &j["flights"]), (Some(0), &serde_json::json!(n)), "{utc_s}: {words}"),
            None => assert!(code == Some(5) && check(&j, "Logs")["detail"].as_str().unwrap().contains("time zone"), "{utc_s}: {words}"),
        }
    }
    // With no day in any name the GPS time gives it too.
    std::fs::create_dir_all(d.join("card")).unwrap();
    std::fs::write(d.join("card/LOG1.ulg"), december()).unwrap();
    let (code, words, j) = once(&d, &["monthly"], &["card", "n.txt", "--month", "2026-12", "--today", "2027-01-04"]);
    assert_eq!((code, &j["flights"]), (Some(0), &serde_json::json!(1)), "{words}");
}

/// The days are counted one by one, with the lengths of the months and the leap years of the Gregorian calendar. 2000 was one, and
/// 2100 is none.
#[test]
fn days_are_those_of_the_calendar() {
    let mut n = 0;
    for y in 1970..=2101 {
        let leap = y % 4 == 0 && y % 100 != 0 || y % 400 == 0;
        for (m, long) in (1..).zip([31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]) {
            for d in 1..=long {
                assert_eq!(vehicle::day(y, m, d), Some(n), "{y}-{m}-{d}");
                if d == 1 || d == long {
                    assert_eq!(vehicle::date(n), format!("{y:04}-{m:02}-{d:02}"));
                }
                n += 1;
            }
        }
    }
}

/// A part "since 2026-02-31" was fitted on a day that nobody knows. Taken for 3 March, it would lose the flights of 1 and 2 March.
#[test]
fn a_day_that_is_in_no_calendar_is_no_day() {
    assert!(vehicle::day(2024, 2, 29).is_some());
    for (y, m, d) in [(2026, 2, 29), (2026, 2, 31), (2026, 4, 31), (2100, 2, 29)] {
        assert_eq!(vehicle::day(y, m, d), None, "{y}-{m}-{d}");
    }
    assert!(Book::read("name = \"Quad\"\n[[part]]\nname = \"Propellers\"\nsince = \"2026-02-31\"\nhours = 25\n").is_err());
}
