//! Row 62, designs compared with requirements. The design is the example aircraft; the second one has a camera 200 g
//! heavier. The masses of its file add up to 2460 g (420 + 780 + 95 + 55 + 560 + 190 + 120 + 240), the wing is 2 m wide,
//! and its area is 2 (550 x 240 + 450 x 200) = 444000 mm2 = 44.4 dm2.

mod round9_common;
use round9_common::*;

#[test]
fn each_design_is_held_to_each_requirement() {
    let light = pilot::plane::doc::FIRST;
    let heavy = light.replace("mass = 240", "mass = 440");
    let need = "Require: mass <= 2.5 kg\nRequire: span <= 2000 mm\nRequire: wing area >= 40 dm2\nEnd: 3\n";
    let files = [("r.txt", need), ("a.plane", light), ("b.plane", heavy.as_str())];
    let (code, words, j) = run(&["require"], &files, &["r.txt", "a.plane"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "a.plane: mass <= 2.5 kg")["value"], 2.46, 1e-9);
    close(&check(&j, "a.plane: wing area >= 40 dm2")["value"], 44.4, 1e-6);
    let (code, words, j) = run(&["require"], &files, &["r.txt", "a.plane", "b.plane"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "b.plane: mass <= 2.5 kg")["value"], 2.66, 1e-9);
    assert_eq!(check(&j, "b.plane: mass <= 2.5 kg")["result"], "FAIL");
    assert_eq!(j["meet_all"], serde_json::json!(["a.plane"]));
}

#[test]
fn a_cut_list_or_an_unknown_quantity_is_refused_and_missing_data_is_not_a_pass() {
    let a = pilot::plane::doc::FIRST;
    for need in ["Require: mass <= 2.5 kg\n", "Require: mass <= 2.5 kg\nEnd: 2\n", "Require: color <= 2 kg\nEnd: 1\n", "Require: mass <= 2.5\nEnd: 1\n", "Require: mass <= 2.5 m\nEnd: 1\n", "Require: mass <= 2,5 kg\nEnd: 1\n"] {
        assert_eq!(run(&["require"], &[("r.txt", need), ("a.plane", a)], &["r.txt", "a.plane"]).0, Some(2), "{need}");
    }
    let flat = a.replace("battery = 89", "battery = 0");
    let (code, words, _) = run(&["require"], &[("r.txt", "Require: range >= 1 m\nEnd: 1\n"), ("a.plane", flat.as_str())], &["r.txt", "a.plane"]);
    assert_eq!(code, Some(5), "{words}");
}
