//! The record files that a person keeps by hand (squawks, packs, hazards, permits, briefing, gains, parts): one record a line,
//! `Key: field | field`, and the last line `End: N` with the number of records, so that a file that was cut is refused.

use chrono::NaiveDate;

pub struct Line {
    pub n: usize,
    /// In small letters.
    pub key: String,
    pub f: Vec<String>,
}

pub fn read(text: &str, keys: &[&str]) -> Result<Vec<Line>, String> {
    let mut out: Vec<Line> = vec![];
    let mut end: Option<usize> = None;
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("line {n}: something follows the End line"));
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(format!("line {n}: cannot read \"{line}\". A line is Key: value")) };
        let key = key.trim().to_lowercase();
        if key == "end" {
            end = Some(rest.trim().parse::<usize>().map_err(|_| format!("line {n}: End says how many records there are, such as End: 2"))?);
        } else if keys.contains(&key.as_str()) {
            out.push(Line { n, key, f: rest.split('|').map(|x| x.trim().to_string()).collect() });
        } else {
            return Err(format!("line {n}: \"{key}\" is not known. The lines are: {}, end", keys.join(", ")));
        }
    }
    let Some(e) = end else { return Err("it has no End line, so it may be cut. Write the number of records as the last line, such as End: 2".into()) };
    if e != out.len() {
        return Err(format!("the End line says {e} records, and the file has {}: it was cut, or a record was lost", out.len()));
    }
    if out.is_empty() {
        return Err("it has no record".into());
    }
    Ok(out)
}

pub fn load(file: &str, keys: &[&str]) -> Result<Vec<Line>, String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    read(&text, keys).map_err(|e| format!("{file}: {e}"))
}

impl Line {
    /// Exactly `n` fields, none empty.
    pub fn want(&self, n: usize, shape: &str) -> Result<(), String> {
        if self.f.len() != n || self.f.iter().any(String::is_empty) {
            return Err(format!("line {}: the line is written as: {shape}", self.n));
        }
        Ok(())
    }
}

/// A day written YYYY-MM-DD that exists.
pub fn day(s: &str, at: usize) -> Result<NaiveDate, String> {
    let ok = s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    // Line 0: the day was typed on the command line.
    let place = if at == 0 { String::new() } else { format!("line {at}: ") };
    ok.then(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()).flatten().ok_or_else(|| format!("{place}\"{s}\" is not a day written YYYY-MM-DD"))
}

/// Whether a field names somebody: it has a letter, and is no word for nobody yet, such as "-", "TBD" or "none".
pub fn named(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    s.chars().any(char::is_alphabetic) && !["tbd", "tba", "tbc", "n/a", "na", "none", "nobody", "no one", "unknown", "nil", "pending", "not yet", "to be decided"].contains(&s.as_str())
}

/// Whether a field says something: it has a letter or a digit, and is no word for a thing that is still to be written, such as
/// "-" or "TBD". "none" says something.
pub fn said(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    s.chars().any(char::is_alphanumeric) && !["tbd", "tba", "tbc", "todo", "to do", "to be decided", "pending", "not yet"].contains(&s.as_str())
}

/// "yes" or "no", nothing else.
pub fn yes_no(s: &str, at: usize) -> Result<bool, String> {
    match s.to_lowercase().as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("line {at}: \"{s}\" must be yes or no")),
    }
}
