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
fn each_number_is_held_to_its_own_band() {
    let d = made(1.2);
    let (code, words, j) = against(&d, &["Apogee: 25 %", "Time to apogee: 15 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Apogee")["off_percent"], 20., 0.5);
    let (code, words, j) = against(&d, &["Apogee: 15 %", "Time to apogee: 15 %"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Apogee")["result"], "FAIL");
    assert_eq!(check(&j, "Time to apogee")["result"], "PASS");
    // Lower than predicted is off as well.
    assert_eq!(against(&made(0.8), &["Apogee: 15 %"]).0, Some(3));
}

#[test]
fn what_the_flight_lacks_or_another_rocket_is_not_a_pass() {
    let d = made(1.);
    // A table of altitude has no acceleration.
    let (code, words, j) = against(&d, &["90 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Max acceleration")["result"], "Not checked");
    assert_eq!(check(&j, "Apogee")["result"], "PASS");
    // The design names a motor that is not in the list: the prediction is one of another rocket.
    let design = std::fs::read_to_string(d.join("r.ork")).unwrap();
    put(&d, &[("r.ork", design.replace("<designation>D12</designation>", "<designation>G74W</designation>").as_str())]);
    assert_eq!(against(&d, &["Apogee: 500 %"]).0, Some(5));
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

#[test]
fn a_log_without_the_top_or_without_the_pad_is_not_a_pass() {
    let d = made(1.);
    let text = std::fs::read_to_string(d.join("f.csv")).unwrap();
    let rows: Vec<(&str, f64)> = text.lines().skip(1).map(|l| (l, l.split(',').nth(1).unwrap().parse().unwrap())).collect();
    let top = rows.iter().map(|r| r.1).fold(0., f64::max);
    let table = |part: &[(&str, f64)]| part.iter().fold(String::from("time_s,altitude_m\n"), |s, r| s + r.0 + "\n");
    // It ends on the way up, at 90 % of the apogee: 10 % off, and nobody knows how high it went.
    let end = rows.iter().position(|r| r.1 > 0.9 * top).unwrap();
    put(&d, &[("f.csv", table(&rows[..end]).as_str())]);
    let (code, words, j) = against(&d, &["Apogee: 25 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Apogee")["result"], "Not checked");
    // It begins on the way up, at a third of the apogee: the height is counted from there.
    let begin = rows.iter().position(|r| r.1 > top / 3.).unwrap();
    put(&d, &[("f.csv", table(&rows[begin..]).as_str())]);
    let (code, words, _) = against(&d, &["Apogee: 60 %"]);
    assert_eq!(code, Some(5), "{words}");
}
