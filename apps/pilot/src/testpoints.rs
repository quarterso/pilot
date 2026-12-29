//! `pilot testpoints PLAN.txt --record RECORD.txt` (row 33): the test-point matrix of a flight test campaign. Which points were planned,
//! which were flown, which are missing.
//!
//! ```text
//! # plan.txt (made up). The axes are the ones of the Tolerance line; every point gives every axis.
//! Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m
//! Point: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m
//! Point: B | speed 30 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m
//! End: 2
//!
//! # record.txt (made up). What was flown, typed, or in the log of a flight.
//! Flown: f1 | speed 20.5 m/s | altitude 510 m | weight 1195 kg | cg 0.25 m
//! Flight: f2 | log flight2.csv | speed IAS | altitude alt | weight 1190 kg | cg 0.248 m | hold 10 s
//! End: 2
//! ```
//! Axes: speed, altitude, weight (a mass: kg, g, lb, oz) and cg (a length from a datum that you name and keep). Tolerances are typed and
//! the same for every point; a point is flown when every axis is within its tolerance (exactly at it is within). A `Flown` line is a
//! typed record of a point as it was flown. A `Flight` line says the log of a flight: its weight and cg are typed (a log does not hold
//! them), its speed and altitude are the columns named (the unit is in the heading, a speed and a length), and the point counts as flown
//! when the log has a stretch of at least `hold` in which both are within their tolerances of the point (from the first to the last
//! sample of the stretch; a gap of more than three usual steps ends it). A plan with no speed or altitude axis cannot use a log.
//! A point that no record flew is FAIL, and the nearest flown point is named with what is off. If any log of the record has a gap or may be
//! cut, a point that is missing may lie in it, and is Not checked instead. Points flown that are not in the plan are listed. The two
//! files end with `End: N`, which counts the points or the records: a file that lacks it may be cut and is refused. A log named in a
//! Flight line is found beside the record file. Values are shown in m/s, m and kg.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot testpoints PLAN.txt --record RECORD.txt [--json]
  PLAN.txt: `Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m`, then `Point: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m` for each planned point, and `End: N`. RECORD.txt: `Flown: f1 | speed 20.5 m/s | altitude 510 m | weight 1195 kg | cg 0.25 m` (typed) or `Flight: f2 | log flight2.csv | speed IAS | altitude alt | weight 1190 kg | cg 0.248 m | hold 10 s` (the speed and altitude from the log, held for the time you type), and `End: N`. A point is flown when every axis is within its tolerance. A point that no record flew is FAIL and the nearest one is named; a log with a gap or a cut makes a missing point Not checked.
  exit 0 every point flown, 3 a point is missing, 5 not checked, 2 bad input";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ax {
    Speed,
    Altitude,
    Weight,
    Cg,
}

const AXES: [(Ax, &str); 4] = [(Ax::Speed, "speed"), (Ax::Altitude, "altitude"), (Ax::Weight, "weight"), (Ax::Cg, "cg")];

fn idx(a: Ax) -> usize {
    AXES.iter().position(|x| x.0 == a).unwrap_or(0)
}

fn mass(s: &str, what: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("{what}: {e}"))?;
    let per = match u.as_str() {
        "kg" => 1.,
        "g" => 1e-3,
        "lb" | "lbs" => 0.453_592_37,
        "oz" => 0.028_349_523_125,
        "" => return Err(format!("{what}: \"{}\" has no unit. Write kg, g, lb or oz", s.trim())),
        _ => return Err(format!("{what}: the unit \"{u}\" of \"{}\" is not a mass. Write kg, g, lb or oz", s.trim())),
    };
    Ok(v * per)
}

fn value(a: Ax, s: &str, what: &str) -> Result<f64, String> {
    match a {
        Ax::Speed => field::qty(s, &[Dim::Speed], what).map(|q| q.si),
        Ax::Altitude | Ax::Cg => field::qty(s, &[Dim::Length], what).map(|q| q.si),
        Ax::Weight => mass(s, what),
    }
}

type Vals = [Option<f64>; 4];

/// The fields of a line after its key, as (word, rest) pairs.
fn fields(rest: &str, at: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = vec![];
    for f in rest.split('|').map(str::trim) {
        let Some((w, r)) = f.split_once(' ') else { return Err(format!("{at}: \"{f}\" must be a word and a value, such as `speed 20 m/s`")) };
        if out.iter().any(|(x, _): &(String, String)| x == w) {
            return Err(format!("{at}: `{w}` is written twice"));
        }
        out.push((w.to_string(), r.trim().to_string()));
    }
    Ok(out)
}

pub(crate) struct Plan {
    tol: Vals,
    points: Vec<(String, Vals)>,
}

fn axes_of(f: &[(String, String)], at: &str, tol: &Vals, skip_words: &[&str]) -> Result<Vals, String> {
    let mut v: Vals = [None; 4];
    for (w, r) in f {
        if skip_words.contains(&w.as_str()) {
            continue;
        }
        let Some((ax, _)) = AXES.iter().find(|a| a.1 == w) else { return Err(format!("{at}: \"{w}\" is not known. The axes are speed, altitude, weight and cg")) };
        if tol[idx(*ax)].is_none() {
            return Err(format!("{at}: {w} is not an axis of the plan: the Tolerance line does not have it"));
        }
        v[idx(*ax)] = Some(value(*ax, r, &format!("{at}: {w}"))?);
    }
    Ok(v)
}

pub(crate) fn read_plan(text: &str) -> Result<Plan, String> {
    let mut tol: Option<Vals> = None;
    let mut points: Vec<(String, Vals)> = vec![];
    let mut end = None;
    for (i, raw) in text.lines().enumerate() {
        let at = format!("line {}", i + 1);
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("{at}: something follows the End line"));
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(format!("{at}: cannot read \"{line}\". A line is Tolerance:, Point: or End:")) };
        match key.trim().to_lowercase().as_str() {
            "tolerance" => {
                if tol.is_some() {
                    return Err(format!("{at}: the Tolerance line is written twice"));
                }
                let f = fields(rest, &at)?;
                let mut t: Vals = [None; 4];
                for (w, r) in &f {
                    let Some((ax, _)) = AXES.iter().find(|a| a.1 == w) else { return Err(format!("{at}: \"{w}\" is not known. The axes are speed, altitude, weight and cg")) };
                    let v = value(*ax, r, &format!("{at}: {w}"))?;
                    if v < 0. {
                        return Err(format!("{at}: the tolerance of {w} is below 0"));
                    }
                    t[idx(*ax)] = Some(v);
                }
                if t.iter().all(|x| x.is_none()) {
                    return Err(format!("{at}: the Tolerance line has no axis"));
                }
                tol = Some(t);
            }
            "point" => {
                let Some(t) = &tol else { return Err(format!("{at}: the Tolerance line must come before the first point")) };
                let (name, after) = match rest.split_once('|') {
                    Some((n, a)) => (n.trim(), a),
                    None => (rest.trim(), ""),
                };
                if name.is_empty() {
                    return Err(format!("{at}: a point needs a name"));
                }
                if points.iter().any(|p| p.0.eq_ignore_ascii_case(name)) {
                    return Err(format!("{at}: the point \"{name}\" is written twice"));
                }
                let v = axes_of(&fields(after, &at)?, &at, t, &[])?;
                for (k, a) in AXES.iter().enumerate() {
                    if t[k].is_some() && v[k].is_none() {
                        return Err(format!("{at}: the point \"{name}\" has no {}: every point gives every axis of the Tolerance line", a.1));
                    }
                }
                points.push((name.to_string(), v));
            }
            "end" => end = Some(rest.trim().parse::<usize>().map_err(|_| format!("{at}: End says how many points there are, such as End: 4"))?),
            o => return Err(format!("{at}: \"{o}\" is not known. A line is Tolerance:, Point: or End:")),
        }
    }
    let Some(t) = tol else { return Err("it has no Tolerance line".into()) };
    let Some(n) = end else { return Err("it has no End line, so it may be cut. Write the number of points as the last line, such as End: 4".into()) };
    if n != points.len() {
        return Err(format!("the End line says {n} points, and the file has {}: it was cut, or a point was lost", points.len()));
    }
    if points.is_empty() {
        return Err("it has no point".into());
    }
    Ok(Plan { tol: t, points })
}

enum Rec {
    Typed { name: String, v: Vals },
    Log { name: String, file: String, speed: Option<String>, altitude: Option<String>, typed: Vals, hold: f64 },
}

fn read_record(text: &str, tol: &Vals) -> Result<Vec<Rec>, String> {
    let mut out: Vec<Rec> = vec![];
    let mut end = None;
    let names = |o: &Vec<Rec>| o.iter().map(|r| match r { Rec::Typed { name, .. } | Rec::Log { name, .. } => name.to_lowercase() }).collect::<Vec<_>>();
    for (i, raw) in text.lines().enumerate() {
        let at = format!("line {}", i + 1);
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("{at}: something follows the End line"));
        }
        let Some((key, rest)) = line.split_once(':') else { return Err(format!("{at}: cannot read \"{line}\". A line is Flown:, Flight: or End:")) };
        let key = key.trim().to_lowercase();
        if key == "end" {
            end = Some(rest.trim().parse::<usize>().map_err(|_| format!("{at}: End says how many records there are, such as End: 3"))?);
            continue;
        }
        if key != "flown" && key != "flight" {
            return Err(format!("{at}: \"{key}\" is not known. A line is Flown:, Flight: or End:"));
        }
        let (name, after) = match rest.split_once('|') {
            Some((n, a)) => (n.trim(), a),
            None => return Err(format!("{at}: a record is `{}: NAME | ...`", if key == "flown" { "Flown" } else { "Flight" })),
        };
        if name.is_empty() {
            return Err(format!("{at}: a record needs a name"));
        }
        if names(&out).contains(&name.to_lowercase()) {
            return Err(format!("{at}: the record \"{name}\" is written twice"));
        }
        let f = fields(after, &at)?;
        if key == "flown" {
            let v = axes_of(&f, &at, tol, &[])?;
            for (k, a) in AXES.iter().enumerate() {
                if tol[k].is_some() && v[k].is_none() {
                    return Err(format!("{at}: the record \"{name}\" has no {}: a typed record gives every axis of the plan", a.1));
                }
            }
            out.push(Rec::Typed { name: name.to_string(), v });
        } else {
            let get = |w: &str| f.iter().find(|(x, _)| x == w).map(|(_, r)| r.clone());
            let file = get("log").ok_or_else(|| format!("{at}: a Flight needs `log FILE`"))?;
            let hold = field::qty(&get("hold").ok_or_else(|| format!("{at}: a Flight needs `hold 10 s`: how long a point must be held in the log"))?, &[Dim::Time], &format!("{at}: hold"))?.si;
            if !(hold > 0.) {
                return Err(format!("{at}: hold must be above 0"));
            }
            let typed = axes_of(&f.iter().filter(|(w, _)| w == "weight" || w == "cg").cloned().collect::<Vec<_>>(), &at, tol, &[])?;
            for ax in [Ax::Weight, Ax::Cg] {
                if tol[idx(ax)].is_some() && typed[idx(ax)].is_none() {
                    return Err(format!("{at}: the Flight \"{name}\" has no {}: a log does not hold it, so you type it", AXES[idx(ax)].1));
                }
            }
            let (speed, altitude) = (get("speed"), get("altitude"));
            if tol[idx(Ax::Speed)].is_some() && speed.is_none() {
                return Err(format!("{at}: the Flight \"{name}\" has no `speed COLUMN`"));
            }
            if tol[idx(Ax::Altitude)].is_some() && altitude.is_none() {
                return Err(format!("{at}: the Flight \"{name}\" has no `altitude COLUMN`"));
            }
            if tol[idx(Ax::Speed)].is_none() && tol[idx(Ax::Altitude)].is_none() {
                return Err(format!("{at}: the plan has no speed or altitude axis, so a log has nothing to show"));
            }
            for (w, _) in &f {
                if !["log", "hold", "speed", "altitude", "weight", "cg"].contains(&w.as_str()) {
                    return Err(format!("{at}: \"{w}\" is not known in a Flight"));
                }
            }
            for (w, ax) in [("speed", Ax::Speed), ("altitude", Ax::Altitude)] {
                if tol[idx(ax)].is_none() && get(w).is_some() {
                    return Err(format!("{at}: {w} is not an axis of the plan"));
                }
            }
            out.push(Rec::Log { name: name.to_string(), file, speed, altitude, typed, hold });
        }
    }
    let Some(n) = end else { return Err("it has no End line, so it may be cut. Write the number of records as the last line, such as End: 3".into()) };
    if n != out.len() {
        return Err(format!("the End line says {n} records, and the file has {}: it was cut, or a record was lost", out.len()));
    }
    Ok(out)
}

/// The longest stretch, from the first to the last sample, in which every sample is within tolerance.
fn longest(t: &[f64], ok: &[bool], usual: f64) -> f64 {
    let (mut best, mut start, mut prev): (f64, Option<f64>, f64) = (0., None, 0.);
    for k in 0..t.len() {
        if ok[k] && start.is_some() && t[k] - prev <= 3. * usual {
            best = best.max(t[k] - start.unwrap_or(t[k]));
        } else if ok[k] {
            start = Some(t[k]);
        } else {
            start = None;
        }
        prev = t[k];
    }
    best
}

/// One way in which a point was or was not flown by a record.
struct Reach {
    by: String,
    off: Vec<String>,
    flown: bool,
    how: String,
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--record"], &["--json"])?;
    let file = a.file("testpoints needs a plan file")?.to_string();
    let rec_file = a.one("--record")?.ok_or("give the record of what was flown: --record RECORD.txt")?.to_string();
    let plan = read_plan(&quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?).map_err(|e| format!("{file}: {e}"))?;
    let records = read_record(&quarter_report::read_text(&rec_file, crate::LARGEST_FILE).map_err(|e| format!("{rec_file}: {e}"))?, &plan.tol).map_err(|e| format!("{rec_file}: {e}"))?;
    let dir = Path::new(&rec_file).parent().map(Path::to_path_buf).unwrap_or_default();
    // The logs of the flights: the samples of speed and altitude and the doubts about them.
    struct Flight {
        name: String,
        t: Vec<f64>,
        speed: Option<Vec<f64>>,
        alt: Option<Vec<f64>>,
        typed: Vals,
        hold: f64,
        usual: f64,
        doubt: Option<String>,
        /// Times at which the number that was read may not be the one that was logged.
        unsure: Vec<f64>,
    }
    let mut flights: Vec<Flight> = vec![];
    for r in &records {
        let Rec::Log { name, file: lf, speed, altitude, typed, hold } = r else { continue };
        let log = field::open(&quarter_engine::reach::beside(&dir, lf).display().to_string(), None)?;
        let mut keys: Vec<String> = vec![];
        let mut take = |col: &Option<String>, dim: Dim, what: &str| -> Result<Option<(Vec<f64>, Vec<f64>)>, String> {
            let Some(c) = col else { return Ok(None) };
            let (k, s) = field::find(&log, c).map_err(|e| format!("{lf}: {e}"))?;
            field::sound(k, s)?;
            let u = field::signal_unit(&log, k, None)?;
            if u.dim != Some(dim) {
                return Err(format!("{lf}: \"{k}\" is in {}, which is not {}", u.text, if what == "speed" { "a speed" } else { "a length" }));
            }
            keys.push(k.clone());
            Ok(Some((s.t.clone(), s.v.iter().map(|v| v * u.per).collect())))
        };
        let sp = take(speed, Dim::Speed, "speed")?;
        let al = take(altitude, Dim::Length, "altitude")?;
        let t = match (&sp, &al) {
            (Some(s), Some(l)) => {
                if s.0 != l.0 {
                    return Err(format!("{lf}: the speed and the altitude have other times: they must share one time base"));
                }
                s.0.clone()
            }
            (Some(s), None) => s.0.clone(),
            (None, Some(l)) => l.0.clone(),
            (None, None) => return Err(format!("{lf}: no signal")),
        };
        let usual = field::median_step(&t).ok_or_else(|| format!("{lf}: fewer than two samples"))?;
        let mut doubt = field::doubt(&log, &keys.iter().map(String::as_str).collect::<Vec<_>>());
        if doubt.is_none() {
            doubt = field::first_gap(&t).map(|g| field::gap_words(g, lf));
        }
        // Two numbers at one time, and the last sample when its number may be cut: a hold is not shown there.
        let mut unsure: Vec<f64> = keys.iter().filter_map(|k| log.twice.get(k)).flatten().copied().collect();
        if log.cut.as_ref().is_some_and(|c| !c.dropped && keys.iter().any(|k| c.touches(k))) {
            unsure.extend(t.last().copied());
        }
        flights.push(Flight { name: name.clone(), unsure, t, speed: sp.map(|s| s.1), alt: al.map(|l| l.1), typed: *typed, hold: *hold, usual, doubt });
    }
    let within = |d: f64, tol: f64| !field::over(d, tol);
    let mut checks = vec![];
    let mut rows = vec![];
    let mut used: Vec<String> = vec![];
    let doubt_all: Vec<String> = flights.iter().filter_map(|f| f.doubt.clone()).collect();
    for (pname, pv) in &plan.points {
        let mut reaches: Vec<Reach> = vec![];
        for r in &records {
            match r {
                Rec::Typed { name, v } => {
                    let mut off = vec![];
                    for (k, ax) in AXES.iter().enumerate() {
                        if let (Some(p), Some(x), Some(t)) = (pv[k], v[k], plan.tol[k]) {
                            if !within((x - p).abs(), t) {
                                off.push(format!("{} is {} off (at most {})", ax.1, num((x - p).abs()), num(t)));
                            }
                        }
                    }
                    reaches.push(Reach { by: name.clone(), flown: off.is_empty(), how: "typed".to_string(), off });
                }
                Rec::Log { name, .. } => {
                    let Some(f) = flights.iter().find(|f| &f.name == name) else { continue };
                    let mut off = vec![];
                    for ax in [Ax::Weight, Ax::Cg] {
                        let k = idx(ax);
                        if let (Some(p), Some(x), Some(t)) = (pv[k], f.typed[k], plan.tol[k]) {
                            if !within((x - p).abs(), t) {
                                off.push(format!("{} is {} off (at most {})", AXES[k].1, num((x - p).abs()), num(t)));
                            }
                        }
                    }
                    let ok: Vec<bool> = (0..f.t.len())
                        .map(|k| {
                            let s = match (&f.speed, pv[idx(Ax::Speed)], plan.tol[idx(Ax::Speed)]) {
                                (Some(v), Some(p), Some(t)) => within((v[k] - p).abs(), t),
                                _ => true,
                            };
                            let l = match (&f.alt, pv[idx(Ax::Altitude)], plan.tol[idx(Ax::Altitude)]) {
                                (Some(v), Some(p), Some(t)) => within((v[k] - p).abs(), t),
                                _ => true,
                            };
                            s && l && !f.unsure.contains(&f.t[k])
                        })
                        .collect();
                    let held = longest(&f.t, &ok, f.usual);
                    let got = ok.iter().any(|x| *x);
                    if held < f.hold - 1e-9 * f.hold {
                        off.push(if got { format!("speed and altitude together were within tolerance for {} s at most, and {} s are wanted", num(held), num(f.hold)) } else { "speed and altitude were never within tolerance together".to_string() });
                    }
                    reaches.push(Reach { by: name.clone(), flown: off.is_empty(), how: format!("log, held {} s", num(held)), off });
                }
            }
        }
        let name = format!("Point {pname}");
        let flown: Vec<&Reach> = reaches.iter().filter(|r| r.flown).collect();
        if !flown.is_empty() {
            used.extend(flown.iter().map(|r| r.by.clone()));
            let by = flown.iter().map(|r| format!("{} ({})", r.by, r.how)).collect::<Vec<_>>().join(", ");
            checks.push(Check::new(&name, Res::Pass, format!("flown by {by}")));
            rows.push(json!({"point": pname, "flown": true, "by": flown.iter().map(|r| r.by.clone()).collect::<Vec<_>>()}));
        } else {
            let near = reaches.iter().min_by_key(|r| r.off.len());
            let said = near.map_or("there is no record".to_string(), |r| format!("the nearest is {}: {}", r.by, r.off.join("; ")));
            if doubt_all.is_empty() {
                checks.push(Check::new(&name, Res::Fail, format!("not flown: {said}")));
            } else {
                checks.push(Check::new(&name, Res::Not, format!("no record flew it ({said}), but a log has a hole in it: {}", doubt_all.join("; "))));
            }
            rows.push(json!({"point": pname, "flown": false, "nearest": near.map(|r| r.by.clone())}));
        }
    }
    // Flown points that are not planned: typed ones that match no point.
    let mut extra_pts = vec![];
    for r in &records {
        if let Rec::Typed { name, v } = r {
            if !used.contains(name) {
                extra_pts.push(name.clone());
            }
            let _ = v;
        }
    }
    let flown_n = rows.iter().filter(|r| r["flown"] == true).count();
    let mut notes = vec![format!("{file}: {} planned point(s); {rec_file}: {} record(s); {flown_n} of {} points flown", plan.points.len(), records.len(), plan.points.len())];
    let tol_text: Vec<String> = AXES.iter().enumerate().filter_map(|(k, ax)| plan.tol[k].map(|t| format!("{} {}", ax.1, num(t)))).collect();
    notes.push(format!("tolerances (m/s, m, kg): {}; a point is flown when every axis is within them", tol_text.join(", ")));
    if !extra_pts.is_empty() {
        notes.push(format!("flown, and not near any planned point: {}", extra_pts.join(", ")));
    }
    let extra = json!({"plan": file, "record": rec_file, "points": rows, "planned": plan.points.len(), "flown": flown_n, "flown_not_planned": extra_pts});
    Ok(calc::show("Test-point matrix", &notes, &checks, extra, a.has("--json")))
}
