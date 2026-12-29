//! `pilot testplan performance FILE.plane` (row 34): the test points for level speed, climb, endurance, range and take-off.
//! `pilot testplan stability FILE.plane...` (row 35): the maneuvers for static, dynamic and lateral stability, for each loading.
//! What the design is calculated to do stands beside each point, so that the flight has something to be compared with.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q};
use crate::plane::study::Point;
use crate::plane::{Foils, Grade, Plane, Study};
use serde_json::{json, Value};

pub const HELP: &str = "pilot testplan performance FILE.plane --highest-speed 25 m/s --stall-margin 1.3 --hold \"60 s\" --climb-height 50 m --takeoff-margin 1.2 [--out PAGE.txt] [--points PLAN.txt --tolerance \"speed 1 m/s | altitude 15 m | weight 0.1 kg | cg 0.005 m\"] [--json]
usage: pilot testplan stability FORWARD.plane [AFT.plane ...] --highest-speed 25 m/s --stall-margin 1.3 --min-double 10 s [--out PAGE.txt] [--json]
  performance: five level speeds from --stall-margin times the stall speed to --highest-speed, each held for --hold; three climbs at full power over --climb-height; the speeds for the longest time and the longest range; and take-offs both ways along the field, lifted off at --takeoff-margin times the stall speed. Beside each point: the calculated power, climb rate, time or range, and how many flights the energy of the battery is enough for. --points writes the level points for `pilot testpoints`, which then says which were flown.
  stability: one aircraft file for each loading, such as the forward and the aft center of gravity. Static: the elevator at five speeds. Dynamic: an elevator doublet for the short period, a release from an offset speed for the phugoid. Lateral: a rudder doublet for the Dutch roll, an aileron step for the roll, a release from a bank of 10 degrees for the spiral. The half length of a doublet is 2.331 / natural frequency, where its signal is strongest. A motion that doubles in less than --min-double FAILS: it is not to be flown without an autopilot that holds it.
  The margins and the highest speed are your limits, and nothing is planned outside them. The numbers are calculated and not measured. Do not use this for safety decisions.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// The strongest signal of a doublet: sin^2(x) / x is largest at x = 1.1656, and x is half of frequency times half length.
const DOUBLET: f64 = 2.3312;

fn study(file: &str, speed: Option<f64>) -> Result<(Plane, Study), String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let mut p = Plane::whole(&text).map_err(|e| format!("{file}: {e}"))?;
    if let Some(v) = speed {
        p.day.speed = v;
    }
    let s = Study::new(&p, &mut Foils::beside(Path::new(file).parent())).map_err(|e| format!("{file}: {e}"))?;
    Ok((p, s))
}

/// Level flight at a speed, on a straight line between the two nearest that were calculated.
fn level(s: &Study, v: f64) -> Option<Point> {
    let i = s.speeds.windows(2).position(|w| w[0].speed <= v && v <= w[1].speed)?;
    let (a, b) = (&s.speeds[i], &s.speeds[i + 1]);
    let k = (v - a.speed) / (b.speed - a.speed);
    let mix = |x: f64, y: f64| x + (y - x) * k;
    Some(Point { speed: v, power: mix(a.power, b.power), climb: mix(a.climb, b.climb), elevator: mix(a.elevator, b.elevator), ..*a })
}

struct Limits {
    top: Q,
    /// Times the stall speed.
    margin: f64,
}

fn factor(a: &Args, flag: &str) -> Result<f64, String> {
    let t = a.one(flag)?.ok_or_else(|| format!("{flag} is needed: a number of times the stall speed, such as 1.3"))?;
    calc::number(t).filter(|v| *v > 1. && *v < 5.).ok_or_else(|| format!("{flag} is a number above 1 and below 5"))
}

fn limits(a: &Args) -> Result<Limits, String> {
    let top = field::positive(a.q("--highest-speed", &[Dim::Speed])?.ok_or("--highest-speed is needed: the highest speed that these tests may reach")?, "--highest-speed")?;
    Ok(Limits { top, margin: factor(a, "--stall-margin")? })
}

/// What makes the numbers of a design unfit to plan with.
fn sound(file: &str, s: &Study, l: &Limits, checks: &mut Vec<Check>) {
    let slow = l.margin * s.stall;
    checks.push(if slow < l.top.si {
        Check::new(&format!("{file}: speeds"), Res::Pass, format!("from {} to {} m/s, stall {} m/s", num(slow), num(l.top.si), num(s.stall)))
    } else {
        Check::new(&format!("{file}: speeds"), Res::Fail, format!("the slowest speed of {} m/s is not below the highest of {} m/s", num(slow), num(l.top.si)))
    });
    let stops: Vec<&str> = s.checks.iter().filter(|c| c.grade == Grade::Stop).map(|c| c.title.as_str()).collect();
    if !stops.is_empty() {
        checks.push(Check::new(&format!("{file}: aircraft"), Res::Fail, stops.join("; ")));
    }
    if s.least_re < 6e4 || s.cruise.sure < 0.8 {
        checks.push(Check::new(&format!("{file}: calculation"), Res::Not, "the airfoil data is not reliable for this design (small chord or low speed)"));
    }
}

fn five(from: f64, to: f64) -> Vec<f64> {
    (0..5).map(|i| from + (to - from) * f64::from(i) / 4.).collect()
}

fn save(out: &str, text: &str) -> Result<(), String> {
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))
}

/// The plan to take along, only when nothing in it is in doubt.
fn finish(a: &Args, title: &str, notes: Vec<String>, checks: Vec<Check>, extra: Value) -> Result<i32, String> {
    let mut notes = notes;
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        save(out, &format!("{title}\n\n{}\n\nCalculated and not measured. Do not use this for safety decisions.\nPlanned by: ____________________  Approved by: ____________________\n", notes.join("\n")))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show(title, &notes, &checks, extra, a.has("--json")))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    match args.first().map(String::as_str) {
        Some("performance") => performance(&args[1..]),
        Some("stability") => stability(&args[1..]),
        _ => Err("write testplan performance FILE.plane ... or testplan stability FILE.plane ...".into()),
    }
}

fn performance(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--highest-speed", "--stall-margin", "--hold", "--climb-height", "--takeoff-margin", "--out", "--points", "--tolerance"], &["--json"])?;
    let file = a.file("testplan performance needs one aircraft file")?;
    let l = limits(&a)?;
    let need = |flag: &str, dim: Dim| -> Result<Q, String> { field::positive(a.q(flag, &[dim])?.ok_or_else(|| format!("{flag} is needed"))?, flag) };
    let (hold, height) = (need("--hold", Dim::Time)?, need("--climb-height", Dim::Length)?);
    let lift_off = factor(&a, "--takeoff-margin")?;
    let (p, s) = study(file, None)?;
    let mut checks = vec![];
    sound(file, &s, &l, &mut checks);
    let slow = l.margin * s.stall;
    let mut notes = vec![format!("{}: {} kg, center of gravity {} m from the nose, altitude {} m", p.name, num(s.weight.mass), num(s.weight.at[0]), num(p.day.height))];
    let mut rows: Vec<Value> = vec![];
    let mut points: Vec<(String, f64)> = vec![];
    let mut energy = 0.;

    notes.push(format!("LEVEL SPEED: hold each speed and altitude for {}, once in each direction; record speed, power and temperature", hold.show(hold.si)));
    for (i, v) in five(slow, l.top.si).into_iter().enumerate() {
        let name = format!("level-{}", i + 1);
        match level(&s, v) {
            Some(x) if p.power.most <= 0. || x.climb >= 0. => {
                energy += 2. * x.power * hold.si;
                notes.push(format!("  {name}: {} m/s, calculated {} W", num(v), num(x.power)));
                rows.push(json!({"point": name, "speed_m_s": v, "power_w": x.power}));
                points.push((name, v));
            }
            _ => checks.push(Check::new(&name, Res::Fail, format!("{} m/s is above what the aircraft is calculated to reach in level flight: lower --highest-speed", num(v)))),
        }
    }
    // The best climb and one speed on each side of it, inside the limits.
    if p.power.most > 0. {
        let best = s.speeds.iter().filter(|x| x.speed >= slow && x.speed <= l.top.si).filter(|x| !x.too_steep()).max_by(|x, y| x.climb.total_cmp(&y.climb)).filter(|x| x.climb > 0.);
        match best {
            Some(b) => {
                notes.push(format!("CLIMB: full power through {} of altitude at a constant speed, across the wind, once in each direction", height.show(height.si)));
                for (i, v) in [0.9 * b.speed, b.speed, 1.1 * b.speed].into_iter().enumerate() {
                    let v = v.clamp(slow, l.top.si);
                    let Some(x) = level(&s, v).filter(|x| x.climb > 0.) else { continue };
                    if x.too_steep() {
                        notes.push(format!("  climb-{}: {} m/s is not in the plan. At full power it would climb faster than it flies there, which this calculation does not cover", i + 1, num(v)));
                        continue;
                    }
                    let time = height.si / x.climb;
                    energy += 2. * p.power.most * time;
                    notes.push(format!("  climb-{}: {} m/s, calculated {} m/s up, {} s", i + 1, num(v), num(x.climb), num(time)));
                    rows.push(json!({"point": format!("climb-{}", i + 1), "speed_m_s": v, "climb_m_s": x.climb, "time_s": time}));
                }
            }
            None if s.speeds.iter().any(|x| x.speed <= l.top.si && x.too_steep()) => checks.push(Check::new("Climb", Res::Not, "it would climb faster than it flies: check most under [power], in W")),
            None => checks.push(Check::new("Climb", Res::Fail, "the aircraft is calculated not to climb at any speed inside your limits")),
        }
    } else {
        checks.push(Check::new("Climb", Res::Not, "the file gives no motor power (most, under [power])"));
    }
    let store = p.power.battery * 3600. * p.power.usable;
    if s.energy_beyond(&p) {
        checks.push(Check::new("Endurance and range", Res::Not, "no battery of this weight holds that much: check battery under [power], in Wh"));
    } else if store > 0. {
        notes.push("ENDURANCE AND RANGE: one flight each, from a full battery to your reserve, at a constant speed and altitude; record the energy used".into());
        for (name, x) in [("endurance", &s.longest), ("range", &s.furthest)] {
            // Never slower than the margin to the stall allows, nor faster than the limit.
            let v = x.speed.clamp(slow, l.top.si.max(slow));
            let Some(x) = level(&s, v) else {
                checks.push(Check::new(name, Res::Not, format!("nothing is calculated for {} m/s", num(v))));
                continue;
            };
            let time = store / x.power;
            notes.push(format!("  {name}: {} m/s, calculated {} W, {} min, {} km", num(v), num(x.power), num(time / 60.), num(time * v / 1000.)));
            rows.push(json!({"point": name, "speed_m_s": v, "power_w": x.power, "time_s": time, "range_m": time * v}));
            if points.iter().all(|p| (p.1 - v).abs() > 1e-9) {
                points.push((name.to_string(), v));
            }
        }
        let flights = (energy / store).ceil();
        notes.push(format!("Energy of the level and climb points: {} Wh, that is {} flight(s) with the {} Wh that may be used of a battery", num(energy / 3600.), num(flights), num(store / 3600.)));
        rows.push(json!({"energy_wh": energy / 3600., "flights": flights}));
    } else {
        checks.push(Check::new("Endurance and range", Res::Not, "the file gives no battery energy (battery, under [power])"));
    }
    let off = lift_off * s.stall;
    notes.push(format!("TAKE-OFF: 3 runs in each direction, lift off at {} m/s ({} times the stall speed); measure the distance from standstill to lift-off, and record wind, temperature, surface and slope. The distance is not calculated here", num(off), num(lift_off)));
    rows.push(json!({"point": "takeoff", "speed_m_s": off}));

    if let Some(out) = a.one("--points")? {
        let tolerance = a.one("--tolerance")?.ok_or("--points needs --tolerance: how close a flown point has to be")?;
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        let axes: Vec<&str> = tolerance.split('|').filter_map(|t| t.split_whitespace().next()).collect();
        let mut text = format!("# Level points of {}, planned with Pilot\nTolerance: {tolerance}\n", p.name.replace(['\n', '\r'], " "));
        for (name, v) in &points {
            let at: Vec<String> = axes.iter().filter_map(|ax| Some(match *ax { "speed" => format!("speed {v} m/s"), "altitude" => format!("altitude {} m", p.day.height), "weight" => format!("weight {} kg", s.weight.mass), "cg" => format!("cg {} m", s.weight.at[0]), _ => return None })).collect();
            text += &format!("Point: {name} | {}\n", at.join(" | "));
        }
        text += &format!("End: {}\n", points.len());
        crate::testpoints::read_plan(&text).map_err(|e| format!("--tolerance: {e}"))?;
        save(out, &text)?;
        notes.push(format!("Written: {out}"));
    }
    finish(&a, "Plan of the performance tests", notes, checks, json!({"points": rows}))
}

fn stability(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--highest-speed", "--stall-margin", "--min-double", "--out"], &["--json"])?;
    if a.pos.is_empty() {
        return Err("testplan stability needs an aircraft file for each loading".into());
    }
    let l = limits(&a)?;
    let double = field::positive(a.q("--min-double", &[Dim::Time])?.ok_or("--min-double is needed: the shortest time in which a motion may double")?, "--min-double")?.si;
    let (mut checks, mut notes, mut rows) = (vec![], vec![], vec![]);
    for (i, file) in a.pos.iter().enumerate() {
        if a.pos[..i].contains(file) {
            return Err(format!("{file} is written twice"));
        }
        let (p, first) = study(file, None)?;
        sound(file, &first, &l, &mut checks);
        let slow = l.margin * first.stall;
        notes.push(format!("LOADING {}: {file}, {} kg, center of gravity {} m from the nose, static margin {} %", i + 1, num(first.weight.mass), num(first.weight.at[0]), num(first.margin() * 100.)));
        if slow >= l.top.si {
            continue;
        }
        if first.slopes.elevator[1] == 0. {
            checks.push(Check::new(&format!("{file}: elevator"), Res::Not, "no surface has an elevator, so nothing can be planned for it"));
        }
        notes.push("  STATIC: trim at the middle speed, then hold each speed with the elevator alone; record the elevator. A stable aircraft needs more trailing edge up the slower it flies".into());
        for v in five(slow, l.top.si) {
            match level(&first, v) {
                Some(x) => {
                    notes.push(format!("    {} m/s: calculated elevator {} deg", num(v), num(x.elevator)));
                    rows.push(json!({"file": file, "maneuver": "static", "speed_m_s": v, "elevator_deg": x.elevator}));
                }
                None => checks.push(Check::new(&format!("{file}: static at {} m/s", num(v)), Res::Not, "nothing is calculated for this speed")),
            }
        }
        for v in [slow, (slow + l.top.si) / 2., l.top.si] {
            let (_, s) = study(file, Some(v))?;
            // The first look was at one speed only.
            if s.least_re < 6e4 || s.cruise.sure < 0.8 {
                checks.push(Check::new(&format!("{file}: calculation at {} m/s", num(v)), Res::Not, "the airfoil data is not reliable at this speed (small chord or low speed)"));
            }
            if let Some(c) = s.checks.iter().find(|c| c.grade == Grade::Stop && c.title.starts_with("Not enough elevator")) {
                checks.push(Check::new(&format!("{file}: elevator at {} m/s", num(v)), Res::Fail, c.title.clone()));
            }
            notes.push(format!("  DYNAMIC AND LATERAL at {} m/s, trimmed, controls free of the pilot after each input", num(v)));
            if s.modes.len() != 5 {
                let names: Vec<&str> = s.modes.iter().map(|m| m.name).collect();
                checks.push(Check::new(&format!("{file}: motions at {} m/s", num(v)), Res::Fail, format!("{} of {} do not have the usual five motions ({}): they are not planned as single tests", p.name, file, names.join(", "))));
                continue;
            }
            for m in &s.modes {
                use crate::plane::study::{DUTCH, NOD, ROLL, SPIRAL, WAVE};
                let omega = m.real.hypot(m.turns);
                let half = DOUBLET / omega;
                let ends = |n: f64| m.period().map_or(m.half() * n, |t| t * n);
                let (what, input, record) = match m.name {
                    NOD => (format!("elevator doublet, {} s each way", num(half)), Some(half), ends(3.)),
                    DUTCH => (format!("rudder doublet, {} s each way", num(half)), Some(half), ends(3.)),
                    WAVE => {
                        // A tenth slower, or faster where slower would pass the margin to the stall.
                        let to = if 0.9 * v >= slow { 0.9 * v } else { (1.1 * v).min(l.top.si) };
                        (format!("hold the elevator until the speed is {} m/s, then back to the trimmed elevator", num(to)), None, ends(2.))
                    }
                    ROLL => ("aileron step to a bank of 30 degrees, then the other way".to_string(), None, m.half() * 5.),
                    SPIRAL => ("bank 10 degrees, center the controls, and wait".to_string(), None, m.half().min(20.)),
                    _ => continue,
                };
                let grows = m.real > 0.;
                let how = format!("{}{} in {} s", m.period().map_or(String::new(), |t| format!("period {} s, damping {}, ", num(t), num(m.damping()))), if grows { "doubles" } else { "halves" }, num(m.half()));
                notes.push(format!("    {}: {what}. Record {} s. Calculated: {how}", m.name, num(record)));
                rows.push(json!({"file": file, "maneuver": m.name, "speed_m_s": v, "half_length_s": input, "record_s": record, "period_s": m.period(), "damping": m.damping(), "half_or_double_s": m.half(), "grows": grows}));
                if grows && field::under(m.half(), double) {
                    checks.push(Check::new(&format!("{file}: {} at {} m/s", m.name, num(v)), Res::Fail, format!("it doubles in {} s, and your shortest time is {} s", num(m.half()), num(double))));
                }
            }
        }
    }
    notes.push("Stop a test when the speed or the bank leaves your limits, or a motion grows. Fly the forward center of gravity first".into());
    finish(&a, "Plan of the stability tests", notes, checks, json!({"maneuvers": rows}))
}
