//! The book of one vehicle: every flight in its folder, how long it was in the air, and how old its parts are. The flights
//! are read from their logs, once; what they came to is left beside them, so a hundred flights open at once. What was
//! done to the vehicle stands in a text file, `vehicle.toml`:
//!
//! ```toml
//! name = "Survey quad 2"
//!
//! [[part]]
//! name = "Propellers"
//! since = "2026-11-02"
//! hours = 25        # change them after this much flying
//!
//! [[did]]
//! when = "2026-12-01"
//! what = "New motor, front left"
//! ```

use std::path::{Path, PathBuf};

use quarter_link::told;
use serde::Deserialize;

use crate::flight::{Flight, Grade};

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    /// "2026-11-02": when it was new.
    pub since: String,
    /// Hours in the air after which it is changed or looked at. 0 when there is no such limit.
    #[serde(default)]
    pub hours: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Did {
    pub when: String,
    pub what: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Book {
    pub name: String,
    #[serde(rename = "part")]
    pub parts: Vec<Part>,
    #[serde(rename = "did")]
    pub did: Vec<Did>,
}

/// Something that a person does to the book.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Did(Did),
    Part(Part),
    /// The part at this place, by its name, counts from this day.
    Renew(usize, String, String),
    Gone(usize, String),
}

/// One flight of the folder, in numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Flown {
    pub file: PathBuf,
    /// Days since 1970: see [`dated`].
    pub day: i64,
    /// The day is from the name of the file or from the clock of the log. Without it the day is that of a folder or of the date
    /// of the file, and it can be wrong.
    pub sure: bool,
    /// When it began, in seconds since 1970 (UTC), when its day comes from that. Its day is then that of the time zone of this
    /// computer.
    pub utc: Option<f64>,
    /// Seconds in the air. None when the log does not say.
    pub air: Option<f64>,
    /// Things that went wrong, and things to watch.
    pub bad: usize,
    pub watch: usize,
    /// Why it could not be read.
    pub wrong: Option<String>,
    /// The log may be cut, or a part of it was not read: the seconds in the air may be short.
    pub cut: bool,
}

impl Flown {
    /// The same log is there under another name, and counts there.
    pub fn is_copy(&self) -> bool {
        self.wrong.as_deref().is_some_and(|w| w.starts_with("copy of "))
    }

    /// The first and the last day that it can have been where it was flown: a clock on earth is up to 12 hours behind UTC and 14
    /// ahead of it. A day in the name of the file is what a person says, and is the only one.
    pub fn days(&self) -> (i64, i64) {
        let on = |u: f64, zone: f64| ((u + zone * 3_600.) / 86_400.).floor() as i64;
        self.utc.map_or((self.day, self.day), |u| (on(u, -12.), on(u, 14.)))
    }
}

/// The words for hours behind the number of a service interval.
const HOURS: [&str; 5] = ["h", "hr", "hrs", "hour", "hours"];
/// Other words in which an interval is written. The logbook counts none of them.
const NOT_HOURS: [&str; 12] = ["std", "stunden", "min", "mins", "minutes", "flights", "cycles", "landings", "days", "weeks", "months", "years"];

const UNREAD: &str = "This interval cannot be read. Write the flight hours as a number at the end, such as Propellers 25";
const BELOW: &str = "The interval cannot be less than 0 hours. Write it such as Propellers 25";
const IN_NAME: &str = "its name holds a service interval that nothing counts, so it is never due. In vehicle.toml, write it as a line of its own under this part, such as hours = 25";

/// What a name or a typed line says of the service interval of a part.
enum Said<'a> {
    Nothing,
    /// A number at the end: the name in front of it, the hours, and whether a word for hours stands with it.
    Hours(&'a str, f64, bool),
    /// An interval that is meant and cannot be counted, and what is said of it.
    Unread(&'static str),
}

/// A word as the number that it begins with and the letters behind it: "25h" is ("25", "h"), "hours." is ("", "hours").
fn number_and_unit(word: &str) -> (&str, String) {
    let w = word.trim_start_matches(['(', '[']).trim_end_matches([')', ']', '.', ',', ':', ';', '!']);
    let at = w.find(char::is_alphabetic).unwrap_or(w.len());
    (&w[..at], w[at..].to_lowercase())
}

/// Whether this is meant as a number: "25", "-25", "~25", "2,5".
fn meant_as_number(s: &str) -> bool {
    s.trim_start_matches(['-', '+', '~', '<', '>', '=']).starts_with(|c: char| c.is_ascii_digit())
}

/// A number that stands as a word of its own.
fn bare(word: &str) -> bool {
    let (number, unit) = number_and_unit(word);
    unit.is_empty() && meant_as_number(number)
}

/// The line without its last `taken` words, and without a comma or a colon that then ends it.
fn name_before(t: &str, taken: usize) -> &str {
    let mut s = t.trim();
    for _ in 0..taken {
        s = match s.rfind(char::is_whitespace) {
            Some(i) => s[..i].trim_end(),
            None => "",
        };
    }
    s.trim_end_matches([',', ':']).trim_end()
}

fn said_of(t: &str) -> Said<'_> {
    let words: Vec<&str> = t.split_whitespace().collect();
    let Some((&last, head)) = words.split_last() else { return Said::Nothing };
    let (num, unit) = number_and_unit(last);
    let before = head.last().copied().filter(|w| bare(w)).map(|w| number_and_unit(w).0);
    let hours = HOURS.contains(&unit.as_str());
    let glued = meant_as_number(num);
    // "25" at the end, "25h" in one word, or "25 h" in two.
    let at_end = if glued && (unit.is_empty() || hours) {
        Some((num, 1, hours))
    } else if hours && num.is_empty() {
        before.map(|n| (n, 2, true))
    } else {
        None
    };
    if let Some((number, taken, written)) = at_end {
        return match quarter_units::typed::number(number) {
            Some(h) if h >= 0. => Said::Hours(name_before(t, taken), h, written),
            Some(_) => Said::Unread(BELOW),
            None if quarter_units::typed::two_ways(number) => Said::Unread(quarter_units::typed::COMMA),
            None if written => Said::Unread(UNREAD),
            // "Motors 1-4" is a name.
            None => Said::Nothing,
        };
    }
    // "25 flights", "25 flight hours", "25 h of use": meant as an interval, and not read as one.
    let other = NOT_HOURS.contains(&unit.as_str()) && (glued || num.is_empty() && before.is_some());
    let apart = hours && num.is_empty() && head.iter().any(|w| bare(w));
    let inside = words.iter().enumerate().any(|(i, w)| {
        let (n, u) = number_and_unit(w);
        meant_as_number(n) && (HOURS.contains(&u.as_str()) || u.is_empty() && words.get(i + 1).is_some_and(|next| {
            let (m, v) = number_and_unit(next);
            m.is_empty() && HOURS.contains(&v.as_str())
        }))
    });
    if other || apart || inside { Said::Unread(UNREAD) } else { Said::Nothing }
}

/// A part as a person types it in one line, "Propellers 25 h": its name, and its interval in flight hours, 0 when the line
/// has none. An interval that is meant and cannot be read is an error, so that no part loses its limit without a word.
pub fn typed_part(t: &str) -> Result<(String, f64), String> {
    let (name, hours) = match said_of(t) {
        Said::Unread(why) => return Err(format!("{why}.")),
        Said::Hours(name, hours, _) => (name, hours),
        Said::Nothing => (t.trim(), 0.),
    };
    if name.is_empty() {
        return Err("Type the name of the part before its hours, such as Propellers 25.".into());
    }
    Ok((name.to_string(), hours))
}

impl Part {
    /// Why a part without a limit is not checked: its name holds one, as an older Pilot kept "Propellers 25 h". A number
    /// alone, as in "Motor 2", is a name.
    pub fn unread(&self) -> Option<&'static str> {
        (self.hours == 0. && matches!(said_of(&self.name), Said::Unread(_) | Said::Hours(_, _, true))).then_some(IN_NAME)
    }
}

/// Days since 1970 of a date, by the calendar that everybody uses.
pub fn day(y: i64, m: i64, d: i64) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1970..=2200).contains(&y) {
        return None;
    }
    // 31 February is no day, and not 3 March.
    chrono::NaiveDate::from_ymd_opt(y as i32, m as u32, d as u32)?;
    let (y, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y / 400;
    let of = y - era * 400;
    let n = (153 * m2 + 2) / 5 + d - 1;
    Some(era * 146_097 + of * 365 + of / 4 - of / 100 + n - 719_468)
}

/// "2026-12-13" from days.
pub fn date(day: i64) -> String {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let of = z.rem_euclid(146_097);
    let y = (of - of / 1460 + of / 36_524 - of / 146_096) / 365;
    let n = of - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let d = n - (153 * m + 2) / 5 + 1;
    let m = if m < 10 { m + 3 } else { m - 9 };
    format!("{:04}-{m:02}-{d:02}", y + era * 400 + i64::from(m <= 2))
}

/// The first date that stands in a text: "log_12_2026-11-30-14-02-10.ulg", "20261130".
pub fn find_day(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let n = |a: usize, e: usize| s.get(a..e).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<i64>().ok());
    (0..b.len()).find_map(|i| {
        if i > 0 && b[i - 1].is_ascii_digit() {
            return None;
        }
        let y = n(i, i + 4)?;
        let sep = |k: usize| matches!(b.get(k), Some(b'-' | b'_' | b'.'));
        if sep(i + 4) && sep(i + 7) {
            return day(y, n(i + 5, i + 7)?, n(i + 8, i + 10)?);
        }
        day(y, n(i + 4, i + 6)?, n(i + 6, i + 8)?).filter(|_| b.get(i + 8).map_or(true, |c| !c.is_ascii_digit()))
    })
}

impl Book {
    pub fn read(text: &str) -> Result<Book, String> {
        let b: Book = toml::from_str(text).map_err(|e| {
            let line = e.span().map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
            format!("{}{}", line.map_or(String::new(), |l| format!("line {l}: ")), e.message())
        })?;
        if let Some(p) = b.parts.iter().find(|p| find_day(&p.since).is_none()) {
            return Err(format!("{} needs a day like since = \"2026-11-02\"", p.name));
        }
        // A limit below 0 or one that is no number would be taken for no limit at all.
        if let Some(p) = b.parts.iter().find(|p| !(p.hours >= 0. && p.hours.is_finite())) {
            return Err(format!("{} needs hours above 0, such as hours = 25, or no line of hours", p.name));
        }
        Ok(b)
    }

    /// A new book, with nothing in it but the name.
    pub fn fresh(name: &str) -> String {
        format!("# Vehicle logbook for Pilot.\nname = {}\n", toml::Value::String(name.into()))
    }

    /// Makes one change in the text of a book. Everything else in it, the comments too, stays as a person wrote it.
    pub fn change(text: &str, c: &Change) -> Result<String, String> {
        use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};
        let before = Book::read(text)?;
        let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
        let list = |doc: &mut DocumentMut, name: &str, t: Table| {
            let all = doc.entry(name).or_insert(Item::ArrayOfTables(ArrayOfTables::new())).as_array_of_tables_mut().ok_or_else(|| format!("{name} is written as one line there. Write it as [[{name}]] first"))?;
            all.push(t);
            Ok::<(), String>(())
        };
        let part = |doc: &mut DocumentMut, i: usize, name: &str| {
            // The file may be another one than the person saw: then nothing is changed by its number alone.
            if before.parts.get(i).is_none_or(|p| p.name != name) {
                return Err(format!("{name} was moved or removed. Open the logbook again"));
            }
            doc.get_mut("part").and_then(Item::as_array_of_tables_mut).filter(|a| a.len() > i).map(|_| ()).ok_or_else(|| "the parts are written as one line there. Write them as [[part]] first".to_string())
        };
        match c {
            Change::Did(d) => {
                let mut t = Table::new();
                t["when"] = value(&d.when);
                t["what"] = value(&d.what);
                list(&mut doc, "did", t)?;
            }
            Change::Part(p) => {
                let mut t = Table::new();
                t["name"] = value(&p.name);
                t["since"] = value(&p.since);
                if p.hours > 0. {
                    t["hours"] = if p.hours.fract() == 0. && p.hours < 1e9 { value(p.hours as i64) } else { value(p.hours) };
                }
                list(&mut doc, "part", t)?;
            }
            Change::Renew(i, name, day) => {
                part(&mut doc, *i, name)?;
                if let Some(t) = doc["part"].as_array_of_tables_mut().and_then(|a| a.get_mut(*i)) {
                    // A comment behind the day stays there.
                    let after = t.get("since").and_then(Item::as_value).map(|v| v.decor().clone());
                    t["since"] = value(day);
                    if let (Some(d), Some(v)) = (after, t["since"].as_value_mut()) {
                        *v.decor_mut() = d;
                    }
                }
            }
            Change::Gone(i, name) => {
                part(&mut doc, *i, name)?;
                if let Some(a) = doc["part"].as_array_of_tables_mut() {
                    a.remove(*i);
                }
            }
        }
        let out = doc.to_string();
        Book::read(&out)?;
        Ok(out)
    }

    /// What was done, the newest first.
    pub fn history(&self) -> Vec<&Did> {
        let mut v: Vec<&Did> = self.did.iter().rev().collect();
        v.sort_by(|a, b| b.when.cmp(&a.when));
        v
    }

    /// Hours in the air that each part has, and the part of its limit that is used up.
    pub fn ages(&self, flown: &[Flown]) -> Vec<(Part, f64, Option<f64>)> {
        self.parts.iter().map(|p| {
            let since = find_day(&p.since).unwrap_or(i64::MAX);
            let h = flown.iter().filter(|f| f.day >= since).filter_map(|f| f.air).sum::<f64>() / 3600.;
            (p.clone(), h, (p.hours > 0.).then(|| h / p.hours))
        }).collect()
    }
}

/// 2010-01-01 in days since 1970. A flight dated before it has no date: the clock was not set (as in `since`).
pub(crate) const FIRST_DAY: i64 = 14_610;

/// The age of one part: its hours, and everything that makes the hours a number that may be too low.
#[derive(Debug, Clone, PartialEq)]
pub struct Age {
    pub part: Part,
    pub hours: f64,
    /// The share of the limit that is used. None when the part has no limit.
    pub used: Option<f64>,
    /// At the limit or over it: the hours that were counted are enough to say so, whatever was not counted.
    pub due: bool,
    /// Why the hours may be more than they say.
    pub doubts: Vec<String>,
    /// Hours of flights that count as before the part, by a day that is not from the log or that can be one off. When they are not
    /// enough to reach the limit they are no doubt.
    pub more: f64,
}

impl Age {
    /// "at least " when the part can have more hours than were counted.
    pub fn least(&self) -> &'static str {
        if self.doubts.is_empty() && self.more <= 0. { "" } else { "at least " }
    }

    /// The hours in short, as the window shows them: "at least 3.0 of 25 h, not checked". With a doubt they are "at least".
    pub fn words(&self) -> String {
        let least = self.least();
        // An empty sum is -0.0, which would be written "-0.0 h".
        let h = self.hours + 0.;
        match self.used {
            None => format!("{least}{h:.1} h"),
            Some(_) => format!("{least}{h:.1} of {} h{}", self.part.hours, if self.due || self.doubts.is_empty() { "" } else { ", not checked" }),
        }
    }
}

impl Book {
    /// `ages`, with what the hours rest on: a flight that could not be read, one that does not tell its time, one whose log may
    /// be cut, flights of the day of the change, flights whose day is not from the log, a book that begins after the part did, and
    /// what of the folder was `skipped`.
    pub fn ages_told(&self, flown: &[Flown], skipped: &[String]) -> Vec<Age> {
        // A day that is not from the log does not show how far back the book goes.
        let oldest = flown.iter().filter(|f| f.wrong.is_none() && f.sure && f.day >= FIRST_DAY).map(|f| f.day).min();
        self.ages(flown).into_iter().map(|(part, hours, used)| {
            let since = find_day(&part.since).unwrap_or(i64::MAX);
            let mine: Vec<&Flown> = flown.iter().filter(|f| f.day >= since).collect();
            let count = |c: &dyn Fn(&&Flown) -> bool| mine.iter().filter(|f| c(f)).count();
            let mut doubts = vec![];
            let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
            let lost = count(&|f| f.wrong.as_deref().is_some_and(|w| !w.starts_with("copy of")));
            if lost > 0 {
                doubts.push(format!("{} could not be read, so its hours are not here", plural(lost, "flight", "flights")));
            }
            let silent = count(&|f| f.wrong.is_none() && f.air.is_none());
            if silent > 0 {
                doubts.push(format!("{} not show the flight time", plural(silent, "flight does", "flights do")));
            }
            let cut = count(&|f| f.wrong.is_none() && f.cut);
            if cut > 0 {
                doubts.push(format!("{} may be cut, so its hours may be short", plural(cut, "log", "logs")));
            }
            let same = count(&|f| f.day == since && f.air.is_some());
            if same > 0 {
                doubts.push(format!("{} on the day of the change is counted whole, and may have been before the change", plural(same, "flight", "flights")));
            }
            if oldest.is_none_or(|o| o > since) && since != i64::MAX {
                doubts.push(match oldest {
                    Some(o) => format!("the oldest flight in this folder is of {}, and the part is from {}: flights before that are not in the book", date(o), date(since)),
                    None if flown.iter().any(|f| f.wrong.is_none() && !f.sure) => "no log here has a day in its own name or from its GPS, so it is not known how far back the flights go".into(),
                    None => "there is no flight in this folder, so nothing can be said of the hours".into(),
                });
            }
            // A slip such as 2027 for 2026 leaves every flight out, and "0 of 25 h" is no answer.
            if since != i64::MAX && since > local_day(std::time::SystemTime::now()) {
                doubts.push(format!("the part is from {}, a day that is still to come, so no flight is counted", date(since)));
            }
            // Not among `mine`, since its date is older than any part; when it was really flown is not known. One that could not be
            // read has hours too.
            let unset = flown.iter().filter(|f| !f.wrong.as_deref().is_some_and(|w| w.starts_with("copy of")) && f.day < FIRST_DAY && f.day < since).count();
            if unset > 0 {
                doubts.push(format!("{} dated before 2010 (a clock that was not set), so hours of this part may be in there", plural(unset, "flight is", "flights are")));
            }
            // A flight that counts as before the part, by a day that is not from the log, may have been after it. So may one that was on
            // the day of the part in another time zone. That is a doubt when its hours could bring the part to its limit, or
            // are not known. A raw log without a day is among `skipped`.
            let unsure: Vec<&Flown> = flown.iter().filter(|f| (!f.sure || f.days().1 >= since) && f.day >= FIRST_DAY && f.day < since && !raw(&f.file) && !f.is_copy()).collect();
            let more = unsure.iter().filter_map(|f| f.air).sum::<f64>() / 3600.;
            let unknown = unsure.iter().any(|f| f.air.is_none() || f.cut);
            if !unsure.is_empty() && (unknown || part.hours <= 0. || (hours + more) / part.hours >= 1. - 1e-9) {
                doubts.push(format!("{} not counted, because the day comes only from a folder, from the file date or from the UTC time in another time zone. That day can be wrong, and the part may have flown then. Write the day in the name of the file", plural(unsure.len(), "flight is", "flights are")));
            }
            if !skipped.is_empty() {
                doubts.push(format!("not searched, so hours in there are not counted: {}", skipped.join("; ")));
            }
            // A sum of flights that is at the limit within rounding is at the limit.
            let due = used.is_some_and(|u| u >= 1. - 1e-9);
            Age { part, hours, used, due, doubts, more }
        }).collect()
    }
}

/// Said when some flights do not tell how long they were in the air: the hours are more than the sum then.
pub fn unknown(flown: &[Flown]) -> Option<String> {
    let n = flown.iter().filter(|f| f.wrong.is_none() && f.air.is_none()).count();
    (n > 0).then(|| format!("{n} {} not show the flight time, so the flight hours are at least this number.", if n == 1 { "flight does" } else { "flights do" }))
}

/// The day of a moment by the clock of this computer, since a person writes the days of the parts by it too.
fn local_day(t: std::time::SystemTime) -> i64 {
    use chrono::Datelike;
    let d = chrono::DateTime::<chrono::Local>::from(t).date_naive();
    day(d.year().into(), d.month().into(), d.day().into()).unwrap_or(0)
}

fn ending(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

/// Files whose name ends like that of a flight. Whether a table is one, only its first lines say: [`ask_log`]. A raw log of
/// Betaflight is one when its name has a day, see [`found`].
pub fn may_be_log(p: &Path) -> bool {
    ["ulg", "bin", "tlog", "mcap", "bag", "db3", "pf2", "csv"].contains(&ending(p).as_str()) || raw(p) && own_day(p).is_some()
}

/// Whether the name is that of a raw log of Betaflight. Its hours are missing, whatever is in it.
fn raw(p: &Path) -> bool {
    ["bbl", "bfl"].contains(&ending(p).as_str())
}

const RAW: &str = "it is a raw Betaflight log, which Pilot does not read into a logbook";

/// The day that stands in the name of the file itself.
fn own_day(p: &Path) -> Option<i64> {
    find_day(&p.file_name().unwrap_or_default().to_string_lossy())
}

/// When a log began by the names that PX4 itself gives, 2026-12-10/14_02_10.ulg, in seconds since 1970. PX4 takes both from its
/// clock, in UTC. Any other folder can have the day of a copy or of the build. Before 2010 the clock was not set.
fn by_px4(p: &Path) -> Option<f64> {
    let (folder, name) = (p.parent()?.file_name()?.to_str()?, p.file_name()?.to_str()?);
    let t = chrono::NaiveDateTime::parse_from_str(&format!("{folder}/{name}"), "%Y-%m-%d/%H_%M_%S.ulg").ok()?;
    let t = t.and_utc().timestamp();
    (folder.len() == 10 && name.len() == 12 && (FIRST_DAY * 86_400..10_000_000_000).contains(&t)).then_some(t as f64)
}

/// The day of a flight, whether it is sure, and [`Flown::utc`]. `clock` is when the log began by its GPS, in seconds since 1970.
///
/// The day in the name of the file itself counts first. The name of its folder can be the day when the vehicle was built or when the
/// logs were copied. So the clock counts, see [`by_clock`], or else the names of [`by_px4`]. Without them it is the day of the
/// folder, else that of the file date, and neither is sure.
fn dated(p: &Path, clock: Option<f64>) -> (i64, bool, Option<f64>) {
    if let Some(d) = own_day(p) {
        return (d, true, None);
    }
    let folder = p.parent().and_then(|d| find_day(&d.file_name()?.to_string_lossy()));
    let Some(c) = clock.filter(|c| (0. ..1e10).contains(c)).or_else(|| by_px4(p)) else {
        return (folder.unwrap_or_else(|| p.metadata().and_then(|m| m.modified()).map_or(0, local_day)), false, None);
    };
    let utc = (c / 86_400.).floor() as i64;
    let here = local_day(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(c));
    let (day, sure) = by_clock(folder, utc, here);
    (day, sure, sure.then_some(c))
}

/// The day of a log from the day of its folder and that of its clock, in UTC and by the time of this computer, and whether it is
/// sure. A folder that PX4 made has the day in UTC, and people write the days of parts and months by their own time, so that one
/// counts. A folder one day beside both can be another time zone or a wrong name, and nobody knows which.
fn by_clock(folder: Option<i64>, utc: i64, here: i64) -> (i64, bool) {
    match folder {
        Some(f) if f != utc && f != here && (f - utc).abs() <= 1 => (f, false),
        _ => (here, true),
    }
}

/// Whether a file can be a flight. An error when it is a table that cannot be read now, as while another program holds it:
/// nobody knows then what it is.
pub fn ask_log(p: &Path) -> std::io::Result<bool> {
    Ok(may_be_log(p) && (ending(p) != "csv" || of_flight(p)?))
}

/// Files that can be a flight, as far as they can be read now.
pub(crate) fn is_log(p: &Path) -> bool {
    ask_log(p).unwrap_or(false)
}

/// What is said of a table for which [`ask_log`] gave an error: it may be a flight, so its hours may be missing.
pub fn unopened(name: &str, e: &std::io::Error) -> String {
    format!("{name}: it could not be opened: {e}")
}

/// Every file under a folder, four folders deep, and what was not looked into, with the reason.
pub(crate) fn walk(dir: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, String)>) {
    let (mut files, mut not, mut todo) = (vec![], vec![], vec![(dir.to_path_buf(), 0)]);
    while let Some((d, deep)) = todo.pop() {
        let all = match std::fs::read_dir(&d) {
            Ok(r) => r,
            Err(e) => {
                not.push((d, format!("it could not be opened: {e}")));
                continue;
            }
        };
        for e in all {
            let Ok(e) = e else {
                not.push((d.clone(), "a part of it could not be listed".into()));
                continue;
            };
            let p = e.path();
            // What the system or an app keeps for itself.
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() && deep < 4 => todo.push((p, deep + 1)),
                Ok(t) if t.is_dir() => not.push((p, "it is more than four folders deep".into())),
                Ok(t) if t.is_file() => files.push(p),
                // It may lead in a circle, or out of the folder.
                Ok(t) if t.is_symlink() => not.push((p, "it is a link, and links are not followed".into())),
                Ok(_) => not.push((p, "it is not a file".into())),
                Err(e) => not.push((p, format!("it could not be opened: {e}"))),
            }
        }
    }
    (files, not)
}

/// Every file under a folder, and what under it was not searched, each with its reason. A raw log of Betaflight with no day in its
/// name is among that: a flight controller without a clock gives a file a wrong date, so nothing says which parts flew. The day of
/// its folder does not count: it can be the day when the vehicle was built.
pub fn found(dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let (files, not) = walk(dir);
    let mut skipped: Vec<String> = not.iter().map(|(p, why)| format!("{}: {why}", quarter_report::place::within(p, dir))).collect();
    let undated = files.iter().filter(|p| raw(p) && own_day(p).is_none());
    skipped.extend(undated.map(|p| format!("{}: {RAW}, and its name has no day", quarter_report::place::within(p, dir))));
    skipped.sort();
    (files, skipped)
}

/// Every flight under a folder, the newest first. `known` hears how far it is, since the first time takes long.
pub fn flights(dir: &Path, known: impl FnMut(usize, usize)) -> Vec<Flown> {
    flights_told(dir, known).0
}

/// The same, and what under the folder was not searched, each with its reason: flights, and so hours, may be in there. A table
/// that cannot be opened now is among them.
pub fn flights_told(dir: &Path, mut known: impl FnMut(usize, usize)) -> (Vec<Flown>, Vec<String>) {
    let (there, mut skipped) = found(dir);
    let mut files: Vec<PathBuf> = vec![];
    for p in there {
        match ask_log(&p) {
            Ok(true) => files.push(p),
            Ok(false) => {}
            Err(e) => skipped.push(unopened(&quarter_report::place::within(&p, dir), &e)),
        }
    }
    skipped.sort();
    let all = files.len();
    let mut out: Vec<Flown> = files.into_iter().enumerate().map(|(i, f)| {
        known(i, all);
        one(f)
    }).collect();
    // The same log twice is one flight, and its hours count once. Only files of one size can be the same. The one with a sure day is
    // the one that counts.
    out.sort_by_key(|f| !f.sure);
    let mut seen: std::collections::HashMap<u64, Vec<PathBuf>> = Default::default();
    for f in out.iter_mut().filter(|f| f.wrong.is_none()) {
        let same = seen.entry(f.file.metadata().map(|m| m.len()).unwrap_or(0)).or_default();
        // By their hashes: a recording can be larger than the memory.
        let own = if same.is_empty() { None } else { quarter_report::sha256_file(&f.file).ok() };
        match own.and_then(|b| same.iter().find(|p| quarter_report::sha256_file(p).is_ok_and(|a| a == b))) {
            Some(first) => {
                (f.air, f.bad, f.watch) = (None, 0, 0);
                f.wrong = Some(format!("copy of {}, counted once", first.file_name().unwrap_or_default().to_string_lossy()));
            }
            None => same.push(f.file.clone()),
        }
    }
    out.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| b.file.cmp(&a.file)));
    (out, skipped)
}

/// The number goes up when the same log would come to something else.
const BY: &str = "Pilot 9";
const CUT: &str = "cut";
const AIR: &str = "air s";
const BAD: &str = "bad and watch";
const CLOCK: &str = "utc s";

fn one(file: PathBuf) -> Flown {
    let (day, sure, utc) = dated(&file, None);
    if raw(&file) {
        return Flown { file, day, sure, utc, air: None, bad: 0, watch: 0, wrong: Some(RAW.into()), cut: false };
    }
    // A second file beside an SQLite recording holds a part of it, and it comes and goes with no change of the recording itself.
    // While one is there the recording is read anew, and nothing is kept of it.
    let alone = crate::log::beside(&file).is_none();
    if let Some(t) = told::ask(&file).filter(|t| alone && t.fresh && t.by == BY) {
        if let Some([bad, watch]) = t.values.get(BAD).and_then(|v| <[f64; 2]>::try_from(v.clone()).ok()) {
            let (day, sure, utc) = dated(&file, t.one(CLOCK));
            return Flown { file, day, sure, utc, air: t.one(AIR), bad: bad as usize, watch: watch as usize, wrong: None, cut: t.one(CUT).is_some_and(|c| c > 0.) };
        }
    }
    // A log may still be on its way from the card: what its first half came to is not kept as that of the whole one.
    let seen = told::before(&file);
    match crate::log::read_path(&file, None).map(Flight::new) {
        Ok(f) => {
            let air = f.knows_air().then(|| f.air.iter().map(|s| s.to - s.from).sum::<f64>());
            let count = |g: Grade| f.looks.iter().filter(|l| l.grade == g).count();
            let (bad, watch) = (count(Grade::Bad), count(Grade::Watch));
            // Messages that are missing in topics that say nothing about the time in the air do not make its hours short.
            let cut = f.log.cut.is_some() && crate::usable::beside(&f.log, &["vehicle_land_detected.landed"]).is_none() || f.log.unread.is_some() || f.log.perhaps_cut.is_some() || f.log.torn > 0 || !f.log.skipped.is_empty();
            // A folder that cannot be written to is only slower the next time.
            let count = [bad as f64, watch as f64];
            let mut notes: Vec<(&str, &[f64])> = vec![(BAD, &count)];
            notes.extend(air.as_ref().map(|a| (AIR, std::slice::from_ref(a))));
            let flag = [f64::from(u8::from(cut))];
            notes.push((CUT, &flag));
            let clock = crate::since::log_start_utc(&f.log);
            notes.extend(clock.as_ref().map(|c| (CLOCK, std::slice::from_ref(c))));
            let (day, sure, utc) = dated(&file, clock);
            if alone && crate::log::beside(&file).is_none() {
                let _ = told::tell_of(&file, &seen, BY, &notes);
            }
            Flown { file, day, sure, utc, air, bad, watch, wrong: None, cut }
        }
        Err(e) => Flown { file, day, sure, utc, air: None, bad: 0, watch: 0, wrong: Some(e.message), cut: false },
    }
}

/// A table counts as a flight only when an altimeter of a rocket or the Blackbox of Betaflight wrote it: its first lines say so.
/// That of a Blackbox does not say when it was in the air, so the hours are "at least" with one.
fn of_flight(p: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut b = vec![];
    std::fs::File::open(p)?.take(16 << 10).read_to_end(&mut b)?;
    let head = String::from_utf8_lossy(&b);
    Ok(crate::altimeter::knows(&head) || crate::csv_log::of_blackbox(&head))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_agree() {
        assert_eq!((day(1970, 1, 1), day(2000, 3, 1), day(2026, 12, 13)), (Some(0), Some(11_017), Some(20_800)));
        for d in (0..40_000).step_by(17) {
            assert_eq!(find_day(&date(d)), Some(d), "{}", date(d));
        }
        assert_eq!(find_day("log_12_2026-11-30-14-02-10.ulg"), day(2026, 11, 30));
        assert_eq!((find_day("20261130_flight.bin"), find_day("00000012.BIN"), find_day("flight 12")), (day(2026, 11, 30), None, None));
        assert_eq!(find_day("é2026-11-30"), day(2026, 11, 30));
    }

    /// What is typed for a part is read with its interval, or refused. It is never a part without one in silence.
    #[test]
    fn a_typed_interval_is_read_or_refused() {
        for (typed, name, hours) in [
            ("Propellers 25", "Propellers", 25.), ("Propellers 25h", "Propellers", 25.), ("Propellers 25 h", "Propellers", 25.), ("Propellers 25 hours", "Propellers", 25.),
            ("Propellers 25hrs", "Propellers", 25.), ("Propellers 25 Hr.", "Propellers", 25.), ("Propellers, 2,5 h", "Propellers", 2.5), ("Propellers (25h)", "Propellers", 25.),
            ("Propellers [25 h]", "Propellers", 25.), ("Propellers [25h]", "Propellers", 25.), ("Propellers [25]", "Propellers", 25.),
            // A name that ends in a number: the last number is the interval, and 0 says that there is none.
            ("Motor 2", "Motor", 2.), ("Motor 2 50 h", "Motor 2", 50.), ("Motor 2 0", "Motor 2", 0.),
            ("Frame", "Frame", 0.), ("Battery 4S", "Battery 4S", 0.), ("Battery [4S]", "Battery [4S]", 0.), ("Propellers 10x4.5", "Propellers 10x4.5", 0.), ("Motors 1-4", "Motors 1-4", 0.), ("Motor H", "Motor H", 0.), ("Pixhawk 6 flight controller", "Pixhawk 6 flight controller", 0.),
        ] {
            assert_eq!(typed_part(typed), Ok((name.to_string(), hours)), "{typed}");
        }
        for typed in ["Propellers [25 flights]", "Propellers 25 flights", "Propellers 25flights", "Propellers 25 Std", "Propellers 25 flight hours", "Propellers 25 h max", "Propellers -25", "Propellers -25 h", "Propellers ~25 h", "Propellers 25,000", "25 h", "25h", "25"] {
            assert!(typed_part(typed).is_err(), "{typed}: {:?}", typed_part(typed));
        }
    }

    /// A part that stands in a logbook with its interval in its name has no limit that counts.
    #[test]
    fn an_interval_in_a_name_is_seen() {
        let part = |name: &str, hours: f64| Part { name: name.into(), since: "2026-01-01".into(), hours };
        for name in ["Propellers [25 h]", "Propellers 25 h", "Propellers 25h", "Propellers 25 hours", "Propellers 25 flights", "Propellers 25 Std", "Propellers 25,000"] {
            assert!(part(name, 0.).unread().is_some(), "{name}");
            assert!(part(name, 25.).unread().is_none(), "{name}, with its hours");
        }
        for name in ["Propellers", "Frame", "Motor 2", "Battery 4S", "Motors 1-4"] {
            assert!(part(name, 0.).unread().is_none(), "{name}");
        }
    }

    #[test]
    fn a_book_knows_how_old_the_parts_are() {
        let text = "name = \"Quad 2\"\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"\nhours = 1\n[[part]]\nname = \"Frame\"\nsince = \"2026-01-01\"\n[[did]]\nwhen = \"2026-12-01\"\nwhat = \"New motor\"\n";
        let b = Book::read(text).unwrap();
        assert_eq!(Book::read(&Book::fresh("Quad \"2\"")).unwrap().name, "Quad \"2\"");
        let f = |d: &str, s: f64| Flown { file: d.into(), day: find_day(d).unwrap(), sure: true, utc: None, air: (s > 0.).then_some(s), bad: 0, watch: 0, wrong: None, cut: false };
        let v = b.ages(&[f("2026-10-30", 7200.), f("2026-11-02", 1800.), f("2026-12-01", 2700.)]);
        assert_eq!((v[0].1, v[0].2, v[1].1, v[1].2), (1.25, Some(1.25), 3.25, None));
        assert!(unknown(&[f("2026-11-02", 5.)]).is_none());
        assert!(unknown(&[f("2026-11-02", 5.), f("2026-11-03", 0.)]).unwrap().starts_with("1 flight does not show the flight time"));
        assert!(Book::read("[[part]]\nname = \"x\"\nsince = \"soon\"\n").unwrap_err().contains("needs a day"));
        assert!(Book::read("nme = 1").unwrap_err().starts_with("line 1"));
    }

    /// A flight in Seattle at 18:00 on 31 December, which is 02:00 on 1 January in UTC. PX4 puts it into the folder 2027-01-01.
    #[test]
    fn the_day_in_a_folder_of_px4_is_not_the_day_of_the_pilot() {
        let (dec, jan) = (day(2026, 12, 31).unwrap(), day(2027, 1, 1).unwrap());
        assert_eq!(by_clock(Some(jan), jan, dec), (dec, true));
        assert_eq!(by_clock(Some(dec), jan, dec), (dec, true));
        assert_eq!(by_clock(None, jan, dec), (dec, true));
        // Two days later is the day of a copy. One day beside both can be anything.
        assert_eq!(by_clock(Some(jan + 2), jan, dec), (dec, true));
        assert_eq!(by_clock(Some(jan + 1), jan, dec), (jan + 1, false));
    }

    /// By its GPS time an hour was flown on the day before the part, at 12:00 UTC. At 14 hours ahead that was the day of the part, and
    /// then the part is at its limit of 1 h. At 09:00 UTC it was the day before everywhere. A day in the name of the file is what a
    /// person says.
    #[test]
    fn an_hour_of_the_day_before_by_gps_is_a_doubt() {
        let b = Book::read("name = \"Quad\"\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"\nhours = 1\n").unwrap();
        let f = |name: &str, d: i64, hour: Option<i64>, s: f64| {
            let day = day(2026, 11, d).unwrap();
            Flown { file: name.into(), day, sure: true, utc: hour.map(|h| (day * 86_400 + h * 3_600) as f64), air: Some(s), bad: 0, watch: 0, wrong: None, cut: false }
        };
        for (name, hour, doubts) in [("LOG1.ulg", Some(12), 1), ("LOG1.ulg", Some(9), 0), ("2026-11-01.ulg", None, 0)] {
            let a = b.ages_told(&[f("2026-11-01 a.ulg", 1, None, 60.), f(name, 1, hour, 3600.), f("2026-11-04.ulg", 4, None, 60.)], &[]);
            assert!(!a[0].due && a[0].doubts.len() == doubts, "{name}: {a:?}");
        }
    }

    /// 1796911330 s since 1970 are 2026-12-10 14:02:10 UTC: 02:02 of that day at 12 hours behind, and 04:02 of the next at 14 ahead.
    #[test]
    fn the_names_that_px4_gives_say_when_a_log_began() {
        let d = |n| day(2026, 12, n).unwrap();
        let of = |p: &str| dated(Path::new(p), None);
        let (on, sure, utc) = of("logs/2026-12-10/14_02_10.ulg");
        assert!(sure && utc == Some(1_796_911_330.) && (d(10)..=d(11)).contains(&on), "{on} {utc:?}");
        let f = Flown { file: "14_02_10.ulg".into(), day: on, sure, utc, air: None, bad: 0, watch: 0, wrong: None, cut: false };
        assert_eq!(f.days(), (d(10), d(11)));
        // Any other name says nothing of the folder.
        for p in ["logs/2026-12-10/LOG12.ulg", "logs/2026-12-10/14_02_10 copy.ulg", "logs/2026-12-10/14_02_10.bin", "logs/copied 2026-12-10/14_02_10.ulg", "logs/2026-12-10/25_02_10.ulg"] {
            assert_eq!(of(p), (d(10), false, None), "{p}");
        }
    }

    #[test]
    fn a_change_leaves_the_rest_of_the_book_alone() {
        let text = "# Ask Ana before you change this\nname = \"Quad 2\"\n\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"   # the black ones\nhours = 25        # change them after this much flying\n\n[[part]]\nname = \"Frame\"\nsince = \"2026-01-01\"\n";
        let s = |x: &str| x.to_string();
        let a = Book::change(text, &Change::Did(Did { when: s("2026-12-01"), what: s("New motor, \"front left\"") })).unwrap();
        assert!(a.starts_with(text), "{a}");
        let a = Book::change(&a, &Change::Part(Part { name: s("Battery 3"), since: s("2026-12-02"), hours: 40. })).unwrap();
        let a = Book::change(&a, &Change::Renew(0, s("Propellers"), s("2026-12-10"))).unwrap();
        assert!(a.contains("since = \"2026-12-10\"   # the black ones\nhours = 25        # change them after"), "{a}");
        let a = Book::change(&a, &Change::Gone(1, s("Frame"))).unwrap();
        let a = Book::change(&a, &Change::Did(Did { when: s("2026-12-10"), what: s("Propellers changed") })).unwrap();
        let b = Book::read(&a).unwrap();
        assert_eq!(b.parts.iter().map(|p| (p.name.as_str(), p.hours)).collect::<Vec<_>>(), [("Propellers", 25.), ("Battery 3", 40.)]);
        assert_eq!(b.history().iter().map(|d| d.what.as_str()).collect::<Vec<_>>(), ["Propellers changed", "New motor, \"front left\""]);
        assert!(a.starts_with("# Ask Ana before you change this\n"));
        // Somebody moved the parts around meanwhile.
        assert!(Book::change(&a, &Change::Gone(0, s("Frame"))).is_err());
        assert!(Book::change("part = [{ name = \"a\", since = \"2026-01-01\" }]\n", &Change::Gone(0, s("a"))).is_err());
    }

    #[test]
    fn a_folder_of_flights_is_read_once() {
        let d = std::env::temp_dir().join(format!("pilot-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("2026-12-01")).unwrap();
        std::fs::write(d.join("2026-12-01/a.ulg"), crate::sample::flight(6.5, 18., true)).unwrap();
        std::fs::write(d.join("2026-11-30 b.ulg"), b"ULog, but no more").unwrap();
        let first = flights(&d, |_, _| {});
        assert_eq!((first.len(), first[0].file.ends_with("a.ulg"), first[1].wrong.is_some()), (2, true, true));
        assert!(first[0].air.unwrap() > 5. && first[0].bad + first[0].watch > 0, "{first:?}");
        assert!(d.join("2026-12-01/.quarter/told/a.ulg.txt").exists());
        assert_eq!(flights(&d, |_, _| {}), first);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// The hours that were kept for a recording by itself do not stand while a part of it lies in a second file.
    #[test]
    fn kept_hours_do_not_stand_with_a_second_file_beside_the_recording() {
        let d = std::env::temp_dir().join(format!("pilot-book-wal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (file, second) = (d.join("2026-12-01 a.db3"), d.join("2026-12-01 a.db3-wal"));
        // It cannot be read, so the hours can only come from the note.
        std::fs::write(&file, b"SQLite format 3\0 and no more").unwrap();
        told::tell(&file, BY, &[(BAD, &[0., 0.]), (AIR, &[60.]), (CUT, &[0.])]).unwrap();
        let read = || flights(&d, |_, _| {}).into_iter().map(|f| (f.air, f.wrong.is_some())).collect::<Vec<_>>();
        assert_eq!(read(), [(Some(60.), false)]);
        std::fs::write(&second, "the last messages").unwrap();
        assert_eq!(read(), [(None, true)], "it is read anew");
        std::fs::remove_file(&second).unwrap();
        assert_eq!(read(), [(Some(60.), false)]);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// A log of Betaflight in the folder has hours that are not counted, and a part says so. Any other table is no flight.
    #[test]
    fn a_betaflight_log_is_a_doubt_for_the_hours() {
        let d = std::env::temp_dir().join(format!("pilot-book-blackbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("2026-11-01 a.ulg"), crate::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(d.join("2026-12-01 b.ulg"), crate::sample::flight(7., 19., false)).unwrap();
        std::fs::write(d.join("2026-12-02 parts.csv"), "time,load\n0,1\n1,2\n").unwrap();
        let book = Book { parts: vec![Part { name: "Motor".into(), since: "2026-11-02".into(), hours: 25. }], ..Book::default() };
        let doubts = || {
            let (all, skipped) = flights_told(&d, |_, _| {});
            book.ages_told(&all, &skipped)[0].doubts.clone()
        };
        assert_eq!(doubts(), Vec::<String>::new());
        let table = d.join("2026-12-02 c.csv");
        std::fs::write(&table, "loopIteration, time (us), vbatLatest (V)\n0, 100, 16.1\n1, 225, 16.0\n2, 350, 16.0\n").unwrap();
        assert_eq!(doubts(), ["1 flight does not show the flight time"]);
        // As Blackbox Explorer writes it, which is not read.
        std::fs::write(&table, "\"Product\",\"Blackbox flight data recorder by Nicholas Sherlock\"\n\"loopIteration\",\"time\"\n0,100\n1,225\n").unwrap();
        assert_eq!(doubts(), ["1 flight could not be read, so its hours are not here"]);
        std::fs::remove_file(&table).unwrap();
        let raw = d.join("LOG00012.BFL");
        std::fs::write(&raw, "H Product:Blackbox flight data recorder by Nicholas Sherlock\n").unwrap();
        // A file date of 2015-12-01, as from a flight controller without a clock, does not make it older than the part.
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_448_928_000);
        std::fs::File::options().write(true).open(&raw).unwrap().set_modified(old).unwrap();
        assert!(doubts().len() == 1 && doubts()[0].contains("LOG00012.BFL: it is a raw Betaflight log"), "{:?}", doubts());
        // With a day in its name it counts for the parts of its time only.
        let (after, before, unset) = (d.join("2026-12-03 LOG00012.BFL"), d.join("2026-01-05 old.BFL"), d.join("2000-01-01 old.BFL"));
        std::fs::rename(&raw, &after).unwrap();
        assert_eq!(doubts(), ["1 flight could not be read, so its hours are not here"]);
        std::fs::rename(&after, &before).unwrap();
        assert_eq!(doubts(), Vec::<String>::new());
        let (all, skipped) = flights_told(&d, |_, _| {});
        assert!(skipped.is_empty() && all.iter().any(|f| f.file == before && f.wrong.as_deref() == Some(RAW)), "{all:?} {skipped:?}");
        std::fs::rename(&before, &unset).unwrap();
        assert!(doubts().len() == 1 && doubts()[0].starts_with("1 flight is dated before 2010"), "{:?}", doubts());
        // A day in the name of the folder only, which can be that of the vehicle, is not the day of a raw log.
        let built = d.join("Quad 2 built 2025-03-01");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::rename(&unset, built.join("LOG00012.BFL")).unwrap();
        assert!(doubts().len() == 1 && doubts()[0].contains("its name has no day"), "{:?}", doubts());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Only the first lines of a table say whether it is a flight. When they cannot be read, the answer is not no.
    #[test]
    fn a_table_that_cannot_be_opened_is_not_said_to_be_no_flight() {
        let there = std::env::temp_dir().join(format!("pilot-no-such-folder-{}", std::process::id()));
        assert!(ask_log(&there.join("a.csv")).is_err());
        // Of these the name is enough.
        assert!(ask_log(&there.join("a.ulg")).unwrap() && !ask_log(&there.join("a.txt")).unwrap());
    }

    /// Another program holds the table of an altimeter: its hours are missing, and a part says so.
    #[cfg(unix)]
    #[test]
    fn a_table_that_is_held_is_a_doubt_for_the_hours() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("pilot-held-table-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let table = d.join("2026-12-02 c.csv");
        std::fs::write(&table, "time,height,state_name\n0,0,pad\n").unwrap();
        assert_eq!((flights_told(&d, |_, _| {}).0.len(), flights_told(&d, |_, _| {}).1), (1, vec![]));
        std::fs::set_permissions(&table, std::fs::Permissions::from_mode(0)).unwrap();
        // The administrator opens every file.
        if std::fs::File::open(&table).is_err() {
            let (all, skipped) = flights_told(&d, |_, _| {});
            assert!(all.is_empty() && skipped.len() == 1 && skipped[0].starts_with("2026-12-02 c.csv: it could not be opened: "), "{all:?} {skipped:?}");
            let book = Book { parts: vec![Part { name: "Motor".into(), since: "2026-11-02".into(), hours: 25. }], ..Book::default() };
            assert!(book.ages_told(&all, &skipped)[0].doubts.iter().any(|x| x.contains("c.csv")));
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
