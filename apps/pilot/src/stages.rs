//! `pilot stages FILE.ork` (row 79): a rocket of several stages, or with a cluster of motors: what each stage weighs, whether every
//! combination of them is stable, when they ignite and separate, and how high the top stage goes.
//!
//! The way up is worked out along a straight line without wind, with the drag and the center of pressure of `pilot rocket` for the
//! stages that are still there. When a motor ignites and a stage separates follows IgnitionEvent.java and
//! StageSeparationConfiguration.java of OpenRocket (opened 2026-12-24).

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::rocket::motor::{self, Motor};
use crate::rocket::ork::{self, Stage};
use crate::rocket::shape::{Air, Rocket, MOTORS, STAGES};
use serde_json::json;

pub const HELP: &str = "pilot stages FILE.ork --min-thrust 5 --min-stability 1 [--config ID] [--motors FILE.eng] [--rod 2 m] [--ground 300 m] [--json]
  every stage of an OpenRocket design with its motors (a cluster counts each), the mass, center of gravity, center of pressure and stability in calibers of each combination that flies, when each stage ignites and separates, and the height and speed at those moments.
  Not checked too: a stage that is still there when the motor above it ignites, since what that motor does to it is not calculated.
  FAIL: less thrust for the weight at liftoff than --min-thrust, a combination below --min-stability, a stage that separates while it burns or never, a motor that ignites after the rocket began to fall or never. Not checked: something in the design that Pilot does not read.
  --motors: thrust curves of motors that Pilot does not have. Not supported: side boosters, two kinds of motor in one stage, separation at a height or at the top.
  Straight up, without wind, and only the way up: the way down of each stage needs its own parachute check (`pilot parachute`, `pilot dualdeploy`). One motor of a cluster that does not ignite turns the rocket: that is not in here. Do not use this for safety decisions.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;

struct Burn {
    motor: Motor,
    count: f64,
    back: f64,
    from: f64,
}

impl Burn {
    fn end(&self) -> f64 {
        self.from + self.motor.burn()
    }
    fn mass(&self, t: f64) -> f64 {
        self.count * self.motor.mass(t - self.from)
    }
    fn thrust(&self, t: f64) -> f64 {
        self.count * self.motor.thrust(t - self.from)
    }
}

/// Mass and its center for the stages in `rocket` with their motors, at a moment.
fn loaded(rocket: &Rocket, burns: &[Burn], t: f64) -> (f64, f64) {
    let (mut mass, mut turn) = (rocket.mass(), rocket.mass() * rocket.cg());
    for b in burns {
        let m = b.mass(t);
        mass += m;
        turn += m * (b.back - b.motor.length / 2.);
    }
    (mass, turn / mass)
}

/// When each stage ignites, from the bottom up, and when each lower one separates. None: never.
fn timeline(stages: &[Stage], motors: &[(Motor, f64, f64)]) -> Result<(Vec<Option<f64>>, Vec<Option<f64>>), String> {
    let n = stages.len();
    let mut fire: Vec<Option<f64>> = vec![None; n];
    let burnt = |fire: &[Option<f64>], i: usize| fire[i].map(|t| t + motors[i].0.burn());
    // A plugged motor has no ejection charge; one without a delay in the file is not known to have one.
    let ejects = |fire: &[Option<f64>], i: usize| stages[i].motor.as_ref().filter(|m| !m.0.plugged).and_then(|m| m.0.delay).zip(burnt(fire, i)).map(|(d, t)| d + t);
    for i in (0..n).rev() {
        let (event, delay) = &stages[i].ignition;
        let at = match (event.as_str(), i + 1 == n) {
            ("launch", _) | ("automatic", true) => Some(0.),
            ("automatic" | "ejectioncharge", false) => ejects(&fire, i + 1),
            ("burnout", false) => burnt(&fire, i + 1),
            ("never" | "ejectioncharge" | "burnout", _) => None,
            (x, _) => return Err(format!("{}: the ignition \"{x}\" is not supported", stages[i].name)),
        };
        fire[i] = at.map(|t| t + delay);
    }
    let mut part = vec![None; n];
    for i in 1..n {
        let (event, delay) = stages[i].separation.as_ref().ok_or("a lower stage does not say when it separates")?;
        let at = match event.as_str() {
            "launch" => Some(0.),
            "ignition" => fire[i],
            "burnout" => burnt(&fire, i),
            "ejection" => ejects(&fire, i),
            "upperignition" => fire[i - 1],
            "never" => None,
            x => return Err(format!("{}: the separation \"{x}\" is not supported", stages[i].name)),
        };
        part[i] = at.map(|t| t + delay);
    }
    Ok((fire, part))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--min-thrust", "--min-stability", "--config", "--motors", "--rod", "--ground"], &["--json"])?;
    let file = a.file("stages needs an OpenRocket file")?;
    let number = |flag: &str| -> Result<f64, String> { a.one(flag)?.and_then(calc::number).ok_or_else(|| format!("{flag} is needed: a number")) };
    let (least_thrust, least_stable) = (number("--min-thrust")?, number("--min-stability")?);
    let rod = match a.q("--rod", &[Dim::Length])? { Some(q) => field::positive(q, "--rod")?.si, None => 1. };
    let ground = a.q("--ground", &[Dim::Length])?.map_or(0., |q| q.si);
    let bytes = quarter_report::read_file(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let design = ork::open(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let whole = design.rocket();
    let stages = design.stages(a.one("--config")?).map_err(|e| format!("{file}: {e}"))?;
    let mut known = match a.one("--motors")? {
        Some(f) => {
            let text = quarter_report::read_text(f, crate::LARGEST_FILE).map_err(|e| format!("{f}: {e}"))?;
            if let Some(why) = motor::cut_reason(&text) {
                return Err(format!("{f}: {why}"));
            }
            motor::read(&text).map_err(|e| format!("{f}: {e}"))?
        }
        None => vec![],
    };
    known.extend(motor::known());
    let mut motors: Vec<(Motor, f64, f64)> = vec![];
    for s in &stages {
        let (c, n, back) = s.motor.as_ref().ok_or_else(|| format!("{file}: {} has no motor in this configuration", s.name))?;
        let m = known.iter().find(|m| m.name == c.motor).ok_or_else(|| format!("{file}: Pilot has no thrust curve of the motor \"{} {}\" of {}. No motor file is included with this program. Give your own with --motors", c.maker, c.motor, s.name))?;
        motors.push((m.clone(), f64::from(*n), *back));
    }
    let (fire, part) = timeline(&stages, &motors).map_err(|e| format!("{file}: {e}"))?;
    let n = stages.len();
    let burns: Vec<Burn> = motors.into_iter().zip(&fire).map(|((motor, count, back), t)| Burn { motor, count, back, from: t.unwrap_or(f64::INFINITY) }).collect();
    // The rocket as it is with its first k stages.
    let combination = |k: usize| Rocket { name: whole.name.clone(), parts: whole.parts.iter().filter(|p| p.node.get(1).is_some_and(|c| stages[..k].iter().any(|s| s.child == *c))).cloned().collect(), mount: None, left_out: vec![], shoulders: vec![] };
    let rockets: Vec<Rocket> = (1..=n).map(combination).collect();
    let doubts: Vec<String> = whole.left_out.iter().filter(|l| *l != MOTORS && *l != STAGES).map(|l| l.trim_end_matches('.').to_string()).collect();

    let mut checks = vec![];
    for i in 0..n {
        let name = &stages[i].name;
        if fire[i].is_none() {
            checks.push(Check::new(&format!("{name}: ignition"), Res::Fail, format!("its motor never ignites (\"{}\" with no such event)", stages[i].ignition.0)));
        }
        if i > 0 {
            checks.push(match part[i] {
                None => Check::new(&format!("{name}: separation"), Res::Fail, "it never separates"),
                Some(t) => {
                    let (end, next) = (burns[i].end(), fire[i - 1].unwrap_or(f64::INFINITY));
                    let bad = field::under(t, end);
                    let mut doubts = doubts.clone();
                    // One step of the flight below is allowed for: both can follow the same event.
                    if t > next + 0.002 {
                        doubts.push(format!("{} burns for {} s into the stage that is still below it", stages[i - 1].name, num(t - next)));
                    }
                    field::make(&format!("{name}: separation"), bad, &doubts, format!("at {} s; it burns until {} s, and {} ignites at {} s", num(t), num(end), stages[i - 1].name, if next.is_finite() { num(next) } else { "no".into() }), None)
                }
            });
        }
    }
    // Each combination at its start, with the motors as they are then.
    let mut rows = vec![];
    for k in (1..=n).rev() {
        let r = &rockets[k - 1];
        let start = if k == n { 0. } else { part[k].unwrap_or(f64::INFINITY) };
        let names = stages[..k].iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" + ");
        if !(r.width() > 0.) || !(r.mass() > 0.) {
            return Err(format!("{file}: {names} has no body or no mass"));
        }
        let (mass, cg) = loaded(r, &burns[..k], if start.is_finite() { start } else { 0. });
        match r.cp(0.3) {
            None => checks.push(Check::new(&format!("{names}: stability"), Res::Fail, "it has no fins or nose that give a center of pressure")),
            Some((cp, _)) => {
                let calibers = (cp - cg) / r.width();
                checks.push(field::make(&format!("{names}: stability"), field::under(calibers, least_stable), &doubts, format!("{} calibers, at least {} are needed; {} kg, center of gravity {} m and center of pressure {} m from the tip", num(calibers), num(least_stable), num(mass), num(cg), num(cp)), Some((calibers, least_stable, calibers - least_stable, "calibers"))));
                rows.push(json!({"stages": names, "from_s": start.is_finite().then_some(start), "mass_kg": mass, "cg_m": cg, "cp_m": cp, "calibers": calibers}));
            }
        }
    }
    let (liftoff, _) = loaded(&rockets[n - 1], &burns, 0.);
    let push: f64 = burns.iter().filter(|b| b.from == 0.).map(|b| b.count * b.motor.average()).sum();
    let ratio = push / (liftoff * G);
    checks.push(field::make("Thrust at liftoff", field::under(ratio, least_thrust), &doubts, format!("{} times the weight, at least {} is needed: {} N on average from {} motor(s), {} kg", num(ratio), num(least_thrust), num(push), num(burns.iter().filter(|b| b.from == 0.).map(|b| b.count).sum()), num(liftoff)), Some((ratio, least_thrust, ratio - least_thrust, ""))));

    // The way up.
    const STEP: f64 = 0.002;
    let (mut t, mut y, mut v, mut fastest, mut k) = (0f64, 0f64, 0f64, 0f64, n);
    let mut events: Vec<(f64, f64, f64, String)> = vec![];
    let mut told = vec![false; n];
    let mut off = None;
    while t < 600. {
        while k > 1 && part[k - 1].is_some_and(|s| t >= s) {
            events.push((t, y, v, format!("{} separates", stages[k - 1].name)));
            k -= 1;
        }
        for i in 0..k {
            if !told[i] && t >= burns[i].from {
                told[i] = true;
                events.push((t, y, v, format!("{} ignites", stages[i].name)));
            }
        }
        let air = Air::at(y, ground, 0.);
        let r = &rockets[k - 1];
        let (mass, _) = loaded(r, &burns[..k], t);
        let thrust: f64 = burns[..k].iter().map(|b| b.thrust(t)).sum();
        let front = std::f64::consts::PI * r.width() * r.width() / 4.;
        let drag = 0.5 * air.density * v * v * r.cd(v, &air) * front;
        let a = (thrust - drag) / mass - G;
        // It stands on the pad until the push is enough.
        v = if y <= 0. && v <= 0. && a < 0. { 0. } else { v + a * STEP };
        y += v * STEP;
        t += STEP;
        fastest = fastest.max(v);
        if off.is_none() && y >= rod {
            off = Some(v);
        }
        if y > 0. && v < 0. {
            break;
        }
        if y <= 0. && t > burns[n - 1].end() + 1. {
            break;
        }
    }
    let top = y.max(0.);
    if top <= 0. {
        checks.push(Check::new("Flight", Res::Fail, "it does not leave the pad"));
    }
    for i in 0..n {
        if fire[i].is_some() && !told[i] {
            checks.push(Check::new(&format!("{}: ignition", stages[i].name), Res::Fail, format!("it would ignite at {} s, and the rocket falls from {} s on: a motor that ignites then drives it into the ground", num(burns[i].from), num(t))));
        }
    }
    let mut notes = vec![format!("{}: {} stage(s), apogee {} m after {} s, up to {} m/s, {} off the rod", whole.name, n, num(top), num(t), num(fastest), off.map_or("not".into(), |v| format!("{} m/s", num(v))))];
    for (s, b) in stages.iter().zip(&burns) {
        notes.push(format!("{}: {} x {} {}, {} Ns in all", s.name, num(b.count), b.motor.maker, b.motor.name, num(b.count * b.motor.impulse())));
    }
    notes.extend(events.iter().map(|(t, y, v, what)| format!("{} s, {} m, {} m/s: {what}", num(*t), num(*y), num(*v))));
    notes.push("Straight up, without wind, and only the way up. Do not use this for safety decisions".into());
    let shown: Vec<_> = events.iter().map(|(t, y, v, what)| json!({"at_s": t, "height_m": y, "speed_m_s": v, "event": what})).collect();
    let made: Vec<_> = stages.iter().zip(&burns).map(|(s, b)| json!({"stage": s.name, "motor": b.motor.name, "count": b.count, "impulse_ns": b.count * b.motor.impulse()})).collect();
    Ok(calc::show("Stages and clusters", &notes, &checks, json!({"stages": made, "combinations": rows, "events": shown, "height_m": top, "top_at_s": t, "fastest_m_s": fastest, "liftoff_kg": liftoff, "thrust_to_weight": ratio}), a.has("--json")))
}
