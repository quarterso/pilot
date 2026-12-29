//! Row 69, performance at standard conditions. Worked with python3 from the gas law: at 1000 m of pressure altitude the
//! standard air has 281.65 K and 89874.6 Pa. At 18.5 degC (291.65 K) its density is 89874.6 / (287.053 x 291.65) =
//! 1.073526 kg/m3, which is 0.876348 of that at sea level. With 2 kg brought to 2.2 kg:
//! speed 20 sqrt(1.1 x 0.876348) = 19.63653 m/s, power 200 x 1.1^1.5 x sqrt(0.876348) = 216.00183 W, and a rate of 2 m/s on
//! the altimeter is 2 x 291.65 / 281.65 = 2.071010 m/s, reduced 2.033373 m/s.

mod round9_common;
use round9_common::*;

const ALL: &[&str] = &["p.txt", "--mass", "2.2 kg", "--altitude", "0 m"];

fn go(text: &str, args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["standard"], &[("p.txt", text)], args)
}

#[test]
fn a_level_and_a_climb_point_are_reduced_as_by_hand() {
    let text = "Uncertainty: 0 m | 0 degC | 0 m/s | 0.02 kg | 0 W | 0 m/s\nLevel: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W\nClimb: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W | 2 m/s\nEnd: 3\n";
    let (code, words, j) = go(text, ALL);
    assert_eq!(code, Some(0), "{words}");
    let (level, climb) = (&j["points"][0], &j["points"][1]);
    close(&level["speed_m_s"], 19.63653, 1e-5);
    close(&level["power_w"], 216.00183, 1e-4);
    assert!(level["climb_m_s"].is_null());
    close(&climb["climb_m_s"], 2.033373, 1e-5);
    // Only the mass is unsure, by 1 %. Speed and climb go with mass^-0.5 and power with mass^-1.5.
    close(&level["speed_by"], 0.0981827, 1e-5);
    close(&level["power_by"], 3.240027, 1e-3);
    close(&climb["climb_by"], 0.0101669, 1e-5);
}

#[test]
fn uncertainties_add_as_squares_and_the_standard_itself_changes_nothing() {
    // 15 degC at 0 m and the standard mass: nothing is changed. 3 % of speed from the speed and 4 % from the mass
    // (8 % of the mass, by its root): 5 % of 20 m/s. The central difference of the root at 8 % is 0.08 % larger.
    let text = "Uncertainty: 0 m | 0 degC | 0.6 m/s | 0.16 kg | 0 W | 0 m/s\nLevel: 0 m | 15 degC | 20 m/s | 2 kg | 200 W\nEnd: 2\n";
    let (code, words, j) = go(text, &["p.txt", "--mass", "2 kg", "--altitude", "0 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["points"][0]["speed_m_s"], 20., 1e-9);
    close(&j["points"][0]["power_w"], 200., 1e-9);
    close(&j["points"][0]["speed_by"], 1., 0.005);
}

#[test]
fn a_point_too_far_away_is_not_checked_and_bad_lines_are_refused() {
    let sure = "Uncertainty: 10 m | 1 degC | 0.5 m/s | 0.02 kg | 5 W | 0.1 m/s\n";
    let one = |line: &str| go(&format!("{sure}{line}\nEnd: 2\n"), ALL).0;
    // At 4000 m the standard air has 0.669 of the density at sea level.
    assert_eq!(one("Level: 4000 m | -11 degC | 20 m/s | 2 kg | 200 W"), Some(5));
    assert_eq!(one("Level: 0 m | 15 degC | 20 m/s | 1.7 kg | 200 W"), Some(5));
    for bad in ["Level: 1000 m | 18.5 | 20 m/s | 2 kg | 200 W", "Level: 1000 | 18.5 degC | 20 m/s | 2 kg | 200 W", "Level: 1000 m | 18.5 degC | 0 m/s | 2 kg | 200 W", "Level: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W | 2 m/s", "Climb: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W", "Climb: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W | 21 m/s"] {
        assert_eq!(one(bad), Some(2), "{bad}");
    }
    assert_eq!(go("Level: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W\nEnd: 1\n", ALL).0, Some(2), "no uncertainty");
}

/// The uncertainty lines: all inputs exact but the distance (1 m).
const SURE: &str = "Ground uncertainty: 0 m | 0 degC | 0 m/s | 0 kg | 0 m/s | 0 % | 1 m\nAir uncertainty: 0 m | 0 degC | 0 m/s | 0 kg | 0 m/s | 0 m/s | 0 m | 1 m | 0 s\nGround resistance: 0.08 | 0\nAir drag: 0.1 | 0\n";

fn runway(lines: &str, mass: &str) -> (Option<i32>, String, serde_json::Value) {
    let text = format!("{SURE}{lines}\n");
    let whole = format!("{text}End: {}\n", text.lines().count());
    run(&["standard"], &[("p.txt", whole.as_str())], &["p.txt", "--mass", mass, "--altitude", "0 m"])
}

/// By hand with python3, at 1000 m and 18.5 degC as above, 2 kg to 2.2 kg: mass and density give 0.963983 for V squared.
/// Take-off: (14 - 2)^2 / 60 = 2.4 m/s2 on the ground, 0.049033 for the slope, 0.784532 for the resistance, so 3.233565 / 0.963983
/// - 0.784532 = 2.569846 m/s2 and 13.745571^2 / (2 x 2.569846) = 36.7611 m. The landing keeps its (14 - 2)^2 / 50 - 0.049033.
#[test]
fn row_69_take_off_and_landing_are_reduced_beside_level_and_climb() {
    let lines = "Uncertainty: 0 m | 0 degC | 0 m/s | 0 kg | 0 W | 0 m/s\nLevel: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W\nClimb: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W | 2 m/s\nTakeoff roll: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 0.5 % | 30 m\nLanding roll: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 0.5 % | 25 m\nTakeoff air: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 16 m/s | 15 m | 60 m | 4 s\nLanding air: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 16 m/s | 15 m | 60 m | 4 s";
    let (code, words, j) = runway(lines, "2.2 kg");
    assert_eq!(code, Some(0), "{words}");
    let p = j["points"].as_array().unwrap();
    close(&p[0]["speed_m_s"], 19.63653, 1e-5);
    close(&p[1]["climb_m_s"], 2.033373, 1e-5);
    for (i, kind, distance) in [(2, "Takeoff roll", 36.761094), (3, "Landing roll", 33.370347), (4, "Takeoff air", 64.279194), (5, "Landing air", 67.585126)] {
        assert_eq!(p[i]["kind"], kind);
        close(&p[i]["speed_m_s"], 13.745571, 1e-5);
        close(&p[i]["distance_m"], distance, 1e-4);
    }
}

#[test]
fn a_run_at_the_standard_keeps_its_distance_and_its_uncertainty() {
    // No wind, no slope, the standard mass and air: 30 m +- 1 m stay that.
    let (code, words, j) = runway("Takeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 0 % | 30 m\nLanding air: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 16 m/s | 15 m | 60 m | 4 s", "2 kg");
    assert_eq!(code, Some(0), "{words}");
    for (i, d) in [30., 60.].into_iter().enumerate() {
        close(&j["points"][i]["distance_m"], d, 1e-9);
        close(&j["points"][i]["distance_by"], 1., 1e-6);
    }
    // Too much wind; a landing whose slope alone would have stopped it; too far from the standard mass.
    for (line, mass) in [("Takeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 4 m/s | 0 % | 30 m", "2 kg"), ("Landing roll: 0 m | 15 degC | 3 m/s | 2 kg | 0 m/s | 10 % | 25 m", "2 kg"), ("Takeoff roll: 0 m | 15 degC | 14 m/s | 1.5 kg | 0 m/s | 0 % | 30 m", "2 kg")] {
        let (code, words, _) = runway(line, mass);
        assert_eq!(code, Some(5), "{line}: {words}");
    }
    for bad in ["Takeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 0 | 30 m", "Takeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 0 % | 0 m", "Landing roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 30 % | 30 m", "Takeoff air: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 16 m/s | 15 m | 60 m", "Air drag: 0.1 | 0"] {
        assert_eq!(runway(bad, "2 kg").0, Some(2), "{bad}");
    }
    // Without its uncertainty or its resistance a take-off is refused.
    for text in ["Ground resistance: 0.08 | 0\nTakeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 0 % | 30 m\nEnd: 2\n", "Ground uncertainty: 0 m | 0 degC | 0 m/s | 0 kg | 0 m/s | 0 % | 1 m\nTakeoff roll: 0 m | 15 degC | 14 m/s | 2 kg | 0 m/s | 0 % | 30 m\nEnd: 2\n"] {
        assert_eq!(go(text, ALL).0, Some(2), "{text}");
    }
}
