//! Flight test CSV: a header row, one time column, numeric signal columns.
//!
//! Comma, semicolon or tab separated values. A cell in quotes may hold the separator; one over several lines is refused.
//! Empty cells are gaps: that sample is left out of that signal.
//! The units may stand in a line of their own right under the names, "s,g,g,g": a line whose time cell is a unit of time.

use std::collections::BTreeMap;

use crate::log::{Cut, FlightLog, Message, ReadError, Series, Unread};

/// Names tried, in order, when no time column is given.
pub const TIME_NAMES: [&str; 11] = ["time", "t", "time_s", "timestamp", "time_us", "timestamp_us", "time_ms", "timestamp_ms", "time_ns", "timestamp_ns", "%time"];

/// What divides the cells: the one of comma, semicolon and tab that stands most often outside quotes.
fn separator(line: &str) -> char {
    let mut out = String::new();
    let mut inside = false;
    for c in line.chars() {
        if c == '"' { inside = !inside } else if !inside { out.push(c) }
    }
    [',', ';', '\t'].into_iter().max_by_key(|c| out.matches(*c).count()).unwrap_or(',')
}

/// The cells of one line, trimmed. A cell in quotes may hold the separator, and "" stands for a quote. None when a quote
/// is not closed on the line.
fn split(line: &str, sep: char) -> Option<Vec<String>> {
    let (mut out, mut cell, mut inside, mut quoted) = (vec![], String::new(), false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if inside && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if inside => inside = false,
            '"' if cell.trim().is_empty() && !quoted => {
                (inside, quoted) = (true, true);
                cell.clear();
            }
            c if c == sep && !inside => {
                out.push(if quoted { std::mem::take(&mut cell) } else { std::mem::take(&mut cell).trim().to_string() });
                quoted = false;
            }
            c => cell.push(c),
        }
    }
    if inside {
        return None;
    }
    out.push(if quoted { cell } else { cell.trim().to_string() });
    Some(out)
}

/// Whether a line that begins with # is a comment. "#N/A,500,85" is a row: a spreadsheet writes #N/A where it has no value.
pub(crate) fn is_comment(line: &str) -> bool {
    let cell = line.split([',', ';', '\t']).next().unwrap_or(line);
    line.starts_with('#') && (cell.len() == line.len() || !cell.trim().eq_ignore_ascii_case("#N/A"))
}

/// How many of a unit of time make a second. None for a word that is no unit of time.
pub(crate) fn per_second(u: &str) -> Option<f64> {
    Some(match u.to_lowercase().trim_end_matches('.') {
        "s" | "sec" | "secs" | "second" | "seconds" => 1.,
        "ms" | "msec" => 1e3,
        "us" | "µs" | "μs" | "usec" => 1e6,
        "ns" => 1e9,
        _ => return None,
    })
}

/// What the name of a column says of its unit, when that is a different one than this.
pub(crate) fn contradicts(name: &str, unit: &str) -> Option<String> {
    let there = crate::day::unit(unit)?;
    if let Some(says) = crate::field::heading_unit(name).filter(|s| crate::day::unit(s).is_some_and(|s| s != there)) {
        return Some(says);
    }
    // "alt_m" over "ft": both are lengths, and one of the two is wrong.
    crate::day::unit_in(name).is_some_and(|(a, x)| x == there.1 && a != there.0).then(|| "a different unit".into())
}

/// The line under the names, when it holds the units: how many of its unit of time make a second, and the unit of each column.
/// The cell of the time column decides it, since no row of numbers has a unit there.
fn units_line(line: &str, sep: char, columns: usize, time_idx: usize) -> Option<(f64, Vec<String>)> {
    let cells = split(line, sep).filter(|c| c.len() == columns)?;
    let units: Vec<String> = cells.iter().map(|c| c.trim().trim_matches(|b| matches!(b, '(' | ')' | '[' | ']')).trim().to_string()).collect();
    Some((per_second(&units[time_idx])?, units))
}

/// The first cell of the row of names in every table of a Betaflight log.
const LOOPS: &str = "loopIteration";

/// Whether the row of names of such a table is there. Blackbox Explorer puts lines about the firmware above it.
fn has_loops(text: &str) -> bool {
    text.lines().take(1000).any(|l| l.trim_start_matches(['\u{feff}', '"', ' ']).starts_with(LOOPS))
}

/// Whether the Blackbox tools of Betaflight wrote the table that begins like this. Its row of names can come later.
pub(crate) fn of_blackbox(text: &str) -> bool {
    has_loops(text) || text.lines().take(5).any(|l| l.contains("Blackbox flight data recorder"))
}

/// Why such a table is not read as it is. Blackbox Explorer names its time only "time", and counts it in microseconds: read as
/// seconds, every rate would be a million times too small. One with "time (us)" in its first row is read.
pub(crate) fn blackbox_time(text: &str) -> Option<&'static str> {
    if !has_loops(text) {
        return None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().find(|l| !l.trim().is_empty() && !is_comment(l))?;
    let names = split(first, separator(first)).unwrap_or_default();
    let good = names.first().is_some_and(|n| n == LOOPS) && !names.iter().any(|n| n.eq_ignore_ascii_case("time"));
    (!good).then_some("it is a Betaflight table that does not say that its time is in microseconds. Delete every line above the one that begins with loopIteration, change the name time in that line to \"time (us)\", and open the table again")
}

/// Whether the first line names a time column by one of [`TIME_NAMES`].
pub fn has_time_name(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(header) = text.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#')) else { return false };
    split(header, separator(header)).is_some_and(|n| n.iter().any(|n| TIME_NAMES.iter().any(|w| n.eq_ignore_ascii_case(w))))
}

/// Parse CSV text. `time_column` names the time column; otherwise the first of
/// [`TIME_NAMES`] found (case-insensitive) is used. A name ending in `_us`, `_ms` or
/// `_ns` is turned into seconds. A bare `timestamp` in whole numbers is refused unless its steps can only be microseconds.
/// A last line that was cut off (no end of line, and it cannot be read) is left out and
/// named in [`FlightLog::unread`].
pub fn parse(text: &str, time_column: Option<&str>) -> Result<FlightLog, ReadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !is_comment(l));
    let (_, header) = lines.next().ok_or_else(|| ReadError::new("bad_format", "empty file"))?;
    // Commas, or semicolons and tabs as spreadsheets of many countries write them: what divides the names most.
    let sep = separator(header);
    let names: Vec<String> = split(header, sep).ok_or_else(|| ReadError::new("unsupported", "line 1: a quote is not closed"))?;
    // The first name that stood before. A set, because a table can have a million columns.
    let mut seen = std::collections::HashSet::new();
    if let Some(twice) = names.iter().find(|n| !seen.insert(n.as_str())) {
        return Err(ReadError::new("bad_format", format!("two columns are named {twice:?}")));
    }
    // "Time (s)", "time [ms]", "Time_ms": the name in plain words, and the unit it says.
    let spoken = |n: &str| {
        let (w, u) = crate::altimeter::split_name(n);
        let per = match u.as_str() { "" | "s" | "sec" | "secs" | "seconds" => 1.0, "ms" => 1e3, "us" | "µs" | "μs" => 1e6, "ns" => 1e9, _ => return None };
        ["time", "t", "timestamp", "seconds", "elapsed time", "flight time", "time since launch"].contains(&w.as_str()).then_some(per)
    };
    let time_idx = match time_column {
        Some(c) => names
            .iter()
            .position(|n| n == c)
            .ok_or_else(|| ReadError::new("no_time", format!("no column named {c:?}")))?,
        None => TIME_NAMES
            .iter()
            .find_map(|want| names.iter().position(|n| n.eq_ignore_ascii_case(want)))
            .or_else(|| names.iter().position(|n| spoken(n).is_some()))
            .ok_or_else(|| ReadError::new("no_time", "no time column. Name it time, t or timestamp, with its unit such as \"time (s)\" (on the command line: --time NAME)"))?,
    };
    let unit = names[time_idx].to_ascii_lowercase();
    // How many of its unit make a second. Divided, so that 1500 ms are 1.5 s exactly.
    let per = if unit.ends_with("_us") || unit == "timeus" {
        1e6
    } else if unit.ends_with("_ms") || unit == "timems" {
        1e3
    } else if unit.ends_with("_ns") || unit == "%time" {
        // rostopic echo -p writes "%time" in nanoseconds.
        1e9
    } else {
        // A column that was asked for by name can have any name: its unit in brackets counts all the same.
        spoken(&names[time_idx]).unwrap_or_else(|| match crate::altimeter::split_name(&names[time_idx]).1.as_str() { "ms" => 1e3, "us" | "µs" | "μs" => 1e6, "ns" => 1e9, _ => 1. })
    };

    let mut lines: Vec<(usize, &str)> = lines.collect();
    let under = lines.first().and_then(|l| units_line(l.1, sep, names.len(), time_idx));
    let mut units: BTreeMap<String, String> = BTreeMap::new();
    let mut per = per;
    if let Some((time_per, list)) = &under {
        let at = lines.remove(0).0 + 1;
        let differ = |name: &str, says: &str, unit: &str| ReadError::new("no_unit", format!("line {at} gives the unit {unit} for the column {name:?}, and its name says {says}: different units, so nothing is read. Correct one of them"));
        // "time_ms" over "s": one of the two is wrong, 1000 times.
        if (per != 1. || !crate::altimeter::split_name(&names[time_idx]).1.is_empty()) && per != *time_per {
            return Err(differ(&names[time_idx], "a different unit", &list[time_idx]));
        }
        per = *time_per;
        for (i, u) in list.iter().enumerate() {
            if i == time_idx || matches!(u.as_str(), "" | "-" | "1" | "none") {
                continue;
            }
            if let Some(says) = contradicts(&names[i], u) {
                return Err(differ(&names[i], &says, u));
            }
            units.insert(names[i].clone(), u.clone());
        }
    }
    // Whether the last line of data has no line end right behind it. A comment or spaces after a line end leave the line
    // whole: it is the last line of data that counts, not the last byte of the file.
    let open = lines.last().is_some_and(|&(_, l)| {
        let end = l.as_ptr() as usize - text.as_ptr() as usize + l.len();
        !(text[end..].starts_with('\n') || text[end..].starts_with("\r\n"))
    });
    // A file whose last line has no end is cut there when that line cannot be read: as when the power went.
    let cut_at = open.then(|| lines.len().checked_sub(1)).flatten().filter(|n| *n > 0);
    let mut series: Vec<Series> = vec![Series::default(); names.len()];
    // Columns with words in them, and the first word: they are no signal.
    let mut words: BTreeMap<usize, String> = BTreeMap::new();
    let mut twice: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    // Where each column was blank, and in how many rows it had a number.
    let (mut blank, mut filled): (Vec<Vec<f64>>, Vec<usize>) = (vec![vec![]; names.len()], vec![0; names.len()]);
    let mut rows = 0usize;
    let (mut first_t, mut last_t): (Option<f64>, Option<f64>) = (None, None);
    let mut unread = None;
    // A last line with no line end that could be read may still be cut inside a number: nothing tells 12 from 125 cut.
    let perhaps_cut = open.then(|| lines.last().map(|l| l.0 + 1)).flatten();
    // The last row had the time of the row before, so its values were not kept. When its time may be cut, they were lost.
    let mut merged = false;
    for (k, &(lineno, line)) in lines.iter().enumerate() {
        let row = row(line, sep, lineno, &names, time_idx, per, last_t);
        let (t, cells) = match row {
            // A cut line can end in half a number.
            Ok((_, cells)) if Some(k) == cut_at && cells.iter().any(|c| c.1.is_err()) => {
                unread = Some(Unread { bytes: line.len(), of: text.len(), damaged: false });
                break;
            }
            Ok(r) => r,
            Err(_) if Some(k) == cut_at => {
                unread = Some(Unread { bytes: line.len(), of: text.len(), damaged: false });
                break;
            }
            Err(e) => return Err(e),
        };
        // The same time again: the first row stays, as in the logs of autopilots, and a different value is counted.
        let again = last_t == Some(t);
        merged = again && k + 1 == lines.len();
        last_t = Some(t);
        first_t.get_or_insert(t);
        rows += usize::from(!again);
        for (i, v) in cells {
            if words.contains_key(&i) {
                continue;
            }
            match v {
                Ok(None) if again => {}
                Ok(None) => {
                    blank[i].push(t);
                    series[i].t.push(t);
                    series[i].v.push(f64::NAN);
                }
                Ok(Some(v)) if again => {
                    if series[i].t.last() == Some(&t) && series[i].v.last().is_some_and(|l| l.to_bits() != v.to_bits()) {
                        twice.entry(names[i].clone()).or_default().push(t);
                    }
                }
                Ok(Some(v)) => {
                    filled[i] += 1;
                    series[i].t.push(t);
                    series[i].v.push(v);
                }
                Err(w) => {
                    words.insert(i, w);
                    series[i] = Series::default();
                }
            }
        }
    }

    // A column with a number in more than three of four rows is written at the rate of the table: a blank there is a
    // number that is missing, and counts as one. A column with fewer is written at a rate of its own: its blanks are rows
    // where it had nothing to say.
    // Blanks before its first number and after its last are where the sensor had not begun or had stopped: no number is
    // missing there.
    for (i, s) in series.iter_mut().enumerate() {
        if blank[i].is_empty() || words.contains_key(&i) {
            continue;
        }
        let dense = filled[i] * 4 > rows * 3;
        let is_blank = |t: &f64, v: &f64| v.is_nan() && blank[i].binary_search_by(|b| b.total_cmp(t)).is_ok();
        let first = s.t.iter().zip(&s.v).position(|(t, v)| !is_blank(t, v));
        let last = s.t.iter().zip(&s.v).rposition(|(t, v)| !is_blank(t, v));
        let keep: Vec<bool> = s.t.iter().zip(&s.v).enumerate().map(|(k, (t, v))| !is_blank(t, v) || dense && first.is_some_and(|f| k > f) && last.is_some_and(|l| k < l)).collect();
        let (t, v): (Vec<f64>, Vec<f64>) = s.t.iter().zip(&s.v).zip(&keep).filter(|(_, k)| **k).map(|((t, v), _)| (*t, *v)).unzip();
        (s.t, s.v) = (t, v);
    }
    // ulog2csv writes "timestamp" and "timestamp_sample" in microseconds, and says no unit. Others write milliseconds or
    // seconds under the same name. A usual step of 2000 and more would be 2 s and more in milliseconds, which is no flight
    // log, so there microseconds are assumed, and that is said. Below that it can be either, 1000 times apart, and beyond 2 s
    // of microseconds it may be nanoseconds: the unit is asked for. A table with PX4's timestamp and timestamp_sample side by
    // side is one of ulog2csv, so there a fast sensor is read too, up to 4000 Hz. Numbers with a fraction are seconds, unless
    // their usual step is over half a second: 20.0 can as well be milliseconds. Seconds since 1970 can not.
    let mut messages = vec![];
    let mut scale = 1.0;
    let bare = unit.starts_with("timestamp") && unit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && !["_s", "_sec", "_secs", "_seconds"].iter().any(|e| unit.ends_with(e));
    if per == 1.0 && bare && under.is_none() {
        let t: Vec<f64> = series.iter().max_by_key(|s| s.t.len()).map(|s| s.t.clone()).unwrap_or_default();
        let mut steps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
        steps.sort_by(f64::total_cmp);
        let whole = t.len() > 1 && t.iter().all(|x| x.fract() == 0.);
        let has = |want: &str| names.iter().any(|n| n.eq_ignore_ascii_case(want));
        let least = if has("timestamp") && has("timestamp_sample") { 250. } else { 2e3 };
        let clear = steps.get(steps.len() / 2).is_none_or(|step| if whole { (least..=2e6).contains(step) } else { *step <= 0.5 || (1e9..5e9).contains(&t[0]) });
        if !clear {
            let name = &names[time_idx];
            return Err(ReadError::new("no_unit", format!("the time column {name:?} gives no unit, and its numbers do not show which it is, so its unit cannot be determined. Name it with its unit, such as \"{name} (s)\" or \"{name} (ms)\"")));
        }
        if whole {
            scale = 1e6;
            series.iter_mut().for_each(|s| s.t.iter_mut().for_each(|x| *x /= 1e6));
            twice.values_mut().for_each(|t| t.iter_mut().for_each(|x| *x /= 1e6));
            let first = t[0] / 1e6;
            messages.push(Message { t: first, level: 5, text: "The file gives no unit for its timestamp. Microseconds assumed, as PX4 writes them.".into() });
        }
    }
    let first = series.iter().filter_map(|s| s.t.first().copied()).fold(f64::INFINITY, f64::min);
    for (i, w) in &words {
        // The column stays, without numbers: a limit on it is Not checked and says why.
        messages.push(Message { t: if first.is_finite() { first } else { 0. }, level: 4, text: format!("The column {} has words in it, such as {w:?}, so it was not read as numbers.", names[*i]) });
    }

    // The times of the table itself, taken before the columns are cut to where they have numbers.
    let span = first_t.zip(last_t).map(|(first, last)| (first / scale, last / scale));
    let mut signals = BTreeMap::new();
    for (i, s) in series.into_iter().enumerate() {
        if i != time_idx {
            signals.insert(names[i].clone(), s);
        }
    }
    // Only the last field of a file with no line end can be cut, so only the column of that field is held. A last line that
    // could not be read was dropped whole: any column of it could have changed a limit, so every signal column is held. So
    // too when the cut field is the time: the row may stand at the wrong time, or be merged into the row before and its
    // values never judged.
    let fix = "Add a line end at the end of the file, or export the log again".to_string();
    let perhaps_cut = perhaps_cut.filter(|_| unread.is_none());
    let cut = match (perhaps_cut, lines.last()) {
        _ if open && unread.is_some() => Some(Cut { signals: None, dropped: true, why: format!("the file ends with a last line that is cut and was not read (line {})", lines.last().map_or(0, |l| l.0 + 1)), fix }),
        (Some(n), Some(&(_, l))) => {
            let at = split(l, sep).map_or(0, |c| c.len().saturating_sub(1));
            Some(if merged {
                Cut { signals: None, dropped: true, why: format!("the file ends with no line end after line {n}, and that row has the time of the row before{}, so its values were not read", if at == time_idx { ": its time may be cut (29.5 written as 29)" } else { "" }), fix }
            } else if at == time_idx {
                Cut { signals: None, dropped: false, why: format!("the file ends with no line end after line {n}, and its last field is the time: it may be cut (29.5 written as 29), so every value of that row may stand at the wrong time"), fix }
            } else {
                Cut { signals: Some(vec![names[at].clone()]), dropped: false, why: format!("the file ends with no line end after line {n}, so the last number of {} may be cut (125 written as 12)", names[at]), fix }
            })
        }
        _ => None,
    };
    Ok(FlightLog { source: String::new(), span, signals, units, messages, unread, twice, perhaps_cut, cut, ..FlightLog::default() })
}

/// One line of the table: its time, and each cell that is not empty, as a number or as the words it has.
#[allow(clippy::type_complexity)]
fn row(line: &str, sep: char, lineno: usize, names: &[String], time_idx: usize, per: f64, last_t: Option<f64>) -> Result<(f64, Vec<(usize, Result<Option<f64>, String>)>), ReadError> {
    let cells = split(line, sep).ok_or_else(|| ReadError::new("unsupported", format!("line {}: a quote is not closed. A cell over several lines is not read", lineno + 1)))?;
    if cells.len() != names.len() {
        return Err(ReadError::new("bad_format", format!("line {}: {} cells, header has {}", lineno + 1, cells.len(), names.len())));
    }
    let time = cells[time_idx].trim();
    let t = time
        .parse::<f64>()
        .map_err(|_| ReadError::new("bad_time", if time.is_empty() { format!("line {}: the row has no time", lineno + 1) } else { format!("line {}: the time {time:?} is not a number. Pilot reads the time as a number, such as 12.5", lineno + 1) }))?
        / per;
    if !t.is_finite() || last_t.is_some_and(|p| t < p) {
        return Err(ReadError::new("bad_time", format!("line {}: the time goes back", lineno + 1)));
    }
    // A blank cell is None.
    Ok((t, cells.iter().enumerate().filter(|(i, _)| *i != time_idx).map(|(i, c)| (i, if c.trim().is_empty() { Ok(None) } else { c.trim().parse::<f64>().map(Some).map_err(|_| c.to_string()) })).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_time_and_signals() {
        let log = parse("time,alt_m,airspeed_mps\n0.0,100,20\n0.1,101,20.5\n0.2,,21\n", None).unwrap();
        assert_eq!(log.signals.len(), 2);
        assert_eq!(log.signals["alt_m"].len(), 2, "one blank in three rows: written at its own rate");
        assert_eq!(log.signals["airspeed_mps"].v, vec![20.0, 20.5, 21.0]);
    }

    #[test]
    fn microseconds_become_seconds() {
        let log = parse("timestamp_us,roll\n1000000,0.1\n1500000,0.2\n", None).unwrap();
        assert_eq!(log.signals["roll"].t, vec![1.0, 1.5]);
    }

    #[test]
    fn refuses_bad_input() {
        assert_eq!(parse("alt,speed\n1,2\n", None).unwrap_err().kind, "no_time");
        assert_eq!(parse("time,alt\n1,2\n0,3\n", None).unwrap_err().kind, "bad_time");
        assert_eq!(parse("time,alt\n1\n", None).unwrap_err().kind, "bad_format");
    }

    #[test]
    fn named_time_column() {
        let log = parse("gps_t,alt\n0,1\n1,2\n", Some("gps_t")).unwrap();
        assert!(log.signals.contains_key("alt"));
    }

    #[test]
    fn milliseconds_and_ardupilot_time_names_become_seconds() {
        // 1000 ms = 1 s and 1500 ms = 1.5 s; 1 000 000 us = 1 s.
        for (text, col) in [("time_ms,roll\n1000,0.1\n1500,0.2\n", "time_ms"), ("TimeMS,roll\n1000,0.1\n1500,0.2\n", "TimeMS"), ("TimeUS,roll\n1000000,0.1\n1500000,0.2\n", "TimeUS")] {
            let t = parse(text, Some(col)).unwrap().signals["roll"].t.clone();
            assert!((t[0] - 1.0).abs() < 1e-12 && (t[1] - 1.5).abs() < 1e-12, "{col}: {t:?}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_not_part_of_the_first_name() {
        // A spreadsheet on Windows saves "UTF-8 with BOM": U+FEFF before the first name.
        let log = parse("\u{feff}time,alt\n0,1\n1,2\n", None).unwrap();
        assert_eq!(log.signals["alt"].v, vec![1.0, 2.0]);
    }

    #[test]
    fn two_columns_of_one_name_are_refused() {
        // Otherwise the second takes the place of the first and nobody is told.
        assert_eq!(parse("time,alt,alt\n0,1,2\n1,3,4\n", None).unwrap_err().kind, "bad_format");
    }
}

#[cfg(test)]
mod hunt {
    use super::*;

    #[test]
    fn a_px4_csv_export_counts_its_timestamp_in_microseconds() {
        // ulog2csv writes "timestamp" in microseconds since boot, with no unit in the name. 50 Hz from 12.3 s on.
        let rows: String = (0..20).map(|i| format!("{},{}\n", 12_300_000 + i * 20_000, i)).collect();
        let log = parse(&format!("timestamp,roll\n{rows}"), None).unwrap();
        let t = &log.signals["roll"].t;
        assert!((t[0] - 12.3).abs() < 1e-9 && (t[19] - 12.68).abs() < 1e-9, "{t:?}");
        assert!(log.messages.iter().any(|m| m.text.contains("icroseconds")), "the guess is said: {:?}", log.messages);
        // A timestamp in seconds stays in seconds.
        let log = parse("timestamp,roll\n0.0,1\n0.1,2\n0.2,3\n", None).unwrap();
        assert_eq!(log.signals["roll"].t, vec![0.0, 0.1, 0.2]);
        assert!(log.messages.is_empty());
    }

    #[test]
    fn a_whole_number_timestamp_without_a_unit_is_not_guessed() {
        // Milliseconds at 50, 10 and 1000 Hz. The first was read as steps of 20 s, the second as steps of 0.1 ms.
        for step in [20, 100, 1] {
            let rows: String = (0..20).map(|i| format!("{},{i}\n", 1000 + i * step)).collect();
            for name in ["timestamp", "Timestamp"] {
                let e = parse(&format!("{name},roll\n{rows}"), None).unwrap_err();
                assert!(e.kind == "no_unit" && e.message.contains("(ms)"), "{e}");
            }
            let t = parse(&format!("timestamp (ms),roll\n{rows}"), None).unwrap().signals["roll"].t.clone();
            assert!((t[1] - t[0] - f64::from(step) / 1000.).abs() < 1e-9, "{t:?}");
        }
        // Asked for by name, PX4's second time column is in microseconds as well.
        let rows: String = (0..20).map(|i| format!("{},{}\n", 12_300_000 + i * 20_000, i)).collect();
        let log = parse(&format!("timestamp_sample,roll\n{rows}"), Some("timestamp_sample")).unwrap();
        assert!((log.signals["roll"].t[0] - 12.3).abs() < 1e-9 && !log.messages.is_empty());
        // The name that the message asks for is read.
        let log = parse("timestamp_sample (ms),roll\n1000,1\n1020,2\n", Some("timestamp_sample (ms)")).unwrap();
        assert!((log.signals["roll"].t[1] - 1.02).abs() < 1e-9);
    }

    /// 50 Hz in milliseconds with a fraction was read as one sample each 20 s.
    #[test]
    fn a_timestamp_with_a_fraction_is_not_always_seconds() {
        let table = |name: &str, first: f64, step: f64| (0..20).fold(format!("{name},roll\n"), |s, i| s + &format!("{:.3},{i}\n", first + f64::from(i) * step));
        let e = parse(&table("timestamp", 1000.5, 20.), None).unwrap_err();
        assert!(e.kind == "no_unit" && e.message.contains("(ms)") && e.message.contains("(s)"), "{e}");
        let step = |text: &str| { let t = parse(text, None).unwrap().signals["roll"].t.clone(); t[1] - t[0] };
        assert!((step(&table("timestamp (ms)", 1000.5, 20.)) - 0.02).abs() < 1e-9);
        assert!((step(&table("timestamp (s)", 1000.5, 20.)) - 20.).abs() < 1e-9);
        // Seconds: 10 a second, and 1 a second since 1970.
        assert!((step(&table("timestamp", 12.5, 0.1)) - 0.1).abs() < 1e-9);
        assert!((step(&table("timestamp", 1_765_000_000.25, 1.)) - 1.).abs() < 1e-6);
    }

    /// ulog2csv of a gyro at 1000 Hz: both of PX4's time columns, 1000 microseconds apart.
    #[test]
    fn a_fast_sensor_of_px4_is_read() {
        let rows: String = (0..20).map(|i| format!("{},{},{i}\n", 12_300_000 + i * 1000, 12_299_900 + i * 1000)).collect();
        let log = parse(&format!("timestamp,timestamp_sample,x\n{rows}"), None).unwrap();
        let t = &log.signals["x"].t;
        assert!((t[0] - 12.3).abs() < 1e-9 && (t[1] - t[0] - 0.001).abs() < 1e-9 && !log.messages.is_empty(), "{t:?}");
        // Steps of 20 under the same two names are no sensor at 50000 Hz: somebody made milliseconds of them.
        let rows: String = (0..20).map(|i| format!("{},{},{i}\n", 12_300 + i * 20, 12_299 + i * 20)).collect();
        assert_eq!(parse(&format!("timestamp,timestamp_sample,x\n{rows}"), None).unwrap_err().kind, "no_unit");
    }

    #[test]
    fn a_ros_csv_counts_its_time_in_nanoseconds() {
        // rostopic echo -p writes "%time" in nanoseconds; others write "time_ns".
        for head in ["%time", "time_ns"] {
            let log = parse(&format!("{head},alt\n1000000000,1\n1500000000,2\n"), None).unwrap();
            assert_eq!(log.signals["alt"].t, vec![1.0, 1.5], "{head}");
        }
    }

    #[test]
    fn a_table_cut_off_in_its_last_line_keeps_the_rest_and_says_so() {
        // The power went while the last line was written: it has fewer cells and no end of line.
        let text = "time,alt,speed\n0,1,2\n1,3,4\n2,5";
        let log = parse(text, None).expect("what was written whole is not lost");
        assert_eq!(log.signals["alt"].v, vec![1.0, 3.0]);
        assert_eq!(log.unread, Some(crate::log::Unread { bytes: 3, of: text.len(), damaged: false }));
        // A short line in the middle is still a broken table.
        assert_eq!(parse("time,alt,speed\n0,1,2\n1,3\n2,5,6\n", None).unwrap_err().kind, "bad_format");
        // Half a number at the end is cut, not words.
        let log = parse("time,alt\n0,1\n1,3\n2,-", None).unwrap();
        assert!(log.unread.is_some() && log.messages.is_empty() && log.signals["alt"].v == [1.0, 3.0], "{log:?}");
        // A whole table without a last end of line is whole.
        assert_eq!(parse("time,alt\n0,1\n1,3", None).unwrap().unread, None);
    }

    #[test]
    fn a_table_as_people_write_it_is_read() {
        // A time column with its unit in brackets, a column of words, a repeated time, and semicolons.
        let log = parse("Time (s);Mode;Roll\n0.0;Loiter;1\n0.5;Loiter;2\n0.5;Loiter;9\n1.0;RTL;3\n", None).expect("read, not refused");
        assert_eq!(log.signals["Roll"].t, vec![0.0, 0.5, 1.0]);
        assert_eq!(log.signals["Roll"].v, vec![1.0, 2.0, 3.0], "the first row of a time stays");
        assert_eq!(log.twice["Roll"], vec![0.5], "the other value of that time is counted");
        assert!(log.signals["Mode"].is_empty(), "words are no numbers, and the column stays empty: Not checked");
        assert!(log.messages.iter().any(|m| m.text.contains("Mode") && m.text.contains("Loiter")), "{:?}", log.messages);
        // Milliseconds in brackets, and a tab between cells.
        let log = parse("time [ms]\talt\n1000\t5\n1500\t6\n", None).unwrap();
        assert_eq!(log.signals["alt"].t, vec![1.0, 1.5]);
        // No time column: the words say what to do in the window too.
        let e = parse("alt,speed\n1,2\n", None).unwrap_err();
        assert!(e.kind == "no_time" && e.message.contains("Name it time"), "{e}");
    }

    #[test]
    fn quoted_cells_are_read() {
        // As a spreadsheet writes them: names in quotes, a comma inside quotes, and "" for a quote.
        let log = parse("\"time\",\"alt, m\",\"note\"\n0,\"1.5\",\"a \"\"b\"\", c\"\n1,2,\"x\"\n", None).expect("read, not refused");
        assert_eq!(log.signals["alt, m"].v, vec![1.5, 2.0]);
        assert!(log.signals["note"].is_empty(), "words");
        // A quote that is never closed on its line is no table that can be read.
        assert_eq!(parse("time,alt\n0,\"1\n1,2\n", None).unwrap_err().kind, "unsupported");
    }

    #[test]
    fn a_blank_in_a_full_column_is_a_missing_number() {
        // alt has a number in every row but one: that one is missing, not a gap that nobody sees. gps is written at a
        // lower rate: its blanks are rows where it had nothing to say.
        let log = parse("time,alt,gps\n0,1,5\n1,2,\n2,,6\n3,4,\n4,5,7\n", None).unwrap();
        let alt = &log.signals["alt"];
        assert_eq!(alt.t, vec![0., 1., 2., 3., 4.]);
        assert!(alt.v[2].is_nan() && alt.v[3] == 4.);
        assert_eq!(log.signals["gps"].t, vec![0., 2., 4.]);
    }

    /// Blanks before a full column's first number and after its last are where the sensor had not begun or had
    /// stopped: no number is missing there. One blank between numbers still is.
    #[test]
    fn blanks_at_a_columns_ends_are_no_missing_numbers() {
        // 13 rows, 10 numbers: a full column. Blanks at 0 and 12, its ends, and at 6, between numbers.
        let rows: String = (0..13).map(|t| if [0, 6, 12].contains(&t) { format!("{t},\n") } else { format!("{t},{t}\n") }).collect();
        let log = parse(&format!("time,alt\n{rows}"), None).unwrap();
        let alt = &log.signals["alt"];
        assert_eq!(alt.t, (1..12).map(f64::from).collect::<Vec<_>>(), "the blanks at 0 and 12 are left out");
        assert!(alt.v[5].is_nan(), "the blank at 6, between numbers, is a missing number");
    }
}

