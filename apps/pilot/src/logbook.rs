//! `pilot logbook FOLDER --notes NOTES.txt` (row 125): one book for one vehicle: every flight with its time, firmware and payload,
//! the hours, the age of the parts, the work that was done and the squawks.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::Args;
use crate::flightconfig::firmware;
use crate::records::{self, day};
use crate::squawks;
use crate::vehicle::{self, Book};
use serde_json::json;

pub const HELP: &str = "pilot logbook FOLDER --notes NOTES.txt --squawks LIST.txt --today 2026-12-24 [--out BOOK.txt] [--json]
  FOLDER: the logs of one vehicle, each with its day in its name (without one the GPS time in the log gives the day, or the names of PX4, 2026-12-10/14_02_10.ulg in UTC, by the time zone of this computer), and vehicle.toml (name, [[part]] with since and hours, [[did]] with when and what), as for `pilot book`.
  NOTES.txt: `Payload: 2026-12-05 | camera, 240 g` for every flight of a day, or `Payload: NAME OF A LOG | none` for one flight; `Firmware: 2026-12-05 | 4.5.7` for a log that does not name it; and last `End: N`. LIST.txt: the squawks, as for `pilot squawks`; the vehicle has the name of vehicle.toml there.
  FAIL: a part at its limit of hours, or an open squawk that grounds the vehicle. Not checked: a log that cannot be read, may be cut, has no day in its name and no GPS time, does not show its flight time, a flight without a firmware or a payload, or hours of a part that may be too few. --out writes the book as it is, with everything that is open at its top, and never over a file.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Flight {
    day: String,
    name: String,
    minutes: Option<f64>,
    firmware: Option<String>,
    payload: Option<String>,
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--notes", "--squawks", "--today", "--out"], &["--json"])?;
    let folder = a.file("logbook needs the folder of one vehicle")?;
    let dir = Path::new(folder);
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let notes_file = a.one("--notes")?.ok_or("--notes is needed: the payload of each flight")?;
    let list = squawks::list(a.one("--squawks")?.ok_or("--squawks is needed: the list of the squawks")?, today)?;
    let text = quarter_report::read_text(dir.join("vehicle.toml"), crate::LARGEST_FILE).map_err(|e| format!("{folder}/vehicle.toml: {e}"))?;
    let book = Book::read(&text).map_err(|e| format!("vehicle.toml: {e}"))?;
    if book.name.trim().is_empty() {
        return Err("vehicle.toml: the vehicle has no name. Write name = \"...\"".into());
    }
    let lines = records::load(notes_file, &["payload", "firmware"])?;
    for (i, l) in lines.iter().enumerate() {
        l.want(2, "Payload: 2026-12-05 | camera, 240 g").map_err(|e| format!("{notes_file}: {e}"))?;
        if lines[..i].iter().any(|m| m.key == l.key && m.f[0] == l.f[0]) {
            return Err(format!("{notes_file}: line {}: {} has two lines for {}", l.n, l.f[0], l.key));
        }
    }
    // What stands for a log by its name counts before what stands for its day.
    let mut used = vec![false; lines.len()];
    let (all, skipped) = vehicle::flights_told(dir, |_, _| {});
    let mut open: Vec<String> = skipped.iter().map(|s| format!("not searched: {s}")).collect();
    let mut flights: Vec<Flight> = vec![];
    for f in all.iter().rev() {
        let name = quarter_report::place::within(&f.file, dir);
        if let Some(why) = &f.wrong {
            // The same log twice is one flight.
            if !why.starts_with("copy of ") {
                open.push(format!("{name}: {why}"));
            }
            continue;
        }
        let named = |p: Option<&std::ffi::OsStr>| p.and_then(|n| vehicle::find_day(&n.to_string_lossy())).is_some();
        if !f.sure && !named(f.file.parent().and_then(|p| p.file_name())) {
            open.push(format!("{name}: its name has no day, and the day that the file was written was used"));
        } else if !f.sure {
            open.push(format!("{name}: its day is only in the name of its folder, and no GPS time in the log confirms it. Write the day in the name of the file"));
        }
        let on = vehicle::date(f.day);
        if f.cut {
            open.push(format!("{name}: the log may be cut, so its flight time may be too short"));
        }
        if f.air.is_none() {
            open.push(format!("{name}: the log does not show the flight time"));
        }
        let mut said = |key: &str| -> Option<String> {
            let i = [&name, &on].into_iter().find_map(|w| lines.iter().position(|l| l.key == key && quarter_report::place::shown(Path::new(&l.f[0])) == *w))?;
            used[i] = true;
            Some(lines[i].f[1].clone())
        };
        let bytes = quarter_report::read_file(&f.file, crate::LARGEST_FILE).map_err(|e| format!("{name}: {e}"))?;
        let log = crate::log::read_opened(&f.file, &bytes, None).map_err(|e| format!("{name}: {}", e.message))?;
        let typed = said("firmware");
        let firmware = firmware(&log, &bytes).or_else(|| typed.map(|t| format!("{t} (typed)")));
        let payload = said("payload");
        if firmware.is_none() {
            open.push(format!("{name}: its firmware is not known. Enter Firmware: {on} | version"));
        }
        if payload.is_none() {
            open.push(format!("{name}: its payload is not known. Enter Payload: {on} | what, or none"));
        }
        flights.push(Flight { day: on, name, minutes: f.air.map(|a| a / 60.), firmware, payload });
    }
    if let Some(i) = used.iter().position(|u| !u) {
        open.push(format!("{notes_file}: line {}: there is no flight for {}", lines[i].n, lines[i].f[0]));
    }
    let hours = flights.iter().filter_map(|f| f.minutes).sum::<f64>() / 60.;
    let mut checks = vec![];
    checks.push(if flights.is_empty() { Check::new("Flights", Res::Not, "there is no flight in this folder") } else if open.is_empty() { Check::new("Flights", Res::Pass, format!("{} flight(s), {} h", flights.len(), num(hours))) } else { Check::new("Flights", Res::Not, open.join("; ")) });
    let ages = book.ages_told(&all, &skipped);
    for p in &ages {
        let unread = p.part.unread();
        let why: Vec<&str> = p.doubts.iter().map(String::as_str).chain(unread).collect();
        let text = if why.is_empty() { p.words() } else { format!("{}: {}", p.words(), why.join("; ")) };
        checks.push(Check::new(&format!("Part: {}", p.part.name), if p.due { Res::Fail } else if unread.is_some() || p.used.is_some() && !p.doubts.is_empty() { Res::Not } else { Res::Pass }, text));
    }
    let mine: Vec<&squawks::Squawk> = list.iter().filter(|s| s.vehicle.eq_ignore_ascii_case(book.name.trim())).collect();
    let grounding: Vec<&str> = mine.iter().filter(|s| s.closed.is_none() && s.grounds).map(|s| s.id.as_str()).collect();
    checks.push(if mine.is_empty() {
        Check::new("Squawks", Res::Not, format!("the list has no line for \"{}\", so nothing says that it has none", book.name))
    } else if grounding.is_empty() && mine.iter().any(|s| s.doubtful()) {
        let ids: Vec<&str> = mine.iter().filter(|s| s.doubtful()).map(|s| s.id.as_str()).collect();
        Check::new("Squawks", Res::Not, format!("the Closed line of {} names no person or does not say what was done", ids.join(", ")))
    } else if grounding.is_empty() {
        Check::new("Squawks", Res::Pass, format!("{} open, none grounds it", mine.iter().filter(|s| s.closed.is_none()).count()))
    } else {
        Check::new("Squawks", Res::Fail, format!("grounded by {}", grounding.join(", ")))
    });
    for d in book.did.iter().filter(|d| vehicle::find_day(&d.when).is_none()) {
        checks.push(Check::new("Work", Res::Not, format!("\"{}\" has no day such as 2026-12-01", d.what)));
    }

    let mut s = format!("Logbook of {}, {today}\n\n", book.name);
    let left: Vec<&Check> = checks.iter().filter(|c| c.res != Res::Pass).collect();
    s += &if left.is_empty() { "Nothing is open.\n".to_string() } else { format!("OPEN\n{}", left.iter().map(|c| format!("  {}: {}: {}\n", c.res.word(), c.name, c.text)).collect::<String>()) };
    s += &format!("\nFLIGHTS: {}, {} h flight time\n", flights.len(), num(hours));
    let or = |x: &Option<String>| x.clone().unwrap_or_else(|| "not known".into());
    for f in &flights {
        s += &format!("  {}  {} min  {}  firmware {}, payload {}\n", f.day, f.minutes.map_or("?".into(), num), f.name, or(&f.firmware), or(&f.payload));
    }
    s += "\nPARTS\n";
    ages.iter().for_each(|p| s += &format!("  {}, since {}: {}\n", p.part.name, p.part.since, p.words()));
    s += "\nWORK DONE\n";
    book.history().iter().for_each(|d| s += &format!("  {}  {}\n", d.when, d.what));
    s += "\nSQUAWKS\n";
    for q in &mine {
        s += &match &q.closed {
            None => format!("  {}  {}: {} (open{})\n", q.opened, q.id, q.text, if q.grounds { ", GROUNDS THE VEHICLE" } else { "" }),
            Some((d, who, what)) => format!("  {}  {}: {} (closed {d} by {who}: {what})\n", q.opened, q.id, q.text),
        };
    }
    let mut notes = vec![];
    if let Some(out) = a.one("--out")? {
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    if !a.has("--json") {
        println!("{s}");
    }
    let rows: Vec<_> = flights.iter().map(|f| json!({"day": f.day, "log": f.name, "minutes": f.minutes, "firmware": f.firmware, "payload": f.payload})).collect();
    let work: Vec<_> = book.history().iter().map(|d| json!({"when": d.when, "what": d.what})).collect();
    Ok(calc::show(&format!("Logbook of {}", book.name), &notes, &checks, json!({"vehicle": book.name, "flights": rows, "flight_hours": hours, "work": work}), a.has("--json")))
}
