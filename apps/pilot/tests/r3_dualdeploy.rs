//! Row 147, dual deploy and ejection charges. Worked by hand and with python3: 3 kg, pad at sea level.
//! Landing under a 2 m canopy of Cd 2: sqrt(2 x 3 x 9.80665 / (1.225 x 2 x pi)) = 2.7649 m/s. At 150 m under a 0.5 m drogue
//! of Cd 1.5 the air has 1.2073 kg/m3: 12.8629 m/s. The sums of dh / v are 64.7385 s and 54.0566 s: 118.7951 s, and
//! 593.976 m in a wind of 5 m/s. The charge: 1.5 (3 x 150 + 40) = 735 N on a bore of 98 mm (75.4296 cm2) is 97.4418 kPa. In 300 mm of
//! it that is p V = 220.5 J, and 220.5 / 219048.15 = 1.00663 g. The rule of thumb 0.006 D^2 L (inches, 15 psi) says
//! 1.055 g x 14.13 / 15 = 0.994 g.

mod round9_common;
use round9_common::*;

const PLAN: [&str; 24] = ["--mass", "3 kg", "--apogee", "1000 m", "--main-at", "150 m", "--ground", "0 m", "--drogue", "0.5 m | 1.5", "--main", "2 m | 2", "--max-at-main", "15 m/s", "--max-landing", "5 m/s", "--wind", "5 m/s", "--max-drift", "600 m", "--bay", "aft | 98 mm | 300 mm | 3 x 150 N | 40 N", "--factor", "1.5"];

fn go(change: &[(usize, &'static str)], more: &[&'static str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = PLAN.to_vec();
    for (i, v) in change {
        a[*i] = *v;
    }
    a.extend(more);
    run(&["dualdeploy"], &[], &a)
}

#[test]
fn the_way_down_and_the_charge_are_those_worked_by_hand() {
    let (code, words, j) = go(&[], &["--max-pressure", "150 kPa"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["speed_at_main_m_s"], 12.8629, 1e-3);
    close(&j["landing_m_s"], 2.7649, 1e-3);
    close(&j["drogue_s"], 64.7385, 1e-2);
    close(&j["main_s"], 54.0566, 1e-2);
    close(&check(&j, "Drift")["value"], 593.976, 0.1);
    let c = &j["charges"][0];
    close(&c["force_n"], 735., 1e-9);
    close(&c["pressure_pa"], 97441.80, 0.1);
    close(&c["powder_g"], 1.00663, 1e-5);
    // The same bay in inches and pounds: 150 N is 33.7213 lbf.
    let (_, _, j) = go(&[(21, "aft | 3.858267717 in | 11.81102362 in | 3 x 33.72134146 lbf | 40 N")], &["--max-pressure", "21 psi"]);
    close(&j["charges"][0]["powder_g"], 1.00663, 1e-5);
}

#[test]
fn each_limit_fails_alone_and_what_is_not_known_is_not_a_pass() {
    let strong = ["--max-pressure", "150 kPa"];
    for (i, v, name) in [(13, "12.8 m/s", "Speed when the main opens"), (15, "2.7 m/s", "Landing speed"), (19, "590 m", "Drift")] {
        let (code, words, j) = go(&[(i, v)], &strong);
        assert_eq!(code, Some(3), "{words}");
        assert_eq!(check(&j, name)["result"], "FAIL");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), 1, "{words}");
    }
    assert_eq!(go(&[], &["--max-pressure", "97 kPa"]).0, Some(3));
    assert_eq!(go(&[], &[]).0, Some(5), "nobody said what the tube holds");
    // The same flight from a pad so high that the apogee is above 6000 m.
    let (_, _, j) = go(&[(7, "5500 m")], &strong);
    assert_eq!(check(&j, "Pressure in aft")["result"], "Not checked");
}

#[test]
fn a_plan_that_cannot_be_is_refused() {
    for (i, v) in [(1, "3"), (1, "0 kg"), (5, "1000 m"), (5, "0 m"), (7, "10500 m"), (9, "0.5 m"), (9, "0.5 | 1.5"), (11, "2 m | 0"), (21, "aft | 98 mm | 300 mm | none | 0 N"), (21, "aft | 98 mm | 300 mm | 2.5 x 150 N | 40 N"), (21, "aft | 98 mm | 300 mm | 3 x 150 | 40 N"), (23, "0.9")] {
        let (code, words, _) = go(&[(i, v)], &[]);
        assert_eq!(code, Some(2), "{v}: {words}");
    }
}
