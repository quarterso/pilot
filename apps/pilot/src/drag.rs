//! `pilot drag LOG` (row 67): drag from flight data, out of steady power-off glides in still air.
//! sin(path angle) = sink / V, L = W cos, CL = L / (q S). D = W x (loss of the energy height h + V^2/2g) / V, CD = D / (q S).
//! With three or more glides, CD = CD0 + k CL^2 by least squares. No limit is built in: the speed band is the person's own.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::log::{FlightLog, Series};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot drag LOG --mass \"2 kg\" --area \"0.5 m2\" --density \"1.2 kg/m3\" --alt NAME --tas NAME --speed-band \"1 m/s\" --glide FROM:TO [--glide FROM:TO ...] (--throttle NAME --off-below NUMBER | --no-motor) [--fit-cl-range NUMBER] [--alt-unit m] [--tas-unit m/s] [--time COLUMN] [--json]
  drag from steady power-off glides. FROM and TO are seconds on the log's clock. --tas is true airspeed (not indicated). --speed-band is your own limit on the difference between the fastest and slowest airspeed of a glide. --throttle is judged in the signal's own numbers: any sample above --off-below, and the glide is not used. Vertical air motion, a turning or windmilling propeller and a changing attitude are not seen: fly straight, in still air. With three or more glides, CD = CD0 + k CL^2 is fitted when the highest and lowest CL are at least --fit-cl-range apart (your own number; without it there is no fit).
  exit 0 every glide gave a point, 5 some did not, 2 bad input";

const G: f64 = 9.80665;

/// A typed number with exactly this unit, above 0.
fn typed(a: &Args, k: &str, unit: &str) -> Result<f64, String> {
    let s = a.one(k)?.ok_or_else(|| format!("{k} is needed, in {unit}"))?;
    let (v, u) = calc::quantity(s)?;
    if u != unit || !(v > 0.) {
        return Err(format!("{k}: \"{s}\" is not a number above 0 with {unit}"));
    }
    Ok(v)
}

/// The slope of a straight line through the points, by least squares.
fn slope(p: &[(f64, f64)]) -> Option<f64> {
    let n = p.len() as f64;
    let (mx, my) = (p.iter().map(|q| q.0).sum::<f64>() / n, p.iter().map(|q| q.1).sum::<f64>() / n);
    let sxx: f64 = p.iter().map(|q| (q.0 - mx) * (q.0 - mx)).sum();
    (sxx > 0.).then(|| p.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum::<f64>() / sxx)
}

/// The samples from `from` to `to`, or why this signal does not cover that time.
fn part(name: &str, s: &Series, from: f64, to: f64) -> Result<Vec<(f64, f64)>, String> {
    let p: Vec<(f64, f64)> = s.t.iter().copied().zip(s.v.iter().copied()).filter(|(t, _)| *t >= from && *t <= to).collect();
    if p.len() < 5 {
        return Err(format!("{name} has {} samples in it, and at least 5 are needed", p.len()));
    }
    let gap = usable::step_allowed(s) * (1. + 1e-9);
    let step = field::median_step(&s.t).unwrap_or(0.) * (1. + 1e-9);
    if p[0].0 - from > step || to - p[p.len() - 1].0 > step {
        return Err(format!("{name} does not reach both ends of it"));
    }
    if p.windows(2).any(|w| w[1].0 - w[0].0 > gap) {
        return Err(format!("{name} has a gap in it"));
    }
    if p.iter().any(|q| !q.1.is_finite()) {
        return Err(format!("{name} has a sample with no number in it"));
    }
    Ok(p)
}

/// A signal by name, in a unit of this kind, and how many base units one of it is.
fn signal<'a>(a: &Args, log: &'a FlightLog, k: &str, unit_flag: &str, dim: Dim) -> Result<(&'a String, &'a Series, f64), String> {
    let name = a.one(k)?.ok_or_else(|| format!("{k} is needed: the name of the signal"))?;
    let (key, s) = field::find(log, name)?;
    field::sound(key, s)?;
    let u = field::signal_unit(log, key, a.one(unit_flag)?)?;
    if u.dim != Some(dim) {
        return Err(format!("\"{key}\" is in {}, and {} is wanted", u.text, dim.word()));
    }
    Ok((key, s, u.per))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--area", "--density", "--alt", "--alt-unit", "--tas", "--tas-unit", "--speed-band", "--glide", "--fit-cl-range", "--throttle", "--off-below", "--time"], &["--json", "--no-motor"])?;
    let file = a.file("drag needs a log")?.to_string();
    let (mass, area, rho) = (typed(&a, "--mass", "kg")?, typed(&a, "--area", "m2")?, typed(&a, "--density", "kg/m3")?);
    let band = field::positive(a.q("--speed-band", &[Dim::Speed])?.ok_or("--speed-band is needed: how much the airspeed of a glide may differ, such as 1 m/s")?, "--speed-band")?;
    let log = field::open(&file, a.one("--time")?)?;
    let (alt_name, alt, alt_per) = signal(&a, &log, "--alt", "--alt-unit", Dim::Length)?;
    let (tas_name, tas, tas_per) = signal(&a, &log, "--tas", "--tas-unit", Dim::Speed)?;
    let throttle = match (a.one("--throttle")?, a.has("--no-motor")) {
        (Some(n), false) => {
            let (key, s) = field::find(&log, n)?;
            field::sound(key, s)?;
            let most = a.one("--off-below")?.and_then(calc::number).ok_or("--off-below is needed with --throttle: the highest value that is motor off, a number")?;
            Some((key, s, most))
        }
        (None, true) if a.all("--off-below").is_empty() => None,
        _ => return Err("write either --throttle NAME with --off-below NUMBER, or --no-motor".into()),
    };
    // Glides at nearly one lift coefficient give any polar that the noise likes: the person says how far apart is enough.
    let range = a.one("--fit-cl-range")?.map(|s| calc::number(s).filter(|v| *v > 0.).ok_or("--fit-cl-range is a number above 0: the least difference in CL between the glides of a fit")).transpose()?;
    let glides = a.all("--glide");
    if glides.is_empty() {
        return Err("--glide FROM:TO is needed, in seconds".into());
    }
    let mut spans: Vec<(f64, f64)> = vec![];
    for g in &glides {
        let (from, to) = g.split_once(':').and_then(|(x, y)| Some((calc::number(x)?, calc::number(y)?))).filter(|(x, y)| y > x).ok_or_else(|| format!("--glide is written FROM:TO in seconds, not \"{g}\""))?;
        // The same data counted twice would look like two measurements.
        if spans.iter().any(|s| from < s.1 && to > s.0) {
            return Err(format!("the glide {g} overlaps another glide"));
        }
        spans.push((from, to));
    }
    let weight = mass * G;
    let mut keys: Vec<&str> = vec![alt_name, tas_name];
    keys.extend(throttle.as_ref().map(|t| t.0.as_str()));
    let whole = usable::doubts_on(&log, &keys);
    let mut checks = vec![];
    let mut notes = vec![];
    let mut rows = vec![];
    let mut points: Vec<(f64, f64)> = vec![];
    for (from, to) in spans {
        let name = format!("Glide {} to {} s", num(from), num(to));
        let measured = (|| -> Result<(f64, f64, f64, f64), String> {
            let h: Vec<(f64, f64)> = part(alt_name, alt, from, to)?.iter().map(|q| (q.0, q.1 * alt_per)).collect();
            let v: Vec<(f64, f64)> = part(tas_name, tas, from, to)?.iter().map(|q| (q.0, q.1 * tas_per)).collect();
            if let Some((key, s, most)) = &throttle {
                if let Some(q) = part(key, s, from, to)?.iter().find(|q| q.1 > *most) {
                    return Err(format!("{key} is {} at {} s, above your {}: the motor was not off", num(q.1), num(q.0), num(*most)));
                }
            }
            let (low, high) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, q| (m.0.min(q.1), m.1.max(q.1)));
            if !(low > 0.) {
                return Err("the airspeed is 0 or below in it".into());
            }
            if field::over(high - low, band.si) {
                return Err(format!("the airspeed moves by {}, above your {}: not a steady glide", band.show(high - low), band.show(band.si)));
            }
            let speed = v.iter().map(|q| q.1).sum::<f64>() / v.len() as f64;
            let sink = -slope(&h).ok_or("the times do not differ")?;
            // The energy height takes out a slow change of speed.
            let lost = sink - slope(&v).ok_or("the times do not differ")? * speed / G;
            if !(sink > 0.) || !(lost > 0.) {
                return Err("the aircraft did not come down in it: power on, or rising air".into());
            }
            let sin = sink / speed;
            if !(sin < 1.) {
                return Err("it came down faster than it flew: the signals do not fit each other".into());
            }
            let qs = 0.5 * rho * speed * speed * area;
            Ok((speed, sink, weight * (1. - sin * sin).sqrt() / qs, weight * lost / speed / qs))
        })();
        match measured {
            Ok((speed, sink, cl, cd)) => {
                let mut doubts = whole.clone();
                doubts.extend(field::doubt(&log, &keys));
                if doubts.is_empty() {
                    points.push((cl, cd));
                }
                let text = format!("airspeed {} m/s, sink {} m/s, CL {}, CD {}, L/D {}", num(speed), num(sink), num(cl), num(cd), num(cl / cd));
                checks.push(field::make(&name, false, &doubts, text, None));
                rows.push(json!({"from_s": from, "to_s": to, "speed_m_s": speed, "sink_m_s": sink, "cl": cl, "cd": cd}));
            }
            Err(why) => checks.push(Check::new(&name, Res::Not, why)),
        }
    }
    let mut fit = serde_json::Value::Null;
    if checks.len() >= 3 {
        let squared: Vec<(f64, f64)> = points.iter().map(|p| (p.0 * p.0, p.1)).collect();
        let low = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let high = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let wide = range.is_some_and(|r| high - low >= r);
        let line = (points.len() >= 3 && wide).then(|| slope(&squared)).flatten().map(|k| {
            let n = squared.len() as f64;
            (squared.iter().map(|p| p.1).sum::<f64>() / n - k * squared.iter().map(|p| p.0).sum::<f64>() / n, k)
        });
        match line {
            Some((cd0, k)) if cd0 > 0. && k > 0. => {
                notes.push(format!("CD = {} + {} x CL^2, from {} glides with CL from {} to {}. Outside that range it is not known", num(cd0), num(k), points.len(), num(low), num(high)));
                fit = json!({"cd0": cd0, "k": k, "cl_min": low, "cl_max": high, "glides": points.len()});
            }
            _ => checks.push(Check::new("Fit", Res::Not, "three or more usable glides are needed, with CL at least your --fit-cl-range apart, and they must give CD0 and k above 0")),
        }
    }
    notes.push(format!("mass {} kg, area {} m2, density {} kg/m3, still air taken for granted", num(mass), num(area), num(rho)));
    Ok(calc::show("Drag from glides", &notes, &checks, json!({"glides": rows, "fit": fit}), a.has("--json")))
}
