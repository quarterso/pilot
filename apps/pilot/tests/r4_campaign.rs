//! Rows 32, 40, 41 and 136, a test campaign from its criteria to its report. The plan is MADE BY THIS TEST. By hand: 11.4 + 0.3 =
//! 11.7 m/s is inside 12 m/s with 0.3 left, 11.8 + 0.3 is not and 11.8 - 0.3 is not beyond it, 12.4 - 0.3 is beyond it.

mod round9_common;
use round9_common::*;
use serde_json::{json, Value};

const PLAN: &str = "Campaign: Survey plane B | show that it can be released
Article: M1 | model 1:4 | wing only
Article: P1 | prototype | motor A, 1.9 kg
Criterion: R1 | stall speed | <= 12 m/s | test | requirement 4.2
Criterion: R2 | flight time | >= 40 min | demonstration | requirement 4.5
Criterion: R3 | wing load factor | >= 4 g | analysis | requirement 5.1
Test: T3 | endurance | P1 | 1 | T2 | R2
Test: T1 | tunnel stall | M1 | 1 | - | -
Test: T2 | stall in flight | P1 | 2 | T1 | R1
Flight: W1 | T1 | 2026-12-01 | good | tunnel
Flight: F1 | T2 | 2026-12-05 | good | calm
Flight: F2 | T2 | 2026-12-06 | repeat | the log stopped
Flight: F3 | T2 | 2026-12-07 | good | calm
Flight: F4 | T3 | 2026-12-09 | good | 6 C
Measured: R1 | F1 | 11.4 m/s | 0.3 m/s
Measured: R1 | F3 | 11.1 m/s | 0.3 m/s
Measured: R2 | F4 | 2520 s | 30 s
Measured: R3 | stress report 7 | 4.6 g | 0.2 g
Recommendation: Release for flights below 30 m/s <with the note on icing>
";

fn ask(plan: &str) -> (Option<i32>, String, Value) {
    let text = format!("{plan}End: {}\n", plan.lines().count());
    run(&["campaign"], &[("p.txt", text.as_str())], &["p.txt", "--today", "2026-12-24"])
}

#[test]
fn row_32_a_campaign_has_its_order_its_progress_and_what_comes_next() {
    let (code, words, j) = ask(PLAN);
    assert_eq!(code, Some(0), "{words}");
    // T3 is written first and waits for T2, which waits for T1.
    assert_eq!((&j["order"], &j["next"]), (&json!(["T1", "T2", "T3"]), &json!([])));
    // Without the last flight of T2 and all after it, T2 is next.
    let early: String = PLAN.lines().filter(|l| !["Flight: F3", "Flight: F4", "Measured: R1 | F3", "Measured: R2"].iter().any(|x| l.starts_with(x))).map(|l| format!("{l}\n")).collect();
    let (code, words, j) = ask(&early);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["next"], json!(["T2"]));
    assert_eq!(check(&j, "T2: stall in flight")["detail"], "1 of 2 flight(s) with good data");
    // The endurance flight on a day before the stall tests were complete.
    let (code, words, j) = ask(&PLAN.replace("T3 | 2026-12-09", "T3 | 2026-12-06"));
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Flight F4")["detail"], "flown for T3 on 2026-12-06, before T2 was complete");
    for (from, to) in [("| 1 | - | -", "| 1 | T3 | -"), ("| 2 | T1 |", "| 2 | T9 |"), ("| T2 | R2", "| T2 | R9"), ("Flight: F3", "Flight: F1"), ("2026-12-09", "2026-12-25"), ("| M1 | 1", "| M9 | 1"), ("| P1 | 2 |", "| P1 | two |")] {
        assert_ne!(PLAN.replace(from, to), PLAN);
        assert_eq!(ask(&PLAN.replace(from, to)).0, Some(2), "{to}");
    }
}

#[test]
fn every_criterion_has_a_limit_a_method_and_a_value_with_its_uncertainty() {
    let (_, words, j) = ask(PLAN);
    let r1 = check(&j, "R1: stall speed <= 12 m/s");
    assert_eq!(r1["result"], "PASS", "{words}");
    close(&r1["margin"], 0.3, 1e-9);
    // 2520 s are 42 min, less half a minute: 1.5 min inside 40 min.
    close(&check(&j, "R2: flight time >= 40 min")["margin"], 1.5, 1e-9);
    for (value, code, result) in [("11.8 m/s", 5, "Not checked"), ("12.4 m/s", 3, "FAIL"), ("11.7 m/s", 0, "PASS")] {
        let (c, words, j) = ask(&PLAN.replace("11.4 m/s", value));
        assert_eq!((c, check(&j, "R1: stall speed <= 12 m/s")["result"].as_str()), (Some(code), Some(result)), "{value}: {words}");
    }
    // No limit, a word that is no method, a value in a different kind of unit, and no uncertainty.
    for (from, to) in [("<= 12 m/s", "low"), ("| analysis |", "| opinion |"), ("11.4 m/s", "11.4 kg"), ("11.4 m/s | 0.3 m/s", "11.4 m/s | -")] {
        assert_eq!(ask(&PLAN.replace(from, to)).0, Some(2), "{to}");
    }
    // A good flight whose value was left out is named.
    let (code, words, j) = ask(&PLAN.replace("Measured: R1 | F3 | 11.1 m/s | 0.3 m/s\n", ""));
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "R1: stall speed <= 12 m/s")["detail"].as_str().unwrap().contains("flight F3 has good data and no value"), "{words}");
    // A criterion that no test shows, and one without a value.
    let (code, words, j) = ask(&PLAN.replace("| T2 | R2", "| T2 | -").replace("Measured: R2 | F4 | 2520 s | 30 s\n", ""));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "R2: flight time >= 40 min")["detail"], "no Test shows it");
    assert_eq!(ask(&PLAN.replace("Measured: R3 | stress report 7 | 4.6 g | 0.2 g\n", "")).0, Some(5));
}

/// The criteria are held to the needs, and each has a method. By hand: 18 / 1.5 = 12 m/s, 32 x 1.25 = 40 min, 2 x 2 = 4 g. Room
/// for R1: 12 - 11 = 1 m/s, needed 0.3 + 2 x 0.1 = 0.5 m/s. Room for R2: 42 - 40 = 2 min, needed 0.5 + 2 x 0.5 = 1.5 min.
const METHODS: &str = "Need: R1 | 18 m/s | 1.5 | approach speed of the customer
Need: R2 | 32 min | 1.25 | the longest route
Need: R3 | 2 g | 2 | gust table
Expect: R1 | 11 m/s | 0.1 m/s | wind tunnel
Expect: R2 | 42 min | 0.5 min | battery calculation
Setup: T2 | 1.9 kg, wind under 2 m/s <measured>
Setup: T3 | full battery
Setup: T1 | tunnel at 20 degC
Step: T2 | climb to 100 m
Step: T2 | slow down by 0.5 m/s each second to the stall
Step: T3 | circle at 15 m/s
Step: T1 | raise the angle
Stop: T2 | bank over 60 degrees
Stop: T3 | battery at 20 %
Stop: T1 | the model shakes
Instrument: T2 | R1 | airspeed sensor 3 | 0.3 m/s | 2027-03-01
Instrument: T3 | R2 | clock of the autopilot | 30 s | 2027-03-01
Compute: T2 | R1 | the least airspeed before the nose drops
Compute: T3 | R2 | from takeoff to 20 %
Compute: - | R3 | stress report 7
";

#[test]
fn row_40_design_criteria_come_from_needs_and_each_has_a_test_method() {
    let ask = |from: &str, to: &str| {
        assert!(from.is_empty() || METHODS.contains(from), "{from}");
        // T1 shows nothing in this plan, so it is left out here.
        let text: String = format!("{PLAN}{}", if from.is_empty() { METHODS.to_string() } else { METHODS.replacen(from, to, 1) }).lines().filter(|l| !["Test: T1 ", "Flight: W1", "Setup: T1 ", "Step: T1 ", "Stop: T1 "].iter().any(|x| l.starts_with(x))).map(|l| format!("{l}\n")).collect::<String>().replace("| 2 | T1 |", "| 2 | - |");
        let whole = format!("{text}End: {}\n", text.lines().count());
        run(&["methods"], &[("p.txt", whole.as_str())], &["p.txt", "--today", "2026-12-24"])
    };
    let (code, words, j) = ask("", "");
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["checks"].as_array().unwrap().len(), 6, "a need and a method for each of three: {words}");
    let method = "R1: stall speed <= 12 m/s, method T2";
    assert!(check(&j, method)["detail"].as_str().unwrap().contains("room 1 m/s between what is expected and the limit, 0.5 m/s needed"), "{words}");
    // A limit that is weaker than its need, and an instrument that is not good enough: 1 - 2 x 0.1 = 0.8 m/s is.
    for (from, to, name, code) in [
        ("18 m/s | 1.5", "17.9 m/s | 1.5", "R1: stall speed <= 12 m/s, need", 3),
        ("32 min | 1.25", "32.1 min | 1.25", "R2: flight time >= 40 min, need", 3),
        ("| 0.3 m/s |", "| 0.9 m/s |", method, 3),
        ("| 0.3 m/s |", "| 0.8 m/s |", "", 0),
        ("| 0.1 m/s |", "| 0.6 m/s |", method, 3),
        ("R1 | 11 m/s", "R1 | 12.5 m/s", method, 3),
        ("sensor 3 | 0.3 m/s | 2027-03-01", "sensor 3 | 0.3 m/s | 2026-12-23", method, 3),
        ("Stop: T2 | bank over 60 degrees\n", "", method, 5),
        ("Compute: T2 | R1 | the least airspeed before the nose drops\n", "", method, 5),
        ("Setup: T2 | 1.9 kg, wind under 2 m/s <measured>\n", "", method, 5),
        ("Instrument: T2 | R1 | airspeed sensor 3 | 0.3 m/s | 2027-03-01\n", "", method, 5),
        ("Expect: R1 | 11 m/s | 0.1 m/s | wind tunnel\n", "", method, 5),
        ("Need: R3 | 2 g | 2 | gust table\n", "", "R3: wing load factor >= 4 g, need", 5),
        ("Compute: - | R3 | stress report 7\n", "", "R3: wing load factor >= 4 g, method", 5),
    ] {
        let (c, words, j) = ask(from, to);
        assert_eq!(c, Some(code), "{to}: {words}");
        for x in j["checks"].as_array().unwrap() {
            let want = if x["name"] != name { "PASS" } else if code == 3 { "FAIL" } else { "Not checked" };
            assert_eq!(x["result"], want, "{to}: {words}");
        }
    }
    assert!(ask("| 0.3 m/s |", "| 0.9 m/s |").1.contains("an instrument good to 0.8 m/s or better is needed"));
    for (from, to) in [("Need: R1", "Need: R9"), ("Step: T3", "Step: T9"), ("18 m/s | 1.5", "18 kg | 1.5"), ("18 m/s | 1.5", "18 m/s | 0.9"), ("T3 | R2 | clock", "T3 | R1 | clock"), ("2027-03-01", "soon"), ("Need: R2", "Need: R1"), ("| 0.3 m/s |", "| -0.3 m/s |")] {
        assert_eq!(ask(from, to).0, Some(2), "{to}");
    }
}

#[test]
fn the_test_methods_are_written_and_the_same_plan_runs_the_campaign() {
    let d = folder();
    let text = format!("{PLAN}{METHODS}");
    put(&d, &[("p.txt", &format!("{text}End: {}\n", text.lines().count()))]);
    let args = ["p.txt", "--today", "2026-12-24", "--out", "m.html"];
    // T1 shows no criterion, and that is said.
    let (code, words, j) = once(&d, &["methods"], &args);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "T1: tunnel stall")["result"], "Not checked");
    let page = std::fs::read_to_string(d.join("m.html")).unwrap();
    for part in ["wind under 2 m/s &lt;measured&gt;", "<li>climb to 100 m</li>\n<li>slow down", "<td>airspeed sensor 3</td><td>0.3 m/s</td>", "bank over 60 degrees", "stress report 7", "Approved by: ____"] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert_eq!(once(&d, &["methods"], &args).0, Some(2), "never over a file");
    assert_eq!(once(&d, &["campaign"], &args[..3]).0, Some(0));
}

#[test]
fn row_41_a_result_of_a_model_counts_only_with_its_scaling() {
    let model = PLAN.replace("| 1 | - | -", "| 1 | - | R1").replace("Measured: R1 | F1 ", "Measured: R1 | W1 | 11.4 m/s | 0.3 m/s\nMeasured: R1 | F1 ");
    let (code, words, j) = ask(&model);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "R1: stall speed <= 12 m/s")["detail"].as_str().unwrap().contains("no Scaling line"), "{words}");
    assert_eq!(ask(&format!("{model}Scaling: M1 | speeds times 2, the Froude number is the same\n")).0, Some(0));
    assert_eq!(ask(&PLAN.replace("model 1:4", "model")).0, Some(2));
    // A value of a flight whose data cannot be used does not count.
    assert_eq!(ask(&PLAN.replace("Measured: R1 | F1 ", "Measured: R1 | F2 ")).0, Some(5));
}

#[test]
fn row_136_the_report_has_results_uncertainty_and_recommendation() {
    let d = folder();
    put(&d, &[("p.txt", &format!("{PLAN}End: {}\n", PLAN.lines().count()))]);
    let ask = |out: &str| once(&d, &["campaign"], &["p.txt", "--today", "2026-12-24", "--out", out]);
    let (code, words, _) = ask("r.html");
    assert_eq!(code, Some(0), "{words}");
    let page = std::fs::read_to_string(d.join("r.html")).unwrap();
    for part in ["<b>PASS</b>", "Release for flights below 30 m/s &lt;with the note on icing&gt;", "<td>11.4 +/- 0.3 m/s</td><td>0.3 m/s</td>", "<td>42 +/- 0.5 min</td><td>1.5 min</td>", "stress report 7", "the log stopped", "Approved by: ____"] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert_eq!(ask("r.html").0, Some(2), "never over a file");
    // No recommendation: no report.
    let without: String = PLAN.lines().filter(|l| !l.starts_with("Recommendation")).map(|l| format!("{l}\n")).collect();
    put(&d, &[("p.txt", &format!("{without}End: {}\n", without.lines().count()))]);
    assert_eq!(ask("s.html").0, Some(2));
    assert!(!d.join("s.html").exists());
}

/// A second value of 13 m/s under a name that is not there was dropped, and the campaign was a PASS.
#[test]
fn a_value_for_a_criterion_that_is_not_there_is_refused() {
    for (line, why) in [("Measured: R01 | F3 | 13 m/s | 0.1 m/s\n", "no Criterion R01"), ("Scaling: M2 | speed with the root of the scale\n", "no Article M2")] {
        let (code, words, _) = ask(&format!("{PLAN}{line}"));
        assert!(code == Some(2) && words.contains(why), "{words}");
    }
}
