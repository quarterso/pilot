//! Row 142, a performance problem from field data. The logs are made here: 60 s, a climb rate that is the same all the time, a
//! voltage and a temperature. The bad flights climb slower and have less voltage; the temperature is mixed.

mod round9_common;
use round9_common::*;

fn log(climb: f64, volt: f64, warm: f64) -> String {
    (0..=600).fold("time,climb,volt,warm\n".to_string(), |s, i| s + &format!("{:.1},{},{},{}\n", f64::from(i) / 10., climb + 0.1 * f64::from(i % 2), volt, warm))
}

const PROBLEM: &str = "Problem: it climbs slower than in spring
Good: g1.csv
Good: g2.csv
Bad: b1.csv
Bad: b2.csv
Measure: climb | mean | lower
Factor: volt | mean
Factor: warm | max
Cause: tired battery | volt mean | falls | fly a new pack
Cause: hot motors | warm max | rises | measure the motors after landing
Span: 10 s to 50 s
After: a1.csv
";

fn ask(from: &str, to: &str, change: &[(&str, String)]) -> (Option<i32>, String, serde_json::Value) {
    assert!(PROBLEM.contains(from), "{from}");
    let p = PROBLEM.replacen(from, to, 1);
    let p = format!("{p}End: {}\n", p.lines().count());
    let d = folder();
    for (name, text) in [("g1.csv", log(5., 15.8, 40.)), ("g2.csv", log(5.2, 15.9, 55.)), ("b1.csv", log(3.9, 14.6, 41.)), ("b2.csv", log(4.1, 14.9, 52.)), ("a1.csv", log(5.1, 15.7, 45.))] {
        let text = change.iter().find(|c| c.0 == name).map_or(text, |c| c.1.clone());
        put(&d, &[(name, &text)]);
    }
    put(&d, &[("p.txt", &p)]);
    once(&d, &["diagnose"], &["p.txt"])
}

#[test]
fn row_142_a_performance_problem_is_followed_to_its_cause_and_its_repair() {
    let (code, words, j) = ask("", "", &[]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["fits"], serde_json::json!(["tired battery"]));
    // The climb rate goes between 5 and 5.1: the mean of 401 samples from 10 to 50 s is 5 + 0.1 x 200 / 401.
    close(&j["measure"]["good"][0], 5. + 0.1 * 200. / 401., 1e-9);
    assert_eq!((j["factors"][0]["way"].as_i64(), j["factors"][1]["way"].as_i64()), (Some(-1), Some(0)));
    // After the repair it still climbs slowly.
    let (code, words, j) = ask("", "", &[("a1.csv", log(4.9, 15.7, 45.))]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "3. The repair worked")["result"], "FAIL");
    // Without a flight after the repair the answer is the test that comes next.
    let (code, words, j) = ask("After: a1.csv\n", "", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "3. The repair worked")["detail"].as_str().unwrap().contains("Next: fly a new pack"), "{words}");
}

#[test]
fn a_lead_that_is_not_clear_is_not_a_diagnosis() {
    let result = |j: &serde_json::Value, name: &str| check(j, name)["result"].as_str().unwrap().to_string();
    // Two causes fit.
    let (code, words, j) = ask("", "", &[("b1.csv", log(3.9, 14.6, 70.)), ("b2.csv", log(4.1, 14.9, 71.))]);
    assert_eq!((code, result(&j, "2. One cause fits").as_str()), (Some(5), "Not checked"), "{words}");
    assert!(words.contains("one change at a time"), "{words}");
    // None fits.
    assert_eq!(result(&ask("| falls |", "| rises |", &[]).2, "2. One cause fits"), "Not checked");
    // A bad flight that climbs well: the measure does not show the problem.
    let (code, words, j) = ask("", "", &[("b1.csv", log(5.1, 14.6, 41.))]);
    assert_eq!((code, result(&j, "1. The problem is in the logs").as_str()), (Some(5), "Not checked"), "{words}");
    // One bad flight only.
    assert_eq!(ask("Bad: b2.csv\n", "", &[]).0, Some(5));
    // A log with a hole in the span.
    let hole: String = log(5., 15.8, 40.).lines().enumerate().filter(|(i, _)| !(250..300).contains(i)).map(|(_, l)| format!("{l}\n")).collect();
    assert_eq!(ask("", "", &[("g1.csv", hole)]).0, Some(5));
    for (from, to) in [("| lower", "| slower"), ("| mean | lower", "| median | lower"), ("volt mean", "amps mean"), ("Factor: volt", "Factor: volts"), ("Span: 10 s to 50 s", "Span: 10 s to 70 s"), ("Span: 10 s to 50 s", "Span: 50 s to 10 s"), ("Bad: b2.csv", "Bad: b1.csv"), ("Good: g2.csv", "Good: gone.csv"), ("Problem: it climbs slower than in spring\n", "")] {
        assert_eq!(ask(from, to, &[]).0, Some(2), "{to}");
    }
}
