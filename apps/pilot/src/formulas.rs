//! `pilot derive LOG --let "NAME = FORMULA"` (row 26): signals of your own, worked out from those of a log.
//! `pilot find FOLDER --where "FORMULA > FORMULA"` (row 24): the flights of a folder in which something happened.

use std::path::Path;

use crate::calc::{self, num};
use crate::expr::{self, Node};
use crate::field::{self, Args, Dim};
use crate::log::{FlightLog, Series};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot derive LOG --let \"NAME = FORMULA\" [--let ...] [--script FILE] [--max-gap 1 s] [--out FILE.csv] [--time COLUMN] [--json]
  FORMULA: numbers, pi, + - * / ^, brackets, signal names (ATT.Roll; {a name with spaces}), earlier NAMEs, and abs sqrt sin cos tan asin acos atan atan2(y,x) min max hypot deg rad ln, and if(a > b, value, other value) with one of > >= < <=. sin and the others take radians: write sin(rad(x)) for degrees. No unit is converted.
  Along the time: deriv(x) for each second (the parabola through three samples), integral(x) over the seconds from its first value (blank after a gap, since what was added there is not known), lowpass(x, 0.2) a first order filter with that time constant in seconds, which comes later than x, mean(x, 1) the mean of the samples of the last 1 s. Nothing is worked out across a gap. Inside these four a yaw or heading of the log is counted on past a full turn; a heading that you make with atan2 is not, so its jump gives a false rate.
  --script: a text file with one NAME = FORMULA a line, # for a comment, and as its last line End: N with the number of formulas. It is read before the --let.
  The times are those of the first signal that the first formula names; other signals are read on a straight line between samples no farther apart than --max-gap (default 3 of their usual steps). A time where a value is missing is left blank and counted. A signal named as a yaw or heading is not read across a step of more than half a turn between two samples (180 by its unit, or when the log names none and a value is beyond 2 pi; pi otherwise). Topics of a recording that were not read are named under the answer.
  exit 0 every time has a value and the log is whole, 5 some are blank or the log is in doubt, 2 bad input";

pub const FIND_HELP: &str = "pilot find FOLDER --where \"FORMULA > FORMULA\" [--for 2 s] [--max-gap 1 s] [--json]
  the same formulas as `pilot derive`, with one of > >= < <=. Every log under the folder is asked: FOUND (when it first held, how often, and the longest), no, or not checked (a signal it lacks, a dropout, a cut or unreadable file). Topics of a recording that were not read are named beside the answer. --for: it must hold that long without a break. One sample that does not hold is no break, two in a row are.
  exit 0 every flight was answered, 5 some were not checked, 2 bad input";

/// The formulas of one log on one time base: the times, one column for each (NaN where there is no value), and whether the
/// base itself has a gap.
struct Table {
    t: Vec<f64>,
    cols: Vec<Vec<f64>>,
    gaps: usize,
    /// Signals that begin late or stop early, or have two different numbers at one time.
    short: Vec<String>,
}

impl Table {
    /// Its rows between two times.
    fn within(&self, from: f64, to: f64) -> Table {
        let keep: Vec<usize> = (0..self.t.len()).filter(|i| self.t[*i] >= from && self.t[*i] <= to).collect();
        let pick = |v: &[f64]| -> Vec<f64> { keep.iter().map(|i| v[*i]).collect() };
        Table { t: pick(&self.t), cols: self.cols.iter().map(|c| pick(c)).collect(), gaps: self.gaps, short: vec![] }
    }
}

fn work_out(log: &FlightLog, lets: &[(String, Node)], names: &[String], max_gap: Option<f64>) -> Result<Table, String> {
    enum Src<'a> {
        /// Its name, its samples, the longest step read across, and half a turn for a heading.
        Log(&'a str, &'a Series, f64, Option<f64>),
        Let(usize),
    }
    let mut src = vec![];
    for n in names {
        if let Some(k) = lets.iter().position(|l| l.0 == *n) {
            src.push(Src::Let(k));
        } else {
            let (key, s) = field::find(log, n)?;
            if s.t.windows(2).any(|w| w[1] <= w[0]) {
                return Err(format!("the times of \"{key}\" do not rise"));
            }
            let per = field::signal_unit(log, key, None).ok().filter(|u| u.dim == Some(Dim::Angle)).map(|u| u.per);
            src.push(Src::Log(key, s, max_gap.unwrap_or_else(|| usable::step_allowed(s)), usable::half_turn(key, s, per)));
        }
    }
    // The first signal of the log that is named gives the times.
    let (base, allowed) = src.iter().find_map(|s| if let Src::Log(_, s, g, _) = s { Some((&s.t, *g)) } else { None }).ok_or("the formulas name no signal of the log")?;
    let gaps = base.windows(2).filter(|w| w[1] - w[0] > allowed * (1. + 1e-9)).count();
    let mut short: Vec<String> = src.iter().filter_map(|s| if let Src::Log(key, s, _, _) = s { usable::short(log, key, s) } else { None }).collect();
    short.extend(src.iter().filter_map(|s| if let Src::Log(key, _, _, _) = s { usable::doubled(log, key) } else { None }));
    // The table does not end with the first signal: times of the log outside it are rows too, blank where nothing is known.
    let mut times = base.clone();
    if let (Some(&from), Some(&to)) = (base.first(), base.last()) {
        let outside = |t: &f64| *t < from - allowed || *t > to + allowed;
        for s in &src {
            if let Src::Log(_, s, _, _) = s {
                times.extend(s.t.iter().copied().filter(|t| outside(t)));
            }
        }
        if let Some((first, last)) = usable::extent(log) {
            times.extend([first, last].into_iter().filter(|t| outside(t)));
        }
        times.sort_by(f64::total_cmp);
        times.dedup();
    }
    // Each signal of the log at these times, and once more with its turns counted on.
    let known: Vec<Option<(Vec<f64>, Vec<f64>)>> = src
        .iter()
        .map(|s| match s {
            Src::Log(key, s, g, half) => {
                // A yaw rate is no heading: a large step of it is a step and no turn.
                let low = key.to_lowercase();
                let rate = ["rate", "speed", "spd", "vel", "acc", "gyr"].iter().any(|w| low.contains(w)) || field::signal_unit(log, key, None).is_ok_and(|u| u.dim != Some(Dim::Angle));
                let plain: Vec<f64> = times.iter().map(|t| usable::at(s, *t, *g, *half).unwrap_or(f64::NAN)).collect();
                let turned = turned(&plain, half.filter(|_| !rate));
                Some((plain, turned))
            }
            Src::Let(_) => None,
        })
        .collect();
    let mut cols: Vec<Vec<f64>> = vec![];
    let mut on: Vec<Vec<f64>> = vec![];
    for (_, node) in lets {
        // A formula names only those before it.
        let pick = |second: bool| -> Vec<&[f64]> {
            src.iter()
                .zip(&known)
                .map(|(s, k)| match (s, k) {
                    (Src::Let(j), _) => (if second { &on } else { &cols }).get(*j).map_or(&[][..], |c| c.as_slice()),
                    (_, Some(k)) => if second { k.1.as_slice() } else { k.0.as_slice() },
                    (_, None) => &[][..],
                })
                .collect()
        };
        let names = expr::Columns { plain: pick(false), turned: pick(true) };
        let work = |second: bool| -> Vec<f64> { expr::column(node, &names, second, &times, allowed).into_iter().map(|v| if v.is_finite() { v } else { f64::NAN }).collect() };
        let (one, two) = (work(false), work(true));
        cols.push(one);
        on.push(two);
    }
    Ok(Table { t: times, cols, gaps, short })
}

/// One signal of your own for the window: "NAME = FORMULA" as `pilot derive` reads it, from the signals of a log. Times where a
/// value is missing are left out.
pub fn signal(log: &FlightLog, line: &str) -> Result<(String, Series), String> {
    let (name, formula) = line.split_once('=').ok_or("write it as NAME = FORMULA, such as error = RATE.RDes - RATE.R")?;
    let name = name.trim();
    if name.is_empty() || !name.starts_with(|c: char| c.is_alphabetic() || c == '_') || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(format!("\"{name}\" is not a name of letters, digits and _"));
    }
    let mut names = vec![];
    let node = expr::parse(formula, &mut names)?;
    if names.iter().any(|n| n == name) {
        return Err(format!("{name} is calculated from itself"));
    }
    let table = work_out(log, &[(name.to_string(), node)], &names, None)?;
    let column = table.cols.first().ok_or("the formula gives nothing")?;
    let (t, v): (Vec<f64>, Vec<f64>) = table.t.iter().zip(column).filter(|(_, v)| v.is_finite()).map(|(t, v)| (*t, *v)).unzip();
    if t.is_empty() {
        return Err("the formula has a value at no time".into());
    }
    Ok((name.to_string(), Series { t, v }))
}

/// A heading that goes on past a full turn in place of jumping back. A hole starts it again, since the turns in it are not known.
fn turned(v: &[f64], half: Option<f64>) -> Vec<f64> {
    let Some(half) = half else { return v.to_vec() };
    let mut add = 0.;
    let mut out: Vec<f64> = Vec::with_capacity(v.len());
    for (i, x) in v.iter().enumerate() {
        if i > 0 && v[i - 1].is_finite() && x.is_finite() {
            let step = x - v[i - 1];
            if step.abs() > half {
                add -= 2. * half * step.signum();
            }
        } else {
            add = 0.;
        }
        out.push(x + add);
    }
    out
}

/// The formulas of a script, one a line, with the count at its end so that one that was cut is refused.
fn script(file: &str) -> Result<Vec<String>, String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let mut lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let end = lines.pop().and_then(|l| l.strip_prefix("End:")).and_then(|n| n.trim().parse::<usize>().ok()).ok_or_else(|| format!("{file}: the last line has to be End: N, with the number of formulas"))?;
    if end != lines.len() {
        return Err(format!("{file}: the End line says {end} formulas, and the file has {}", lines.len()));
    }
    Ok(lines.into_iter().map(String::from).collect())
}

fn gap_option(a: &Args) -> Result<Option<f64>, String> {
    a.q("--max-gap", &[Dim::Time])?.map(|q| field::positive(q, "--max-gap").map(|q| q.si)).transpose()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--let", "--script", "--max-gap", "--out", "--time"], &["--json"])?;
    let file = a.file("derive needs a log")?.to_string();
    let mut names = vec![];
    let mut lets: Vec<(String, Node)> = vec![];
    let mut all = match a.one("--script")? {
        Some(p) => script(p)?,
        None => vec![],
    };
    all.extend(a.all("--let").into_iter().map(String::from));
    for l in &all {
        let (name, formula) = l.split_once('=').ok_or_else(|| format!("write --let \"NAME = FORMULA\", not \"{l}\""))?;
        let name = name.trim();
        let word = !name.is_empty() && name.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        if !word || name == "pi" || lets.iter().any(|x| x.0 == name) {
            return Err(format!("\"{name}\" is not a new name of letters, digits and _"));
        }
        let before = names.len();
        let node = expr::parse(formula, &mut names)?;
        if names[before..].iter().any(|n| n == name) {
            return Err(format!("{name} is calculated from itself"));
        }
        lets.push((name.to_string(), node));
    }
    if lets.is_empty() {
        return Err("write at least one --let \"NAME = FORMULA\", or a --script with one".into());
    }
    // A name that is used before it is made would be read as a signal of the log, or as the later formula.
    let mut seen = vec![];
    for (name, node) in &lets {
        if let Some(late) = used(node).iter().find(|k| lets.iter().any(|l| l.0 == names[**k]) && !seen.contains(&names[**k])) {
            return Err(format!("{} is used before it is made", names[*late]));
        }
        seen.push(name.clone());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let t = work_out(&log, &lets, &names, gap_option(&a)?)?;
    let used: Vec<&String> = names.iter().filter_map(|n| field::find(&log, n).ok()).map(|x| x.0).collect();
    let mut doubts = usable::doubts_on(&log, &used);
    if t.gaps > 0 {
        doubts.push(format!("{} gap(s) in the times", t.gaps));
    }
    doubts.extend(t.short.iter().cloned());
    // What the log has and nobody here can read. It does not touch these signals, so the exit code stays.
    let not_read = log.topics_not_read(usize::MAX);
    let mut rows = vec![];
    let mut blank_any = false;
    for ((name, _), col) in lets.iter().zip(&t.cols) {
        let have: Vec<f64> = col.iter().copied().filter(|v| v.is_finite()).collect();
        let blank = col.len() - have.len();
        blank_any |= blank > 0 || have.is_empty();
        let least = have.iter().copied().reduce(f64::min);
        let most = have.iter().copied().reduce(f64::max);
        let mean = (!have.is_empty()).then(|| have.iter().sum::<f64>() / have.len() as f64);
        rows.push(json!({"name": name, "values": have.len(), "blank": blank, "min": least, "max": most, "mean": mean}));
    }
    let code = if blank_any || !doubts.is_empty() { 5 } else { 0 };
    if let Some(out) = a.one("--out")? {
        let mut text = format!("time_s,{}\n", lets.iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join(","));
        for (i, at) in t.t.iter().enumerate() {
            text += &format!("{at}");
            for c in &t.cols {
                text.push(',');
                if c[i].is_finite() {
                    text += &format!("{}", c[i]);
                }
            }
            text.push('\n');
        }
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    }
    if a.has("--json") {
        let mut v = json!({"signals": rows, "doubts": doubts, "exit": code});
        if let Some(n) = &not_read {
            v["not_read"] = json!(n);
        }
        println!("{v:#}");
    } else {
        for r in &rows {
            let n = |k: &str| r[k].as_f64().map_or("-".to_string(), num);
            println!("{}: {} values, {} blank, min {}, max {}, mean {}", r["name"].as_str().unwrap_or(""), r["values"], r["blank"], n("min"), n("max"), n("mean"));
        }
        for d in &doubts {
            println!("In doubt: {d}");
        }
        if let Some(n) = &not_read {
            println!("{n}");
        }
    }
    Ok(code)
}

/// The places in the list of names that a formula reads.
pub(crate) fn used(n: &Node) -> Vec<usize> {
    match n {
        Node::Num(_) | Node::Qty(..) => vec![],
        Node::Sig(k) => vec![*k],
        Node::Neg(a) => used(a),
        Node::Bin(_, a, b) => [used(a), used(b)].concat(),
        Node::Call(_, a) | Node::If(_, a) => a.iter().flat_map(used).collect(),
    }
}

/// `left OP right`, with the OP outside any {name}.
fn condition(s: &str) -> Result<(&str, &str, &str), String> {
    let mut inside = false;
    let mut found = vec![];
    for (i, c) in s.char_indices() {
        match c {
            '{' => inside = true,
            '}' => inside = false,
            '<' | '>' if !inside => found.push(i),
            _ => {}
        }
    }
    let [i] = found.as_slice() else { return Err("--where is written as: FORMULA > FORMULA, with one of > >= < <=".into()) };
    let len = if s[*i + 1..].starts_with('=') { 2 } else { 1 };
    Ok((&s[..*i], &s[*i..*i + len], &s[*i + len..]))
}

struct Found {
    first: f64,
    spells: usize,
    longest: f64,
}

/// The spells in which the condition held for at least `least` seconds, and how many times had no value.
fn spells(t: &Table, op: &str, least: f64, gap: f64) -> (Option<Found>, usize) {
    let mut blank = 0;
    let mut found: Option<Found> = None;
    let mut open: Option<(f64, f64)> = None;
    let close = |open: &mut Option<(f64, f64)>, found: &mut Option<Found>| {
        if let Some((from, to)) = open.take() {
            if !field::under(to - from, least) {
                let f = found.get_or_insert(Found { first: from, spells: 0, longest: 0. });
                f.spells += 1;
                f.longest = f.longest.max(to - from);
            }
        }
    };
    let holds = |i: usize| {
        if i >= t.t.len() {
            return false;
        }
        let (a, b) = (t.cols[0][i], t.cols[1][i]);
        a.is_finite()
            && b.is_finite()
            && match op {
                ">" => a > b,
                ">=" => a >= b,
                "<" => a < b,
                _ => a <= b,
            }
    };
    for (i, &at) in t.t.iter().enumerate() {
        let (a, b) = (t.cols[0][i], t.cols[1][i]);
        if !(a.is_finite() && b.is_finite()) {
            blank += 1;
            close(&mut open, &mut found);
            continue;
        }
        // A gap breaks a spell: what happened in it is not known.
        if i > 0 && at - t.t[i - 1] > gap * (1. + 1e-9) {
            close(&mut open, &mut found);
        }
        if holds(i) {
            open = Some((open.map_or(at, |o| o.0), at));
        } else if !holds(i + 1) || t.t[i + 1] - at > gap * (1. + 1e-9) {
            // One sample that does not hold ends no spell, as with a limit: two in a row do.
            close(&mut open, &mut found);
        }
    }
    close(&mut open, &mut found);
    (found, blank)
}

pub fn find(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--where", "--for", "--max-gap"], &["--json"])?;
    let folder = a.file("find needs a folder")?.to_string();
    let question = a.one("--where")?.ok_or("--where is needed, such as --where \"Altitude > 120\"")?;
    let (left, op, right) = condition(question)?;
    let mut names = vec![];
    let lets = vec![("left side".to_string(), expr::parse(left, &mut names)?), ("right side".to_string(), expr::parse(right, &mut names)?)];
    if names.is_empty() {
        return Err("the question names no signal".into());
    }
    let least = match a.q("--for", &[Dim::Time])? {
        Some(q) => field::positive(q, "--for")?.si,
        None => 0.,
    };
    let max_gap = gap_option(&a)?;
    let root = Path::new(&folder);
    std::fs::read_dir(root).map_err(|e| format!("{folder}: {e}"))?;
    let (mut files, skipped) = crate::vehicle::walk(root);
    files.retain(|p| p.extension().is_some_and(|e| ["ulg", "bin", "mcap", "bag", "db3", "pf2", "csv", "log", "tlog"].contains(&e.to_string_lossy().to_lowercase().as_str())));
    files.sort();
    if files.is_empty() {
        return Err(format!("{folder}: there is no log in it"));
    }
    let mut rows = vec![];
    let mut unsure = !skipped.is_empty();
    for p in &files {
        let name = quarter_report::place::within(p, root);
        // What the log has and nobody here can read: a "no" is no answer for that.
        let mut not_read = None;
        let answer = crate::log::read_path(p, None).map_err(|e| e.message).and_then(|mut log| {
            not_read = log.topics_not_read(3);
            // The zero of the window and of `flights`: the start of the log, and not when the vehicle was switched on.
            crate::flight::from_start(&mut log);
            let t = work_out(&log, &lets, &names, max_gap)?;
            let gap = max_gap.unwrap_or_else(|| field::median_step(&t.t).map_or(0., |m| 3. * m));
            let (mut found, mut blank) = spells(&t, op, least, gap);
            let keys: Vec<&String> = names.iter().filter_map(|n| field::find(&log, n).ok()).map(|x| x.0).collect();
            if let Some(why) = usable::beside(&log, &keys) {
                not_read = Some(not_read.take().map_or_else(|| format!("{why}."), |n| format!("{n} Also {why}.")));
            }
            let mut why = usable::doubts_on(&log, &keys);
            // A last number that may be cut decides nothing.
            if log.perhaps_cut.is_some() && found.as_ref().is_some_and(|f| Some(&f.first) == t.t.last()) {
                found = None;
            }
            // The topics of a flight log begin and end apart. Where all that were asked for are there, they answer for the flight.
            let signals: Vec<&Series> = names.iter().filter_map(|n| field::find(&log, n).ok()).map(|x| x.1).collect();
            let part = if found.is_none() { usable::part(&log, &signals) } else { None };
            if let Some((from, to)) = part {
                blank = spells(&t.within(from, to), op, least, gap).1;
                why.extend(names.iter().filter_map(|n| field::find(&log, n).ok()).filter_map(|x| usable::doubled_in(&log, x.0, from, to)));
            } else {
                why.extend(t.short.iter().cloned());
            }
            if blank > 0 {
                why.push(format!("{blank} time(s) without a value"));
            }
            if t.gaps > 0 {
                why.push(format!("{} gap(s) in the times", t.gaps));
            }
            Ok((found, why, part))
        });
        let mut row = match answer {
            Ok((Some(f), why, _)) => json!({"log": name, "answer": "FOUND", "first_s": f.first, "spells": f.spells, "longest_s": f.longest, "doubts": why}),
            Ok((None, why, Some((from, to)))) if why.is_empty() => json!({"log": name, "answer": "no", "from_s": from, "to_s": to}),
            Ok((None, why, _)) if why.is_empty() => json!({"log": name, "answer": "no"}),
            Ok((None, why, _)) => {
                unsure = true;
                json!({"log": name, "answer": "not checked", "doubts": why})
            }
            Err(e) => {
                unsure = true;
                json!({"log": name, "answer": "not checked", "doubts": [e]})
            }
        };
        if let Some(n) = not_read {
            row["not_read"] = json!(n);
        }
        rows.push(row);
    }
    let code = if unsure { 5 } else { 0 };
    let left_out: Vec<String> = skipped.iter().map(|(p, why)| format!("{}: {why}", p.display())).collect();
    if a.has("--json") {
        println!("{:#}", json!({"question": question, "times": field::ZERO, "flights": rows, "left_out": left_out, "exit": code}));
    } else {
        println!("{question}{}", if least > 0. { format!(", for {} s", calc::num(least)) } else { String::new() });
        for r in &rows {
            let doubts = r["doubts"].as_array().map_or(String::new(), |d| d.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("; "));
            let how = if r["answer"] == "FOUND" { format!("first at {} s, {} time(s), longest {} s. ", num(r["first_s"].as_f64().unwrap_or(0.)), r["spells"], num(r["longest_s"].as_f64().unwrap_or(0.))) } else if let (Some(from), Some(to)) = (r["from_s"].as_f64(), r["to_s"].as_f64()) { format!("from {} to {} s, with every flight in it. ", num(from), num(to)) } else { String::new() };
            let topics = r["not_read"].as_str().map_or(String::new(), |n| if doubts.is_empty() { n.to_string() } else { format!(". {n}") });
            println!("{:<12} {}: {how}{doubts}{topics}", r["answer"].as_str().unwrap_or(""), r["log"].as_str().unwrap_or(""));
        }
        for s in &left_out {
            println!("Not used: {s}");
        }
        println!("{}", field::ZERO);
    }
    Ok(code)
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn a_formula_of_the_window_gives_a_signal() {
        let mut log = FlightLog::default();
        let s = |k: f64| Series { t: (0..10).map(|i| i as f64).collect(), v: (0..10).map(|i| k * i as f64).collect() };
        log.signals.insert("a".into(), s(3.));
        log.signals.insert("b".into(), s(1.));
        let (name, out) = signal(&log, "error = a - b").unwrap();
        assert_eq!((name.as_str(), out.v.len(), out.v[4]), ("error", 10, 8.));
        assert!(signal(&log, "a - b").is_err() && signal(&log, "x = x + 1").is_err() && signal(&log, "y = nothing + 1").is_err());
    }
}
