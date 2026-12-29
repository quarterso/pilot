//! `pilot path LOG --x pos_x --y pos_y --path PLAN.csv --cross-max 0.1 m --end-max 0.2 m` (row 160): how well a mobile robot
//! followed its planned path in a log: the cross-track error and the end-point error.
//!
//! The plan is a file with a heading naming the columns x and y, each with its unit in the heading ("x (m)") or from
//! --path-unit, one row for each corner of the path: a straight line joins one corner to the next. The log has the position in
//! two signals, x and y, in the same flat frame as the plan (Pilot does not turn latitude and longitude into a frame, and
//! never prints a position that is not in the plan or typed). Both signals must be sampled at the same times.
//!   cross-track error = the distance from a logged point to the nearest point of the plan (its size; the side is not told);
//!   worst = the largest, RMS = the root of the mean of the squares over the samples.
//!   end-point error = the distance from the LAST logged point to the last corner of the plan.
//! A log that does not reach the end of the plan (its progress along the plan, by the nearest point of each logged point, stops
//! more than --end-max short of the plan's length), or does not begin at its start (its least progress is more than --end-max
//! along), is told so, with how far along the plan it got (a plan that crosses itself can be read wrongly there). Then no limit PASSES and the end point is Not checked; a
//! cross-track limit that was beaten stays FAIL. A gap of more than three usual steps and a log that may be cut also make a
//! PASS Not checked, and so does a part of the plan with no logged point near it, longer than twice the larger of --end-max and
//! --cross-max plus three usual moves. --end-max is always needed, since it is what says whether the log covers the plan.

use crate::calc::{self, Check, Res};
use crate::field::{self, Args, Dim, Q};
use serde_json::json;

pub const HELP: &str = "pilot path LOG --x SIGNAL --y SIGNAL [--unit m] --path PLAN.csv [--path-unit m] --end-max 0.2 m [--cross-max 0.1 m] [--rms-max 0.05 m] [--time COLUMN] [--json]
  cross-track error (worst and RMS, distance to the nearest point of the planned polyline) and end-point error (last logged point to the last corner) of a mobile robot, in the flat frame of the plan. PLAN.csv: a heading with x and y (units in the heading or --path-unit) and one row per corner. A log that does not reach the end of the plan, or does not begin at its start, is told, and then nothing PASSES.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn plan(file: &str, said: Option<&str>) -> Result<Vec<(f64, f64)>, String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = calc::table(&text).map_err(|e| format!("{file}: {e}"))?;
    let head = t.head.clone().ok_or_else(|| format!("{file}: the plan needs a heading line naming the columns x and y, such as: x (m), y (m)"))?;
    if t.cut {
        return Err(format!("{file}: the file ends with no line end, so its last corner may be cut. Add the line end"));
    }
    let names: Vec<(String, Option<String>)> = head.iter().map(|h| field::strip_unit(h)).collect();
    let find = |n: &str| names.iter().position(|(x, _)| x.eq_ignore_ascii_case(n)).ok_or_else(|| format!("{file}: no column {n}. The columns are named: {}", head.join(", ")));
    let (ix, iy) = (find("x")?, find("y")?);
    if names[ix].1.is_some() != names[iy].1.is_some() {
        return Err(format!("{file}: only one of x and y has a unit in the heading. Give both, such as \"x (m)\" and \"y (m)\", or neither and write --path-unit m"));
    }
    let unit = match (&names[ix].1, &names[iy].1, said) {
        (Some(a), Some(b), _) if !field::agree(&field::unit_any(a), &field::unit_any(b)) => return Err(format!("{file}: x is in {a} and y in {b}")),
        (Some(a), _, Some(s)) | (None, Some(a), Some(s)) if !field::agree(&field::unit_any(a), &field::unit_any(s)) => return Err(format!("{file}: the heading says {a} and --path-unit says {s}")),
        (Some(a), _, _) | (None, Some(a), _) => a.clone(),
        (None, None, Some(s)) => s.to_string(),
        (None, None, None) => return Err(format!("{file}: the unit of the plan is not stated. Put it in the heading, such as \"x (m)\", or write --path-unit m")),
    };
    let u = field::unit_any(&unit);
    if u.dim != Some(Dim::Length) {
        return Err(format!("{file}: the unit \"{unit}\" of the plan is not a length (m, mm, cm, in, ft)"));
    }
    if t.rows.len() < 2 {
        return Err(format!("{file}: a plan has at least 2 corners, and the file has {}", t.rows.len()));
    }
    let pts: Vec<(f64, f64)> = t.rows.iter().map(|r| (r[ix] * u.per, r[iy] * u.per)).collect();
    for (k, w) in pts.windows(2).enumerate() {
        if w[0] == w[1] {
            return Err(format!("{file}: line {}: the corner is the same as the one before it (a leg of no length)", t.at[k + 1]));
        }
    }
    Ok(pts)
}

fn near(p: (f64, f64), pts: &[(f64, f64)], cum: &[f64]) -> (f64, f64) {
    let mut best = (f64::INFINITY, 0.);
    for k in 0..pts.len() - 1 {
        let (a, b) = (pts[k], pts[k + 1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let u = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0., 1.);
        let q = (a.0 + u * dx, a.1 + u * dy);
        let d = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
        if d < best.0 {
            best = (d, cum[k] + u * l2.sqrt());
        }
    }
    best
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--x", "--y", "--unit", "--path", "--path-unit", "--cross-max", "--rms-max", "--end-max", "--time"], &["--json"])?;
    let file = a.file("path needs a log file")?.to_string();
    let (xs, ys) = (a.one("--x")?.ok_or("say the signal of the x position: --x SIGNAL")?, a.one("--y")?.ok_or("say the signal of the y position: --y SIGNAL")?);
    let plan_file = a.one("--path")?.ok_or("say the planned path: --path PLAN.csv")?;
    let len = [Dim::Length];
    let end_max = field::positive(a.q("--end-max", &len)?.ok_or("give the end limit: --end-max 0.2 m. It says whether the log reaches the end of the path, so it is always needed")?, "--end-max")?;
    let cross = a.q("--cross-max", &len)?.map(|q| field::positive(q, "--cross-max")).transpose()?;
    let rms_max = a.q("--rms-max", &len)?.map(|q| field::positive(q, "--rms-max")).transpose()?;
    if cross.is_none() && rms_max.is_none() {
        return Err("give a limit on the cross-track error: --cross-max (the worst) and/or --rms-max, each with its unit".into());
    }
    let pts = plan(plan_file, a.one("--path-unit")?)?;
    let log = field::open(&file, a.one("--time")?)?;
    let ((xk, xsig), (yk, ysig)) = (field::find(&log, xs)?, field::find(&log, ys)?);
    if xk == yk {
        return Err(format!("--x and --y are the same signal, \"{xk}\": a position needs both"));
    }
    field::sound(xk, xsig)?;
    field::sound(yk, ysig)?;
    if xsig.t != ysig.t {
        return Err(format!("\"{xk}\" and \"{yk}\" are not sampled at the same times, so a position cannot be told from them"));
    }
    let (xu, yu) = (field::signal_unit(&log, xk, a.one("--unit")?)?, field::signal_unit(&log, yk, a.one("--unit")?)?);
    if xu.dim != Some(Dim::Length) || !field::agree(&xu, &yu) {
        return Err(format!("\"{xk}\" is in {} and \"{yk}\" in {}: both must be the same length unit (m, mm, cm, in, ft)", xu.text, yu.text));
    }
    let p: Vec<(f64, f64)> = xsig.v.iter().zip(&ysig.v).map(|(x, y)| (x * xu.per, y * xu.per)).collect();
    let mut cum = vec![0.];
    for w in pts.windows(2) {
        cum.push(cum[cum.len() - 1] + dist(w[0], w[1]));
    }
    let total = cum[cum.len() - 1];
    let end = pts[pts.len() - 1];
    let seen: Vec<(f64, f64)> = p.iter().map(|q| near(*q, &pts, &cum)).collect();
    let n = seen.len();
    let worst = seen.iter().map(|s| s.0).fold(0., f64::max);
    let rms = (seen.iter().map(|s| s.0 * s.0).sum::<f64>() / n as f64).sqrt();
    let along = seen.iter().map(|s| s.1).fold(0., f64::max);
    let closest_end = p.iter().map(|q| dist(*q, end)).fold(f64::INFINITY, f64::min);
    let last_end = dist(p[n - 1], end);
    let first_along = seen.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
    // It reaches the end when its progress along the plan comes to within --end-max of the plan's length, and it begins at
    // the start when its least progress is within --end-max of 0.
    let reached = !field::under(along, total - end_max.si);
    let began = !field::over(first_along, end_max.si);
    // Every part of the plan has to have a logged point near it. On a path that ends where it starts, a robot that stays there touches
    // the first leg and the last one, and only the parts between tell that it did not drive.
    let mut marks: Vec<f64> = seen.iter().map(|s| s.1).collect();
    marks.sort_by(f64::total_cmp);
    let mut moves: Vec<f64> = p.windows(2).map(|w| dist(w[0], w[1])).collect();
    moves.sort_by(f64::total_cmp);
    let wide = 2. * cross.as_ref().map_or(end_max.si, |q| q.si.max(end_max.si)) + 3. * moves.get(moves.len() / 2).copied().unwrap_or(0.);
    let missed = marks.windows(2).map(|w| (w[0], w[1])).filter(|w| w.1 - w.0 > wide).max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));
    let mut doubts = vec![];
    if let Some((a, b)) = missed {
        doubts.push(format!("no logged point is near the plan from {} to {} along it: that part was not driven, or not logged", end_max.show(a), end_max.show(b)));
    }
    if n < 3 {
        doubts.push(format!("only {n} sample(s)"));
    }
    if !reached {
        doubts.push(format!("the log does not reach the end of the path: it gets {} of the way along the plan ({} of {}; the end counts from {} on), and its nearest point to the end is {} away", field::pct(along / total * 100.), end_max.show(along), end_max.show(total), end_max.show(total - end_max.si), end_max.show(closest_end)));
    }
    if !began {
        doubts.push(format!("the log does not begin at the start of the path: its first point is {} along the plan, more than the {} that counts as the start", end_max.show(first_along), end_max.show(end_max.si)));
    }
    if let Some(g) = field::first_gap(&xsig.t) {
        doubts.push(field::gap_words(g, xk));
    }
    if let Some(w) = field::partial(&log, xk, xsig, f64::NEG_INFINITY, f64::INFINITY) {
        doubts.push(w);
    }
    if let Some(w) = field::doubt(&log, &[xk.as_str(), yk.as_str()]) {
        doubts.push(w);
    }
    let mut checks = vec![];
    for (title, v, lim) in [("Cross-track worst", worst, &cross), ("Cross-track RMS", rms, &rms_max)] {
        let Some(q) = lim else { continue };
        let text = format!("{} against at most {}, margin {} (n = {n})", q.show(v), q.show(q.si), q.show(q.si - v));
        checks.push(field::make(title, field::over(v, q.si), &doubts, text, Some((q.user(v), q.user(q.si), q.user(q.si - v), q.unit.as_str()))));
    }
    let q: &Q = &end_max;
    if !reached {
        checks.push(Check::new("End-point error", Res::Not, format!("the log ends before the end of the path, so it is not known whether the robot reached it: the nearest logged point is {} from the end, the last one {}", q.show(closest_end), q.show(last_end))));
    } else {
        let mut d: Vec<String> = doubts.iter().filter(|x| !x.starts_with("the log does not begin at the start")).cloned().collect();
        if !began {
            d.push("the log does not begin at the start of the path".into());
        }
        let text = format!("the last logged point is {} from the end of the path, at most {} allowed, margin {}", q.show(last_end), q.show(q.si), q.show(q.si - last_end));
        checks.push(field::make("End-point error", field::over(last_end, q.si), &d, text, Some((q.user(last_end), q.user(q.si), q.user(q.si - last_end), q.unit.as_str()))));
    }
    let notes = vec![
        format!("log {file}; plan with {} corners, {} long; {n} logged points", pts.len(), end_max.show(total)),
        format!("the log gets {} of the way along the plan (by the nearest point of each logged point)", field::pct(along / total * 100.)),
        "cross-track error is the distance to the nearest point of the planned lines, as a size; end-point error is the last logged point to the last corner".to_string(),
        "--end-max is also how near the log must come to the first and last corner for the log to cover the plan".to_string(),
    ];
    let extra = json!({"file": file, "plan": plan_file, "samples": n, "unit": end_max.unit, "cross_track_worst": end_max.user(worst), "cross_track_rms": end_max.user(rms), "end_point_error": end_max.user(last_end), "closest_to_end": end_max.user(closest_end), "plan_length": end_max.user(total), "along_fraction": along / total, "reaches_end": reached, "begins_at_start": began});
    Ok(calc::show("Path tracking", &notes, &checks, extra, a.has("--json")))
}
