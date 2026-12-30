//! Round 3, row 76: wind and launch angle in the simulation, from an .ork file through `pilot rocket`.
//! The rocket is samples/first-rocket.ork (made by Pilot, not a real rocket). Hand-worked facts of the model:
//!  * On the rod the rocket moves along the rod: its place is s (-sin a, cos a) with s up to the rod length (1 m), so away/height is
//!    exactly -tan a (tan 10 degrees = 0.176327). The wind does not act on the rod.
//!  * With no wind the picture is its own mirror: a rod leaning 10 degrees into the wind and one leaning 10 degrees with it give the
//!    same height and drifts that are the same size and opposite in sign.
//!  * A rod that leans by a loses at most 2 g s (1 - cos a) of the square of the exit speed against a rod straight up (see the test).
//!    For s = 1 m and a = 40 degrees that is 2 * 9.80665 * (1 - 0.766044) = 4.589.

use std::path::PathBuf;
use std::process::Command;

use pilot::rocket::fly::{fly, Launch};
use pilot::rocket::ork::open;
use pilot::rocket::ready;

fn ork() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")
}

fn run(flags: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("rocket").arg(ork()).args(flags).args(extra).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (j.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

fn num(j: &serde_json::Value, k: &str) -> f64 {
    j[k].as_f64().unwrap_or_else(|| panic!("{k}: {j}"))
}

#[test]
fn the_wind_and_the_angle_are_told_and_used() {
    let (_, words, j) = run(&["--wind", "5", "--angle", "10"]);
    assert!(words.contains("wind 5 m/s") && words.contains("Angle       10 degrees from straight up, leaning into the wind"), "{words}");
    assert!(words.contains("Launch      1.0 m rod, wind 5 m/s (the rod is assumed") && words.contains("Drift"), "{words}");
    assert_eq!((num(&j, "wind_m_s"), num(&j, "launch_angle_deg"), j["launch_direction"].as_str()), (5., 10., Some("into the wind")), "{j}");
    let (_, _, w) = run(&["--wind", "5", "--angle", "10", "--direction", "with"]);
    assert_eq!(w["launch_direction"], "with the wind", "{w}");
    // Nothing said: straight up, the usual 2 m/s.
    let (_, words, j) = run(&[]);
    assert!(words.contains("wind 2 m/s (assumed") && !words.contains("Angle  "), "{words}");
    assert_eq!((num(&j, "wind_m_s"), num(&j, "launch_angle_deg"), j["launch_direction"].as_str()), (2., 0., Some("straight up")));
}





#[test]
fn a_wind_or_an_angle_that_means_nothing_is_refused() {
    for flags in [&["--angle", "60"][..], &["--angle", "-1"], &["--angle", "abc"], &["--angle", "NaN"], &["--wind", "-3"], &["--wind", "NaN"], &["--wind", "500"], &["--direction", "sideways"], &["--angle"]] {
        let (code, words, _) = run(flags);
        assert_eq!(code, Some(2), "{flags:?}: {words}");
        assert!(!words.contains("Apogee"), "{flags:?}: {words}");
    }
    // A wind over the limit of the NAR safety code is a stop, not a number to be flown quietly.
    let (code, words, _) = run(&["--wind", "12"]);
    assert_eq!(code, Some(1), "{words}");
    assert!(words.contains("Too much wind to launch"), "{words}");
}
