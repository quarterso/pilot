//! Rows 67, 128, 131 and 133. All files are MADE BY THIS TEST. Expected numbers are worked with python3:
//! W = 2 x 9.80665, q = 0.5 x 1.2 x V^2, sin = sink / V, CL = W cos / (q x 0.5), CD = W sin / (q x 0.5);
//! the polar is CD = 0.02 + 0.05 CL^2, tan = CD / CL, V = sqrt(2 W cos / (1.2 x 0.5 x CL)), sink = V sin.

mod round9_common;
use round9_common::*;

const GLIDE: &[&str] = &["g.csv", "--mass", "2 kg", "--area", "0.5 m2", "--density", "1.2 kg/m3", "--alt", "alt", "--tas", "tas", "--speed-band", "0.5 m/s"];

/// One glide per (airspeed, sink), each 10 s long, 20 s apart, a sample every second.
fn glides(p: &[(f64, f64)]) -> String {
    let mut text = String::from("time,alt (m),tas (m/s),thr\n");
    for (k, (v, s)) in p.iter().enumerate() {
        for i in 0..20 {
            let t = 20 * k + i;
            text += &format!("{t},{},{v},0\n", 1000. - s * i as f64);
        }
    }
    text
}

fn drag(log: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["drag"], &[("g.csv", log)], &[GLIDE, more].concat())
}

#[test]
fn a_glide_gives_its_drag_and_three_give_the_polar() {
    let one = glides(&[(15., 1.)]);
    let (code, words, j) = drag(&one, &["--glide", "0:10", "--no-motor"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["glides"][0]["cl"], 0.289920983, 1e-8);
    close(&j["glides"][0]["cd"], 0.019371160, 1e-8);
    let three = glides(&[(14.737789840959714, 1.1995925103506557), (10.428082378725192, 0.6591246291885423), (8.51341752931054, 0.5710021691554653)]);
    let all = ["--glide", "0:10", "--glide", "20:30", "--glide", "40:50", "--throttle", "thr", "--off-below", "0.05"];
    // No range typed, or one wider than the 0.6 between these CLs: no polar.
    assert_eq!(drag(&three, &all).0, Some(5));
    assert_eq!(drag(&three, &[&all[..], &["--fit-cl-range", "0.7"]].concat()).0, Some(5));
    let all = [&all[..], &["--fit-cl-range", "0.5"]].concat();
    let (code, words, j) = drag(&three, &all);
    assert_eq!(code, Some(0), "{words}");
    close(&j["fit"]["cd0"], 0.02, 1e-7);
    close(&j["fit"]["k"], 0.05, 1e-7);
}

#[test]
fn a_glide_that_cannot_be_used_is_not_checked() {
    let one = glides(&[(15., 1.)]);
    // The log ends at 19 s.
    assert_eq!(drag(&one, &["--glide", "10:30", "--no-motor"]).0, Some(5));
    // Power on, and an airspeed that moves.
    let power = one.replace("5,995,15,0\n", "5,995,15,0.5\n");
    assert_eq!(drag(&power, &["--glide", "0:10", "--throttle", "thr", "--off-below", "0.05"]).0, Some(5));
    let fast = one.replace("5,995,15,0\n", "5,995,16,0\n");
    assert_eq!(drag(&fast, &["--glide", "0:10", "--no-motor"]).0, Some(5));
    // A unit that is another one than the heading's, and a mass without kg.
    assert_eq!(drag(&one, &["--glide", "0:10", "--no-motor", "--alt-unit", "ft"]).0, Some(2));
    assert_eq!(run(&["drag"], &[("g.csv", &one)], &["g.csv", "--mass", "2 lb"]).0, Some(2));
}

#[test]
fn a_crash_is_open_until_every_part_is_repaired_and_checked() {
    let head = "Crash: C1 | hex | 2026-12-01 | hit a fence\nDamage: C1 | arm | cracked\nDamage: C1 | prop | broken\nRepair: C1 | arm | 2026-12-03 | Ann | new arm\n";
    let ask = |more: &str, n: usize| run(&["repairs"], &[("r.txt", &format!("{head}{more}End: {n}\n"))], &["r.txt", "--today", "2026-12-22"]).0;
    assert_eq!(ask("", 4), Some(3));
    let prop = "Repair: C1 | prop | 2026-12-04 | Ann | new prop\n";
    assert_eq!(ask(prop, 5), Some(3), "no check");
    assert_eq!(ask(&format!("{prop}Check: C1 | 2026-12-03 | Bo | hover | pass\n"), 6), Some(3), "a check before the last repair");
    assert_eq!(ask(&format!("{prop}Check: C1 | 2026-12-05 | Bo | hover | pass\n"), 6), Some(0));
    assert_eq!(ask(&format!("{prop}Check: C1 | 2026-12-05 | Bo | hover | pass\nCheck: C1 | 2026-12-06 | Bo | hover | fail\n"), 7), Some(3));
    assert_eq!(ask(prop, 9), Some(2), "cut");
}

#[test]
fn the_configuration_of_two_flights_is_kept_and_compared() {
    let d = folder();
    put(&d, &[("f.csv", "time,a\n0,1\n1,2\n"), ("a.param", "MC_P,6.5\nMC_D,0.1\n"), ("b.param", "MC_P,7\nMC_D,0.1\n")]);
    let record = |out: &str, params: &str, prop: &str| once(&d, &["flightconfig"], &["record", "f.csv", "--out", out, "--vehicle", "hex", "--date", "2026-12-22", "--payload", "none", "--propeller", prop, "--firmware", "1.15", "--params", params]).0;
    assert_eq!(record("1.json", "a.param", "10x4.5"), Some(0));
    assert_eq!(record("1.json", "a.param", "10x4.5"), Some(2), "never over a file");
    assert_eq!(record("2.json", "b.param", "11x4.7"), Some(0));
    let (code, words, j) = once(&d, &["flightconfig"], &["compare", "1.json", "2.json"]);
    assert_eq!(code, Some(1), "{words}");
    assert_eq!(j["different"], serde_json::json!(["propeller: 10x4.5 then 11x4.7", "MC_P: 6.5 then 7"]));
    assert_eq!(once(&d, &["flightconfig"], &["compare", "1.json", "1.json"]).0, Some(0));
}

#[test]
fn a_kept_report_that_was_changed_is_found() {
    let d = folder();
    put(&d, &[("flight.html", "<p>all held</p>\n")]);
    let (code, words, j) = once(&d, &["archive"], &["add", "flight.html", "--folder", "kept", "--date", "2026-12-22", "--vehicle", "hex", "--about", "Hover test"]);
    assert_eq!(code, Some(0), "{words}");
    let stored = j["file"].as_str().unwrap().to_string();
    let (code, words, j) = once(&d, &["archive"], &["list", "kept", "--find", "hover"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["reports"].as_array().unwrap().len(), 1);
    assert_eq!(once(&d, &["archive"], &["list", "kept", "--vehicle", "other"]).0, Some(5));
    std::fs::write(d.join("kept").join(&stored), "<p>changed</p>\n").unwrap();
    assert_eq!(once(&d, &["archive"], &["list", "kept"]).0, Some(3));
}

#[test]
fn one_vehicle_in_two_cases_is_listed_once() {
    let text = "Crash: C1 | Hex | 2026-12-01 | a\nCrash: C2 | hex | 2026-12-02 | b\nEnd: 2\n";
    let (_, _, j) = run(&["repairs"], &[("r.txt", text)], &["r.txt", "--today", "2026-12-22"]);
    assert_eq!(j["crashes"].as_array().unwrap().len(), 2);
}

#[test]
fn a_change_in_flight_and_a_telemetry_log_are_not_a_clean_answer() {
    let d = folder();
    let record = |set: &str, changed: &str| format!("{{\"kind\":\"pilot-flight-config-1\",\"vehicle\":\"hex\",\"date\":\"2026-12-22\",\"firmware\":\"1\",\"payload\":\"none\",\"propeller\":\"p\",\"settings\":{{\"MC_P\":{set}}},\"changed_in_flight\":[{changed}],\"doubts\":[]}}");
    let moved = record("6.5", "{\"name\":\"MC_P\",\"from\":6.5,\"to\":7}");
    put(&d, &[("a.json", &record("6.5", "")), ("b.json", &moved), ("f.param", "MC_P,6.5\n")]);
    assert_eq!(once(&d, &["flightconfig"], &["compare", "a.json", "b.json"]).0, Some(1));
    assert_eq!(once(&d, &["flightconfig"], &["compare", "b.json", "b.json"]).0, Some(5));
    let mut log = vec![];
    pilot::tlog::write::packet(&mut log, 1_765_000_000_000_000, false, 1, 1, 0, &[0, 0, 0, 0, 2, 3, 81, 4, 3]);
    pilot::tlog::write::packet(&mut log, 1_765_000_000_050_000, false, 1, 1, 30, &[0; 28]);
    let mut value = 6.5f32.to_le_bytes().to_vec();
    value.extend([1, 0, 0, 0]);
    value.extend(*b"MC_P\0\0\0\0\0\0\0\0\0\0\0\0");
    value.push(9);
    pilot::tlog::write::packet(&mut log, 1_765_000_000_100_000, false, 1, 1, 22, &value);
    std::fs::write(d.join("f.tlog"), &log).unwrap();
    let ask = |out: &str, more: &[&str]| once(&d, &["flightconfig"], &[&["record", "f.tlog", "--out", out, "--vehicle", "hex", "--date", "2026-12-22", "--payload", "none", "--propeller", "p", "--firmware", "4.5"], more].concat()).0;
    assert_eq!(ask("1.json", &[]), Some(5));
    assert_eq!(ask("2.json", &["--params", "f.param"]), Some(0));
    put(&d, &[("g.param", "MC_P,9\n")]);
    assert_eq!(ask("3.json", &["--params", "g.param"]), Some(5));
}
