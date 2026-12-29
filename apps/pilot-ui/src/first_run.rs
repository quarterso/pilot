//! What a person who opens Pilot for the first time meets: the examples, the menus, and files that are not what they hoped.

use std::path::PathBuf;
use std::sync::Arc;

use pilot::flight::{Event, Flight};
use pilot::sample::SAMPLES;

use crate::state::{Open, Pilot, Side, report_offered};

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-first-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn started(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Pilot>, &mut gpui::VisualTestContext) {
    cx.update(|cx| quarter_kit::settings::init("Pilot", crate::PAGES, cx));
    cx.add_window_view(|window, cx| Pilot::new(None, window, cx))
}

/// An example is no file, so no file of limits can stand beside it. Each of the five tabs that need one offers a way on.
#[gpui::test]
fn an_example_flight_offers_a_way_on_where_a_file_of_limits_is_needed(cx: &mut gpui::TestAppContext) {
    let (s, cx) = started(cx);
    s.update(cx, |s, cx| s.open_sample(&SAMPLES[0], cx));
    cx.run_until_parked();
    let mut dead = vec![];
    for (side, name) in [(Side::Steps, "Step"), (Side::Vibes, "Shake"), (Side::Gps, "GPS"), (Side::Track, "Track"), (Side::Sensors, "Sensors")] {
        s.update(cx, |s, cx| {
            s.side = side;
            match side {
                Side::Steps => s.load_steps(cx),
                Side::Vibes => s.load_vibes(cx),
                Side::Gps => s.load_gps(cx),
                Side::Track => s.load_track(cx),
                _ => s.load_sensors(cx),
            }
            cx.notify();
        });
        cx.run_until_parked();
        if cx.debug_bounds("no-file-open").is_none() {
            dead.push(name);
        }
    }
    assert_eq!(dead, Vec::<&str>::new(), "tabs with no way on");
}

/// A menu holds only what does something on the page in front.
#[test]
fn a_command_is_in_the_menu_only_where_it_does_something() {
    let flight_only = ["file.compare", "file.settings", "view.next"];
    let offered = |home, open, day| flight_only.into_iter().filter(|id| report_offered(id, home, open, day)).collect::<Vec<_>>();
    assert_eq!(offered(false, true, false), flight_only, "a flight");
    assert_eq!(offered(true, false, false), Vec::<&str>::new(), "the start page");
    assert_eq!(offered(false, false, false), Vec::<&str>::new(), "a design, a checklist, a logbook");
    assert_eq!(offered(false, false, true), Vec::<&str>::new(), "the results of a folder");
    assert!(!report_offered("view.fit", true, false, false), "no curves on the start page");
    assert!(report_offered("view.fit", false, false, false), "a rocket has curves");
    for id in ["edit.undo", "edit.redo"] {
        assert!(!report_offered(id, true, false, false), "{id}: nothing to undo on the start page");
        assert!(!report_offered(id, false, true, false), "{id}: a flight is not changed");
        assert!(report_offered(id, false, false, false), "{id}: a design is");
    }
    assert!(report_offered("file.open", true, false, false) && report_offered("view.home", false, true, false), "the rest stays");
}

/// A file with names and no rows, or a log with nothing in it, is not shown as a flight with no warnings.
#[gpui::test]
fn a_file_with_nothing_in_it_is_not_shown_as_a_clean_flight(cx: &mut gpui::TestAppContext) {
    let (s, cx) = started(cx);
    let dir = folder("nothing");
    for (name, bytes) in [("heads.csv", b"time,alt_m,roll_deg\n".to_vec()), ("empty-log.ulg", pilot::ulog::write::header(1_000_000))] {
        let file = dir.join(name);
        std::fs::write(&file, bytes).unwrap();
        s.update(cx, |s, cx| s.read(file.clone(), cx));
        cx.run_until_parked();
        let (shown, notice) = s.read_with(cx, |s, _| (s.open.as_ref().map(|o| o.title.clone()), s.notice.as_ref().map(|n| n.0.clone()).unwrap_or_default()));
        assert_eq!(shown, None, "{name}: shown as a flight");
        assert!(notice.contains(name) && notice.contains("no measurements"), "{name}: {notice:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file of another kind that a pilot has beside the logs is named for what it is, not read as a broken table.
#[gpui::test]
fn a_file_of_another_kind_is_named_for_what_it_is(cx: &mut gpui::TestAppContext) {
    let (s, cx) = started(cx);
    let dir = folder("kinds");
    let mut wrong = vec![];
    for (name, text, word) in [
        ("quad.param", "SYSID_THISMAV,1\nBATT_LOW_VOLT,14\n", "parameters"),
        ("quad.params", "# Onboard parameters\n1\t1\tBAT1_N_CELLS\t4\t6\n", "parameters"),
        ("motor.eng", "D12 24 70 0-3-5-7 0.02 0.04 Estes\n0.1 10\n1.6 0\n", "motor"),
        ("survey.plan", "{\n \"fileType\": \"Plan\",\n \"version\": 1\n}\n", "mission"),
        ("route.waypoints", "QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t47.1\t8.2\t400\t1\n", "mission"),
        ("wing.dat", "NACA 2412\n1.0000 0.0013\n0.5000 0.0500\n0.0000 0.0000\n", "airfoil"),
    ] {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        s.update(cx, |s, cx| s.read(file.clone(), cx));
        cx.run_until_parked();
        let (shown, notice) = s.read_with(cx, |s, _| (s.open.is_some(), s.notice.as_ref().map(|n| n.0.clone()).unwrap_or_default()));
        if shown || !notice.contains(name) || !notice.contains(word) {
            wrong.push((name, notice));
        }
    }
    assert_eq!(wrong, Vec::<(&str, String)>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folder of a vehicle's logbook opens as its logbook when it is dropped on the window, as from Recent.
#[gpui::test]
fn a_dropped_logbook_folder_opens_as_the_logbook(cx: &mut gpui::TestAppContext) {
    let (s, cx) = started(cx);
    let dir = folder("dropped");
    std::fs::write(dir.join("vehicle.toml"), "name = \"Example quad\"\n").unwrap();
    s.update(cx, |s, cx| s.drop_in(&[dir.clone()], cx));
    cx.run_until_parked();
    assert!(s.read_with(cx, |s, _| s.book.is_some() && s.day.is_none()), "it opened as a folder of logs");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The list of events shows the first 2000. When there are more, it says so.
#[gpui::test]
fn a_list_of_events_that_is_cut_short_says_so(cx: &mut gpui::TestAppContext) {
    let (s, cx) = started(cx);
    let events = (0..2001).map(|i| Event { t: f64::from(i), level: 6, text: format!("message {i}") }).collect();
    let flight = Arc::new(Flight { events, ..Flight::default() });
    s.update(cx, |s, cx| {
        s.show(Open { title: "long.ulg".into(), path: None, sum: None, flight }, cx);
        s.side = Side::Events;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("events-cut").is_some(), "nothing says that some messages are not listed");
}
