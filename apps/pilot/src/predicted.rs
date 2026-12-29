//! `pilot launch LOG --against ROCKET.ork --within "Apogee: 10 %"` (row 88): a flown rocket held against its prediction, each
//! number inside its own band.

use crate::altimeter::UP;
use crate::calc::{self, num, Check, Res};
use crate::field;
use crate::flight::Flight;
use crate::launch::{ascent, is_simulation, read_by_ascent, Beside};
use crate::usable;

/// The numbers that `launch::beside` can give.
const NAMES: [&str; 10] = ["Apogee", "Time to apogee", "Max speed", "Max acceleration", "Burnout", "Descent rate", "Descent rate, drogue", "Descent rate, main", "Landing speed", "Flight time"];

/// How far the flight may be from the prediction, in percent of the prediction. Without a name it is for every number that
/// has no band of its own.
pub struct Band {
    name: Option<&'static str>,
    percent: f64,
}

/// "10 %" or "Apogee: 10 %".
pub fn bands(texts: &[String]) -> Result<Vec<Band>, String> {
    let mut out: Vec<Band> = vec![];
    for text in texts {
        let (name, size) = match text.rsplit_once(':') {
            Some((n, s)) => (Some(NAMES.iter().copied().find(|x| x.eq_ignore_ascii_case(n.trim())).ok_or_else(|| format!("--within: \"{}\" is not one of: {}", n.trim(), NAMES.join("; ")))?), s),
            None => (None, text.as_str()),
        };
        let percent = size.trim().strip_suffix('%').and_then(calc::number).filter(|p| *p > 0.).ok_or_else(|| format!("--within \"{text}\": write a band above 0 in percent, such as \"Apogee: 10 %\""))?;
        if out.iter().any(|b| b.name == name) {
            return Err(format!("--within is written twice for {}", name.unwrap_or("every number")));
        }
        out.push(Band { name, percent });
    }
    Ok(out)
}

/// Why this flight and this prediction say nothing about each other. `other` is the file of the prediction, and `config` the
/// configuration of its rocket when one was named.
pub fn doubts(flown: &Flight, predicted: &Flight, other: &std::path::Path, config: Option<&str>) -> Result<Vec<String>, String> {
    let of = |f: &Flight| {
        let read = [read_by_ascent(&f.log), vec![UP.to_string()]].concat();
        [usable::doubts_on(&f.log, &read), usable::lacks(&f.log, &read)].concat()
    };
    let mut v = of(flown);
    v.extend(of(predicted).into_iter().map(|d| format!("the prediction: {d}")));
    v.extend(flown.looks.iter().filter(|l| l.title.ends_with("of the flight are missing")).map(|l| l.title.clone()));
    for (who, f) in [("flight", flown), ("prediction", predicted)] {
        if is_simulation(&f.log) {
            continue;
        }
        let Some(a) = ascent(&f.log) else {
            v.push(format!("the {who} has no launch"));
            continue;
        };
        // Without the pad in the log the height is counted from where the log began, unless the altimeter counts from the pad.
        if !a.launch_seen && f.log.info.get("heights").is_none_or(|h| h != "pad") {
            v.push(format!("the log of the {who} begins after the launch, so its heights are not from the pad"));
        }
        if a.last > 0.95 * a.top {
            v.push(format!("the log of the {who} ends before the rocket came down, so it may have gone higher and faster"));
        }
    }
    if is_simulation(&flown.log) {
        v.push("the flight is itself a simulation".into());
    }
    if other.extension().is_some_and(|e| e.eq_ignore_ascii_case("ork")) {
        let bytes = quarter_report::read_file(other, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", other.display()))?;
        let mut file = crate::rocket::ork::open(&bytes).map_err(|e| format!("{}: {e}", other.display()))?;
        if let Some(c) = config {
            file.pick(c).map_err(|e| format!("{}: {e}", other.display()))?;
        }
        v.extend(crate::rocket::ready(&file).0.not_this().into_iter().map(|w| format!("the prediction is not for this rocket: {w}")));
    }
    Ok(v)
}

pub fn judge(rows: &[Beside], bands: &[Band], doubts: &[String]) -> Vec<Check> {
    let any = bands.iter().find(|b| b.name.is_none()).map(|b| b.percent);
    let mut out = vec![];
    for name in NAMES {
        let own = bands.iter().find(|b| b.name == Some(name)).map(|b| b.percent);
        let row = rows.iter().find(|r| r.name == name);
        // A band for everything asks only for what one of the two has.
        let Some(band) = own.or(any.filter(|_| row.is_some())) else { continue };
        let Some((r, off)) = row.and_then(|r| Some((r, r.off()?))) else {
            out.push(Check::new(name, Res::Not, "the flight or the prediction does not have it"));
            continue;
        };
        let text = format!("flown {} {u}, predicted {} {u}, off {off:+.1} %, at most {} % either way", num(r.flown.unwrap_or(f64::NAN)), num(r.other.unwrap_or(f64::NAN)), num(band), u = r.unit);
        let check = if !doubts.is_empty() {
            Check::new(name, Res::Not, format!("{text}. {}", doubts.join("; ")))
        } else {
            Check::new(name, if field::over(off.abs(), band) { Res::Fail } else { Res::Pass }, text)
        };
        out.push(check.numbers(off, band, band - off.abs(), "%"));
    }
    out
}
