//! One row for each flight of a day. A flight that passed its limits and ended in the air, or in a failsafe, is never green: not
//! in its row, not in the headline and not on the saved page.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, limits, written};
use pilot::day_rows::{self, Row, Show, State};
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};
use pilot::{day_out, examples, sample};
use quarter_report::{Worst, page::page};

struct Folder(PathBuf);

impl Folder {
    fn new(files: &[(&str, Vec<u8>)]) -> Folder {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pilot-flights-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        for (n, b) in files {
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

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    day(&Folder::new(files).0, limits(text).unwrap()).unwrap()
}

/// 60 s with ten samples a second, takeoff at 10 s, 20 m up, and no landing: the log ends in the air. The battery is at 15 V.
fn ends_up() -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;", "vehicle_local_position:uint64_t timestamp;float x;float y;float z;float vx;float vy;float vz;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "BAT1_N_CELLS", 4.);
    for (i, n) in ["vehicle_land_detected", "battery_status", "vehicle_local_position"].iter().enumerate() {
        subscribe(&mut v, 0, i as u16, n);
    }
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let floats = |f: &[f32]| f.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        data(&mut v, 0, &[&stamp[..], &[u8::from(t < 10.)]].concat());
        data(&mut v, 1, &[&stamp[..], &floats(&[15.])].concat());
        data(&mut v, 2, &[&stamp[..], &floats(&[0., 0., if t > 10. { -20. } else { 0. }, 3., 4., 0.])].concat());
    }
    v
}

fn of<'a>(rows: &'a [Row], name: &str) -> &'a Row {
    rows.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("{name}: {rows:#?}"))
}

#[test]
fn the_example_day_has_three_rows_and_the_failed_flight_is_the_first() {
    let f = Folder::new(&[]);
    let place = examples::test_day(&f.0).unwrap();
    let d = day(&place, limits(examples::LIMITS).unwrap()).unwrap();
    let rows = day_rows::rows(&d);
    assert_eq!(rows.iter().map(|r| (r.name.as_str(), r.word)).collect::<Vec<_>>(), [("example-flight-3.ulg", "FAIL"), ("example-flight-1.ulg", "PASS"), ("example-flight-2.ulg", "PASS")]);
    assert_eq!(rows[0].says(), "FAIL, Altitude max 24 m, limit ≤ 20 m");
    assert_eq!((rows[0].start.as_str(), rows[1].start.as_str(), rows[0].checks, rows[0].open), ("2026-12-19 09:30 UTC", "2026-12-14 09:30 UTC", 8, 0));
    // The curve and the moment are those of the failed check.
    let v = d.verdicts.iter().find(|v| v.answer == Answer::Crossed).unwrap();
    assert_eq!(rows[0].go, Some((v.channel.unwrap(), v.at)));
    assert!(rows[1..].iter().all(|r| r.state == State::Passed && r.problems == 0 && r.line.starts_with("closest to its limit: ")), "{rows:#?}");
    let count = |s: Show| rows.iter().filter(|r| s.has(r)).count();
    assert_eq!(Show::EACH.map(count), [3, 1, 0, 0, 2]);
}

/// The battery reached 15 V, and nothing that the log does not show can change that: the limit passes. The flight did not land.
#[test]
fn a_flight_that_passes_and_ends_in_the_air_is_not_green_anywhere() {
    let d = held(&[("a.ulg", ends_up())], "Battery voltage max >= 14 V");
    assert_eq!((d.verdicts.len(), &d.verdicts[0].answer, d.exit()), (1, &Answer::Held, 0), "the command ends as before");
    let rows = day_rows::rows(&d);
    assert_eq!((rows[0].state, rows[0].word), (State::Problem, "PASS"));
    assert_eq!(rows[0].says(), "PASS, 1 problem: the log ends 20 m above takeoff");
    assert!(Show::Problems.has(&rows[0]) && !Show::Passed.has(&rows[0]) && rows[0].go.is_some());
    let head = day_out::headline(&d);
    assert_eq!(head, "1 check passed, but Pilot found a problem in 1 flight: a.ulg, the log ends 20 m above takeoff");
    let r = day_out::report(&d, "");
    assert_eq!((r.worst(), r.headline()), (Worst::Open, head.clone()));
    let html = page(&r);
    assert!(html.contains(&format!("<p class=\"v open\">{head}</p>")) && !html.contains("class=\"v good\""), "{html}");
    // The person who signs reads it beside the result, and so does the one who gets the text.
    let sign = &html[html.find("Result of the checks:").unwrap()..];
    assert!(sign.contains("a.ulg: the log ends 20 m above takeoff."), "{sign}");
    assert!(r.plain().contains("a.ulg: the log ends 20 m above takeoff.") && html.contains("Problems found without a limit"));
    assert_eq!(day_out::json(&d)["files"][0]["problems"][0]["title"], "The log ends 20 m above takeoff");
}

#[test]
fn a_failsafe_between_the_limits_is_said_and_a_failed_check_stays_first() {
    let logs = [("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true))];
    let d = held(&logs, "Altitude max <= 30 m");
    let rows = day_rows::rows(&d);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["2.ulg", "1.ulg"]);
    assert!(rows[0].problems > 1 && rows[0].line.contains(" problems, the first: failsafe at 1 min 04 s") && rows[0].word == "PASS", "{:?}", rows[0]);
    assert!(day_out::headline(&d).starts_with("All 2 checks passed, but Pilot found ") && day_out::headline(&d).contains(" problems in 1 flight: 2.ulg, failsafe at 1 min 04 s"), "{}", day_out::headline(&d));
    // The curve goes to the moment of the failsafe.
    assert!(rows[0].go.is_some_and(|(_, at)| at.is_some_and(|t| (63. ..65.).contains(&t))), "{:?}", rows[0].go);
    // With a failed check the headline is about that, and the row says both.
    let d = held(&logs, "Altitude max <= 30 m\nRoll -15..15 deg");
    let rows = day_rows::rows(&d);
    assert!(day_out::headline(&d).starts_with("1 of 4 checks failed. Failed: 2.ulg Roll"), "{}", day_out::headline(&d));
    assert!(rows[0].state == State::Failed && rows[0].line.starts_with("Roll ") && rows[0].line.contains(". Also ") && rows[0].line.contains("failsafe"), "{:?}", rows[0]);
    assert!(Show::Failed.has(&rows[0]) && Show::Problems.has(&rows[0]));
}

#[test]
fn a_flight_that_no_limit_covers_says_so() {
    let logs = [("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18.5, false))];
    let d = held(&logs, "1.ulg: Altitude max <= 20 m\n9.ulg: Altitude max <= 20 m");
    let rows = day_rows::rows(&d);
    assert_eq!(of(&rows, "2.ulg").says(), "Not checked: no limit covers this flight");
    assert_eq!((of(&rows, "2.ulg").state, of(&rows, "1.ulg").state), (State::Open, State::Passed));
    assert!(Show::NotChecked.has(of(&rows, "2.ulg")));
    // A limit for a log that is not here belongs to no flight, and is not lost.
    let loose = day_rows::loose(&d);
    assert!(loose.len() == 1 && loose[0].contains("9.ulg: Altitude max ≤ 20 m") && loose[0].contains("No log matches this name."), "{loose:?}");
}

/// A limit on a signal that no log has is one line for the day. Each flight that it covers was still not checked on it.
#[test]
fn a_signal_that_no_log_has_leaves_no_flight_that_it_covers_green() {
    let logs = [("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18.5, false))];
    let d = held(&logs, "Altitude max <= 20 m\n2.ulg: XX.Far <= 3 m");
    let rows = day_rows::rows(&d);
    assert_eq!((of(&rows, "1.ulg").state, of(&rows, "2.ulg").state), (State::Passed, State::Open));
    assert!(of(&rows, "2.ulg").word == "Not checked" && of(&rows, "2.ulg").line.contains("No log has a signal with this name."), "{:?}", of(&rows, "2.ulg"));
    let d = held(&logs, "Altitude max <= 20 m\nXX.Far <= 3 m");
    assert!(day_rows::rows(&d).iter().all(|r| r.state == State::Open && r.open_text() == "1 of 2"));
}

/// Only the second table has no motor_temp. The answer names that log, and does not offer the name that was asked for.
#[test]
fn a_signal_that_only_another_log_has_names_the_log_without_it() {
    let table = |head: &str, row: &str| {
        let rows: String = (0..20).map(|i| format!("{:.1},{row}\n", i as f64 / 10.)).collect();
        format!("{head}\n{rows}").into_bytes()
    };
    let logs = [("1.csv", table("time (s),motor_a,motor_temp", "20,41")), ("2.csv", table("time (s),motor_a", "20"))];
    let d = held(&logs, "1.csv: motor_temp max <= 80 no unit\n2.csv: motor_temp max <= 80 no unit");
    let why = |k: usize| d.verdicts.iter().filter(|v| v.limit == k).map(|v| format!("{:?}", v.answer)).collect::<String>();
    assert!(why(1).contains("2.csv has no signal with this name. Another log in the folder has one."), "{}", why(1));
    assert!(!why(1).contains("Similar names") && !why(0).contains("no signal"), "{} {}", why(0), why(1));
}

#[test]
fn a_log_that_was_not_read_has_a_row_and_a_copy_has_none() {
    let log = sample::flight(6.5, 18., false);
    let d = held(&[("1.ulg", log.clone()), ("1 copy.ulg", log), ("3.ulg", vec![])], "Altitude max <= 20 m");
    let rows = day_rows::rows(&d);
    assert_eq!(rows.len(), 2, "{rows:#?}");
    let bad = of(&rows, "3.ulg");
    assert_eq!((bad.says().as_str(), bad.state, bad.go), ("Not read: it is empty.", State::Open, None));
    assert!(Show::NotChecked.has(bad) && !Show::Passed.has(bad));
}

#[test]
fn fail_stays_fail_when_other_checks_are_open() {
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false))], "Altitude max <= 2 m\nbattery.nothing max <= 2 V\nXX.Far <= 3 m\nAltitude max <= 1 V");
    let rows = day_rows::rows(&d);
    assert_eq!((rows[0].state, rows[0].word, rows[0].open_text().as_str()), (State::Failed, "FAIL", "3 of 4"), "{:?} {:?}", rows[0], day_rows::loose(&d));
    assert!(Show::Failed.has(&rows[0]) && Show::NotChecked.has(&rows[0]));
}

/// A line that could not be read may be about any flight. Until it is corrected no flight is a whole PASS.
#[test]
fn a_line_that_was_not_read_leaves_no_flight_green() {
    let mut d = held(&[("1.ulg", sample::flight(6.5, 18., false))], "Altitude max <= 20 m");
    assert_eq!(day_rows::rows(&d)[0].word, "PASS");
    let w = written("Altitude max <= 20 m\nRoll tays <= 3 deg");
    d.hold((w.limits, w.whole));
    d.unread = w.bad.iter().map(|b| b.0).collect();
    let rows = day_rows::rows(&d);
    assert_eq!((rows[0].word, rows[0].state), ("Not checked", State::Open));
    assert!(rows[0].line.starts_with("line 2 of the limits could not be read"), "{}", rows[0].line);
}

/// A new folder has no limits, and what Pilot finds by itself is there at once.
#[test]
fn before_any_limit_the_problems_are_there() {
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true))], "");
    let rows = day_rows::rows(&d);
    assert!(rows[0].name == "2.ulg" && rows[0].state == State::Problem && rows[0].word == "Not checked", "{:?}", rows[0]);
    assert!(rows[1].line.starts_with("no limits yet. Altitude max 18 m, "), "{}", rows[1].line);
    assert!(day_out::headline(&d).starts_with("Nothing was checked against a limit. Pilot found "), "{}", day_out::headline(&d));
    let quiet = held(&[("1.ulg", sample::flight(6.5, 18., false))], "");
    assert_eq!(day_out::headline(&quiet), "", "as before");
}

#[test]
fn a_time_is_that_of_the_gps_or_of_the_name_or_not_known() {
    let log = || sample::flight(6.5, 18., false);
    let d = held(&[("2026-12-14_09-30-00.ulg", log()), ("20261215.ulg", sample::flight(6.5, 18.2, false)), ("x.ulg", sample::flight(6.5, 18.4, false))], "");
    let rows = day_rows::rows(&d);
    assert_eq!([of(&rows, "2026-12-14_09-30-00.ulg"), of(&rows, "20261215.ulg"), of(&rows, "x.ulg")].map(|r| r.start.as_str()), ["2026-12-14 09:30", "2026-12-15", "time not known"]);
}
