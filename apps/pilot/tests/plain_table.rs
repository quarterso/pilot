//! Limits on a table of a test bench: it has no takeoff, and nobody has to say so.

mod round9_common;
use round9_common::*;
use serde_json::Value;

/// 10 s at 10 Hz. `name` goes from 0 to `top` and back.
fn table(name: &str, top: f64) -> String {
    (0..=100).fold(format!("time,{name}\n"), |s, i| s + &format!("{:.1},{:.4}\n", f64::from(i) / 10., top * (1. - f64::from((i - 50i32).abs()) / 50.)))
}

fn flights(name: &str, top: f64, limits: &str) -> (Option<i32>, String, Value) {
    run(&["flights"], &[("d/a.csv", &table(name, top)), ("d/limits.txt", limits)], &["d"])
}

#[test]
fn a_bench_table_is_judged_from_its_first_row_to_its_last() {
    let (code, words, j) = flights("strain", 0.9, "strain max <= 1 no unit\n");
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("over the whole table") && words.contains("a table without a vehicle in it"), "{words}");
    assert_eq!((j["held"].as_str(), j["files"][0]["table_without_vehicle"].as_bool()), (Some("over the whole table"), Some(true)));
    let (code, words, _) = flights("strain", 1.1, "strain max <= 1 no unit\n");
    assert_eq!(code, Some(3), "{words}");
    // The line may still be there.
    let (code, words, j) = flights("strain", 0.9, "over the whole log\nstrain max <= 1 no unit\n");
    assert_eq!((code, j["held"].as_str()), (Some(0), Some("over the whole log")), "{words}");
}

#[test]
fn a_table_of_a_vehicle_still_needs_the_line_and_is_shown_it() {
    let (code, words, _) = flights("alt_m", 90., "alt_m max <= 100 m\n");
    assert_eq!(code, Some(5), "{words}");
    let line = "write this line above your limits: over the whole log";
    assert!(words.contains(line), "{words}");
    // What the message shows works as it stands.
    let shown = line.split_once(": ").unwrap().1;
    let (code, words, _) = flights("alt_m", 90., &format!("{shown}\nalt_m max <= 100 m\n"));
    assert_eq!(code, Some(0), "{words}");
}

/// The table of a plane with only its airspeed: it is slow on the ground, and that is no FAIL of a limit for the flight.
#[test]
fn a_column_named_like_one_of_a_flight_needs_the_line_too() {
    for (name, unit) in [("airspeed_mps", "m/s"), ("heading", "no unit"), ("lat", "no unit")] {
        let (code, words, j) = flights(name, 90., &format!("{name} min >= 14 {unit}\n"));
        assert_eq!(code, Some(5), "{name}: {words}");
        assert!(words.contains("write this line above your limits: over the whole log"), "{name}: {words}");
        assert_eq!(j["files"][0]["table_without_vehicle"].as_bool(), Some(false), "{name}: {words}");
    }
    // A part of a word is no word: "plate" and "stroller" are things on a bench.
    let (code, words, _) = flights("plate_stroller", 0.9, "plate_stroller max <= 1 no unit\n");
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn the_words_behind_a_limit_are_answered_with_how_to_write_them() {
    let e = pilot::day::limits("strain max <= 1 no unit over the whole log").unwrap_err();
    assert!(e.contains("is a line of its own") && e.contains("here only: strain max <= 1 no unit"), "{e}");
    // A comment may say it.
    assert!(pilot::day::limits("# checked over the whole log\nstrain max <= 1 no unit").is_ok());
}

/// A Betaflight log as blackbox_decode writes it. Its battery has a name of its own, so the answer names the column to write.
#[test]
fn a_channel_that_a_table_does_not_have_is_answered_with_the_columns_in_its_unit() {
    let table = (0..=100).fold("loopIteration, time (us), vbatLatest (V), amperageLatest (A)\n".to_string(), |s, i| s + &format!("{i}, {}, {:.2}, 12.50\n", 5_000_000 + i * 100_000, 16.8 - 0.01 * f64::from(i)));
    let held = |limit: &str| run(&["flights"], &[("d/a.csv", &table), ("d/limits.txt", limit)], &["d"]);
    let (code, words, _) = held("Battery voltage min >= 14 V\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("The log has no voltage of a battery. Columns in V: vbatLatest (V). Pilot does not know what they measure, so name one in a limit only if you know that it is the right one."), "{words}");
    // What it names works as it stands.
    assert_eq!(held("vbatLatest (V) min >= 14 V\n").0, Some(0));
    assert_eq!(held("vbatLatest (V) min >= 16 V\n").0, Some(3));
    // The whole pack would pass a limit for one cell, so its column is not offered there.
    let (code, words, _) = held("Cell voltage min >= 3.5 V\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("The log has no voltage of a battery.") && !words.contains("Columns in"), "{words}");
    // Nor is another speed for the one over the ground.
    let (code, words, _) = flights("belt_mps", 2., "Ground speed max <= 3 m/s\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("The log has no speed over the ground.") && !words.contains("Columns in"), "{words}");
}
