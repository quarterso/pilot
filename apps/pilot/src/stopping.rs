//! `pilot stop LOG --speed speed --stop-signal stop_cmd --stop-above 0.5 --standstill 0.01 m/s --at-speed 1.5 m/s
//! --max-distance 0.8 m --max-time 1.2 s` (row 162): the stopping distance and the stopping time in a log, from the stop
//! command until standstill, against a requirement the person types.
//!
//! THIS IS A CHECK OF ONE LOG AGAINST A REQUIREMENT, NOT A SAFETY CERTIFICATE. It says nothing of another load, floor, speed or
//! fault, and a safety standard may ask for more tests and a margin. The output says so every time.
//!
//! The speed is a signal of the log (the size of it is used, so backwards counts), with its unit from the heading, the log or
//! --speed-unit. The stop command is either the first sample of --stop-signal above the number --stop-above (the command is then
//! taken to have begun at the sample BEFORE it, so that the distance is not too short), or the time --stop-at. A stop command that
//! is already on at the first sample, or never comes, is Not checked.
//! Standstill is the first sample after the command from which the speed stays at or under --standstill for --hold (default
//! 0.2 s, printed), with a sample at the end of that time. The stopping time is the time from the command to that sample. The
//! stopping distance is the integral of the speed from the command to that sample, by the trapezoid rule, with the speed at the
//! command read between its two samples. The requirement holds from a speed: --at-speed says which, and a log that started
//! slower cannot PASS. A log that ends before standstill is Not checked, but a limit that is already beaten stays FAIL: the
//! robot had not stopped when the distance or the time was over. A gap of more than three usual steps between the command and
//! the end of the hold time, and a log that may be cut, make a PASS Not checked.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot stop LOG --speed SIGNAL [--speed-unit m/s] (--stop-signal SIGNAL --stop-above 0.5 | --stop-at 12.4 s) --standstill 0.01 m/s --at-speed 1.5 m/s [--hold 0.2 s] [--max-distance 0.8 m] [--max-time 1.2 s] [--time COLUMN] [--json]
  stopping distance and time from the stop command until standstill, held against the requirement you type. THIS IS A CHECK OF ONE LOG, NOT A SAFETY CERTIFICATE. The requirement holds from a speed (--at-speed): a log that started slower cannot PASS. A log that ends before standstill, a stop command that never comes or is on at the start, a gap or a cut log is Not checked. At least one of --max-distance and --max-time.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--speed", "--speed-unit", "--stop-signal", "--stop-above", "--stop-at", "--standstill", "--hold", "--at-speed", "--max-distance", "--max-time", "--time"], &["--json"])?;
    let file = a.file("stop needs a log file")?.to_string();
    let speed_name = a.one("--speed")?.ok_or("say the speed signal: --speed SIGNAL")?;
    let sp = [Dim::Speed];
    let tm = [Dim::Time];
    let standstill = field::positive(a.q("--standstill", &sp)?.ok_or("give the speed that counts as standing still: --standstill 0.01 m/s")?, "--standstill")?;
    let at_speed = field::positive(a.q("--at-speed", &sp)?.ok_or("give the speed the requirement holds from: --at-speed 1.5 m/s")?, "--at-speed")?;
    if standstill.si >= at_speed.si {
        return Err("--standstill must be below --at-speed".into());
    }
    let hold = match a.q("--hold", &tm)? {
        Some(q) => field::positive(q, "--hold")?,
        None => field::qty("0.2 s", &tm, "--hold")?,
    };
    let max_d = a.q("--max-distance", &[Dim::Length])?.map(|q| field::positive(q, "--max-distance")).transpose()?;
    let max_t = a.q("--max-time", &tm)?.map(|q| field::positive(q, "--max-time")).transpose()?;
    if max_d.is_none() && max_t.is_none() {
        return Err("give a requirement: --max-distance 0.8 m and/or --max-time 1.2 s".into());
    }
    let (sig, above, at) = (a.one("--stop-signal")?, a.one("--stop-above")?, a.q("--stop-at", &tm)?);
    if sig.is_some() == at.is_some() {
        return Err("say when the stop command came, in one way: --stop-signal SIGNAL with --stop-above NUMBER, or --stop-at TIME".into());
    }
    if sig.is_some() != above.is_some() {
        return Err("--stop-signal and --stop-above go together: the signal, and the number above which the stop command is on".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let (sk, ss) = field::find(&log, speed_name)?;
    field::sound(sk, ss)?;
    let su = field::signal_unit(&log, sk, a.one("--speed-unit")?)?;
    if su.dim != Some(Dim::Speed) {
        return Err(format!("\"{sk}\" is in {}, which is not a speed unit (m/s, mm/s, cm/s, km/h, in/s, ft/s)", su.text));
    }
    let t = &ss.t;
    let v: Vec<f64> = ss.v.iter().map(|x| (x * su.per).abs()).collect();
    let n = t.len();
    if n < 3 {
        return Err(format!("{file}: only {n} sample(s) of the speed"));
    }
    let mut keys = vec![sk.as_str()];
    // When the command came.
    let mut notes = vec![];
    let mut lack: Option<String> = None;
    let mut t_cmd = 0.;
    let mut cmd_text = String::new();
    match (sig, at) {
        (Some(name), None) => {
            let level = calc::number(above.unwrap_or("")).ok_or_else(|| format!("--stop-above {} is not a number", above.unwrap_or("")))?;
            let (ck, cs) = field::find(&log, name)?;
            field::sound(ck, cs)?;
            keys.push(ck.as_str());
            match cs.v.iter().position(|x| *x > level) {
                None => lack = Some(format!("the stop command \"{ck}\" never rises above {} in the log", num(level))),
                Some(0) => lack = Some(format!("the stop command \"{ck}\" is already above {} at the first sample: when it began is not known", num(level))),
                Some(i) => {
                    t_cmd = cs.t[i - 1];
                    cmd_text = format!("\"{ck}\" rises above {} between {} s and {} s; {} s is taken as the time of the command", num(level), num(cs.t[i - 1]), num(cs.t[i]), num(t_cmd));
                }
            }
        }
        (None, Some(q)) => {
            t_cmd = q.si;
            cmd_text = format!("the stop command at {} s, as typed", num(q.si));
            if t_cmd < t[0] || t_cmd > t[n - 1] {
                return Err(format!("--stop-at {} s is outside the log, which runs from {} s to {} s", num(t_cmd), num(t[0]), num(t[n - 1])));
            }
        }
        _ => {}
    }
    let mut checks = vec![];
    let mut extra = json!({"file": file, "certificate": false, "hold_s": hold.si});
    notes.push("THIS IS A CHECK OF ONE LOG AGAINST A REQUIREMENT, NOT A SAFETY CERTIFICATE. It does not show that the robot stops like this with another load, floor, speed or fault; a safety standard may ask for more tests and a margin.".to_string());
    notes.push(format!("log {file}; speed signal \"{sk}\" in {}; {n} samples", su.text));
    if !cmd_text.is_empty() {
        notes.push(cmd_text);
    }
    notes.push(format!("standstill: the speed stays at or under {} for {}{}; the requirement holds from {}", standstill.show(standstill.si), hold.show(hold.si), if a.one("--hold")?.is_some() { " (typed)" } else { " (default 0.2 s)" }, at_speed.show(at_speed.si)));
    notes.push("the distance is the integral of the logged speed (trapezoid rule), not a measured position; the stopping time ends at the first sample of the standstill".to_string());
    let finish = |checks: &mut Vec<Check>, why: &str| {
        for (name, lim) in [("Stopping distance", max_d.is_some()), ("Stopping time", max_t.is_some())] {
            if lim {
                checks.push(Check::new(name, Res::Not, why.to_string()));
            }
        }
    };
    if let Some(w) = lack {
        finish(&mut checks, &w);
        extra["not_checked_because"] = json!(w);
        return Ok(calc::show("Stopping distance and time", &notes, &checks, extra, a.has("--json")));
    }
    let v_cmd = match ss.at(t_cmd) {
        Some(_) => {
            // The speed read between two samples is a size: interpolate the sizes, not the signed values.
            let i = t.partition_point(|x| *x < t_cmd);
            if i < n && t[i] == t_cmd { v[i] } else { v[i - 1] + (v[i] - v[i - 1]) * (t_cmd - t[i - 1]) / (t[i] - t[i - 1]) }
        }
        None => {
            let w = format!("the stop command at {} s is outside the speed signal, which runs from {} s to {} s", num(t_cmd), num(t[0]), num(t[n - 1]));
            finish(&mut checks, &w);
            return Ok(calc::show("Stopping distance and time", &notes, &checks, extra, a.has("--json")));
        }
    };
    notes.push(format!("the speed at the command is {}", su_show(v_cmd, &at_speed)));
    extra["speed_at_command"] = json!(v_cmd);
    // The samples after the command, and the first standstill.
    let first = t.partition_point(|x| *x <= t_cmd);
    let thr = standstill.si;
    let mut stand: Option<usize> = None;
    let mut j = first;
    'search: while j < n {
        if field::over(v[j], thr) {
            j += 1;
            continue;
        }
        let mut k = j;
        loop {
            if field::over(v[k], thr) {
                j = k;
                continue 'search;
            }
            if t[k] >= t[j] + hold.si - 1e-12 {
                stand = Some(j);
                break 'search;
            }
            k += 1;
            if k == n {
                break 'search;
            }
        }
    }
    let mut doubts = vec![];
    if field::under(v_cmd, at_speed.si) {
        doubts.push(format!("the robot began the stop at {}, slower than the {} the requirement holds from", su_show(v_cmd, &at_speed), at_speed.show(at_speed.si)));
    }
    if !field::over(v_cmd, thr) {
        doubts.push("the robot was already standing still when the stop command came".to_string());
    }
    if let Some(w) = field::doubt(&log, &keys) {
        doubts.push(w);
    }
    let end = stand.unwrap_or(n - 1);
    let mut pts: Vec<(f64, f64)> = vec![(t_cmd, v_cmd)];
    pts.extend((first..=end).map(|i| (t[i], v[i])));
    // A hole is looked for from the command to the end of the hold time. The usual step is the one of the whole signal: a slice
    // with few samples would take the hole itself as usual. A slice logged faster than the rest keeps its own smaller step.
    let held = stand.map_or(n - 1, |s| (s..n).find(|k| t[*k] >= t[s] + hold.si - 1e-12).unwrap_or(n - 1));
    let around = &t[first.saturating_sub(1)..=held];
    let usual = [field::median_step(t), field::median_step(around)].into_iter().flatten().fold(f64::INFINITY, f64::min);
    if let Some(w) = around.windows(2).find(|w| w[1] - w[0] > 3. * usual) {
        doubts.push(field::gap_words((w[0], w[1] - w[0]), sk));
    }
    let dist: f64 = pts.windows(2).map(|w| (w[1].0 - w[0].0) * (w[0].1 + w[1].1) / 2.).sum();
    let time = pts[pts.len() - 1].0 - t_cmd;
    extra["distance_m"] = json!(dist);
    extra["time_s"] = json!(time);
    extra["reached_standstill"] = json!(stand.is_some());
    let stopped = stand.is_some();
    if !stopped {
        notes.push(format!("the log ends at {} s before the robot has been at standstill for {}: {} of stopping distance and {} s of time so far", num(t[n - 1]), hold.show(hold.si), calc::num(dist) + " m", num(time)));
    } else {
        notes.push(format!("standstill from {} s: the stopping distance is {} m and the stopping time {} s", num(t[end]), num(dist), num(time)));
    }
    let incomplete = if stopped { None } else { Some("the log ends before standstill: the stopping distance and time are not known".to_string()) };
    if let Some(q) = &max_d {
        let beaten = field::over(dist, q.si);
        let mut d = doubts.clone();
        d.extend(incomplete.clone());
        let word = if stopped { "" } else { " so far (not stopped yet)" };
        let text = format!("{}{word} against at most {}, margin {}", q.show(dist), q.show(q.si), q.show(q.si - dist));
        checks.push(field::make("Stopping distance", beaten, &d, text, Some((q.user(dist), q.user(q.si), q.user(q.si - dist), q.unit.as_str()))));
    }
    if let Some(q) = &max_t {
        let beaten = field::over(time, q.si);
        let mut d = doubts.clone();
        d.extend(incomplete.clone());
        let word = if stopped { "" } else { " so far (not stopped yet)" };
        let text = format!("{}{word} against at most {}, margin {}", q.show(time), q.show(q.si), q.show(q.si - time));
        checks.push(field::make("Stopping time", beaten, &d, text, Some((q.user(time), q.user(q.si), q.user(q.si - time), q.unit.as_str()))));
    }
    Ok(calc::show("Stopping distance and time", &notes, &checks, extra, a.has("--json")))
}

/// A speed in the unit the requirement was typed in.
fn su_show(v: f64, like: &crate::field::Q) -> String {
    like.show(v)
}
