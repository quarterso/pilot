//! Row 93, successive loop closure, by hand. Roll 100 / (s (s + 2)), 45 deg of aileron at 45 deg of error: kp = 1,
//! w = sqrt(100) = 10, kd = (2 x 0.8 x 10 - 2) / 100 = 0.14. Course at 19.6133 m/s (V / g = 2 s), ten times slower: w = 1,
//! kp = 2 x 1 x 1 x 2 = 4, ki = 2. Its closed loop is s^4 + 16 s^3 + 100 s^2 + 200 s + 100. Pitch -20 / (s^2 + 4 s + 4), 30 deg
//! at 10 deg: kp = -3, w = sqrt(4 + 60) = 8, kd = (2 x 0.75 x 8 - 4) / -20 = -0.4, steady gain 60 / 64 = 0.9375. Altitude at 16 m/s, eight times slower:
//! w = 1, kp = 2 / (0.9375 x 16) = 0.133333, ki = 0.0666667. Speed 10 / (s + 0.5), w = 1: kp = 1.5 / 10, ki = 0.1.
//! Phase margins with numpy, from the open loops: 72.4383, 57.4368, 75.5896, 53.9857 and 84.6156 deg.

mod round9_common;
use round9_common::*;

const ROLL: &str = "Roll: 2 | 100 | 45 deg | 45 deg | 0.8\n";
const PITCH: &str = "Pitch: 4 | 4 | -20 | 30 deg | 10 deg | 0.75\n";

fn go(text: &str, least: &str) -> (Option<i32>, String, serde_json::Value) {
    run(&["loops"], &[("d.txt", text)], &["d.txt", "--pm-min", least])
}

#[test]
fn every_gain_and_margin_is_the_one_worked_by_hand() {
    let all = format!("{ROLL}Course: 19.6133 m/s | 10 | 1\n{PITCH}Altitude: 16 m/s | 8 | 1\nSpeed: 0.5 | 10 | 1 rad/s | 1\nEnd: 5\n");
    let (code, words, j) = go(&all, "50 deg");
    assert_eq!(code, Some(0), "{words}");
    for (name, gain, want) in [("roll", "kp", 1.), ("roll", "kd", 0.14), ("course", "kp", 4.), ("course", "ki", 2.), ("pitch", "kp", -3.), ("pitch", "kd", -0.4), ("pitch", "steady_gain", 0.9375), ("altitude", "kp", 0.1333333), ("altitude", "ki", 0.0666667), ("speed", "kp", 0.15), ("speed", "ki", 0.1)] {
        close(&j[name]["gains"][gain], want, 1e-6);
    }
    for (name, pm) in [("roll", 72.4383), ("course", 57.4368), ("pitch", 75.5896), ("altitude", 53.9857), ("speed", 84.6156)] {
        close(&j[name]["loop"]["phase_margin_deg"], pm, 1e-2);
    }
    // Only the altitude loop has less than 55 deg.
    let (code, words, j) = go(&all, "55 deg");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Altitude phase margin")["result"], "FAIL");
    assert_eq!(check(&j, "Course phase margin")["result"], "PASS");
}

#[test]
fn an_outer_loop_as_fast_as_the_inner_one_is_found_unstable() {
    // w = 10: s^4 + 16 s^3 + 100 s^2 + 2000 s + 10000. Routh: 16 x 100 < 2000.
    let (code, words, j) = go(&format!("{ROLL}Course: 19.6133 m/s | 1 | 1\nEnd: 2\n"), "45 deg");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Course stable")["result"], "FAIL");
    assert_eq!(check(&j, "Course phase margin")["result"], "Not checked");
}

#[test]
fn a_design_that_cannot_be_is_refused() {
    for text in ["Course: 20 m/s | 10 | 1\nEnd: 1\n", "Altitude: 20 m/s | 10 | 1\nEnd: 1\n", "Roll: 2 | 0 | 45 deg | 45 deg | 0.8\nEnd: 1\n", "Roll: 2 | 100 | 45 | 45 deg | 0.8\nEnd: 1\n", "Roll: 2 | 100 | 45 deg | 45 deg | 0\nEnd: 1\n", "Roll: 2 | 100 | 45 deg | 45 deg | 0.8\nEnd: 2\n", "Roll: 2 | 100 | 45 deg\nEnd: 1\n",
        // 60 of elevator power does not hold an aircraft with -100.
        "Pitch: 4 | -100 | -20 | 30 deg | 10 deg | 0.75\nEnd: 1\n"] {
        assert_eq!(go(text, "45 deg").0, Some(2), "{text}");
    }
    assert_eq!(go(&format!("{ROLL}{ROLL}End: 2\n"), "45 deg").0, Some(2));
}

#[test]
fn a_gain_that_takes_damping_away_is_not_a_pass() {
    // Roll: kd = (2 x 0.8 x 10 - 20) / 100 = -0.04. Speed: kp = (2 x 1 x 1 - 3) / 10 = -0.1. Both loops are stable on paper.
    for (line, name, gain, want) in [("Roll: 20 | 100 | 45 deg | 45 deg | 0.8", "Roll kd direction", ("roll", "kd"), -0.04), ("Speed: 3 | 10 | 1 rad/s | 1", "Speed kp direction", ("speed", "kp"), -0.1)] {
        let (code, words, j) = go(&format!("{line}\nEnd: 1\n"), "5 deg");
        assert_eq!(code, Some(5), "{words}");
        close(&j[gain.0]["gains"][gain.1], want, 1e-9);
        assert_eq!(check(&j, name)["result"], "Not checked");
    }
}
