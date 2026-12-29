//! Row 137, technical reports and bulletins. The texts are made up. The number in them comes from a file of `pilot`'s own kind.
//! The SHA-256 of "abc" is the first example of FIPS 180-2, ba7816bf...; "TWFu" is "Man" in base 64 (RFC 4648).

mod round9_common;
use round9_common::*;

const REPORT: &str = "Kind: report
Number: TR-12
Title: Endurance of quad 2
Revision: A | 2026-12-20 | first issue
Revision: B | 2026-12-23 | wind corrected
Author: Ana Ruiz
Approved: Ben Lee | 2026-12-24
Source: e.json
Source: abc.bin

# Summary
The aircraft flies for {e.json: checks.0.value} min,
more than was asked for.

# Method
- three flights
- one battery <new>

# Results
Table: Flight times
| Flight | min |
| 1 | {e.json: checks.0.value} |
| 2 | 21.9 |

Figure: p.png | The battery

# Conclusion
It meets the requirement.
";
const BULLETIN: &str = "Kind: bulletin
Number: SB-3
Title: Motor screws
Revision: A | 2026-12-20 | first issue
Author: Ana Ruiz
Approved: Ben Lee | 2026-12-20
Applies to: quad 2, serial 0040 to 0052
Urgency: within 25 h

# Reason
Two screws came loose.

# Action
- Replace the four screws.

# Effect on weight and balance
None.
";

fn ask(d: &std::path::Path, text: &str, out: &str) -> (Option<i32>, String, serde_json::Value) {
    put(d, &[("t/r.txt", text), ("t/e.json", "{\"checks\": [{\"value\": 22.4}]}"), ("t/abc.bin", "abc")]);
    std::fs::write(d.join("t/p.png"), b"\x89PNG\r\n\x1a\nMan").unwrap();
    once(d, &["bulletin"], &["t/r.txt", "--out", out])
}

#[test]
fn row_137_a_report_and_a_bulletin_are_written_with_their_sources_and_revisions() {
    let d = folder();
    let (code, words, _) = ask(&d, REPORT, "r.html");
    assert_eq!(code, Some(0), "{words}");
    let page = std::fs::read_to_string(d.join("r.html")).unwrap();
    for x in ["<h1>Endurance of quad 2</h1>", "<p>The aircraft flies for 22.4 min, more than was asked for.</p>", "<li>one battery &lt;new&gt;</li>", "Table 1. Flight times", "<tr><td>1</td><td>22.4</td></tr>", "Figure 1. The battery", "<td>B of 2026-12-23</td>", "<td>Ben Lee, 2026-12-24</td>", "<td>wind corrected</td>", "<td>ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad</td>"] {
        assert!(page.contains(x), "{x}: {page}");
    }
    // The picture is in the page itself: 8 bytes of a PNG head and "Man" are 11 bytes, so the last group is padded.
    assert!(page.contains("src=\"data:image/png;base64,iVBORw0KGgpNYW4=\""), "{page}");
    assert!(!page.contains("DRAFT"));
    assert_eq!(ask(&d, REPORT, "r.html").0, Some(2), "never over a file");
    let (code, words, _) = ask(&d, REPORT, "r.md");
    assert_eq!(code, Some(0), "{words}");
    assert!(std::fs::read_to_string(d.join("r.md")).unwrap().contains("| Flight | min |\n| --- | --- |\n| 1 | 22.4 |\n"));
    let (code, words, _) = ask(&d, BULLETIN, "b.html");
    assert_eq!(code, Some(0), "{words}");
    let page = std::fs::read_to_string(d.join("b.html")).unwrap();
    assert!(page.contains("Service bulletin") && page.contains("<td>quad 2, serial 0040 to 0052</td>") && page.contains("<td>within 25 h</td>"), "{page}");
}

#[test]
fn a_document_that_is_not_complete_is_not_written_and_one_without_approval_is_a_draft() {
    let d = folder();
    for (text, name) in [(REPORT.replace("# Method", "# Way"), "Method"), (REPORT.replace("# Conclusion\nIt meets the requirement.\n", "# Conclusion\n"), "Conclusion"), (BULLETIN.replace("# Effect on weight and balance\nNone.\n", ""), "Effect on weight and balance")] {
        let (code, words, j) = ask(&d, &text, "no.html");
        assert_eq!(code, Some(3), "{name}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL");
        assert!(!d.join("no.html").exists());
    }
    // An approval of the revision before is no approval of this one.
    for (i, text) in [REPORT.replace("Approved: Ben Lee | 2026-12-24\n", ""), REPORT.replace("Ben Lee | 2026-12-24", "Ben Lee | 2026-12-21")].iter().enumerate() {
        let out = format!("d{i}.html");
        let (code, words, _) = ask(&d, text, &out);
        assert_eq!(code, Some(5), "{words}");
        assert!(std::fs::read_to_string(d.join(&out)).unwrap().contains("DRAFT, NOT APPROVED"));
    }
    for (from, to) in [("checks.0.value} min", "checks.7.value} min"), ("{e.json: checks.0.value} min", "{x.json: a} min"), ("Source: abc.bin", "Source: gone.bin"), ("| 2 | 21.9 |", "| 2 |"), ("Table: Flight times\n", ""), ("Figure: p.png", "Figure: abc.bin"), ("Kind: report", "Kind: note"), ("B | 2026-12-23", "B | 2026-12-19"), ("Number: TR-12\n", ""), ("Author: Ana Ruiz\n", "Author: Ana Ruiz\nUrgency: optional\n")] {
        assert!(REPORT.contains(from), "{from}");
        let (code, words, _) = ask(&d, &REPORT.replacen(from, to, 1), "no.html");
        assert_eq!(code, Some(2), "{to}: {words}");
        assert!(!d.join("no.html").exists());
    }
    assert_eq!(ask(&d, &BULLETIN.replace("within 25 h", "soon"), "no.html").0, Some(2));
}
