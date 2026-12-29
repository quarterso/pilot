//! Row 8, whether sensor data can be used. The tables are MADE BY THIS TEST; times of gaps and stuck values are read off them.

mod round9_common;
use round9_common::*;

fn go(log: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["datacheck"], &[("f.csv", log)], &[&["f.csv"][..], more].concat())
}

/// A sample a second from 0 to 9 s: volts 12.0, 11.9, ... 11.1.
fn steady() -> String {
    let mut s = String::from("time,volt (V),sats\n");
    for i in 0..10 {
        s += &format!("{i},{:.1},{}\n", 12.0 - 0.1 * f64::from(i), 14 + i % 2);
    }
    s
}

#[test]
fn good_data_passes_and_each_fault_fails() {
    let limits = ["--signal", "volt", "--min", "11 V", "--max", "12.6", "--max-gap", "2 s", "--max-flat", "3 s", "--signal", "sats", "--min", "10"];
    let (code, words, _) = go(&steady(), &limits);
    assert_eq!(code, Some(0), "{words}");
    // 11 V is 11000 mV: the lowest sample, 11.1 V, is above it and below 11200 mV.
    assert_eq!(go(&steady(), &["--signal", "volt", "--min", "11200 mV"]).0, Some(3));
    assert_eq!(go(&steady(), &["--signal", "volt", "--min", "11000 mV"]).0, Some(0));
    // Stuck from 2 s to 7 s: 5 s.
    let mut stuck = steady();
    for v in ["11.7", "11.6", "11.5", "11.4", "11.3"] {
        stuck = stuck.replace(&format!(",{v},"), ",11.8,");
    }
    let (code, words, _) = go(&stuck, &["--signal", "volt", "--max-flat", "3 s"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("stuck at one value for 5 s from 2 s"), "{words}");
    // Empty cells at 3, 4 and 5 s: 4 s without a sample, from 2 s.
    let holes = steady().replace("3,11.7,", "3,,").replace("4,11.6,", "4,,").replace("5,11.5,", "5,,");
    let (code, words, _) = go(&holes, &["--signal", "volt", "--max-gap", "2 s"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("no sample for 4 s from 2 s"), "{words}");
    // The signal stops at 6 s and the log goes on to 9 s.
    let early = steady().replace("7,11.3,", "7,,").replace("8,11.2,", "8,,").replace("9,11.1,", "9,,");
    assert_eq!(go(&early, &["--signal", "volt", "--max-gap", "2 s"]).0, Some(3));
    assert_eq!(go(&early, &["--signal", "volt", "--min", "11"]).0, Some(5));
}

#[test]
fn what_cannot_be_judged_is_not_a_pass() {
    assert_eq!(go("time,volt\n0,12\n1,12.1\n", &["--signal", "volt", "--min", "11"]).0, Some(5));
    // No unit is stated for sats, so a limit with a unit is refused.
    assert_eq!(go(&steady(), &["--signal", "sats", "--max", "20 V"]).0, Some(2));
    assert_eq!(go(&steady(), &["--signal", "volt", "--max", "20 m"]).0, Some(2));
    assert_eq!(go(&steady(), &["--signal", "volt"]).0, Some(2));
    assert_eq!(go(&steady(), &["--min", "1"]).0, Some(2));
    assert_eq!(go(&steady(), &["--signal", "amps", "--min", "1"]).0, Some(2));
}
