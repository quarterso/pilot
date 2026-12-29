//! Round 8, row 66: `pilot thrust`. The stand test points are MADE BY THIS TEST (a made-up motor and propeller).
//! Set A: throttle 10 20 ... 100 %, thrust 0.52 1.01 1.49 2.02 2.5 2.98 3.52 3.99 4.5 5.0 N.
//!   Line fit by hand (python3, normal equations): a = 0.012000000000000099, b = 0.04983636363636364. Residuals (measured less curve):
//!   0.009636 0.001273 -0.017091 0.014545 -0.003818 -0.022182 0.019455 -0.008909 0.002727 0.004364; residual standard deviation
//!   (n - 2) 0.014093841337135954, R squared 0.999922452389072.
//!   Tolerance 0.03 N: every point is within. Tolerance 0.02 N: only the point at 60 % (-0.022182) is beyond, so the curve holds
//!   from 10 % to 50 % (5 points) and again from 70 % to 100 % (4 points): the longest stretch is 10 to 50.
//! Set B (the last two points flatten): thrust 0.5 1.0 1.5 2.0 2.5 3.0 3.5 4.0 4.2 4.2 N. Line fit a = 0.2, b = 0.04436363636363636;
//!   residuals -0.14364 -0.08727 -0.03091 0.02545 0.08182 0.13818 0.19455 0.25091 0.00727 -0.43636. Tolerance 0.1 N: the points at
//!   20, 30, 40 and 50 % are within (-0.087, -0.031, 0.025, 0.082), the longest stretch: from 20 % to 50 %. At 30 % the curve is
//!   0.2 + 0.04436363636363636 * 30 = 1.530909; at 80 % it would be 3.7491, which is never given.
//! Set C (exact): thrust = 0.5 + 0.1 x + 0.002 x^2 for x = 10 ... 100: a parabola, y(55) = 12.05, y(120) = 41.3.
//! Set D (exact): thrust = 0.0003 x^2 for x = 10 ... 100: a power curve with a = 0.0003, b = 2, y(55) = 0.9075.

use std::process::Command;

use serde_json::Value;

fn run(file: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-thrust-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("s.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("thrust").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

const X: [f64; 10] = [10., 20., 30., 40., 50., 60., 70., 80., 90., 100.];
const A: [f64; 10] = [0.52, 1.01, 1.49, 2.02, 2.5, 2.98, 3.52, 3.99, 4.5, 5.0];
const B: [f64; 10] = [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.2, 4.2];

fn table(y: &[f64]) -> String {
    let mut s = String::from("throttle (%),thrust (N)\n");
    for (a, b) in X.iter().zip(y) {
        s += &format!("{a},{b}\n");
    }
    s
}

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

const BASE: [&str; 5] = ["s.csv", "--x", "throttle", "--y", "thrust", ];

fn go(file: &str, extra: &[&str]) -> (Option<i32>, String, Value) {
    let mut a: Vec<&str> = BASE.to_vec();
    a.extend_from_slice(extra);
    run(file, &a)
}

#[test]
fn a_line_through_set_a_by_hand() {
    let (code, words, j) = go(&table(&A), &["--model", "line", "--tolerance", "0.03 N"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["numbers"][0]["value"], 0.012000000000000099, 1e-9);
    close(&j["numbers"][1]["value"], 0.04983636363636364, 1e-9);
    close(&j["residual_sd"], 0.014093841337135954, 1e-9);
    close(&j["r_squared"], 0.999922452389072, 1e-9);
    let want = [0.009636, 0.001273, -0.017091, 0.014545, -0.003818, -0.022182, 0.019455, -0.008909, 0.002727, 0.004364];
    for (p, w) in j["points"].as_array().unwrap().iter().zip(want) {
        close(&p["residual"], w, 1e-6);
    }
    close(&j["holds_from"], 10., 1e-12);
    close(&j["holds_to"], 100., 1e-12);
    close(&j["measured_from"], 10., 1e-12);
    assert!(words.contains("the curve holds over the whole measured range"), "{words}");
    // A tolerance of 0.02: only the point at 60 % is beyond, and the longest stretch is 10 to 50.
    let (code, words, j) = go(&table(&A), &["--model", "line", "--tolerance", "0.02 N"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["holds_from"], 10., 1e-12);
    close(&j["holds_to"], 50., 1e-12);
    assert!(words.contains("the curve holds from x 10 to 50 %") && words.contains("beyond it: line(s) 7"), "{words}");
    close(&check(&j, "Curve within tolerance")["value"], 0.022182, 1e-6);
    close(&check(&j, "Curve within tolerance")["margin"], 0.02 - 0.022182, 1e-6);
}

#[test]
fn exactly_at_the_tolerance_passes_just_past_it_fails() {
    // The worst residual of set A is that of the point at 60 %. Written to the digits that it has, in the unit of the file.
    let (_, _, j) = go(&table(&A), &["--model", "line", "--tolerance", "0.03 N"]);
    let worst = j["points"].as_array().unwrap().iter().map(|p| p["residual"].as_f64().unwrap().abs()).fold(0., f64::max);
    let (code, words, _) = go(&table(&A), &["--model", "line", "--tolerance", &format!("{worst} N")]);
    assert_eq!(code, Some(0), "{words}");
    let (code, _, _) = go(&table(&A), &["--model", "line", "--tolerance", &format!("{} N", worst * 0.999)]);
    assert_eq!(code, Some(3));
}

#[test]
fn the_range_where_it_holds_and_no_value_outside_it() {
    let (code, words, j) = go(&table(&B), &["--model", "line", "--tolerance", "0.1 N", "--at", "30 %", "--at", "80 %"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["numbers"][0]["value"], 0.2, 1e-9);
    close(&j["numbers"][1]["value"], 0.04436363636363636, 1e-9);
    close(&j["holds_from"], 20., 1e-12);
    close(&j["holds_to"], 50., 1e-12);
    close(&j["measured_to"], 100., 1e-12);
    assert_eq!(j["values"].as_array().unwrap().len(), 1);
    close(&j["values"][0]["y"], 1.530909090909, 1e-9);
    assert!(words.contains("1.5309"), "{words}");
    assert!(words.contains("outside the range 20 to 50 % where the curve holds: no value is given"), "{words}");
    assert!(!check(&j, "Value at x = 80 %")["detail"].as_str().unwrap().contains("3.74"), "no value outside the range: {words}");
    assert_eq!(check(&j, "Value at x = 80 %")["result"], "Not checked");
    assert_eq!(check(&j, "Value at x = 30 %")["result"], "PASS");
    // Even a value past the measured range, when the whole fit holds, is not given.
    let (code, words, j) = go(&table(&A), &["--model", "line", "--tolerance", "0.03 N", "--at", "120 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Value at x = 120 %")["result"], "Not checked");
    assert!(!check(&j, "Value at x = 120 %")["detail"].as_str().unwrap().contains("5.99"), "{words}");
}

#[test]
fn a_parabola_is_the_default_and_a_power_curve_is_a_choice() {
    let c: Vec<f64> = X.iter().map(|x| 0.5 + 0.1 * x + 0.002 * x * x).collect();
    let (code, words, j) = go(&table(&c), &["--tolerance", "0.001 N", "--at", "55 %"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["model"], "Parabola");
    close(&j["numbers"][0]["value"], 0.5, 1e-6);
    close(&j["numbers"][1]["value"], 0.1, 1e-7);
    close(&j["numbers"][2]["value"], 0.002, 1e-8);
    close(&j["values"][0]["y"], 12.05, 1e-6);
    assert!(words.contains("the default"), "{words}");
    let (code, words, j) = go(&table(&c), &["--tolerance", "0.001 N", "--at", "120 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(!words.contains("41.3"), "{words}");
    assert!(j["values"].as_array().unwrap().is_empty());
    let d: Vec<f64> = X.iter().map(|x| 0.0003 * x * x).collect();
    let (code, words, j) = go(&table(&d), &["--model", "power", "--tolerance", "0.001 N", "--at", "55 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["numbers"][0]["value"], 0.0003, 1e-8);
    close(&j["numbers"][1]["value"], 2., 1e-6);
    close(&j["values"][0]["y"], 0.9075, 1e-6);
    // A percent tolerance: 1 % of the largest thrust (5.0 N) is 0.05 N.
    let (code, words, j) = go(&table(&A), &["--model", "line", "--tolerance", "1 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["tolerance"], 0.05, 1e-12);
}

#[test]
fn units_come_from_the_heading_or_the_line_and_are_converted_for_the_tolerance() {
    // Thrust in grams-force with the unit on the command line: 0.03 N is 3.059 gf.
    let mut s = String::from("throttle (%),thrust\n");
    for (x, y) in X.iter().zip(&A) {
        s += &format!("{x},{}\n", y / 9.80665e-3);
    }
    let (code, words, _) = go(&s, &["--model", "line", "--y-unit", "gf", "--tolerance", "0.03 N"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, _, _) = go(&s, &["--model", "line", "--y-unit", "gf", "--tolerance", "0.02 N"]);
    assert_eq!(code, Some(3));
    // Throttle as microseconds of pulse, with the unit on the line, and --at in the same unit.
    let s = "pulse,thrust (N)\n1100,0.52\n1200,1.01\n1300,1.49\n1400,2.02\n1500,2.5\n1600,2.98\n";
    let (code, words, j) = go_with(s, &["--x", "pulse", "--x-unit", "us", "--y", "thrust", "--model", "line", "--tolerance", "0.1 N", "--at", "1350 us"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["values"][0]["x"], 1350., 1e-9);
}

fn go_with(file: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    let mut a = vec!["s.csv"];
    a.extend_from_slice(args);
    run(file, &a)
}

#[test]
fn too_few_points_and_a_cut_file_are_not_checked() {
    let (code, words, _) = go("throttle (%),thrust (N)\n10,0.5\n20,1\n30,1.6\n40,2\n", &["--model", "line", "--tolerance", "0.1 N"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("not fitted"), "{words}");
    let t = table(&A);
    let (code, words, _) = go(t.trim_end(), &["--model", "line", "--tolerance", "0.03 N"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
    // A fail stays a fail with the cut file.
    let (code, _, _) = go(t.trim_end(), &["--model", "line", "--tolerance", "0.01 N"]);
    assert_eq!(code, Some(3));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = table(&A);
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let with = |extra: &[&str]| -> Vec<String> {
        let mut a = BASE.to_vec();
        a.extend_from_slice(extra);
        a.iter().map(|s| s.to_string()).collect()
    };
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no x", ok.clone(), v(&["s.csv", "--y", "thrust", "--tolerance", "0.03 N"])),
        ("no y", ok.clone(), v(&["s.csv", "--x", "throttle", "--tolerance", "0.03 N"])),
        ("no tolerance", ok.clone(), with(&[])),
        ("a tolerance with no unit", ok.clone(), with(&["--tolerance", "0.03"])),
        ("a tolerance of zero", ok.clone(), with(&["--tolerance", "0 N"])),
        ("a negative tolerance", ok.clone(), with(&["--tolerance", "-0.03 N"])),
        ("a tolerance in another unit than y", ok.clone(), with(&["--tolerance", "0.03 A"])),
        ("a model that is not known", ok.clone(), with(&["--tolerance", "0.03 N", "--model", "cubic"])),
        ("x and y the same column", ok.clone(), v(&["s.csv", "--x", "thrust", "--y", "thrust", "--tolerance", "0.03 N"])),
        ("a column that is not there", ok.clone(), v(&["s.csv", "--x", "rpm", "--y", "thrust", "--tolerance", "0.03 N"])),
        ("no unit for x", ok.replace("throttle (%)", "throttle"), with(&["--tolerance", "0.03 N"])),
        ("no unit for y", ok.replace("thrust (N)", "thrust"), with(&["--tolerance", "0.03 N"])),
        ("the heading and --y-unit differ", ok.clone(), with(&["--tolerance", "0.03 N", "--y-unit", "gf"])),
        ("a power curve with x of zero", ok.replace("10,0.52", "0,0.52"), with(&["--tolerance", "0.03 N", "--model", "power"])),
        ("a number that is nan", ok.replace("30,1.49", "30,nan"), with(&["--tolerance", "0.03 N"])),
        ("a number that is inf", ok.replace("30,1.49", "30,inf"), with(&["--tolerance", "0.03 N"])),
        ("a word in a number cell", ok.replace("30,1.49", "30,high"), with(&["--tolerance", "0.03 N"])),
        ("a blank cell", ok.replace("30,1.49", "30,"), with(&["--tolerance", "0.03 N"])),
        ("a decimal comma", ok.replace("30,1.49", "30,1,49"), with(&["--tolerance", "0.03 N"])),
        ("a file with only a heading", "throttle (%),thrust (N)\n".to_string(), with(&["--tolerance", "0.03 N"])),
        ("a file with no heading", "10,0.52\n20,1.01\n30,1.49\n".to_string(), with(&["--tolerance", "0.03 N"])),
        ("an empty file", String::new(), with(&["--tolerance", "0.03 N"])),
        ("an --at in another unit than x", ok.clone(), with(&["--tolerance", "0.03 N", "--at", "5 N"])),
        ("an --at with no unit", ok.clone(), with(&["--tolerance", "0.03 N", "--at", "50"])),
        ("every x the same", "throttle (%),thrust (N)\n50,1\n50,1.1\n50,1.2\n50,1.1\n50,1\n50,1.3\n".to_string(), with(&["--tolerance", "0.03 N", "--model", "line"])),
        ("an unknown flag", ok.clone(), with(&["--tolerance", "0.03 N", "--wrong"])),
        ("a file that is not there", ok.clone(), v(&["gone.csv", "--x", "throttle", "--y", "thrust", "--tolerance", "0.03 N"])),
    ];
    for (name, file, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&file, &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}
