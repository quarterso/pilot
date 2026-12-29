//! Round-three review of the cut guard of `pilot compare`: only the last field of a file with no line end can be cut.

use std::process::Command;

fn put(text: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-rvsys3-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.csv");
    std::fs::write(&f, text).unwrap();
    f
}

fn rows(head: &str, last: &str) -> String {
    let mut s = format!("{head}\n");
    for i in 0..29 {
        s += &format!("{i},50,1\n");
    }
    s + last
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

const H: &str = "time,alt_m,speed";

// A landing: the altitude falls from 50 to 0 in the last row, written whole ("29,0,1"). The file has no line end, but its last field is
// the speed. Altitude was not cut, so a limit on it is judged: 0 is inside 0..100.
#[test]
fn a_real_last_row_drop_in_altitude_is_not_cut() {
    let (a, b) = (put(&rows(H, "29,50,1\n")), put(&rows(H, "29,0,1")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(5), "altitude was written whole: {out}");
}

// Any change at all counts as a jump, so ordinary sensor noise in the last row holds a limit.
#[test]
fn ordinary_noise_in_the_last_row_does_not_hold_a_limit_on_another_column() {
    let (a, b) = (put(&rows(H, "29,50,1\n")), put(&rows(H, "29,50.2,1")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(5), "altitude was written whole: {out}");
}

// A battery step in the last row, with the last field being a time stamp column placed last.
#[test]
fn a_battery_step_in_a_column_that_is_not_last_is_not_cut() {
    let h = "time,volt,alt_m";
    let a = put(&format!("{h}\n0,12.0,5\n1,12.0,5\n2,12.0,5\n"));
    let b = put(&format!("{h}\n0,12.0,5\n1,12.0,5\n2,11.1,5"));
    let (code, out) = compare(&a, &b, &["--limit", "volt:10:13"]);
    assert_ne!(code, Some(5), "{out}");
}

// The column that IS last and did not move in the last row can still be cut (50 written, 5 kept is a move; but 100 -> 10 -> ...):
// here speed 10 was written and 1 kept, equal to the row before. Must be held.
#[test]
fn a_cut_last_column_that_equals_the_row_before_is_still_held() {
    let (a, b) = (put(&rows(H, "29,50,10\n")), put(&rows(H, "29,50,1")));
    let (code, out) = compare(&a, &b, &["--limit", "speed:0:5"]);
    assert_eq!(code, Some(5), "the last field may be cut: {out}");
}

// A short last line: the cut fell inside the altitude and the speed is missing.
#[test]
fn a_short_last_line_holds_the_limit_on_its_last_field() {
    let (a, b) = (put(&rows(H, "29,50,1\n")), put(&rows(H, "29,12")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_eq!(code, Some(5), "{out}");
}

// The new log ends mid-row, so that the row cannot be read (the speed is missing, or its number is "1e"). The row is dropped and the
// altitude 125 in it, over the limit, is never judged: that must not be a clean pass.
#[test]
fn a_new_log_ending_mid_row_with_an_unreadable_last_cell_is_no_pass() {
    let (a, b) = (put(&rows(H, "29,50,1\n")), put(&rows(H, "29,125,1e")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(0), "{out}");
    let (code, out) = compare(&a, &b, &[]);
    assert_ne!(code, Some(0), "no limit either: the new log lost its last row: {out}");
}

#[test]
fn a_new_log_ending_mid_row_with_a_short_last_line_is_no_pass() {
    let (a, b) = (put(&rows(H, "29,50,1\n")), put(&rows(H, "29,125")));
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(0), "{out}");
}

// Reference cut only, nothing differs in the cut column: a difference elsewhere is not blamed on the cut.
#[test]
fn reference_cut_in_speed_does_not_blame_a_difference_in_altitude() {
    let (a, b) = (put(&rows(H, "29,80,1")), put(&rows(H, "29,50,1\n")));
    let (code, out) = compare(&a, &b, &[]);
    assert_eq!(code, Some(1), "{out}");
    assert!(!out.contains("may come from that"), "altitude was whole in the reference: {out}");
}
