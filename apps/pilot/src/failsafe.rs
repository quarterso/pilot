//! Did the vehicle do what the test card asked when a failsafe came. The rules are plain text beside the log, so that Git shows
//! who changed one:
//!
//! ```text
//! # failsafe.txt, beside the log
//! Rule: Link loss | trigger = radio lost | mode = Return | within = 3 s
//! Rule: Low battery | trigger = battery warning | mode = Land | within = 10 s
//! Tested by: Ana Ruiz | 2026-12-20
//! ```
//!
//! Each rule is a trigger, the mode the vehicle must be in after it, and how many seconds it has. The trigger is found in the log
//! (a radio or ground station failsafe, a lost link, a message about the battery), the mode is read from the log's own mode
//! signal. The mode is written as the log names it ("Return" in PX4, "RTL" in an ArduPilot copter) and is matched as a whole name,
//! not a part of one: "Land" is not "Precision land". Several names for one rule are written with "or": mode = Return or RTL.
//!
//! PASS when the first change into the mode comes within the time, FAIL with the seconds over when it comes late, and FAIL when
//! the mode never changes into it after the trigger. Not checked, never PASS, when no trigger is in the log (the test may not
//! have been flown), when the log has no modes, and when the vehicle was in that mode already when the trigger came.

use std::path::{Path, PathBuf};

use quarter_report::{Answer, Cell, Part, Report, Sign, Source, Table, Verdict};
use serde_json::{Value, json};

use crate::flight::Flight;
use crate::signoff::{self, Names};
use crate::step::{ROLES, r9};
use crate::vibe::{seconds, split};

pub const FILE: &str = "failsafe.txt";

pub const FIRST: &str = "# What the vehicle must do when a failsafe comes. One line per rule.\n# trigger: radio lost, ground station lost, battery warning, any failsafe, or message: some words of what it said\n# mode: as the log names it (PX4: Return, Land, Hold. ArduPilot copter: RTL, Land, Loiter). Several: Return or RTL\nRule: Link loss | trigger = radio lost | mode = Return | within = 3 s\nRule: Low battery | trigger = battery warning | mode = Land | within = 10 s\nTested by:\nChecked by:\nApproved by:\n";

pub fn file_for(log: &Path) -> PathBuf {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| dir.join(format!("{}.{FILE}", s.to_string_lossy())));
    own.filter(|f| f.is_file()).unwrap_or_else(|| dir.join(FILE))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    Radio,
    Ground,
    Battery,
    Any,
    /// Some words of a message of the vehicle, in lower case.
    Message(String),
}

impl Trigger {
    fn of(s: &str) -> Result<Trigger, String> {
        let low = s.trim().to_lowercase();
        if let Some(m) = low.strip_prefix("message:").or_else(|| low.strip_prefix("message ")) {
            let m = m.trim();
            return if m.is_empty() { Err("\"message:\" needs some words of the message".into()) } else { Ok(Trigger::Message(m.to_string())) };
        }
        match low.as_str() {
            "radio lost" | "radio failsafe" | "rc lost" | "rc failsafe" => Ok(Trigger::Radio),
            "ground station lost" | "gcs lost" | "ground station failsafe" | "gcs failsafe" | "data link lost" => Ok(Trigger::Ground),
            "battery warning" | "low battery" | "battery failsafe" => Ok(Trigger::Battery),
            "any failsafe" | "failsafe" => Ok(Trigger::Any),
            "link loss" | "link lost" => Err("\"link loss\" is the radio or the ground station: write radio lost or ground station lost".into()),
            _ => Err(format!("\"{}\" is not a trigger: radio lost, ground station lost, battery warning, any failsafe, or message: words", s.trim())),
        }
    }

    pub fn words(&self) -> String {
        match self {
            Trigger::Radio => "radio lost".into(),
            Trigger::Ground => "ground station lost".into(),
            Trigger::Battery => "battery warning".into(),
            Trigger::Any => "any failsafe".into(),
            Trigger::Message(m) => format!("message: {m}"),
        }
    }

    fn takes(&self, e: &Event) -> bool {
        match (self, e.kind) {
            (Trigger::Message(m), _) => e.source == "message" && e.text.to_lowercase().contains(m.as_str()),
            (Trigger::Any, k) => !matches!(k, Kind::Late | Kind::Say),
            (Trigger::Radio, Kind::Radio) | (Trigger::Ground, Kind::Ground) | (Trigger::Battery, Kind::Battery) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub name: String,
    pub trigger: Trigger,
    /// The names of the mode that count, as written: Return, RTL.
    pub modes: Vec<String>,
    /// Seconds.
    pub within: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub rules: Vec<Rule>,
    pub names: Names,
}

fn role_of(line: &str) -> bool {
    line.split_once(':').is_some_and(|(r, _)| ROLES.iter().any(|x| x.eq_ignore_ascii_case(r.trim())))
}

/// "Return or RTL", "Return/RTL": the names that count. "or" in any case, so "Guided, no GPS" stays one name.
fn alternatives(s: &str) -> Vec<String> {
    let s = s.replace('/', " or ");
    let low = s.to_ascii_lowercase();
    let (mut out, mut from) = (vec![], 0);
    while let Some(i) = low[from..].find(" or ") {
        out.push(s[from..from + i].trim().to_string());
        from += i + 4;
    }
    out.push(s[from..].trim().to_string());
    out.retain(|x| !x.is_empty());
    out
}

fn rule(v: &str) -> Result<Rule, String> {
    let form = "a Rule is written as: Rule: Name | trigger = radio lost | mode = Return | within = 3 s";
    let p: Vec<&str> = v.split('|').map(str::trim).collect();
    if p.len() != 4 || p.iter().any(|x| x.is_empty()) {
        return Err(form.into());
    }
    let (mut trigger, mut modes, mut within) = (None, None, None);
    for item in &p[1..] {
        let (k, s) = item.split_once('=').ok_or_else(|| format!("\"{item}\": {form}"))?;
        let s = s.trim();
        match (k.trim().to_lowercase().as_str(), s.is_empty()) {
            (_, true) => return Err(format!("\"{}\" has nothing after it", k.trim())),
            ("trigger", _) if trigger.is_none() => trigger = Some(Trigger::of(s)?),
            ("mode", _) if modes.is_none() => {
                let all = alternatives(s);
                if all.is_empty() {
                    return Err("mode has no name".into());
                }
                modes = Some(all);
            }
            ("within", _) if within.is_none() => {
                if split(s)?.1.is_empty() {
                    return Err(format!("\"{s}\": the time needs a unit, s or ms"));
                }
                let n = seconds(s)?;
                if !(n > 0. && n <= 86_400.) {
                    return Err(format!("\"{s}\": the time must be more than 0 and at most a day"));
                }
                within = Some(n);
            }
            ("trigger" | "mode" | "within", _) => return Err(format!("{} is written twice", k.trim())),
            _ => return Err(format!("\"{}\" is not trigger, mode or within", k.trim())),
        }
    }
    match (trigger, modes, within) {
        (Some(trigger), Some(modes), Some(within)) => Ok(Rule { name: p[0].into(), trigger, modes, within }),
        _ => Err(form.into()),
    }
}

/// Reads the file. A line that cannot be read refuses all of it, with its number: a rule must never be lost.
pub fn read(text: &str) -> Result<Spec, String> {
    let mut s = Spec { rules: vec![], names: signoff::read_as(&ROLES, text) };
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
        match line.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v.trim())) {
            Some((k, v)) if k == "rule" => {
                let r = rule(v).map_err(&at)?;
                if s.rules.iter().any(|x| x.name.eq_ignore_ascii_case(&r.name)) {
                    return Err(at(format!("the rule \"{}\" is written twice", r.name)));
                }
                s.rules.push(r);
            }
            _ => return Err(at(format!("cannot read \"{line}\""))),
        }
    }
    if s.rules.is_empty() {
        return Err("it has no rule. Write a line such as: Rule: Link loss | trigger = radio lost | mode = Return | within = 3 s".into());
    }
    Ok(s)
}

/// The file with the names written into it.
pub fn with_names(text: &str, n: &Names) -> String {
    crate::step::with_names(text, n)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Radio,
    Ground,
    Battery,
    /// A flag of the vehicle that says a failsafe is on, and not which.
    Failsafe,
    /// Radio frames that came late: not a failsafe, never a trigger.
    Late,
    /// Any other message of the vehicle. Only a rule with "message:" looks at these.
    Say,
}

/// Something in the log that can set off a rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub t: f64,
    pub kind: Kind,
    /// "Radio failsafe", "Ground station link lost", or the words of a message.
    pub text: String,
    /// The signal or "message" it was read from.
    pub source: String,
    /// It was seen behind a hole in its signal, so it may have come this many seconds earlier.
    pub hidden: Option<f64>,
}

/// The failsafes and link losses in the log, in time. The reading of ArduPilot's ERR codes and of the signal names is the one of
/// look_radio in flight.rs, which Pilot made and no standard was opened for.
pub fn events(f: &Flight) -> Vec<Event> {
    let get = |n: &str| f.log.signals.get(n).filter(|s| !s.v.is_empty() && s.t.len() == s.v.len());
    let mut out: Vec<Event> = vec![];
    // How long before sample `w` its signal has none, when that is a hole and not its usual step.
    let hidden = |t: &[f64], w: usize| crate::field::gap_over(t, t[w - 1], t[w]).map(|g| g.1);
    let mut put = |t: f64, kind: Kind, text: &str, source: &str, hidden: Option<f64>| {
        if t.is_finite() {
            out.push(Event { t, kind, text: text.into(), source: source.into(), hidden });
        }
    };
    if let (Some(sub), Some(code)) = (get("ERR.Subsys"), get("ERR.ECode")) {
        for (i, t) in sub.t.iter().enumerate() {
            let c = code.v.get(i).copied().unwrap_or(0.);
            // ArduPilot's ERR: subsystem 5 is the radio failsafe, 8 the ground station's, 2 the radio (2 a late frame).
            match (sub.v[i] as i64, c as i64) {
                (5, 1) => put(*t, Kind::Radio, "Radio failsafe", "ERR.Subsys", None),
                (8, 1) => put(*t, Kind::Ground, "Ground station failsafe", "ERR.Subsys", None),
                (2, 2) => put(*t, Kind::Late, "Radio frames came late", "ERR.Subsys", None),
                _ => {}
            }
        }
    }
    let flags: [(&str, Kind, &str); 5] = [
        ("input_rc.rc_lost", Kind::Radio, "Radio lost"),
        ("vehicle_status.rc_signal_lost", Kind::Radio, "Radio lost"),
        ("failsafe_flags.manual_control_signal_lost", Kind::Radio, "Radio lost"),
        ("vehicle_status.data_link_lost", Kind::Ground, "Ground station link lost"),
        ("failsafe_flags.gcs_connection_lost", Kind::Ground, "Ground station link lost"),
    ];
    for (name, kind, what) in flags {
        if let Some(s) = get(name) {
            for w in 1..s.v.len() {
                if s.v[w] >= 0.5 && s.v[w - 1] < 0.5 {
                    put(s.t[w], kind, what, name, hidden(&s.t, w));
                }
            }
        }
    }
    if let Some(s) = get("vehicle_status.failsafe") {
        for w in 1..s.v.len() {
            if s.v[w] >= 0.5 && s.v[w - 1] < 0.5 {
                put(s.t[w], Kind::Failsafe, "Failsafe on", "vehicle_status.failsafe", hidden(&s.t, w));
            }
        }
    }
    for m in &f.log.messages {
        let l = m.text.to_lowercase();
        let over = l.contains("cleared") || l.contains("resolved") || l.contains("regained");
        let kind = if over {
            Some(Kind::Say)
        } else if l.contains("radio failsafe") || l.contains("rc failsafe") || l.contains("manual control lost") {
            Some(Kind::Radio)
        } else if l.contains("gcs failsafe") || l.contains("data link lost") || l.contains("connection to ground station lost") || l.contains("telemetry lost") {
            Some(Kind::Ground)
        } else if l.contains("battery") && (l.contains("low") || l.contains("critical") || l.contains("failsafe") || l.contains("warning")) {
            Some(Kind::Battery)
        } else {
            Some(Kind::Say)
        };
        if let Some(k) = kind {
            put(m.t, k, m.text.trim(), "message", None);
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// One stretch in one mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub from: f64,
    pub to: f64,
    pub name: String,
    /// Who or what asked for it, when the log says (see [`asked_by`]).
    pub asked: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub events: Vec<Event>,
    pub modes: Vec<Mode>,
    /// The modes come from the telemetry of a PX4, which sends Descend as Land and Termination as Manual.
    pub merged: bool,
}

pub fn run(f: &Flight) -> Seen {
    Seen { events: events(f), modes: f.modes.iter().map(|m| Mode { from: m.from, to: m.to, name: m.name.clone(), asked: asked_by(f, m.from) }).collect(), merged: crate::tlog::px4_telemetry(&f.log) }
}

fn names_of(modes: &[Mode]) -> String {
    let mut seen: Vec<&str> = vec![];
    for m in modes {
        if !seen.contains(&m.name.as_str()) {
            seen.push(&m.name);
        }
    }
    seen.join(", ")
}

/// A rule held against what the log shows. The value is the seconds from the trigger to the change of mode.
pub fn judge(r: &Rule, s: &Seen) -> (Option<f64>, String, Answer) {
    let none = |why: String| (None, String::new(), Answer::NotChecked(why));
    if s.modes.is_empty() {
        return none("the log has no flight modes, so what the vehicle did after the trigger is not known".into());
    }
    if s.merged && r.modes.iter().any(|m| ["descend", "land", "termination", "manual"].contains(&m.trim().to_lowercase().as_str())) {
        return none("the telemetry of PX4 sends Descend as Land and Termination as Manual, so these modes cannot be told apart. Use the log of the flight controller".into());
    }
    let hits: Vec<&Event> = s.events.iter().filter(|e| r.trigger.takes(e)).collect();
    if hits.is_empty() {
        return none(format!("no \"{}\" in the log: the test may not have been flown, or the log does not record it", r.trigger.words()));
    }
    let want = |m: &Mode| r.modes.iter().any(|w| w.eq_ignore_ascii_case(m.name.trim()));
    let at = |t: f64| crate::plane::balance::fmt(r9(t));
    let n = hits.len();
    // Every trigger is judged by itself: a later one that got no answer must not hide behind an earlier one that did.
    let all: Vec<(Option<f64>, String, Answer)> = hits
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let t = e.t;
            let of = if n > 1 { format!("{} s, the {} of {n}", at(t), ordinal(i + 1)) } else { format!("{} s", at(t)) };
            // The mode it was in when the trigger came.
            if let Some(m) = s.modes.iter().find(|m| m.from < t && t < m.to).filter(|m| want(m)) {
                // Put there by an earlier trigger of this log: this one came while the answer to that one was on.
                if hits[..i].iter().any(|h| h.t <= m.from) {
                    return None;
                }
                return Some((None, String::new(), Answer::NotChecked(format!("it was in {} already, since {} s, when the trigger came at {}", m.name, at(m.from), of))));
            }
            match s.modes.iter().find(|m| m.from >= t && want(m)) {
                Some(m) => {
                    let took = r9(m.from - t);
                    let found = format!("{} after {}, trigger at {of}", m.name, quarter_report::text(took, "s"));
                    let answer = match e.hidden {
                        _ if took > r.within => Answer::Crossed,
                        // Counted from the last sample before the hole it may be too late.
                        Some(g) if took + g > r.within => Answer::NotChecked(format!("{} has no sample in the {} before the trigger was seen at {of}: it may have come earlier", e.source, quarter_report::text(g, "s"))),
                        _ => Answer::Held,
                    };
                    let known = !matches!(answer, Answer::NotChecked(_));
                    Some((known.then_some(took), found, answer))
                }
                None => {
                    let after: Vec<Mode> = s.modes.iter().filter(|m| m.to >= t).cloned().collect();
                    let found = match after.as_slice() {
                        [only] => format!("no change of mode, stayed in {}, trigger at {of}", only.name),
                        _ => format!("never {}: {}, trigger at {of}", r.modes.join(" or "), names_of(&after)),
                    };
                    // A name that is nowhere in the log may be a name written differently.
                    let found = if s.modes.iter().any(want) { found } else { format!("{found}. The log's modes are {}", names_of(&s.modes)) };
                    Some((None, found, Answer::Crossed))
                }
            }
        })
        .collect();
    // The worst one speaks: a FAIL, else Not checked, else the slowest PASS.
    let n = all.len();
    let pick = all.iter().position(|x| matches!(x.2, Answer::Crossed) && x.0.is_none())
        .or_else(|| all.iter().enumerate().filter(|(_, x)| matches!(x.2, Answer::Crossed)).max_by(|a, b| a.1.0.unwrap_or(0.).total_cmp(&b.1.0.unwrap_or(0.))).map(|(i, _)| i))
        .or_else(|| all.iter().position(|x| matches!(x.2, Answer::NotChecked(_))))
        .or_else(|| (0..n).max_by(|a, b| all[*a].0.unwrap_or(0.).total_cmp(&all[*b].0.unwrap_or(0.))))
        .unwrap_or(0);
    all.into_iter().nth(pick).unwrap_or_else(|| none(String::new()))
}

fn ordinal(i: usize) -> String {
    match i {
        1 => "first".into(),
        2 => "second".into(),
        3 => "third".into(),
        _ => format!("{i}th"),
    }
}

pub fn verdicts(spec: &Spec, s: &Seen) -> Vec<Verdict> {
    spec.rules
        .iter()
        .map(|r| {
            let (value, found, answer) = judge(r, s);
            Verdict { place: vec![r.name.clone()], what: format!("{} within {}, after {}", r.modes.join(" or "), quarter_report::text(r.within, "s"), r.trigger.words()), value, found, least: None, most: Some(r.within), unit: "s".into(), answer }
        })
        .collect()
}

pub fn table(vs: &[Verdict]) -> Table {
    Table {
        title: "Failsafe response".into(),
        head: ["Rule", "Check", "Found", "Limit", "Margin", "Result"].map(String::from).to_vec(),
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

/// ArduPilot's reasons for a change of mode: `ModeReason` in libraries/AP_Vehicle/ModeReason.h (opened 2026-12-22, values 0 to 19).
fn reason(n: i64) -> String {
    match n {
        0 => "not said (unknown)",
        1 => "the pilot, by radio",
        2 => "the ground station",
        3 => "radio failsafe",
        4 => "battery failsafe",
        5 => "ground station failsafe",
        6 => "estimator failsafe",
        7 => "GPS glitch",
        8 => "the mission ended",
        9 => "throttle land escape",
        10 => "fence breached",
        11 => "terrain failsafe",
        12 => "brake timeout",
        13 => "flip complete",
        14 => "avoidance",
        15 => "avoidance recovery",
        16 => "throw complete",
        17 => "terminate",
        18 => "toy mode",
        19 => "crash failsafe",
        _ => return format!("reason {n} (not known here)"),
    }
    .into()
}

/// Who or what asked for the mode that began at `from`, when the log says. ArduPilot writes the reason in MODE.Rsn. PX4 writes
/// the mode that the user chose (vehicle_status.nav_state_user_intention, VehicleStatus.msg: "Mode that the user selected (might
/// be different from nav_state in a failsafe situation)", opened 2026-12-22): equal to the mode, the user asked for it; different,
/// the vehicle changed it itself. Nothing else is guessed: "not in the log" when neither signal is there.
pub fn asked_by(f: &Flight, from: f64) -> String {
    let at = |name: &str| -> Option<f64> {
        let s = f.log.signals.get(name).filter(|s| !s.v.is_empty() && s.t.len() == s.v.len())?;
        let i = s.t.partition_point(|t| *t <= from + 1e-6);
        s.v.get(i.checked_sub(1)?).copied().filter(|v| v.is_finite())
    };
    if let Some(r) = at("MODE.Rsn") {
        return reason(r as i64);
    }
    if let (Some(chosen), Some(now)) = (at("vehicle_status.nav_state_user_intention"), at("vehicle_status.nav_state")) {
        let flag = at("vehicle_status.failsafe").is_some_and(|v| v >= 0.5);
        return if chosen == now {
            "the user chose it".into()
        } else {
            format!("the vehicle itself{}; the user had chosen {}", if flag { " (failsafe on)" } else { "" }, crate::flight::px4_mode(chosen as i64))
        };
    }
    "not in the log".into()
}

/// The modes of the flight with their times, and the triggers that were found.
pub fn timeline(s: &Seen) -> Vec<Table> {
    let at = |t: f64| crate::plane::balance::fmt(r9(t));
    vec![
        Table {
            title: "Flight modes".into(),
            head: ["From, s", "To, s", "Mode", "Asked by"].map(String::from).to_vec(),
            rows: s.modes.iter().map(|m| vec![Cell::from(at(m.from)), Cell::from(at(m.to)), Cell::from(m.name.clone()), Cell::from(m.asked.clone())]).collect(),
        },
        Table {
            title: "Triggers found".into(),
            head: ["At, s", "What", "From"].map(String::from).to_vec(),
            rows: s.events.iter().filter(|e| e.kind != Kind::Say).map(|e| vec![Cell::from(at(e.t)), Cell::from(e.text.clone()), Cell::from(e.source.clone())]).collect(),
        },
    ]
}

pub fn block(n: &Names) -> Sign {
    signoff::block_as(&ROLES, n)
}

/// The report: the verdicts in the shared words, the table, the timeline, and the block to sign.
pub fn report(spec: &Spec, seen: &Seen, sources: Vec<Source>, company: &str, title: &str) -> Report {
    let mut r = Report {
        title: format!("{title}: failsafe response"),
        company: company.into(),
        made_by: format!("Pilot {}", env!("CARGO_PKG_VERSION")),
        date: quarter_report::today(),
        places: vec!["Rule".into()],
        verdicts: verdicts(spec, seen),
        margins: true,
        sources,
        last_word: "This is a calculation from the numbers in the log. It says which mode the vehicle was in and when, not why it changed. The decision to fly is for the engineer.".into(),
        how: vec![
            "Each rule is a trigger, the mode the vehicle must be in after it, and the seconds it has. The trigger is the first of its kind in the log. The time taken is from the trigger to the first change into the mode.".into(),
            "The mode is matched as a whole name, as the log writes it: Land is not Precision land. If the mode never changes into it after the trigger, that is a FAIL, with the modes that were there.".into(),
            "No trigger in the log is Not checked, not PASS: the test may not have been flown. So is a log without modes, and a vehicle that was in the mode already when the trigger came.".into(),
            "A margin is how far a value is inside its limit: positive holds, negative is the seconds over. A value that cannot be calculated with confidence is Not checked, with the reason, and is never PASS.".into(),
            "Values are compared to a billionth.".into(),
            crate::field::ZERO.into(),
        ],
        sign: Some(block(&spec.names)),
        ..Report::default()
    };
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = format!("{} rules.", spec.rules.len());
    }
    r.parts.push(Part::Table(table(&r.verdicts)));
    for t in timeline(seen) {
        if !t.rows.is_empty() {
            r.parts.push(Part::Table(t));
        }
    }
    r.parts.push(Part::Sheet(Table {
        title: "Sign-off".into(),
        head: ["Role", "Name", "Signature", "Date"].map(String::from).to_vec(),
        rows: ROLES.iter().zip(&spec.names).map(|(role, (name, date))| vec![Cell::from(*role), Cell::from(name.as_str()), Cell::Empty, Cell::from(date.as_str())]).collect(),
    }));
    r
}

/// The report of a log and its failsafe file, as the page, the window and the command make it.
pub fn make(flight: &Flight, log_bytes: &[u8], log_name: &str, text: &str, file_name: &str, company: &str) -> Result<(Spec, Seen, Report), String> {
    let spec = read(text).map_err(|e| format!("{file_name}: {e}"))?;
    let sources = vec![Source { name: log_name.into(), sha256: quarter_report::sha256(log_bytes) }, Source { name: file_name.into(), sha256: quarter_report::sha256(text.as_bytes()) }];
    let title = Path::new(log_name).file_stem().map_or_else(|| log_name.to_string(), |s| s.to_string_lossy().into_owned());
    let made = |f: &Flight| -> Result<(Spec, Seen, Report), String> {
        let seen = run(f);
        let r = report(&spec, &seen, sources.clone(), company, &title);
        Ok((spec.clone(), seen, r))
    };
    if flight.log.cut.is_none() && flight.log.unread.is_none() {
        return made(flight);
    }
    // A file that ends in the middle of a message does not know what came after: a rule that held is Not checked.
    crate::log::mind_cut(&flight.log, table, |_, _, _, _| (false, false), |log| if std::ptr::eq(log, &flight.log) { made(flight) } else { made(&Flight::rerun(log.clone())) })
}

/// The words of the command: the table of rules, then the modes and the triggers.
pub fn words(r: &Report, s: &Seen) -> String {
    let mut o = crate::plane::balance::words(r, &table(&r.verdicts));
    for t in timeline(s) {
        if t.rows.is_empty() {
            continue;
        }
        o += &format!("\n{}\n", t.title);
        for row in &t.rows {
            let cells: Vec<String> = row.iter().map(|c| match c {
                Cell::Text(s) | Cell::Shown(_, s) => s.clone(),
                Cell::Value(v, u) => quarter_report::text(*v, u),
                Cell::Empty => String::new(),
            }).collect();
            o += &format!("  {}\n", cells.join("  "));
        }
    }
    o
}

pub fn json(seen: &Seen, r: &Report) -> Value {
    json!({
        "result": r.result(),
        "headline": r.headline(),
        "worst_margin": r.worst_margin_line(),
        "exit": r.exit_code(),
        "summary": r.summary,
        "times": crate::field::ZERO,
        "checks": r.verdicts.iter().map(|v| json!({"rule": v.place[0], "check": v.what, "seconds": v.value, "found": v.found, "within_s": v.most, "result": v.answer.word(), "why": v.answer.why()})).collect::<Vec<_>>(),
        "modes": seen.modes.iter().map(|m| json!({"from": m.from, "to": m.to, "name": m.name, "asked_by": m.asked})).collect::<Vec<_>>(),
        "triggers": seen.events.iter().filter(|e| e.kind != Kind::Say).map(|e| json!({"t": e.t, "what": e.text, "source": e.source})).collect::<Vec<_>>(),
        "not_checked": r.not_checked().iter().map(|o| json!({"kind": o.kind, "what": o.what, "why": o.why})).collect::<Vec<_>>(),
    })
}
