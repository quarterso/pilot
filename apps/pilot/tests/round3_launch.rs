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
fn with_no_wind_a_lean_into_it_and_a_lean_with_it_are_mirrors() {
    let (_, _, a) = run(&["--wind", "0", "--angle", "10", "--direction", "into"]);
    let (_, _, b) = run(&["--wind", "0", "--angle", "10", "--direction", "with"]);
    assert!((num(&a, "height_m") - num(&b, "height_m")).abs() < 1e-6, "{a} {b}");
    assert!((num(&a, "drift_m") + num(&b, "drift_m")).abs() < 1e-6, "{} {}", num(&a, "drift_m"), num(&b, "drift_m"));
    assert!(num(&a, "drift_m").abs() > 1., "a lean of 10 degrees must carry the rocket some metres: {a}");
    // The lean into the wind goes upwind: a negative drift with no wind to take it back.
    assert!(num(&a, "drift_m") < 0. && num(&b, "drift_m") > 0.);
}

/// Both together: a wind of 5 m/s from the one side, and a lean of 10 degrees into it or with it. Into it, the rocket comes down
/// nearer the rod than straight up does, and with it, further.
#[test]
fn the_direction_of_the_lean_against_the_wind_moves_where_it_lands() {
    let drift = |extra: &[&str]| {
        let mut f = vec!["--wind", "5"];
        f.extend(extra);
        num(&run(&f).2, "drift_m")
    };
    let (up, into, with) = (drift(&[]), drift(&["--angle", "10", "--direction", "into"]), drift(&["--angle", "10", "--direction", "with"]));
    println!("drift straight {up:.1} m, into {into:.1} m, with {with:.1} m");
    assert!(into < up && up < with, "into {into}, straight {up}, with {with}");
    assert!(up > 0., "the wind carries it downwind: {up}");
}

#[test]
fn on_the_rod_the_place_is_along_the_rod_and_the_wind_does_not_act() {
    let file = open(&std::fs::read(ork()).unwrap()).unwrap();
    let (r, mut motors, i, l) = ready(&file);
    let m = motors.swap_remove(i);
    let on_rod = |wind: f64, lean: f64| {
        let t = fly(&r, &m, &Launch { wind, lean, ..l.clone() });
        t.points.into_iter().filter(|p| p.height > 0.02 && p.height.hypot(p.away) < 0.99).collect::<Vec<_>>()
    };
    let tan10 = 10f64.to_radians().tan();
    let calm = on_rod(0., 10.);
    assert!(calm.len() >= 2, "{} points on the rod", calm.len());
    for p in &calm {
        assert!((p.away / p.height + tan10).abs() < 1e-9, "{p:?}");
    }
    let windy = on_rod(8., 10.);
    assert_eq!(calm, windy, "the wind does not reach the rocket on the rod");
    // Leaning with the wind: the same rod, the other side.
    for p in &on_rod(5., -10.) {
        assert!((p.away / p.height - tan10).abs() < 1e-9, "{p:?}");
    }
}

/// Along a rod that leans by a, gravity takes g cos a where straight up it takes g, so over a rod of s = 1 m the square of the exit speed
/// is lower by at most 2 g s (1 - cos a), if the thrust were the same: 2 * 9.80665 * (1 - cos 40 = 0.233956) = 4.589 m^2/s^2. The thrust of
/// the motor rises with time, and the leaning rocket takes longer on the rod, so it gets some of that back: the loss is more than 0
/// and at most 4.589.
#[test]
fn a_leaning_rod_slows_the_rocket_by_less_than_what_gravity_takes_along_it() {
    let file = open(&std::fs::read(ork()).unwrap()).unwrap();
    let (r, mut motors, i, l) = ready(&file);
    let m = motors.swap_remove(i);
    let at = |lean: f64| fly(&r, &m, &Launch { wind: 0., lean, ..l.clone() }).rod_speed;
    let (v0, v40) = (at(0.), at(40.));
    let most = 2. * 9.80665 * (1. - 40f64.to_radians().cos());
    let got = v0 * v0 - v40 * v40;
    println!("rod exit speed {v0:.3} and {v40:.3}, squares differ by {got:.3}; at most {most:.3}");
    assert!(got > 0. && got <= most, "{got} against at most {most}");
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
