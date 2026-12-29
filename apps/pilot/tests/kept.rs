//! A kept result, and what of it still counts after a log, a limit or the version has changed. On the made-up test day.

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::day::{day, limits, Day};
use pilot::kept::{self, Kept, Still};

struct Place(PathBuf, PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn example(name: &str) -> Place {
    let d = std::env::temp_dir().join(format!("pilot-kept-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    let folder = pilot::examples::test_day(&d).unwrap();
    Place(d, folder)
}

fn now(folder: &Path) -> Day {
    day(folder, limits(&std::fs::read_to_string(folder.join("limits.txt")).unwrap()).unwrap()).unwrap()
}

/// Through the file, as a person keeps it.
fn keep(folder: &Path) -> Kept {
    kept::read(&kept::write(&kept::keep(&now(folder)).unwrap())).unwrap()
}

fn change(folder: &Path, from: &str, to: &str) {
    let f = folder.join("limits.txt");
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(t.contains(from), "{t}");
    std::fs::write(f, t.replace(from, to)).unwrap();
}

fn gone(s: &Still) -> Vec<(&str, &str, String)> {
    s.rows.iter().filter(|r| !r.why.is_empty()).map(|r| (r.row.file.as_str(), r.row.limit.as_str(), r.why.join("; "))).collect()
}

#[test]
fn a_day_that_did_not_change_still_counts_and_a_note_beside_it_changes_nothing() {
    let p = example("same");
    let k = keep(&p.1);
    assert_eq!((k.rows.len(), k.files.len()), (24, 3));
    std::fs::write(p.1.join("limits.txt"), std::fs::read_to_string(p.1.join("limits.txt")).unwrap() + "\n# a note\n").unwrap();
    std::fs::write(p.1.join(kept::FILE), kept::write(&k)).unwrap();
    let d = now(&p.1);
    assert!(d.others.is_empty(), "the kept result is no strange file: {:?}", d.others);
    let s = kept::still(&k, &d);
    assert!(s.whole() && s.sentence() == "The kept result still counts: 24 checks.", "{}", kept::words(&s));
    assert_eq!(s.exit(&d), 3, "flight 3 still fails, and that is said by the exit code");
}

#[test]
fn a_changed_limit_ends_its_own_rows_and_no_others() {
    let p = example("limit");
    let k = keep(&p.1);
    change(&p.1, "Altitude max <= 20 m", "Altitude max <= 30 m");
    let d = now(&p.1);
    let s = kept::still(&k, &d);
    let g = gone(&s);
    assert_eq!(g.len(), 3, "{g:?}");
    assert!(g.iter().all(|r| r.1 == "Altitude max <= 20 m" && r.2 == "this limit is not in the limits any more"), "{g:?}");
    assert!(s.new.len() == 3 && s.new.iter().all(|r| r.limit == "Altitude max <= 30 m" && r.answer == "PASS"), "{:?}", s.new);
    assert_eq!(s.sentence(), "3 of 24 checks in the kept result no longer count. 3 checks of now are not in it.");
    // Everything passes now, and still the kept result is not the answer of now.
    assert_eq!((d.exit(), s.exit(&d)), (0, 5));
    // Seen on ten real flights: one changed limit was told ten times.
    assert_eq!(kept::reasons(&s).len(), 1);
    assert!(kept::words(&s).contains("Altitude max <= 20 m: this limit is not in the limits any more\n  example-flight-1.ulg: was PASS 18"), "{}", kept::words(&s));
}

#[test]
fn a_changed_log_ends_every_row_of_that_log() {
    let p = example("log");
    let k = keep(&p.1);
    // The log of flight 3 is put in the place of flight 1.
    std::fs::copy(p.1.join("example-flight-3.ulg"), p.1.join("example-flight-1.ulg")).unwrap();
    let s = kept::still(&k, &now(&p.1));
    let g = gone(&s);
    assert!(g.len() == 8 && g.iter().all(|r| r.0 == "example-flight-1.ulg" && r.2 == "the log has changed"), "{g:?}");
    let alt = s.rows.iter().find(|r| r.row.file == "example-flight-1.ulg" && r.row.limit.starts_with("Altitude")).unwrap();
    assert_eq!((alt.row.answer.as_str(), alt.now.as_ref().unwrap().0.as_str()), ("PASS", "FAIL"));
    // One reason, and not one for each of the eight limits.
    assert_eq!(kept::reasons(&s).len(), 1);
    assert!(kept::words(&s).contains("example-flight-1.ulg: the log has changed\n  Altitude max <= 20 m: was PASS 18"), "{}", kept::words(&s));
}

#[test]
fn a_log_that_is_gone_new_or_has_a_new_name_is_told() {
    let p = example("names");
    let k = keep(&p.1);
    let (one, two) = (p.1.join("example-flight-1.ulg"), p.1.join("morning.ulg"));
    std::fs::rename(&one, &two).unwrap();
    let s = kept::still(&k, &now(&p.1));
    assert!(s.whole(), "the same log under a new name: {}", kept::words(&s));
    std::fs::remove_file(&two).unwrap();
    let s = kept::still(&k, &now(&p.1));
    let g = gone(&s);
    assert!(g.len() == 8 && g.iter().all(|r| r.0 == "example-flight-1.ulg" && r.2 == "the log is not in the folder any more"), "{g:?}");
    assert!(s.rows.iter().filter(|r| !r.why.is_empty()).all(|r| r.now.is_none()));
    // A log that nobody could read says so, and does not pass for the old one.
    std::fs::write(&one, "no log").unwrap();
    let s = kept::still(&k, &now(&p.1));
    assert!(gone(&s).iter().all(|r| r.2 == "the log cannot be read now") && gone(&s).len() == 8, "{:?}", gone(&s));
    // One log more: what was kept counts, but it is not the whole answer.
    let p = example("more");
    let k = keep(&p.1);
    let mut bytes = std::fs::read(p.1.join("example-flight-2.ulg")).unwrap();
    bytes.truncate(bytes.len() - 1);
    std::fs::write(p.1.join("late.ulg"), bytes).unwrap();
    let d = now(&p.1);
    let s = kept::still(&k, &d);
    assert!(s.gone() == 0 && !s.whole() && s.new_files == ["late.ulg"] && s.sentence().contains("New log: late.ulg."), "{}", s.sentence());
}

#[test]
fn another_version_another_period_and_another_answer_end_it() {
    let p = example("version");
    let d = now(&p.1);
    let good = keep(&p.1);
    let mut k = good.clone();
    k.version = "0.0.1".into();
    let s = kept::still(&k, &d);
    assert!(s.gone() == 24 && gone(&s)[0].2.starts_with("it was checked with Pilot 0.0.1, and this is "), "{:?}", gone(&s)[0]);
    assert!(kept::reasons(&s).len() == 1 && kept::reasons(&s)[0].0.starts_with("All checks: it was checked with"), "{}", kept::words(&s));
    let mut k = good.clone();
    k.whole = true;
    assert_eq!(kept::still(&k, &d).gone(), 24);
    // The same logs, limits and version, and one row with another value or answer: that is told too, whatever the cause.
    let mut k = good.clone();
    k.rows[0].value = k.rows[0].value.map(|v| v + 0.01);
    k.rows[5].answer = if k.rows[5].answer == "PASS" { "FAIL".into() } else { "PASS".into() };
    let s = kept::still(&k, &d);
    assert!(gone(&s).len() == 2 && gone(&s).iter().all(|r| r.2 == "the same log and limit give another answer now"), "{:?}", gone(&s));
    // Two equal rows need two answers.
    let mut k = good.clone();
    k.rows.push(k.rows[0].clone());
    assert_eq!(gone(&kept::still(&k, &d)).iter().map(|r| r.2.as_str()).collect::<Vec<_>>(), ["this check is not made any more"]);
}

#[test]
fn a_damaged_file_is_refused_and_an_empty_day_is_not_kept() {
    let p = example("damage");
    let text = kept::write(&keep(&p.1));
    assert!(kept::read(&text).is_ok());
    for (from, to) in [("pilot-kept-result-1", "pilot-kept-result-9"), ("\"rows\"", "\"lines\""), ("\"sha256\"", "\"sha\""), ("\"PASS\"", "\"fine\""), ("\"whole_log\"", "\"x\""), ("\"name\": \"example-flight-1.ulg\"", "\"name\": \"x\"")] {
        assert!(text.contains(from), "{from}");
        assert!(kept::read(&text.replace(from, to)).is_err(), "{from}");
    }
    assert!(kept::read(&text[..text.len() / 2]).is_err() && kept::read("").is_err() && kept::read("{}").is_err());
    assert!(kept::keep(&day(&p.1, Default::default()).unwrap()).unwrap_err().contains("nothing was checked"));
}

#[test]
fn the_command_line_keeps_a_result_and_tells_what_no_longer_counts() {
    let p = example("cli");
    let pilot = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("flights").arg(&p.1).args(args).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let file = p.1.join(kept::FILE);
    let file = file.to_str().unwrap();
    let (code, _, err) = pilot(&["--keep", file]);
    assert_eq!(code, Some(3), "the exit code of the day: {err}");
    let first = std::fs::read(file).unwrap();
    let (code, _, err) = pilot(&["--keep", file]);
    assert!(code == Some(2) && err.contains("was not written"), "a kept result is not written over: {err}");
    assert_eq!(std::fs::read(file).unwrap(), first);
    let (code, out, _) = pilot(&["--kept", file]);
    assert!(code == Some(3) && out == "The kept result still counts: 24 checks.\n", "{out}");
    change(&p.1, "Altitude max <= 20 m", "Altitude max <= 30 m");
    let (code, out, _) = pilot(&["--kept", file]);
    assert!(code == Some(5) && out.starts_with("3 of 24 checks in the kept result no longer count."), "{code:?} {out}");
    let (code, out, _) = pilot(&["--kept", file, "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(code == Some(5) && j["exit_code"] == 5 && j["kept"]["counts"] == false && j["kept"]["rows"].as_array().unwrap().len() == 24, "{out}");
    std::fs::write(file, "{").unwrap();
    let (code, out, err) = pilot(&["--kept", file]);
    assert!(code == Some(2) && out.is_empty() && err.contains("not a kept result"), "{err}");
}
