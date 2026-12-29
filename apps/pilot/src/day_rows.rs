//! One row for each flight of a [`Day`]: how it came out, when it flew, and the worst of it in one line. The window lists them,
//! and the headline and the saved page read the same problems, so that a flight that ended in a failsafe is never under a green
//! mark because no limit asked about it.

use quarter_report::limits::fits;
use quarter_report::{Cell, Table};

use crate::day::{Answer, Day, File};
use crate::day_out::{self, upper};
use crate::flight::{clock, Look};
use crate::since::{start_of, Start};

/// How a flight stands, the worst first: the order of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// A limit failed.
    Failed,
    /// No limit failed, and Pilot found a problem.
    Problem,
    /// Something was not checked, no limit covers it, or the log was not read.
    Open,
    /// Every limit passed, and Pilot found nothing.
    Passed,
}

/// One flight. A copy of a log has no row: the same flight twice is one flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Its place in `Day::files`.
    pub file: usize,
    pub name: String,
    pub state: State,
    /// "PASS", "FAIL", "Not checked" or "Not read".
    pub word: &'static str,
    /// When the log began: "2026-12-14 09:30 UTC" from its GPS, the date in its name, or "time not known".
    pub start: String,
    /// The time in flight, or "not logged".
    pub air: String,
    /// The worst of it: "Altitude max 24 m, limit ≤ 20 m", "1 problem: the log ends 12 m above takeoff".
    pub line: String,
    /// How many checks it has, how many of them are not checked, and how many problems Pilot found.
    pub checks: usize,
    pub open: usize,
    pub problems: usize,
    /// The channel to show for it, and the moment of the worst. None when it has no curve.
    pub go: Option<(usize, Option<f64>)>,
}

impl Row {
    /// The whole row in one sentence: "PASS, 1 problem: the log ends 12 m above takeoff".
    pub fn says(&self) -> String {
        format!("{}{} {}", self.word, if self.state == State::Open { ":" } else { "," }, self.line)
    }

    /// "3 of 8", or nothing when every check was made.
    pub fn open_text(&self) -> String {
        if self.open == 0 { String::new() } else { format!("{} of {}", self.open, self.checks) }
    }
}

/// What the list shows. A failed flight with a problem is under both, so the numbers may add up to more than all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    All,
    Failed,
    Problems,
    NotChecked,
    Passed,
}

impl Show {
    pub const EACH: [Show; 5] = [Show::All, Show::Failed, Show::Problems, Show::NotChecked, Show::Passed];

    pub fn name(self) -> &'static str {
        match self { Show::All => "All", Show::Failed => "Failed", Show::Problems => "Problems", Show::NotChecked => "Not checked", Show::Passed => "Passed" }
    }

    pub fn has(self, r: &Row) -> bool {
        match self {
            Show::All => true,
            Show::Failed => r.state == State::Failed,
            Show::Problems => r.problems > 0,
            // Also a flight that failed one limit and has another one open.
            Show::NotChecked => r.open > 0 || r.word.starts_with("Not"),
            Show::Passed => r.state == State::Passed,
        }
    }

    /// What stands in the place of the rows when there is none.
    pub fn none(self) -> &'static str {
        match self {
            Show::All => "No flights to list.",
            Show::Failed => "No flight failed a limit. That does not mean that every limit was checked.",
            Show::Problems => "Pilot found no problems or warnings in the logs that were read.",
            Show::NotChecked => "Every check of every flight was made.",
            Show::Passed => "No flight passed everything without a problem.",
        }
    }
}

/// When a log began, in words.
pub fn began(f: &File) -> String {
    let text = |at: f64, form: &str| chrono::DateTime::<chrono::Utc>::from_timestamp(at as i64, 0).map(|t| t.format(form).to_string());
    let known = match start_of(f) {
        Some(Start::Utc(at)) => text(at, "%Y-%m-%d %H:%M UTC"),
        // The name of a file says no time zone.
        Some(Start::Named { at, time: true }) => text(at, "%Y-%m-%d %H:%M"),
        Some(Start::Named { at, time: false }) => text(at, "%Y-%m-%d"),
        None => None,
    };
    known.unwrap_or_else(|| "time not known".into())
}

/// "The log ends 12 m above takeoff" inside a sentence. "VIBE.VibeX" and "GPS" keep their capitals.
fn lower(s: &str) -> String {
    let mut c = s.chars();
    let Some(first) = c.next() else { return String::new() };
    if c.clone().next().is_some_and(|n| n.is_lowercase() || n == ' ') { first.to_lowercase().chain(c).collect() } else { s.into() }
}

/// "1 problem: failsafe at 1 min 04 s". What a warning is on the page of one flight counts too.
fn problem_line(looks: &[Look]) -> Option<String> {
    let first = looks.first()?;
    Some(if looks.len() == 1 { format!("1 problem: {}", lower(&first.title)) } else { format!("{} problems, the first: {}", looks.len(), lower(&first.title)) })
}

/// What Pilot found in a flight that passed its limits, for a sentence about that flight: "a problem in it: failsafe at 1 min
/// 04 s". None when it found nothing.
pub fn in_it(f: &File) -> Option<String> {
    let first = lower(f.looks.first()?.title.trim_end_matches('.'));
    Some(if f.looks.len() == 1 { format!("a problem in it: {first}") } else { format!("{} problems in it, the first: {first}", f.looks.len()) })
}

/// The flights that Pilot found a problem in, each once.
fn with_problems(d: &Day) -> Vec<&File> {
    d.files.iter().enumerate().filter(|(i, f)| f.refused.is_none() && !f.looks.is_empty() && d.copy_of(*i).is_none()).map(|(_, f)| f).collect()
}

/// What Pilot found without any limit, for the headline: "a problem in 1 flight: 2.ulg, the log ends 12 m above takeoff". None
/// when it found nothing.
pub fn found(d: &Day) -> Option<String> {
    let all = with_problems(d);
    // The looks of a flight are in the order of what matters, so the first one of each says how bad it is.
    let worst = all.iter().min_by_key(|f| f.looks[0].grade)?;
    let what = format!("{}, {}", worst.name, lower(&worst.looks[0].title));
    Some(match (all.len(), worst.looks.len()) {
        (1, 1) => format!("a problem in 1 flight: {what}"),
        (1, n) => format!("{n} problems in 1 flight: {what}"),
        (n, _) => format!("problems in {n} flights. The worst: {what}"),
    })
}

/// Each problem as a sentence, for the sign-off block.
pub fn problems(d: &Day) -> Vec<String> {
    with_problems(d).into_iter().flat_map(problems_of).collect()
}

/// The problems of one flight: "2.ulg: the log ends 12 m above takeoff."
pub fn problems_of(f: &File) -> Vec<String> {
    f.looks.iter().map(|l| format!("{}: {}.", f.name, lower(l.title.trim_end_matches('.')))).collect()
}

/// The same with their details, for the saved page.
pub fn table(d: &Day) -> Table {
    let rows: Vec<Vec<Cell>> = with_problems(d).into_iter().flat_map(|f| f.looks.iter().map(move |l| [&f.name, &l.title, &l.detail].map(|s| Cell::from(s.as_str())).to_vec())).collect();
    Table { title: "Problems found without a limit".into(), head: ["Flight", "Problem", "Details"].map(String::from).to_vec(), rows }
}

/// Limits that no flight has an answer to, such as one for a log that is not in the folder, and the trends that did not hold. They
/// belong to no row.
pub fn loose(d: &Day) -> Vec<String> {
    d.verdicts.iter().filter(|v| v.file.is_none() && v.answer != Answer::Held).map(|v| {
        let limit = day_out::limit(d, v.limit);
        if v.answer == Answer::Crossed { format!("FAIL: {limit}. {}", day_out::below(d, v)) } else { format!("Not checked: {limit}. {}", crate::marks::why(d, v)) }
    }).collect()
}

/// The rows, the worst first. Flights that stand the same keep the order of the folder, and of those that failed the one that is
/// the furthest beyond its limit is the first, as in the headline.
pub fn rows(d: &Day) -> Vec<Row> {
    let all = day_out::verdicts(d);
    let mut out: Vec<(f64, Row)> = (0..d.files.len()).filter(|i| d.copy_of(*i).is_none()).map(|i| row(d, &all, i)).collect();
    out.sort_by(|a, b| a.1.state.cmp(&b.1.state).then(b.0.total_cmp(&a.0)));
    out.into_iter().map(|r| r.1).collect()
}

/// The answers that belong to no flight and are about this one too: a limit that covers it, on a signal that no log has.
pub fn nowhere(d: &Day, i: usize) -> Vec<usize> {
    let name = d.files[i].name.as_str();
    let bare = name.rsplit(['/', '\\']).next().unwrap_or(name);
    (0..d.verdicts.len()).filter(|k| {
        let v = &d.verdicts[*k];
        // A trend is about the flights together, and no check of one of them.
        v.file.is_none() && !crate::trends::is(&d.limits.all[v.limit].text) && d.limits.all[v.limit].file.as_ref().is_none_or(|p| fits(p, name) || fits(p, bare))
    }).collect()
}

/// One flight, and how far it is beyond its worst limit.
fn row(d: &Day, all: &[quarter_report::Verdict], i: usize) -> (f64, Row) {
    let f = &d.files[i];
    let mut r = Row { file: i, name: f.name.clone(), state: State::Open, word: "Not read", start: began(f), air: String::new(), line: String::new(), checks: 0, open: 0, problems: f.looks.len(), go: None };
    if let Some(why) = &f.refused {
        r.line = format!("{}.", why.trim_end_matches('.'));
        return (0., r);
    }
    r.air = if f.knows_air { clock(f.air.iter().map(|s| s.to - s.from).sum()) } else { "not logged".into() };
    let mine: Vec<usize> = (0..d.verdicts.len()).filter(|k| d.verdicts[*k].file == Some(i)).collect();
    let failed: Vec<usize> = mine.iter().copied().filter(|k| d.verdicts[*k].answer == Answer::Crossed).collect();
    // A limit on a signal that no log has is one answer for the day, and still it was not checked on this flight.
    let nowhere = nowhere(d, i);
    let open: Vec<usize> = mine.iter().copied().filter(|k| matches!(d.verdicts[*k].answer, Answer::NotChecked(_))).chain(nowhere.iter().copied()).collect();
    (r.checks, r.open) = (mine.len() + nowhere.len(), open.len());
    let has = |j: &usize| f.channels.get(*j).is_some_and(|c| c.why.is_empty());
    let usual = f.channels.iter().position(|c| c.name == "Altitude" && c.why.is_empty()).or_else(|| f.channels.iter().position(|c| c.why.is_empty()));
    // The curve of a check, at the moment of its value.
    let go = |k: usize| d.verdicts[k].channel.filter(has).map(|j| (j, d.verdicts[k].at.filter(|t| t.is_finite()))).or(usual.map(|j| (j, None)));
    let check = |k: usize| {
        let v = &all[k];
        let what = if v.what == crate::day::ALL { String::new() } else { v.what.clone() };
        let of = [v.place.get(1).map_or("", String::as_str), what.as_str(), v.found.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        format!("{of}, limit {}", v.range())
    };
    let problem = problem_line(&f.looks);
    // The first of those that are the furthest beyond, as the headline picks it.
    let worst = failed.iter().copied().fold(None::<(f64, usize)>, |best, k| { let far = all[k].beyond(); if best.is_some_and(|b| b.0 >= far) { best } else { Some((far, k)) } });
    if let Some((far, k)) = worst {
        (r.state, r.word, r.go) = (State::Failed, "FAIL", go(k));
        r.line = check(k);
        if failed.len() > 1 {
            r.line += &format!(", the worst of {} that failed", failed.len());
        }
        if let Some(p) = problem {
            r.line += &format!(". Also {p}");
        }
        return (far, r);
    }
    // A line of the limits that could not be read may be about this flight, so nothing here is a whole PASS with one of them.
    let passed = !mine.is_empty() && open.is_empty() && d.unread.is_empty();
    r.word = if passed { "PASS" } else { "Not checked" };
    if let Some(p) = problem {
        r.state = State::Problem;
        r.go = look_go(f, &f.looks[0]).or(usual.map(|j| (j, f.looks[0].at)));
        r.line = if r.checks == 0 && !d.limits.all.is_empty() { format!("{p}. No limit covers this flight") } else { p };
        return (0., r);
    }
    if passed {
        r.state = State::Passed;
        // The check with the least room to its limit, as a part of that limit: what to watch next time.
        let room = |k: &usize| all[*k].margin().and_then(|m| m.percent);
        let near = mine.iter().copied().filter_map(|k| Some((room(&k)?, k))).min_by(|a, b| a.0.total_cmp(&b.0));
        (r.line, r.go) = near.map_or_else(|| (format!("all {} checks", mine.len()), usual.map(|j| (j, None))), |(_, k)| (format!("closest to its limit: {}", check(k)), go(k)));
        return (0., r);
    }
    (r.line, r.go) = match open.first() {
        Some(k) => (format!("{}. {}", day_out::limit(d, d.verdicts[*k].limit), upper(d.verdicts[*k].answer.why())), go(*k)),
        None => (nothing_open(d, i, r.checks == 0), usual.map(|j| (j, None))),
    };
    (0., r)
}

/// Why a flight without a single open check is not checked.
fn nothing_open(d: &Day, i: usize, no_check: bool) -> String {
    if let Some(n) = d.unread.first().filter(|_| !no_check) {
        return format!("line {n} of the limits could not be read, and it may be about this flight");
    }
    if !d.limits.all.is_empty() || !d.unread.is_empty() {
        return "no limit covers this flight".into();
    }
    let facts: Vec<String> = [("Altitude", false), ("Ground speed", false), ("Battery voltage", true), ("Vibration", false)].into_iter().filter_map(|(n, low)| day_out::extreme(d, i, n, low)).collect();
    if facts.is_empty() { "no limits yet, and no measurements in the checked period".into() } else { format!("no limits yet. {}", upper(&facts.join(", "))) }
}

/// The curve that shows a problem, at its moment. None when no channel of the day is made of its signals.
fn look_go(f: &File, l: &Look) -> Option<(usize, Option<f64>)> {
    let bare = |s: &str| s.split_once(", ").map_or(s, |(n, _)| n).to_string();
    let signals: Vec<String> = l.signals.iter().map(|s| bare(s)).collect();
    let j = f.channels.iter().position(|c| c.why.is_empty() && (signals.contains(&bare(&c.name)) || crate::day::sources(&c.from).iter().any(|s| signals.contains(s))))?;
    Some((j, l.at))
}
