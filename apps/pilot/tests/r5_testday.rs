//! Row 135, the signed page of a test day, from the logs to the file. The two flights are tables made here: one climbs to 20 m,
//! the other to 101 m, against a limit of 100 m.

mod round9_common;
use round9_common::*;

fn heights(top: i32) -> String {
    (0..=10).fold("time,alt_m\n".to_string(), |a, t| a + &format!("{t},{}\n", top * t / 10))
}

#[test]
fn row_135_the_page_of_a_test_day_has_its_result_its_decision_box_and_who_signs() {
    let names = "Flown by: Ana Ruiz | 2026-12-20\nChecked by: Ben Lee\n";
    for (top, code, result) in [(90, 0, "All 2 checks PASS."), (110, 3, "1 FAILED: b")] {
        let d = folder();
        put(&d, &[("day/a.csv", &heights(20)), ("day/b.csv", &heights(top)), ("day/limits.txt", "over the whole log\nalt_m stays <= 100 m\n"), ("day/signoff.txt", names)]);
        let (is, words, _) = once(&d, &["flights"], &["day", "--to", "day.html", "--company", "Example Survey"]);
        assert_eq!(is, Some(code), "{words}");
        let page = std::fs::read_to_string(d.join("day.html")).unwrap();
        let sign = &page[page.find("<section class=\"sign\">").expect("the block to sign")..];
        // The result of the checks is written, and the decision is not: three empty boxes and lines for the reason.
        let line = &sign[sign.find("Result of the checks:").unwrap()..];
        let line = &line[..line.find("</p>").unwrap()];
        assert!(line.contains(result), "{result}: {line}");
        for x in ["<b>Decision</b>", "<i></i>Go<", "<i></i>No-go<", "<i></i>Go with conditions<", "Reason", "Signature"] {
            assert!(sign.contains(x), "{x}: {sign}");
        }
        // Names and days from the file beside the logs, and an empty line for who is not named.
        assert!(sign.contains("<td>Flown by</td><td>Ana Ruiz</td><td class=\"fill\"></td><td>2026-12-20</td>"), "{sign}");
        assert!(sign.contains("<td>Checked by</td><td>Ben Lee</td>") && sign.contains("<td>Approved by</td><td class=\"fill\"></td>"), "{sign}");
        // Each log is named with its SHA-256, so that a signed page belongs to these files.
        for (name, text) in [("a.csv", heights(20)), ("b.csv", heights(top))] {
            assert!(page.contains(name) && page.contains(&quarter_report::sha256(text.as_bytes())), "{name}");
        }
        // A page that was handed in is not written over.
        assert_eq!(once(&d, &["flights"], &["day", "--to", "day.html"]).0, Some(2));
        assert_eq!(std::fs::read_to_string(d.join("day.html")).unwrap(), page);
    }
}
