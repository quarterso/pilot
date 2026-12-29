//! Row 80, a design chosen for altitude. A smaller fin weighs less and drags less, and makes the rocket less stable. So with the
//! stability of the design itself (fins 42 mm high) as the least that is allowed, the highest flight between 30 and 60 mm is the one with
//! fins of 42 mm: the answer is known without the search. The stability comes from `pilot cpcg`.

mod round9_common;
use round9_common::*;

const LIMITS: [&str; 4] = ["--min-rod-speed", "5 m/s", "--max-landing", "9 m/s"];

fn set_up() -> (std::path::PathBuf, f64) {
    let design = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")).unwrap();
    let d = folder();
    put(&d, &[("r.ork", design.as_str()), ("s.ork", design.replace("<height>0.042</height>", "<height>0.055</height>").as_str())]);
    let (_, words, j) = once(&d, &["cpcg"], &["r.ork"]);
    let least = j["now"]["calibers_full"].as_f64().unwrap_or_else(|| panic!("{words}")).min(j["now"]["calibers_empty"].as_f64().unwrap());
    (d, least)
}

#[test]
fn the_highest_flight_has_the_smallest_fin_that_is_stable_enough() {
    let (d, least) = set_up();
    let least = format!("{:.6}", least - 1e-5);
    let args = [&["s.ork", "--for", "altitude", "--vary", "Fins | height | 30 mm | 60 mm", "--min-stability", least.as_str(), "--out", "new.ork"][..], &LIMITS].concat();
    let (code, words, j) = once(&d, &["optimise"], &args);
    assert_eq!(code, Some(0), "{words}");
    close(&j["best"][0]["value_si"], 0.042, 1.5e-4);
    assert!(j["gain"].as_f64().unwrap() > 0., "{words}");
    // The file that was written is that design, and flies as high as was said.
    let (_, words, k) = once(&d, &["rocket"], &["new.ork"]);
    let (a, b) = (k["height_m"].as_f64().unwrap_or_else(|| panic!("{words}")), j["altitude_m"].as_f64().unwrap());
    assert!((a - b).abs() < 1e-6, "{a} {b}");
    // Never over a file.
    assert_eq!(once(&d, &["optimise"], &args).0, Some(2));
}

#[test]
fn no_design_inside_the_limits_is_said_and_nothing_is_written() {
    let (d, _) = set_up();
    let ask = |vary: &str, least: &str| once(&d, &["optimise"], &[&["r.ork", "--for", "speed", "--vary", vary, "--min-stability", least, "--out", "no.ork"][..], &LIMITS].concat());
    let (code, words, j) = ask("Fins | height | 30 mm | 40 mm", "20");
    assert_eq!(code, Some(3), "{words}");
    assert!(j["best"].is_null() && !d.join("no.ork").exists());
    for vary in ["Fins | height | 40 mm | 30 mm", "Fins | height | 30 mm", "Fins | color | 1 mm | 2 mm", "Tail | height | 1 mm | 2 mm"] {
        assert_eq!(ask(vary, "1").0, Some(2), "{vary}");
    }
    // Four motors in a ring are not flown here.
    let design = std::fs::read_to_string(d.join("r.ork")).unwrap();
    put(&d, &[("r.ork", design.replace("<clusterconfiguration>single<", "<clusterconfiguration>4-ring<").as_str())]);
    assert_eq!(ask("Fins | height | 30 mm | 40 mm", "1").0, Some(5));
}

#[test]
fn a_design_in_doubt_is_not_written() {
    // Fins with a typed mass: taller ones would weigh the same.
    let (d, _) = set_up();
    let design = std::fs::read_to_string(d.join("r.ork")).unwrap();
    put(&d, &[("t.ork", design.replace("<name>Fins</name>", "<name>Fins</name><overridemass>0.008</overridemass>").as_str())]);
    let args = [&["t.ork", "--for", "altitude", "--vary", "Fins | height | 40 mm | 50 mm", "--min-stability", "0.5", "--out", "doubt.ork"][..], &LIMITS].concat();
    let (code, words, _) = once(&d, &["optimise"], &args);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("was not written") && !d.join("doubt.ork").exists(), "{words}");
}
