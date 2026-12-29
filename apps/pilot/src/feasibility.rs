//! `pilot feasibility PLAN.txt` (row 63): whether an aircraft design can do what is asked, for the money and in the time that there is.

use std::path::Path;

use chrono::Days;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records::{self, day, Line};
use crate::require;
use serde_json::json;

pub const HELP: &str = "pilot feasibility PLAN.txt [--json]
  PLAN.txt, one record a line:
  `Design: FILE.plane` and `Requirements: REQS.txt` (as for `pilot require`; both beside PLAN.txt)
  `Currency: USD`    `Units: 5` (how many aircraft)    `Budget: 9000`    `Reserve: 15 %` (of the cost, for what nobody thought of)
  `Buy: battery | 2 | 45 | quote of 2026-12-20` (how many for one aircraft, the price of one, where the price comes from)
  `Once: mold | 300 | estimate 30 %` (paid once)    `Work: layup | 12 h | 40 | each|once | estimate 25 %` (hours, the price of an hour, for each aircraft or once)
  A source that is a guess is written as estimate and how far it can be off, such as estimate 30 %.
  `Start: 2027-01-04`    `Needed by: 2027-04-30`    `Hours a week: 30`    `Lead time: battery | 21 days` (each thing that has to be waited for)
  `Open: a question that decides whether it can be done`    `Answered: question | answer | evidence`    and last `End: N`
  Technical: each requirement, from the calculated design. Cost: PASS when the budget holds the cost with every estimate at its worst and the reserve; FAIL when it does not hold the cost as it is written. Time: the longest lead time and then all the work, one after the other; estimates again at their worst. Between the two, or with an open question, Not checked.
  The calculation of the design is not a measurement, and prices are the ones that you typed. No price is looked up.
  exit 0 feasible, 3 not, 5 Not checked, 2 bad input";

/// How far a source can be off, as a part of the number: nothing for a quote.
fn off(source: &str, n: usize) -> Result<f64, String> {
    let low = source.to_lowercase();
    let Some(rest) = low.strip_prefix("estimate") else { return Ok(0.) };
    rest.trim().strip_suffix('%').and_then(calc::number).filter(|v| *v > 0.).map(|v| v / 100.).ok_or_else(|| format!("line {n}: \"{source}\": say how far the estimate can be off, such as estimate 30 %"))
}

fn money(t: &str, n: usize) -> Result<f64, String> {
    calc::number(t).filter(|v| *v >= 0.).ok_or_else(|| format!("line {n}: \"{t}\" is not an amount, such as 45 or 45.50"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("feasibility needs a plan")?;
    let lines = records::load(file, &["design", "requirements", "currency", "units", "budget", "reserve", "buy", "once", "work", "start", "needed by", "hours a week", "lead time", "open", "answered"])?;
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let at = |e: String| format!("{file}: {e}");
    // The one field of a line that is needed once.
    let one = |k: &str| -> Result<(usize, String), String> {
        match of(k).as_slice() {
            [l] => l.want(1, &format!("{k}: value")).map(|()| (l.n, l.f[0].clone())).map_err(at),
            [] => Err(format!("{file}: the line \"{k}\" is missing")),
            v => Err(format!("{file}: line {}: \"{k}\" is written twice", v[1].n)),
        }
    };
    let beside = |name: &str| quarter_engine::reach::beside(Path::new(file).parent().unwrap_or(Path::new("")), name).to_string_lossy().into_owned();
    let (design, needs) = (beside(&one("design")?.1), beside(&one("requirements")?.1));
    let (mut checks, mut notes, table, _) = require::held(&needs, &[design])?;

    let currency = one("currency")?.1;
    let units = one("units").and_then(|(n, t)| calc::number(&t).filter(|v| *v >= 1. && v.fract() == 0.).ok_or_else(|| format!("{file}: line {n}: Units is a whole number of 1 or more")))?;
    let budget = one("budget").and_then(|(n, t)| money(&t, n).map_err(at))?;
    let reserve = one("reserve").and_then(|(n, t)| t.strip_suffix('%').and_then(calc::number).filter(|v| *v >= 0.).map(|v| v / 100.).ok_or_else(|| format!("{file}: line {n}: write the reserve in percent, such as 15 %")))?;
    let weekly = one("hours a week").and_then(|(n, t)| calc::number(&t).filter(|v| *v > 0. && *v <= 168.).ok_or_else(|| format!("{file}: line {n}: Hours a week is a number from 0 to 168")))?;
    let (start, end) = (one("start").and_then(|(n, t)| day(&t, n).map_err(at))?, one("needed by").and_then(|(n, t)| day(&t, n).map_err(at))?);
    if end <= start {
        return Err(format!("{file}: it is needed by {end}, and that is not after the start on {start}"));
    }

    // Cost, as written and with every estimate at its worst.
    let (mut cost, mut worst, mut hours, mut most_hours) = (0., 0., 0., 0.);
    let mut rows = vec![];
    for l in lines.iter().filter(|l| ["buy", "once", "work"].contains(&l.key.as_str())) {
        let (sum, k) = match l.key.as_str() {
            "buy" => {
                l.want(4, "Buy: battery | 2 | 45 | quote of 2026-12-20").map_err(at)?;
                let n = calc::number(&l.f[1]).filter(|v| *v > 0.).ok_or_else(|| format!("{file}: line {}: \"{}\" is not a number of parts", l.n, l.f[1]))?;
                (n * units * money(&l.f[2], l.n).map_err(at)?, off(&l.f[3], l.n).map_err(at)?)
            }
            "once" => {
                l.want(3, "Once: mold | 300 | quote").map_err(at)?;
                (money(&l.f[1], l.n).map_err(at)?, off(&l.f[2], l.n).map_err(at)?)
            }
            _ => {
                l.want(5, "Work: layup | 12 h | 40 | each|once | estimate 25 %").map_err(at)?;
                let long = field::positive(field::qty(&l.f[1], &[Dim::Time], "the hours").map_err(at)?, "the hours").map_err(at)?.si / 3600.;
                let times = match l.f[3].as_str() {
                    "each" => units,
                    "once" => 1.,
                    x => return Err(format!("{file}: line {}: \"{x}\" is not each or once", l.n)),
                };
                let k = off(&l.f[4], l.n).map_err(at)?;
                hours += long * times;
                most_hours += long * times * (1. + k);
                (long * times * money(&l.f[2], l.n).map_err(at)?, k)
            }
        };
        cost += sum;
        worst += sum * (1. + k);
        notes.push(format!("{}: {} {currency}{}", l.f[0], num(sum), if k > 0. { format!(", up to {}", num(sum * (1. + k))) } else { String::new() }));
        rows.push(json!({"name": l.f[0], "cost": sum, "worst": sum * (1. + k), "source": l.f[l.f.len() - 1]}));
    }
    if rows.is_empty() {
        checks.push(Check::new("Cost", Res::Not, "the plan has no price: enter Buy, Once and Work lines"));
    } else {
        let full = worst * (1. + reserve);
        // A price without a source is no quote.
        let vague: Vec<String> = lines.iter().filter(|l| ["buy", "once", "work"].contains(&l.key.as_str()) && l.f.last().is_some_and(|s| !records::said(s))).map(|l| format!("line {}", l.n)).collect();
        let mut text = format!("{} {currency} as written, {} with every estimate at its worst and {} % in reserve; the budget is {}; for each of {} aircraft {}", num(cost), num(full), num(reserve * 100.), num(budget), num(units), num(cost / units));
        let res = if field::over(cost, budget) { Res::Fail } else if field::over(full, budget) || !vague.is_empty() { Res::Not } else { Res::Pass };
        if !vague.is_empty() {
            text += &format!(". The source of a price is missing: {}", vague.join(", "));
        }
        checks.push(Check::new("Cost", res, text).numbers(full, budget, budget - full, &currency));
    }

    // Time: wait for the slowest thing, then do all the work.
    let mut lead = 0.;
    for l in of("lead time") {
        l.want(2, "Lead time: battery | 21 days").map_err(at)?;
        let days = l.f[1].strip_suffix("days").or_else(|| l.f[1].strip_suffix("day")).and_then(calc::number).filter(|v| *v >= 0.).ok_or_else(|| format!("{file}: line {}: write the lead time in days, such as 21 days", l.n))?;
        lead = f64::max(lead, days);
    }
    let finish = |h: f64| start.checked_add_days(Days::new((lead + h / weekly * 7.).ceil().clamp(0., 1e6) as u64)).unwrap_or(chrono::NaiveDate::MAX);
    checks.push(if hours == 0. {
        Check::new("Time", Res::Not, "the plan has no Work line, so how long it takes is not known")
    } else {
        let (likely, late) = (finish(hours), finish(most_hours));
        let text = format!("{} days of waiting and {} h of work at {} h a week: done on {likely}, on {late} with every estimate at its worst; needed by {end}", num(lead), num(hours), num(weekly));
        Check::new("Time", if likely > end { Res::Fail } else if late > end { Res::Not } else { Res::Pass }, text)
    });
    for l in of("answered") {
        l.want(3, "Answered: question | answer | evidence").map_err(at)?;
        checks.push(if l.f[1..].iter().all(|x| records::said(x)) { Check::new(&l.f[0], Res::Pass, format!("{}, by {}", l.f[1], l.f[2])) } else { Check::new(&l.f[0], Res::Not, "its answer or its evidence is not written") });
    }
    for l in of("open") {
        l.want(1, "Open: question").map_err(at)?;
        checks.push(Check::new(&l.f[0], Res::Not, "this question is open"));
    }
    let word = match calc::exit_code(&checks) { 0 => "feasible with these numbers", 3 => "not feasible with these numbers", _ => "not decided yet" };
    notes.insert(0, format!("Answer: {word}. The design is calculated and not measured, and the prices are the ones you typed"));
    Ok(calc::show("Feasibility and cost", &notes, &checks, json!({"table": table, "costs": rows, "cost": cost, "worst": worst * (1. + reserve), "hours": hours}), a.has("--json")))
}
