//! Row 145, the parachute and the way down from a log. The flight is MADE BY THIS TEST: thrown up from the pad at 2 s so that it
//! reaches 300 m, then 20 m/s down to 100 m, 5 m/s to the ground, and 10 s of rest. By hand for 3 kg at sea level: Cd A = 2 x 3 x
//! 9.80665 / (1.225 x 25) = 1.9213 m2, and at 20 m/s and 200 m of height (density 1.2017) 0.1224 m2.

mod round9_common;
use round9_common::*;

fn log(main: f64, until: f64) -> String {
    let g = 9.80665;
    let v0 = (2. * g * 300f64).sqrt();
    let top = 2. + v0 / g;
    let mut s = String::from("time,altitude_m\n");
    for i in 0..1200 {
        let t = f64::from(i) * 0.05;
        let h = if t < 2. {
            0.
        } else if t < top {
            v0 * (t - 2.) - g * (t - 2.) * (t - 2.) / 2.
        } else if t < top + 10. {
            300. - 20. * (t - top)
        } else {
            (100. - main * (t - top - 10.)).max(0.)
        };
        if t <= until {
            s += &format!("{t:.2},{h:.3}\n");
        }
    }
    s
}

fn ask(text: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["descent"], &[("f.csv", text)], &[&["f.csv", "--mass", "3 kg"][..], more].concat())
}

#[test]
fn row_145_the_way_down_is_read_from_the_log_and_the_parachute_is_sized() {
    let all = ["--max-landing", "6 m/s", "--main-above", "90 m", "--max-at-main", "25 m/s", "--canopy", "1.25 m | 1.5", "--within", "20 %"];
    let (code, words, j) = ask(&log(5., 60.), &all);
    assert_eq!(code, Some(0), "{words}");
    let part = |name: &str| j["parts"].as_array().unwrap().iter().find(|p| p["part"] == name).unwrap_or_else(|| panic!("no {name}: {words}")).clone();
    close(&part("drogue")["rate_m_s"], 20., 0.3);
    close(&part("drogue")["drag_area_m2"], 0.1224, 0.005);
    close(&part("main")["rate_m_s"], 5., 0.1);
    close(&part("landing")["drag_area_m2"], 1.9213, 0.08);
    close(&check(&j, "Landing speed")["margin"], 1., 0.1);
    // 1.5 x pi x 1.25^2 / 4 = 1.8408 m2 by its size. For 6 m/s a canopy of 1.25 x 5 / 6 = 1.0417 m is enough.
    close(&part("size")["diameter_m"], 1.0417, 0.03);
    // Each limit by itself.
    for (flag, value, name) in [("--max-landing", "4 m/s", "Landing speed"), ("--main-above", "130 m", "Main open"), ("--max-at-main", "15 m/s", "Speed when the main opens"), ("--canopy", "2 m | 1.5", "Drag of the canopy")] {
        let mut less = all;
        less[all.iter().position(|a| *a == flag).unwrap() + 1] = value;
        let (code, words, j) = ask(&log(5., 60.), &less);
        assert_eq!(code, Some(3), "{flag}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), 1, "{words}");
    }
}

#[test]
fn what_the_log_does_not_show_is_not_checked() {
    let all = ["--max-landing", "6 m/s", "--main-above", "90 m"];
    // The log stops at 25 s, under the main and above the ground.
    let (code, words, j) = ask(&log(5., 25.), &all);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Landing speed")["result"], "Not checked");
    // Two seconds of the way down are not in the log: what the parachute did in them is not known.
    let hole: String = log(5., 60.).lines().enumerate().filter(|(i, l)| *i == 0 || !l.split(',').next().and_then(|t| t.parse::<f64>().ok()).is_some_and(|t| t > 12. && t < 14.)).map(|(_, l)| format!("{l}\n")).collect();
    let (code, words, j) = ask(&hole, &all);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Landing speed")["result"], "Not checked", "{words}");
    assert!(words.contains("the way down has a gap of"), "{words}");
    // The main did not open: 20 m/s to the ground.
    let (code, words, _) = ask(&log(20., 60.), &all);
    assert_eq!(code, Some(3), "{words}");
    for bad in [&["--main-above", "90 m"][..], &["--max-landing", "6"], &["--max-landing", "6 m/s", "--canopy", "1 m"], &["--max-landing", "6 m/s", "--canopy", "1 m | 1.5"]] {
        assert_eq!(ask(&log(5., 60.), bad).0, Some(2), "{bad:?}");
    }
    assert_eq!(run(&["descent"], &[("f.csv", log(5., 60.).as_str())], &["f.csv", "--max-landing", "6 m/s"]).0, Some(2));
    assert_eq!(ask("time,altitude_m\n0,0\n1,0\n2,0\n3,0\n4,0\n5,0\n6,0\n7,0\n", &all).0, Some(2));
}
