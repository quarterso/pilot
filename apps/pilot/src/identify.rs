//! `pilot identify LOG` (row 94): a first or second order model with a dead time, from a logged input and what came out.
//! The model is simulated from the input alone and compared with the output, so a good fit means that it predicts.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use crate::log::Series;
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot identify LOG --input NAME --output NAME --fit-min 80 % [--order 1|2] [--delay-max 0.5 s] [--from 2 s] [--to 20 s] [--time COLUMN] [--json]
usage: pilot identify LOG --states \"p, r, beta, phi\" --inputs \"aileron, rudder\" --fit-min 80 % [--check-from 30 s] [--delay 0.05 s] [--from 2 s] [--to 60 s] [--time COLUMN] [--json]
  order 1: output = K / (tau s + 1) of the input after the dead time, plus an offset. Order 2: K wn^2 / (s^2 + 2 zeta wn s + wn^2). The span must begin with the system at rest, and the input must change in it (a step, a doublet, a sweep). The input is held from each of its samples to the next. The output needs even samples without a gap, 20 to 20000 of them. The dead time is searched from 0 to --delay-max (0.5 s) in steps of one sample, or more when that is over 50 steps. Fit = 100 (1 - size of what is not explained / size of the changes of the output); --fit-min says what is good enough. A value at the edge of the search is Not checked.
  The second form finds the model of an aircraft, x' = A x + B u, with 1 to 6 states and 1 to 4 inputs, and its motions (such as short period, Dutch roll, roll). Fly a doublet or a sweep on one input after the other, near one speed and height, with no autopilot in between: signals that move together cannot be told apart, and then it is Not checked. The model flies from the inputs alone, and each state is held to --fit-min. With --check-from it is made from the data before that time and has to predict what comes after. --delay is a dead time of all inputs that you know. The numbers are in the units of the log: take angles and rates in one unit.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// The answer of the model without gain and offset, one value for each step.
fn first(u: &[f64], dt: f64, tau: f64) -> Vec<f64> {
    let keep = (-dt / tau).exp();
    let mut x = u.first().copied().unwrap_or(0.);
    u.iter().map(|&u| { let now = x; x = keep * x + (1. - keep) * u; now }).collect()
}

/// The same for the second order, exact for an input that is held over each step.
fn second(u: &[f64], dt: f64, wn: f64, zeta: f64) -> Vec<f64> {
    let s = zeta * wn;
    let e = (-s * dt).exp();
    // e1 = a e + b v, v1 = c e + d v, with e the distance from the input and v its rate.
    let (a, b, c, d) = if (zeta - 1.).abs() < 1e-6 {
        (1. + s * dt, dt, -wn * wn * dt, 1. - s * dt)
    } else {
        let w = wn * (1. - zeta * zeta).abs().sqrt();
        let (co, si) = if zeta < 1. { ((w * dt).cos(), (w * dt).sin()) } else { ((w * dt).cosh(), (w * dt).sinh()) };
        (co + s / w * si, si / w, -wn * wn / w * si, co - s / w * si)
    };
    let (mut x, mut v) = (u.first().copied().unwrap_or(0.), 0.);
    u.iter()
        .map(|&u| {
            let now = x;
            let off = x - u;
            (x, v) = (u + e * (a * off + b * v), e * (c * off + d * v));
            now
        })
        .collect()
}

/// Gain, offset and the sum of squares that are left, by least squares of y against x.
fn scale(x: &[f64], y: &[f64]) -> (f64, f64, f64) {
    let n = x.len().max(1) as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let xx: f64 = x.iter().map(|v| (v - mx) * (v - mx)).sum();
    let xy: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let k = if xx > 1e-12 { xy / xx } else { 0. };
    let c = my - k * mx;
    let left = x.iter().zip(y).map(|(a, b)| (b - k * a - c).powi(2)).sum();
    (k, c, left)
}

/// The input at each time of the output, `late` seconds earlier. Before its first sample it is at its first value.
fn held(s: &Series, times: &[f64], late: f64) -> Vec<f64> {
    times
        .iter()
        .map(|t| {
            let i = s.t.partition_point(|x| *x <= t - late + 1e-9);
            s.v[i.saturating_sub(1)]
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Fit {
    left: f64,
    gain: f64,
    offset: f64,
    delay: f64,
    /// Time constant, or natural frequency.
    one: f64,
    zeta: f64,
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--input", "--output", "--order", "--delay-max", "--fit-min", "--from", "--to", "--time", "--states", "--inputs", "--check-from", "--delay"], &["--json"])?;
    if !a.all("--states").is_empty() || !a.all("--inputs").is_empty() {
        if !a.all("--delay-max").is_empty() {
            return Err("--delay-max is for one input and one output. With --states write --delay".into());
        }
        return crate::statefit::run(&a);
    }
    if !a.all("--check-from").is_empty() || !a.all("--delay").is_empty() {
        return Err("--check-from and --delay belong to --states and --inputs".into());
    }
    let file = a.file("identify needs a log")?.to_string();
    let second_order = match a.one("--order")? {
        None | Some("1") => false,
        Some("2") => true,
        Some(o) => return Err(format!("--order is 1 or 2, not {o}")),
    };
    let fit_min = a.q("--fit-min", &[Dim::Ratio])?.ok_or("--fit-min is needed: the fit that is good enough, such as --fit-min 80 %")?.si * 100.;
    if !(fit_min > 0. && fit_min <= 100.) {
        return Err("--fit-min is above 0 % and at most 100 %: a model that is no better than the mean has a fit of 0 %".into());
    }
    let delay_max = a.q("--delay-max", &[Dim::Time])?.map_or(0.5, |q| q.si);
    if !(delay_max >= 0.) {
        return Err("--delay-max cannot be below 0".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let (ik, input) = field::find(&log, a.one("--input")?.ok_or("--input NAME is needed")?)?;
    let (ok, output) = field::find(&log, a.one("--output")?.ok_or("--output NAME is needed")?)?;
    if ik == ok {
        return Err("--input and --output are the same signal".into());
    }
    field::sound(ik, input)?;
    field::sound(ok, output)?;
    let from = a.q("--from", &[Dim::Time])?.map(|q| q.si);
    let to = a.q("--to", &[Dim::Time])?.map(|q| q.si);
    let in_step = field::median_step(&input.t).unwrap_or(0.);
    let (i0, i1) = (input.t[0], input.t[input.t.len() - 1] + 1.5 * in_step);
    let (o0, o1) = (output.t[0], output.t[output.t.len() - 1]);
    let start = from.unwrap_or(o0).max(i0).max(o0);
    let end = to.unwrap_or(o1).min(i1).min(o1);
    let mut doubts = usable::doubts_on(&log, &[ik, ok]);
    doubts.extend([ik, ok].into_iter().filter_map(|k| usable::doubled_in(&log, k, from.unwrap_or(f64::NEG_INFINITY) - delay_max, to.unwrap_or(f64::INFINITY))));
    doubts.extend(field::partial(&log, ok, output, from.unwrap_or(f64::NEG_INFINITY), to.unwrap_or(f64::INFINITY)));
    if from.is_some_and(|f| start > f + 1.5 * field::median_step(&output.t).unwrap_or(0.)) {
        doubts.push(format!("the data begins after --from, at {} s", num(start)));
    }
    if to.is_some_and(|f| end < f - 1.5 * field::median_step(&output.t).unwrap_or(0.)) {
        doubts.push(format!("the data ends before --to, at {} s", num(end)));
    }
    // Without --from and --to the whole output is asked for: an input that covers less of it is said.
    if to.is_none() && i1 < o1 {
        doubts.push(format!("the input ends before the output, at {} s (--to sets the span)", num(input.t[input.t.len() - 1])));
    }
    if from.is_none() && i0 > o0 + 1.5 * field::median_step(&output.t).unwrap_or(0.) {
        doubts.push(format!("the input begins after the output, at {} s (--from sets the span)", num(i0)));
    }
    let (times, y): (Vec<f64>, Vec<f64>) = output.t.iter().copied().zip(output.v.iter().copied()).filter(|p| p.0 >= start - 1e-9 && p.0 <= end + 1e-9).unzip();
    let none = |why: &str| -> Result<i32, String> {
        let checks = [calc::Check::new("Model", calc::Res::Not, why)];
        Ok(calc::show("Model from the log", &[], &checks, json!({"model": null}), a.has("--json")))
    };
    let n = times.len();
    if !(20..=20_000).contains(&n) {
        return none(&format!("the span has {n} samples of the output, and 20 to 20000 are needed (--from, --to)"));
    }
    let dt = (times[n - 1] - times[0]) / (n - 1) as f64;
    if times.windows(2).any(|w| w[1] - w[0] > 1.5 * dt || w[1] - w[0] < 0.5 * dt) {
        return none("the output has a gap or uneven samples in the span (--from, --to)");
    }
    let in_span: Vec<f64> = input.t.iter().copied().filter(|t| *t >= start - delay_max && *t <= end).collect();
    if let Some(g) = field::first_gap(&in_span).or_else(|| field::gap_over(&input.t, start - delay_max, end)) {
        doubts.push(field::gap_words(g, ik));
    }
    // A hole over an edge of the span leaves the samples inside even.
    if let Some(g) = field::gap_over(&output.t, start, end) {
        doubts.push(field::gap_words(g, ok));
    }
    let flat = |v: &[f64]| v.iter().all(|x| (x - v[0]).abs() <= 1e-12 * (1. + v[0].abs()));
    let u0 = held(input, &times, 0.);
    if flat(&u0) {
        return none("the input does not change in the span");
    }
    if flat(&y) {
        return none("the output does not change in the span");
    }
    let span = times[n - 1] - times[0];
    let every = ((delay_max / dt / 50.).ceil() as usize).max(1) as f64 * dt;
    let delays = (delay_max / every + 1e-9).floor() as usize;
    let (low, high) = if second_order { (1. / span, std::f64::consts::PI / dt) } else { (dt / 5., span) };
    let (zeta_low, zeta_high) = (0.02, 5.);
    let mut best: Option<Fit> = None;
    for j in 0..=delays {
        let delay = j as f64 * every;
        let u = held(input, &times, delay);
        let try_one = |one: f64, zeta: f64| {
            let x = if second_order { second(&u, dt, one, zeta) } else { first(&u, dt, one) };
            let (gain, offset, left) = scale(&x, &y);
            Fit { left, gain, offset, delay, one, zeta }
        };
        let better = |a: Fit, b: Fit| if b.left < a.left { b } else { a };
        let count = 40;
        let ratio = (high / low).powf(1. / f64::from(count));
        let zetas = if second_order { 16 } else { 0 };
        let zeta_ratio = if second_order { (zeta_high / zeta_low as f64).powf(1. / 16.) } else { 1. };
        let mut here = try_one(low, if second_order { zeta_low } else { 0. });
        for i in 0..=count {
            for z in 0..=zetas {
                here = better(here, try_one(low * ratio.powi(i), if second_order { zeta_low * zeta_ratio.powi(z) } else { 0. }));
            }
        }
        // Closer and closer around the best.
        let (mut wide, mut zeta_wide) = (ratio, zeta_ratio);
        for _ in 0..14 {
            let (mid, mid_zeta) = (here.one, here.zeta);
            for i in -3..=3 {
                let one = (mid * wide.powf(f64::from(i) / 3.)).clamp(low, high);
                if second_order {
                    for z in -3..=3 {
                        here = better(here, try_one(one, (mid_zeta * zeta_wide.powf(f64::from(z) / 3.)).clamp(zeta_low, zeta_high)));
                    }
                } else {
                    here = better(here, try_one(one, 0.));
                }
            }
            wide = wide.powf(0.6);
            zeta_wide = zeta_wide.powf(0.6);
        }
        best = Some(best.map_or(here, |b| better(b, here)));
    }
    let f = best.ok_or("no model could be tried")?;
    let mean = y.iter().sum::<f64>() / n as f64;
    let all: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    let fit = 100. * (1. - (f.left / all).sqrt());
    if f.one <= low * 1.01 || f.one >= high * 0.99 {
        doubts.push(format!("{} is at the edge of the search", if second_order { "the natural frequency" } else { "the time constant" }));
    }
    if second_order && (f.zeta <= zeta_low * 1.01 || f.zeta >= zeta_high * 0.99) {
        doubts.push("the damping is at the edge of the search".to_string());
    }
    if delays > 0 && f.delay >= delays as f64 * every - 1e-9 {
        doubts.push("the dead time is at the longest that was searched: raise --delay-max".to_string());
    }
    let shape = if second_order { format!("natural frequency {} rad/s, damping {}", num(f.one), num(f.zeta)) } else { format!("time constant {} s", num(f.one)) };
    let text = format!("gain {}, {shape}, dead time {} s (steps of {} s), offset {}, fit {} %", num(f.gain), num(f.delay), num(every), num(f.offset), num(fit));
    // A doubt about the data holds even a low fit open: only a fit of sound data says that the model is wrong.
    let res = if !doubts.is_empty() { calc::Res::Not } else if fit + 1e-9 < fit_min { calc::Res::Fail } else { calc::Res::Pass };
    let text = if doubts.is_empty() { text } else { format!("{text}. Not checked, because {}", doubts.join("; ")) };
    let checks = [calc::Check::new("Model", res, text).numbers(fit, fit_min, fit - fit_min, "%")];
    let model = if second_order {
        json!({"order": 2, "gain": f.gain, "natural_rad_s": f.one, "damping": f.zeta, "delay_s": f.delay, "offset": f.offset, "fit_percent": fit})
    } else {
        json!({"order": 1, "gain": f.gain, "time_constant_s": f.one, "delay_s": f.delay, "offset": f.offset, "fit_percent": fit})
    };
    let notes = [format!("{ik} to {ok}, {n} samples {} s apart, from {} to {} s", num(dt), num(times[0]), num(times[n - 1]))];
    Ok(calc::show("Model from the log", &notes, &checks, json!({"model": model}), a.has("--json")))
}
