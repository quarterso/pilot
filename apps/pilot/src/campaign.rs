//! `pilot campaign PLAN.txt` (rows 32, 40, 41 and 136): the criteria of a product, how each is shown, the tests on models and
//! prototypes in their order, the flights that were flown for them, and the report with results, uncertainty and recommendation.

use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Q};
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot campaign PLAN.txt --today 2026-12-24 [--out REPORT.html] [--json]
  PLAN.txt, one record a line:
  `Campaign: NAME | what it has to show`
  `Article: P1 | prototype | configuration` (what is tested: model 1:4, prototype or production)
  `Criterion: R1 | stall speed | <= 12 m/s | test | where it comes from` (the limit with <= or >= and a unit; the method: test, demonstration, analysis or inspection)
  `Test: T1 | title | P1 | 2 | - | R1, R2` (the article, how many flights, the tests that must be complete before it or -, and the criteria that it shows)
  `Flight: F1 | T1 | 2026-12-20 | good | note` (good, or repeat when the data cannot be used)
  `Measured: R1 | F1 | 11.4 m/s | 0.3 m/s` (the flight, or for analysis and inspection the document; the value and its uncertainty in the unit of the limit)
  `Scaling: P1 | how a result of the model carries over to the full size`    `Recommendation: text`    and last `End: N`. The lines of `pilot methods` (how each test is done) may stand in the same file and are not judged here.
  Each criterion: PASS when every value is inside the limit with its whole uncertainty, FAIL when one is beyond it with its whole uncertainty, else Not checked. A criterion without a test, one without a value from every good flight of its tests, and a value from a model without a Scaling line, is Not checked. A flight before the tests it depends on were complete FAILS. The answer names the order of the tests and which can be flown next. --out writes the report to sign; it needs a Recommendation, and is never written over a file that is there.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// Every kind of line of a plan. Those of the second part are for `pilot methods`.
pub(crate) const KEYS: [&str; 15] = ["campaign", "article", "criterion", "test", "flight", "measured", "scaling", "recommendation", "need", "expect", "setup", "step", "stop", "instrument", "compute"];

pub(crate) struct Criterion<'a> {
    pub line: &'a Line,
    /// <= and not >=.
    pub most: bool,
    pub limit: Q,
    /// Shown by a test or a demonstration.
    pub flown: bool,
}

/// The limit and the method of a Criterion line of five fields.
pub(crate) fn limit(l: &Line) -> Result<Criterion<'_>, String> {
    let at = |e: String| format!("line {}: {e}", l.n);
    let (most, rest) = match (l.f[2].strip_prefix("<="), l.f[2].strip_prefix(">=")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(at(format!("\"{}\": a criterion that can be shown has a limit with <= or >=", l.f[2]))),
    };
    let flown = match l.f[3].to_lowercase().as_str() {
        "test" | "demonstration" => true,
        "analysis" | "inspection" => false,
        _ => return Err(at("the method is test, demonstration, analysis or inspection".into())),
    };
    Ok(Criterion { line: l, most, limit: field::qty_any(rest, "the limit").map_err(at)?, flown })
}

struct Test<'a> {
    line: &'a Line,
    planned: usize,
    after: Vec<&'a str>,
    shows: Vec<&'a str>,
    /// The days of its good flights.
    good: Vec<NaiveDate>,
}

impl Test<'_> {
    /// The day on which its last planned flight was flown.
    fn complete(&self) -> Option<NaiveDate> {
        self.good.get(self.planned - 1).copied()
    }
}

pub(crate) fn list(s: &str) -> Vec<&str> {
    if s == "-" { vec![] } else { s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect() }
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let row = |cells: Vec<String>, tag: &str| format!("<tr>{}</tr>\n", cells.iter().map(|c| format!("<{tag}>{}</{tag}>", esc(c))).collect::<String>());
    format!("<table>\n{}{}</table>\n", row(head.iter().map(|h| h.to_string()).collect(), "th"), rows.iter().map(|r| row(r.clone(), "td")).collect::<String>())
}

/// The tests in an order in which each comes after those it depends on, or the names of those that wait for each other.
fn order<'a>(tests: &BTreeMap<&'a str, Test<'a>>, written: &[&'a str]) -> Result<Vec<&'a str>, String> {
    let mut out: Vec<&str> = vec![];
    while out.len() < written.len() {
        let next = written.iter().copied().find(|t| !out.contains(t) && tests[t].after.iter().all(|a| out.contains(a)));
        match next {
            Some(t) => out.push(t),
            None => return Err(format!("these tests wait for each other: {}", written.iter().copied().filter(|t| !out.contains(t)).collect::<Vec<_>>().join(", "))),
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--today", "--out"], &["--json"])?;
    let file = a.file("campaign needs a plan")?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let lines = records::load(file, &KEYS)?;
    work(&lines, today, a.one("--out")?, a.has("--json")).map_err(|e| format!("{file}: {e}"))
}

fn work(lines: &[Line], today: NaiveDate, out: Option<&str>, json_out: bool) -> Result<i32, String> {
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let shapes = [("campaign", 2, "Campaign: NAME | goal"), ("article", 3, "Article: P1 | prototype | configuration"), ("criterion", 5, "Criterion: R1 | stall speed | <= 12 m/s | test | source"), ("test", 6, "Test: T1 | title | P1 | 2 | - | R1, R2"), ("flight", 5, "Flight: F1 | T1 | 2026-12-20 | good | note"), ("measured", 4, "Measured: R1 | F1 | 11.4 m/s | 0.3 m/s"), ("scaling", 2, "Scaling: P1 | how it carries over"), ("recommendation", 1, "Recommendation: text")];
    for (key, n, shape) in shapes {
        let mine = of(key);
        for (i, l) in mine.iter().enumerate() {
            l.want(n, shape)?;
            if key != "measured" && mine[..i].iter().any(|m| m.f[0] == l.f[0]) {
                return Err(format!("line {}: {} is written twice", l.n, l.f[0]));
            }
        }
    }
    let heads = of("campaign");
    let [head] = heads.as_slice() else { return Err("write one line: Campaign: NAME | goal".into()) };
    if of("recommendation").len() > 1 {
        return Err("write one Recommendation line".into());
    }
    // The kind of each article: a model or not.
    let mut articles: BTreeMap<&str, bool> = BTreeMap::new();
    for l in of("article") {
        let kind = l.f[1].to_lowercase();
        let scale = kind.strip_prefix("model").map(str::trim);
        let good = match scale {
            Some(s) => s.split_once(':').is_some_and(|(x, y)| [x, y].iter().all(|v| calc::number(v).is_some_and(|v| v > 0.))),
            None => ["prototype", "production"].contains(&kind.as_str()),
        };
        if !good {
            return Err(format!("line {}: an article is a prototype, production, or a model with its scale, such as model 1:4", l.n));
        }
        articles.insert(&l.f[0], scale.is_some());
    }
    let scaling: Vec<&str> = of("scaling").iter().filter(|l| records::said(&l.f[1])).map(|l| l.f[0].as_str()).collect();
    let mut criteria: BTreeMap<&str, Criterion> = BTreeMap::new();
    for l in of("criterion") {
        let c = limit(l)?;
        criteria.insert(&l.f[0], c);
    }
    // A value for a criterion that is not there would be dropped, and it can be the one that is beyond the limit.
    if let Some(m) = of("measured").into_iter().find(|m| !criteria.contains_key(m.f[0].as_str())) {
        return Err(format!("line {}: there is no Criterion {}", m.n, m.f[0]));
    }
    if let Some(s) = of("scaling").into_iter().find(|s| !articles.contains_key(s.f[0].as_str())) {
        return Err(format!("line {}: there is no Article {}", s.n, s.f[0]));
    }
    if criteria.is_empty() {
        return Err("there is no Criterion line: a campaign has to show something".into());
    }
    let mut tests: BTreeMap<&str, Test> = BTreeMap::new();
    let mut written: Vec<&str> = vec![];
    for l in of("test") {
        let planned = calc::number(&l.f[3]).filter(|n| *n >= 1. && *n <= 1000. && n.fract() == 0.).ok_or_else(|| format!("line {}: \"{}\" is not a number of flights", l.n, l.f[3]))? as usize;
        if !articles.contains_key(l.f[2].as_str()) {
            return Err(format!("line {}: there is no Article {}", l.n, l.f[2]));
        }
        let shows = list(&l.f[5]);
        if let Some(x) = shows.iter().find(|c| !criteria.contains_key(**c)) {
            return Err(format!("line {}: there is no Criterion {x}", l.n));
        }
        written.push(&l.f[0]);
        tests.insert(&l.f[0], Test { line: l, planned, after: list(&l.f[4]), shows, good: vec![] });
    }
    for t in tests.values() {
        if let Some(x) = t.after.iter().find(|x| !tests.contains_key(**x)) {
            return Err(format!("line {}: there is no Test {x}", t.line.n));
        }
    }
    let sequence = order(&tests, &written)?;
    // Each flight: its test and whether its data can be used.
    let mut flights: BTreeMap<&str, (&str, NaiveDate, bool)> = BTreeMap::new();
    for l in of("flight") {
        let on = day(&l.f[2], l.n)?;
        if on > today {
            return Err(format!("line {}: the flight is dated after --today", l.n));
        }
        let good = match l.f[3].to_lowercase().as_str() {
            "good" => true,
            "repeat" => false,
            _ => return Err(format!("line {}: a flight is good or repeat", l.n)),
        };
        let t = tests.get_mut(l.f[1].as_str()).ok_or_else(|| format!("line {}: there is no Test {}", l.n, l.f[1]))?;
        if good {
            t.good.push(on);
            t.good.sort();
        }
        flights.insert(&l.f[0], (l.f[1].as_str(), on, good));
    }

    let mut checks = vec![];
    let mut results: Vec<Vec<String>> = vec![];
    for (id, c) in &criteria {
        let l = c.line;
        let name = format!("{id}: {} {}", l.f[1], l.f[2]);
        let shown_by: Vec<&str> = written.iter().copied().filter(|t| tests[t].shows.contains(id)).collect();
        let (mut fail, mut open, mut said) = (false, vec![], vec![]);
        let mut worst: Option<f64> = None;
        if c.flown && shown_by.is_empty() {
            open.push("no Test shows it".to_string());
        }
        for m in lines.iter().filter(|m| m.key == "measured" && m.f[0] == **id) {
            let at = |e: String| format!("line {}: {e}", m.n);
            let (v, by) = (field::qty_any(&m.f[2], "the value").map_err(at)?, field::qty_any(&m.f[3], "the uncertainty").map_err(at)?);
            if !field::same_kind(&v.as_u(), &c.limit.as_u()) || !field::same_kind(&by.as_u(), &c.limit.as_u()) {
                return Err(at(format!("the value and its uncertainty have to be in the kind of unit of the limit, {}", c.limit.unit)));
            }
            if !(by.si >= 0.) {
                return Err(at("an uncertainty is not below 0".into()));
            }
            if c.flown {
                let (test, _, good) = flights.get(m.f[1].as_str()).ok_or_else(|| at(format!("there is no Flight {}", m.f[1])))?;
                if !tests[test].shows.contains(id) {
                    return Err(at(format!("the test {test} of flight {} does not show {id}", m.f[1])));
                }
                if !good {
                    open.push(format!("flight {} has to be repeated, so its value does not count", m.f[1]));
                    continue;
                }
                let article = tests[test].line.f[2].as_str();
                if articles[article] && !scaling.contains(&article) {
                    open.push(format!("{} was flown with the model {article}, and no Scaling line says how that carries over", m.f[1]));
                }
            } else if !records::said(&m.f[1]) {
                open.push("a value names no document, so nothing shows where it comes from".to_string());
            }
            // The margin that is left with the whole uncertainty, and the one if the uncertainty were all in its favor.
            let inside = if c.most { c.limit.si - v.si } else { v.si - c.limit.si };
            let (least, most) = (inside - by.si, inside + by.si);
            let tiny = 1e-9 * c.limit.si.abs();
            if most < -tiny {
                fail = true;
            } else if least < -tiny {
                open.push(format!("{} is too close to the limit for its uncertainty", m.f[1]));
            }
            worst = Some(worst.map_or(least, |w: f64| w.min(least)));
            let text = format!("{} +/- {} {}", num(c.limit.user(v.si)), num(c.limit.user(by.si)), c.limit.unit);
            results.push(vec![name.clone(), l.f[3].clone(), m.f[1].clone(), text.clone(), format!("{} {}", num(c.limit.user(least)), c.limit.unit)]);
            said.push(format!("{} ({})", text, m.f[1]));
        }
        // A good flight without its value could be the one that did not meet the limit.
        for (flight, (test, _, good)) in &flights {
            if c.flown && *good && shown_by.contains(test) && !lines.iter().any(|m| m.key == "measured" && m.f[0] == **id && m.f[1] == **flight) {
                open.push(format!("flight {flight} has good data and no value"));
            }
        }
        if said.is_empty() && open.is_empty() {
            open.push("no value yet".to_string());
        }
        let res = if fail { Res::Fail } else if open.is_empty() { Res::Pass } else { Res::Not };
        let text = [said, open].concat().join("; ");
        let check = Check::new(&name, res, text);
        checks.push(match worst {
            Some(w) => check.numbers(c.limit.user(if c.most { c.limit.si - w } else { c.limit.si + w }), c.limit.user(c.limit.si), c.limit.user(w), &c.limit.unit),
            None => check,
        });
    }
    for id in &sequence {
        let t = &tests[id];
        let done = t.good.len().min(t.planned);
        checks.push(Check::new(&format!("{id}: {}", t.line.f[1]), if done == t.planned { Res::Pass } else { Res::Not }, format!("{done} of {} flight(s) with good data", t.planned)));
    }
    for (id, (test, on, _)) in &flights {
        let early: Vec<&str> = tests[test].after.iter().copied().filter(|x| tests[x].complete().is_none_or(|d| d > *on)).collect();
        if !early.is_empty() {
            checks.push(Check::new(&format!("Flight {id}"), Res::Fail, format!("flown for {test} on {on}, before {} was complete", early.join(", "))));
        }
    }
    let next: Vec<&str> = sequence.iter().copied().filter(|t| tests[t].complete().is_none() && tests[t].after.iter().all(|x| tests[x].complete().is_some())).collect();
    let mut notes = vec![format!("{}: {}", head.f[0], head.f[1]), format!("Order of the tests: {}", sequence.join(", ")), format!("Can be flown next: {}", if next.is_empty() { "none".to_string() } else { next.join(", ") })];
    let advice = of("recommendation").first().map(|l| l.f[0].clone());
    if let Some(r) = &advice {
        notes.push(format!("Recommendation (written by a person): {r}"));
    }
    let code = calc::exit_code(&checks);
    if let Some(out) = out {
        if !out.to_lowercase().ends_with(".html") {
            return Err("--out ends with .html".into());
        }
        let advice = advice.ok_or("the report needs a Recommendation line")?;
        let rows = |f: &dyn Fn(&Check) -> bool| checks.iter().filter(|c| f(c)).map(|c| vec![c.res.word().to_string(), c.name.clone(), c.text.clone()]).collect::<Vec<_>>();
        let mut h = format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0}</title><style>body{{font:14px sans-serif;margin:2em}}table{{border-collapse:collapse;margin:1em 0}}td,th{{border:1px solid #999;padding:4px 8px;text-align:left}}</style></head><body>\n<h1>{0}</h1>\n<p>{1}</p>\n<p>Report of {today}. Result: <b>{2}</b></p>\n", esc(&head.f[0]), esc(&head.f[1]), match code { 0 => "PASS", 3 => "FAIL", _ => "Not everything was checked" });
        h += &format!("<h2>Recommendation</h2>\n<p>{}</p>\n<h2>Checks</h2>\n{}", esc(&advice), table(&["Result", "Check", "Reason"], &rows(&|_| true)));
        h += &format!("<h2>Results and uncertainty</h2>\n{}", table(&["Criterion", "Method", "Flight or document", "Value", "Margin with the whole uncertainty"], &results));
        h += &format!("<h2>Tested articles</h2>\n{}", table(&["Article", "Kind", "Configuration"], &of("article").iter().map(|l| l.f.clone()).collect::<Vec<_>>()));
        h += &format!("<h2>Flights</h2>\n{}", table(&["Flight", "Test", "Day", "Data", "Note"], &of("flight").iter().map(|l| l.f.clone()).collect::<Vec<_>>()));
        h += "<h2>Sign-off</h2>\n<p>Prepared by: ____________________ Date: __________</p>\n<p>Approved by: ____________________ Date: __________</p>\n</body></html>\n";
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, h.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Test campaign", &notes, &checks, json!({"order": sequence, "next": next}), json_out))
}
