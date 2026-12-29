//! The weight and balance sheet of an aircraft, per load. The limits and the load cases are plain text beside the aircraft
//! file, so that Git shows who changed a limit:
//!
//! ```text
//! # balance.txt, beside survey.plane
//! Forward limit: 150 mm          (or: 25 % MAC)
//! Aft limit: 200 mm
//! Max mass: 3000 g
//! In the items: Wing, Body       (their weight is part of an item, so their own mass may be empty)
//! Weighed by: Ana Ruiz | 2026-12-18
//! Checked by:
//! Approved by:
//!
//! Case: Empty
//! Case: Full payload
//!   add Camera 300 g at 480 mm
//! Case: Payload dropped
//!   remove Battery
//! ```
//!
//! x is the one of the aircraft file: millimetres from its nose, to the back. A case is the aircraft as it is filed, with the
//! items added and removed. Pilot works out mass and CG of each case and holds them against the limits. A limit that is not
//! written is not invented: the case is then Not checked, and never PASS. The same holds for a wing, a tail, a body or an item
//! that has no mass, unless the sheet says that its weight is in the items.

pub use quarter_report::Answer;
use quarter_report::{Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use super::doc::{Plane, Sort};
use super::study::weigh;
use crate::signoff::{self, Names};

/// The file beside the aircraft. `NAME.balance.txt` for `NAME.plane` is read first, when there is one.
pub const FILE: &str = "balance.txt";

/// The three roles of the page, in the order of its lines.
pub const ROLES: [&str; 3] = ["Weighed by", "Checked by", "Approved by"];

/// The file that belongs to an aircraft file: its own, or the one of the folder.
pub fn file_for(plane: &std::path::Path) -> std::path::PathBuf {
    let dir = plane.parent().unwrap_or(std::path::Path::new(""));
    let own = plane.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

/// A limit of the CG: in millimetres from the nose, or in percent of the mean aerodynamic chord.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    Mm(f64),
    Mac(f64),
}

/// One line of a case.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub add: bool,
    pub name: String,
    /// Grams. Of a removed item: nothing, the aircraft has it.
    pub mass: Option<f64>,
    /// Millimetres from the nose.
    pub at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub name: String,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub forward: Option<Edge>,
    pub aft: Option<Edge>,
    /// Grams.
    pub most: Option<f64>,
    /// Surfaces and the body whose weight is part of an item.
    pub in_items: Vec<String>,
    pub cases: Vec<Case>,
    pub names: Names,
}

/// A number with its unit: "300 g", "480mm", "25 %". The unit is lower case, "" when there is none.
fn number(s: &str) -> Result<(f64, String), String> {
    let t = s.trim();
    let end = t.find(|c: char| c.is_alphabetic() || c == '%').unwrap_or(t.len());
    let v: f64 = t[..end].trim().parse().map_err(|_| format!("\"{t}\" is not a number with a unit"))?;
    if !v.is_finite() {
        return Err(format!("\"{t}\" is not a number"));
    }
    Ok((v, t[end..].trim().to_lowercase()))
}

fn length(s: &str) -> Result<f64, String> {
    let (v, u) = number(s)?;
    match u.as_str() {
        "mm" => Ok(v),
        "cm" => Ok(v * 10.),
        "m" => Ok(v * 1000.),
        "" => Err(format!("\"{}\" needs a unit: mm, cm or m", s.trim())),
        _ => Err(format!("\"{}\": the unit {u} is not a length (mm, cm or m)", s.trim())),
    }
}

fn mass(s: &str) -> Result<f64, String> {
    let (v, u) = number(s)?;
    let g = match u.as_str() {
        "g" => v,
        "kg" => v * 1000.,
        "" => return Err(format!("\"{}\" needs a unit: g or kg", s.trim())),
        _ => return Err(format!("\"{}\": the unit {u} is not a mass (g or kg)", s.trim())),
    };
    if g < 0. { Err(format!("\"{}\" is a negative mass", s.trim())) } else { Ok(g) }
}

fn edge(s: &str) -> Result<Edge, String> {
    if s.contains('%') {
        let (v, u) = number(s)?;
        if u != "%" && u != "% mac" && u != "%mac" {
            return Err(format!("\"{}\": write a percent of the chord as 25 % MAC", s.trim()));
        }
        Ok(Edge::Mac(v))
    } else {
        length(s).map(Edge::Mm)
    }
}

/// The role that a line writes, if it is one.
fn role_of(line: &str) -> Option<usize> {
    let (role, _) = line.split_once(':')?;
    ROLES.iter().position(|r| r.eq_ignore_ascii_case(role.trim()))
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Sheet, String> {
    let mut s = Sheet { names: signoff::read_as(&ROLES, text), ..Sheet::default() };
    let (mut fwd_seen, mut aft_seen, mut most_seen) = (false, false, false);
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = |m: String| format!("line {n}: {m}");
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let (verb, rest) = (verb.to_lowercase(), rest.trim());
        if verb == "add" || verb == "remove" {
            let case = s.cases.last_mut().ok_or_else(|| at(format!("\"{verb}\" comes before the first Case:")))?;
            if rest.is_empty() {
                return Err(at(format!("\"{verb}\" needs the name of an item")));
            }
            let change = if verb == "remove" {
                Change { add: false, name: rest.into(), mass: None, at: None }
            } else {
                let (left, pos) = match rest.rsplit_once(" at ") {
                    Some((l, p)) => (l.trim(), Some(p.trim())),
                    None => (rest, None),
                };
                let pos = pos.map(length).transpose().map_err(at)?;
                let words: Vec<&str> = left.split_whitespace().collect();
                let k = words.len();
                let (name, grams) = if k >= 2 && mass(&format!("{} {}", words[k - 2], words[k - 1])).is_ok() {
                    (&words[..k - 2], mass(&format!("{} {}", words[k - 2], words[k - 1])).ok())
                } else if k >= 1 && mass(words[k - 1]).is_ok() {
                    (&words[..k - 1], mass(words[k - 1]).ok())
                } else {
                    (&words[..], None)
                };
                if name.is_empty() {
                    return Err(at("an added item needs a name".into()));
                }
                Change { add: true, name: name.join(" "), mass: grams, at: pos }
            };
            case.changes.push(change);
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { return Err(at(format!("cannot read \"{line}\""))) };
        let (key, value) = (key.trim().to_lowercase(), value.trim());
        match key.as_str() {
            "forward limit" | "aft limit" | "max mass" | "maximum take-off mass" | "case" if value.is_empty() && key != "case" => {
                // Written and left empty: it is not set.
            }
            "forward limit" => {
                if std::mem::replace(&mut fwd_seen, true) { return Err(at("the forward limit is written twice".into())) }
                s.forward = Some(edge(value).map_err(at)?);
            }
            "aft limit" => {
                if std::mem::replace(&mut aft_seen, true) { return Err(at("the aft limit is written twice".into())) }
                s.aft = Some(edge(value).map_err(at)?);
            }
            "max mass" | "maximum take-off mass" => {
                if std::mem::replace(&mut most_seen, true) { return Err(at("the maximum mass is written twice".into())) }
                let g = mass(value).map_err(at)?;
                if g <= 0. {
                    return Err(at("the maximum mass must be more than 0".into()));
                }
                s.most = Some(g);
            }
            "in the items" => s.in_items.extend(value.split(',').map(str::trim).filter(|n| !n.is_empty()).map(String::from)),
            "case" => {
                if value.is_empty() {
                    return Err(at("a Case needs a name".into()));
                }
                if s.cases.iter().any(|c| c.name.eq_ignore_ascii_case(value)) {
                    return Err(at(format!("the case \"{value}\" is written twice")));
                }
                s.cases.push(Case { name: value.into(), changes: vec![] });
            }
            _ if role_of(line).is_some() => {}
            _ => return Err(at(format!("cannot read \"{line}\""))),
        }
    }
    if let (Some(Edge::Mm(a)), Some(Edge::Mm(b))) | (Some(Edge::Mac(a)), Some(Edge::Mac(b))) = (s.forward, s.aft) {
        if a > b {
            return Err("the forward limit is behind the aft limit".into());
        }
    }
    if s.cases.is_empty() {
        return Err("it has no load case. Write a line such as: Case: Empty".into());
    }
    Ok(s)
}

/// The file with the names written into it: in the lines that are there, else before the first case. Everything else stays.
pub fn with_names(text: &str, n: &Names) -> String {
    let lines: Vec<String> = signoff::write_as(&ROLES, n).lines().map(String::from).collect();
    let (mut out, mut done) = (vec![], [false; 3]);
    for l in text.lines() {
        match role_of(l.trim_start()).filter(|_| !l.trim_start().starts_with('#')) {
            Some(i) if !done[i] => {
                out.push(lines[i].clone());
                done[i] = true;
            }
            Some(_) => {}
            None => out.push(l.to_string()),
        }
    }
    let missing: Vec<String> = (0..3).filter(|i| !done[*i]).map(|i| lines[i].clone()).collect();
    if !missing.is_empty() {
        let first = out.iter().position(|l| l.trim_start().to_lowercase().starts_with("case:")).unwrap_or(out.len());
        let mut put = missing;
        if first < out.len() {
            put.push(String::new());
        }
        let _ = out.splice(first..first, put);
    }
    out.join("\n") + "\n"
}

/// The mean aerodynamic chord as Pilot's own study takes it, from the plan of the largest wing: where it begins and its
/// length, both in millimetres from the nose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mac {
    pub nose: f64,
    pub chord: f64,
}

pub fn mac(p: &Plane) -> Option<Mac> {
    let wing = p.surfaces.iter().filter(|s| s.sort == Sort::Wing).max_by(|a, b| a.plan().0.total_cmp(&b.plan().0))?;
    let (half, chord, at) = wing.plan();
    (half > 1e-6 && chord > 1e-6).then_some(Mac { nose: at * 1e3, chord: chord * 1e3 })
}

/// One load case worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// Grams, when every item of the case has its mass.
    pub mass: Option<f64>,
    /// Millimetres from the nose, when every item has its mass and its place.
    pub cg: Option<f64>,
    pub cg_mac: Option<f64>,
    /// How far the CG is from the forward limit, from the aft limit, and the mass from the most: positive when it holds.
    pub to_forward: Option<f64>,
    pub to_aft: Option<f64>,
    pub to_mass: Option<f64>,
    /// The limits in millimetres, when they can be worked out.
    pub forward: Option<f64>,
    pub aft: Option<f64>,
    pub mass_answer: Answer,
    pub cg_answer: Answer,
    /// What went wrong, in words: the limits that were crossed, and by how much.
    pub fails: Vec<String>,
    /// Why something was not checked.
    pub open: Vec<String>,
}

impl Row {
    pub fn answer(&self) -> Answer {
        if !self.fails.is_empty() {
            Answer::Crossed
        } else if !self.open.is_empty() {
            Answer::NotChecked(self.open.join("; "))
        } else {
            Answer::Held
        }
    }

    pub fn word(&self) -> String {
        match self.answer() {
            Answer::Held => "PASS".into(),
            Answer::Crossed => format!("FAIL: {}", self.fails.join("; ")),
            Answer::NotChecked(w) => format!("Not checked: {w}"),
        }
    }
}

/// Grams and millimetres are held to a thousandth, so that a sum of floats that ought to be exactly the limit is not one
/// ten-billionth beyond it.
fn r3(v: f64) -> f64 {
    (v * 1000.).round() / 1000.
}

fn limit_mm(e: Option<Edge>, mac: Option<Mac>, what: &str) -> Result<f64, String> {
    match (e, mac) {
        (None, _) => Err(format!("no {what} limit is set")),
        (Some(Edge::Mm(v)), _) => Ok(v),
        (Some(Edge::Mac(p)), Some(m)) => Ok(r3(m.nose + p / 100. * m.chord)),
        (Some(Edge::Mac(_)), None) => Err(format!("the {what} limit is in % MAC, and the aircraft has no wing to take the chord from")),
    }
}

/// Every case of the sheet, held against the limits. Bad input only when the limits cannot be both true.
pub fn work(p: &Plane, s: &Sheet) -> Result<Vec<Row>, String> {
    let w = weigh(p);
    let (m0, x0) = (w.mass * 1e3, w.at[0] * 1e3);
    let mac = mac(p);
    let fwd = limit_mm(s.forward, mac, "forward");
    let aft = limit_mm(s.aft, mac, "aft");
    if let (Ok(f), Ok(a)) = (&fwd, &aft) {
        if f > a {
            return Err("the forward limit is behind the aft limit".into());
        }
    }
    // A wing, a tail or a body with no mass weighs nothing here, so the mass and the CG are not the aircraft's. The file writes 0
    // for a mass that nobody gave, so 0 is never taken as an answer: the sheet has to say that its weight is in the items.
    let parts: Vec<(&str, f64)> = p.surfaces.iter().map(|f| (f.name.as_str(), f.mass)).chain(p.body.iter().map(|b| ("Body", b.mass))).collect();
    let said = |n: &str| s.in_items.iter().any(|x| x.eq_ignore_ascii_case(n));
    let mut parts_open: Vec<String> = parts.iter().filter(|(n, g)| !(*g > 0.) && !said(n)).map(|(n, _)| format!("\"{n}\" has no mass (the file of the aircraft gives none). Enter it, or write \"In the items: {n}\" when its weight is part of an item")).collect();
    for n in &s.in_items {
        match parts.iter().find(|(x, _)| x.eq_ignore_ascii_case(n)) {
            Some((_, g)) if *g > 0. => parts_open.push(format!("\"{n}\" is said to be in the items and has {} g of its own, so it may be counted twice", fmt(*g))),
            Some(_) => {}
            None => parts_open.push(format!("\"{n}\" is said to be in the items, and the aircraft has no surface or body of that name")),
        }
    }
    let mut rows = vec![];
    for c in &s.cases {
        let (mut m, mut moment, mut mass_known, mut cg_known) = (m0, m0 * x0, parts_open.is_empty(), parts_open.is_empty());
        let (mut why, mut gone) = (parts_open.clone(), vec![]);
        for ch in &c.changes {
            if ch.add {
                match (ch.mass, ch.at) {
                    (Some(g), Some(x)) => {
                        m += g;
                        moment += g * x;
                    }
                    (Some(g), None) => {
                        m += g;
                        cg_known = false;
                        why.push(format!("\"{}\" has no position", ch.name));
                    }
                    (None, _) => {
                        mass_known = false;
                        cg_known = false;
                        why.push(format!("\"{}\" has no mass", ch.name));
                    }
                }
            } else if let Some(k) = p.items.iter().position(|i| i.name.eq_ignore_ascii_case(&ch.name)) {
                if gone.contains(&k) {
                    mass_known = false;
                    cg_known = false;
                    why.push(format!("\"{}\" is removed twice", ch.name));
                } else {
                    gone.push(k);
                    m -= p.items[k].mass;
                    moment -= p.items[k].mass * p.items[k].at[0];
                }
            } else {
                mass_known = false;
                cg_known = false;
                why.push(format!("\"{}\" is not an item of the aircraft", ch.name));
            }
        }
        // An item of the aircraft file with no mass (none written, or a part of Statics that was never saved) weighs nothing here, so
        // the mass and the CG of the case are not the aircraft's. It is said, and the case cannot PASS, unless the case removes it.
        for i in p.items.iter().enumerate().filter(|(k, i)| !(i.mass > 0.) && !gone.contains(k)).map(|(_, i)| i) {
            mass_known = false;
            cg_known = false;
            why.push(format!("\"{}\" has no mass (the file of the aircraft gives none)", i.name));
        }
        let (mut fails, mut open) = (vec![], vec![]);
        let m = r3(m);
        let mass_now = mass_known.then_some(m);
        let to_mass = mass_now.zip(s.most).map(|(m, most)| r3(most - m));
        let mass_answer = match (mass_now, s.most) {
            (None, _) => Answer::NotChecked(why.join("; ")),
            (Some(_), None) => Answer::NotChecked("no maximum mass is set".into()),
            (Some(_), Some(_)) => {
                let by = to_mass.unwrap_or(0.);
                if by < 0. { Answer::Crossed } else { Answer::Held }
            }
        };
        match &mass_answer {
            Answer::Crossed => fails.push(format!("over the maximum mass by {} g", fmt(-to_mass.unwrap_or(0.)))),
            Answer::NotChecked(w) => open.push(w.clone()),
            Answer::Held => {}
        }
        let (mut cg, mut cg_mac, mut to_forward, mut to_aft) = (None, None, None, None);
        let cg_answer = if !cg_known {
            Answer::NotChecked(why.join("; "))
        } else if m <= 0. {
            Answer::NotChecked("the case has no mass, so it has no CG".into())
        } else {
            let x = r3(moment / m);
            cg = Some(x);
            cg_mac = mac.map(|k| (x - k.nose) / k.chord * 100.);
            to_forward = fwd.as_ref().ok().map(|f| r3(x - f));
            to_aft = aft.as_ref().ok().map(|a| r3(a - x));
            if to_forward.is_some_and(|d| d < 0.) {
                fails.push(format!("CG is ahead of the forward limit by {} mm", fmt(-to_forward.unwrap_or(0.))));
            }
            if to_aft.is_some_and(|d| d < 0.) {
                fails.push(format!("CG is behind the aft limit by {} mm", fmt(-to_aft.unwrap_or(0.))));
            }
            if to_forward.is_some_and(|d| d < 0.) || to_aft.is_some_and(|d| d < 0.) {
                Answer::Crossed
            } else if fwd.is_err() || aft.is_err() {
                let reasons: Vec<String> = [fwd.clone(), aft.clone()].into_iter().filter_map(Result::err).collect();
                open.push(reasons.join("; "));
                Answer::NotChecked(reasons.join("; "))
            } else {
                Answer::Held
            }
        };
        if !cg_known {
            open.push(why.join("; "));
        } else if cg.is_none() {
            open.push("the case has no mass, so it has no CG".into());
        }
        // The same words once, when the mass and the CG are open for the same reason.
        open.dedup();
        rows.push(Row { name: c.name.clone(), mass: mass_now, cg, cg_mac, to_forward, to_aft, to_mass, forward: fwd.clone().ok(), aft: aft.clone().ok(), mass_answer, cg_answer, fails, open });
    }
    Ok(rows)
}

/// 12, 12.5, 0.25: the shortest way to write it to a hundredth.
pub fn fmt(v: f64) -> String {
    let t = format!("{v:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn put(v: Option<f64>, unit: &str) -> String {
    v.map_or(String::new(), |v| format!("{} {unit}", fmt(v)).trim().to_string())
}

fn signed(v: Option<f64>) -> String {
    v.map_or(String::new(), |v| if v > 0. { format!("+{}", fmt(v)) } else { fmt(v) })
}

/// The table of the cases, for the page, the workbook and the terminal.
pub fn table(rows: &[Row]) -> Table {
    let text = |s: String| Cell::from(s);
    Table {
        title: "Load cases".into(),
        head: ["Load case", "Mass (g)", "CG (mm)", "CG (% MAC)", "To forward limit (mm)", "To aft limit (mm)", "To max mass (g)", "Result"].map(String::from).to_vec(),
        rows: rows.iter().map(|r| vec![text(r.name.clone()), text(put(r.mass, "").to_string()), text(put(r.cg, "")), text(r.cg_mac.map_or(String::new(), |v| format!("{v:.1}"))), text(signed(r.to_forward)), text(signed(r.to_aft)), text(signed(r.to_mass)), text(r.word())]).collect(),
    }
}

/// The report: the verdicts in the shared words, the table, and the block to sign.
pub fn report(p: &Plane, s: &Sheet, rows: &[Row], sources: Vec<Source>, company: &str) -> Report {
    let mut verdicts = vec![];
    for r in rows {
        let mass_found = r.mass.map_or(String::new(), |m| format!("{} g", fmt(m)));
        let cg_found = r.cg.map_or(String::new(), |x| format!("{} mm{}", fmt(x), r.cg_mac.map_or(String::new(), |v| format!(", {v:.1} % MAC"))));
        verdicts.push(Verdict { place: vec![r.name.clone()], what: "Mass".into(), value: r.mass, found: mass_found, least: None, most: s.most, unit: "g".into(), answer: r.mass_answer.clone() });
        verdicts.push(Verdict { place: vec![r.name.clone()], what: "CG".into(), value: r.cg, found: cg_found, least: r.forward, most: r.aft, unit: "mm".into(), answer: r.cg_answer.clone() });
    }
    let mut r = Report {
        title: format!("{}: weight and balance", p.name),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Load case".into()],
        verdicts,
        margins: true,
        sources,
        last_word: "This is a calculation from the masses and places written in the files. Weigh the aircraft and measure its CG before flight. The decision to fly is for the engineer.".into(),
        how: vec![
            "The aircraft as filed is the base of every case. Mass is the sum of the masses. The CG is the sum of mass times position, divided by the mass, in mm from the nose, positive to the back.".into(),
            "An added item brings its mass and its position. A removed item takes the mass and position that the aircraft file has for it. Only the CG from nose to tail is compared with limits; sideways and up are not.".into(),
            "A margin is how far a value is inside its limit: positive holds, negative is beyond it. A limit that is not written is not checked, and a case is never PASS without every limit.".into(),
            "Mass and the CG are compared to 0.001 g and 0.001 mm.".into(),
        ],
        sign: Some(signoff::block_as(&ROLES, &s.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} load case{}.", rows.len(), if rows.len() == 1 { "" } else { "s" });
    }
    let limit = |e: Option<Edge>| match e {
        None => "not set".to_string(),
        Some(Edge::Mm(v)) => format!("{} mm", fmt(v)),
        Some(Edge::Mac(v)) => format!("{} % MAC", fmt(v)),
    };
    r.settings = vec![("Forward limit".into(), limit(s.forward)), ("Aft limit".into(), limit(s.aft)), ("Maximum mass".into(), s.most.map_or("not set".into(), |g| format!("{} g", fmt(g))))];
    if let Some(m) = mac(p) {
        r.settings.push(("Mean aerodynamic chord".into(), format!("{} mm long, from {} mm", fmt(m.chord), fmt(m.nose))));
    }
    r.parts.push(Part::Table(table(rows)));
    // The page ends with the block to sign. The workbook has no such block, so its sheet says the same.
    r.parts.push(Part::Sheet(Table {
        title: "Sign-off".into(),
        head: ["Role", "Name", "Signature", "Date"].map(String::from).to_vec(),
        rows: ROLES.iter().zip(&s.names).map(|(role, (name, date))| vec![Cell::from(*role), Cell::from(name.as_str()), Cell::Empty, Cell::from(date.as_str())]).collect(),
    }));
    r
}

/// The sign-off block alone, for a test or a window that shows it.
pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

/// The page for a terminal: the result, the worst margin, the table, and what was not checked.
pub fn words(r: &Report, t: &Table) -> String {
    let cell = |c: &Cell| match c {
        Cell::Text(s) | Cell::Shown(_, s) => s.clone(),
        Cell::Value(v, u) => quarter_report::text(*v, u),
        Cell::Empty => String::new(),
    };
    let grid: Vec<Vec<String>> = std::iter::once(t.head.clone()).chain(t.rows.iter().map(|row| row.iter().map(cell).collect())).collect();
    let widths: Vec<usize> = (0..t.head.len()).map(|i| grid.iter().map(|row| row[i].chars().count()).max().unwrap_or(0)).collect();
    let mut o = format!("{}\n{}\n{}\n\n", r.title, r.headline(), r.summary);
    for (k, row) in grid.iter().enumerate() {
        // The last column is words and stands as it is.
        let line: Vec<String> = row.iter().enumerate().map(|(i, c)| if i + 1 == row.len() { c.clone() } else { format!("{c:<w$}", w = widths[i]) }).collect();
        o += &(line.join("  ") + "\n");
        if k == 0 {
            o += &("-".repeat(widths.iter().sum::<usize>() + 2 * widths.len()) + "\n");
        }
    }
    let open = r.not_checked();
    if !open.is_empty() {
        o += "\nNot checked:\n";
        for x in open {
            o += &format!("  {} {}: {}\n", x.kind, x.what, x.why);
        }
    }
    o + &format!("\n{}\n", r.result())
}

pub fn json(p: &Plane, s: &Sheet, rows: &[Row], r: &Report) -> Value {
    let word = |a: &Answer| a.word();
    json!({
        "name": p.name,
        "result": r.result(),
        "headline": r.headline(),
        "worst_margin": r.worst_margin_line(),
        "exit": r.exit_code(),
        "limits": {"forward": s.forward.map(|e| match e { Edge::Mm(v) => json!({"mm": v}), Edge::Mac(v) => json!({"percent_mac": v}) }), "aft": s.aft.map(|e| match e { Edge::Mm(v) => json!({"mm": v}), Edge::Mac(v) => json!({"percent_mac": v}) }), "max_mass_g": s.most},
        "cases": rows.iter().map(|r| {
            let a = r.answer();
            json!({"name": r.name, "mass_g": r.mass, "cg_mm": r.cg, "cg_percent_mac": r.cg_mac, "to_forward_limit_mm": r.to_forward, "to_aft_limit_mm": r.to_aft, "to_max_mass_g": r.to_mass,
                "result": word(&a), "mass": word(&r.mass_answer), "cg": word(&r.cg_answer), "fails": r.fails, "not_checked": r.open})
        }).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
        "signed_by": ROLES.iter().zip(&s.names).map(|(role, (name, date))| json!({"role": role, "name": name, "date": date})).collect::<Vec<_>>(),
    })
}

/// The report of an aircraft file and its balance file, as the page and the command make it.
pub fn make(p: &Plane, plane_bytes: &[u8], plane_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Sheet, Vec<Row>, Report), String> {
    let s = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let rows = work(p, &s).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: plane_name.into(), sha256: quarter_report::sha256(plane_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let r = report(p, &s, &rows, sources, company);
    Ok((s, rows, r))
}

/// What a new file starts with: the lines to fill in, and no limit that nobody gave.
pub const FIRST: &str = "# Weight and balance, per load. x is in mm from the nose, to the back, as in the .plane file.\n# A limit left empty is not checked, and its cases are never PASS. A wing or body with no mass is not checked either: when its\n# weight is part of an item, write a line such as: In the items: Wing, Body\nForward limit:\nAft limit:\nMax mass:\nWeighed by:\nChecked by:\nApproved by:\n\nCase: Empty\n\n# Case: Full payload\n#   add Camera 300 g at 480 mm\n#   remove Battery\n";
