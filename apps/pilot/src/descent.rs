//! `pilot descent LOG` (row 145): the way down of a flown rocket under its parachutes: when they opened, how fast it fell, what
//! drag that means, and which size would land at the speed that is allowed.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q};
use crate::altimeter::HEIGHT;
use crate::flight::Flight;
use crate::launch::{self, Down};
use crate::rocket::shape::Air;
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot descent LOG --mass 3 kg --max-landing 6 m/s [--ground 0 m] [--main-above 120 m] [--max-at-main 25 m/s] [--canopy \"2 m | 1.5\" --within 20 %] [--json]
  LOG: an altimeter table or a table of time and altitude of a flight. --mass: the rocket as it came down. --ground: the launch pad above sea level. --main-above: the main has to be open above this height; --max-at-main: the fastest that it may open. --canopy: diameter and drag coefficient (by the area pi D^2 / 4) of the parachute that landed it, to compare with the drag that it had.
  For each part of the way down: the mean rate of descent and the drag area Cd A = 2 m g / (density v^2) in the standard atmosphere. With --canopy also the diameter that would land at --max-landing with the drag it showed. A landing or an opening that the log does not show is Not checked. Wind up or down is in the rates. Do not use this for safety decisions.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--max-landing", "--ground", "--main-above", "--max-at-main", "--canopy", "--within"], &["--json"])?;
    let file = a.file("descent needs the log of a flight")?;
    let mass = {
        let t = a.one("--mass")?.ok_or("--mass is needed: the rocket as it came down, such as 3 kg")?;
        let (v, u) = calc::quantity(t).map_err(|e| format!("--mass: {e}"))?;
        let per = match u.as_str() {
            "kg" => 1.,
            "g" => 1e-3,
            "lb" => 0.45359237,
            _ => return Err(format!("--mass: \"{t}\" needs kg, g or lb")),
        };
        if !(v > 0.) {
            return Err("--mass must be above 0".into());
        }
        v * per
    };
    let speed = |flag: &str| -> Result<Option<Q>, String> { a.q(flag, &[Dim::Speed])?.map(|q| field::positive(q, flag)).transpose() };
    let allowed = speed("--max-landing")?.ok_or("--max-landing is needed: the highest landing speed that you allow")?;
    let at_main = speed("--max-at-main")?;
    let ground = a.q("--ground", &[Dim::Length])?.map_or(0., |q| q.si);
    let above = a.q("--main-above", &[Dim::Length])?.map(|q| field::positive(q, "--main-above")).transpose()?;
    let canopy = match a.one("--canopy")? {
        None => None,
        Some(t) => {
            let shape = || "--canopy is written as \"2 m | 1.5\": diameter and drag coefficient".to_string();
            let (d, cd) = t.split_once('|').ok_or_else(shape)?;
            let d = field::positive(field::qty(d, &[Dim::Length], "--canopy")?, "--canopy")?;
            let cd = calc::number(cd).filter(|c| *c > 0. && *c <= 3.).ok_or_else(shape)?;
            let within = a.q("--within", &[Dim::Ratio])?.ok_or("--canopy needs --within: how far its drag may be from the one of the flight, such as --within 20 %")?;
            Some((d, cd, field::positive(within, "--within")?.si))
        }
    };
    let log = Flight::new(launch::read_path(Path::new(file)).map_err(|e| format!("{file}: {}", e.message))?).log;
    if launch::is_simulation(&log) {
        return Err(format!("{file}: it is a simulation, and not the log of a flight"));
    }
    let x = launch::ascent(&log).ok_or_else(|| format!("{file}: nothing in it goes up like a rocket"))?;
    let read = launch::read_by_ascent(&log);
    let mut doubts = [usable::doubts_on(&log, &read), usable::lacks(&log, &read)].concat();
    let heights = launch::measured(log.signals.get(HEIGHT).ok_or_else(|| format!("{file}: it has no height"))?);
    // Only the way down, from the sample before the apogee: many altimeters write slower there than on the way up.
    let begin = heights.t.partition_point(|t| *t <= x.top_at).saturating_sub(1);
    let end = x.landing.map_or(heights.t.len(), |l| heights.t.partition_point(|t| *t <= l)).max(begin);
    if let Some(g) = field::first_gap(&heights.t[begin..end]) {
        doubts.push(field::gap_words(g, "the way down"));
    }
    // The size of a unit that nobody knows makes no FAIL either. `doubts` has the reason.
    let sized = log.units.get(HEIGHT).is_none_or(|u| !u.is_empty());
    let make = |name: &str, beaten: bool, text: String, vals: Option<(f64, f64, f64, &str)>| field::make(name, beaten && sized, &doubts, text, vals);
    let height = |t: f64| heights.at(t).map(|h| h - x.ground);
    let mut checks = vec![];
    let mut notes = vec![format!("Apogee {} m, {} s after the launch", num(x.top), num(x.top_at - x.launch))];
    let area = |v: f64, h: f64| 2. * mass * G / (Air::at(h.max(0.), ground, 0.).density * v * v);
    let mut rows = vec![];
    for d in &x.downs {
        let Some((from, to)) = height(d.from).zip(height(d.to)) else { continue };
        let drag = area(d.rate, (from + to) / 2.);
        notes.push(format!("{}: from {} to {} m, {} m/s down, drag area {} m2", d.name, num(from), num(to), num(d.rate), num(drag)));
        rows.push(json!({"part": d.name, "from_m": from, "to_m": to, "rate_m_s": d.rate, "drag_area_m2": drag}));
    }
    let main: Option<&Down> = x.downs.iter().find(|d| d.name == "main");
    if above.is_some() || at_main.is_some() {
        let before = x.downs.iter().find(|d| d.name == "drogue");
        match (main, before) {
            // The output can fire and the parachute can stay in: only a slower way down shows that it opened.
            (Some(m), Some(b)) if m.rate < 0.8 * b.rate => {
                if let (Some(q), Some(h)) = (&above, height(m.from)) {
                    checks.push(make("Main open", field::under(h, q.si), format!("at {} m, the lowest you allow is {}", num(h), q.show(q.si)), Some((q.user(h), q.user(q.si), q.user(h - q.si), q.unit.as_str()))));
                }
                if let Some(q) = &at_main {
                    checks.push(make("Speed when the main opens", field::over(b.rate, q.si), format!("{} m/s, limit {}", num(b.rate), q.show(q.si)), Some((q.user(b.rate), q.user(q.si), q.user(q.si - b.rate), q.unit.as_str()))));
                }
            }
            (Some(m), Some(b)) => checks.push(Check::new("Main open", Res::Fail, format!("the way down was not slower after it: {} m/s, and {} m/s before", num(m.rate), num(b.rate)))),
            _ => checks.push(Check::new("Main open", Res::Not, "the log does not show a second, slower part of the way down")),
        }
    }
    let landed = x.landing.and(x.landing_speed).filter(|v| *v > 0.);
    match landed {
        None => checks.push(Check::new("Landing speed", Res::Not, "the log does not show the landing")),
        Some(v) => {
            let q = &allowed;
            checks.push(make("Landing speed", field::over(v, q.si), format!("{} m/s, limit {}", num(v), q.show(q.si)), Some((q.user(v), q.user(q.si), q.user(q.si - v), q.unit.as_str()))));
            let drag = area(v, 0.);
            rows.push(json!({"part": "landing", "rate_m_s": v, "drag_area_m2": drag}));
            notes.push(format!("Drag area at the landing {} m2. For {} it has to be {} m2 or more", num(drag), q.show(q.si), num(area(q.si, 0.))));
            if let Some((d, cd, within)) = &canopy {
                let typed = cd * std::f64::consts::PI * d.si * d.si / 4.;
                let off = drag / typed - 1.;
                checks.push(make("Drag of the canopy", field::over(off.abs(), *within), format!("{} m2 in the flight and {} m2 by its size, {} % apart, limit {} %", num(drag), num(typed), num(off * 100.), num(within * 100.)), Some((off * 100., within * 100., (within - off.abs()) * 100., "%"))));
                // Drag goes with the square of the diameter, and the speed with one over it.
                let need = d.si * v / q.si;
                notes.push(format!("With the drag it showed, a canopy of {} lands at {}", d.show(need), q.show(q.si)));
                rows.push(json!({"part": "size", "diameter_m": need}));
            }
        }
    }
    Ok(calc::show("Way down", &notes, &checks, json!({"parts": rows}), a.has("--json")))
}
