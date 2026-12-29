//! `pilot repairs LIST.txt` (row 133): the record of crashes, what broke, how each part was repaired, and the check after it.

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day};
use chrono::NaiveDate;
use serde_json::json;

pub const HELP: &str = "pilot repairs LIST.txt --today 2026-12-22 [--vehicle NAME] [--json]
  LIST.txt: `Crash: ID | VEHICLE | 2026-12-01 | what happened`, `Damage: ID | part | what is broken`, `Repair: ID | part | 2026-12-03 | who | what was done` (a rebuild or a new part too), `Check: ID | 2026-12-04 | who | what was checked | pass` (or fail), and last `End: N`. A vehicle FAILS while a damaged part has no repair, or the newest check on or after the last repair is missing or failed. A crash with no Damage line is Not checked, and so is one whose passed check names no person (-) or does not say what was checked. Repairs and checks dated after --today are not counted.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Crash {
    id: String,
    vehicle: String,
    on: NaiveDate,
    what: String,
    /// Each damaged part, what is broken, and the day of its newest repair.
    parts: Vec<(String, String, Option<NaiveDate>)>,
    repairs: Vec<String>,
    /// The day, whether it passed, the words, and whether it says who checked and what.
    checks: Vec<(NaiveDate, bool, String, bool)>,
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--vehicle", "--today"], &["--json"])?;
    let file = a.file("repairs needs a list")?.to_string();
    let lines = records::load(&file, &["crash", "damage", "repair", "check"])?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let mut all: Vec<Crash> = vec![];
    for l in lines.iter().filter(|l| l.key == "crash") {
        l.want(4, "Crash: ID | VEHICLE | 2026-12-01 | what happened")?;
        if all.iter().any(|c| c.id == l.f[0]) {
            return Err(format!("line {}: the crash {} is written twice", l.n, l.f[0]));
        }
        let on = day(&l.f[2], l.n)?;
        if on > today {
            return Err(format!("line {}: the crash is dated after --today", l.n));
        }
        all.push(Crash { id: l.f[0].clone(), vehicle: l.f[1].clone(), on, what: l.f[3].clone(), parts: vec![], repairs: vec![], checks: vec![] });
    }
    for key in ["damage", "repair", "check"] {
        for l in lines.iter().filter(|l| l.key == key) {
            match key {
                "damage" => l.want(3, "Damage: ID | part | what is broken")?,
                "repair" => l.want(5, "Repair: ID | part | 2026-12-03 | who | what was done")?,
                _ => l.want(5, "Check: ID | 2026-12-04 | who | what was checked | pass or fail")?,
            }
            let c = all.iter_mut().find(|c| c.id == l.f[0]).ok_or_else(|| format!("line {}: there is no crash {}", l.n, l.f[0]))?;
            let not_before = |d: NaiveDate| if d < c.on { Err(format!("line {}: it is dated before the crash", l.n)) } else { Ok(d) };
            match key {
                "damage" => {
                    if c.parts.iter().any(|p| p.0.eq_ignore_ascii_case(&l.f[1])) {
                        return Err(format!("line {}: the part {} is written twice", l.n, l.f[1]));
                    }
                    c.parts.push((l.f[1].clone(), l.f[2].clone(), None));
                }
                "repair" => {
                    let d = not_before(day(&l.f[2], l.n)?)?;
                    let p = c.parts.iter_mut().find(|p| p.0.eq_ignore_ascii_case(&l.f[1])).ok_or_else(|| format!("line {}: {} has no Damage line in this crash", l.n, l.f[1]))?;
                    if d <= today {
                        p.2 = Some(p.2.map_or(d, |old| old.max(d)));
                        c.repairs.push(format!("{d} {}: {} (by {})", l.f[1], l.f[4], l.f[3]));
                    }
                }
                _ => {
                    let d = not_before(day(&l.f[1], l.n)?)?;
                    let passed = match l.f[4].to_lowercase().as_str() {
                        "pass" => true,
                        "fail" => false,
                        other => return Err(format!("line {}: \"{other}\" must be pass or fail", l.n)),
                    };
                    if d <= today {
                        c.checks.push((d, passed, format!("{d} {} by {}: {}", l.f[3], l.f[2], l.f[4]), records::named(&l.f[2]) && records::said(&l.f[3])));
                    }
                }
            }
        }
    }
    let mut vehicles: Vec<String> = match a.one("--vehicle")? {
        Some(v) => vec![v.to_string()],
        None => all.iter().map(|c| c.vehicle.clone()).collect(),
    };
    // "Hex" and "hex" are one vehicle: the lines of both are read for either.
    vehicles.sort_by_key(|v| v.to_lowercase());
    vehicles.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    let mut notes = vec![];
    let mut checks = vec![];
    let mut rows = vec![];
    for v in &vehicles {
        let mine: Vec<&Crash> = all.iter().filter(|c| c.vehicle.to_lowercase() == v.to_lowercase()).collect();
        if mine.is_empty() {
            checks.push(Check::new(v, Res::Not, "it has no crash in this list, so nothing says what its state is"));
            continue;
        }
        for c in mine {
            notes.push(format!("{v} {} on {}: {}", c.id, c.on, c.what));
            for p in &c.parts {
                notes.push(format!("  broken: {} ({})", p.0, p.1));
            }
            notes.extend(c.repairs.iter().map(|r| format!("  repaired: {r}")));
            notes.extend(c.checks.iter().map(|k| format!("  checked: {}", k.2)));
            let open: Vec<&str> = c.parts.iter().filter(|p| p.2.is_none()).map(|p| p.0.as_str()).collect();
            let last_repair = c.parts.iter().filter_map(|p| p.2).max();
            let newest = c.checks.iter().map(|k| k.0).filter(|d| last_repair.is_none_or(|r| *d >= r)).max();
            let (res, text) = if c.parts.is_empty() {
                (Res::Not, "no Damage line, so what broke is not written".to_string())
            } else if !open.is_empty() {
                (Res::Fail, format!("not repaired: {}", open.join(", ")))
            } else {
                match newest {
                    None => (Res::Fail, "no check after the last repair".to_string()),
                    Some(d) if c.checks.iter().any(|k| k.0 == d && !k.1) => (Res::Fail, format!("the newest check, on {d}, failed")),
                    Some(d) if !c.checks.iter().any(|k| k.0 == d && k.3) => (Res::Not, format!("the check on {d} names no person or does not say what was checked")),
                    Some(d) => (Res::Pass, format!("{} part(s) repaired, check passed on {d}", c.parts.len())),
                }
            };
            rows.push(json!({"id": c.id, "vehicle": c.vehicle, "parts": c.parts.len(), "unrepaired": open, "result": res.word()}));
            checks.push(Check::new(&format!("{v} {}", c.id), res, text));
        }
    }
    Ok(calc::show("Repairs after a crash", &notes, &checks, json!({"crashes": rows}), a.has("--json")))
}
