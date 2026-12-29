//! `pilot survey grid|corridor|structure` (row 106): scan patterns as a waypoint file. Flat ground; the meaning of the
//! MAVLink command 16 and of its yaw number is as recalled. Open the file in the ground station and look before it is flown.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records;
use serde_json::json;

pub const HELP: &str = "pilot survey grid --corner LAT,LON --heading 90 --length 200 m --width 100 m --spacing 20 m --altitude 40 m --max-altitude 60 m --out FILE.waypoints [--json]
usage: pilot survey corridor --path PATH.txt --width 40 m --spacing 20 m --altitude 40 m --max-altitude 60 m --out FILE.waypoints [--json]
usage: pilot survey structure --center LAT,LON --structure-radius 10 m --standoff 8 m --min-standoff 5 m --points 8 --from-height 10 m --to-height 30 m --step 5 m --max-altitude 60 m --out FILE.waypoints [--json]
  grid: lines along --heading, stepping to the right of it over --width, no farther apart than --spacing. corridor: lines beside a path (PATH.txt: `Point: LAT | LON` lines and `End: N`). structure: rings round a centre, each waypoint facing it, the straight legs held no closer than --min-standoff to the structure radius. --max-altitude and --min-standoff are your own limits. Heights are above home; home is the first waypoint. In grid and corridor each waypoint faces along the leg to it. Take-off, the way there and back, terrain, obstacles, wind, camera overlap and battery are not checked. Never over a file that is there.
  exit 0 written, 3 beyond your limits, 2 bad input";

const R: f64 = 6_371_008.8;

/// A point `east` and `north` metres from another.
fn moved(p: (f64, f64), east: f64, north: f64) -> (f64, f64) {
    (p.0 + (north / R).to_degrees(), p.1 + (east / (R * p.0.to_radians().cos())).to_degrees())
}

fn place(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    calc::number(a).zip(calc::number(b)).filter(|p| p.0.abs() <= 85. && p.1.abs() < 179.9)
}

/// Waypoints as (east, north) from `origin`, height and yaw.
struct Plan {
    origin: (f64, f64),
    points: Vec<([f64; 2], f64, f64)>,
}

fn len(a: &Args, k: &str) -> Result<f64, String> {
    Ok(field::positive(a.q(k, &[Dim::Length])?.ok_or_else(|| format!("{k} is needed, such as {k} 40 m"))?, k)?.si)
}

/// Offsets across the width, from one edge to the other, no farther apart than the spacing.
fn offsets(width: f64, spacing: f64) -> Result<Vec<f64>, String> {
    let n = (width / spacing - 1e-9).ceil().max(1.);
    if !(n <= 500.) {
        return Err("more than 500 lines: check --width and --spacing".into());
    }
    Ok((0..=n as usize).map(|k| width * k as f64 / n).collect())
}

fn grid(a: &Args) -> Result<Plan, String> {
    let origin = a.one("--corner")?.and_then(place).ok_or("--corner is needed as LAT,LON")?;
    let h = a.one("--heading")?.and_then(calc::number).filter(|h| (0.0..=360.0).contains(h)).ok_or("--heading is needed: degrees true, 0 to 360")?.to_radians();
    let (length, width, spacing, alt) = (len(a, "--length")?, len(a, "--width")?, len(a, "--spacing")?, len(a, "--altitude")?);
    let along = [h.sin(), h.cos()];
    let right = [h.cos(), -h.sin()];
    let mut points = vec![];
    for (i, d) in offsets(width, spacing)?.into_iter().enumerate() {
        let ends = if i % 2 == 0 { [0., length] } else { [length, 0.] };
        for s in ends {
            points.push(([along[0] * s + right[0] * d, along[1] * s + right[1] * d], alt, f64::NAN));
        }
    }
    Ok(Plan { origin, points })
}

fn corridor(a: &Args) -> Result<Plan, String> {
    let file = a.one("--path")?.ok_or("--path is needed")?;
    let (width, spacing, alt) = (len(a, "--width")?, len(a, "--spacing")?, len(a, "--altitude")?);
    let mut path = vec![];
    for l in records::load(file, &["point"])? {
        l.want(2, "Point: LAT | LON")?;
        path.push(place(&format!("{},{}", l.f[0], l.f[1])).ok_or_else(|| format!("line {}: not a latitude and longitude", l.n))?);
    }
    if path.len() < 2 {
        return Err("a path has 2 points or more".into());
    }
    let origin = path[0];
    let flat: Vec<[f64; 2]> = path.iter().map(|p| [(p.1 - origin.1).to_radians() * R * origin.0.to_radians().cos(), (p.0 - origin.0).to_radians() * R]).collect();
    if flat.iter().any(|p| p[0].hypot(p[1]) > 20_000.) {
        return Err("the path goes more than 20 km from its start: the flat frame does not hold. Cut it in pieces".into());
    }
    // The direction of each leg and the normal to its right.
    let mut legs = vec![];
    for w in flat.windows(2) {
        let (x, y) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let l = x.hypot(y);
        if !(l > 0.1) {
            return Err("two points of the path are at the same place".into());
        }
        legs.push(([x / l, y / l], [y / l, -x / l]));
    }
    let mut points = vec![];
    for (i, d) in offsets(width, spacing)?.into_iter().map(|d| d - width / 2.).enumerate() {
        let mut line = vec![];
        for (k, p) in flat.iter().enumerate() {
            let before = legs.get(k.wrapping_sub(1)).map(|l| l.1);
            let after = legs.get(k).map(|l| l.1);
            let n = match (before, after) {
                (Some(a), Some(b)) => {
                    let dot = a[0] * b[0] + a[1] * b[1];
                    if dot < -0.5 {
                        return Err("the path turns more than 120 degrees at one point: cut it there".into());
                    }
                    [(a[0] + b[0]) / (1. + dot), (a[1] + b[1]) / (1. + dot)]
                }
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => return Err("a path has 2 points or more".into()),
            };
            line.push([p[0] + n[0] * d, p[1] + n[1] * d]);
        }
        // On the inner side of a corner a short leg turns round: that is no line beside the path.
        for (w, leg) in line.windows(2).zip(&legs) {
            if !((w[1][0] - w[0][0]) * leg.0[0] + (w[1][1] - w[0][1]) * leg.0[1] > 0.) {
                return Err("a corner is too tight for this width: a line beside the path would fold back".into());
            }
        }
        if i % 2 == 1 {
            line.reverse();
        }
        points.extend(line.into_iter().map(|p| (p, alt, f64::NAN)));
    }
    Ok(Plan { origin, points })
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--corner", "--heading", "--length", "--width", "--spacing", "--altitude", "--max-altitude", "--path", "--center", "--structure-radius", "--standoff", "--min-standoff", "--points", "--from-height", "--to-height", "--step", "--out"], &["--json"])?;
    let kind = a.file("survey needs grid, corridor or structure")?.to_string();
    let ceiling = len(&a, "--max-altitude")?;
    let mut over = vec![];
    let plan = match kind.as_str() {
        "grid" => grid(&a)?,
        "corridor" => corridor(&a)?,
        "structure" => {
            let origin = a.one("--center")?.and_then(place).ok_or("--center is needed as LAT,LON")?;
            let (radius, standoff, least) = (len(&a, "--structure-radius")?, len(&a, "--standoff")?, len(&a, "--min-standoff")?);
            let n = a.whole("--points", 3.)?.ok_or("--points is needed: how many waypoints a ring has")?;
            if n > 360 {
                return Err("--points is 360 at most".into());
            }
            let (low, high, step) = (len(&a, "--from-height")?, len(&a, "--to-height")?, len(&a, "--step")?);
            if field::under(high, low) {
                return Err("--to-height is under --from-height".into());
            }
            let levels = if high - low > 1e-9 { offsets(high - low, step)? } else { vec![0.] };
            let ring = radius + standoff;
            let closest = ring * (std::f64::consts::PI / n as f64).cos() - radius;
            if field::under(closest, least) {
                over.push(Check::new("Standoff", Res::Fail, format!("the straight legs come to {} m from the structure, under your {} m. No file was written", num(closest), num(least))));
            }
            let mut points = vec![];
            for h in levels {
                for k in 0..=n {
                    let az = 360. * (k % n) as f64 / n as f64;
                    let t = az.to_radians();
                    points.push(([ring * t.sin(), ring * t.cos()], low + h, (az + 180.) % 360.));
                }
            }
            Plan { origin, points }
        }
        _ => return Err("survey needs grid, corridor or structure".into()),
    };
    let highest = plan.points.iter().map(|p| p.1).fold(0., f64::max);
    if field::over(highest, ceiling) {
        over.push(Check::new("Altitude", Res::Fail, format!("{} m is above your {} m. No file was written", num(highest), num(ceiling))));
    }
    if !over.is_empty() {
        return Ok(calc::show("Survey pattern", &[], &over, json!({}), a.has("--json")));
    }
    if plan.points.len() > 2000 {
        return Err(format!("{} waypoints are more than 2000: make the area or the rings smaller", plan.points.len()));
    }
    let places: Vec<(f64, f64)> = plan.points.iter().map(|p| moved(plan.origin, p.0[0], p.0[1])).collect();
    if places.iter().any(|p| !(p.0.abs() <= 85. && p.1.abs() <= 180.)) {
        return Err("the pattern leaves the map (past 85 degrees of latitude or the date line)".into());
    }
    let mut text = format!("QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t{:.8}\t{:.8}\t0.00\t1\n", places[0].0, places[0].1);
    for (i, (p, at)) in plan.points.iter().zip(&places).enumerate() {
        // With no direction of its own a waypoint faces along the leg that leads to it (the first: the leg that leaves it).
        let leg = if i > 0 { plan.points.get(i - 1).zip(Some(p)) } else { plan.points.get(1).map(|next| (p, next)) };
        let along = leg.map_or(0., |(a, b)| (b.0[0] - a.0[0]).atan2(b.0[1] - a.0[1]).to_degrees().rem_euclid(360.));
        let yaw = if p.2.is_finite() { p.2 } else { along };
        text += &format!("{}\t0\t3\t16\t0\t0\t0\t{yaw:.1}\t{:.8}\t{:.8}\t{:.2}\t1\n", i + 1, at.0, at.1, p.1);
    }
    let metres: f64 = plan.points.windows(2).map(|w| ((w[1].0[0] - w[0].0[0]).powi(2) + (w[1].0[1] - w[0].0[1]).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
    let out = a.one("--out")?.ok_or("--out is needed: the file to write")?;
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    let checks = vec![Check::new("Survey pattern", Res::Pass, format!("{} waypoints, {} m from the first to the last, written to {out}", plan.points.len(), num(metres)))];
    let notes = vec!["Take-off, the way there and back, terrain, obstacles, wind, camera overlap and battery are not checked".to_string(), "The meaning of MAVLink command 16 and its yaw number is as recalled: look at the file in the ground station first".to_string()];
    Ok(calc::show("Survey pattern", &notes, &checks, json!({"waypoints": plan.points.len(), "path_m": metres, "out": out}), a.has("--json")))
}
