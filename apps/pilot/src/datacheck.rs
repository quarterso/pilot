//! `pilot datacheck LOG` (row 8): whether the data of a sensor can be used: numbers at every sample, inside the range that is
//! typed, no silence longer than allowed, no value stuck for longer than allowed.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use crate::log::{FlightLog, Series};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot datacheck LOG --signal NAME [--min 10.5 V] [--max 16.8 V] [--max-gap 1 s] [--max-flat 5 s] [--signal NAME2 ...] [--time COLUMN] [--json]
  checks the data of each signal named; the limits after a --signal belong to it, and each signal needs one at least. --min and --max: a number in the unit of the signal, or with a unit when the signal states its own. --max-gap: the longest time without a sample, also at the start and the end of the log. --max-flat: the longest time with exactly the same value (a stuck sensor). A value that is not a number fails. A log that is cut, has dropouts or damaged bytes, fewer than 3 samples, or a silence of more than 1.5 usual steps with no --max-gap: Not checked, unless a limit fails.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

#[derive(Default)]
struct Ask {
    name: String,
    min: Option<String>,
    max: Option<String>,
    gap: Option<f64>,
    flat: Option<f64>,
}

/// A limit in the unit of the signal.
fn limit(text: &str, log: &FlightLog, key: &str, flag: &str) -> Result<f64, String> {
    if let Some(v) = calc::number(text) {
        return Ok(v);
    }
    let q = field::qty_any(text, flag)?;
    let own = field::signal_unit(log, key, None)?;
    if !field::same_kind(&q.as_u(), &own) {
        return Err(format!("{flag} {text}: \"{key}\" is in {}", own.text));
    }
    Ok(q.si / own.per)
}

/// The longest time in which the value did not change, and where it began.
fn flattest(s: &Series) -> (f64, f64) {
    let (mut best, mut from) = ((0., 0.), 0);
    for i in 1..s.v.len() {
        if s.v[i] != s.v[from] {
            from = i;
        } else if s.t[i] - s.t[from] > best.0 {
            best = (s.t[i] - s.t[from], s.t[from]);
        }
    }
    best
}

/// The longest time without a number, and where it began. The start and the end of the log count.
fn silence(log: &FlightLog, s: &Series) -> (f64, f64) {
    let times: Vec<f64> = s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite()).map(|(t, _)| *t).collect();
    let mut all = times.clone();
    if let Some((first, last)) = usable::extent(log) {
        all.insert(0, first.min(times.first().copied().unwrap_or(first)));
        all.push(last.max(times.last().copied().unwrap_or(last)));
    }
    all.windows(2).fold((0., 0.), |best, w| if w[1] - w[0] > best.0 { (w[1] - w[0], w[0]) } else { best })
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--signal", "--min", "--max", "--max-gap", "--max-flat", "--time"], &["--json"])?;
    let file = a.file("datacheck needs a log")?.to_string();
    let mut asks: Vec<Ask> = vec![];
    for (flag, value) in &a.opts {
        if flag == "--time" {
            continue;
        }
        if flag == "--signal" {
            asks.push(Ask { name: value.clone(), ..Ask::default() });
            continue;
        }
        let ask = asks.last_mut().ok_or_else(|| format!("{flag} belongs after a --signal NAME"))?;
        let twice = match flag.as_str() {
            "--min" => ask.min.replace(value.clone()).is_some(),
            "--max" => ask.max.replace(value.clone()).is_some(),
            _ => {
                let t = field::positive(field::qty(value, &[Dim::Time], flag)?, flag)?.si;
                if flag == "--max-gap" { ask.gap.replace(t).is_some() } else { ask.flat.replace(t).is_some() }
            }
        };
        if twice {
            return Err(format!("{flag} is written twice for \"{}\"", ask.name));
        }
    }
    if asks.is_empty() {
        return Err("name a signal: --signal NAME".into());
    }
    let log = field::open(&file, a.one("--time")?)?;
    let mut checks = vec![];
    let mut notes = vec![];
    for ask in &asks {
        if ask.min.is_none() && ask.max.is_none() && ask.gap.is_none() && ask.flat.is_none() {
            return Err(format!("\"{}\" has no limit: add --min, --max, --max-gap or --max-flat", ask.name));
        }
        let (key, s) = field::find(&log, &ask.name)?;
        if s.t.len() != s.v.len() || s.t.iter().any(|t| !t.is_finite()) || s.t.windows(2).any(|w| w[1] <= w[0]) {
            return Err(format!("the times of \"{key}\" are damaged or do not rise"));
        }
        let min = ask.min.as_ref().map(|t| limit(t, &log, key, "--min")).transpose()?;
        let max = ask.max.as_ref().map(|t| limit(t, &log, key, "--max")).transpose()?;
        if let (Some(a), Some(b)) = (min, max) {
            if a > b {
                return Err(format!("\"{key}\": --min is above --max"));
            }
        }
        let mut bad = vec![];
        let broken = s.v.iter().filter(|v| !v.is_finite()).count();
        if broken > 0 {
            bad.push(format!("{broken} value(s) are not a number"));
        }
        let finite = s.v.iter().copied().filter(|v| v.is_finite());
        let (low, high) = finite.clone().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
        let outside: Vec<f64> = s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite() && (min.is_some_and(|m| field::under(**v, m)) || max.is_some_and(|m| field::over(**v, m)))).map(|(t, _)| *t).collect();
        if let Some(first) = outside.first() {
            bad.push(format!("{} sample(s) outside the range, first at {} s", outside.len(), num(*first)));
        }
        let gap = silence(&log, s);
        if ask.gap.is_some_and(|g| field::over(gap.0, g)) {
            bad.push(format!("no sample for {} s from {} s", num(gap.0), num(gap.1)));
        }
        let flat = flattest(s);
        if ask.flat.is_some_and(|f| field::over(flat.0, f)) {
            bad.push(format!("stuck at one value for {} s from {} s", num(flat.0), num(flat.1)));
        }
        let mut doubts = usable::doubts_on(&log, &[key]);
        if s.v.len() - broken < 3 {
            doubts.push("fewer than 3 samples".to_string());
        }
        // Without --max-gap a signal that begins late or stops early by more than one and a half steps is a doubt.
        if ask.gap.is_none() && field::median_step(&s.t).is_some_and(|d| gap.0 > 1.5 * d) {
            doubts.push(format!("no sample for {} s from {} s, and no --max-gap says whether that is allowed", num(gap.0), num(gap.1)));
        }
        if let Some(t) = log.twice.get(key).and_then(|t| t.first()) {
            doubts.push(format!("two different numbers at one time, first at {} s", num(*t)));
        }
        let range = if low <= high { format!("from {} to {}", num(low), num(high)) } else { "no numbers".to_string() };
        let rate = field::median_step(&s.t).filter(|d| *d > 0.).map_or("rate not known".to_string(), |d| format!("{} samples a second", num(1. / d)));
        notes.push(format!("{key}: {} samples, {rate}, {range}, longest silence {} s, longest at one value {} s", s.v.len(), num(gap.0), num(flat.0)));
        let failed = !bad.is_empty();
        let text = if failed { bad.join("; ") } else { "inside the limits".to_string() };
        checks.push(field::make(key, failed, &doubts, text, None));
    }
    Ok(calc::show("Sensor data", &notes, &checks, json!({}), a.has("--json")))
}
