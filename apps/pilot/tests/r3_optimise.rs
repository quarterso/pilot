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



