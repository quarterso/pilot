//! `pilot permits RECORD.txt --date D --place LAT,LON --height H --need KIND` (row 46): the airspace, range and permission
//! record, held against one flight.

use crate::calc::{self, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records::{self, day};
use serde_json::json;

pub const HELP: &str = "pilot permits RECORD.txt --date 2026-12-22 --place 51.0,-1.0 --height 100 m --need airspace [--need range]... [--json]
  RECORD.txt: `Permit: REFERENCE | airspace|range|site|other | 2026-01-01 | 2026-12-31 | 400 ft | LAT,LON LAT,LON LAT,LON` (kind, first day, last day, highest height above ground, the area as 3 or more corners), and last `End: N`. Each kind that you --need must have a permit that holds on the day, contains the place and allows the height: PASS. A record of that kind that does not: FAIL. No record of that kind, or one with no reference yet (- or TBD): Not checked. The height is as the permit writes it (above ground); no chart or NOTAM is read.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn point(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    Some((calc::number(a)?, calc::number(b)?)).filter(|p| p.0.abs() <= 90. && p.1.abs() <= 180.)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--date", "--place", "--height", "--need"], &["--json"])?;
    let file = a.file("permits needs a record file")?.to_string();
    let lines = records::load(&file, &["permit"])?;
    let date = day(a.one("--date")?.ok_or("--date is needed: the day of the flight")?, 0)?;
    let place = a.one("--place")?.and_then(point).ok_or("--place is needed as LAT,LON, such as 51.0,-1.0")?;
    let height = a.q("--height", &[Dim::Length])?.ok_or("--height is needed, such as --height 100 m")?;
    if !(height.si >= 0.) {
        return Err("--height cannot be below 0".into());
    }
    let needs = a.all("--need");
    if needs.is_empty() {
        return Err("say which permits this flight needs: --need airspace, --need range, --need site".into());
    }
    let mut permits = vec![];
    for l in &lines {
        l.want(6, "Permit: REFERENCE | kind | from | to | 400 ft | LAT,LON LAT,LON LAT,LON")?;
        let kind = l.f[1].to_lowercase();
        if !["airspace", "range", "site", "other"].contains(&kind.as_str()) {
            return Err(format!("line {}: the kind is airspace, range, site or other", l.n));
        }
        let (from, to) = (day(&l.f[2], l.n)?, day(&l.f[3], l.n)?);
        if from > to {
            return Err(format!("line {}: it ends before it begins", l.n));
        }
        let max = field::qty(&l.f[4], &[Dim::Length], "the height").map_err(|e| format!("line {}: {e}", l.n))?;
        let area: Vec<(f64, f64)> = l.f[5].split_whitespace().map(|p| point(p).ok_or_else(|| format!("line {}: \"{p}\" is not LAT,LON", l.n))).collect::<Result<_, _>>()?;
        if area.len() < 3 {
            return Err(format!("line {}: an area has 3 corners or more", l.n));
        }
        let span = area.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) - area.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        if span > 180. {
            return Err(format!("line {}: an area across the date line is not read", l.n));
        }
        permits.push((l.f[0].clone(), kind, from, to, max, area));
    }
    let mut checks = vec![];
    for need in &needs {
        let kind = need.to_lowercase();
        let mut why = vec![];
        let mut good = None;
        let mut unnamed = false;
        for p in permits.iter().filter(|p| p.1 == kind) {
            let mut bad = vec![];
            if date < p.2 || date > p.3 {
                bad.push(format!("holds {} to {}", p.2, p.3));
            }
            if !crate::mission::inside(&p.5, place) {
                bad.push("the place is outside its area".to_string());
            }
            if field::over(height.si, p.4.si) {
                bad.push(format!("allows {}", p.4.show(p.4.si)));
            }
            if bad.is_empty() && !records::said(&p.0) {
                unnamed = true;
            } else if bad.is_empty() {
                good = Some(p.0.clone());
            } else {
                why.push(format!("{}: {}", p.0, bad.join(", ")));
            }
        }
        let name = format!("Permission: {kind}");
        checks.push(match good {
            Some(r) => Check::new(&name, Res::Pass, format!("{r} covers {date}, the place and {}", height.show(height.si))),
            None if unnamed => Check::new(&name, Res::Not, "the record that covers this flight has no reference, so nothing shows that it was given. Write its reference"),
            None if why.is_empty() => Check::new(&name, Res::Not, "there is no record of this kind"),
            None => Check::new(&name, Res::Fail, why.join("; ")),
        });
    }
    let notes = vec![format!("{file}: {} record(s). Only what is written there is checked", permits.len())];
    Ok(calc::show("Airspace, range and permission record", &notes, &checks, json!({"date": date.to_string()}), a.has("--json")))
}
