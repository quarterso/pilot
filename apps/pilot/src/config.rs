//! The settings of a vehicle, held against a baseline: what changed between the tested set and this flight, and whether any
//! setting that must not change did. The list is plain text beside the log, so that Git shows who changed it:
//!
//! ```text
//! # config.txt, beside the log
//! Must not change: FS_THR_ENABLE, BATT_FS_*, COM_RC_LOSS_T
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! A name is a setting; a name that ends in * (or in _) stands for every setting that begins so. The baseline is a parameter
//! file (`--baseline tested.params`) in the form params.rs reads. The log's settings are the
//! ones it recorded when it began; those changed while it ran are held against it as well.
//!
//! Only what the log recorded is known. A setting that the baseline has and the log has not is Not checked, never unchanged:
//! it may have been removed, renamed or never logged, and Pilot does not guess which. After a firmware update names and scales
//! may move: Pilot lists the names that are new, gone and changed, and never pairs a gone name with a new one.
//! The .params and .param formats are NOT sourced: no vendor page for them was opened. The tests use hand-made text, so the read is
//! held against that text only, not against a file an autopilot or ground station wrote.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::log::{FlightLog, Setting};
use crate::params::{self, Params};
use crate::signoff::{self, Names};
use crate::step::ROLES;
use crate::vehicle::{Book, Change, Did};

pub const FILE: &str = "config.txt";

pub const FIRST: &str = "# Settings that must not change from the tested baseline. Names, or a beginning with * after it (BATT_FS_*).\n# PX4 and ArduPilot names differ: use the ones of your vehicle. These are examples.\nMust not change: COM_RC_LOSS_T, NAV_RCL_ACT, BAT_CRIT_THR\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub fixed: Vec<String>,
    pub names: Names,
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

fn is_prefix(entry: &str) -> bool {
    entry.ends_with('*') || entry.ends_with('_')
}

fn fits(entry: &str, name: &str) -> bool {
    if is_prefix(entry) { name.starts_with(entry.trim_end_matches('*')) } else { name == entry }
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a setting must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { fixed: vec![], names: signoff::read_as(&ROLES, text) };
    for (i, raw) in text.lines().enumerate() {
        let at = |m: String| format!("line {}: {m}", i + 1);
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.split(" #").next().unwrap_or(line).trim();
        if role_of(line) {
            continue;
        }
        match line.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v)) {
            Some((k, v)) if k == "must not change" => {
                for e in v.split(|c: char| c == ',' || c.is_whitespace()).filter(|e| !e.is_empty()) {
                    let body = e.trim_end_matches('*');
                    let ok = !body.is_empty() && e.len() <= 33 && body.starts_with(|c: char| c.is_ascii_uppercase()) && body.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') && e.matches('*').count() <= 1;
                    if !ok {
                        return Err(at(format!("\"{e}\" is no setting name. Write NAME, or BEGINNING* for all that begin so")));
                    }
                    if !s.fixed.iter().any(|x| x == e) {
                        s.fixed.push(e.to_string());
                    }
                }
            }
            _ => return Err(at(format!("cannot read \"{line}\". A line is written as: Must not change: NAME, BEGINNING*"))),
        }
    }
    if s.fixed.is_empty() {
        return Err("it names no setting. Write a line such as: Must not change: COM_RC_LOSS_T".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// What differs between a baseline and the settings a log began with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diff {
    /// Name, baseline, log.
    pub changed: Vec<(String, f64, f64)>,
    /// In the log only.
    pub new: Vec<(String, f64)>,
    /// In the baseline only.
    pub gone: Vec<(String, f64)>,
    pub same: usize,
}

pub fn diff(base: &Params, log: &Params) -> Diff {
    let mut d = Diff::default();
    for (n, a, b) in params::changes(base, log) {
        match (a, b) {
            (Some(a), Some(b)) => d.changed.push((n, a, b)),
            (Some(a), None) => d.gone.push((n, a)),
            (None, Some(b)) => d.new.push((n, b)),
            (None, None) => {}
        }
    }
    d.same = base.keys().filter(|k| log.contains_key(*k)).count() - d.changed.len();
    d
}

/// Settings changed while the log ran, leaving out those that only came back to the same number as a float holds it.
fn during(log: &FlightLog) -> Vec<&Setting> {
    log.changed.iter().filter(|c| !params::same(c.from, c.to)).collect()
}

fn num(v: f64) -> String {
    let f = v as f32;
    if f64::from(f) == v { format!("{f}") } else { format!("{v}") }
}

/// The software the log says it was made by.
pub fn firmware(log: &FlightLog) -> String {
    if let Some(f) = log.info.get("firmware") {
        return f.clone();
    }
    let rel = log.info.get("ver_sw_release").and_then(|v| v.parse::<f64>().ok()).map(|v| v as u32).filter(|v| *v > 0);
    let sw = log.info.get("ver_sw").filter(|s| !s.is_empty());
    match (log.stack, rel, sw) {
        (s, Some(v), _) if !s.is_empty() => format!("{s} {}.{}.{}", v >> 24, v >> 16 & 255, v >> 8 & 255),
        (s, None, Some(h)) if !s.is_empty() => format!("{s} build {h}"),
        ("", _, _) => "not known".into(),
        (s, _, _) => format!("{s}, version not recorded"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub baseline: Option<(String, Params)>,
    pub diff: Option<Diff>,
    pub firmware: String,
    pub during: Vec<Setting>,
    pub verdicts: Vec<Verdict>,
}

fn verdict(place: &str, found: String, answer: Answer) -> Verdict {
    Verdict { place: vec![place.into()], what: "Must not change".into(), value: None, found, least: None, most: None, unit: String::new(), answer }
}

/// One setting that must not change, held against the baseline and the log.
fn judge(name: &str, base: Option<&Params>, log: &FlightLog, moved: &[&Setting]) -> Verdict {
    let mine: Vec<&&Setting> = moved.iter().filter(|c| c.name == name).collect();
    let start = log.params.get(name).copied();
    if let Some(c) = mine.first() {
        let more = if mine.len() > 1 { format!(" and {} more times", mine.len() - 1) } else { String::new() };
        return verdict(name, format!("changed in the log: {} to {} at {} s{more}", num(c.from), num(c.to), num((c.t * 1e3).round() / 1e3)), Answer::Crossed);
    }
    let shown = start.map_or(String::new(), num);
    match (base, start) {
        (None, _) => verdict(name, shown, Answer::NotChecked("no baseline was given, so a change from it cannot be told".into())),
        (Some(b), s) => match (b.get(name).copied(), s) {
            (Some(a), Some(s)) if params::same(a, s) => verdict(name, num(s), Answer::Held),
            (Some(a), Some(s)) => verdict(name, format!("was {} now {}", num(a), num(s)), Answer::Crossed),
            (Some(a), None) => verdict(name, format!("baseline {}", num(a)), Answer::NotChecked("the baseline has it and the log does not: removed, renamed or never logged. Pilot does not guess which".into())),
            (None, Some(s)) => verdict(name, num(s), Answer::NotChecked("the baseline does not have it: it is new in this log. Pilot does not guess a renaming".into())),
            (None, None) => verdict(name, String::new(), Answer::NotChecked("neither the baseline nor the log has it".into())),
        },
    }
}

pub fn run(spec: &Spec, log: &FlightLog, base: Option<(String, Params)>) -> Done {
    let moved = during(log);
    let b = base.as_ref().map(|b| &b.1);
    let mut verdicts = vec![];
    for e in &spec.fixed {
        let mut names: std::collections::BTreeSet<&str> = log.params.keys().map(String::as_str).chain(moved.iter().map(|c| c.name.as_str())).chain(b.into_iter().flat_map(|p| p.keys().map(String::as_str))).collect();
        names.retain(|n| fits(e, n));
        if names.is_empty() {
            verdicts.push(verdict(e, String::new(), Answer::NotChecked(format!("no setting {} in the baseline or the log", if is_prefix(e) { "begins so" } else { "has this name" }))));
        }
        verdicts.extend(names.into_iter().map(|n| judge(n, b, log, &moved)));
    }
    Done { diff: b.map(|b| diff(b, &log.params)), baseline: base, firmware: firmware(log), during: moved.into_iter().cloned().collect(), verdicts }
}

/// The setting in the last row of a baseline, when that row has no line end: 6.55 can be cut to 6.5 there.
fn last_row(text: &str) -> Option<String> {
    params::cut_reason(text)?;
    // A note behind the value shows that the value is whole.
    let row = text.lines().last().filter(|l| !l.contains('#'))?.trim();
    let words: Vec<&str> = row.split(|c: char| c == ',' || c == '=' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    // In the five columns of QGroundControl only the type is last, and it is not used here.
    (words.len() == 2).then(|| words[0].to_string())
}

/// What did not change, as far as was read, is Not checked when the baseline may be cut in it or the log has holes: a change
/// of it while the log ran can be in one of them.
fn doubt(verdicts: &mut [Verdict], log: &FlightLog, last: Option<&str>) {
    let holes = if !log.gaps.is_empty() {
        Some(format!("the log has {} dropout(s), so a change of it may be missing", log.gaps.len()))
    } else if log.torn > 0 {
        Some(format!("{} bytes of the log are damaged, so a change of it may be missing", log.torn))
    } else {
        None
    };
    for v in verdicts.iter_mut().filter(|v| v.answer == Answer::Held) {
        if last.is_some_and(|n| v.place[0] == n) {
            v.answer = Answer::NotChecked("the last line of the baseline has no line end, so its value may be cut".into());
        } else if let Some(why) = &holes {
            v.answer = Answer::NotChecked(why.clone());
        }
    }
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Settings that must not change".into(),
        head: ["Setting", "Check", "Found", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place[0].clone()), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(result)]
            })
            .collect(),
    }
}

const SHOWN: usize = 200;

/// Every difference from the baseline, as rows. More than SHOWN are cut from the table and counted in its title.
pub fn changes_table(d: &Diff) -> Table {
    let mut rows: Vec<Vec<Cell>> = vec![];
    let mut row = |n: &str, a: Option<f64>, b: Option<f64>, kind: &str| rows.push(vec![Cell::from(n.to_string()), Cell::from(a.map_or("-".into(), num)), Cell::from(b.map_or("-".into(), num)), Cell::from(kind)]);
    d.changed.iter().for_each(|(n, a, b)| row(n, Some(*a), Some(*b), "changed"));
    d.new.iter().for_each(|(n, b)| row(n, None, Some(*b), "new in the log"));
    d.gone.iter().for_each(|(n, a)| row(n, Some(*a), None, "not in the log"));
    let all = rows.len();
    rows.truncate(SHOWN);
    Table { title: if all > SHOWN { format!("Differences from the baseline: {SHOWN} of {all} shown, all are in the json") } else { "Differences from the baseline".into() }, head: ["Setting", "Baseline", "Log", "Kind"].map(String::from).to_vec(), rows }
}

pub fn during_table(s: &[Setting]) -> Table {
    Table { title: "Changed while the log ran".into(), head: ["Setting", "From", "To", "At"].map(String::from).to_vec(), rows: s.iter().take(SHOWN).map(|c| vec![Cell::from(c.name.clone()), Cell::from(num(c.from)), Cell::from(num(c.to)), Cell::from(format!("{} s", num((c.t * 1e3).round() / 1e3)))]).collect() }
}

pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

pub fn report(spec: &Spec, done: &Done, sources: Vec<Source>, company: &str, title: &str) -> Report {
    let mut r = Report {
        title: format!("{title}: configuration"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Setting".into()],
        verdicts: done.verdicts.clone(),
        margins: false,
        sources,
        last_word: "This compares the settings the log recorded with a baseline file. It does not say that the settings are right, only that they are or are not the ones that were tested. The decision to fly again is for the engineer.".into(),
        how: vec![
            "The settings of the log are those it recorded when it began, and those changed while it ran. A setting that must not change is held (PASS) when it is the same number as in the baseline and was not changed in the log, to the precision of a single float, and FAIL otherwise.".into(),
            "A setting that the baseline has and the log has not is Not checked, never unchanged: the log holds only what the logger recorded. After a firmware update a setting may be renamed or rescaled. Pilot lists names that are new, gone and changed, and does not pair them.".into(),
            "With no baseline file nothing can be told to differ from it: those lines are Not checked. A setting changed while the log ran is a FAIL whatever the baseline says.".into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = match &done.diff {
        Some(d) => format!("{} changed, {} new in the log, {} not in the log, {} the same.", d.changed.len(), d.new.len(), d.gone.len(), d.same),
        None => "No baseline was given.".into(),
    };
    r.settings = vec![("Firmware".into(), done.firmware.clone())];
    if let Some((n, p)) = &done.baseline {
        r.settings.push(("Baseline".into(), format!("{n}: {} settings", p.len())));
    }
    r.parts.push(Part::Table(table(&r.verdicts)));
    if let Some(d) = done.diff.as_ref().filter(|d| !d.changed.is_empty() || !d.new.is_empty() || !d.gone.is_empty()) {
        r.parts.push(Part::Table(changes_table(d)));
    }
    if !done.during.is_empty() {
        r.parts.push(Part::Table(during_table(&done.during)));
    }
    r.parts.push(Part::Sheet(Table {
        title: "Sign-off".into(),
        head: ["Role", "Name", "Signature", "Date"].map(String::from).to_vec(),
        rows: ROLES.iter().zip(&spec.names).map(|(role, (name, date))| vec![Cell::from(*role), Cell::from(name.as_str()), Cell::Empty, Cell::from(date.as_str())]).collect(),
    }));
    r
}

/// The report of a log, a baseline (name and bytes) and the file, as the page, the window and the command make it.
pub fn make(log: &FlightLog, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, baseline: Option<(&str, &[u8])>, company: &str) -> Result<(Spec, Done, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let mut sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let mut last = None;
    let base = match baseline {
        Some((n, b)) => {
            let t = std::str::from_utf8(b).map_err(|_| format!("{n}: it is not text"))?;
            sources.push(Source { name: n.into(), sha256: quarter_report::sha256(b) });
            last = last_row(t);
            Some((n.to_string(), params::read(t).map_err(|e| format!("{n}: {e}"))?))
        }
        None => None,
    };
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    let made = |log: &FlightLog| -> Result<(Spec, Done, Report), String> {
        let mut done = run(&spec, log, base.clone());
        doubt(&mut done.verdicts, log, last.as_deref());
        let r = report(&spec, &done, sources.clone(), company, &title);
        Ok((spec.clone(), done, r))
    };
    // A file that ends in the middle of a message does not know what came after: a setting that did not change is Not checked.
    crate::log::mind_cut(log, table, |_, _, _, _| (false, false), made)
}

pub fn json(done: &Done, r: &Report) -> Value {
    let pair = |n: &str, a: Option<f64>, b: Option<f64>| json!({"name": n, "baseline": a, "log": b});
    json!({
        "result": r.result(),
        "headline": r.headline(),
        "exit": r.exit_code(),
        "firmware": done.firmware,
        "baseline": done.baseline.as_ref().map(|b| b.0.clone()),
        "changed": done.diff.as_ref().map(|d| d.changed.iter().map(|(n, a, b)| pair(n, Some(*a), Some(*b))).collect::<Vec<_>>()),
        "new_in_log": done.diff.as_ref().map(|d| d.new.iter().map(|(n, b)| pair(n, None, Some(*b))).collect::<Vec<_>>()),
        "not_in_log": done.diff.as_ref().map(|d| d.gone.iter().map(|(n, a)| pair(n, Some(*a), None)).collect::<Vec<_>>()),
        "changed_in_log": done.during.iter().map(|c| json!({"name": c.name, "from": c.from, "to": c.to, "at_s": c.t})).collect::<Vec<_>>(),
        "checks": r.verdicts.iter().map(|v| json!({"setting": v.place[0], "found": v.found, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}

/// The line the vehicle book keeps: the log, its software, and every value that differs from the baseline.
pub fn record(done: &Done, log_name: &str) -> Did {
    let mut what = format!("Configuration kept from {log_name} ({})", done.firmware);
    match &done.diff {
        Some(d) => {
            let items: Vec<String> = d.changed.iter().map(|(n, a, b)| format!("{n} {} to {}", num(*a), num(*b))).chain(d.new.iter().map(|(n, b)| format!("{n} new {}", num(*b)))).chain(d.gone.iter().map(|(n, a)| format!("{n} not in log, was {}", num(*a)))).collect();
            what += &if items.is_empty() { ": no difference from the baseline".to_string() } else { format!(": {}", items.join("; ")) };
        }
        None => what += ": no baseline given",
    }
    if !done.during.is_empty() {
        what += &format!(". Changed while it ran: {}", done.during.iter().map(|c| format!("{} {} to {}", c.name, num(c.from), num(c.to))).collect::<Vec<_>>().join("; "));
    }
    Did { when: quarter_report::today(), what }
}

/// The text of a vehicle book with the record added to it, or a new book. Nothing else in an old book is touched.
pub fn keep(book: Option<&str>, name: &str, did: Did) -> Result<String, String> {
    let text = book.map_or_else(|| Book::fresh(name), str::to_string);
    Book::change(&text, &Change::Did(did))
}
