//! The flights of a test day: every log in a folder, measured the same way and held against the same limits.
//!
//! A limit is one line, written as people say it: `Roll stays -30..30 deg` ([`quarter_report::limits`]). The channels with
//! a plain name are the same for every autopilot. Any other signal goes by its name in the log.
//!
//! What cannot be judged is "not checked", with the reason, and never passes: a signal that the log does not have, a hole
//! in it, a log that ends in the air, a unit that the log does not name. A limit that was crossed stays crossed, whatever
//! else is missing.

use std::path::{Path, PathBuf};

use quarter_report::limits::{fits, hold, same_name, Known, Limit, Limits};
pub use quarter_report::Answer;

use crate::flight::{clock, Flight, Grade, Look, Span};
use crate::log::{FlightLog, Series};

/// The file beside the logs that keeps their limits.
pub const LIMITS: &str = "limits.txt";
/// The line in it that says what the limits are held over. Without one it is the time in the air.
pub const WHOLE: &str = "over the whole log";
pub const AIR: &str = "from takeoff to landing";

/// The channels that every log is asked for, with their units. Altitude is above takeoff.
pub const CHANNELS: [(&str, &str); 12] = [
    ("Roll", "°"), ("Pitch", "°"), ("Altitude", "m"), ("Ground speed", "m/s"), ("Climb rate", "m/s"), ("Battery voltage", "V"), ("Cell voltage", "V"), ("Battery current", "A"),
    ("Vibration", "m/s²"), ("Clipping", ""), ("Satellites", ""), ("GPS horizontal accuracy", "m"),
];

/// What six of them were called before. Old limit files go on working, and nothing shows these words any more.
const BEFORE: [(&str, &str); 6] = [("Height", "Altitude"), ("Climb", "Climb rate"), ("Battery", "Battery voltage"), ("Cell", "Cell voltage"), ("Current", "Battery current"), ("GPS error", "GPS horizontal accuracy")];

/// What can be asked of a channel. Without a word it is every sample.
pub const ALL: &str = "all samples";
pub const MAX: &str = "max";
pub const MIN: &str = "min";
pub const MEAN: &str = "mean";

const KNOWN: [Known; 4] = [
    Known { name: ALL, also: &["within", "stays"], unit: None },
    Known { name: MAX, also: &["maximum", "highest"], unit: None },
    Known { name: MIN, also: &["minimum", "lowest"], unit: None },
    Known { name: MEAN, also: &["average", "avg"], unit: None },
];

/// In volts. A limit on "Voltage" under this can be meant for one cell, whose highest voltage is under 4.5 V.
const LEAST_BATTERY: f64 = 5.;

/// A longer file is refused: all of it goes into the memory, several times over. A recording of a robot is read a piece at a
/// time and has no limit.
const LARGEST: u64 = 2 << 30;

/// A unit as it is typed or as a log has it, as a number of its plain unit. Something that is only counted has none.
pub fn unit(u: &str) -> Option<(f64, &'static str)> {
    Some(match u.trim() {
        "°" | "deg" | "degree" | "degrees" | "degheading" => (1., "°"),
        "rad" => (1., "rad"),
        "°/s" | "deg/s" => (1., "°/s"),
        "rad/s" => (1., "rad/s"),
        "m" => (1., "m"),
        "km" => (1e3, "m"),
        "cm" => (0.01, "m"),
        "mm" => (1e-3, "m"),
        "um" | "µm" | "μm" => (1e-6, "m"),
        "ft" | "feet" => (0.3048, "m"),
        "m/s" => (1., "m/s"),
        "km/h" => (1. / 3.6, "m/s"),
        "kn" | "kt" | "knots" => (1852. / 3600., "m/s"),
        "mph" => (0.44704, "m/s"),
        "ft/s" => (0.3048, "m/s"),
        "m/s²" | "m/s2" | "m/s^2" | "m/s/s" => (1., "m/s²"),
        "g" => (9.80665, "m/s²"),
        "V" => (1., "V"),
        "mV" => (1e-3, "V"),
        "A" => (1., "A"),
        "mA" => (1e-3, "A"),
        "°C" | "degC" => (1., "°C"),
        "Pa" => (1., "Pa"),
        "hPa" | "mbar" => (100., "Pa"),
        "s" => (1., "s"),
        "ms" => (1e-3, "s"),
        "Hz" => (1., "Hz"),
        "rpm" => (1., "rpm"),
        "%" => (1., "%"),
        "no unit" | "satellites" | "satellite" | "sats" | "times" | "event" | "events" => (1., ""),
        _ => return None,
    })
}

/// A unit as a person types it in a limit: those of [`unit`], a small "v", and the words, "50 meters" and "20 meters per
/// second". Only for what is typed: "(v)" in the heading of a log can be a speed.
pub(crate) fn typed(u: &str) -> Option<(f64, &'static str)> {
    unit(u).or_else(|| {
        let small = u.trim().to_lowercase();
        if small == "v" {
            return Some((1., "V"));
        }
        let rate = [" per second", " per sec", "/second", "/sec", "/s"].iter().find_map(|e| small.strip_suffix(*e));
        if let Some(known) = rate.and_then(|w| unit(&format!("{w}/s"))) {
            return Some(known);
        }
        let word = rate.unwrap_or(&small);
        let many = if word.ends_with('s') { word.to_string() } else { format!("{word}s") };
        Some((1., match (many.as_str(), rate.is_some()) {
            ("meters" | "metres", false) => "m",
            ("meters" | "metres", true) => "m/s",
            ("degrees", false) => "°",
            ("degrees", true) => "°/s",
            ("volts", false) => "V",
            ("seconds" | "secs", false) => "s",
            _ => return None,
        }))
    })
}

/// Limits as somebody writes them, line by line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Written {
    /// Those that could be read.
    pub limits: Limits,
    /// Whether they are held over the whole log.
    pub whole: bool,
    /// The line of each limit, counted from 1.
    pub lines: Vec<usize>,
    /// Lines that could not be read, and why.
    pub bad: Vec<(usize, String)>,
}

pub fn written(text: &str) -> Written {
    let mut w = Written::default();
    let mut over: Option<bool> = None;
    let mut titled = false;
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let (n, line) = (i + 1, line.trim());
        let bare = line.trim_end_matches(['.', ':']);
        let said = bare.to_lowercase();
        // The words behind a limit hold for one line only, and there is no such thing: say what to write instead.
        if let Some(limit) = [WHOLE, AIR].iter().find_map(|w| bare.len().checked_sub(w.len()).filter(|k| *k > 0 && bare.is_char_boundary(*k) && bare[*k..].eq_ignore_ascii_case(w)).map(|k| (w, bare[..k].trim()))).filter(|l| !l.1.is_empty() && !l.1.starts_with('#')) {
            w.bad.push((n, format!("\"{}\" is a line of its own, for every limit of the file. Write it alone in the line above the limit, and here only: {}", limit.0, limit.1)));
            continue;
        }
        if said == WHOLE || said == AIR {
            if over.is_some_and(|o| o != (said == WHOLE)) {
                w.bad.push((n, format!("this file has both \"{AIR}\" and \"{WHOLE}\". Keep one of them")));
            }
            over.get_or_insert(said == WHOLE);
        } else if let Some(t) = line.strip_prefix('#') {
            // The first one is the title, unless it only says which folder the limits were taken over from.
            let t = t.trim();
            if !titled && !t.is_empty() {
                titled = true;
                if !crate::earlier::says_where_from(t) {
                    w.limits.title = t.into();
                }
            }
        } else if !line.is_empty() {
            // One number of every flight, and how it changes from flight to flight.
            match crate::trends::read(line) {
                Ok(None) => {}
                Ok(Some((_, l))) => {
                    w.lines.push(n);
                    w.limits.all.push(l);
                    continue;
                }
                Err(e) => {
                    w.bad.push((n, e));
                    continue;
                }
            }
            // Conditions that are joined, or a formula in place of a signal.
            match crate::joined::read(line) {
                Ok(crate::joined::Line::Ordinary) => {}
                Ok(crate::joined::Line::Signal(l) | crate::joined::Line::Rule(_, l)) => {
                    w.lines.push(n);
                    w.limits.all.push(l);
                    continue;
                }
                Err(e) => {
                    let new = renamed(line, name_in(line)).map(|l| format!("the name is not recognized. Write \"{l}\""));
                    w.bad.push((n, new.unwrap_or(e)));
                    continue;
                }
            }
            let full = match spelled_out(extras(line).2) {
                Ok(f) => f,
                Err(e) => {
                    w.bad.push((n, e));
                    continue;
                }
            };
            match Limits::read(&full, &KNOWN, typed) {
                Ok(l) if !l.all.iter().all(|l| l.of.chars().any(char::is_alphanumeric)) => w.bad.push((n, "enter a channel or signal name".into())),
                Ok(mut l) => {
                    l.all.iter_mut().for_each(|l| l.text = line.into());
                    w.lines.extend(l.all.iter().map(|_| n));
                    w.limits.all.extend(l.all);
                }
                // It was read alone, so its own number is 1.
                Err(e) => {
                    let why = e.strip_prefix(&format!("line 1, \"{full}\": ")).unwrap_or(&e);
                    w.bad.push((n, if why.starts_with("write a channel") { FIRST.into() } else { with_example(line, why) }));
                }
            }
        }
    }
    w.whole = over == Some(true);
    w
}

/// What is said to a line without a channel or without a limit.
const FIRST: &str = "write a channel and a limit, such as Altitude max <= 120 m or Roll -35..35 deg";

/// A line with everything that a person may leave out: without max, min or mean every sample is meant, and what is only
/// counted has no unit.
fn spelled_out(line: &str) -> Result<String, String> {
    let (file, rest) = line.split_once(':').map_or(("", line), |(f, _)| (&line[..f.len() + 1], &line[f.len() + 1..]));
    // Where the limit begins: at its sign, or at the first number of a range, "14..16 V" or "14 V..16 V".
    let sign = [">=", "<=", "≥", "≤"].iter().filter_map(|s| rest.find(s)).min();
    let range = || {
        let low = rest[..rest.find("..")?].trim_end();
        let last = |t: &str| t.rfind(char::is_whitespace).map_or(0, |i| i + t[i..].chars().next().map_or(0, char::len_utf8));
        let number = |t: &str| t.trim_start_matches(['-', '+', '.']).starts_with(|c: char| c.is_ascii_digit());
        let one = last(low);
        // A unit may stand alone behind its number.
        let two = last(low[..one].trim_end());
        if number(&low[one..]) { Some(one) } else { Some(two).filter(|i| number(&low[*i..])) }
    };
    let Some(at) = sign.or_else(range) else { return Ok(line.into()) };
    let (of, limit) = (rest[..at].trim(), &rest[at..]);
    let words = || KNOWN.iter().flat_map(|k| std::iter::once(&k.name).chain(k.also));
    if of.is_empty() || words().any(|n| of.eq_ignore_ascii_case(n)) {
        return Err(FIRST.into());
    }
    let said = words().find(|n| of.to_lowercase().ends_with(&format!(" {n}"))).map(|n| of[..of.len() - n.len()].trim_end());
    if said.is_none() {
        // "Roll tays <= 3 deg" is no signal called "Roll tays".
        if let Some((name, more)) = CHANNELS.iter().map(|c| c.0).chain(BEFORE.iter().map(|b| b.0)).filter_map(|c| Some((c, of.get(c.len()..).filter(|m| m.starts_with(' ') && of[..c.len()].eq_ignore_ascii_case(c))?.trim()))).max_by_key(|c| c.0.len()) {
            if more.parse::<u32>().is_err() && plain_name(of).is_none() {
                return Err(format!("\"{more}\" is not recognized after \"{name}\". Use max, min or mean, or nothing to check every sample. If \"{of}\" is a column in the log, write \"within\" after it"));
            }
        }
    }
    // PX4 writes the output of a motor from 0 to 1, without a unit.
    let part = of.contains("actuator_motors") && of.contains(".control");
    let counted = part || plain_name(said.unwrap_or(of).trim_end_matches(|c: char| c.is_ascii_digit()).trim()).is_some_and(|n| matches!(n, "Clipping" | "Satellites"));
    let bare = limit.trim_end().ends_with(|c: char| c.is_ascii_digit() || c == '.');
    Ok(format!("{file}{}{of}{} {limit}{}", if file.is_empty() { "" } else { " " }, if said.is_none() { " within" } else { "" }, if counted && bare { " events" } else { "" }))
}

/// One limit for each of [`CHANNELS`], in the same order, for a message that shows what to write.
const EXAMPLES: [&str; 12] = [
    "Roll -30..30 deg", "Pitch -30..30 deg", "Altitude max <= 50 m", "Ground speed max <= 20 m/s", "Climb rate max <= 4 m/s", "Battery voltage min >= 14 V", "Cell voltage min >= 3.5 V", "Battery current max <= 40 A",
    "Vibration max <= 30 m/s2", "Clipping max <= 0", "Satellites min >= 8", "GPS horizontal accuracy max <= 3 m",
];

/// The unit of a channel and the example for it. The unit is written as a keyboard has it.
fn example(channel: &str) -> (&'static str, &'static str) {
    let i = CHANNELS.iter().position(|c| c.0 == channel).unwrap_or(2);
    (match CHANNELS[i].1 { "°" => "deg", "m/s²" => "m/s2", u => u }, EXAMPLES[i])
}

/// The name that a limit begins with, behind the name of a log and a flight mode: "Speed" for "a.ulg: Speed max <= 20 m/s".
fn name_in(line: &str) -> &str {
    let rest = extras(line).2;
    let rest = rest.split_once(':').map_or(rest, |x| x.1);
    let name = rest.split(['<', '>', '≤', '≥']).next().unwrap_or("").trim();
    let small = name.to_lowercase();
    let word = KNOWN.iter().flat_map(|k| std::iter::once(&k.name).chain(k.also)).find(|w| small.ends_with(&format!(" {w}")));
    word.map_or(name, |w| name[..name.len() - w.len()].trim_end())
}

/// Why a unit was not read, with a line that shows how it is written. A unit is never put in for the person: a missing one
/// is asked for, and a number with an unknown one is not used in the example.
fn with_example(line: &str, why: &str) -> String {
    let (none, odd) = (why.ends_with("has no unit"), why.ends_with("is not recognized"));
    if !none && !odd {
        return why.into();
    }
    let name = name_in(line);
    if let Some(h) = hint(line, name) {
        // A table can have a column of that name, so the unit of that is asked for too.
        return if none { format!("{why}. Write the unit behind the number, or \"no unit\" for a signal without one. {h}") } else { format!("{why}. {h}") };
    }
    // "Roll" also for a range, "Roll -30..30", where no sign ends the name.
    let begins = |n: &&str| name.get(..n.len()).is_some_and(|b| b.eq_ignore_ascii_case(n)) && !name[n.len()..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.'));
    let Some(own) = plain_names().filter(begins).max_by_key(|n| n.len()).and_then(plain_name) else {
        return if none { format!("{why}. Write the unit behind the number, such as \"Altitude max <= 50 m\", or \"no unit\" for a signal without one") } else { format!("{why}. Write one such as m, m/s, deg, V, A or s: \"Altitude max <= 50 m\"") };
    };
    let (unit, sample) = example(own);
    if odd {
        return format!("{why}. {own} {}. Write for example \"{sample}\"", if unit.is_empty() { "has no unit".into() } else { format!("is in {unit}") });
    }
    let body = quarter_report::limits::requirement_of(line).map_or(line, |r| r.0);
    let limit = extras(body).2;
    let end = line.find(limit).map(|i| i + limit.len()).filter(|_| limit.ends_with(|c: char| c.is_ascii_digit()));
    let such = end.map_or(sample.into(), |i| format!("{} {unit}{}", &line[..i], &line[i..]));
    format!("{why}. Write the unit behind the number, such as \"{such}\"")
}

/// Names that people type for a channel and that no channel has.
const LIKE: [(&str, &str); 6] = [("speed", "Ground speed"), ("velocity", "Ground speed"), ("vertical speed", "Climb rate"), ("voltage", "Battery voltage"), ("alt", "Altitude"), ("sats", "Satellites")];

/// The channel that such a name can mean, and the word that stood in front of it: Altitude and "max" for "Max altitude".
fn like(of: &str) -> Option<(&'static str, &'static str)> {
    let name = of.trim().to_lowercase();
    let front = KNOWN[1..].iter().find_map(|k| std::iter::once(&k.name).chain(k.also).find_map(|w| name.strip_prefix(*w)?.strip_prefix(' ')).map(|r| (k.name, r.trim())));
    let (word, rest) = front.unwrap_or(("", name.as_str()));
    let own = LIKE.iter().find(|l| l.0 == rest).map(|l| l.1).or_else(|| plain_name(rest).filter(|_| !word.is_empty()))?;
    Some((own, word))
}

/// The same line with the name of the channel that can be meant. None when the new line would not be a limit on it.
fn renamed(line: &str, of: &str) -> Option<String> {
    let (own, word) = like(of)?;
    let new = line.replacen(of, format!("{own} {word}").trim_end(), 1);
    let w = written(&new);
    let [l] = w.limits.all.as_slice() else { return None };
    let plain = plain_name(&l.of) == Some(own) && CHANNELS.iter().any(|c| *c == (own, l.unit.as_str()));
    let joined = crate::joined::rule(l).is_some_and(|r| r.names.iter().any(|n| plain_name(n) == Some(own)));
    (w.bad.is_empty() && (plain || joined)).then_some(new)
}

/// What to write in place of a name that no channel has: `Write "Altitude max <= 50 m"`. Without a point at its end.
fn hint(line: &str, of: &str) -> Option<String> {
    let own = like(of)?.0;
    // Without the person's own line, the number is one of an example, and it is said to be.
    let (how, new) = renamed(line, of).map_or_else(|| ("Write for example", example(own).1.into()), |new| ("Write", new));
    Some(format!("{how} \"{new}\"{}", match own { "Ground speed" => " for the speed over the ground", "Battery voltage" => " for the whole battery, or use Cell voltage for one cell", _ => "" }))
}

/// Limits as they are written in a file, and whether they are held over the whole log. One line that cannot be read
/// refuses them all. Nothing but a title is no mistake: there is nothing to hold then.
pub fn limits(text: &str) -> Result<(Limits, bool), String> {
    let w = written(text);
    if w.bad.is_empty() {
        return Ok((w.limits, w.whole));
    }
    let line = |n: usize| text.trim_start_matches('\u{feff}').lines().nth(n - 1).unwrap_or("").trim().to_string();
    Err(w.bad.iter().map(|(n, e)| format!("line {n}, \"{}\": {e}", line(*n))).collect::<Vec<_>>().join("\n"))
}

/// What a line may say beside its limit: a flight mode it holds in only, "in Loiter: Altitude max <= 50 m" or
/// "Altitude max <= 50 m in Loiter", and how long a limit may be crossed before that counts, "Roll -30..30 deg for 2 s". Gives
/// the mode, the seconds and the rest of the line.
pub fn extras(line: &str) -> (Option<String>, Option<f64>, &str) {
    let mut rest = line.trim();
    let mut mode = None;
    // `get`, not a slice: byte 3 may lie inside a letter ("Высота", "Cañada").
    if rest.len() > 3 && rest.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("in ")) {
        if let Some((m, after)) = rest[3..].split_once(':') {
            let m = m.trim();
            // A file name has a point or a star in it: "in flight-2.ulg:" is no mode.
            if !m.is_empty() && !m.contains(['.', '*', '/', '\\']) {
                (mode, rest) = (Some(m.to_string()), after.trim());
            }
        }
    }
    // Both can stand behind the limit, in any order: "for 2 s in Mission", "in Mission for 2 s".
    let mut allow = None;
    for _ in 0..2 {
        if allow.is_none() {
            if let Some((v, before)) = seconds_behind(rest) {
                allow = Some(v);
                rest = before;
            }
        }
        if mode.is_none() {
            if let Some((m, before)) = mode_behind(rest) {
                mode = Some(m);
                rest = before;
            }
        }
    }
    (mode, allow, rest)
}

/// The flight mode and the seconds that a limit was written with. The requirement at the end of its line is not in the way.
pub fn mode_and_time(l: &Limit) -> (Option<String>, Option<f64>) {
    // A trend has its flight mode in what it is of.
    if crate::trends::is(&l.text) {
        return (None, None);
    }
    let bare = l.requirement.as_ref().and_then(|_| l.text.rfind('[')).map_or(l.text.as_str(), |i| &l.text[..i]);
    let (mode, allow, _) = extras(bare);
    (mode, allow)
}

/// The seconds at the end of a line, "Roll -30..30 deg for 2 s", and what stands before them.
fn seconds_behind(line: &str) -> Option<(f64, &str)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [.., f, n, u] = words.as_slice() else { return None };
    if !f.eq_ignore_ascii_case("for") || !["s", "sec", "secs", "second", "seconds"].contains(&u.to_lowercase().as_str()) {
        return None;
    }
    let v = n.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.)?;
    Some((v, line[..line.rfind(f)?].trim_end()))
}

/// The flight mode at the end of a line, "Altitude max <= 50 m in Loiter", and what stands before it. Only behind the limit
/// itself: a signal may have the word in its name.
fn mode_behind(line: &str) -> Option<(String, &str)> {
    // The small letters of ASCII have the same places as the large ones.
    let small = line.to_ascii_lowercase();
    // The words are those of a condition: "Never: Battery current over 40 A in Mission".
    let sign = ["<", ">", "≤", "≥", "..", " over ", " above ", " under ", " below "].iter().filter_map(|s| small.find(s)).min()?;
    let at = small.rfind(" in ").filter(|i| *i > sign)?;
    let mode = line[at + 4..].trim();
    if mode.is_empty() || mode.contains(['[', ']', '{', '}', '<', '>', '=', ':']) {
        return None;
    }
    Some((mode.to_string(), line[..at].trim_end()))
}

/// The times of `spans` that the vehicle spent in the mode `name`. Names are matched without regard to capitals or spaces.
pub fn in_mode(spans: &[Span], modes: &[Span], name: &str) -> Vec<Span> {
    let plain = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let want = plain(name);
    let mut out = vec![];
    for m in modes.iter().filter(|m| plain(&m.name) == want) {
        for p in spans {
            let (from, to) = (m.from.max(p.from), m.to.min(p.to));
            if to > from {
                out.push(Span { from, to, name: m.name.clone() });
            }
        }
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    out
}

/// What can be written where the cursor is: its name, what it is, and from where in the text it is put in. `signals` are
/// those of the logs. Without `asked` only when two letters are there.
pub fn offers(text: &str, at: usize, asked: bool, signals: &[String]) -> Vec<(String, &'static str, usize)> {
    let Some(before) = text.get(..at) else { return vec![] };
    let line = before.rfind('\n').map_or(0, |i| i + 1);
    let begin = line + before[line..].rfind(':').map_or(0, |i| i + 1);
    let typed = &before[begin..];
    let from = begin + typed.len() - typed.trim_start().len();
    let typed = typed.trim_start();
    if before[line..].trim_start().starts_with('#') || ["<", ">", "≤", "≥", ".."].iter().any(|s| typed.contains(s)) || !asked && typed.trim_end().len() < 2 {
        return vec![];
    }
    let small = typed.to_lowercase();
    let whole = |n: &str| small.strip_prefix(&n.to_lowercase()).filter(|r| r.starts_with(' ')).map(|r| r.trim_start().to_string());
    // Behind a name comes what is asked of it.
    if let Some(rest) = CHANNELS.iter().map(|c| c.0).chain(BEFORE.iter().map(|b| b.0)).filter_map(|c| Some((c.len(), whole(c)?))).max_by_key(|c| c.0).map(|c| c.1).or_else(|| typed.split_once(' ').filter(|(n, _)| n.contains('.')).map(|(_, r)| r.trim_start().to_lowercase())) {
        const ASKS: [(&str, &str); 3] = [(MAX, "highest sample"), (MIN, "lowest sample"), (MEAN, "mean over time")];
        return ASKS.iter().filter(|a| a.0.starts_with(&rest) && a.0 != rest).map(|a| (a.0.to_string(), a.1, at - rest.len())).collect();
    }
    let plain = CHANNELS.iter().filter(|c| format!(" {}", c.0.to_lowercase()).contains(&format!(" {}", small.trim_end()))).map(|c| (c.0.to_string(), if c.1.is_empty() { "a plain number" } else if c.0 == "Altitude" { "m, above takeoff" } else { c.1 }, from));
    let bare = signals.iter().map(|s| s.split_once(", ").map_or(s.as_str(), |(n, _)| n)).filter(|s| small.trim_end().len() > 1 && s.to_lowercase().contains(small.trim_end()));
    plain.chain(bare.map(|s| (s.to_string(), "in a log here", from))).take(60).collect()
}

/// The same text with the line for this choice in place of the one before.
pub fn held_over(text: &str, whole: bool) -> String {
    let is = |l: &&str| [WHOLE, AIR].contains(&l.trim().trim_end_matches(['.', ':']).to_lowercase().as_str());
    let mut lines: Vec<&str> = text.lines().filter(|l| !is(l)).collect();
    // Behind the title, where a person looks first.
    let at = lines.iter().position(|l| !l.trim_start().starts_with('#')).unwrap_or(lines.len());
    lines.insert(at, if whole { WHOLE } else { AIR });
    lines.join("\n") + "\n"
}

/// One curve of one flight.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Channel {
    pub name: String,
    /// The signals of the log that it is made of.
    pub from: String,
    /// The plain unit. None when the log names none.
    pub unit: Option<String>,
    /// The unit as the log has it, when it is not one of those that Pilot knows, such as mW. Then `unit` is None. Else empty.
    pub odd_unit: String,
    pub series: Series,
    /// When each sensor had a number, for a curve that is made of several. One that stops must not hide behind the others.
    pub clocks: Vec<Vec<f64>>,
    /// When one of them had a sample without a number, or with one that the vehicle itself does not trust.
    pub empty: Vec<f64>,
    /// Samples without a number where the vehicle marked nothing: they count as lost beside `empty`.
    pub missing: Vec<f64>,
    /// Why it is not trusted: "The GPS had no fix".
    pub words: String,
    /// Samples that had the time of another one, so that they were not kept.
    pub twice: usize,
    /// It counts on from the start of the log. What matters is how much came since takeoff.
    pub counts: bool,
    /// Where a sensor wrote the very same number again and again: from, to, and the number.
    pub still: Vec<(f64, f64, f64)>,
    /// What has to be said of it beside the answers.
    pub notes: Vec<String>,
    /// How far a value may be off, by how the log has it.
    pub doubt: f64,
    /// Why there is no curve.
    pub why: String,
    /// The same counted in another way. Where that gives another answer, nobody can say.
    pub others: Vec<Reading>,
    /// Other ways to know the same. They can shake an answer that held, and none that was crossed.
    pub ways: Vec<Way>,
    /// The voltage of each battery cell, when the curve is the lowest of them.
    pub cells: Option<crate::cells::Cells>,
    /// Why a cell can be worse than this curve shows: "The log has only the pack". A limit on a cell never passes then.
    pub unseen: String,
    /// It is in no log: Pilot worked it out for a limit with a formula or with joined conditions.
    pub made: bool,
    /// The height of a rocket, under the name that its column has in the file.
    pub own_height: bool,
}

/// The same numbers of the log, counted in another way.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// "With the resets taken out it is".
    pub says: String,
    pub series: Series,
    /// The number that stands beside the answer, when it is far from the one of the log.
    pub beside: Option<f64>,
}

/// Another sensor that knows the same.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// "GPS", "distance sensor".
    pub name: &'static str,
    pub series: Series,
    /// How far it has to be beyond a limit before it counts. None when it is only shown.
    pub margin: Option<f64>,
    /// Whether it sees all of the flight. A distance sensor sees only as far as it can.
    pub all: bool,
    /// Why a number beyond a limit does not count when it is within that margin.
    pub why: String,
}

/// How another way to know the same stands to a limit that held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Beyond {
    No,
    /// Too little or too short to count, in seconds when it was short.
    Barely(Option<f64>),
    /// For so many seconds, when that can be said.
    Yes(Option<f64>),
}

impl Way {
    /// The lowest and the highest in the times that count.
    pub fn ends(&self, spans: &[Span]) -> Option<(f64, f64)> {
        let v = self.series.t.iter().zip(&self.series.v).filter(|(t, _)| spans.iter().any(|p| **t >= p.from && **t <= p.to)).map(|(_, v)| *v);
        let (a, b) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        a.is_finite().then_some((a, b))
    }

    /// Whether it goes beyond a limit. For a second at least: a bird or a bush under a sensor is no height.
    pub fn beyond(&self, l: &Limit, spans: &[Span]) -> Beyond {
        let Some((low, high)) = self.ends(spans) else { return Beyond::No };
        let margin = self.margin.unwrap_or(f64::INFINITY);
        let (most, least) = (l.most.unwrap_or(f64::INFINITY), l.least.unwrap_or(f64::NEG_INFINITY));
        // Its one value against the limit, as in `judge`. Only what saw all of the flight can say that it never got there.
        let one = |v: f64| {
            let past = (v - most).max(least - v);
            if past > margin { Beyond::Yes(None) } else if past > 0. { Beyond::Barely(None) } else { Beyond::No }
        };
        let (up, down) = (matches!(l.what, ALL | MAX) && high > most, matches!(l.what, ALL | MIN) && low < least);
        if up || down {
            let past = |v: f64| (if up { v - most } else { f64::NEG_INFINITY }).max(if down { least - v } else { f64::NEG_INFINITY });
            let longest = |over: f64| {
                let (usual, mut now, mut best, mut back) = (usual(&self.series.t), None::<(f64, f64)>, 0f64, false);
                for (t, v) in self.series.t.iter().zip(&self.series.v).filter(|(t, _)| spans.iter().any(|p| **t >= p.from && **t <= p.to)) {
                    if past(*v) > over {
                        (now, back) = (Some(now.filter(|n| t - n.1 <= usual).map_or((*t, *t), |n| (n.0, *t))), false);
                    } else if back {
                        now = None;
                    } else {
                        // One sample that is not beyond ends nothing.
                        back = true;
                    }
                    best = now.map_or(best, |n| best.max(n.1 - n.0));
                }
                best
            };
            let (clear, any) = (longest(margin), longest(0.));
            return if margin.is_finite() && clear >= 1. { Beyond::Yes(Some(clear)) } else { Beyond::Barely(Some(any).filter(|a| *a < 1.)) };
        }
        if !self.all {
            return Beyond::No;
        }
        match l.what {
            MAX => one(high),
            MIN => one(low),
            MEAN => measure(&Channel { series: self.series.clone(), ..Channel::default() }, spans, false).map_or(Beyond::No, |n| one(n.mean)),
            _ => Beyond::No,
        }
    }

    /// "up to 8.3 m", on the side that the limit asks about.
    pub fn says(&self, l: &Limit, spans: &[Span]) -> Option<String> {
        let ((low, high), say) = (self.ends(spans)?, |v| crate::day_out::beside(v, [l.least, l.most], &l.unit));
        Some(match (l.what, l.least, l.most) {
            (MIN, ..) | (ALL, Some(_), None) => format!("down to {}", say(low)),
            (ALL, Some(_), Some(_)) => format!("from {} to {}", say(low), say(high)),
            _ => format!("up to {}", say(high)),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct File {
    pub path: PathBuf,
    /// With its folder, when it lies in one under the folder of the day.
    pub name: String,
    pub sha256: String,
    /// Why it was not read. The rest is empty then.
    pub refused: Option<String>,
    pub software: String,
    /// Seconds in the log. For a table up to its last row, also when no column has a number there.
    pub length: f64,
    /// When a table begins: below 0 when its first rows have no number, since second 0 is that of the first number.
    pub first: f64,
    pub air: Vec<Span>,
    /// The flight modes, with their names as the log has them, for a limit held in one mode only.
    pub modes: Vec<Span>,
    /// Whether the log says at all when it was in the air.
    pub knows_air: bool,
    /// A table without a vehicle in it, such as one of a test bench: there is no flight to look for, so all of it counts.
    pub plain: bool,
    /// Why nobody can say how the flight began, and how it went on.
    pub open_begin: Option<String>,
    pub open_end: Option<String>,
    /// Whether the log has the last landing in it.
    pub landed: bool,
    /// The problems and warnings that Pilot finds without any limit, the most severe first: a failsafe, a log that ends high up,
    /// a motor at its limit. Notes that are only worth knowing are not in it.
    pub looks: Vec<Look>,
    pub notes: Vec<String>,
    pub channels: Vec<Channel>,
    /// The names of all its signals.
    pub signals: Vec<String>,
    /// What the log has that was not read: "type: why".
    pub skipped: Vec<String>,
    /// A sentence on the topics of a recording that cannot be decoded. Limits on the others stand. It is in the notes too.
    pub undecoded: Option<String>,
    /// Its last record may be cut, and which signals that could change.
    pub cut: Option<crate::log::Cut>,
    /// Which build of the software flew (PX4 ver_sw, the name of a commit). Two builds can carry one version. None when the log
    /// does not say, or when its software line already names the build.
    pub build: Option<String>,
    /// The hardware as the log names it. Empty when it does not.
    pub hardware: String,
    /// What the vehicle says it is (PX4 sys_uuid). It is compared, and never shown.
    pub aircraft: Option<String>,
    /// When the log began, in UTC seconds since 1970, from its GPS. None when it has no usable GPS time.
    pub utc: Option<f64>,
    /// The vehicle's settings as the log began, those that it keeps as whole numbers, and those changed while it ran.
    pub params: std::collections::BTreeMap<String, f64>,
    pub whole: std::collections::BTreeSet<String>,
    pub changed: Vec<crate::log::Setting>,
    /// Settings whose value cannot be determined, and what else may be missing or wrong in the settings of this log.
    pub params_unread: Vec<String>,
    pub params_doubts: Vec<String>,
    /// The log has the charge that is left in the battery, and it is never above 0: PX4 writes -1 when it does not know it.
    pub no_charge: bool,
}

/// What was measured on one channel, over the time that the limits are held over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Numbers {
    /// The value and its moment, in seconds of the log.
    pub lowest: (f64, f64),
    pub highest: (f64, f64),
    /// Over time, with a straight line between two samples.
    pub mean: f64,
    pub samples: usize,
    /// Samples that are no number.
    pub lost: usize,
    /// The longest time without a sample that is too long to be usual: its begin and how long.
    pub hole: Option<(f64, f64)>,
    /// The longest time between two samples.
    pub gap: f64,
}

/// One time beyond a limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing {
    pub from: f64,
    pub to: f64,
    pub worst: f64,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub limit: usize,
    /// The flight, and the channel in it. None when the limit fits none. Without a flight, `channel` is the place in
    /// [`Day::trends`]: that answer is about all flights together.
    pub file: Option<usize>,
    pub channel: Option<usize>,
    pub value: Option<f64>,
    /// When it had that value.
    pub at: Option<f64>,
    pub answer: Answer,
    pub crossings: Vec<Crossing>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Day {
    pub folder: String,
    /// The logbook of the vehicle, when `vehicle.toml` lies in this folder: what was done to it, or why it could not be read.
    pub book: Option<Result<crate::vehicle::Book, String>>,
    pub limits: Limits,
    pub whole: bool,
    pub files: Vec<File>,
    /// For every file and every channel of it.
    pub numbers: Vec<Vec<Option<Numbers>>>,
    pub verdicts: Vec<Verdict>,
    /// The numbers of the flights in their order of time, for the limits that ask for a trend.
    pub trends: Vec<crate::trends::Trend>,
    /// What a person said of the checks, from `review.txt` beside the logs, or why it cannot be used. It changes no answer.
    pub review: Option<Result<Vec<crate::marks::Mark>, String>>,
    /// The numbers of the lines in the limits that could not be read. Nothing was checked against those, and everything that
    /// says how the day came out has to say so.
    pub unread: Vec<usize>,
    /// Files that are no log of a flight.
    pub others: Vec<String>,
    /// Folders and links that were not looked into, with the reason.
    pub skipped: Vec<String>,
    /// For every file, what its limits leave out.
    hints: Vec<Vec<String>>,
}

/// What lies in the folder of a day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    /// Each log with the name that it is shown by.
    pub logs: Vec<(PathBuf, String)>,
    pub others: Vec<String>,
    pub skipped: Vec<String>,
}

/// Where the names of files have numbers, 2 comes before 10.
pub(crate) fn by_number(s: &str) -> String {
    let (mut out, mut digits) = (String::new(), String::new());
    for c in s.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out += &format!("{:0>20}", digits.trim_start_matches('0'));
            digits.clear();
        }
        out.push(c);
    }
    out
}

/// Whether a file is taken for a flight log, by its ending.
pub fn is_log(file: &Path) -> bool {
    file.extension().is_some_and(|e| ["ulg", "bin", "mcap", "bag", "db3", "pf2", "csv", "log", "tlog"].contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Looks for logs in a folder and in those under it.
pub fn list(folder: &Path) -> Result<Listing, String> {
    std::fs::read_dir(folder).map_err(|e| format!("Could not open {}: {e}", folder.display()))?;
    let mut l = Listing::default();
    let short = |p: &Path| quarter_report::place::within(p, folder);
    let (files, skipped) = crate::vehicle::walk(folder);
    l.skipped = skipped.iter().map(|(p, why)| format!("{}: {why}", short(p))).collect();
    l.skipped.sort();
    for p in files {
        let name = short(&p);
        let file = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if name == LIMITS || name == crate::signoff::FILE || name == crate::kept::FILE || name == crate::marks::FILE || file == "vehicle.toml" || crate::notes::log_of(&p).is_some() {
            // Read where it belongs, and not a file that was left out.
        } else if file == LIMITS {
            l.others.push(format!("{name} (not used: only the limits.txt in the main folder is read)"));
        } else if is_log(&p) {
            l.logs.push((p, name));
        } else {
            l.others.push(name);
        }
    }
    if l.logs.is_empty() {
        let more = if l.skipped.is_empty() { String::new() } else { format!(". Not searched: {}", l.skipped.join("; ")) };
        return Err(format!("No flight logs found in {}. Pilot reads .ulg, .bin, .csv, .pf2, .mcap, .bag and .db3{more}", folder.display()));
    }
    l.logs.sort_by_cached_key(|(_, n)| by_number(n));
    l.others.sort();
    Ok(l)
}

/// The step in which the values are written, when they are: 0.01 for hundredths. 0 for numbers as fine as they can be.
fn step(v: &[f64]) -> f64 {
    let mut few: Vec<f64> = vec![];
    for x in v.iter().filter(|x| x.is_finite()) {
        if !few.contains(x) {
            few.push(*x);
            if few.len() > 2 { break }
        }
    }
    // One or two values are a state, or a sensor that stands still.
    if few.len() < 3 {
        return 0.;
    }
    let (low, high) = v.iter().filter(|x| x.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(*x), a.1.max(*x)));
    // Micrometres are small in metres: 0.000003 is no 0 that was rounded to whole metres. Three values lie two steps apart at least.
    let small = low.abs().max(high.abs()) < 0.01;
    let finer = [1e-4, 1e-5, 1e-6, 1e-7, 1e-8, 1e-9].into_iter().filter(|_| small);
    [1., 0.1, 0.01, 0.001].into_iter().chain(finer).filter(|k| high - low > 1.5 * k).find(|k| v.iter().filter(|x| x.is_finite()).all(|x| {
        let n = x / k;
        (n - n.round()).abs() < 1e-3 + n.abs() * 1.2e-7 && n.abs() < 1e6
    })).unwrap_or(0.)
}

/// How far a value may be off: half a step, or what a number of 32 bits cannot tell.
fn doubt(v: &[f64]) -> f64 {
    let most = v.iter().filter(|x| x.is_finite()).fold(0f64, |a, x| a.max(x.abs()));
    (step(v) / 2.).max(most * 1.2e-7)
}

/// The unit of a signal: what the log says, or what its name ends with. Never a guess from the numbers.
fn unit_of(log: &FlightLog, name: &str) -> Option<(f64, &'static str)> {
    if let Some(u) = log.units.get(name) {
        return unit(u);
    }
    unit_in(name)
}

/// The columns of a table in this unit, for a person whose limit names a channel that the table does not have.
fn columns_in(log: &FlightLog, want: &str) -> String {
    let all: Vec<&str> = log.signals.keys().map(String::as_str).filter(|n| !want.is_empty() && unit_of(log, n).is_some_and(|u| u.1 == want)).collect();
    if all.is_empty() {
        return String::new();
    }
    let more = if all.len() > 4 { format!(", and {} more", all.len() - 4) } else { String::new() };
    format!(" Columns in {want}: {}{more}. Pilot does not know what they measure, so name one in a limit only if you know that it is the right one.", all.into_iter().take(4).collect::<Vec<_>>().join("; "))
}

/// Whether a column of a table is named like one of a flight: "airspeed_mps", "lat", "Heading (deg)". Such a table has time on the
/// ground in it, so it is not judged from its first row to its last unless somebody asks for that.
fn of_a_flight(name: &str) -> bool {
    const WORDS: [&str; 20] = ["alt", "altitude", "height", "agl", "airspeed", "groundspeed", "climb", "lat", "latitude", "lon", "lng", "longitude", "roll", "pitch", "yaw", "heading", "gps", "satellites", "sats", "hdop"];
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w))
}

/// The unit that a name says by itself: "acc (g)", "speed_mps", "alt_m".
pub(crate) fn unit_in(name: &str) -> Option<(f64, &'static str)> {
    if let Some((_, u)) = name.rsplit_once(", ") {
        return unit(u);
    }
    for (a, b) in [('(', ')'), ('[', ']')] {
        if let Some(u) = name.strip_suffix(b).and_then(|n| n.rsplit_once(a)).and_then(|(_, u)| unit(u)) {
            return Some(u);
        }
    }
    let bare = name.rsplit_once('[').filter(|_| name.ends_with(']')).map_or(name, |(n, _)| n);
    let field = bare.rsplit('.').next().unwrap_or(bare).to_lowercase();
    const ENDS: [(&str, &str); 14] = [("_m_s2", "m/s²"), ("_m_s", "m/s"), ("_mps", "m/s"), ("_rad_s", "rad/s"), ("_deg_s", "°/s"), ("_deg", "°"), ("_rad", "rad"), ("_m", "m"), ("_ft", "ft"), ("_pa", "Pa"), ("_hz", "Hz"), ("_rpm", "rpm"), ("_degc", "°C"), ("_celsius", "°C")];
    if let Some((_, u)) = ENDS.iter().find(|(e, _)| field.ends_with(e)) {
        return unit(u);
    }
    // One letter says it only where the rest of the name does too.
    match () {
        () if field.ends_with("_v") && field.contains("volt") => unit("V"),
        () if field.ends_with("_a") && field.contains("curr") => unit("A"),
        () => None,
    }
}

/// The curves of several sensors as one: at each moment that one of them has a sample, what `f` makes of them all.
fn together(all: &[&Series], fresh: bool, f: fn(f64, f64) -> f64) -> Series {
    if let [one] = all {
        return (*one).clone();
    }
    let mut at = vec![0; all.len()];
    let mut out = Series::default();
    loop {
        let t = all.iter().zip(&at).filter_map(|(s, i)| s.t.get(*i)).copied().fold(f64::INFINITY, f64::min);
        if !t.is_finite() {
            return out;
        }
        let mut v = None;
        for (s, i) in all.iter().zip(at.iter_mut()) {
            let new = s.t.get(*i) == Some(&t);
            *i += usize::from(new);
            // Between its samples a sensor keeps the last one, unless only new ones count.
            if let Some(x) = i.checked_sub(1).and_then(|k| s.v.get(k)).filter(|x| (new || !fresh) && !x.is_nan()) {
                v = Some(v.map_or(*x, |v| f(v, *x)));
            }
        }
        out.t.push(t);
        out.v.push(v.unwrap_or(f64::NAN));
    }
}

/// A name in the log: "VIBE.VibeX" is also there as "VIBE_1.VibeX" for a second sensor.
fn sensors<'a>(log: &'a FlightLog, topic: &str, fields: &[&str]) -> Vec<(&'a str, &'a Series)> {
    log.signals.iter().filter(|(n, s)| !s.v.is_empty() && n.split_once('.').is_some_and(|(t, f)| {
        fields.contains(&f) && t.strip_prefix(topic).is_some_and(|r| r.is_empty() || r.strip_prefix('_').is_some_and(|n| n.parse::<u32>().is_ok()))
    })).map(|(n, s)| (n.as_str(), s)).collect()
}

/// The topics of the nth battery or GPS, from 0. Older ArduPilot logs call the second one BAT2.
fn topics(kinds: &[&str], k: usize) -> Vec<String> {
    kinds.iter().flat_map(|t| if k == 0 { vec![t.to_string()] } else if t.contains('_') { vec![format!("{t}_{k}")] } else { vec![format!("{t}_{k}"), format!("{t}{}", k + 1)] }).collect()
}

const PACKS: [&str; 3] = ["battery_status", "BAT", "CURR"];

fn pack_signal(log: &FlightLog, k: usize) -> Option<String> {
    let own = crate::cells::recorded(log, k).map(|t| format!("{t}.voltage"));
    own.into_iter().chain(topics(&PACKS, k).iter().flat_map(|t| ["voltage_v", "voltage_filtered_v", "Volt"].map(|f| format!("{t}.{f}")))).find(|n| log.signals.get(n).is_some_and(|s| !s.v.is_empty()))
}

/// The topic of a battery that was never connected, by its own word.
fn unplugged(log: &FlightLog, k: usize) -> Option<String> {
    let t = format!("battery_status{}", if k == 0 { String::new() } else { format!("_{k}") });
    log.signals.get(&format!("{t}.connected")).filter(|s| s.v.iter().all(|v| *v == 0.)).map(|_| t)
}

/// Which of several there are of a channel, from 0. Two batteries are two channels, and so are the GPS of an ArduPilot
/// log. PX4 says itself which GPS it flew with.
fn several(log: &FlightLog, name: &str) -> Vec<usize> {
    let found: Vec<usize> = match name {
        "Battery voltage" | "Cell voltage" | "Battery current" => (0..10).filter(|k| pack_signal(log, *k).is_some() && unplugged(log, *k).is_none()).collect(),
        "Satellites" | "GPS horizontal accuracy" if !log.signals.contains_key("vehicle_gps_position.satellites_used") => {
            (0..10).filter(|k| topics(&["sensor_gps", "GPS", "GPA"], *k).iter().any(|t| ["satellites_used", "eph", "NSats", "HAcc"].iter().any(|f| log.signals.contains_key(&format!("{t}.{f}"))))).collect()
        }
        _ => vec![0],
    };
    if found.is_empty() { vec![0] } else { found }
}

/// One of the channels with a plain name, the nth of its kind: where it is from and its curve in its own unit, or why
/// there is none. What else is known of it goes into `c`.
fn plain(f: &Flight, name: &str, nth: usize, want: &str, c: &mut Channel) -> Result<(String, Series), String> {
    let log = &f.log;
    let first = |names: &[&str]| names.iter().find_map(|n| log.signals.get_key_value(*n)).filter(|(_, s)| !s.v.is_empty()).map(|(n, s)| (n.clone(), s));
    let map = |s: &Series, g: &dyn Fn(f64) -> f64| Series { t: s.t.clone(), v: s.v.iter().map(|v| g(*v)).collect() };
    // A log that names another unit than the one that its maker documents is believed.
    let sized = |n: &str| match log.units.get(n) {
        None => Ok(1.),
        Some(u) if u.is_empty() => Err("The log gives no unit for this signal. Write it in the name of its column, such as \"Altitude (m)\".".into()),
        Some(u) => unit(u).filter(|u| u.1 == want).map(|u| u.0).ok_or_else(|| format!("The log gives {n} in \"{u}\", not in {want}.")),
    };
    let one = |names: &[&str], none: &str| -> Result<(String, Series), String> {
        let (n, s) = first(names).ok_or_else(|| none.to_string())?;
        let k = sized(&n)?;
        Ok((n, map(s, &|v| v * k)))
    };
    match name {
        "Roll" => one(&["vehicle_attitude.roll, °", "ATT.Roll", "roll_deg"], "The log has no roll."),
        "Pitch" => one(&["vehicle_attitude.pitch, °", "ATT.Pitch", "pitch_deg"], "The log has no pitch."),
        "Altitude" => {
            if !f.seen().0 {
                return Err("The log starts in flight, so the takeoff altitude is unknown.".into());
            }
            let n = match first(&[crate::altimeter::HEIGHT]) { Some((n, _)) => n, None => f.height().map(|h| h.0.to_string()).ok_or("The log has no altitude.")? };
            height(f, &n, sized(&n)?, c)
        }
        "Ground speed" => match (first(&["vehicle_local_position.vx"]), first(&["vehicle_local_position.vy"])) {
            (Some((a, x)), Some((b, y))) if x.t == y.t => Ok((format!("{a} and {b}"), Series { t: x.t.clone(), v: x.v.iter().zip(&y.v).map(|(a, b)| a.hypot(*b)).collect() })),
            _ => one(&["GPS_used.Spd", "GPS.Spd"], "The log has no speed over the ground."),
        },
        // Both autopilots count down as positive.
        // A receiver that does not measure it writes 0 there, and says so in another message.
        "Climb rate" if first(&["vehicle_local_position.vz"]).is_none() && { let v = sensors(log, "GPA", &["VV"]); !v.is_empty() && v.iter().all(|(_, s)| s.v.iter().all(|v| *v == 0.)) } => Err("GPA.VV is 0: this GPS does not report vertical speed.".into()),
        "Climb rate" => one(&["vehicle_local_position.vz", "GPS_used.VZ", "GPS.VZ"], "The log has no climb rate.").map(|(n, s)| (format!("{n}, up is positive"), map(&s, &|v| -v))),
        "Battery voltage" | "Cell voltage" => {
            if let Some(t) = unplugged(log, nth) {
                return Err(format!("{t} is logged as not connected."));
            }
            let n = pack_signal(log, nth).ok_or("The log has no voltage of a battery.")?;
            let (s, k) = (&log.signals[&n], sized(&n)?);
            let top = s.v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max) * k;
            if !(top > 2.) {
                return Err(format!("{n} never exceeds 2 V, as if no battery were connected."));
            }
            if top > 1000. {
                return Err(format!("{n} exceeds 1000, so it is not in volts, and the log gives no unit."));
            }
            let count = log.signals.get(&format!("{}.cell_count", n.split('.').next().unwrap_or(""))).and_then(|s| s.v.last().copied()).filter(|c| *c >= 1.);
            let set = |p: String| log.params.get(&p).copied().filter(|v| *v >= 1.);
            let cells = count.or_else(|| crate::cells::listed(log, nth)).or_else(|| set(format!("BAT{}_N_CELLS", nth + 1))).or_else(|| if nth == 0 { set("BAT_N_CELLS".into()) } else { None });
            // High voltage lithium polymer is full at 4.35 V.
            if let Some(cells) = cells.filter(|c| top / c > 5.) {
                return Err(format!("{top:.1} V is not possible for {cells:.0} cells. The sensor is missing, or its scaling is wrong."));
            }
            if name == "Battery voltage" {
                return Ok((n.clone(), map(s, &|v| v * k)));
            }
            // The weakest cell decides, not the mean of the pack.
            if let Some(own) = crate::cells::read(f, nth) {
                let most = own.high.v.iter().copied().filter(|v| v.is_finite()).fold(0., f64::max);
                if most > 5. {
                    return Err(format!("{} reach {most:.1} V, which is not possible for one cell.", own.from()));
                }
                let seen = own.names.len();
                // Without a count: when the pack has more than half a cell over the sum, a cell is missing. A part of the pack, such
                // as a tenth, would hide one cell of twelve.
                let missing = own.sum * (1. + 0.5 / seen as f64) < top;
                c.unseen = match cells {
                    Some(n) if (seen as f64) < n => format!("The log has the voltage of only {seen} of the {n:.0} cells"),
                    None if missing => format!("The {seen} cells in the log add up to {:.1} V and the pack has {top:.1} V, so the log does not have every cell", own.sum),
                    _ => String::new(),
                };
                (c.clocks, c.empty, c.words) = (own.clocks.clone(), own.empty.clone(), own.words());
                let made = (own.from(), own.low.clone());
                c.cells = Some(own);
                return Ok(made);
            }
            let cells = cells.ok_or("The log does not give the number of battery cells.")?;
            c.unseen = "The log has only the pack".into();
            Ok((format!("{n} divided by {cells:.0} cells"), map(s, &|v| v * k / cells)))
        }
        "Battery current" => {
            if let Some(t) = unplugged(log, nth) {
                return Err(format!("{t} is logged as not connected."));
            }
            let names: Vec<String> = topics(&PACKS, nth).iter().flat_map(|t| ["current_a", "Curr"].map(|f| format!("{t}.{f}"))).collect();
            let (n, s) = one(&names.iter().map(String::as_str).collect::<Vec<_>>(), "The log has no current.")?;
            if s.v.iter().all(|v| !(*v > 0.)) {
                return Err(format!("{n} never exceeds 0, as if no current sensor were connected."));
            }
            if s.v.iter().any(|v| *v > 1000.) {
                return Err(format!("{n} exceeds 1000, so it is not in amperes. Its unit is unknown."));
            }
            Ok((n, s))
        }
        "Vibration" | "Clipping" => {
            let found = if name == "Vibration" {
                [sensors(log, "vehicle_imu_status", &["accel_vibration_metric"]), sensors(log, "VIBE", &["VibeX", "VibeY", "VibeZ"])].concat()
            } else {
                [sensors(log, "vehicle_imu_status", &["accel_clipping[0]", "accel_clipping[1]", "accel_clipping[2]"]), sensors(log, "VIBE", &["Clip", "Clip0", "Clip1", "Clip2"])].concat()
            };
            if found.is_empty() {
                return Err(if name == "Vibration" { "The log has no vibration in m/s²." } else { "The log has no clipping count." }.into());
            }
            if let Some(why) = found.iter().find(|f| name == "Vibration" && f.0.starts_with("vehicle_imu_status")).and_then(|_| no_acceleration(log)) {
                // A sensor that stood still is one in any unit: a limit on the raw signal asks for it here.
                c.from = found.iter().map(|f| f.0).collect::<Vec<_>>().join(", ");
                found.iter().for_each(|f| c.still.extend(still(f.1)));
                return Err(why);
            }
            for (n, s) in &found {
                let with = |there: bool| s.t.iter().zip(&s.v).filter(move |(_, v)| v.is_finite() == there).map(|(t, _)| *t).collect::<Vec<f64>>();
                let clock = with(true);
                if !c.clocks.contains(&clock) {
                    c.clocks.push(clock);
                }
                c.empty.extend(with(false));
                if name == "Vibration" {
                    sized(n)?;
                    c.still.extend(still(s));
                }
            }
            let from = format!("{} {}", found.iter().map(|f| f.0).collect::<Vec<_>>().join(", "), if name == "Vibration" { "(highest of all sensors and axes)" } else { "(total since takeoff)" });
            if name == "Vibration" {
                return Ok((from, together(&found.iter().map(|f| f.1).collect::<Vec<_>>(), false, f64::max)));
            }
            // Each counts on from when it was switched on, and from 0 again when it starts anew.
            let new: Vec<Series> = found.iter().map(|(_, s)| Series { t: s.t.clone(), v: std::iter::once(0.).chain(s.v.windows(2).map(|w| if w[1] < w[0] { w[1] } else { w[1] - w[0] })).collect() }).collect();
            let mut all = together(&new.iter().collect::<Vec<_>>(), true, |a, b| a + b);
            let mut sum = 0.;
            all.v.iter_mut().for_each(|v| { sum += *v; *v = sum });
            c.counts = true;
            Ok((from, all))
        }
        "Satellites" | "GPS horizontal accuracy" => {
            let names: Vec<String> = if nth == 0 && name == "Satellites" { vec!["vehicle_gps_position.satellites_used".into()] } else if nth == 0 { vec!["vehicle_gps_position.eph".into()] } else { vec![] };
            let more = topics(&["sensor_gps", "GPS", "GPA"], nth).into_iter().flat_map(|t| if name == "Satellites" { vec![format!("{t}.satellites_used"), format!("{t}.NSats")] } else { vec![format!("{t}.eph"), format!("{t}.HAcc")] });
            let names: Vec<String> = names.into_iter().chain(more).collect();
            let (n, s) = one(&names.iter().map(String::as_str).collect::<Vec<_>>(), if name == "Satellites" { "The log has no GPS." } else { "The log has no GPS horizontal accuracy." })?;
            if name == "GPS horizontal accuracy" && !s.v.iter().any(|v| *v > 0.) {
                return Err(format!("{n} never exceeds 0, so the receiver does not report its accuracy."));
            }
            Ok((n, s))
        }
        _ => Err("Pilot does not know this channel.".into()),
    }
}

/// Height above the place of takeoff, for each flight in the log its own. Beside it, what it would be without the resets
/// that the autopilot made to it, and what the distance sensor and the GPS say.
fn height(f: &Flight, n: &str, k: f64, c: &mut Channel) -> Result<(String, Series), String> {
    let s = &f.log.signals[n];
    let say = |v: f64| crate::day_out::short(v, "m");
    // A log that does not say when it flew counts from its first height, as one flight.
    let first = s.t.iter().zip(&s.v).find(|(_, v)| v.is_finite()).map(|(t, v)| (*t, *v)).ok_or("The log has no altitude.")?;
    let flown: &[Span] = if f.unclear { &[] } else { &f.air };
    // In a table without a flight the first row is the ground, and one bad number there would lower all of it.
    let second = s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite()).nth(1);
    if (f.unclear || f.log.stack.is_empty()) && flown.is_empty() && second.is_some_and(|(t, v)| (first.1 - v) * k > (20. * (t - first.0)).max(3.)) {
        return Err("The altitude falls by over 20 m/s from its first row to the next, so the first row may be wrong and the ground is unknown.".into());
    }
    let air = if flown.is_empty() { vec![Span { from: first.0, to: f.end(), name: String::new() }] } else { flown.to_vec() };
    // From when a ground counts, the ground, and whether it is sure to be one: between two flights it was switched off. A
    // landing detector that was wrong in the air looks like a landing too.
    let mut flights: Vec<(f64, f64, bool)> = vec![];
    if flown.is_empty() {
        flights.push((first.0, first.1, true));
    }
    for (i, a) in flown.iter().enumerate() {
        let g = f.ground_before(n, a.from).ok_or_else(|| format!("The log has no sure altitude just before the takeoff at {:.1} s, so the takeoff altitude is unknown.", a.from))?;
        flights.push((a.from - 1., g, i == 0 || f.off_between(flown[i - 1].to, a.from)));
    }
    let over = |of: &[(f64, f64)], t: f64| of.iter().rev().find(|g| t >= g.0).unwrap_or(&of[0]).1;
    let own: Vec<(f64, f64)> = flights.iter().map(|g| (g.0, g.1)).collect();
    let sure: Vec<(f64, f64)> = flights.iter().filter(|g| g.2).map(|g| (g.0, g.1)).collect();
    let above = |of: &[(f64, f64)]| Series { t: s.t.clone(), v: s.t.iter().zip(&s.v).map(|(t, v)| (v - over(of, *t)) * k).collect() };
    let main = above(&sure);
    for (i, g) in flights.iter().enumerate().skip(1).filter(|(_, g)| ((g.1 - flights[0].1) * k).abs() > 2.) {
        let d = (g.1 - flights[0].1) * k;
        c.notes.push(format!("The flight that starts at {:.1} s took off {} {} than the first one. {}", flown[i].from, say(d.abs()), if d < 0. { "lower" } else { "higher" }, if g.2 { "Its altitude is measured from its own takeoff." } else { "The log does not show that the vehicle was disarmed before it, so the landing in between is not confirmed. Its altitude is measured from the last confirmed takeoff." }));
    }
    if sure.len() < own.len() {
        c.others.push(Reading { says: "Measured from the takeoff of each flight, the altitude is".into(), series: above(&own), beside: None });
    }

    // PX4 counts how often it set its height anew, and says by how much. Down is positive there.
    let last = air[air.len() - 1].to;
    let z = |field: &str| f.log.signals.get(&format!("vehicle_local_position.{field}")).filter(|x| n.starts_with("vehicle_local_position.") && x.t == s.t);
    if let (Some(count), Some(delta)) = (z("z_reset_counter"), z("delta_z")) {
        let (mut at, mut resets) = (vec![0.; s.t.len()], vec![]);
        let mut sum = 0.;
        for i in 1..s.t.len() {
            // Each ground is measured anew, so what came before it is in it already.
            if sure.iter().any(|g| s.t[i - 1] <= g.0 && s.t[i] > g.0) {
                sum = 0.;
            }
            let steps = (count.v[i] - count.v[i - 1]).rem_euclid(256.);
            if steps > 0. && s.t[i] > sure[0].0 && s.t[i] <= last {
                if steps > 1. || !delta.v[i].is_finite() {
                    return Err(format!("The autopilot reset its altitude more than once between two samples at {:.1} s, so the size of the reset is unknown.", s.t[i]));
                }
                sum += delta.v[i];
                if delta.v[i].abs() >= 0.1 {
                    resets.push(format!("{} at {:.1} s", say(delta.v[i].abs()), s.t[i]));
                }
            }
            at[i] = sum;
        }
        if at.iter().any(|v| *v != 0.) {
            let without = Series { t: s.t.clone(), v: main.v.iter().zip(&at).map(|(v, d)| v + d * k).collect() };
            let far = !resets.is_empty();
            if far {
                c.notes.push(format!("The autopilot reset its altitude estimate by {} in flight. The vehicle itself did not move. With the resets removed, the max is {} instead of {}.", resets.join(", "), say(top(&without, &air)), say(top(&main, &air))));
            }
            let highest = top(&without, &air);
            c.others.push(Reading { says: format!("The autopilot reset its altitude in flight{}. With the resets removed it is", if far { format!(", by {}", resets.join(", ")) } else { String::new() }), series: without, beside: far.then_some(highest) });
        }
    }

    // Other ways to know the same: the distance sensor, the GPS, and the barometer.
    let l = &f.log.signals;
    let scaled = |n: &str, k: f64| l.get(n).map(|s| Series { t: s.t.clone(), v: s.v.iter().map(|v| v * k).collect() });
    // Millimetres before PX4 1.15.
    let gps = scaled("vehicle_gps_position.altitude_msl_m", 1.).or_else(|| scaled("vehicle_gps_position.alt", 1e-3)).or_else(|| scaled("GPS_used.Alt", 1.)).or_else(|| scaled("GPS.Alt", 1.));
    // 0 is no perfect GPS, but one that does not say.
    let error = ["vehicle_gps_position.epv", "GPA.VAcc"].iter().find_map(|n| l.get(*n)).and_then(|s| median(s.v.iter().copied().filter(|v| v.is_finite() && *v > 0.).collect()));
    let baro = scaled("vehicle_air_data.baro_alt_meter", 1.).or_else(|| scaled("BARO.Alt", 1.)).filter(|_| n != "BARO.Alt");
    for (name, other) in [("distance sensor", looks_down(&f.log)), ("GPS", gps), ("barometer", baro)] {
        let Some(mut other) = other else { continue };
        let good: Vec<bool> = other.v.iter().map(|v| v.is_finite()).collect();
        let mut keep = good.iter();
        other.t.retain(|_| *keep.next().unwrap_or(&false));
        other.v.retain(|v| v.is_finite());
        if other.t.is_empty() {
            continue;
        }
        let (usual, sensor) = (usual(&other.t), name == "distance sensor");
        let (mut own, mut doubt) = (Series::default(), 0f64);
        for (i, g) in sure.iter().enumerate() {
            let from = other.t.partition_point(|t| *t <= g.0);
            // What it says on the ground is its zero. A distance sensor may see nothing there, because it is too close. It
            // measures from near the ground all the same, when its first reading is small and comes soon.
            let zero = match from.checked_sub(1).filter(|i| g.0 - other.t[*i] <= usual) {
                Some(i) => Some(other.v[i]),
                None if from == 0 && other.t[0] <= g.0 + 1. => Some(other.v[0]),
                None => other.t.get(from).filter(|t| sensor && **t <= g.0 + 6. && other.v[from] < 1.).map(|_| { doubt = doubt.max(other.v[from]); 0. }),
            };
            let till = sure.get(i + 1).map_or(f64::INFINITY, |g| g.0);
            let Some(zero) = zero else {
                if sensor {
                    c.notes.push(format!("The distance sensor had no valid reading on the ground, so the altitude was not compared with it{}.", if sure.len() > 1 { format!(" after {:.1} s", g.0 + 1.) } else { String::new() }));
                }
                continue;
            };
            for j in other.t.partition_point(|t| *t < g.0)..other.t.len() {
                if other.t[j] < till && own.t.last().is_none_or(|t| other.t[j] > *t) {
                    own.t.push(other.t[j]);
                    own.v.push(other.v[j] - zero);
                }
            }
        }
        // Far apart for a second or more is worth a note, whatever the limits are. A barometer drifts too much for that.
        let least = match name { "GPS" => f64::max(5., 3. * error.unwrap_or(0.)), _ => 1. + doubt };
        let (mut now, mut worst): (Option<(f64, f64)>, Option<(f64, f64, f64)>) = (None, None);
        for (t, v) in own.t.iter().zip(&own.v).filter(|(t, _)| name != "barometer" && air.iter().any(|a| **t >= a.from && **t <= a.to)) {
            let Some(h) = main.at(*t) else { continue };
            now = if (v - h).abs() > least.max(0.1 * h.abs()) { Some((now.map_or(*t, |n| n.0), *t)) } else { None };
            if now.is_some_and(|n| n.1 - n.0 >= 1.) && worst.is_none_or(|w| (v - h).abs() > (w.1 - w.2).abs()) {
                worst = Some((*t, *v, h));
            }
        }
        if let Some((t, v, h)) = worst {
            c.notes.push(format!("The {name} reads up to {}, the autopilot up to {}. The largest difference is at {t:.1} s: {} and {}. {}", say(top(&own, &air)), say(top(&main, &air)), say(v), say(h), if sensor { "The sensor measures the distance to whatever is below the vehicle." } else { "The log does not show which is right." }));
        }
        let (margin, why) = match (name, error) {
            ("barometer", _) => (None, "shown only, because it drifts with the weather".to_string()),
            ("GPS", Some(e)) if e >= 0.5 => (Some(e), format!("within the GPS vertical accuracy of {}", say(e))),
            ("GPS", Some(_)) => (Some(0.5), "less than 0.5 m outside the limit".into()),
            ("GPS", None) => (Some(5.), "less than 5 m outside the limit, and the receiver does not report its accuracy".into()),
            _ => (Some(doubt), format!("within the {} that the sensor could not measure on the ground", say(doubt))),
        };
        if !own.t.is_empty() {
            c.ways.push(Way { name, series: own, margin, all: !sensor, why });
        }
    }
    Ok((format!("{n}, above {}", if flown.is_empty() { "the start of the log" } else { "takeoff" }), main))
}

/// The good readings of the distance sensor that looks down. ArduPilot can have several, and some look ahead.
fn looks_down(log: &FlightLog) -> Option<Series> {
    let l = &log.signals;
    let only = |n: String, good: String, is: f64| {
        let (s, g) = (l.get(&n)?, l.get(&good)?);
        let (t, v): (Vec<f64>, Vec<f64>) = s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && g.t.partition_point(|x| x <= t).checked_sub(1).is_some_and(|i| g.v[i] == is)).map(|(t, v)| (*t, *v)).unzip();
        (!t.is_empty()).then_some(Series { t, v })
    };
    only("vehicle_local_position.dist_bottom".into(), "vehicle_local_position.dist_bottom_valid".into(), 1.).or_else(|| (0..10).find_map(|k| {
        let topic = if k == 0 { "RFND".to_string() } else { format!("RFND_{k}") };
        // 25 is down. Older logs have it in the settings only.
        let down = match l.get(&format!("{topic}.Orient")) {
            Some(s) => s.v.iter().all(|v| *v == 25.),
            None => [format!("RNGFND{}_ORIENT", k + 1), "RNGFND_ORIENT".into()].iter().find_map(|p| log.params.get(p)).is_none_or(|v| *v == 25.),
        };
        only(format!("{topic}.Dist"), format!("{topic}.Stat"), 4.).filter(|_| down)
    }))
}

/// Samples that the vehicle itself does not trust.
struct Mark {
    words: &'static str,
    /// All times of the signal, and those of the samples that are no numbers now.
    clock: Vec<f64>,
    empty: Vec<f64>,
    /// Samples that the vehicle trusted and that are no number all the same.
    nan: Vec<f64>,
}

/// Takes the numbers out that the vehicle marks as not valid: a speed without a fix is often a quiet 0. What came before
/// the first good one, on the ground, is no loss. Of several GPS it keeps the one that was in use as a signal of its own.
fn distrust(f: &mut Flight) -> std::collections::BTreeMap<String, Mark> {
    let used: Vec<String> = f.log.signals.keys().filter_map(|n| n.strip_suffix(".U")).filter(|t| *t == "GPS" || t.strip_prefix("GPS_").is_some_and(|k| k.parse::<u32>().is_ok())).map(String::from).collect();
    if used.len() > 1 {
        for field in ["Spd", "VZ", "Alt", "Status"] {
            let mut all: Vec<(f64, f64)> = used.iter().filter_map(|t| Some((f.log.signals.get(&format!("{t}.{field}"))?, f.log.signals.get(&format!("{t}.U"))?))).flat_map(|(s, u)| s.t.iter().zip(&s.v).zip(&u.v).filter(|(_, u)| **u == 1.).map(|((t, v), _)| (*t, *v))).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            all.dedup_by(|a, b| a.0 == b.0);
            let (t, v) = all.into_iter().unzip();
            if let Some(u) = f.log.units.get(&format!("GPS.{field}")).cloned() {
                f.log.units.insert(format!("GPS_used.{field}"), u);
            }
            f.log.signals.insert(format!("GPS_used.{field}"), Series { t, v });
        }
    }
    const PLACE: &str = "vehicle_local_position";
    const FIX: &str = "The GPS had no fix";
    let mut rules: Vec<(String, String, fn(f64) -> bool, &'static str)> = vec![];
    for (names, flag, words) in [(&["vx", "vy"][..], "v_xy_valid", "The autopilot marks its ground speed as not valid"), (&["vz"], "v_z_valid", "The autopilot marks its climb rate as not valid"), (&["z", "height, m"], "z_valid", "The autopilot marks its altitude as not valid"), (&["ref_alt"], "z_global", "The autopilot marks its reference altitude as not valid")] {
        rules.extend(names.iter().map(|n| (format!("{PLACE}.{n}"), format!("{PLACE}.{flag}"), (|v| v != 0.) as fn(f64) -> bool, words)));
    }
    for n in ["alt", "altitude_msl_m"] {
        rules.push((format!("vehicle_gps_position.{n}"), "vehicle_gps_position.fix_type".into(), |v| v >= 3., FIX));
    }
    for t in f.log.signals.keys().filter_map(|n| n.strip_suffix(".Status")).filter(|t| t.starts_with("GPS")) {
        // 2 is a fix without a height.
        rules.push((format!("{t}.Spd"), format!("{t}.Status"), |v| v >= 2., FIX));
        rules.extend(["VZ", "Alt"].map(|n| (format!("{t}.{n}"), format!("{t}.Status"), (|v| v >= 3.) as fn(f64) -> bool, FIX)));
    }
    for n in f.log.signals.keys().filter(|n| n.starts_with("GPA") && n.ends_with(".HAcc") || n.ends_with("gps_position.eph") || n.starts_with("sensor_gps") && n.ends_with(".eph")) {
        rules.push((n.clone(), n.clone(), |v| v > 0. || v.is_nan(), "The receiver did not report its accuracy"));
    }
    let mut out = std::collections::BTreeMap::new();
    for (name, flag, good, words) in rules {
        let (Some(s), Some(g)) = (f.log.signals.get(&name), f.log.signals.get(&flag)) else { continue };
        let ok: Vec<bool> = s.t.iter().map(|t| g.t.partition_point(|x| x <= t).checked_sub(1).is_none_or(|i| good(g.v[i]))).collect();
        let first = ok.iter().position(|o| *o);
        // An error that is never known is refused as a whole, with words of its own.
        if ok.iter().all(|o| *o) || first.is_none() && name == flag {
            continue;
        }
        let flying = |t: f64| f.air.iter().any(|a| t >= a.from && t <= a.to);
        let empty = s.t.iter().enumerate().filter(|(i, t)| !ok[*i] && (first.is_none_or(|k| *i > k) || flying(**t))).map(|(_, t)| *t).collect();
        let nan = s.t.iter().zip(&s.v).zip(&ok).filter(|((_, v), ok)| **ok && v.is_nan()).map(|((t, _), _)| *t).collect();
        out.insert(name.clone(), Mark { words, clock: s.t.clone(), empty, nan });
        if let Some(s) = f.log.signals.get_mut(&name) {
            s.v.iter_mut().zip(&ok).filter(|(_, ok)| !**ok).for_each(|(v, _)| *v = f64::NAN);
        }
    }
    out
}

/// What is known of the signals that a channel is made of.
fn trust(c: &mut Channel, marks: &std::collections::BTreeMap<String, Mark>) {
    if let Some(m) = sources(&c.from).iter().chain([&c.name]).find_map(|n| marks.get(n)) {
        (c.words, c.empty, c.missing) = (m.words.into(), m.empty.clone(), m.nan.clone());
        c.clocks = vec![m.clock.clone()];
    }
}

/// When the GPS that the autopilot used had no fix, or no satellites, for a second or more in the air, after it had a good one:
/// from the first such time to the last. A vehicle that never had a GPS lost none.
fn gps_lost(f: &Flight) -> Option<(f64, f64)> {
    let of = |n: &str| f.log.signals.get(&format!("vehicle_gps_position.{n}"));
    let (fix, sats) = (of("fix_type"), of("satellites_used"));
    let clock = &fix.or(sats)?.t;
    let good = |i: usize| fix.and_then(|s| s.v.get(i)).is_none_or(|v| *v >= 3.) && sats.filter(|s| s.t == *clock).and_then(|s| s.v.get(i)).is_none_or(|v| *v >= 1.);
    let first = (0..clock.len()).find(|i| good(*i))?;
    let (mut from, mut all) = (None, None::<(f64, f64)>);
    for i in first..clock.len() {
        let t = clock[i];
        if good(i) || !f.air.iter().any(|a| t >= a.from && t <= a.to) {
            from = None;
            continue;
        }
        let began = *from.get_or_insert(t);
        if t - began >= 1. {
            all = Some((all.map_or(began, |a| a.0), t));
        }
    }
    all
}

/// Said when the largest value of a speed lies in the time without a GPS, or after it: it is then what the autopilot worked out
/// from its other sensors. The answer stays as it is.
fn guessed(c: &Channel, lost: (f64, f64), air: &[Span]) -> Option<String> {
    let largest = |before: f64| c.series.t.iter().zip(&c.series.v).filter(|(t, v)| v.is_finite() && **t < before && air.iter().any(|a| **t >= a.from && **t <= a.to)).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(t, v)| (*t, *v));
    let (t, v) = largest(f64::INFINITY).filter(|(t, _)| *t >= lost.0)?;
    let say = |v: f64| crate::day_out::short(v, c.unit.as_deref().unwrap_or(""));
    let before = largest(lost.0).map_or(String::new(), |(t, v)| format!(" Before that, the largest is {} at {t:.1} s.", say(v)));
    Some(format!("The GPS had no fix in flight, from {:.1} s to {:.1} s. {} is the autopilot's own estimate from then on: its largest value, {} at {t:.1} s, may not be what the vehicle did.{before}", lost.0, lost.1, c.name, say(v)))
}

/// The speed that the GPS of a PX4 log measured itself, as another way to know the autopilot's. A note says when the two are far
/// apart for a second or more, whatever the limits are: after a crash, or with a bad compass, the autopilot's can run away.
fn by_gps(f: &Flight, c: &mut Channel) {
    let (field, up) = match c.name.as_str() {
        "Ground speed" => ("vel_m_s", 1.),
        "Climb rate" => ("vel_d_m_s", -1.),
        _ => return,
    };
    if !c.from.contains("vehicle_local_position.v") {
        return;
    }
    let of = |n: &str| f.log.signals.get(&format!("vehicle_gps_position.{n}"));
    let (Some(speed), Some(fix)) = (of(field), of("fix_type")) else { return };
    let error = of("s_variance_m_s");
    let at = |s: &Series, t: f64| s.t.partition_point(|x| *x <= t).checked_sub(1).map(|i| s.v[i]);
    let flying = |t: f64| f.air.iter().any(|a| t >= a.from && t <= a.to);
    // Only with a fix, and when the receiver knows its speed to 1 m/s. A receiver that never says how well has to be far off.
    let good = |t: f64, v: f64| v.is_finite() && at(fix, t).is_some_and(|x| x >= 3.) && error.is_none_or(|e| at(e, t).is_some_and(|e| e <= 1.));
    let (mut own, mut whole) = (Series::default(), true);
    for (t, v) in speed.t.iter().zip(&speed.v) {
        if good(*t, *v) {
            own.t.push(*t);
            own.v.push(v * up);
        } else if flying(*t) {
            whole = false;
        }
    }
    if own.t.is_empty() {
        return;
    }
    let error = error.and_then(|e| median(own.t.iter().filter_map(|t| at(e, *t)).collect())).unwrap_or(1.);
    let margin = f64::max(1., 3. * error);
    let say = |v: f64| crate::day_out::short(v, "m/s");
    // The GPS is late by a part of a second, so it is held against all that the autopilot had half a second around it.
    let near = |t: f64, v: f64| {
        let (a, b) = (c.series.t.partition_point(|x| *x < t - 0.5), c.series.t.partition_point(|x| *x <= t + 0.5));
        c.series.v[a..b].iter().copied().filter(|x| x.is_finite()).min_by(|x, y| (x - v).abs().total_cmp(&(y - v).abs()))
    };
    let usual = usual(&own.t);
    let (mut now, mut long, mut first, mut worst) = (None::<(f64, f64)>, 0., None::<f64>, None::<(f64, f64, f64)>);
    let mut far: Option<(f64, f64, f64)> = None;
    for (t, v) in own.t.iter().zip(&own.v).filter(|(t, _)| flying(**t)) {
        let Some(h) = near(*t, *v).filter(|h| (v - h).abs() > f64::max(5., margin)) else {
            (now, far) = (None, None);
            continue;
        };
        let went_on = now.filter(|n| t - n.1 <= usual);
        if went_on.is_none() {
            far = None;
        }
        let run = went_on.map_or((*t, *t), |n| (n.0, *t));
        if far.is_none_or(|w| (v - h).abs() > (w.1 - w.2).abs()) {
            far = Some((*t, *v, h));
        }
        if run.1 - run.0 >= 1. {
            // The part before the first second is counted when that second is full.
            long += if went_on.is_some_and(|n| n.1 - n.0 >= 1.) { *t - went_on.unwrap().1 } else { run.1 - run.0 };
            first = first.or(Some(run.0));
            if let Some(w) = far.filter(|w| worst.is_none_or(|b| (w.1 - w.2).abs() > (b.1 - b.2).abs())) {
                worst = Some(w);
            }
        }
        now = Some(run);
    }
    if let (Some(first), Some((t, v, h))) = (first, worst) {
        c.notes.push(format!("The GPS and the autopilot do not agree about the {} for {long:.1} s in all, first at {first:.1} s. The largest difference is at {t:.1} s: the GPS has {}, the autopilot {}. The log does not show which is right.", c.name.to_lowercase(), say(v), say(h)));
    }
    c.ways.push(Way { name: "GPS", series: own, margin: Some(margin), all: whole, why: format!("within the {} that its speed may be off", say(margin)) });
}

/// Why the vibration of a PX4 log is not in m/s². Until 1.12 `accel_vibration_metric` was the change of the speed between two
/// samples, in m/s, some hundred times smaller; since 1.13 it is that of the acceleration (its own message file and
/// VehicleIMU.cpp of 1.11.0 to 1.16.0, read on 22 December 2026). The first builds of 1.13 can be either.
fn no_acceleration(log: &FlightLog) -> Option<String> {
    let release = log.info.get("ver_sw_release").and_then(|v| v.parse::<f64>().ok()).map(|v| v as u32).filter(|v| *v > 0);
    let Some(v) = release else { return Some("The log does not say which PX4 version flew. Before 1.13, PX4 logged vibration in m/s and not in m/s², so the number cannot be read.".into()) };
    let (major, minor, patch, kind) = (v >> 24, v >> 16 & 255, v >> 8 & 255, v & 255);
    if (major, minor) < (1, 13) {
        return Some(format!("PX4 {major}.{minor} logs vibration as a change of speed in m/s, not in m/s². PX4 1.13 and later log it in m/s²."));
    }
    // 192 and up: a release candidate or a release.
    ((major, minor, patch) == (1, 13, 0) && kind < 192).then(|| "This is an early build of PX4 1.13. Its vibration can be in m/s or in m/s², so the number cannot be read.".into())
}

/// The highest while it was in the air.
fn top(s: &Series, air: &[Span]) -> f64 {
    s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && air.iter().any(|a| **t >= a.from && **t <= a.to)).map(|(_, v)| *v).fold(f64::NEG_INFINITY, f64::max)
}

pub(crate) fn median(mut v: Vec<f64>) -> Option<f64> {
    let m = v.len() / 2;
    (!v.is_empty()).then(|| *v.select_nth_unstable_by(m, f64::total_cmp).1)
}

/// The signals as the log has them that stand in "Made from". Pilot works a few out itself.
pub(crate) fn sources(from: &str) -> Vec<String> {
    from.split([',', ' ']).filter(|w| w.contains('.')).flat_map(|w| match w {
        "vehicle_attitude.roll" | "vehicle_attitude.pitch" => std::iter::once(w.to_string()).chain((0..4).map(|i| format!("vehicle_attitude.q[{i}]"))).collect(),
        "vehicle_local_position.height" => vec![w.to_string(), "vehicle_local_position.z".into(), "vehicle_local_position.height, m".into()],
        _ => vec![w.to_string()],
    }).collect()
}

/// Whether "Made from" names this signal, as a whole name: "alt_m" in "alt_m, above takeoff", and not "alt". A name may have
/// spaces and a comma in it.
fn made_of(from: &str, name: &str) -> bool {
    !name.is_empty() && from.match_indices(name).any(|(i, _)| {
        let (before, after) = (&from[..i], &from[i + name.len()..]);
        (before.is_empty() || before.ends_with(", ") || before.ends_with(" and ")) && (after.is_empty() || after.starts_with([' ', ',']))
    })
}

/// Where a sensor wrote the very same number for ten seconds and twenty samples or more.
fn still(s: &Series) -> Vec<(f64, f64, f64)> {
    let (mut out, mut from) = (vec![], 0);
    for i in 1..=s.v.len() {
        if i < s.v.len() && s.v[i] == s.v[from] {
            continue;
        }
        if i - from >= 20 && s.t[i - 1] - s.t[from] >= 10. {
            out.push((s.t[from], s.t[i - 1], s.v[from]));
        }
        from = i;
    }
    out
}

/// How much two times have in common.
pub(crate) fn shared(a: (f64, f64), spans: &[Span]) -> f64 {
    spans.iter().map(|p| (a.1.min(p.to) - a.0.max(p.from)).max(0.)).sum()
}

/// Whether a limit asks for this signal. The unit behind a comma needs not be written.
pub(crate) fn named(of: &str, signal: &str) -> bool {
    let bare = signal.split_once(", ").map_or(signal, |(n, _)| n);
    if of.contains('*') {
        return fits(of, bare) || bare.len() < signal.len() && fits(of, signal);
    }
    of.eq_ignore_ascii_case(bare) || of.eq_ignore_ascii_case(signal)
}

/// "Battery voltage" for "Battery voltage 2".
pub fn kind(name: &str) -> &str {
    name.rsplit_once(' ').filter(|(_, n)| n.parse::<u32>().is_ok()).map_or(name, |(k, _)| k)
}

/// Every name that a plain channel can be written with, the names of before too.
pub(crate) fn plain_names() -> impl Iterator<Item = &'static str> {
    CHANNELS.iter().map(|c| c.0).chain(BEFORE.iter().map(|b| b.0))
}

/// What this channel was called before.
fn before(name: &str) -> String {
    let k = kind(name);
    BEFORE.iter().find(|b| b.1 == k).map_or(name.into(), |b| format!("{}{}", b.0, &name[k.len()..]))
}

/// Whether this is the name of the channel. The names of today count only as words: "battery.voltage" and "battery_voltage"
/// are signals of a log, and were never this channel.
fn called(of: &str, name: &str) -> bool {
    let words = of.chars().all(|c| c.is_alphanumeric() || c == ' ');
    same_name(of, &before(name)) || words && same_name(of, name)
}

/// The name of today for what a limit asks for: "Battery voltage 2" for "battery 2". Any other name stays as it is.
pub fn today(of: &str) -> String {
    let k = kind(of);
    plain_name(k).map_or(of.into(), |n| format!("{n}{}", &of[k.len()..]))
}

/// The channel with a plain name that a limit asks for, by the name of today or the one before. All of its kind are meant.
pub(crate) fn plain_name(of: &str) -> Option<&'static str> {
    CHANNELS.iter().map(|c| c.0).find(|n| !of.contains('*') && called(of, n))
}

/// Whether a limit asks for this channel and not for all of its kind: "Battery 2", or a pattern. A pattern that fitted the
/// old names means those, so that an old file asks for no more than it did.
pub(crate) fn meant(of: &str, name: &str) -> bool {
    if !of.contains('*') {
        // "Battery voltage 1" is the first battery, whose channel has no number in its name.
        let first = of.strip_suffix(" 1").filter(|k| plain_name(k).and_then(crate::joined::family).is_some());
        return called(of, name) || first.is_some_and(|k| called(k, name));
    }
    if CHANNELS.iter().any(|c| named(of, &before(c.0))) { named(of, &before(name)) } else { named(of, name) }
}

/// The signals that these limits ask for beside the plain channels.
pub fn asked(l: &Limits) -> Vec<String> {
    // A table can have a column of its own with such a name, as "altitude" over the sea. That was meant before Pilot had
    // a channel of this name, and it is meant now.
    let own = |of: &String| own_name(of);
    let inside = l.all.iter().filter_map(crate::joined::rule).flat_map(|r| r.names);
    l.all.iter().flat_map(|l| crate::trends::names(l).unwrap_or_else(|| vec![l.of.clone()])).chain(inside).filter(own).collect()
}

/// Whether a column of the log itself with this name is meant before the channel of Pilot's: "altitude", and not "height".
pub(crate) fn own_name(of: &str) -> bool {
    plain_name(of).is_none_or(|n| !same_name(of, &before(n)))
}

/// Reads one log and keeps of it what a day needs: the plain channels, and the signals that are asked for by name.
pub fn open(path: &Path, name: &str, ask: &[String]) -> File {
    let mut out = File { path: path.into(), name: name.into(), ..File::default() };
    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Looked for before the log is read: a recorder that is closed in the meantime takes its second file away.
    let second = crate::log::beside(path);
    let read: Result<FlightLog, String> = if !matches!(end.as_str(), "tlog" | "log") && crate::log::is_recording(path) {
        // The file is read twice, for its hash and for its numbers. Both have to be of the same file.
        let _held = match crate::log::hold(path) {
            Ok(f) => f,
            Err(e) => return File { refused: Some(e.message), ..out },
        };
        let was = crate::log::stamp(path);
        out.sha256 = match quarter_report::sha256_file(path) {
            Ok(sum) => sum,
            Err(e) => return File { refused: Some(e.to_string()), ..out },
        };
        crate::log::recording(path, second).and_then(|l| crate::log::unchanged(path, &was).map(|()| l)).map_err(|e| e.message)
    } else {
        let bytes = match std::fs::metadata(path).map(|m| m.len()) {
            Ok(n) if n > LARGEST => Err("it is larger than 2 GB, and all of it would have to go into the memory".into()),
            _ => std::fs::read(path).map_err(|e| e.to_string()),
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => return File { refused: Some(e), ..out },
        };
        out.sha256 = quarter_report::sha256(&bytes);
        if bytes.is_empty() {
            Err("it is empty".into())
        } else if end == "tlog" && !crate::tlog::is_tlog(&bytes) {
            Err("it is not a MAVLink telemetry log that Pilot can read: no packet at its start".into())
        } else if end == "log" && !crate::dataflash::is_dataflash(&bytes) {
            Err("Pilot does not read this log format. Use the .bin file for ArduPilot or the .ulg file for PX4".into())
        } else {
            crate::log::with_second(&bytes, None, second).map_err(|e| e.message)
        }
    };
    let zero;
    let mut f = match read {
        Ok(l) if l.signals.values().all(|s| s.v.is_empty()) => return File { refused: Some(format!("it contains no measurements{}", l.cut.map_or(String::new(), |c| format!(": {}", c.why)))), ..out },
        Ok(mut l) => {
            let shift = crate::flight::from_start(&mut l);
            zero = crate::field::moved(&l, shift);
            Flight::new(l)
        }
        Err(e) => return File { refused: Some(e.trim_end_matches('.').to_string()), ..out },
    };
    out.software = f.facts.iter().find(|x| x.name == "Software").map(|x| x.value.clone()).unwrap_or_default();
    // The rows of a table count, and not only its numbers: what the last or the first rows leave blank is not known.
    (out.first, out.length) = f.log.span.map_or((0., f.end()), |s| (s.0.min(0.), s.1.max(f.end())));
    out.knows_air = f.knows_air();
    // What is only a guess at a rocket's flight is no part of the log to hold a limit in.
    if !f.unclear {
        (out.air, out.modes) = (f.air.clone(), f.modes.clone());
    }
    out.signals = f.log.signals.keys().cloned().collect();
    out.skipped = f.log.skipped.iter().map(|(t, w)| format!("{t}: {w}")).collect();
    out.undecoded = f.log.topics_not_read(3);
    out.cut = f.log.cut.clone();
    out.hardware = f.facts.iter().find(|x| x.name == "Hardware").map(|x| x.value.clone()).unwrap_or_default();
    out.build = f.log.info.get("ver_sw").map(|b| b.trim().to_string()).filter(|b| b.chars().any(|c| c.is_ascii_alphanumeric() && c != '0'));
    out.aircraft = f.log.info.get("sys_uuid").map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    out.utc = crate::since::log_start_utc(&f.log);
    (out.params, out.whole, out.changed) = (f.log.params.clone(), f.log.whole.clone(), f.log.changed.clone());
    let own = crate::params::Loaded::of_log(name.to_string(), &f.log);
    out.params_doubts = own.doubts().into_iter().chain(own.telemetry.iter().chain(&own.holes).map(|w| format!("{name}: {w}"))).collect();
    out.params_unread = own.lost;
    out.no_charge = f.log.signals.get(crate::vehicle_limits::REMAINING).is_some_and(|s| !s.v.is_empty() && !s.v.iter().any(|v| *v > 0.));
    let marks = distrust(&mut f);
    let f = f;
    // The curves of a table that goes up like a rocket have new names by now. A limit can ask for a column by its own.
    let columns = crate::launch::own_columns(&f.log);
    out.signals.extend(columns.iter().map(|c| c.0.clone()));
    out.signals.sort();
    let (took_off, landed) = f.seen();
    out.landed = landed;
    out.open_begin = (!took_off).then(|| "The log starts in flight, so the takeoff and everything before it are unknown.".into());
    (out.open_end, out.notes) = (open_end(&f), notes(&f));
    if !zero.is_empty() {
        out.notes.push(zero);
    }
    out.looks = f.looks.iter().filter(|l| l.grade != Grade::Note).cloned().collect();
    // A column of a table has no topic in its name, so it is looked for as it is written, too.
    let twice = |from: &str| {
        let topics = sources(from);
        f.log.twice.iter().filter(|(n, _)| topics.contains(n) || made_of(from, n)).map(|(_, t)| t.len()).max().unwrap_or(0)
    };
    let lost = gps_lost(&f);
    for (name, nth, u) in CHANNELS.iter().flat_map(|(n, u)| several(&f.log, n).into_iter().map(move |k| (*n, k, *u))) {
        let mut c = Channel { name: if nth == 0 { name.into() } else { format!("{name} {}", nth + 1) }, unit: Some(u.into()), ..Channel::default() };
        match plain(&f, name, nth, u, &mut c) {
            Ok((from, s)) => (c.doubt, c.from, c.series) = (if u.is_empty() { 0. } else { doubt(&s.v).max(if from.contains("vehicle_attitude.") { 1e-3 } else { 0. }) }, from, s),
            Err(why) => {
                // Whoever made the table named its columns, so Pilot does not take one for the battery. It says which can be meant.
                // For no other channel: a voltage of the whole pack would pass a limit for one cell, and a distance one for the altitude.
                let more = if matches!(name, "Battery voltage" | "Battery current") && f.log.stack.is_empty() && why.starts_with("The log has no ") { columns_in(&f.log, u) } else { String::new() };
                c.why = why + &more;
            }
        }
        c.twice = twice(&c.from);
        if !matches!(name, "Vibration" | "Clipping" | "Satellites" | "GPS horizontal accuracy" | "Cell voltage") {
            c.still = still(&c.series);
        }
        trust(&mut c, &marks);
        if let (true, Some(lost)) = (c.from.contains("vehicle_local_position.v"), lost) {
            c.notes.extend(guessed(&c, lost, &f.air));
        }
        by_gps(&f, &mut c);
        out.notes.append(&mut c.notes);
        out.channels.push(c);
    }
    // A climb of nothing at all is that of a vehicle that stands, when a GPS with a fix says so and the barometer does too.
    let stands = |a: &(f64, f64, f64)| ["CTUN.Alt", "BARO.Alt"].iter().find_map(|n| f.log.signals.get(*n)).is_some_and(|s| {
        let v = &s.v[s.t.partition_point(|t| *t < a.0)..s.t.partition_point(|t| *t <= a.1)];
        f.log.signals.contains_key("GPS.Status") && !v.is_empty() && v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min) < 2.
    });
    // A sensor that stopped writes the very same bits again. A speed that is worked out of two signals can be the same while they
    // change, and on a straight line at a constant speed the position goes on: then nothing has stopped.
    let part = |s: &Series, a: &(f64, f64, f64)| s.t.partition_point(|t| *t < a.0)..s.t.partition_point(|t| *t <= a.1);
    let went_on = |a: &(f64, f64, f64)| {
        let ends = |n: &str| {
            let s = f.log.signals.get(n)?;
            let r = part(s, a);
            let (i, j) = (r.start, r.end.checked_sub(1).filter(|j| *j > r.start)?);
            Some((s.v[j] - s.v[i], s.t[j] - s.t[i]))
        };
        let (Some((x, _)), Some((y, long))) = (ends("vehicle_local_position.x"), ends("vehicle_local_position.y")) else { return false };
        let way = a.2 * long;
        a.2 > 0.1 && (x.hypot(y) - way).abs() <= f64::max(2., 0.1 * way)
    };
    let frozen = |c: &Channel, a: &(f64, f64, f64)| {
        let same = sources(&c.from).iter().filter_map(|n| f.log.signals.get(n)).all(|s| s.v[part(s, a)].windows(2).all(|w| w[0].to_bits() == w[1].to_bits()));
        same && !(kind(&c.name) == "Ground speed" && went_on(a))
    };
    stands_still(&mut out, &stands, &frozen);
    if f.log.stack.is_empty() && !out.knows_air {
        // No attitude, height, speed or battery of a vehicle, no modes, and no column that is named like one of a flight.
        out.plain = f.height().is_none() && out.modes.is_empty() && out.channels.iter().all(|c| !c.why.is_empty()) && !f.log.signals.keys().any(|n| of_a_flight(n));
        out.notes.push(if out.plain { "This is a table without a vehicle in it, so limits are checked over the whole table, from its first row to its last." } else { "This is a table. It does not show when the vehicle was airborne." }.into());
    }
    if f.unclear {
        out.notes.push("This is a table. It does not show when the vehicle was airborne.".into());
    } else if let (true, Some(a)) = (crate::launch::only_a_table(&f.log), f.air.first()) {
        out.notes.push(format!("This table does not say what flew. Its altitude is that of one rocket flight, from {:.1} s to {:.1} s. The rest of the table is only checked over the whole log.", a.from, a.to));
    }
    let spans = out.spans(!out.knows_air);
    for (n, s) in f.log.signals.iter().chain(columns.iter().map(|c| (&c.0, &c.1))).filter(|(n, _)| ask.iter().any(|a| named(a, n))) {
        let u = unit_of(&f.log, n);
        let k = u.map_or(1., |u| u.0);
        let s = Series { t: s.t.clone(), v: s.v.iter().map(|v| v * k).collect() };
        let odd_unit = f.log.units.get(n).filter(|_| u.is_none()).map(|w| w.trim().replace(['µ', 'μ'], "u")).unwrap_or_default();
        let mut c = Channel { name: n.clone(), from: n.clone(), unit: u.map(|u| u.1.into()), odd_unit, doubt: if u.is_some_and(|u| u.1.is_empty()) || u.is_none() && s.v.iter().all(|v| v.fract() == 0. && v.abs() < 1e7 || !v.is_finite()) { 0. } else { doubt(&s.v) }, series: s, twice: twice(n), own_height: f.log.info.get(crate::launch::HEIGHT_COLUMN) == Some(n), ..Channel::default() };
        // A column with words in it was emptied, and the reader of the table said why.
        if c.series.v.is_empty() {
            let begins = format!("The column {n} has words in it");
            c.why = f.log.messages.iter().find(|m| m.text.starts_with(&begins)).map(|m| m.text.clone()).unwrap_or_default();
        }
        trust(&mut c, &marks);
        // What is not believed under its plain name is not believed under this one. Of the rest it is said, but not of a
        // state or a count, which may stay as long as they like.
        let bare = n.split_once(", ").map_or(n.as_str(), |(n, _)| n);
        let own = still(&c.series);
        c.still = own.iter().copied().filter(|a| out.channels.iter().any(|p| sources(&p.from).iter().any(|s| s == bare) && p.still.iter().any(|b| a.0 <= b.1 && b.0 <= a.1))).collect();
        let lively = c.series.v.iter().any(|v| v.fract() != 0.) && c.series.v.windows(2).filter(|w| w[0] != w[1]).count() > 4;
        let long: Vec<(f64, f64, f64)> = own.iter().copied().filter(|a| c.still.is_empty() && lively && shared((a.0, a.1), &spans) >= 30.).collect();
        out.notes.extend(unchanged(bare, &long, c.unit.as_deref().unwrap_or(""), "", ""));
        out.channels.push(c);
    }
    out
}

/// One line for all the stretches in which a signal stood still, however many there are: the longest, and their number.
fn unchanged(name: &str, all: &[(f64, f64, f64)], unit: &str, meanwhile: &str, end: &str) -> Option<String> {
    let a = all.iter().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))?;
    let (long, at) = (a.1 - a.0, crate::day_out::short(a.2, unit));
    Some(match all.len() {
        1 => format!("{name} did not change for {long:.0} s from {:.1} s{meanwhile}. It stayed at {at}.{end}", a.0),
        n => format!("{name} did not change in {n} stretches of 30 s or more, the longest of {long:.0} s from {:.1} s{meanwhile}. It stayed at {at} there.{end}", a.0),
    })
}

/// Keeps a number that stands still only where something else moved meanwhile: then it is the sensor, and not the vehicle.
/// A leaning, climbing or shaking that stands still is not believed. A battery and a speed may well do that, so it is said, when
/// `frozen` finds the same bits in the signals that it is made from.
fn stands_still(f: &mut File, stands: &dyn Fn(&(f64, f64, f64)) -> bool, frozen: &dyn Fn(&Channel, &(f64, f64, f64)) -> bool) {
    let moves = |own: &str, a: &(f64, f64, f64)| f.channels.iter().filter(|c| c.name != own && kind(&c.name) != "Cell voltage" && !c.counts).any(|c| {
        let (i, j) = (c.series.t.partition_point(|t| *t < a.0), c.series.t.partition_point(|t| *t <= a.1));
        let mut few: Vec<f64> = vec![];
        c.series.v[i..j].iter().any(|v| { if v.is_finite() && !few.contains(v) { few.push(*v) } few.len() > 4 })
    });
    let kept: Vec<Vec<(f64, f64, f64)>> = f.channels.iter().map(|c| c.still.iter().copied().filter(|a| moves(&c.name, a)).collect()).collect();
    let spans = f.spans(!f.knows_air);
    let curve = |n: &str| f.channels.iter().find(|c| c.name == n && c.why.is_empty()).map(|c| c.series.clone()).unwrap_or_default();
    let (climb, speed) = (curve("Climb rate"), curve("Ground speed"));
    let part = |s: &Series, a: &(f64, f64, f64)| s.t.partition_point(|t| *t < a.0)..s.t.partition_point(|t| *t <= a.1);
    for (c, kept) in f.channels.iter_mut().zip(kept) {
        c.still = kept;
        if c.name == "Climb rate" {
            c.still.retain(|a| { let v = &speed.v[part(&speed, a)]; a.2 != 0. || v.is_empty() || v.iter().any(|v| !(v.abs() <= 0.01)) || !stands(a) });
        }
        // Level flight keeps its height, and a height in whole metres stands still in a hover. It is not believed when the
        // climb adds up to more than two metres meanwhile, and more than an error of 0.1 m/s would.
        let mut quiet = vec![];
        if c.name == "Altitude" {
            let (gone, stays): (Vec<_>, Vec<_>) = std::mem::take(&mut c.still).into_iter().partition(|a| {
                let (r, mut sum, mut low, mut high) = (part(&climb, a), 0f64, 0f64, 0f64);
                for i in r.start..r.end.saturating_sub(1) {
                    let step = (climb.t[i + 1] - climb.t[i]) * (climb.v[i + 1] + climb.v[i]) / 2.;
                    sum += if step.is_finite() { step } else { 0. };
                    (low, high) = (low.min(sum), high.max(sum));
                }
                high - low > f64::max(2., 0.1 * (a.1 - a.0))
            });
            (c.still, quiet) = (gone, stays);
        }
        if !["Roll", "Pitch", "Climb rate", "Vibration", "Altitude"].contains(&kind(&c.name)) {
            quiet = std::mem::take(&mut c.still);
        }
        let long: Vec<(f64, f64, f64)> = quiet.into_iter().filter(|a| shared((a.0, a.1), &spans) >= 30. && frozen(&*c, a)).collect();
        f.notes.extend(unchanged(&c.name, &long, c.unit.as_deref().unwrap_or(""), ", while other signals did", " The sensor may have stopped."));
    }
}

/// How high it was when the log ended, over the place of takeoff.
fn last_height(f: &Flight) -> Option<f64> {
    if f.ends_at.is_some() {
        return f.ends_at;
    }
    let n = f.height()?.0;
    Some(f.log.signals.get(n)?.v.iter().rev().find(|v| v.is_finite())? - f.last_ground(n)?)
}

/// Why nobody can say how the flight went on after the log.
fn open_end(f: &Flight) -> Option<String> {
    let (took_off, landed) = f.seen();
    if f.log.unread.is_some_and(|u| u.damaged) {
        return Some(format!("The file is damaged from {} on. Nothing after that is known.", clock(f.end())));
    }
    if let Some(n) = f.log.perhaps_cut {
        return Some(format!("The file ends with no line end after line {n}, so its last number may be cut (125 written as 12), and the log may have gone further than it shows."));
    }
    if !landed {
        return match last_height(f).filter(|h| took_off && h.is_finite()) {
            None => Some("The log ends before the landing, so the rest of the flight is unknown.".into()),
            Some(h) if h.abs() > 2. => Some(format!("The log ends in flight, {:.0} m {} takeoff, so the rest of the flight is unknown.", h.abs(), if h > 0. { "above" } else { "below" })),
            // Many loggers stop at the touch of the ground, before the landing is noticed. A note says so.
            Some(_) => None,
        };
    }
    (f.log.unread.is_some() && !f.knows_air() && !quiet_end(f)).then(|| "The file ends in the middle of a message, and the log does not show that the vehicle had stopped by then.".into())
}

/// Nearly every ArduPilot log ends inside a message. It is whole all the same when the vehicle was switched off or stood.
fn quiet_end(f: &Flight) -> bool {
    let l = &f.log.signals;
    let off = l.get("ARM.ArmState").and_then(|s| s.v.last()) == Some(&0.) || l.get("EV.Id").and_then(|s| s.v.iter().rev().find(|e| [10., 11.].contains(e))) == Some(&11.);
    let end = f.end();
    let stands = l.get("GPS.Spd").is_some_and(|s| {
        let last = &s.v[s.t.partition_point(|t| *t < end - 3.)..];
        !last.is_empty() && last.iter().all(|v| *v < 0.5)
    });
    f.log.stack == "ArduPilot" && (off || stands)
}

fn notes(f: &Flight) -> Vec<String> {
    let mut v = vec![];
    for (ty, why) in &f.log.skipped {
        v.push(format!("The messages of {ty} were not read: {why}. Every limit on a signal of it is Not checked."));
    }
    v.extend(f.log.topics_not_read(3));
    let gaps = &f.log.gaps;
    if let Some(g) = gaps.first() {
        let (seconds, count): (f64, u64) = (gaps.iter().filter_map(|g| g.seconds).sum(), gaps.iter().filter(|g| g.seconds.is_none()).map(|g| g.count).sum());
        let lost = if count > 0 { format!("{count} messages missing") } else { format!("{seconds:.2} s missing in total") };
        v.push(format!("Logging dropouts: {}. {lost}{}. Nothing was recorded during them.", gaps.len(), if (0. ..=f.end()).contains(&g.t) { format!(", first at {:.1} s", g.t) } else { String::new() }));
    }
    if f.log.unread.is_some_and(|u| !u.damaged) {
        v.push(format!("The file ends in the middle of a message, as after a power loss. Nothing after {:.1} s is recorded.", f.end()));
    }
    if let (false, true, None) = (f.seen().1, !f.air.is_empty(), open_end(f)) {
        v.push(format!("The log does not show a landing. It ends {:.1} m from the takeoff altitude.", last_height(f).unwrap_or(0.).abs()));
    }
    for (down, told) in &f.rolled {
        v.push(format!("The flight ends at {down:.1} s. From there on, GPS speed stayed under 5 m/s at constant altitude, so the plane was on the ground. The autopilot reported it as flying until {told:.1} s. What came after {down:.1} s is not checked. Use the whole log to check it."));
    }
    for k in 0..10 {
        if let Some(t) = unplugged(&f.log, k) {
            v.push(format!("{t} is logged as not connected, so it is not checked."));
        }
    }
    let other: Vec<String> = (1..10).map(|k| format!("sensor_gps_{k}")).filter(|t| f.log.signals.contains_key("vehicle_gps_position.satellites_used") && f.log.signals.contains_key(&format!("{t}.satellites_used"))).collect();
    if !other.is_empty() {
        v.push(format!("The log has more than one GPS. Satellites and GPS horizontal accuracy are those of the GPS that the autopilot used. Other GPS in the log: {}.", other.join(", ")));
    }
    if !f.log.twice.is_empty() {
        let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
        f.log.twice.iter().for_each(|(n, t)| { let k = kinds.entry(n.split('.').next().unwrap_or(n)).or_default(); *k = t.len().max(*k) });
        v.push(format!("Messages with the same timestamp as the one before but different values. Only the first of each was read: {}.", kinds.iter().map(|(k, n)| format!("{n} of {k}")).collect::<Vec<_>>().join(", ")));
    }
    if f.log.torn > 0 {
        v.push(format!("The file is damaged in places. {} bytes could not be read and were skipped.", f.log.torn));
    }
    // What Pilot says of a single flight, so that nobody misses a failsafe between the limits.
    let looks: Vec<&str> = f.looks.iter().filter(|l| l.grade != Grade::Note).map(|l| l.title.as_str()).collect();
    if !looks.is_empty() {
        v.push(format!("Problems and warnings in this flight: {}.", looks.join("; ")));
    }
    v
}

/// How far apart two samples usually are. A handful of them has no usual step.
pub(crate) fn step_of(t: &[f64]) -> Option<f64> {
    if t.len() < 4 { None } else { median(t.windows(2).map(|w| w[1] - w[0]).collect()) }
}

/// The longest time between two samples that is still usual for this signal.
pub(crate) fn usual(t: &[f64]) -> f64 {
    step_of(t).map_or(1., |m| (5. * m).max(1.))
}

/// The longest time without a sample over which a limit is still judged: 5 usual steps, and a tenth of a second for a fast
/// signal (log::allowed_gap). What is only written when it changes keeps the second of `usual`.
pub(crate) fn judged(name: &str, t: &[f64]) -> f64 {
    match step_of(t) {
        Some(m) if !crate::gps::on_change(name) => (5. * m).max(crate::log::allowed_gap(m)),
        _ => usual(t),
    }
}

/// The longest time without a sample that is not usual, in the times that count.
fn hole(name: &str, t: &[f64], spans: &[Span], whole: bool) -> Option<(f64, f64)> {
    let most = judged(name, t);
    // Where a signal begins or ends for good, nothing says that it would have gone on.
    let edge = step_of(t).map_or(1., |m| (2. * m).max(1.));
    let mut out: Option<(f64, f64)> = None;
    let mut look = |from: f64, to: f64, most: f64| if to - from > most && out.is_none_or(|o| o.1 < to - from) { out = Some((from, to - from)) };
    for p in spans {
        let (i, j) = (t.partition_point(|t| *t < p.from), t.partition_point(|t| *t <= p.to));
        let inside = &t[i..j];
        inside.windows(2).for_each(|w| look(w[0], w[1], most));
        let (first, last) = (inside.first().copied(), inside.last().copied());
        // A gap that began on the ground and reaches into the flight hides the takeoff, and so does one at the landing.
        match i.checked_sub(1).map(|i| t[i]) {
            Some(before) => look(before, first.or(t.get(j).copied()).unwrap_or(p.to), most),
            // Many signals begin some seconds after the log. In the air they have to be there.
            None => look(p.from, first.unwrap_or(p.to), if whole && first.is_some() { edge.max(5.) } else { edge }),
        }
        if let Some(last) = last {
            match t.get(j) { Some(next) => look(last, *next, most), None => look(last, p.to, edge) }
        }
    }
    out
}

impl Channel {
    /// The curve that limits are held against. What is counted begins with the takeoff.
    pub fn shown(&self, spans: &[Span]) -> std::borrow::Cow<'_, Series> {
        let s = &self.series;
        let base = match spans.first() { Some(p) if self.counts => s.t.partition_point(|t| *t <= p.from).checked_sub(1).map_or(0., |i| s.v[i]), _ => 0. };
        if base == 0. {
            return std::borrow::Cow::Borrowed(s);
        }
        std::borrow::Cow::Owned(Series { t: s.t.clone(), v: s.v.iter().map(|v| (v - base).max(0.)).collect() })
    }

    /// Why nobody knows the largest value of a ground speed in these times: that of the autopilot is far from that of the GPS.
    pub(crate) fn far(&self, spans: &[Span]) -> Option<String> {
        let gps = self.ways.iter().find(|w| w.name == "GPS" && self.name == "Ground speed")?;
        let counts = |t: f64| spans.iter().any(|p| t >= p.from && t <= p.to);
        let most = self.series.t.iter().zip(&self.series.v).filter(|(t, v)| v.is_finite() && counts(**t)).map(|(_, v)| *v).reduce(f64::max)?;
        let theirs = crate::flight::far_from_gps(most, &gps.series, counts)?;
        let say = |v: f64| crate::day_out::short(v, "m/s");
        Some(format!("The largest ground speed is {} by the autopilot and {} by the GPS. The log does not show which is right.", say(most), say(theirs)))
    }

    /// The longest step between two samples that is still usual. The slowest sensor says it.
    fn usual(&self) -> f64 {
        self.clocks.iter().map(|t| usual(t)).reduce(f64::max).unwrap_or_else(|| usual(&self.series.t))
    }
}

impl File {
    /// Every channel measured, over the whole log or in the air.
    pub fn numbers(&self, whole: bool) -> Vec<Option<Numbers>> {
        let spans = self.spans(whole);
        self.channels.iter().map(|c| measure(c, &spans, self.all(whole))).collect()
    }

    /// Whether all of it counts: when that was asked for, and for a table without a vehicle in it.
    pub fn all(&self, whole: bool) -> bool {
        whole || self.plain
    }

    /// The times that count: in the air, or the whole log.
    pub fn spans(&self, whole: bool) -> Vec<Span> {
        if self.all(whole) { vec![Span { from: self.first, to: self.length, name: String::new() }] } else { self.air.clone() }
    }
}

pub(crate) fn measure(c: &Channel, spans: &[Span], whole: bool) -> Option<Numbers> {
    let (s, most) = (&*c.shown(spans), c.usual());
    let mut n = Numbers { lowest: (f64::INFINITY, 0.), highest: (f64::NEG_INFINITY, 0.), mean: 0., samples: 0, lost: 0, hole: None, gap: 0. };
    let (mut area, mut time, mut sum) = (0., 0., 0.);
    for p in spans {
        let a = s.t.partition_point(|t| *t < p.from);
        let mut before: Option<(f64, f64)> = None;
        for (t, v) in s.t[a..].iter().zip(&s.v[a..]).take_while(|(t, _)| **t <= p.to) {
            if !v.is_finite() {
                n.lost += 1;
                continue;
            }
            if let Some((t0, v0)) = before.filter(|b| t - b.0 <= most) {
                area += (t - t0) * (v + v0) / 2.;
                time += t - t0;
            }
            before = Some((*t, *v));
            n.samples += 1;
            sum += v;
            if *v < n.lowest.0 { n.lowest = (*v, *t) }
            if *v > n.highest.0 { n.highest = (*v, *t) }
        }
    }
    if !c.clocks.is_empty() {
        // What the vehicle marked, and what was no number though it was not marked: both are not read.
        n.lost = c.empty.iter().chain(&c.missing).filter(|t| spans.iter().any(|p| **t >= p.from && **t <= p.to)).count();
    }
    let of = |t: &[f64]| hole(&c.from, t, spans, whole);
    n.hole = if c.clocks.is_empty() { of(&s.t) } else { c.clocks.iter().filter_map(|t| of(t)).max_by(|a, b| a.1.total_cmp(&b.1)) };
    let widest = |t: &[f64]| spans.iter().flat_map(|p| t[t.partition_point(|t| *t < p.from)..t.partition_point(|t| *t <= p.to)].windows(2)).map(|w| w[1] - w[0]).fold(0., f64::max);
    n.gap = if c.clocks.is_empty() { widest(&s.t) } else { c.clocks.iter().map(|t| widest(t)).fold(0., f64::max) };
    n.mean = if time > 0. { area / time } else { sum / n.samples as f64 };
    (n.samples > 0).then_some(n)
}

/// Every time beyond the limits: from the first sample beyond to the first of two samples in a row that are not. One such sample
/// does not end it.
fn crossings(c: &Channel, spans: &[Span], least: Option<f64>, most: Option<f64>) -> Vec<Crossing> {
    let (s, usual) = (&*c.shown(spans), c.usual());
    let past = |v: f64| least.map_or(f64::NEG_INFINITY, |l| l - v).max(most.map_or(f64::NEG_INFINITY, |m| v - m));
    let mut out = vec![];
    for p in spans {
        let a = s.t.partition_point(|t| *t < p.from);
        // The crossing with its last sample beyond, and the first sample that was not beyond after it.
        let mut now: Option<(Crossing, f64)> = None;
        let mut back: Option<f64> = None;
        let mut before: Option<f64> = None;
        let mut end = |now: &mut Option<(Crossing, f64)>, back: &mut Option<f64>| if let Some((mut x, last)) = now.take() {
            x.to = back.take().unwrap_or(last).min(p.to);
            out.push(x);
        };
        for (t, v) in s.t[a..].iter().zip(&s.v[a..]).filter(|(_, v)| v.is_finite()) {
            // In a hole nobody knows, so it ends with what was read before.
            if before.replace(*t).is_some_and(|b| t - b > usual) {
                end(&mut now, &mut back);
            }
            if *t > p.to {
                if now.is_some() {
                    back.get_or_insert(*t);
                }
                break;
            }
            if past(*v) >= c.doubt && past(*v) > 0. {
                back = None;
                let n = now.get_or_insert((Crossing { from: *t, to: *t, worst: *v, at: *t }, *t));
                n.1 = *t;
                if past(*v) > past(n.0.worst) { (n.0.worst, n.0.at) = (*v, *t) }
            } else if now.is_some() {
                if back.is_some() {
                    end(&mut now, &mut back);
                } else {
                    back = Some(*t);
                }
            }
        }
        end(&mut now, &mut back);
    }
    out
}

/// Why a time beyond the limit that a log begins or ends in is no PASS, however short it is.
pub(crate) const CUT_SHORT: &str = "The log begins or ends while the value is outside the limit, so how long that lasted is not known.";

/// Whether one of these times beyond the limits reaches the beginning or the end of the log: with no more than one sample inside
/// the limits between, which ends nothing.
fn cut_short(c: &Channel, spans: &[Span], all: &[Crossing]) -> bool {
    let s = c.shown(spans);
    let real = || s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite()).map(|(t, _)| *t);
    let (Some(second), Some(last)) = (real().take(2).last(), real().next_back()) else { return false };
    all.iter().any(|x| x.from <= second || x.to == last)
}

/// The value of a limit on one channel, when it was so, the answer, and every time beyond the limit.
pub(crate) type Judged = (Option<(f64, f64)>, Answer, Vec<Crossing>);

/// The answer to a limit on one channel. For a battery cell the lowest cell is held against the least and the highest one
/// against the most, and a limit that only the mean of the pack keeps is no pass.
pub(crate) fn judge(l: &Limit, f: &File, c: &Channel, n: Option<&Numbers>, whole: bool, over: (&[Span], Option<&str>, Option<f64>)) -> Judged {
    let (value, answer, crossings) = match &c.cells {
        Some(cells) if l.most.is_some() && l.what != MIN => {
            let top = Channel { series: cells.high.clone(), cells: None, ..c.clone() };
            let numbers = measure(&top, over.0, whole);
            let high = judge_one(&Limit { least: None, ..l.clone() }, f, &top, numbers.as_ref(), whole, over);
            if l.least.is_some() {
                let low = judge_one(&Limit { most: None, ..l.clone() }, f, c, n, whole, over);
                worse(l, low, high)
            } else {
                high
            }
        }
        _ => judge_one(l, f, c, n, whole, over),
    };
    if answer == Answer::Held && !c.unseen.is_empty() {
        let hidden = match (l.least, l.most) {
            (Some(_), Some(_)) => "one cell below or above the others cannot be seen",
            (None, Some(_)) => "one cell above the others cannot be seen",
            _ => "one weak cell cannot be seen",
        };
        return (value, Answer::NotChecked(format!("{}: {hidden}.", c.unseen)), vec![]);
    }
    // A limit on the largest value of a ground speed that the GPS has far from it.
    if answer == Answer::Held && (l.what == MAX || l.what == ALL && l.most.is_some()) {
        if let Some(why) = c.far(over.0) {
            return (value, Answer::NotChecked(why), vec![]);
        }
    }
    (value, answer, crossings)
}

/// Of the answers for the lowest and for the highest cell the one that counts: a crossed one, then one that is open. With two
/// alike the value that is further beyond its limit, or nearer to it.
fn worse(l: &Limit, low: Judged, high: Judged) -> Judged {
    let rank = |j: &Judged| match j.1 { Answer::Crossed => 0, Answer::NotChecked(_) => 1, Answer::Held => 2 };
    let past = |j: &Judged| j.0.map_or(f64::NEG_INFINITY, |(v, _)| l.least.map_or(f64::NEG_INFINITY, |a| a - v).max(l.most.map_or(f64::NEG_INFINITY, |b| v - b)));
    let high_first = rank(&high) < rank(&low) || rank(&high) == rank(&low) && past(&high) > past(&low);
    let (mut one, two) = if high_first { (high, low) } else { (low, high) };
    if two.1 == Answer::Crossed {
        one.2.extend(two.2);
        one.2.sort_by(|a, b| a.from.total_cmp(&b.from));
    }
    one
}

/// Why no time of this log can be judged.
pub(crate) fn no_time(f: &File, whole: bool, spans: &[Span], mode: Option<&str>) -> Option<String> {
    if !whole && !f.knows_air {
        return Some(format!("The log does not show when the vehicle was airborne. To check all of it, select \"Whole log\", or write this line above your limits: {WHOLE}"));
    }
    if !whole && f.air.is_empty() {
        return Some("According to the log, the vehicle never took off.".into());
    }
    // A mode that was never flown proves nothing: it is not checked, never passed.
    let m = mode.filter(|_| spans.is_empty())?;
    Some(if f.modes.is_empty() { format!("The log gives no flight modes, so \"{m}\" cannot be found.") } else { format!("The vehicle was never in {m}{} in this log. {}", if whole { "" } else { " in flight" }, flown(&f.modes)) })
}

/// Why nobody can say how the flight began or went on, or that the last record of this channel is as it was written.
pub(crate) fn loose_end(f: &File, c: &Channel, whole: bool) -> Option<String> {
    // The last record may be cut, and it could change this signal: what it held is not known.
    let cut = f.cut.as_ref().filter(|k| k.touches(&c.from) || sources(&c.from).iter().any(|s| k.touches(s))).map(|k| {
        let mut why = k.why.clone();
        if let Some(first) = why.get(..1).map(str::to_uppercase) {
            why.replace_range(..1, &first);
        }
        format!("{why}. {}.", k.fix)
    });
    f.open_begin.clone().filter(|_| !whole).or_else(|| f.open_end.clone()).or(cut)
}

/// Whether this is the height of a rocket that was on its way down when the log ended, so that the log has its highest altitude: the
/// top is over 5 s before the end, and from there until 2 s before the end it was always higher than at the end. A second flight
/// that is on its way up is higher than the ground before it. A table that can be a drone's is no rocket's.
fn comes_down(f: &File, c: &Channel, top: f64) -> bool {
    let Some(last) = c.series.v.last() else { return false };
    let rocket = f.knows_air && (c.own_height || c.from.starts_with(crate::altimeter::HEIGHT));
    rocket && f.length - top > 5. && c.series.t.iter().zip(&c.series.v).filter(|(t, _)| **t >= top && **t < f.length - 2.).all(|(_, v)| v > last)
}

fn judge_one(l: &Limit, f: &File, c: &Channel, n: Option<&Numbers>, whole: bool, (spans, mode, allow): (&[Span], Option<&str>, Option<f64>)) -> Judged {
    let no = |v, why: String| (v, Answer::NotChecked(why), vec![]);
    if !c.why.is_empty() {
        return no(None, c.why.clone());
    }
    let of_signal;
    let l = match &c.unit {
        Some(u) if l.unit.is_empty() && !u.is_empty() && crate::joined::bare_zero(l) => {
            of_signal = Limit { unit: u.clone(), ..l.clone() };
            &of_signal
        }
        _ => l,
    };
    match &c.unit {
        Some(u) if *u == l.unit => {}
        None if l.unit.is_empty() => {}
        None => return no(None, "The log gives no unit for this signal. Write \"no unit\" after the number to check the raw value.".into()),
        Some(u) => return no(None, format!("The log has this signal {}, but the limit is {}.", in_unit(u), in_unit(&l.unit))),
    }
    if let Some(why) = no_time(f, whole, spans, mode) {
        return no(None, why);
    }
    // Numbers that the vehicle does not trust have words of their own.
    let not_trusted = || {
        let n = c.empty.iter().filter(|t| spans.iter().any(|p| **t >= p.from && **t <= p.to)).count();
        (n > 0 && !c.words.is_empty()).then(|| format!("{} for {:.1} s.", c.words, n as f64 * c.clocks.first().and_then(|t| step_of(t)).unwrap_or(0.)))
    };
    if let (None, Some(why)) = (n, not_trusted()) {
        return no(None, why);
    }
    let Some(n) = n else { return no(None, if whole { "No valid samples in this log." } else { "No valid samples in flight." }.into()) };
    let within = |v: f64| l.least.map_or(f64::INFINITY, |a| v - a).min(l.most.map_or(f64::INFINITY, |b| b - v));
    let pick = |n: &Numbers| match l.what {
        MAX => n.highest,
        MIN => n.lowest,
        MEAN => (n.mean, f64::NAN),
        // The sample that is the furthest beyond a limit, or else the closest to one.
        _ => if within(n.lowest.0) < within(n.highest.0) { n.lowest } else { n.highest },
    };
    let (value, at) = pick(n);
    let why = if c.unit.is_none() || c.doubt < 1e-4 { "It equals the limit within the resolution of the log.".into() } else { format!("The resolution of the log is {}.", crate::day_out::short(c.doubt, &l.unit)) };
    let mut answer = hold(value, c.doubt, l.least, l.most, &why);
    // A limit that may be crossed for some seconds: crossed only when one crossing lasts longer than that.
    let mut kept = None;
    if let (Some(allow), Answer::Crossed) = (allow, &answer) {
        let (least, most) = match l.what {
            MAX => (None, l.most),
            MIN => (l.least, None),
            _ => (l.least, l.most),
        };
        if l.what != MEAN {
            let all = crossings(c, spans, least, most);
            let cut = cut_short(c, spans, &all);
            let long: Vec<Crossing> = all.into_iter().filter(|x| x.to - x.from > allow).collect();
            if long.is_empty() {
                answer = if cut { Answer::NotChecked(CUT_SHORT.into()) } else { Answer::Held };
            }
            kept = Some(long);
        }
    }
    for o in &c.others {
        let other = Channel { series: o.series.clone(), ..Channel::default() };
        let Some(m) = measure(&other, spans, whole) else { continue };
        let v = pick(&m).0;
        let theirs = hold(v, c.doubt, l.least, l.most, &why);
        if theirs != answer && !matches!(answer, Answer::NotChecked(_)) {
            return no(Some((value, at)), format!("{} {}, which would change the result.", o.says, crate::day_out::beside(v, [l.least, l.most], &l.unit)));
        }
    }
    // Another way to know the same cannot undo what was crossed: a distance sensor measures to whatever lies below.
    for w in c.ways.iter().filter(|_| answer == Answer::Held) {
        if let (Beyond::Yes(long), Some(theirs)) = (w.beyond(l, spans), w.says(l, spans)) {
            let long = long.map_or(String::new(), |s| format!(", outside the limit for {s:.1} s"));
            return no(Some((value, at)), format!("The {} reads {theirs}{long}, the autopilot {}. The log does not show which is right.", w.name, crate::day_out::beside(value, [l.least, l.most], &l.unit)));
        }
    }
    let frozen = c.still.iter().find(|a| shared((a.0, a.1), spans) >= 10.);
    let missing = if c.twice > 0 {
        Some(format!("{} samples have the same timestamp as the one before but a different value, so they were not read.", c.twice))
    } else if n.lost > 0 {
        Some(not_trusted().unwrap_or_else(|| format!("{} of {} samples are invalid (NaN).", n.lost, n.lost + n.samples)))
    } else if let Some((t, long)) = n.hole {
        Some(format!("{} has a gap of {long:.1} s starting at {t:.1} s.", if c.clocks.len() > 1 { "One of the sensors" } else { "The signal" }))
    } else if let Some((a, b, v)) = frozen {
        Some(format!("{} did not change from {a:.1} s to {b:.1} s, while other signals did. It stayed at {}. The sensor may have stopped.", if c.clocks.len() > 1 { "One of the sensors" } else { "The signal" }, crate::day_out::short(*v, &l.unit)))
    } else {
        // Only that end is forgiven, and not a file that may be cut or is damaged.
        let topped = l.least.is_none() && (l.what == MAX || l.what == ALL) && kept.is_none() && f.cut.is_none()
            && f.open_end.as_ref().is_some_and(|w| w.starts_with("The log ends in flight")) && comes_down(f, c, n.highest.1);
        loose_end(f, c, whole).filter(|_| !topped)
    };
    // What was not logged can only make the highest higher and the lowest lower. An answer that this cannot change stands.
    let sure = match (l.what, &answer) {
        (_, Answer::NotChecked(_)) => true,
        (ALL, a) => *a == Answer::Crossed,
        (MAX, Answer::Crossed) => l.most.is_some_and(|m| value > m),
        (MAX, Answer::Held) => l.most.is_none(),
        (MIN, Answer::Crossed) => l.least.is_some_and(|m| value < m),
        (MIN, Answer::Held) => l.least.is_none(),
        _ => false,
    };
    let at = Some((value, at));
    if let Some(why) = missing.filter(|_| !sure) {
        return no(at, why);
    }
    let over = match (l.what, &answer, kept) {
        (_, Answer::Crossed, Some(long)) => long,
        (ALL, Answer::Crossed, _) => crossings(c, spans, l.least, l.most),
        (MAX, Answer::Crossed, _) => crossings(c, spans, None, l.most),
        (MIN, Answer::Crossed, _) => crossings(c, spans, l.least, None),
        _ => vec![],
    };
    (at, answer, over)
}

/// The modes of a log by their names, for a limit that names another one.
fn flown(modes: &[Span]) -> String {
    let mut names: Vec<&str> = vec![];
    for m in modes {
        if !names.contains(&m.name.as_str()) {
            names.push(&m.name);
        }
    }
    format!("Its modes are: {}.", names.join(", "))
}

fn in_unit(u: &str) -> String {
    if u.is_empty() { "without a unit".into() } else { format!("in {u}") }
}

/// Reads every log of a folder and holds it against the limits.
pub fn day(folder: &Path, limits: (Limits, bool)) -> Result<Day, String> {
    let mut l = list(folder)?;
    let mut d = Day::new(folder, &mut l, limits.1);
    let ask = asked(&limits.0);
    for (p, n) in &l.logs {
        let f = open(p, n, &ask);
        let n = f.numbers(d.whole);
        d.put(None, f, (n, d.whole));
    }
    d.hold(limits);
    Ok(d)
}

impl Day {
    /// An empty one, with what was left out of the folder.
    pub fn new(folder: &Path, l: &mut Listing, whole: bool) -> Day {
        let book = match std::fs::read_to_string(folder.join("vehicle.toml")) {
            Ok(t) => Some(crate::vehicle::Book::read(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(Err(e.to_string())),
        };
        Day { whole, book, review: crate::marks::load(folder), folder: folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), others: std::mem::take(&mut l.others), skipped: std::mem::take(&mut l.skipped), ..Day::default() }
    }

    /// The log that this one is a copy of, byte for byte.
    pub fn copy_of(&self, i: usize) -> Option<usize> {
        let f = &self.files[i];
        (0..i).find(|k| f.refused.is_none() && self.files[*k].refused.is_none() && self.files[*k].sha256 == f.sha256)
    }

    /// Everything that has to be said of one log beside its answers.
    pub fn notes(&self, i: usize) -> Vec<String> {
        let f = &self.files[i];
        let copy = self.copy_of(i).map(|k| format!("This is the same file as {}, so it is counted once.", self.files[k].name));
        copy.into_iter().chain(f.open_begin.clone()).chain(f.open_end.clone()).chain(self.hints.get(i).into_iter().flatten().cloned()).chain(f.notes.iter().cloned()).collect()
    }

    /// Takes a log in, or puts it in the place of the same one read before. Its numbers come with it, and what they were
    /// measured over, so that the work can be done elsewhere.
    pub fn put(&mut self, at: Option<usize>, f: File, (numbers, whole): (Vec<Option<Numbers>>, bool)) {
        let numbers = if whole == self.whole { numbers } else { f.numbers(self.whole) };
        match at {
            Some(i) => (self.files[i], self.numbers[i]) = (f, numbers),
            None => {
                self.files.push(f);
                self.numbers.push(numbers);
            }
        }
    }

    pub fn count(&self, f: impl Fn(&Answer) -> bool) -> usize {
        self.verdicts.iter().filter(|v| f(&v.answer)).count()
    }

    pub fn crossed(&self) -> usize {
        self.count(|a| *a == Answer::Crossed)
    }

    pub fn open(&self) -> usize {
        self.count(|a| matches!(a, Answer::NotChecked(_)))
    }

    pub fn refused(&self) -> usize {
        self.files.iter().filter(|f| f.refused.is_some()).count()
    }

    pub fn exit(&self) -> i32 {
        // A log with a kind of message that could not be read was not read whole, also when no limit asked about it.
        let part = self.files.iter().filter(|f| !f.skipped.is_empty()).count();
        if self.crossed() > 0 { 3 } else if self.open() + self.refused() + part + self.skipped.len() + self.unread.len() > 0 { 5 } else { 0 }
    }

    /// Logs that have a signal which these limits ask for, and that was not kept when they were read.
    pub fn to_read_again(&self, l: &Limits) -> Vec<usize> {
        let ask = asked(l);
        (0..self.files.len()).filter(|i| {
            let f = &self.files[*i];
            f.signals.iter().any(|s| ask.iter().any(|a| named(a, s)) && !f.channels.iter().any(|c| c.name == *s))
        }).collect()
    }

    /// Holds what was measured against these limits, in place of those before.
    /// The times a verdict was judged over: in the air or the whole log, and in its mode when its limit names one.
    pub fn spans_of(&self, v: &Verdict) -> Vec<Span> {
        let Some(f) = v.file.map(|i| &self.files[i]) else { return vec![] };
        match mode_and_time(&self.limits.all[v.limit]).0 {
            Some(m) => in_mode(&f.spans(self.whole), &f.modes, &m),
            None => f.spans(self.whole),
        }
    }

    /// What was measured for a verdict, over the times it was judged over.
    pub fn numbers_of(&self, v: &Verdict) -> Option<Numbers> {
        let (i, j) = (v.file?, v.channel?);
        match mode_and_time(&self.limits.all[v.limit]).0 {
            Some(_) => measure(self.files[i].channels.get(j)?, &self.spans_of(v), self.files[i].all(self.whole)),
            None => self.numbers[i][j],
        }
    }

    pub fn hold(&mut self, (limits, whole): (Limits, bool)) {
        // What was worked out for the limits before is not of the log. It stands behind the channels that are.
        for (f, n) in self.files.iter_mut().zip(&mut self.numbers) {
            let own = f.channels.iter().take_while(|c| !c.made).count();
            f.channels.truncate(own);
            n.truncate(own);
        }
        if whole != self.whole {
            self.numbers = self.files.iter().map(|f| f.numbers(whole)).collect();
        }
        (self.limits, self.whole) = (limits, whole);
        let mut out = vec![];
        // The curves of formulas and joined conditions, with the place of their log.
        let mut made: Vec<(usize, Channel)> = vec![];
        let mut trends = vec![];
        for (k, l) in self.limits.all.iter().enumerate() {
            let none = |file, why: String| Verdict { limit: k, file, channel: None, value: None, at: None, answer: Answer::NotChecked(why), crossings: vec![] };
            let fitting: Vec<usize> = (0..self.files.len()).filter(|i| l.file.as_ref().is_none_or(|p| {
                let n = &self.files[*i].name;
                fits(p, n) || fits(p, n.rsplit(['/', '\\']).next().unwrap_or(n))
            })).collect();
            let read: Vec<usize> = fitting.iter().copied().filter(|i| self.files[*i].refused.is_none()).collect();
            if read.is_empty() {
                let why = if fitting.is_empty() { "No log matches this name." } else { "The log for this limit was not read." };
                out.push(none(None, why.into()));
                continue;
            }
            if crate::trends::is(&l.text) {
                for (t, answer) in crate::trends::judge(self, k, l, &fitting) {
                    if let Some((value, answer)) = answer {
                        out.push(Verdict { limit: k, file: None, channel: Some(trends.len()), value, at: None, answer, crossings: vec![] });
                    }
                    trends.push(t);
                }
                continue;
            }
            // A column of a table can have a whole formula for its name, "temp - motor". Then that column is meant.
            let column = |i: &usize| self.files[*i].channels.iter().any(|c| c.from == c.name && c.name.split_once(", ").map_or(c.name.as_str(), |(n, _)| n).eq_ignore_ascii_case(&l.of));
            if let Some(rule) = crate::joined::rule(l).filter(|r| !(r.is_value() && read.iter().any(column))) {
                let missing = |n: &str| if self.files.iter().any(|f| f.signals.iter().any(|s| named(n, s))) { String::new() } else { hint(&l.text, n).map_or_else(|| self.near(n), |h| format!(" {h}.")) };
                for i in read {
                    let f = &self.files[i];
                    let whole = f.all(whole);
                    let (mode, allow) = mode_and_time(l);
                    let spans = match &mode { Some(m) => in_mode(&f.spans(whole), &f.modes, m), None => f.spans(whole) };
                    for ((value, answer, crossings), c) in crate::joined::judge(l, &rule, f, whole, (&spans, mode.as_deref(), allow), &missing) {
                        let channel = c.map(|c| {
                            let at = f.channels.len() + made.iter().filter(|m| m.0 == i).count();
                            made.push((i, c));
                            at
                        });
                        out.push(Verdict { limit: k, file: Some(i), channel, value: value.map(|v| v.0), at: value.map(|v| v.1).filter(|t| t.is_finite()), answer, crossings });
                    }
                }
                continue;
            }
            // The limit may be for some of the logs only, and another log may have the signal.
            let elsewhere = |read: &[usize]| match read {
                [one] => format!("{} has no signal with this name. Another log in the folder has one.", self.files[*one].name),
                _ => "No log of this limit has a signal with this name. Another log in the folder has one.".into(),
            };
            // A name that no log of the limit has and that can mean a channel of Pilot's: "Voltage", "Speed", "Max altitude".
            let stand_in = match self.instead(l, &read) {
                Some(Err(why)) => {
                    let other = self.files.iter().any(|f| f.signals.iter().any(|s| named(&l.of, s)));
                    out.push(none(None, format!("{} {why}.", if other { elsewhere(&read) } else { "No log has a signal with this name.".into() })));
                    continue;
                }
                Some(Ok(new)) => Some(new),
                None => None,
            };
            let l = stand_in.as_ref().unwrap_or(l);
            let common = plain_name(&l.of);
            let of = |c: &Channel| match (common, c.from == c.name) { (Some(n), raw) => !raw && kind(&c.name) == n, (None, true) => named(&l.of, &c.name), (None, false) => meant(&l.of, &c.name) };
            let has = |i: usize| self.files[i].signals.iter().any(|s| named(&l.of, s)) || self.files[i].channels.iter().any(|c| c.from != c.name && meant(&l.of, &c.name));
            if common.is_none() && !read.iter().any(|i| has(*i)) {
                let why = if (0..self.files.len()).any(has) { elsewhere(&read) } else { format!("No log has a signal with this name.{}", self.near(&l.of)) };
                out.push(none(None, why));
                continue;
            }
            for i in read {
                let f = &self.files[i];
                let whole = f.all(whole);
                let before = out.len();
                // The log's own column of that name goes first, and a note says which one it was.
                let own = common.is_some_and(|n| !same_name(&l.of, &self::before(n))) && f.channels.iter().any(|c| c.from == c.name && named(&l.of, &c.name));
                let (mode, allow) = mode_and_time(l);
                let spans = match &mode { Some(m) => in_mode(&f.spans(whole), &f.modes, m), None => f.spans(whole) };
                for (j, c) in f.channels.iter().enumerate().filter(|(_, c)| if own { c.from == c.name && named(&l.of, &c.name) } else { of(c) }) {
                    // In one mode only, the numbers are measured over its times.
                    let only = mode.as_ref().map(|_| measure(c, &spans, whole));
                    let n = match &only { Some(m) => m.as_ref(), None => self.numbers[i][j].as_ref() };
                    let (value, answer, crossings) = judge(l, f, c, n, whole, (&spans, mode.as_deref(), allow));
                    out.push(Verdict { limit: k, file: Some(i), channel: Some(j), value: value.map(|v| v.0), at: value.map(|v| v.1).filter(|t| t.is_finite()), answer, crossings });
                }
                if out.len() == before {
                    out.push(none(Some(i), if has(i) { "This signal is still being read." } else { "The log has no such signal." }.into()));
                }
            }
        }
        // One rule for a log with a part that could not be read: what held may have leaned on that part, so it is not a
        // pass. What crossed stays crossed, whatever the part held. Page, workbook and command line all read this answer.
        for v in &mut out {
            if let (Some(i), Answer::Held) = (v.file, &v.answer) {
                if !self.files[i].skipped.is_empty() {
                    v.answer = Answer::NotChecked(format!("a part of the log could not be read: {}", self.files[i].skipped.join("; ")));
                }
            }
        }
        // A signal that is missing may be missing because its kind of message was skipped: the answer says so.
        for v in &mut out {
            if let Answer::NotChecked(w) = &mut v.answer {
                if w.starts_with("The log has no") || w.starts_with("No log has a signal") {
                    let all: Vec<&String> = match v.file { Some(i) => self.files[i].skipped.iter().collect(), None => self.files.iter().flat_map(|f| &f.skipped).collect() };
                    if !all.is_empty() {
                        w.push_str(&format!(" Not read from this log: {}.", all.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; ")));
                    }
                }
            }
        }
        for (i, c) in made {
            let f = &mut self.files[i];
            self.numbers[i].push(measure(&c, &f.spans(whole), f.all(whole)));
            f.channels.push(c);
        }
        self.hints = (0..self.files.len()).map(|i| self.left_out(i, &out)).collect();
        self.verdicts = out;
        self.trends = trends;
    }

    /// A limit on one signal by its name holds that one only. Where the log has the same of another sensor or core, and
    /// no limit asks for it, that is said.
    fn left_out(&self, i: usize, verdicts: &[Verdict]) -> Vec<String> {
        let split = |n: &str| n.split_once('.').map(|(t, f)| (t.rsplit_once('_').filter(|(_, k)| k.parse::<u32>().is_ok()).map_or(t, |(t, _)| t).to_string(), f.to_string()));
        let f = &self.files[i];
        let judged: Vec<&str> = verdicts.iter().filter(|v| v.file == Some(i)).filter_map(|v| Some(f.channels.get(v.channel?)?.name.as_str())).collect();
        let mut out: Vec<String> = vec![];
        for n in &judged {
            if let Some(p) = plain_name(n).filter(|_| f.channels.iter().any(|c| c.name == **n && c.from == c.name)) {
                let say = format!("The limit on {p} was checked against the log's own column \"{n}\"{}.", if p == "Altitude" { ", not against altitude above takeoff" } else { "" });
                if !out.contains(&say) { out.push(say) }
            }
            let Some(own) = split(n) else { continue };
            let more: Vec<&str> = f.signals.iter().map(String::as_str).filter(|s| s != n && !judged.contains(s) && split(s).as_ref() == Some(&own)).collect();
            if !more.is_empty() {
                let say = format!("The limit on {n} covers this signal only. The log also has {}. Use {}*.{} to check all of them.", more.join(", "), own.0, own.1);
                if !out.contains(&say) { out.push(say) }
            }
        }
        out
    }

    /// What stands for a name that no log of the limit has and that can mean a channel of Pilot's. "Voltage" is the battery
    /// voltage when each of them has one battery and the limit cannot be one for a cell. For any other it is the line to write: a guess
    /// could pass a limit that was meant for something else.
    fn instead(&self, l: &Limit, read: &[usize]) -> Option<Result<Limit, String>> {
        let own = like(&l.of).filter(|_| plain_name(&l.of).is_none())?.0;
        let files: Vec<&File> = read.iter().map(|i| &self.files[*i]).collect();
        let of_kind = |f: &File| f.channels.iter().filter(|c| c.from != c.name && kind(&c.name) == own).count();
        let usable = files.iter().any(|f| f.channels.iter().any(|c| c.from != c.name && kind(&c.name) == own && c.why.is_empty()));
        // A column "Voltage (V)" is called Voltage too.
        let taken = |f: &&File| f.signals.iter().any(|s| named(&l.of, s.split(['(', '[']).next().unwrap_or(s).trim_end()));
        if !usable || files.iter().any(taken) {
            return None;
        }
        let whole_battery = l.unit == "V" && l.least.iter().chain(&l.most).all(|v| *v >= LEAST_BATTERY);
        if l.of.eq_ignore_ascii_case("voltage") && whole_battery && files.iter().all(|f| of_kind(f) == 1) {
            return Some(Ok(Limit { of: own.into(), ..l.clone() }));
        }
        hint(&l.text, &l.of).map(Err)
    }

    /// Signals with a name like this one, to help after a slip of the pen.
    pub(crate) fn near(&self, of: &str) -> String {
        let last = of.rsplit('.').next().unwrap_or(of).replace('*', "").to_lowercase();
        if last.len() < 2 {
            return String::new();
        }
        let like: std::collections::BTreeSet<&str> = self.files.iter().flat_map(|f| &f.signals).filter(|s| s.to_lowercase().contains(&last)).map(String::as_str).collect();
        if !like.is_empty() {
            return format!(" Similar names: {}.", like.into_iter().take(4).collect::<Vec<_>>().join("; "));
        }
        let all: std::collections::BTreeSet<&str> = self.files.iter().flat_map(|f| &f.signals).map(String::as_str).collect();
        let more = if all.len() > 8 { format!(", and {} more", all.len() - 8) } else { String::new() };
        if all.is_empty() { String::new() } else { format!(" The names are: {}{more}.", all.into_iter().take(8).collect::<Vec<_>>().join("; ")) }
    }
}

#[cfg(test)]
mod one_good_sample {
    use super::*;

    /// A second sensor that is out for 0.7 s, in for one sample and out for 0.7 s was out for 1.4 s.
    #[test]
    fn does_not_end_what_another_sensor_saw() {
        let l = limits("volts max <= 30 V").unwrap().0.all.remove(0);
        let t: Vec<f64> = (0..100).map(|i| f64::from(i) / 10.).collect();
        let v = (0..100).map(|i| if (20..28).contains(&i) || (29..37).contains(&i) { 40. } else { 20. }).collect();
        let w = Way { name: "other", series: Series { t, v }, margin: Some(0.5), all: true, why: String::new() };
        let spans = [Span { from: 0., to: 9.9, name: "Log".into() }];
        assert!(matches!(w.beyond(&l, &spans), Beyond::Yes(Some(long)) if long > 1.5), "{:?}", w.beyond(&l, &spans));
    }
}
