//! Not checked is never a pass. A limit over many signals or many logs, where one signal is blank or one log cannot be
//! read: that one is Not checked and named, and the whole day never says that all passed.

use pilot::day::{Answer, day, limits};
use pilot::day_out;

fn folder(name: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pilot-blank-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (n, b) in files {
        std::fs::write(dir.join(n), b).unwrap();
    }
    dir
}

fn table(baro: &str) -> String {
    (0..50).fold("time,alt_m,baro_m\n".to_string(), |s, i| s + &format!("{i},{}.5,{baro}\n", 100 + i % 3))
}

/// A "*" limit over a table where one column is blank in every row.
#[test]
fn a_blank_signal_under_a_star_limit_is_not_checked_and_named() {
    let dir = folder("star", &[("a.csv", table("").as_bytes())]);
    let d = day(&dir, limits("over the whole log\n*_m stays <= 1000 m").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let name = |v: &pilot::day::Verdict| v.channel.map(|j| d.files[0].channels[j].name.clone()).unwrap_or_default();
    let baro: Vec<&pilot::day::Verdict> = d.verdicts.iter().filter(|v| name(v) == "baro_m").collect();
    assert!(!baro.is_empty(), "the blank column is not left out: {:?}", d.verdicts);
    assert!(baro.iter().all(|v| matches!(v.answer, Answer::NotChecked(_))), "{baro:?}");
    assert!(d.verdicts.iter().any(|v| name(v) == "alt_m" && v.answer == Answer::Held), "{:?}", d.verdicts);
    assert_eq!(d.exit(), 5);
    let head = day_out::headline(&d);
    assert!(head.contains("not checked") && !head.starts_with("All"), "{head}");
    let r = day_out::report(&d, "");
    assert_eq!(r.exit_code(), 5);
    assert!(day_out::words(&d).contains("baro_m"), "{}", day_out::words(&d));
}

/// A column of NaN is as blank as an empty one.
#[test]
fn a_signal_of_nan_under_a_star_limit_is_not_checked() {
    let dir = folder("nan", &[("a.csv", table("nan").as_bytes())]);
    let d = day(&dir, limits("over the whole log\n*_m stays <= 1000 m").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(d.verdicts.iter().any(|v| v.channel.is_some_and(|j| d.files[0].channels[j].name == "baro_m") && matches!(v.answer, Answer::NotChecked(_))), "{:?}", d.verdicts);
    assert_eq!(d.exit(), 5);
}

/// One log of a folder cannot be read, and a limit is for every log: the day is Not checked and names it.
#[test]
fn an_unreadable_log_under_a_limit_for_every_log_is_named() {
    let dir = folder("unread", &[("a.csv", table("1").as_bytes()), ("b.csv", b"time,alt_m\n0,abc\n"), ("c.csv", b"")]);
    let d = day(&dir, limits("over the whole log\n*.csv: alt_m stays <= 1000 m").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(d.verdicts.iter().all(|v| v.answer != Answer::Crossed), "{:?}", d.verdicts);
    assert_eq!(d.exit(), 5);
    let r = day_out::report(&d, "");
    assert_eq!(r.exit_code(), 5);
    let head = day_out::headline(&d);
    assert!(!head.starts_with("All") && !head.starts_with("1 check passed"), "{head}");
    let page = quarter_report::page::page(&r);
    assert!(page.contains("b.csv") && page.contains("c.csv"), "both are named");
}
