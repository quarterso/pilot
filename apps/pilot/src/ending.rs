//! Did the flight end on the ground, and is the file whole. The limits are plain text beside the log, so that Git shows who
//! changed one:
//!
//! ```text
//! # ending.txt, beside the log
//! Ends within <= 2 m of the ground
//! Longest gap <= 0.5 s
//! Damaged bytes = 0
//! Dropped messages <= 10
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! The height is the last height in the log, above where the last flight took off. It is a margin and never a cause: a log
//! that ends 12 m up may have been cut by a crash, a power loss or a full card, and nothing here can tell which.
//!
//! A number that cannot be told with confidence is Not checked, with the reason, and never PASS: no height in the log, a height
//! that stops before the log does, a kind of log that does not record dropouts or damage. A log that says it landed but ends at
//! another height than it took off from is Not checked too: a landing place on a hill looks the same.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::flight::Flight;
use crate::log::FlightLog;
use crate::signoff::{self, Names};
use crate::step::{ROLES, r9};
use crate::vibe::{seconds, split};

pub const FILE: &str = "ending.txt";

pub const FIRST: &str = "# How a flight ends, and whether its file is whole. Each line is a limit.\n# The height is the last height in the log above where the last flight took off.\nEnds within <= 2 m of the ground\nLongest gap <= 0.5 s\nDamaged bytes = 0\nDropped messages <= 10\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Height,
    Gap,
    Damaged,
    Dropped,
}

impl Metric {
    pub fn name(self) -> &'static str {
        match self {
            Metric::Height => "Height at the end",
            Metric::Gap => "Longest gap",
            Metric::Damaged => "Damaged bytes",
            Metric::Dropped => "Dropped messages",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Metric::Height => "m",
            Metric::Gap => "s",
            Metric::Damaged => "bytes",
            Metric::Dropped => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub metric: Metric,
    /// A most, in the base unit: metres, seconds, bytes, messages.
    pub bound: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub limits: Vec<Limit>,
    pub names: Names,
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

fn length(s: &str) -> Result<f64, String> {
    let s = s.trim();
    let low = s.to_ascii_lowercase();
    // "2 m of the ground", "2 m above the ground", "2 m of takeoff".
    let cut = [" of the ground", " above the ground", " of takeoff", " above takeoff", " of the takeoff"].iter().find_map(|w| low.find(w)).unwrap_or(s.len());
    let (v, u) = split(&s[..cut])?;
    match u.as_str() {
        "m" | "" => Ok(v),
        "cm" => Ok(v / 100.),
        "mm" => Ok(v / 1000.),
        _ => Err(format!("\"{s}\": the unit {u} is not a length (m, cm or mm)")),
    }
}

fn count(s: &str) -> Result<f64, String> {
    let (v, u) = split(s)?;
    if !u.is_empty() && !["bytes", "byte", "b", "messages", "message"].contains(&u.as_str()) {
        return Err(format!("\"{}\": the unit {u} does not belong here", s.trim()));
    }
    if v.fract() != 0. {
        return Err(format!("\"{}\": a count is a whole number", s.trim()));
    }
    Ok(v)
}

fn limit(line: &str) -> Option<Result<Limit, String>> {
    let low = line.to_ascii_lowercase();
    let words: [(Metric, &str); 7] = [
        (Metric::Height, "ends within"),
        (Metric::Gap, "longest gap"),
        (Metric::Gap, "gap"),
        (Metric::Damaged, "damaged bytes"),
        (Metric::Damaged, "damaged"),
        (Metric::Dropped, "dropped messages"),
        (Metric::Dropped, "dropped"),
    ];
    let (m, w) = words.into_iter().find(|(_, w)| low.starts_with(w))?;
    let rest = line[w.len()..].trim_start_matches([' ', ':']).trim();
    let out = (|| {
        let (op, v) = if let Some(v) = rest.strip_prefix("<=") {
            ("<=", v)
        } else if let Some(v) = rest.strip_prefix('=') {
            ("=", v)
        } else {
            return Err(format!("\"{rest}\": a limit is written with <= (a most), such as 2 m"));
        };
        let bound = match m {
            Metric::Height => length(v)?,
            Metric::Gap => seconds(v)?,
            Metric::Damaged | Metric::Dropped => count(v)?,
        };
        if op == "=" && (bound != 0. || matches!(m, Metric::Height | Metric::Gap)) {
            return Err(format!("\"{rest}\": = is written only for none at all, such as: Damaged bytes = 0. Write <= for a most"));
        }
        if bound < 0. || (matches!(m, Metric::Height | Metric::Gap) && bound == 0.) {
            return Err(format!("\"{rest}\": the limit must be more than 0"));
        }
        Ok(Limit { metric: m, bound, text: line.to_string() })
    })();
    Some(out)
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a limit must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { limits: vec![], names: signoff::read_as(&ROLES, text) };
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.split(" #").next().unwrap_or(line).trim();
        if role_of(line) {
            continue;
        }
        match limit(line) {
            Some(Ok(l)) => {
                if s.limits.iter().any(|x| x.metric == l.metric) {
                    return Err(format!("line {}: {} is written twice", i + 1, l.metric.name()));
                }
                s.limits.push(l);
            }
            Some(Err(e)) => return Err(format!("line {}: {e}", i + 1)),
            None => return Err(format!("line {}: cannot read \"{line}\"", i + 1)),
        }
    }
    if s.limits.is_empty() {
        return Err("it has no limit. Write a line such as: Ends within <= 2 m of the ground".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

/// The last height of the log, and what the log says about the vehicle then.
#[derive(Debug, Clone, PartialEq)]
pub struct Height {
    pub signal: String,
    /// Above the height at the last takeoff, signed. Metres.
    pub above: f64,
    /// Whether the log says it was in the air when it ended. None when it does not say when it was in the air.
    pub in_air: Option<bool>,
    /// Whether the log shows the takeoff. Without it the first height is not the ground.
    pub takeoff_seen: bool,
}

/// What the log shows of its own ending.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub height: Result<Height, String>,
    /// Whether this kind of log records where the logger dropped out at all.
    pub records_gaps: bool,
    /// The longest dropout that has a time, in seconds.
    pub longest: f64,
    /// Dropouts that have a time (each is at least one message), and the messages counted in those that have no time.
    pub timed: usize,
    pub counted: u64,
    pub untimed: usize,
    pub torn: usize,
    pub unread: Option<(usize, usize)>,
    /// Why the damage cannot be told, for a kind of log that does not report it.
    pub no_damage: Option<String>,
    /// How many flights the log has. The last one is judged.
    pub flights: usize,
}

fn usual(t: &[f64]) -> f64 {
    let mut d: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0. && d.is_finite()).collect();
    d.sort_by(f64::total_cmp);
    d.get(d.len() / 2).copied().unwrap_or(1.)
}

fn height(f: &Flight) -> Result<Height, String> {
    let Some((name, _)) = f.height() else {
        return Err("the log has no height signal that Pilot knows (vehicle_local_position, CTUN.Alt, BARO.Alt, altitude)".into());
    };
    let Some(s) = f.log.signals.get(name) else { return Err("the height signal is not in the log".into()) };
    let Some(at) = s.v.iter().rposition(|v| v.is_finite()) else { return Err("the height signal has no number in it".into()) };
    if s.t.get(at).is_none_or(|t| !t.is_finite()) {
        return Err("the height signal has a time that is not a number".into());
    }
    let end = f.end();
    let slack = (3. * usual(&s.t)).max(2.);
    if end - s.t[at] > slack {
        return Err(format!("the height signal stops at {} s, and the log goes on to {} s: how it ended is not known", crate::plane::balance::fmt(r9(s.t[at])), crate::plane::balance::fmt(r9(end))));
    }
    let Some(ground) = f.last_ground(name) else { return Err("the log does not show the height of the ground before the last takeoff".into()) };
    let in_air = f.air.last().map(|a| a.to >= end - 0.5);
    Ok(Height { signal: name.to_string(), above: r9(s.v[at] - ground), in_air, takeoff_seen: f.seen().0 })
}

/// What the log shows of its ending and of its own wholeness.
pub fn run(f: &Flight) -> Seen {
    let log: &FlightLog = &f.log;
    // A time that is not a number is no time: that dropout counts among those without one.
    let time = |g: &crate::log::Gap| g.seconds.filter(|s| s.is_finite() && *s >= 0.);
    let timed: Vec<f64> = log.gaps.iter().filter_map(time).collect();
    let no_damage = (log.stack == "ROS" || log.stack == crate::altimeter::STACK).then(|| format!("the reader of {} logs does not tell damaged bytes", if log.stack == "ROS" { "ROS" } else { "altimeter" }));
    Seen {
        height: height(f),
        // PX4 writes a mark for every dropout, so none in its log is none. Its telemetry has no such marks. The others tell only when they counted one.
        records_gaps: log.stack == "PX4" && !crate::tlog::px4_telemetry(log) || !log.gaps.is_empty(),
        longest: r9(timed.iter().copied().fold(0., f64::max)),
        timed: timed.len(),
        counted: log.gaps.iter().filter(|g| time(g).is_none()).fold(0u64, |a, g| a.saturating_add(g.count)),
        untimed: log.gaps.iter().filter(|g| time(g).is_none()).count(),
        torn: log.torn,
        unread: log.unread.map(|u| (u.bytes, u.of)),
        no_damage,
        flights: f.air.len().max(1),
    }
}

fn shown(v: f64, unit: &str) -> String {
    quarter_report::text(v, unit)
}

/// A limit held against what was seen. Returns the value, how it is shown, and the answer.
pub fn judge(l: &Limit, s: &Seen) -> (Option<f64>, String, Answer) {
    let none = |why: &str| (None, String::new(), Answer::NotChecked(why.to_string()));
    let hold = |v: f64| if v <= l.bound { Answer::Held } else { Answer::Crossed };
    match l.metric {
        Metric::Height => match &s.height {
            Err(e) => none(e),
            Ok(h) => {
                let v = h.above.abs();
                let found = format!("{} {} takeoff", shown(v, "m"), if h.above < 0. { "below" } else { "above" });
                match h.in_air {
                    Some(_) if !h.takeoff_seen => (Some(v), found, Answer::NotChecked("the log does not show the takeoff, so the first height is not known to be the ground and the height at the end is not known above it".into())),
                    Some(true) => (Some(v), found, hold(v)),
                    Some(false) if v <= l.bound => (Some(v), found, Answer::Held),
                    Some(false) => (Some(v), found, Answer::NotChecked(format!("the log says it landed, but it ends {} from the height it took off at: a landing place at another height looks the same. The height signal alone cannot tell", shown(v, "m")))),
                    None if v <= l.bound => (Some(v), found, Answer::Held),
                    None => (Some(v), found, Answer::NotChecked(format!("the log does not say when it was airborne, and it ends {} from its first height: a landing somewhere else looks the same", shown(v, "m")))),
                }
            }
        },
        Metric::Gap => {
            if !s.records_gaps {
                return none("this kind of log does not say where the logger dropped out");
            }
            let v = s.longest;
            let found = if s.timed == 0 { shown(0., "s") } else { shown(v, "s") };
            if v > l.bound {
                (Some(v), format!("{found}, at least"), Answer::Crossed)
            } else if s.untimed > 0 {
                (Some(v), found, Answer::NotChecked(format!("the log counts {} missing messages but gives no time for them, so the longest gap is not known", s.counted)))
            } else {
                (Some(v), found, Answer::Held)
            }
        }
        Metric::Damaged => {
            if let Some(why) = &s.no_damage {
                return none(why);
            }
            let unread = s.unread.map_or(0, |u| u.0);
            let v = (s.torn + unread) as f64;
            let mut found = shown(v, "bytes");
            if let Some((b, of)) = s.unread {
                found += &format!(", {b} of {of} bytes at the end not read");
            }
            if s.torn > 0 {
                found += &format!(", {} bytes inside not read", s.torn);
            }
            (Some(v), found, hold(v))
        }
        Metric::Dropped => {
            if !s.records_gaps {
                return none("this kind of log does not say where the logger dropped out");
            }
            // Each dropout with a time lost at least one message; how many is not said.
            let least = s.counted as f64 + s.timed as f64;
            if least > l.bound {
                (Some(least), format!("at least {}", shown(least, "")), Answer::Crossed)
            } else if s.timed > 0 {
                (Some(least), format!("at least {}", shown(least, "")), Answer::NotChecked(format!("the log gives the time of {} dropouts, not how many messages were lost in them", s.timed)))
            } else {
                (Some(least), shown(least, ""), Answer::Held)
            }
        }
    }
}

pub fn verdicts(spec: &Spec, s: &Seen) -> Vec<Verdict> {
    spec.limits
        .iter()
        .map(|l| {
            let (value, found, answer) = judge(l, s);
            let what = if l.metric == Metric::Height && s.flights > 1 { format!("{} of the last flight", l.metric.name()) } else { l.metric.name().to_string() };
            Verdict { place: vec!["Log".into()], what, value, found, least: None, most: Some(l.bound), unit: l.metric.unit().into(), answer }
        })
        .collect()
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Ending and file".into(),
        head: ["Log", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
        rows: vs
            .iter()
            .map(|v| {
                let result = match &v.answer {
                    Answer::Held => "PASS".to_string(),
                    Answer::Crossed => "FAIL".to_string(),
                    Answer::NotChecked(w) => format!("Not checked: {w}"),
                };
                vec![Cell::from(v.place[0].clone()), Cell::from(v.what.clone()), Cell::from(v.found.clone()), Cell::from(v.range()), Cell::from(if v.value.is_some() { v.margin_text() } else { String::new() }), Cell::from(result)]
            })
            .collect(),
    }
}

pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

/// The report: the verdicts in the shared words, the table, and the block to sign.
pub fn report(spec: &Spec, seen: &Seen, sources: Vec<Source>, company: &str, title: &str) -> Report {
    let mut r = Report {
        title: format!("{title}: ending and file"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Log".into()],
        verdicts: verdicts(spec, seen),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It says how the log ends, not why: a log that ends up high may come from a crash, a power loss or a full card. The decision to fly is for the engineer.".into(),
        how: vec![
            "The height at the end is the last height in the log above the height just before the last takeoff. Where the log has several flights, the last one is judged.".into(),
            "A height that stops before the log does is Not checked. So is a log that says it landed but ends at another height than it took off from, and a log that does not say when it was airborne and ends away from its first height: a landing somewhere else looks the same.".into(),
            "Damaged bytes are the bytes at the end that were not read plus those inside that belong to no message. Dropouts are those that the logger wrote in the log; a kind of log that does not write them is Not checked, not PASS.".into(),
            "A margin is how far a value is inside its limit: positive holds, negative is beyond it. A value that cannot be calculated with confidence is Not checked, with the reason, and is never PASS.".into(),
            "Values are compared to a billionth.".into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} checks.", r.verdicts.len());
    }
    r.settings = vec![("Flights in the log".into(), format!("{}{}", seen.flights, if seen.flights > 1 { ", the last one judged" } else { "" }))];
    if let Ok(h) = &seen.height {
        r.settings.push(("Height signal".into(), h.signal.clone()));
    }
    r.parts.push(Part::Table(table(&r.verdicts)));
    r.parts.push(Part::Sheet(Table {
        title: "Sign-off".into(),
        head: ["Role", "Name", "Signature", "Date"].map(String::from).to_vec(),
        rows: ROLES.iter().zip(&spec.names).map(|(role, (name, date))| vec![Cell::from(*role), Cell::from(name.as_str()), Cell::Empty, Cell::from(date.as_str())]).collect(),
    }));
    r
}

/// The report of a log and its ending file, as the page, the window and the command make it.
pub fn make(flight: &Flight, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Seen, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    let made = |f: &Flight| -> Result<(Spec, Seen, Report), String> {
        let seen = run(f);
        let r = report(&spec, &seen, sources.clone(), company, &title);
        Ok((spec.clone(), seen, r))
    };
    let (spec, seen, mut r) = if flight.log.cut.is_none() && flight.log.unread.is_none() {
        made(flight)?
    } else {
        // A last record that may be cut, and a file that ends in the middle of a message, are minded in one place for every check of one
        // log. The height at the end stays a PASS when the log itself says that the vehicle had landed before the file stopped.
        let landed = |s: &Seen, v: &Verdict| v.what.starts_with("Height") && s.height.as_ref().is_ok_and(|h| h.in_air == Some(false));
        crate::log::mind_cut(&flight.log, table, move |_, s, v, _| (false, landed(s, v)), |log| if std::ptr::eq(log, &flight.log) { made(flight) } else { made(&Flight::rerun(log.clone())) })?
    };
    if let (Some((why, _)), Some(l)) = (crate::log::half_written(text, &["ends within", "gap"]), spec.limits.last()) {
        crate::log::mind_doubts(&mut r, table, |v| (v.what.starts_with(l.metric.name()) && v.most == Some(l.bound)).then(|| why.clone()));
    }
    Ok((spec, seen, r))
}

pub fn json(seen: &Seen, r: &Report) -> Value {
    json!({
        "result": r.result(),
        "headline": r.headline(),
        "worst_margin": r.worst_margin_line(),
        "exit": r.exit_code(),
        "summary": r.summary,
        "flights": seen.flights,
        "height_signal": seen.height.as_ref().ok().map(|h| h.signal.clone()),
        "height_above_takeoff_m": seen.height.as_ref().ok().map(|h| h.above),
        "in_air_at_end": seen.height.as_ref().ok().and_then(|h| h.in_air),
        "damaged_bytes": seen.torn + seen.unread.map_or(0, |u| u.0),
        "checks": r.verdicts.iter().map(|v| json!({"check": v.what, "value": v.value, "found": v.found, "unit": v.unit, "most": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
