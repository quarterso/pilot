//! Round 9, row 65: `pilot hover`. The tables are made up (one motor with its propeller). Worked by hand and a second way (python3):
//! Aircraft 1.2 kg, 4 rotors: weight 1.2 x 9.80665 = 11.76798 N, 2.941995 N for each rotor. Table P (thrust N, power W, throttle %):
//!   0.5 5 20; 1.5 20 35; 2.5 40 50; 3.5 70 62; 5.0 125 80; 6.5 200 100.
//!   The hover point is between 2.5 N and 3.5 N, at 0.441995 of the way: 40 + 30 x 0.441995 = 53.25985 W for a motor, throttle
//!   50 + 12 x 0.441995 = 55.30394 %. All four and 5 W of other load: 218.0394 W. A battery of 100 Wh with a reserve of 20 % gives
//!   80 Wh = 288000 J: 1320.8622 s = 22.01437 min. Thrust margin 4 x 6.5 / 11.76798 = 2.209385.
//! Table C (thrust N, current A): 0.5 0.3; 1.5 1.1; 2.5 2.0; 3.5 3.4; 5.0 6.0; 6.5 9.5: 2.618793 A each, 4 x 2.618793 + 0.3 A = 10.775172 A;
//!   capacity 5000 mAh less 1000 mAh = 14400 C: 1336.4056 s. With a capacity of 100 Wh less 20 % and 22.2 V: (10.775172 x 22.2) W:
//!   1203.969 s. The power table P with a capacity of 5000 mAh less 20 % and 22.2 V: 218.0394 / 22.2 = 9.8216 A: 1466.157 s.
//! On the edge (table G, thrust in gf): 1 kg, 2 rotors, 500 gf is 4.903325 N, the half of the weight. 100 gf 10 W; 300 gf 30 W; 500 gf 50 W;
//!   700 gf 80 W; 1000 gf 150 W. The hover is at the row of 500 gf: 100 W for the two, no other load. 100 Wh with a reserve of 0 % gives exactly
//!   60 min. The largest thrust of two rotors is 2000 gf = 2 x the weight: a minimum ratio of 2 passes, 2.001 fails.

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["hover"];

const P: &str = "thrust (N),power (W),throttle (%)\n0.5,5,20\n1.5,20,35\n2.5,40,50\n3.5,70,62\n5.0,125,80\n6.5,200,100\n";
const C: &str = "thrust (N),current (A)\n0.5,0.3\n1.5,1.1\n2.5,2.0\n3.5,3.4\n5.0,6.0\n6.5,9.5\n";
const G: &str = "thrust (gf),power (W)\n100,10\n300,30\n500,50\n700,80\n1000,150\n";

fn hover(table: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(CMD, &[("m.csv", table)], &[&["m.csv"], extra].concat())
}

const BASE: [&str; 8] = ["--mass", "1.2 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %"];

fn with(extra: &[&'static str]) -> Vec<&'static str> {
    let mut v = BASE.to_vec();
    v.extend_from_slice(extra);
    v
}

/// As the help writes it, without quotes: a shell makes a word of the number and one of the unit.
#[test]
fn a_value_and_its_unit_can_be_two_words() {
    let split: Vec<&str> = with(&["--capacity", "100 Wh", "--min-time", "20 min", "--max-throttle", "60 %"]).iter().flat_map(|w| w.split(' ')).collect();
    let (code, words, j) = hover(P, &split);
    assert_eq!(code, Some(0), "{words}");
    close(&j["weight_n"], 11.76798, 1e-9);
    let (code, words, _) = hover(P, &["--mass", "1.2", "stone"]);
    assert!(code == Some(2) && words.contains("needs quotes"), "{words}");
}

#[test]
fn the_hover_point_the_margin_and_the_time_by_hand() {
    let (code, words, j) = hover(P, &with(&["--capacity", "100 Wh", "--min-thrust-ratio", "2", "--min-time", "20 min", "--max-throttle", "60 %"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["weight_n"], 11.76798, 1e-9);
    close(&j["thrust_each_n"], 2.941995, 1e-9);
    close(&j["hover_draw_each"], 53.25985, 1e-6);
    close(&j["hover_throttle_percent"], 55.30394, 1e-6);
    close(&j["total_draw"], 218.0394, 1e-6);
    close(&j["hover_time_s"], 1320.8621928, 1e-4);
    close(&j["thrust_ratio"], 2.2093851, 1e-6);
    close(&check(&j, "Thrust margin")["margin"], 0.2093851, 1e-6);
    close(&check(&j, "Hover time")["margin"], 120.8621928, 1e-4);
    close(&check(&j, "Hover throttle")["margin"], 4.69606, 1e-4);
    assert!(words.contains("between the table lines 4 and 5"), "{words}");
    assert!(words.contains("still air"), "{words}");
    // Each limit on the other side fails.
    assert_eq!(hover(P, &with(&["--capacity", "100 Wh", "--min-time", "23 min"])).0, Some(3));
    assert_eq!(hover(P, &with(&["--capacity", "100 Wh", "--min-thrust-ratio", "2.3"])).0, Some(3));
    assert_eq!(hover(P, &with(&["--capacity", "100 Wh", "--max-throttle", "55 %"])).0, Some(3));
}

#[test]
fn current_and_power_are_changed_only_with_a_voltage() {
    let args = ["--mass", "1.2 kg", "--rotors", "4", "--reserve", "20 %", "--capacity", "5000 mAh", "--other-load", "0.3 A", "--min-time", "20 min"];
    let (code, words, j) = hover(C, &args);
    assert_eq!(code, Some(0), "{words}");
    close(&j["total_draw"], 10.775172, 1e-6);
    close(&j["hover_time_s"], 1336.4055813, 1e-4);
    assert!(!words.contains("nominal voltage"), "{words}");
    // The same table with a capacity in energy needs the voltage.
    let args_wh = ["--mass", "1.2 kg", "--rotors", "4", "--reserve", "20 %", "--capacity", "100 Wh", "--other-load", "0.3 A", "--min-time", "15 min"];
    let (code, words, _) = hover(C, &args_wh);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("--voltage"), "{words}");
    let mut with_v = args_wh.to_vec();
    with_v.extend_from_slice(&["--voltage", "22.2 V"]);
    let (code, words, j) = hover(C, &with_v);
    assert_eq!(code, Some(0), "{words}");
    close(&j["hover_time_s"], 1203.9689922, 1e-3);
    assert!(words.contains("a nominal voltage of 22.2 V was used"), "{words}");
    // A power table against a charge.
    let (code, words, j) = hover(P, &with(&["--capacity", "5000 mAh", "--voltage", "22.2 V", "--min-time", "20 min"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["hover_time_s"], 1466.157034, 1e-3);
    // The other load as a current against a power table needs the voltage too.
    let (code, words, _) = hover(P, &["--mass", "1.2 kg", "--rotors", "4", "--reserve", "20 %", "--capacity", "100 Wh", "--other-load", "0.3 A", "--min-time", "20 min"]);
    assert_eq!(code, Some(2), "{words}");
}

#[test]
fn exactly_at_the_limit_passes_and_a_little_past_it_fails() {
    let a = |extra: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["--mass", "1 kg", "--rotors", "2", "--other-load", "0 W", "--reserve", "0 %", "--capacity", "100 Wh"];
        v.extend_from_slice(extra);
        v
    };
    let (code, words, j) = hover(G, &a(&["--min-time", "60 min"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["hover_time_s"], 3600., 1e-6);
    close(&check(&j, "Hover time")["margin"], 0., 1e-6);
    assert_eq!(hover(G, &a(&["--min-time", "60.01 min"])).0, Some(3));
    let (code, words, j) = hover(G, &a(&["--min-thrust-ratio", "2"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["thrust_ratio"], 2., 1e-9);
    assert_eq!(hover(G, &a(&["--min-thrust-ratio", "2.001"])).0, Some(3));
}

#[test]
fn an_aircraft_too_heavy_or_too_light_for_the_table_is_never_extrapolated() {
    // 3 kg: 7.35 N each, above the 6.5 N of the table: it cannot lift off, FAIL, and the time is not given.
    let heavy = ["--mass", "3 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %", "--capacity", "100 Wh", "--min-time", "5 min", "--min-thrust-ratio", "1.5"];
    let (code, words, j) = hover(P, &heavy);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Thrust margin")["result"], "FAIL");
    assert_eq!(check(&j, "Hover time")["result"], "Not checked");
    assert!(words.contains("cannot hover"), "{words}");
    // 0.1 kg: 0.245 N each, below the 0.5 N of the first row: Not checked.
    let light = ["--mass", "0.1 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %", "--capacity", "100 Wh", "--min-time", "5 min"];
    let (code, words, j) = hover(P, &light);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Hover time")["detail"].as_str().unwrap().contains("nothing is extrapolated"), "{words}");
    // A table that is too thin.
    let thin = "thrust (N),power (W)\n1,10\n3,40\n5,100\n";
    let (code, words, _) = hover(thin, &["--mass", "0.4 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %", "--capacity", "100 Wh", "--min-time", "5 min"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("at least 5 are needed"), "{words}");
    // The draw falls where the thrust rises: not interpolated.
    let dip = P.replace("3.5,70,62", "3.5,30,62");
    let (code, words, _) = hover(&dip, &with(&["--capacity", "100 Wh", "--min-time", "20 min"]));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("the draw falls"), "{words}");
}

#[test]
fn rows_in_any_order_and_a_log_style_table_with_other_units() {
    let shuffled = "throttle (%),power (W),thrust (N)\n80,125,5.0\n20,5,0.5\n100,200,6.5\n50,40,2.5\n35,20,1.5\n62,70,3.5\n";
    let (code, words, j) = hover(shuffled, &with(&["--capacity", "100 Wh", "--min-time", "20 min"]));
    assert_eq!(code, Some(0), "{words}");
    close(&j["hover_time_s"], 1320.8621928, 1e-4);
    // Thrust in kgf and lbf.
    let kgf = "thrust (kgf),power (kW)\n0.05,0.005\n0.15,0.02\n0.25,0.04\n0.35,0.07\n0.5,0.125\n0.66,0.2\n";
    let (code, words, j) = hover(kgf, &with(&["--capacity", "100 Wh", "--min-time", "1 min"]));
    assert_eq!(code, Some(0), "{words}");
    assert!(j["hover_time_s"].as_f64().unwrap() > 600., "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = ["m.csv", "--mass", "1.2 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %", "--capacity", "100 Wh", "--min-time", "20 min"];
    let swap = |from: &str, to: &str| -> Vec<&'static str> {
        let mut v: Vec<&'static str> = ok.to_vec();
        if let Some(i) = v.iter().position(|x| *x == from) {
            if to.is_empty() {
                v.drain(i..=i + 1);
            } else {
                v[i + 1] = Box::leak(to.to_string().into_boxed_str());
            }
        }
        v
    };
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("no mass", P.to_string(), swap("--mass", "")),
        ("a mass with no unit", P.to_string(), swap("--mass", "1.2")),
        ("a mass in metres", P.to_string(), swap("--mass", "1.2 m")),
        ("a mass of zero", P.to_string(), swap("--mass", "0 kg")),
        ("no rotors", P.to_string(), swap("--rotors", "")),
        ("0 rotors", P.to_string(), swap("--rotors", "0")),
        ("2.5 rotors", P.to_string(), swap("--rotors", "2.5")),
        ("no other load", P.to_string(), swap("--other-load", "")),
        ("an other load below 0", P.to_string(), swap("--other-load", "-5 W")),
        ("no reserve", P.to_string(), swap("--reserve", "")),
        ("a reserve of 100 %", P.to_string(), swap("--reserve", "100 %")),
        ("a reserve in the wrong kind of unit", P.to_string(), swap("--reserve", "10 A")),
        ("no capacity", P.to_string(), swap("--capacity", "")),
        ("a capacity of zero", P.to_string(), swap("--capacity", "0 Wh")),
        ("no limit at all", P.to_string(), swap("--min-time", "")),
        ("a time limit with no unit", P.to_string(), swap("--min-time", "20")),
        ("a ratio limit of zero", P.to_string(), vec!["m.csv", "--mass", "1.2 kg", "--rotors", "4", "--other-load", "5 W", "--reserve", "20 %", "--capacity", "100 Wh", "--min-thrust-ratio", "0"]),
        ("a throttle limit with no throttle column", C.to_string(), vec!["m.csv", "--mass", "1.2 kg", "--rotors", "4", "--other-load", "0.3 A", "--reserve", "20 %", "--capacity", "5000 mAh", "--max-throttle", "60 %"]),
        ("a table with no heading", P.lines().skip(1).collect::<Vec<_>>().join("\n") + "\n", ok.to_vec()),
        ("a table with no unit", P.replace("(N)", ""), ok.to_vec()),
        ("a table with thrust in volts", P.replace("(N)", "(V)"), ok.to_vec()),
        ("a table with power in newtons", P.replace("power (W)", "power (N)"), ok.to_vec()),
        ("a table with both power and current", "thrust (N),power (W),current (A)\n1,10,1\n2,20,2\n".to_string(), ok.to_vec()),
        ("a table with no thrust column", "power (W)\n1\n2\n3\n".to_string(), ok.to_vec()),
        ("two rows with the same thrust", P.replace("1.5,20,35", "2.5,20,35"), ok.to_vec()),
        ("a thrust below 0", P.replace("0.5,5,20", "-0.5,5,20"), ok.to_vec()),
        ("a draw below 0 (written with a minus sign)", P.replace("5.0,125,80", "5.0,-125,80"), ok.to_vec()),
        ("a throttle of 120 %", P.replace("6.5,200,100", "6.5,200,120"), ok.to_vec()),
        ("a number that is nan", P.replace("5.0,125,80", "5.0,nan,80"), ok.to_vec()),
        ("a blank cell", P.replace("5.0,125,80", "5.0,,80"), ok.to_vec()),
        ("a decimal comma", P.replace("2.5,40,50", "2,5,40,50"), ok.to_vec()),
        ("a word in a number cell", P.replace("125", "much"), ok.to_vec()),
        ("a table cut at its end", P.trim_end().to_string(), ok.to_vec()),
        ("an empty file", String::new(), ok.to_vec()),
        ("a flag twice", P.to_string(), [&ok[..], &["--rotors", "4"]].concat()),
        ("an unknown flag", P.to_string(), [&ok[..], &["--wrong"]].concat()),
    ];
    refused(CMD, "m.csv", cases);
}
