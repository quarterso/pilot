//! Row 140, the monthly report. The logs are the example flight of Pilot, which is in the air from 5 s to 86 s (sample.rs): 81 s.
//! Three of them and 12 min without a log are 243 + 720 = 963 s = 0.2675 h.

mod round9_common;
use pilot::sample::flight;
use round9_common::*;
use std::path::PathBuf;

const NOTES: &str = "Authorization: 2026-WSA-1 | Example University
Aircraft: quad | FA-TEST
Place: test field
Pilot: Ana | 6.5 h
Pilot: Ben | 90 min
Lost link: none
Malfunction: 2026-12-10 | a servo was replaced
Deviation: none
Coordination: none
Accident: none
Flight without log: 2026-12-08 | 12 min | the card was full
Item: Notices | three were filed
";

/// None of the logs has a GPS time. The last one has the names that PX4 gives.
fn site() -> PathBuf {
    let d = folder();
    std::fs::create_dir_all(d.join("logs/2026-12-10")).unwrap();
    for (name, high) in [("logs/2026-11-30.ulg", 17.), ("logs/2026-12-05 a.ulg", 18.), ("logs/2026-12-05 b.ulg", 19.), ("logs/2026-12-10/14_02_10.ulg", 20.)] {
        std::fs::write(d.join(name), flight(6.5, high, false)).unwrap();
    }
    d
}

fn ask(d: &std::path::Path, notes: &str, today: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    put(d, &[("n.txt", &format!("{notes}End: {}\n", notes.lines().count()))]);
    once(d, &["monthly"], &[&["logs", "n.txt", "--month", "2026-12", "--today", today], more].concat())
}

#[test]
fn row_140_the_monthly_report_is_made_from_the_logs_and_the_notes() {
    let d = site();
    let (code, words, j) = ask(&d, NOTES, "2027-01-04", &["--out", "r.txt"]);
    assert_eq!(code, Some(0), "{words}");
    // The flight of November is not in it.
    assert_eq!(j["flights"], 4);
    close(&j["flight_hours"], 0.2675, 10. / 3600.);
    close(&j["duty_hours"], 8., 1e-9);
    let text = std::fs::read_to_string(d.join("r.txt")).unwrap();
    for part in ["Monthly report, December 2026", "Authorization: 2026-WSA-1, Example University", "Flights: 4", "2026-12-08  12 min  without a log: the card was full", "a servo was replaced", "Notices\n  three were filed", "Signature: ____"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("2026-11-30"));
    assert_eq!(ask(&d, NOTES, "2027-01-04", &["--out", "r.txt"]).0, Some(2), "never over a file");
}

#[test]
fn a_lost_link_that_only_the_log_shows_fails() {
    let d = site();
    let mut log = flight(6.5, 21., false);
    pilot::ulog::write::message(&mut log, 35_000_000, 4, "Connection to ground station lost");
    std::fs::write(d.join("logs/2026-12-12.ulg"), &log).unwrap();
    let (code, words, j) = ask(&d, NOTES, "2027-01-04", &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(check(&j, "Lost link")["detail"].as_str().unwrap().contains("2026-12-12.ulg at 30 s"), "{words}");
    assert_eq!(ask(&d, NOTES, "2027-01-04", &["--out", "r.txt"]).0, Some(2));
    assert!(!d.join("r.txt").exists());
    let told = NOTES.replace("Lost link: none", "Lost link: 2026-12-12 | 4 s | behind the trees");
    assert_eq!(ask(&d, &told, "2027-01-04", &[]).0, Some(0));
    // A second loss 25 s later needs its own line. One 2 s later is the same loss.
    for (at, code) in [(37_000_000, 0), (60_000_000, 5)] {
        let mut log = flight(6.5, 21., false);
        pilot::ulog::write::message(&mut log, 35_000_000, 4, "Connection to ground station lost");
        pilot::ulog::write::message(&mut log, at, 4, "Connection to ground station lost");
        std::fs::write(d.join("logs/2026-12-12.ulg"), &log).unwrap();
        let (is, words, _) = ask(&d, &told, "2027-01-04", &[]);
        assert_eq!(is, Some(code), "{at}: {words}");
    }
}

#[test]
fn a_month_without_flights_is_stated_and_not_assumed() {
    let d = folder();
    std::fs::create_dir_all(d.join("logs")).unwrap();
    let notes = NOTES.replace("Flight without log: 2026-12-08 | 12 min | the card was full\n", "").replace("Malfunction: 2026-12-10 | a servo was replaced", "Malfunction: none");
    // The wrong folder looks like this too.
    assert_eq!(ask(&d, &notes, "2027-01-04", &[]).0, Some(5));
    let stated = format!("{notes}No flights: winter break\n");
    let (code, words, _) = ask(&d, &stated, "2027-01-04", &["--out", "r.txt"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(std::fs::read_to_string(d.join("r.txt")).unwrap().contains("Flights: 0") );
    // A log of a kind that is not read is not passed over.
    std::fs::write(d.join("logs/2026-12-09.dat"), b"x").unwrap();
    assert_eq!(ask(&d, &stated, "2027-01-04", &[]).0, Some(5));
    std::fs::write(d.join("logs/2026-12-05.ulg"), flight(6.5, 18., false)).unwrap();
    assert_eq!(ask(&d, &stated, "2027-01-04", &[]).0, Some(2));
}

#[test]
fn what_is_open_is_not_a_report() {
    let d = site();
    // The month is not over, a subject has no line, and a log cannot be read.
    assert_eq!(ask(&d, NOTES, "2026-12-24", &[]).0, Some(5));
    assert_eq!(ask(&d, &NOTES.replace("Deviation: none\n", ""), "2027-01-04", &[]).0, Some(5));
    std::fs::write(d.join("logs/2026-12-20.ulg"), b"ULog, but no more").unwrap();
    assert_eq!(ask(&d, NOTES, "2027-01-04", &[]).0, Some(5));
    for (from, to) in [("2026-12-08", "2026-11-08"), ("| 12 min", "| 12"), ("Deviation: none", "Deviation: none\nDeviation: 2026-12-05 | too high"), ("Ana | 6.5 h", "Ana")] {
        assert_eq!(ask(&d, &NOTES.replace(from, to), "2027-01-04", &[]).0, Some(2), "{to}");
    }
}

/// A flight controller without a clock dates its logs 2000-01-01. The flight can be of this month.
#[test]
fn a_log_dated_before_2010_is_not_passed_over() {
    let d = site();
    put(&d, &[("logs/2000-01-01 LOG00012.csv", "loopIteration, time (us), vbatLatest (V)\n0, 100, 16.1\n1, 225, 16.0\n2, 350, 16.0\n")]);
    let (code, words, j) = ask(&d, NOTES, "2027-01-04", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Logs")["detail"].as_str().unwrap().contains("LOG00012.csv: it is dated before 2010"), "{words}");
}

#[test]
fn a_line_that_says_nothing_is_not_a_report() {
    let d = folder();
    std::fs::create_dir_all(d.join("logs")).unwrap();
    let notes = format!("{}No flights: winter break\n", NOTES.replace("Flight without log: 2026-12-08 | 12 min | the card was full\n", ""));
    let (code, words, _) = ask(&d, &notes, "2027-01-04", &[]);
    assert_eq!(code, Some(0), "{words}");
    for (from, to) in [("2026-WSA-1 | Example University", "TBD | Example University"), ("quad | FA-TEST", "quad | -"), ("test field", "-"), ("Ana |", "nobody |"), ("a servo was replaced", "TBD"), ("winter break", "-")] {
        let (code, words, _) = ask(&d, &notes.replace(from, to), "2027-01-04", &[]);
        assert_eq!(code, Some(5), "{to}: {words}");
        assert!(words.contains("says nothing"), "{to}: {words}");
        assert_eq!(ask(&d, &notes.replace(from, to), "2027-01-04", &["--out", "r.txt"]).0, Some(2), "{to}");
    }
}
