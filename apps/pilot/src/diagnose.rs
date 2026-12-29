//! `pilot diagnose PROBLEM.txt` (row 142): a performance problem from the field, step by step: is it there, what else is different
//! in the flights that have it, which of the possible causes fits, and did the repair take it away.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field;
use crate::field::Args;
use crate::records::{self, Line};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot diagnose PROBLEM.txt [--json]
  PROBLEM.txt, one record a line, with the logs beside it:
  `Problem: it climbs slower than in spring`    `Good: a.bin` for each flight without the problem and `Bad: x.bin` for each with it, two or more of each, flown in the same way
  `Measure: CTUN.CRt | max | lower` (the signal that shows the problem, its mean, max, min or rms, and whether higher or lower is worse)
  `Factor: BAT.Volt | mean` for each thing that can be behind it    `Cause: tired battery | BAT.Volt mean | falls | charge a new pack and fly it` (a cause, what it does to one factor: rises or falls, and the test that would settle it)
  `Span: 20 s to 60 s` (the same part of every log; without it the whole log)    `After: y.bin` (a flight after the repair)    and last `End: N`
  1. The problem is there when every bad flight is worse than every good one. 2. A factor is different when the bad and the good flights do not overlap in it. 3. A cause fits when its factor is different in the way it says. One that fits is a lead and no proof: what differs together need not be cause and effect. 4. With After lines: the repair worked when the measure is no worse than in the worst good flight.
  PASS: one cause fits, no other does, and the repair worked. FAIL: the problem is still there after the repair. Everything else is Not checked, with what to do next.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const HOW: [&str; 4] = ["mean", "max", "min", "rms"];

struct Log {
    name: String,
    log: crate::log::FlightLog,
    from: f64,
    to: f64,
    doubts: Vec<String>,
}

/// One number of one signal of one log, and what is in doubt about it.
fn value(l: &Log, signal: &str, how: &str) -> Result<(f64, Vec<String>), String> {
    let (key, s) = field::find(&l.log, signal).map_err(|e| format!("{}: {e}", l.name))?;
    let (i, j) = (s.t.partition_point(|t| *t < l.from), s.t.partition_point(|t| *t <= l.to));
    let v: Vec<f64> = s.v[i..j.max(i)].iter().copied().filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return Err(format!("{}: {key} has no number in the span", l.name));
    }
    let mut doubts = l.doubts.clone();
    if v.len() < j - i {
        doubts.push(format!("{}: {key} has blanks", l.name));
    }
    let step = usable::step_allowed(s);
    if s.t[i] - l.from > step + 1e-9 || l.to - s.t[j - 1] > step + 1e-9 {
        doubts.push(format!("{}: {key} does not cover the span", l.name));
    }
    if let Some(g) = field::first_gap(&s.t[i..j]) {
        doubts.push(format!("{}: {}", l.name, field::gap_words(g, key)));
    }
    let n = v.len() as f64;
    Ok((match how {
        "mean" => v.iter().sum::<f64>() / n,
        "max" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "min" => v.iter().copied().fold(f64::INFINITY, f64::min),
        _ => (v.iter().map(|v| v * v).sum::<f64>() / n).sqrt(),
    }, doubts))
}

fn range(v: &[f64]) -> (f64, f64) {
    v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, x| (r.0.min(*x), r.1.max(*x)))
}

/// 1 when all of `bad` are above all of `good`, -1 below, 0 when they overlap.
fn apart(good: &[f64], bad: &[f64]) -> i32 {
    let (g, b) = (range(good), range(bad));
    if b.0 > g.1 { 1 } else if b.1 < g.0 { -1 } else { 0 }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("diagnose needs a problem file")?;
    let lines = records::load(file, &["problem", "good", "bad", "after", "measure", "factor", "cause", "span"])?;
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let at = |l: &Line, e: &str| format!("{file}: line {}: {e}", l.n);
    for l in &lines {
        let (n, shape) = match l.key.as_str() {
            "measure" => (3, "Measure: CTUN.CRt | max | lower"),
            "factor" => (2, "Factor: BAT.Volt | mean"),
            "cause" => (4, "Cause: tired battery | BAT.Volt mean | falls | the test that would settle it"),
            _ => (1, "Good: a.bin"),
        };
        l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
    }
    let (problem, measure) = match (of("problem").as_slice(), of("measure").as_slice()) {
        ([p], [m]) => (p.f[0].clone(), (*m).f.clone()),
        _ => return Err(format!("{file}: one Problem line and one Measure line are needed")),
    };
    let higher = match measure[2].as_str() {
        "higher" => true,
        "lower" => false,
        x => return Err(format!("{file}: \"{x}\" is not higher or lower: which of them is worse?")),
    };
    let mut factors: Vec<(String, String)> = vec![];
    for l in of("factor") {
        let f = (l.f[0].clone(), l.f[1].clone());
        if factors.contains(&f) || f == (measure[0].clone(), measure[1].clone()) {
            return Err(at(l, "this factor is there already, or is the measure itself"));
        }
        factors.push(f);
    }
    if let Some(x) = factors.iter().map(|f| &f.1).chain([&measure[1]]).find(|h| !HOW.contains(&h.as_str())) {
        return Err(format!("{file}: \"{x}\" is not one of {}", HOW.join(", ")));
    }
    let mut causes = vec![];
    for l in of("cause") {
        let i = factors.iter().position(|f| format!("{} {}", f.0, f.1) == l.f[1]).ok_or_else(|| at(l, &format!("\"{}\" is not a factor of this file, such as {}", l.f[1], factors.first().map_or("BAT.Volt mean".into(), |f| format!("{} {}", f.0, f.1)))))?;
        let way = match l.f[2].as_str() { "rises" => 1, "falls" => -1, x => return Err(at(l, &format!("\"{x}\" is not rises or falls"))) };
        causes.push((l.f[0].clone(), i, way, l.f[3].clone()));
    }
    let span = match of("span").as_slice() {
        [] => None,
        [l] => {
            let (x, y) = l.f[0].split_once(" to ").ok_or_else(|| at(l, "write Span: 20 s to 60 s"))?;
            let q = |t: &str| field::qty(t, &[field::Dim::Time], "Span").map(|q| q.si).map_err(|e| at(l, &e));
            let (x, y) = (q(x)?, q(y)?);
            if x >= y {
                return Err(at(l, "the span ends before it begins"));
            }
            Some((x, y))
        }
        [_, l, ..] => return Err(at(l, "Span is written twice")),
    };
    let mut seen: Vec<String> = vec![];
    let mut open = |k: &str| -> Result<Vec<Log>, String> {
        let mut v = vec![];
        for l in of(k) {
            let path = quarter_engine::reach::beside(dir, &l.f[0]);
            let bytes = quarter_report::read_file(&path, crate::LARGEST_FILE).map_err(|e| at(l, &format!("{}: {e}", l.f[0])))?;
            let hash = quarter_report::sha256(&bytes);
            // One flight twice would look like two that agree.
            if seen.contains(&hash) {
                return Err(at(l, &format!("{} is the same log as one before it", l.f[0])));
            }
            seen.push(hash);
            let log = field::open(&path.to_string_lossy(), None)?;
            let (first, last) = usable::extent(&log).ok_or_else(|| at(l, "the log holds no signal"))?;
            let (from, to) = span.unwrap_or((first, last));
            if from < first - 1e-9 || to > last + 1e-9 {
                return Err(at(l, &format!("{} has {} to {} s, which does not hold the span", l.f[0], num(first), num(last))));
            }
            let doubts = usable::doubts(&log).into_iter().map(|d| format!("{}: {d}", l.f[0])).collect();
            v.push(Log { name: l.f[0].clone(), log, from, to, doubts });
        }
        Ok(v)
    };
    let (good, bad, after) = (open("good")?, open("bad")?, open("after")?);
    let all = |logs: &[Log], signal: &str, how: &str| -> Result<(Vec<f64>, Vec<String>), String> {
        let (mut v, mut d) = (vec![], vec![]);
        for l in logs {
            let (x, doubt) = value(l, signal, how)?;
            v.push(x);
            d.extend(doubt);
        }
        Ok((v, d))
    };
    let show = |v: &[f64]| v.iter().map(|x| num(*x)).collect::<Vec<_>>().join(", ");
    let mut notes = vec![format!("Problem: {problem}")];
    let mut checks = vec![];

    // 1. Is it there?
    let (m, how) = (&measure[0], &measure[1]);
    let ((g, mut doubts), (b, more)) = (all(&good, m, how)?, all(&bad, m, how)?);
    doubts.extend(more);
    if good.len() < 2 || bad.len() < 2 {
        doubts.push(format!("{} good and {} bad flight(s): with fewer than two of each, chance looks the same", good.len(), bad.len()));
    }
    let worse = if higher { 1 } else { -1 };
    let there = !g.is_empty() && !b.is_empty() && apart(&g, &b) == worse;
    let text = format!("{m}, {how}: good {}; bad {}", show(&g), show(&b));
    checks.push(if there { field::make("1. The problem is in the logs", false, &doubts, text, None) } else { Check::new("1. The problem is in the logs", Res::Not, format!("{text}. The groups overlap: the measure does not show the problem, or it was not in these flights. Choose a different measure, or sort the flights again")) });

    // 2. What is different?
    let mut ways = vec![];
    let mut rows = vec![];
    for (signal, how) in &factors {
        let ((g, mut d), (b, more)) = (all(&good, signal, how)?, all(&bad, signal, how)?);
        d.extend(more);
        let way = if g.is_empty() || b.is_empty() { 0 } else { apart(&g, &b) };
        notes.push(format!("{signal}, {how}: good {}; bad {}: {}", show(&g), show(&b), match way { 1 => "higher in every bad flight", -1 => "lower in every bad flight", _ => "no clear difference" }));
        rows.push(json!({"signal": signal, "how": how, "good": g, "bad": b, "way": way}));
        ways.push((way, d));
    }
    // 3. Which cause fits?
    let fits: Vec<usize> = (0..causes.len()).filter(|i| ways[causes[*i].1].0 == causes[*i].2).collect();
    for (i, (name, f, _, test)) in causes.iter().enumerate() {
        let factor = format!("{}, {}", factors[*f].0, factors[*f].1);
        notes.push(if fits.contains(&i) { format!("Cause that fits: {name} ({factor}). To settle it: {test}") } else { format!("Cause that does not fit: {name} ({factor})") });
    }
    checks.push(match fits.as_slice() {
        [i] => field::make("2. One cause fits", false, &[&ways[causes[*i].1].1[..], &doubts[..if there { 0 } else { doubts.len() }]].concat(), format!("{}. A lead and no proof", causes[*i].0), None),
        [] => Check::new("2. One cause fits", Res::Not, "none of the causes fits: look for a factor that is not in the list"),
        many => Check::new("2. One cause fits", Res::Not, format!("{} fit: fly the test of each, one change at a time", many.iter().map(|i| causes[*i].0.as_str()).collect::<Vec<_>>().join(", "))),
    });
    // 4. Did the repair take it away?
    checks.push(if after.is_empty() {
        Check::new("3. The repair worked", Res::Not, fits.first().map_or("there is no flight after a repair".to_string(), |i| format!("no flight after a repair yet. Next: {}", causes[*i].3)))
    } else if g.is_empty() {
        Check::new("3. The repair worked", Res::Not, "there is no good flight to compare with")
    } else {
        let (v, mut d) = all(&after, m, how)?;
        if !there {
            d.push("the measure does not show the problem".into());
        }
        let limit = if higher { range(&g).1 } else { range(&g).0 };
        let beaten = v.iter().any(|x| if higher { *x > limit } else { *x < limit });
        field::make("3. The repair worked", beaten, &d, format!("{m}, {how}: {} after the repair; the worst good flight had {}", show(&v), num(limit)), None)
    });
    Ok(calc::show("Diagnosis of a performance problem", &notes, &checks, json!({"measure": {"good": g, "bad": b}, "factors": rows, "fits": fits.iter().map(|i| causes[*i].0.clone()).collect::<Vec<_>>()}), a.has("--json")))
}
