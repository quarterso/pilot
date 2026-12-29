//! `pilot case CASE.txt` (rows 138 and 141): a problem that a customer or an authority reported, from the evidence over the
//! causes to the actions, and the anomaly report that is sent.

use std::path::Path;

use chrono::NaiveDateTime;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot case CASE.txt --today 2026-12-24 [--out REPORT.txt [--interim]] [--json]
  CASE.txt, one record a line; files are named from its folder:
  `Case: A-12 | title | who it is for | who reported it | 2026-12-10`    `Aircraft: type | serial number | firmware`    `Report: what was reported, in the words of the reporter`
  `Evidence: E1 | flight.ulg | SHA-256 of the file | what it shows`    `Event: 2026-12-09T14:03Z | what happened`    `Effect: high|medium|low | what it did, and what it could do`
  `Cause: a possible cause | confirmed|ruled out|open | E1, E2 | why`    `Action: what | who | 2026-12-30 | open` (or done 2026-12-20)    `Answer: what the reporter is told`    and last `End: N`
  Evidence whose file is missing or has a different SHA-256 FAILS, and so does an action that is late. A case is closed when one cause is confirmed with evidence, none is open, and every action is done: PASS. What is still open is Not checked, and so are a line that says only - or TBD and an action done by nobody. --out writes the report to sign; for a case that is not closed add --interim, and the report says so at its top with what is open. Nothing is written when evidence fails, nor over a file that is there.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn moment(s: &str, n: usize) -> Result<NaiveDateTime, String> {
    s.strip_suffix('Z').and_then(|b| NaiveDateTime::parse_from_str(b, "%Y-%m-%dT%H:%M").ok()).ok_or_else(|| format!("line {n}: \"{s}\" should look like 2026-12-09T14:03Z"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--today", "--out"], &["--interim", "--json"])?;
    let file = a.file("case needs a file")?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let lines = records::load(file, &["case", "aircraft", "report", "evidence", "event", "effect", "cause", "action", "answer"])?;
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    for l in &lines {
        let (n, shape) = match l.key.as_str() {
            "case" => (5, "Case: A-12 | title | who it is for | who reported it | 2026-12-10"),
            "aircraft" => (3, "Aircraft: type | serial number | firmware"),
            "evidence" => (4, "Evidence: E1 | file | SHA-256 | what it shows"),
            "event" => (2, "Event: 2026-12-09T14:03Z | what happened"),
            "effect" => (2, "Effect: high | what it did"),
            "cause" => (4, "Cause: text | confirmed | E1 | why"),
            "action" => (4, "Action: what | who | 2026-12-30 | open"),
            _ => (1, "Report: text"),
        };
        l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
    }
    let bad = |e: String| format!("{file}: {e}");
    let heads = of("case");
    let [head] = heads.as_slice() else { return Err(bad("write one Case line".into())) };
    let opened = day(&head.f[4], head.n).map_err(bad)?;
    if opened > today {
        return Err(bad(format!("line {}: the case is dated after --today", head.n)));
    }
    let mut checks = vec![];
    for (key, name) in [("aircraft", "Aircraft"), ("report", "Report"), ("evidence", "Evidence"), ("event", "Events"), ("effect", "Effect"), ("cause", "Causes"), ("answer", "Answer")] {
        if of(key).is_empty() {
            checks.push(Check::new(name, Res::Not, "not given. Enter its line"));
        } else if !["evidence", "event", "cause"].contains(&key) && !of(key).iter().any(|l| records::said(l.f.last().map_or("", String::as_str)) || key == "aircraft" && l.f.iter().any(|f| records::said(f))) {
            checks.push(Check::new(name, Res::Not, "its line says nothing yet, such as - or TBD"));
        }
    }
    if let Some(l) = of("effect").iter().find(|l| !["high", "medium", "low"].iter().any(|w| l.f[0].eq_ignore_ascii_case(w))) {
        return Err(bad(format!("line {}: an effect is high, medium or low", l.n)));
    }
    let evidence = of("evidence");
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    let mut spoiled = false;
    for (i, l) in evidence.iter().enumerate() {
        if evidence[..i].iter().any(|m| m.f[0] == l.f[0]) {
            return Err(bad(format!("line {}: {} is written twice", l.n, l.f[0])));
        }
        let name = format!("Evidence {}", l.f[0]);
        let want = l.f[2].to_lowercase();
        if want.len() != 64 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad(format!("line {}: the SHA-256 of a file has 64 digits (shasum -a 256 FILE)", l.n)));
        }
        let check = match quarter_report::sha256_file(&quarter_engine::reach::beside(dir, &l.f[1])) {
            Ok(is) if is.eq_ignore_ascii_case(&want) => Check::new(&name, Res::Pass, format!("{} is unchanged: {}", l.f[1], l.f[3])),
            Ok(is) => Check::new(&name, Res::Fail, format!("{} is a different file now: its SHA-256 is {is}", l.f[1])),
            Err(e) => Check::new(&name, Res::Fail, format!("{} could not be read: {e}", l.f[1])),
        };
        spoiled |= check.res == Res::Fail;
        checks.push(check);
    }
    let mut events = vec![];
    for l in of("event") {
        let at = moment(&l.f[0], l.n).map_err(bad)?;
        // A day of room: the times are UTC and --today is the day where the person is.
        if at.date() > today.succ_opt().unwrap_or(today) {
            return Err(bad(format!("line {}: the event is dated after --today", l.n)));
        }
        events.push((at, l.f[1].clone()));
    }
    events.sort_by_key(|e| e.0);

    let mut confirmed = 0;
    for l in of("cause") {
        let named: Vec<&str> = l.f[2].split(',').map(str::trim).filter(|x| *x != "-" && !x.is_empty()).collect();
        if let Some(x) = named.iter().find(|x| !evidence.iter().any(|e| e.f[0] == **x)) {
            return Err(bad(format!("line {}: there is no Evidence {x}", l.n)));
        }
        let name = format!("Cause: {}", l.f[0]);
        let state = l.f[1].to_lowercase();
        checks.push(match state.as_str() {
            "open" => Check::new(&name, Res::Not, format!("still open: {}", l.f[3])),
            "confirmed" | "ruled out" if named.is_empty() => Check::new(&name, Res::Not, format!("{state} without evidence: {}", l.f[3])),
            "confirmed" => {
                confirmed += 1;
                Check::new(&name, Res::Pass, format!("confirmed by {}: {}", named.join(", "), l.f[3]))
            }
            "ruled out" => Check::new(&name, Res::Pass, format!("ruled out by {}: {}", named.join(", "), l.f[3])),
            _ => return Err(bad(format!("line {}: a cause is confirmed, ruled out or open", l.n))),
        });
    }
    if confirmed == 0 && !of("cause").is_empty() {
        checks.push(Check::new("Cause found", Res::Not, "no cause is confirmed"));
    }
    if confirmed > 0 && of("action").is_empty() {
        checks.push(Check::new("Actions", Res::Not, "a cause is confirmed, and no Action follows from it"));
    }
    for l in of("action") {
        let due = day(&l.f[2], l.n).map_err(bad)?;
        let name = format!("Action: {}", l.f[0]);
        let state = l.f[3].to_lowercase();
        checks.push(if state == "open" {
            if due < today { Check::new(&name, Res::Fail, format!("{}, was due on {due}", l.f[1])) } else { Check::new(&name, Res::Not, format!("{}, due on {due}", l.f[1])) }
        } else if let Some(on) = state.strip_prefix("done") {
            let on = day(on.trim(), l.n).map_err(bad)?;
            if on > today || on < opened {
                return Err(bad(format!("line {}: the action was done before the case, or after --today", l.n)));
            }
            if records::named(&l.f[1]) { Check::new(&name, Res::Pass, format!("{}, done on {on}", l.f[1])) } else { Check::new(&name, Res::Not, format!("done on {on}, and it names no person who did it")) }
        } else {
            return Err(bad(format!("line {}: an action is open, or done with its day", l.n)));
        });
    }

    let closed = calc::exit_code(&checks) == 0;
    let mut notes = vec![format!("{}: {} ({})", head.f[0], head.f[1], if closed { "closed" } else { "not closed" })];
    if let Some(out) = a.one("--out")? {
        if spoiled {
            return Err(format!("{out} was not written: the evidence is not what the case says"));
        }
        if !closed && !a.has("--interim") {
            return Err(format!("{out} was not written: the case is not closed. Add --interim for a report that says so"));
        }
        let mut s = format!("{}Anomaly report {}: {}\nFor: {}\nReported by: {} on {opened}\nDate of this report: {today}\n", if closed { "" } else { "INTERIM REPORT. THE INVESTIGATION IS NOT COMPLETE.\n\n" }, head.f[0], head.f[1], head.f[2], head.f[3]);
        for (key, title) in [("aircraft", "Aircraft (type, serial number, firmware)"), ("report", "What was reported"), ("effect", "Effect")] {
            s += &format!("\n{title}\n");
            of(key).iter().for_each(|l| s += &format!("  {}\n", l.f.join(", ")));
        }
        s += "\nWhat happened\n";
        events.iter().for_each(|(t, what)| s += &format!("  {}Z  {what}\n", t.format("%Y-%m-%d %H:%M")));
        s += "\nEvidence\n";
        evidence.iter().for_each(|l| s += &format!("  {}: {}, {}\n      SHA-256 {}\n", l.f[0], l.f[1], l.f[3], l.f[2].to_lowercase()));
        s += "\nCauses\n";
        of("cause").iter().for_each(|l| s += &format!("  {}: {} ({}). {}\n", l.f[0], l.f[1], l.f[2], l.f[3]));
        s += "\nActions\n";
        of("action").iter().for_each(|l| s += &format!("  {}: {}, due {}, {}\n", l.f[0], l.f[1], l.f[2], l.f[3]));
        if !closed {
            s += "\nStill open\n";
            checks.iter().filter(|c| c.res != Res::Pass).for_each(|c| s += &format!("  {}: {}\n", c.name, c.text));
        }
        s += "\nAnswer\n";
        of("answer").iter().for_each(|l| s += &format!("  {}\n", l.f[0]));
        s += "\nPrepared by: ____________________  Approved by: ____________________  Date: ________\n";
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Case", &notes, &checks, json!({"case": head.f[0], "closed": closed}), a.has("--json")))
}
