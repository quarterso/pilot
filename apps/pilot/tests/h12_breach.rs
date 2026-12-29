//! One good sample does not end a breach: two good samples in a row do.

use pilot::day::{day, limits};
use quarter_report::Answer;

/// Ten rows a second for `n` rows, out of limits in the rows that `bad` says.
fn answer(line: &str, n: usize, bad: &[std::ops::Range<usize>]) -> Answer {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-breach-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    let mut t = String::from("time,volts,amps\ns,V,A\n");
    for i in 0..n {
        let v = if bad.iter().any(|b| b.contains(&i)) { 40 } else { 20 };
        t += &format!("{:.1},{v}.{},5.{}\n", i as f64 / 10., i % 7, i % 5);
    }
    std::fs::write(d.join("a.csv"), t).unwrap();
    let out = day(&d, limits(&format!("over the whole log\n{line}")).unwrap()).unwrap();
    assert_eq!(out.verdicts.len(), 1, "{:?}", out.verdicts);
    out.verdicts[0].answer.clone()
}

const ALONE: &str = "volts max <= 30 V for 2 s";
const JOINED: &str = "Never: volts > 30 V while amps > 1 A for 2 s";

/// 1.5 s out, one row in, 1.5 s out: one breach of 3.1 s.
#[test]
fn one_good_sample_does_not_end_a_breach() {
    assert_eq!(answer(ALONE, 100, &[20..35, 36..51]), Answer::Crossed);
}

#[test]
fn one_good_sample_does_not_end_a_breach_of_joined_conditions() {
    assert_eq!(answer(JOINED, 100, &[20..35, 36..51]), Answer::Crossed);
}

#[test]
fn two_good_samples_end_a_breach() {
    for line in [ALONE, JOINED] {
        assert_eq!(answer(line, 100, &[20..35, 37..52]), Answer::Held, "{line}");
    }
}

/// The log ends, or begins, with only one good sample beside the breach: nobody knows how long it lasted.
#[test]
fn a_breach_with_one_good_sample_to_the_end_of_the_log_is_no_pass() {
    for line in [ALONE, JOINED] {
        for bad in [84..99, 1..16] {
            let a = answer(line, 100, std::slice::from_ref(&bad));
            assert!(matches!(a, Answer::NotChecked(_)), "{line} {bad:?}: {a:?}");
        }
        for bad in [83..98, 2..17] {
            assert_eq!(answer(line, 100, std::slice::from_ref(&bad)), Answer::Held, "{line} {bad:?}");
        }
    }
}
