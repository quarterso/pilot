//! Row 38, the plan of the failsafe tests. The settings and their description are MADE BY THIS TEST in the shape of PX4's
//! parameters.json. The plan is then used on the example flight of Pilot, whose battery warning comes at 61 s and whose mode
//! turns to Return at 64.5 s, 3.5 s later (sample.rs).

mod round9_common;
use pilot::failsafe;
use round9_common::*;

const META: &str = r#"{"parameters": [
{"name": "NAV_RCL_ACT", "values": [{"description": "Hold mode", "value": 1}, {"description": "Return mode", "value": 2}]},
{"name": "COM_LOW_BAT_ACT", "values": [{"description": "Warning", "value": 0}, {"description": "Return mode", "value": 2}]},
{"name": "GF_ACTION", "values": [{"description": "None", "value": 0}, {"description": "Hold mode", "value": 2}]},
{"name": "RTL_RETURN_ALT", "units": "m", "min": 0}
]}"#;

const PLAN: &str = "Highest: 40 m
Stop: switch to Position and land by hand
Case: link loss | NAV_RCL_ACT | Return mode | radio lost | Return | 3 s | 30 m | turn the transmitter off
Case: return to home | RTL_RETURN_ALT | <= 40 | any failsafe | Return | 3 s | 20 m | press the return switch
Case: low battery | COM_LOW_BAT_ACT | Return mode | battery warning | Return or Land | 5 s | 20 m | raise the warning level
Leave: geofence | the fence is off at this site
";

fn settings(rcl: u32, alt: u32) -> String {
    format!("1\t1\tNAV_RCL_ACT\t{rcl}\t6\n1\t1\tCOM_LOW_BAT_ACT\t2\t6\n1\t1\tGF_ACTION\t0\t6\n1\t1\tRTL_RETURN_ALT\t{alt}\t9\n")
}

fn ask(d: &std::path::Path, plan: &str, set: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    put(d, &[("m.json", META), ("v.params", set), ("p.txt", format!("{plan}End: {}\n", plan.lines().count()).as_str())]);
    once(d, &["failsafeplan"], &[&["p.txt", "v.params", "--meta", "m.json"], more].concat())
}

#[test]
fn row_38_the_failsafe_tests_are_planned_and_the_log_is_checked_with_the_plan() {
    let d = folder();
    let (code, words, _) = ask(&d, PLAN, &settings(2, 30), &["--out", "failsafe.txt"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("at 30 m, turn the transmitter off. Expected: Return within 3 s") && words.contains("Not tested: geofence"), "{words}");
    let text = std::fs::read_to_string(d.join("failsafe.txt")).unwrap();
    let spec = failsafe::read(&text).unwrap();
    assert_eq!(spec.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Test 1 link loss", "Test 2 return to home", "Test 3 low battery"]);
    assert_eq!((spec.rules[2].modes.clone(), spec.rules[2].within), (vec!["Return".to_string(), "Land".to_string()], 5.));
    let log = pilot::log::read_bytes(&pilot::sample::flight(6.5, 18., true), None).unwrap();
    let seen = failsafe::run(&pilot::flight::Flight::new(log));
    let (seconds, _, answer) = failsafe::judge(&spec.rules[2], &seen);
    assert_eq!(answer, quarter_report::Answer::Held);
    assert!((seconds.unwrap() - 3.5).abs() < 0.01, "{seconds:?}");
    // Nobody turned the transmitter off in that flight, so the first test is not passed by it.
    assert!(matches!(failsafe::judge(&spec.rules[0], &seen).2, quarter_report::Answer::NotChecked(_)));
    assert_eq!(ask(&d, PLAN, &settings(2, 30), &["--out", "failsafe.txt"]).0, Some(2), "never over a file");
}

#[test]
fn a_plan_that_does_not_fit_the_vehicle_is_not_handed_on() {
    let d = folder();
    // The vehicle would hold and not return, and the height for the return is above what the test expects.
    let (code, words, j) = ask(&d, PLAN, &settings(1, 30), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Test 1 link loss")["detail"], "NAV_RCL_ACT is 1 (Hold mode), and the test expects Return mode");
    assert_eq!(ask(&d, PLAN, &settings(2, 60), &[]).0, Some(3));
    // A kind without a word, a test above the highest height, a setting that is not there, and a file that may be cut.
    let (code, words, j) = ask(&d, &PLAN.replace("Leave: geofence | the fence is off at this site\n", ""), &settings(2, 30), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Test of geofence")["result"], "FAIL");
    assert_eq!(ask(&d, &PLAN.replace("| 30 m |", "| 41 m |"), &settings(2, 30), &[]).0, Some(3));
    assert_eq!(ask(&d, PLAN, &settings(2, 30).replace("NAV_RCL_ACT", "NAV_DLL_ACT"), &[]).0, Some(5));
    assert_eq!(ask(&d, PLAN, settings(2, 30).trim_end(), &[]).0, Some(5));
    // A value that the description does not have is as asked for, and nobody knows what it does.
    assert_eq!(ask(&d, &PLAN.replace("| Return mode | radio", "| = 7 | radio"), &settings(7, 30), &[]).0, Some(5));
    for (from, to) in [("| radio lost", "| battery warning"), ("| battery warning", "| radio lost"), ("radio lost", "radio gone"), ("| 3 s | 30 m", "| 3 | 30 m"), ("link loss", "engine loss"), ("NAV_RCL_ACT", "NAV_NOT_KNOWN"), ("| Return mode | radio", "| Fly on | radio"), ("Highest: 40 m\n", ""), ("Stop: switch to Position and land by hand\n", ""), ("Leave: geofence", "Leave: low battery")] {
        assert_eq!(ask(&d, &PLAN.replace(from, to), &settings(2, 30), &[]).0, Some(2), "{to}");
    }
    for (plan, set) in [(PLAN.to_string(), settings(1, 30)), (PLAN.replace("| 30 m |", "| 41 m |"), settings(2, 30))] {
        assert_eq!(ask(&d, &plan, &set, &["--out", "no.txt"]).0, Some(2));
        assert!(!d.join("no.txt").exists());
    }
}
