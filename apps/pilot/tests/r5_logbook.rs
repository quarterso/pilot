//! Row 125, one book for one vehicle. The logs are the example flight of Pilot, in the air for 81 s (sample.rs), so three of
//! them are 243 s = 0.0675 h. PX4 packs its version as major, minor, patch and mark: 0x010E03FF is 1.14.3, type 255.

mod round9_common;
use pilot::sample::{flight, flight_as, Who};
use round9_common::*;
use std::path::PathBuf;

const BOOK: &str = "name = \"Quad 2\"\n\n[[part]]\nname = \"Propellers\"\nsince = \"2026-12-02\"\nhours = 1\n\n[[did]]\nwhen = \"2026-12-02\"\nwhat = \"New propellers\"\n";
const NOTES: &str = "Payload: 2026-12-01 | none\nPayload: 2026-12-05 | camera, 240 g\nPayload: 2026-12-05 b.ulg | none\nEnd: 3\n";
const SQUAWKS: &str = "Squawk: S1 | Quad 2 | 2026-12-05 | grounds yes | loose arm\nClosed: S1 | 2026-12-06 | Ben | screw replaced\nSquawk: S2 | Quad 2 | 2026-12-06 | grounds no | scratched leg\nSquawk: S9 | Quad 7 | 2026-12-06 | grounds yes | crash\nEnd: 4\n";

fn site() -> PathBuf {
    let d = folder();
    put(&d, &[("v/vehicle.toml", BOOK), ("n.txt", NOTES), ("s.txt", SQUAWKS)]);
    for (name, high) in [("2026-12-01.ulg", 17.), ("2026-12-05 a.ulg", 18.), ("2026-12-05 b.ulg", 19.)] {
        std::fs::write(d.join("v").join(name), flight_as(6.5, high, false, &Who { release: Some(0x010E_03FF), ..Who::default() })).unwrap();
    }
    d
}

fn ask(d: &std::path::Path, today: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    once(d, &["logbook"], &[&["v", "--notes", "n.txt", "--squawks", "s.txt", "--today", today], more].concat())
}

#[test]
fn row_125_one_book_has_flights_firmware_payload_parts_work_and_squawks() {
    let d = site();
    let (code, words, j) = ask(&d, "2026-12-24", &["--out", "book.txt"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["flight_hours"], 0.0675, 5. / 3600.);
    let flights = j["flights"].as_array().unwrap();
    assert_eq!(flights.len(), 3);
    // The line of one log counts before the line of its day.
    assert_eq!(flights.iter().map(|f| f["payload"].as_str().unwrap()).collect::<Vec<_>>().iter().filter(|p| **p == "camera, 240 g").count(), 1, "{words}");
    assert!(flights.iter().all(|f| f["firmware"] == "PX4 1.14.3 (type 255)"), "{words}");
    let text = std::fs::read_to_string(d.join("book.txt")).unwrap();
    for x in ["Logbook of Quad 2", "Nothing is open", "FLIGHTS: 3", "Propellers, since 2026-12-02", "2026-12-02  New propellers", "S1: loose arm (closed 2026-12-06 by Ben: screw replaced)", "S2: scratched leg (open)"] {
        assert!(text.contains(x), "{x}: {text}");
    }
    assert!(!text.contains("crash"), "the squawk of a different vehicle: {text}");
    assert_eq!(ask(&d, "2026-12-24", &["--out", "book.txt"]).0, Some(2), "never over a file");
    // On the day before the arm was repaired it was grounded, and the book says so at its top.
    let (code, words, j) = ask(&d, "2026-12-05", &["--out", "then.txt"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Squawks")["result"], "FAIL");
    assert!(std::fs::read_to_string(d.join("then.txt")).unwrap().contains("OPEN\n  FAIL: Squawks: grounded by S1"));
    // The propellers have two flights since they were new: 162 s = 0.045 h.
    put(&d, &[("v/vehicle.toml", &BOOK.replace("hours = 1", "hours = 0.04"))]);
    assert_eq!(check(&ask(&d, "2026-12-24", &[]).2, "Part: Propellers")["result"], "FAIL");
}

#[test]
fn a_flight_that_is_not_fully_known_is_not_checked() {
    let d = site();
    put(&d, &[("n.txt", "Payload: 2026-12-01 | none\nPayload: 2026-12-05 b.ulg | none\nEnd: 2\n")]);
    let (code, words, j) = ask(&d, "2026-12-24", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Flights")["detail"].as_str().unwrap().contains("2026-12-05 a.ulg: its payload is not known"), "{words}");
    // A log without its version, then with a typed one, and a line for a flight that is not there.
    let d = site();
    std::fs::write(d.join("v/2026-12-08.ulg"), flight(6.5, 21., false)).unwrap();
    put(&d, &[("n.txt", &NOTES.replace("End: 3", "Payload: 2026-12-08 | none\nEnd: 4"))]);
    let (code, words, j) = ask(&d, "2026-12-24", &[]);
    assert!(code == Some(5) && check(&j, "Flights")["detail"].as_str().unwrap().contains("its firmware is not known"), "{words}");
    put(&d, &[("n.txt", &NOTES.replace("End: 3", "Payload: 2026-12-08 | none\nFirmware: 2026-12-08 | 1.15.0\nEnd: 5"))]);
    assert_eq!(ask(&d, "2026-12-24", &[]).0, Some(0));
    put(&d, &[("n.txt", &NOTES.replace("End: 3", "Payload: 2026-12-08 | none\nFirmware: 2026-12-08 | 1.15.0\nPayload: 2026-12-09 | none\nEnd: 6"))]);
    assert_eq!(ask(&d, "2026-12-24", &[]).0, Some(5));
    // No squawk line for this vehicle does not say that it has none.
    let d = site();
    put(&d, &[("s.txt", "Squawk: S9 | Quad 7 | 2026-12-06 | grounds yes | crash\nEnd: 1\n")]);
    assert_eq!(check(&ask(&d, "2026-12-24", &[]).2, "Squawks")["result"], "Not checked");
    put(&d, &[("n.txt", "Payload: 2026-12-01 | none\nEnd: 2\n")]);
    assert_eq!(ask(&d, "2026-12-24", &[]).0, Some(2));
    std::fs::remove_file(d.join("v/vehicle.toml")).unwrap();
    assert_eq!(ask(&d, "2026-12-24", &[]).0, Some(2));
}

/// A part as an older Pilot kept it, with its interval in its name and no hours that count, is never a PASS.
#[test]
fn an_interval_that_stands_only_in_a_name_is_not_checked() {
    let d = site();
    let at = |n: &str| d.join(n).display().to_string();
    let args = [at("v"), "--notes".into(), at("n.txt"), "--squawks".into(), at("s.txt"), "--today".into(), "2026-12-24".into()];
    assert_eq!(pilot::logbook::run(&args), Ok(0));
    for name in ["Propellers 1 h", "Propellers 1h", "Propellers 25 hours", "Propellers 25 flights", "Propellers 25 Std"] {
        put(&d, &[("v/vehicle.toml", &BOOK.replace("name = \"Propellers\"\nsince = \"2026-12-02\"\nhours = 1", &format!("name = \"{name}\"\nsince = \"2026-12-02\"")))]);
        assert_eq!(pilot::logbook::run(&args), Ok(5), "{name}");
    }
}
