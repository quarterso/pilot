//! Round 3, row 19: `pilot compare OLD NEW`, signal by signal, from two files to the words and the exit code. The flights are
//! tables MADE BY THIS TEST (a climb of 2.5 m/s from 100 m, read every 0.1 s). Numbers worked by hand in each test.

use std::path::PathBuf;
use std::process::Command;

fn put(text: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round3-compare-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("flight.csv");
    std::fs::write(&f, text).unwrap();
    f
}

/// Rows from `from` to `to` seconds, every 0.1 s: alt_m = 100 + offset + 2.5 t, speed = 22, and the extra column when named.
fn table(from: u32, to: u32, offset: f64, extra: Option<(&str, f64)>) -> String {
    let mut s = format!("time,alt_m,speed{}\n", extra.map_or(String::new(), |e| format!(",{}", e.0)));
    for i in from * 10..=to * 10 {
        let t = f64::from(i) / 10.;
        s += &format!("{t:.1},{:.3},22{}\n", 100. + offset + 2.5 * t, extra.map_or(String::new(), |e| format!(",{}", e.1)));
    }
    s
}

fn compare(a: &str, b: &str) -> (Option<i32>, String, serde_json::Value) {
    let (a, b) = (put(a), put(b));
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(&a).arg(&b).args(extra).output().unwrap();
    let w = ask(&[]);
    let j = ask(&["--json"]);
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

/// Old: 0 to 12 s (121 rows) with only_a. New: 0 to 8 s (81 rows), 1 m higher at every time, with only_b.
/// Shared: alt_m and speed. The samples of the old flight at 0 to 8.0 s are 81, and 40 (8.1 to 12.0 s) have nothing in the new
/// one. alt_m differs by 1 m everywhere (max 1, rms 1), speed by 0.
#[test]
fn flights_of_different_length_say_what_part_was_compared_and_one_sided_signals_are_named() {
    let (code, words, j) = compare(&table(0, 12, 0., Some(("only_a", 1.))), &table(0, 8, 1., Some(("only_b", 5.))));
    assert_eq!(code, Some(1), "different, and only a part of it compared: {words}");
    assert!(words.contains("Only in the old flight: only_a."), "{words}");
    assert!(words.contains("Only in the new flight: only_b."), "{words}");
    assert!(words.contains("the old flight 0 to 12 s, the new flight 0 to 8 s"), "{words}");
    assert!(words.contains("Compared: 0 to 8 s only. Not compared: 4 s of the old flight and 0 s of the new one."), "{words}");
    assert!(words.contains("checked only in part"), "{words}");
    let alt = j["signals"].as_array().unwrap().iter().find(|s| s["signal"] == "alt_m").unwrap();
    assert_eq!((alt["compared"].as_u64(), alt["uncovered"].as_u64()), (Some(81), Some(40)), "{alt}");
    assert!((alt["max_abs_diff"].as_f64().unwrap() - 1.).abs() < 1e-9 && (alt["rms_diff"].as_f64().unwrap() - 1.).abs() < 1e-9, "{alt}");
    assert_eq!(j["compared_s"], serde_json::json!([0., 8.]));
    assert_eq!((j["removed"][0]["signal"].as_str(), j["added"][0]["signal"].as_str()), (Some("only_a"), Some("only_b")), "{j}");
}

/// The new flight is the first 8 s of the old one, number for number: nothing differs in what was compared, but 4 s of the old
/// flight were not, so it is never "same" (5, not 0).
#[test]
fn a_shorter_copy_with_the_same_numbers_is_not_called_the_same() {
    let (code, words, _) = compare(&table(0, 12, 0., None), &table(0, 8, 0., None));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("Not compared: 4 s of the old flight"), "{words}");
    // The same flights the other way: 4 s of the new flight were held against nothing, so it is not the same either.
    let (code, words, j) = compare(&table(0, 8, 0., None), &table(0, 12, 0., None));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("not checked: the new flight runs longer than the old one"), "{words}");
    assert_ne!(j["verdict"], "same", "{j}");
    assert!(words.contains("Not compared: 0 s of the old flight and 4 s of the new one"), "{words}");
}

#[test]
fn equal_flights_say_all_of_it_was_compared_and_flights_that_do_not_meet_compare_nothing() {
    let (code, words, _) = compare(&table(0, 8, 0., None), &table(0, 8, 0., None));
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("both flights cover 0 to 8 s"), "{words}");
    let (code, words, _) = compare(&table(0, 8, 0., None), &table(20, 28, 0., None));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("they do not overlap, so nothing was compared"), "{words}");
}
