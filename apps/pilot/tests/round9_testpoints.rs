//! Round 9, row 33: `pilot testpoints`. The plan, the record and the log are MADE BY THIS TEST (a made-up aircraft).
//! Plan: tolerances 2 m/s, 30 m, 20 kg, 0.01 m. Points (speed m/s, altitude m, weight kg, cg m): A 20 500 1200 0.25; B 30 500 1200 0.25;
//! C 30 1000 1200 0.25; D 30 1000 1000 0.25; E 30 1000 1000 0.30.
//! Record: f1 typed 21.9 m/s, 529 m, 1219 kg, 0.259 m: every axis is inside (1.9 of 2, 29 of 30, 19 of 20, 0.009 of 0.01): A is flown.
//!   f2 a log at 1 Hz, 60 s: speed 30 m/s and altitude 500 m from 10 s to 30 s (21 samples, 20 s from the first to the last), then altitude
//!   700 m, speed 10 m/s until 39 s, then speed 30 m/s and altitude 1000 m from 40 s to 52 s (13 samples, 12 s). f2 weighs 1190 kg, cg 0.248 m.
//!   With a hold of 10 s: B is flown (held 20 s) and C (held 12 s); D is not (the weight is 190 kg off). f3 typed 31 m/s, 990 m, 1005 kg,
//!   0.25 m flies D. E has the nearest f3: only the cg is off, 0.05 m against 0.01 m. f9 (50 m/s, 2000 m, 900 kg, 0.4 m) is near no point.
//! With a hold of 15 s, C is missing (12 s at most). With a hole of 4 s in the log (a gap of more than three usual steps) a point
//!   that is missing may lie in it and is Not checked.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["testpoints"];

const PLAN: &str = "# made up\nTolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m\nPoint: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m\nPoint: B | speed 30 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m\nPoint: C | speed 30 m/s | altitude 1000 m | weight 1200 kg | cg 0.25 m\nPoint: D | speed 30 m/s | altitude 1000 m | weight 1000 kg | cg 0.25 m\nPoint: E | speed 30 m/s | altitude 1000 m | weight 1000 kg | cg 0.30 m\nEnd: 5\n";

fn record(hold: &str) -> String {
    format!("# made up\nFlown: f1 | speed 21.9 m/s | altitude 529 m | weight 1219 kg | cg 0.259 m\nFlight: f2 | log flight2.csv | speed IAS | altitude alt | weight 1190 kg | cg 0.248 m | hold {hold}\nFlown: f3 | speed 31 m/s | altitude 990 m | weight 1005 kg | cg 0.25 m\nFlown: f9 | speed 50 m/s | altitude 2000 m | weight 900 kg | cg 0.4 m\nEnd: 4\n")
}

fn flight() -> String {
    let mut s = String::from("time,IAS (m/s),alt (m)\n");
    for t in 0..60 {
        let (v, a) = if (10..=30).contains(&t) {
            (30, 500)
        } else if (31..=39).contains(&t) {
            (10, 700)
        } else if (40..=52).contains(&t) {
            (30, 1000)
        } else {
            (0, if t < 10 { 500 } else { 1000 })
        };
        s += &format!("{t},{v},{a}\n");
    }
    s
}

fn go(plan: &str, rec: &str, log: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = vec!["p.txt", "--record", "r.txt"];
    a.extend_from_slice(extra);
    run(CMD, &[("p.txt", plan), ("r.txt", rec), ("flight2.csv", log)], &a)
}

fn point<'a>(j: &'a serde_json::Value, n: &str) -> &'a serde_json::Value {
    check(j, &format!("Point {n}"))
}

#[test]
fn which_points_are_flown_by_a_typed_record_and_by_a_log_and_which_are_missing() {
    let (code, words, j) = go(PLAN, &record("10 s"), &flight(), &[]);
    assert_eq!(code, Some(3), "{words}");
    for (p, by) in [("A", "f1 (typed)"), ("B", "f2 (log, held 20 s)"), ("C", "f2 (log, held 12 s)"), ("D", "f3 (typed)")] {
        assert_eq!(point(&j, p)["result"], "PASS", "{p}: {words}");
        assert!(point(&j, p)["detail"].as_str().unwrap().contains(&format!("flown by {by}")), "{p}: {words}");
    }
    assert_eq!(point(&j, "E")["result"], "FAIL");
    assert!(point(&j, "E")["detail"].as_str().unwrap().contains("the nearest is f3: cg is 0.05 off (at most 0.01)"), "{words}");
    assert_eq!(j["flown"], 4);
    assert_eq!(j["planned"], 5);
    assert_eq!(j["flown_not_planned"][0], "f9");
    assert!(words.contains("4 of 5 points flown") && words.contains("not near any planned point: f9"), "{words}");
    // A hold of 15 s: the log holds point C for 12 s only.
    let (code, words, j) = go(PLAN, &record("15 s"), &flight(), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(point(&j, "C")["result"], "FAIL");
    assert!(point(&j, "C")["detail"].as_str().unwrap().contains("within tolerance for 12 s at most, and 15 s are wanted"), "{words}");
    assert_eq!(point(&j, "B")["result"], "PASS");
    // A hold of 25 s: B (20 s) is missing too.
    assert_eq!(point(&go(PLAN, &record("25 s"), &flight(), &[]).2, "B")["result"], "FAIL");
    // The hold is the stretch from its first to its last sample: 20 s exactly is enough for 20 s.
    assert_eq!(point(&go(PLAN, &record("20 s"), &flight(), &[]).2, "B")["result"], "PASS");
}

#[test]
fn a_point_exactly_at_its_tolerance_is_flown_and_a_hair_past_it_is_not() {
    let one = |speed: &str| -> (Option<i32>, String, serde_json::Value) {
        let plan = "Tolerance: speed 2 m/s\nPoint: A | speed 20 m/s\nEnd: 1\n";
        let rec = format!("Flown: f | speed {speed}\nEnd: 1\n");
        run(CMD, &[("p.txt", plan), ("r.txt", &rec)], &["p.txt", "--record", "r.txt"])
    };
    assert_eq!(one("22 m/s").0, Some(0));
    assert_eq!(one("18 m/s").0, Some(0));
    assert_eq!(one("22.001 m/s").0, Some(3));
    assert_eq!(one("17.999 m/s").0, Some(3));
    // Units of one kind are changed: 72 km/h is 20 m/s.
    assert_eq!(one("72 km/h").0, Some(0));
    let (code, words, _) = one("100 m");
    assert_eq!(code, Some(2), "{words}");
}

#[test]
fn units_of_weight_and_height_are_changed() {
    let rec = "Flown: f | speed 72 km/h | altitude 1640 ft | weight 2645.5 lb | cg 0.25 m\nEnd: 1\n";
    let (code, words, j) = go("Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m\nPoint: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m\nEnd: 1\n", rec, "", &[]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(point(&j, "A")["result"], "PASS");
}

#[test]
fn a_hole_in_a_log_makes_a_missing_point_not_checked() {
    let mut rows: Vec<String> = flight().lines().map(String::from).collect();
    rows.drain(46..49);
    let holed = rows.join("\n") + "\n";
    let (code, words, j) = go(PLAN, &record("10 s"), &holed, &[]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(point(&j, "C")["result"], "Not checked");
    assert_eq!(point(&j, "E")["result"], "Not checked");
    assert!(point(&j, "E")["detail"].as_str().unwrap().contains("has a hole in it"), "{words}");
    assert_eq!(point(&j, "A")["result"], "PASS");
    assert_eq!(point(&j, "B")["result"], "PASS");
    // A log that may be cut at its end.
    let (code, words, _) = go(PLAN, &record("10 s"), flight().trim_end(), &[]);
    assert_eq!(code, Some(5), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let rec = record("10 s");
    let log = flight();
    let go2 = |plan: &str, rec: &str| run(CMD, &[("p.txt", plan), ("r.txt", rec), ("flight2.csv", &log)], &["p.txt", "--record", "r.txt"]);
    let bad_plans: Vec<(&str, String)> = vec![
        ("an empty plan", String::new()),
        ("no Tolerance line", PLAN.replace("Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m\n", "")),
        ("no End line (it may be cut)", PLAN.replace("End: 5\n", "")),
        ("an End that counts more", PLAN.replace("End: 5", "End: 6")),
        ("a cut plan: the last point lost", PLAN.replace("Point: E | speed 30 m/s | altitude 1000 m | weight 1000 kg | cg 0.30 m\n", "")),
        ("something after End", PLAN.to_string() + "Point: F | speed 1 m/s | altitude 1 m | weight 1 kg | cg 0.1 m\n"),
        ("a point with no weight", PLAN.replace("Point: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m", "Point: A | speed 20 m/s | altitude 500 m | cg 0.25 m")),
        ("an axis that is not known", PLAN.replace("Point: A | speed 20 m/s", "Point: A | mach 0.5 | speed 20 m/s")),
        ("an axis that is not in the tolerance", PLAN.replace("Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m", "Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg")),
        ("a tolerance in the wrong kind of unit", PLAN.replace("speed 2 m/s |", "speed 2 m |")),
        ("a tolerance below 0", PLAN.replace("cg 0.01 m", "cg -0.01 m")),
        ("a weight with no unit", PLAN.replace("weight 1200 kg | cg 0.25 m\nPoint: B", "weight 1200 | cg 0.25 m\nPoint: B")),
        ("a number that is nan", PLAN.replace("speed 20 m/s", "speed nan m/s")),
        ("a decimal comma", PLAN.replace("cg 0.30 m", "cg 0,30 m")),
        ("a point name written twice", PLAN.replace("Point: B", "Point: A")),
        ("a point before the Tolerance line", PLAN.replace("Tolerance:", "Point: Z | speed 1 m/s | altitude 1 m | weight 1 kg | cg 0.1 m\nTolerance:")),
        ("a line that is not known", PLAN.replace("End: 5", "Stop: 5\nEnd: 5")),
    ];
    for (what, plan) in bad_plans {
        let (code, words, _) = go2(&plan, &rec);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{what}: {words}");
    }
    let bad_records: Vec<(&str, String)> = vec![
        ("an empty record", String::new()),
        ("no End line (it may be cut)", rec.replace("End: 4\n", "")),
        ("an End that counts more", rec.replace("End: 4", "End: 5")),
        ("a typed record with no cg", rec.replace(" | cg 0.259 m", "")),
        ("a Flight with no hold", rec.replace(" | hold 10 s", "")),
        ("a Flight with no log", rec.replace("log flight2.csv | ", "")),
        ("a Flight with no weight", rec.replace("weight 1190 kg | ", "")),
        ("a Flight with no speed column", rec.replace("speed IAS | ", "")),
        ("a Flight with a column that is not there", rec.replace("speed IAS", "speed TAS")),
        ("a Flight with a log that is not there", rec.replace("flight2.csv", "gone.csv")),
        ("a hold of 0", rec.replace("hold 10 s", "hold 0 s")),
        ("a hold with no unit", rec.replace("hold 10 s", "hold 10")),
        ("a Flight with a word that is not known", rec.replace("| hold 10 s", "| hold 10 s | wind 5 m/s")),
        ("a record name written twice", rec.replace("Flown: f3", "Flown: f1")),
        ("a record with an axis twice", rec.replace("speed 31 m/s |", "speed 31 m/s | speed 32 m/s |")),
        ("a line that is not known", rec.replace("End: 4", "Stop: 4\nEnd: 4")),
    ];
    for (what, r) in bad_records {
        let (code, words, _) = go2(PLAN, &r);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{what}: {words}");
    }
    // A log in the wrong unit for a speed, and no --record, a record that is not there, a plan with only weight axes and a log.
    let (code, words, _) = go2(PLAN, &rec.replace("speed IAS", "alt"));
    assert_eq!(code, Some(2), "a speed from a length: {words}");
    let (code, words, _) = run(CMD, &[("p.txt", PLAN)], &["p.txt"]);
    assert_eq!(code, Some(2), "{words}");
    let (code, words, _) = run(CMD, &[("p.txt", PLAN)], &["p.txt", "--record", "gone.txt"]);
    assert_eq!(code, Some(2), "{words}");
    let weight_only = "Tolerance: weight 20 kg\nPoint: A | weight 1200 kg\nEnd: 1\n";
    let (code, words, _) = go2(weight_only, "Flight: f | log flight2.csv | weight 1190 kg | hold 10 s\nEnd: 1\n");
    assert_eq!(code, Some(2), "{words}");
    let (code, words, _) = go2(PLAN, &rec.replace("End: 4", "End: 4\n"));
    assert_ne!(code, Some(2), "a blank line after End is fine: {words}");
}
