//! Round 9, row 87: `pilot flutter`. The fin is made up: shear modulus 2.6 GPa, root chord 150 mm, tip chord 75 mm, span 100 mm, thickness
//! 3 mm. THE FORMULA is the one that rocketry takes from NACA TN 4197, as I recall it (the report was not opened):
//!   Vf = a sqrt(G / (1.337 AR^3 P (lambda + 1) / ((AR + 2) (t/c)^3))).
//! The report's own form is G / (39.3 AR^3 / ((t/c)^3 (AR + 2)) x (lambda + 1) / 2 x P / P0) with G in psi. 39.3 / 14.696 / 2 is 1.337,
//! so the halving of (lambda + 1) is already in that number and is not done a second time.
//! Worked by hand and a second way (python3, a separate script that holds the same standard atmosphere): area (150 + 75) / 2 x 100 mm =
//!   0.01125 m2, AR = 0.01 / 0.01125 = 0.88889, lambda 0.5, t/c 0.02. Flutter speed: at sea level (288.15 K, 101325 Pa, a = 340.294 m/s)
//!   220.80582 m/s; at 1500 m (278.4 K, 84555.99 Pa, 334.487 m/s) 237.58658 m/s; at 12000 m (216.65 K, 19330.38 Pa, 295.069 m/s) 438.34759 m/s.
//! The simulation: speed 0 60 150 250 300 260 200 150 100 50 0 m/s and altitude 0 30 150 400 800 1250 1600 1800 1900 1950 1950 m at 1 s.
//!   The ratio of the flutter speed to the speed is 3.686 1.483 0.9004 0.7651 0.9026 1.194 1.608 2.424 4.860 at samples 1 to 9: the worst is at 4 s,
//!   300 m/s at 800 m, where the flutter speed is 229.530 m/s. With 1000 m added for the launch site the worst ratio is 0.80389.
//! A fin outside the limits of the formula, and a speed above Mach 1, are Not checked, never a FAIL from the formula.
//! Strength: 6 x 5000 Pa x 0.1^2 x (1/2 - 0.5 / 3) / 0.003^2 = 11.111111 MPa for 5 kPa on one face.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["flutter"];

const FIN: [&str; 10] = ["--shear-modulus", "2.6 GPa", "--root-chord", "150 mm", "--tip-chord", "75 mm", "--span", "100 mm", "--thickness", "3 mm"];

fn go(extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a: Vec<&str> = FIN.to_vec();
    a.extend_from_slice(extra);
    run(CMD, &[], &a)
}

fn go_with(files: &[(&str, &str)], extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a: Vec<&str> = FIN.to_vec();
    a.extend_from_slice(extra);
    run(CMD, files, &a)
}

const SPEED: [f64; 11] = [0., 60., 150., 250., 300., 260., 200., 150., 100., 50., 0.];
const ALT: [f64; 11] = [0., 30., 150., 400., 800., 1250., 1600., 1800., 1900., 1950., 1950.];

fn sim(speed_unit: &str, alt_unit: &str, speed_k: f64, alt_k: f64) -> String {
    let mut s = format!("time,speed ({speed_unit}),altitude ({alt_unit})\n");
    for i in 0..11 {
        s += &format!("{i},{},{}\n", SPEED[i] * speed_k, ALT[i] * alt_k);
    }
    s
}

#[test]
fn the_flutter_speed_by_hand_at_sea_level_and_in_the_air_above() {
    // 250 m/s is faster than the 220.8 m/s at which this fin flutters at sea level: FAIL, whatever the factor adds.
    let (code, words, j) = go(&["--max-speed", "250 m/s", "--factor", "1.2"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["aspect_ratio"], 0.888889, 1e-6);
    close(&j["area_m2"], 0.01125, 1e-12);
    close(&j["flutter_speed_m_s"], 220.80582, 1e-4);
    close(&check(&j, "Flutter speed")["margin"], 220.80582 - 300., 1e-4);
    assert!(words.contains("as I recall") && words.contains("NACA TN 4197") && words.contains("was NOT opened"), "{words}");
    assert!(words.contains("no altitude typed: sea level"), "{words}");
    assert!(words.contains("(lambda + 1) / ((AR + 2) (t/c)^3)"), "the formula that is printed is the one that is used: {words}");
    let (code, words, j) = go(&["--max-speed", "200 m/s", "--factor", "1.1"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Flutter speed")["margin"], 220.80582 - 220., 1e-4);
    // 1500 m: the air is thinner and colder, and the flutter speed is higher.
    let (code, words, j) = go(&["--max-speed", "200 m/s", "--at-altitude", "1500 m", "--factor", "1.1"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["flutter_speed_m_s"], 237.58658, 1e-4);
    // 12000 m, in the layer of 216.65 K: 250 m/s is Mach 0.85.
    let (code, words, j) = go(&["--max-speed", "250 m/s", "--at-altitude", "12000 m", "--factor", "1.7"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["flutter_speed_m_s"], 438.34759, 1e-3);
    // Units: 40 000 ft is 12192 m, 900 km/h is 250 m/s.
    let (code, words, _) = go(&["--max-speed", "900 km/h", "--at-altitude", "39370.08 ft", "--factor", "1.7"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn exactly_the_factor_passes_and_a_hair_less_fails() {
    // 220.80581552 / 1.5 = 147.20387701 m/s.
    let (code, words, j) = go(&["--max-speed", "147.2038770149 m/s", "--factor", "1.5"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Flutter speed")["margin"], 0., 1e-6);
    assert_eq!(go(&["--max-speed", "147.25 m/s", "--factor", "1.5"]).0, Some(3));
}

#[test]
fn above_mach_1_the_formula_is_not_used_and_a_fail_still_stands() {
    // 350 m/s at sea level is Mach 1.029. A ratio of 0.63 passes a factor of 0.5 by the formula, but the formula is not used there.
    let (code, words, j) = go(&["--max-speed", "350 m/s", "--factor", "0.5"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Flutter speed")["result"], "Not checked");
    assert!(words.contains("not used above Mach 1"), "{words}");
    // Not even with a factor that it does not reach: above Mach 1 the formula says nothing, either way.
    let (code, words, _) = go(&["--max-speed", "350 m/s", "--factor", "1.5"]);
    assert_eq!(code, Some(5), "{words}");
    // 300 m/s at 12000 m is Mach 1.017.
    assert_eq!(go(&["--max-speed", "300 m/s", "--at-altitude", "12000 m", "--factor", "1.1"]).0, Some(5));
}

#[test]
fn a_fin_outside_the_limits_of_the_formula_is_not_checked() {
    let with = |k: &str, v: &str| -> Vec<String> {
        let mut a: Vec<String> = FIN.iter().map(|s| s.to_string()).collect();
        let i = a.iter().position(|x| x == k).unwrap();
        a[i + 1] = v.to_string();
        a.extend(["--max-speed", "100 m/s", "--factor", "1.2"].map(String::from));
        a
    };
    for (what, k, v, word) in [("a tip longer than the root", "--tip-chord", "200 mm", "tip chord is longer"), ("a long thin fin", "--span", "1000 mm", "aspect ratio"), ("a thick fin", "--thickness", "30 mm", "thickness over the root chord"), ("a thin fin", "--thickness", "0.5 mm", "thickness over the root chord")] {
        let a: Vec<String> = with(k, v);
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        let (code, words, _) = run(CMD, &[], &a);
        assert_eq!(code, Some(5), "{what}: {words}");
        assert!(words.contains(word), "{what}: {words}");
    }
    // A point (a tip chord of 0) is inside the limits: the flutter speed comes out, as a number.
    let mut a: Vec<&str> = FIN.to_vec();
    a[5] = "0 mm";
    a.extend(["--max-speed", "100 m/s", "--factor", "1.2"]);
    let (code, words, j) = run(CMD, &[], &a);
    assert_eq!(code, Some(0), "{words}");
    close(&j["taper"], 0., 1e-12);
}

#[test]
fn a_simulation_is_judged_sample_by_sample_and_the_worst_ratio_counts() {
    let log = sim("m/s", "m", 1., 1.);
    let (code, words, j) = go_with(&[("f.csv", &log)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.75"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["ratio"], 0.76510, 1e-4);
    close(&j["worst_speed_m_s"], 300., 1e-9);
    close(&j["worst_altitude_m"], 800., 1e-9);
    close(&j["flutter_speed_m_s"], 229.5304, 1e-3);
    close(&check(&j, "Flutter speed")["margin"], 229.5304 - 225., 1e-3);
    assert!(words.contains("the sample at 4 s"), "{words}");
    let (code, words, _) = go_with(&[("f.csv", &log)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.8"]);
    assert_eq!(code, Some(3), "{words}");
    // The launch site is 1000 m up: the air is thinner and the ratio is better.
    let (_, _, j) = go_with(&[("f.csv", &log)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.8", "--launch-altitude", "1000 m"]);
    close(&j["ratio"], 0.80389, 1e-4);
    // The same flight in km/h and feet is the same answer.
    let other = sim("km/h", "ft", 3.6, 1. / 0.3048);
    let (_, _, j) = go_with(&[("f.csv", &other)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.75"]);
    close(&j["ratio"], 0.76510, 1e-4);
    // A sample above Mach 1: Not checked, and a log that may be cut.
    let fast = log.replace("3,250,400", "3,350,400");
    let (code, words, _) = go_with(&[("f.csv", &fast)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.75"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("at Mach"), "{words}");
    let (code, words, _) = go_with(&[("f.csv", log.trim_end())], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.75"]);
    assert_eq!(code, Some(5), "{words}");
    // One sample under Mach 1 that fails, and one above Mach 1: the failure stands (and the one above is told).
    let mixed = log.replace("3,250,400", "3,350,400");
    let (code, words, _) = go_with(&[("f.csv", &mixed)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.8"]);
    assert_eq!(code, Some(3), "{words}");
    // A rocket that never moved has no flutter speed to hold.
    let still = sim("m/s", "m", 0., 1.);
    let (code, words, _) = go_with(&[("f.csv", &still)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "0.75"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("no speed above 0"), "{words}");
}

#[test]
fn the_strength_of_the_root_by_hand() {
    let (code, words, j) = go(&["--max-speed", "100 m/s", "--factor", "1.2", "--load", "5 kPa", "--allowable", "20 MPa"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["root_stress_pa"], 11_111_111.11111, 1e-3);
    close(&check(&j, "Fin strength")["margin"], 8.888889, 1e-5);
    assert_eq!(check(&j, "Fin strength")["unit"], "MPa");
    assert!(words.contains("dynamic pressure at the highest speed is"), "{words}");
    let (code, words, j) = go(&["--max-speed", "100 m/s", "--factor", "1.2", "--load", "5 kPa", "--allowable", "11.111111111111112 MPa"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Fin strength")["margin"], 0., 1e-6);
    assert_eq!(go(&["--max-speed", "100 m/s", "--factor", "1.2", "--load", "5 kPa", "--allowable", "11.1 MPa"]).0, Some(3));
    // A rectangle (the tip chord equal to the root chord): 6 x 5000 x 0.1^2 x (1/2) / 0.003^2 = 16.666667 MPa.
    let mut a: Vec<&str> = FIN.to_vec();
    a[5] = "150 mm";
    a.extend(["--max-speed", "100 m/s", "--factor", "1.2", "--load", "5 kPa", "--allowable", "20 MPa"]);
    let (_, _, j) = run(CMD, &[], &a);
    close(&j["root_stress_pa"], 16_666_666.666667, 1e-2);
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok: Vec<&str> = ["--max-speed", "250 m/s", "--factor", "1.2"].to_vec();
    let without = |flag: &str| -> Vec<&'static str> {
        let mut v: Vec<&'static str> = FIN.to_vec();
        v.extend(["--max-speed", "250 m/s", "--factor", "1.2"]);
        if let Some(i) = v.iter().position(|x| *x == flag) {
            v.drain(i..=i + 1);
        }
        v
    };
    let swap = |flag: &str, to: &'static str| -> Vec<&'static str> {
        let mut v: Vec<&'static str> = FIN.to_vec();
        v.extend(["--max-speed", "250 m/s", "--factor", "1.2"]);
        if let Some(i) = v.iter().position(|x| *x == flag) {
            v[i + 1] = to;
        }
        v
    };
    let mut cases: Vec<(&str, Vec<&str>)> = vec![];
    for (what, f) in [("no shear modulus", "--shear-modulus"), ("no root chord", "--root-chord"), ("no tip chord", "--tip-chord"), ("no span", "--span"), ("no thickness", "--thickness"), ("no factor", "--factor"), ("no speed", "--max-speed")] {
        cases.push((what, without(f)));
    }
    cases.push(("a shear modulus with no unit", swap("--shear-modulus", "2.6")));
    cases.push(("a shear modulus in metres", swap("--shear-modulus", "2.6 m")));
    cases.push(("a shear modulus of zero", swap("--shear-modulus", "0 GPa")));
    cases.push(("a root chord in seconds", swap("--root-chord", "150 s")));
    cases.push(("a span of zero", swap("--span", "0 mm")));
    cases.push(("a thickness below 0", swap("--thickness", "-3 mm")));
    cases.push(("a tip chord below 0", swap("--tip-chord", "-1 mm")));
    cases.push(("a factor of zero", swap("--factor", "0")));
    cases.push(("a factor that is a word", swap("--factor", "big")));
    cases.push(("a speed in metres", swap("--max-speed", "250 m")));
    cases.push(("a speed with no unit", swap("--max-speed", "250")));
    for (what, a) in cases {
        let (code, words, _) = run(CMD, &[], &a);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{what}: {words}");
    }
    let f = |extra: &[&str]| {
        let mut a: Vec<&str> = FIN.to_vec();
        a.extend_from_slice(extra);
        run(CMD, &[("f.csv", &sim("m/s", "m", 1., 1.))], &a)
    };
    for (what, extra) in [
        ("a speed typed and a simulation", vec!["--max-speed", "250 m/s", "--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "1.2"]),
        ("a simulation with no speed column", vec!["--sim", "f.csv", "--altitude", "altitude", "--factor", "1.2"]),
        ("a simulation with no altitude column", vec!["--sim", "f.csv", "--speed", "speed", "--factor", "1.2"]),
        ("a column that is not there", vec!["--sim", "f.csv", "--speed", "velocity", "--altitude", "altitude", "--factor", "1.2"]),
        ("a speed column that is a length", vec!["--sim", "f.csv", "--speed", "altitude", "--altitude", "altitude", "--factor", "1.2"]),
        ("a simulation that is not there", vec!["--sim", "gone.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "1.2"]),
        ("a column flag with a typed speed", vec!["--max-speed", "250 m/s", "--speed", "speed", "--factor", "1.2"]),
        ("an altitude typed with a simulation", vec!["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--at-altitude", "10 m", "--factor", "1.2"]),
        ("a load with no allowable", vec!["--max-speed", "250 m/s", "--factor", "1.2", "--load", "5 kPa"]),
        ("an allowable with no load", vec!["--max-speed", "250 m/s", "--factor", "1.2", "--allowable", "20 MPa"]),
        ("a load in metres", vec!["--max-speed", "250 m/s", "--factor", "1.2", "--load", "5 m", "--allowable", "20 MPa"]),
        ("an unknown flag", [&ok[..], &["--wrong"]].concat()),
        ("a flag twice", [&ok[..], &["--factor", "1.3"]].concat()),
    ] {
        let (code, words, _) = f(&extra);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{what}: {words}");
    }
    let (code, words, _) = go(&["--max-speed", "250 m/s", "--factor", "1.2", "stray"]);
    assert_eq!(code, Some(2), "{words}");
    // A simulation with a number that is nan, a blank, and a decimal comma.
    let log = sim("m/s", "m", 1., 1.);
    for (what, bad) in [("nan", log.replace("4,300,800", "4,nan,800")), ("blank", log.replace("4,300,800", "4,,800")), ("comma", log.replace("4,300,800", "4,300,8,00"))] {
        let (code, words, _) = go_with(&[("f.csv", &bad)], &["--sim", "f.csv", "--speed", "speed", "--altitude", "altitude", "--factor", "1.05"]);
        assert_eq!(code, Some(2), "{what}: {words}");
    }
}
