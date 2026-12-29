//! Rows 34 and 35, plans of performance and stability tests, for the example aircraft. What is planned is compared with what
//! `pilot plane` calculates, and sums are done again here. A doublet of frequency w and half length T has the spectrum
//! 4 sin^2(w T / 2) / w, which is largest at w T = 2.3312 (python3).

mod round9_common;
use round9_common::*;
use serde_json::Value;

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}

#[test]
fn row_34_the_performance_tests_are_planned_with_what_to_expect() {
    let d = folder();
    put(&d, &[("a.plane", pilot::plane::doc::FIRST)]);
    let (_, _, plane) = once(&d, &["plane"], &["a.plane"]);
    let stall = number(&plane["stall_m_s"]);
    let base = ["performance", "a.plane", "--stall-margin", "1.3", "--hold", "60 s", "--climb-height", "50 m", "--takeoff-margin", "1.2", "--highest-speed"];
    let ask = |top: &str, more: &[&str]| once(&d, &["testplan"], &[&base[..], &[top], more].concat());
    let (code, words, j) = ask("20 m/s", &["--out", "plan.txt", "--points", "points.txt", "--tolerance", "speed 0.05 m/s | altitude 15 m | weight 0.1 kg | cg 0.005 m"]);
    assert_eq!(code, Some(0), "{words}");
    let rows = j["points"].as_array().unwrap();
    let row = |name: &str| rows.iter().find(|r| r["point"] == name).unwrap_or_else(|| panic!("no {name}: {words}"));
    // Five even speeds from 1.3 times the stall speed to 20 m/s, each with a power between those of its neighbors.
    let speeds = plane["speeds"].as_array().unwrap();
    let mut joule = 0.;
    for i in 0..5 {
        let r = row(&format!("level-{}", i + 1));
        let v = 1.3 * stall + (20. - 1.3 * stall) * f64::from(i) / 4.;
        close(&r["speed_m_s"], v, 1e-6);
        let k = speeds.windows(2).position(|w| number(&w[0]["speed_m_s"]) <= v + 1e-9 && v <= number(&w[1]["speed_m_s"]) + 1e-9).unwrap();
        let (a, b, p) = (number(&speeds[k]["power_w"]), number(&speeds[k + 1]["power_w"]), number(&r["power_w"]));
        assert!(a.min(b) - 1e-6 <= p && p <= a.max(b) + 1e-6, "{a} {p} {b}");
        joule += 2. * p * 60.;
    }
    // 50 m at the climb rate, both ways at the 420 W of the file.
    for i in 1..=3 {
        let r = row(&format!("climb-{i}"));
        let time = 50. / number(&r["climb_m_s"]);
        close(&r["time_s"], time, 1e-9);
        joule += 2. * 420. * time;
    }
    // 80 % of 89 Wh can be used.
    let sum = rows.iter().find(|r| r["energy_wh"].is_number()).unwrap();
    close(&sum["energy_wh"], joule / 3600., 1e-6);
    close(&sum["flights"], (joule / 3600. / 71.2).ceil(), 0.);
    let e = row("endurance");
    close(&e["speed_m_s"], number(&plane["longest"]["speed_m_s"]).clamp(1.3 * stall, 20.), 1e-6);
    close(&e["time_s"], 71.2 * 3600. / number(&e["power_w"]), 1e-6);
    close(&row("takeoff")["speed_m_s"], 1.2 * stall, 1e-6);
    let page = std::fs::read_to_string(d.join("plan.txt")).unwrap();
    assert!(["LEVEL SPEED", "CLIMB", "ENDURANCE AND RANGE", "TAKE-OFF", "Approved by"].iter().all(|x| page.contains(x)), "{page}");

    // The points go to the check of what was flown: all of them, and then all but one.
    let points = std::fs::read_to_string(d.join("points.txt")).unwrap();
    let flown: Vec<String> = points.lines().filter(|l| l.starts_with("Point: ")).map(|l| l.replace("Point: ", "Flown: f-")).collect();
    assert!(flown.len() >= 5, "{points}");
    for (n, code) in [(flown.len(), 0), (flown.len() - 1, 3)] {
        put(&d, &[("record.txt", &format!("{}\nEnd: {n}\n", flown[..n].join("\n")))]);
        let (is, words, _) = once(&d, &["testpoints"], &["points.txt", "--record", "record.txt"]);
        assert_eq!(is, Some(code), "{words}");
    }

    // Faster than it can fly, and slower than the margin to the stall: a FAIL, and no plan is written.
    for top in ["200 m/s", "5 m/s"] {
        let (code, words, _) = ask(top, &[]);
        assert_eq!(code, Some(3), "{top}: {words}");
        assert_eq!(ask(top, &["--out", "no.txt"]).0, Some(2));
        assert!(!d.join("no.txt").exists());
    }
    assert_eq!(ask("20", &[]).0, Some(2));
    assert_eq!(ask("20 m/s", &["--points", "p.txt"]).0, Some(2));
    assert_eq!(once(&d, &["testplan"], &["performance", "a.plane", "--highest-speed", "20 m/s"]).0, Some(2));
}

#[test]
fn row_35_the_stability_tests_are_planned_for_each_loading() {
    let d = folder();
    // The second loading has its battery 20 mm farther back.
    let first = pilot::plane::doc::FIRST;
    let aft = first.replace("at = [270, 0, 0]", "at = [290, 0, 0]");
    assert_ne!(aft, first);
    put(&d, &[("fwd.plane", first), ("aft.plane", aft.as_str())]);
    let (_, _, plane) = once(&d, &["plane"], &["fwd.plane"]);
    let (stall, cruise) = (number(&plane["stall_m_s"]), number(&plane["cruise"]["speed_m_s"]));
    // Speeds close to that of the longest range.
    let (margin, top) = (format!("{:.4}", 0.95 * cruise / stall), format!("{:.4} m/s", 1.05 * cruise));
    let ask = |files: &[&str], double: &str, more: &[&str]| once(&d, &["testplan"], &[&["stability"][..], files, &["--stall-margin", margin.as_str(), "--highest-speed", top.as_str(), "--min-double", double], more].concat());
    let (code, words, j) = ask(&["fwd.plane", "aft.plane"], "0.001 s", &["--out", "plan.txt"]);
    assert_eq!(code, Some(0), "{words}");
    let rows = j["maneuvers"].as_array().unwrap();
    // For each loading 5 static speeds, and 5 motions at 3 speeds.
    for file in ["fwd.plane", "aft.plane"] {
        assert_eq!(rows.iter().filter(|r| r["file"] == file && r["maneuver"] == "static").count(), 5);
        for name in ["Short period", "Phugoid", "Dutch roll", "Roll", "Spiral"] {
            assert_eq!(rows.iter().filter(|r| r["file"] == file && r["maneuver"] == name).count(), 3, "{name}: {words}");
        }
    }
    // The motions at the middle speed are those of `pilot plane` for a file that names that speed.
    let r = rows.iter().filter(|r| r["file"] == "fwd.plane" && r["maneuver"] == "Short period").nth(1).unwrap();
    let v = number(&r["speed_m_s"]);
    put(&d, &[("mid.plane", &first.replace("speed = 0", &format!("speed = {v}")))]);
    let (_, _, mid) = once(&d, &["plane"], &["mid.plane"]);
    let m = mid["modes"].as_array().unwrap().iter().find(|m| m["name"] == "Short period").unwrap();
    close(&r["period_s"], number(&m["period_s"]), 1e-6);
    close(&r["half_length_s"], 2.3312 / number(&m["real_1_s"]).hypot(number(&m["imaginary_rad_s"])), 1e-6);
    let page = std::fs::read_to_string(d.join("plan.txt")).unwrap();
    assert!(page.contains("LOADING 2: aft.plane") && page.contains("rudder doublet") && page.contains("bank 10 degrees"), "{page}");
    // An elevator that is enough at the speed of the longest range, and not at one end of the plan.
    let still: Vec<f64> = rows.iter().filter(|r| r["file"] == "fwd.plane" && r["maneuver"] == "static").map(|r| number(&r["elevator_deg"]).abs()).collect();
    // The middle of the five speeds is that of the longest range.
    let travel = (still[2] + still[0].max(still[4])) / 2.;
    let short = first.replace("from = 0, to = 1, travel = 20 }", &format!("from = 0, to = 1, travel = {travel:.6} }}"));
    assert_ne!(short, first);
    put(&d, &[("short.plane", short.as_str())]);
    let (code, words, j) = ask(&["short.plane"], "0.001 s", &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(j["checks"].as_array().unwrap().iter().any(|c| c["result"] == "FAIL" && c["name"].as_str().unwrap().starts_with("short.plane: elevator at")), "{words}");
    // The time in which a motion may double: a very long one fails exactly when a motion grows.
    let grows = rows.iter().any(|r| r["file"] == "fwd.plane" && r["grows"] == true);
    assert_eq!(ask(&["fwd.plane"], "1000000 s", &[]).0, Some(if grows { 3 } else { 0 }));
    // The battery far back: unstable, so no plan is written.
    put(&d, &[("bad.plane", &first.replace("at = [270, 0, 0]", "at = [1000, 0, 0]"))]);
    assert_eq!(ask(&["bad.plane"], "1 s", &[]).0, Some(3));
    assert_eq!(ask(&["bad.plane"], "1 s", &["--out", "no.txt"]).0, Some(2));
    assert!(!d.join("no.txt").exists());
    assert_eq!(ask(&["fwd.plane", "fwd.plane"], "1 s", &[]).0, Some(2));
}
