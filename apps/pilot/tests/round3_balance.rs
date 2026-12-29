//! Round 3, row 60: the mass list and balance of an aircraft, through `pilot balance`, with the limit of the CG at the front and at
//! the back, and a part with no mass. The aircraft is MADE BY THIS TEST. By hand (grams, millimetres from the nose):
//!   Motor 200 g at 100 -> 20 000, Battery 300 g at 200 -> 60 000, Payload 100 g at 400 -> 40 000.
//!   600 g, moment 120 000, CG 200 mm.      Forward 160 mm, aft 250 mm, most 800 g.
//!   Ballast 150 g at 0:   750 g, CG 120 000 / 750 = 160 mm, exactly at the forward limit: PASS with margin 0.
//!   Ballast 151 g at 0:   751 g, CG 120 000 / 751 = 159.787 mm: FAIL, 0.213 mm ahead of the limit.
//!   Ballast 150 g at 500: 750 g, CG 195 000 / 750 = 260 mm: FAIL, 10 mm behind the aft limit.
//!   Ballast 200 g at 0 and 100 g at 600 ... not used.
//! The wing has no mass of its own here: the sheet says "In the items: Wing".

use std::path::Path;
use std::process::Command;

fn plane(payload: &str) -> String {
    format!("name = \"Test plane\"\n[[surface]]\nname = \"Wing\"\nsort = \"wing\"\nat = [100, 0, 0]\nstations = [ {{ y = 0, chord = 200 }}, {{ y = 500, chord = 200 }} ]\n[[item]]\nname = \"Motor\"\nmass = 200\nat = [100, 0, 0]\n[[item]]\nname = \"Battery\"\nmass = 300\nat = [200, 0, 0]\n[[item]]\nname = \"Payload\"\n{payload}at = [400, 0, 0]\n")
}

fn run(plane_text: &str, sheet: &str) -> (Option<i32>, String, serde_json::Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round3-balance-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.plane"), plane_text).unwrap();
    std::fs::write(d.join("balance.txt"), sheet).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("balance").arg(Path::new("t.plane")).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

const LIMITS: &str = "Forward limit: 160 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\n";

fn results(j: &serde_json::Value) -> Vec<String> {
    j["cases"].as_array().unwrap_or_else(|| panic!("{j}")).iter().map(|c| c["result"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_front_and_the_back_limit_of_the_cg_are_held_to_the_thousandth() {
    let sheet = format!("{LIMITS}Case: Empty\nCase: At the front limit\n  add Ballast 150 g at 0 mm\nCase: Just ahead\n  add Ballast 151 g at 0 mm\nCase: Behind\n  add Ballast 150 g at 500 mm\n");
    let (code, words, j) = run(&plane("mass = 100\n"), &sheet);
    assert_eq!(results(&j), ["PASS", "PASS", "FAIL", "FAIL"], "{words}");
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("CG is ahead of the forward limit by 0.21 mm"), "{words}");
    assert!(words.contains("CG is behind the aft limit by 10 mm"), "{words}");
    // Only the case behind the aft limit, nothing ahead: the front one is not blamed.
    let c = &j["cases"][3];
    assert!(!c.to_string().contains("ahead of the forward"), "{c}");
}

#[test]
fn a_part_with_no_mass_is_said_and_no_case_that_keeps_it_passes() {
    // Payload: no mass written. The three items add up to 500 g, CG 160 mm, which would PASS 150 to 250 mm if it were the aircraft.
    let sheet = "Forward limit: 150 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\nCase: Empty\nCase: Without the payload\n  remove Payload\n";
    let (code, words, j) = run(&plane(""), sheet);
    assert_eq!(results(&j), ["Not checked", "PASS"], "{words}");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("\"Payload\" has no mass (the file of the aircraft gives none)"), "{words}");
    // A mass of 0 written is the same as none.
    let (code, _, j) = run(&plane("mass = 0\n"), sheet);
    assert_eq!((results(&j), code), (vec!["Not checked".to_string(), "PASS".to_string()], Some(5)));
    // The part kept with the case that fails by what is known: the failure is not hidden, it ends 3, and the case that keeps the
    // part is still not a PASS.
    let sheet = "Forward limit: 150 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\nCase: Empty\nCase: Heavy\n  remove Payload\n  add Ballast 400 g at 600 mm\n";
    let (code, words, j) = run(&plane(""), sheet);
    assert_eq!(results(&j), ["Not checked", "FAIL"], "{words}");
    assert_eq!(code, Some(3), "{words}");
    // With the mass written, the same sheet has nothing open.
    let (code, _, j) = run(&plane("mass = 100\n"), "Forward limit: 150 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\nCase: Empty\n");
    assert_eq!((results(&j), code), (vec!["PASS".to_string()], Some(0)));
}

/// A wing that nobody weighed is saved as `mass = 0`. The items alone are 600 g with the CG at 200 mm, inside 160 to 250 mm: without
/// the wing that is not the aircraft, so it must not PASS. The same for a body. By hand with a wing of 100 g (its middle lies in its
/// chord, 100 to 300 mm, so the CG stays inside): 700 g of 800.
#[test]
fn a_wing_or_a_body_with_no_mass_is_no_pass_until_the_sheet_says_where_its_weight_is() {
    let sheet = |line: &str| format!("Forward limit: 160 mm\nAft limit: 250 mm\nMax mass: 800 g\n{line}Case: Empty\n");
    let whole = plane("mass = 100\n");
    let zero = whole.replacen("at = [100, 0, 0]", "at = [100, 0, 0]\nmass = 0", 1);
    for p in [&whole, &zero] {
        let (code, words, j) = run(p, &sheet(""));
        assert_eq!((results(&j), code), (vec!["Not checked".to_string()], Some(5)), "{words}");
        assert!(words.contains("\"Wing\" has no mass") && words.contains("In the items: Wing"), "{words}");
        assert_eq!((results(&run(p, &sheet("In the items: wing\n")).2)), ["PASS"]);
    }
    let weighed = whole.replacen("at = [100, 0, 0]", "at = [100, 0, 0]\nmass = 100", 1);
    assert_eq!(results(&run(&weighed, &sheet("")).2), ["PASS"]);
    // Said to be in the items and weighed too: it may count twice. A name that is not there is a slip of the pen.
    let (_, words, j) = run(&weighed, &sheet("In the items: Wing\n"));
    assert!(results(&j) == ["Not checked"] && words.contains("counted twice"), "{words}");
    let (_, words, j) = run(&weighed, &sheet("In the items: Wnig\n"));
    assert!(results(&j) == ["Not checked"] && words.contains("no surface or body of that name"), "{words}");
    // A body with no mass.
    let body = format!("{weighed}\n[body]\nat = [0, 0, 0]\nlength = 500\nwidth = 50\nheight = 50\n");
    let (code, words, j) = run(&body, &sheet(""));
    assert!(results(&j) == ["Not checked"] && code == Some(5) && words.contains("\"Body\" has no mass"), "{words}");
    assert_eq!(results(&run(&body, &sheet("In the items: Body\n")).2), ["PASS"]);
}
