//! Round 9, row 130: `pilot calibrations`. The records are made up. Days worked by hand and a second way (python3, datetime):
//! On 2026-12-22: the pitot probe (done 2026-03-01, due 2027-03-01): 296 days after it was done, 365 days in all, 69 days left.
//!   The balance (done 2025-01-10, due 2026-01-10) ran out 346 days before. With a second record of it (done 2026-12-01, due 2027-12-01)
//!   the later one is in force: 344 days left. The antenna (done 2026-12-22, due 2027-12-22): done on that very day, 365 left.
//! On 2027-03-01 the pitot probe has 0 days left and passes; on 2027-03-02 it ran out 1 day before and fails.
//! On 2026-12-21 the antenna was not yet done: no record is in force on that day.
//! The flight log is a PX4 log made by this program's own sample maker, with GPS time 2026-12-18 09:30 UTC (1797586200 s): the pitot
//!   probe has 73 days left on that day.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["calibrations"];

const CAL: &str = "# made up\nInstrument: pitot probe | serial A100 | last 2026-03-01 | next 2027-03-01\nInstrument: balance | serial S9 | last 2025-01-10 | next 2026-01-10\nInstrument: antenna | serial G1 | last 2026-12-22 | next 2027-12-22\nEnd: 3\n";

fn go(text: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(CMD, &[("c.txt", text)], &[&["c.txt"], extra].concat())
}

fn cal<'a>(j: &'a serde_json::Value, who: &str) -> &'a serde_json::Value {
    j["checks"].as_array().unwrap().iter().find(|c| c["name"].as_str().unwrap().contains(who)).unwrap()
}

#[test]
fn each_instrument_against_the_day_by_hand() {
    let (code, words, j) = go(CAL, &["--date", "2026-12-22"]);
    assert_eq!(code, Some(3), "{words}");
    let p = cal(&j, "pitot probe");
    assert_eq!(p["result"], "PASS");
    close(&p["margin"], 69., 1e-9);
    close(&p["value"], 296., 1e-9);
    close(&p["limit"], 365., 1e-9);
    assert_eq!(p["unit"], "days");
    let b = cal(&j, "balance");
    assert_eq!(b["result"], "FAIL");
    close(&b["margin"], -346., 1e-9);
    assert!(b["detail"].as_str().unwrap().contains("ran out 346 day(s) before 2026-12-22"), "{words}");
    let g = cal(&j, "antenna");
    assert_eq!(g["result"], "PASS");
    close(&g["margin"], 365., 1e-9);
    assert!(words.contains("the day is 2026-12-22 (typed)"), "{words}");
}

#[test]
fn the_day_it_is_due_passes_and_the_next_day_fails() {
    let one = "Instrument: pitot probe | serial A100 | last 2026-03-01 | next 2027-03-01\nEnd: 1\n";
    let (code, words, j) = go(one, &["--date", "2027-03-01"]);
    assert_eq!(code, Some(0), "{words}");
    close(&cal(&j, "pitot")["margin"], 0., 1e-9);
    let (code, words, j) = go(one, &["--date", "2027-03-02"]);
    assert_eq!(code, Some(3), "{words}");
    close(&cal(&j, "pitot")["margin"], -1., 1e-9);
    // The day it was done is a day on which it holds; the day before has no record.
    assert_eq!(go(one, &["--date", "2026-03-01"]).0, Some(0));
    let (code, words, j) = go(one, &["--date", "2026-02-28"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(cal(&j, "pitot")["detail"].as_str().unwrap().contains("no record of this instrument was in force on 2026-02-28"), "{words}");
}

#[test]
fn a_history_uses_the_record_in_force_and_a_record_that_begins_later_is_not_in_force() {
    let hist = format!("{}Instrument: balance | serial S9 | last 2026-12-01 | next 2027-12-01\nEnd: 4\n", CAL.replace("End: 3\n", ""));
    let (code, words, j) = go(&hist, &["--date", "2026-12-22"]);
    assert_eq!(code, Some(0), "{words}");
    close(&cal(&j, "balance")["margin"], 344., 1e-9);
    // The day before the new record: the old one is in force, and it ran out.
    let (code, words, j) = go(&hist, &["--date", "2026-11-30"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(cal(&j, "balance")["result"], "FAIL");
    // The antenna was done on 2026-12-22: on the day before, nothing is in force.
    let (code, words, j) = go(CAL, &["--date", "2026-12-21"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(cal(&j, "antenna")["result"], "Not checked");
    // The same name with another serial is another instrument.
    let two = "Instrument: probe | serial A | last 2026-01-01 | next 2027-01-01\nInstrument: probe | serial B | last 2024-01-01 | next 2025-01-01\nEnd: 2\n";
    let (code, words, j) = go(two, &["--date", "2026-06-01"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(cal(&j, "serial A")["result"], "PASS");
    assert_eq!(cal(&j, "serial B")["result"], "FAIL");
}

#[test]
fn an_instrument_that_must_be_there_and_is_not_has_no_record() {
    let (code, words, j) = go(CAL, &["--date", "2026-12-21", "--need", "pitot probe", "--need", "Thermometer"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(cal(&j, "Thermometer")["result"], "Not checked");
    assert!(cal(&j, "Thermometer")["detail"].as_str().unwrap().contains("there is no record of \"Thermometer\""), "{words}");
    let only = "Instrument: pitot probe | serial A100 | last 2026-03-01 | next 2027-03-01\nEnd: 1\n";
    let (code, words, _) = go(only, &["--date", "2026-12-22", "--need", "pitot PROBE"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, _) = go(only, &["--date", "2026-12-22", "--need", "thermometer"]);
    assert_eq!(code, Some(5), "{words}");
}

#[test]
fn the_day_of_a_flight_log_and_the_clock_only_when_asked() {
    let d = folder();
    put(&d, &[("c.txt", CAL), ("flight.csv", "time,alt (m)\n0,1\n1,2\n")]);
    let who = pilot::sample::Who { utc_us: Some(1_797_586_200_000_000), ..Default::default() };
    std::fs::write(d.join("flight.ulg"), pilot::sample::flight_as(6.5, 18., false, &who)).unwrap();
    std::fs::write(d.join("nodate.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
    let (code, words, j) = once(&d, CMD, &["c.txt", "--log", "flight.ulg"]);
    assert_eq!(j["date"], "2026-12-18", "{words}");
    close(&cal(&j, "pitot probe")["margin"], 73., 1e-9);
    assert!(words.contains("2026-12-18") || j["date_from"].as_str().unwrap().contains("GPS time"), "{words}");
    assert_eq!(cal(&j, "antenna")["result"], "Not checked", "the antenna was done after the flight: {words}");
    assert_eq!(code, Some(3), "{words}: the balance ran out");
    // A log with no GPS time has no day: nothing is held against any day.
    for f in ["nodate.ulg", "flight.csv"] {
        let (code, words, j) = once(&d, CMD, &["c.txt", "--log", f]);
        assert_eq!(code, Some(5), "{f}: {words}");
        assert!(j["date"].is_null(), "{f}: {words}");
        assert!(words.contains("has no GPS time"), "{f}: {words}");
    }
    // The clock: 2020-01-01 to 2099-12-31 holds on any day that this machine can have.
    let ok = "Instrument: probe | serial A | last 2020-01-01 | next 2099-12-31\nEnd: 1\n";
    let (code, words, j) = go(ok, &["--today"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("the clock of this computer, because --today was written"), "{words}");
    assert!(j["date_from"].as_str().unwrap().contains("clock"), "{words}");
    let late = "Instrument: probe | serial A | last 2019-01-01 | next 2020-01-01\nEnd: 1\n";
    assert_eq!(go(late, &["--today"]).0, Some(3));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let d = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["c.txt"];
        v.extend_from_slice(x);
        v
    };
    let date = ["--date", "2026-12-22"];
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("an empty file", String::new(), d(&date)),
        ("no End line (it may be cut)", CAL.replace("End: 3\n", ""), d(&date)),
        ("an End that counts more records", CAL.replace("End: 3", "End: 4"), d(&date)),
        ("a cut file: the last record lost", CAL.replace("Instrument: antenna | serial G1 | last 2026-12-22 | next 2027-12-22\n", ""), d(&date)),
        ("something after End", CAL.to_string() + "Instrument: x | serial 1 | last 2026-01-01 | next 2027-01-01\n", d(&date)),
        ("only End", "End: 0\n".to_string(), d(&date)),
        ("a record with 3 fields", CAL.replace(" | serial G1", ""), d(&date)),
        ("a record with no serial word", CAL.replace("serial A100", "A100"), d(&date)),
        ("a serial that is empty", CAL.replace("serial A100", "serial "), d(&date)),
        ("a day written 2026-3-1", CAL.replace("2026-03-01", "2026-3-1"), d(&date)),
        ("a day written 01/03/2026", CAL.replace("2026-03-01", "01/03/2026"), d(&date)),
        ("a day that does not exist", CAL.replace("2026-03-01", "2026-02-30"), d(&date)),
        ("a due day before the day it was done", CAL.replace("2027-03-01", "2025-03-01"), d(&date)),
        ("a record written twice", CAL.replace("End: 3", "Instrument: pitot probe | serial A100 | last 2026-03-01 | next 2027-03-01\nEnd: 4"), d(&date)),
        ("a line that is not known", CAL.replace("End: 3", "Stop: 3\nEnd: 3"), d(&date)),
        ("no day at all", CAL.to_string(), d(&[])),
        ("two ways to say the day", CAL.to_string(), d(&["--date", "2026-12-22", "--today"])),
        ("--date with a day that is not one", CAL.to_string(), d(&["--date", "tomorrow"])),
        ("--date written twice", CAL.to_string(), d(&["--date", "2026-12-22", "--date", "2026-12-23"])),
        ("a log that is not there", CAL.to_string(), d(&["--log", "gone.ulg"])),
        ("--need with an empty name", CAL.to_string(), d(&["--date", "2026-12-22", "--need", " "])),
        ("an unknown flag", CAL.to_string(), d(&["--date", "2026-12-22", "--wrong"])),
        ("a file that is not there", CAL.to_string(), vec!["gone.txt", "--date", "2026-12-22"]),
    ];
    refused(CMD, "c.txt", cases);
}
