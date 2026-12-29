//! `pilot methods PLAN.txt` (row 40): the criteria of a product and the test methods that show them. Each limit is held to the need
//! that it comes from, and each method to what it needs: a setup, an instrument that is good enough, steps, a way from the data
//! to the value, and when to stop. It works on the plan of `pilot campaign`, before anything is flown.

use std::collections::BTreeSet;

use crate::calc::{self, num, Check, Res};
use crate::campaign::{self, esc, list, table};
use crate::field::{self, Args, Q};
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot methods PLAN.txt --today 2026-12-24 [--out METHODS.html] [--json]
  PLAN.txt is the plan of `pilot campaign` (its Criterion and Test lines are used), with these lines, all of them your own choice:
  `Need: R1 | 18 m/s | 1.5 | approach speed of the customer` (what the product needs, the factor between the need and the limit, and where the need comes from: a limit with <= is the need / factor or less, one with >= the need x factor or more)
  `Expect: R1 | 11 m/s | 0.1 m/s | calculated` (the value that you expect, the scatter from flight to flight as one standard deviation, and where they come from)
  `Setup: T1 | how the aircraft, the place and the weather have to be`    `Step: T1 | what is done` (in their order)    `Stop: T1 | when the test is ended at once`
  `Instrument: T1 | R1 | airspeed sensor 3 | 0.3 m/s | 2027-03-01` (what measures the value in this test, its whole uncertainty, and the last day of its calibration)
  `Compute: T1 | R1 | how the value comes out of the data`    `Compute: - | R3 | which calculation or document` for a criterion that is shown by analysis or inspection    and last `End: N`
  A method is good enough when the instrument with twice the scatter still fits between the expected value and the limit: then a product that is as good as expected is also shown to be. With less room it FAILS, and the uncertainty that is needed is said. A part of a method that is missing is Not checked. Pilot does not judge whether the steps are safe or fit: an engineer has to.
  --out writes the test methods to sign, and is never written over a file that is there.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--today", "--out"], &["--json"])?;
    let file = a.file("methods needs a plan")?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let lines = records::load(file, &campaign::KEYS)?;
    work(&lines, today, a.one("--out")?, a.has("--json")).map_err(|e| format!("{file}: {e}"))
}

/// A quantity of the kind that the limit has.
fn like(l: &Line, k: usize, limit: &Q, what: &str) -> Result<Q, String> {
    let q = field::qty_any(&l.f[k], what).map_err(|e| format!("line {}: {e}", l.n))?;
    if field::same_kind(&q.as_u(), &limit.as_u()) { Ok(q) } else { Err(format!("line {}: {what} has to be in the kind of unit of the limit, {}", l.n, limit.unit)) }
}

fn work(lines: &[Line], today: chrono::NaiveDate, out: Option<&str>, json_out: bool) -> Result<i32, String> {
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let shapes = [("campaign", 2, "Campaign: NAME | goal"), ("criterion", 5, "Criterion: R1 | stall speed | <= 12 m/s | test | source"), ("test", 6, "Test: T1 | title | P1 | 2 | - | R1, R2"), ("need", 4, "Need: R1 | 18 m/s | 1.5 | where it comes from"), ("expect", 4, "Expect: R1 | 11 m/s | 0.1 m/s | where it comes from"), ("setup", 2, "Setup: T1 | text"), ("step", 2, "Step: T1 | text"), ("stop", 2, "Stop: T1 | text"), ("instrument", 5, "Instrument: T1 | R1 | what | 0.3 m/s | 2027-03-01"), ("compute", 3, "Compute: T1 | R1 | how")];
    for (key, n, shape) in shapes {
        for l in of(key) {
            l.want(n, shape)?;
        }
    }
    let heads = of("campaign");
    let [head] = heads.as_slice() else { return Err("write one line: Campaign: NAME | goal".into()) };
    let (criteria, tests) = (of("criterion"), of("test"));
    if criteria.is_empty() {
        return Err("there is no Criterion line".into());
    }
    for (what, all) in [("Criterion", &criteria), ("Test", &tests)] {
        for (i, l) in all.iter().enumerate() {
            if all[..i].iter().any(|m| m.f[0] == l.f[0]) {
                return Err(format!("line {}: {what} {} is written twice", l.n, l.f[0]));
            }
        }
    }
    let known = |all: &[&Line], id: &str| all.iter().any(|l| l.f[0] == id);
    for t in &tests {
        if let Some(x) = list(&t.f[5]).iter().find(|x| !known(&criteria, x)) {
            return Err(format!("line {}: there is no Criterion {x}", t.n));
        }
    }
    for l in lines {
        let (test, criterion) = match l.key.as_str() {
            "need" | "expect" => (None, Some(&l.f[0])),
            "setup" | "step" | "stop" => (Some(&l.f[0]), None),
            "instrument" => (Some(&l.f[0]), Some(&l.f[1])),
            "compute" => ((l.f[0] != "-").then_some(&l.f[0]), Some(&l.f[1])),
            _ => continue,
        };
        if let Some(t) = test.filter(|t| !known(&tests, t)) {
            return Err(format!("line {}: there is no Test {t}", l.n));
        }
        if let Some(c) = criterion.filter(|c| !known(&criteria, c)) {
            return Err(format!("line {}: there is no Criterion {c}", l.n));
        }
        // A method for something that the test is not said to show would never be asked for.
        if let (Some(t), Some(c)) = (test, criterion) {
            if !tests.iter().any(|x| x.f[0] == *t && list(&x.f[5]).contains(&c.as_str())) {
                return Err(format!("line {}: the Test line of {t} does not name {c}", l.n));
            }
        }
    }
    // One line of a kind for one criterion, or for one criterion in one test.
    let single = |key: &str, ids: &[&str]| -> Result<Option<&Line>, String> {
        let mine: Vec<&Line> = lines.iter().filter(|l| l.key == key && ids.iter().enumerate().all(|(i, id)| l.f[i] == **id)).collect();
        match mine.as_slice() {
            [] => Ok(None),
            [l] => Ok(Some(*l)),
            _ => Err(format!("line {}: {key} is written twice for {}", mine[1].n, ids.join(" "))),
        }
    };

    let mut checks: Vec<Check> = vec![];
    let mut rows: Vec<Vec<String>> = vec![];
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for l in &criteria {
        let id = l.f[0].as_str();
        let c = campaign::limit(l)?;
        let name = format!("{id}: {} {}", l.f[1], l.f[2]);
        let need = single("need", &[id])?;
        checks.push(match need {
            None => Check::new(&format!("{name}, need"), Res::Not, "no Need line says what the limit comes from"),
            Some(n) => {
                let q = like(n, 1, &c.limit, "the need")?;
                let k = calc::number(&n.f[2]).filter(|k| *k >= 1.).ok_or_else(|| format!("line {}: the factor is a number of 1 or more", n.n))?;
                if q.si <= 0. {
                    return Err(format!("line {}: a need with a factor is above 0", n.n));
                }
                let edge = if c.most { q.si / k } else { q.si * k };
                let bad = if c.most { field::over(c.limit.si, edge) } else { field::under(c.limit.si, edge) };
                let text = format!("need {} ({}), factor {}: the limit has to be {} {} or {}, and is {}", q.show(q.si), n.f[3], num(k), num(c.limit.user(edge)), c.limit.unit, if c.most { "less" } else { "more" }, c.limit.show(c.limit.si));
                Check::new(&format!("{name}, need"), if bad { Res::Fail } else if records::said(&n.f[3]) { Res::Pass } else { Res::Not }, if records::said(&n.f[3]) { text } else { format!("{text}. Where the need comes from is not written") })
            }
        });
        let expect = match single("expect", &[id])? {
            None => None,
            Some(e) => {
                let (v, s) = (like(e, 1, &c.limit, "the expected value")?, like(e, 2, &c.limit, "the scatter")?);
                if !(s.si >= 0.) {
                    return Err(format!("line {}: a scatter is not below 0", e.n));
                }
                Some((v.si, s.si))
            }
        };
        rows.push(vec![name.clone(), l.f[3].clone(), need.map_or("-".into(), |n| format!("{} x {} ({})", n.f[1], n.f[2], n.f[3])), expect.map_or("-".into(), |e| format!("{}, scatter {}", c.limit.show(e.0), c.limit.show(e.1))), l.f[4].clone()]);
        if !c.flown {
            checks.push(match single("compute", &["-", id])? {
                Some(m) if !records::said(&m.f[2]) => Check::new(&format!("{name}, method"), Res::Not, "its Compute line does not say yet which calculation or document"),
                Some(m) => Check::new(&format!("{name}, method"), Res::Pass, format!("{}: {}", l.f[3], m.f[2])),
                None => Check::new(&format!("{name}, method"), Res::Not, format!("no line says how: Compute: - | {id} | which calculation or document")),
            });
            continue;
        }
        let shown_by: Vec<&&Line> = tests.iter().filter(|t| list(&t.f[5]).contains(&id)).collect();
        if shown_by.is_empty() {
            checks.push(Check::new(&format!("{name}, method"), Res::Not, "no Test shows it"));
        }
        for t in shown_by {
            let test = t.f[0].as_str();
            used.insert(test);
            let title = format!("{name}, method {test}");
            let mut missing = vec![];
            for (key, say) in [("setup", "Setup"), ("step", "Step"), ("stop", "Stop")] {
                if !lines.iter().any(|x| x.key == key && x.f[0] == test && records::said(&x.f[1])) {
                    missing.push(say);
                }
            }
            if single("compute", &[test, id])?.is_none_or(|m| !records::said(&m.f[2])) {
                missing.push("Compute");
            }
            let tool = single("instrument", &[test, id])?;
            if tool.is_none() {
                missing.push("Instrument");
            }
            if expect.is_none() {
                missing.push("Expect");
            }
            let mut fail = vec![];
            let mut said = vec![];
            if let Some(i) = tool {
                let by = like(i, 3, &c.limit, "the uncertainty")?;
                if !(by.si >= 0.) {
                    return Err(format!("line {}: an uncertainty is not below 0", i.n));
                }
                let until = day(&i.f[4], i.n)?;
                if until < today {
                    fail.push(format!("the calibration of {} ended on {until}", i.f[2]));
                }
                said.push(format!("{} to {}, calibrated until {until}", i.f[2], c.limit.show(by.si)));
                if let Some((v, scatter)) = expect {
                    let room = if c.most { c.limit.si - v } else { v - c.limit.si };
                    let whole = by.si + 2. * scatter;
                    said.push(format!("room {} between what is expected and the limit, {} needed", c.limit.show(room), c.limit.show(whole)));
                    if room <= 0. {
                        fail.push("the expected value does not meet the limit: change the design or the criterion".to_string());
                    } else if whole > room + 1e-9 * c.limit.si.abs() {
                        let best = room - 2. * scatter;
                        fail.push(if best > 0. { format!("an instrument good to {} or better is needed", c.limit.show(best)) } else { "the scatter alone fills the room: a better instrument does not help".to_string() });
                    }
                }
            }
            let text = [said, fail.clone(), if missing.is_empty() { vec![] } else { vec![format!("without these lines: {}", missing.join(", "))] }].concat().join("; ");
            checks.push(Check::new(&title, if !fail.is_empty() { Res::Fail } else if missing.is_empty() { Res::Pass } else { Res::Not }, text));
        }
    }
    for t in tests.iter().filter(|t| !used.contains(t.f[0].as_str())) {
        checks.push(Check::new(&format!("{}: {}", t.f[0], t.f[1]), Res::Not, "it shows no criterion of the kind test or demonstration"));
    }

    let mut notes = vec![format!("{}: {}", head.f[0], head.f[1]), "Whether the steps are safe and fit is for an engineer to say".to_string()];
    if let Some(out) = out {
        if !out.to_lowercase().ends_with(".html") {
            return Err("--out ends with .html".into());
        }
        let code = calc::exit_code(&checks);
        let mut h = format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0}: test methods</title><style>body{{font:14px sans-serif;margin:2em}}table{{border-collapse:collapse;margin:1em 0}}td,th{{border:1px solid #999;padding:4px 8px;text-align:left}}</style></head><body>\n<h1>{0}: test methods</h1>\n<p>{1}</p>\n<p>{today}. Result: <b>{2}</b></p>\n", esc(&head.f[0]), esc(&head.f[1]), match code { 0 => "PASS", 3 => "FAIL", _ => "Not everything was checked" });
        h += &format!("<h2>Criteria</h2>\n{}", table(&["Criterion", "Method", "Need and factor", "Expected", "Source"], &rows));
        for t in &tests {
            let mine = |key: &str| lines.iter().filter(|l| l.key == key && l.f[0] == t.f[0]).collect::<Vec<&Line>>();
            let texts = |key: &str| mine(key).iter().map(|l| format!("<li>{}</li>\n", esc(&l.f[1]))).collect::<String>();
            h += &format!("<h2>{}: {}</h2>\n<p>Article {}, {} flight(s), after: {}. Shows: {}</p>\n", esc(&t.f[0]), esc(&t.f[1]), esc(&t.f[2]), esc(&t.f[3]), esc(&t.f[4]), esc(&t.f[5]));
            h += &format!("<h3>Setup</h3>\n<ul>\n{}</ul>\n<h3>Instruments</h3>\n{}", texts("setup"), table(&["Criterion", "Instrument", "Uncertainty", "Calibrated until"], &mine("instrument").iter().map(|l| l.f[1..].to_vec()).collect::<Vec<_>>()));
            h += &format!("<h3>Steps</h3>\n<ol>\n{}</ol>\n<h3>Stop at once when</h3>\n<ul>\n{}</ul>\n<h3>From the data to the value</h3>\n{}", texts("step"), texts("stop"), table(&["Criterion", "How"], &mine("compute").iter().map(|l| l.f[1..].to_vec()).collect::<Vec<_>>()));
        }
        let paper: Vec<Vec<String>> = of("compute").iter().filter(|l| l.f[0] == "-").map(|l| l.f[1..].to_vec()).collect();
        if !paper.is_empty() {
            h += &format!("<h2>Shown without a flight</h2>\n{}", table(&["Criterion", "How"], &paper));
        }
        h += &format!("<h2>Checks</h2>\n{}", table(&["Result", "Check", "Reason"], &checks.iter().map(|c| vec![c.res.word().to_string(), c.name.clone(), c.text.clone()]).collect::<Vec<_>>()));
        h += "<h2>Sign-off</h2>\n<p>Prepared by: ____________________ Date: __________</p>\n<p>Approved by: ____________________ Date: __________</p>\n</body></html>\n";
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, h.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Criteria and test methods", &notes, &checks, json!({}), json_out))
}
