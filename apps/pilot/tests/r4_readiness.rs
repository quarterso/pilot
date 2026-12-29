//! Rows 42 and 143, the pack of a review. All files are MADE BY THIS TEST, but the results are answers of Pilot itself: the battery
//! plan of 10 A for 6 min out of 5000 mAh is 1000 mAh (PASS with 20 % in reserve), and 50 A for 6 min is 5000 mAh (FAIL).

mod round9_common;
use round9_common::*;
use std::path::PathBuf;

const TEST: &str = "Review: test readiness | hex 2, hover in wind | 2026-12-28
Document: purpose | test card C1 | card.txt
Document: configuration | settings of the vehicle | hex.param
Document: limits | limits of the day | limits.txt
Result: limits | battery plan | battery.json
Document: hazards | hazard analysis | hazards.txt
Leave: roles | they are on the card
Document: data | what is recorded | card.txt
Document: site | assessment | site.txt
Document: go or no-go | the poll | poll.txt
Action: charge the packs | Ben | 2026-12-23 | done
Reviewer: Ana | test lead
Reviewer: Cleo | safety
";

/// A folder with every document, and the answer of `pilot battery` for a current.
fn room(amps: &str) -> PathBuf {
    let d = folder();
    for n in ["card.txt", "hex.param", "limits.txt", "hazards.txt", "site.txt", "poll.txt", "design.txt"] {
        put(&d, &[(n, "written\n")]);
    }
    put(&d, &[("m.txt", &format!("Phase: hover | 6 min | {amps}\n"))]);
    let o = ask(&d, &["battery"], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %", "--json"]);
    std::fs::write(d.join("battery.json"), &o.stdout).unwrap();
    d
}

fn go(d: &std::path::Path, text: &str, today: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    put(d, &[("r.txt", &format!("{text}End: {}\n", text.lines().count()))]);
    once(d, &["readiness"], &[&["r.txt", "--today", today], more].concat())
}

#[test]
fn row_42_a_test_readiness_pack_covers_every_subject_and_carries_the_results() {
    let d = room("10 A");
    let (code, words, j) = go(&d, TEST, "2026-12-24", &["--out", "pack.txt"]);
    assert_eq!((code, j["ready"].as_bool()), (Some(0), Some(true)), "{words}");
    let pack = std::fs::read_to_string(d.join("pack.txt")).unwrap();
    let sum = quarter_report::sha256(b"written\n");
    for part in ["TEST READINESS: hex 2, hover in wind", "Nothing is open: every subject is covered or left", "LEFT AS NOT NEEDED: roles, they are on the card", "GO OR NO-GO", "[PASS] battery plan: battery.json", sum.as_str(), "Not needed: they are on the card", "charge the packs: Ben", "Cleo, safety: signature ____"] {
        assert!(pack.contains(part), "{part}: {pack}");
    }
    assert_eq!(go(&d, TEST, "2026-12-24", &["--out", "pack.txt"]).0, Some(2), "never over a file");

    // A result that FAILS stays that, and the pack says so at its top.
    let e = room("50 A");
    let (code, words, j) = go(&e, TEST, "2026-12-24", &["--out", "pack.txt"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "limits: battery plan")["result"], "FAIL");
    assert!(std::fs::read_to_string(e.join("pack.txt")).unwrap().contains("NOT READY. STILL OPEN:"));
    // A subject that nothing covers, a file that is missing, and answers that are cut or were changed by hand.
    assert_eq!(go(&d, &TEST.replace("Document: site | assessment | site.txt\n", ""), "2026-12-24", &[]).0, Some(5));
    assert_eq!(go(&d, &TEST.replace("| site.txt", "| none.txt"), "2026-12-24", &[]).0, Some(3));
    let whole = std::fs::read_to_string(d.join("battery.json")).unwrap();
    std::fs::write(d.join("battery.json"), &whole[..whole.len() / 2]).unwrap();
    assert_eq!(go(&d, TEST, "2026-12-24", &[]).0, Some(5));
    let bad = std::fs::read_to_string(e.join("battery.json")).unwrap().replacen("\"result\": \"FAIL\"", "\"result\": \"PASS\"", 9);
    std::fs::write(d.join("battery.json"), bad.replace("\"PASS\"", "\"Not checked\"")).unwrap();
    assert_eq!(go(&d, TEST, "2026-12-24", &[]).0, Some(5));
    std::fs::write(d.join("battery.json"), "{}").unwrap();
    assert_eq!(go(&d, TEST, "2026-12-24", &[]).0, Some(5));
}

#[test]
fn row_143_each_review_of_a_student_program_has_its_own_subjects() {
    let d = room("10 A");
    for (kind, subjects) in [("design review", ["requirements", "design", "analysis", "hazards", "test plan", "schedule"]), ("flight readiness", ["configuration", "changes", "tests", "mass", "recovery", "hazards"]), ("launch readiness", ["configuration", "checklists", "weather", "recovery", "site", "roles"])] {
        let mut text = format!("Review: {kind} | rocket team 7 | 2026-12-28\nSubject: payload\nDocument: payload | drawing | design.txt\nReviewer: Dr. Ito | mentor\n");
        for s in subjects {
            // Without this subject the pack is not complete.
            assert_eq!(go(&d, &text, "2026-12-24", &[]).0, Some(5), "{kind}, {s}");
            text += &format!("Document: {s} | report | design.txt\n");
        }
        let (code, words, _) = go(&d, &text, "2026-12-24", &[]);
        assert_eq!(code, Some(0), "{kind}: {words}");
        // The subject that the program adds counts too.
        assert_eq!(go(&d, &text.replace("Document: payload | drawing | design.txt\n", ""), "2026-12-24", &[]).0, Some(5));
        assert_eq!(go(&d, &format!("{text}Action: seal the bay | Eve | 2026-12-26 | open\n"), "2026-12-24", &[]).0, Some(5));
        assert_eq!(go(&d, &format!("{text}Action: seal the bay | Eve | 2026-12-22 | open\n"), "2026-12-24", &[]).0, Some(3));
        for wrong in ["Document: lunch | menu | design.txt", "Subject: payload", "Leave: payload | no", "Action: a | b | 2026-12-26 | maybe"] {
            assert_eq!(go(&d, &format!("{text}{wrong}\n"), "2026-12-24", &[]).0, Some(2), "{wrong}");
        }
    }
    assert_eq!(go(&d, "Review: party | x | 2026-12-28\n", "2026-12-24", &[]).0, Some(2));
}
