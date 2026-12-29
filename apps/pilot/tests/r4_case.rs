//! Rows 138 and 141, a reported problem from its evidence to the report. The case is MADE BY THIS TEST. The SHA-256 of "abc" is the
//! first example of FIPS 180-2, ba7816bf...

mod round9_common;
use round9_common::*;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn case() -> String {
    format!("Case: A-12 | yaw drift in hover | Example Survey Ltd | their pilot | 2026-12-10
Aircraft: hex 2 | SN 0042 | 4.5.1
Report: it turned slowly to the left while hovering
Evidence: E1 | logs/flight.bin | {ABC} | motor 3 at its limit from 34 s
Event: 2026-12-09T14:05Z | the pilot landed by hand
Event: 2026-12-09T14:03Z | the yaw began to drift
Effect: medium | no damage; with a payload it could lose control in yaw
Cause: worn bearing of motor 3 | confirmed | E1 | its output is 20 % above the others
Cause: compass interference | ruled out | E1 | the field does not follow the throttle
Action: replace motor 3 | Ben | 2026-12-20 | done 2026-12-18
Action: add a bearing check to the inspection | Ana | 2026-12-23 | done 2026-12-22
Answer: the motor was replaced, and the check is new in the inspection
")
}

fn ask(d: &std::path::Path, text: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    put(d, &[("case/c.txt", &format!("{text}End: {}\n", text.lines().count()))]);
    once(d, &["case"], &[&["case/c.txt", "--today", "2026-12-24"], more].concat())
}

#[test]
fn row_141_a_reported_problem_is_followed_from_evidence_to_closed_actions() {
    let d = folder();
    put(&d, &[("case/logs/flight.bin", "abc")]);
    let (code, words, j) = ask(&d, &case(), &[]);
    assert_eq!((code, j["closed"].as_bool()), (Some(0), Some(true)), "{words}");
    let other = ABC.replace("ba78", "ba79");
    for (from, to, code, name) in [
        ("| confirmed | E1", "| open | E1", 5, "Cause found"),
        ("| confirmed | E1", "| confirmed | -", 5, "Cause: worn bearing of motor 3"),
        ("| ruled out | E1", "| open | -", 5, "Cause: compass interference"),
        ("done 2026-12-22", "open", 3, "Action: add a bearing check to the inspection"),
        ("2026-12-23 | done 2026-12-22", "2026-12-30 | open", 5, "Action: add a bearing check to the inspection"),
        (ABC, other.as_str(), 3, "Evidence E1"),
        ("logs/flight.bin", "logs/gone.bin", 3, "Evidence E1"),
    ] {
        let (is, words, j) = ask(&d, &case().replace(from, to), &[]);
        assert_eq!(is, Some(code), "{to}: {words}");
        assert_eq!(check(&j, name)["result"], if code == 3 { "FAIL" } else { "Not checked" }, "{words}");
    }
    for (from, to) in [("| confirmed | E1", "| sure | E1"), ("| ruled out | E1", "| ruled out | E9"), ("done 2026-12-22", "done 2026-12-29"), ("T14:05Z", " 14:05"), ("2026-12-09T14:05Z", "2026-12-29T14:05Z"), ("Effect: medium", "Effect: some"), (ABC, "abc")] {
        assert_eq!(ask(&d, &case().replace(from, to), &[]).0, Some(2), "{to}");
    }
}

#[test]
fn row_138_the_anomaly_report_is_written_and_an_unfinished_one_says_so() {
    let d = folder();
    put(&d, &[("case/logs/flight.bin", "abc")]);
    let (code, words, _) = ask(&d, &case(), &["--out", "r.txt"]);
    assert_eq!(code, Some(0), "{words}");
    let text = std::fs::read_to_string(d.join("r.txt")).unwrap();
    assert!(text.starts_with("Anomaly report A-12: yaw drift in hover\nFor: Example Survey Ltd\n"), "{text}");
    for part in ["hex 2, SN 0042, 4.5.1", "it turned slowly to the left", ABC, "worn bearing of motor 3: confirmed (E1). its output", "replace motor 3: Ben, due 2026-12-20, done 2026-12-18", "the motor was replaced", "Approved by: ____"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // The events are in the order of their time, whatever the order of the lines.
    assert!(text.find("2026-12-09 14:03Z  the yaw").unwrap() < text.find("2026-12-09 14:05Z  the pilot").unwrap());
    assert_eq!(ask(&d, &case(), &["--out", "r.txt"]).0, Some(2), "never over a file");
    // Not closed: only as an interim report, which names what is open.
    let open = case().replace("2026-12-23 | done 2026-12-22", "2026-12-30 | open");
    assert_eq!(ask(&d, &open, &["--out", "s.txt"]).0, Some(2));
    assert!(!d.join("s.txt").exists());
    assert_eq!(ask(&d, &open, &["--out", "s.txt", "--interim"]).0, Some(5));
    let text = std::fs::read_to_string(d.join("s.txt")).unwrap();
    assert!(text.starts_with("INTERIM REPORT. THE INVESTIGATION IS NOT COMPLETE.") && text.contains("Still open\n  Action: add a bearing check to the inspection: Ana, due on 2026-12-30"), "{text}");
    // Evidence that changed: no report at all.
    put(&d, &[("case/logs/flight.bin", "abd")]);
    assert_eq!(ask(&d, &case(), &["--out", "t.txt", "--interim"]).0, Some(2));
    assert!(!d.join("t.txt").exists());
}
