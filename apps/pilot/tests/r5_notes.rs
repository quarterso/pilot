//! Row 25 on the command line: a note at a second of a log, beside the log. The window has its own test (pilot-ui, state.rs).

mod round9_common;
use round9_common::*;

#[test]
fn row_25_a_note_is_kept_beside_the_log() {
    let d = folder();
    let bytes = pilot::sample::flight(6.5, 18., false);
    std::fs::write(d.join("a.ulg"), &bytes).unwrap();
    for (at, text) in [("42.5 s", "gust from the left"), ("12.25 s", "pilot changed\nthe mode")] {
        assert_eq!(once(&d, &["note"], &["a.ulg", "--at", at, "--text", text]).0, Some(0));
    }
    let (code, words, j) = once(&d, &["note"], &["a.ulg"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["notes"], serde_json::json!([{"at_s": 12.25, "text": "pilot changed the mode"}, {"at_s": 42.5, "text": "gust from the left"}]));
    assert_eq!(std::fs::read_to_string(d.join("a.ulg.notes.txt")).unwrap(), "42.5 s | gust from the left\n12.25 s | pilot changed the mode\n");
    assert_eq!(std::fs::read(d.join("a.ulg")).unwrap(), bytes, "the log is as it was");
    // What a person wrote by hand stays, also without a line end; a file that cannot be read is not added to.
    put(&d, &[("a.ulg.notes.txt", "# Ana, 5 December\n3 s | takeoff")]);
    assert_eq!(once(&d, &["note"], &["a.ulg", "--at", "4 s", "--text", "up"]).0, Some(0));
    assert_eq!(std::fs::read_to_string(d.join("a.ulg.notes.txt")).unwrap(), "# Ana, 5 December\n3 s | takeoff\n4 s | up\n");
    put(&d, &[("a.ulg.notes.txt", "no note\n")]);
    assert_eq!(once(&d, &["note"], &["a.ulg", "--at", "4 s", "--text", "up"]).0, Some(2));
    assert_eq!(std::fs::read_to_string(d.join("a.ulg.notes.txt")).unwrap(), "no note\n");
    std::fs::remove_file(d.join("a.ulg.notes.txt")).unwrap();
    for bad in [&["a.ulg", "--at", "400 s", "--text", "x"][..], &["a.ulg", "--at", "4", "--text", "x"], &["a.ulg", "--at", "4 s"], &["a.ulg", "--at", "4 s", "--text", " "], &["b.ulg"]] {
        assert_eq!(once(&d, &["note"], bad).0, Some(2), "{bad:?}");
    }
    assert!(!d.join("a.ulg.notes.txt").exists());
    // A table counts from its first row, as in the window.
    put(&d, &[("t.csv", &(0..=20).fold("time,x\n".to_string(), |s, i| s + &format!("{}.5,{i}\n", 100 + i)))]);
    assert_eq!(once(&d, &["note"], &["t.csv", "--at", "20 s", "--text", "end"]).0, Some(0));
    assert_eq!(once(&d, &["note"], &["t.csv", "--at", "101 s", "--text", "end"]).0, Some(2));
}
