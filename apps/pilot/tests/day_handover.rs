//! The one page that is handed over at the end of a flying day: the same result as the full report, what failed, what was not
//! checked, and what a person typed. It is short because rows are put together, and never because one is left out.

use std::path::{Path, PathBuf};

use pilot::day::{Day, day, limits};
use pilot::day_out::{self, Typed};
use pilot::{examples, notes, sample, signoff};
use quarter_report::Worst;
use quarter_report::page::page;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("pilot-handover-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn checked(folder: &Path, text: &str) -> Day {
    day(folder, limits(text).unwrap()).unwrap()
}

/// What a person typed in this folder, as the window reads it.
fn typed(folder: &Path, d: &Day) -> Typed {
    let text = std::fs::read_to_string(folder.join(signoff::FILE)).unwrap_or_default();
    Typed { names: signoff::read(&text), next: signoff::next_step(&text), notes: day_out::notes(d) }
}

#[test]
fn the_page_of_the_example_day_has_what_a_person_decides_on() {
    let f = Folder::new("example");
    let place = examples::test_day(&f.0).unwrap();
    notes::add(&place.join("example-flight-3.ulg"), 20., "gust from the left").unwrap();
    let d = checked(&place, examples::LIMITS);
    assert!(d.others.is_empty(), "the notes are no strange file: {:?}", d.others);
    let t = typed(&place, &d);
    let (r, whole) = (day_out::brief(&d, "My company", &t), day_out::signed(&d, "My company", &t.names));
    let html = page(&r);
    // The same result in the same words.
    assert_eq!((r.headline(), r.summary.clone(), r.worst(), r.exit_code()), (whole.headline(), whole.summary.clone(), whole.worst(), whole.exit_code()));
    assert_eq!(r.verdicts, whole.verdicts, "the page is never given a shorter list of checks");
    assert!(html.contains(&r.headline()) && html.contains("class=\"v bad\""));
    // The flight that failed, the value, its limit, and what is different since the last good one.
    for part in ["example-flight-3.ulg", "Altitude max 24 m, limit ≤ 20 m. Out of limits", "example-flight-2.ulg passed all 8 limits, 2 days before.", "Firmware: PX4 1.14.3, now PX4 1.15.0", "MC_ROLL_P: 6.5, now 8", "Note at 20.0 s: gust from the left", "(made-up note)"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(html.contains("2 flights passed every check, and Pilot found no problems in them: example-flight-1.ulg, example-flight-2.ulg."));
    assert!(html.contains("23 checks passed.") && html.contains("Nothing was left unchecked."));
    // The next step is marked as a person's. Nobody made the decision, and the names are those of the file.
    assert!(html.contains("fly flight 3 again (made up)<small>Typed by a person.</small>"));
    assert!(html.contains("Sam Example (made up)") && !html.contains("checked=") && html.matches("<span class=\"tick\"><i></i>").count() == 3);
    assert!(html.contains("Made from 3 logs. The full report has every check, and the SHA-256 of every log."));
    assert!(!d.files.iter().any(|f| html.contains(&f.sha256)) && html.len() < page(&whole).len());
}

/// Flights without the signal of a limit, a log that cannot be read, and one that no limit covers.
#[test]
fn what_was_not_checked_is_grouped_and_nothing_of_it_is_left_out() {
    let f = Folder::new("open");
    for n in 1..=4u8 {
        std::fs::write(f.0.join(format!("{n}.ulg")), sample::flight(6.5, 18. + f32::from(n) / 10., false)).unwrap();
    }
    std::fs::write(f.0.join("5.ulg"), "").unwrap();
    let d = checked(&f.0, "1.ulg: Altitude max <= 30 m\n2.ulg: Altitude max <= 30 m\n1.ulg: XX.Far <= 3 m\n2.ulg: XX.Far <= 3 m\n3.ulg: XX.Far <= 3 m");
    let r = day_out::brief(&d, "", &typed(&f.0, &d));
    let html = page(&r);
    assert_eq!(r.worst(), Worst::Open);
    assert!(!html.contains("passed every check"), "1.ulg and 2.ulg have a limit that was not checked");
    assert!(html.contains("class=\"v open\""));
    // Every line of the one list of what was not checked is on the page: its reason, and where.
    let open = r.not_checked();
    assert!(open.iter().any(|o| o.kind == "File not read" && o.what == "5.ulg") && open.len() >= 4, "{open:#?}");
    for o in &open {
        let place = o.what.split(' ').next().unwrap();
        assert!(html.contains(&o.why.replace('"', "&quot;")) && html.contains(place), "{o:?}: {html}");
    }
    assert!(html.contains("Not checked, because no limit covers them: 4.ulg."), "{html}");
    assert!(html.contains("Made from 4 logs, 1 more could not be read."));
}

/// One limit that several flights have no signal for is one row, with their number and each name.
#[test]
fn the_same_reason_on_many_flights_is_one_row() {
    let f = Folder::new("group");
    for n in 1..=6 {
        std::fs::write(f.0.join(format!("{n}.csv")), format!("time,alt_m\n0,0\n1,{n}\n2,3\n3,0\n")).unwrap();
    }
    std::fs::write(f.0.join("7.csv"), "time,alt_m,hum\n0,0,1\n1,2,1\n2,3,2\n3,0,1\n").unwrap();
    let d = checked(&f.0, "over the whole log\nalt_m stays <= 100 m\nhum stays <= 3 no unit");
    let r = day_out::brief(&d, "", &typed(&f.0, &d));
    let html = page(&r);
    let open: Vec<_> = r.not_checked().into_iter().filter(|o| o.why == "The log has no such signal.").collect();
    assert_eq!(open.len(), 6, "{open:#?}");
    assert!(html.contains("6 flights<small>1.csv, 2.csv, 3.csv, 4.csv, 5.csv, 6.csv</small>"), "{html}");
}

#[test]
fn a_good_day_is_green_and_a_day_with_a_problem_is_not() {
    let f = Folder::new("good");
    std::fs::write(f.0.join("1.ulg"), sample::flight(6.5, 18., false)).unwrap();
    let d = checked(&f.0, "Altitude max <= 30 m");
    let html = page(&day_out::brief(&d, "", &typed(&f.0, &d)));
    assert!(html.contains("class=\"v good\"") && !html.contains("No limits were set") && !html.contains("Failed flights"), "{html}");
    assert!(html.contains("1 flight passed every check, and Pilot found no problem in it: 1.ulg."));
    // Nobody typed a next step: a line to write on, and nothing that says a person did.
    assert!(html.contains("<h2>Next step</h2><div class=\"line\"></div>") && !html.contains("Typed by a person"));
    // The second flight passes the limit and had a failsafe.
    std::fs::write(f.0.join("2.ulg"), sample::flight(6.5, 18., true)).unwrap();
    let d = checked(&f.0, "Altitude max <= 30 m");
    let r = day_out::brief(&d, "", &typed(&f.0, &d));
    let html = page(&r);
    assert!(html.contains("class=\"v open\"") && !html.contains("class=\"v good\""));
    assert!(!r.also.is_empty() && r.also.iter().all(|p| p.starts_with("2.ulg: ") && html.contains(p.as_str())), "{:?}", r.also);
    assert!(html.contains("no problem in it: 1.ulg."), "2.ulg is not among those that passed without one");
}

/// Notes that cannot be read are said, also on a flight that passed.
#[test]
fn notes_that_cannot_be_read_are_said_on_the_page() {
    let f = Folder::new("notes");
    for (n, high) in [(1, 18.), (2, 24.)] {
        std::fs::write(f.0.join(format!("{n}.ulg")), sample::flight(6.5, high, false)).unwrap();
        std::fs::write(f.0.join(format!("{n}.ulg.notes.txt")), "no time here\n").unwrap();
    }
    let d = checked(&f.0, "Altitude max <= 20 m");
    let html = page(&day_out::brief(&d, "", &typed(&f.0, &d)));
    assert_eq!(html.matches("The notes of this flight could not be read").count(), 2, "{html}");
    assert!(html.contains("Notes on the other flights"));
    assert!(html.contains("2.ulg.notes.txt: line 1") && !html.contains(&f.0.display().to_string()), "the folder of this computer is not on the page: {html}");
    // A file of notes with no log beside it is still named as one that was not used.
    std::fs::write(f.0.join("9.ulg.notes.txt"), "1 s | lost\n").unwrap();
    assert_eq!(checked(&f.0, "Altitude max <= 20 m").others, ["9.ulg.notes.txt"]);
}

/// More than five settings: five on the page, and the number of the rest.
#[test]
fn a_long_list_of_settings_ends_with_the_number_of_the_rest() {
    let f = Folder::new("settings");
    let place = examples::test_day(&f.0).unwrap();
    let mut d = checked(&place, examples::LIMITS);
    let bad = d.files.iter().position(|f| f.name == "example-flight-3.ulg").unwrap();
    for (i, f) in d.files.iter_mut().enumerate() {
        for n in 0..9 {
            f.params.insert(format!("TEST_{n}"), if i == bad { 2. } else { 1. });
        }
    }
    let html = page(&day_out::brief(&d, "", &Typed::default()));
    assert!(html.contains("and 7 more in the full report"), "{html}");
}

/// Two logs without a time: the one that passed may have flown first. The page does not say only that there was no good flight.
#[test]
fn a_flight_left_out_because_the_order_is_not_known_is_said_on_the_page() {
    let f = Folder::new("order");
    for (n, high) in [("a", 18.), ("b", 24.)] {
        std::fs::write(f.0.join(format!("{n}.ulg")), sample::flight(6.5, high, false)).unwrap();
    }
    let d = checked(&f.0, "Altitude max <= 20 m");
    let html = page(&day_out::brief(&d, "", &Typed::default()));
    assert!(html.contains("No good flight was found before it in this folder.") && html.contains("Some flights were not used, because the logs do not say which flew first."), "{html}");
    let whole = page(&day_out::signed(&d, "", &Default::default()));
    assert!(whole.contains("a.ulg: not used, because the logs do not say which flew first."), "the full report names it");
}
