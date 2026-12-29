//! What a person says of each check that failed or was not checked, and that it changes no result.

mod round9_common;

use std::path::Path;

use pilot::day::{day, limits, Answer, Day};
use pilot::marks::{breaches, count, key, load, read, save, sentence, stale, to_review, with, write, Kind, FILE};
use pilot::{day_out, trends};
use round9_common::{ask, folder, once, put};

/// 10 s with ten samples a second of a load.
fn flat(v: f64) -> String {
    "time,load\n".to_string() + &(0..=100).map(|i| format!("{:.1},{v}\n", f64::from(i) / 10.)).collect::<String>()
}

fn held(d: &Path) -> Day {
    day(d, limits(&std::fs::read_to_string(d.join("limits.txt")).unwrap()).unwrap()).unwrap()
}

/// Ten flights that each break two limits, so there are 20 breaches, and one that breaks none.
fn twenty() -> std::path::PathBuf {
    let d = folder();
    for i in 0..10 {
        put(&d, &[(&format!("f{i}.csv"), &flat(50. + f64::from(i)))]);
    }
    put(&d, &[("good.csv", &flat(5.)), ("limits.txt", "load max <= 40 no unit\nload mean <= 30 no unit\n")]);
    d
}

fn mark(folder: &Path, d: &Day, rows: &[usize], kind: Kind, reason: &str) {
    let there = to_review(d);
    let keys: Vec<_> = rows.iter().map(|n| key(d, &d.verdicts[there[*n]])).collect();
    save(folder, &keys, Some((kind, reason)), "Ana Ruiz").unwrap();
}

/// 20 breaches: five accepted and two that need action are 7 of 20, counted by hand. All 20 stay a FAIL.
#[test]
fn seven_of_twenty_are_reviewed_and_all_twenty_stay_a_fail() {
    let f = twenty();
    let d = held(&f);
    assert_eq!((d.crossed(), count(&d), sentence(&d).as_str()), (20, (20, 0, 0), "0 of 20 reviewed."));
    assert!(d.review.is_none() && !day_out::line(&d).contains("reviewed"), "nobody has begun a review: {}", day_out::line(&d));
    mark(&f, &d, &[0, 1, 2, 3, 4], Kind::Accepted, "a load that was planned");
    mark(&f, &d, &[5, 6], Kind::Action, "look at the arm");
    let d = held(&f);
    assert_eq!((d.crossed(), d.exit(), count(&d)), (20, 3, (20, 7, 2)));
    assert_eq!(sentence(&d), "7 of 20 reviewed, 2 need action.");
    let (report, words) = (day_out::signed(&d, "", &Default::default()), day_out::words(&d));
    assert_eq!(words.matches("Accepted by Ana Ruiz on ").count(), 5, "{words}");
    assert_eq!(words.lines().filter(|l| l.contains("Accepted by") && !l.contains("FAIL")).count(), 0, "an accepted FAIL is still called one: {words}");
    assert!(words.contains("7 of 20 reviewed, 2 need action."), "{words}");
    let page = quarter_report::page::page(&report);
    assert!(page.contains("Review of what failed") && page.contains("a load that was planned") && page.contains("not reviewed") && page.contains("still a FAIL"));
    let j = day_out::json(&d);
    assert_eq!((j["review"]["reviewed"].as_u64(), j["review"]["to_review"].as_u64(), j["review"]["need_action"].as_u64(), j["exit_code"].as_i64()), (Some(7), Some(20), Some(2), Some(3)));
    assert_eq!(j["limits"].as_array().unwrap().iter().filter(|l| l["review"]["mark"] == "accepted" && l["verdict"] == "FAIL").count(), 5, "{j:#}");
    std::fs::remove_dir_all(&f).ok();
}

/// One log has two marks and another one five: a log that is written again loses its own, and the others stay.
#[test]
fn a_changed_log_takes_its_marks_away() {
    let f = twenty();
    let d = held(&f);
    let of = |name: &str| to_review(&d).iter().enumerate().filter(|(_, i)| d.verdicts[**i].file.is_some_and(|k| d.files[k].name == name)).map(|(n, _)| n).collect::<Vec<_>>();
    let rows = [of("f3.csv"), of("f7.csv")].concat();
    assert_eq!(rows.len(), 4);
    mark(&f, &d, &rows, Kind::Accepted, "planned");
    assert_eq!(count(&held(&f)).1, 4);
    // The same numbers, and one of them written in another way: another file, and nobody has looked at it.
    put(&f, &[("f3.csv", &flat(53.).replacen("0.0,", "0.00,", 1))]);
    let d = held(&f);
    assert_eq!((count(&d).1, d.crossed()), (2, 20));
    let gone = stale(&d);
    assert!(gone.len() == 2 && gone.iter().all(|s| s.contains("f3.csv") && s.contains("not the same file any more")), "{gone:?}");
    // Only the name of the other one changes. It is the same log.
    std::fs::rename(f.join("f7.csv"), f.join("later.csv")).unwrap();
    assert_eq!(count(&held(&f)).1, 2);
    std::fs::remove_file(f.join("later.csv")).unwrap();
    let d = held(&f);
    assert_eq!(count(&d).1, 0);
    assert!(stale(&d).iter().any(|s| s.contains("not in the folder any more")), "{:?}", stale(&d));
    std::fs::remove_dir_all(&f).ok();
}

#[test]
fn a_changed_limit_takes_its_marks_away_and_the_others_stay() {
    let f = twenty();
    let d = held(&f);
    mark(&f, &d, &(0..20).collect::<Vec<_>>(), Kind::Accepted, "planned");
    assert_eq!(count(&held(&f)), (20, 20, 0));
    put(&f, &[("limits.txt", "load max <= 40 no unit\nload mean <= 31 no unit\n")]);
    let d = held(&f);
    assert_eq!((count(&d), d.crossed()), ((20, 10, 0), 20));
    assert!(stale(&d).len() == 10 && stale(&d)[0].contains("not in the limits any more"), "{:?}", stale(&d));
    // The old line again: what was said of it holds again, because it was said of this log and this limit.
    put(&f, &[("limits.txt", "load max <= 40 no unit\nload mean <= 30 no unit\n")]);
    assert_eq!(count(&held(&f)).1, 20);
    std::fs::remove_dir_all(&f).ok();
}

/// A mark written by hand for a check that passed, or for another value, is about nothing.
#[test]
fn a_mark_is_about_one_result() {
    let f = twenty();
    let d = held(&f);
    let good = d.verdicts.iter().find(|v| v.answer == Answer::Held).unwrap();
    assert!(save(&f, &[key(&d, good)], Some((Kind::Accepted, "fine")), "Ana Ruiz").unwrap_err().contains("passed"));
    mark(&f, &d, &[0], Kind::Accepted, "planned");
    let text = std::fs::read_to_string(f.join(FILE)).unwrap();
    let (at, end) = (text.find("result: FAIL ").unwrap(), text.find("mark:").unwrap());
    std::fs::write(f.join(FILE), format!("{}result: FAIL 41\n{}", &text[..at], &text[end..])).unwrap();
    let d = held(&f);
    assert_eq!(count(&d).1, 0);
    assert!(stale(&d)[0].contains("and it was FAIL 41"), "{:?}", stale(&d));
    std::fs::remove_dir_all(&f).ok();
}

/// A damaged file counts for nothing, says where it is damaged, and is never written over.
#[test]
fn a_damaged_file_is_no_mark() {
    let f = twenty();
    mark(&f, &held(&f), &[0, 1], Kind::Accepted, "planned");
    let good = std::fs::read_to_string(f.join(FILE)).unwrap();
    assert_eq!(read(&good).unwrap().len(), 2);
    let hash = read(&good).unwrap()[0].key.sha256.clone();
    for (bad, word) in [
        (good.trim_end().rsplit_once('\n').unwrap().0.to_string(), "has no \"reason\""),
        (good.replacen("mark: accepted", "mark: pass", 1), "can be accepted or needs action"),
        (good.replacen(&hash, &hash[..63], 1), "no whole SHA-256"),
        (good.replacen("by: Ana Ruiz", "by:", 1), "has no \"by\""),
        (good.replacen("\n\n", "\n", 1), "stands twice"),
        (good.replacen("date: 2", "date: x2", 1), "no date"),
        (good.replacen("limit: ", "limits: ", 1), "is not one of"),
    ] {
        assert!(read(&bad).unwrap_err().contains(word), "{word}: {:?}", read(&bad));
        std::fs::write(f.join(FILE), &bad).unwrap();
        let d = held(&f);
        assert_eq!((count(&d).1, d.exit()), (0, 3), "{word}");
        assert!(day_out::words(&d).contains(&format!("{FILE} was not used")), "{}", day_out::words(&d));
        assert!(save(&f, &[key(&d, &d.verdicts[to_review(&d)[3]])], Some((Kind::Accepted, "x")), "Ana Ruiz").is_err());
        assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), bad, "the file stays as it is");
    }
    assert!(load(&folder()).is_none());
    std::fs::remove_dir_all(&f).ok();
}

/// A second mark of one check takes the place of the first, --clear takes it away, and notes typed in the file stay.
#[test]
fn the_file_keeps_what_others_wrote() {
    let f = twenty();
    let d = held(&f);
    std::fs::write(f.join(FILE), "# Reviewed on the field\n").unwrap();
    mark(&f, &d, &[0, 1], Kind::Accepted, "planned");
    mark(&f, &d, &[0], Kind::Action, "limit: 40 is too low\nfor this arm");
    let text = std::fs::read_to_string(f.join(FILE)).unwrap();
    let all = read(&text).unwrap();
    assert!(text.starts_with("# Reviewed on the field\n") && all.len() == 2, "{text}");
    assert_eq!((all[1].kind, all[1].reason.as_str(), all[1].by.as_str()), (Kind::Action, "limit: 40 is too low for this arm", "Ana Ruiz"));
    assert_eq!(read(&write(&all[1])).unwrap(), [all[1].clone()]);
    let left = with(&text, &all[1].key, None).unwrap();
    assert!(left.starts_with("# Reviewed on the field\n") && read(&left).unwrap() == [all[0].clone()], "{left}");
    for (reason, by, word) in [("", "Ana Ruiz", "reason"), ("planned", " ", "name")] {
        assert!(save(&f, &[all[0].key.clone()], Some((Kind::Accepted, reason)), by).unwrap_err().contains(word));
    }
    std::fs::remove_dir_all(&f).ok();
}

/// A flight without the signal is Not checked. Accepted, it is still Not checked. A trend belongs to all logs, so one more flight
/// takes its mark away.
#[test]
fn an_open_check_and_a_trend_can_be_marked_too() {
    let f = folder();
    put(&f, &[("a.csv", &flat(5.)), ("b.csv", "time,other\n0,1\n1,1\n2,1\n"), ("limits.txt", "load max <= 40 no unit\nTrend: load mean rises <= 1 no unit per flight\n")]);
    let d = held(&f);
    assert!(d.verdicts.iter().any(|v| trends::of(&d, v).is_some()) && d.exit() == 5, "{:?}", d.verdicts);
    let n = to_review(&d).len();
    assert_eq!(n, d.open());
    mark(&f, &d, &(0..n).collect::<Vec<_>>(), Kind::Accepted, "a flight on the ground");
    let d = held(&f);
    assert_eq!((count(&d), d.exit(), d.open()), ((n, n, 0), 5, n));
    put(&f, &[("c.csv", &flat(6.))]);
    let d = held(&f);
    assert_eq!((count(&d).1, stale(&d).len()), (n - 1, 1), "{:?}", stale(&d));
    assert!(stale(&d)[0].contains("the logs of the folder are not the same any more"), "{:?}", stale(&d));
    std::fs::remove_dir_all(&f).ok();
}

/// A limit for a log that is not there has no flight and perhaps no channel. Its mark can be read again.
#[test]
fn a_limit_that_fits_no_flight_can_be_marked() {
    let f = folder();
    put(&f, &[("a.csv", &flat(5.)), ("limits.txt", "gone.csv: load max <= 40 no unit\n")]);
    let d = held(&f);
    assert_eq!((d.verdicts.len(), d.exit(), to_review(&d).len()), (1, 5, 1), "{:?}", d.verdicts);
    mark(&f, &d, &[0], Kind::Action, "fly it tomorrow");
    let d = held(&f);
    assert_eq!((sentence(&d).as_str(), d.exit()), ("1 of 1 reviewed, 1 needs action.", 5));
    assert!(pilot::day_rows::loose(&d)[0].contains("Needs action, marked by Ana Ruiz on "), "{:?}", pilot::day_rows::loose(&d));
    std::fs::remove_dir_all(&f).ok();
}

#[test]
fn the_command_lists_marks_and_clears() {
    let f = twenty();
    let (code, words, j) = once(&f, &["review"], &["."]);
    assert_eq!((code, j["checks"].as_array().map(Vec::len), j["review"]["reviewed"].as_u64()), (Some(3), Some(20), Some(0)), "{words}");
    let (code, _, j) = once(&f, &["review"], &[".", "--check", "1,2", "--check", "3", "--accept", "a load that was planned", "--by", "Ana Ruiz"]);
    assert_eq!((code, j["review"]["reviewed"].as_u64(), j["checks"][2]["review"]["mark"].as_str(), j["checks"][2]["verdict"].as_str()), (Some(3), Some(3), Some("accepted"), Some("FAIL")));
    let (code, _, j) = once(&f, &["review"], &[".", "--check", "2", "--clear"]);
    assert_eq!((code, j["review"]["says"].as_str()), (Some(3), Some("2 of 20 reviewed.")));
    // The check of the folder says it too, and ends as before. The file of the marks is no log and no stray file.
    let (code, words, j) = once(&f, &["flights"], &["."]);
    assert_eq!((code, j["review"]["reviewed"].as_u64()), (Some(3), Some(2)), "{words}");
    assert!(!j["no_logs"].to_string().contains(FILE), "{j:#}");
    let list = String::from_utf8_lossy(&ask(&f, &["review"], &["."]).stdout).into_owned();
    assert!(list.starts_with("2 of 20 reviewed.\n") && list.contains("Accepted by Ana Ruiz on ") && list.contains("Not reviewed."), "{list}");
    let before = std::fs::read_to_string(f.join(FILE)).unwrap();
    for bad in [&[".", "--check", "21", "--accept", "x", "--by", "A"][..], &[".", "--check", "0", "--accept", "x", "--by", "A"], &[".", "--check", "1", "--accept", "x"], &[".", "--accept", "x", "--by", "A"], &[".", "--check", "1"], &[".", "--check", "1", "--accept", "x", "--action", "y", "--by", "A"], &[".", "--check", "1,b", "--clear"]] {
        assert_eq!(once(&f, &["review"], bad).0, Some(2), "{bad:?}");
    }
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), before, "a wrong call writes nothing");
    let none = folder();
    put(&none, &[("a.csv", &flat(1.))]);
    assert_eq!(once(&none, &["review"], &["."]).0, Some(2), "without limits there is nothing to review");
    std::fs::remove_dir_all(&f).ok();
}

/// 10 s of a load of 5 that is beyond the limit of 40 three times: 50 from second 1 to 2, 60 from 4 to 5, 70 from 7 to 8. Made up.
fn three_times() -> String {
    "time,load\n".to_string() + &(0..=100).map(|i| format!("{:.1},{}\n", f64::from(i) / 10., match i { 10..=20 => 50, 40..=50 => 60, 70..=80 => 70, _ => 5 })).collect::<String>()
}

fn one_check() -> std::path::PathBuf {
    let f = folder();
    put(&f, &[("a.csv", &three_times()), ("limits.txt", "load max <= 40 no unit\n")]);
    f
}

/// One breach accepted and one that needs action: the check is not reviewed until the third has its mark, and it stays a FAIL with
/// all three breaches after that.
#[test]
fn each_breach_of_a_check_has_a_mark_of_its_own_and_stays_a_breach() {
    let f = one_check();
    let d = held(&f);
    let all = breaches(&d, &d.verdicts[0]);
    assert_eq!(all.len(), 3);
    assert!(all[1].breach.as_ref().unwrap().starts_with("4.000 s to 5.") && all[1].breach.as_ref().unwrap().ends_with("worst 60"), "{all:?}");
    save(&f, &[all[0].clone()], Some((Kind::Accepted, "a load that was planned")), "Ana Ruiz").unwrap();
    save(&f, &[all[1].clone()], Some((Kind::Action, "look at the arm")), "Ben Okoro").unwrap();
    let d = held(&f);
    assert_eq!((count(&d), d.exit(), d.crossed(), d.verdicts[0].crossings.len()), ((1, 0, 1), 3, 1, 3));
    let words = day_out::words(&d);
    assert!(words.contains("Breach 1 of 3 (1.000 s to ") && words.contains("Accepted by Ana Ruiz on ") && words.contains("Needs action, marked by Ben Okoro on ") && words.contains("1 of 3 breaches not reviewed."), "{words}");
    // The page of the day shows them, and each is still called a FAIL.
    let page = quarter_report::page::page(&day_out::signed(&d, "", &Default::default()));
    assert!(page.contains("FAIL, breach 1 of 3: 1.000 s to ") && page.contains("FAIL, breach 2 of 3: 4.000 s to ") && page.contains("a load that was planned") && page.contains("look at the arm") && page.contains("2 of 3 breaches reviewed"), "{page}");
    let short = quarter_report::page::page(&day_out::brief(&d, "", &Default::default()));
    assert!(short.contains("Accepted by Ana Ruiz on "), "the one page says it too: {short}");
    save(&f, &[all[2].clone()], Some((Kind::Accepted, "a load that was planned")), "Ana Ruiz").unwrap();
    let d = held(&f);
    assert_eq!((count(&d), d.exit(), d.verdicts[0].answer.clone()), ((1, 1, 1), 3, Answer::Crossed), "all reviewed, one needs action, and still a FAIL");
    assert!(stale(&d).is_empty(), "{:?}", stale(&d));
    std::fs::remove_dir_all(&f).ok();
}

/// The mark of a breach is about this log and this limit. A changed log, a changed limit or a time that is not beyond it any more
/// lets it go, and the reason is said.
#[test]
fn a_changed_log_or_limit_takes_the_mark_of_a_breach_away() {
    let f = one_check();
    let d = held(&f);
    let all = breaches(&d, &d.verdicts[0]);
    save(&f, &all, Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap();
    assert_eq!(count(&held(&f)), (1, 1, 0));
    put(&f, &[("limits.txt", "load max <= 41 no unit\n")]);
    let d = held(&f);
    assert_eq!((count(&d), d.exit()), ((1, 0, 0), 3));
    assert!(stale(&d).len() == 3 && stale(&d)[0].contains("breach 1.000 s to ") && stale(&d)[0].contains("not in the limits any more"), "{:?}", stale(&d));
    put(&f, &[("limits.txt", "load max <= 40 no unit\n"), ("a.csv", &three_times().replacen("0.0,", "0.00,", 1))]);
    let d = held(&f);
    assert_eq!((count(&d), d.exit()), ((1, 0, 0), 3));
    assert!(stale(&d).iter().all(|s| s.contains("not the same file any more")), "{:?}", stale(&d));
    // The log of before, and a mark written by hand for a time that is no breach of this check.
    put(&f, &[("a.csv", &three_times())]);
    let text = std::fs::read_to_string(f.join(FILE)).unwrap();
    std::fs::write(f.join(FILE), text.replacen("breach: 1.000 s", "breach: 1.500 s", 1)).unwrap();
    let d = held(&f);
    assert_eq!(count(&d), (1, 0, 0));
    assert!(stale(&d).len() == 1 && stale(&d)[0].contains("does not have this breach any more"), "{:?}", stale(&d));
    std::fs::remove_dir_all(&f).ok();
}

/// Ben says that one breach needs action. Ana cannot accept the whole check over his mark: nothing is written, and the reason names how
/// many breaches there are and what to do. When she names his breach beside the check, in either order, she means it.
#[test]
fn a_whole_check_is_not_accepted_while_a_breach_of_it_needs_action() {
    for (both, marks) in [("1,1.2", 2), ("1.2,1", 1)] {
        let f = one_check();
        let (code, _, j) = once(&f, &["review"], &[".", "--check", "1.2", "--action", "look at the arm", "--by", "Ben Okoro"]);
        assert_eq!((code, j["review"]["need_action"].as_u64()), (Some(3), Some(1)), "{j:#}");
        let before = std::fs::read_to_string(f.join(FILE)).unwrap();
        let (code, words, _) = once(&f, &["review"], &[".", "--check", "1", "--accept", "planned", "--by", "Ana Ruiz"]);
        assert!(code == Some(2) && words.contains("1 breach is marked as needing action in a.csv, load max <= 40 no unit: 4.000 s to ") && words.contains("(marked by Ben Okoro). Accept that breach or clear its mark first, then accept the whole check"), "{words}");
        assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), before, "his mark stays, and nothing is written");
        let d = held(&f);
        assert_eq!((count(&d), d.exit()), ((1, 0, 1), 3));
        let (code, _, j) = once(&f, &["review"], &[".", "--check", both, "--accept", "planned", "--by", "Ana Ruiz"]);
        assert_eq!((code, j["review"]["reviewed"].as_u64(), j["review"]["need_action"].as_u64()), (Some(3), Some(1), Some(0)), "{both}: {j:#}");
        assert_eq!(read(&std::fs::read_to_string(f.join(FILE)).unwrap()).unwrap().len(), marks, "{both}");
        std::fs::remove_dir_all(&f).ok();
    }
}

/// Ben marks breach 2 as needing action, and the check then has other breaches than before: 4.500 s stands in the file, and the check has one from 4.000 s.
/// No number names that mark, so it does not stop Ana. It stays in the file and in the list, with what Ben wrote.
#[test]
fn a_mark_on_a_breach_that_is_gone_does_not_stop_the_whole_check() {
    let f = one_check();
    let file = || std::fs::read_to_string(f.join(FILE)).unwrap();
    assert_eq!(once(&f, &["review"], &[".", "--check", "1.2", "--action", "look at the arm", "--by", "Ben Okoro"]).0, Some(3));
    std::fs::write(f.join(FILE), file().replacen("breach: 4.000 s", "breach: 4.500 s", 1)).unwrap();
    let old = file();
    assert!(old.contains("breach: 4.500 s to "), "{old}");
    let shown = |d: &Day| {
        let s = stale(d);
        assert!(s.len() == 1 && s[0].contains("breach 4.500 s to ") && s[0].contains("needs action by Ben Okoro") && s[0].contains("does not have this breach any more") && s[0].contains("look at the arm"), "{s:?}");
    };
    let d = held(&f);
    shown(&d);
    assert_eq!(count(&d), (1, 0, 0));
    // There is nothing to clear on the check, and the file stays as it is.
    let no = save(&f, &[key(&d, &d.verdicts[0])], None, "").unwrap_err();
    assert!(no.contains("does not have any more") && no.contains("stay in review.txt"), "{no}");
    assert_eq!(file(), old);
    // A breach that the check has now still stops it, and only that one is counted.
    assert_eq!(once(&f, &["review"], &[".", "--check", "1.3", "--action", "fly it again", "--by", "Ben Okoro"]).0, Some(3));
    let before = file();
    let (code, words, _) = once(&f, &["review"], &[".", "--check", "1", "--accept", "planned", "--by", "Ana Ruiz"]);
    assert!(code == Some(2) && words.contains("1 breach is marked as needing action in a.csv, load max <= 40 no unit: 7.000 s to ") && !words.contains("4.500 s"), "{words}");
    assert_eq!(file(), before);
    assert_eq!(once(&f, &["review"], &[".", "--check", "1.3", "--clear"]).0, Some(3));
    // Now the check can be accepted. It is still a FAIL, and the old mark is still there.
    let (code, words, j) = once(&f, &["review"], &[".", "--check", "1", "--accept", "planned", "--by", "Ana Ruiz"]);
    assert_eq!((code, j["review"]["reviewed"].as_u64(), j["review"]["need_action"].as_u64()), (Some(3), Some(1), Some(0)), "{words}");
    let all = read(&file()).unwrap();
    assert!(all.len() == 2 && all[0].kind == Kind::Action && all[0].by == "Ben Okoro" && all[0].reason == "look at the arm" && all[1].key.breach.is_none() && all[1].by == "Ana Ruiz", "{all:?}");
    let d = held(&f);
    shown(&d);
    assert_eq!((count(&d), d.exit(), d.verdicts[0].answer.clone()), ((1, 1, 0), 3, Answer::Crossed));
    let list = String::from_utf8_lossy(&ask(&f, &["review"], &["."]).stdout).into_owned();
    assert!(list.contains("breach 4.500 s to ") && list.contains("look at the arm") && list.contains("1 of 1 reviewed."), "{list}");
    let page = quarter_report::page::page(&day_out::signed(&d, "", &Default::default()));
    assert!(page.contains("look at the arm"), "the report shows it too");
    std::fs::remove_dir_all(&f).ok();
}

/// The same for a check that has only one breach now, so that it has no list and no number for a breach at all.
#[test]
fn a_mark_on_a_breach_does_not_stop_a_check_that_has_one_breach_now() {
    let f = folder();
    put(&f, &[("a.csv", &flat(50.)), ("limits.txt", "load max <= 40 no unit\n")]);
    let d = held(&f);
    let whole = key(&d, &d.verdicts[0]);
    save(&f, &[whole.clone()], Some((Kind::Action, "look at the arm")), "Ben Okoro").unwrap();
    let text = std::fs::read_to_string(f.join(FILE)).unwrap().replacen("mark:", "breach: 1.000 s to 2.000 s, worst 50\nmark:", 1);
    std::fs::write(f.join(FILE), &text).unwrap();
    save(&f, &[whole], Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap();
    let d = held(&f);
    assert_eq!((count(&d), d.exit(), stale(&d).len()), ((1, 1, 0), 3, 1), "{:?}", stale(&d));
    assert!(std::fs::read_to_string(f.join(FILE)).unwrap().contains("breach: 1.000 s to 2.000 s"));
    std::fs::remove_dir_all(&f).ok();
}

/// A later version can find one breach where there were two, and keep the times of one. A mark on it is still on a breach that the check
/// has, so it stops the whole check, and the list gives it a number.
#[test]
fn a_mark_on_the_one_breach_that_is_left_still_stops_the_whole_check() {
    let f = folder();
    put(&f, &[("a.csv", &flat(50.)), ("limits.txt", "load max <= 40 no unit\n")]);
    let d = held(&f);
    let (from, to) = (d.verdicts[0].crossings[0].from, d.verdicts[0].crossings[0].to);
    let whole = key(&d, &d.verdicts[0]);
    save(&f, &[whole.clone()], Some((Kind::Action, "look at the arm")), "Ben Okoro").unwrap();
    let line = format!("breach: {from:.3} s to {to:.3} s, worst 50\nmark:");
    let text = std::fs::read_to_string(f.join(FILE)).unwrap().replacen("mark:", &line, 1);
    std::fs::write(f.join(FILE), &text).unwrap();
    let no = save(&f, &[whole], Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap_err();
    assert!(no.starts_with("1 breach is marked as needing action in a.csv, "), "{no}");
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), text);
    let d = held(&f);
    assert_eq!((count(&d), stale(&d).len()), ((1, 1, 1), 0), "{:?}", stale(&d));
    assert_eq!(once(&f, &["review"], &[".", "--check", "1.1", "--clear"]).0, Some(3));
    assert_eq!(count(&held(&f)), (1, 0, 0));
    std::fs::remove_dir_all(&f).ok();
}

/// A mark on the whole check takes the place of accepted ones on its breaches, and never of one that needs action. A file from before, without the line `breach`, is one on the
/// whole check. A check with one breach has no list.
#[test]
fn a_mark_on_the_whole_check_takes_the_place_of_those_on_its_breaches() {
    let f = one_check();
    let d = held(&f);
    let (whole, all) = (key(&d, &d.verdicts[0]), breaches(&d, &d.verdicts[0]));
    save(&f, &all[..2], Some((Kind::Action, "look at the arm")), "Ana Ruiz").unwrap();
    let before = std::fs::read_to_string(f.join(FILE)).unwrap();
    let no = save(&f, &[whole.clone()], Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap_err();
    assert!(no.starts_with("2 breaches are marked as needing action in a.csv, ") && no.contains("Accept each of them or clear its mark first"), "{no}");
    assert!(save(&f, &[whole.clone()], None, "").unwrap_err().contains("Clear each of them on its breach"));
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), before, "both marks stay");
    // A mark on the whole check that needs action too leaves them where they are, and can be cleared alone.
    save(&f, &[whole.clone()], Some((Kind::Action, "fly it again")), "Ben Okoro").unwrap();
    assert_eq!((read(&std::fs::read_to_string(f.join(FILE)).unwrap()).unwrap().len(), count(&held(&f))), (3, (1, 1, 1)));
    save(&f, &[whole.clone()], None, "").unwrap();
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), before);
    // Accepted one by one, they are taken over.
    save(&f, &all[..2], Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap();
    save(&f, &[whole.clone()], Some((Kind::Accepted, "planned")), "Ana Ruiz").unwrap();
    let text = std::fs::read_to_string(f.join(FILE)).unwrap();
    assert!(read(&text).unwrap().len() == 1 && !text.contains("breach:"), "{text}");
    assert_eq!(count(&held(&f)), (1, 1, 0));
    // One breach beside it needs action. The rest is still accepted.
    save(&f, &all[1..2], Some((Kind::Action, "look at the arm")), "Ana Ruiz").unwrap();
    assert_eq!(count(&held(&f)), (1, 1, 1));
    assert!(save(&f, &all[..1], None, "").unwrap_err().contains("no mark of its own"));
    save(&f, &all[1..2], None, "").unwrap();
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), text);
    assert!(read(&(text.clone() + "\n" + &text.replacen("mark:", "breach:\nmark:", 1))).unwrap_err().contains("empty \"breach\""));
    put(&f, &[("b.csv", &flat(50.))]);
    let d = held(&f);
    let b = d.verdicts.iter().find(|v| v.file.is_some_and(|i| d.files[i].name == "b.csv")).unwrap();
    assert!(b.crossings.len() == 1 && breaches(&d, b).is_empty());
    std::fs::remove_dir_all(&f).ok();
}

#[test]
fn the_command_marks_one_breach_by_its_number() {
    let f = one_check();
    let list = String::from_utf8_lossy(&ask(&f, &["review"], &["."]).stdout).into_owned();
    assert!(list.contains("1.1  breach 1.000 s to ") && list.contains("1.3  breach 7.000 s to "), "{list}");
    let (code, _, j) = once(&f, &["review"], &[".", "--check", "1.2", "--action", "look at the arm", "--by", "Ana Ruiz"]);
    assert_eq!((code, j["review"]["reviewed"].as_u64(), j["review"]["need_action"].as_u64()), (Some(3), Some(0), Some(1)), "{j:#}");
    let own = &j["checks"][0];
    assert_eq!((own["verdict"].as_str(), own["breaches"].as_array().map(Vec::len), own["review"]["breaches"][0]["breach"].as_u64(), own["review"]["breaches"][0]["mark"].as_str()), (Some("FAIL"), Some(3), Some(2), Some("needs action")), "{j:#}");
    let before = std::fs::read_to_string(f.join(FILE)).unwrap();
    for bad in ["1.0", "1.4", "2.1", "1.", "1.x", "1.2.1"] {
        assert_eq!(once(&f, &["review"], &[".", "--check", bad, "--accept", "x", "--by", "A"]).0, Some(2), "{bad}");
    }
    assert_eq!(std::fs::read_to_string(f.join(FILE)).unwrap(), before, "a wrong number writes nothing");
    assert_eq!(once(&f, &["review"], &[".", "--check", "1.2", "--clear"]).2["review"]["need_action"].as_u64(), Some(0));
    std::fs::remove_dir_all(&f).ok();
}
