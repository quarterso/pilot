//! The 3D page of a flight that was opened from a folder: its times out of limits are marked, and nothing is called passed.
//! The flights are the made-up test day that Pilot writes.

use pilot::day::{day, limits};
use pilot::flight::Flight;
use pilot::replay::{html, marks_of};

#[test]
fn the_page_of_the_failed_example_flight_marks_where_it_was_out() {
    let place = std::env::temp_dir().join(format!("pilot-h13-replay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    let folder = pilot::examples::test_day(&place).unwrap();
    let d = day(&folder, limits(pilot::examples::LIMITS).unwrap()).unwrap();
    let i = d.files.iter().position(|f| f.name == "example-flight-3.ulg").unwrap();
    let (marks, notes) = marks_of(Some((&d, i)));
    assert!(marks.iter().any(|m| m.what.starts_with("Altitude max") && m.from < m.to), "{marks:?}");
    let f = Flight::new(pilot::log::read_bytes(&std::fs::read(&d.files[i].path).unwrap(), None).unwrap());
    let page = html(&f, "example-flight-3.ulg", &marks, &notes).unwrap();
    for x in ["Out of limits: Altitude max &lt;= 20 m", "class=\"over\"", "<button data-i=", "Example data, made up.", "<canvas id=\"c\""] {
        assert!(page.contains(x), "{x}");
    }
    assert!(!page.contains("PASS"), "the page judges nothing as passed");
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_flight_with_no_limits_is_not_called_within_them() {
    let (marks, notes) = marks_of(None);
    assert!(marks.is_empty() && notes[0].starts_with("No limits were checked"), "{notes:?}");
    let f = Flight::new(pilot::log::read_bytes(&pilot::sample::flight(6.5, 18., false), None).unwrap());
    let page = html(&f, "made up", &marks, &notes).unwrap();
    assert!(page.contains("No limits were checked") && !page.contains("class=\"over\"") && !page.contains("PASS"));
}
