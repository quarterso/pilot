//! `pilot margins SWEEP.csv --open-loop --gm-min 6 --pm-min 45` (row 156): gain and phase margin of a measured OPEN loop.
//!
//! The file has frequency, gain in dB and phase in degrees of the open loop (the loop opened at one point, the signal that
//! goes round it). The file or the command must say so: a comment line "# open loop" in the file, or --open-loop. A closed-loop
//! sweep has no such margins, so nothing is assumed.
//!
//! Phase margin = 180 + phase at each crossing of 0 dB, taken to -180..180. Gain margin = minus the gain (dB) at each frequency
//! where the phase is -180 (or -180 plus a whole turn). Crossings are found by a straight line between the two points that
//! bracket them, in log frequency. The phase is unwrapped first. With several crossings the worst counts and each is named.

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot margins SWEEP.csv [--open-loop] [--gm-min DB] [--pm-min DEG] [--max-step DECADES] [--json]
  gain and phase margin of a measured OPEN loop. SWEEP.csv: frequency, gain in dB, phase in degrees (a heading line is
  optional; if there is one, the gain must say dB and the phase must not say rad). The file must say it is the open loop
  (a line \"# open loop\") or you say --open-loop; a closed-loop sweep has no margins and nothing is assumed.
  Crossings are bracketed and interpolated in log frequency. Phase wraps are removed. Several crossings: the worst counts and
  all are named. No crossing in the sweep is Not checked (the margin is not infinite, it is not known). A step wider than
  --max-step decades (default 0.25), or a phase that moves more than 150 deg in one step, is a hole: a crossing in it is Not
  checked and no limit passes over it. A file whose last line has no line end is cut: its last row is not used and nothing PASSES.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Cross {
    f: f64,
    /// The margin; None when the step that brackets the crossing is too wide to say.
    margin: Option<f64>,
    why: String,
}

fn wrap(x: f64) -> f64 {
    let r = (x + 180.).rem_euclid(360.) - 180.;
    if r == -180. { 180. } else { r }
}

fn tol(limit: f64) -> f64 {
    1e-9 * limit.abs().max(1.)
}

fn judge(name: &str, unit: &str, crosses: &[Cross], limit: Option<f64>, holes: &[String], cut: bool, none: &str) -> Option<Check> {
    let limit = limit?;
    let named = crosses.iter().map(|c| match c.margin {
        Some(m) => format!("{} {unit} at {}", num(m), num(c.f)),
        None => format!("not known at {} ({})", num(c.f), c.why),
    }).collect::<Vec<_>>().join("; ");
    let worst = crosses.iter().filter_map(|c| c.margin.map(|m| (m, c.f))).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((m, f)) = worst.filter(|w| w.0 < limit - tol(limit)) {
        return Some(Check::new(name, Res::Fail, format!("worst {} {unit} at {} is below {} {unit} by {} ({} crossing(s): {named})", num(m), num(f), num(limit), num(limit - m), crosses.len())).numbers(m, limit, m - limit, unit));
    }
    let mut why = vec![];
    if crosses.is_empty() {
        why.push(none.to_string());
    }
    for c in crosses.iter().filter(|c| c.margin.is_none()) {
        why.push(format!("the crossing at {} is in a step that is too wide: {}", num(c.f), c.why));
    }
    why.extend(holes.iter().cloned());
    if cut {
        why.push("the file ends with no line end, so its last row was not used and may be cut".into());
    }
    if !why.is_empty() {
        let mut c = Check::new(name, Res::Not, why.join("; "));
        if let Some((m, f)) = worst {
            c.text += &format!(". What is known: {} {unit} at {} ({named})", num(m), num(f));
        }
        return Some(c);
    }
    let (m, f) = worst?;
    Some(Check::new(name, Res::Pass, format!("worst {} {unit} at {}, limit {} {unit}, {} to spare ({} crossing(s): {named})", num(m), num(f), num(limit), num(m - limit), crosses.len())).numbers(m, limit, m - limit, unit))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut file, mut open, mut json, mut gm, mut pm, mut step) = (None, false, false, None, None, 0.25);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--open-loop" => open = true,
            "--json" => json = true,
            "--gm-min" => gm = Some(calc::plain(val()?, "db")?),
            "--pm-min" => pm = Some(calc::plain(val()?, "deg")?),
            "--max-step" => step = calc::number(val()?).filter(|s| *s > 0.).ok_or("--max-step is a number of decades above 0")?,
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ if file.is_some() => return Err("want one sweep file".into()),
            _ => file = Some(a.clone()),
        }
    }
    let file = file.ok_or("margins needs a sweep file")?;
    if gm.is_none() && pm.is_none() {
        return Err("give a limit to hold the margins against: --gm-min DB and/or --pm-min DEG".into());
    }
    if gm.is_some_and(|x| !(x > 0.)) || pm.is_some_and(|x| !(x > 0. && x <= 180.)) {
        return Err("a limit is above 0 (and a phase margin at most 180 deg): a loop with a margin below 0 is not stable".into());
    }
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = calc::table(&text).map_err(|e| format!("{file}: {e}"))?;
    if t.rows.is_empty() {
        return Err(format!("{file}: the file has no rows{}", if t.cut { " that end with a line end (the last line may be cut)" } else { "" }));
    }
    let said = |w: &str| t.comments.iter().any(|c| { let c = c.to_lowercase(); c.contains(w) });
    if said("closed loop") || said("closed-loop") {
        return Err(format!("{file} says it is a closed-loop sweep; margins need the open loop"));
    }
    if !open && !said("open loop") && !said("open-loop") && !said("loop: open") {
        return Err(format!("{file} does not say it is the open loop. Add the line \"# open loop\" to the file or use --open-loop; a closed-loop sweep has no gain or phase margin and nothing is assumed"));
    }
    let head = t.head.clone().unwrap_or_default();
    if let Some(h) = &t.head {
        if h.len() != 3 {
            return Err(format!("{file}: want 3 columns (frequency, gain in dB, phase in degrees), the heading has {}", h.len()));
        }
        let g = h[1].to_lowercase();
        if !g.contains("db") {
            return Err(format!("{file}: the gain column \"{}\" does not say dB. Convert to dB first", h[1]));
        }
        let p = h[2].to_lowercase();
        if p.contains("rad") && !p.contains("deg") {
            return Err(format!("{file}: the phase column \"{}\" is in radians. Convert to degrees first", h[2]));
        }
    } else if t.rows.first().is_some_and(|r| r.len() != 3) {
        return Err(format!("{file}: want 3 columns (frequency, gain in dB, phase in degrees), found {}", t.rows[0].len()));
    }
    let n = t.rows.len();
    let f: Vec<f64> = t.rows.iter().map(|r| r[0]).collect();
    let g: Vec<f64> = t.rows.iter().map(|r| r[1]).collect();
    let raw: Vec<f64> = t.rows.iter().map(|r| r[2]).collect();
    for i in 0..n {
        if !(f[i] > 0.) {
            return Err(format!("{file}: line {}: the frequency is above 0 (log frequency)", t.at[i]));
        }
        if i > 0 && !(f[i] > f[i - 1]) {
            return Err(format!("{file}: line {}: the frequency does not rise ({} after {}). Sort the sweep and give each frequency once", t.at[i], num(f[i]), num(f[i - 1])));
        }
    }
    let mut p = raw.clone();
    for i in 1..n {
        let d = raw[i] - raw[i - 1];
        p[i] = p[i - 1] + (d - 360. * (d / 360.).round());
    }
    // Where the sweep stops matters: past its end the gain may still have to come down.
    let last = g[n - 1];
    let (mut gm_end, mut pm_end) = (None, None);
    if last > 0. {
        pm_end = Some(format!("the sweep stops at {} with the gain still above 0 dB ({} dB), so its last crossing is not in it", num(f[n - 1]), num(last)));
    }
    // Before its start too: a gain that is under 0 dB at the first point came down through 0 dB there, or never was above it.
    let pm_start = (g[0] < 0.).then(|| format!("the sweep begins at {} with the gain already under 0 dB ({} dB), so a crossing below that frequency is not in it", num(f[0]), num(g[0])));
    if let Some(l) = gm.filter(|l| last > -*l) {
        gm_end = Some(format!("the sweep stops at {} with the gain at {} dB, above -{} dB, so a crossing of -180 deg past its end could break the limit", num(f[n - 1]), num(last), num(l)));
    }
    // A step is a hole when it is wide in frequency or the phase moves so far that the wrap cannot be told.
    let mut wide = vec![false; n.saturating_sub(1)];
    let mut holes = vec![];
    for i in 0..n.saturating_sub(1) {
        let dec = (f[i + 1] / f[i]).log10();
        let dp = (p[i + 1] - p[i]).abs();
        let mut why = vec![];
        if dec > step + 1e-9 {
            why.push(format!("{} decades wide, more than {}", num(dec), num(step)));
        }
        if dp > 150. {
            why.push(format!("the phase moves {} deg in one step, so a wrap cannot be told from a fall", num(dp)));
        }
        if !why.is_empty() {
            wide[i] = true;
            holes.push(format!("hole between {} and {}: {}", num(f[i]), num(f[i + 1]), why.join(", ")));
        }
    }
    let at = |i: usize, frac: f64| f[i] * (f[i + 1] / f[i]).powf(frac);
    let (mut gain_x, mut phase_x): (Vec<Cross>, Vec<Cross>) = (vec![], vec![]);
    let put = |v: &mut Vec<Cross>, c: Cross| {
        if !v.iter().any(|o| (o.f - c.f).abs() <= 1e-12 * c.f.abs()) {
            v.push(c);
        }
    };
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (g[i], g[i + 1]);
        if (a <= 0. && b >= 0.) || (a >= 0. && b <= 0.) {
            let frac = if b == a { 0. } else { (0. - a) / (b - a) };
            let c = if wide[i] {
                Cross { f: at(i, frac), margin: None, why: holes.iter().find(|h| h.contains(&format!("between {} and", num(f[i])))).cloned().unwrap_or_default() }
            } else {
                Cross { f: at(i, frac), margin: Some(wrap(180. + p[i] + frac * (p[i + 1] - p[i]))), why: String::new() }
            };
            put(&mut gain_x, c);
        }
        let (lo, hi) = (p[i].min(p[i + 1]), p[i].max(p[i + 1]));
        let (k0, k1) = (((lo + 180.) / 360.).ceil() as i64, ((hi + 180.) / 360.).floor() as i64);
        for k in k0..=k1 {
            let tgt = -180. + 360. * k as f64;
            let frac = if p[i + 1] == p[i] { 0. } else { (tgt - p[i]) / (p[i + 1] - p[i]) };
            let c = if wide[i] {
                Cross { f: at(i, frac), margin: None, why: holes.iter().find(|h| h.contains(&format!("between {} and", num(f[i])))).cloned().unwrap_or_default() }
            } else {
                Cross { f: at(i, frac), margin: Some(-(g[i] + frac * (g[i + 1] - g[i]))), why: String::new() }
            };
            put(&mut phase_x, c);
        }
    }
    let mut notes = vec![
        "loop: open (as stated)".to_string(),
        format!("{n} points, frequency {} to {}{}", num(f[0]), num(f[n - 1]), head.first().map_or(String::new(), |h| format!(" ({h})"))),
        "a crossing is found by a straight line in log frequency between the two points around it".to_string(),
    ];
    if n < 2 {
        notes.push("a sweep of one point has no crossing".into());
    }
    let with = |end: Option<String>| holes.iter().cloned().chain(end).collect::<Vec<_>>();
    let mut checks = vec![];
    checks.extend(judge("Gain margin", "dB", &phase_x, gm, &with(gm_end), t.cut, "the phase never reaches -180 deg in the sweep, so the gain margin is not known (it is not infinite)"));
    let mut pm_holes = with(pm_end);
    pm_holes.extend(pm_start);
    checks.extend(judge("Phase margin", "deg", &gain_x, pm, &pm_holes, t.cut, "the gain never crosses 0 dB in the sweep, so the phase margin is not known (it is not infinite)"));
    if gm.is_none() {
        notes.push(format!("gain margin: no limit given; crossings: {}", phase_x.iter().map(|c| format!("{} dB at {}", c.margin.map_or("?".into(), num), num(c.f))).collect::<Vec<_>>().join("; ")));
    }
    if pm.is_none() {
        notes.push(format!("phase margin: no limit given; crossings: {}", gain_x.iter().map(|c| format!("{} deg at {}", c.margin.map_or("?".into(), num), num(c.f))).collect::<Vec<_>>().join("; ")));
    }
    let list = |v: &[Cross]| v.iter().map(|c| serde_json::json!({"frequency": c.f, "margin": c.margin, "why_not": c.why})).collect::<Vec<_>>();
    let extra = serde_json::json!({"file": file, "loop": "open", "points": n, "max_step_decades": step, "cut": t.cut, "holes": holes, "gain_crossings_0db": list(&gain_x), "phase_crossings_180": list(&phase_x)});
    Ok(calc::show("Gain and phase margin of the open loop", &notes, &checks, extra, json))
}
