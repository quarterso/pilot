//! One good sample does not end a breach, also when a second signal stands on other times, and in `pilot find --for`.
//! All logs are made up by this test.

use pilot::day::{day, limits};
use quarter_report::Answer;
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-h13-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The volts on the even rows and the amps on the odd ones, both ten times a second. The volts are out of limits in two
/// stretches of 1.5 s each, with `good` samples inside the limit between them.
fn answer(name: &str, good: usize) -> Answer {
    let d = folder(name);
    let mut t = String::from("time,volts,amps\ns,V,A\n");
    for i in 0..200 {
        let time = i as f64 / 20.;
        let n = i / 2;
        if i % 2 == 0 {
            let out = (20..35).contains(&n) || (35 + good..50 + good).contains(&n);
            t += &format!("{time:.2},{}.{},\n", if out { 40 } else { 20 }, n % 7);
        } else {
            t += &format!("{time:.2},,5.{}\n", n % 5);
        }
    }
    std::fs::write(d.join("a.csv"), t).unwrap();
    let out = day(&d, limits("over the whole log\nNever: volts > 30 V while amps > 1 A for 2 s").unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    out.verdicts[0].answer.clone()
}

#[test]
fn one_good_sample_on_offset_times_does_not_end_a_joined_breach() {
    assert_eq!(answer("one", 1), Answer::Crossed);
}

#[test]
fn two_good_samples_on_offset_times_end_a_joined_breach() {
    assert_ne!(answer("two", 2), Answer::Crossed);
}

fn found(name: &str, rows: &[u32]) -> String {
    let d = folder(name);
    let mut t = String::from("time,alt\n");
    for (i, v) in rows.iter().enumerate() {
        t += &format!("{i},{v}\n");
    }
    std::fs::write(d.join("a.csv"), t).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_pilot")).arg("find").arg(&d).args(["--where", "alt > 120", "--for", "3 s", "--json"]).output().unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    j["flights"][0]["answer"].as_str().unwrap_or_default().to_string()
}

#[test]
fn find_for_does_not_end_on_one_sample() {
    // Over 120 from 1 s to 5 s, with one sample under it at 3 s.
    assert_eq!(found("find-one", &[100, 130, 130, 100, 130, 130, 100, 100]), "FOUND");
    // With two samples under it, neither stretch lasts 3 s.
    assert_eq!(found("find-two", &[100, 130, 130, 100, 100, 130, 130, 100, 100]), "no");
}
