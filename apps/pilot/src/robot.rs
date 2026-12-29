//! `pilot robot POINTS.csv --unit mm --ap-max 0.5 mm --rp-max 0.1 mm` (row 167): the position accuracy and repeatability of a
//! robot from measured points, in the way of ISO 9283. THE STANDARD WAS NOT OPENED: this is how I remember it.
//!
//! For one commanded position, the robot is sent to it n times and the position reached is measured each time (x, y, z).
//! Position accuracy AP = the distance from the commanded position to the mean of the measured points.
//! Position repeatability RP = lbar + 3 S, where l_j is the distance of measured point j from the mean point, lbar is the mean of
//! the l_j and S = sqrt(sum (l_j - lbar)^2 / (n - 1)). The standard uses 30 repeats as I recall it; I judge from at least 30
//! (my own choice for the default, changeable with --min-repeats down to 5): with fewer, nothing PASSES. Only the position is
//! here, not the orientation, and not the path. Each pose in the file is judged on its own: one pose does not speak for the
//! whole work space.
//!
//! The file has a heading and the columns cx, cy, cz (the commanded position), x, y, z (the measured position) and, when
//! there are several poses, pose (a number that names the pose). A column name may carry its unit in brackets: "x (mm)".

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot robot POINTS.csv --unit mm [--ap-max 0.5 mm] [--rp-max 0.1 mm] [--min-repeats 30] [--json]
  POINTS.csv: a heading line and one row for each measured repeat: [pose,] cx, cy, cz (commanded), x, y, z (measured).
  --unit: the unit of the file (mm, m, in, um). AP = distance from the command to the mean of the measured points. RP = mean
  distance from the mean point + 3 standard deviations of it (n - 1), as I recall ISO 9283; the standard was not opened.
  A pose is judged from at least 30 repeats (my choice, as I recall the standard's 30; --min-repeats changes it, 5 at least);
  with fewer a limit that is met is Not checked, a limit that is broken is still FAIL. Position only, not orientation.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn to_m(unit: &str) -> Result<f64, String> {
    match unit.trim().to_lowercase().as_str() {
        "mm" => Ok(1e-3),
        "m" => Ok(1.),
        "in" | "inch" | "inches" => Ok(0.0254),
        "um" | "µm" => Ok(1e-6),
        u => Err(format!("the unit \"{u}\" is not known: mm, m, in or um")),
    }
}

fn limit(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    if u.is_empty() {
        return Err(format!("\"{}\" has no unit. Write mm, m, in or um", s.trim()));
    }
    if !(v > 0.) {
        return Err(format!("\"{}\": a limit is above 0", s.trim()));
    }
    Ok(v * to_m(&u)?)
}

fn column(name: &str) -> String {
    let n = name.to_lowercase();
    let n = n.split(['(', '[']).next().unwrap_or("").trim().replace(' ', "_");
    n
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut file, mut unit, mut ap, mut rp, mut min, mut json) = (None, None, None, None, 30usize, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--unit" => unit = Some(val()?.clone()),
            "--ap-max" => ap = Some(limit(val()?)?),
            "--rp-max" => rp = Some(limit(val()?)?),
            "--min-repeats" => {
                min = calc::number(val()?).filter(|n| n.fract() == 0. && *n >= 5.).ok_or("--min-repeats is a whole number, 5 or more")? as usize;
            }
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ if file.is_some() => return Err("want one file of points".into()),
            _ => file = Some(a.clone()),
        }
    }
    let file = file.ok_or("robot needs a file of measured points")?;
    let unit = unit.ok_or("say the unit of the file: --unit mm (or m, in, um)")?;
    let per = to_m(&unit)?;
    if ap.is_none() && rp.is_none() {
        return Err("give a limit: --ap-max and/or --rp-max, each with its unit".into());
    }
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = calc::table(&text).map_err(|e| format!("{file}: {e}"))?;
    let head = t.head.clone().ok_or_else(|| format!("{file}: the file needs a heading line naming the columns: pose (when there are several), cx, cy, cz, x, y, z"))?;
    let names: Vec<String> = head.iter().map(|h| column(h)).collect();
    // A heading that names a unit is believed, and it has to be the one that was said.
    for h in &head {
        let Some((_, u)) = h.split_once(['(', '[']) else { continue };
        let u = u.trim_end_matches([')', ']']);
        if to_m(u).map_err(|e| format!("{file}: the column \"{h}\": {e}"))? != per {
            return Err(format!("{file}: the column \"{h}\" is in {u}, and --unit says {unit}"));
        }
    }
    let find = |n: &str| names.iter().position(|x| x == n);
    let mut idx = [0usize; 6];
    for (k, n) in ["cx", "cy", "cz", "x", "y", "z"].iter().enumerate() {
        idx[k] = find(n).ok_or_else(|| format!("{file}: no column {n}. The columns are named: {}", head.join(", ")))?;
    }
    let pose_col = find("pose");
    if t.rows.is_empty() {
        return Err(format!("{file}: no rows"));
    }
    // Rows for each pose, in the order the poses first appear.
    let mut poses: Vec<(f64, Vec<(usize, [f64; 6])>)> = vec![];
    for (r, line) in t.rows.iter().zip(&t.at) {
        let id = pose_col.map_or(1., |c| r[c]);
        let row = [r[idx[0]], r[idx[1]], r[idx[2]], r[idx[3]], r[idx[4]], r[idx[5]]];
        match poses.iter_mut().find(|p| p.0 == id) {
            Some(p) => p.1.push((*line, row)),
            None => poses.push((id, vec![(*line, row)])),
        }
    }
    let mut notes = vec![
        format!("{} pose(s) in the file; each is judged on its own", poses.len()),
        format!("a pose is judged from at least {min} repeats (my choice; ISO 9283 asks for 30 as I recall it, the standard was NOT opened)"),
        "AP = distance from the command to the mean of the measured points; RP = mean distance from the mean point + 3 S with n - 1; position only".to_string(),
    ];
    if poses.len() == 1 {
        notes.push("only 1 pose: it does not speak for the whole work space".into());
    }
    let mut checks = vec![];
    let mut results = vec![];
    for (id, rows) in &poses {
        let c0 = rows[0].1;
        if let Some((line, _)) = rows.iter().find(|(_, r)| r[..3] != c0[..3]) {
            return Err(format!("{file}: line {line}: the commanded position changes inside pose {}. A pose has one command; give each commanded position its own pose number", num(*id)));
        }
        let n = rows.len();
        let mean = [0, 1, 2].map(|k| rows.iter().map(|r| r.1[3 + k]).sum::<f64>() / n as f64);
        let dist = |p: [f64; 3], q: [f64; 3]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        let apv = dist(mean, [c0[0], c0[1], c0[2]]);
        let l: Vec<f64> = rows.iter().map(|r| dist([r.1[3], r.1[4], r.1[5]], mean)).collect();
        let lbar = l.iter().sum::<f64>() / n as f64;
        let rpv = if n >= 2 { Some(lbar + 3. * (l.iter().map(|x| (x - lbar).powi(2)).sum::<f64>() / (n as f64 - 1.)).sqrt()) } else { None };
        let few = n < min;
        // Every measured point is the command to the last digit: that is the command, and not a measurement.
        let same = rows.iter().all(|(_, r)| r[..3] == r[3..]);
        let (l_all, size) = (l.clone(), mean.iter().fold(1e-9, |m: f64, x| m.max(x.abs())));
        let name = if poses.len() > 1 { format!(" of pose {}", num(*id)) } else { String::new() };
        for (title, val, lim) in [("Accuracy AP", Some(apv), ap), ("Repeatability RP", rpv, rp)] {
            let Some(lim) = lim else { continue };
            let title = format!("{title}{name}");
            let Some(val) = val else {
                checks.push(Check::new(&title, Res::Not, "one repeat has no spread"));
                continue;
            };
            let (v, l) = (val, lim / per);
            let over = v > l + 1e-9 * l;
            let c = if over {
                Check::new(&title, Res::Fail, format!("{} {unit} against at most {} {unit}, {} {unit} beyond (n = {n})", num(v), num(l), num(v - l)))
            } else if title.starts_with("Repeat") && l_all.iter().all(|x| *x <= 1e-12 * size) {
                Check::new(&title, Res::Not, format!("all {n} repeats read exactly the same place. A robot has some spread: the instrument may be too coarse, or one reading was copied"))
            } else if same {
                Check::new(&title, Res::Not, "every measured point is exactly the commanded one, so it looks like the command and not a measurement")
            } else if few {
                Check::new(&title, Res::Not, format!("{n} repeats are fewer than the {min} that a pose is judged from; the value {} {unit} is under the limit {} {unit} but is not enough to say PASS", num(v), num(l)))
            } else if t.cut {
                Check::new(&title, Res::Not, format!("the file ends with no line end, so its last row was not used and may be cut; with the rows that were read {} {unit} is under {} {unit}", num(v), num(l)))
            } else {
                Check::new(&title, Res::Pass, format!("{} {unit} against at most {} {unit}, {} {unit} to spare (n = {n})", num(v), num(l), num(l - v)))
            };
            checks.push(c.numbers(v, l, l - v, &unit));
        }
        results.push(serde_json::json!({"pose": id, "repeats": n, "ap": apv, "rp": rpv, "mean": mean}));
    }
    let extra = serde_json::json!({"file": file, "unit": unit, "min_repeats": min, "standard_opened": false, "poses": results, "cut": t.cut});
    Ok(calc::show("Position accuracy and repeatability", &notes, &checks, extra, json))
}
