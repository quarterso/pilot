//! Row 88, a flown rocket against its prediction. The "flight" is MADE BY THIS TEST: the simulation of the sample rocket, as a
//! table of time and altitude with two seconds on the pad before it, and every altitude times a factor. So its apogee is off by
//! that factor: 1.2 is +20 %, and the time to apogee stays.

mod round9_common;
use round9_common::*;

/// A folder with the design and the flight.
fn made(factor: f64) -> std::path::PathBuf {
    let design = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")).unwrap();
    let d = folder();
    put(&d, &[("r.ork", design.as_str())]);
    let o = ask(&d, &["rocket"], &["r.ork", "--csv"]);
    let table = String::from_utf8(o.stdout).unwrap();
    let mut text = String::from("time_s,altitude_m\n");
    for i in 0..40 {
        text += &format!("{:.2},0\n", 0.05 * f64::from(i));
    }
    for row in table.lines().skip(1) {
        let v: Vec<f64> = row.split(',').map(|x| x.parse().unwrap()).collect();
        text += &format!("{:.2},{:.3}\n", v[0] + 2., v[1] * factor);
    }
    put(&d, &[("f.csv", text.as_str())]);
    d
}

fn against(d: &std::path::Path, bands: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = vec!["f.csv", "--against", "r.ork"];
    for b in bands {
        a.extend(["--within", *b]);
    }
    once(d, &["launch"], &a)
}



#[test]
fn a_band_that_cannot_be_read_is_refused() {
    let d = made(1.);
    for b in ["Apogee: 10", "Apogee: 0 %", "Apogee: nan %", "Height: 10 %", ""] {
        assert_eq!(against(&d, &[b]).0, Some(2), "{b}");
    }
    assert_eq!(against(&d, &["Apogee: 10 %", "apogee: 20 %"]).0, Some(2));
    assert_eq!(once(&d, &["launch"], &["f.csv", "--within", "10 %"]).0, Some(2));
}

