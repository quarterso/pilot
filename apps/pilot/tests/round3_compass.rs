//! Round 3, row 15: the compass against the throttle, on the command line, from a file to the words and the exit code.
//! RULE under test: a normal flight log can never give PASS for the compass. It can say that the field moves with the throttle
//! (FAIL when over the limit, with the number), or it is Not checked.
//! The log is examples/sensors/quad-climb.csv, which Pilot made up (its own comments say so: not a real drone). Its two
//! compasses change by about 21 % and 41 % at 97 % throttle (the file's own comment lines; the library test
//! `the_example_gives_what_its_file_says` gives 21.25 and 40.85). The heading of that log leans on the compass.

use std::path::PathBuf;
use std::process::Command;

fn example() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/sensors/quad-climb.csv")
}

fn run(csv: &str, limits: &str) -> (Option<i32>, serde_json::Value, String) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round3-compass-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("quad.sensors.txt"), limits).unwrap();
    let f = d.join("quad.csv");
    std::fs::write(&f, csv).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("sensors").arg(&f).args(extra).output().unwrap();
    let j = ask(&["--json"]);
    let w = ask(&[]);
    (j.status.code(), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null), String::from_utf8_lossy(&w.stdout).into_owned())
}

fn results(j: &serde_json::Value) -> Vec<(String, f64)> {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().filter(|c| c["check"].as_str().is_some_and(|w| w.to_lowercase().contains("compass"))).map(|c| (c["result"].as_str().unwrap().to_string(), c["value"].as_f64().unwrap_or(f64::NAN))).collect()
}

#[test]
fn a_compass_under_its_limit_is_not_checked_and_never_pass_and_over_it_fails_with_its_number() {
    let csv = std::fs::read_to_string(example()).unwrap();
    // 30 %: the first compass (21 %) is under it, the second (41 %) over it.
    let (code, j, words) = run(&csv, "Span: 0 s to 98 s\nCompass change at full throttle <= 30 %\n");
    let r = results(&j);
    assert_eq!(r.len(), 2, "{j}");
    assert_eq!(r[0].0, "Not checked", "{words}");
    assert!((r[0].1 - 21.25).abs() < 1.0, "{r:?}");
    assert_eq!(r[1].0, "FAIL", "{words}");
    assert!((r[1].1 - 40.85).abs() < 1.0, "{r:?}");
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("FAIL") && words.contains("Not checked"), "{words}");
    // 1000 %: nothing can be over it. Both are under, so neither can FAIL, and neither may PASS: the log cannot rule out
    // hidden interference. The exit is 5, not 0.
    let (code, j, words) = run(&csv, "Span: 0 s to 98 s\nCompass change at full throttle <= 1000 %\n");
    assert!(results(&j).iter().all(|r| r.0 == "Not checked"), "{words}");
    assert_eq!(code, Some(5), "{words}");
    assert!(!words.contains("PASS"), "{words}");
    // 10 %: both over it.
    let (code, j, _) = run(&csv, "Span: 0 s to 98 s\nCompass change at full throttle <= 10 %\n");
    assert!(results(&j).iter().all(|r| r.0 == "FAIL"), "{j}");
    assert_eq!(code, Some(3));
}

/// Up to 55 s the throttle was 0.57 at most: full throttle was never flown. Any number is a line carried on, and says so. It never
/// passes, with any limit; the log says Not checked.
#[test]
fn a_flight_that_never_had_full_throttle_gives_an_extrapolated_number_that_never_passes() {
    let csv = std::fs::read_to_string(example()).unwrap();
    let (code, j, words) = run(&csv, "Span: 0 s to 55 s\nCompass change at full throttle <= 1000 %\n");
    assert!(results(&j).iter().all(|r| r.0 == "Not checked"), "{words}");
    assert_eq!(code, Some(5), "{words}");
    let s = &j["sensors"][0];
    assert!(s["measured_percent"].is_null(), "{s}");
    // The number is called extrapolated, with the throttle it came from.
    assert!(words.contains("extrapolated from 0 to 57 % throttle") || words.contains("extrapolated from"), "{words}");
}

/// A log with no throttle column at all: nothing to hold the compass against.
#[test]
fn a_log_without_throttle_is_not_checked() {
    let csv: String = std::fs::read_to_string(example()).unwrap().lines().map(|l| {
        let c: Vec<&str> = l.split(',').collect();
        [&c[..1], &c[2..]].concat().join(",") + "\n"
    }).collect();
    let (code, j, words) = run(&csv, "Span: 0 s to 98 s\nCompass change at full throttle <= 30 %\n");
    assert!(results(&j).iter().all(|r| r.0 == "Not checked"), "{words}");
    assert_eq!(code, Some(5), "{words}");
}
