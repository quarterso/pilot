//! `pilot squawks LIST.txt` (row 129): the squawk and discrepancy list of the vehicles, what is open and what grounds one.

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day};
use serde_json::json;

pub const HELP: &str = "pilot squawks LIST.txt --today 2026-12-22 [--vehicle NAME] [--json]
  LIST.txt: `Squawk: ID | VEHICLE | 2026-12-01 | grounds yes|no | what is wrong` and `Closed: ID | 2026-12-05 | who | what was done`, and last `End: N`. A vehicle FAILS while a squawk that grounds it is open. A vehicle that is not in the list is Not checked. Every closed squawk needs a day, a name and the work done; one closed after --today is still open. A grounding squawk that was closed by nobody (-) or with no work done is Not checked.
  exit 0 no vehicle is grounded, 3 one is, 5 Not checked, 2 bad input";

pub(crate) struct Squawk {
    pub id: String,
    pub vehicle: String,
    pub opened: chrono::NaiveDate,
    pub grounds: bool,
    pub text: String,
    pub closed: Option<(chrono::NaiveDate, String, String)>,
}

impl Squawk {
    /// It grounds the vehicle, and its Closed line names no person or does not say what was done: that does not show a repair.
    pub(crate) fn doubtful(&self) -> bool {
        self.grounds && self.closed.as_ref().is_some_and(|(_, who, what)| !records::named(who) || !records::said(what))
    }
}

/// The squawks of a list as they stand on a day: one that is closed later is still open.
pub(crate) fn list(file: &str, today: chrono::NaiveDate) -> Result<Vec<Squawk>, String> {
    let lines = records::load(file, &["squawk", "closed"])?;
    let mut all: Vec<Squawk> = vec![];
    for l in lines.iter().filter(|l| l.key == "squawk") {
        l.want(5, "Squawk: ID | VEHICLE | 2026-12-01 | grounds yes|no | what is wrong")?;
        if all.iter().any(|s| s.id == l.f[0]) {
            return Err(format!("line {}: the squawk {} is written twice", l.n, l.f[0]));
        }
        let g = l.f[3].strip_prefix("grounds ").ok_or_else(|| format!("line {}: write grounds yes or grounds no", l.n))?;
        all.push(Squawk { id: l.f[0].clone(), vehicle: l.f[1].clone(), opened: day(&l.f[2], l.n)?, grounds: records::yes_no(g.trim(), l.n)?, text: l.f[4].clone(), closed: None });
    }
    for l in lines.iter().filter(|l| l.key == "closed") {
        l.want(4, "Closed: ID | 2026-12-05 | who | what was done")?;
        let d = day(&l.f[1], l.n)?;
        let s = all.iter_mut().find(|s| s.id == l.f[0]).ok_or_else(|| format!("line {}: there is no squawk {}", l.n, l.f[0]))?;
        if s.closed.is_some() {
            return Err(format!("line {}: the squawk {} is closed twice", l.n, s.id));
        }
        if d < s.opened {
            return Err(format!("line {}: {} is closed before it was opened", l.n, s.id));
        }
        s.closed = Some((d, l.f[2].clone(), l.f[3].clone()));
    }
    for s in &mut all {
        if s.closed.as_ref().is_some_and(|c| c.0 > today) {
            s.closed = None;
        }
    }
    Ok(all)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--vehicle", "--today"], &["--json"])?;
    let file = a.file("squawks needs a list")?.to_string();
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let all = list(&file, today)?;
    let only = a.one("--vehicle")?;
    let mut vehicles: Vec<String> = match only {
        Some(v) => vec![v.to_string()],
        None => all.iter().map(|s| s.vehicle.clone()).collect(),
    };
    // "Hex" and "hex" are one vehicle: the lines of both are read for either.
    vehicles.sort_by_key(|v| v.to_lowercase());
    vehicles.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    let mut notes = vec![];
    let mut checks = vec![];
    let mut rows = vec![];
    for v in &vehicles {
        let mine: Vec<&Squawk> = all.iter().filter(|s| s.vehicle.to_lowercase() == v.to_lowercase()).collect();
        if mine.is_empty() {
            checks.push(Check::new(v, Res::Not, "it has no line in this list, so nothing says what its state is"));
            continue;
        }
        let open: Vec<&&Squawk> = mine.iter().filter(|s| s.closed.is_none()).collect();
        let grounding: Vec<&str> = open.iter().filter(|s| s.grounds).map(|s| s.id.as_str()).collect();
        for s in &mine {
            let state = match &s.closed {
                None => format!("open since {}{}", s.opened, if s.grounds { ", GROUNDS THE VEHICLE" } else { "" }),
                Some((d, who, what)) => format!("closed {d} by {who}: {what}"),
            };
            notes.push(format!("{} {}: {} ({state})", v, s.id, s.text));
            rows.push(json!({"id": s.id, "vehicle": s.vehicle, "open": s.closed.is_none(), "grounds": s.grounds}));
        }
        let doubtful: Vec<&str> = mine.iter().filter(|s| s.doubtful()).map(|s| s.id.as_str()).collect();
        checks.push(if !grounding.is_empty() {
            Check::new(v, Res::Fail, format!("grounded by {}", grounding.join(", ")))
        } else if !doubtful.is_empty() {
            Check::new(v, Res::Not, format!("the Closed line of {} names no person or does not say what was done", doubtful.join(", ")))
        } else {
            Check::new(v, Res::Pass, format!("{} open squawk(s), none grounds it", open.len()))
        });
    }
    Ok(calc::show("Squawks", &notes, &checks, json!({"squawks": rows}), a.has("--json")))
}
