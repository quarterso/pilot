//! `pilot gonogo POLL.txt` (row 43): the poll of the stations and the weather on the day, and the page to sign.
//! `pilot site ASSESSMENT.txt` (row 45): the record of the assessment of airspace, people and ground hazards.

use chrono::NaiveDateTime;

use crate::calc::{self, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records::{self, day};
use serde_json::json;

pub const HELP: &str = "pilot gonogo POLL.txt --weather LIMITS.txt --values VALUES.txt --now 2026-12-23T10:00Z --max-poll-age \"30 min\" [--out PAGE.txt] [--json]
  POLL.txt: `Station: NAME` for every station that must answer, `Answer: NAME | go|no-go | who | 2026-12-23T09:50Z | note` (write - for no note), and `End: N`. LIMITS.txt and VALUES.txt are those of `pilot weather`; the limits must have an Age line, so that old weather is not passed. GO only when every station's latest answer up to --now is go, given no more than --max-poll-age before it, and every weather limit holds. An answer dated after --now is Not checked and replaces none. A no-go of anyone is NO-GO. A go that names no person (-) is Not checked. --out writes the page with the decision boxes and lines to sign; a person decides.
  exit 0 GO, 3 NO-GO, 5 Not checked, 2 bad input";

pub const SITE_HELP: &str = "pilot site ASSESSMENT.txt --date 2026-12-23 --place LAT,LON --max-age-days 30 [--json]
  ASSESSMENT.txt: `Place: LAT,LON | 300 m` (where it was made and how far round it holds), then `Airspace: what was found | what is done about it | ok|not-ok | who | 2026-12-20`, the same for `People:` and `Ground:` (ground hazards), and `End: N`. All three are needed. PASS: each has a finding and a name, all ok, made on or before --date and no older than --max-age-days, and --place inside the radius. No chart, NOTAM or rule is read: the finding is yours.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn moment(s: &str, what: &str) -> Result<NaiveDateTime, String> {
    let body = s.trim().strip_suffix('Z').ok_or_else(|| format!("{what}: \"{s}\" ends with Z, for UTC (2026-12-23T09:50Z)"))?;
    NaiveDateTime::parse_from_str(body, "%Y-%m-%dT%H:%M").map_err(|_| format!("{what}: \"{s}\" should look like 2026-12-23T09:50Z"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--weather", "--values", "--now", "--max-poll-age", "--out"], &["--json"])?;
    let file = a.file("gonogo needs a poll")?.to_string();
    let now_text = a.one("--now")?.ok_or("--now is needed: the time of the decision, UTC")?;
    let now = moment(now_text, "--now")?;
    let oldest = field::positive(a.q("--max-poll-age", &[Dim::Time])?.ok_or("--max-poll-age is needed: how old an answer may be")?, "--max-poll-age")?.si;
    let limits = a.one("--weather")?.ok_or("--weather is needed: your limits")?;
    let values = a.one("--values")?.ok_or("--values is needed: the weather on the day")?;
    let lines = records::load(&file, &["station", "answer"])?;
    let mut stations: Vec<String> = vec![];
    for l in lines.iter().filter(|l| l.key == "station") {
        l.want(1, "Station: NAME")?;
        if stations.iter().any(|s| s.eq_ignore_ascii_case(&l.f[0])) {
            return Err(format!("line {}: the station {} is written twice", l.n, l.f[0]));
        }
        stations.push(l.f[0].clone());
    }
    if stations.is_empty() {
        return Err("write at least one Station line".into());
    }
    // (station, go, who, when, note)
    let mut answers = vec![];
    for l in lines.iter().filter(|l| l.key == "answer") {
        l.want(5, "Answer: NAME | go | who | 2026-12-23T09:50Z | note")?;
        let station = stations.iter().find(|s| s.eq_ignore_ascii_case(&l.f[0])).ok_or_else(|| format!("line {}: there is no station {}", l.n, l.f[0]))?;
        let go = match l.f[1].to_lowercase().as_str() {
            "go" => true,
            "no-go" => false,
            _ => return Err(format!("line {}: the answer is go or no-go", l.n)),
        };
        let when = moment(&l.f[3], &format!("line {}", l.n))?;
        answers.push((station.clone(), go, l.f[2].clone(), when, l.f[4].clone()));
    }
    let mut checks = vec![];
    for s in &stations {
        // The latest answer up to --now counts. One dated after it has a mistyped time, so it takes the place of no answer
        // and is said apart.
        let latest = answers.iter().filter(|x| x.0 == *s && x.3 <= now).map(|x| x.3).max();
        // Two answers of one minute that differ: the no-go counts.
        let said = latest.and_then(|t| answers.iter().filter(|x| x.0 == *s && x.3 == t).min_by_key(|x| x.1));
        let later = answers.iter().filter(|x| x.0 == *s && x.3 > now).min_by_key(|x| x.1);
        let who = |x: &(String, bool, String, NaiveDateTime, String)| format!("{} at {}Z: {}", x.2, x.3.format("%Y-%m-%dT%H:%M"), x.4);
        match said {
            Some(x) if !x.1 => checks.push(Check::new(s, Res::Fail, format!("NO-GO from {}", who(x)))),
            Some(x) if field::over((now - x.3).num_seconds() as f64, oldest) => checks.push(Check::new(s, Res::Not, format!("the answer of {} is too old", who(x)))),
            Some(x) if !records::named(&x.2) => checks.push(Check::new(s, Res::Not, format!("the go at {}Z names no person. Write who gave it", x.3.format("%Y-%m-%dT%H:%M")))),
            Some(x) => checks.push(Check::new(s, Res::Pass, format!("go from {}", who(x)))),
            None if later.is_none() => checks.push(Check::new(s, Res::Not, "no answer")),
            None => {}
        }
        // A no-go of anyone is NO-GO, whatever time stands beside it.
        match later {
            Some(x) if !x.1 => checks.push(Check::new(s, Res::Fail, format!("NO-GO from {}, which is after --now", who(x)))),
            Some(x) => checks.push(Check::new(s, Res::Not, format!("the answer of {} is after --now", who(x)))),
            None => {}
        }
    }
    let weather: Vec<String> = [limits, "--values", values, "--now", now_text].iter().map(|s| s.to_string()).collect();
    let w = crate::weather::judge(&weather)?;
    if !w.limits.iter().any(|l| l == "age") {
        checks.push(Check::new("Weather age", Res::Not, "the limits have no Age line, so old weather could pass"));
    }
    if w.limits.iter().all(|l| l == "age") {
        checks.push(Check::new("Weather limits", Res::Not, "there is no limit on the weather itself"));
    }
    checks.extend(w.checks.into_iter().map(|mut c| {
        c.name = format!("Weather {}", c.name);
        c
    }));
    let code = calc::exit_code(&checks);
    let result = match code { 0 => "GO", 3 => "NO-GO", _ => "NOT CHECKED" };
    let mut notes = w.notes;
    notes.push(format!("Result: {result}. A person decides"));
    if let Some(out) = a.one("--out")? {
        let mut page = format!("GO / NO-GO at {now_text}\nResult of the checks: {result}\n\n");
        for c in &checks {
            page += &format!("{:<12} {}: {}\n", c.res.word(), c.name, c.text);
        }
        page += "\nDecision:  [ ] GO   [ ] NO-GO\nDecided by: ______________________  signature ______________________  time ______\n\n";
        for s in &stations {
            page += &format!("{s}: ______________________  signature ______________________\n");
        }
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, page.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    }
    Ok(calc::show("Go or no-go", &notes, &checks, json!({"decision": result}), a.has("--json")))
}

fn point(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    calc::number(a).zip(calc::number(b)).filter(|p| p.0.abs() <= 90. && p.1.abs() <= 180.)
}

/// Metres between two places on a sphere of 6371008.8 m.
fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p, q) = (a.0.to_radians(), b.0.to_radians());
    let h = ((q - p) / 2.).sin().powi(2) + p.cos() * q.cos() * ((b.1 - a.1).to_radians() / 2.).sin().powi(2);
    2. * 6_371_008.8 * h.sqrt().min(1.).asin()
}

pub fn site(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--date", "--place", "--max-age-days"], &["--json"])?;
    let file = a.file("site needs an assessment")?.to_string();
    let lines = records::load(&file, &["place", "airspace", "people", "ground"])?;
    let date = day(a.one("--date")?.ok_or("--date is needed: the day of the flight")?, 0)?;
    let here = a.one("--place")?.and_then(point).ok_or("--place is needed as LAT,LON")?;
    let oldest = a.whole("--max-age-days", 0.)?.ok_or("--max-age-days is needed: how old an assessment may be")?;
    let places: Vec<_> = lines.iter().filter(|l| l.key == "place").collect();
    let [made] = places.as_slice() else { return Err("write one Place line: Place: LAT,LON | 300 m".into()) };
    made.want(2, "Place: LAT,LON | 300 m")?;
    let centre = point(&made.f[0]).ok_or_else(|| format!("line {}: not LAT,LON", made.n))?;
    let radius = field::positive(field::qty(&made.f[1], &[Dim::Length], "the radius").map_err(|e| format!("line {}: {e}", made.n))?, "the radius")?;
    let far = apart(centre, here);
    let mut checks = vec![if field::over(far, radius.si) {
        Check::new("Place", Res::Fail, format!("{} m from the place assessed, which holds {}", calc::num(far), radius.show(radius.si)))
    } else {
        Check::new("Place", Res::Pass, format!("{} m from the place assessed", calc::num(far)))
    }];
    for (key, name) in [("airspace", "Airspace"), ("people", "People"), ("ground", "Ground hazards")] {
        let mine: Vec<_> = lines.iter().filter(|l| l.key == key).collect();
        if mine.is_empty() {
            checks.push(Check::new(name, Res::Not, "nothing is written"));
        }
        for l in mine {
            l.want(5, "Airspace: found | done about it | ok | who | 2026-12-20")?;
            let ok = match l.f[2].to_lowercase().as_str() {
                "ok" => true,
                "not-ok" => false,
                _ => return Err(format!("line {}: write ok or not-ok", l.n)),
            };
            let made = day(&l.f[4], l.n)?;
            let age = (date - made).num_days();
            let text = format!("{}; {} ({} on {made})", l.f[0], l.f[1], l.f[3]);
            checks.push(if !ok {
                Check::new(name, Res::Fail, text)
            } else if age < 0 {
                Check::new(name, Res::Not, format!("dated after the flight day: {text}"))
            } else if age as u64 > oldest as u64 {
                Check::new(name, Res::Not, format!("{age} days old: {text}"))
            } else if !records::said(&l.f[0]) {
                Check::new(name, Res::Not, format!("it does not say what was found: {text}"))
            } else if !records::named(&l.f[3]) {
                Check::new(name, Res::Not, format!("it names no person who looked: {text}"))
            } else {
                Check::new(name, Res::Pass, text)
            });
        }
    }
    Ok(calc::show("Site assessment", &[], &checks, json!({"date": date.to_string()}), a.has("--json")))
}
