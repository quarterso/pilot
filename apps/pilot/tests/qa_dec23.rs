//! The findings of the QA of 23 December 2026. The expected values are worked out by hand, apart from the code.

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-qa-dec23-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// Finding 1: 0,135 and 0,090 are two settings that differ. Neither may be read as 0.
#[test]
fn a_decimal_comma_is_refused_and_not_cut_to_the_whole_part() {
    for line in ["ATC_RAT_RLL_P,0,135\n", "ATC_RAT_RLL_P 0,135\n", "1\t1\tATC_RAT_RLL_P\t0,135\t9\n"] {
        let e = pilot::params::read(line).unwrap_err();
        assert!(e.starts_with("line 1 is no setting"), "{line:?}: {e}");
    }
    let p = pilot::params::read("A_B,0.135\nC 2\n1\t1\tD\t4\t6\n").unwrap();
    assert_eq!((p["A_B"], p["C"], p["D"], p.len()), (0.135, 2., 4., 3));
    let d = dir();
    let (a, b, out) = (d.join("a.param"), d.join("b.param"), d.join("out.params"));
    std::fs::write(&a, "ATC_RAT_RLL_P,0,135\n").unwrap();
    std::fs::write(&b, "ATC_RAT_RLL_P,0,090\n").unwrap();
    let (code, said, err) = pilot(&["params", s(&a), s(&b)]);
    assert!(code == Some(2) && err.contains("line 1") && !said.contains("same"), "{code:?} {said}{err}");
    assert_eq!(pilot(&["params", s(&a), "--write", s(&out)]).0, Some(2));
    assert!(!out.exists());
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 3: byte 3 of these lines is inside a letter. They are read, or said to be unreadable, and nothing panics.
#[test]
fn a_limits_line_with_other_letters_does_not_crash() {
    for line in ["Высота max <= 120 m", "Cañada max <= 1 m"] {
        assert_eq!(pilot::day::extras(line), (None, None, line));
        let w = pilot::day::written(line);
        assert!(w.limits.all.len() + w.bad.len() > 0, "{line}");
    }
    assert_eq!(pilot::day::extras("in Loiter: Высота max <= 50 m"), (Some("Loiter".to_string()), None, "Высота max <= 50 m"));
}

/// Finding 2: a folder that is not there is bad input, and logs five folders down are not searched and have to be named.
#[test]
fn the_book_says_what_it_did_not_search() {
    let d = dir();
    assert_eq!(pilot(&["book", s(&d.join("typo"))]).0, Some(2));
    let flight = pilot::sample::flight(6.5, 18., true);
    std::fs::write(d.join("2026-11-01.ulg"), &flight).unwrap();
    std::fs::write(d.join("2026-11-10.ulg"), pilot::sample::flight(6.5, 18.5, true)).unwrap();
    std::fs::write(d.join("vehicle.toml"), "[[part]]\nname = \"Propellers\"\nsince = \"2026-11-05\"\nhours = 1\n").unwrap();
    // A flight of a few seconds is far from an hour, and the book begins before the part: 0.
    let (code, out, err) = pilot(&["book", s(&d)]);
    assert!(code == Some(0) && !out.contains("Not searched"), "{code:?} {out}{err}");
    let deep = Path::new("a").join("b").join("c").join("d").join("e");
    std::fs::create_dir_all(d.join(&deep)).unwrap();
    std::fs::write(d.join(&deep).join("2026-11-20.ulg"), &flight).unwrap();
    let (code, out, err) = pilot(&["book", s(&d)]);
    assert_eq!(code, Some(5), "{out}{err}");
    // With one kind of slash on every system.
    assert!(out.contains("Not searched: a/b/c/d/e: it is more than four folders deep") && out.contains("at least") && out.contains(", not checked"), "{out}");
    // With no book there is no part, and the flights of the folder are still not all there.
    std::fs::remove_file(d.join("vehicle.toml")).unwrap();
    assert_eq!(pilot(&["book", s(&d)]).0, Some(5));
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 4: with no limit there is nothing that passed.
#[test]
fn a_day_with_no_limit_is_not_a_pass() {
    let d = dir();
    // 11 samples a second apart, from 0 m up to 10 m.
    let rows = (0..=10).fold("time,alt_m\n".to_string(), |a, t| a + &format!("{t},{t}\n"));
    std::fs::write(d.join("a.csv"), rows).unwrap();
    // No limits.txt, then one that holds only a title.
    for limits in [None, Some("# Field rules\n")] {
        if let Some(t) = limits {
            std::fs::write(d.join("limits.txt"), t).unwrap();
        }
        let (code, out, err) = pilot(&["flights", s(&d)]);
        assert_eq!(code, Some(5), "{out}{err}");
        let (code, out, err) = pilot(&["flights", s(&d), "--json"]);
        assert_eq!(code, Some(5), "{out}{err}");
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(j["exit_code"], 5);
    }
    // One limit that holds (10 m at most, under 100 m): 0.
    std::fs::write(d.join("limits.txt"), "over the whole log\nalt_m stays <= 100 m\n").unwrap();
    let (code, out, err) = pilot(&["flights", s(&d)]);
    assert_eq!(code, Some(0), "{out}{err}");
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 5: the words of a part in the window. 10800 s are 3.0 h. A book that begins after the part is in doubt.
#[test]
fn the_hours_of_a_part_are_at_least_when_in_doubt() {
    use pilot::vehicle::{Book, Flown, find_day};
    let b = Book::read("[[part]]\nname = \"Motor\"\nsince = \"2026-01-01\"\nhours = 25\n").unwrap();
    let f = |d: &str, air: f64| Flown { file: d.into(), day: find_day(d).unwrap(), sure: true, utc: None, air: Some(air), bad: 0, watch: 0, wrong: None, cut: false };
    let words = |flown: &[Flown], skipped: &[String]| b.ages_told(flown, skipped)[0].words();
    let late = [f("2026-12-01", 10800.)];
    assert_eq!(words(&late, &[]), "at least 3.0 of 25 h, not checked");
    let whole = [f("2025-12-01", 100.), f("2026-12-01", 10800.)];
    assert_eq!(words(&whole, &[]), "3.0 of 25 h");
    assert_eq!(words(&whole, &["old: it is a link, and links are not followed".to_string()]), "at least 3.0 of 25 h, not checked");
}

/// Finding 6: 40 deg/s at 10 Hz is 4 degrees a step, more than pi as a number and no wrap. The real samples stand between
/// those of the simulation, on the same line, 40 * t. A step from 358 to 2 degrees is a wrap and is still not read across.
#[test]
fn a_heading_in_degrees_wraps_at_half_a_turn() {
    let d = dir();
    let table = |rows: Vec<(f64, f64)>| rows.iter().fold("time,heading (deg)\n".to_string(), |a, r| a + &format!("{},{}\n", r.0, r.1));
    let (sim, real) = (d.join("sim.csv"), d.join("real.csv"));
    let run = || pilot(&["simcheck", s(&sim), s(&real), "--signal", "heading:0.5 deg", "--offset", "0 s"]);
    std::fs::write(&sim, table((0..=10).map(|i| (f64::from(i) / 10., f64::from(i * 4))).collect())).unwrap();
    std::fs::write(&real, table((0..10).map(|i| (f64::from(10 * i + 5) / 100., f64::from(i * 4 + 2))).collect())).unwrap();
    let (code, out, err) = run();
    assert_eq!(code, Some(0), "{out}{err}");
    // 350, 354, 358, 2, 6: the real sample between 358 and 2 has nothing to be compared with.
    std::fs::write(&sim, table(vec![(0., 350.), (0.1, 354.), (0.2, 358.), (0.3, 2.), (0.4, 6.)])).unwrap();
    std::fs::write(&real, table(vec![(0.05, 352.), (0.15, 356.), (0.25, 0.), (0.35, 4.)])).unwrap();
    let (code, out, err) = run();
    assert!(code == Some(5) && out.contains("1 real sample(s) have nothing to be compared with"), "{code:?} {out}{err}");
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 8: the no-go of 09:50 is current. A go dated a day ahead is a mistyped time and does not hide it.
#[test]
fn a_future_dated_answer_hides_no_current_one() {
    let d = dir();
    std::fs::write(d.join("l.txt"), "Wind <= 15 kt\nAge <= 60 min\n").unwrap();
    std::fs::write(d.join("v.txt"), "Wind: 10 kt\nTime: 2026-12-23T09:40Z\n").unwrap();
    let ask = |first: &str, second: &str| {
        let poll = format!("Station: A\nAnswer: A | {first} | x | 2026-12-23T09:50Z | -\nAnswer: A | {second} | x | 2026-12-24T09:55Z | -\nEnd: 3\n");
        std::fs::write(d.join("p.txt"), poll).unwrap();
        pilot(&["gonogo", s(&d.join("p.txt")), "--weather", s(&d.join("l.txt")), "--values", s(&d.join("v.txt")), "--now", "2026-12-23T10:00Z", "--max-poll-age", "30 min"])
    };
    for (first, second, want) in [("no-go", "go", 3), ("go", "go", 5), ("go", "no-go", 3)] {
        let (code, out, err) = ask(first, second);
        assert!(code == Some(want) && out.contains("is after --now"), "{first} {second}: {code:?} {out}{err}");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 9: a flight filed under 2000-01-01 was flown with a clock that was not set. 7200 s are 2.0 h.
#[test]
fn a_flight_with_an_unset_clock_is_a_doubt() {
    use pilot::vehicle::{Book, Flown, find_day};
    let b = Book::read("[[part]]\nname = \"Motor\"\nsince = \"2026-11-02\"\nhours = 25\n").unwrap();
    let f = |d: &str, air: f64| Flown { file: d.into(), day: find_day(d).unwrap(), sure: true, utc: None, air: Some(air), bad: 0, watch: 0, wrong: None, cut: false };
    let age = &b.ages_told(&[f("2000-01-01", 3600.), f("2026-10-01", 100.), f("2026-12-01", 7200.)], &[])[0];
    assert_eq!((age.words().as_str(), age.doubts.len()), ("at least 2.0 of 25 h, not checked", 1));
    assert!(age.doubts[0].starts_with("1 flight is dated before 2010"), "{:?}", age.doubts);
    // The unset one is not the oldest flight of the folder: the book still begins after the part.
    assert_eq!(b.ages_told(&[f("2000-01-01", 3600.), f("2026-12-01", 7200.)], &[])[0].doubts.len(), 2);
}

/// Finding 10: 1 m and 999 m are not the same under any tolerance that is a number.
#[test]
fn compare_refuses_a_tolerance_or_limit_that_is_no_number() {
    let d = dir();
    let (a, b) = (d.join("a.csv"), d.join("b.csv"));
    std::fs::write(&a, "time,alt\n0,1\n1,1\n2,1\n").unwrap();
    std::fs::write(&b, "time,alt\n0,999\n1,999\n2,999\n").unwrap();
    for more in [["--tol", "nan"], ["--tol", "inf"], ["--tol", "-1"], ["--limit", "alt:nan:nan"], ["--limit", "alt::inf"]] {
        let (code, out, err) = pilot(&["compare", s(&a), s(&b), more[0], more[1]]);
        assert_eq!(code, Some(2), "{more:?} {out}{err}");
    }
    assert_eq!(pilot(&["compare", s(&a), s(&b), "--tol", "0"]).0, Some(1));
    std::fs::remove_dir_all(&d).ok();
}

/// Finding 7: 0 to 8 s are the same, and the new flight goes on for 4 s with 999 m that nothing was held against.
#[test]
fn a_new_flight_that_runs_longer_is_not_the_same() {
    let d = dir();
    let rows = |last: i32| (0..=last).fold("time,alt\n".to_string(), |a, t| a + &format!("{t},{}\n", if t > 8 { 999 } else { 1 }));
    let (a, b) = (d.join("a.csv"), d.join("b.csv"));
    std::fs::write(&a, rows(8)).unwrap();
    std::fs::write(&b, rows(12)).unwrap();
    let (code, out, err) = pilot(&["compare", s(&a), s(&b)]);
    assert_eq!(code, Some(5), "{out}{err}");
    assert!(err.contains("runs longer"), "{err}");
    std::fs::remove_dir_all(&d).ok();
}
