//! Wrong answers that said PASS in the record files and in the typed table of a loop, found by reading. Every file is MADE BY
//! THIS TEST. Each input gave a PASS before, and the same input without its fault still passes.

mod round9_common;
use round9_common::*;

/// 4 x 2 = 8 is at the limit of 8. The risk was "accepted by -".
#[test]
fn a_risk_that_nobody_accepted_does_not_pass() {
    let ask = |who: &str, day: &str| {
        let t = format!("Limit: 8\nHazard: H1 | propeller strike | 4x3 | 5 m clear | 4x2\nAccepted: H1 | {who} | {day} | 4x2\nEnd: 3\n");
        let (code, words, _) = run(&["hazards"], &[("h.txt", &t)], &["h.txt"]);
        (code, words)
    };
    for who in ["-", "?", "TBD", "n/a", "nobody"] {
        let (code, words) = ask(who, "2026-12-01");
        assert_eq!(code, Some(5), "{who}: {words}");
        assert!(words.contains("names no person"), "{who}: {words}");
    }
    let (code, words) = ask("A. Tester", "2199-01-01");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("still to come"), "{words}");
    let (code, words) = ask("A. Tester", "2026-12-01");
    assert_eq!(code, Some(0), "{words}");
}

/// 310 cycles before and one use are 311, and the limit is 300. A day of retirement that is still to come hid it.
#[test]
fn a_pack_that_will_be_retired_is_still_held_to_its_limits() {
    let ask = |before: u32, retired: &[&str]| {
        let lines: String = retired.iter().map(|d| format!("Retired: A | {d} | old\n")).collect();
        let t = format!("Retire: cycles 300 | capacity 80 % | temperature 60 degC\nPack: A | 5000 mAh | cycles before {before}\nUse: A | 2026-12-01 | 41 degC | 4800 mAh\n{lines}End: {}\n", 3 + retired.len());
        let (code, words, _) = run(&["packs"], &[("p.txt", &t)], &["p.txt"]);
        (code, words)
    };
    let (code, words) = ask(310, &["2199-01-01"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("311 cycles, the limit is 300") && words.contains("to be retired on 2199-01-01"), "{words}");
    assert_eq!(ask(0, &["2199-01-01"]).0, Some(0));
    // Retired after its last use, it passes. Retired on 20 November and used on 1 December, it fails, also when a later line
    // names another day.
    assert_eq!(ask(310, &["2026-12-10"]).0, Some(0));
    assert_eq!(ask(0, &["2026-11-20"]).0, Some(3));
    let (code, words) = ask(0, &["2026-12-10", "2026-11-20"]);
    assert_eq!(code, Some(3), "{words}");
}

/// Points at 0.4 and 8 Hz and none between them: the phase goes from -2 to -100 degrees, so a resonance may lie there. The gain
/// at the points is 0 to -2 dB, inside 3 dB, and the peak at the points is 0 dB.
#[test]
fn a_table_with_nothing_measured_in_between_does_not_pass() {
    let ends = |middle: &str| format!("frequency (Hz),gain (dB),phase (deg)\n0.1,0,0\n0.2,0,-1\n0.4,0,-2\n{middle}8,-1,-100\n16,-2,-150\n");
    let args = |f: &'static str| ["t.csv", "--table", "--reference", "0 dB", "--bandwidth-min", f, "--peak-max", "3 dB"];
    let (code, words, j) = run(&["bandwidth"], &[("t.csv", &ends(""))], &args("10 Hz"));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Bandwidth")["result"], "Not checked", "{words}");
    assert_eq!(check(&j, "Peak")["result"], "Not checked", "{words}");
    assert!(words.contains("nothing was measured between 0.4 and 8 Hz"), "{words}");
    // A bandwidth of 0.3 Hz lies below the hole: only the peak is open.
    let (_, words, j) = run(&["bandwidth"], &[("t.csv", &ends(""))], &args("0.3 Hz"));
    assert_eq!(check(&j, "Bandwidth")["result"], "PASS", "{words}");
    let whole = ends("0.8,0,-5\n1.6,0,-15\n3.2,-0.3,-40\n6.4,-0.8,-80\n");
    let (code, words, _) = run(&["bandwidth"], &[("t.csv", &whole)], &args("10 Hz"));
    assert_eq!(code, Some(0), "{words}");
}

/// 2199 for 2026: no flight is counted, and the part had "0 of 100 h".
#[test]
fn a_part_from_a_day_still_to_come_does_not_pass() {
    let book = |since: &str| {
        let d = folder();
        std::fs::write(d.join("2026-11-01.ulg"), pilot::sample::flight(6.5, 18., true)).unwrap();
        std::fs::write(d.join("2026-11-10.ulg"), pilot::sample::flight(6.5, 18.5, true)).unwrap();
        put(&d, &[("vehicle.toml", &format!("[[part]]\nname = \"Propellers\"\nsince = \"{since}\"\nhours = 100\n"))]);
        let o = ask(&d, &["book"], &["."]);
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let (code, words) = book("2199-11-05");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("still to come"), "{words}");
    let (code, words) = book("2026-11-05");
    assert_eq!(code, Some(0), "{words}");
}

/// The code and the words of a record command.
fn told(cmd: &str, text: &str, args: &[&str]) -> (Option<i32>, String) {
    let (code, words, _) = run(&[cmd], &[("f.txt", text)], &[&["f.txt"], args].concat());
    (code, words)
}

/// 3000 of 5000 mAh is 60 %, under 80 %. A later line of 2199 with 4800 mAh hid it.
#[test]
fn a_use_on_a_day_still_to_come_measures_nothing() {
    let ask = |mah: u32, second: &str| told("packs", &format!("Retire: cycles 300 | capacity 80 % | temperature 60 degC\nPack: A | 5000 mAh | cycles before 0\nUse: A | 2026-12-01 | 41 degC | {mah} mAh\nUse: A | {second} | 41 degC | 4800 mAh\nEnd: 4\n"), &[]);
    let (code, words) = ask(3000, "2199-12-02");
    assert_eq!(code, Some(3), "{words}");
    let (code, words) = ask(4700, "2199-12-02");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("still to come"), "{words}");
    assert_eq!(ask(4700, "2026-12-02").0, Some(0));
}

#[test]
fn a_grounding_squawk_closed_by_nobody_does_not_pass() {
    let ask = |grounds: &str, who: &str, what: &str| told("squawks", &format!("Squawk: S1 | quad | 2026-12-01 | grounds {grounds} | cracked arm\nClosed: S1 | 2026-12-05 | {who} | {what}\nEnd: 2\n"), &["--today", "2026-12-22"]);
    for (who, what) in [("-", "new arm"), ("Ann", "-"), ("TBD", "TBD")] {
        let (code, words) = ask("yes", who, what);
        assert_eq!(code, Some(5), "{who}, {what}: {words}");
    }
    assert_eq!(ask("yes", "Ann", "new arm").0, Some(0));
    assert_eq!(ask("no", "-", "-").0, Some(0), "it never grounded the vehicle");
}

#[test]
fn a_go_from_nobody_does_not_pass() {
    let ask = |answer: &str, who: &str| {
        let poll = format!("Station: Pilot\nAnswer: Pilot | {answer} | {who} | 2026-12-23T09:50Z | -\nEnd: 2\n");
        let files = [("p.txt", poll.as_str()), ("l.txt", "Wind <= 15 kt\nAge <= 60 min\n"), ("v.txt", "Time: 2026-12-23T09:40Z\nWind: 10 kt\n")];
        let (code, words, _) = run(&["gonogo"], &files, &["p.txt", "--weather", "l.txt", "--values", "v.txt", "--now", "2026-12-23T10:00Z", "--max-poll-age", "30 min"]);
        (code, words)
    };
    let (code, words) = ask("go", "-");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("names no person"), "{words}");
    assert_eq!(ask("go", "Ann").0, Some(0));
    assert_eq!(ask("no-go", "-").0, Some(3), "a no-go counts from anybody");
}

#[test]
fn a_site_with_nothing_found_or_by_nobody_does_not_pass() {
    let ask = |ground: &str| told("site", &format!("Place: 51.0,-1.0 | 300 m\nAirspace: class G | - | ok | A | 2026-12-20\nPeople: none | - | ok | A | 2026-12-20\nGround: {ground} | 2026-12-20\nEnd: 4\n"), &["--date", "2026-12-23", "--place", "51.0,-1.0", "--max-age-days", "30"]);
    for ground in ["- | - | ok | A", "TBD | - | ok | A", "power line | keep west | ok | -"] {
        let (code, words) = ask(ground);
        assert_eq!(code, Some(5), "{ground}: {words}");
    }
    assert_eq!(ask("- | - | not-ok | A").0, Some(3));
    // Nothing to do about it is a good answer.
    assert_eq!(ask("power line | - | ok | A").0, Some(0));
}

#[test]
fn a_briefing_that_says_nothing_yet_does_not_pass() {
    let t = "Briefing: 2026-12-22 | Lead\nPart: Ana\nConditions: wind 5 m/s\nContingency: link lost, return\nHazard: none\nRole: observer | Ana\nHeard: Ana\nEnd: 7\n";
    assert_eq!(told("briefing", t, &[]).0, Some(0));
    for (from, to) in [("wind 5 m/s", "-"), ("link lost, return", "TBD"), ("| Lead", "| -"), ("Ana", "TBD")] {
        let (code, words) = told("briefing", &t.replace(from, to), &[]);
        assert_eq!(code, Some(5), "{to} for {from}: {words}");
    }
}

#[test]
fn a_permit_without_a_reference_does_not_pass() {
    let ask = |reference: &str, height: &str| told("permits", &format!("Permit: {reference} | airspace | 2026-12-01 | 2026-12-31 | 400 ft | 50.9,-1.1 50.9,-0.9 51.1,-0.9 51.1,-1.1\nEnd: 1\n"), &["--date", "2026-12-22", "--place", "51.0,-1.0", "--height", height, "--need", "airspace"]);
    for reference in ["-", "TBD", "pending"] {
        let (code, words) = ask(reference, "100 m");
        assert_eq!(code, Some(5), "{reference}: {words}");
        assert!(words.contains("no reference"), "{words}");
    }
    assert_eq!(ask("0001", "100 m").0, Some(0));
    assert_eq!(ask("-", "200 m").0, Some(3), "too high for it in any case");
}

#[test]
fn a_repair_checked_by_nobody_does_not_pass() {
    let ask = |who: &str, what: &str, passed: &str| told("repairs", &format!("Crash: C1 | hex | 2026-12-01 | hit a fence\nDamage: C1 | arm | cracked\nRepair: C1 | arm | 2026-12-03 | Ann | new arm\nCheck: C1 | 2026-12-05 | {who} | {what} | {passed}\nEnd: 4\n"), &["--today", "2026-12-22"]);
    assert_eq!(ask("Bo", "hover", "pass").0, Some(0));
    for (who, what) in [("-", "hover"), ("Bo", "-")] {
        let (code, words) = ask(who, what, "pass");
        assert_eq!(code, Some(5), "{who}, {what}: {words}");
    }
    assert_eq!(ask("-", "-", "fail").0, Some(3));
}

#[test]
fn a_value_or_a_scaling_that_names_nothing_does_not_pass() {
    let ask = |document: &str, how: &str| told("campaign", &format!("Campaign: Plane B | release\nArticle: M1 | model 1:4 | wing\nCriterion: R1 | stall speed | <= 12 m/s | test | need 1\nCriterion: R3 | load factor | >= 4 g | analysis | need 2\nTest: T1 | stall | M1 | 1 | - | R1\nFlight: F1 | T1 | 2026-12-05 | good | calm\nMeasured: R1 | F1 | 11.4 m/s | 0.3 m/s\nMeasured: R3 | {document} | 4.6 g | 0.2 g\nScaling: M1 | {how}\nEnd: 9\n"), &["--today", "2026-12-24"]);
    let (code, words) = ask("stress report 7", "speeds times 2");
    assert_eq!(code, Some(0), "{words}");
    let (code, words) = ask("-", "speeds times 2");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("names no document"), "{words}");
    let (code, words) = ask("stress report 7", "TBD");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("no Scaling line"), "{words}");
}

/// The page that is written has to say the same as the check.
#[test]
fn a_bulletin_approved_by_nobody_or_later_is_a_draft() {
    let text = |approved: &str, action: &str| format!("Kind: bulletin\nNumber: SB-3\nTitle: Motor screws\nRevision: A | 2026-12-20 | first issue\nAuthor: Ana Ruiz\nApproved: {approved}\nApplies to: quad 2\nUrgency: optional\n\n# Reason\nTwo screws came loose.\n\n# Action\n{action}\n\n# Effect on weight and balance\nNone.\n");
    let d = folder();
    let go = |text: &str, out: &str| {
        put(&d, &[("b.txt", text)]);
        let (code, words, _) = once(&d, &["bulletin"], &["b.txt", "--out", out]);
        (code, words)
    };
    for (i, approved) in ["- | 2026-12-21", "TBD | 2026-12-21", "Ben Lee | 2199-12-21"].into_iter().enumerate() {
        let out = format!("draft{i}.html");
        let (code, words) = go(&text(approved, "Replace them."), &out);
        assert_eq!(code, Some(5), "{approved}: {words}");
        assert!(std::fs::read_to_string(d.join(&out)).unwrap().contains("DRAFT, NOT APPROVED"), "{approved}");
    }
    let (code, words) = go(&text("Ben Lee | 2026-12-21", "TBD"), "no.html");
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("only a word such as TBD") && !d.join("no.html").exists(), "{words}");
    let (code, words) = go(&text("Ben Lee | 2026-12-21", "Replace them."), "yes.html");
    assert_eq!(code, Some(0), "{words}");
    assert!(!std::fs::read_to_string(d.join("yes.html")).unwrap().contains("DRAFT"));
}

#[test]
fn a_review_with_no_reason_or_no_name_is_not_ready() {
    let ask = |why: &str, who: &str, reviewer: &str| {
        let subjects: String = ["configuration", "changes", "tests", "mass", "recovery"].iter().map(|s| format!("Document: {s} | report | a.txt\n")).collect();
        let text = format!("Review: flight readiness | team 7 | 2026-12-28\n{subjects}Leave: hazards | {why}\nAction: seal the bay | {who} | 2026-12-23 | done\nReviewer: {reviewer} | mentor\nEnd: 9\n");
        let (code, words, _) = run(&["readiness"], &[("r.txt", &text), ("a.txt", "written\n")], &["r.txt", "--today", "2026-12-24"]);
        (code, words)
    };
    let (code, words) = ask("they are in the test plan", "Eve", "Dr. Ito");
    assert_eq!(code, Some(0), "{words}");
    for (why, who, reviewer) in [("-", "Eve", "Dr. Ito"), ("in the test plan", "-", "Dr. Ito"), ("in the test plan", "Eve", "TBD")] {
        let (code, words) = ask(why, who, reviewer);
        assert_eq!(code, Some(5), "{why}, {who}, {reviewer}: {words}");
    }
}

/// A plan with its End line.
fn whole(lines: &str) -> String {
    format!("{lines}End: {}\n", lines.lines().count())
}

#[test]
fn a_card_that_says_only_tbd_or_names_nobody_does_not_pass() {
    let card = "Card: C1 | hover | 2026-12-24 | hex 2\nPurpose: does it hold its place\nExpect: less than 1 m of drift\nLimit: altitude | <= 50 m | descend\nAbort: it leans | STOP | land\nRole: pilot | Ana\nRole: safety | Ben\nStep: hover at 2 m | -\nRecord: GPS place | log\nAfter: save the log\n";
    assert_eq!(told("card", &whole(card), &[]).0, Some(0), "nothing to watch in a step is allowed");
    for (from, to) in [("Ana", "TBD"), ("Ben", "-"), ("| <= 50 m | descend", "| <= 50 m | TBD"), ("| STOP |", "| - |"), ("less than 1 m of drift", "TBD")] {
        let (code, words) = told("card", &whole(&card.replace(from, to)), &[]);
        assert_eq!(code, Some(3), "{to} for {from}: {words}");
    }
    // 52 m is beyond 50 m. A lesson that says nothing is none.
    let ask = |lesson: &str| {
        let seen = format!("Flown: C1 | 2026-12-24 | Cleo\nResult: answered | yes\nStep: 1 | done | quiet\nReached: altitude | 52 m\nLesson: {lesson}\nChange limit: altitude | <= 40 m | stop\nNext: C2 | again | 2026-12-28 | the same | the same\n");
        run(&["debrief"], &[("c.txt", &whole(card)), ("d.txt", &whole(&seen))], &["c.txt", "d.txt"]).0
    };
    assert_eq!((ask("climb slower"), ask("-")), (Some(0), Some(3)));
}

/// Stall speed 10 m/s: from 12 m/s down to 10 m/s. 150 m less 1.5 times 30 m leaves 105 m, over the floor of 60 m.
#[test]
fn a_hazardous_test_without_a_way_out_or_a_name_does_not_pass() {
    let plan = "Aircraft: Test plane\nStall speed: 10 m/s | calculation\nHeight factor: 1.5\nRole: pilot | Kim\nRole: safety | Lee\nTest: S1 | stall | entry 150 m | floor 60 m | loss 30 m\nLargest step: S1 | 1 m/s\nStep: S1 | 12 m/s | hold\nStep: S1 | 11 m/s | hold\nStep: S1 | 10 m/s | until the nose falls\nAbort: S1 | bank above 30 deg | recover\nRecovery: S1 | elevator forward\nEscape: S1 | parachute\n";
    let (code, words) = told("hazardplan", &whole(plan), &[]);
    assert_eq!(code, Some(0), "{words}");
    for (from, to) in [("parachute", "TBD"), ("elevator forward", "-"), ("| recover", "| TBD"), ("Lee", "TBD")] {
        let (code, words) = told("hazardplan", &whole(&plan.replace(from, to)), &[]);
        assert_eq!(code, Some(5), "{to} for {from}: {words}");
    }
}

/// 18 / 1.5 = 12 m/s. Room 1 m/s, needed 0.3 + 2 x 0.1 m/s.
#[test]
fn a_test_method_that_is_still_to_be_written_does_not_pass() {
    let plan = "Campaign: Plane B | release\nCriterion: R1 | stall speed | <= 12 m/s | test | need 1\nCriterion: R3 | load factor | >= 4 g | analysis | need 2\nTest: T1 | stall | P1 | 1 | - | R1\nNeed: R1 | 18 m/s | 1.5 | approach speed\nNeed: R3 | 2 g | 2 | gust table\nExpect: R1 | 11 m/s | 0.1 m/s | tunnel\nSetup: T1 | wind under 2 m/s\nStep: T1 | slow down\nStop: T1 | bank over 60 degrees\nInstrument: T1 | R1 | airspeed sensor | 0.3 m/s | 2027-03-01\nCompute: T1 | R1 | the least airspeed\nCompute: - | R3 | stress report 7\n";
    let ask = |text: &str| told("methods", &whole(text), &["--today", "2026-12-24"]);
    let (code, words) = ask(plan);
    assert_eq!(code, Some(0), "{words}");
    for (from, to) in [("bank over 60 degrees", "TBD"), ("the least airspeed", "-"), ("stress report 7", "TBD"), ("approach speed", "-")] {
        let (code, words) = ask(&plan.replace(from, to));
        assert_eq!(code, Some(5), "{to} for {from}: {words}");
    }
}

#[test]
fn a_failsafe_test_left_out_without_a_reason_does_not_pass() {
    let meta = r#"{"parameters": [{"name": "NAV_RCL_ACT", "values": [{"description": "Return mode", "value": 2}]}]}"#;
    let ask = |why: &str, stop: &str| {
        let plan = whole(&format!("Highest: 40 m\nStop: {stop}\nCase: link loss | NAV_RCL_ACT | Return mode | radio lost | Return | 3 s | 30 m | turn the transmitter off\nLeave: return to home | {why}\nLeave: low battery | {why}\nLeave: geofence | {why}\n"));
        let (code, words, _) = run(&["failsafeplan"], &[("p.txt", &plan), ("v.params", "1\t1\tNAV_RCL_ACT\t2\t6\n"), ("m.json", meta)], &["p.txt", "v.params", "--meta", "m.json"]);
        (code, words)
    };
    let (code, words) = ask("flown last week", "land by hand");
    assert_eq!(code, Some(0), "{words}");
    for (why, stop) in [("-", "land by hand"), ("flown last week", "TBD")] {
        let (code, words) = ask(why, stop);
        assert_eq!(code, Some(5), "{why}, {stop}: {words}");
    }
}

/// The SHA-256 of "abc" is the first example of FIPS 180-2.
#[test]
fn a_case_closed_by_nobody_or_without_an_answer_does_not_pass() {
    let ask = |who: &str, answer: &str| {
        let text = whole(&format!("Case: A-12 | yaw drift | Example Ltd | their pilot | 2026-12-10\nAircraft: hex 2 | SN 0042 | -\nReport: it turned slowly\nEvidence: E1 | flight.bin | ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad | motor 3 at its limit\nEvent: 2026-12-09T14:03Z | the yaw began to drift\nEffect: medium | no damage\nCause: worn bearing | confirmed | E1 | its output is 20 % above the others\nAction: replace motor 3 | {who} | 2026-12-20 | done 2026-12-18\nAnswer: {answer}\n"));
        let (code, words, _) = run(&["case"], &[("c.txt", &text), ("flight.bin", "abc")], &["c.txt", "--today", "2026-12-24"]);
        (code, words)
    };
    let (code, words) = ask("Ben", "the motor was replaced");
    assert_eq!(code, Some(0), "{words}");
    for (who, answer) in [("-", "the motor was replaced"), ("Ben", "TBD")] {
        let (code, words) = ask(who, answer);
        assert_eq!(code, Some(5), "{who}, {answer}: {words}");
    }
}

/// Airspeed 100 kt and a wind of 20 kt from 270: 120 kt on track 90, 80 kt on 270. The fourth leg is what shows that the wind
/// held, so a copy of the third is none.
#[test]
fn legs_with_other_columns_or_a_copied_leg_calibrate_nothing() {
    let three = "101.980390,11.309932\n120,90\n101.980390,168.690068\n";
    let ask = |head: &str, last: &str| {
        let (code, words, _) = run(&["airspeed"], &[("l.csv", &format!("{head}\n{three}{last}\n"))], &["l.csv", "--unit", "kt", "--tracks", "true", "--indicated", "87 kt", "--density", "0.99225 kg/m3"]);
        (code, words)
    };
    for head in ["ground speed,track", "gs (kt),track (deg)"] {
        let (code, words) = ask(head, "80,270");
        assert_eq!(code, Some(0), "{head}: {words}");
    }
    let (code, words) = ask("ground speed,track", "101.980390,168.690068");
    assert_eq!(code, Some(5), "{words}");
    for head in ["gs (km/h),track (deg)", "track (deg),gs (kt)"] {
        let (code, words) = ask(head, "80,270");
        assert_eq!(code, Some(2), "{head}: {words}");
    }
}

/// Three points at each of 20, 50 and 80 %: a parabola goes through any three. With 40 and 60 % the shape is measured.
#[test]
fn a_curve_through_three_throttles_is_not_shown() {
    let ask = |xs: &[u32]| {
        let rows: String = xs.iter().flat_map(|x| [0.01, -0.01, 0.].map(|e| format!("{x},{}\n", f64::from(*x) * 0.05 + e))).collect();
        let (code, words, _) = run(&["thrust"], &[("s.csv", &format!("throttle (%),thrust (N)\n{rows}"))], &["s.csv", "--x", "throttle", "--y", "thrust", "--tolerance", "0.05 N"]);
        (code, words)
    };
    let (code, words) = ask(&[20, 50, 80]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("3 different x only"), "{words}");
    let (code, words) = ask(&[20, 40, 50, 60, 80]);
    assert_eq!(code, Some(0), "{words}");
}

/// The input is a step, and the output is noise that has nothing to do with it. A limit of 0 % or less let any model pass.
#[test]
fn a_fit_that_asks_for_nothing_is_no_limit() {
    let rows: String = (0..100).map(|i| format!("{},{},{}\n", f64::from(i) * 0.1, i32::from(i >= 20), [0.3, -0.7, 0.9, -0.2, -0.4][i as usize % 5])).collect();
    let log = format!("time,cmd,resp\n{rows}");
    for least in ["0 %", "-20 %", "120 %"] {
        let (code, words, _) = run(&["identify"], &[("l.csv", &log)], &["l.csv", "--input", "cmd", "--output", "resp", "--fit-min", least]);
        assert_eq!(code, Some(2), "{least}: {words}");
        let (code, words, _) = run(&["identify"], &[("l.csv", &log)], &["l.csv", "--states", "resp", "--inputs", "cmd", "--fit-min", least]);
        assert_eq!(code, Some(2), "{least}: {words}");
        assert!(words.contains("--fit-min"), "{least}: {words}");
    }
}
