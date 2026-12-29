//! `pilot flights FOLDER --since FLIGHT` and the report of a day: the words, the exit code and the JSON that a person gets, and
//! the page and the workbook, read back from the files.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-since-cli-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn example(name: &str) -> (PathBuf, PathBuf) {
    let place = dir(name);
    let day = pilot::examples::test_day(&place).unwrap();
    (place, day)
}

#[test]
fn the_command_line_says_the_sentence_the_differences_and_ends_as_the_day_does() {
    let (place, day) = example("words");
    let (code, out, err) = pilot(&["flights", s(&day), "--since", "example-flight-3.ulg"]);
    assert_eq!(code, Some(3), "a limit was crossed in the day: {err}");
    assert!(out.starts_with("example-flight-2.ulg passed all 8 limits, 2 days before. 3 settings and the firmware are different. The logbook has 1 entry from that time.\n"), "{out}");
    assert!(out.contains("2026-12-18  New propellers, all four"), "{out}");
    // Worked by hand: example flight 3 has the roll and pitch gains 8 (the others 6.5), the climb speed 4 m/s (3 m/s), and the
    // firmware 1.15.0 (1.14.3).
    for line in ["MC_ROLL_P  6.5  8", "MC_PITCH_P  6.5  8", "MPC_Z_VEL_MAX_UP  3  4", "PX4 1.14.3  PX4 1.15.0"] {
        assert!(out.contains(line), "{line}\n{out}");
    }
    assert!(out.contains("Altitude max") && out.contains("PASS") && out.contains("FAIL"), "{out}");
    assert!(out.ends_with("Pilot shows what is different. It does not say what caused the failure.\n"), "{out}");
    std::fs::remove_dir_all(&place).ok();
}

#[test]
fn the_json_has_the_same_content_and_the_exit_code_of_the_day() {
    let (place, day) = example("json");
    let (code, out, err) = pilot(&["flights", s(&day), "--since", "example-flight-3.ulg", "--json"]);
    assert_eq!(code, Some(3), "{err}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert_eq!(j["since"]["flight"], "example-flight-3.ulg");
    assert_eq!(j["since"]["good_flight"], "example-flight-2.ulg");
    assert_eq!(j["since"]["firmware"]["was"], "PX4 1.14.3");
    assert_eq!(j["since"]["firmware"]["now"], "PX4 1.15.0");
    let set = j["since"]["settings"].as_array().unwrap();
    assert_eq!(set.len(), 3);
    let roll = set.iter().find(|x| x["name"] == "MC_ROLL_P").unwrap();
    assert_eq!((roll["was"].as_f64(), roll["now"].as_f64()), (Some(6.5), Some(8.)));
    assert_eq!(j["exit_code"], 3);
    assert!(j["since"]["not_compared"].is_array() && j["since"]["limits"].as_array().unwrap().len() == 8);
    assert!(!out.contains("uuid") && !out.contains("example-aircraft-id"), "the id of the aircraft is not shown");
    std::fs::remove_dir_all(&place).ok();
}

#[test]
fn a_flight_that_passes_says_there_is_nothing_to_explain_and_the_day_exit_stays() {
    let (place, day) = example("good");
    let (code, out, _) = pilot(&["flights", s(&day), "--since", "example-flight-2.ulg"]);
    assert_eq!(code, Some(3), "the exit code is that of the day, not of the flight");
    assert!(out.contains("example-flight-2.ulg passed all 8 limits, so there is nothing to explain."), "{out}");
    let (_, out, _) = pilot(&["flights", s(&day), "--since", "example-flight-1.ulg"]);
    assert!(out.contains("No earlier good flight"), "{out}");
    std::fs::remove_dir_all(&place).ok();
}

#[test]
fn an_unknown_or_doubtful_flight_is_refused_with_exit_2() {
    let (place, day) = example("refused");
    let (code, out, err) = pilot(&["flights", s(&day), "--since", "nope.ulg"]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(err.contains("no flight") && out.is_empty(), "{err}");
    assert_eq!(pilot(&["flights", s(&day), "--since"]).0, Some(2), "a name is needed");
    // The same name in two folders is doubtful.
    let two = dir("doubtful");
    for k in ["a", "b"] {
        std::fs::create_dir(two.join(k)).unwrap();
        std::fs::write(two.join(k).join("x.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
    }
    std::fs::write(two.join("limits.txt"), "Altitude max <= 20 m\n").unwrap();
    let (code, _, err) = pilot(&["flights", s(&two), "--since", "x.ulg"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("more than one"), "{err}");
    let (code, out, _) = pilot(&["flights", s(&two), "--since", "a/x.ulg"]);
    assert_eq!(code, Some(0), "{out}");
    std::fs::remove_dir_all(&place).ok();
    std::fs::remove_dir_all(&two).ok();
}

#[test]
fn the_report_has_the_table_after_the_flights_that_crossed_and_the_workbook_has_every_setting() {
    let (place, day) = example("report");
    let page = place.join("report.html");
    let book = place.join("report.xlsx");
    let (code, _, err) = pilot(&["flights", s(&day), "--to", s(&page), "--to", s(&book)]);
    assert_eq!(code, Some(3), "{err}");
    let html = std::fs::read_to_string(&page).unwrap();
    let at = html.find("Since the last good flight: example-flight-3.ulg").unwrap_or_else(|| panic!("no section in the page"));
    assert!(html[at..].contains("example-flight-2.ulg passed all 8 limits, 2 days before."), "the sentence is in the page");
    assert!(html[at..].contains("MPC_Z_VEL_MAX_UP"), "a changed setting is in the page");
    assert!(html[at..].contains("It does not say what caused the failure."));
    assert!(!html.contains("Since the last good flight: example-flight-1.ulg") && !html.contains("Since the last good flight: example-flight-2.ulg"), "only flights that failed");
    // The workbook: unzipped, with the sheet of all settings.
    let mut z = zip::ZipArchive::new(std::fs::File::open(&book).unwrap()).unwrap();
    let mut all = String::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut t = String::new();
        if f.read_to_string(&mut t).is_ok() {
            all += &t;
        }
    }
    assert!(all.contains("MC_ROLL_P") && all.contains("MPC_Z_VEL_MAX_UP"), "the settings are in the workbook");
    std::fs::remove_dir_all(&place).ok();
}

#[test]
fn a_long_list_of_settings_is_cut_at_40_on_the_page_and_whole_in_the_workbook() {
    use pilot::day::{Answer, Day, File, Verdict, limits};
    let mut d = Day::default();
    d.limits = limits("Altitude max <= 20 m\n").unwrap().0;
    let mut files = vec![];
    for (name, day, shift) in [("g.ulg", 12u32, 0.), ("now.ulg", 14, 1.)] {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(9, 0, 0).unwrap().and_utc().timestamp() as f64;
        files.push(File { path: name.into(), name: name.into(), sha256: name.into(), software: "PX4 1.14.3".into(), hardware: "x".into(), utc: Some(start), aircraft: Some("a".into()), params: (0..60).map(|i| (format!("P_{i:02}"), f64::from(i) + shift)).collect(), ..File::default() });
    }
    d.files = files;
    for (i, a) in [Answer::Held, Answer::Crossed].into_iter().enumerate() {
        d.verdicts.push(Verdict { limit: 0, file: Some(i), channel: None, value: Some(10.), at: None, answer: a, crossings: vec![] });
    }
    let sin = pilot::since::since(&d, 1);
    assert_eq!(sin.settings.len(), 60);
    let report = pilot::day_out::signed(&d, "", &Default::default());
    let mut table_rows = 0;
    let mut sheet_rows = 0;
    let mut said = false;
    for p in &report.parts {
        match p {
            quarter_report::Part::Table(t) if t.title.starts_with("Settings that differ") => table_rows += t.rows.len(),
            quarter_report::Part::Sheet(t) if t.title.starts_with("Settings since") => sheet_rows += t.rows.len(),
            quarter_report::Part::Text(t) if t == "And 20 more in the workbook." => said = true,
            _ => {}
        }
    }
    assert_eq!((table_rows, sheet_rows, said), (40, 60, true), "{:#?}", report.parts.iter().map(|p| format!("{p:?}").chars().take(60).collect::<String>()).collect::<Vec<_>>());
}
