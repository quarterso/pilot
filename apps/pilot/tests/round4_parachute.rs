//! Round 4, row 146: `pilot parachute`. By hand, with m g = 2 * 9.80665 = 19.6133 N, rho 1.225 kg/m3 (sea level), Cd 1.5:
//!   Rate 5 m/s: A = 2 m g / (rho Cd v^2) = 39.2266 / (1.225 * 1.5 * 25) = 0.853912 m2, D = sqrt(4 A / pi) = 1.04271 m.
//!   Energy 75 J: v = sqrt(2 * 75 / 2) = 8.66025 m/s, A = 39.2266 / (1.225 * 1.5 * 75) = 0.284637, D = 0.60201 m.
//!   Energy 25 J: v = 5 m/s: the same D = 1.04271 as the rate of 5 m/s.
//!   D = 1.0 m: A = pi/4, v = sqrt(39.2266 / (1.225 * 1.5 * 0.785398)) = 5.21353 m/s, E = 1/2 * 2 * v^2 = 27.1809 J.
//!   D = 0.8 m: v = 6.51691 m/s, E = 42.4701 J.
//!   At 1500 m (ISA): rho = 1.225 * (1 - 2.25577e-5 * 1500)^4.25588 = 1.05807, D for 5 m/s = 1.12195 m.

use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("parachute").args(args).args(extra).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

fn close(a: &serde_json::Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < tol, "{a} is not {b}");
}

const BASE: [&str; 6] = ["--mass", "2 kg", "--density", "1.225 kg/m3", "--cd", "1.5"];

fn with<'a>(more: &[&'a str]) -> Vec<&'a str> {
    BASE.iter().chain(more.iter()).copied().collect()
}

#[test]
fn the_diameter_for_a_rate_and_for_an_energy_and_the_one_that_rules() {
    let (code, words, j) = run(&with(&["--rate", "5 m/s"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["required_diameter_m"], 1.04271, 1e-5);
    let (_, _, j) = run(&with(&["--energy", "75 J"]));
    close(&j["required_diameter_m"], 0.60201, 1e-5);
    // Both: the larger rules. 9 m/s is weaker than 25 J (5 m/s), so the energy rules.
    let (_, words, j) = run(&with(&["--rate", "9 m/s", "--energy", "25 J"]));
    close(&j["required_diameter_m"], 1.04271, 1e-5);
    assert_eq!(j["ruled_by"], "the landing energy limit", "{words}");
    assert!(words.contains("1.0427 m"), "{words}");
    // And the other way: 75 J (8.66 m/s) is weaker than 5 m/s.
    let (_, _, j) = run(&with(&["--rate", "5 m/s", "--energy", "75 J"]));
    assert_eq!(j["ruled_by"], "the descent rate limit");
}

#[test]
fn a_given_diameter_is_checked_against_both_limits() {
    let (code, words, j) = run(&with(&["--rate", "5 m/s", "--energy", "75 J", "--diameter", "1.0 m"]));
    assert_eq!(code, Some(3), "{words}");
    let c = j["checks"].as_array().unwrap();
    assert_eq!((c[0]["name"].as_str(), c[0]["result"].as_str()), (Some("Descent rate"), Some("FAIL")), "{words}");
    close(&c[0]["value"], 5.21353, 1e-4);
    close(&c[0]["margin"], 5. - 5.21353, 1e-4);
    assert_eq!((c[1]["name"].as_str(), c[1]["result"].as_str()), (Some("Landing energy"), Some("PASS")), "{words}");
    close(&c[1]["value"], 27.1809, 1e-3);
    close(&c[1]["margin"], 75. - 27.1809, 1e-3);
    // 0.8 m fails both against 5 m/s and 25 J: 6.517 m/s and 42.47 J.
    let (code, _, j) = run(&with(&["--rate", "5 m/s", "--energy", "25 J", "--diameter", "0.8 m"]));
    assert_eq!(code, Some(3));
    assert!(j["checks"].as_array().unwrap().iter().all(|c| c["result"] == "FAIL"), "{j}");
    close(&j["landing_energy_j"], 42.4701, 1e-3);
    // The canopy that is big enough passes both.
    let (code, words, _) = run(&with(&["--rate", "5 m/s", "--energy", "75 J", "--diameter", "1.2 m"]));
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn the_diameter_that_was_asked_for_meets_its_limit_exactly_and_holds() {
    let (_, _, j) = run(&with(&["--rate", "5 m/s"]));
    let d = j["required_diameter_m"].as_f64().unwrap();
    let text = format!("{d} m");
    let (code, words, _) = run(&with(&["--rate", "5 m/s", "--diameter", &text]));
    assert_eq!(code, Some(0), "{words}");
    // A hair smaller is beyond it.
    let text = format!("{} m", d * 0.999);
    let (code, _, _) = run(&with(&["--rate", "5 m/s", "--diameter", &text]));
    assert_eq!(code, Some(3));
}

#[test]
fn air_from_altitude_is_the_standard_atmosphere_and_is_stated() {
    let (code, words, j) = run(&["--mass", "2000 g", "--altitude", "1500 m", "--cd", "1.5", "--rate", "5 m/s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["air_density_kg_m3"], 1.05807, 1e-4);
    close(&j["required_diameter_m"], 1.12195, 1e-4);
    assert!(words.contains("standard atmosphere at 1500 m") && words.contains("weather not corrected"), "{words}");
    // Feet and pounds: 4921.26 ft is 1500 m; 4.409245 lb is 2 kg.
    let (_, _, k) = run(&["--mass", "4.40924524 lb", "--altitude", "4921.259842519685 ft", "--cd", "1.5", "--rate", "16.404199475 ft/s"]);
    close(&k["required_diameter_m"], 1.12195, 1e-4);
}

#[test]
fn what_is_not_stated_is_refused_and_never_assumed() {
    let bad = |args: &[&str], said: &str| {
        let (code, words, _) = run(args);
        assert_eq!(code, Some(2), "{args:?}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    bad(&["--mass", "2 kg", "--density", "1.2 kg/m3", "--rate", "5 m/s"], "--cd");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--rate", "5 m/s"], "say the air");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--altitude", "0 m", "--rate", "5 m/s"], "not both");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3"], "give a limit");
    bad(&["--mass", "2", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5 m/s"], "no unit");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2", "--rate", "5 m/s"], "kg/m3");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5"], "no unit");
    bad(&["--mass", "0 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5 m/s"], "above 0");
    bad(&["--mass", "nan kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5 m/s"], "number");
    bad(&["--mass", "2 kg", "--cd", "0", "--density", "1.2 kg/m3", "--rate", "5 m/s"], "drag coefficient");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--altitude", "20000 m", "--rate", "5 m/s"], "11000");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "-5 m/s"], "above 0");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5 m/s", "--diameter", "0 m"], "above 0");
    bad(&["--mass", "2 kg", "--cd", "1.5", "--density", "1.2 kg/m3", "--rate", "5 m/s", "--chute"], "not an option");
}
