//! A result of a test day that is kept, and what of it still counts later. A result is about these logs, these limits and this
//! version of Pilot. When one of them is another one now, the row that rests on it no longer counts, and the reason is said.
//! The file is plain text for Git. It is no signature: a person can change it.

use serde_json::{json, Value};

use crate::day::{Answer, Day};
use crate::day_out;

/// The name that the file has in the folder of a day.
pub const FILE: &str = "kept-result.json";
const NO_LIMIT: &str = "this limit is not in the limits any more";
const CHECKED: &str = "it was checked";
/// The kind of file, and its version.
const KIND: &str = "pilot-kept-result-1";

/// One check: the line of the limits, the log and the channel, and what came out.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub limit: String,
    /// Empty for a check over all flights.
    pub file: String,
    pub channel: String,
    pub answer: String,
    pub value: Option<f64>,
    pub found: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    pub version: String,
    pub whole: bool,
    /// Each log with its hash. The hash is empty for a log that could not be read.
    pub files: Vec<(String, String)>,
    pub rows: Vec<Row>,
}

/// One kept row and what is true of it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Told {
    pub row: Row,
    /// Why it no longer counts. Empty when it still does.
    pub why: Vec<String>,
    /// What the same check says now, when it is still made: the answer and the value.
    pub now: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Still {
    pub rows: Vec<Told>,
    /// Checks of now that the kept result does not have: the limit, the log and the answer.
    pub new: Vec<Row>,
    /// Logs of now that the kept result does not have.
    pub new_files: Vec<String>,
}

pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

fn rows(d: &Day) -> Vec<Row> {
    d.verdicts.iter().zip(day_out::verdicts(d)).map(|(v, x)| Row { limit: d.limits.all[v.limit].text.trim().into(), file: v.file.map(|f| d.files[f].name.clone()).unwrap_or_default(), channel: x.place[1].clone(), answer: x.answer.word().into(), value: v.value, found: x.found }).collect()
}

/// The result of a day, to keep. Nothing is kept of a day without checks, or with lines that could not be read: a person who
/// looks at it later would take it for the whole answer.
pub fn keep(d: &Day) -> Result<Kept, String> {
    if d.verdicts.is_empty() {
        return Err("there is no result to keep: nothing was checked".into());
    }
    if !d.unread.is_empty() {
        return Err("the result was not kept: some lines of the limits cannot be read".into());
    }
    Ok(Kept { version: version(), whole: d.whole, files: d.files.iter().map(|f| (f.name.clone(), if f.refused.is_some() { String::new() } else { f.sha256.clone() })).collect(), rows: rows(d) })
}

pub fn write(k: &Kept) -> String {
    let files: Vec<Value> = k.files.iter().map(|(n, h)| json!({"name": n, "sha256": h})).collect();
    let rows: Vec<Value> = k.rows.iter().map(|r| json!({"limit": r.limit, "file": r.file, "channel": r.channel, "answer": r.answer, "value": r.value, "found": r.found})).collect();
    format!("{:#}\n", json!({"kind": KIND, "pilot": k.version, "whole_log": k.whole, "files": files, "rows": rows}))
}

/// Reads the file back. A part that is missing or has another form is an error, never an empty answer.
pub fn read(text: &str) -> Result<Kept, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("this is not a kept result: {e}"))?;
    if v["kind"] != KIND {
        return Err("this is not a kept result of Pilot, or one of a newer Pilot".into());
    }
    let text = |v: &Value, k: &str| v[k].as_str().map(String::from).ok_or_else(|| format!("the kept result is damaged: \"{k}\" is missing"));
    let list = |k: &str| v[k].as_array().ok_or_else(|| format!("the kept result is damaged: \"{k}\" is missing"));
    let files = list("files")?.iter().map(|f| Ok((text(f, "name")?, text(f, "sha256")?))).collect::<Result<Vec<_>, String>>()?;
    let rows = list("rows")?.iter().map(|r| {
        let answer = text(r, "answer")?;
        if ![Answer::Held, Answer::Crossed, Answer::NotChecked(String::new())].iter().any(|a| a.word() == answer) {
            return Err(format!("the kept result is damaged: \"{answer}\" is no answer"));
        }
        let value = match &r["value"] { Value::Null => None, x => Some(x.as_f64().ok_or("the kept result is damaged: a value is no number")?) };
        Ok(Row { limit: text(r, "limit")?, file: text(r, "file")?, channel: text(r, "channel")?, answer, value, found: text(r, "found")? })
    }).collect::<Result<Vec<_>, String>>()?;
    if rows.is_empty() {
        return Err("the kept result is damaged: it has no checks".into());
    }
    if let Some(r) = rows.iter().find(|r| !r.file.is_empty() && !files.iter().any(|f| f.0 == r.file)) {
        return Err(format!("the kept result is damaged: {} is not in its list of logs", r.file));
    }
    Ok(Kept { version: text(&v, "pilot")?, whole: v["whole_log"].as_bool().ok_or("the kept result is damaged: \"whole_log\" is missing")?, files, rows })
}

/// The same number, but for the last digits that another computer may round in another way.
fn same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Holds a kept result against the day as it is now, which was read and checked anew.
pub fn still(k: &Kept, d: &Day) -> Still {
    let now = rows(d);
    let mut taken = vec![false; now.len()];
    let hash = |name: &str| d.files.iter().find(|f| f.name == name).map(|f| if f.refused.is_some() { "" } else { f.sha256.as_str() });
    // A log with a new name is the same log, when no log has the old name any more and one has its content.
    let name_now = |old: &str, sha: &str| -> Option<String> {
        if hash(old).is_some() { return Some(old.into()) }
        d.files.iter().find(|f| !sha.is_empty() && f.refused.is_none() && f.sha256 == sha && !k.files.iter().any(|(n, _)| *n == f.name)).map(|f| f.name.clone())
    };
    let sorted = |mut v: Vec<String>| { v.sort(); v };
    let same_logs = sorted(k.files.iter().map(|f| f.1.clone()).collect()) == sorted(d.files.iter().map(|f| if f.refused.is_some() { String::new() } else { f.sha256.clone() }).collect());
    let mut general = vec![];
    if k.version != version() {
        general.push(format!("{CHECKED} with Pilot {}, and this is {}", k.version, version()));
    }
    if k.whole != d.whole {
        let word = |whole: bool| if whole { "over the whole log" } else { "from takeoff to landing" };
        general.push(format!("{CHECKED} {}, and now it is {}", word(k.whole), word(d.whole)));
    }
    let told = k.rows.iter().map(|r| {
        let mut why = general.clone();
        let sha = k.files.iter().find(|f| f.0 == r.file).map_or("", |f| f.1.as_str());
        let name = if r.file.is_empty() { Some(String::new()) } else { name_now(&r.file, sha) };
        match &name {
            None => why.push("the log is not in the folder any more".into()),
            Some(n) if n.is_empty() => if !same_logs { why.push("the logs in the folder are not the same".into()) },
            Some(n) => match hash(n) {
                Some("") => why.push("the log cannot be read now".into()),
                Some(h) if h != sha => why.push("the log has changed".into()),
                _ => {}
            },
        }
        let has_limit = d.limits.all.iter().any(|l| l.text.trim() == r.limit);
        if !has_limit {
            why.push(NO_LIMIT.into());
        }
        // Two equal lines give two equal rows, so each row of now answers for one kept row only.
        let at = name.as_ref().and_then(|n| now.iter().enumerate().position(|(i, x)| !taken[i] && x.limit == r.limit && x.file == *n && x.channel == r.channel));
        let found = at.map(|i| { taken[i] = true; &now[i] });
        match found {
            // The log and the limit are there, and still this check is not made.
            None if why.is_empty() => why.push("this check is not made any more".into()),
            Some(x) if why.is_empty() && (x.answer != r.answer || !same(x.value, r.value)) => why.push("the same log and limit give another answer now".into()),
            _ => {}
        }
        Told { row: r.clone(), why, now: found.map(|x| (x.answer.clone(), x.found.clone())) }
    }).collect();
    let known: Vec<String> = k.files.iter().filter_map(|(n, sha)| name_now(n, sha)).collect();
    Still { rows: told, new: now.into_iter().zip(taken).filter(|(_, t)| !t).map(|(r, _)| r).collect(), new_files: d.files.iter().filter(|f| !known.contains(&f.name)).map(|f| f.name.clone()).collect() }
}

impl Still {
    pub fn gone(&self) -> usize {
        self.rows.iter().filter(|r| !r.why.is_empty()).count()
    }

    /// Everything of the kept result counts, and nothing is there now that it does not have.
    pub fn whole(&self) -> bool {
        self.gone() == 0 && self.new.is_empty() && self.new_files.is_empty()
    }

    /// A limit that fails now is 3, whatever was kept. Then 5 when the kept result is not the whole answer any more.
    pub fn exit(&self, d: &Day) -> i32 {
        match d.exit() { 3 => 3, _ if !self.whole() => 5, e => e }
    }

    pub fn sentence(&self) -> String {
        let (all, gone) = (self.rows.len(), self.gone());
        let checks = |n: usize| if n == 1 { "1 check".to_string() } else { format!("{n} checks") };
        let mut out = if gone == 0 { format!("The kept result still counts: {}.", checks(all)) } else { format!("{gone} of {} in the kept result no longer {}.", checks(all), if gone == 1 { "counts" } else { "count" }) };
        if !self.new.is_empty() {
            out += &format!(" {} of now {} not in it.", checks(self.new.len()), if self.new.len() == 1 { "is" } else { "are" });
        }
        if !self.new_files.is_empty() {
            out += &format!(" New {}: {}.", if self.new_files.len() == 1 { "log" } else { "logs" }, self.new_files.join(", "));
        }
        out
    }
}

/// The rows that no longer count, by reason: one changed log or one changed limit is one group, and not one for every check.
/// Each row has the words that tell it from the others of its group.
pub fn reasons(s: &Still) -> Vec<(String, Vec<(String, &Told)>)> {
    let mut out: Vec<(String, Vec<(String, &Told)>)> = vec![];
    for r in s.rows.iter().filter(|r| !r.why.is_empty()) {
        let log = if r.row.file.is_empty() { "all flights" } else { r.row.file.as_str() };
        let limit = r.row.limit.as_str();
        let why = r.why.join("; ");
        let (group, own) = if r.why.iter().all(|w| w == NO_LIMIT) {
            (format!("{limit}: {why}"), log.to_string())
        } else if r.why.iter().all(|w| w.starts_with(CHECKED)) {
            // About the whole result, so neither a log nor a limit is named.
            (format!("All checks: {why}"), format!("{log}: {limit}"))
        } else {
            (format!("{log}: {why}"), limit.to_string())
        };
        match out.iter_mut().find(|o| o.0 == group) {
            Some(o) => o.1.push((own, r)),
            None => out.push((group, vec![(own, r)])),
        }
    }
    out
}

/// What a row was and what it is now.
pub fn change(r: &Told) -> String {
    let say = |answer: &str, found: &str| if found.is_empty() { answer.to_string() } else { format!("{answer} {found}") };
    format!("was {}, now {}", say(&r.row.answer, &r.row.found), r.now.as_ref().map_or("not checked here".into(), |n| say(&n.0, &n.1)))
}

pub fn words(s: &Still) -> String {
    let mut out = s.sentence() + "\n";
    for (why, rows) in reasons(s) {
        out += &format!("\n{why}\n");
        rows.iter().for_each(|(own, r)| out += &format!("  {own}: {}\n", change(r)));
    }
    if !s.new.is_empty() {
        out += "\nNot in the kept result:\n";
        s.new.iter().for_each(|r| out += &format!("  {}: {}, {}\n", if r.file.is_empty() { "all flights" } else { &r.file }, r.limit, format!("{} {}", r.answer, r.found).trim_end()));
    }
    out
}

pub fn json(s: &Still) -> Value {
    json!({
        "sentence": s.sentence(),
        "counts": s.whole(),
        "rows": s.rows.iter().map(|r| json!({"limit": r.row.limit, "file": r.row.file, "channel": r.row.channel, "was": r.row.answer, "was_found": r.row.found, "now": r.now.as_ref().map(|n| &n.0), "now_found": r.now.as_ref().map(|n| &n.1), "counts": r.why.is_empty(), "why_not": r.why})).collect::<Vec<_>>(),
        "new": s.new.iter().map(|r| json!({"limit": r.limit, "file": r.file, "channel": r.channel, "answer": r.answer, "found": r.found})).collect::<Vec<_>>(),
        "new_files": s.new_files,
    })
}
