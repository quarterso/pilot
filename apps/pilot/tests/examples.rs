//! The start page says numbers about its examples. Each is compared here with what Pilot finds in that file.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, limits};
use pilot::{check, day_out, examples, flight::Flight, log::read_bytes, plane, rocket, sample};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn folder(name: &str) -> Folder {
    let f = Folder(std::env::temp_dir().join(format!("pilot-examples-{name}-{}", std::process::id())));
    std::fs::remove_dir_all(&f.0).ok();
    std::fs::create_dir_all(&f.0).unwrap();
    f
}

/// The numbers of a text in their order, each with the word that follows it.
fn said(text: &str) -> Vec<(f64, String)> {
    let w: Vec<&str> = text.split_whitespace().collect();
    w.iter().enumerate().filter_map(|(i, x)| Some((x.trim_end_matches(['.', ',']).parse().ok()?, w.get(i + 1).map(|n| n.trim_end_matches(['.', ',']).to_string()).unwrap_or_default()))).collect()
}

#[test]
fn every_number_on_a_tile_is_the_one_that_pilot_finds() {
    // The rocket: its mass on the pad with the motor that the tile names.
    let (_, m, _, trip, _) = rocket::flown(rocket::ork::FIRST.as_bytes()).unwrap();
    if rocket::motor::known().is_empty() {
        // A copy without motor files: no flight, so the tile has no number and promises none.
        assert!(said(examples::ROCKET.1).is_empty() && examples::ROCKET.1.contains("not calculated"), "{}", examples::ROCKET.1);
    } else {
        assert_eq!(said(examples::ROCKET.1), [((trip.liftoff * 1e3).round(), "g".into())]);
        assert!(examples::ROCKET.1.contains(&format!("a {} motor", m.name)), "{}", m.name);
    }
    // The plane: span and mass.
    let p = plane::doc::Plane::read(plane::doc::FIRST).unwrap();
    let s = plane::study::Study::new(&p, &mut plane::study::Foils::default()).unwrap();
    assert_eq!(said(examples::PLANE.1), [((s.span * 10.).round() / 10., "m".into()), ((s.weight.mass * 10.).round() / 10., "kg".into())]);
    // The two flights: how high, and what is found in them.
    for x in sample::SAMPLES {
        let f = Flight::new(read_bytes(&sample::flight(6.5, 18., x.wrong), None).unwrap());
        let titles: Vec<&str> = f.looks.iter().map(|l| l.title.as_str()).collect();
        if x.wrong {
            assert_eq!(said(x.about), [(3., "at".into())]);
            assert!(titles.iter().any(|t| t.starts_with("Motor 3 at its limit")) && titles.iter().any(|t| t.starts_with("Battery low")) && titles.iter().any(|t| t.starts_with("Failsafe")) && f.modes.iter().any(|m| m.name == "Return"), "{titles:?}");
        } else {
            let high = f.facts.iter().find(|f| f.name == "Max altitude").unwrap();
            assert_eq!(said(x.about), [(high.value.trim_end_matches(" m").parse::<f64>().unwrap(), "m".into())]);
            assert!(titles.is_empty() && x.about.contains("No warnings"), "{titles:?}");
        }
        // The log says itself that it is no real flight.
        assert!(f.events.iter().any(|e| e.text.contains("Not a real flight")) && f.facts.iter().any(|f| f.name == "Hardware" && f.value.contains("example data")));
    }
    // The checklists have the things that their tile names.
    for ((_, text), (title, about)) in check::LISTS.iter().zip(check::ABOUT) {
        let words: Vec<&str> = match *title {
            "Preflight checklist: multirotor" => vec!["battery", "propellers", "failsafe", "wind speed <="],
            "Preflight checklist: aircraft" => vec!["center of gravity", "correct direction", "battery", "failsafe"],
            "Prelaunch checklist: small rocket" => vec!["motor", "stability", "parachute", "wind speed <="],
            _ => vec!["the one question", "limits of this flight", "may say stop"],
        };
        assert!(words.iter().all(|w| text.to_lowercase().contains(w)), "{title}: {about}");
    }
}

#[test]
fn the_test_day_is_what_its_tile_says() {
    let f = folder("day");
    let place = examples::test_day(&f.0).unwrap();
    let d: Day = day(&place, limits(&std::fs::read_to_string(place.join("limits.txt")).unwrap()).unwrap()).unwrap();
    let at = |a: fn(&Answer) -> bool| d.verdicts.iter().filter(|v| a(&v.answer)).count();
    assert_eq!((d.files.len(), d.verdicts.len(), at(|a| *a == Answer::Crossed), at(|a| matches!(a, Answer::NotChecked(_))), d.exit()), (3, 24, 1, 0, 3), "{}", day_out::words(&d));
    let v = d.verdicts.iter().find(|v| v.answer == Answer::Crossed).unwrap();
    assert_eq!((v.file, v.limit), (Some(2), 0));
    assert_eq!(said(examples::DAY.1), [(v.value.unwrap().round(), "m".into()), (d.limits.all[0].most.unwrap(), "m".into())]);
    assert_eq!(day_out::headline(&d), "1 of 24 checks failed. Failed: example-flight-3.ulg Altitude max: 24.0 m, limit ≤ 20 m".replace("24.0", "24"));
    // It says what it is on every page that comes out of it, and it is small.
    assert!(quarter_report::page::page(&day_out::report(&d, "")).contains("example data, not real flights"));
    let size: u64 = std::fs::read_dir(&place).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    assert!(size < 6_000_000, "{size}");
    // The page to sign: the result in the shared words, the hash of every log, the version, a name that is kept and two lines
    // to fill, and a decision that nobody has made.
    let names = pilot::signoff::read(&std::fs::read_to_string(place.join(pilot::signoff::FILE)).unwrap());
    assert_eq!((names[0].0.as_str(), names[1].0.as_str(), names[2].0.as_str()), ("Sam Example (made up)", "", ""));
    assert!(d.others.is_empty(), "{:?}", d.others);
    let html = quarter_report::page::page(&day_out::signed(&d, "", &names));
    assert!(html.contains("1 FAILED: example-flight-3.ulg Altitude max.") && html.contains("23 PASS."), "{html}");
    assert!(html.contains("Flown by") && html.contains("Sam Example (made up)") && html.contains("Approved by") && html.contains("Go with conditions"));
    assert!(d.files.iter().all(|f| f.sha256.len() == 64 && html.contains(&f.sha256)));
    assert!(html.contains(&format!("Generated by Pilot {}", env!("CARGO_PKG_VERSION"))));
    assert!(!html.contains("checked=") && html.matches("<span class=\"tick\"><i></i>").count() == 3);
    // A second one gets its own folder: nothing of the first is written over.
    std::fs::write(place.join("limits.txt"), "mine").unwrap();
    assert_ne!(examples::test_day(&f.0).unwrap(), place);
    assert_eq!(std::fs::read_to_string(place.join("limits.txt")).unwrap(), "mine");
    assert!(examples::test_day(&f.0.join("nowhere")).is_err());
}

/// One press opens the example: a second press opens the same copy, and limits that a person changed are never lost.
#[test]
fn one_press_opens_the_same_copy_until_its_limits_are_changed() {
    let f = folder("again");
    let place = f.0.join("not").join("there yet");
    let first = examples::test_day_again(&place).unwrap();
    assert_eq!(examples::test_day_again(&place).unwrap(), first);
    std::fs::write(first.join("limits.txt"), "mine").unwrap();
    let second = examples::test_day_again(&place).unwrap();
    assert_ne!(second, first);
    assert_eq!(std::fs::read_to_string(first.join("limits.txt")).unwrap(), "mine");
    // A copy without one of its logs is not the example any more.
    std::fs::remove_file(second.join("example-flight-2.ulg")).unwrap();
    assert!(![first, second].contains(&examples::test_day_again(&place).unwrap()));
}

/// The same log under two names is one flight in the logbook, with its hours once.
#[test]
fn a_copy_counts_once_in_the_logbook() {
    let f = folder("book");
    let log = sample::flight(6.5, 18., true);
    std::fs::write(f.0.join("2026-01-01.ulg"), &log).unwrap();
    std::fs::write(f.0.join("2026-01-02.ulg"), &log).unwrap();
    std::fs::write(f.0.join("2026-01-03.ulg"), sample::flight(6.5, 18.5, true)).unwrap();
    let all = pilot::vehicle::flights(&f.0, |_, _| {});
    let one = all.iter().filter_map(|f| f.air).fold(0., f64::max);
    assert_eq!((all.len(), all.iter().filter(|f| f.wrong.is_none()).count()), (3, 2));
    assert!((all.iter().filter_map(|f| f.air).sum::<f64>() - 2. * one).abs() < 1e-6);
    assert!(all.iter().any(|f| f.wrong.as_deref().is_some_and(|w| w.starts_with("copy of 2026-01-0"))), "{all:?}");
}
