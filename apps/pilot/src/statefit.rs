//! `pilot identify LOG --states ... --inputs ...` (row 94): the linear model x' = A x + B u of an aircraft with several states and
//! inputs, from the doublets and sweeps of a flight.
//!
//! Each state is its value at the start plus the integrals of all states and inputs (and a constant for the trim) times their
//! numbers of A and B: a least squares problem without a derivative of a measured signal. The model is then flown from the
//! inputs alone and compared with what was measured, so a good fit means that it predicts.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::log::Series;
use crate::usable;
use serde_json::json;

/// What is left of a column, as a part of it, after all before it are taken out. Under this the numbers cannot be told apart.
const APART: f64 = 1e-3;

struct Model {
    /// One row for each state.
    a: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    /// The steady part of each rate.
    trim: Vec<f64>,
}

/// Least squares by orthogonal columns: the numbers of each right side, or which column depends on those before it.
fn solve(columns: &[Vec<f64>], sides: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, usize> {
    let n = columns.len();
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
    let mut q: Vec<Vec<f64>> = vec![];
    let mut r = vec![vec![0.0_f64; n]; n];
    for (k, c) in columns.iter().enumerate() {
        let size = dot(c, c).sqrt();
        if !(size > 0.) || !size.is_finite() {
            return Err(k);
        }
        let mut v: Vec<f64> = c.iter().map(|x| x / size).collect();
        // Twice, so that rounding leaves nothing behind.
        for _ in 0..2 {
            for (m, p) in q.iter().enumerate() {
                let d = dot(p, &v);
                r[m][k] += d * size;
                v.iter_mut().zip(p).for_each(|(x, y)| *x -= d * y);
            }
        }
        let left = dot(&v, &v).sqrt();
        if !(left > APART) {
            return Err(k);
        }
        r[k][k] = left * size;
        q.push(v.into_iter().map(|x| x / left).collect());
    }
    Ok(sides
        .iter()
        .map(|y| {
            let b: Vec<f64> = q.iter().map(|p| dot(p, y)).collect();
            let mut x = vec![0.0_f64; n];
            for k in (0..n).rev() {
                let known: f64 = (k + 1..n).map(|m| r[k][m] * x[m]).sum();
                x[k] = (b[k] - known) / r[k][k];
            }
            x
        })
        .collect())
}

/// A and B from states and inputs at even times. The inputs are held from each sample to the next.
fn fit(x: &[Vec<f64>], u: &[Vec<f64>], dt: f64) -> Result<Model, usize> {
    let len = x[0].len();
    let mut columns: Vec<Vec<f64>> = vec![];
    for s in x {
        let mut sum = 0.0_f64;
        columns.push((0..len).map(|i| { if i > 0 { sum += (s[i] + s[i - 1]) / 2. * dt; } sum }).collect());
    }
    for s in u {
        let mut sum = 0.0_f64;
        columns.push((0..len).map(|i| { if i > 0 { sum += s[i - 1] * dt; } sum }).collect());
    }
    columns.push((0..len).map(|i| i as f64 * dt).collect());
    columns.push(vec![1.; len]);
    let found = solve(&columns, x)?;
    let (n, m) = (x.len(), u.len());
    Ok(Model { a: found.iter().map(|p| p[..n].to_vec()).collect(), b: found.iter().map(|p| p[n..n + m].to_vec()).collect(), trim: found.iter().map(|p| p[n + m]).collect() })
}

impl Model {
    fn rate(&self, x: &[f64], u: &[f64]) -> Vec<f64> {
        let sum = |row: &[f64], v: &[f64]| -> f64 { row.iter().zip(v).map(|(a, b)| a * b).sum() };
        (0..x.len()).map(|i| sum(&self.a[i], x) + sum(&self.b[i], u) + self.trim[i]).collect()
    }

    /// Every state from a start and the inputs alone, by Runge and Kutta in steps that are short for the fastest motion.
    fn fly(&self, start: Vec<f64>, u: &[Vec<f64>], dt: f64, len: usize) -> Vec<Vec<f64>> {
        let fast = self.a.iter().map(|r| r.iter().map(|v| v.abs()).sum::<f64>()).fold(0., f64::max);
        let parts = (fast * dt / 0.1).ceil().clamp(1., 200.) as usize;
        let h = dt / parts as f64;
        let mut x = start;
        let mut out: Vec<Vec<f64>> = vec![Vec::with_capacity(len); x.len()];
        for i in 0..len {
            out.iter_mut().zip(&x).for_each(|(o, v)| o.push(*v));
            let now: Vec<f64> = u.iter().map(|s| s[i]).collect();
            let add = |x: &[f64], k: &[f64], by: f64| -> Vec<f64> { x.iter().zip(k).map(|(a, b)| a + by * b).collect() };
            for _ in 0..parts {
                let k1 = self.rate(&x, &now);
                let k2 = self.rate(&add(&x, &k1, h / 2.), &now);
                let k3 = self.rate(&add(&x, &k2, h / 2.), &now);
                let k4 = self.rate(&add(&x, &k3, h), &now);
                for j in 0..x.len() {
                    x[j] += h / 6. * (k1[j] + 2. * k2[j] + 2. * k3[j] + k4[j]);
                }
            }
        }
        out
    }

    /// The motions of the model: real and imaginary part of each eigenvalue, by the polynomial of Faddeev and LeVerrier.
    fn motions(&self) -> Result<Vec<(f64, f64)>, String> {
        let n = self.a.len();
        let mut c = vec![1.0_f64];
        let mut m = vec![vec![0.0_f64; n]; n];
        for k in 1..=n {
            // M = A M + c I, and the next coefficient is -trace(A M) / k.
            let last = c[k - 1];
            let before = m.clone();
            for i in 0..n {
                for j in 0..n {
                    m[i][j] = (0..n).map(|l| self.a[i][l] * before[l][j]).sum::<f64>() + if i == j { last } else { 0. };
                }
            }
            let trace: f64 = (0..n).map(|i| (0..n).map(|l| self.a[i][l] * m[l][i]).sum::<f64>()).sum();
            c.push(-trace / k as f64);
        }
        Ok(crate::model::roots(&c)?.into_iter().map(|z| (z.0, z.1)).collect())
    }
}

/// 100 (1 - what is not explained / the changes of the signal).
fn percent(y: &[f64], x: &[f64]) -> f64 {
    let mean = y.iter().sum::<f64>() / y.len() as f64;
    let all: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    let left: f64 = y.iter().zip(x).map(|(a, b)| (a - b).powi(2)).sum();
    100. * (1. - (left / all).sqrt())
}

/// The input at each time, `late` seconds earlier, held from its last sample.
fn held(s: &Series, times: &[f64], late: f64) -> Vec<f64> {
    times.iter().map(|t| s.v[s.t.partition_point(|x| *x <= t - late + 1e-9).saturating_sub(1)]).collect()
}

fn names(a: &Args, flag: &str, most: usize) -> Result<Vec<String>, String> {
    let text = a.one(flag)?.ok_or_else(|| format!("{flag} is needed, such as {flag} \"NAME, NAME\""))?;
    let all: Vec<String> = text.split(',').map(|x| x.trim().to_string()).collect();
    if all.iter().any(String::is_empty) || all.len() > most || all.iter().enumerate().any(|(i, x)| all[..i].contains(x)) {
        return Err(format!("{flag} has 1 to {most} different names with a comma between them"));
    }
    Ok(all)
}

pub(crate) fn run(a: &Args) -> Result<i32, String> {
    if ["--input", "--output", "--order"].iter().any(|k| !a.all(k).is_empty()) {
        return Err("--states and --inputs do not belong together with --input, --output or --order".into());
    }
    let file = a.file("identify needs a log")?.to_string();
    let (states, inputs) = (names(a, "--states", 6)?, names(a, "--inputs", 4)?);
    let least = a.q("--fit-min", &[Dim::Ratio])?.ok_or("--fit-min is needed: the fit that is good enough, such as --fit-min 80 %")?.si * 100.;
    if !(least > 0. && least <= 100.) {
        return Err("--fit-min is above 0 % and at most 100 %: a model that is no better than the mean has a fit of 0 %".into());
    }
    let late = a.q("--delay", &[Dim::Time])?.map_or(0., |q| q.si);
    if !(late >= 0.) {
        return Err("--delay cannot be below 0".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let get = |all: &[String]| -> Result<Vec<(String, &Series)>, String> {
        all.iter()
            .map(|n| {
                let (key, s) = field::find(&log, n)?;
                field::sound(key, s)?;
                Ok((key.clone(), s))
            })
            .collect()
    };
    let (xs, us) = (get(&states)?, get(&inputs)?);
    if xs.iter().any(|x| us.iter().any(|u| u.0 == x.0)) {
        return Err("a signal is named as a state and as an input".into());
    }
    let read: Vec<&str> = xs.iter().chain(&us).map(|x| x.0.as_str()).collect();
    let mut doubts = usable::doubts_on(&log, &read);
    let time = |k: &str| -> Result<Option<f64>, String> { Ok(a.q(k, &[Dim::Time])?.map(|q| q.si)) };
    let (from, to, check) = (time("--from")?, time("--to")?, time("--check-from")?);
    for (key, s) in xs.iter().chain(&us) {
        doubts.extend(usable::doubled_in(&log, key, from.unwrap_or(f64::NEG_INFINITY) - late, to.unwrap_or(f64::INFINITY)));
        doubts.extend(field::partial(&log, key, s, from.unwrap_or(f64::NEG_INFINITY), to.unwrap_or(f64::INFINITY)));
    }
    // The part of the log in which everything is known. The times are those of the first state.
    let all = || xs.iter().chain(&us).map(|s| s.1);
    let begin = all().map(|s| s.t[0]).fold(f64::NEG_INFINITY, f64::max);
    let end = all().map(|s| s.t[s.t.len() - 1]).fold(f64::INFINITY, f64::min);
    let step = field::median_step(&xs[0].1.t).unwrap_or(0.);
    for (asked, known, word) in [(from, begin, "--from"), (to, end, "--to")] {
        let short = asked.is_some_and(|x| if word == "--from" { x < known - 1.5 * step } else { x > known + 1.5 * step });
        if short {
            doubts.push(format!("a signal is missing at {word}: all are known from {} to {} s", num(begin), num(end)));
        }
    }
    let (start, stop) = (from.unwrap_or(begin).max(begin), to.unwrap_or(end).min(end));
    let times: Vec<f64> = xs[0].1.t.iter().copied().filter(|t| *t >= start - 1e-9 && *t <= stop + 1e-9).collect();
    let none = |why: String| -> Result<i32, String> { Ok(calc::show("Model from the log", &[], &[Check::new("Model", Res::Not, why)], json!({"model": null}), a.has("--json"))) };
    let count = times.len();
    let unknowns = xs.len() + us.len() + 2;
    if count < 10 * unknowns || count > 20_000 {
        return none(format!("the span has {count} samples of {}, and {} to 20000 are needed (--from, --to)", xs[0].0, 10 * unknowns));
    }
    let dt = (times[count - 1] - times[0]) / (count - 1) as f64;
    if times.windows(2).any(|w| w[1] - w[0] > 1.5 * dt || w[1] - w[0] < 0.5 * dt) {
        return none(format!("{} has a gap or uneven samples in the span (--from, --to)", xs[0].0));
    }
    let mut x: Vec<Vec<f64>> = vec![];
    for (key, s) in &xs {
        let half = usable::half_turn(key, s, field::signal_unit(&log, key, None).ok().filter(|u| u.dim == Some(Dim::Angle)).map(|u| u.per));
        let v: Option<Vec<f64>> = times.iter().map(|t| usable::at(s, *t, usable::step_allowed(s), half)).collect();
        let Some(v) = v else { return none(format!("{key} has a gap in the span, or passes from one end of its range to the other")) };
        // Only a direction can jump by more than half a turn.
        if half.is_some_and(|h| v.windows(2).any(|w| (w[1] - w[0]).abs() > h)) {
            return none(format!("{key} passes from one end of its range to the other in the span"));
        }
        x.push(v);
    }
    let mut u: Vec<Vec<f64>> = vec![];
    for (key, s) in &us {
        let inside: Vec<f64> = s.t.iter().copied().filter(|t| *t >= start - late && *t <= stop).collect();
        if let Some(g) = field::first_gap(&inside).or_else(|| field::gap_over(&s.t, start - late, stop)) {
            doubts.push(field::gap_words(g, key));
        }
        u.push(held(s, &times, late));
    }
    if late > 0. && us.iter().any(|s| s.1.t[0] > start - late + 1e-9) {
        doubts.push("the inputs before the span are not in the log, so the dead time has nothing at its start".to_string());
    }
    // The part that the model is made from, and the part that it has to predict.
    let cut = match check {
        None => count,
        Some(t) => times.partition_point(|x| *x < t - 1e-9),
    };
    if check.is_some() && (cut < 10 * unknowns || count - cut < 20) {
        return Err(format!("--check-from leaves {cut} samples for the model and {} to check it, and {} and 20 are needed", count - cut, 10 * unknowns));
    }
    let flat = |v: &[f64]| v.iter().all(|x| (x - v[0]).abs() <= 1e-12 * (1. + v[0].abs()));
    for ((key, _), v) in us.iter().zip(&u).chain(xs.iter().zip(&x)) {
        if flat(&v[..cut]) {
            return none(format!("{key} does not change in the span the model is made from, so nothing can be learned about it"));
        }
    }
    let part = |all: &[Vec<f64>], from: usize, to: usize| -> Vec<Vec<f64>> { all.iter().map(|v| v[from..to].to_vec()).collect() };
    let model = match fit(&part(&x, 0, cut), &part(&u, 0, cut), dt) {
        Ok(m) => m,
        Err(k) => {
            let which = xs.iter().chain(&us).map(|s| s.0.as_str()).nth(k).unwrap_or("the trim");
            return none(format!("{which} moves together with the other signals, so their effects cannot be told apart. Move one input after the other, without an autopilot that answers in between"));
        }
    };
    let first = if check.is_some() { cut } else { 0 };
    let flown = model.fly(x.iter().map(|v| v[first]).collect(), &part(&u, first, count), dt, count - first);
    let mut checks = vec![];
    let mut fits = vec![];
    for (i, (key, _)) in xs.iter().enumerate() {
        let measured = &x[i][first..];
        if flat(measured) {
            checks.push(Check::new(key, Res::Not, "it does not change after --check-from, so nothing was predicted"));
            fits.push(None);
            continue;
        }
        let f = percent(measured, &flown[i]);
        // A model that runs away gives no number.
        let good = f.is_finite() && f + 1e-9 >= least;
        let text = if f.is_finite() { format!("the model explains {} % of its changes{}, {} % is needed", num(f), if check.is_some() { " in data that it was not made from" } else { "" }, num(least)) } else { "the model runs away".to_string() };
        // A doubt about the data holds a low fit open too, as with one input and one output.
        checks.push(field::make(key, !good && doubts.is_empty(), &doubts, text, f.is_finite().then_some((f, least, f - least, "%"))));
        fits.push(f.is_finite().then_some(f));
    }
    let row = |v: &[f64]| v.iter().map(|x| format!("{:>10}", num(*x))).collect::<Vec<_>>().join(" ");
    let mut notes = vec![format!("x' = A x + B u, with x = ({}) and u = ({}), in the units of the log. {count} samples {} s apart, from {} to {} s", xs.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", "), us.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", "), num(dt), num(times[0]), num(times[count - 1]))];
    for (name, m) in [("A", &model.a), ("B", &model.b)] {
        notes.push(name.to_string());
        notes.extend(m.iter().map(|r| format!("  {}", row(r))));
    }
    let motions = model.motions();
    match &motions {
        Ok(all) => notes.extend(all.iter().filter(|m| m.1 >= 0.).map(|&(re, im)| {
            let size = re.hypot(im);
            if im > 0. {
                format!("Motion: {} rad/s, damping {}{}", num(size), num(-re / size), if re > 0. { ", it grows" } else { "" })
            } else if re == 0. {
                "Motion: stays where it is".to_string()
            } else {
                format!("Motion: {} with a time constant of {} s", if re > 0. { "grows" } else { "dies out" }, num(1. / re.abs()))
            }
        })),
        Err(e) => notes.push(format!("The motions are not given: {e}")),
    }
    if check.is_none() {
        notes.push("Made from and compared with the same data. --check-from T holds it to data that it has not seen".to_string());
    }
    notes.push("The whole model is held to the fit. A single number of it can be known less well. Valid near this speed and height only".to_string());
    let poles = motions.ok().map(|all| all.iter().map(|m| json!([m.0, m.1])).collect::<Vec<_>>());
    let told = json!({"states": xs.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), "inputs": us.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), "a": model.a, "b": model.b, "trim": model.trim, "eigenvalues": poles, "delay_s": late, "fit_percent": fits});
    Ok(calc::show("Model from the log", &notes, &checks, json!({"model": told}), a.has("--json")))
}
