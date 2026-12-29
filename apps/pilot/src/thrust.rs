//! `pilot thrust STAND.csv --x "throttle (%)" --y "thrust (N)" --tolerance 0.5 N` (row 66): a curve through the points of a
//! thrust stand test (thrust against throttle, motor speed or current; any y against any x), with the residuals and the range
//! where the curve holds. No value outside the measured range is ever given.
//!
//! The file is a table with a heading, one row for each point (CSV; comma, semicolon or tab; every cell a number). The unit of
//! each column is in its heading ("thrust (N)") or --x-unit / --y-unit; never guessed, and a heading and a flag that differ are
//! refused. The curve is one of --model line (a + b x), parabola (a + b x + c x^2, the default, printed) or power (a x^b, which
//! needs x above 0), fitted by least squares with the `fit` part of this workspace, which also gives the 95 % interval of each
//! number (an estimate, only for independent errors of one size) and any doubt it has about the kind of curve.
//! The residual of a point is the measured y minus the curve. --tolerance (a y of the same unit, or a percent of the largest
//! size of y measured) says how far a point may be from the curve: the check PASSES when every point is within it (exactly at
//! it passes) and FAILS when one is beyond. The range where the curve holds is the longest stretch of points, in the order of x,
//! that are all within the tolerance; when every point is, it is the measured range. --at X gives the curve's y at an x, only
//! inside that range: outside it the answer is Not checked, never a value. Fewer than 6 points, or fewer than the numbers of the
//! curve plus 3, or a file that may be cut, is Not checked.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Q, U};
use serde_json::json;

pub const HELP: &str = "pilot thrust STAND.csv --x COLUMN --y COLUMN --tolerance 0.5 N [--model parabola|line|power] [--x-unit %] [--y-unit N] [--at 60 %]... [--json]
  fits a curve y(x) to a stand test (thrust against throttle, speed or current): the numbers with their 95 % intervals, the residual of every point, and the range where the curve holds (the points within --tolerance); --at X gives y only inside that range. Units in the headings or on the command line, never guessed. --tolerance is a y of the same unit or a percent of the largest y. Fewer than 6 points is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn column(head: &[String], want: &str, file: &str) -> Result<usize, String> {
    head.iter()
        .position(|h| h.trim() == want.trim())
        .or_else(|| head.iter().position(|h| field::strip_unit(h).0.eq_ignore_ascii_case(want.trim())))
        .ok_or_else(|| format!("{file}: no column {want}. The columns are named: {}", head.join(", ")))
}

fn unit_of(head: &str, said: Option<&str>, flag: &str, file: &str) -> Result<U, String> {
    let h = field::strip_unit(head).1.filter(|u| !u.is_empty());
    match (h, said) {
        (Some(h), Some(s)) if !field::agree(&field::unit_any(&h), &field::unit_any(s)) => Err(format!("{file}: the heading \"{head}\" says {h} and {flag} says {s}: different units, so nothing is judged")),
        (Some(h), _) => Ok(field::unit_any(&h)),
        (None, Some(s)) => Ok(field::unit_any(s)),
        (None, None) => Err(format!("{file}: the unit of \"{head}\" is not stated. Put it in the heading, such as \"{head} (N)\", or write {flag}")),
    }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--x", "--y", "--x-unit", "--y-unit", "--tolerance", "--model", "--at"], &["--json"])?;
    let file = a.file("thrust needs a file of stand test points")?.to_string();
    let (xn, yn) = (a.one("--x")?.ok_or("say the column of x (throttle, speed or current): --x COLUMN")?, a.one("--y")?.ok_or("say the column of y (thrust): --y COLUMN")?);
    let tol_text = a.one("--tolerance")?.ok_or("give the tolerance: how far a point may be from the curve, --tolerance 0.5 N (or a percent of the largest y, --tolerance 2 %)")?;
    let tol = field::positive(field::qty_any(tol_text, "--tolerance")?, "--tolerance")?;
    let model_name = a.one("--model")?.unwrap_or("parabola");
    let wanted = match model_name.to_lowercase().as_str() {
        "line" => "Line",
        "parabola" => "Parabola",
        "power" => "Power",
        o => return Err(format!("--model {o} is not line, parabola or power")),
    };
    let model = quarter_fit::MODELS.iter().find(|m| m.name == wanted).ok_or("the curve is not in the fit part")?;
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = calc::table(&text).map_err(|e| format!("{file}: {e}"))?;
    if t.rows.is_empty() {
        return Err(format!("{file}: no rows"));
    }
    let head = t.head.clone().ok_or_else(|| format!("{file}: the file needs a heading line naming the columns, with their units"))?;
    let (ix, iy) = (column(&head, xn, &file)?, column(&head, yn, &file)?);
    if ix == iy {
        return Err("--x and --y are the same column".into());
    }
    let xu = unit_of(&head[ix], a.one("--x-unit")?, "--x-unit", &file)?;
    let yu = unit_of(&head[iy], a.one("--y-unit")?, "--y-unit", &file)?;
    let xs: Vec<f64> = t.rows.iter().map(|r| r[ix]).collect();
    let ys: Vec<f64> = t.rows.iter().map(|r| r[iy]).collect();
    if model.name == "Power" {
        if let Some(i) = xs.iter().position(|x| *x <= 0.) {
            return Err(format!("{file}: line {}: the power curve needs x above 0, and x is {}", t.at[i], num(xs[i])));
        }
    }
    let biggest = ys.iter().map(|y| y.abs()).fold(0., f64::max);
    // The tolerance in the unit of y.
    let tol_y = if tol.dim == Some(field::Dim::Ratio) {
        tol.si * biggest
    } else if field::same_kind(&tol.as_u(), &yu) {
        tol.si / yu.per
    } else {
        return Err(format!("--tolerance is in {}, but y is in {}: write it in the unit of y, or as a percent", tol.unit, yu.text));
    };
    let ats: Vec<(Q, f64)> = a
        .all("--at")
        .into_iter()
        .map(|s| {
            let q = field::qty_any(s, "--at")?;
            if !field::same_kind(&q.as_u(), &xu) {
                return Err(format!("--at {s} is in {}, but x is in {}", q.unit, xu.text));
            }
            let v = q.si / xu.per;
            Ok((q, v))
        })
        .collect::<Result<_, String>>()?;
    let n = xs.len();
    let k = model.numbers.len();
    let mut doubts: Vec<String> = vec![];
    if t.cut {
        doubts.push("the file ends with no line end, so its last row was not read and may be cut".into());
    }
    // A curve goes through the middle of the points at as many places as it has numbers, whatever the thrust does in between.
    let places = (0..n).filter(|i| !xs[..*i].contains(&xs[*i])).count();
    if places <= k {
        doubts.push(format!("the points stand at {places} different x only, and a curve of {k} numbers goes through any {k}: measure at more"));
    }
    if n < 6 || n < k + 3 {
        doubts.push(format!("only {n} points: at least 6, and the {k} numbers of the curve plus 3, are needed"));
    }
    let mut notes = vec![
        format!("{file}: {n} points; x = \"{}\" in {}, y = \"{}\" in {}", head[ix], xu.text, head[iy], yu.text),
        format!("curve: {} ({}){}", model.name, model.formula, if a.one("--model")?.is_some() { "" } else { " (the default: --model changes it)" }),
        format!("tolerance: {} {} of y{}", num(tol_y), yu.text, if tol.dim == Some(field::Dim::Ratio) { format!(" ({} of the largest y measured, {})", tol.unit, num(biggest)) } else { String::new() }),
    ];
    if n < 6 || n < k + 3 {
        let c = Check::new("Curve fit", Res::Not, format!("only {n} points: the curve is not fitted"));
        return Ok(calc::show("Thrust curve", &notes, &[c], json!({"file": file, "points": n}), a.has("--json")));
    }
    let f = quarter_fit::fit(model, &xs, &ys, None).map_err(|e| format!("{file}: {e}"))?;
    let at_x = |x: f64| model.value(&f.numbers, x);
    let nums: Vec<String> = model.numbers.iter().zip(f.numbers.iter().zip(&f.within)).map(|(n, (v, w))| format!("{n} = {} ± {}", num(*v), num(*w))).collect();
    notes.push(format!("numbers: {} ({})", nums.join(", "), model.plus_minus()));
    notes.push(format!("R² {}; the standard deviation of the residuals is {} {}", f.r_squared(), num(f.off), yu.text));
    for d in &f.doubts {
        notes.push(format!("doubt: {d}"));
    }
    // The residual of each point.
    let res: Vec<f64> = xs.iter().zip(&ys).map(|(x, y)| y - at_x(*x)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|p, q| xs[*p].total_cmp(&xs[*q]));
    let within = |i: usize| !field::over(res[i].abs(), tol_y);
    for i in &order {
        notes.push(format!("line {}: x {} {}, measured {} {}, curve {}, residual {} {}{}", t.at[*i], num(xs[*i]), xu.text, num(ys[*i]), yu.text, num(at_x(xs[*i])), num(res[*i]), yu.text, if within(*i) { "" } else { "  <- beyond the tolerance" }));
    }
    // The longest stretch of points within the tolerance, in the order of x.
    let (mut best, mut cur): ((usize, usize), (usize, usize)) = ((0, 0), (0, 0));
    for (pos, i) in order.iter().enumerate() {
        if within(*i) {
            if cur.1 == 0 || pos != cur.0 + cur.1 {
                cur = (pos, 1);
            } else {
                cur.1 += 1;
            }
            if cur.1 > best.1 {
                best = cur;
            }
        } else {
            cur = (0, 0);
        }
    }
    let holds: Option<(f64, f64)> = (best.1 > 0).then(|| (xs[order[best.0]], xs[order[best.0 + best.1 - 1]]));
    let (lo, hi) = (xs[order[0]], xs[order[n - 1]]);
    let beyond: Vec<usize> = (0..n).filter(|i| !within(*i)).collect();
    let worst = res.iter().map(|r| r.abs()).fold(0., f64::max);
    let mut checks = vec![];
    let range = match holds {
        Some((a, b)) if a == lo && b == hi => format!("the curve holds over the whole measured range, {} to {} {}", num(a), num(b), xu.text),
        Some((a, b)) => format!("the curve holds from x {} to {} {} (the measured range is {} to {} {})", num(a), num(b), xu.text, num(lo), num(hi), xu.text),
        None => "there is no stretch of points within the tolerance: the curve holds nowhere".to_string(),
    };
    let beyond_lines = beyond.iter().map(|i| t.at[*i].to_string()).collect::<Vec<_>>().join(", ");
    let text = format!("worst residual {} {} against a tolerance of {} {}, margin {} {}; {range}{}", num(worst), yu.text, num(tol_y), yu.text, num(tol_y - worst), yu.text, if beyond.is_empty() { String::new() } else { format!("; beyond it: line(s) {beyond_lines}") });
    checks.push(field::make("Curve within tolerance", !beyond.is_empty(), &doubts, text, Some((worst, tol_y, tol_y - worst, yu.text.as_str()))));
    let mut values = vec![];
    for (q, x) in &ats {
        let name = format!("Value at x = {}", q.show(q.si));
        match holds {
            Some((a, b)) if *x >= a && *x <= b => {
                let y = at_x(*x);
                values.push(json!({"x": x, "y": y, "x_unit": xu.text, "y_unit": yu.text}));
                let c = Check::new(&name, if doubts.is_empty() { Res::Pass } else { Res::Not }, format!("y = {} {} (inside the range {} to {} {} where the curve holds; it is the curve, with residuals of up to {} {} at the measured points)", num(y), yu.text, num(a), num(b), xu.text, num(worst), yu.text));
                checks.push(c);
            }
            Some((a, b)) => checks.push(Check::new(&name, Res::Not, format!("x {} {} is outside the range {} to {} {} where the curve holds: no value is given outside the measured range", num(*x), xu.text, num(a), num(b), xu.text))),
            None => checks.push(Check::new(&name, Res::Not, "the curve holds nowhere, so no value is given".to_string())),
        }
    }
    notes.push("a curve is a description of these points: it is not given outside the measured range, and says nothing of another propeller, battery, air density or temperature than the test had".to_string());
    let points: Vec<_> = order.iter().map(|i| json!({"line": t.at[*i], "x": xs[*i], "y": ys[*i], "curve": at_x(xs[*i]), "residual": res[*i], "within": within(*i)})).collect();
    let extra = json!({"file": file, "model": model.name, "formula": model.formula, "numbers": model.numbers.iter().zip(&f.numbers).map(|(n, v)| json!({"name": n, "value": v})).collect::<Vec<_>>(), "intervals_95": f.within, "r_squared": f.explained, "residual_sd": f.off, "x_unit": xu.text, "y_unit": yu.text, "tolerance": tol_y, "holds_from": holds.map(|h| h.0), "holds_to": holds.map(|h| h.1), "measured_from": lo, "measured_to": hi, "points": points, "values": values, "fit_doubts": f.doubts});
    Ok(calc::show("Thrust curve", &notes, &checks, extra, a.has("--json")))
}
