//! Row 63, feasibility and cost. The design is the example aircraft (2.46 kg, `pilot require`), the prices are made up. By hand,
//! for 5 aircraft: batteries 2 x 45 x 5 = 450; mold 300, at worst 390; work 12 h x 5 x 40 = 2400, at worst 3000. Together
//! 3150, at worst 3840, and with 15 % in reserve 4416. Time: 21 days, then 60 h at 30 h a week = 14 days: 35 days after 4
//! January 2027 is 8 February; with 75 h it is 38.5 days, so 39: 12 February.

mod round9_common;
use round9_common::*;

const PLAN: &str = "Design: a.plane
Requirements: r.txt
Currency: USD
Units: 5
Budget: 4500
Reserve: 15 %
Buy: battery | 2 | 45 | quote of 2026-12-20
Once: mold | 300 | estimate 30 %
Work: layup | 12 h | 40 | each | estimate 25 %
Start: 2027-01-04
Needed by: 2027-02-12
Hours a week: 30
Lead time: battery | 21 days
Lead time: motor | 7 days
Answered: may it fly there | yes | permit 7
";

fn ask(from: &str, to: &str) -> (Option<i32>, String, serde_json::Value) {
    assert!(PLAN.contains(from), "{from}");
    let s = PLAN.replacen(from, to, 1);
    run(&["feasibility"], &[("p.txt", &format!("{s}End: {}\n", s.lines().count())), ("r.txt", "Require: mass <= 2.5 kg\nEnd: 1\n"), ("a.plane", pilot::plane::doc::FIRST)], &["p.txt"])
}

#[test]
fn row_63_a_design_is_judged_on_requirements_cost_and_time() {
    let (code, words, j) = ask("", "");
    assert_eq!(code, Some(0), "{words}");
    close(&j["cost"], 3150., 1e-9);
    close(&check(&j, "Cost")["value"], 4416., 1e-6);
    close(&j["hours"], 60., 1e-9);
    let time = check(&j, "Time")["detail"].as_str().unwrap();
    assert!(time.contains("done on 2027-02-08, on 2027-02-12"), "{time}");
    assert!(words.contains("Answer: feasible"), "{words}");
    // Beyond what is written it FAILS; between that and the worst nobody can say.
    for (from, to, name, res, code) in [
        ("Budget: 4500", "Budget: 3149", "Cost", "FAIL", 3),
        ("Budget: 4500", "Budget: 4415", "Cost", "Not checked", 5),
        ("Needed by: 2027-02-12", "Needed by: 2027-02-07", "Time", "FAIL", 3),
        ("Needed by: 2027-02-12", "Needed by: 2027-02-11", "Time", "Not checked", 5),
        ("Answered: may it fly there | yes | permit 7", "Open: may it fly there", "may it fly there", "Not checked", 5),
    ] {
        let (is, words, j) = ask(from, to);
        assert_eq!(is, Some(code), "{to}: {words}");
        assert_eq!(check(&j, name)["result"], res, "{to}");
    }
    // A design that does not meet a requirement is not feasible at any price.
    let s = format!("{PLAN}End: {}\n", PLAN.lines().count());
    let (code, words, _) = run(&["feasibility"], &[("p.txt", &s), ("r.txt", "Require: mass <= 2.4 kg\nEnd: 1\n"), ("a.plane", pilot::plane::doc::FIRST)], &["p.txt"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("Answer: not feasible"), "{words}");
}

#[test]
fn a_plan_without_prices_or_work_is_not_feasible_yet() {
    let (code, _, j) = ask("Work: layup | 12 h | 40 | each | estimate 25 %\n", "");
    assert_eq!((code, check(&j, "Time")["result"].as_str()), (Some(5), Some("Not checked")));
    for (from, to) in [("estimate 30 %", "estimate"), ("Units: 5", "Units: 0"), ("Units: 5\n", ""), ("| 45 |", "| 45 USD |"), ("| each |", "| all |"), ("21 days", "21"), ("Reserve: 15 %", "Reserve: 15"), ("Hours a week: 30", "Hours a week: 0"), ("Needed by: 2027-02-12", "Needed by: 2027-01-04"), ("Design: a.plane", "Design: none.plane")] {
        assert_eq!(ask(from, to).0, Some(2), "{to}");
    }
}

#[test]
fn a_price_without_a_source_and_an_answer_without_evidence_do_not_pass() {
    for (from, to, name) in [("| quote of 2026-12-20", "| TBD", "Cost"), ("| yes | permit 7", "| TBD | permit 7", "may it fly there"), ("| yes | permit 7", "| yes | -", "may it fly there")] {
        let (code, words, j) = ask(from, to);
        assert_eq!(code, Some(5), "{to}: {words}");
        assert_eq!(check(&j, name)["result"], "Not checked", "{to}");
    }
}
