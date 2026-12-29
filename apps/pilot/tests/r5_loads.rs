//! Row 73, load cases and margins, for the example aircraft with a wing of one chord, whose area has its middle at half of the
//! half span. The envelope is made up. Every number is worked out again here from the mass, the wing and the stall speed.

mod round9_common;
use round9_common::*;
use serde_json::Value;

const LOADS: &str = "Positive: 3.8
Negative: -1.5
Negative lift: -0.8
Cruise speed: 18 m/s
Dive speed: 30 m/s
Cruise gust: 7 m/s
Dive gust: 3.5 m/s
Safety factor: 1.5
Allow: wing root bending | 60 Nm | test of spar 3
Allow: wing root shear | 200 N | test of spar 3
Mass: motor mount | 190 g
Allow: motor mount | 30 N | pull test
Load: landing gear | hard landing | 60 N
Load: landing gear | soft landing | 20 N
Allow: landing gear | 100 N | drop test
";

fn plane() -> String {
    pilot::plane::doc::FIRST.replace("{ y = 1000, x = 40, z = 55, chord = 160, twist = -1.5, foil", "{ y = 1000, x = 0, z = 10, chord = 240, twist = 0, foil")
}

fn ask(from: &str, to: &str) -> (Option<i32>, String, Value) {
    assert!(LOADS.contains(from), "{from}");
    let s = LOADS.replacen(from, to, 1);
    run(&["loads"], &[("l.txt", &format!("{s}End: {}\n", s.lines().count())), ("a.plane", &plane())], &["a.plane", "l.txt"])
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}

#[test]
fn row_73_the_critical_load_case_of_each_part_has_its_margin() {
    let (code, words, j) = ask("", "");
    assert_eq!(code, Some(0), "{words}");
    let case = |name: &str| n(&j["cases"].as_array().unwrap().iter().find(|c| c["case"] == name).unwrap()["load_factor"]);
    let (stall, slope, rho) = (n(&j["stall_m_s"]), n(&j["lift_slope"]), n(&j["air_density"]));
    let weight = 2.46 * 9.80665;
    let load = weight / 0.48;
    close(&j["mass_kg"], 2.46, 1e-9);
    // The maneuvers: 3.8 or what the wing can carry at that speed.
    let at = |v: f64| (v / stall).powi(2);
    assert!((case("pull up at the dive speed") - at(30.).min(3.8)).abs() < 1e-9 && (case("pull up at the corner speed") - at(30.).min(3.8)).abs() < 1e-6, "{words}");
    let down = -0.8 / n(&j["most_lift"]);
    assert!((case("push over at the dive speed") - (down * at(30.)).max(-1.5)).abs() < 1e-9, "{words}");
    // The gusts, with a mean chord of 0.24 m.
    let m = 2. * load / (rho * 0.24 * slope * 9.80665);
    let k = 0.88 * m / (5.3 + m);
    let gust = |u: f64, v: f64| k * u * v * (rho / 1.225_f64).sqrt() * slope * 1.225 / (2. * load);
    assert!((case("gust up in cruise") - (1. + gust(7., 18.)).min(at(18.))).abs() < 1e-6, "{words}");
    assert!((case("gust down in the dive") - (1. - gust(3.5, 30.)).max(down * at(30.))).abs() < 1e-6, "{words}");
    // The largest of all bends the wing: half the weight at half of the half span, or farther out.
    let big = j["cases"].as_array().unwrap().iter().map(|c| n(&c["load_factor"]).abs()).fold(0., f64::max);
    let part = |name: &str| j["margins"].as_array().unwrap().iter().find(|c| c["part"] == name).unwrap().clone();
    close(&j["arm_m"], 0.5, 0.01);
    close(&part("wing root shear")["load"], big * weight / 2., 1e-6);
    close(&part("wing root bending")["load"], big * weight / 2. * n(&j["arm_m"]), 1e-6);
    close(&part("wing root bending")["margin"], 60. / (1.5 * n(&part("wing root bending")["load"])) - 1., 1e-9);
    close(&part("motor mount")["load"], 0.19 * 9.80665 * big, 1e-9);
    // 100 N / (1.5 x 60 N) - 1 = 0.1111, and the hard landing is the critical case.
    close(&part("landing gear")["margin"], 0.111_111, 1e-5);
    assert_eq!(part("landing gear")["case"], "hard landing");
    // A part that does not hold.
    let (code, words, j) = ask("landing gear | 100 N", "landing gear | 89 N");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "landing gear")["result"], "FAIL");
}

#[test]
fn a_part_without_its_strength_is_not_checked_and_the_table_is_written() {
    let (code, words, j) = ask("Allow: motor mount | 30 N | pull test\n", "");
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "motor mount")["result"], "Not checked");
    let d = folder();
    put(&d, &[("l.txt", &format!("{LOADS}End: {}\n", LOADS.lines().count())), ("a.plane", &plane())]);
    assert_eq!(once(&d, &["loads"], &["a.plane", "l.txt", "--out", "t.csv"]).0, Some(0));
    let t = std::fs::read_to_string(d.join("t.csv")).unwrap();
    assert!(t.lines().count() == 5 && t.contains("\"landing gear\",\"hard landing\",60,N,1.5,100,"), "{t}");
    assert_eq!(once(&d, &["loads"], &["a.plane", "l.txt", "--out", "t.csv"]).0, Some(2), "nothing is written over");
    for (from, to) in [("Positive: 3.8", "Positive: 0.5"), ("Negative: -1.5", "Negative: 1.5"), ("Dive speed: 30 m/s", "Dive speed: 17 m/s"), ("Cruise speed: 18 m/s", "Cruise speed: 3 m/s"), ("Safety factor: 1.5\n", ""), ("190 g", "190"), ("| 60 Nm |", "| 60 m |"), ("Allow: motor mount", "Allow: motor"), ("Cruise gust: 7 m/s", "Cruise gust: 7")] {
        assert_eq!(ask(from, to).0, Some(2), "{to}");
    }
}
