//! `pilot briefing BRIEFING.txt` (row 47): the briefing of everyone taking part, on conditions, contingencies, roles and hazards.

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot briefing BRIEFING.txt [--sheet OUT.txt] [--json]
  BRIEFING.txt: `Briefing: 2026-12-22 | who gives it`, `Part: NAME` for everyone taking part, `Conditions: ...`, `Contingency: ...`, `Hazard: ...`, `Role: ROLE | NAME`, then `Heard: NAME` for each person who was briefed, and last `End: N`. PASS when all four subjects are written, every role is held by someone taking part, and everyone taking part has heard it. A subject with only - or TBD, and a - for a name, are Not checked. --sheet writes the briefing to read out (never over a file that is there).
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--sheet"], &["--json"])?;
    let file = a.file("briefing needs a file")?.to_string();
    let lines = records::load(&file, &["briefing", "part", "conditions", "contingency", "hazard", "role", "heard"])?;
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let head = of("briefing");
    let [head] = head.as_slice() else { return Err("write one line: Briefing: 2026-12-22 | who gives it".into()) };
    head.want(2, "Briefing: 2026-12-22 | who gives it")?;
    let date = day(&head.f[0], head.n)?;
    for l in &lines {
        let n = if l.key == "role" || l.key == "briefing" { 2 } else { 1 };
        l.want(n, if n == 2 { "Role: ROLE | NAME" } else { "Key: text" })?;
    }
    let part: Vec<&str> = of("part").into_iter().map(|l| l.f[0].as_str()).collect();
    let heard: Vec<&str> = of("heard").into_iter().map(|l| l.f[0].as_str()).collect();
    if let Some(x) = heard.iter().find(|h| !part.contains(h)) {
        return Err(format!("{x} heard the briefing but has no Part line"));
    }
    let mut checks = vec![];
    for (key, word) in [("conditions", "Conditions"), ("contingency", "Contingencies"), ("role", "Roles"), ("hazard", "Hazards")] {
        let n = of(key).len();
        let empty = of(key).iter().filter(|l| l.f.iter().any(|f| !records::said(f))).count();
        checks.push(if n == 0 {
            Check::new(word, Res::Fail, "nothing is written")
        } else if empty > 0 {
            Check::new(word, Res::Not, format!("{empty} of {n} line(s) say nothing yet, such as - or TBD"))
        } else {
            Check::new(word, Res::Pass, format!("{n} line(s)"))
        });
    }
    if !records::named(&head.f[1]) {
        checks.push(Check::new("Given by", Res::Not, "the Briefing line names no person"));
    }
    for r in of("role") {
        if !part.contains(&r.f[1].as_str()) {
            checks.push(Check::new(&format!("Role {}", r.f[0]), Res::Fail, format!("{} has no Part line", r.f[1])));
        }
    }
    if part.is_empty() {
        checks.push(Check::new("Everyone briefed", Res::Not, "no one is named as taking part"));
    } else if let Some(p) = part.iter().find(|p| !records::named(p)) {
        checks.push(Check::new("Everyone briefed", Res::Not, format!("the Part line \"{p}\" names no person")));
    } else {
        let not: Vec<&str> = part.iter().filter(|p| !heard.contains(p)).copied().collect();
        let text = if not.is_empty() { format!("all {} have heard it", part.len()) } else { format!("not briefed: {}", not.join(", ")) };
        checks.push(Check::new("Everyone briefed", if not.is_empty() { Res::Pass } else { Res::Fail }, text));
    }
    if let Some(out) = a.one("--sheet")? {
        let mut s = format!("Briefing of {date}, given by {}\n", head.f[1]);
        for (key, word) in [("conditions", "Conditions"), ("contingency", "Contingencies"), ("hazard", "Hazards")] {
            s += &format!("\n{word}\n");
            for l in of(key) {
                s += &format!("  {}\n", l.f[0]);
            }
        }
        s += "\nRoles\n";
        for l in of("role") {
            s += &format!("  {}: {}\n", l.f[0], l.f[1]);
        }
        s += "\nI have been briefed (sign)\n";
        for p in &part {
            s += &format!("  {p}  ____________________\n");
        }
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    }
    Ok(calc::show("Briefing", &[format!("{date}, given by {}", head.f[1])], &checks, json!({"date": date.to_string()}), a.has("--json")))
}
