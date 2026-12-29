//! Rows 31 and 55, a test card, and the debrief that changes the next one. Both files are MADE BY THIS TEST.

mod round9_common;
use round9_common::*;

const CARD: &str = "Card: C1 | hover in wind | 2026-12-24 | hex 2
Purpose: does it hold its place in 6 m/s of wind
Expect: less than 1 m of drift
Limit: altitude | <= 50 m | descend to 20 m
Limit: cell voltage | >= 3.5 V | land
Abort: it leans more than 30 degrees | STOP | release the sticks, then land
Role: pilot | Ana
Role: safety | Ben
Step: hover at 2 m for 30 s | sound and drift
Step: climb to 40 m | altitude
Step: hold for 2 min | place on the map
Record: GPS place | log
After: save the log
";

const SEEN: &str = "Flown: C1 | 2026-12-24 | Cleo
Result: not answered | the wind was 3 m/s only
Step: 1 | done | quiet
Step: 2 | done | overshoot by 12 m
Step: 3 | stopped | altitude limit
Reached: altitude | 52 m
Reached: cell voltage | 3600 mV
Lesson: climb slower above 30 m
Change limit: altitude | <= 40 m | stop the climb
Change step: 2 | climb to 30 m at 1 m/s | altitude
Add step: land by hand | voltage
Add abort: the wind is over 8 m/s | WIND | land
Next: C2 | hover in wind again | 2026-12-28 | the same question in 6 m/s | less than 1 m of drift
";

fn whole(text: &str) -> String {
    format!("{text}End: {}\n", text.lines().count())
}

#[test]
fn row_31_a_test_card_has_all_its_parts_and_is_written_for_the_field() {
    let d = folder();
    put(&d, &[("c.txt", whole(CARD).as_str())]);
    let (code, words, _) = once(&d, &["card"], &["c.txt", "--out", "page.txt"]);
    assert_eq!(code, Some(0), "{words}");
    let page = std::fs::read_to_string(d.join("page.txt")).unwrap();
    for part in ["TEST CARD C1: hover in wind", "Purpose: does it hold", "[ ] altitude <= 50 m: descend to 20 m    reached", "When it leans more than 30 degrees: call \"STOP\"", "pilot: Ana    signature", "3. [ ] hold for 2 min", "[ ] GPS place: log", "[ ] save the log", "Question answered:"] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert_eq!(once(&d, &["card"], &["c.txt", "--out", "page.txt"]).0, Some(2), "never over a file");
    // Each part left out is named, and no page is written.
    for (key, name) in [("Expect", "Expected result"), ("Limit", "Limits"), ("Abort", "Abort calls"), ("Role: safety", "Roles"), ("Step", "Steps"), ("Record", "Data to record"), ("After", "After the flight")] {
        let less: String = CARD.lines().filter(|l| !l.starts_with(key)).map(|l| format!("{l}\n")).collect();
        put(&d, &[("less.txt", whole(&less).as_str())]);
        let (code, words, j) = once(&d, &["card"], &["less.txt"]);
        assert_eq!(code, Some(3), "{key}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL");
        assert_eq!(once(&d, &["card"], &["less.txt", "--out", "no.txt"]).0, Some(2));
        assert!(!d.join("no.txt").exists());
    }
    // One person for both roles, a limit without a unit, no purpose, and a file that was cut.
    let ask = |text: &str| run(&["card"], &[("c.txt", text)], &["c.txt"]).0;
    assert_eq!(ask(&whole(&CARD.replace("Ben", "ana"))), Some(3));
    assert_eq!(ask(&whole(&CARD.replace("<= 50 m", "<= 50"))), Some(2));
    assert_eq!(ask(&whole(&CARD.replace("Purpose: does", "After: does"))), Some(2));
    assert_eq!(ask(CARD), Some(2));
}

#[test]
fn row_55_a_debrief_is_kept_and_changes_the_next_card() {
    let d = folder();
    put(&d, &[("c.txt", whole(CARD).as_str()), ("d.txt", whole(SEEN).as_str())]);
    let (code, words, j) = once(&d, &["debrief"], &["c.txt", "d.txt", "--out", "next.txt"]);
    assert_eq!(code, Some(0), "{words}");
    // 3600 mV is 0.1 V inside 3.5 V, and 52 m is 2 m beyond 50 m.
    close(&check(&j, "Limit cell voltage >= 3.5 V")["margin"], 0.1, 1e-9);
    close(&check(&j, "Limit altitude <= 50 m")["margin"], -2., 1e-9);
    let next = std::fs::read_to_string(d.join("next.txt")).unwrap();
    let want = "# Follows from card C1, flown on 2026-12-24. Debrief led by Cleo
Card: C2 | hover in wind again | 2026-12-28 | hex 2
Purpose: the same question in 6 m/s
Expect: less than 1 m of drift
Lesson: climb slower above 30 m
Limit: altitude | <= 40 m | stop the climb
Limit: cell voltage | >= 3.5 V | land
Abort: it leans more than 30 degrees | STOP | release the sticks, then land
Abort: the wind is over 8 m/s | WIND | land
Role: pilot | Ana
Role: safety | Ben
Step: hover at 2 m for 30 s | sound and drift
Step: climb to 30 m at 1 m/s | altitude
Step: hold for 2 min | place on the map
Step: land by hand | voltage
Record: GPS place | log
After: save the log
End: 16
";
    assert_eq!(next, want);
    // The next card is a whole card itself.
    assert_eq!(once(&d, &["card"], &["next.txt"]).0, Some(0));
}

#[test]
fn a_debrief_that_leaves_something_open_makes_no_card() {
    let d = folder();
    put(&d, &[("c.txt", whole(CARD).as_str())]);
    let ask = |text: String| {
        put(&d, &[("d.txt", whole(&text).as_str())]);
        let code = once(&d, &["debrief"], &["c.txt", "d.txt"]).0;
        assert_eq!(once(&d, &["debrief"], &["c.txt", "d.txt", "--out", "next.txt"]).0, Some(2));
        assert!(!d.join("next.txt").exists());
        code
    };
    let without = |start: &str| SEEN.lines().filter(|l| !l.starts_with(start)).map(|l| format!("{l}\n")).collect::<String>();
    // The limit was passed and nothing follows from it.
    assert_eq!(ask(without("Lesson")), Some(3));
    assert_eq!(ask(without("Change limit")), Some(3));
    // A wider limit is no answer to one that was passed, and a limit keeps its sign and unit.
    assert_eq!(ask(SEEN.replace("<= 40 m |", "<= 60 m |")), Some(3));
    for to in [">= 40 m |", "<= 40 V |"] {
        assert_eq!(ask(SEEN.replace("<= 40 m |", to)), Some(2), "{to}");
    }
    assert_eq!(ask(format!("{SEEN}Change limit: altitude | <= 45 m | stop\n")), Some(2));
    for open in ["Step: 3", "Reached: cell", "Result", "Next"] {
        assert_eq!(ask(without(open)), Some(5), "{open}");
    }
    for (from, to) in [("Flown: C1", "Flown: C7"), ("Step: 3", "Step: 4"), ("| 52 m", "| 52 V"), ("Next: C2", "Next: C1"), ("2026-12-28", "2026-12-20"), ("Reached: altitude", "Reached: speed")] {
        assert_eq!(ask(SEEN.replace(from, to)), Some(2), "{to}");
    }
}

/// A card with no step or no limit has nothing to hold the flight against, and its debrief said PASS.
#[test]
fn a_debrief_of_a_card_without_steps_or_limits_is_not_checked() {
    let less = |text: &str, keys: &[&str]| whole(&text.lines().filter(|l| !keys.iter().any(|k| l.starts_with(*k))).map(|l| format!("{l}\n")).collect::<String>());
    for (key, gone, name) in [("Limit", ["Reached", "Change limit"], "Limits"), ("Step", ["Step", "Change step"], "Steps")] {
        let (code, words, j) = run(&["debrief"], &[("c.txt", less(CARD, &[key]).as_str()), ("d.txt", less(SEEN, &gone).as_str())], &["c.txt", "d.txt"]);
        assert_eq!(code, Some(5), "{key}: {words}");
        assert_eq!(check(&j, name)["result"], "Not checked", "{words}");
    }
}
