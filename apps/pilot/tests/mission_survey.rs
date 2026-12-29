//! `pilot mission check` on a plan with a survey and with an altitude above sea level. The places are made up: 0.001 degrees of
//! latitude are 111.195 m. The home is at 400 m above sea level.

mod round9_common;
use round9_common::*;
use serde_json::{Value, json};

fn item(id: i64, command: i64, frame: i64, lat: f64, alt: f64) -> Value {
    json!({"type": "SimpleItem", "command": command, "frame": frame, "autoContinue": true, "doJumpId": id, "params": [0, 0, 0, null, lat, 20.0, alt]})
}

fn survey(kind: &str, items: Option<Vec<Value>>) -> Value {
    let mut v = json!({"type": "ComplexItem", "complexItemType": kind, "version": 5, "polygon": []});
    if let Some(items) = items {
        v["TransectStyleComplexItem"] = json!({"version": 2, "Items": items});
    }
    v
}

/// Takeoff, one waypoint at `amsl` above sea level, the survey, a landing.
fn plan(home: f64, amsl: f64, survey: Value) -> String {
    let items = json!([item(1, 22, 3, 10.0, 30.0), item(2, 16, 0, 10.001, amsl), survey, item(9, 21, 3, 10.0, 0.0)]);
    json!({"fileType": "Plan", "version": 1, "groundStation": "made up", "mission": {"items": items, "version": 2, "plannedHomePosition": [10.0, 20.0, home]}, "geoFence": {"circles": [], "polygons": [], "version": 2}, "rallyPoints": {"points": [], "version": 2}}).to_string()
}

/// Two points at `alt` above the home with the camera between them.
fn two(alt: f64) -> Value {
    survey("survey", Some(vec![item(3, 16, 3, 10.002, alt), item(4, 206, 2, 0., 0.), item(5, 16, 3, 10.003, alt)]))
}

fn ask(text: &str, more: &[&str]) -> (Option<i32>, String, Value) {
    run(&["mission"], &[("m.plan", text)], &[&["check", "m.plan"][..], more].concat())
}

const RELATIVE: [&str; 4] = ["--alt-frame", "relative", "--alt-max", "120 m"];

fn answer<'a>(j: &'a Value, name: &str) -> &'a str {
    check(j, name)["result"].as_str().unwrap()
}

#[test]
fn the_points_of_a_survey_and_a_height_above_the_sea_are_held_to_the_limit() {
    let (code, words, j) = ask(&plan(400., 505., two(90.)), &RELATIVE);
    assert_eq!(code, Some(0), "{words}");
    // 505 m above sea level are 105 m above the home: 15 m to spare.
    close(&check(&j, "Altitude limits")["margin"], 15., 1e-9);
    assert!(words.contains("item 2 is at 505 m above sea level, which is 105 m above the home with the home at 400 m"), "{words}");
    assert!(words.contains("the 3 items inside it were read, and are named 3.1 to 3.3"), "{words}");
    assert_eq!(answer(&j, "Altitude frames"), "PASS", "{words}");
    // The other way round: 90 m above the home are 490 m above sea level.
    let (code, words, _) = ask(&plan(400., 505., two(90.)), &["--alt-frame", "amsl", "--alt-max", "506 m"]);
    assert_eq!(code, Some(0), "{words}");
}

/// The home is at 30 m. Item 2 says 50 m above sea level, where 50 m above the home may have been meant: it is flown at 20 m.
#[test]
fn a_mixed_mission_tells_each_height_above_the_sea_as_a_height_above_the_home() {
    let (code, words, j) = ask(&plan(30., 50., two(90.)), &[]);
    assert!(code == Some(0) && answer(&j, "Altitude frames") == "PASS", "{words}");
    assert!(words.contains("item 2: 50 m above sea level is 20 m above the home"), "{words}");
    // Below the home it stays Not checked, with the number.
    let (code, words, _) = ask(&plan(30., 20., two(90.)), &[]);
    assert!(code == Some(5) && words.contains("item 2: 20 m above sea level is 10 m below the home"), "{words}");
    // Of seven the five lowest are told, in the order of the file, and how many more there are.
    let high: Vec<Value> = (0..6).map(|i| item(3 + i, 16, 0, 10.002 + 0.0001 * i as f64, 135. - i as f64)).collect();
    let (code, words, _) = ask(&plan(30., 50., survey("survey", Some(high))), &[]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("Look at each height: item 2: 50 m above sea level is 20 m above the home; item 3.3: 133 m above sea level is 103 m above the home; item 3.4: "), "{words}");
    assert!(words.contains("item 3.6: 130 m above sea level is 100 m above the home; and 2 more, none of them lower") && !words.contains("item 3.1: 135"), "{words}");
    // One frame for all, and nothing to compare.
    let (code, words, _) = ask(&plan(30., 50., two(90.)).replace("\"frame\":0", "\"frame\":3"), &[]);
    assert!(code == Some(0) && !words.contains("Look at each height"), "{words}");
}

/// A landing with altitude 0 above sea level is 400 m below this home, and nothing flies there. It took the place of a real height
/// among the five lowest.
#[test]
fn a_landing_is_not_among_the_heights_to_look_at() {
    // Six heights above sea level, of which the five lowest are told: item 2 and four of the survey.
    let high: Vec<Value> = (0..5).map(|i| item(3 + i, 16, 0, 10.002 + 0.0001 * i as f64, 510. + i as f64)).collect();
    for command in [21, 85] {
        let mut v: Value = serde_json::from_str(&plan(400., 505., survey("survey", Some(high.clone())))).unwrap();
        v["mission"]["items"][3]["command"] = json!(command);
        v["mission"]["items"][3]["frame"] = json!(0);
        let (code, words, _) = ask(&v.to_string(), &[]);
        assert_eq!(code, Some(0), "{words}");
        assert!(words.contains("Look at each height: item 2: 505 m above sea level is 105 m above the home; item 3.1: "), "{words}");
        assert!(words.contains("item 3.4: 513 m above sea level is 113 m above the home; and 1 more, none of them lower"), "{words}");
        assert!(!words.contains("below the home"), "{words}");
        // The only height above sea level is that of the landing: nothing to look at.
        v["mission"]["items"][1]["frame"] = json!(3);
        v["mission"]["items"][2] = two(90.);
        let (_, words, _) = ask(&v.to_string(), &[]);
        assert!(!words.contains("Look at each height"), "{words}");
    }
}

#[test]
fn a_point_too_high_fails_in_the_survey_and_above_the_sea() {
    let (code, words, j) = ask(&plan(400., 505., two(121.)), &RELATIVE);
    assert!(code == Some(3) && answer(&j, "Altitude limits") == "FAIL" && words.contains("item 3.1 is at 121 m"), "{words}");
    let (code, words, j) = ask(&plan(400., 521., two(90.)), &RELATIVE);
    assert!(code == Some(3) && answer(&j, "Altitude limits") == "FAIL" && words.contains("item 2 is at 521 m above sea level"), "{words}");
    // A place of the survey outside the fence: 10.003 is north of 10.0025.
    let (code, words, _) = ask(&plan(400., 505., two(90.)), &["--fence", "9.999,19.999 9.999,20.001 10.0025,20.001 10.0025,19.999"]);
    assert!(code == Some(3) && words.contains("item 3.3 is outside"), "{words}");
}

#[test]
fn what_cannot_be_read_or_compared_is_not_checked_by_its_name() {
    // A ground station writes 0 m for a home whose height it does not know.
    let (code, words, j) = ask(&plan(0., 505., two(90.)), &RELATIVE);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!((answer(&j, "Altitude limits"), answer(&j, "Altitude frames")), ("Not checked", "Not checked"), "{words}");
    assert!(words.contains("item(s) 2 are in another altitude frame") && words.contains("does not state the height of its home"), "{words}");
    for (kind, items) in [("StructureScan", None), ("survey", Some(vec![json!({"type": "SimpleItem", "command": 16})]))] {
        let (code, words, j) = ask(&plan(400., 505., survey(kind, items)), &RELATIVE);
        assert_eq!(code, Some(5), "{words}");
        assert!(words.contains(&format!("item(s) 3 ({kind}) are complex items")), "{words}");
        assert_eq!(j["complex_items_not_read"][0].as_str(), Some(format!("3 ({kind})").as_str()));
    }
}
