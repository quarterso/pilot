//! Round-four review of the cut guard of `pilot compare`. Each test is a case that should not PASS (or should not be
//! refused) and, on this branch, is judged otherwise.

use std::process::Command;

fn put_as(text: &[u8], name: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-rvsys4-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, text).unwrap();
    f
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn csv(head: &str, n: usize, row: impl Fn(usize) -> String, last: &str) -> String {
    let mut s = format!("{head}\n");
    for i in 0..n {
        s += &row(i);
    }
    s + last
}

// The file ends with a comment, and its last data row has its line end: that row is whole. A limit on its last column
// is judged, not refused as "may be cut".
#[test]
fn a_whole_last_row_followed_by_a_comment_with_no_line_end_is_not_held() {
    let row = |i: usize| format!("{i},50,1\n");
    let a = put_as(csv("time,alt_m,speed", 29, row, "29,50,125\n").as_bytes(), "a.csv");
    let b = put_as(csv("time,alt_m,speed", 29, row, "29,50,125\n# end of log").as_bytes(), "b.csv");
    let (code, out) = compare(&a, &b, &["--limit", "speed:0:200"]);
    assert_eq!(code, Some(0), "the last data row has its line end: {out}");
}

// The same with a line of spaces after the last row.
#[test]
fn a_whole_last_row_followed_by_spaces_with_no_line_end_is_not_held() {
    let row = |i: usize| format!("{i},50,1\n");
    let a = put_as(csv("time,alt_m,speed", 29, row, "29,50,125\n").as_bytes(), "a.csv");
    let b = put_as(csv("time,alt_m,speed", 29, row, "29,50,125\n   ").as_bytes(), "b.csv");
    let (code, out) = compare(&a, &b, &["--limit", "speed:0:200"]);
    assert_eq!(code, Some(0), "the last data row has its line end: {out}");
}

// The time is the last column and its last number is cut (29.5 written, 29 kept): the time equals the row before, so the
// row's values are dropped as "the same time again". The altitude of that row (150 against a limit of 100) is never read,
// and nothing is held.
#[test]
fn a_time_last_cut_to_the_time_before_does_not_pass_a_limit() {
    let row = |i: usize| format!("50,{i}\n");
    let a = put_as(csv("alt_m,time", 30, row, "50,29.5\n").as_bytes(), "a.csv");
    let b = put_as(csv("alt_m,time", 30, row, "150,29").as_bytes(), "b.csv");
    let (code, out) = compare(&a, &b, &["--limit", "alt_m:0:100"]);
    assert_ne!(code, Some(0), "{out}");
}

fn ulog(last_alt: f32) -> Vec<u8> {
    use pilot::ulog::write::*;
    let mut v = header(0);
    msg(&mut v, b'F', b"vehicle_air_data:uint64_t timestamp;float baro_alt_meter;");
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "MAV_TYPE", 2.);
    subscribe(&mut v, 0, 1, "vehicle_air_data");
    for i in 0..100u64 {
        let t = (i * 100_000).to_le_bytes();
        let alt = if i == 99 { last_alt } else { 50f32 };
        data(&mut v, 1, &[&t[..], &alt.to_le_bytes()[..]].concat());
    }
    v
}

// A ULog that stops inside its last message: the message is dropped whole, with the altitude that crossed the limit.
#[test]
fn a_ulog_cut_in_its_last_message_does_not_pass_a_limit() {
    let whole = ulog(50.);
    let new = ulog(150.);
    let cut = &new[..new.len() - 3];
    let (a, b) = (put_as(&whole, "a.ulg"), put_as(cut, "b.ulg"));
    let (code, out) = compare(&a, &b, &["--limit", "vehicle_air_data.baro_alt_meter:0:100"]);
    assert_ne!(code, Some(0), "{out}");
}

// A new ULog whose last message is lost: with no limit, the lost row is not compared and the answer is not a clean same.
#[test]
fn a_ulog_cut_in_its_last_message_is_no_clean_same() {
    let whole = ulog(150.);
    let cut = &whole[..whole.len() - 3];
    let (a, b) = (put_as(&whole, "a.ulg"), put_as(cut, "b.ulg"));
    let (code, out) = compare(&a, &b, &[]);
    assert_ne!(code, Some(0), "{out}");
}

// --json of a dropped last row: exit 5 and the note in the JSON.
#[test]
fn json_of_a_dropped_last_row_says_so() {
    let row = |i: usize| format!("{i},50,1\n");
    let a = put_as(csv("time,alt_m,speed", 29, row, "29,50,125\n").as_bytes(), "a.csv");
    let b = put_as(csv("time,alt_m,speed", 29, row, "29,125").as_bytes(), "b.csv");
    let (code, out) = compare(&a, &b, &["--json"]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("cut_notes") && out.contains("not read"), "{out}");
}
