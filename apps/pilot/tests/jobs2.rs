//! Rows 52, 46, 47, 54, 107, 121, 126, 129, 139, 165, 166. All files are MADE BY THIS TEST. Expected values are worked by hand
//! (the landing places with python3, from the sphere of 6371008.8 m).

mod round9_common;
use round9_common::*;

fn go(cmd: &str, text: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&[cmd], &[("f.txt", text)], &[&["f.txt"], extra].concat())
}

#[test]
fn an_open_grounding_squawk_fails_its_vehicle() {
    let t = "Squawk: S1 | quad | 2026-12-01 | grounds yes | cracked arm\nSquawk: S2 | wing | 2026-12-02 | grounds no | scuffed paint\nEnd: 2\n";
    let (code, words, j) = go("squawks", t, &["--today", "2026-12-22"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "quad")["result"], "FAIL");
    assert_eq!(check(&j, "wing")["result"], "PASS");
    let closed = t.replace("End: 2", "Closed: S1 | 2026-12-05 | A. Tester | new arm\nEnd: 3");
    assert_eq!(go("squawks", &closed, &["--today", "2026-12-05"]).0, Some(0));
    // A closing that has not happened yet closes nothing.
    assert_eq!(go("squawks", &closed, &["--today", "2026-12-04"]).0, Some(3));
    assert_eq!(go("squawks", &closed, &["--vehicle", "boat", "--today", "2026-12-22"]).0, Some(5));
    assert_eq!(go("squawks", &t.replace("End: 2\n", ""), &["--today", "2026-12-22"]).0, Some(2));
}

#[test]
fn a_pack_is_retired_by_cycles_capacity_or_heat() {
    // 80 % of 5000 mAh is 4000 mAh: exactly 4000 passes, 3999 does not. 298 earlier cycles and 1 use are 299, under 300.
    let t = "Retire: cycles 300 | capacity 80 % | temperature 60 degC\nPack: A | 5000 mAh | cycles before 298\nUse: A | 2026-12-01 | 60 degC | 4000 mAh\nEnd: 3\n";
    let (code, words, _) = go("packs", t, &[]);
    assert_eq!(code, Some(0), "{words}");
    for bad in [t.replace("before 298", "before 299"), t.replace("4000 mAh", "3999 mAh"), t.replace("| 60 degC | 4", "| 61 degC | 4")] {
        let (code, words, _) = go("packs", &bad, &[]);
        assert_eq!(code, Some(3), "{words}");
        assert!(words.contains("RETIRE"), "{words}");
    }
    assert_eq!(go("packs", &t.replace("4000 mAh\n", "-\n"), &[]).0, Some(5));
    let later = t.replace("End: 3", "Use: A | 2026-12-02 | 40 degC | -\nEnd: 4").replace("before 298", "before 0");
    assert_eq!(go("packs", &later, &[]).0, Some(5));
}

#[test]
fn a_hazard_over_the_limit_fails_and_an_unaccepted_one_is_not_checked() {
    // 4x3 = 12 before, 4x2 = 8 after: at the limit of 8.
    let t = "Limit: 8\nHazard: H1 | propeller strike | 4x3 | 5 m clear | 4x2\nAccepted: H1 | A. Tester | 2026-12-01 | 4x2\nEnd: 3\n";
    let (code, words, j) = go("hazards", t, &[]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "H1")["value"], 8., 1e-9);
    assert_eq!(go("hazards", &t.replace("Limit: 8", "Limit: 7"), &[]).0, Some(3));
    assert_eq!(go("hazards", &t.replace("Accepted: H1 | A. Tester | 2026-12-01 | 4x2\nEnd: 3", "End: 2"), &[]).0, Some(5));
    assert_eq!(go("hazards", &t.replace("5 m clear", "-"), &[]).0, Some(2));
    // Accepted at 4x2, and the score is now 4x1: that acceptance is for another score.
    assert_eq!(go("hazards", &t.replace("5 m clear | 4x2", "5 m clear | 4x1"), &[]).0, Some(5));
}

#[test]
fn a_permit_holds_for_its_days_area_and_height() {
    let t = "Permit: AUTH-1 | airspace | 2026-12-01 | 2026-12-31 | 400 ft | 50.9,-1.1 50.9,-0.9 51.1,-0.9 51.1,-1.1\nEnd: 1\n";
    let ask = |date: &str, place: &str, height: &str, need: &str| go("permits", t, &["--date", date, "--place", place, "--height", height, "--need", need]).0;
    // 400 ft is 121.92 m.
    assert_eq!(ask("2026-12-22", "51.0,-1.0", "121.92 m", "airspace"), Some(0));
    assert_eq!(ask("2026-12-22", "51.0,-1.0", "122 m", "airspace"), Some(3));
    assert_eq!(ask("2027-01-01", "51.0,-1.0", "100 m", "airspace"), Some(3));
    assert_eq!(ask("2026-12-22", "51.2,-1.0", "100 m", "airspace"), Some(3));
    assert_eq!(ask("2026-12-22", "51.0,-1.0", "100 m", "range"), Some(5));
}

#[test]
fn everyone_taking_part_has_to_be_briefed() {
    let t = "Briefing: 2026-12-22 | Lead\nPart: Ana\nPart: Bo\nConditions: wind 5 m/s\nContingency: link lost, return\nHazard: road to the north\nRole: observer | Bo\nHeard: Ana\nHeard: Bo\nEnd: 9\n";
    let (code, words, _) = go("briefing", t, &[]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, _) = go("briefing", &t.replace("Heard: Bo\nEnd: 9", "End: 8"), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("not briefed: Bo"), "{words}");
    assert_eq!(go("briefing", &t.replace("Hazard: road to the north\n", "").replace("End: 9", "End: 8"), &[]).0, Some(3));
}

#[test]
fn an_accident_is_due_in_ten_calendar_days() {
    let t = "Date: 2026-12-28\nTime: 14:00 UTC\nPhone: 000\nEmail: a@example.test\nSend to: the FAA office\nPlace: field\nPilot: A. Tester\nCertificate: 000\nAircraft: N000\nWhat: hit a parked car\nSerious injury: no\nUnconscious: no\nProperty damaged: yes\nTotal loss: no\nRepair cost: 501\nEnd: 15\n";
    // 28 December and 10 days is 7 January.
    let (code, words, j) = go("accident", t, &["--today", "2027-01-07"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["due"], "2027-01-07");
    assert_eq!(go("accident", t, &["--today", "2027-01-08"]).0, Some(3));
    assert_eq!(go("accident", t, &["--today", "2027-01-20", "--sent", "2027-01-07"]).0, Some(0));
    assert_eq!(go("accident", t, &["--today", "2027-01-01", "--sent", "2027-01-02"]).0, Some(2));
    // 500 dollars does not exceed 500.
    let (code, words, j) = go("accident", &t.replace("501", "500"), &["--today", "2027-01-20"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(j["due"].is_null(), "{words}");
    assert_eq!(go("accident", &t.replace("Repair cost: 501\nEnd: 15", "End: 14"), &["--today", "2027-01-01"]).0, Some(5));
}

/// One G motor: (0.1 s x 80 N)/2 + 1.3 s x 80 N + (0.1 s x 80 N)/2 = 112 Ns, 62.5 g of propellant, 125 g in all.
const ENG: &str = "G80 29 124 7 0.0625 0.125 Test\n0.1 80\n1.4 80\n1.5 0\n";

#[test]
fn a_rocket_is_classed_and_held_against_the_site() {
    let ask = |extra: &[&str]| run(&["motorclass"], &[("m.eng", ENG)], &[&["m.eng", "--liftoff-mass", "900 g"], extra].concat());
    let (code, words, j) = ask(&["--max-impulse", "160 Ns", "--max-propellant", "125 g", "--max-mass", "1500 g"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["impulse_ns"], 112., 1e-9);
    assert_eq!(j["letter"], "G");
    // Two are 224 Ns (H) and 125 g of propellant, still a model rocket. Three are 187.5 g: high power.
    let (code, words, j) = ask(&["--motor", "G80", "--motor", "G80", "--max-propellant", "125 g", "--max-mass", "1500 g", "--max-impulse", "224 Ns"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["letter"], "H");
    assert_eq!(j["faa_class"], "Class 1, model rocket");
    let (code, words, j) = ask(&["--motor", "G80", "--motor", "G80", "--motor", "G80", "--max-propellant", "125 g"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(j["faa_class"], "Class 2, high-power rocket");
    assert_eq!(ask(&[]).0, Some(5));
    assert_eq!(ask(&["--max-impulse", "160 Ns"]).0, Some(5));
}

#[test]
fn a_landing_pattern_is_placed_behind_the_touchdown() {
    let d = folder();
    let args = ["--touchdown", "51.0,-1.0", "--heading", "270", "--height", "40 m", "--slope", "6 deg", "--radius", "75 m", "--turn", "left", "--min-radius", "75 m", "--max-slope", "6 deg", "--out", "l.waypoints"];
    let (code, words, j) = once(&d, &["landing"], &args);
    assert_eq!(code, Some(0), "{words}");
    // 40 / tan 6 deg; landing to the west, so the approach starts to the east; a left turn has its centre to the south.
    close(&j["approach_m"], 380.574578, 1e-5);
    close(&j["approach_start"][0], 51.0, 1e-7);
    close(&j["approach_start"][1], -0.9945615, 1e-6);
    close(&j["loiter_center"][0], 50.9993255, 1e-6);
    let text = std::fs::read_to_string(d.join("l.waypoints")).unwrap();
    assert!(text.starts_with("QGC WPL 110\n") && text.contains("\t31\t1\t-75\t0\t1\t") && text.lines().count() == 5, "{text}");
    // A circle tighter than the aircraft flies writes nothing.
    let mut tight = args;
    tight[9] = "1 m";
    tight[17] = "t.waypoints";
    assert_eq!(once(&d, &["landing"], &tight).0, Some(3));
    assert!(!d.join("t.waypoints").exists());
    // Never over a file that is there.
    assert_eq!(once(&d, &["landing"], &args).0, Some(2));
}

/// The example flight with MC_ROLL_P at 6.5, and changed to 7 while it ran.
fn tuned() -> Vec<u8> {
    let mut v = pilot::sample::flight(6.5, 30., false);
    let key = b"float MC_ROLL_P";
    v.extend(((1 + key.len() + 4) as u16).to_le_bytes());
    v.push(b'P');
    v.push(key.len() as u8);
    v.extend(key);
    v.extend(7f32.to_le_bytes());
    v
}

#[test]
fn what_testing_changed_is_put_back_and_the_gains_are_kept_with_their_log() {
    let d = folder();
    std::fs::write(d.join("f.ulg"), tuned()).unwrap();
    let (code, words, j) = once(&d, &["restore"], &["f.ulg", "--to", "back.param"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["restore"]["MC_ROLL_P"], 6.5, 1e-9);
    assert_eq!(std::fs::read_to_string(d.join("back.param")).unwrap(), "MC_ROLL_P,6.5\n");
    let (code, words, _) = once(&d, &["gains", "keep"], &["f.ulg", "g.txt", "--why", "less overshoot", "--date", "2026-12-22", "--vehicle", "quad", "--name", "MC_ROLL_P"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = once(&d, &["gains", "check"], &["g.txt", "f.ulg"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(check(&j, "MC_ROLL_P")["detail"], "7");
    assert!(j["notes"].to_string().contains("vehicle: quad") && j["notes"].to_string().contains("log file: f.ulg"), "{words}");
    std::fs::write(d.join("o.ulg"), pilot::sample::flight(6.5, 30., false)).unwrap();
    let (code, words, j) = once(&d, &["gains", "check"], &["g.txt", "o.ulg"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "The log")["result"], "FAIL");
}

#[test]
fn a_robot_model_is_held_against_its_parts() {
    let urdf = "<robot name=\"r\"><link name=\"arm\"><inertial><origin xyz=\"0.1 0 0\" rpy=\"0 0 1.5707963267948966\"/><mass value=\"2\"/><inertia ixx=\"0.02\" iyy=\"0.01\" izz=\"0.025\" ixy=\"0\" ixz=\"0\" iyz=\"0\"/></inertial></link></robot>";
    // A quarter turn about z swaps ixx and iyy.
    let parts = "Part: arm | 2 | com 0.1 0 0 | inertia 0.01 0.02 0.025 0 0 0\nEnd: 1\n";
    let ask = |u: &str, p: &str| run(&["urdf"], &[("m.urdf", u), ("p.txt", p)], &["m.urdf", "p.txt"]);
    let (code, words, _) = ask(urdf, parts);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(ask(urdf, &parts.replace("| 2 |", "| 2.2 |")).0, Some(3));
    // 0.04 is more than 0.02 + 0.01: no body has that.
    let (code, words, _) = ask(&urdf.replace("izz=\"0.025\"", "izz=\"0.04\""), &parts.replace("0.025", "0.04"));
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("larger than the other two"), "{words}");
    let frame = urdf.replace("</robot>", "<link name=\"frame\"/></robot>");
    assert_eq!(ask(&frame, parts).0, Some(5));
    assert_eq!(ask(&frame, &parts.replace("End: 1", "Massless: frame\nEnd: 2")).0, Some(0));
    let macros = urdf.replace("<robot name=\"r\">", "<robot name=\"r\" xmlns:xacro=\"http://www.ros.org/wiki/xacro\"><xacro:arm_link/>");
    assert_eq!(ask(&macros, parts).0, Some(2));
}

#[test]
fn a_name_with_an_umlaut_in_two_cases_is_one_vehicle() {
    let t = "Squawk: S1 | \u{c4}rger | 2026-12-01 | grounds no | paint\nSquawk: S2 | \u{e4}rger | 2026-12-02 | grounds yes | cracked arm\nEnd: 2\n";
    let (code, words, _) = go("squawks", t, &["--today", "2026-12-22"]);
    assert_eq!(code, Some(3), "{words}");
    let t = "Crash: C1 | \u{c4}rger | 2026-12-01 | a\nCrash: C2 | \u{e4}rger | 2026-12-02 | b\nEnd: 2\n";
    let (_, _, j) = go("repairs", t, &["--today", "2026-12-22"]);
    assert_eq!(j["crashes"].as_array().unwrap().len(), 2);
}
