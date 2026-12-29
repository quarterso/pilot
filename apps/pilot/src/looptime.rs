//! `pilot loop LOG.csv --stamps time_us --period 10 ms --deadline 12 ms --jitter-max 1 ms` (row 163): the timing of a control
//! loop, from the time stamps in a log: jitter and missed deadlines.
//!
//! THIS IS THE LOGGED RATE. The stamps are the times the log was written with, not a measurement of when the loop ran: a log
//! kept by a thread of its own, stamped after a delay, or written at a lower rate than the loop, shows its own timing. The
//! report says so every time.
//!
//! The file is a table with a heading (CSV; comma, semicolon or tab), and --stamps names the column of time stamps (the first
//! column when it is not named, said in the report). The unit of the stamps is in the heading ("time (ms)", "timestamp_us") or
//! --stamps-unit; never guessed. A ULog, bag or other binary log is read by its reader and --signal names a signal whose sample
//! times are the stamps (the readers put times in order, so a clock set back is seen only where the reader says it).
//!   interval = the time from one stamp to the next. jitter = how far an interval is from --period: the worst size of
//!   (interval - period) is held against --jitter-max, and the standard deviation (n - 1) of the intervals is reported.
//!   missed deadline = an interval longer than --deadline (equal passes), counted against --missed-max (default 0).
//! Not checked, with the reason, and never PASS: fewer than 10 intervals; the log was thinned out (the usual interval is more
//! than 1.5 periods) or is faster than the loop (less than two thirds of a period); a clock jump, that is an interval of 0 or less
//! or of --jump or more (default: 100 periods, printed); a file that may be cut at its end.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot loop LOG --period 10 ms --deadline 12 ms [--jitter-max 1 ms] [--missed-max 0] [--jump 1 s] [--stamps COLUMN [--stamps-unit ms]] [--signal NAME] [--time COLUMN] [--json]
  control loop timing from the time stamps of a log: jitter (how far the intervals are from the period) and missed deadlines (intervals longer than the deadline). THIS IS THE LOGGED RATE, not a measurement of when the loop ran. A table (CSV) is read strictly; --stamps names its time column and the unit is in the heading or --stamps-unit. A ULog, bag or other binary log needs --signal NAME. A log that was thinned out, or whose clock jumps (back, repeated or by --jump), is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Stamps {
    t: Vec<f64>,
    /// The line of each stamp, for a table.
    at: Vec<usize>,
    what: String,
    doubts: Vec<String>,
    /// A clock jump the reader already saw.
    back: Option<String>,
}

fn factor(u: &str) -> Result<f64, String> {
    match field::clean(u).as_str() {
        "s" | "sec" | "seconds" => Ok(1.),
        "ms" => Ok(1e-3),
        "us" => Ok(1e-6),
        "ns" => Ok(1e-9),
        o => Err(format!("the unit \"{o}\" of the time stamps is not s, ms, us or ns")),
    }
}

fn table_stamps(file: &str, text: &str, col: Option<&str>, said: Option<&str>) -> Result<Stamps, String> {
    let t = calc::table(text).map_err(|e| format!("{file}: {e}"))?;
    let head = t.head.clone().ok_or_else(|| format!("{file}: the file needs a heading line naming its columns, with the unit of the time stamps"))?;
    let i = match col {
        Some(c) => head
            .iter()
            .position(|h| h.trim() == c.trim())
            .or_else(|| head.iter().position(|h| field::strip_unit(h).0.eq_ignore_ascii_case(c.trim())))
            .ok_or_else(|| format!("{file}: no column {c}. The columns are named: {}", head.join(", ")))?,
        None => 0,
    };
    let name = &head[i];
    let (base, in_head) = field::strip_unit(name);
    let lower = base.to_lowercase();
    let suffix = ["_us", "_ms", "_ns", "_s"].iter().find(|s| lower.ends_with(**s)).map(|s| s[1..].to_string());
    let from_head = in_head.filter(|u| !u.is_empty()).or(suffix);
    let unit = match (from_head, said) {
        (Some(h), Some(s)) if factor(&h)? != factor(s)? => return Err(format!("{file}: the heading \"{name}\" says {h} and --stamps-unit says {s}")),
        (Some(h), _) => h,
        (None, Some(s)) => s.to_string(),
        (None, None) => return Err(format!("{file}: the unit of the time stamps is not stated. Put it in the heading, such as \"{name} (ms)\", or write --stamps-unit ms")),
    };
    let f = factor(&unit)?;
    let mut doubts = vec![];
    if t.cut {
        doubts.push("the file ends with no line end, so its last row was not read and may be cut".to_string());
    }
    Ok(Stamps {
        t: t.rows.iter().map(|r| r[i] * f).collect(),
        at: t.at.clone(),
        what: format!("column \"{name}\" in {unit}{}", if col.is_none() { " (the first column: --stamps names another)" } else { "" }),
        doubts,
        back: None,
    })
}

fn signal_stamps(file: &str, signal: &str, time: Option<&str>) -> Result<Stamps, String> {
    let log = field::open(file, time)?;
    let (k, s) = field::find(&log, signal)?;
    field::sound(k, s)?;
    let mut doubts = vec![];
    if let Some(w) = field::doubt(&log, &[k.as_str()]) {
        doubts.push(w);
    }
    let back = log.messages.iter().find(|m| m.text.contains("clock") && m.text.contains("went back")).map(|m| m.text.clone());
    Ok(Stamps { t: s.t.clone(), at: vec![], what: format!("the sample times of the signal \"{k}\""), doubts, back })
}

fn is_table(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok() && !crate::ulog::is_ulog(bytes) && !crate::tlog::is_tlog(bytes) && !crate::dataflash::is_dataflash(bytes) && !quarter_bag::is(bytes)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--period", "--deadline", "--jitter-max", "--missed-max", "--jump", "--stamps", "--stamps-unit", "--signal", "--time"], &["--json"])?;
    let file = a.file("loop needs a log file")?.to_string();
    let tm = [Dim::Time];
    let period = field::positive(a.q("--period", &tm)?.ok_or("give the loop period you expect: --period 10 ms")?, "--period")?;
    let deadline = field::positive(a.q("--deadline", &tm)?.ok_or("give the deadline of one cycle: --deadline 12 ms")?, "--deadline")?;
    if deadline.si < period.si {
        return Err("--deadline is shorter than --period: every cycle would miss it".into());
    }
    let jitter_max = a.q("--jitter-max", &tm)?.map(|q| field::positive(q, "--jitter-max")).transpose()?;
    let missed_max = a.whole("--missed-max", 0.)?.unwrap_or(0);
    let jump = match a.q("--jump", &tm)? {
        Some(q) => field::positive(q, "--jump")?.si,
        None => 100. * period.si,
    };
    if jump <= deadline.si {
        return Err("--jump must be longer than --deadline: a step that long is a clock jump, a shorter late cycle is a missed deadline".into());
    }
    let bytes = quarter_report::read_file(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let st = if is_table(&bytes) {
        if a.one("--signal")?.is_some() {
            return Err("--signal is for a binary log (ULog, bag...); a table is read with --stamps".into());
        }
        table_stamps(&file, &String::from_utf8_lossy(&bytes), a.one("--stamps")?, a.one("--stamps-unit")?)?
    } else {
        if a.one("--stamps")?.is_some() || a.one("--stamps-unit")?.is_some() {
            return Err("--stamps is for a table (CSV); a binary log is read with --signal NAME".into());
        }
        let s = a.one("--signal")?.ok_or("this log is not a table: say which signal's sample times to use, --signal NAME")?;
        signal_stamps(&file, s, a.one("--time")?)?
    };
    let n = st.t.len();
    if n < 2 {
        return Err(format!("{file}: only {n} time stamp(s)"));
    }
    let dts: Vec<f64> = st.t.windows(2).map(|w| w[1] - w[0]).collect();
    let where_ = |i: usize| match st.at.get(i + 1) {
        Some(l) => format!("line {l}"),
        None => format!("row {}", i + 2),
    };
    let mut why: Vec<String> = vec![];
    if let Some(b) = &st.back {
        why.push(format!("the clock of the log went back ({b})"));
    }
    if let Some(i) = dts.iter().position(|d| *d <= 0.) {
        why.push(format!("the clock jumps at {}: the stamp is {} s after the one before it (back or repeated)", where_(i), num(dts[i])));
    }
    if let Some(i) = dts.iter().position(|d| *d >= jump) {
        why.push(format!("the clock jumps at {}: {} s between two stamps (a step of {} s or more is taken for a jump)", where_(i), num(dts[i]), num(jump)));
    }
    let mut sorted = dts.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted[sorted.len() / 2];
    let ratio = usual / period.si;
    if ratio > 1.5 {
        why.push(format!("the log was thinned out: the usual interval is {} s, {} periods, so it has about one row in {} of the cycles", num(usual), num(ratio), num(ratio.round())));
    } else if ratio < 2. / 3. {
        why.push(format!("the log is faster than the loop: the usual interval is {} s, {} of the period typed", num(usual), num(ratio)));
    }
    if dts.len() < 10 {
        why.push(format!("only {} intervals: at least 10 are needed", dts.len()));
    }
    let mean = dts.iter().sum::<f64>() / dts.len() as f64;
    let sd = if dts.len() > 1 { (dts.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (dts.len() as f64 - 1.)).sqrt() } else { f64::NAN };
    let (worst_i, worst) = dts.iter().enumerate().map(|(i, d)| (i, (d - period.si).abs())).fold((0, 0.), |b, c| if c.1 > b.1 { c } else { b });
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    let missed: Vec<usize> = dts.iter().enumerate().filter(|(_, d)| field::over(**d, deadline.si)).map(|(i, _)| i).collect();
    let mut doubts = why.clone();
    doubts.extend(st.doubts.iter().cloned());
    let mut checks = vec![];
    if let Some(q) = &jitter_max {
        let beaten = field::over(worst, q.si);
        let text = format!("the worst interval is {} from the period {} (interval {} at {}), at most {} allowed, margin {}; the standard deviation of the intervals is {}", q.show(worst), period.show(period.si), q.show(dts[worst_i]), where_(worst_i), q.show(q.si), q.show(q.si - worst), q.show(sd));
        // A timing that cannot be believed gives no PASS, and no FAIL either: the numbers come from a clock that jumped or a log that was thinned.
        let c = if why.is_empty() { field::make("Jitter", beaten, &st.doubts, text, Some((q.user(worst), q.user(q.si), q.user(q.si - worst), q.unit.as_str()))) } else { Check::new("Jitter", Res::Not, format!("{text}. Not checked, because {}", why.join("; "))) };
        checks.push(c);
    }
    let text = format!("{} interval(s) longer than the deadline {} (at most {missed_max} allowed); the longest interval is {}", missed.len(), deadline.show(deadline.si), deadline.show(hi));
    let c = if why.is_empty() {
        field::make("Missed deadlines", missed.len() > missed_max, &st.doubts, text, Some((missed.len() as f64, missed_max as f64, missed_max as f64 - missed.len() as f64, "intervals")))
    } else {
        Check::new("Missed deadlines", Res::Not, format!("{text}. Not checked, because {}", why.join("; ")))
    };
    checks.push(c);
    let notes = vec![
        "THIS IS THE LOGGED RATE: the times the log was written with, not a measurement of when the control loop ran. A log kept by another thread, or written at a lower rate than the loop, shows its own timing.".to_string(),
        format!("log {file}; stamps: {}; {n} stamps, {} intervals", st.what, dts.len()),
        format!("period typed {}, deadline typed {}, jump limit {}{}", period.show(period.si), deadline.show(deadline.si), period.show(jump), if a.one("--jump")?.is_some() { " (typed)" } else { " (default 100 periods)" }),
        format!("missed deadlines allowed: {missed_max}{}", if a.one("--missed-max")?.is_some() { " (typed)" } else { " (none was typed: any missed deadline fails)" }),
        format!("the log shows a mean interval of {} s ({} Hz), the shortest {} s and the longest {} s; the standard deviation of the intervals is {} s", num(mean), num(1. / mean), num(lo), num(hi), num(sd)),
        "the usual interval must lie between two thirds and 1.5 of the period, else the log is taken for thinned out or too fast".to_string(),
    ];
    let first: Vec<serde_json::Value> = missed.iter().take(10).map(|i| json!({"at": where_(*i), "interval_s": dts[*i]})).collect();
    let extra = json!({"file": file, "logged_rate": true, "stamps": n, "intervals": dts.len(), "period_s": period.si, "deadline_s": deadline.si, "mean_interval_s": mean, "rate_hz": 1. / mean, "std_s": sd, "worst_deviation_s": worst, "shortest_s": lo, "longest_s": hi, "missed": missed.len(), "first_missed": first, "not_checked_because": doubts});
    Ok(calc::show("Control loop timing (the logged rate)", &notes, &checks, extra, a.has("--json")))
}
