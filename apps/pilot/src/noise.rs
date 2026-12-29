//! `pilot noise LOG --signal gyro_x --unit deg/s --motion-max 0.5 deg/s --reference 0 deg/s` (row 98): the noise and the bias of a
//! sensor from a log in which it stood still, and its Allan deviation where the log is long enough.
//!
//! The signal is a column of a CSV log, or a signal of a ULog or bag, with its unit from the heading, the log or --unit (any unit:
//! deg/s, rad/s, m/s^2, g; a limit must be in the same unit, never converted from a unit Pilot does not know). The part judged is
//! all of the log, or --from to --to.
//!   still: the log is still when no sample is farther from the MEDIAN than --motion-max, which the person types. A log that is
//!   not still is Not checked in every figure, with the sample that broke it: a gyro that was turned reads motion, not noise.
//!   A log in which every sample is the same is Not checked too: a dead sensor has no noise figure.
//!   noise = the standard deviation (n - 1) of the samples about their mean. bias = the mean minus --reference, the value the
//!   sensor should read while still (0 for a gyro; an accelerometer needs gravity typed); without --reference the bias is Not checked.
//!   Allan deviation (as I recall the usual non-overlapping form; IEEE 952 was NOT opened): the samples in clusters of m, the mean
//!   of each cluster y_k, and sigma(tau)^2 = the sum of (y_k+1 - y_k)^2 over the pairs, divided by 2 (K - 1), for K clusters and
//!   tau = m times the sample step, for m = 1, 2, 4... while at least --min-clusters (default 10, printed) clusters remain. The
//!   error of one point is about 1 / sqrt(2 (K - 1)). With fewer than 4 points the log is too short, and with uneven samples (a step
//!   under half or over one and a half of the usual) the form does not apply: Allan is Not checked. A minimum that the curve has
//!   passed (it is not among the last two points) gives bias instability as the minimum divided by 0.664, as I recall; otherwise
//!   no minimum is seen and none is given.
//! The figures are those of this log: at this temperature, with this sensor's filter, resolution and the logger's rate.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q, U};
use serde_json::json;

pub const HELP: &str = "pilot noise LOG --signal NAME [--unit deg/s] --motion-max 0.5 deg/s [--reference 0 deg/s] [--noise-max 0.1 deg/s] [--bias-max 0.2 deg/s] [--min-clusters 10] [--from 5 s] [--to 60 s] [--time COLUMN] [--json]
  noise (standard deviation) and bias (mean less the reference value) of a sensor from a log where it stood still, and its Allan deviation where the log is long enough. A log is still when no sample is farther from the median than --motion-max; a log that is not still is Not checked. The unit is in the heading, the log or --unit, and limits must be in it. Allan needs even samples and at least 4 points: otherwise Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn in_unit(q: &Q, u: &U, what: &str) -> Result<f64, String> {
    if !field::same_kind(&q.as_u(), u) {
        return Err(format!("{what} is in {}, but the signal is in {}: write it in the unit of the signal", q.unit, u.text));
    }
    Ok(q.si / u.per)
}

struct Allan {
    tau: f64,
    adev: f64,
    clusters: usize,
}

fn allan(v: &[f64], tau0: f64, min_clusters: usize) -> Vec<Allan> {
    let mut out = vec![];
    let mut m = 1;
    while v.len() / m >= min_clusters.max(3) {
        let k = v.len() / m;
        let y: Vec<f64> = (0..k).map(|i| v[i * m..(i + 1) * m].iter().sum::<f64>() / m as f64).collect();
        let var = y.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / (2. * (k as f64 - 1.));
        out.push(Allan { tau: m as f64 * tau0, adev: var.sqrt(), clusters: k });
        m *= 2;
    }
    out
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--signal", "--unit", "--motion-max", "--reference", "--noise-max", "--bias-max", "--min-clusters", "--from", "--to", "--time"], &["--json"])?;
    let file = a.file("noise needs a log file")?.to_string();
    let name = a.one("--signal")?.ok_or("say the signal: --signal NAME")?;
    let motion_text = a.one("--motion-max")?.ok_or("give how far from its median a still sample may be: --motion-max 0.5 deg/s. It says what 'still' is, so it is always typed by you")?;
    let motion_q = field::positive(field::qty_any(motion_text, "--motion-max")?, "--motion-max")?;
    let min_clusters = a.whole("--min-clusters", 3.)?.unwrap_or(10);
    let tm = [Dim::Time];
    let (from, to) = (a.q("--from", &tm)?.map_or(f64::NEG_INFINITY, |q| q.si), a.q("--to", &tm)?.map_or(f64::INFINITY, |q| q.si));
    if from >= to {
        return Err("--from must be before --to".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let (key, s) = field::find(&log, name)?;
    field::sound(key, s)?;
    let u = field::signal_unit(&log, key, a.one("--unit")?)?;
    let motion = in_unit(&motion_q, &u, "--motion-max")?;
    let reference = a.q_any("--reference")?.map(|q| in_unit(&q, &u, "--reference")).transpose()?;
    let noise_max = a.q_any("--noise-max")?.map(|q| field::positive(q, "--noise-max").and_then(|q| in_unit(&q, &u, "--noise-max"))).transpose()?;
    let bias_max = a.q_any("--bias-max")?.map(|q| field::positive(q, "--bias-max").and_then(|q| in_unit(&q, &u, "--bias-max"))).transpose()?;
    if bias_max.is_some() && reference.is_none() {
        return Err("--bias-max needs --reference: a bias is the mean less the value the sensor should read".into());
    }
    let part: Vec<(f64, f64)> = s.t.iter().zip(&s.v).filter(|(t, _)| **t >= from && **t <= to).map(|(t, v)| (*t, *v)).collect();
    let n = part.len();
    if n < 10 {
        return Err(format!("{file}: only {n} samples of \"{key}\" in the part judged: at least 10 are needed"));
    }
    let (t, v): (Vec<f64>, Vec<f64>) = part.into_iter().unzip();
    let mean = v.iter().sum::<f64>() / n as f64;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n as f64 - 1.)).sqrt();
    let mut sorted = v.clone();
    sorted.sort_by(f64::total_cmp);
    let median = if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2. };
    let (far_i, far) = v.iter().enumerate().map(|(i, x)| (i, (x - median).abs())).fold((0, 0.), |b, c| if c.1 > b.1 { c } else { b });
    let moved = field::over(far, motion);
    let dead = v.iter().all(|x| *x == v[0]);
    let usual = field::median_step(&t).unwrap_or(f64::NAN);
    let steps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let even = steps.iter().all(|d| *d >= 0.5 * usual && *d <= 1.5 * usual);
    let tau0 = (t[n - 1] - t[0]) / (n as f64 - 1.);
    let shown = |x: f64| format!("{} {}", num(x), u.text);
    let mut doubts = vec![];
    if let Some(w) = field::doubt_in(&log, &[key.as_str()], from, to) {
        doubts.push(w);
    }
    // Whether it stood still in a hole is not known, and its noise there is in no figure.
    if let Some(w) = field::first_gap(&t).map(|g| field::gap_words(g, "the log")).or_else(|| field::lacks_span(&s.t, from, to, "the log")) {
        doubts.push(w);
    }
    if let Some(w) = field::partial(&log, key, s, from, to) {
        doubts.push(w);
    }
    let still_why = format!("the log is not still: the sample at {} s is {} from the median {}, more than the {} typed as still", num(t[far_i]), shown(far), shown(median), shown(motion));
    let mut checks = vec![];
    let mut extra = json!({"file": file, "signal": key, "unit": u.text, "samples": n, "mean": mean, "std": sd, "median": median, "largest_distance_from_median": far, "rate_hz": 1. / usual});
    if dead {
        let why = format!("every sample is the same, {}: the sensor is dead or frozen, or its steps are larger than its noise", shown(v[0]));
        for c in ["Still log", "Noise", "Bias", "Allan deviation"] {
            checks.push(Check::new(c, Res::Not, why.clone()));
        }
        extra["all_the_same"] = json!(true);
    } else if moved {
        for c in ["Still log", "Noise", "Bias", "Allan deviation"] {
            checks.push(Check::new(c, Res::Not, still_why.clone()));
        }
        extra["not_still"] = json!(still_why);
    } else {
        checks.push(field::make("Still log", false, &doubts, format!("no sample is farther than {} from the median {} (the farthest is {}, at {} s)", shown(motion), shown(median), shown(far), num(t[far_i])), Some((far, motion, motion - far, u.text.as_str()))));
        let text = format!("the standard deviation is {} ({n} samples, rate {} Hz)", shown(sd), num(1. / usual));
        checks.push(match noise_max {
            Some(l) => field::make("Noise", field::over(sd, l), &doubts, format!("{text}, at most {} allowed, margin {}", shown(l), shown(l - sd)), Some((sd, l, l - sd, u.text.as_str()))),
            None => field::make("Noise", false, &doubts, format!("{text} (figure only: no limit was typed)"), None),
        });
        match reference {
            None => checks.push(Check::new("Bias", Res::Not, format!("the mean is {}, but no reference was typed: a bias is the mean less the value the sensor should read while still (--reference 0 deg/s for a gyro), and Pilot does not know it", shown(mean)))),
            Some(r) => {
                let bias = mean - r;
                extra["bias"] = json!(bias);
                let text = format!("the bias is {} (mean {} less the reference {})", shown(bias), shown(mean), shown(r));
                checks.push(match bias_max {
                    Some(l) => field::make("Bias", field::over(bias.abs(), l), &doubts, format!("{text}, its size at most {} allowed, margin {}", shown(l), shown(l - bias.abs())), Some((bias.abs(), l, l - bias.abs(), u.text.as_str()))),
                    None => field::make("Bias", false, &doubts, format!("{text} (figure only: no limit was typed)"), None),
                });
            }
        }
        if !even {
            let bad = steps.iter().position(|d| *d < 0.5 * usual || *d > 1.5 * usual).unwrap_or(0);
            let w = format!("the samples are not even: the step at {} s is {} s against the usual {} s, and the Allan deviation needs an even rate", num(t[bad]), num(steps[bad]), num(usual));
            checks.push(Check::new("Allan deviation", Res::Not, w));
        } else {
            let al = allan(&v, tau0, min_clusters);
            if al.len() < 4 {
                checks.push(Check::new("Allan deviation", Res::Not, format!("the log is too short: {n} samples give {} point(s) of the curve with at least {min_clusters} clusters each, and 4 are needed (about {} samples)", al.len(), 8 * min_clusters)));
            } else {
                let (imin, min) = al.iter().enumerate().fold((0, f64::INFINITY), |b, (i, p)| if p.adev < b.1 { (i, p.adev) } else { b });
                let curve: Vec<String> = al.iter().map(|p| format!("tau {} s: {} ({} clusters)", num(p.tau), shown(p.adev), p.clusters)).collect();
                let turned = imin + 2 < al.len() && al[al.len() - 1].adev > min;
                let bi = if turned { format!("the minimum {} at tau {} s has been passed; bias instability is about {} (the minimum divided by 0.664, as I recall; IEEE 952 was not opened)", shown(min), num(al[imin].tau), shown(min / 0.664)) } else { "no minimum is seen in the curve: the log is too short to show the bias instability, and none is given".to_string() };
                extra["allan"] = json!(al.iter().map(|p| json!({"tau_s": p.tau, "deviation": p.adev, "clusters": p.clusters})).collect::<Vec<_>>());
                extra["allan_minimum"] = json!({"tau_s": al[imin].tau, "deviation": min, "passed": turned, "bias_instability": if turned { json!(min / 0.664) } else { json!(null) }});
                checks.push(field::make("Allan deviation", false, &doubts, format!("{}; {bi}", curve.join("; ")), None));
            }
        }
    }
    let notes = vec![
        format!("log {file}; signal \"{key}\" in {}; {n} samples from {} s to {} s", u.text, num(t[0]), num(t[n - 1])),
        "noise = standard deviation (n - 1) of the samples about their mean; bias = mean less the reference you type; both are of this log, at this temperature, with the sensor's own filter and the logger's resolution and rate".to_string(),
        format!("Allan deviation: non-overlapping clusters of 1, 2, 4... samples while at least {min_clusters} clusters remain{}; the error of a point is about 1 / sqrt(2 (K - 1)). The form is as I recall it; IEEE 952 was NOT opened", if a.one("--min-clusters")?.is_some() { " (typed)" } else { " (default 10)" }),
        format!("still: no sample farther than {} from the median", shown(motion)),
    ];
    Ok(calc::show("Sensor noise and bias", &notes, &checks, extra, a.has("--json")))
}
