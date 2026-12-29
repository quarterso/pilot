//! `pilot monthly FOLDER NOTES.txt --month 2026-12` (row 140): the monthly report of the holder of a certificate of waiver or
//! authorization: the flights and hours from the logs, and what the holder states, compared with what the logs show.

use std::path::Path;

use chrono::{Datelike, Months, NaiveDate};

use crate::calc::{self, num, Check, Res};
use crate::failsafe::{self, Kind};
use crate::field::{self, Args, Dim};
use crate::flight::Flight;
use crate::records::{self, day, Line};
use crate::radiolink;
use crate::vehicle;
use serde_json::json;

pub const HELP: &str = "pilot monthly FOLDER NOTES.txt --month 2026-12 --today 2027-01-04 [--out REPORT.txt] [--json]
  FOLDER: the logs of the aircraft, each with its day in the name of the file. Without one the GPS time in the log gives the day, or the names of PX4 (2026-12-10/14_02_10.ulg, in UTC), by the time zone of this computer: Not checked when it was a different month somewhere on earth at that time. NOTES.txt, one record a line:
  `Authorization: number | holder`    `Aircraft: type | registration`    `Place: where the flights were`    `Pilot: NAME | 6.5 h` (each pilot with the hours on duty)
  `Lost link: 2026-12-05 | 12 s | what happened`    `Malfunction: 2026-12-05 | what`    `Deviation: DAY | what` (from an instruction of air traffic control)    `Coordination: DAY | what` (a problem with it)    `Accident: DAY | what`: a line for each, or the word none, such as `Deviation: none`
  `Flight without log: 2026-12-08 | 12 min | why`    `Item: name | text` (what your own authorization asks for besides)    `No flights: why` (for a month without any)    and last `End: N`
  A lost link that a log shows on a day without a Lost link line FAILS; more of them on a day than lines is Not checked. So is a folder without a flight and without a No flights line. A subject without a line, a field with only - or TBD, a log that cannot be read or may be cut, a log with no day in its name and no GPS time, one with a day before 2010 (a clock that was not set), and a month that is not over are Not checked. --out writes the report to sign, only when every check passes and never over a file that is there.
  This is not a form of the FAA, and no text of the FAA was read for its subjects: what has to be reported, by when and on which form (some holders file the UAS Monthly Flight Report of the FAA) stands in your own authorization. An accident has its own report (`pilot accident`).
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const SUBJECTS: [(&str, &str); 5] = [("lost link", "Lost link"), ("malfunction", "Malfunctions"), ("deviation", "Deviations from instructions"), ("coordination", "Coordination problems"), ("accident", "Accidents")];

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--month", "--today", "--out"], &["--json"])?;
    let [folder, file] = a.pos.as_slice() else { return Err("monthly needs the folder of the logs and the notes".into()) };
    let month = a.one("--month")?.ok_or("--month is needed, such as --month 2026-12")?;
    let first = day(&format!("{month}-01"), 0).map_err(|_| format!("--month {month}: write it as 2026-12"))?;
    let next = first.checked_add_months(Months::new(1)).ok_or("--month is too late")?;
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let lines = records::load(file, &["authorization", "aircraft", "place", "pilot", "lost link", "malfunction", "deviation", "coordination", "accident", "flight without log", "item", "no flights"])?;
    let inside = |d: NaiveDate| d >= first && d < next;
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let none = |l: &Line| l.f.len() == 1 && l.f[0].eq_ignore_ascii_case("none");
    let mut duty = 0.;
    let mut typed = vec![];
    for l in &lines {
        let at = |e: String| format!("{file}: line {}: {e}", l.n);
        let (n, shape) = match l.key.as_str() {
            "authorization" => (2, "Authorization: number | holder"),
            "aircraft" => (2, "Aircraft: type | registration"),
            "place" => (1, "Place: text"),
            "pilot" => (2, "Pilot: NAME | 6.5 h"),
            "item" => (2, "Item: name | text"),
            "no flights" => (1, "No flights: why"),
            "flight without log" => (3, "Flight without log: 2026-12-08 | 12 min | why"),
            _ if none(l) => {
                if of(&l.key).len() > 1 {
                    return Err(at(format!("{} is none, and there is a different line for it", l.key)));
                }
                continue;
            }
            "lost link" => (3, "Lost link: 2026-12-05 | 12 s | what happened, or Lost link: none"),
            _ => (2, "Malfunction: 2026-12-05 | what, or Malfunction: none"),
        };
        l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
        if ["authorization", "aircraft", "place", "pilot", "item", "no flights"].contains(&l.key.as_str()) {
            if l.key == "pilot" {
                duty += field::positive(field::qty(&l.f[1], &[Dim::Time], "the hours").map_err(at)?, "the hours").map_err(at)?.si;
            }
            continue;
        }
        let on = day(&l.f[0], l.n).map_err(|e| format!("{file}: {e}"))?;
        if !inside(on) {
            return Err(at(format!("{on} is not in {month}")));
        }
        if l.f.len() == 3 {
            let long = field::positive(field::qty(&l.f[1], &[Dim::Time], "the time").map_err(at)?, "the time").map_err(at)?.si;
            if l.key == "flight without log" {
                typed.push((on, long, l.f[2].clone()));
            }
        }
    }
    let mut checks = vec![];
    for (key, name) in [("authorization", "Authorization"), ("aircraft", "Aircraft"), ("place", "Place"), ("pilot", "Pilots")] {
        if of(key).is_empty() {
            checks.push(Check::new(name, Res::Not, "not given. Enter its line"));
        }
    }

    // A line that names nothing gives nothing.
    for l in &lines {
        if l.f.iter().any(|x| !records::said(x)) || l.key == "pilot" && !records::named(&l.f[0]) {
            checks.push(Check::new(&format!("Line {}", l.n), Res::Not, format!("the line \"{}\" has a field that says nothing: {}", l.key, l.f.join(" | "))));
        }
    }

    let dir = Path::new(folder);
    std::fs::read_dir(dir).map_err(|e| format!("{folder}: {e}"))?;
    let (all, skipped) = vehicle::flights_told(dir, |_, _| {});
    let mut flown: Vec<(NaiveDate, String, f64)> = vec![];
    let mut lost: Vec<(NaiveDate, String)> = vec![];
    // Topics that nobody here can read can hold a lost link or an event, and "none" is no answer for them.
    let mut not_read: Vec<String> = vec![];
    let mut open: Vec<String> = skipped.iter().map(|s| format!("not searched: {s}")).collect();
    for f in all.iter().rev() {
        let name = quarter_report::place::within(&f.file, dir);
        // The same log twice is one flight.
        if f.is_copy() {
            continue;
        }
        let named = |p: Option<&std::ffi::OsStr>| p.and_then(|n| vehicle::find_day(&n.to_string_lossy())).is_some();
        if !f.sure && !named(f.file.parent().and_then(|p| p.file_name())) {
            open.push(format!("{name}: its name has no day, so its month cannot be determined"));
            continue;
        }
        let on = day(&vehicle::date(f.day), 0)?;
        // The day of a folder can be that of a copy, or that when the vehicle was built. A flight that it puts into this month is
        // still looked at, so a lost link in it is not missed.
        if !f.sure {
            open.push(format!("{name}: its day is only in the name of its folder, and no GPS time in the log confirms it, so its month cannot be determined. Write the day in the name of the file"));
        }
        // By the time zone of this computer. Where it was flown it can be the day before or after, and so another month.
        let (from, to) = f.days();
        if inside(day(&vehicle::date(from), 0)?) != inside(day(&vehicle::date(to), 0)?) {
            open.push(format!("{name}: its day {on} is from its UTC time and the time zone of this computer. In another time zone it can be in a different month. Write the day in the name of the file"));
        }
        if !inside(on) {
            // With a clock that was not set the flight can be of this month.
            if f.day < vehicle::FIRST_DAY {
                open.push(format!("{name}: it is dated before 2010 (a clock that was not set), so its month cannot be determined"));
            }
            continue;
        }
        if let Some(why) = &f.wrong {
            open.push(format!("{name}: {why}"));
            continue;
        }
        if f.cut {
            open.push(format!("{name}: the log may be cut, so its flight time may be too short"));
        }
        match f.air {
            None => open.push(format!("{name}: the log does not show the flight time")),
            // A log of the ground is no flight.
            Some(t) if t <= 0. => {}
            Some(t) => flown.push((on, name.clone(), t)),
        }
        let log = crate::log::read_path(&f.file, None).map_err(|e| format!("{name}: {}", e.message))?;
        not_read.extend(log.topics_not_read(3).map(|t| format!("{name}: {t}")));
        let flight = Flight::new(log);
        lost.extend(radiolink::on_from_start(&flight.log).first().map(|n| (on, format!("{name}: {n} is on from the start"))));
        // One loss is told by a flag and by a message: what comes within 10 s of the last is the same one.
        let mut before = f64::NEG_INFINITY;
        for e in failsafe::events(&flight).into_iter().filter(|e| matches!(e.kind, Kind::Radio | Kind::Ground)) {
            if e.t - before > 10. {
                lost.push((on, format!("{name} at {} s: {}", num(e.t), e.text)));
            }
            before = e.t;
        }
    }
    // Files that can hold a flight and that Pilot does not read as one.
    for p in vehicle::walk(dir).0.into_iter().filter(|p| !vehicle::is_log(p)) {
        let end = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ["csv", "log", "dat", "px4log", "zip", "gz", "7z"].contains(&end.as_str()) {
            open.push(format!("{}: it may be a log, and it was not read", quarter_report::place::within(&p, dir)));
        }
    }
    let count = flown.len() + typed.len();
    match (count, of("no flights").is_empty()) {
        (0, true) => open.push("there is no flight in this month. If that is right, write No flights: why".into()),
        (1.., false) => return Err(format!("{file}: it says No flights, and there are {count}")),
        _ => {}
    }
    checks.push(if open.is_empty() { Check::new("Logs", Res::Pass, format!("{} flight(s) with a log", flown.len())) } else { Check::new("Logs", Res::Not, open.join("; ")) });
    checks.push(if today >= next { Check::new("Month", Res::Pass, format!("{month} is over")) } else { Check::new("Month", Res::Not, format!("{month} is not over on {today}: flights can still come")) });
    for (key, name) in SUBJECTS {
        let mine = of(key);
        let told: Vec<&Line> = mine.iter().copied().filter(|l| !none(l)).collect();
        if key == "lost link" {
            let missing: Vec<String> = lost.iter().filter(|(on, _)| !told.iter().any(|l| l.f[0] == on.to_string())).map(|x| x.1.clone()).collect();
            if !missing.is_empty() {
                checks.push(Check::new(name, Res::Fail, format!("the logs show a lost link that the notes do not have: {}", missing.join("; "))));
                continue;
            }
            let more: Vec<String> = lost.iter().map(|x| x.0).collect::<std::collections::BTreeSet<_>>().into_iter().filter(|on| lost.iter().filter(|x| x.0 == *on).count() > told.iter().filter(|l| l.f[0] == on.to_string()).count()).map(|on| on.to_string()).collect();
            if !more.is_empty() {
                checks.push(Check::new(name, Res::Not, format!("the logs show more lost links than the notes have on {}: {}", more.join(", "), lost.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join("; "))));
                continue;
            }
        }
        checks.push(if mine.is_empty() { Check::new(name, Res::Not, "not given. Enter a line, or none") } else { Check::new(name, Res::Pass, if told.is_empty() { "none, as stated".to_string() } else { format!("{} stated", told.len()) }) });
    }

    let logged: f64 = flown.iter().map(|f| f.2).sum();
    let without: f64 = typed.iter().map(|t| t.1).sum();
    let mut notes = vec![format!("{month}: {count} flight(s), {} h of flight time ({} h from logs, {} h typed), {} h of duty", num((logged + without) / 3600.), num(logged / 3600.), num(without / 3600.), num(duty / 3600.))];
    notes.extend(not_read.iter().cloned());
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        let mut s = format!("Monthly report, {} {}\n\n", ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][first.month0() as usize], first.year());
        for (key, name) in [("authorization", "Authorization"), ("aircraft", "Aircraft"), ("place", "Place"), ("pilot", "Pilot and duty time")] {
            of(key).iter().for_each(|l| s += &format!("{name}: {}\n", l.f.join(", ")));
        }
        s += &format!("\nFlights: {count}\nFlight time: {} h\n", num((logged + without) / 3600.));
        flown.iter().for_each(|(on, name, t)| s += &format!("  {on}  {} min  {name}\n", num(t / 60.)));
        typed.iter().for_each(|(on, t, why)| s += &format!("  {on}  {} min  without a log: {why}\n", num(t / 60.)));
        of("no flights").iter().for_each(|l| s += &format!("  No flights: {}\n", l.f[0]));
        for (key, name) in SUBJECTS {
            s += &format!("\n{name}\n");
            of(key).iter().for_each(|l| s += &format!("  {}\n", l.f.join(", ")));
        }
        of("item").iter().for_each(|l| s += &format!("\n{}\n  {}\n", l.f[0], l.f[1]));
        // The report is signed: what a "none" above does not cover stands in it.
        if !not_read.is_empty() {
            s += "\nNot read from the logs\n";
            not_read.iter().for_each(|n| s += &format!("  {n}\n"));
        }
        s += "\nI have checked this report. Name: ____________________  Signature: ____________________  Date: ________\n";
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Monthly report", &notes, &checks, json!({"flights": count, "flight_hours": (logged + without) / 3600., "duty_hours": duty / 3600.}), a.has("--json")))
}
