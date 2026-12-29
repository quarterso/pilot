//! `pilot wind` (row 70): the wind triangle.
//!
//! Forward: wind (the direction it blows FROM, and its speed), airspeed and the course you want to make good give the heading
//! to fly and the ground speed. Back: airspeed, heading, ground track and ground speed give the wind (the direction it blows
//! FROM, and its speed). Back needs the ground speed too: airspeed, heading and track alone leave the wind on a line.
//!
//! sin(correction) = wind / airspeed * sin(wind from - course); heading = course + correction; ground speed = airspeed *
//! cos(correction) - wind * cos(wind from - course). Every direction says T (true) or M (magnetic); mixing the two needs
//! --variation 10E or 10W (true = magnetic + east variation), and nothing is guessed. Straight lines on a flat earth: no
//! turn, no climb, no change of wind along the way.

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot wind --wind-from 090T --wind-speed 20 kt --tas 100 kt --course 360T [--variation 10E] [--json]
  forward: the heading to fly and the ground speed. The wind direction is where the wind blows FROM (090 is a wind from the east).
pilot wind --tas 100 kt --heading 011.5T --track 360T --gs 97.98 kt [--variation 10E] [--json]
  back: the wind (FROM direction and speed) that the heading and the track show. The ground speed is needed too.
  Every direction ends in T (true) or M (magnetic). Different references need --variation (E or W); nothing is guessed.
  A wind that cannot be held (across the course it is faster than the airspeed, or it leaves no ground speed along it) is said:
  exit 3. Speeds: kt, m/s, mph, km/h, ft/s. exit 0 answered, 3 cannot be held, 2 bad input";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ref {
    True,
    Mag,
}

impl Ref {
    fn word(self) -> &'static str {
        match self {
            Ref::True => "true",
            Ref::Mag => "magnetic",
        }
    }
    fn letter(self) -> char {
        match self {
            Ref::True => 'T',
            Ref::Mag => 'M',
        }
    }
}

fn direction(flag: &str, s: &str) -> Result<(f64, Ref), String> {
    let t = s.trim().trim_end_matches(|c: char| c.is_whitespace());
    let last = t.chars().last().map(|c| c.to_ascii_uppercase());
    let r = match last {
        Some('T') => Ref::True,
        Some('M') => Ref::Mag,
        _ => return Err(format!("{flag} {s}: say true or magnetic, like 270T or 270M")),
    };
    let body = t[..t.len() - 1].trim().trim_end_matches('°').trim();
    let v = calc::number(body).ok_or_else(|| format!("{flag} {s}: not a direction in degrees"))?;
    if !(0. ..=360.).contains(&v) {
        return Err(format!("{flag} {s}: a direction is 0 to 360 degrees"));
    }
    Ok((v, r))
}

fn variation(s: &str) -> Result<f64, String> {
    let t = s.trim();
    let (body, sign) = match t.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('E') => (&t[..t.len() - 1], 1.),
        Some('W') => (&t[..t.len() - 1], -1.),
        _ => return Err(format!("--variation {s}: say east or west, like 10E or 3.5W")),
    };
    let v = calc::number(body.trim().trim_end_matches('°')).filter(|v| (0. ..=180.).contains(v)).ok_or_else(|| format!("--variation {s}: not a number of degrees from 0 to 180"))?;
    Ok(sign * v)
}

fn norm(x: f64) -> f64 {
    let r = x.rem_euclid(360.);
    if (r - 360.).abs() < 1e-12 { 0. } else { r }
}

fn deg3(x: f64) -> String {
    let s = format!("{:05.1}", norm(x));
    if s == "360.0" { "000.0".into() } else { s }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut wf, mut ws, mut tas, mut course, mut heading, mut track, mut gs, mut var, mut json) = (None, None, None, None, None, None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--wind-from" => wf = Some(direction("--wind-from", val()?)?),
            "--wind-speed" => ws = Some(val()?.clone()),
            "--tas" => tas = Some(val()?.clone()),
            "--course" => course = Some(direction("--course", val()?)?),
            "--heading" => heading = Some(direction("--heading", val()?)?),
            "--track" => track = Some(direction("--track", val()?)?),
            "--gs" => gs = Some(val()?.clone()),
            "--variation" => var = Some(variation(val()?)?),
            s => return Err(format!("{s} is not an option of wind. {HELP}")),
        }
    }
    // The unit of the airspeed is the unit of the answer.
    let tas_s = tas.ok_or("wind needs --tas, the true airspeed, with its unit")?;
    let unit = calc::quantity(&tas_s)?.1;
    let per = calc::speed(&format!("1 {unit}")).map_err(|_| format!("--tas {tas_s}: write its unit: kt, m/s, mph, km/h or ft/s"))?;
    let v = calc::speed(&tas_s)?;
    if !(v > 0.) {
        return Err("the airspeed must be above 0".into());
    }
    let back = heading.is_some() || track.is_some() || gs.is_some();
    let forward = wf.is_some() || ws.is_some() || course.is_some();
    if back && forward {
        return Err("give the wind and the course (forward) or the heading, track and ground speed (back), not both".into());
    }
    let mut notes = vec!["a direction of the wind is where it blows FROM: 090 is a wind from the east".to_string()];
    let mut out = serde_json::json!({});
    let mut checks = vec![];
    // Brings a direction to a reference, with the variation when it must change.
    let to = |d: (f64, Ref), want: Ref| -> Result<f64, String> {
        if d.1 == want {
            return Ok(d.0);
        }
        let var = var.ok_or("true and magnetic directions are mixed: say --variation 10E or 10W (true = magnetic + east)")?;
        Ok(if want == Ref::True { d.0 + var } else { d.0 - var })
    };
    if forward {
        let (wf, course) = (wf.ok_or("forward needs --wind-from")?, course.ok_or("forward needs --course")?);
        let w = calc::speed(&ws.ok_or("forward needs --wind-speed")?)?;
        if w < 0. {
            return Err("the wind speed is 0 or more".into());
        }
        let r = course.1;
        let (wfr, c) = (to(wf, r)?, course.0);
        let rel = (wfr - c).to_radians();
        let s = w * rel.sin() / v;
        notes.push(format!("wind from {}{} at {} {unit}, airspeed {} {unit}, course {}{}", deg3(wf.0), wf.1.letter(), num(w / per), num(v / per), deg3(c), r.letter()));
        if s.abs() >= 1. {
            checks.push(Check::new("Course", Res::Fail, format!("cannot be held: the wind across the course is {} {unit}, the airspeed is only {} {unit}", num((w * rel.sin()).abs() / per), num(v / per))));
        } else {
            let wca = s.asin();
            let ground = v * wca.cos() - w * rel.cos();
            if ground <= 0. {
                checks.push(Check::new("Course", Res::Fail, format!("cannot be held: with the nose {} deg off to hold the line, the wind along the course leaves no ground speed ({} {unit})", num(wca.to_degrees().abs()), num(ground / per))));
            } else {
                let h = c + wca.to_degrees();
                let mut hs = serde_json::Map::new();
                hs.insert(r.word().into(), serde_json::json!(norm(h)));
                let mut said = format!("{}{}", deg3(h), r.letter());
                let other = if r == Ref::True { Ref::Mag } else { Ref::True };
                if let Some(vr) = var {
                    let ho = if other == Ref::Mag { h - vr } else { h + vr };
                    hs.insert(other.word().into(), serde_json::json!(norm(ho)));
                    said += &format!(" = {}{}", deg3(ho), other.letter());
                }
                checks.push(Check::new("Course", Res::Pass, format!("fly heading {said}, wind correction {} deg {}, ground speed {} {unit}", num(wca.to_degrees().abs()), if wca >= 0. { "to the right" } else { "to the left" }, num(ground / per))));
                out["heading_deg"] = serde_json::Value::Object(hs);
                out["correction_deg"] = serde_json::json!(wca.to_degrees());
                out["ground_speed"] = serde_json::json!(ground / per);
            }
        }
    } else if back {
        let (h, tr) = (heading.ok_or("back needs --heading")?, track.ok_or("back needs --track")?);
        let g = gs.ok_or("airspeed, heading and track are not enough to find the wind: the ground speed is needed too (--gs). With only those three the wind is known along a line, not in size")?;
        let g = calc::speed(&g)?;
        if !(g > 0.) {
            return Err("the ground speed must be above 0".into());
        }
        let r = h.1;
        let (hd, td) = (h.0.to_radians(), to(tr, r)?.to_radians());
        let (east, north) = (g * td.sin() - v * hd.sin(), g * td.cos() - v * hd.cos());
        let speed = east.hypot(north);
        notes.push(format!("airspeed {} {unit} on heading {}{}, ground speed {} {unit} on track {}{}", num(v / per), deg3(h.0), r.letter(), num(g / per), deg3(to(tr, r)?), r.letter()));
        if speed < 1e-9 * (v + g) {
            checks.push(Check::new("Wind", Res::Pass, "calm: the ground vector is the air vector, so there is no wind to name"));
            out["wind_speed"] = serde_json::json!(0.);
        } else {
            let from = norm(east.atan2(north).to_degrees() + 180.);
            let mut said = format!("{}{}", deg3(from), r.letter());
            let mut f = serde_json::Map::new();
            f.insert(r.word().into(), serde_json::json!(from));
            if let Some(vr) = var {
                let other = if r == Ref::True { Ref::Mag } else { Ref::True };
                let fo = norm(if other == Ref::Mag { from - vr } else { from + vr });
                f.insert(other.word().into(), serde_json::json!(fo));
                said += &format!(" = {}{}", deg3(fo), other.letter());
            }
            checks.push(Check::new("Wind", Res::Pass, format!("wind FROM {said} at {} {unit}", num(speed / per))));
            out["wind_from_deg"] = serde_json::Value::Object(f);
            out["wind_speed"] = serde_json::json!(speed / per);
        }
    } else {
        return Err("give the wind and the course (forward: --wind-from, --wind-speed, --tas, --course) or the heading, track and ground speed (back: --tas, --heading, --track, --gs)".into());
    }
    out["unit"] = serde_json::json!(unit);
    Ok(calc::show("Wind triangle", &notes, &checks, out, json))
}
