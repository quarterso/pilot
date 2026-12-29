//! Round 4, row 156: `pilot margins` on a measured open-loop sweep. Every sweep is MADE BY THIS TEST. By hand:
//!   Sweep A: f 10 20 40 80, gain 20 6 -6 -20 dB, phase -100 -130 -160 -200 deg.
//!     Gain crosses 0 between 20 and 40: fraction (0-6)/(-6-6) = 0.5, so f = 20 * 2^0.5 = 28.284, phase -130 + 0.5 * -30 = -145,
//!     phase margin 180 - 145 = 35 deg.
//!     Phase reaches -180 between 40 and 80: fraction (-180+160)/(-200+160) = 0.5, gain -6 + 0.5 * -14 = -13 dB, f = 56.569,
//!     gain margin 13 dB.
//!   Sweep B (three gain crossings): f 10 20 40 80, gain 10 -4 6 -10, phase -100 -120 -150 -190.
//!     0 dB at fractions 10/14, 4/10, 6/16: phase -114.2857, -132, -165, so phase margins 65.7143, 48, 15 deg (worst 15).
//!     -180 deg between 40 and 80 at fraction 30/40 = 0.75: gain 6 - 0.75 * 16 = -6, gain margin 6 dB.
//!   Sweep D: f 10 12 14.4 17.28 20.7 200 240 (a hole from 20.7 to 200), gain 10 4 -2 -8 -12 -30 -35, phase -100 -110 -120 -130
//!     -140 -170 -175: 0 dB between 12 and 14.4 at fraction 4/6, phase -110 + 4/6 * -10 = -116.667, phase margin 63.333.

use std::process::Command;

fn run(args: &[&str], file: &str) -> (Option<i32>, String, serde_json::Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round4-margins-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("sweep.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("margins").arg("sweep.csv").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    let words = String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr);
    (w.status.code(), words, serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

const A: &str = "# open loop\nfrequency,gain dB,phase deg\n10,20,-100\n20,6,-130\n40,-6,-160\n80,-20,-200\n";
const B: &str = "frequency,gain dB,phase deg\n10,10,-100\n20,-4,-120\n40,6,-150\n80,-10,-190\n";
const D: &str = "frequency,gain dB,phase deg\n10,10,-100\n12,4,-110\n14.4,-2,-120\n17.28,-8,-130\n20.7,-12,-140\n200,-30,-170\n240,-35,-175\n";

fn check<'a>(j: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name} in {j}"))
}

#[test]
fn a_phase_margin_below_its_limit_fails_with_its_margin_and_the_gain_margin_passes() {
    let (code, words, j) = run(&["--max-step", "0.5", "--gm-min", "6", "--pm-min", "45"], A);
    assert_eq!(code, Some(3), "{words}");
    let pm = check(&j, "Phase margin");
    assert_eq!(pm["result"], "FAIL", "{words}");
    assert!((pm["value"].as_f64().unwrap() - 35.).abs() < 1e-9 && (pm["margin"].as_f64().unwrap() + 10.).abs() < 1e-9, "{pm}");
    let gm = check(&j, "Gain margin");
    assert_eq!(gm["result"], "PASS", "{words}");
    assert!((gm["value"].as_f64().unwrap() - 13.).abs() < 1e-9 && (gm["margin"].as_f64().unwrap() - 7.).abs() < 1e-9, "{gm}");
    assert!((j["gain_crossings_0db"][0]["frequency"].as_f64().unwrap() - 28.2843).abs() < 1e-3, "{j}");
    assert!((j["phase_crossings_180"][0]["frequency"].as_f64().unwrap() - 56.5685).abs() < 1e-3, "{j}");
    assert!(words.contains("loop: open"), "{words}");
}

#[test]
fn a_margin_exactly_at_its_limit_holds() {
    let (code, words, j) = run(&["--max-step", "0.5", "--gm-min", "13", "--pm-min", "35"], A);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(check(&j, "Phase margin")["result"], "PASS");
    assert!(check(&j, "Phase margin")["margin"].as_f64().unwrap().abs() < 1e-9);
    // Numbers that are not exact in a computer: 1.1 and 2.3 give a margin of 50 up to the last digit.
    let (code, words, _) = run(&["--max-step", "0.5", "--pm-min", "50"], "# open loop\n10,1.1,-120.1\n20,-2.3,-150.7\n");
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn a_phase_that_wraps_past_180_is_unwrapped() {
    // -200 written as +160: the same sweep as A.
    let wrapped = A.replace("-200", "160");
    let (code, words, j) = run(&["--max-step", "0.5", "--gm-min", "6", "--pm-min", "45"], &wrapped);
    assert_eq!(code, Some(3), "{words}");
    assert!((check(&j, "Gain margin")["value"].as_f64().unwrap() - 13.).abs() < 1e-9, "{words}");
    assert!((check(&j, "Phase margin")["value"].as_f64().unwrap() - 35.).abs() < 1e-9, "{words}");
}

#[test]
fn several_crossings_name_all_and_the_worst_counts() {
    let (code, words, j) = run(&["--open-loop", "--max-step", "0.5", "--pm-min", "45", "--gm-min", "5"], B);
    assert_eq!(code, Some(3), "{words}");
    let pm = check(&j, "Phase margin");
    assert!((pm["value"].as_f64().unwrap() - 15.).abs() < 1e-9 && (pm["margin"].as_f64().unwrap() + 30.).abs() < 1e-9, "{pm}");
    for s in ["65.7143 deg at 16.4067", "48 deg at 26.3902", "15 deg at 51.8736", "3 crossing(s)"] {
        assert!(words.contains(s), "{s} not in {words}");
    }
    assert!((check(&j, "Gain margin")["value"].as_f64().unwrap() - 6.).abs() < 1e-9, "{words}");
    // The worst one counts also when the limit is met: 15 is above 10 by 5.
    let (code, _, j) = run(&["--open-loop", "--max-step", "0.5", "--pm-min", "10"], B);
    assert_eq!(code, Some(0));
    assert!((check(&j, "Phase margin")["margin"].as_f64().unwrap() - 5.).abs() < 1e-9);
}

#[test]
fn no_crossing_in_the_sweep_is_not_checked_and_not_infinite() {
    let f = "# open loop\n10,20,-100\n20,10,-110\n40,5,-120\n80,2,-130\n";
    let (code, words, j) = run(&["--max-step", "0.5", "--gm-min", "6", "--pm-min", "45"], f);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Gain margin")["result"], "Not checked");
    assert_eq!(check(&j, "Phase margin")["result"], "Not checked");
    assert!(words.contains("not known (it is not infinite)") && !words.contains("PASS"), "{words}");
}

#[test]
fn a_coarse_step_or_a_hole_is_not_checked() {
    // A has 0.301 decades between points: over the default 0.25, so the crossing is not judged, not even as a FAIL.
    let (code, words, j) = run(&["--gm-min", "6", "--pm-min", "45"], A);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Phase margin")["result"], "Not checked");
    assert!(words.contains("too wide"), "{words}");
    // D: the crossing is in a fine step and is 63.333, but a hole stands between 20.7 and 200: no PASS over it.
    let (code, words, j) = run(&["--open-loop", "--pm-min", "45"], D);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("hole between 20.7 and 200"), "{words}");
    assert!((check(&j, "Phase margin")["value"].as_f64().unwrap_or(f64::NAN)).is_nan(), "a Not checked has no value: {words}");
    assert!(words.contains("63.3333 deg"), "what is known is said: {words}");
    // A limit that the known crossing already breaks is still a FAIL: more data cannot mend it.
    let (code, words, _) = run(&["--open-loop", "--pm-min", "70"], D);
    assert_eq!(code, Some(3), "{words}");
}

#[test]
fn a_file_cut_at_its_last_line_never_passes() {
    // A with its last row lost and no line end: the phase margin is 35 in the rows that are there, but the file may be cut.
    let cut = A.trim_end_matches('\n');
    assert!(!cut.ends_with('\n'));
    let (code, words, j) = run(&["--max-step", "0.5", "--gm-min", "13", "--pm-min", "35"], cut);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Phase margin")["result"], "Not checked");
    assert!(words.contains("may be cut") && j["cut"] == true, "{words}");
}

#[test]
fn input_that_cannot_be_read_ends_2_and_says_why() {
    let bad = |args: &[&str], file: &str, said: &str| {
        let (code, words, _) = run(args, file);
        assert_eq!(code, Some(2), "{file}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    let ok = ["--pm-min", "45", "--max-step", "0.5"];
    bad(&ok, "frequency,gain dB,phase deg\n10,20,-100\n20,6,-130\n", "does not say it is the open loop");
    bad(&ok, "# closed loop\n10,20,-100\n20,6,-130\n", "closed-loop");
    bad(&["--open-loop", "--max-step", "0.5"], "10,20,-100\n20,6,-130\n", "give a limit");
    bad(&["--open-loop", "--pm-min", "45"], "frequency,gain,phase deg\n10,20,-100\n", "does not say dB");
    bad(&["--open-loop", "--pm-min", "45"], "frequency,gain dB,phase rad\n10,20,-1\n", "radians");
    bad(&["--open-loop", "--pm-min", "45"], "10,20,-100\n10,6,-130\n", "does not rise");
    bad(&["--open-loop", "--pm-min", "45"], "10,20,-100\n20,NaN,-130\n", "not a number");
    bad(&["--open-loop", "--pm-min", "45"], "10,20,-100\n20,,-130\n", "blank");
    bad(&["--open-loop", "--pm-min", "45"], "10,20,-100\n20,6,-130\n30,5,-1\n3,0,0\n", "does not rise");
    // A decimal comma makes rows of four cells among rows of three.
    bad(&["--open-loop", "--pm-min", "45"], "10,20,-100\n20,6,-130\n3,5,1,-40\n", "4 cells");
    // A first line that is a bad number is not a heading.
    bad(&["--open-loop", "--pm-min", "45"], "10,x,-100\n20,6,-130\n", "not a number");
    bad(&["--open-loop", "--pm-min", "45"], "", "no rows");
    bad(&["--open-loop", "--pm-min", "45"], "frequency,gain dB,phase deg\n", "no rows");
    bad(&["--open-loop", "--pm-min", "45"], "0,20,-100\n20,6,-130\n", "above 0");
    bad(&["--open-loop", "--pm-min", "forty"], "10,20,-100\n", "number");
}

#[test]
fn a_sweep_of_one_point_is_not_checked() {
    let (code, words, _) = run(&["--open-loop", "--pm-min", "45"], "10,20,-100\n");
    assert_eq!(code, Some(5), "{words}");
}

/// The gain is -2 dB at 20, rises through 0 and is +4 dB where the sweep stops: the last fall through 0 dB is not in the file, whatever the crossings
/// that are there say. Phases of -100 leave 80 deg at each crossing that is seen. A sweep that stops at -4 dB cannot promise 6 dB of gain margin.
#[test]
fn a_sweep_that_stops_too_soon_does_not_pass() {
    let (code, o, _) = run(&["--open-loop", "--pm-min", "45"], "10,3,-100\n15,1,-100\n20,-2,-100\n25,1,-100\n30,4,-100\n");
    assert!(code == Some(5) && o.contains("the gain still above 0 dB"), "{o}");
    let sweep = |end: &str| format!("10,10,-100\n15,0,-120\n20,-8,-170\n25,-10,-190\n30,{end},-200\n");
    let (code, o, _) = run(&["--open-loop", "--gm-min", "6"], &sweep("-4"));
    assert!(code == Some(5) && o.contains("past its end could break the limit"), "{o}");
    let (code, o, _) = run(&["--open-loop", "--gm-min", "6"], &sweep("-14"));
    assert_eq!(code, Some(0), "{o}");
    // A limit below 0 would pass a loop that is not stable.
    assert_eq!(run(&["--open-loop", "--gm-min", "-6"], &sweep("-14")).0, Some(2));
}
