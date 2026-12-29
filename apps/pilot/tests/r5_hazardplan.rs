//! Row 36, the plan of hazardous tests. The aircraft and its speeds are made up. By hand: 150 m - 1.5 x 40 m = 90 m above a
//! floor of 60 m; 1.2 x 34 m/s = 40.8 m/s below a flutter speed of 42 m/s.

mod round9_common;
use round9_common::*;

const PLAN: &str = "Aircraft: Test plane
Stall speed: 10 m/s | flight test 12
Never exceed: 35 m/s | design
Flutter speed: 42 m/s | analysis of 3 December
Flutter factor: 1.2
Height factor: 1.5
Role: pilot | Kim
Role: safety | Lee
Done: ground vibration test | report 7
Test: S1 | stall | entry 150 m | floor 60 m | loss 40 m
Largest step: S1 | 2 m/s
Step: S1 | 14 m/s | hold for 10 s
Step: S1 | 12 m/s | hold for 10 s
Step: S1 | 10 m/s | until the nose falls
Abort: S1 | bank above 30 deg | recover
Recovery: S1 | elevator forward, then power
Escape: S1 | parachute
Test: SP1 | spin | entry 300 m | floor 100 m | loss 100 m
Largest step: SP1 | 0.5 turns
Step: SP1 | 0.5 turns | left
Step: SP1 | 1 turns | left
Step: SP1 | 1.5 turns | left
After: SP1 | S1
Abort: SP1 | below 200 m | recover
Recovery: SP1 | power off, rudder against the spin, elevator forward
Escape: SP1 | parachute at 150 m
Test: D1 | dive | entry 300 m | floor 100 m | loss 100 m
Largest step: D1 | 5 m/s
Step: D1 | 25 m/s | hold for 3 s
Step: D1 | 30 m/s | hold for 3 s
Step: D1 | 35 m/s | hold for 3 s
Abort: D1 | any flutter | power off, pull gently
Recovery: D1 | pull gently
Escape: D1 | parachute
Test: F1 | flutter | entry 300 m | floor 100 m | loss 100 m
Largest step: F1 | 2 m/s
Step: F1 | 30 m/s | tap the stick
Step: F1 | 32 m/s | tap the stick
Step: F1 | 34 m/s | tap the stick
After: F1 | D1
Abort: F1 | a motion that does not die in 3 swings | power off
Recovery: F1 | power off, pull gently
Escape: F1 | parachute
";

fn file(s: &str) -> String {
    format!("{s}End: {}\n", s.lines().count())
}

#[test]
fn row_36_hazardous_tests_are_planned_in_steps_with_a_way_out() {
    let d = folder();
    put(&d, &[("p.txt", &file(PLAN))]);
    let (code, words, j) = once(&d, &["hazardplan"], &["p.txt", "--out", "page.txt"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "S1 stall: height")["value"], 90., 1e-9);
    close(&check(&j, "F1 flutter: flutter speed")["value"], 40.8, 1e-9);
    let page = std::fs::read_to_string(d.join("page.txt")).unwrap();
    for x in ["S1  STALL", "SP1  SPIN", "D1  DIVE", "F1  FLUTTER", "Only after S1", "STOP when below 200 m", "If that does not work: parachute at 150 m", "[ ] 3. 34 m/s: tap the stick", "Approved by"] {
        assert!(page.contains(x), "{x}: {page}");
    }
    // One thing wrong at a time: that check FAILS, and no page is written.
    for (from, to, name) in [
        ("entry 150 m", "entry 110 m", "S1 stall: height"),
        ("Step: S1 | 14 m/s", "Step: S1 | 15 m/s", "S1 stall: steps"),
        ("Step: S1 | 10 m/s", "Step: S1 | 13 m/s", "S1 stall: steps"),
        ("Step: S1 | 12 m/s | hold for 10 s\n", "", "S1 stall: steps"),
        ("Stall speed: 10 m/s", "Stall speed: 12 m/s", "S1 stall: range"),
        ("Step: S1 | 10 m/s", "Step: S1 | 11 m/s", "S1 stall: range"),
        ("Never exceed: 35 m/s", "Never exceed: 34 m/s", "D1 dive: range"),
        ("Flutter speed: 42 m/s", "Flutter speed: 40 m/s", "F1 flutter: flutter speed"),
        ("Done: ground vibration test | report 7\n", "", "F1 flutter: ground vibration test"),
        ("Escape: SP1 | parachute at 150 m\n", "", "SP1 spin: way out"),
        ("Recovery: D1 | pull gently\n", "", "D1 dive: recovery"),
        ("Abort: S1 | bank above 30 deg | recover\n", "", "S1 stall: call to stop"),
        ("Role: safety | Lee", "Role: safety | kim", "Roles"),
        ("After: SP1 | S1", "After: SP1 | F1", "SP1 spin: order"),
        ("Test: S1 | stall", "Test: S1 | dive", "SP1 spin: stall test before"),
    ] {
        assert!(PLAN.contains(from), "{from}");
        put(&d, &[("q.txt", &file(&PLAN.replacen(from, to, 1)))]);
        let (code, words, j) = once(&d, &["hazardplan"], &["q.txt"]);
        assert_eq!(code, Some(3), "{name}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL", "{words}");
        assert_eq!(once(&d, &["hazardplan"], &["q.txt", "--out", "no.txt"]).0, Some(2));
        assert!(!d.join("no.txt").exists());
    }
}

#[test]
fn a_hazard_plan_without_its_speeds_is_not_checked() {
    for (line, name) in [("Stall speed: 10 m/s | flight test 12\n", "S1 stall: range"), ("Flutter speed: 42 m/s | analysis of 3 December\n", "F1 flutter: flutter speed"), ("Height factor: 1.5\n", "S1 stall: height"), ("Largest step: D1 | 5 m/s\n", "D1 dive: steps")] {
        let (code, words, j) = run(&["hazardplan"], &[("p.txt", &file(&PLAN.replacen(line, "", 1)))], &["p.txt"]);
        assert_eq!(code, Some(5), "{name}: {words}");
        assert_eq!(check(&j, name)["result"], "Not checked");
    }
    for (from, to) in [("| stall |", "| loop |"), ("0.5 turns | left", "0.5 m/s | left"), ("Step: D1 | 25 m/s", "Step: D9 | 25 m/s"), ("floor 60 m", "60 m"), ("Height factor: 1.5", "Height factor: 0.5"), ("After: SP1 | S1", "After: SP1 | S7"), ("35 m/s | design", "35 | design")] {
        assert!(PLAN.contains(from), "{from}");
        assert_eq!(run(&["hazardplan"], &[("p.txt", &file(&PLAN.replacen(from, to, 1)))], &["p.txt"]).0, Some(2), "{to}");
    }
}

/// A dive to 35 m/s with a flutter speed of 30 m/s in the same plan kept "your limits", because only the flutter test was held
/// to it.
#[test]
fn a_dive_beyond_the_flutter_speed_is_no_pass() {
    let cut = PLAN.find("Test: F1").unwrap();
    for (speed, code) in [("42 m/s", 0), ("30 m/s", 3)] {
        let plan = PLAN[..cut].replace("Flutter speed: 42 m/s", &format!("Flutter speed: {speed}"));
        let (is, words, j) = run(&["hazardplan"], &[("p.txt", &format!("{plan}End: {}\n", plan.lines().count()))], &["p.txt"]);
        assert_eq!(is, Some(code), "{words}");
        assert_eq!(check(&j, "D1 dive: flutter speed")["result"], if code == 0 { "PASS" } else { "FAIL" });
    }
}

/// The same dive to 35 m/s and no Flutter factor line: a flutter speed of 36 m/s was held to a factor of 1 that nobody chose.
/// 30 m/s is below the dive with any factor.
#[test]
fn a_dive_without_a_flutter_factor_is_not_checked() {
    let cut = PLAN.find("Test: F1").unwrap();
    for (speed, code, word) in [("36 m/s", 5, "Not checked"), ("30 m/s", 3, "FAIL")] {
        let plan = PLAN[..cut].replace("Flutter speed: 42 m/s", &format!("Flutter speed: {speed}")).replace("Flutter factor: 1.2\n", "");
        let (is, words, j) = run(&["hazardplan"], &[("p.txt", &file(&plan))], &["p.txt"]);
        assert_eq!(is, Some(code), "{words}");
        assert_eq!(check(&j, "D1 dive: flutter speed")["result"], word, "{words}");
    }
}

/// Kim is the first pilot and Lee the second, and Lee is the safety person: only the first line was compared.
#[test]
fn a_second_pilot_cannot_be_the_safety_person() {
    let two = |name: &str| PLAN.replace("Role: pilot | Kim\n", &format!("Role: pilot | Kim\nRole: pilot | {name}\n"));
    let (code, words, j) = run(&["hazardplan"], &[("p.txt", &file(&two("Lee")))], &["p.txt"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Roles")["result"], "FAIL");
    let (code, words, _) = run(&["hazardplan"], &[("p.txt", &file(&two("Ann")))], &["p.txt"]);
    assert_eq!(code, Some(0), "{words}");
}
