//! `pilot readiness REVIEW.txt` (rows 42 and 143): the pack for a review before a test or a launch: which subjects are covered, by
//! which document or result, whether those are as they were, and what is still open.

use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day, Line};
use serde_json::{json, Value};

pub const HELP: &str = "pilot readiness REVIEW.txt --today 2026-12-24 [--out PACK.txt] [--json]
  REVIEW.txt, one record a line; files are named from its folder:
  `Review: test readiness | project | 2026-12-28` (test readiness, design review, flight readiness or launch readiness)    `Subject: name` (one more that your program asks for)
  `Document: subject | what it is | file`    `Result: subject | what was checked | file.json` (the --json answer of a Pilot command, kept in a file)
  `Leave: subject | why it is not needed`    `Action: what | who | 2026-12-27 | open` (or done)    `Reviewer: NAME | role`    and last `End: N`
  Subjects. Test readiness: purpose, configuration, limits, hazards, roles, data, site, go or no-go. Design review: requirements, design, analysis, hazards, test plan, schedule. Flight readiness: configuration, changes, tests, mass, recovery, hazards. Launch readiness: configuration, checklists, weather, recovery, site, roles. The lists are Pilot's: compare them with those of your program.
  A Result passes only when its file says PASS; one that FAILS or is Not checked stays that. A Leave with no reason (-), an action done by nobody and a Reviewer without a name are Not checked. An action that is open on the day of the review, or late, FAILS. --out writes the pack: each subject with its files and their SHA-256, the open points first, and a line to sign for each reviewer; also when something is open, which it then says at its top. Never over a file that is there. The decision is that of the reviewers.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn subjects(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "test readiness" => &["purpose", "configuration", "limits", "hazards", "roles", "data", "site", "go or no-go"],
        "design review" => &["requirements", "design", "analysis", "hazards", "test plan", "schedule"],
        "flight readiness" => &["configuration", "changes", "tests", "mass", "recovery", "hazards"],
        "launch readiness" => &["configuration", "checklists", "weather", "recovery", "site", "roles"],
        _ => return None,
    })
}

/// What a kept answer of Pilot says: its result, and the first check that did not pass.
fn told(bytes: &[u8]) -> Result<(Res, String), String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| "it is not whole JSON, so it may be cut".to_string())?;
    let (Some(word), Some(checks)) = (v["result"].as_str(), v["checks"].as_array()) else { return Err("it is not the --json answer of a check of Pilot".into()) };
    let title = v["title"].as_str().unwrap_or("").to_string();
    let first = |r: &str| checks.iter().find(|c| c["result"] == r).map(|c| format!("{title}: {}: {}", c["name"].as_str().unwrap_or(""), c["detail"].as_str().unwrap_or("")));
    // The word at the top is not believed when a check below it says different.
    if let Some(t) = first("FAIL") {
        return Ok((Res::Fail, t));
    }
    if let Some(t) = first("Not checked") {
        return Ok((Res::Not, t));
    }
    if word == "PASS" && !checks.is_empty() && checks.iter().all(|c| c["result"] == "PASS") {
        Ok((Res::Pass, format!("{title}: {} check(s) PASS", checks.len())))
    } else {
        Ok((Res::Not, format!("{title}: its result cannot be determined")))
    }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--today", "--out"], &["--json"])?;
    let file = a.file("readiness needs a file")?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let lines = records::load(file, &["review", "subject", "document", "result", "leave", "action", "reviewer"])?;
    let bad = |n: usize, e: String| format!("{file}: line {n}: {e}");
    for l in &lines {
        let (n, shape) = match l.key.as_str() {
            "review" => (3, "Review: test readiness | project | 2026-12-28"),
            "subject" => (1, "Subject: name"),
            "document" => (3, "Document: subject | what it is | file"),
            "result" => (3, "Result: subject | what was checked | file.json"),
            "leave" => (2, "Leave: subject | why"),
            "action" => (4, "Action: what | who | 2026-12-27 | open"),
            _ => (2, "Reviewer: NAME | role"),
        };
        l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
    }
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let heads = of("review");
    let [head] = heads.as_slice() else { return Err(format!("{file}: write one Review line")) };
    let kind = head.f[0].to_lowercase();
    let mut all: Vec<String> = subjects(&kind).ok_or_else(|| bad(head.n, format!("\"{}\" is not test readiness, design review, flight readiness or launch readiness", head.f[0])))?.iter().map(|s| s.to_string()).collect();
    let on = day(&head.f[2], head.n).map_err(|e| format!("{file}: {e}"))?;
    for l in of("subject") {
        let s = l.f[0].to_lowercase();
        if all.contains(&s) {
            return Err(bad(l.n, format!("{s} is in the list already")));
        }
        all.push(s);
    }
    for l in lines.iter().filter(|l| ["document", "result", "leave"].contains(&l.key.as_str())) {
        if !all.contains(&l.f[0].to_lowercase()) {
            return Err(bad(l.n, format!("{} is not a subject of this review: {}. Add a Subject line", l.f[0], all.join(", "))));
        }
    }
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    let mut checks = vec![];
    let mut pack = String::new();
    for s in &all {
        let mine: Vec<&Line> = lines.iter().filter(|l| ["document", "result", "leave"].contains(&l.key.as_str()) && l.f[0].eq_ignore_ascii_case(s)).collect();
        pack += &format!("\n{}\n", s.to_uppercase());
        if mine.is_empty() {
            checks.push(Check::new(s, Res::Not, "nothing covers it. Enter a Document, Result or Leave line"));
            pack += "  Nothing covers it\n";
            continue;
        }
        if mine.len() > 1 && mine.iter().any(|l| l.key == "leave") {
            return Err(bad(mine[0].n, format!("{s} is both covered and left")));
        }
        for l in mine {
            if l.key == "leave" && !records::said(&l.f[1]) {
                checks.push(Check::new(s, Res::Not, "left, and the Leave line does not say why it is not needed"));
                pack += "  Left, and no reason is given\n";
                continue;
            }
            if l.key == "leave" {
                checks.push(Check::new(s, Res::Pass, format!("not needed: {}", l.f[1])));
                pack += &format!("  Not needed: {}\n", l.f[1]);
                continue;
            }
            let name = format!("{s}: {}", l.f[1]);
            let (res, text, sum) = match quarter_report::read_file(quarter_engine::reach::beside(dir, &l.f[2]), crate::LARGEST_FILE) {
                Err(e) => (Res::Fail, format!("{} could not be read: {e}", l.f[2]), None),
                Ok(b) if b.is_empty() => (Res::Fail, format!("{} is empty", l.f[2]), None),
                Ok(b) => {
                    let sum = Some(quarter_report::sha256(&b));
                    if l.key == "document" {
                        (Res::Pass, format!("{}, {} bytes. What it says was not checked", l.f[2], b.len()), sum)
                    } else {
                        match told(&b) {
                            Ok((r, t)) => (r, t, sum),
                            Err(e) => (Res::Not, format!("{}: {e}", l.f[2]), sum),
                        }
                    }
                }
            };
            pack += &format!("  [{}] {}: {}\n      {text}\n", res.word(), l.f[1], l.f[2]);
            if let Some(x) = sum {
                pack += &format!("      SHA-256 {x}\n");
            }
            checks.push(Check::new(&name, res, text));
        }
    }
    for l in of("action") {
        let due = day(&l.f[2], l.n).map_err(|e| format!("{file}: {e}"))?;
        let name = format!("Action: {}", l.f[0]);
        checks.push(match l.f[3].to_lowercase().as_str() {
            "done" if !records::named(&l.f[1]) => Check::new(&name, Res::Not, "done, and it names no person who did it"),
            "done" => Check::new(&name, Res::Pass, format!("{}, done", l.f[1])),
            "open" if due < today || due > on || today >= on => Check::new(&name, Res::Fail, format!("{}, due on {due}: it is late, or not done before the review on {on}", l.f[1])),
            "open" => Check::new(&name, Res::Not, format!("{}, due on {due}", l.f[1])),
            _ => return Err(bad(l.n, "an action is open or done".into())),
        });
    }
    if of("reviewer").is_empty() {
        checks.push(Check::new("Reviewers", Res::Not, "not given. Enter a Reviewer line for each"));
    }
    if of("reviewer").iter().any(|l| !records::named(&l.f[0])) {
        checks.push(Check::new("Reviewers", Res::Not, "a Reviewer line names no person"));
    }
    if today > on {
        checks.push(Check::new("Day of the review", Res::Not, format!("the review was on {on}: this is not the pack that it had")));
    }
    let code = calc::exit_code(&checks);
    let mut notes = vec![format!("{} of {}, {on}", head.f[0], head.f[1])];
    if let Some(out) = a.one("--out")? {
        let open: Vec<String> = checks.iter().filter(|c| c.res != Res::Pass).map(|c| format!("  {:<12} {}: {}\n", c.res.word(), c.name, c.text)).collect();
        let mut s = format!("{}: {}\nReview on {on}. Pack made on {today}\n\n", head.f[0].to_uppercase(), head.f[1]);
        s += &if open.is_empty() { "Nothing is open: every subject is covered or left, and every result says PASS.\n".to_string() } else { format!("NOT READY. STILL OPEN:\n{}", open.concat()) };
        // What nobody covers stands at the top too, for the reviewers to accept or not.
        of("leave").iter().for_each(|l| s += &format!("LEFT AS NOT NEEDED: {}, {}\n", l.f[0], l.f[1]));
        s += &pack;
        s += "\nACTIONS\n";
        of("action").iter().for_each(|l| s += &format!("  {}: {}, due {}, {}\n", l.f[0], l.f[1], l.f[2], l.f[3]));
        s += "\nDECISION   [ ] go on   [ ] go on after the actions   [ ] do not go on\n";
        of("reviewer").iter().for_each(|l| s += &format!("  {}, {}: signature ____________________  date ________\n", l.f[0], l.f[1]));
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Review pack", &notes, &checks, json!({"ready": code == 0}), a.has("--json")))
}
