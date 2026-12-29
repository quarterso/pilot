//! `pilot calibrations CAL.txt --date 2026-12-22` (row 130): the calibration records of instruments, held against the day of a flight.
//!
//! ```text
//! # cal.txt (made up). One record for each calibration: the instrument, its serial, the day it was done and the day it is due.
//! Instrument: pitot probe | serial A100 | last 2026-03-01 | next 2027-03-01
//! Instrument: balance | serial S9 | last 2025-01-10 | next 2026-01-10
//! End: 2
//! ```
//! Days are written YYYY-MM-DD and must be days that exist. The last line, `End: N`, says how many records there are: a file that was
//! cut has no End line, or fewer records, and is refused. More than one record of one instrument (a history) is allowed: the one in
//! force on the day is the latest with `last` on or before it.
//! The day to hold them against is typed: `--date 2026-12-22`; or the day on which a flight log began by its own GPS time (UTC):
//! `--log FLIGHT.ulg` (a log with no GPS time has no date, and then nothing is checked); or `--today`, which takes the clock of this
//! computer, and the output says so. One of the three is always needed: Pilot never takes the clock without being asked.
//! On the day it is due, the record still holds (the day `next` itself passes); the day after it does not. A record whose `last` is
//! after the day was not yet done on that day: with no earlier record, the instrument has no record for that day and is Not checked.
//! `--need NAME` (as many times as you like) says which instruments must be on the list: one that is not there is Not checked, with the
//! words that there is no record. Every instrument that is in the file is held against the day, needed or not.

use std::collections::BTreeMap;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use chrono::NaiveDate;
use serde_json::json;

pub const HELP: &str = "pilot calibrations CAL.txt (--date 2026-12-22 | --log FLIGHT.ulg | --today) [--need NAME]... [--json]
  CAL.txt: `Instrument: NAME | serial S | last 2026-03-01 | next 2027-03-01` for each calibration, and the last line `End: N` (the number of records; a file that lacks it may be cut and is refused). Each instrument is compared with the day: PASS up to and on the day it is due, FAIL after it, Not checked with no record for that day. The day is typed (--date), the day a flight log began by its GPS (--log), or the clock of this computer when you write --today (and the output says so). --need NAME: an instrument that must be listed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Record {
    name: String,
    serial: String,
    last: NaiveDate,
    next: NaiveDate,
    line: usize,
}

fn day(s: &str, what: &str, at: &str) -> Result<NaiveDate, String> {
    let ok = s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !ok {
        return Err(format!("{at}: {what} \"{s}\" is not a day written YYYY-MM-DD"));
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| format!("{at}: {what} \"{s}\" is not a day that exists"))
}

fn read(text: &str) -> Result<Vec<Record>, String> {
    let mut out: Vec<Record> = vec![];
    let mut end: Option<usize> = None;
    for (i, raw) in text.lines().enumerate() {
        let at = format!("line {}", i + 1);
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("{at}: something follows the End line"));
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(format!("{at}: cannot read \"{line}\". A line is Instrument: or End:")) };
        match key.trim().to_lowercase().as_str() {
            "instrument" => {
                let f: Vec<&str> = rest.split('|').map(str::trim).collect();
                if f.len() != 4 || f[0].is_empty() {
                    return Err(format!("{at}: a record is: Instrument: NAME | serial S | last 2026-03-01 | next 2027-03-01"));
                }
                let take = |k: usize, word: &str| -> Result<&str, String> {
                    f[k].strip_prefix(word).filter(|r| r.starts_with(' ')).map(str::trim).filter(|r| !r.is_empty()).ok_or_else(|| format!("{at}: field {} must be `{word} ...`", k + 1))
                };
                let serial = take(1, "serial")?.to_string();
                let last = day(take(2, "last")?, "the day of the last calibration", &at)?;
                let next = day(take(3, "next")?, "the day it is due", &at)?;
                if last > next {
                    return Err(format!("{at}: it is due ({next}) before it was done ({last})"));
                }
                if out.iter().any(|r| r.name.eq_ignore_ascii_case(f[0]) && r.serial == serial && r.last == last) {
                    return Err(format!("{at}: the same record (instrument, serial and day) is written twice"));
                }
                out.push(Record { name: f[0].to_string(), serial, last, next, line: i + 1 });
            }
            "end" => end = Some(rest.trim().parse::<usize>().map_err(|_| format!("{at}: End says how many records there are, such as End: 2"))?),
            o => return Err(format!("{at}: \"{o}\" is not known. A line is Instrument: or End:")),
        }
    }
    let Some(n) = end else { return Err("it has no End line, so it may be cut. Write the number of records as the last line, such as End: 2".into()) };
    if n != out.len() {
        return Err(format!("the End line says {n} records, and the file has {}: it was cut, or a record was lost", out.len()));
    }
    if out.is_empty() {
        return Err("it has no record".into());
    }
    Ok(out)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--date", "--log", "--need"], &["--today", "--json"])?;
    let file = a.file("calibrations needs a file of records")?.to_string();
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let recs = read(&text).map_err(|e| format!("{file}: {e}"))?;
    let given = [a.one("--date")?.is_some(), a.one("--log")?.is_some(), a.has("--today")].iter().filter(|x| **x).count();
    if given != 1 {
        return Err(if given == 0 { "say which day to hold the records against: --date 2026-12-22, --log FLIGHT (the day it began), or --today (the clock of this computer). Pilot never takes the clock without being asked".into() } else { "give only one of --date, --log and --today".into() });
    }
    let needs = a.all("--need");
    if needs.iter().any(|n| n.trim().is_empty()) {
        return Err("--need needs a name".into());
    }
    // The day, and where it came from. None: a log that has no date.
    let (date, source): (Option<NaiveDate>, String) = if let Some(d) = a.one("--date")? {
        (Some(day(d, "the day", "--date")?), "typed".to_string())
    } else if let Some(l) = a.one("--log")? {
        let log = crate::field::open(l, None)?;
        match crate::since::log_start_utc(&log).and_then(|t| chrono::DateTime::from_timestamp(t as i64, 0)) {
            Some(t) => (Some(t.date_naive()), format!("the day {l} began, by the GPS time in it (UTC)")),
            None => (None, format!("{l} has no GPS time")),
        }
    } else {
        (Some(chrono::Local::now().date_naive()), "the clock of this computer, because --today was written".to_string())
    };
    let mut notes = vec![format!("{file}: {} record(s)", recs.len())];
    let mut checks = vec![];
    let mut rows = vec![];
    // The instruments, each by its name and serial.
    let mut by: BTreeMap<(String, String), Vec<&Record>> = BTreeMap::new();
    for r in &recs {
        by.entry((r.name.to_lowercase(), r.serial.clone())).or_default().push(r);
    }
    match date {
        Some(d) => notes.push(format!("the day is {d} ({source})")),
        None => notes.push(format!("there is no day: {source}, so there is nothing to compare with")),
    }
    for ((_, serial), list) in &by {
        let name = format!("Calibration of {} (serial {serial})", list[0].name);
        let Some(d) = date else {
            checks.push(Check::new(&name, Res::Not, format!("the flight log has no day: {source}")));
            continue;
        };
        let inforce = list.iter().filter(|r| r.last <= d).max_by_key(|r| r.last);
        match inforce {
            None => {
                let first = list.iter().map(|r| r.last).min().unwrap_or(d);
                checks.push(Check::new(&name, Res::Not, format!("no record of this instrument was in force on {d}: the first calibration in the file is on {first}, after it")));
                rows.push(json!({"instrument": list[0].name, "serial": serial, "result": "Not checked"}));
            }
            Some(r) => {
                let left = (r.next - d).num_days();
                let (since, valid) = ((d - r.last).num_days(), (r.next - r.last).num_days());
                let text = if left >= 0 { format!("done on {}, due on {}: {left} day(s) are left on {d}", r.last, r.next) } else { format!("done on {}, due on {}: it ran out {} day(s) before {d}", r.last, r.next, -left) };
                let res = if left >= 0 { Res::Pass } else { Res::Fail };
                checks.push(Check::new(&name, res, text).numbers(since as f64, valid as f64, left as f64, "days"));
                rows.push(json!({"instrument": r.name, "serial": serial, "last": r.last.to_string(), "next": r.next.to_string(), "days_left": left, "line": r.line, "result": res.word()}));
            }
        }
    }
    for n in &needs {
        if !recs.iter().any(|r| r.name.eq_ignore_ascii_case(n.trim())) {
            checks.push(Check::new(&format!("Calibration of {}", n.trim()), Res::Not, format!("there is no record of \"{}\" in {file}: nothing to hold against the day", n.trim())));
        }
    }
    let extra = json!({"file": file, "date": date.map(|d| d.to_string()), "date_from": source, "instruments": rows});
    Ok(calc::show("Calibration records", &notes, &checks, extra, a.has("--json")))
}
