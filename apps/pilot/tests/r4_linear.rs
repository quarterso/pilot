//! Row 64, trim and the linear model about it, on the example aircraft. The matrices are compared with the motions that
//! `pilot plane` finds by a way of their own: the roots add up to the trace and multiply to the determinant.

mod round9_common;
use round9_common::*;
use serde_json::Value;

type M4 = [[f64; 4]; 4];

fn matrix(v: &Value) -> M4 {
    std::array::from_fn(|i| std::array::from_fn(|j| v[i][j].as_f64().unwrap()))
}

fn det(a: M4) -> f64 {
    // By elimination with the largest pivot.
    let (mut a, mut d) = (a, 1.);
    for k in 0..4 {
        let big = (k..4).max_by(|x, y| a[*x][k].abs().total_cmp(&a[*y][k].abs())).unwrap();
        if big != k {
            a.swap(big, k);
            d = -d;
        }
        d *= a[k][k];
        for i in k + 1..4 {
            let f = a[i][k] / a[k][k];
            for j in k..4 {
                a[i][j] -= f * a[k][j];
            }
        }
    }
    d
}

/// The sum and the product of the roots of the motions with these names. A swinging one stands for two roots.
fn roots(j: &Value, names: &[&str]) -> (f64, f64) {
    j["modes"].as_array().unwrap().iter().filter(|m| names.iter().any(|n| m["name"].as_str().unwrap() == *n)).fold((0., 1.), |s, m| {
        let (re, im) = (m["real_1_s"].as_f64().unwrap(), m["imaginary_rad_s"].as_f64().unwrap());
        if im > 0. { (s.0 + 2. * re, s.1 * (re * re + im * im)) } else { (s.0 + re, s.1 * re) }
    })
}

#[test]
fn row_64_an_aircraft_is_trimmed_and_its_linear_model_has_the_same_motions() {
    let d = folder();
    put(&d, &[("a.plane", pilot::plane::doc::FIRST)]);
    let (code, words, j) = once(&d, &["linear"], &["a.plane", "--out", "m.json"]);
    assert_eq!(code, Some(0), "{words}");
    let (_, _, plane) = once(&d, &["plane"], &["a.plane"]);
    // Level flight: lift is weight, and the speed is that of `pilot plane`.
    let v = j["speed_m_s"].as_f64().unwrap();
    close(&plane["cruise"]["speed_m_s"], v, 1e-9);
    let lift = 0.5 * j["air_density_kg_m3"].as_f64().unwrap() * v * v * plane["wing_area_m2"].as_f64().unwrap() * j["trim"]["cl"].as_f64().unwrap();
    assert!((lift - 9.80665 * j["mass_kg"].as_f64().unwrap()).abs() < 1e-6, "{lift}");
    let (long, wide) = (matrix(&j["longitudinal"]["a"]), matrix(&j["lateral"]["a"]));
    let names: Vec<&str> = plane["modes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 5, "two along and three to the side: {names:?}");
    for (a, part) in [(long, &names[..2]), (wide, &names[2..])] {
        let (sum, product) = roots(&plane, part);
        let trace: f64 = (0..4).map(|i| a[i][i]).sum();
        assert!((trace - sum).abs() < 1e-5 * (1. + trace.abs()), "{trace} {sum}");
        let is = det(a);
        assert!((is - product).abs() < 1e-4 * (1. + is.abs()), "{is} {product}");
    }
    // Trailing edge down pitches the nose down, and the two controls to the side turn it the right way.
    let b = |k: &str, i: usize, n: usize| j[k]["b"][i][n].as_f64().unwrap();
    assert!(b("longitudinal", 2, 0) < 0. && b("lateral", 1, 0) > 0. && b("lateral", 2, 1) > 0., "{words}");
    let kept: Value = serde_json::from_slice(&std::fs::read(d.join("m.json")).unwrap()).unwrap();
    assert_eq!(kept["longitudinal"]["a"], j["longitudinal"]["a"]);
    // Never over a file that is there.
    assert_eq!(once(&d, &["linear"], &["a.plane", "--out", "m.json"]).0, Some(2));
}

#[test]
fn a_speed_is_asked_for_and_one_below_the_stall_has_no_model() {
    let d = folder();
    put(&d, &[("a.plane", pilot::plane::doc::FIRST)]);
    let (code, words, j) = once(&d, &["linear"], &["a.plane", "--speed", "20 m/s", "--out", "m.m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["speed_m_s"], 20., 1e-9);
    let text = std::fs::read_to_string(d.join("m.m")).unwrap();
    assert!(text.contains("V = 2e1;") && text.contains("A_long = [") && text.contains("B_lat = ["), "{text}");
    let (code, words, _) = once(&d, &["linear"], &["a.plane", "--speed", "3 m/s"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(once(&d, &["linear"], &["a.plane", "--speed", "3 m/s", "--out", "n.json"]).0, Some(2));
    assert!(!d.join("n.json").exists());
    // Faster than its 420 W can hold it.
    let (code, words, _) = once(&d, &["linear"], &["a.plane", "--speed", "60 m/s"]);
    assert!(code == Some(3) && words.contains("needs more power than the motor limit of 420 W"), "{words}");
    for bad in [&["a.plane", "--speed", "20"][..], &["a.plane", "--out", "m.txt"], &["b.plane"]] {
        assert_eq!(once(&d, &["linear"], bad).0, Some(2), "{bad:?}");
    }
}
