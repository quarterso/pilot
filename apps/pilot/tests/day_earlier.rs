//! The start of a flying day: the limits of an earlier folder, and its last good flight. Nothing of an earlier day is in the
//! result of today, and nothing is taken over without a word.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use pilot::day::{Day, LIMITS, day, limits, written};
use pilot::earlier::{self, Back, Place};
use pilot::{day_out, examples, since};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("pilot-earlier-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        // As the system calls it: a temporary folder of a Mac is reached through a link.
        Folder(std::fs::canonicalize(&dir).unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// The two days of the example: the first with its limits and two flights, the second with the flight that fails.
fn two_days(f: &Folder) -> (PathBuf, PathBuf) {
    let now = examples::morning_again(&f.0).unwrap();
    (now.parent().unwrap().join(examples::DAYS[0]), now)
}

fn look(p: &Path) -> Vec<Place> {
    earlier::places(p, &[], Path::new("/nowhere"))
}

fn checked(folder: &Path, text: &str) -> Day {
    day(folder, limits(text).unwrap()).unwrap()
}

fn back(folder: &Path, text: &str) -> Back {
    let l = limits(text).unwrap();
    earlier::read(folder, "2026-12-17", &l.0, l.1, &|_, _| {}, &|| false).unwrap().unwrap()
}

#[test]
fn the_limits_of_the_last_day_are_offered_and_nothing_is_checked_before_they_are_taken() {
    let f = Folder::new("offer");
    let (before, now) = two_days(&f);
    let d = checked(&now, "");
    assert!(d.verdicts.is_empty() && day_out::headline(&d).is_empty(), "{}", day_out::headline(&d));
    let found = look(&now);
    assert_eq!(found.iter().map(|p| (p.name.as_str(), p.limits, p.logs)).collect::<Vec<_>>(), [("2026-12-17", 8, 2)]);
    // What the example says of itself.
    assert!(examples::MORNING.1.contains(&found[0].limits_text()) && examples::MORNING.1.contains("2 good flights"));
    let was = std::fs::read(before.join(LIMITS)).unwrap();
    let text = found[0].taken();
    assert!(text.starts_with("# From 2026-12-17/limits.txt\n") && !text.contains("Test day with three logs"), "{text}");
    let w = written(&text);
    assert!(w.bad.is_empty() && w.limits.all.len() == 8 && w.limits.title.is_empty(), "the page has the name of today's folder: {:?}", w.limits.title);
    assert_eq!(w.limits.all, written(examples::LIMITS).limits.all);
    let d = checked(&now, &text);
    assert_eq!((d.crossed(), d.open(), d.exit()), (1, 0, 3));
    assert_eq!(std::fs::read(before.join(LIMITS)).unwrap(), was, "the file of that day is never written");
    assert!(!now.join(LIMITS).exists());
    // From the first day the second one is not offered: it is later.
    assert!(look(&before).is_empty(), "{:?}", look(&before));
}

#[test]
fn the_good_flight_of_an_earlier_folder_gives_the_same_differences_as_in_one_folder() {
    let f = Folder::new("same");
    let (before, now) = two_days(&f);
    let one = examples::test_day(&f.0).unwrap();
    let all = checked(&one, examples::LIMITS);
    let expected = since::since(&all, 2);
    let today = checked(&now, examples::LIMITS);
    assert_eq!(since::since(&today, 0).good, None);
    let s = earlier::since(&today, &[back(&before, examples::LIMITS)], 0);
    assert_eq!(s.good_flight.as_deref(), Some("2026-12-17/example-flight-2.ulg"), "{s:#?}");
    assert_eq!((&s.settings, &s.firmware, &s.counted, &s.calibrated, &s.only_in_one), (&expected.settings, &expected.firmware, &expected.counted, &expected.calibrated, &expected.only_in_one));
    assert_eq!(s.sentence, format!("2026-12-17/{}", expected.sentence));
    assert_eq!(s.limits, expected.limits);
    let from = s.from.clone().expect("the page says that it is another folder");
    assert!(from.contains("is from 2026-12-17.") && from.contains("checked against the limits of 2026-12-19") && since::words(&s).contains(&from), "{from}");
    // The logbook lies in the folder of the earlier day, and the page says so.
    assert_eq!(s.work, expected.work);
    assert!(s.work_note.as_deref().is_some_and(|n| n.starts_with("The logbook is the one of 2026-12-17. ")), "{:?}", s.work_note);
}

#[test]
fn looking_back_changes_nothing_of_today() {
    let f = Folder::new("today");
    let (before, now) = two_days(&f);
    let d = checked(&now, examples::LIMITS);
    let page = |d: &Day| quarter_report::page::page(&day_out::report(d, ""));
    let was = (day_out::headline(&d), day_out::line(&d), page(&d));
    let _ = earlier::since(&d, &[back(&before, examples::LIMITS)], 0);
    assert!(was == (day_out::headline(&d), day_out::line(&d), page(&d)));
}

#[test]
fn a_flight_that_fails_the_limits_of_today_or_was_not_checked_on_them_is_not_good() {
    let f = Folder::new("strict");
    let (before, now) = two_days(&f);
    // Flight 2 reached 18.5 m and flight 1 18 m.
    let text = "Altitude max <= 18.2 m";
    let s = earlier::since(&checked(&now, text), &[back(&before, text)], 0);
    assert_eq!(s.good_flight.as_deref(), Some("2026-12-17/example-flight-1.ulg"));
    let text = "Altitude max <= 10 m";
    let s = earlier::since(&checked(&now, text), &[back(&before, text)], 0);
    assert!(s.good.is_none() && s.from.is_none(), "{s:#?}");
    for n in ["2026-12-17/example-flight-1.ulg: failed", "2026-12-17/example-flight-2.ulg: failed"] {
        assert!(s.not_compared.iter().any(|l| l.starts_with(n)), "{n}: {:#?}", s.not_compared);
    }
    // A signal that no log of that day has: the limit was not checked there, so none of them passed everything.
    let text = "Altitude max <= 20 m\nXX.Far <= 3 m";
    let b = back(&before, text);
    assert_eq!(b.day.verdicts.iter().filter(|v| v.limit == 1).count(), 2, "one for each flight");
    let s = earlier::since(&checked(&now, text), &[b], 0);
    assert!(s.good.is_none() && s.not_compared.iter().any(|l| l.contains("Not checked")), "{s:#?}");
}

#[test]
fn a_flight_of_another_aircraft_is_not_used() {
    let f = Folder::new("aircraft");
    let (before, now) = two_days(&f);
    let mut b = back(&before, examples::LIMITS);
    b.day.files.iter_mut().for_each(|f| f.aircraft = Some("somebody else's".into()));
    let s = earlier::since(&checked(&now, examples::LIMITS), &[b], 0);
    assert!(s.good.is_none() && s.not_compared.iter().any(|l| l == "2 flights of another aircraft were not used."), "{:#?}", s.not_compared);
}

#[test]
fn stop_leaves_nothing_and_the_progress_is_told() {
    let f = Folder::new("stop");
    let (before, _) = two_days(&f);
    let l = limits(examples::LIMITS).unwrap();
    let seen = Cell::new(vec![]);
    let each = |n: usize, of: usize| { let mut v = seen.take(); v.push((n, of)); seen.set(v) };
    assert!(earlier::read(&before, "x", &l.0, l.1, &each, &|| false).unwrap().is_some());
    assert_eq!(seen.take(), [(0, 2), (1, 2)]);
    let asked = Cell::new(0);
    let stop = || { asked.set(asked.get() + 1); asked.get() > 1 };
    assert_eq!(earlier::read(&before, "x", &l.0, l.1, &|_, _| {}, &stop).unwrap(), None);
    assert!(earlier::read(&f.0.join("nowhere"), "x", &l.0, l.1, &|_, _| {}, &|| false).is_err());
}

/// The nearest day first, a later one never, and no folder that has nothing to do with flying.
#[test]
fn earlier_folders_are_in_the_order_of_their_days() {
    let f = Folder::new("order");
    for (name, file) in [("day-9", "limits.txt"), ("day-22", "limits.txt"), ("day-23", "a.ulg"), ("day-24", "a.ulg"), ("day-25", "limits.txt"), ("photos", "a.jpg"), (".hidden", "limits.txt")] {
        std::fs::create_dir_all(f.0.join(name)).unwrap();
        std::fs::write(f.0.join(name).join(file), "Altitude max <= 20 m\n").unwrap();
    }
    let names = |p: Vec<Place>| p.into_iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(look(&f.0.join("day-24"))), ["day-23", "day-22", "day-9"]);
    // A folder that was opened lately and lies elsewhere comes after those beside this one, with the folder around it.
    let other = Folder::new("order-elsewhere");
    let far = other.0.join("day-21");
    std::fs::create_dir_all(&far).unwrap();
    std::fs::write(far.join(LIMITS), "Altitude max <= 20 m\n").unwrap();
    let all = names(earlier::places(&f.0.join("day-24"), &[far.clone(), f.0.join("day-22"), f.0.join("gone")], Path::new("/nowhere")));
    assert_eq!(all[..3], ["day-23", "day-22", "day-9"]);
    assert!(all.len() == 4 && all[3].ends_with("/day-21"), "{all:?}");
    // The examples of Pilot are no days of a person.
    assert_eq!(names(earlier::places(&f.0.join("day-24"), &[far], &other.0)).len(), 3);
}

#[test]
fn the_date_of_the_file_goes_before_the_date_of_its_folder() {
    let at = |name: &str| since::start_of(&pilot::day::File { name: name.into(), ..Default::default() });
    assert_eq!(at("day-20261223/2026-12-24_09-30-00.ulg"), since::name_start("2026-12-24_09-30-00.ulg"));
    // The folder has the date, and the number of the flight is no time.
    assert_eq!(at("2026-12-23/flight-06.ulg"), since::name_start("2026-12-23"));
    assert_eq!(at("2026-12-12/09_30_00.ulg"), since::name_start("2026-12-12_09-30-00"));
}

#[test]
fn an_earlier_folder_is_named_with_its_day() {
    let of = |name: &str, date: Option<i64>, changed: Option<i64>| Place { folder: PathBuf::new(), name: name.into(), date, changed, text: String::new(), limits: 3, logs: 0 }.whence();
    let day = pilot::vehicle::day(2026, 12, 24);
    assert_eq!(of("P1", None, day), "the folder P1 (last changed 2026-12-24)");
    assert_eq!(of("day-20261224", day, day.map(|d| d + 1)), "the folder day-20261224 (2026-12-24)");
    assert_eq!(of("2026-12-24", day, None), "the folder 2026-12-24");
    assert_eq!(of("P1", None, None), "the folder P1");
}

#[test]
fn where_the_limits_are_from_is_no_title() {
    let title = |t: &str| written(t).limits.title;
    assert_eq!(title("# From day-23/limits.txt\n# agreed with Ana\nRoll <= 3 deg"), "");
    assert_eq!(title("#\n# Day 24\nRoll <= 3 deg"), "Day 24");
    assert_eq!(title("# From the coast\nRoll <= 3 deg"), "From the coast");
}
