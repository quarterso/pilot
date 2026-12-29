//! `pilot loads FILE.plane LOADS.txt` (row 73): the load cases of an aircraft from its flight envelope, the largest load on each
//! part, and the margin of each against what the part was shown to hold.
//!
//! The gust line is the formula of Pratt of 14 CFR 23.341(c) as it stood on 2017-01-15 (ecfr.gov, opened 2026-12-24), in SI units: n = 1 +- K U V a
//! rho0 / (2 W/S), K = 0.88 m / (5.3 + m), m = 2 (W/S) / (rho c a g), with the gust U as an equivalent airspeed.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::plane::doc::{Plane, Sort};
use crate::plane::{Foils, Study};
use crate::records::{self, Line};
use serde_json::json;

pub const HELP: &str = "pilot loads FILE.plane LOADS.txt [--out TABLE.csv] [--json]
  LOADS.txt, one record a line. The flight envelope, all of it your choice or that of your rules:
  `Positive: 3.8`    `Negative: -1.5`    `Negative lift: -0.8` (the lift coefficient at which it stalls upside down)    `Cruise speed: 18 m/s`    `Dive speed: 30 m/s`    `Cruise gust: 7 m/s`    `Dive gust: 3.5 m/s`    `Safety factor: 1.5`
  The strength of each part, and what else loads it:
  `Allow: wing root bending | 40 Nm | test of spar 3` and `Allow: wing root shear | 200 N | ...` (these two loads are calculated)
  `Mass: motor mount | 190 g` (it is loaded by the largest load factor)    `Load: landing gear | hard landing | 60 N` (a case that you calculated elsewhere)    each with its own `Allow:` line    and last `End: N`
  The wing carries the whole load, and its own weight is not taken off, which is on the safe side. The load along the span is the calculated one of level flight or the area of the wing, whichever bends the root more. Not in it: twisting of the wing, the tail, control surfaces, the body and fatigue, unless you give a Load line for them.
  Margin = allowed / (safety factor x largest load) - 1. PASS at 0 or more. An engineer has to check the cases and the allowed loads. Do not use this for safety decisions.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;
const BENDING: &str = "wing root bending";
const SHEAR: &str = "wing root shear";

struct Case {
    name: &'static str,
    speed: f64,
    n: f64,
}

/// How far out the lift of one half of the wing acts, in parts of the half span, for a load along it.
fn middle(load: &[(f64, f64)]) -> f64 {
    let edge = |i: usize| if i == 0 { 0. } else if i == load.len() { 1. } else { (load[i - 1].0 + load[i].0) / 2. };
    let (mut sum, mut turn) = (0., 0.);
    for (i, (at, l)) in load.iter().enumerate() {
        let wide = edge(i + 1) - edge(i);
        sum += l * wide;
        turn += l * wide * at;
    }
    turn / sum
}

/// The chord of the largest wing at a part of its half span.
fn chord(p: &Plane, way: f64) -> Option<f64> {
    let s = p.surfaces.iter().filter(|s| s.sort == Sort::Wing).max_by(|a, b| a.plan().0.total_cmp(&b.plan().0))?;
    let y = way * s.stations.last()?.y;
    s.stations.windows(2).find(|w| y <= w[1].y).map(|w| w[0].chord + (w[1].chord - w[0].chord) * (y - w[0].y) / (w[1].y - w[0].y))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let [plane, file] = a.pos.as_slice() else { return Err("loads needs an aircraft file and a file of loads".into()) };
    let text = quarter_report::read_text(plane, crate::LARGEST_FILE).map_err(|e| format!("{plane}: {e}"))?;
    let p = Plane::whole(&text).map_err(|e| format!("{plane}: {e}"))?;
    let s = Study::new(&p, &mut Foils::beside(Path::new(plane).parent())).map_err(|e| format!("{plane}: {e}"))?;
    let lines = records::load(file, &["positive", "negative", "negative lift", "cruise speed", "dive speed", "cruise gust", "dive gust", "safety factor", "allow", "mass", "load"])?;
    let one = |k: &str| -> Result<(usize, String), String> {
        let v: Vec<&Line> = lines.iter().filter(|l| l.key == k).collect();
        match v.as_slice() {
            [l] => l.want(1, &format!("{k}: value")).map(|()| (l.n, l.f[0].clone())).map_err(|e| format!("{file}: {e}")),
            [] => Err(format!("{file}: the line \"{k}\" is missing")),
            _ => Err(format!("{file}: line {}: \"{k}\" is written twice", v[1].n)),
        }
    };
    let number = |k: &str, good: fn(f64) -> bool, shape: &str| one(k).and_then(|(n, t)| calc::number(&t).filter(|v| good(*v)).ok_or_else(|| format!("{file}: line {n}: {k} is {shape}")));
    let speed = |k: &str| one(k).and_then(|(n, t)| calc::speed(&t).ok().filter(|v| *v > 0.).ok_or_else(|| format!("{file}: line {n}: {k} is a speed above 0, such as 18 m/s")));
    let most = number("positive", |v| v > 1., "a load factor above 1")?;
    let least = number("negative", |v| v < 0., "a load factor below 0")?;
    let down = number("negative lift", |v| v < 0., "a lift coefficient below 0")?;
    let factor = number("safety factor", |v| v >= 1., "a number of 1 or more")?;
    let (cruise, dive) = (speed("cruise speed")?, speed("dive speed")?);
    let (gust_c, gust_d) = (speed("cruise gust")?, speed("dive gust")?);
    if dive <= cruise || cruise <= s.stall {
        return Err(format!("{file}: the dive speed ({} m/s) has to be above the cruise speed ({} m/s), and that above the stall speed ({} m/s)", num(dive), num(cruise), num(s.stall)));
    }

    // What the wing can carry at a speed before it stalls, both ways up.
    let up_at = |v: f64| (v / s.stall).powi(2);
    let down_at = |v: f64| down / s.most_lift * (v / s.stall).powi(2);
    let weight = s.weight.mass * G;
    let load = weight / s.area;
    let rho = p.day.air().0;
    let slope = s.slopes.lift;
    let ratio = 2. * load / (rho * s.chord * slope * G);
    let k = 0.88 * ratio / (5.3 + ratio);
    // Speeds of the air here; the formula has equivalent ones, and the gust is given as one.
    let gust = |u: f64, v: f64| k * u * (v * (rho / 1.225).sqrt()) * slope * 1.225 / (2. * load);
    let corner = (s.stall * most.sqrt()).min(dive);
    let below = (s.stall * (least * s.most_lift / down).sqrt()).min(dive);
    let cases = [
        Case { name: "pull up at the corner speed", speed: corner, n: up_at(corner).min(most) },
        Case { name: "pull up at the dive speed", speed: dive, n: up_at(dive).min(most) },
        Case { name: "push over at the lowest speed for it", speed: below, n: down_at(below).max(least) },
        Case { name: "push over at the dive speed", speed: dive, n: down_at(dive).max(least) },
        Case { name: "gust up in cruise", speed: cruise, n: (1. + gust(gust_c, cruise)).min(up_at(cruise)) },
        Case { name: "gust down in cruise", speed: cruise, n: (1. - gust(gust_c, cruise)).max(down_at(cruise)) },
        Case { name: "gust up in the dive", speed: dive, n: (1. + gust(gust_d, dive)).min(up_at(dive)) },
        Case { name: "gust down in the dive", speed: dive, n: (1. - gust(gust_d, dive)).max(down_at(dive)) },
    ];
    // Where the lift acts: the calculated load, or the area, whichever is farther out.
    let lift: Vec<(f64, f64)> = s.along.iter().filter_map(|x| Some((x[0], x[1] * chord(&p, x[0])?))).collect();
    let area: Vec<(f64, f64)> = s.along.iter().filter_map(|x| Some((x[0], chord(&p, x[0])?))).collect();
    let arm = middle(&lift).max(middle(&area)) * s.span / 2.;
    if cases.iter().any(|c| !c.n.is_finite()) || !(arm > 0.) || !arm.is_finite() {
        return Err(format!("{plane}: the calculation gives no loads for this design"));
    }
    let worst = cases.iter().max_by(|x, y| x.n.abs().total_cmp(&y.n.abs())).map(|c| (c.name, c.speed, c.n)).ok_or("no load case")?;

    // Every load on every part: part, case, load, unit.
    let mut loads: Vec<(String, String, f64, Dim)> = vec![];
    for c in &cases {
        loads.push((BENDING.into(), c.name.into(), c.n.abs() * weight / 2. * arm, Dim::Torque));
        loads.push((SHEAR.into(), c.name.into(), c.n.abs() * weight / 2., Dim::Force));
    }
    let mut allowed: Vec<(String, f64, Dim, String)> = vec![];
    for l in &lines {
        let at = |e: String| format!("{file}: line {}: {e}", l.n);
        let part = l.f[0].to_lowercase();
        match l.key.as_str() {
            "mass" => {
                l.want(2, "Mass: motor mount | 190 g").map_err(|e| format!("{file}: {e}"))?;
                let (v, u) = calc::quantity(&l.f[1]).map_err(at)?;
                let kg = v * match u.as_str() { "kg" => 1., "g" => 1e-3, "lb" => 0.453_592_37, "oz" => 0.028_349_523_125, _ => return Err(at(format!("\"{}\": write the mass in kg, g, lb or oz", l.f[1]))) };
                if kg <= 0. {
                    return Err(at("the mass is above 0".into()));
                }
                loads.push((part, worst.0.into(), kg * G * worst.2.abs(), Dim::Force));
            }
            "load" => {
                l.want(3, "Load: landing gear | hard landing | 60 N").map_err(|e| format!("{file}: {e}"))?;
                let q = field::qty(&l.f[2], &[Dim::Force, Dim::Torque], "the load").map_err(at)?;
                loads.push((part, l.f[1].clone(), q.si.abs(), if q.dim == Some(Dim::Torque) { Dim::Torque } else { Dim::Force }));
            }
            "allow" => {
                l.want(3, "Allow: wing root bending | 40 Nm | where it comes from").map_err(|e| format!("{file}: {e}"))?;
                let q = field::qty(&l.f[1], &[Dim::Force, Dim::Torque], "the allowed load").and_then(|q| field::positive(q, "the allowed load")).map_err(at)?;
                let dim = if q.dim == Some(Dim::Torque) { Dim::Torque } else { Dim::Force };
                if allowed.iter().any(|x| x.0 == part && x.2 == dim) {
                    return Err(at(format!("{} is written twice", l.f[0])));
                }
                allowed.push((part, q.si, dim, l.f[2].clone()));
            }
            _ => {}
        }
    }
    let unit = |d: Dim| if d == Dim::Torque { "N·m" } else { "N" };
    if let Some(x) = allowed.iter().find(|x| !loads.iter().any(|l| l.0 == x.0 && l.3 == x.2)) {
        return Err(format!("{file}: nothing loads \"{}\" in {}: enter its Mass or Load line, or correct the name", x.0, unit(x.2)));
    }
    let mut checks = vec![];
    let mut doubts = vec![];
    if s.least_re < 6e4 || s.cruise.sure < 0.8 {
        doubts.push("the airfoil data is not reliable for this design (small chord or low speed)".to_string());
    }
    let mut parts: Vec<(&str, Dim)> = vec![];
    loads.iter().for_each(|l| if !parts.contains(&(l.0.as_str(), l.3)) { parts.push((l.0.as_str(), l.3)) });
    let mut table = vec![];
    let mut csv = String::from("part,critical case,largest load,unit,safety factor,allowed,margin,source\n");
    let cell = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
    for (part, dim) in parts {
        let Some(big) = loads.iter().filter(|l| l.0 == part && l.3 == dim).max_by(|x, y| x.2.total_cmp(&y.2)) else { continue };
        let ultimate = factor * big.2;
        let u = unit(dim);
        let held = allowed.iter().find(|x| x.0 == part && x.2 == dim);
        checks.push(match held {
            None => Check::new(part, Res::Not, format!("largest load {} {u} ({}), and no Allow line says what it holds", num(big.2), big.1)),
            Some(x) => {
                let margin = x.1 / ultimate - 1.;
                field::make(part, field::under(x.1, ultimate), &doubts, format!("critical case: {}; {} {u} x {} = {} {u}, allowed {} {u} ({}), margin {} %", big.1, num(big.2), num(factor), num(ultimate), num(x.1), x.3, num(margin * 100.)), Some((ultimate, x.1, x.1 - ultimate, u)))
            }
        });
        let margin = held.map(|x| x.1 / ultimate - 1.);
        csv += &format!("{},{},{},{u},{factor},{},{},{}\n", cell(part), cell(&big.1), big.2, held.map_or(String::new(), |x| x.1.to_string()), margin.map_or(String::new(), |m| m.to_string()), held.map_or(String::new(), |x| cell(&x.3)));
        table.push(json!({"part": part, "case": big.1, "load": big.2, "unit": u, "allowed": held.map(|x| x.1), "margin": margin}));
    }
    let mut notes = vec![format!("{}: {} kg, stall {} m/s, the lift of half the wing acts {} m from the middle", p.name, num(s.weight.mass), num(s.stall), num(arm))];
    notes.extend(cases.iter().map(|c| format!("{}: {} m/s, load factor {}", c.name, num(c.speed), num(c.n))));
    notes.push("Calculated and not measured. Do not use this for safety decisions".into());
    if let Some(out) = a.one("--out")? {
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, csv.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    let shown: Vec<_> = cases.iter().map(|c| json!({"case": c.name, "speed_m_s": c.speed, "load_factor": c.n})).collect();
    Ok(calc::show("Load cases and margins", &notes, &checks, json!({"cases": shown, "margins": table, "stall_m_s": s.stall, "mass_kg": s.weight.mass, "area_m2": s.area, "chord_m": s.chord, "lift_slope": slope, "air_density": rho, "most_lift": s.most_lift, "arm_m": arm}), a.has("--json")))
}
