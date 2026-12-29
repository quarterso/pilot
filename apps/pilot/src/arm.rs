//! `pilot arm LOG --joint elbow --command elbow_cmd --answer elbow_pos --worst-max 0.05 rad --rms-max 0.02 rad` (row 158): how
//! well each joint of a robot arm followed its command in a log, held against a spec that the person types.
//!
//! The error is the answer minus the command at the time of each answer sample (the command is read between its samples by a
//! straight line). A joint angle is not wrapped: 3.1 rad against -3.1 rad is 6.2 rad. Command and answer must be of one kind
//! (angles or lengths); their units come from the headings, the log or --unit, never guessed.
//!   worst error = the largest size of the error; RMS error = the root of the mean of its squares over the samples;
//!   settled error = the largest size of the error from --settled-from on (the part of the move that should be over).
//! Delay: the lag L from 0 to --delay-search (default 0.5 s, printed) at which the answer is nearest to the command of L earlier
//! (least RMS of the error with its mean taken off, so that a constant offset is not read as a delay; tried in steps of a twentieth of the usual sample step), told apart from the error: the report gives the error
//! as it is (what the spec is held against) and the error that is left on the same samples once the delay is taken out. A delay
//! is not told when the command did not move, when the best lag is at the end of the search, or with fewer than 10 samples.
//! A limit that held is Not checked with a gap of more than three usual steps in a signal, fewer than 3 samples, a command that
//! does not cover the answer, or a log that may be cut; a limit that was beaten stays FAIL.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q};
use crate::log::{FlightLog, Series};
use serde_json::json;

pub const HELP: &str = "pilot arm LOG --joint NAME --command SIGNAL --answer SIGNAL [--unit rad] [--joint NAME2 ...] [--worst-max 0.05 rad] [--rms-max 0.02 rad] [--settled-from 2 s --settled-max 0.001 rad] [--delay-max 40 ms] [--delay-search 0.5 s] [--from 1 s] [--to 20 s] [--time COLUMN] [--json]
  tracking error of the joints of an arm: answer minus command at each answer sample, worst and RMS, the settled part from a time you type, and the delay between command and answer worked out and told apart from the error (the limits are held against the error as it is; the report says what is left of it once the delay is taken out). Units from the headings, the log or --unit, never guessed. At least one limit.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Group {
    name: String,
    command: Option<String>,
    answer: Option<String>,
    unit: Option<String>,
}

fn groups(a: &Args) -> Result<Vec<Group>, String> {
    let mut g: Vec<Group> = vec![];
    for (k, v) in &a.opts {
        let slot = |g: &mut Vec<Group>| -> Result<usize, String> {
            if g.is_empty() {
                return Err(format!("{k} comes after --joint NAME: write the joint first"));
            }
            Ok(g.len() - 1)
        };
        match k.as_str() {
            "--joint" => {
                if v.trim().is_empty() {
                    return Err("--joint needs a name".into());
                }
                if g.iter().any(|x| x.name == v.trim()) {
                    return Err(format!("the joint \"{}\" is written twice", v.trim()));
                }
                g.push(Group { name: v.trim().to_string(), command: None, answer: None, unit: None });
            }
            "--command" | "--answer" | "--unit" => {
                let i = slot(&mut g)?;
                let s = match k.as_str() {
                    "--command" => &mut g[i].command,
                    "--answer" => &mut g[i].answer,
                    _ => &mut g[i].unit,
                };
                if s.replace(v.trim().to_string()).is_some() {
                    return Err(format!("{k} is written twice for the joint {}", g[i].name));
                }
            }
            _ => {}
        }
    }
    if g.is_empty() {
        return Err("give a joint: --joint NAME --command SIGNAL --answer SIGNAL".into());
    }
    for x in &g {
        if x.command.is_none() || x.answer.is_none() {
            return Err(format!("the joint {} needs both --command SIGNAL and --answer SIGNAL", x.name));
        }
    }
    Ok(g)
}

struct Limits {
    worst: Option<Q>,
    rms: Option<Q>,
    settled_from: Option<f64>,
    settled: Option<Q>,
    delay: Option<Q>,
    search: f64,
    from: f64,
    to: f64,
}

/// The RMS of the error with the command `lag` earlier, and the RMS of what is left of it once its mean is taken off.
fn rms_lag(c: &Series, at: &[(f64, f64)], lag: f64) -> Option<(f64, f64)> {
    let (mut sum, mut all) = (0., 0.);
    for (t, v) in at {
        let w = c.at(t - lag)?;
        sum += (v - w).powi(2);
        all += v - w;
    }
    let (n, mean) = (at.len() as f64, all / at.len() as f64);
    let mut rest = 0.;
    for (t, v) in at {
        rest += (v - c.at(t - lag)? - mean).powi(2);
    }
    Some(((sum / n).sqrt(), (rest / n).sqrt()))
}

struct Delay {
    lag: f64,
    raw_rms: f64,
    left_rms: f64,
    raw_worst: f64,
    left_worst: f64,
    samples: usize,
}

fn delay(c: &Series, a: &Series, lim: &Limits) -> Result<Delay, String> {
    let step = field::median_step(&a.t).ok_or("no step between samples")?;
    let first = lim.from.max(c.t[0] + lim.search);
    let at: Vec<(f64, f64)> = a.t.iter().zip(&a.v).filter(|(t, _)| **t >= first && **t <= lim.to).map(|(t, v)| (*t, *v)).collect();
    if at.len() < 10 {
        return Err(format!("only {} samples where the delay can be found ({} s are kept back for the search)", at.len(), num(lim.search)));
    }
    let (lo, hi) = c.v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
    if !(hi - lo > 1e-12) {
        return Err("the command did not move, so a delay cannot be told".into());
    }
    let grid = (step / 20.).max(lim.search / 2000.);
    let n = (lim.search / grid).floor() as usize;
    let mut best = (0usize, rms_lag(c, &at, 0.).ok_or("the command does not cover the answer")?);
    let raw = best.1.0;
    for k in 1..=n {
        let r = rms_lag(c, &at, k as f64 * grid).ok_or("the command does not cover the answer")?;
        if r.1 < best.1.1 * (1. - 1e-9) {
            best = (k, r);
        }
    }
    if best.0 + 2 >= n && best.0 > 0 {
        return Err(format!("the best lag, {} s, is at the end of the search ({} s): the delay is not found. Widen --delay-search", num(best.0 as f64 * grid), num(lim.search)));
    }
    let lag = best.0 as f64 * grid;
    let worst = |l: f64| at.iter().map(|(t, v)| (v - c.at(t - l).unwrap_or(f64::NAN)).abs()).fold(0., f64::max);
    Ok(Delay { lag, raw_rms: raw, left_rms: best.1.0, raw_worst: worst(0.), left_worst: worst(lag), samples: at.len() })
}

#[allow(clippy::too_many_arguments)]
fn one(log: &FlightLog, g: &Group, lim: &Limits, checks: &mut Vec<Check>, notes: &mut Vec<String>) -> Result<serde_json::Value, String> {
    let (ck, cs) = field::find(log, g.command.as_deref().unwrap_or(""))?;
    let (ak, as_) = field::find(log, g.answer.as_deref().unwrap_or(""))?;
    if ck == ak {
        return Err(format!("the joint {}: --command and --answer are the same signal, \"{ck}\": the answer is what the joint did, measured by a sensor", g.name));
    }
    field::sound(ck, cs)?;
    field::sound(ak, as_)?;
    let (cu, au) = (field::signal_unit(log, ck, g.unit.as_deref())?, field::signal_unit(log, ak, g.unit.as_deref())?);
    let kinds = [Dim::Angle, Dim::Length];
    let dim = match (cu.dim, au.dim) {
        (Some(x), Some(y)) if x == y && kinds.contains(&x) => x,
        _ => return Err(format!("the joint {}: \"{ck}\" is in {} and \"{ak}\" in {}: both must be angles (rad, deg) or both lengths (m, mm, in)", g.name, cu.text, au.text)),
    };
    let c = Series { t: cs.t.clone(), v: cs.v.iter().map(|v| v * cu.per).collect() };
    let a = Series { t: as_.t.clone(), v: as_.v.iter().map(|v| v * au.per).collect() };
    // The unit of the limits: the one typed with them, and it must be of this kind.
    for q in [&lim.worst, &lim.rms, &lim.settled].into_iter().flatten() {
        if q.dim != Some(dim) {
            return Err(format!("the joint {}: the limit {} {} is not of the kind of \"{ak}\" ({})", g.name, num(q.user(q.si)), q.unit, dim.word()));
        }
    }
    let name = &g.name;
    let mut doubts = vec![];
    let at: Vec<(f64, f64)> = a.t.iter().zip(&a.v).filter(|(t, _)| **t >= lim.from && **t <= lim.to).map(|(t, v)| (*t, *v)).collect();
    if at.len() < 3 {
        doubts.push(format!("only {} samples in the part judged", at.len()));
    }
    let mut err: Vec<(f64, f64)> = vec![];
    for (t, v) in &at {
        match c.at(*t) {
            Some(w) => err.push((*t, v - w)),
            None => {
                doubts.push(format!("the command covers {} s to {} s, but the answer is sampled at {} s", num(c.t[0]), num(c.t[c.t.len() - 1]), num(*t)));
                break;
            }
        }
    }
    let answered: Vec<f64> = at.iter().map(|p| p.0).collect();
    if let Some(w) = field::first_gap(&answered).map(|g| field::gap_words(g, ak)).or_else(|| field::lacks_span(&a.t, lim.from, lim.to, ak)) {
        doubts.push(w);
    }
    if let Some(w) = field::partial(log, ak, as_, lim.from, lim.to) {
        doubts.push(w);
    }
    if let Some(first) = at.first().map(|p| p.0) {
        let last = at[at.len() - 1].0;
        let part: Vec<f64> = c.t.iter().copied().filter(|t| *t >= first && *t <= last).collect();
        if let Some(g) = field::first_gap(&part) {
            doubts.push(field::gap_words(g, ck));
        }
    }
    if let Some(w) = field::doubt_in(log, &[ck.as_str(), ak.as_str()], lim.from - lim.search, lim.to) {
        doubts.push(w);
    }
    let n = err.len();
    let worst = err.iter().map(|e| e.1.abs()).fold(0., f64::max);
    let rms = if n > 0 { (err.iter().map(|e| e.1 * e.1).sum::<f64>() / n as f64).sqrt() } else { f64::NAN };
    let mut out = json!({"joint": name, "samples": n, "worst": worst, "rms": rms, "unit_si": if dim == Dim::Angle { "rad" } else { "m" }});
    let mut limit_check = |title: &str, v: f64, q: &Q, count: usize| {
        let beaten = count > 0 && field::over(v, q.si);
        let text = format!("{} against at most {}, margin {} ({count} samples)", q.show(v), q.show(q.si), q.show(q.si - v));
        checks.push(field::make(&format!("{name} {title}"), beaten, &doubts, text, Some((q.user(v), q.user(q.si), q.user(q.si - v), q.unit.as_str()))));
    };
    if let Some(q) = &lim.worst {
        limit_check("worst error", worst, q, n);
    }
    if let Some(q) = &lim.rms {
        limit_check("RMS error", rms, q, n);
    }
    if let (Some(q), Some(from)) = (&lim.settled, lim.settled_from) {
        let part: Vec<f64> = err.iter().filter(|e| e.0 >= from).map(|e| e.1.abs()).collect();
        if part.len() < 3 {
            checks.push(Check::new(&format!("{name} settled error"), Res::Not, format!("only {} samples from {} s on: the settled part is not judged", part.len(), num(from))));
        } else {
            let w = part.iter().copied().fold(0., f64::max);
            out["settled_worst"] = json!(w);
            limit_check("settled error", w, q, part.len());
        }
    }
    let d = delay(&c, &a, lim);
    match &d {
        Ok(d) => {
            notes.push(format!("{name}: the delay of the answer after the command is {} s. On the same {} samples the error is worst {} and RMS {} as it is, and worst {} and RMS {} once the delay is taken out", num(d.lag), d.samples, num(d.raw_worst), num(d.raw_rms), num(d.left_worst), num(d.left_rms)));
            out["delay_s"] = json!(d.lag);
            out["left_after_delay"] = json!({"worst": d.left_worst, "rms": d.left_rms, "samples": d.samples});
            out["as_it_is_same_samples"] = json!({"worst": d.raw_worst, "rms": d.raw_rms});
        }
        Err(e) => {
            notes.push(format!("{name}: the delay is not told: {e}"));
            out["delay_not_told"] = json!(e);
        }
    }
    if let Some(q) = &lim.delay {
        let mut dd = doubts.clone();
        let name = format!("{name} delay");
        match d {
            Ok(d) => {
                let beaten = field::over(d.lag, q.si);
                // The delay has its own count of samples, and it is not told where the command does not cover the answer.
                dd.retain(|x| !x.starts_with("only ") && !x.starts_with("the command covers"));
                checks.push(field::make(&name, beaten, &dd, format!("{} against at most {}, margin {}", q.show(d.lag), q.show(q.si), q.show(q.si - d.lag)), Some((q.user(d.lag), q.user(q.si), q.user(q.si - d.lag), q.unit.as_str()))));
            }
            Err(e) => checks.push(Check::new(&name, Res::Not, format!("the delay is not told: {e}"))),
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--joint", "--command", "--answer", "--unit", "--worst-max", "--rms-max", "--settled-from", "--settled-max", "--delay-max", "--delay-search", "--from", "--to", "--time"], &["--json"])?;
    let file = a.file("arm needs a log file")?.to_string();
    let gs = groups(&a)?;
    let kinds = [Dim::Angle, Dim::Length];
    let time = |k: &str| -> Result<Option<f64>, String> { Ok(a.q(k, &[Dim::Time])?.map(|q| q.si)) };
    let lim = Limits {
        worst: a.q("--worst-max", &kinds)?.map(|q| field::positive(q, "--worst-max")).transpose()?,
        rms: a.q("--rms-max", &kinds)?.map(|q| field::positive(q, "--rms-max")).transpose()?,
        settled_from: time("--settled-from")?,
        settled: a.q("--settled-max", &kinds)?.map(|q| field::positive(q, "--settled-max")).transpose()?,
        delay: a.q("--delay-max", &[Dim::Time])?.map(|q| field::positive(q, "--delay-max")).transpose()?,
        search: match time("--delay-search")? {
            Some(s) if s > 0. => s,
            Some(_) => return Err("--delay-search must be above 0".into()),
            None => 0.5,
        },
        from: time("--from")?.unwrap_or(f64::NEG_INFINITY),
        to: time("--to")?.unwrap_or(f64::INFINITY),
    };
    if lim.settled.is_some() != lim.settled_from.is_some() {
        return Err("--settled-from and --settled-max go together: the time the move should be over, and the error allowed after it".into());
    }
    if lim.worst.is_none() && lim.rms.is_none() && lim.settled.is_none() && lim.delay.is_none() {
        return Err("give a limit: --worst-max, --rms-max, --settled-from with --settled-max, or --delay-max, each with its unit".into());
    }
    if lim.from >= lim.to {
        return Err("--from must be before --to".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let mut checks = vec![];
    let mut notes = vec![
        format!("log {file}; {} joint(s)", gs.len()),
        "error = answer minus command at each answer sample (the command between its samples by a straight line); a joint angle is not wrapped".to_string(),
        format!("the delay is searched from 0 to {} s{}", num(lim.search), if a.one("--delay-search")?.is_some() { " (typed)" } else { " (default, --delay-search changes it)" }),
        format!("part judged: {}", if lim.from.is_finite() || lim.to.is_finite() { format!("{} s to {} s", if lim.from.is_finite() { num(lim.from) } else { "the start".into() }, if lim.to.is_finite() { num(lim.to) } else { "the end".into() }) } else { "the whole record".to_string() }),
    ];
    let mut found = vec![];
    for g in &gs {
        found.push(one(&log, g, &lim, &mut checks, &mut notes)?);
    }
    let extra = json!({"file": file, "joints": found});
    notes.extend(field::joint_names(&log));
    Ok(calc::show("Joint tracking error", &notes, &checks, extra, a.has("--json")))
}
