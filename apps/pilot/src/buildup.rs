//! `pilot buildup STEPS.txt` (row 39): an envelope build-up, step by step. Is it clear to go on to the next step?
//!
//! ```text
//! # steps.txt (made up). The steps in the order in which they are flown.
//! Quantity: vibration | limit <= 30 m/s2
//! Step: 1 | at 20 m/s | measured 8 m/s2
//! Step: 2 | at 30 m/s | measured 12 m/s2
//! Step: 3 | at 40 m/s
//! End: 3
//! ```
//! `Quantity:` gives its name and the limit that holds for every step ("limit <= X" is a maximum, "limit >= X" a minimum). A step may
//! carry its own limit (`| limit <= 25 m/s2`), which is the one for that step. `at` is where the step is (a speed, an altitude, a load:
//! any unit, the same kind in every step, rising all the way or falling all the way). `measured` is the value of the step that was
//! flown, typed by you, in the unit of the limit (a step with no `measured` is not flown). The last line, `End: N`, says how many
//! steps there are: a file that was cut has no End line, or fewer steps, and is refused.
//! Margin of a step: limit less measured (measured less limit for a minimum); exactly at the limit holds, a hair past it does not.
//! Clear to proceed to the next step (the first one not flown) only when every step before it was flown, in order, and holds.
//! Trend: the margin of the last two flown steps is carried on, straight, to the place of the next step. THIS IS AN ESTIMATE ONLY, not
//! a measurement: it never makes a step clear, it only STOPS one: when the estimate at the next step is below 0, Pilot says it is not
//! clear. With only one step flown there is no trend and it says so. A step flown that does not hold, or a step flown while one before
//! it was not, is a FAIL, and it is never clear to go on.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Q};
use serde_json::json;

pub const HELP: &str = "pilot buildup STEPS.txt [--json]
  STEPS.txt: `Quantity: NAME | limit <= 30 m/s2`, then `Step: 1 | at 20 m/s | measured 8 m/s2` (no `measured`: not flown yet; a step may carry its own `limit <= X u`), and the last line `End: N` (the number of steps; a file that lacks it may be cut and is refused). Says whether each step flown holds, with its margin and trend, and whether it is clear to go to the next step: only when all before were flown, in order, and hold. The estimate to the next step is an estimate only: a trend that would pass the limit at the next step stops it, and no trend ever makes a step clear.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Step {
    name: String,
    at: Q,
    limit: Q,
    max: bool,
    measured: Option<Q>,
    line: usize,
}

fn limit(s: &str, at: &str) -> Result<(bool, Q), String> {
    let (max, rest) = if let Some(r) = s.strip_prefix("<=") {
        (true, r)
    } else if let Some(r) = s.strip_prefix(">=") {
        (false, r)
    } else {
        return Err(format!("{at}: a limit is written as `limit <= 30 m/s2` (a maximum) or `limit >= 3 m/s2` (a minimum)"));
    };
    let q = field::qty_any(rest, "the limit").map_err(|e| format!("{at}: {e}"))?;
    Ok((max, q))
}

fn read(text: &str) -> Result<(String, Vec<Step>), String> {
    let mut quantity: Option<(String, Option<(bool, Q)>)> = None;
    let mut steps: Vec<Step> = vec![];
    let mut end: Option<(usize, usize)> = None;
    for (i, raw) in text.lines().enumerate() {
        let at = format!("line {}", i + 1);
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("{at}: something follows the End line"));
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(format!("{at}: cannot read \"{line}\". A line is Quantity:, Step: or End:")) };
        let f: Vec<&str> = rest.split('|').map(str::trim).collect();
        match key.trim().to_lowercase().as_str() {
            "quantity" => {
                if quantity.is_some() {
                    return Err(format!("{at}: the quantity is written twice"));
                }
                if f[0].is_empty() {
                    return Err(format!("{at}: the quantity needs a name"));
                }
                let lim = match f.get(1) {
                    None => None,
                    Some(l) => Some(limit(l.strip_prefix("limit").map(str::trim).ok_or_else(|| format!("{at}: after the name comes `limit <= X unit`"))?, &at)?),
                };
                if f.len() > 2 {
                    return Err(format!("{at}: too many fields"));
                }
                quantity = Some((f[0].to_string(), lim));
            }
            "step" => {
                let Some((_, default)) = &quantity else { return Err(format!("{at}: the Quantity line must come before the first step")) };
                if f[0].is_empty() {
                    return Err(format!("{at}: a step needs a name"));
                }
                if steps.iter().any(|s| s.name.eq_ignore_ascii_case(f[0])) {
                    return Err(format!("{at}: the step \"{}\" is written twice", f[0]));
                }
                let (mut place, mut own, mut meas) = (None, None, None);
                for p in &f[1..] {
                    if let Some(v) = p.strip_prefix("at ") {
                        if place.replace(field::qty_any(v, "the place of the step").map_err(|e| format!("{at}: {e}"))?).is_some() {
                            return Err(format!("{at}: `at` is written twice"));
                        }
                    } else if let Some(v) = p.strip_prefix("limit") {
                        if own.replace(limit(v.trim(), &at)?).is_some() {
                            return Err(format!("{at}: `limit` is written twice"));
                        }
                    } else if let Some(v) = p.strip_prefix("measured ") {
                        if meas.replace(field::qty_any(v, "the measured value").map_err(|e| format!("{at}: {e}"))?).is_some() {
                            return Err(format!("{at}: `measured` is written twice"));
                        }
                    } else {
                        return Err(format!("{at}: \"{p}\" is not known. A step has `at`, `limit` and `measured`"));
                    }
                }
                let place = place.ok_or_else(|| format!("{at}: the step needs `at 20 m/s`: where it is"))?;
                let (max, lim) = own.or_else(|| default.clone()).ok_or_else(|| format!("{at}: the step has no limit: write `limit <= X unit` on the Quantity line or on the step"))?;
                if let Some(m) = &meas {
                    if !field::same_kind(&m.as_u(), &lim.as_u()) {
                        return Err(format!("{at}: measured is in {} and the limit in {}: write the same kind of unit", m.unit, lim.unit));
                    }
                }
                if let Some(p) = steps.last() {
                    if !field::same_kind(&p.at.as_u(), &place.as_u()) {
                        return Err(format!("{at}: `at` is in {} and the step before is in {}: the places must be of one kind", place.unit, p.at.unit));
                    }
                    if !field::same_kind(&p.limit.as_u(), &lim.as_u()) {
                        return Err(format!("{at}: the limit is in {} and the step before has {}: one kind of unit for the whole build-up", lim.unit, p.limit.unit));
                    }
                }
                steps.push(Step { name: f[0].to_string(), at: place, limit: lim, max, measured: meas, line: i + 1 });
            }
            "end" => {
                let n = f[0].parse::<usize>().map_err(|_| format!("{at}: End says how many steps there are, such as End: 3"))?;
                end = Some((n, i + 1));
            }
            o => return Err(format!("{at}: \"{o}\" is not known. A line is Quantity:, Step: or End:")),
        }
    }
    let Some((name, _)) = quantity else { return Err("it has no Quantity line".into()) };
    let Some((n, _)) = end else { return Err("it has no End line, so it may be cut. Write the number of steps as the last line, such as End: 3".into()) };
    if n != steps.len() {
        return Err(format!("the End line says {n} steps, and the file has {}: it was cut, or a step was lost", steps.len()));
    }
    if steps.len() < 2 {
        return Err("a build-up needs at least 2 steps".into());
    }
    let rising = steps[1].at.si > steps[0].at.si;
    for w in steps.windows(2) {
        if (w[1].at.si > w[0].at.si) != rising || w[1].at.si == w[0].at.si {
            return Err(format!("line {}: the places must rise all the way, or fall all the way, and no two may be the same (step {} against step {})", w[1].line, w[1].name, w[0].name));
        }
    }
    Ok((name, steps))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("buildup needs a steps file")?.to_string();
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let (quantity, steps) = read(&text).map_err(|e| format!("{file}: {e}"))?;
    let flown: Vec<bool> = steps.iter().map(|s| s.measured.is_some()).collect();
    let first_open = flown.iter().position(|f| !*f);
    // The margin of a flown step, in the unit of its limit.
    let margin = |s: &Step| -> f64 {
        let m = s.measured.as_ref().map_or(0., |m| m.si);
        if s.max { s.limit.si - m } else { m - s.limit.si }
    };
    let unit = steps[0].limit.unit.clone();
    let per = steps[0].limit.per;
    let shown = |v: f64| format!("{} {}", num(v / per), unit);
    let mut checks = vec![];
    let mut rows = vec![];
    let mut notes = vec![format!("{file}: {} steps of \"{quantity}\" from {} to {}; {} flown", steps.len(), steps[0].at.show(steps[0].at.si), steps[steps.len() - 1].at.show(steps[steps.len() - 1].at.si), flown.iter().filter(|f| **f).count())];
    let mut stop = vec![];
    let mut last_two: Vec<usize> = vec![];
    for (k, s) in steps.iter().enumerate() {
        let Some(m) = &s.measured else {
            rows.push(json!({"step": s.name, "at": s.at.si / s.at.per, "flown": false}));
            continue;
        };
        let mg = margin(s);
        let beaten = if s.max { field::over(m.si, s.limit.si) } else { field::under(m.si, s.limit.si) };
        let trend = match last_two.last() {
            Some(p) => format!(", {} {} than the step before ({})", num((margin(&steps[*p]) - mg).abs() / per), if mg < margin(&steps[*p]) { "less margin" } else { "more margin" }, steps[*p].name),
            None => String::new(),
        };
        if first_open.is_some_and(|o| k > o) {
            stop.push(format!("step {} was flown while step {} was not", s.name, steps[first_open.unwrap_or(0)].name));
        }
        let text = format!("measured {}, {} {}, margin {}{trend}", shown(m.si), if s.max { "at most" } else { "at least" }, shown(s.limit.si), shown(mg));
        checks.push(field::make(&format!("Step {}", s.name), beaten, &[], text, Some((m.si / per, s.limit.si / per, mg / per, unit.as_str()))));
        if beaten {
            stop.push(format!("step {} does not hold", s.name));
        }
        last_two.push(k);
        rows.push(json!({"step": s.name, "at": s.at.si / s.at.per, "flown": true, "measured": m.si / per, "limit": s.limit.si / per, "margin": mg / per, "holds": !beaten}));
    }
    let mut estimate = None;
    let name = match first_open {
        Some(k) => format!("Clear to proceed to step {}", steps[k].name),
        None => "Build-up complete".to_string(),
    };
    let clear = match first_open {
        None => {
            if stop.is_empty() {
                Check::new(&name, Res::Pass, format!("all {} steps were flown, in order, and hold", steps.len()))
            } else {
                Check::new(&name, Res::Fail, format!("not clear: {}", stop.join("; ")))
            }
        }
        Some(k) => {
            let n = &steps[k];
            let flown_before: Vec<usize> = (0..k).collect();
            let mut text = format!("every step before {} was flown", n.name);
            if flown_before.len() >= 2 {
                let (p, q) = (&steps[k - 2], &steps[k - 1]);
                let (mp, mq) = (p.measured.as_ref().map_or(0., |m| m.si), q.measured.as_ref().map_or(0., |m| m.si));
                let est_m = mq + (mq - mp) / (q.at.si - p.at.si) * (n.at.si - q.at.si);
                // Against the limit of the next step, which can be another one.
                let est_here = if n.max { n.limit.si - est_m } else { est_m - n.limit.si };
                estimate = Some(est_here);
                text = format!("{text} and holds. ESTIMATE ONLY, from the measured values of steps {} and {} carried straight on: a margin of about {} at step {}", p.name, q.name, shown(est_here), n.name);
                if est_here < 0. {
                    stop.push(format!("the trend of steps {} and {} would pass the limit at step {} (an estimate of {}): stop and look at it before going on", p.name, q.name, n.name, shown(est_here)));
                }
            } else if k == 1 {
                text = format!("step {} was flown and holds; with one step there is no trend, so no estimate of step {} is made", steps[0].name, n.name);
            } else {
                text = format!("no step was flown yet: {} is the first. Only the steps before it are looked at here, and none is before it", n.name);
            }
            if stop.is_empty() {
                let c = Check::new(&name, Res::Pass, text);
                match estimate {
                    Some(e) => c.numbers(e / per, 0., e / per, unit.as_str()),
                    None => c,
                }
            } else {
                Check::new(&name, Res::Fail, format!("not clear: {}", stop.join("; ")))
            }
        }
    };
    checks.push(clear);
    notes.push("a trend is an estimate and never makes a step clear; it can only stop one".to_string());
    let extra = json!({"file": file, "quantity": quantity, "steps": rows, "next": first_open.map(|k| steps[k].name.clone()), "estimate_at_next": estimate.map(|e| e / per)});
    Ok(calc::show("Envelope build-up", &notes, &checks, extra, a.has("--json")))
}
