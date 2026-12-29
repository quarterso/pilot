//! Round-two review of `pilot compare` and the cut guard.

use std::process::Command;

fn put(text: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-rvsys2-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.csv");
    std::fs::write(&f, text).unwrap();
    f
}

fn rows(last: &str) -> String {
    let mut s = String::from("time,alt_m,speed\n");
    for i in 0..29 {
        s += &format!("{i},50,1\n");
    }
    s + last
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

// Only the reference is cut (its last altitude 12 for 125): the new log is whole and over the limit: that is a failure, exit 3.
#[test]
fn only_the_reference_cut_does_not_hide_a_failed_limit_of_the_new_log() {
    let (a, b) = (put(&rows("29,12")), put(&rows("29,125,1\n")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_eq!(code, Some(3), "{out}");
}

// Only the reference is cut, a whole new log holds the limit and the only difference is the cut number: no clean pass is claimed.
#[test]
fn only_the_reference_cut_and_a_changed_last_number_is_not_a_clean_pass() {
    let (a, b) = (put(&rows("29,12")), put(&rows("29,50,1\n")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(0), "the reference may be cut: {out}");
}

// The new log ends with no line end, but in the speed column; altitude (the limit's signal) was written whole.
#[test]
fn a_cut_in_another_column_does_not_make_a_limit_on_altitude_not_checked() {
    let (a, b) = (put(&rows("29,50,1\n")), put(&rows("29,50,12")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(5), "alt_m was whole: {out}");
}

// Without a limit, a new log whose last number may be cut and differs from the reference is not a clean same.
#[test]
fn compare_without_a_limit_on_a_new_log_cut_in_its_last_number() {
    let (a, b) = (put(&rows("29,50,125\n")), put(&rows("29,50,12")));
    let (code, out) = compare(&a, &b, &[]);
    assert_ne!(code, Some(0), "{out}");
    assert!(out.contains("cut") || out.contains("line end"), "{out}");
}
