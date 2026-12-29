//! Row 92, a controller on a model. The loop is K / (s (s + 1) (s + 2)). Worked with python3: at K = 1 the phase crosses
//! -180 deg at sqrt(2) rad/s with a gain margin of 20 log10 6 = 15.5630 dB; the gain crossover is at 0.445748 rad/s with a
//! phase margin of 53.4108 deg; the closed-loop poles are -2.324718 and -0.337641 +- 0.562280j. At K = 6 two poles are on
//! the imaginary axis at +- sqrt(2) j, and above it the loop is unstable.

mod round9_common;
use round9_common::*;

const LOOP: [&str; 4] = ["--num", "1", "--den", "1 3 2 0"];

fn go(more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["model"], &[], &[&LOOP[..], more].concat())
}

#[test]
fn margins_and_poles_are_those_worked_out_apart() {
    let (code, words, j) = go(&["--pm-min", "45 deg", "--gm-min", "6 dB"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["phase_margins"][0]["rad_s"], 0.445748, 1e-5);
    close(&j["phase_margins"][0]["deg"], 53.4108, 1e-3);
    close(&j["gain_margins"][0]["rad_s"], 1.414214, 1e-5);
    close(&j["gain_margins"][0]["db"], 15.5630, 1e-3);
    let mut real: Vec<f64> = j["poles"].as_array().unwrap().iter().map(|p| p[0].as_f64().unwrap()).collect();
    real.sort_by(f64::total_cmp);
    assert!((real[0] + 2.324718).abs() < 1e-5 && (real[1] + 0.337641).abs() < 1e-5, "{real:?}");
    assert_eq!(go(&["--pm-min", "60 deg"]).0, Some(3));
    assert_eq!(go(&["--gm-min", "20 dB"]).0, Some(3));
}

/// 1.1 / (0.001 s^3 + 0.109 s^2 + 0.89 s - 1) is -1.1 at 0 rad/s: 0.8279 dB less gain and it is unstable, though the other
/// crossover, at sqrt(890) = 29.833 rad/s, has 38.998 dB. -0.25 (2 s + 1) / (s + 4) is -0.0625 at 0 and -0.5 at an
/// infinite frequency: 24.082 and 6.021 dB (python3).
#[test]
fn a_crossover_at_an_end_of_the_frequency_axis_counts() {
    let (code, words, j) = run(&["model"], &[], &["--num", "1", "--den", "0.001 0.109 0.89 -1", "--gain", "1.1", "--gm-min", "6"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["gain_margins"][0]["rad_s"], 0., 1e-12);
    close(&j["gain_margins"][0]["db"], -0.82785, 1e-4);
    close(&j["gain_margins"][1]["db"], 38.9976, 1e-3);
    let far = |min: &str| run(&["model"], &[], &["--num", "2 1", "--den", "1 4", "--gain", "-0.25", "--gm-min", min]);
    let (code, words, j) = far("10");
    assert_eq!(code, Some(3), "{words}");
    close(&j["gain_margins"][0]["db"], 24.0824, 1e-3);
    close(&j["gain_margins"][1]["db"], 6.0206, 1e-3);
    assert_eq!(far("6").0, Some(0));
}

#[test]
fn too_much_gain_is_unstable_and_the_edge_is_not_a_pass() {
    assert_eq!(go(&["--gain", "10"]).0, Some(3));
    assert_eq!(go(&["--gain", "10", "--pm-min", "1"]).0, Some(3));
    assert_eq!(go(&["--gain", "6"]).0, Some(5));
    let (_, _, j) = go(&["--locus", "1 10"]);
    assert_eq!((j["locus"][0]["stable"].as_bool(), j["locus"][1]["stable"].as_bool()), (Some(true), Some(false)));
    // A first order loop has no phase crossover: a wanted gain margin is not compared.
    assert_eq!(run(&["model"], &[], &["--num", "5", "--den", "1 1", "--gm-min", "6"]).0, Some(5));
    for bad in [["--num", "1 0 0", "--den", "1 1"], ["--num", "1", "--den", "1,5 1"], ["--num", "0", "--den", "1 1"], ["--num", "1", "--den", "5"]] {
        assert_eq!(run(&["model"], &[], &bad).0, Some(2), "{bad:?}");
    }
}
