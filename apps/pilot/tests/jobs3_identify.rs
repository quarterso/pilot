//! Row 94, a model from a logged input and output. The outputs are the textbook step answers, written out by this test, 20
//! samples a second. First order: 1 + 2 (1 - exp(-(t - 1.2) / 0.5)) after a step at 1 s, so gain 2, time constant 0.5 s,
//! dead time 0.2 s, offset 1. Second order: 1 - exp(-z w t) sin(wd t + acos z) / sqrt(1 - z^2) with w = 4, z = 0.5.

mod round9_common;
use round9_common::*;

fn table(answer: impl Fn(f64) -> f64) -> String {
    let mut s = String::from("time,cmd,resp\n");
    for i in 0..101 {
        let t = f64::from(i) * 0.05;
        s += &format!("{t},{},{}\n", i32::from(i >= 20), answer(t));
    }
    s
}

fn go(log: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["identify"], &[("f.csv", log)], &[&["f.csv", "--input", "cmd", "--output", "resp", "--fit-min", "90 %"][..], more].concat())
}

#[test]
fn a_first_order_answer_gives_its_gain_time_constant_and_dead_time() {
    let log = table(|t| if t > 1.2 { 1. + 2. * (1. - (-(t - 1.2) / 0.5).exp()) } else { 1. });
    let (code, words, j) = go(&log, &[]);
    assert_eq!(code, Some(0), "{words}");
    let m = &j["model"];
    close(&m["gain"], 2., 1e-3);
    close(&m["time_constant_s"], 0.5, 1e-3);
    close(&m["delay_s"], 0.2, 1e-9);
    close(&m["offset"], 1., 1e-3);
    // The dead time is longer than what may be searched: no model is passed.
    assert_eq!(go(&log, &["--delay-max", "0.1 s"]).0, Some(5));
}

#[test]
fn a_second_order_answer_gives_its_frequency_and_damping() {
    let (w, z): (f64, f64) = (4., 0.5);
    let wd = w * (1. - z * z).sqrt();
    let log = table(|t| if t > 1. { 1. - (-z * w * (t - 1.)).exp() * (wd * (t - 1.) + z.acos()).sin() / (1. - z * z).sqrt() } else { 0. });
    let (code, words, j) = go(&log, &["--order", "2", "--delay-max", "0 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["model"]["natural_rad_s"], 4., 0.01);
    close(&j["model"]["damping"], 0.5, 0.005);
    close(&j["model"]["gain"], 1., 0.002);
}

#[test]
fn nothing_to_learn_from_is_not_a_pass() {
    assert_eq!(go(&table(|_| 3.), &[]).0, Some(5));
    // An answer that has nothing to do with the command fails its fit, or is at an edge of the search.
    let noise = table(|t| (t * 37.).sin());
    assert_ne!(go(&noise, &[]).0, Some(0));
    assert_eq!(run(&["identify"], &[("f.csv", table(|t| t).as_str())], &["f.csv", "--input", "cmd", "--output", "resp"]).0, Some(2));
}

/// A doublet of 1, a second each way from 1 s, and then a sweep from 0.1 to 2 Hz. Gain 2, time constant 0.5 s. The answer to
/// the doublet is three textbook step answers added, 0.2 s late. That to the sweep is integrated here in 100 steps a sample.
#[test]
fn a_doublet_and_a_sweep_each_give_the_model() {
    let step = |t: f64| if t > 0. { 2. * (1. - (-t / 0.5).exp()) } else { 0. };
    let mut doublet = String::from("time,cmd,resp\n");
    for i in 0..121 {
        let t = f64::from(i) * 0.05;
        let u = match i { 20..=39 => 1, 40..=59 => -1, _ => 0 };
        doublet += &format!("{t},{u},{}\n", step(t - 1.2) - 2. * step(t - 2.2) + step(t - 3.2));
    }
    let (code, words, j) = go(&doublet, &[]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["model"]["gain"], 2., 1e-3);
    close(&j["model"]["time_constant_s"], 0.5, 1e-3);
    close(&j["model"]["delay_s"], 0.2, 1e-9);
    let input = |t: f64| {
        let s = t - 1.;
        if s > 0. { (std::f64::consts::TAU * (0.1 * s + 0.5 * 0.095 * s * s)).sin() } else { 0. }
    };
    let (mut x, mut sweep) = (0., String::from("time,cmd,resp\n"));
    for i in 0..2101 {
        let t = f64::from(i) * 0.01;
        sweep += &format!("{t},{},{x}\n", input(t));
        for k in 0..100 {
            x += (2. * input(t + f64::from(k) * 1e-4) - x) / 0.5 * 1e-4;
        }
    }
    let (code, words, j) = go(&sweep, &["--delay-max", "0.1 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["model"]["gain"], 2., 0.05);
    close(&j["model"]["time_constant_s"], 0.5, 0.02);
    // A table whose last line may be cut.
    assert_eq!(go(doublet.trim_end(), &[]).0, Some(5));
}

/// The sideways motion of an aircraft: beta, p, r and phi in radians, aileron and rudder.
const A: [[f64; 4]; 4] = [[-0.3, 0.05, -0.98, 0.6], [-20., -8., 1.5, 0.], [8., -0.4, -1.2, 0.], [0., 1., 0.05, 0.]];
const B: [[f64; 2]; 4] = [[0., 0.1], [60., 2.], [-1., -12.], [0., 0.]];

/// Doublets of aileron and rudder, and from 12 s a sweep of the aileron. Flown by this test in steps of 1 ms, 50 rows a second.
fn aircraft(rudder: bool, follow: bool) -> String {
    let mut s = String::from("time,beta,p,r,phi,ail,rud\n");
    let mut x = [0.0_f64; 4];
    for i in 0..1251 {
        let t = f64::from(i) * 0.02;
        let mut ail = match i { 50..=74 => 0.05, 75..=99 => -0.05, _ => 0. };
        if i >= 600 {
            let w = t - 12.;
            ail = 0.03 * (std::f64::consts::TAU * (0.2 * w + 0.05 * w * w)).sin();
        }
        let mut rud = match i { 250..=279 => 0.08, 280..=309 => -0.08, _ => 0. };
        if !rudder {
            rud = 0.;
        }
        if follow {
            rud = 0.5 * ail;
        }
        s += &format!("{t},{},{},{},{},{ail},{rud}\n", x[0], x[1], x[2], x[3]);
        let rate = |x: &[f64; 4]| -> [f64; 4] { std::array::from_fn(|k| (0..4).map(|j| A[k][j] * x[j]).sum::<f64>() + B[k][0] * ail + B[k][1] * rud) };
        for _ in 0..20 {
            // The middle rule, whose error is far under a part in a thousand here.
            let one = rate(&x);
            let half: [f64; 4] = std::array::from_fn(|k| x[k] + 0.0005 * one[k]);
            let two = rate(&half);
            x = std::array::from_fn(|k| x[k] + 0.001 * two[k]);
        }
    }
    s
}

#[test]
fn row_94_the_model_of_an_aircraft_comes_from_its_doublets_and_a_sweep() {
    let ask = |log: &str, more: &[&str]| run(&["identify"], &[("f.csv", log)], &[&["f.csv", "--states", "beta, p, r, phi", "--inputs", "ail, rud", "--fit-min", "90 %"][..], more].concat());
    let log = aircraft(true, false);
    let (code, words, j) = ask(&log, &[]);
    assert_eq!(code, Some(0), "{words}");
    for k in 0..4 {
        for m in 0..4 {
            close(&j["model"]["a"][k][m], A[k][m], 0.01 + 0.01 * A[k][m].abs());
        }
        for m in 0..2 {
            close(&j["model"]["b"][k][m], B[k][m], 0.02 + 0.01 * B[k][m].abs());
        }
    }
    // The sum of the eigenvalues is the trace: -0.3 - 8 - 1.2 = -9.5.
    let poles = j["model"]["eigenvalues"].as_array().unwrap();
    assert_eq!(poles.len(), 4);
    assert!((poles.iter().map(|p| p[0].as_f64().unwrap()).sum::<f64>() + 9.5).abs() < 0.1, "{poles:?}");
    // Made from the doublets alone, it predicts the sweep that it has not seen.
    let (code, words, j) = ask(&log, &["--check-from", "12 s"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("in data that it was not made from") && j["model"]["fit_percent"][1].as_f64().unwrap() > 95., "{words}");
    // A sweep that answers in a different way (a damaged aileron) is not predicted.
    let other: String = log.lines().enumerate().map(|(i, l)| { let mut c: Vec<String> = l.split(',').map(String::from).collect(); if i > 700 { c[2] = (-c[2].parse::<f64>().unwrap()).to_string(); } c.join(",") + "\n" }).collect();
    assert_eq!(ask(&other, &["--check-from", "12 s"]).0, Some(3));
}

#[test]
fn an_aircraft_model_is_not_made_from_data_that_cannot_tell() {
    let ask = |log: &str, more: &[&str]| run(&["identify"], &[("f.csv", log)], &[&["f.csv", "--states", "beta, p, r, phi", "--inputs", "ail, rud", "--fit-min", "90 %"][..], more].concat());
    // A rudder that never moves, and one that always moves with the aileron.
    for (log, why) in [(aircraft(false, false), "rud does not change"), (aircraft(true, true), "cannot be told apart")] {
        let (code, words, _) = ask(&log, &[]);
        assert!(code == Some(5) && words.contains(why), "{why}: {words}");
    }
    let log = aircraft(true, false);
    // A second without rows, and a last line that may be cut.
    let gap: String = log.lines().enumerate().filter(|(i, _)| !(400..450).contains(i)).map(|(_, l)| format!("{l}\n")).collect();
    assert_eq!(ask(&gap, &[]).0, Some(5));
    assert_eq!(ask(log.trim_end(), &[]).0, Some(5));
    for bad in [&["--input", "ail"][..], &["--delay", "-1 s"], &["--check-from", "24.9 s"], &["--delay-max", "1 s"]] {
        assert_eq!(ask(&log, bad).0, Some(2), "{bad:?}");
    }
    for args in [&["f.csv", "--states", "p, p", "--inputs", "ail", "--fit-min", "80 %"][..], &["f.csv", "--states", "p", "--fit-min", "80 %"], &["f.csv", "--states", "p, ail", "--inputs", "ail", "--fit-min", "80 %"], &["f.csv", "--states", "p", "--inputs", "ail"], &["f.csv", "--states", "p", "--inputs", "gone", "--fit-min", "80 %"]] {
        assert_eq!(run(&["identify"], &[("f.csv", log.as_str())], args).0, Some(2), "{args:?}");
    }
}
