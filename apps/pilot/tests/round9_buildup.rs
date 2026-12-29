//! Round 9, row 39: `pilot buildup`. The steps are made up. Worked by hand (and the trend a second way, python3):
//! Quantity vibration, limit <= 30 m/s2; steps at 20, 30, 40, 50 m/s; flown: 8 and 12 m/s2. Margins 22 and 18. The next step is the third.
//!   The trend carries the measured values straight on: 12 + (12 - 8) / (30 - 20) x (40 - 30) = 16 m/s2 at 40 m/s, a margin of 14 (an estimate).
//! Flown 15 and 25 against 30: 25 + 10 = 35 at the third step, a margin of -5: the build-up is stopped. Flown 10 and 20: 30, a margin of 0: clear.
//! Falling: 12 then 8: 4, a margin of 26. A minimum, limit >= 3 m/s2, flown 10 and 6: 6 - 4 = 2, a margin of -1: stopped.
//! A step with its own limit, 15 m/s2 at the third step, flown 8 and 12: the estimate of 16 is a margin of -1: stopped.
//! The unit of the limit is N and a step is measured in kgf: 1 kgf is 9.80665 N, a margin of 20.19335 N.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["buildup"];

fn steps(extra: &[(&str, &str)], limit: &str) -> String {
    let mut s = format!("# made up\nQuantity: vibration | limit {limit}\n");
    let mut n = 0;
    for (at, measured) in extra {
        n += 1;
        s += &format!("Step: {n} | at {at}{}\n", if measured.is_empty() { String::new() } else { format!(" | measured {measured}") });
    }
    s + &format!("End: {n}\n")
}

fn go(text: &str) -> (Option<i32>, String, serde_json::Value) {
    run(CMD, &[("s.txt", text)], &["s.txt"])
}

fn clear<'a>(j: &'a serde_json::Value) -> &'a serde_json::Value {
    j["checks"].as_array().unwrap().last().unwrap()
}

#[test]
fn margins_and_the_estimate_to_the_next_step_by_hand() {
    let (code, words, j) = go(&steps(&[("20 m/s", "8 m/s2"), ("30 m/s", "12 m/s2"), ("40 m/s", ""), ("50 m/s", "")], "<= 30 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Step 1")["margin"], 22., 1e-9);
    close(&check(&j, "Step 2")["margin"], 18., 1e-9);
    assert_eq!(clear(&j)["name"], "Clear to proceed to step 3");
    assert_eq!(clear(&j)["result"], "PASS");
    close(&j["estimate_at_next"], 14., 1e-9);
    assert_eq!(j["next"], "3");
    assert!(words.contains("ESTIMATE ONLY") && words.contains("never makes a step clear"), "{words}");
    assert!(words.contains("4 less margin than the step before (1)"), "{words}");
}

#[test]
fn a_rising_trend_that_would_pass_the_limit_stops_it_and_one_that_just_reaches_it_does_not() {
    let rows = |a: &str, b: &str| steps(&[("20 m/s", a), ("30 m/s", b), ("40 m/s", "")], "<= 30 m/s2");
    let (code, words, j) = go(&rows("15 m/s2", "25 m/s2"));
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(clear(&j)["result"], "FAIL");
    assert!(clear(&j)["detail"].as_str().unwrap().contains("would pass the limit at step 3"), "{words}");
    close(&j["estimate_at_next"], -5., 1e-9);
    let (code, words, j) = go(&rows("10 m/s2", "20 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    close(&j["estimate_at_next"], 0., 1e-9);
    let (code, words, j) = go(&rows("12 m/s2", "8 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    close(&j["estimate_at_next"], 26., 1e-9);
    // A minimum: the trend goes down to the limit and below.
    let (code, words, j) = go(&steps(&[("20 m/s", "10 m/s2"), ("30 m/s", "6 m/s2"), ("40 m/s", "")], ">= 3 m/s2"));
    assert_eq!(code, Some(3), "{words}");
    close(&j["estimate_at_next"], -1., 1e-9);
    // A step that has its own limit: the estimate is held to it.
    let own = "# made up\nQuantity: vibration | limit <= 30 m/s2\nStep: 1 | at 20 m/s | measured 8 m/s2\nStep: 2 | at 30 m/s | measured 12 m/s2\nStep: 3 | at 40 m/s | limit <= 15 m/s2\nEnd: 3\n";
    let (code, words, j) = go(own);
    assert_eq!(code, Some(3), "{words}");
    close(&j["estimate_at_next"], -1., 1e-9);
}

#[test]
fn a_step_at_its_limit_holds_and_a_hair_past_it_does_not() {
    let rows = |m: &str| steps(&[("20 m/s", "8 m/s2"), ("30 m/s", m), ("40 m/s", "")], "<= 30 m/s2");
    let (code, words, j) = go(&rows("30 m/s2"));
    assert_eq!(check(&j, "Step 2")["result"], "PASS", "{words}");
    close(&check(&j, "Step 2")["margin"], 0., 1e-9);
    // The estimate (52 at step 3) stops it, but the step itself holds.
    assert_eq!(code, Some(3), "{words}");
    let (code, words, j) = go(&rows("30.0001 m/s2"));
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Step 2")["result"], "FAIL");
    assert!(clear(&j)["detail"].as_str().unwrap().contains("step 2 does not hold"), "{words}");
}

#[test]
fn nothing_flown_one_flown_all_flown_and_steps_flown_out_of_order() {
    let (code, words, j) = go(&steps(&[("20 m/s", ""), ("30 m/s", "")], "<= 30 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(clear(&j)["name"], "Clear to proceed to step 1");
    assert!(words.contains("none is before it"), "{words}");
    let (code, words, j) = go(&steps(&[("20 m/s", "8 m/s2"), ("30 m/s", ""), ("40 m/s", "")], "<= 30 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    assert!(clear(&j)["detail"].as_str().unwrap().contains("no trend"), "{words}");
    assert!(j["estimate_at_next"].is_null(), "{words}");
    let (code, words, j) = go(&steps(&[("20 m/s", "8 m/s2"), ("30 m/s", "12 m/s2")], "<= 30 m/s2"));
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(clear(&j)["name"], "Build-up complete");
    let (code, words, j) = go(&steps(&[("20 m/s", "8 m/s2"), ("30 m/s", ""), ("40 m/s", "9 m/s2")], "<= 30 m/s2"));
    assert_eq!(code, Some(3), "{words}");
    assert!(clear(&j)["detail"].as_str().unwrap().contains("step 3 was flown while step 2 was not"), "{words}");
}

#[test]
fn units_of_one_kind_are_changed_and_places_may_fall() {
    let (code, words, j) = go(&steps(&[("100 km/h", "1 kgf"), ("90 km/h", "2 N"), ("80 km/h", "")], "<= 30 N"));
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Step 1")["margin"], 20.19335, 1e-9);
    assert_eq!(check(&j, "Step 1")["unit"], "N");
    close(&check(&j, "Step 2")["margin"], 28., 1e-9);
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = steps(&[("20 m/s", "8 m/s2"), ("30 m/s", "12 m/s2"), ("40 m/s", "")], "<= 30 m/s2");
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("an empty file", String::new(), vec!["s.txt"]),
        ("no End line (it may be cut)", ok.replace("End: 3\n", ""), vec!["s.txt"]),
        ("an End that counts more steps", ok.replace("End: 3", "End: 4"), vec!["s.txt"]),
        ("a cut file: the last step lost", ok.replace("Step: 3 | at 40 m/s\n", ""), vec!["s.txt"]),
        ("something after End", ok.clone() + "Step: 4 | at 50 m/s\n", vec!["s.txt"]),
        ("no Quantity line", ok.replace("Quantity: vibration | limit <= 30 m/s2\n", ""), vec!["s.txt"]),
        ("a step before the Quantity", ok.replace("Quantity: vibration | limit <= 30 m/s2\nStep: 1", "Step: 1").replace("Step: 2", "Quantity: v | limit <= 30 m/s2\nStep: 2"), vec!["s.txt"]),
        ("one step only", "Quantity: v | limit <= 30 m/s2\nStep: 1 | at 20 m/s\nEnd: 1\n".to_string(), vec!["s.txt"]),
        ("two steps at the same place", ok.replace("at 30 m/s", "at 20 m/s"), vec!["s.txt"]),
        ("places that go up and down", ok.replace("at 40 m/s", "at 25 m/s"), vec!["s.txt"]),
        ("a place in another kind of unit", ok.replace("at 40 m/s", "at 40 m"), vec!["s.txt"]),
        ("a measured value of another kind than the limit", ok.replace("8 m/s2", "8 V"), vec!["s.txt"]),
        ("a limit with no sign", ok.replace("limit <= 30 m/s2", "limit 30 m/s2"), vec!["s.txt"]),
        ("a limit with no unit", ok.replace("<= 30 m/s2", "<= 30"), vec!["s.txt"]),
        ("a step with no place", ok.replace("Step: 3 | at 40 m/s", "Step: 3"), vec!["s.txt"]),
        ("a step name written twice", ok.replace("Step: 3", "Step: 2"), vec!["s.txt"]),
        ("a number that is nan", ok.replace("8 m/s2", "nan m/s2"), vec!["s.txt"]),
        ("a decimal comma", ok.replace("8 m/s2", "8,5 m/s2"), vec!["s.txt"]),
        ("measured written twice", ok.replace("measured 8 m/s2", "measured 8 m/s2 | measured 9 m/s2"), vec!["s.txt"]),
        ("a word that is not known in a step", ok.replace("| measured 8 m/s2", "| nearly 8 m/s2"), vec!["s.txt"]),
        ("a line that is not known", ok.replace("End: 3", "Stop: 3\nEnd: 3"), vec!["s.txt"]),
        ("the quantity twice", ok.replace("Step: 1", "Quantity: w | limit <= 1 m/s2\nStep: 1"), vec!["s.txt"]),
        ("an unknown flag", ok.clone(), vec!["s.txt", "--wrong"]),
        ("a file that is not there", ok.clone(), vec!["gone.txt"]),
        ("two files", ok.clone(), vec!["s.txt", "s.txt"]),
    ];
    refused(CMD, "s.txt", cases);
}
