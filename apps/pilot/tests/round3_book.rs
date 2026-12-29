//! Round 3, row 127: part ages and hours since a change, through `pilot book FOLDER` (vehicle.toml in the folder), with a limit per
//! part. The flights are logs that Pilot made (src/sample.rs, a ULog of a short flight), named by day. By hand: a part counts the
//! flights of the days on or after its `since`, and its hours are the sum of their time in the air over 3600. The number of seconds
//! of each flight is read from the same log by the library (`vehicle::flights`), which `pilot book` prints in its list too.

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::sample;

fn folder(files: &[(&str, Vec<u8>)], book: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round3-book-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, b) in files {
        std::fs::write(d.join(n), b).unwrap();
    }
    std::fs::write(d.join("vehicle.toml"), book).unwrap();
    d
}

fn book(d: &Path) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("book").arg(d).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

/// Three flights, none of them alike: 2026-11-01, 2026-11-10, 2026-11-20.
fn three() -> Vec<(&'static str, Vec<u8>)> {
    vec![("2026-11-01.ulg", sample::flight(6.5, 18., true)), ("2026-11-10.ulg", sample::flight(6.5, 18.5, true)), ("2026-11-20.ulg", sample::flight(6.5, 19., true))]
}

/// Hours of the flights on or after a day, as the library reads them.
fn hours_since(d: &Path, day: &str) -> f64 {
    let since = pilot::vehicle::find_day(day).unwrap();
    pilot::vehicle::flights(d, |_, _| {}).iter().filter(|f| f.day >= since).filter_map(|f| f.air).sum::<f64>() / 3600.
}

fn part(name: &str, since: &str, hours: Option<f64>) -> String {
    format!("[[part]]\nname = \"{name}\"\nsince = \"{since}\"\n{}", hours.map_or(String::new(), |h| format!("hours = {h}\n")))
}

#[test]
fn a_part_counts_the_flights_since_its_change_and_is_due_at_its_limit() {
    let d = folder(&three(), &part("Propellers", "2026-11-05", Some(100.)));
    let h = hours_since(&d, "2026-11-05");
    assert!(h > 0., "{h}");
    // Far from the limit, and the book begins before the part: nothing is doubtful. 0.
    let (code, out) = book(&d);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains(&format!("{:<20} {h:>6.1} h of 100", "Propellers")) && !out.contains("at least") && !out.contains("due"), "{out}");
    // Exactly at its limit: due, and the exit says so. A hair over the hours: not due.
    for (limit, want, due) in [(h, 3, true), (h - 0.0001, 3, true), (h + 0.001, 0, false)] {
        std::fs::write(d.join("vehicle.toml"), part("Propellers", "2026-11-05", Some(limit))).unwrap();
        let (code, out) = book(&d);
        assert_eq!((code, out.contains(", due")), (Some(want), due), "limit {limit}: {out}");
    }
    // The flight of 2026-11-01 is before the change and is not in the hours of the part: since 2026-11-01 they are more.
    assert!(hours_since(&d, "2026-11-01") > h);
}

#[test]
fn hours_that_may_be_too_low_are_said_and_a_part_with_a_limit_is_then_not_checked() {
    // The part is older than the oldest flight of the folder: flights before that are not in the book.
    let d = folder(&three(), &part("Frame", "2026-10-01", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("at least") && out.contains(", not checked") && out.contains("the oldest flight in this folder is of 2026-11-01, and the part is from 2026-10-01"), "{out}");
    // The same part with no limit: the hours are still "at least", and there is nothing to be at.
    std::fs::write(d.join("vehicle.toml"), part("Frame", "2026-10-01", None)).unwrap();
    let (code, out) = book(&d);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("at least") && out.contains("flights before that are not in the book"), "{out}");
    // Over its limit with a doubt: the hours that were counted are enough, it is due (3).
    std::fs::write(d.join("vehicle.toml"), part("Frame", "2026-10-01", Some(0.001))).unwrap();
    let (code, out) = book(&d);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains(", due"), "{out}");
    // A flight on the day of the change may have been before it.
    let d = folder(&three(), &part("Battery", "2026-11-10", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("1 flight on the day of the change is counted whole"), "{out}");
}

#[test]
fn a_flight_that_cannot_be_read_and_one_that_is_cut_are_said() {
    let mut files = three();
    files.push(("2026-11-25.ulg", b"ULog, but no more".to_vec()));
    let d = folder(&files, &part("Propellers", "2026-11-05", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("1 flight could not be read, so its hours are not here") && out.contains("at least"), "{out}");
    // A flight before the change that cannot be read does not touch the part.
    let mut files = three();
    files.push(("2026-10-25.ulg", b"ULog, but no more".to_vec()));
    let d = folder(&files, &part("Propellers", "2026-11-05", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(0), "{out}");
    // The log of the last flight cut in two: what is there is counted, and it is said that it may be short.
    let mut files = three();
    let whole = sample::flight(6.5, 19.5, true);
    files.push(("2026-11-25.ulg", whole[..whole.len() * 7 / 10].to_vec()));
    let d = folder(&files, &part("Propellers", "2026-11-05", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("may be cut, so its hours may be short") || out.contains("could not be read"), "{out}");
}

#[test]
fn no_flights_is_no_hours_said_and_a_book_that_cannot_be_read_is_refused() {
    let d = folder(&[], &part("Propellers", "2026-11-05", Some(100.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "no flights are not 0 % of the limit: {out}");
    assert!(out.contains("there is no flight in this folder"), "{out}");
    let d = folder(&three(), "[[part]]\nname = \"x\"\nsince = \"soon\"\n");
    let (code, out) = book(&d);
    assert_eq!(code, Some(2), "{out}");
}

/// A limit below 0 was taken for no limit, so a part that was long due ended with 0.
#[test]
fn hours_below_zero_are_no_limit_that_can_be_read() {
    let d = folder(&three(), &part("Propellers", "2026-11-05", Some(-25.)));
    let (code, out) = book(&d);
    assert_eq!(code, Some(2), "{out}");
}

#[test]
fn a_part_with_its_interval_only_in_its_name_is_not_checked() {
    let d = folder(&three(), &part("Propellers 25 h", "2026-11-05", None));
    let (code, out) = book(&d);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("Not checked: its name holds a service interval"), "{out}");
}
