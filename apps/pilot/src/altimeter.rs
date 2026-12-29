//! The tables that altimeters and flight computers of rockets write: AltOS (Altus Metrum), Blue Raven (Featherweight),
//! Eggtimer, StratoLogger (PerfectFlite), the export of OpenRocket, and a plain table of time and height.
//!
//! Each has its own names and units. Here they become the same few curves in metres and seconds. What the file does not
//! say is told as a message and never guessed in silence.

use std::collections::BTreeMap;

use crate::log::{Cut, FlightLog, Message, ReadError, Series};

/// The curves that all of them share.
pub const HEIGHT: &str = "height, m";
pub const UP: &str = "speed up, m/s";
pub const PUSH: &str = "acceleration, m/s²";
pub const FELT: &str = "acceleration felt, m/s²";
/// The mark of such a log in [`FlightLog::stack`].
pub const STACK: &str = "Rocket";
/// Who wrote a table of time and height that no known altimeter wrote. A drone's table can look the same.
pub(crate) const TABLE: &str = "a table";

const G: f64 = 9.80665;
const FOOT: f64 = 0.3048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Maker {
    AltOs,
    BlueRaven,
    Eggtimer,
    PerfectFlite,
    OpenRocket,
    Plain,
}

impl Maker {
    fn name(self) -> &'static str {
        match self {
            Maker::AltOs => "AltOS (Altus Metrum)",
            Maker::BlueRaven => "Blue Raven (Featherweight)",
            Maker::Eggtimer => "Eggtimer",
            Maker::PerfectFlite => "PerfectFlite",
            Maker::OpenRocket => "OpenRocket, a simulation",
            Maker::Plain => TABLE,
        }
    }

    /// Whether its heights count from the pad.
    fn from_pad(self) -> bool {
        self != Maker::Plain
    }

    fn feet(self) -> bool {
        matches!(self, Maker::BlueRaven | Maker::Eggtimer | Maker::PerfectFlite)
    }
}

/// A column's name in small words, and the unit it names.
pub(crate) fn split_name(raw: &str) -> (String, String) {
    let s = raw.trim().trim_matches(|c| c == '"' || c == '#').trim().to_lowercase();
    let mut unit = String::new();
    let mut name = s.clone();
    for (a, b) in [('(', ')'), ('[', ']')] {
        if let (Some(i), Some(j)) = (s.rfind(a), s.rfind(b)) {
            if i < j && i > 0 {
                unit = s[i + 1..j].trim().to_string();
                name = s[..i].to_string();
                break;
            }
        }
    }
    let name = name.replace(|c: char| !c.is_alphanumeric(), " ");
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if unit.is_empty() {
        for (end, u) in [(&["m", "s2"][..], "m/s²"), (&["m", "s"], "m/s"), (&["ft", "s"], "ft/s"), (&["mps"], "m/s"), (&["fps"], "ft/s"), (&["ft"], "ft"), (&["feet"], "ft"), (&["m"], "m"), (&["g"], "g"), (&["ms"], "ms"), (&["us"], "us"), (&["s"], "s"), (&["pa"], "pa"), (&["hpa"], "hpa")] {
            if words.len() > end.len() && words.ends_with(end) {
                unit = u.into();
                words.truncate(words.len() - end.len());
                break;
            }
        }
    }
    (words.join(" "), unit)
}

/// What a unit measures, and what one of it is in our units: metres, m/s, m/s², seconds. `None` when it is not known.
fn known(unit: &str) -> Option<(&'static str, f64)> {
    // "ft AGL", "m MSL", "feet above ground level": where it counts from is no part of the unit.
    let mut u = unit.replace('\u{200b}', "").to_lowercase();
    for datum in ["above ground level", "above sea level", "amsl", "agl", "msl", "asl"] {
        if let Some(rest) = u.strip_suffix(datum).filter(|r| r.is_empty() || r.ends_with([' ', ',', '_', '-'])) {
            u = rest.trim_end_matches([' ', ',', '_', '-']).to_string();
            break;
        }
    }
    let mut u = u.replace(' ', "").trim_end_matches('.').to_string();
    // One of it is the same unit as more of it, in both spellings.
    if u.ends_with("ter") || u.ends_with("tre") {
        u.push('s');
    }
    Some(match u.as_str() {
        "m" | "meters" | "metres" => ("height", 1.),
        "ft" | "foot" | "feet" | "feetagl" => ("height", FOOT),
        "km" => ("height", 1e3),
        "m/s" | "m/sec" | "mps" => ("speed", 1.),
        "ft/s" | "fps" | "ft/sec" => ("speed", FOOT),
        "mph" => ("speed", 0.44704),
        "km/h" => ("speed", 1. / 3.6),
        "kn" | "kt" | "kts" | "knot" | "knots" => ("speed", 1852. / 3600.),
        "m/s²" | "m/s^2" | "m/s2" | "m/s/s" | "m/sec²" | "m/sec^2" | "m/sec2" => ("acceleration", 1.),
        "ft/s²" | "ft/s^2" | "ft/s2" | "ft/sec²" | "ft/sec^2" | "ft/sec2" => ("acceleration", FOOT),
        "g" | "gs" | "gee" => ("acceleration", G),
        "s" | "sec" | "secs" | "second" | "seconds" => ("time", 1.),
        "ms" | "msec" | "millis" | "millisecond" | "milliseconds" => ("time", 1e-3),
        "us" | "µs" | "μs" | "usec" | "micros" | "microsecond" | "microseconds" => ("time", 1e-6),
        "ns" | "nanosecond" | "nanoseconds" => ("time", 1e-9),
        _ => return None,
    })
}

/// What one of that unit is in our units, whatever it measures.
fn size(unit: &str) -> Option<f64> {
    known(unit).map(|k| k.1)
}

const TIMES: &[&str] = &["flight time", "time", "t", "seconds", "timestamp", "elapsed time", "time since launch"];
const HEIGHTS: &[&str] = &["height", "baro altitude agl", "altitude agl", "altitude above ground level", "agl", "altitude", "alt", "baro altitude", "height above ground"];
const SPEEDS: &[&str] = &["velocity up", "vertical velocity", "speed", "velocity", "fveloc", "veloc", "vertical speed", "climb"];
const PUSHES: &[&str] = &["vertical acceleration", "acceleration", "accel", "axial acceleration"];

/// The cells of one line. A cell in quotes may hold the separator, and a quote opens only at the start of a cell: 5" is a
/// length. None when a quote is not closed on the line.
fn cells(line: &str, sep: char) -> Option<Vec<&str>> {
    let (mut out, mut from, mut inside, mut quoted) = (vec![], 0, false, false);
    for (i, c) in line.char_indices() {
        if c == '"' && (quoted || line[from..i].trim().is_empty()) {
            (inside, quoted) = (!inside, true);
        } else if c == sep && !inside {
            out.push(&line[from..i]);
            (from, quoted) = (i + c.len_utf8(), false);
        }
    }
    out.push(&line[from..]);
    (!inside).then(|| out.into_iter().map(|c| c.trim().trim_matches('"').trim()).collect())
}

/// The line that names the columns, what wrote it, and what divides the cells.
fn header(lines: &[&str]) -> Option<(usize, Vec<String>, Maker, char)> {
    let first = lines.iter().find(|l| !l.trim().is_empty())?.to_lowercase();
    let flite = first.contains("perfectflite") || first.contains("stratologger");
    for (i, l) in lines.iter().enumerate().take(200) {
        let mut one = l.trim().trim_start_matches('#').trim();
        // "Data: (Time, Altitude, Velocity, Temperature (C), Voltage)"
        if let Some(d) = one.strip_prefix("Data:") {
            let d = d.trim();
            one = d.strip_prefix('(').and_then(|d| d.strip_suffix(')')).unwrap_or(d);
        }
        let sep = [',', ';', '\t'].into_iter().max_by_key(|s| one.matches(*s).count())?;
        let Some(names) = cells(one, sep) else { continue };
        let names: Vec<String> = names.into_iter().map(String::from).collect();
        if names.len() < 2 || names.iter().any(|n| n.parse::<f64>().is_ok()) {
            continue;
        }
        let words: Vec<String> = names.iter().map(|n| split_name(n).0).collect();
        let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
        // The high-rate file of a Blue Raven has no height. "Flight time" makes it one: a time and an accelerometer alone are a
        // table of signals, such as a vibration that was recorded.
        if !has(TIMES) || !(has(HEIGHTS) || words.iter().any(|w| w == "accel x") && words.iter().any(|w| w == "flight time")) {
            continue;
        }
        let maker = if flite {
            Maker::PerfectFlite
        } else if words.iter().any(|w| w == "flight time") && words.iter().any(|w| w == "baro altitude agl" || w == "accel x") {
            Maker::BlueRaven
        } else if has(&["state name"]) && has(&["height"]) {
            Maker::AltOs
        } else if words.iter().any(|w| w == "falt") {
            Maker::Eggtimer
        } else if l.trim_start().starts_with('#') && has(&["vertical velocity"]) {
            Maker::OpenRocket
        } else {
            Maker::Plain
        };
        return Some((i, names, maker, sep));
    }
    None
}

/// Whether it has a row of names with a time and a height, as the tables of altimeters have.
pub fn has_header(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().take(200).collect();
    header(&lines).is_some()
}

/// Whether a known altimeter, flight computer or simulation wrote it.
pub fn knows(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().take(200).collect();
    header(&lines).is_some_and(|h| h.2 != Maker::Plain)
}

/// The height in a plain table: the column's name, what one of its unit is in metres, and whether the name says so.
pub fn height_in(log: &FlightLog) -> Option<(String, f64, bool)> {
    let named: Vec<(&String, (String, String))> = log.signals.keys().map(|k| (k, split_name(k))).collect();
    let (k, (_, own)) = HEIGHTS.iter().find_map(|w| named.iter().find(|(_, (n, _))| n == w))?;
    // The unit can also stand in the line under the names.
    let unit = if own.is_empty() { log.units.get(*k).map_or("", String::as_str) } else { own.as_str() };
    // A unit that it names and that is no known length is not taken for metres: the table stays a table.
    let one = known(unit).filter(|k| k.0 == "height").map(|k| k.1);
    if !unit.is_empty() && one.is_none() {
        return None;
    }
    Some((k.to_string(), one.unwrap_or(1.), one.is_some()))
}

/// How many cells most of the rows have.
fn usual_width(rows: &[Vec<&str>]) -> usize {
    let mut count: BTreeMap<usize, usize> = BTreeMap::new();
    rows.iter().for_each(|r| *count.entry(r.len()).or_default() += 1);
    count.into_iter().max_by_key(|c| c.1).map_or(0, |c| c.0)
}

fn number(c: &str) -> Option<f64> {
    match c {
        "YES" | "TRUE" | "Yes" | "True" | "true" => return Some(1.),
        "NO" | "FALSE" | "No" | "False" | "false" => return Some(0.),
        _ => {}
    }
    // A chip writes the largest number it has when it knows nothing.
    c.parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 2e9)
}

/// Whether a cell says that there is no value: it is empty, or it has a mark for that, such as NA or ---.
fn is_hole(c: &str) -> bool {
    c.chars().all(|c| matches!(c, '-' | '*' | '?' | '.' | '_')) || ["na", "n/a", "#n/a", "null", "none", "nil"].iter().any(|w| c.eq_ignore_ascii_case(w))
}

/// Whether a cell can be a unit. A digit stands in one only as a power, as in m/s2, m/s^2 and s-1, or as the 1 in 1/s.
fn is_unit(c: &str) -> bool {
    let mut before = ' ';
    !c.starts_with(['-', '+', '.']) && c.strip_prefix("1/").unwrap_or(c).chars().all(|x| {
        let fits = !x.is_ascii_digit() || matches!(x, '1'..='4') && (before.is_alphabetic() || matches!(before, '^' | '-'));
        before = x;
        fits
    })
}

/// The cells of the line right under the names, when it holds the units: a unit of time stands in the time column and no
/// cell is a measurement, or every cell is a unit or empty and one of them is known. A 1 is the unit of what has none.
fn units_row(row: &[&str], time: usize) -> Option<Vec<String>> {
    let units: Vec<String> = row.iter().map(|c| c.trim_matches(|b| matches!(b, '(' | ')' | '[' | ']')).trim().to_string()).collect();
    let clock = crate::csv_log::per_second(units.get(time)?).is_some() && row.iter().all(|c| number(c).is_none_or(|v| v == 1.));
    let words = row.len() > 1 && units.iter().all(|u| is_hole(u) || u.as_str() == "1" || is_unit(u)) && units.iter().any(|u| size(u).is_some() || crate::day::unit(u).is_some());
    (clock || words).then_some(units)
}

/// Whether a line that is no row is only a note, such as "Landed" or "200 samples", or the names once more. Everything else
/// was a row: numbers with a decimal comma, with a different separator, or with their units in the cells, or a word in each cell.
fn is_note(row: &[&str], names: &[String]) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    if row.iter().any(|c| number(c).is_some()) {
        return false;
    }
    if row.iter().eq(names) {
        return true;
    }
    // "ERR,ERR,ERR,ERR" under four names, with or without a separator at its end, and "#N/A,,,".
    let filled = row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
    if filled == names.len() && row[..filled].iter().all(|c| !c.is_empty()) || row.len() > 1 && row[0].eq_ignore_ascii_case("#N/A") {
        return false;
    }
    if !row.iter().any(|c| c.contains(digit)) {
        return true;
    }
    let &[one] = row else { return false };
    let begins = one.trim_start_matches(['+', '-', '.', '"']).starts_with(digit);
    let other = [',', ';', '\t', '|'];
    if one.contains(other) {
        // "Landed at 19.9 s, all well" is a note. "9.95 s; 500 m" is a row, and so are "x; 500" and "x;500".
        return one.contains(' ') && !begins && !one.split(other).any(|c| c.trim().parse::<f64>().is_ok());
    }
    // "200 samples" and "2026-12-25 14:03" are notes. "9.95 500 85" is a row.
    if one.contains(' ') { !one.split_whitespace().all(|w| is_hole(w) || w.parse::<f64>().is_ok()) } else { !begins }
}

pub fn read(text: &str) -> Result<FlightLog, ReadError> {
    let lines: Vec<&str> = text.lines().collect();
    let Some((at, names, maker, sep)) = header(&lines) else {
        return Err(ReadError::new("bad_format", "it has no header row with a time column and an altitude column"));
    };
    let mut named: Vec<(String, String)> = names.iter().map(|n| split_name(n)).collect();
    let pick = |list: &[&str]| list.iter().find_map(|w| named.iter().position(|(n, _)| n == w));
    let time = pick(TIMES).ok_or_else(|| ReadError::new("no_time", "no time column"))?;
    let Some(high) = pick(HEIGHTS) else {
        return Err(ReadError::new("bad_format", "this file has no altitude. A Blue Raven writes two files. Open the low-rate one, which has the barometer"));
    };
    let (speed, push) = (pick(SPEEDS), pick(PUSHES));
    // A line with a quote that is not closed is one cell, so it is no whole row.
    let (mut numbers, mut rows): (Vec<usize>, Vec<Vec<&str>>) = lines.iter().enumerate().skip(at + 1).filter(|(_, l)| !l.trim().is_empty() && !crate::csv_log::is_comment(l.trim_start())).map(|(n, l)| (n + 1, cells(l, sep).unwrap_or_else(|| vec![l.trim()]))).unzip();
    // The units can stand in a line of their own under the names. What is in feet there is not read as metres. And what stands
    // there for the time, when it is no unit of time that Pilot knows.
    let mut other_time: Option<String> = None;
    let mut under: Vec<&str> = vec![];
    if let Some(units) = rows.first().filter(|r| !r.iter().eq(&names)).and_then(|r| units_row(r, time)) {
        under = rows.remove(0);
        let line = numbers.remove(0);
        for (i, u) in units.iter().enumerate().take(names.len()).filter(|(_, u)| !is_hole(u) && u.as_str() != "1") {
            let other_size = [Some(time), Some(high), speed, push].contains(&Some(i)) && size(&named[i].1).zip(size(u)).is_some_and(|(a, b)| a != b);
            if other_size || i != time && crate::csv_log::contradicts(&names[i], u).is_some() {
                return Err(ReadError::new("no_unit", format!("line {line} gives the unit {u} for the column {:?}, and its name says a different unit, so nothing is read. Correct one of them", names[i])));
            }
            if i == time && crate::csv_log::per_second(u).is_none() {
                // Minutes, or a unit of something else: that the numbers are seconds is then no guess to make.
                if crate::day::unit(u).is_some() || ["min", "mins", "minute", "minutes", "h", "hr", "hrs", "hour", "hours"].contains(&u.to_lowercase().trim_end_matches('.')) {
                    return Err(ReadError::new("no_unit", format!("line {line} gives the unit {u} for the time column {:?}, and Pilot reads a time in s, ms, us or ns, so nothing is read", names[i])));
                }
                other_time = Some(u.clone());
            } else if named[i].1.is_empty() {
                named[i].1 = u.clone();
            }
        }
    }

    let mut log = FlightLog { stack: STACK, ..FlightLog::default() };
    log.info.insert("firmware".into(), maker.name().into());
    log.info.insert("heights".into(), if maker.from_pad() { "pad".into() } else { "sea or pad".into() });
    let mut said: Vec<Message> = vec![];
    let mut note = |text: String| said.push(Message { t: f64::NAN, level: 5, text });

    // "Speed (ms)" can be m/s, and a millisecond is no speed. Such a column keeps its own name, and the rest of the table is read.
    let mut fits = |at: Option<usize>, what: &str| at.filter(|i| {
        let other = known(&named[*i].1).is_some_and(|k| k.0 != what);
        if other {
            note(format!("The column {:?} was not read as the {what}, because its unit is not one of {what}.", names[*i]));
        }
        !other
    });
    let (speed, push) = (fits(speed, "speed"), fits(push, "acceleration"));

    let usual = if maker.feet() { FOOT } else { 1. };
    let mut unit_of = |i: usize, what: &str| {
        let u = &named[i].1;
        match known(u).filter(|k| k.0 == what) {
            Some((_, s)) => Ok(s),
            // A unit that is named and not known is never taken for metres.
            None if !u.is_empty() => Err(ReadError::new("unsupported", format!("the {what} is in \"{u}\", a unit that Pilot does not know"))),
            None => {
                if maker == Maker::Plain {
                    note(format!("The file gives no unit for its {what}. Used as {}.", if what == "height" { "meters" } else { "meters and seconds" }));
                }
                Ok(usual)
            }
        }
    };
    let scale_h = unit_of(high, "height")?;
    let scale_v = speed.map(|i| unit_of(i, "speed")).transpose()?;
    // AltOS and OpenRocket write it without gravity, in m/s².
    let scale_a = push.map(|i| unit_of(i, "acceleration")).transpose()?;
    // An assumed unit is for the eye only. With no unit here, a limit in one is Not checked.
    for (i, curve) in [(Some(high), HEIGHT), (speed, UP), (push, PUSH)] {
        if maker == Maker::Plain && i.is_some_and(|i| named[i].1.is_empty()) {
            log.units.insert(curve.into(), String::new());
        }
    }

    // What stands before the numbers: "Apogee: 687' AGL".
    for l in &lines[..at] {
        if let Some((k, v)) = l.trim().trim_start_matches('#').split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if !v.is_empty() && k.len() < 40 && v.len() < 80 {
                // "Firmware: 1.0" is the version in the altimeter. It does not take the place of who wrote the file.
                let k = k.to_lowercase();
                let k = if matches!(k.as_str(), "firmware" | "heights") { format!("{k} of the altimeter") } else { k };
                log.info.insert(k, v.into());
            }
        }
    }

    // Minutes that are read as seconds would make every time 60 times too short. Only a time without a unit is worked out below.
    let own = &named[time].1;
    let mut clock = known(own).filter(|k| k.0 == "time").map(|k| k.1);
    if clock.is_none() && !own.is_empty() {
        return Err(ReadError::new("no_unit", format!("the time column {:?} is in \"{own}\", and Pilot reads a time in s, ms, us or ns, so nothing is read", names[time])));
    }
    // Seconds, or milliseconds when the steps are too large for anything else.
    if clock.is_none() {
        let t: Vec<f64> = rows.iter().filter_map(|r| number(r.get(time)?)).collect();
        let mut steps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.).collect();
        steps.sort_by(f64::total_cmp);
        // A bare "timestamp" can be in any unit. csv_log asks for it, unless the numbers show seconds, and so it is here.
        let bare = maker == Maker::Plain && named[time].1.is_empty() && (named[time].0 == "timestamp" || names[time].starts_with('%'));
        if bare && steps.get(steps.len() / 2).is_some_and(|d| *d > 0.5) {
            return Err(ReadError::new("no_unit", format!("the time column {:?} gives no unit, and its numbers do not show which it is", names[time])));
        }
        let milli = steps.get(steps.len() / 2).is_some_and(|d| *d >= 5.) && t.last().is_some_and(|l| *l > 5000.);
        if let Some(u) = &other_time {
            note(format!("The file gives the time in \"{u}\", a unit that Pilot does not know. {} assumed.", if milli { "Milliseconds" } else { "Seconds" }));
        } else if milli {
            note("The file gives no time unit. Milliseconds assumed.".into());
        }
        clock = Some(if milli { 1e-3 } else { 1. });
    }
    let clock = clock.unwrap_or(1.);

    let mut columns: Vec<Series> = vec![Series::default(); names.len()];
    let mut words: BTreeMap<usize, (f64, String)> = BTreeMap::new();
    let (mut last, mut odd, mut late) = (f64::NEG_INFINITY, 0usize, 0usize);
    let mut first_t: Option<f64> = None;
    // What was in the file and is not in the signals: whole rows by their line, cells by their column. Nobody knows what
    // these rows would have shown, so no limit passes over them. The row that was kept for each time, to know a copy by.
    let (mut gone, mut kept): (Vec<usize>, BTreeMap<u64, usize>) = (vec![], BTreeMap::new());
    let (mut blank, mut wrong): (Vec<Vec<f64>>, Vec<usize>) = (vec![vec![]; names.len()], vec![0; names.len()]);
    let mut differs = std::collections::BTreeSet::new();
    // Most rows show how many cells a row has: some files give fewer than names, and some end each row in a separator. One
    // row with fewer has lost a cell, and what stands behind that is one place to the left. In a table where only the rows
    // of an event have the cells behind, these are whole too. A number there is what a decimal comma leaves, unless several rows
    // have one in the last column, and so is a number in a column of words.
    let width = usual_width(&rows);
    let more = |r: &[&str]| r.len() > width && r[width..].iter().any(|c| c.parse::<f64>().is_ok_and(f64::is_finite));
    let often = rows.iter().filter(|r| r.len() == names.len() && more(r)).count() > 1;
    let wordy: Vec<bool> = (0..width).map(|i| rows.iter().filter(|r| r.get(i).is_some_and(|c| !is_hole(c) && number(c).is_none())).count() * 2 > rows.len()).collect();
    let whole = |r: &[&str]| {
        if r.len() <= width || r[width..].iter().all(|c| c.is_empty()) {
            return r.len() >= width;
        }
        let shifted = r.iter().zip(&wordy).any(|(c, w)| *w && number(c).is_some());
        r.len() <= names.len() && !shifted && (!more(r) || often && r.len() == names.len())
    };
    // The last line that was a row, whole or not. And whether the rows have more in them than there are names.
    let (mut last_row, mut nameless): (Option<usize>, bool) = (None, false);
    let flags: Vec<Option<(&'static str, f64)>> = named.iter().enumerate().map(|(i, (n, _))| flag(maker, n).filter(|_| ![time, high].contains(&i)).map(|f| (f, 0.))).collect();
    let mut flags = flags;
    let mut calls: Vec<Message> = vec![];
    for (k, r) in rows.iter().enumerate() {
        let Some(t) = r.get(time).and_then(|c| number(c)).map(|t| t * clock).filter(|_| whole(r)) else {
            odd += 1;
            // A file that holds the flight twice has its line of units twice.
            if !is_note(r, &names) && *r != under {
                gone.push(numbers[k]);
                last_row = Some(k);
            }
            continue;
        };
        last_row = Some(k);
        // Nobody knows which of the names is the one that is missing. The known makers have their own order.
        nameless |= maker == Maker::Plain && r.iter().skip(names.len()).any(|c| !c.is_empty());
        // Received by radio, the same moment can come twice, and some files hold the flight twice.
        if t <= last {
            let first = kept.get(&t.to_bits()).map(|k| &rows[*k]);
            if first == Some(r) {
                continue;
            }
            late += usize::from(t < last);
            match first.filter(|_| t == last) {
                Some(f) => differs.extend((0..names.len()).filter(|i| f.get(*i) != r.get(*i) && r.get(*i).is_some_and(|c| !is_hole(c) && (number(c).is_none() || f.get(*i).and_then(|f| number(f)) != number(c))))),
                None => gone.push(numbers[k]),
            }
            continue;
        }
        last = t;
        first_t.get_or_insert(t);
        kept.insert(t.to_bits(), k);
        for (i, c) in r.iter().enumerate().take(names.len()) {
            if i == time {
                continue;
            }
            if is_hole(c) {
                blank[i].push(t);
                continue;
            }
            if let Some(v) = number(c) {
                columns[i].t.push(t);
                columns[i].v.push(v);
                if let Some((what, before)) = &mut flags[i] {
                    if v != 0. && *before == 0. {
                        calls.push(Message { t, level: 6, text: (*what).into() });
                    }
                    *before = v;
                }
            } else if named[i].0 == "state name" && words.get(&i).is_none_or(|w| w.1 != *c) {
                words.insert(i, (t, c.to_string()));
                calls.push(Message { t, level: 6, text: format!("State: {c}") });
            } else if c.parse::<f64>().is_ok() {
                // The number of a chip that knows nothing, or NaN: nothing was measured, as in a blank cell.
                blank[i].push(t);
            } else if named[i].0 != "state name" {
                wrong[i] += 1;
            }
        }
    }
    // A column with more words than numbers, such as one in hexadecimal, is no signal.
    for (c, wrong) in columns.iter_mut().zip(&wrong) {
        if *wrong > c.len() {
            *c = Series::default();
        }
    }
    // A column with a number in more than three of four rows is written at the rate of the table, as in csv_log: a blank
    // between its numbers is one that is missing. With fewer it has a rate of its own. A word is a number that was lost in
    // both: the others stay, so that a limit that they cross is still a FAIL.
    let unsure: Vec<usize> = (0..names.len()).filter(|i| {
        let s = &columns[*i];
        let inside = blank[*i].iter().any(|b| s.t.first().is_some_and(|f| f < b) && s.t.last().is_some_and(|l| l > b));
        let dense = s.t.len() * 4 > kept.len() * 3;
        !s.is_empty() && (wrong[*i] > 0 || dense && inside || differs.contains(i))
    }).collect();
    if columns[high].len() < 3 {
        // The rows can be there, with numbers that Pilot cannot read: the first of them is named.
        let bad = |r: &[&str]| [time, high].into_iter().filter_map(|i| r.get(i).map(|c| c.to_string())).find(|c| !is_hole(c) && number(c).is_none());
        let first = rows.iter().zip(&numbers).filter(|(r, _)| !is_note(r, &names) && **r != under).find_map(|(r, n)| Some((*n, bad(r)?)));
        let why = match first {
            Some((n, c)) if c.contains(',') && number(&c.replace(',', ".")).is_some() => format!(" that Pilot can read: line {n} has {c:?}, with a decimal comma. Export the table with a decimal point, such as 12.5"),
            Some((n, c)) => format!(" that Pilot can read: line {n} has {c:?}, which is not a number"),
            None => gone.first().map_or(String::new(), |n| format!(" that Pilot can read: line {n} could not be used")),
        };
        return Err(ReadError::new("bad_format", format!("it has fewer than three altitude values{why}")));
    }
    if odd > 0 {
        note(format!("{odd} lines have no time or no valid values and were not used."));
    }
    if late > 0 {
        note(format!("{late} lines are older than the line before them and were not used."));
    }

    // The last number of a file without a line end may be cut: 125 written as 12. It is the last row that counts: a note or
    // spaces behind it leave it whole, and so does a separator behind the number. A row that was not used is in `gone`.
    let open = |k: &usize| {
        let l = lines[numbers[*k] - 1];
        l.as_ptr() as usize + l.len() == text.as_ptr() as usize + text.len() && !l.ends_with('\r')
    };
    let last_row = last_row.filter(|k| gone.last() != Some(&numbers[*k])).filter(open);
    let end = last_row.map(|k| rows[k].len() - 1).filter(|i| *i == time || columns.get(*i).is_some_and(|c| !c.is_empty()));
    let doubted: Vec<usize> = unsure.iter().copied().chain(end).collect();
    let mut touched: Vec<String> = vec![];
    // Beside a lost row, which can touch every signal, `cut` cannot say which number may be cut. So it is taken out here, and with
    // a time that may be cut the whole row.
    if let Some(at) = end.filter(|_| (!gone.is_empty() || nameless) && last_row.is_some_and(|k| kept.get(&last.to_bits()) == Some(&k))) {
        for (_, s) in columns.iter_mut().enumerate().filter(|(i, s)| (*i == at || at == time) && s.t.last() == Some(&last)) {
            s.t.pop();
            s.v.pop();
        }
    }

    // The times of the rows themselves, as in csv_log: also of those where every column is blank.
    log.span = first_t.map(|first| (first, last));

    // Which way a Blue Raven's and a plain accelerometer counts gravity is told by the pad, not here.
    for (i, mut s) in columns.into_iter().enumerate() {
        if s.is_empty() || (named[i].0 == "state" && maker == Maker::AltOs) {
            continue;
        }
        let name = if i == high {
            s.v.iter_mut().for_each(|v| *v *= scale_h);
            HEIGHT.to_string()
        } else if Some(i) == speed {
            s.v.iter_mut().for_each(|v| *v *= scale_v.unwrap_or(1.));
            UP.to_string()
        } else if Some(i) == push {
            s.v.iter_mut().for_each(|v| *v *= scale_a.unwrap_or(1.));
            PUSH.to_string()
        } else {
            let n = match (named[i].0.as_str(), maker) {
                ("batt volts" | "battery voltage" | "voltage", _) => "battery, V".into(),
                // A point divides a topic from its field, and there are no topics here.
                (_, _) => names[i].trim_matches(|c| c == '"' || c == '#').trim().replace('.', " "),
            };
            if n.is_empty() || n.starts_with("sat") && n[3..].parse::<u32>().is_ok() {
                continue;
            }
            n
        };
        let mut free = name.clone();
        let mut n = 2;
        while log.signals.contains_key(&free) {
            free = format!("{name} {n}");
            n += 1;
        }
        if doubted.contains(&i) {
            touched.extend([free.clone(), names[i].clone()]);
        }
        // A second column of the same name is another thing, such as the height from GPS. It keeps its own unit.
        log.signals.insert(free, s);
    }

    // PerfectFlite says above the table when it fired: "Drogue At: 5.70 Seconds".
    for (key, what) in [("drogue at", "Drogue output fired"), ("main at", "Main output fired")] {
        if let Some(t) = log.info.get(key).and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok()) {
            calls.push(Message { t, level: 6, text: what.into() });
        }
    }
    let fix = "Export the log again, or correct the file".to_string();
    log.perhaps_cut = end.and(last_row).map(|k| numbers[k]);
    log.holes = !gone.is_empty() || nameless || !unsure.is_empty();
    if !gone.is_empty() {
        let named: Vec<String> = gone.iter().take(3).map(usize::to_string).collect();
        let more = if gone.len() > 3 { format!(" and {} more", gone.len() - 3) } else { String::new() };
        log.cut = Some(Cut { signals: None, dropped: true, why: format!("{} of the file could not be used (line {}{more}): no time, a time that goes back, too few or too many cells, or numbers that Pilot cannot read", if gone.len() == 1 { "one row".into() } else { format!("{} rows", gone.len()) }, named.join(", ")), fix });
    } else if nameless {
        log.cut = Some(Cut { signals: None, dropped: true, why: "the rows have more cells than there are names, so a number may stand under the wrong name".into(), fix: "Give every column a name".into() });
    } else if !doubted.is_empty() {
        let mut why = vec![];
        if !unsure.is_empty() {
            let named: Vec<&str> = unsure.iter().map(|i| names[*i].as_str()).collect();
            why.push(format!("not every cell of {} could be used: a blank, a word, or a second value for the same time", named.join(", ")));
        }
        if let Some(i) = end {
            why.push(format!("the file ends with no line end, so the last number of {} may be cut (125 written as 12)", names[i]));
        }
        // The time, or the height that everything else is worked out from: any signal.
        let any = doubted.contains(&time) || doubted.contains(&high);
        let fix: String = if end.is_some() { "Add a line end at the end of the file, or export the log again".into() } else { fix };
        log.cut = Some(Cut { signals: (!any).then_some(touched), dropped: end.is_none(), why: why.join(", and "), fix });
    }
    for m in &mut said {
        m.t = log.signals[HEIGHT].t[0];
    }
    calls.sort_by(|a, b| a.t.total_cmp(&b.t));
    log.messages = said.into_iter().chain(calls).collect();
    Ok(log)
}

/// Columns that are 0 until something happens.
fn flag(m: Maker, name: &str) -> Option<&'static str> {
    Some(match (m, name) {
        (Maker::BlueRaven, "liftoff") => "Liftoff seen",
        (Maker::BlueRaven | Maker::Eggtimer, "apogee") => "Apogee seen",
        (Maker::BlueRaven, "burnout coast") => "Burnout seen",
        (Maker::BlueRaven, "apo fired") => "Drogue output fired",
        (Maker::BlueRaven, "main fired") => "Main output fired",
        (Maker::BlueRaven, "3rd fired") => "Third output fired",
        (Maker::BlueRaven, "4th fired") => "Fourth output fired",
        (Maker::Eggtimer, "n o") => "Nose-over seen",
        (Maker::Eggtimer, "drogue") => "Drogue output fired",
        (Maker::Eggtimer, "main") => "Main output fired",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_columns_give_their_unit() {
        for (raw, name, unit) in [("Baro_Altitude_AGL_(feet)", "baro altitude agl", "feet"), ("# Time (s)", "time", "s"), ("altitude_m", "altitude", "m"), ("climb_m_s", "climb", "m/s"), ("T", "t", ""), ("N-O", "n o", ""), ("Temperature (C)", "temperature", "c"), ("Velocity_Up", "velocity up", "")] {
            assert_eq!(split_name(raw), (name.to_string(), unit.to_string()), "{raw}");
        }
    }

    #[test]
    fn feet_above_ground_are_feet() {
        let rows: String = (0..20).map(|i| format!("{i},{}\n", i * 10)).collect();
        for head in ["time,Altitude (ft AGL)", "time,Altitude (ft MSL)", "time,Altitude [feet above ground level]"] {
            let l = read(&format!("{head}\n{rows}")).unwrap();
            let h = &l.signals[HEIGHT];
            assert!((h.v[19] - 190. * FOOT).abs() < 1e-9, "{head}: {:?}", h.v.last());
            assert!(!l.messages.iter().any(|m| m.text.contains("no unit")), "{head}");
        }
        // A unit that is not known is refused, and not read as metres.
        assert_eq!(read(&format!("time,Altitude (furlongs)\n{rows}")).unwrap_err().kind, "unsupported");
        assert_eq!(size("m AGL"), Some(1.));
        assert_eq!([size("metre"), size("Meter"), size("Metres"), size("sec."), size("liter")], [Some(1.), Some(1.), Some(1.), Some(1.), None]);
    }

    #[test]
    fn a_file_of_the_high_rate_says_what_is_missing() {
        let e = read("Flight_Time_(s),Gyro_X,Accel_X\n0,1,1\n").unwrap_err();
        assert!(e.message.contains("low-rate"), "{e}");
        // A vibration table is no file of a rocket.
        assert!(!has_header("time (s),accel_x (g),accel_y (g),accel_z (g)\n0,0,0,-1\n"));
    }
}
