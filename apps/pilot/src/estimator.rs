//! `pilot estimator LOG` (row 97): how the attitude and position filter of the vehicle behaved: its estimate beside a reference
//! that does not come from it, its innovation test ratios, and its jumps.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q, U};
use crate::log::{FlightLog, Series};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot estimator LOG --compare \"ESTIMATE | REFERENCE | rms 1 deg | max 3 deg\" ... --ratio \"NAME | 1\" ... --jump \"NAME | 0.5 m\" ... [--from 10 s] [--to 200 s] [--time COLUMN] [--json]
  --compare: a signal of the filter against one that is measured apart from it, such as the attitude of a motion capture system, a position from RTK or a rangefinder over flat ground. The largest and the RMS difference are compared with your limits, at the times of the estimate, on a straight line between two samples of the reference; a heading goes the short way around. Both units have to be known (in the heading, or in the log) and of one kind.
  --ratio: an innovation test ratio of the filter (XKF4.SV, estimator_status.vel_test_ratio): the filter throws a measurement away above 1. FAIL when one sample is above your limit; the share of the time is told.
  --jump: the largest step of an estimate from one sample to the next, less what the steps around it are: a reset of the filter shows as one.
  A GPS that the filter itself uses is no reference for it: what they share is in both, so such a comparison shows only gross errors. Not checked: gaps, a reference that does not cover the span, or a log that may be cut.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn unit_of(log: &FlightLog, key: &str) -> Result<U, String> {
    field::signal_unit(log, key, None).or_else(|e| field::known_unit(log, key).or(field::heading_unit(key).as_deref()).map(field::unit_any).ok_or(e))
}

fn parts(text: &str, n: usize, shape: &str) -> Result<Vec<String>, String> {
    let v: Vec<String> = text.split('|').map(|x| x.trim().to_string()).collect();
    if v.len() == n && v.iter().all(|x| !x.is_empty()) { Ok(v) } else { Err(format!("\"{text}\": write it as \"{shape}\"")) }
}

/// A limit in the unit of the signal: "rms 1 deg" for a signal in rad.
fn limit(text: &str, word: &str, u: &U) -> Result<(f64, Q), String> {
    let t = text.strip_prefix(word).ok_or_else(|| format!("\"{text}\": it begins with {word}"))?;
    let q = field::positive(field::qty_any(t, word)?, word)?;
    if !field::same_kind(&q.as_u(), u) {
        return Err(format!("{word} is in {}, and the signal is in {}", q.unit, u.text));
    }
    Ok((q.si / u.per, q))
}

/// The samples of a signal inside the span.
fn inside(s: &Series, from: f64, to: f64) -> Series {
    let (i, j) = (s.t.partition_point(|t| *t < from), s.t.partition_point(|t| *t <= to));
    Series { t: s.t[i..j.max(i)].to_vec(), v: s.v[i..j.max(i)].to_vec() }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--compare", "--ratio", "--jump", "--from", "--to", "--time"], &["--json"])?;
    let file = a.file("estimator needs a log")?;
    if a.opts.iter().all(|o| !["--compare", "--ratio", "--jump"].contains(&o.0.as_str())) {
        return Err("name what is checked: --compare, --ratio or --jump".into());
    }
    let log = field::open(file, a.one("--time")?)?;
    let (first, last) = usable::extent(&log).ok_or_else(|| format!("{file}: it holds no signal"))?;
    let from = a.q("--from", &[Dim::Time])?.map_or(first, |q| q.si);
    let to = a.q("--to", &[Dim::Time])?.map_or(last, |q| q.si);
    if !(from < to) || from < first - 1e-9 || to > last + 1e-9 {
        return Err(format!("the span from {} to {} s is not inside the log, which has {} to {} s", num(from), num(to), num(first), num(last)));
    }
    let shared = usable::doubts(&log);
    // What is wrong with one signal inside the span.
    let holes = |key: &str, s: &Series| -> Vec<String> {
        let mut d = shared.clone();
        let step = field::median_step(&s.t).unwrap_or(0.);
        if s.t.len() < 10 {
            d.push(format!("\"{key}\" has {} samples in the span", s.t.len()));
        } else if s.t[0] - from > 3. * step + 1e-9 || to - s.t[s.t.len() - 1] > 3. * step + 1e-9 {
            d.push(format!("\"{key}\" does not cover the span"));
        }
        if let Some(g) = field::first_gap(&s.t) {
            d.push(field::gap_words(g, &format!("\"{key}\"")));
        }
        d.extend(usable::doubled_in(&log, key, from, to));
        if let Some(i) = s.v.iter().position(|v| !v.is_finite()) {
            d.push(format!("\"{key}\" has no number at {} s", num(s.t[i])));
        }
        d
    };
    let mut checks = vec![];
    let mut rows = vec![];
    for text in a.all("--compare") {
        let p = parts(text, 4, "ESTIMATE | REFERENCE | rms 1 deg | max 3 deg")?;
        let ((ek, e), (rk, r)) = (field::find(&log, &p[0])?, field::find(&log, &p[1])?);
        if ek == rk {
            return Err(format!("{ek} is compared with itself"));
        }
        let (eu, ru) = (unit_of(&log, ek)?, unit_of(&log, rk)?);
        if !field::same_kind(&eu, &ru) {
            return Err(format!("{ek} is in {} and {rk} in {}: they cannot be compared", eu.text, ru.text));
        }
        let ((rms_limit, rms_q), (max_limit, max_q)) = (limit(&p[2], "rms", &eu)?, limit(&p[3], "max", &eu)?);
        let per = ru.per / eu.per;
        let angle = |u: &U| (u.dim == Some(Dim::Angle)).then_some(u.per);
        let turn = usable::half_turn(ek, e, angle(&eu)).or_else(|| usable::half_turn(rk, r, angle(&ru)).map(|h| h * per));
        let est = inside(e, from, to);
        // The reference a little beyond the span, so that the first and last estimate lie between two samples.
        let wide = usable::step_allowed(r);
        let mut near = inside(r, from - wide, to + wide);
        // A heading that goes through north goes on beyond 360, so that a line between two samples is the short way.
        if let Some(h) = usable::half_turn(rk, r, angle(&ru)) {
            for i in 1..near.v.len() {
                near.v[i] = near.v[i - 1] + (near.v[i] - near.v[i - 1] + h).rem_euclid(2. * h) - h;
            }
        }
        let (mut sum, mut n, mut big) = (0., 0usize, (0f64, from));
        for (t, v) in est.t.iter().zip(&est.v) {
            let Some(w) = usable::at(&near, *t, wide, None).filter(|_| v.is_finite()) else { continue };
            let mut d = v - w * per;
            if let Some(h) = turn {
                d = (d + h).rem_euclid(2. * h) - h;
            }
            sum += d * d;
            n += 1;
            if d.abs() > big.0 {
                big = (d.abs(), *t);
            }
        }
        let mut doubts = holes(ek, &est);
        doubts.extend(holes(rk, &inside(r, from, to)).into_iter().skip(shared.len()));
        if n < est.t.len() && doubts.is_empty() {
            doubts.push(format!("{} of {} samples have no reference beside them", est.t.len() - n, est.t.len()));
        }
        let name = format!("{ek} and {rk}");
        if n == 0 {
            checks.push(Check::new(&name, Res::Not, "they have no time in common in the span"));
            continue;
        }
        let rms = (sum / n as f64).sqrt();
        let show = |q: &Q, v: f64| q.show(v * eu.per);
        checks.push(field::make(&format!("{name}: RMS difference"), field::over(rms, rms_limit), &doubts, format!("{} over {n} samples, limit {}", show(&rms_q, rms), show(&rms_q, rms_limit)), Some((rms_q.user(rms * eu.per), rms_q.user(rms_limit * eu.per), rms_q.user((rms_limit - rms) * eu.per), rms_q.unit.as_str()))));
        checks.push(field::make(&format!("{name}: largest difference"), field::over(big.0, max_limit), &doubts, format!("{} at {} s, limit {}", show(&max_q, big.0), num(big.1), show(&max_q, max_limit)), Some((max_q.user(big.0 * eu.per), max_q.user(max_limit * eu.per), max_q.user((max_limit - big.0) * eu.per), max_q.unit.as_str()))));
        rows.push(json!({"estimate": ek, "reference": rk, "samples": n, "largest_at_s": big.1}));
    }
    for text in a.all("--ratio") {
        let p = parts(text, 2, "NAME | 1")?;
        let most = calc::number(&p[1]).filter(|v| *v > 0.).ok_or_else(|| format!("\"{text}\": the limit is a number above 0"))?;
        let (key, s) = field::find(&log, &p[0])?;
        let s = inside(s, from, to);
        let doubts = holes(key, &s);
        let Some(big) = s.t.iter().zip(&s.v).filter(|x| x.1.is_finite()).max_by(|x, y| x.1.total_cmp(y.1)) else {
            checks.push(Check::new(key, Res::Not, "it has no number in the span"));
            continue;
        };
        let above = s.v.iter().filter(|v| field::over(**v, most)).count();
        checks.push(field::make(key, above > 0, &doubts, format!("largest {} at {} s, limit {}; above it in {} % of the samples", num(*big.1), num(*big.0), num(most), num(100. * above as f64 / s.v.len() as f64)), Some((*big.1, most, most - big.1, ""))));
    }
    for text in a.all("--jump") {
        let p = parts(text, 2, "NAME | 0.5 m")?;
        let (key, s) = field::find(&log, &p[0])?;
        let u = unit_of(&log, key)?;
        let (most, q) = limit(&format!("jump {}", p[1]), "jump", &u)?;
        let s = inside(s, from, to);
        let doubts = holes(key, &s);
        let turn = usable::half_turn(key, &s, (u.dim == Some(Dim::Angle)).then_some(u.per));
        let steps: Vec<f64> = s.v.windows(2).map(|w| { let d = w[1] - w[0]; turn.map_or(d, |h| (d + h).rem_euclid(2. * h) - h) }).collect();
        // Less the usual motion: the middle one of the two steps before and the two after.
        let big = (0..steps.len()).filter(|i| steps[*i].is_finite()).map(|i| {
            let mut around: Vec<f64> = [i.checked_sub(2), i.checked_sub(1), Some(i + 1), Some(i + 2)].into_iter().flatten().filter_map(|k| steps.get(k).copied()).filter(|v| v.is_finite()).collect();
            around.sort_by(f64::total_cmp);
            let usual = around.get(around.len() / 2).copied().unwrap_or(0.);
            ((steps[i] - usual).abs(), s.t[i + 1])
        }).max_by(|x, y| x.0.total_cmp(&y.0));
        let Some((size, at)) = big else {
            checks.push(Check::new(&format!("{key}: jump"), Res::Not, "it has no two numbers in the span"));
            continue;
        };
        checks.push(field::make(&format!("{key}: jump"), field::over(size, most), &doubts, format!("{} at {} s, limit {}", q.show(size * u.per), num(at), q.show(q.si)), Some((q.user(size * u.per), q.user(q.si), q.user(q.si - size * u.per), q.unit.as_str()))));
    }
    let notes = [format!("From {} to {} s. The comparison is as good as the reference: one that the filter uses itself is none", num(from), num(to))];
    Ok(calc::show("State estimation", &notes, &checks, json!({"comparisons": rows}), a.has("--json")))
}
