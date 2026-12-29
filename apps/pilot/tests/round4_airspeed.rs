//! Round 4, row 68: `pilot airspeed`. The public Kitplanes article "GPS-Assisted Airspeed Calibration" was opened: it shows its
//! legs only in figures (a Pulsar at about 73 KIAS, seven legs), no table of numbers, and no case of 100 true and wind 20. So the
//! cases here are MADE BY THIS TEST. By hand: true airspeed 100 kt, wind FROM 270 at 20 kt (it blows toward the east):
//!   Heading 000: ground vector (20, 100) east/north, speed sqrt(20^2 + 100^2) = 101.980390, track atan2(20, 100) = 11.309932.
//!   Heading 090: (120, 0): 120 at 90.   Heading 180: (20, -100): 101.980390 at 168.690068.   Heading 270: (-80, 0): 80 at 270.
//!   Three legs or four give the circle of radius 100 centred on (20, 0): true airspeed 100, wind FROM 270 at 20.
//!   Last leg 82 instead of 80: the least-squares circle (worked in the Kasa form) has radius 100.5038, wind 18.9951 FROM 270,
//!   residual 0.4975 kt.

use std::process::Command;

fn run(args: &[&str], file: &str) -> (Option<i32>, String, serde_json::Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round4-airspeed-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("legs.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("airspeed").arg("legs.csv").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

const OPTS: [&str; 6] = ["--unit", "kt", "--tracks", "true", "--indicated", "90 kt"];
const HEAD: &str = "ground speed,track\n";
const THREE: &str = "101.980390,11.309932\n120,90\n101.980390,168.690068\n";

fn close(a: &serde_json::Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < tol, "{a} is not {b}");
}

#[test]
fn three_legs_give_the_true_airspeed_and_the_wind_with_no_residual() {
    let (code, words, j) = run(&OPTS, &format!("{HEAD}{THREE}"));
    assert_eq!(code, Some(0), "{words}");
    close(&j["true_airspeed"], 100., 1e-4);
    close(&j["wind_speed"], 20., 1e-4);
    close(&j["wind_from_deg"], 270., 1e-4);
    assert!(j["residual"].is_null() && j["legs"] == 3, "{j}");
    assert!(words.contains("wind FROM 270.0 (true) at 20 kt") && words.contains("no residual to judge by"), "{words}");
    close(&j["tas_over_indicated"], 100. / 90., 1e-4);
}

#[test]
fn more_legs_give_the_residual() {
    let (_, _, j) = run(&OPTS, &format!("{HEAD}{THREE}80,270\n"));
    close(&j["true_airspeed"], 100., 1e-4);
    close(&j["residual"], 0., 1e-4);
    let (code, words, j) = run(&OPTS, &format!("{HEAD}{THREE}82,270\n"));
    assert_eq!(code, Some(0), "{words}");
    close(&j["true_airspeed"], 100.5038, 1e-3);
    close(&j["wind_speed"], 18.9951, 1e-3);
    close(&j["wind_from_deg"], 270., 1e-3);
    close(&j["residual"], 0.4975, 1e-3);
    assert!(words.contains("residual 0.4975 kt"), "{words}");
}

#[test]
fn legs_that_do_not_lie_on_a_circle_are_not_checked() {
    // A leg of 40 kt where 80 was: the residual is more than a tenth of the airspeed.
    let (code, words, j) = run(&OPTS, &format!("{HEAD}{THREE}40,270\n"));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["checks"][0]["result"], "Not checked");
    assert!(words.contains("do not lie on a circle"), "{words}");
}

#[test]
fn legs_that_are_nearly_parallel_are_refused() {
    let bad = |file: &str, said: &str| {
        let (code, words, _) = run(&OPTS, file);
        assert_eq!(code, Some(2), "{file}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    bad(&format!("{HEAD}100,80\n101,90\n99,100\n"), "nearly parallel");
    // The same heading and its opposite: the ground vectors lie on a line.
    bad(&format!("{HEAD}120,90\n80,270\n121,90\n"), "on a line");
    bad(&format!("{HEAD}120,90\n80,270\n"), "at least three legs");
    bad(&format!("{HEAD}120,90\n80,270\n100,x\n"), "not a number");
    bad(&format!("{HEAD}120,90\n80,270\n100,\n"), "blank");
    bad(&format!("{HEAD}120,90\n80,270\n100,400\n"), "track from 0 to 360");
    bad(&format!("{HEAD}0,90\n80,270\n100,10\n"), "ground speed above 0");
    bad("", "no rows");
    bad("120,90,1\n80,270,2\n100,10,3\n", "2 columns");
}

#[test]
fn the_unit_the_reference_and_the_indicated_speed_must_be_said() {
    let f = format!("{HEAD}{THREE}");
    for (args, said) in [(vec!["--tracks", "true", "--indicated", "90 kt"], "--unit"), (vec!["--unit", "kt", "--indicated", "90 kt"], "--tracks"), (vec!["--unit", "kt", "--tracks", "true"], "--indicated"), (vec!["--unit", "knots?", "--tracks", "true", "--indicated", "90 kt"], "not a speed unit"), (vec!["--unit", "kt", "--tracks", "true", "--indicated", "90"], "no unit")] {
        let (code, words, _) = run(&args, &f);
        assert_eq!(code, Some(2), "{words}");
        assert!(words.contains(said), "{said} not in {words}");
    }
}

#[test]
fn a_cut_last_line_is_not_used_and_two_legs_are_too_few() {
    // The last line has no line end: it is not a leg. Two legs are left.
    let (code, words, _) = run(&OPTS, &format!("{HEAD}101.980390,11.309932\n120,90\n101.980390,168.6"));
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("at least three legs"), "{words}");
}

#[test]
fn a_cut_file_with_enough_legs_left_is_not_checked() {
    let (code, words, j) = run(&OPTS, &format!("{HEAD}{THREE}80,27"));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["checks"][0]["result"], "Not checked");
    assert!(words.contains("may be cut") && words.contains("3 legs"), "{words}");
}

/// The four legs of the hand-made case: 100 kt true. At a density of 0.992250 = 0.81 x 1.225 the calibrated airspeed is 100 x 0.9 = 90 kt, so an
/// indicator that showed 87 reads 3 low (-3.3333 %) and calibrated = 1.034483 x indicated. At 0 m and 15 C the density is 101325 / (287.05287 x 288.15)
/// = 1.225000 and calibrated = true. Three legs cannot show if the wind held: no calibration passes.
#[test]
fn with_the_air_it_says_how_much_the_indicator_is_off() {
    let legs = "gs,track\n101.9803902718557,11.309932474020213\n120,90\n101.9803902718557,168.69006752597979\n80,270\n";
    let base = ["--unit", "kt", "--tracks", "true", "--indicated", "87 kt"];
    let go = |file: &str, more: &[&str]| run(&base.iter().chain(more).copied().collect::<Vec<_>>(), file);
    let (code, o, j) = go(legs, &["--density", "0.99225 kg/m3"]);
    assert_eq!(code, Some(0), "{o}");
    assert!(o.contains("calibrated airspeed 90 kt") && o.contains("reads 3 kt low (-3.3333 %)"), "{o}");
    assert!((j["calibration"]["factor"].as_f64().unwrap() - 90. / 87.).abs() < 1e-9, "{j}");
    let (code, o, j) = go(legs, &["--altitude", "0 ft", "--temperature", "15 C"]);
    assert!(code == Some(0) && (j["calibration"]["calibrated"].as_f64().unwrap() - 100.).abs() < 1e-4, "{o}");
    let (code, o, _) = go(legs, &[]);
    assert!(code == Some(0) && o.contains("not calibrated by this: that needs the air"), "{o}");
    let three = legs.rsplit_once("80,270").unwrap().0;
    let (code, o, _) = go(three, &["--density", "0.99225 kg/m3"]);
    assert!(code == Some(5) && o.contains("three legs cannot show"), "{o}");
    for bad in [&["--altitude", "0 ft"][..], &["--temperature", "15 C"], &["--density", "1.1 kg/m3", "--altitude", "0 m", "--temperature", "15 C"], &["--density", "1225 kg/m3"], &["--altitude", "0 m", "--temperature", "15"]] {
        assert_eq!(go(legs, bad).0, Some(2), "{bad:?}");
    }
}
