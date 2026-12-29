//! `pilot card CARD.txt` (row 31): a test card for one flight, checked and written out to take to the field.
//! `pilot debrief CARD.txt DEBRIEF.txt` (row 55): what was seen in the flight, and the next card that follows from it.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Q};
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot card CARD.txt [--out PAGE.txt] [--json]
  CARD.txt, one record a line:
  `Card: C1 | title | 2026-12-24 | vehicle`    `Purpose: the one question that this flight answers`    `Expect: the result that you expect`
  `Limit: altitude | <= 50 m | what to do when it is reached`    `Abort: when | what is called out | what the pilot does`    `Role: pilot | NAME` (pilot and safety are needed, held by two people)
  `Step: what to do | what to watch`    `Record: signal or number | where it is recorded`    `After: what to do after the landing`    and last `End: N`
  PASS when the card has all of this. A line that says only - or TBD, or a role that names no person, is missing. --out writes the card with boxes to tick and lines for what was seen; never over a file that is there. Whether the limits are the right ones is your decision.
  exit 0 PASS, 3 something is missing, 2 bad input";

pub const DEBRIEF_HELP: &str = "pilot debrief CARD.txt DEBRIEF.txt [--out NEXT.txt] [--json]
  CARD.txt: the card that was flown (`pilot card`). DEBRIEF.txt, one record a line:
  `Flown: C1 | 2026-12-24 | who led the debrief`    `Result: answered|not answered | what was found`
  `Step: 1 | done|not done|stopped | what was seen` for every step of the card    `Reached: altitude | 47 m` for every limit of the card, the value nearest to it or beyond
  `Lesson: text`    `Change limit: altitude | <= 40 m | what to do`    `Change step: 2 | what to do | what to watch`    `Drop step: 3 | why`    `Add step: what to do | what to watch`    `Add abort: when | call | action`
  `Next: C2 | title | 2026-12-28 | purpose | expected result`    and last `End: N`
  A limit that was passed FAILS until a Lesson, and a Change limit for it that is not wider, are written. --out writes the next card with the changes in it, the lessons first; only when every step and limit has its record and nothing fails, and never over a file that is there.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const KEYS: [&str; 10] = ["card", "purpose", "expect", "limit", "abort", "role", "step", "record", "after", "lesson"];

/// A limit as it is written: "<= 50 m".
fn limit(text: &str, n: usize) -> Result<(bool, Q), String> {
    let (most, rest) = match (text.strip_prefix("<="), text.strip_prefix(">=")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(format!("line {n}: \"{text}\" should be a limit such as <= 50 m or >= 3.5 V")),
    };
    Ok((most, field::qty_any(rest, "the limit").map_err(|e| format!("line {n}: {e}"))?))
}

struct Card {
    lines: Vec<Line>,
}

impl Card {
    fn load(file: &str) -> Result<Card, String> {
        let lines = records::load(file, &KEYS)?;
        let c = Card { lines };
        c.shape().map_err(|e| format!("{file}: {e}"))?;
        Ok(c)
    }

    fn of(&self, key: &str) -> Vec<&Line> {
        self.lines.iter().filter(|l| l.key == key).collect()
    }

    fn shape(&self) -> Result<(), String> {
        for l in &self.lines {
            let (n, shape) = match l.key.as_str() {
                "card" => (4, "Card: C1 | title | 2026-12-24 | vehicle"),
                "limit" => (3, "Limit: altitude | <= 50 m | what to do when it is reached"),
                "abort" => (3, "Abort: when | what is called out | what the pilot does"),
                "role" => (2, "Role: pilot | NAME"),
                "step" => (2, "Step: what to do | what to watch"),
                "record" => (2, "Record: signal | where it is recorded"),
                _ => (1, "Purpose: text"),
            };
            l.want(n, shape)?;
            if l.key == "limit" {
                limit(&l.f[1], l.n)?;
            }
        }
        for key in ["card", "purpose"] {
            if self.of(key).len() != 1 {
                return Err(format!("write one {key} line"));
            }
        }
        day(&self.of("card")[0].f[2], self.of("card")[0].n)?;
        let limits = self.of("limit");
        if let Some((_, l)) = limits.iter().enumerate().find(|(i, l)| limits[..*i].iter().any(|m| m.f[0].eq_ignore_ascii_case(&l.f[0]))) {
            return Err(format!("line {}: the limit {} is written twice", l.n, l.f[0]));
        }
        Ok(())
    }

    fn checks(&self) -> Vec<Check> {
        let mut out = vec![];
        for (key, name) in [("purpose", "Purpose"), ("expect", "Expected result"), ("limit", "Limits"), ("abort", "Abort calls"), ("step", "Steps"), ("record", "Data to record"), ("after", "After the flight")] {
            let n = self.of(key).len();
            // What to watch in a step and where a signal is recorded may be left open. The rest is what the flight rests on.
            let empty = self.of(key).iter().filter(|l| if ["step", "record"].contains(&key) { !records::said(&l.f[0]) } else { l.f.iter().any(|f| !records::said(f)) }).count();
            out.push(if empty > 0 { Check::new(name, Res::Fail, format!("{empty} of {n} line(s) say nothing yet, such as - or TBD")) } else if n > 0 { Check::new(name, Res::Pass, format!("{n} line(s)")) } else { Check::new(name, Res::Fail, format!("not given. Enter a line that begins with {}{}:", key[..1].to_uppercase(), &key[1..])) });
        }
        let holds = |role: &str| self.of("role").iter().filter(|l| l.f[0].eq_ignore_ascii_case(role)).map(|l| l.f[1].to_lowercase()).collect::<Vec<_>>();
        let (pilot, watch) = (holds("pilot"), holds("safety"));
        out.push(if pilot.len() != 1 || watch.len() != 1 {
            Check::new("Roles", Res::Fail, "one pilot and one safety are needed (Role: pilot | NAME, Role: safety | NAME)")
        } else if !records::named(&pilot[0]) || !records::named(&watch[0]) {
            Check::new("Roles", Res::Fail, "a Role line names no person")
        } else if pilot == watch {
            Check::new("Roles", Res::Fail, "the pilot cannot also watch the limits: two people are needed")
        } else {
            Check::new("Roles", Res::Pass, "the pilot, and somebody else who watches the limits")
        });
        out
    }

    fn page(&self) -> String {
        let head = &self.of("card")[0].f;
        let mut s = format!("TEST CARD {}: {}\nDate: {}    Vehicle: {}\n\nPurpose: {}\n", head[0], head[1], head[2], head[3], self.of("purpose")[0].f[0]);
        for l in self.of("expect") {
            s += &format!("Expected: {}\n", l.f[0]);
        }
        let mut part = |title: &str, rows: Vec<String>| {
            if !rows.is_empty() {
                s += &format!("\n{title}\n{}\n", rows.join("\n"));
            }
        };
        part("LESSONS OF THE LAST FLIGHT", self.of("lesson").iter().map(|l| format!("  [ ] {}", l.f[0])).collect());
        part("ROLES", self.of("role").iter().map(|l| format!("  {}: {}    signature ____________", l.f[0], l.f[1])).collect());
        part("LIMITS", self.of("limit").iter().map(|l| format!("  [ ] {} {}: {}    reached ________", l.f[0], l.f[1], l.f[2])).collect());
        part("ABORT", self.of("abort").iter().map(|l| format!("  When {}: call \"{}\", then {}", l.f[0], l.f[1], l.f[2])).collect());
        part("STEPS", self.of("step").iter().enumerate().map(|(i, l)| format!("  {}. [ ] {}\n       watch: {}\n       seen: ____________________", i + 1, l.f[0], l.f[1])).collect());
        part("DATA TO RECORD", self.of("record").iter().map(|l| format!("  [ ] {}: {}", l.f[0], l.f[1])).collect());
        part("AFTER THE FLIGHT", self.of("after").iter().map(|l| format!("  [ ] {}", l.f[0])).collect());
        s += "\nQuestion answered:  [ ] yes  [ ] no    Flown at ________    Signature ____________________\n";
        s
    }
}

fn save(out: &str, text: &str) -> Result<(), String> {
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let card = Card::load(a.file("card needs a file")?)?;
    let checks = card.checks();
    let head = &card.of("card")[0].f;
    let mut notes = vec![format!("{}: {}, {}, {}", head[0], head[1], head[2], head[3])];
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        save(out, &card.page())?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Test card", &notes, &checks, json!({"card": head[0]}), a.has("--json")))
}

pub fn debrief(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let [card_file, file] = a.pos.as_slice() else { return Err("debrief needs the card and the debrief".into()) };
    let card = Card::load(card_file)?;
    let lines = records::load(file, &["flown", "result", "step", "reached", "lesson", "change limit", "change step", "drop step", "add step", "add abort", "next"])?;
    let (checks, next) = follow(&card, &lines).map_err(|e| format!("{file}: {e}"))?;
    let mut notes = vec![];
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        let text = next.ok_or_else(|| format!("{out} was not written: the debrief has no Next line"))?;
        save(out, &text)?;
        // What was written has to be a card that can be flown.
        let made = Card::load(out)?.checks();
        notes.push(match made.iter().find(|c| c.res != Res::Pass) {
            Some(c) => format!("Written: {out}. It is not complete: {}: {}", c.name, c.text),
            None => format!("Written: {out}"),
        });
    }
    Ok(calc::show("Debrief", &notes, &checks, json!({"card": card.of("card")[0].f[0]}), a.has("--json")))
}

/// The checks of a debrief, and the text of the next card when one is asked for.
fn follow(card: &Card, lines: &[Line]) -> Result<(Vec<Check>, Option<String>), String> {
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    for l in lines {
        let (n, shape) = match l.key.as_str() {
            "flown" => (3, "Flown: C1 | 2026-12-24 | who"),
            "result" => (2, "Result: answered | what was found"),
            "step" => (3, "Step: 1 | done | what was seen"),
            "reached" => (2, "Reached: altitude | 47 m"),
            "change limit" => (3, "Change limit: altitude | <= 40 m | what to do"),
            "change step" => (3, "Change step: 2 | what to do | what to watch"),
            "drop step" => (2, "Drop step: 3 | why"),
            "add step" => (2, "Add step: what to do | what to watch"),
            "add abort" => (3, "Add abort: when | call | action"),
            "next" => (5, "Next: C2 | title | 2026-12-28 | purpose | expected result"),
            _ => (1, "Lesson: text"),
        };
        l.want(n, shape)?;
    }
    let one = |k: &str| -> Result<Option<&Line>, String> {
        match of(k).as_slice() {
            [] => Ok(None),
            [l] => Ok(Some(*l)),
            [_, l, ..] => Err(format!("line {}: {k} is written twice", l.n)),
        }
    };
    let flown = one("flown")?.ok_or("write one line: Flown: C1 | 2026-12-24 | who")?;
    let id = card.of("card")[0].f[0].clone();
    if flown.f[0] != id {
        return Err(format!("line {}: the debrief is of card {}, and the card is {id}", flown.n, flown.f[0]));
    }
    let date = day(&flown.f[1], flown.n)?;
    let steps = card.of("step");
    let number = |l: &Line| l.f[0].parse::<usize>().ok().filter(|k| (1..=steps.len()).contains(k)).ok_or_else(|| format!("line {}: the card has no step {}", l.n, l.f[0]));
    let mut checks = vec![];
    checks.push(match one("result")? {
        Some(l) if l.f[0].eq_ignore_ascii_case("answered") => Check::new("Question", Res::Pass, format!("answered: {}", l.f[1])),
        // A flight without an answer is no failure of the debrief: the next card asks again.
        Some(l) if l.f[0].eq_ignore_ascii_case("not answered") => Check::new("Question", Res::Pass, format!("not answered: {}", l.f[1])),
        Some(l) => return Err(format!("line {}: the result is answered or not answered", l.n)),
        None => Check::new("Question", Res::Not, "not given. Enter a Result line"),
    });
    let mut seen = vec![None; steps.len()];
    for l in of("step") {
        let k = number(l)?;
        let how = ["done", "not done", "stopped"].into_iter().find(|h| l.f[1].eq_ignore_ascii_case(h)).ok_or_else(|| format!("line {}: a step is done, not done or stopped", l.n))?;
        if seen[k - 1].replace((how, l.f[2].clone())).is_some() {
            return Err(format!("line {}: step {k} is written twice", l.n));
        }
    }
    let open: Vec<String> = seen.iter().enumerate().filter(|(_, s)| s.is_none()).map(|(i, _)| (i + 1).to_string()).collect();
    checks.push(if steps.is_empty() { Check::new("Steps", Res::Not, "the card has no step, so there is nothing to hold the flight against") } else if open.is_empty() { Check::new("Steps", Res::Pass, format!("{} step(s), each with its record", seen.len())) } else { Check::new("Steps", Res::Not, format!("no record of step {}", open.join(", "))) });

    let limits = card.of("limit");
    if limits.is_empty() {
        checks.push(Check::new("Limits", Res::Not, "the card has no limit, so whether one was passed is not known"));
    }
    let find = |name: &str, n: usize| limits.iter().copied().find(|l| l.f[0].eq_ignore_ascii_case(name)).ok_or_else(|| format!("line {n}: the card has no limit {name}"));
    for (i, l) in of("reached").iter().enumerate() {
        find(&l.f[0], l.n)?;
        if of("reached")[..i].iter().any(|m| m.f[0].eq_ignore_ascii_case(&l.f[0])) {
            return Err(format!("line {}: {} is written twice", l.n, l.f[0]));
        }
    }
    let mut wider: Vec<String> = vec![];
    for l in of("change limit") {
        let ((most, old), (same, new)) = (limit(&find(&l.f[0], l.n)?.f[1], l.n)?, limit(&l.f[1], l.n)?);
        if most != same || !field::same_kind(&old.as_u(), &new.as_u()) {
            return Err(format!("line {}: the changed limit of {} has to keep its sign and its kind of unit ({})", l.n, l.f[0], old.unit));
        }
        if of("change limit").iter().any(|m| m.n != l.n && m.f[0].eq_ignore_ascii_case(&l.f[0])) {
            return Err(format!("line {}: the limit {} is changed twice", l.n, l.f[0]));
        }
        if if most { field::over(new.si, old.si) } else { field::under(new.si, old.si) } {
            wider.push(l.f[0].to_lowercase());
        }
    }
    let changed = |name: &str| of("change limit").into_iter().rev().find(|c| c.f[0].eq_ignore_ascii_case(name));
    for l in &limits {
        let (most, q) = limit(&l.f[1], l.n)?;
        let name = format!("Limit {} {}", l.f[0], l.f[1]);
        let Some(r) = of("reached").into_iter().find(|r| r.f[0].eq_ignore_ascii_case(&l.f[0])) else {
            checks.push(Check::new(&name, Res::Not, "not given. Enter a Reached line"));
            continue;
        };
        let v = field::qty_any(&r.f[1], "the value reached").map_err(|e| format!("line {}: {e}", r.n))?;
        if !field::same_kind(&v.as_u(), &q.as_u()) {
            return Err(format!("line {}: the limit is in {}", r.n, q.unit));
        }
        let margin = if most { q.si - v.si } else { v.si - q.si };
        let passed = if most { field::over(v.si, q.si) } else { field::under(v.si, q.si) };
        let text = format!("reached {} {}", num(q.user(v.si)), q.unit);
        let check = if !passed {
            Check::new(&name, Res::Pass, if wider.contains(&l.f[0].to_lowercase()) { format!("{text}. The next card has a wider limit") } else { text })
        } else if wider.contains(&l.f[0].to_lowercase()) {
            Check::new(&name, Res::Fail, format!("{text}, beyond the limit, and the changed limit is wider. Plan the next flight inside the old one"))
        } else if changed(&l.f[0]).is_some() && of("lesson").iter().any(|l| records::said(&l.f[0])) {
            Check::new(&name, Res::Pass, format!("{text}, beyond the limit. A lesson and a changed limit are written"))
        } else {
            Check::new(&name, Res::Fail, format!("{text}, beyond the limit. Write a Lesson and a Change limit line for it"))
        };
        checks.push(check.numbers(q.user(v.si), q.user(q.si), q.user(margin), &q.unit));
    }

    // The changes of the steps, by their numbers on the card that was flown.
    let mut plan: Vec<Option<(String, String)>> = steps.iter().map(|l| Some((l.f[0].clone(), l.f[1].clone()))).collect();
    let mut touched = vec![];
    for l in lines.iter().filter(|l| ["change step", "drop step"].contains(&l.key.as_str())) {
        let k = number(l)?;
        if touched.contains(&k) {
            return Err(format!("line {}: step {k} is changed twice", l.n));
        }
        touched.push(k);
        plan[k - 1] = (l.key == "change step").then(|| (l.f[1].clone(), l.f.get(2).cloned().unwrap_or_default()));
    }
    plan.extend(of("add step").iter().map(|l| Some((l.f[0].clone(), l.f[1].clone()))));
    let Some(next) = one("next")? else {
        checks.push(Check::new("Next card", Res::Not, "not given. Enter a Next line"));
        return Ok((checks, None));
    };
    let when = day(&next.f[2], next.n)?;
    if when < date || next.f[0] == id {
        return Err(format!("line {}: the next card has a new name, and a day that is not before the flight", next.n));
    }
    let mut rows = vec![
        format!("Card: {} | {} | {when} | {}", next.f[0], next.f[1], card.of("card")[0].f[3]),
        format!("Purpose: {}", next.f[3]),
        format!("Expect: {}", next.f[4]),
    ];
    rows.extend(of("lesson").iter().map(|l| format!("Lesson: {}", l.f[0])));
    for l in &limits {
        let now = changed(&l.f[0]).unwrap_or(*l);
        rows.push(format!("Limit: {} | {} | {}", l.f[0], now.f[1], now.f[2]));
    }
    rows.extend(card.of("abort").into_iter().chain(of("add abort")).map(|l| format!("Abort: {}", l.f.join(" | "))));
    rows.extend(card.of("role").iter().map(|l| format!("Role: {}", l.f.join(" | "))));
    rows.extend(plan.iter().flatten().map(|(what, watch)| format!("Step: {what} | {watch}")));
    rows.extend(card.of("record").iter().map(|l| format!("Record: {}", l.f.join(" | "))));
    rows.extend(card.of("after").iter().map(|l| format!("After: {}", l.f[0])));
    let text = format!("# Follows from card {id}, flown on {date}. Debrief led by {}\n{}\nEnd: {}\n", flown.f[2], rows.join("\n"), rows.len());
    checks.push(Check::new("Next card", Res::Pass, format!("{} on {when}", next.f[0])));
    Ok((checks, Some(text)))
}
