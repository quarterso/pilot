//! Review: the cut-last-number guard is in `day` only. `pilot compare A B --limit` and a log of one row read a cut last number as
//! whole.

use std::process::Command;

fn log(cut: bool, rows: usize) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-rvsys-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = String::from("time,speed,alt_m\n");
    for i in 0..rows {
        let last = i + 1 == rows;
        s += &match (last, cut) {
            (true, true) => format!("{i},1,12"),
            (true, false) => format!("{i},1,125\n"),
            _ => format!("{i},1,50\n"),
        };
    }
    let f = dir.join("a.csv");
    std::fs::write(&f, s).unwrap();
    f
}

fn compare(f: &std::path::Path) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["compare"]).arg(f).arg(f).args(["--limit", "alt_m:0:100"]).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn compare_with_a_limit_on_a_log_cut_in_its_last_number_is_no_pass() {
    let (code, out) = compare(&log(false, 30));
    assert_eq!(code, Some(3), "precondition, 125 is over 100: {out}");
    let (code, out) = compare(&log(true, 30));
    assert_eq!(code, Some(5), "{out}");
}

#[test]
fn a_log_of_one_row_cut_in_its_number_is_no_pass() {
    use pilot::day::{day, limits};
    let f = log(true, 1);
    let d = day(f.parent().unwrap(), limits("over the whole log\nalt_m max <= 100 m").unwrap()).unwrap();
    std::fs::remove_dir_all(f.parent().unwrap()).ok();
    assert_ne!(d.exit(), 0);
}
