//! What a person says of each check of a folder that failed or was not checked: accepted, with a reason, or needs action. The marks
//! are kept in `review.txt` beside the logs, as plain text, so that Git shows who wrote what and when:
//!
//! ```text
//! log: 2026-12-24_09-30-00.ulg
//! sha256: 2f1c...
//! limit: Roll -30..30 deg
//! channel: Roll
//! over: from takeoff to landing
//! result: FAIL 35.4°
//! mark: accepted
//! by: Ana Ruiz
//! date: 2026-12-24
//! reason: A gust in the landing, seen by the observer
//! ```
//!
//! **A mark changes no result.** A FAIL that was accepted is a FAIL that was accepted, in the words, on the page and in the exit code.
//!
//! **A mark is about this log, this limit and this result.** It is found again by the SHA-256 of the log, the line of the limits, the
//! channel, the time that was checked and what came out. When one of them is not the same any more, the mark does not count, and the
//! reason is said. The name of the log is only for the reader. A check of all flights together, such as a trend, is bound to all
//! logs of the folder. The file is no signature: a person can change it.
//!
//! **One breach of several.** A check can be beyond its limit more than once. A mark is on all of it, or with a line `breach:` on one
//! time beyond the limit: "12.300 s to 15.000 s, worst 35.4°". A check counts as reviewed when each of its breaches has a mark, and it
//! needs action as soon as one of them does. A mark on all of it takes the place of accepted ones on its breaches, and never of one that
//! says needs action: that is for the person who marks this breach. So a check is not accepted as a whole before that is done.
//!
//! **A breach that is gone.** The program can work out the breaches of the same log in a different way in a later version. A mark on one
//! that the check does not have now cannot be reached by any number, so it does not stop the check from being accepted. It stays in the
//! file, and `stale` shows it with what it said. A mark on the one breach that is left is not gone: that breach then has its number.

use std::path::Path;

use quarter_report::{Cell, Part, Table};
use serde_json::{json, Value};

use crate::day::{self, Answer, Day, Verdict, AIR, LIMITS, WHOLE};
use crate::day_out;
use crate::field::Args;

/// The file beside the logs and the limits.
pub const FILE: &str = "review.txt";
/// The name of the log for a check of all of them.
const ALL_LOGS: &str = "all flights";

pub const HELP: &str = "pilot review FOLDER [--limits FILE] [--json]
pilot review FOLDER --check 1,2 --accept REASON --by NAME
pilot review FOLDER --check 1,2 --action REASON --by NAME
pilot review FOLDER --check 1,2 --clear
  lists the checks of a folder that failed or were not checked, each with a number, and says how many a person has reviewed. A check that was beyond its limit more than once lists each breach too: --check 3.2 is breach 2 of check 3, and --check 3 is all of it. A check cannot be accepted as a whole while one of its breaches is marked as needing action: accept that breach or clear its mark first. A mark on a breach that the check does not have any more does not stop this: it stays in the file and is listed as one that does not count. --accept marks a check as accepted, --action as needing action, both with a reason, a name and the date of today. --clear takes the mark away. The marks are kept in FOLDER/review.txt. A mark changes no result: an accepted FAIL stays a FAIL. It is bound to the SHA-256 of the log, to the limit and to the result, and does not count any more when one of them changes.
  exit codes as `pilot flights`: 0 all passed, 3 a limit failed, 5 something was not checked, 2 bad input";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Accepted,
    Action,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self { Kind::Accepted => "accepted", Kind::Action => "needs action" }
    }
}

/// Which check a mark is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// For the reader only: a log with a new name is the same log.
    pub log: String,
    pub sha256: String,
    pub limit: String,
    pub channel: String,
    pub over: String,
    /// "FAIL 35.4°".
    pub result: String,
    /// One time beyond the limit, "12.300 s to 15.000 s, worst 35.4°". None: the whole check.
    pub breach: Option<String>,
    /// The breaches that the check has now. Only in the key of a whole check, from `key`: no part of what a mark
    /// is about, and empty in a mark that was read from the file.
    now: Vec<String>,
}

impl Key {
    pub fn same(&self, k: &Key) -> bool {
        self.same_check(k) && self.breach == k.breach
    }

    /// The same check, whichever of its breaches is meant.
    pub fn same_check(&self, k: &Key) -> bool {
        (&self.sha256, &self.limit, &self.channel, &self.over, &self.result) == (&k.sha256, &k.limit, &k.channel, &k.over, &k.result)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub key: Key,
    pub kind: Kind,
    pub by: String,
    pub date: String,
    pub reason: String,
}

/// On one line, with one space between two words.
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The hash of all logs of a folder together: that of their own hashes, sorted, one in a line. A log that was not read has none, so
/// its name stands there.
fn all_logs(d: &Day) -> String {
    let mut all: Vec<String> = d.files.iter().map(|f| if f.sha256.is_empty() { format!("{} was not read", f.name) } else { f.sha256.clone() }).collect();
    all.sort();
    all.dedup();
    quarter_report::sha256((all.join("\n") + "\n").as_bytes())
}

fn over(d: &Day) -> &'static str {
    if d.whole { WHOLE } else { AIR }
}

/// The key of a check as it is now.
pub fn key(d: &Day, v: &Verdict) -> Key {
    let l = &d.limits.all[v.limit];
    let found = v.value.map(|x| day_out::beside(x, [l.least, l.most], day_out::unit(d, v))).unwrap_or_default();
    let (log, sha256) = v.file.map_or_else(|| (ALL_LOGS.to_string(), all_logs(d)), |i| (d.files[i].name.clone(), d.files[i].sha256.clone()));
    // A limit that fits no flight has no channel, and an empty field cannot be told from one that is missing.
    let channel = day_out::place(d, v).pop().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "none".into());
    Key { log: flat(&log), sha256, limit: flat(&l.text), channel: flat(&channel), over: over(d).into(), result: flat(&format!("{} {found}", v.answer.word())), breach: None, now: times(d, v) }
}

/// Each breach of a check in words, in the order of time.
fn times(d: &Day, v: &Verdict) -> Vec<String> {
    let l = &d.limits.all[v.limit];
    v.crossings.iter().map(|c| {
        let worst = if c.worst.is_finite() { format!(", worst {}", day_out::beside(c.worst, [l.least, l.most], day_out::unit(d, v))) } else { String::new() };
        flat(&format!("{:.3} s to {:.3} s{worst}", c.from, c.to))
    }).collect()
}

/// The breaches of a check in the order of time, each with a key of its own. Empty for a check with fewer than two, where the mark on
/// the check says it all. But when the file has a mark on the one breach, it is listed, so that a number names it.
pub fn breaches(d: &Day, v: &Verdict) -> Vec<Key> {
    let mut whole = key(d, v);
    let now = std::mem::take(&mut whole.now);
    let one = now.len() < 2;
    now.into_iter().map(|b| Key { breach: Some(b), ..whole.clone() }).filter(|k| !one || marked(d, k).is_some()).collect()
}

// ---- The file ----

const FIELDS: [&str; 11] = ["log", "sha256", "limit", "channel", "over", "result", "breach", "mark", "by", "date", "reason"];

/// One mark from its lines. None when there are only notes in them.
fn block(lines: &[(usize, &str)]) -> Result<Option<Mark>, String> {
    let mut is: [Option<String>; 11] = Default::default();
    let mut first = None;
    for (n, l) in lines.iter().filter(|(_, l)| !l.trim_start().starts_with('#')) {
        first.get_or_insert(*n);
        let (name, value) = l.split_once(':').ok_or_else(|| format!("line {n}: write a name, a colon and a value, such as reason: seen by the observer"))?;
        let k = FIELDS.iter().position(|f| f.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("line {n}: \"{}\" is not one of {}", name.trim(), FIELDS.join(", ")))?;
        if is[k].replace(flat(value)).is_some() {
            return Err(format!("line {n}: \"{}\" stands twice in one mark. Leave an empty line between two marks", FIELDS[k]));
        }
    }
    let Some(n) = first else { return Ok(None) };
    // The only line that a mark can be without: then it is on the whole check. An empty one says neither.
    let breach = is[6].take();
    if breach.as_ref().is_some_and(String::is_empty) {
        return Err(format!("the mark at line {n} has an empty \"breach\". Delete that line for a mark on the whole check"));
    }
    let mut get = |k: usize| is[k].take().filter(|v| !v.is_empty()).ok_or_else(|| format!("the mark at line {n} has no \"{}\"", FIELDS[k]));
    let key = Key { log: get(0)?, sha256: get(1)?.to_ascii_lowercase(), limit: get(2)?, channel: get(3)?, over: get(4)?, result: get(5)?, breach, now: vec![] };
    if key.sha256.len() != 64 || !key.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("the mark at line {n} has no whole SHA-256"));
    }
    let word = get(7)?;
    let kind = [Kind::Accepted, Kind::Action].into_iter().find(|k| k.word().eq_ignore_ascii_case(&word)).ok_or_else(|| format!("the mark at line {n} is \"{word}\", and it can be accepted or needs action"))?;
    let (by, date, reason) = (get(8)?, get(9)?, get(10)?);
    if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
        return Err(format!("the mark at line {n} has no date such as 2026-12-24"));
    }
    Ok(Some(Mark { key, kind, by, date, reason }))
}

/// The lines between two empty ones, each with its number.
fn blocks(text: &str) -> Vec<Vec<(usize, &str)>> {
    let mut out: Vec<Vec<(usize, &str)>> = vec![vec![]];
    for (i, l) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if l.trim().is_empty() {
            out.push(vec![]);
        } else if let Some(b) = out.last_mut() {
            b.push((i + 1, l));
        }
    }
    out.retain(|b| !b.is_empty());
    out
}

/// Every mark of the file. One that is damaged is an error for all of it: nobody can say what it was.
pub fn read(text: &str) -> Result<Vec<Mark>, String> {
    blocks(text).iter().filter_map(|b| block(b).transpose()).collect()
}

pub fn write(m: &Mark) -> String {
    let k = &m.key;
    let is: [&str; 11] = [&k.log, &k.sha256, &k.limit, &k.channel, &k.over, &k.result, k.breach.as_deref().unwrap_or(""), m.kind.word(), &m.by, &m.date, &m.reason];
    FIELDS.iter().zip(is).filter(|(f, v)| **f != "breach" || !v.is_empty()).map(|(f, v)| format!("{f}: {v}\n")).collect()
}

/// The marks on single breaches of this check that say needs action. The last mark of a breach counts, when somebody wrote two by hand.
fn need_action<'a>(all: &'a [Mark], check: &Key) -> Vec<&'a Mark> {
    let last = |i: usize, m: &Mark| !all[i + 1..].iter().any(|x| x.key.same(&m.key));
    all.iter().enumerate().filter(|(i, m)| m.key.breach.is_some() && m.kind == Kind::Action && m.key.same_check(check) && last(*i, m)).map(|(_, m)| m).collect()
}

/// The file with this mark in place of the one for the same check or breach, or without it. A mark on a whole check takes the place of
/// those on its breaches too, but not of one that says needs action. Every other line stays.
pub fn with(text: &str, key: &Key, new: Option<&Mark>) -> Result<String, String> {
    let all = read(text)?;
    let stay = if key.breach.is_none() { need_action(&all, key) } else { vec![] };
    let mut out: Vec<String> = vec![];
    for b in blocks(text) {
        let gone = block(&b)?.is_some_and(|m| if key.breach.is_none() { m.key.same_check(key) && !stay.iter().any(|s| s.key.same(&m.key)) } else { m.key.same(key) });
        let kept: String = b.iter().filter(|(_, l)| !gone || l.trim_start().starts_with('#')).map(|(_, l)| format!("{l}\n")).collect();
        if !kept.is_empty() {
            out.push(kept);
        }
    }
    out.extend(new.map(write));
    Ok(out.join("\n"))
}

/// The marks beside the logs of a folder, or why they cannot be used. None when there is no such file.
pub fn load(folder: &Path) -> Option<Result<Vec<Mark>, String>> {
    match quarter_report::read_text(folder.join(FILE), crate::LARGEST_FILE) {
        Ok(t) => Some(read(&t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(Err(e.to_string())),
    }
}

/// The breaches that a whole check has now and that need action, without those that the person names beside it: these are meant. A mark on a
/// breach that is gone has no number to name it by, so it is left out here. It stays in the file.
fn not_named<'a>(all: &'a [Mark], k: &Key, keys: &[Key]) -> Vec<&'a Mark> {
    if k.breach.is_some() {
        return vec![];
    }
    need_action(all, k).into_iter().filter(|m| m.key.breach.as_ref().is_some_and(|b| k.now.contains(b)) && !keys.iter().any(|n| n.same(&m.key))).collect()
}

/// Why the whole check cannot be accepted: these breaches of it need action.
fn refused(k: &Key, left: &[&Mark]) -> String {
    let some: Vec<String> = left.iter().take(3).map(|m| format!("{} (marked by {})", m.key.breach.as_deref().unwrap_or(""), m.by)).collect();
    let more = if left.len() > 3 { format!("; and {} more", left.len() - 3) } else { String::new() };
    let (many, first) = if left.len() == 1 { ("1 breach is".to_string(), "Accept that breach or clear its mark first") } else { (format!("{} breaches are", left.len()), "Accept each of them or clear its mark first") };
    format!("{many} marked as needing action in {}, {}: {}{more}. {first}, then accept the whole check. The marks are in {FILE}", k.log, k.limit, some.join("; "))
}

/// Marks these checks in the file as it is now, all of them or none. A whole check is not accepted while a breach of it needs
/// action. `what`: the kind and the reason, or None to take the marks away.
pub fn save(folder: &Path, keys: &[Key], what: Option<(Kind, &str)>, by: &str) -> Result<(), String> {
    let by = flat(by);
    let what = what.map(|(k, r)| (k, flat(r)));
    if let Some((_, reason)) = &what {
        if reason.is_empty() {
            return Err("write a reason. A mark without one explains nothing".into());
        }
        if by.is_empty() {
            return Err("write the name of the person who reviewed it".into());
        }
    }
    if let Some(k) = keys.iter().find(|k| k.sha256.is_empty()) {
        return Err(format!("{} has no SHA-256, so no mark can be bound to it", k.log));
    }
    if keys.iter().any(|k| k.result.starts_with(Answer::Held.word())) {
        return Err("this check passed, so there is nothing to review".into());
    }
    let file = folder.join(FILE);
    let was = match quarter_report::read_text(&file, crate::LARGEST_FILE) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{FILE} cannot be read, so nothing was written: {e}")),
    };
    let damaged = |e: String| format!("{FILE} cannot be read, so nothing was written: {e}");
    let before = read(&was).map_err(damaged)?;
    if matches!(&what, Some((Kind::Accepted, _))) {
        if let Some((k, left)) = keys.iter().map(|k| (k, not_named(&before, k, keys))).find(|x| !x.1.is_empty()) {
            return Err(refused(k, &left));
        }
    }
    let mut text = was.clone();
    for k in keys {
        let new = what.as_ref().map(|(kind, reason)| Mark { key: k.clone(), kind: *kind, by: by.clone(), date: quarter_report::today(), reason: reason.clone() });
        text = with(&text, k, new.as_ref()).map_err(damaged)?;
    }
    if text == was {
        if what.is_none() && keys.iter().any(|k| !not_named(&before, k, keys).is_empty()) {
            return Err("the marks that say needs action are on single breaches of this check. Clear each of them on its breach".into());
        }
        if what.is_none() && keys.iter().any(|k| k.breach.is_none() && !need_action(&before, k).is_empty()) {
            return Err(format!("the marks that are left are on breaches that this check does not have any more. They do not count, and they stay in {FILE} as the record"));
        }
        // The mark on the whole check would go on counting for the breach, so silence would be misread.
        return if what.is_none() && keys.iter().any(|k| k.breach.is_some()) { Err("this breach has no mark of its own. A mark on the whole check is taken away on the check".into()) } else { Ok(()) };
    }
    quarter_link::whole(&file, &text).map_err(|e| format!("{FILE} was not written: {e}"))
}

// ---- What counts ----

/// The mark in the file for just this check or this breach.
pub fn marked<'a>(d: &'a Day, k: &Key) -> Option<&'a Mark> {
    let Some(Ok(all)) = &d.review else { return None };
    // The last one in the file, when somebody wrote two by hand.
    all.iter().rev().find(|m| m.key.same(k))
}

/// The mark of a whole check. None for one that passed: it needs none, and a mark of before is not about it.
pub fn of<'a>(d: &'a Day, v: &Verdict) -> Option<&'a Mark> {
    if v.answer == Answer::Held || !begun(d) { None } else { marked(d, &key(d, v)) }
}

/// Whether there is any mark at all. Without one the keys need not be worked out.
fn begun(d: &Day) -> bool {
    matches!(&d.review, Some(Ok(all)) if !all.is_empty())
}

/// The breaches of a check that have a mark of their own, with their numbers from 1, and how many breaches there are.
fn single<'a>(d: &'a Day, v: &Verdict) -> (Vec<(usize, &'a Mark)>, usize) {
    if v.answer == Answer::Held || !begun(d) {
        return (vec![], 0);
    }
    let all = breaches(d, v);
    (all.iter().enumerate().filter_map(|(i, k)| Some((i + 1, marked(d, k)?))).collect(), all.len())
}

/// How a check stands: whether all of it was reviewed, and whether something in it needs action.
fn stands(d: &Day, v: &Verdict) -> (bool, bool) {
    let (whole, (own, n)) = (of(d, v), single(d, v));
    let action = whole.into_iter().chain(own.iter().map(|(_, m)| *m)).any(|m| m.kind == Kind::Action);
    (whole.is_some() || n > 0 && own.len() == n, action)
}

/// "Accepted by Ana Ruiz on 2026-12-24: a gust in the landing". Without the point.
fn one(m: &Mark) -> String {
    let how = match m.kind { Kind::Accepted => "Accepted by", Kind::Action => "Needs action, marked by" };
    format!("{how} {} on {}: {}", m.by, m.date, m.reason.trim_end_matches('.'))
}

/// "Accepted by Ana Ruiz on 2026-12-24: a gust in the landing." With marks on single breaches, each of them and how many are left.
/// Empty without a mark.
pub fn says(d: &Day, v: &Verdict) -> String {
    let (whole, (own, n)) = (of(d, v), single(d, v));
    let mut out: Vec<String> = whole.map(|m| format!("{}.", one(m))).into_iter().collect();
    out.extend(own.iter().map(|(i, m)| format!("Breach {i} of {n} ({}): {}.", m.key.breach.as_deref().unwrap_or(""), one(m))));
    if whole.is_none() && !own.is_empty() && own.len() < n {
        out.push(format!("{} of {n} breaches not reviewed.", n - own.len()));
    }
    out.join(" ")
}

/// Why a check is open, and what a person said of it after that.
pub fn why(d: &Day, v: &Verdict) -> String {
    let (why, says) = (v.answer.why(), says(d, v));
    if says.is_empty() { why.to_string() } else { format!("{}. {says}", why.trim_end_matches('.')) }
}

/// The checks that a person has to look at, in the order of the lists: what failed and what was not checked. A copy of a log has none
/// of its own.
pub fn to_review(d: &Day) -> Vec<usize> {
    day_out::order(d).into_iter().filter(|i| d.verdicts[*i].answer != Answer::Held && !day_out::twin(d, &d.verdicts[*i])).collect()
}

/// How many checks there are to review, how many of them were reviewed whole, and how many need action, also with only one of their
/// breaches marked so.
pub fn count(d: &Day) -> (usize, usize, usize) {
    let all = to_review(d);
    let how: Vec<(bool, bool)> = all.iter().map(|i| stands(d, &d.verdicts[*i])).collect();
    (all.len(), how.iter().filter(|h| h.0).count(), how.iter().filter(|h| h.1).count())
}

/// "7 of 20 reviewed, 2 need action."
pub fn sentence(d: &Day) -> String {
    match count(d) {
        (0, ..) => "Nothing to review.".into(),
        (all, done, 0) => format!("{done} of {all} reviewed."),
        (all, done, 1) => format!("{done} of {all} reviewed, 1 needs action."),
        (all, done, n) => format!("{done} of {all} reviewed, {n} need action."),
    }
}

/// The same for a page that has other things to say too: empty while nobody has begun a review.
pub fn in_line(d: &Day) -> String {
    match &d.review {
        Some(Ok(all)) if !all.is_empty() => format!(" {}", sentence(d)),
        Some(Err(_)) => format!(" The marks in {FILE} were not used."),
        _ => String::new(),
    }
}

/// The marks that are about no check of now, each with the reason, and why the file was not used.
pub fn stale(d: &Day) -> Vec<String> {
    let all = match &d.review {
        None => return vec![],
        Some(Err(e)) => return vec![format!("{FILE} was not used: {}.", e.trim_end_matches('.'))],
        Some(Ok(all)) => all,
    };
    let now: Vec<Key> = d.verdicts.iter().flat_map(|v| std::iter::once(key(d, v)).chain(breaches(d, v))).collect();
    let together = all_logs(d);
    all.iter().filter(|m| !now.iter().any(|k| k.same(&m.key))).map(|m| {
        let k = &m.key;
        let why = if k.sha256 != together && !d.files.iter().any(|f| f.sha256 == k.sha256) {
            match k.log.as_str() {
                ALL_LOGS => "the logs of the folder are not the same any more".to_string(),
                n if d.files.iter().any(|f| flat(&f.name) == n) => "the log is not the same file any more".into(),
                _ => "the log is not in the folder any more".into(),
            }
        } else if !d.limits.all.iter().any(|l| flat(&l.text) == k.limit) {
            "the limit is not in the limits any more".into()
        } else if k.over != over(d) {
            format!("the limits are checked {} now", over(d))
        } else if now.iter().any(|x| x.same_check(k)) {
            "the check does not have this breach any more".into()
        } else if let Some(x) = now.iter().find(|x| (&x.sha256, &x.limit, &x.channel) == (&k.sha256, &k.limit, &k.channel)) {
            format!("the result is {} now, and it was {}", x.result, k.result)
        } else {
            "this check is not made any more".into()
        };
        let breach = k.breach.as_ref().map_or(String::new(), |b| format!(", breach {b}"));
        // Somebody asked for something here, and the check can be accepted without it now. So the reader gets the words of it too.
        let said = if m.kind == Kind::Action && k.breach.is_some() { format!(" It said: {}. It does not stop Accept on the whole check, and it stays in {FILE}.", m.reason.trim_end_matches('.')) } else { String::new() };
        format!("A mark does not count any more: {}, {}{breach}, {} by {} on {}. The reason: {why}.{said}", k.log, k.limit, m.kind.word(), m.by, m.date)
    }).collect()
}

// ---- What is shown ----

/// The table of the review for the report. Nothing while nobody has begun one.
pub fn parts(d: &Day) -> Vec<Part> {
    if d.review.is_none() {
        return vec![];
    }
    let all = day_out::verdicts(d);
    let rows: Vec<Vec<Cell>> = to_review(d).into_iter().flat_map(|i| {
        let v = &d.verdicts[i];
        let (x, m, (own, n)) = (&all[i], of(d, v), single(d, v));
        let log = if x.place[0].is_empty() { ALL_LOGS } else { x.place[0].as_str() };
        let row = |result: String, m: Option<&Mark>, bare: String| -> Vec<Cell> {
            let of = |f: fn(&Mark) -> &str| m.map_or(Cell::Empty, |m| f(m).into());
            vec![log.into(), x.place[1].as_str().into(), d.limits.all[v.limit].text.as_str().into(), result.into(), m.map_or(bare, |m| m.kind.word().to_string()).into(), of(|m| m.by.as_str()), of(|m| m.date.as_str()), of(|m| m.reason.as_str())]
        };
        // The check first, then each of its breaches that has a mark of its own.
        let bare = if own.is_empty() { "not reviewed".to_string() } else { format!("{} of {n} breaches reviewed", own.len()) };
        let word = x.answer.word();
        std::iter::once(row(format!("{word} {}", x.found).trim().to_string(), m, bare))
            .chain(own.iter().map(|(k, m)| row(format!("{word}, breach {k} of {n}: {}", m.key.breach.as_deref().unwrap_or("")), Some(*m), String::new())))
            .collect::<Vec<_>>()
    }).collect();
    let mut out = vec![];
    if !rows.is_empty() {
        out.push(Part::Table(Table { title: "Review of what failed and what was not checked".into(), head: ["Flight", "Channel", "Limit", "Result", "Mark", "By", "Date", "Reason"].map(String::from).to_vec(), rows }));
        out.push(Part::Text(format!("{} A mark changes no result: a FAIL that was accepted is still a FAIL.", sentence(d))));
    }
    let stale = stale(d);
    if !stale.is_empty() {
        out.push(Part::List(stale));
    }
    out
}

fn json_mark(m: &Mark) -> Value {
    json!({"mark": m.kind.word(), "by": m.by, "date": m.date, "reason": m.reason})
}

/// The mark on the whole check, and under "breaches" those on single ones. Null without any.
pub fn json_of(d: &Day, v: &Verdict) -> Value {
    let own: Vec<Value> = single(d, v).0.iter().map(|(i, m)| {
        let mut j = json_mark(m);
        j["breach"] = (*i).into();
        j["times"] = m.key.breach.as_deref().unwrap_or("").into();
        j
    }).collect();
    let mut out = of(d, v).map_or(Value::Null, json_mark);
    if !own.is_empty() {
        out["breaches"] = own.into();
    }
    out
}

pub fn json(d: &Day) -> Value {
    let (all, done, action) = count(d);
    json!({"to_review": all, "reviewed": done, "need_action": action, "says": sentence(d), "do_not_count": stale(d)})
}

// ---- The command ----

/// More breaches of one check than this are only counted in the list.
const FEW: usize = 20;

/// The key for a number of the list: "3" is check 3, and "3.2" its breach 2.
fn numbered(d: &Day, there: &[usize], n: &str) -> Result<Key, String> {
    let (check, breach) = n.split_once('.').map_or((n, None), |(c, b)| (c, Some(b)));
    let nth = |n: &str| n.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    let v = nth(check).and_then(|i| there.get(i)).map(|i| &d.verdicts[*i]).ok_or_else(|| format!("there is no check {n}. There are {} to review", there.len()))?;
    let Some(breach) = breach else { return Ok(key(d, v)) };
    let all = breaches(d, v);
    if all.is_empty() {
        return Err(format!("check {check} has no list of breaches. Mark the check itself: --check {check}"));
    }
    nth(breach).and_then(|i| all.get(i)).cloned().ok_or_else(|| format!("check {check} has no breach {breach}. It has {}", all.len()))
}

/// The checks with their numbers.
fn words(d: &Day) -> String {
    let all = day_out::verdicts(d);
    let mut out = sentence(d) + "\n";
    for (n, i) in to_review(d).into_iter().enumerate() {
        let (x, v) = (&all[i], &d.verdicts[i]);
        let log = if x.place[0].is_empty() { ALL_LOGS } else { x.place[0].as_str() };
        out += &format!("{:>4}  {:<11}  {log}  {}  {}\n", n + 1, x.answer.word(), x.place[1], [x.found.as_str(), "limit", &d.limits.all[v.limit].text].join(" ").trim());
        let says = says(d, v);
        out += &format!("      {}\n", if says.is_empty() { "Not reviewed." } else { &says });
        let single = breaches(d, v);
        for (i, k) in single.iter().enumerate().take(FEW) {
            out += &format!("      {}.{}  breach {}\n", n + 1, i + 1, k.breach.as_deref().unwrap_or(""));
        }
        if single.len() > FEW {
            out += &format!("      and {} more, to {}.{}. --json lists them all.\n", single.len() - FEW, n + 1, single.len());
        }
    }
    stale(d).iter().for_each(|s| out += &format!("{s}\n"));
    out
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--limits", "--check", "--accept", "--action", "--by"], &["--clear", "--json"])?;
    let given = a.file("review needs a folder")?;
    let folder = std::path::absolute(given).map_err(|e| format!("{given}: {e}"))?;
    let limits = match a.one("--limits")? {
        Some(f) => Some(std::path::PathBuf::from(f)),
        None => Some(folder.join(LIMITS)).filter(|f| f.exists()),
    };
    let limits = limits.ok_or_else(|| format!("there is no {LIMITS} in {}, so nothing was checked and there is nothing to review", folder.display()))?;
    let held = quarter_report::read_text(&limits, crate::LARGEST_FILE).map_err(|e| e.to_string()).and_then(|t| day::limits(&t)).map_err(|e| format!("{} cannot be used, so nothing was checked:\n{e}", limits.display()))?;
    let what = match (a.one("--accept")?, a.one("--action")?, a.has("--clear")) {
        (Some(r), None, false) => Some(Some((Kind::Accepted, r))),
        (None, Some(r), false) => Some(Some((Kind::Action, r))),
        (None, None, true) => Some(None),
        (None, None, false) => None,
        _ => return Err("give one of --accept, --action and --clear".into()),
    };
    let checks: Vec<&str> = a.all("--check").into_iter().flat_map(|c| c.split(',')).map(str::trim).filter(|c| !c.is_empty()).collect();
    let by = a.one("--by")?;
    if what.is_none() && (!checks.is_empty() || by.is_some()) {
        return Err("say what to write: --accept REASON, --action REASON or --clear".into());
    }
    let mut d = day::day(&folder, held)?;
    if let Some(what) = what {
        if checks.is_empty() {
            return Err("say which check with --check N. The numbers are those of pilot review FOLDER".into());
        }
        let there = to_review(&d);
        let keys = checks.iter().map(|n| numbered(&d, &there, n)).collect::<Result<Vec<_>, String>>()?;
        save(&folder, &keys, what, by.unwrap_or(""))?;
        d.review = load(&folder);
    }
    let code = match d.exit() { 0 if d.verdicts.is_empty() => 5, e => e };
    if a.has("--json") {
        let all = day_out::verdicts(&d);
        let rows: Vec<Value> = to_review(&d).into_iter().enumerate().map(|(n, i)| {
            let (x, v) = (&all[i], &d.verdicts[i]);
            json!({"number": n + 1, "file": x.place[0], "channel": x.place[1], "limit": d.limits.all[v.limit].text, "verdict": x.answer.word(), "found": x.found, "why": x.answer.why(), "sha256": key(&d, v).sha256, "breaches": breaches(&d, v).iter().map(|k| k.breach.clone()).collect::<Vec<_>>(), "review": json_of(&d, v)})
        }).collect();
        println!("{:#}", json!({"review": json(&d), "checks": rows, "exit_code": code}));
    } else {
        print!("{}", words(&d));
    }
    Ok(code)
}
