//! The weight and balance sheet: what an engineer who signs it relies on. Mass and CG per load case, held against limits that
//! somebody wrote, and never a PASS where a limit, a mass or a place is missing.

use std::process::Command;

use pilot::plane::balance::{self, Edge, Row, Sheet};
use pilot::plane::Plane;
use quarter_report::{Answer, book, page};

/// Everything is in millimetres and grams, x from the nose to the back. The wing has no mass and starts at 100 mm with a chord
/// of 200 mm, so that 25 % MAC is 150 mm. Three items carry all the mass:
///
///   Motor    200 g at 100 mm  ->  moment  20 000
///   Battery  300 g at 200 mm  ->  moment  60 000
///   Payload  100 g at 400 mm  ->  moment  40 000
///   sum      600 g               moment 120 000   CG = 120 000 / 600 = 200 mm
const PLANE: &str = r#"
name = "Test plane"
[[surface]]
name = "Wing"
sort = "wing"
at = [100, 0, 0]
stations = [ { y = 0, chord = 200 }, { y = 500, chord = 200 } ]
[[item]]
name = "Motor"
mass = 200
at = [100, 0, 0]
[[item]]
name = "Battery"
mass = 300
at = [200, 0, 0]
[[item]]
name = "Payload"
mass = 100
at = [400, 0, 0]
"#;

const LIMITS: &str = "Forward limit: 170 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\n";

fn plane() -> Plane {
    Plane::read(PLANE).unwrap()
}

fn rows(text: &str) -> Vec<Row> {
    // The three items carry the weight of the wing too.
    let text = if text.contains("In the items") { text.to_string() } else { format!("In the items: Wing\n{text}") };
    let s = balance::read(&text).unwrap();
    balance::work(&plane(), &s).unwrap()
}

fn row(limits: &str, case: &str) -> Row {
    rows(&format!("{limits}\nCase: X\n{case}\n")).remove(0)
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-3), "{a:?} is not {b}");
}

/// Two cases worked by hand.
///
/// Empty: the aircraft as filed. 600 g, CG 120 000 / 600 = 200 mm. Margins: 200 - 170 = +30 to the forward limit, 250 - 200 = +50
/// to the aft limit, 800 - 600 = +200 g to the most.
///
/// Full payload: add a camera of 100 g at 300 mm. 700 g, moment 120 000 + 100 * 300 = 150 000, CG = 150 000 / 700 = 214.286 mm.
/// Margins: 214.286 - 170 = +44.286, 250 - 214.286 = +35.714, 800 - 700 = +100 g.
#[test]
fn two_load_cases_are_worked_out_as_by_hand() {
    let r = rows(&format!("{LIMITS}\nCase: Empty\nCase: Full payload\n  add Camera 100 g at 300 mm\n"));
    assert_eq!(r.len(), 2);
    near(r[0].mass, 600.);
    near(r[0].cg, 200.);
    near(r[0].to_forward, 30.);
    near(r[0].to_aft, 50.);
    near(r[0].to_mass, 200.);
    assert_eq!(r[0].answer(), Answer::Held);
    near(r[1].mass, 700.);
    near(r[1].cg, 150_000. / 700.);
    near(r[1].to_forward, 150_000. / 700. - 170.);
    near(r[1].to_aft, 250. - 150_000. / 700.);
    near(r[1].to_mass, 100.);
    assert_eq!(r[1].answer(), Answer::Held);
}

/// Ballast of 150 g at 500 mm: 750 g, moment 120 000 + 75 000 = 195 000, CG 260 mm: 10 mm behind the aft limit of 250.
#[test]
fn a_cg_behind_the_aft_limit_fails_by_the_right_amount() {
    let r = row(LIMITS, "add Ballast 150 g at 500 mm");
    near(r.cg, 260.);
    near(r.to_aft, -10.);
    assert_eq!(r.answer(), Answer::Crossed);
    assert_eq!(r.fails, vec!["CG is behind the aft limit by 10 mm".to_string()]);
    assert_eq!(r.word(), "FAIL: CG is behind the aft limit by 10 mm");
    // And the other side: removing the payload moves the CG to 80 000 / 500 = 160 mm, 10 mm ahead of 170.
    let f = row(LIMITS, "remove Payload");
    near(f.cg, 160.);
    near(f.to_forward, -10.);
    assert_eq!(f.fails, vec!["CG is ahead of the forward limit by 10 mm".to_string()]);
}

/// A bag of 300 g at 200 mm keeps the CG at 200 but makes 900 g, 100 g over 800.
#[test]
fn a_mass_over_the_most_fails_by_the_right_amount() {
    let r = row(LIMITS, "add Bag 300 g at 200 mm");
    near(r.mass, 900.);
    near(r.cg, 200.);
    near(r.to_mass, -100.);
    assert_eq!(r.answer(), Answer::Crossed);
    assert_eq!(r.fails, vec!["over the maximum mass by 100 g".to_string()]);
    assert_eq!(r.cg_answer, Answer::Held);
}

/// Removing an item takes the mass and place that the aircraft file has: without the motor, 400 g with moment 100 000, CG 250 mm,
/// exactly on the aft limit. On the limit holds. The name is found in any case of letters.
#[test]
fn removing_an_item_takes_its_mass_and_place() {
    let r = row(LIMITS, "remove motor");
    near(r.mass, 400.);
    near(r.cg, 250.);
    near(r.to_aft, 0.);
    assert_eq!(r.answer(), Answer::Held);
}

#[test]
fn a_missing_aft_limit_is_never_a_pass() {
    let r = row("Forward limit: 170 mm\nMax mass: 800 g\n", "");
    assert_eq!(r.cg_answer, Answer::NotChecked("no aft limit is set".into()));
    assert!(matches!(r.answer(), Answer::NotChecked(_)), "{:?}", r.answer());
    near(r.to_forward, 30.);
    assert!(r.to_aft.is_none());
    // A limit that is empty on its line is not set either.
    let e = row("Forward limit: 170 mm\nAft limit:\nMax mass: 800 g\n", "");
    assert_eq!(e.cg_answer, Answer::NotChecked("no aft limit is set".into()));
    // What is crossed is crossed, whatever else is missing.
    let f = row("Forward limit: 210 mm\nMax mass: 800 g\n", "");
    assert_eq!(f.answer(), Answer::Crossed);
    // No maximum mass: the mass is not checked, and the case is not a PASS.
    let m = row("Forward limit: 170 mm\nAft limit: 250 mm\n", "");
    assert_eq!(m.mass_answer, Answer::NotChecked("no maximum mass is set".into()));
    assert!(matches!(m.answer(), Answer::NotChecked(_)));
    // No limit at all.
    assert!(matches!(row("", "").answer(), Answer::NotChecked(_)));
}

#[test]
fn an_item_without_a_position_or_a_mass_is_not_checked() {
    let r = row(LIMITS, "add Camera 100 g");
    near(r.mass, 700.);
    assert!(r.cg.is_none());
    assert_eq!(r.mass_answer, Answer::Held);
    assert_eq!(r.cg_answer, Answer::NotChecked("\"Camera\" has no position".into()));
    assert!(matches!(r.answer(), Answer::NotChecked(_)));
    let m = row(LIMITS, "add Camera at 300 mm");
    assert!(m.mass.is_none() && m.cg.is_none());
    assert!(matches!(m.answer(), Answer::NotChecked(w) if w.contains("has no mass")));
}

#[test]
fn an_item_that_the_plane_does_not_have_is_not_checked() {
    let r = row(LIMITS, "remove Winch");
    assert!(r.mass.is_none() && r.cg.is_none());
    assert_eq!(r.answer(), Answer::NotChecked("\"Winch\" is not an item of the aircraft".into()));
    let twice = row(LIMITS, "remove Motor\nremove Motor");
    assert!(matches!(twice.answer(), Answer::NotChecked(w) if w.contains("removed twice")));
}

/// The chord is 200 mm from 100 mm, so 25 % MAC is 150 mm and 50 % MAC is 200 mm. A CG of 200 mm is 50 % MAC.
#[test]
fn limits_in_percent_of_the_chord_are_worked_out_from_the_wing() {
    let m = balance::mac(&plane()).unwrap();
    assert!((m.nose - 100.).abs() < 1e-6 && (m.chord - 200.).abs() < 1e-6, "{m:?}");
    let r = row("Forward limit: 25 % MAC\nAft limit: 60 % MAC\nMax mass: 800 g\n", "");
    near(r.forward, 150.);
    near(r.aft, 220.);
    near(r.cg_mac, 50.);
    near(r.to_forward, 50.);
    near(r.to_aft, 20.);
    assert_eq!(r.answer(), Answer::Held);
}

#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    for (text, says) in [
        ("Forward limit: 170\nCase: A\n", "line 1: \"170\" needs a unit"),
        ("Case: A\nlift 3 kg\n", "line 2: cannot read"),
        ("add Camera 1 g at 1 mm\n", "line 1: \"add\" comes before the first Case:"),
        ("Aft limit: 100 mm\nForward limit: 200 mm\nCase: A\n", "the forward limit is behind the aft limit"),
        ("Aft limit: 1 mm\nAft limit: 2 mm\nCase: A\n", "line 2: the aft limit is written twice"),
        ("Max mass: 0 g\nCase: A\n", "must be more than 0"),
        ("Forward limit: 170 mm\n", "no load case"),
        ("Case: A\nCase: a\n", "written twice"),
        ("Case: A\nadd Camera 1 g at 3 ft\n", "not a length"),
    ] {
        let e = balance::read(text).unwrap_err();
        assert!(e.contains(says), "{text:?}: {e}");
    }
    // Limits that cannot both be true once the chord is known.
    let s = balance::read("Forward limit: 90 % MAC\nAft limit: 100 mm\nCase: A\n").unwrap();
    assert!(balance::work(&plane(), &s).unwrap_err().contains("behind the aft limit"));
}

fn made(limits: &str, names: &str) -> (Sheet, Vec<Row>, quarter_report::Report) {
    let text = format!("{limits}{names}\nCase: Empty\nCase: Ballast\n  add Ballast 150 g at 500 mm\nCase: Bag\n  add Bag 300 g at 200 mm\nCase: Unknown\n  remove Winch\n");
    balance::make(&plane(), PLANE.as_bytes(), "plane.plane", &text, "balance.txt", "").unwrap()
}

#[test]
fn the_report_starts_with_the_worst_margin_in_the_shared_words_and_ends_with_the_names() {
    let (s, rows, r) = made(LIMITS, "Weighed by: Ana Ruiz | 2026-12-18\nApproved by: Cy Doe\n");
    // Worst of all: the bag, -100 g of 800 = -12.5 %.
    assert_eq!(r.summary, "Worst margin: Bag Mass, -100 g (-12.5 %).");
    assert_eq!(r.headline(), "2 of 8 checks failed, 2 not checked. Worst: Bag mass: 900 g, limit ≤ 800 g");
    assert_eq!(r.result(), "2 FAILED: Ballast CG; Bag mass. 2 Not checked: Unknown Mass; Unknown CG. 4 PASS.");
    assert_eq!(r.exit_code(), 3);
    assert_eq!(rows.len(), 4);
    let p = page::page(&r);
    let (at_summary, at_open) = (p.find(&r.summary).unwrap(), p.find("<h2>Not checked</h2>").unwrap());
    assert!(at_summary < at_open && p.find("<h2>").unwrap() > at_summary, "the worst margin does not stand first");
    assert!(p.contains(&r.headline().replace("≤", "&le;")) || p.contains(&r.headline()), "the headline is not on the page");
    // The table of cases, with the failing words, and what was not checked with its reason.
    assert!(p.contains("CG is behind the aft limit by 10 mm") && p.contains("over the maximum mass by 100 g"));
    assert!(p.contains("is not an item of the aircraft"));
    // The block: names and dates where they are written, empty lines where they are not.
    assert!(p.contains("<tr><td>Weighed by</td><td>Ana Ruiz</td><td class=\"fill\"></td><td>2026-12-18</td></tr>"), "{p}");
    assert!(p.contains("<tr><td>Checked by</td><td class=\"fill\"></td><td class=\"fill\"></td><td class=\"fill\"></td></tr>"));
    assert!(p.contains("<tr><td>Approved by</td><td>Cy Doe</td><td class=\"fill\"></td><td class=\"fill\"></td></tr>"));
    assert_eq!(s.names[0], ("Ana Ruiz".to_string(), "2026-12-18".to_string()));
    // Excel carries the same.
    let bytes = book::book(&r).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut all = String::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut t = String::new();
        let _ = std::io::Read::read_to_string(&mut f, &mut t);
        all += &t;
    }
    for want in ["Weighed by", "Checked by", "Approved by", "Ana Ruiz", "2026-12-18", "Worst margin"] {
        assert!(all.contains(want), "{want} is not in the workbook");
    }
}

#[test]
fn all_pass_is_all_pass_and_nothing_else_is() {
    let text = format!("{LIMITS}Case: Empty\nCase: Full\n  add Camera 100 g at 300 mm\n");
    let s = balance::read(&text).unwrap();
    let r = balance::report(&plane(), &s, &balance::work(&plane(), &s).unwrap(), vec![], "");
    assert_eq!(r.result(), "All 4 checks PASS.");
    assert_eq!(r.exit_code(), 0);
    let none = balance::read("Forward limit: 170 mm\nMax mass: 800 g\nCase: Empty\n").unwrap();
    let r = balance::report(&plane(), &none, &balance::work(&plane(), &none).unwrap(), vec![], "");
    assert_eq!(r.exit_code(), 5);
    assert!(!r.result().contains("All"), "{}", r.result());
}

#[test]
fn names_and_dates_survive_save_and_reopen() {
    let file = format!("# kept by hand\n{LIMITS}Weighed by: Ana Ruiz | 2026-12-18\n\nCase: Empty\nCase: Full\n  add Camera 100 g at 300 mm\n");
    let s = balance::read(&file).unwrap();
    let mut names = s.names.clone();
    names[1].0 = "Ben Lee".into();
    let saved = balance::with_names(&file, &names);
    let back = balance::read(&saved).unwrap();
    assert_eq!(back.names, names);
    assert_eq!(back.names[0], ("Ana Ruiz".to_string(), "2026-12-18".to_string()));
    // The rest is as it was: the limits, the comment, the cases.
    assert_eq!((back.forward, back.aft, back.most), (Some(Edge::Mm(170.)), Some(Edge::Mm(250.)), Some(800.)));
    assert_eq!(back.cases, s.cases);
    assert!(saved.starts_with("# kept by hand\n"));
    // The same names again change nothing, and a file without role lines gets them before the first case.
    assert_eq!(balance::with_names(&saved, &names), saved);
    let bare = balance::with_names(&format!("{LIMITS}\nCase: Empty\n"), &names);
    assert!(bare.find("Weighed by:").unwrap() < bare.find("Case:").unwrap());
    assert_eq!(balance::read(&bare).unwrap().names, names);
}

fn run(dir: &std::path::Path, args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("balance").args(args).current_dir(dir).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn the_command_ends_with_the_numbers_of_every_quarter_command() {
    let dir = std::env::temp_dir().join(format!("pilot-balance-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.plane"), PLANE).unwrap();
    let write = |text: &str| std::fs::write(dir.join("balance.txt"), text).unwrap();
    // 0: all PASS.
    write(&format!("{LIMITS}Case: Empty\nCase: Full\n  add Camera 100 g at 300 mm\n"));
    let (code, out, _) = run(&dir, &["t.plane"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("All 4 checks PASS.") && out.contains("Full") && out.contains("214.29"), "{out}");
    // 3: a case fails.
    write(&format!("{LIMITS}Case: Empty\nCase: Ballast\n  add Ballast 150 g at 500 mm\n"));
    let (code, out, _) = run(&dir, &["t.plane"]);
    assert_eq!(code, Some(3), "{out}");
    assert!(out.contains("FAIL: CG is behind the aft limit by 10 mm"), "{out}");
    // 5: something is not checked, and nothing failed.
    write("Forward limit: 170 mm\nMax mass: 800 g\nCase: Empty\n");
    let (code, out, _) = run(&dir, &["t.plane", "--json"]);
    assert_eq!(code, Some(5), "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["cases"][0]["result"], "Not checked");
    assert_eq!(j["exit"], 5);
    // 2: bad input, each way.
    write("Forward limit: nonsense\nCase: Empty\n");
    assert_eq!(run(&dir, &["t.plane"]).0, Some(2));
    assert_eq!(run(&dir, &["missing.plane"]).0, Some(2));
    assert_eq!(run(&dir, &["t.plane", "--nonsense"]).0, Some(2));
    std::fs::remove_file(dir.join("balance.txt")).unwrap();
    let (code, _, said) = run(&dir, &["t.plane"]);
    assert_eq!(code, Some(2));
    assert!(said.contains("balance.txt"), "{said}");
    // A report that is there already is not written over.
    write(&format!("{LIMITS}Case: Empty\n"));
    let page = dir.join("w.html");
    assert_eq!(run(&dir, &["t.plane", "--to", "w.html"]).0, Some(0));
    assert!(std::fs::read_to_string(&page).unwrap().contains("Weighed by"));
    assert_eq!(run(&dir, &["t.plane", "--to", "w.html"]).0, Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The example aircraft of the app has a wing and items, so a sheet written for it works.
#[test]
fn the_example_aircraft_can_be_weighed_in_percent_of_its_chord() {
    let p = Plane::read(pilot::plane::doc::FIRST).unwrap();
    let w = pilot::plane::study::weigh(&p);
    let m = balance::mac(&p).unwrap();
    let at = (w.at[0] * 1e3 - m.nose) / m.chord * 100.;
    let text = format!("Forward limit: {:.1} % MAC\nAft limit: {:.1} % MAC\nMax mass: {:.0} g\nCase: Empty\n", at - 5., at + 5., w.mass * 1e3 + 500.);
    let r = balance::work(&p, &balance::read(&text).unwrap()).unwrap();
    near(r[0].cg_mac, at);
    assert_eq!(r[0].answer(), Answer::Held, "{:?}", r[0]);
}
