//! `pilot joints LOG --joint elbow --pos elbow_pos --pos-min -1.5 rad --pos-max 2 rad --speed elbow_vel --speed-max 3 rad/s
//! --torque elbow_tq --torque-max 40 Nm` (row 159): how close a robot's joints came to their position, speed and torque
//! limits in a log, how often they went beyond, and for how long.
//!
//! The limits are typed, each with its unit, and are never read from a file of the robot. The signals are columns of a CSV
//! log, or signals of a ULog or a ROS bag (named as the reader names them, such as joint_states.position[2]). The unit of a
//! signal is in its heading ("elbow_pos (rad)"), in the log, or on the command line (--pos-unit rad); a unit that is nowhere
//! is asked for, and two that disagree are refused. A limit and its signal must be of one kind (an angle and an angle).
//!
//! For each limit: the closest approach (the margin to the limit, and for speed and torque the part of the limit that was
//! used), the number of times a sample went beyond it (one time is one run of samples beyond), the samples beyond, the time
//! beyond (each interval that starts at a sample beyond the limit, up to the next sample) and the longest time of one run.
//! Speed and torque are judged by their size (a negative one is as large as a positive one). Exactly at a limit is inside it.
//! With --allow 20 ms a run beyond the limit that lasts no longer than that passes; the default is 0, so one sample beyond fails.
//!
//! A gap of more than three usual steps, fewer than 3 samples, or a log that may be cut at its end makes a limit that held Not
//! checked; a limit that was beaten stays FAIL. What the joint did between two samples is not known.

use crate::calc::{self, num, Check};
use crate::field::{self, Args, Dim, Q};
use serde_json::json;

pub const HELP: &str = "pilot joints LOG --joint NAME [--pos SIGNAL [--pos-unit rad] [--pos-min 1 rad] [--pos-max 2 rad]] [--speed SIGNAL [--speed-unit rad/s] [--speed-max 3 rad/s]] [--torque SIGNAL [--torque-unit Nm] [--torque-max 40 Nm]] [--joint NAME2 ...] [--allow 20 ms] [--time COLUMN] [--json]
  how close each joint came to its limits in the log, how often it went beyond and for how long. Each limit is typed with its unit; a signal's unit is in its heading, in the log or on the command line, never guessed. Speed and torque are judged by size. Exactly at a limit passes; with --allow, a run beyond a limit that is not longer passes. A gap, fewer than 3 samples or a log that may be cut makes a PASS Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const POSITION: &[Dim] = &[Dim::Angle, Dim::Length];
const SPEED: &[Dim] = &[Dim::AngVel, Dim::Speed];
const TORQUE: &[Dim] = &[Dim::Torque, Dim::Force];

#[derive(Default)]
struct One {
    signal: Option<String>,
    unit: Option<String>,
    min: Option<Q>,
    max: Option<Q>,
}

#[derive(Default)]
struct Joint {
    name: String,
    pos: One,
    speed: One,
    torque: One,
}

fn parse(a: &Args) -> Result<Vec<Joint>, String> {
    let mut joints: Vec<Joint> = vec![];
    for (k, v) in &a.opts {
        if k == "--time" || k == "--allow" {
            continue;
        }
        if k == "--joint" {
            if v.trim().is_empty() {
                return Err("--joint needs a name".into());
            }
            if joints.iter().any(|j| j.name == v.trim()) {
                return Err(format!("the joint \"{}\" is written twice", v.trim()));
            }
            joints.push(Joint { name: v.trim().to_string(), ..Joint::default() });
            continue;
        }
        let j = joints.last_mut().ok_or_else(|| format!("{k} comes after --joint NAME: write the joint first"))?;
        let (one, kinds): (&mut One, &[Dim]) = match k.as_str() {
            "--pos" | "--pos-unit" | "--pos-min" | "--pos-max" => (&mut j.pos, POSITION),
            "--speed" | "--speed-unit" | "--speed-max" => (&mut j.speed, SPEED),
            _ => (&mut j.torque, TORQUE),
        };
        let dup = |what: &str| format!("{k} is written twice for the joint {what}");
        let name = j.name.clone();
        let what = k.trim_start_matches("--");
        let (slot_sig, slot_unit) = (&mut one.signal, &mut one.unit);
        if what == "pos" || what == "speed" || what == "torque" {
            if slot_sig.replace(v.trim().to_string()).is_some() {
                return Err(dup(&name));
            }
        } else if what.ends_with("-unit") {
            if slot_unit.replace(v.trim().to_string()).is_some() {
                return Err(dup(&name));
            }
        } else {
            let q = field::qty(v, kinds, k)?;
            let slot = if what.ends_with("-min") { &mut one.min } else { &mut one.max };
            if slot.replace(q).is_some() {
                return Err(dup(&name));
            }
        }
    }
    if joints.is_empty() {
        return Err("give a joint: --joint NAME --pos SIGNAL --pos-max 2 rad (and the limits of its speed and torque)".into());
    }
    for j in &joints {
        let all = [("position", &j.pos, "--pos"), ("speed", &j.speed, "--speed"), ("torque", &j.torque, "--torque")];
        if all.iter().all(|(_, o, _)| o.signal.is_none()) {
            return Err(format!("the joint {} has no signal: --pos, --speed or --torque", j.name));
        }
        for (w, o, f) in all {
            if o.signal.is_none() && (o.unit.is_some() || o.min.is_some() || o.max.is_some()) {
                return Err(format!("the joint {}: a {w} unit or limit is given but no {f} signal", j.name));
            }
            if o.signal.is_some() && o.min.is_none() && o.max.is_none() {
                return Err(format!("the joint {}: {f} {} has no limit. Write {f}-max (and for a position also {f}-min), each with its unit", j.name, o.signal.as_deref().unwrap_or("")));
            }
            if w != "position" && o.min.is_some() {
                return Err(format!("the joint {}: {f}-min is not a limit: a {w} is judged by its size, use {f}-max", j.name));
            }
            if let (Some(a), Some(b)) = (&o.min, &o.max) {
                if a.dim != b.dim {
                    return Err(format!("the joint {}: {f}-min and {f}-max are of different kinds", j.name));
                }
                if a.si > b.si {
                    return Err(format!("the joint {}: {f}-min is above {f}-max", j.name));
                }
            }
            if w != "position" {
                if let Some(m) = &o.max {
                    if !(m.si > 0.) {
                        return Err(format!("the joint {}: {f}-max must be above 0", j.name));
                    }
                }
            }
        }
    }
    Ok(joints)
}

struct Run {
    count: usize,
    samples: usize,
    total: f64,
    longest: f64,
}

fn runs(t: &[f64], x: &[f64], beyond: impl Fn(f64) -> bool) -> Run {
    let step = field::median_step(t).unwrap_or(0.);
    let mut r = Run { count: 0, samples: 0, total: 0., longest: 0. };
    let mut i = 0;
    while i < x.len() {
        if !beyond(x[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < x.len() && beyond(x[i]) {
            i += 1;
        }
        let end = if i < t.len() { t[i] } else { t[i - 1] + step };
        let d = end - t[s];
        r.count += 1;
        r.samples += i - s;
        r.total += d;
        r.longest = r.longest.max(d);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn judge(joint: &str, what: &str, t: &[f64], x: &[f64], lim: &Q, is_max: bool, allow: f64, doubts: &[String], percent: bool) -> (Check, serde_json::Value) {
    let l = lim.si;
    let closest = if is_max { x.iter().copied().fold(f64::NEG_INFINITY, f64::max) } else { x.iter().copied().fold(f64::INFINITY, f64::min) };
    let margin = if is_max { l - closest } else { closest - l };
    let r = runs(t, x, |v| if is_max { field::over(v, l) } else { field::under(v, l) });
    let beaten = r.count > 0 && r.longest > allow + 1e-9 * allow;
    let bound = if is_max { "max" } else { "min" };
    let name = format!("{joint} {what} {bound}");
    let used = if percent && l != 0. { format!("; {} of the limit used", field::pct(closest.abs() / l.abs() * 100.)) } else { String::new() };
    let beyond = if r.count == 0 {
        "never beyond it".to_string()
    } else {
        format!("beyond it {} time(s), on {} sample(s), {} s in all, the longest run {} s{}", r.count, r.samples, num(r.total), num(r.longest), if beaten { String::new() } else { format!(" (not longer than the {} s allowed)", num(allow)) })
    };
    let text = format!("closest {} against the limit {}, margin {}{used}; {beyond}", lim.show(closest), lim.show(l), lim.show(margin));
    let c = field::make(&name, beaten, doubts, text, Some((lim.user(closest), lim.user(l), lim.user(margin), lim.unit.as_str())));
    let j = json!({"joint": joint, "quantity": what, "bound": bound, "closest": lim.user(closest), "limit": lim.user(l), "margin": lim.user(margin), "unit": lim.unit, "times_beyond": r.count, "samples_beyond": r.samples, "seconds_beyond": r.total, "longest_run_s": r.longest, "result": c.res.word()});
    (c, j)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--joint", "--pos", "--pos-unit", "--pos-min", "--pos-max", "--speed", "--speed-unit", "--speed-max", "--torque", "--torque-unit", "--torque-max", "--allow", "--time"], &["--json"])?;
    let file = a.file("joints needs a log file")?.to_string();
    let allow = a.q("--allow", &[Dim::Time])?.map_or(0., |q| q.si);
    if allow < 0. {
        return Err("--allow is a time of 0 or more".into());
    }
    let joints = parse(&a)?;
    let log = field::open(&file, a.one("--time")?)?;
    let mut checks = vec![];
    let mut found = vec![];
    for j in &joints {
        for (what, o, ours) in [("position", &j.pos, POSITION), ("speed", &j.speed, SPEED), ("torque", &j.torque, TORQUE)] {
            let Some(sig) = &o.signal else { continue };
            let (key, s) = field::find(&log, sig)?;
            field::sound(key, s)?;
            let u = field::signal_unit(&log, key, o.unit.as_deref())?;
            let Some(d) = u.dim.filter(|d| ours.contains(d)) else {
                return Err(format!("\"{key}\" is in {}, which is not a {what} unit ({})", u.text, ours.iter().map(|d| d.word()).collect::<Vec<_>>().join(" or ")));
            };
            let limits: Vec<(&Q, bool)> = [o.min.as_ref().map(|q| (q, false)), o.max.as_ref().map(|q| (q, true))].into_iter().flatten().collect();
            for (q, _) in &limits {
                if q.dim != Some(d) {
                    return Err(format!("the joint {}: the limit {} {} is not of the kind of \"{key}\" ({})", j.name, num(q.user(q.si)), q.unit, d.word()));
                }
            }
            let x: Vec<f64> = s.v.iter().map(|v| v * u.per).map(|v| if what == "position" { v } else { v.abs() }).collect();
            let mut doubts = vec![];
            if s.v.len() < 3 {
                doubts.push(format!("only {} sample(s)", s.v.len()));
            }
            if let Some(g) = field::first_gap(&s.t) {
                doubts.push(field::gap_words(g, key));
            }
            if let Some(w) = field::partial(&log, key, s, f64::NEG_INFINITY, f64::INFINITY) {
                doubts.push(w);
            }
            if let Some(w) = field::doubt(&log, &[key.as_str()]) {
                doubts.push(w);
            }
            for (q, is_max) in limits {
                let (c, js) = judge(&j.name, what, &s.t, &x, q, is_max, allow, &doubts, what != "position");
                checks.push(c);
                found.push(js);
            }
        }
    }
    let mut notes = vec![
        format!("log {file}; {} joint(s); each limit is held on its own", joints.len()),
        format!("time beyond a limit allowed for one run: {} s ({})", num(allow), if allow == 0. { "none was typed: one sample beyond fails" } else { "typed with --allow" }),
        "time beyond counts each interval from a sample beyond the limit to the next sample; what a joint did between two samples is not known. Speed and torque are judged by size.".to_string(),
        "A limit is typed by the person from the robot's data sheet or program: Pilot does not know the limits of the robot, and does not check that a signal is the joint it is named for.".to_string(),
    ];
    let extra = json!({"file": file, "allow_s": allow, "joints": found});
    notes.extend(field::joint_names(&log));
    Ok(calc::show("Joint limits", &notes, &checks, extra, a.has("--json")))
}
