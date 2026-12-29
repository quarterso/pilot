//! Round 4, row 44: `pilot weather`. By hand. Limits: wind <= 15 kt, gust <= 20 kt, ceiling >= 1000 ft, visibility >= 3 statute
//! miles, crosswind <= 10 kt, age <= 60 min. Runway 31 is 310 degrees.
//!   Wind 12, gust 18, ceiling 1500, visibility 5 sm, wind from 340, observed 09:00Z, now 09:30Z:
//!     margins 3 kt, 2 kt, 500 ft, 2 sm; crosswind = 18 * sin(340 - 310 = 30 deg) = 9 kt, margin 1; age 30 min, margin 30.
//!   Wind from 010: 10 - 310 = -300 deg, sin = -0.866025, crosswind 18 * 0.866025 = 15.5885 kt, FAIL by 5.5885.
//!   Wind 16 kt FAIL by 1; ceiling 900 ft FAIL by 100; visibility 2 sm FAIL by 1; now 10:30Z is 90 min, FAIL by 30.
//!   At the limit: 15 kt = 7.716666666666667 m/s, 3 sm = 4828.032 m, 1000 ft = 304.8 m all hold with margin 0.
//!   Visibility 5 km = 5000 m against 3 sm = 4828.032 m: 171.968 m = 0.106857 sm to spare.

use std::process::Command;

const LIMITS: &str = "# limits\nWind <= 15 kt\nGust max: 20 kt\nCeiling >= 1000 ft\nVisibility min = 3 statute miles\nCrosswind <= 10 kt\nAge <= 60 min\n";

const GOOD: [&str; 18] = ["--wind", "12 kt", "--gust", "18 kt", "--ceiling", "1500 ft", "--visibility", "5 sm", "--wind-direction", "340", "--runway", "31", "--time", "2026-12-22T09:00Z", "--now", "2026-12-22T09:30Z", "--json", "--json"];

fn run(limits: &str, args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round4-weather-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("limits.txt"), limits).unwrap();
    let args: Vec<&str> = args.iter().copied().filter(|a| *a != "--json").collect();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("weather").arg("limits.txt").args(&args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

/// GOOD with some values replaced: ("--wind", "16 kt").
fn with(changes: &[(&str, &str)]) -> Vec<String> {
    let mut v: Vec<String> = GOOD.iter().map(|s| s.to_string()).collect();
    for (k, x) in changes {
        let i = v.iter().position(|a| a == k).unwrap();
        v[i + 1] = x.to_string();
    }
    v
}

fn go(changes: &[(&str, &str)]) -> (Option<i32>, String, serde_json::Value) {
    let v = with(changes);
    run(LIMITS, &v.iter().map(String::as_str).collect::<Vec<_>>())
}

fn by<'a>(j: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn margin(j: &serde_json::Value, name: &str, want: f64) {
    let m = by(j, name)["margin"].as_f64().unwrap_or_else(|| panic!("{name} has no margin: {j}"));
    assert!((m - want).abs() < 1e-3, "{name}: {m} is not {want}");
}

#[test]
fn good_weather_passes_every_limit_with_its_margin_and_shows_the_time() {
    let (code, words, j) = go(&[]);
    assert_eq!(code, Some(0), "{words}");
    for (n, m) in [("Wind", 3.), ("Gust", 2.), ("Ceiling", 500.), ("Visibility", 2.), ("Crosswind", 1.), ("Age", 30.)] {
        assert_eq!(by(&j, n)["result"], "PASS", "{words}");
        margin(&j, n, m);
    }
    assert!(words.contains("observation time: 2026-12-22 09:00:00Z (UTC)"), "{words}");
    assert_eq!(j["observation_time"], "2026-12-22T09:00:00Z");
}

#[test]
fn each_limit_fails_with_how_far_it_is_beyond() {
    for (changes, name, want) in [
        (vec![("--wind", "16 kt")], "Wind", -1.),
        (vec![("--gust", "21 kt")], "Gust", -1.),
        (vec![("--ceiling", "900 ft")], "Ceiling", -100.),
        (vec![("--visibility", "2 sm")], "Visibility", -1.),
        (vec![("--wind-direction", "010")], "Crosswind", 10. - 18. * (300f64).to_radians().sin().abs()),
        (vec![("--now", "2026-12-22T10:30Z")], "Age", -30.),
    ] {
        let (code, words, j) = go(&changes);
        assert_eq!(code, Some(3), "{name}: {words}");
        assert_eq!(by(&j, name)["result"], "FAIL", "{words}");
        margin(&j, name, want);
    }
    // Crosswind of 15.5885 kt, and of the gust, not of the wind of 12 (which would be 10.39).
    let (_, words, _) = go(&[("--wind-direction", "010")]);
    assert!(words.contains("15.5885 kt") && words.contains("5.5885 kt beyond"), "{words}");
}

#[test]
fn a_value_exactly_at_its_limit_holds_also_in_another_unit() {
    let (code, words, j) = go(&[("--wind", "15 kt"), ("--ceiling", "1000 ft"), ("--visibility", "3 statute miles"), ("--wind-direction", "310"), ("--runway", "31")]);
    assert_eq!(code, Some(0), "{words}");
    margin(&j, "Wind", 0.);
    let (code, words, j) = go(&[("--wind", "7.716666666666667 m/s"), ("--ceiling", "304.8 m"), ("--visibility", "4828.032 m")]);
    assert_eq!(code, Some(0), "{words}");
    margin(&j, "Wind", 0.);
    margin(&j, "Ceiling", 0.);
    margin(&j, "Visibility", 0.);
    let (_, _, j) = go(&[("--visibility", "5 km")]);
    margin(&j, "Visibility", 0.106857);
    // On a wind from the runway heading the crosswind is 0, not an unknown.
    let (_, _, j) = go(&[("--wind-direction", "310")]);
    margin(&j, "Crosswind", 10.);
    let (_, _, j) = go(&[("--wind-direction", "130")]);
    margin(&j, "Crosswind", 10.);
}

#[test]
fn a_missing_value_is_not_checked_and_is_never_zero() {
    let drop = |keys: &[&str]| {
        let v = with(&[]);
        let mut out = vec![];
        let mut i = 0;
        while i < v.len() {
            if keys.contains(&v[i].as_str()) {
                i += 2;
            } else {
                out.push(v[i].as_str());
                i += 1;
            }
        }
        run(LIMITS, &out)
    };
    // No gust: the gust limit and the crosswind are not checked, the rest passes; exit 5.
    let (code, words, j) = drop(&["--gust"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(by(&j, "Gust")["result"], "Not checked");
    assert_eq!(by(&j, "Crosswind")["result"], "Not checked");
    assert_eq!(by(&j, "Wind")["result"], "PASS");
    assert!(words.contains("a blank is not 0"), "{words}");
    let (code, _, j) = drop(&["--ceiling"]);
    assert_eq!((code, by(&j, "Ceiling")["result"].as_str()), (Some(5), Some("Not checked")));
    let (code, words, j) = drop(&["--runway"]);
    assert_eq!((code, by(&j, "Crosswind")["result"].as_str()), (Some(5), Some("Not checked")));
    assert!(words.contains("needs the runway"), "{words}");
    let (_, words, j) = drop(&["--wind-direction"]);
    assert_eq!(by(&j, "Crosswind")["result"], "Not checked");
    assert!(words.contains("wind direction"), "{words}");
    // No time: the age is not checked, and the page says the time was not given.
    let (code, words, j) = drop(&["--time"]);
    assert_eq!((code, by(&j, "Age")["result"].as_str()), (Some(5), Some("Not checked")));
    assert!(words.contains("observation time: not given"), "{words}");
    // A failure with something else not checked is still a failure: exit 3.
    let (code, _, _) = run(LIMITS, &["--wind", "16 kt"]);
    assert_eq!(code, Some(3));
    // A variable wind has no crosswind.
    let (_, words, j) = go(&[("--wind-direction", "VRB")]);
    assert_eq!(by(&j, "Crosswind")["result"], "Not checked");
    assert!(words.contains("variable"), "{words}");
    // An observation after now has no age.
    let (_, words, j) = go(&[("--now", "2026-12-22T08:00Z")]);
    assert_eq!(by(&j, "Age")["result"], "Not checked");
    assert!(words.contains("after now"), "{words}");
}

#[test]
fn a_file_of_values_is_read_in_the_words_people_write() {
    let d = std::env::temp_dir().join(format!("pilot-round4-weather-values-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("limits.txt"), LIMITS).unwrap();
    std::fs::write(d.join("v.txt"), "# observed\nWind: 12 kt\nGust 18 kt\nCeiling = 1500 ft\nVisibility: 5 statute miles\nWind direction: 340\nRunway: 31\nTime 2026-12-22T09:00Z\n").unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).args(["weather", "limits.txt", "--values", "v.txt", "--now", "2026-12-22T09:30Z"]).args(extra).current_dir(&d).output().unwrap();
    let w = ask(&[]);
    assert_eq!(w.status.code(), Some(0), "{}", String::from_utf8_lossy(&w.stdout));
    let j: serde_json::Value = serde_json::from_slice(&ask(&["--json"]).stdout).unwrap();
    margin(&j, "Crosswind", 1.);
    margin(&j, "Age", 30.);
    // The same value in the file and on the line is refused, not taken from one of them.
    let w = ask(&["--wind", "13 kt"]);
    assert_eq!(w.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&w.stderr).contains("given twice"), "{}", String::from_utf8_lossy(&w.stderr));
}

#[test]
fn input_that_cannot_be_read_ends_2() {
    let bad = |limits: &str, args: &[&str], said: &str| {
        let (code, words, _) = run(limits, args);
        assert_eq!(code, Some(2), "{limits} {args:?}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    bad(LIMITS, &["--wind", "12"], "no unit");
    bad(LIMITS, &["--wind", "12 furlongs"], "not known");
    bad(LIMITS, &["--wind", "nan kt"], "number");
    bad(LIMITS, &["--wind", "-5 kt"], "0 or more");
    bad(LIMITS, &["--wind", "12 kt", "--wind", "13 kt"], "given twice");
    bad(LIMITS, &["--time", "2026-12-22T09:00"], "end it with Z");
    bad(LIMITS, &["--time", "yesterday Z"], "should look like");
    bad(LIMITS, &["--runway", "47"], "runway");
    bad(LIMITS, &["--wind-direction", "400"], "0 to 360");
    bad("Wind >= 15 kt\n", &[], "a most");
    bad("Ceiling <= 1000 ft\n", &[], "a least");
    bad("Rain <= 3 mm\n", &[], "not a limit of weather");
    bad("Wind 15 kt\n", &[], "say <= or max");
    bad("Wind <= 15\n", &[], "no unit");
    bad("Wind <= 15 kt\nWind <= 20 kt\n", &[], "written twice");
    bad("Age <= 60\n", &[], "needs a unit");
    bad("# nothing\n", &[], "no limits");
    bad("Wind <= 15 kt\n", &["--rain", "3"], "unknown flag");
}

/// "3 statute miles" cut after "3 m" is a limit of 3 meters, which any visibility holds: a file with no line end passes nothing, and still fails.
/// A steady wind of 25 kt is above a gust limit of 20 kt, whatever the gust says.
#[test]
fn a_cut_file_passes_nothing_and_a_steady_wind_counts_as_a_gust() {
    let (code, o, _) = run("Visibility >= 3 m", &["--visibility", "1 sm"]);
    assert!(code == Some(5) && o.contains("ends with no line end"), "{o}");
    let (code, o, _) = run("Visibility >= 3 sm", &["--visibility", "1 sm"]);
    assert_eq!(code, Some(3), "{o}");
    let (code, o, _) = run("Gust <= 20 kt\n", &["--wind", "25 kt", "--gust", "0 kt"]);
    assert_eq!(code, Some(3), "{o}");
}
