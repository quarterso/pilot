//! Trends over the flights of a folder: one number of each flight, in the order in which they flew, and a rule for how it may
//! change. Lines of the same limits.txt:
//!
//! ```text
//! Trend: Vibration mean in hover rises <= 0.5 m/s² per flight
//! Trend: Battery voltage min while Battery current > 20 A falls <= 0.05 V per flight
//! Trend: Vibration max in Mission <= 30 m/s² for 5 more flights with 10 % to spare
//! Trend: Vibration standard deviation in hover
//! ```
//!
//! The last one has no rule: its numbers are shown, and nothing is held against them.
//!
//! **The number of a flight** is measured as for every other limit, over the flight, over one flight mode ("in Mission"), or over
//! the times when a condition is so ("while"). "In hover" is a mode when the log has one of that name, and else [`HOVER`]. The mean
//! is over time. The standard deviation is that of the samples, with n - 1.
//!
//! **The line** is that of least squares over the number of the flight: 1, 2, 3 and so on in their order of time. How far its slope
//! may be off is the usual interval with 95 % confidence, with Student's t for the flights less two (N. R. Draper and H. Smith,
//! Applied Regression Analysis, 3rd edition 1998, sections 1.4 and 3.1), and what the resolution of the log adds.
//!
//! **Few flights.** A rule passes when the whole interval keeps it, fails when none of it does, and is Not checked in between: more
//! flights are needed then. With fewer than [`LEAST`] flights nothing is said, and no line is drawn on by more flights than there are.

use std::borrow::Cow;

use quarter_report::limits::{requirement_of, Answer, Limit};
use quarter_report::{text, Cell, Curve, Part, Plot, Table};
use serde_json::{json, Value};

use crate::day::{self, Channel, Day, File, Verdict, ALL, MAX, MEAN, MIN};
use crate::flight::Span;
use crate::joined;
use crate::log::Series;
use crate::since::{before, by_name, start_of, Start};

/// What is held against a limit: the slope of the line, or where it leads to.
pub const SLOPE: &str = "trend";
pub const LATER: &str = "forecast";

/// The fewest flights that a trend is worked out of. With three of them the slope has one degree of freedom, and two that agree by
/// chance look like a law. A choice of ours.
pub const LEAST: usize = 5;

/// Hovering, for a log without a mode of that name. A choice of ours: slower than a person walks, and neither up nor down.
pub const HOVER: &str = "Ground speed < 1 m/s and abs(Climb rate) < 0.5 m/s";

/// The number that is taken of each flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    Mean,
    Max,
    Min,
    /// The value that is the furthest from 0, with its sign.
    Worst,
    Deviation,
}

impl Of {
    pub fn word(self) -> &'static str {
        match self { Of::Mean => MEAN, Of::Max => MAX, Of::Min => MIN, Of::Worst => "worst", Of::Deviation => "standard deviation" }
    }
}

/// The words for each, the longer ones first.
const WORDS: [(&str, Of); 13] = [
    ("standard deviation", Of::Deviation), ("std dev", Of::Deviation), ("std", Of::Deviation), ("sd", Of::Deviation), ("mean", Of::Mean), ("average", Of::Mean), ("max", Of::Max), ("maximum", Of::Max),
    ("highest", Of::Max), ("min", Of::Min), ("minimum", Of::Min), ("lowest", Of::Min), ("worst", Of::Worst),
];

/// Which part of a flight.
#[derive(Debug, Clone, PartialEq)]
enum Time {
    All,
    Mode(String),
    /// A mode of that name when the log has one, else the condition.
    Hover(joined::Part),
    While(joined::Part),
}

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    /// For how many more flights the line has to keep the limit. None: the limit is on the slope.
    later: Option<usize>,
    least: Option<f64>,
    most: Option<f64>,
    unit: &'static str,
}

/// What a line asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// The channel or the signal.
    pub name: String,
    pub of: Of,
    time: Time,
    rule: Option<Rule>,
}

impl Asked {
    /// Every signal that has to be read for it.
    pub fn names(&self) -> Vec<String> {
        let more = match &self.time { Time::Hover(p) | Time::While(p) => p.names.clone(), _ => vec![] };
        std::iter::once(self.name.clone()).chain(more).collect()
    }

    /// "Vibration mean in hover", for a channel of this name.
    fn title(&self, name: &str) -> String {
        let time = match &self.time { Time::All => String::new(), Time::Mode(m) => format!(" in {m}"), Time::Hover(_) => " in hover".into(), Time::While(p) => format!(" while {}", p.words) };
        format!("{name} {}{time}", self.of.word())
    }
}

/// What stands behind "Trend:", and the log that is named in front of it.
fn behind_word(line: &str) -> Option<(Option<&str>, &str)> {
    let own = |l: &str| l.get(..5).is_some_and(|w| w.eq_ignore_ascii_case("trend")) && l[5..].trim_start().starts_with(':');
    let line = line.trim();
    let after = |l: &str| l.find(':').map(|i| i + 1);
    if own(line) {
        return after(line).map(|i| (None, line[i..].trim()));
    }
    let (file, rest) = line.split_once(':')?;
    let rest = rest.trim();
    let i = after(rest).filter(|_| own(rest) && !file.trim().is_empty())?;
    Some((Some(file.trim()), rest[i..].trim()))
}

/// Whether a line of the limits is one about a trend.
pub fn is(line: &str) -> bool {
    behind_word(line).is_some()
}

/// The end of `s` after its last word, when that is one of `words`, and what stands before.
fn last_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(word.len()).filter(|i| s.is_char_boundary(*i))?;
    let front = &s[..at];
    (s[at..].eq_ignore_ascii_case(word) && front.ends_with(char::is_whitespace)).then(|| front.trim_end())
}

/// A number and its unit at the end of a rule: "0.5 m/s²". The unit has to be there, or "no unit".
fn amount(s: &str, name: &str) -> Result<(f64, &'static str), String> {
    let s = s.trim();
    let end = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(s.len());
    if s[end..].starts_with(',') {
        return Err(format!("\"{s}\" has a comma. Write a decimal point"));
    }
    let v = s[..end].parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("\"{s}\" is not a number with a unit"))?;
    match s[end..].trim() {
        "" if joined::counted(name) => Ok((v, "")),
        "" => Err(format!("\"{s}\" has no unit. Write the unit of {name} behind it, or \"no unit\" for a signal without one")),
        u if u.eq_ignore_ascii_case("no unit") => Ok((v, "")),
        u => joined::unit(u).map(|(k, plain)| (v * k, plain)).ok_or_else(|| format!("the unit \"{u}\" is not recognized")),
    }
}

/// Where the last sign of a line is, how long it is, and whether it is for the most.
fn last_sign(s: &str) -> Option<(usize, usize, bool)> {
    [("<=", true), ("≤", true), (">=", false), ("≥", false)].into_iter().filter_map(|(w, most)| s.rfind(w).map(|i| (i, w.len(), most))).max_by_key(|x| x.0)
}

/// "for 5 more flights" or "after 5 more flights" at the end, and what stands before it.
fn more_flights(s: &str) -> Result<Option<(usize, &str)>, String> {
    let Some(rest) = last_word(s, "more flights").or_else(|| last_word(s, "more flight")) else { return Ok(None) };
    let Some((front, n)) = rest.rsplit_once(char::is_whitespace) else { return Err("write how many, such as for 5 more flights".into()) };
    let n = n.parse::<usize>().ok().filter(|n| (1..=1000).contains(n)).ok_or_else(|| format!("\"{n}\" is not a number of flights from 1 to 1000"))?;
    let front = front.trim_end();
    last_word(front, "for").or_else(|| last_word(front, "after")).map(|f| Some((n, f))).ok_or_else(|| "write \"for\" in front of the number of flights, such as for 5 more flights".into())
}

/// The channel, the number and the part of the flight.
fn head(s: &str) -> Result<(String, Of, Time), String> {
    // The small letters of ASCII have the same places as the large ones.
    let small = s.to_ascii_lowercase();
    let what = |front: &str| WORDS.iter().find_map(|(w, of)| last_word(front, w).map(|n| (n.trim().to_string(), *of)));
    let none = "write mean, max, min, worst or standard deviation behind the channel, such as Trend: Vibration mean in hover";
    let done = |(name, of): (String, Of), time: Time| {
        if !name.chars().any(char::is_alphanumeric) { return Err("enter a channel or signal name".to_string()) }
        // A name in braces, as in a formula.
        let bare = name.strip_prefix('{').and_then(|n| n.strip_suffix('}')).map_or(name.as_str(), str::trim);
        Ok((bare.to_string(), of, time))
    };
    if let Some(i) = small.find(" while ") {
        return done(what(s[..i].trim_end()).ok_or(none)?, Time::While(joined::part(&s[i + 7..])?));
    }
    // The first "in" that has one of the words in front of it: a signal may have an "in" in its name.
    if let Some((found, mode)) = small.match_indices(" in ").find_map(|(i, w)| Some((what(s[..i].trim_end())?, s[i + w.len()..].trim()))) {
        if mode.is_empty() || mode.contains(['<', '>', '=', '≤', '≥', ':', '[', ']']) {
            return Err("write a flight mode behind \"in\", or a condition behind \"while\"".into());
        }
        let time = if mode.eq_ignore_ascii_case("hover") { Time::Hover(joined::part(HOVER)?) } else { Time::Mode(mode.into()) };
        return done(found, time);
    }
    done(what(s).ok_or(none)?, Time::All)
}

/// Reads a line. None when it is not about a trend.
pub fn read(line: &str) -> Result<Option<(Asked, Limit)>, String> {
    let Some((file, rest)) = behind_word(line) else { return Ok(None) };
    // The requirement at the end, only behind a space: "x[1]" ends with a place in a list.
    let id = rest.rfind('[').filter(|i| rest.ends_with(']') && rest[..*i].ends_with(char::is_whitespace));
    let (rest, requirement) = match id { Some(_) => requirement_of(rest)?, None => (rest, None) };
    let mut rest = rest.trim();
    // "with 10 % to spare": the limit is kept with that much room.
    let mut spare = None;
    if let Some(front) = last_word(rest, "to spare") {
        let (before, room) = front.rsplit_once(" with ").ok_or("write how much, such as with 10 % to spare")?;
        let n = room.trim().strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()).filter(|n| (0. ..100.).contains(n));
        spare = Some(n.ok_or_else(|| format!("\"{}\" is not a part from 0 to 100 %", room.trim()))?);
        rest = before.trim_end();
    }
    let later = more_flights(rest)?;
    let small = rest.to_ascii_lowercase();
    let slope = [" rises ", " falls ", " changes "].iter().filter_map(|w| small.rfind(w).map(|i| (i, w.len(), w.trim()))).max_by_key(|x| x.0);
    let (front, rule) = match (later, slope) {
        (Some(_), Some(_)) => return Err("write one rule in a line: how much it may rise per flight, or the limit for the flights to come".into()),
        (Some((n, front)), None) => {
            let (at, long, up) = last_sign(front).ok_or("write the limit with <= or >= and its unit, such as <= 30 m/s² for 5 more flights")?;
            let own = head(front[..at].trim_end())?;
            let (v, unit) = amount(&front[at + long..], &own.0)?;
            let room = v.abs() * spare.unwrap_or(0.) / 100.;
            (own, Some(Rule { later: Some(n), least: (!up).then_some(v + room), most: up.then_some(v - room), unit }))
        }
        (None, Some((at, long, way))) => {
            if spare.is_some() {
                return Err("\"to spare\" is for a limit in the flights to come, such as <= 30 m/s² for 5 more flights with 10 % to spare".into());
            }
            let own = head(rest[..at].trim_end())?;
            let much = rest[at + long..].trim();
            let much = ["<=", "≤", "no more than", "at most"].iter().find_map(|w| much.get(..w.len()).filter(|m| m.eq_ignore_ascii_case(w)).map(|_| much[w.len()..].trim())).ok_or_else(|| format!("write how much it {way} at most, such as {way} <= 0.5 m/s² per flight"))?;
            let much = last_word(much, "per flight").ok_or("write \"per flight\" behind the number and its unit")?;
            let (v, unit) = amount(much, &own.0)?;
            if v < 0. {
                return Err("write a number that is not below 0. \"falls\" is the word for a value that becomes smaller".into());
            }
            (own, Some(Rule { later: None, least: (way != "rises").then_some(-v), most: (way != "falls").then_some(v), unit }))
        }
        (None, None) => {
            if spare.is_some() {
                return Err("\"to spare\" is for a limit in the flights to come, such as <= 30 m/s² for 5 more flights with 10 % to spare".into());
            }
            let own = head(rest).map_err(|e| if last_sign(rest).is_some() { format!("{e}. For a limit write how it may change, such as rises <= 0.5 m/s² per flight, or <= 30 m/s² for 5 more flights") } else { e })?;
            (own, None)
        }
    };
    let (name, of, time) = front;
    let asked = Asked { name, of, time, rule };
    let unit = asked.rule.as_ref().map_or(String::new(), |r| if r.later.is_some() { r.unit.into() } else { format!("{} per flight", r.unit).trim().to_string() });
    let (least, most, later) = asked.rule.as_ref().map_or((None, None, None), |r| (r.least, r.most, r.later));
    let what = if later.is_some() { LATER } else { SLOPE };
    let l = Limit { text: line.trim().into(), file: file.map(String::from), of: asked.title(&day::today(&asked.name)), what, least, most, unit, requirement };
    Ok(Some((asked, l)))
}

/// The signals that a line about a trend needs. None when it is another line.
pub fn names(l: &Limit) -> Option<Vec<String>> {
    is(&l.text).then(|| read(&l.text).ok().flatten().map(|x| x.0.names()).unwrap_or_default())
}

// ---- The line through the points ----

/// The line of least squares through one number for each flight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub n: usize,
    /// Its value at flight 0, and how much it rises per flight.
    pub start: f64,
    pub slope: f64,
    /// How far the slope may be off, with 95 % confidence.
    pub off: f64,
    /// The standard deviation of the points around it, with n - 2.
    pub scatter: f64,
    middle: f64,
    /// The sum of the squares of the flight numbers around their middle.
    wide: f64,
    /// How far each number may be off by the way its log has it, and the sum of the distances from the middle.
    doubt: f64,
    far: f64,
}

/// The line through these points. None with fewer than three, or when all stand at one place.
pub fn line(x: &[f64], y: &[f64], doubt: f64) -> Option<Line> {
    let n = x.len().min(y.len());
    if n < 3 {
        return None;
    }
    let of = n as f64;
    let (mx, my) = (x[..n].iter().sum::<f64>() / of, y[..n].iter().sum::<f64>() / of);
    let wide: f64 = x[..n].iter().map(|x| (x - mx).powi(2)).sum();
    if !(wide > 0.) {
        return None;
    }
    let slope = x[..n].iter().zip(y).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / wide;
    let start = my - slope * mx;
    let left: f64 = x[..n].iter().zip(y).map(|(x, y)| (y - start - slope * x).powi(2)).sum();
    let scatter = (left / (of - 2.)).sqrt();
    let far: f64 = x[..n].iter().map(|x| (x - mx).abs()).sum();
    let l = Line { n, start, slope, off: quarter_fit::t95(of - 2.) * scatter / wide.sqrt() + doubt * far / wide, scatter, middle: mx, wide, doubt, far };
    (l.slope.is_finite() && l.start.is_finite() && l.off.is_finite()).then_some(l)
}

impl Line {
    pub fn at(&self, x: f64) -> f64 {
        self.start + self.slope * x
    }

    /// How far off it may be at `x` with 95 % confidence: the line itself, or one more flight there.
    pub fn off_at(&self, x: f64, one_flight: bool) -> f64 {
        let share = 1. / self.n as f64 + (x - self.middle).powi(2) / self.wide + if one_flight { 1. } else { 0. };
        let digits = self.doubt * (1. + (x - self.middle).abs() * self.far / self.wide) + if one_flight { self.doubt } else { 0. };
        quarter_fit::t95(self.n as f64 - 2.) * self.scatter * share.sqrt() + digits
    }
}

/// The standard deviation of samples, with n - 1. None with fewer than two. The mean is taken off first, so that numbers that
/// differ in their last digits only lose none of them.
pub fn deviation(v: &[f64]) -> Option<f64> {
    if v.len() < 2 {
        return None;
    }
    let n = v.len() as f64;
    let mean = v.iter().sum::<f64>() / n;
    // The second sum is what rounding left in the mean.
    let (squares, rest) = v.iter().fold((0., 0.), |(s, r), v| (s + (v - mean).powi(2), r + (v - mean)));
    Some(((squares - rest * rest / n).max(0.) / (n - 1.)).sqrt())
}

// ---- The flights ----

/// The number of one flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// Its place in `Day::files`, and its place in time, from 1. 0 when the order is not known.
    pub file: usize,
    pub number: usize,
    pub value: Option<f64>,
    /// How long the part of the flight was that it is of, and its samples.
    pub seconds: f64,
    pub samples: usize,
    /// Why it does not count, though it should.
    pub why: String,
    /// Why this flight has no such number and needs none: it was never in hover.
    pub without: String,
    doubt: f64,
}

impl Point {
    pub fn counts(&self) -> bool {
        self.value.is_some() && self.why.is_empty()
    }
}

/// A trend of one channel.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    pub limit: usize,
    /// The channel, and "Vibration mean in hover".
    pub channel: String,
    pub title: String,
    pub unit: String,
    pub points: Vec<Point>,
    pub line: Option<Line>,
    /// What was found, in words, and how the order of the flights was known.
    pub says: String,
    pub order: String,
    pub later: Option<usize>,
}

/// The trend that an answer is about. `Verdict::channel` is its place when the answer belongs to no flight.
pub fn of<'a>(d: &'a Day, v: &Verdict) -> Option<&'a Trend> {
    if v.file.is_some() {
        return None;
    }
    d.trends.get(v.channel?).filter(|t| t.limit == v.limit)
}

/// The flights in the order in which they flew, and how that is known.
fn order(d: &Day, flights: &[usize]) -> Result<(Vec<usize>, &'static str), String> {
    let sorted = |of: &dyn Fn(&File) -> Option<Start>, how: &'static str| -> Option<Result<(Vec<usize>, &'static str), String>> {
        let mut all: Vec<(usize, Start)> = flights.iter().map(|i| Some((*i, of(&d.files[*i])?))).collect::<Option<_>>()?;
        let key = |s: &Start| match s { Start::Utc(at) => *at, Start::Named { at, .. } => *at };
        all.sort_by(|a, b| key(&a.1).total_cmp(&key(&b.1)));
        if let Some(w) = all.windows(2).find(|w| before(w[0].1, w[1].1) != Some(true)) {
            return Some(Err(format!("Which of {} and {} flew first is not known. Write the date and the time in their names, such as 2026-12-24_09-30-00.", d.files[w[0].0].name, d.files[w[1].0].name)));
        }
        Some(Ok((all.into_iter().map(|x| x.0).collect(), how)))
    };
    // All by one clock: a time from a GPS and one from a name are not compared.
    if let Some(r) = sorted(&|f| f.utc.map(Start::Utc), "by the GPS time of their logs") {
        return r;
    }
    if let Some(r) = sorted(&by_name, "by the date and time in their names") {
        return r;
    }
    let lost = flights.iter().map(|i| &d.files[*i]).find(|f| start_of(f).is_none());
    Err(match lost {
        Some(f) => format!("When {} flew is not known: its log has no GPS time. Write the date and the time in its name, such as 2026-12-24_09-30-00.", f.name),
        None => "Some logs have a GPS time and others only a time in their name, and those cannot be compared. Write the date and the time in every name, such as 2026-12-24_09-30-00.".into(),
    })
}

/// The channels of a log that a name asks for: the log's own column of that name first, as for every limit.
fn channels<'a>(f: &'a File, name: &str) -> Vec<&'a Channel> {
    let of_log = |c: &Channel| c.from == c.name;
    let named: Vec<&Channel> = f.channels.iter().filter(|c| !c.made && of_log(*c) && day::named(name, &c.name)).collect();
    if !named.is_empty() && day::own_name(name) {
        return named;
    }
    f.channels.iter().filter(|c| !c.made && !of_log(*c) && match day::plain_name(name) { Some(n) => day::kind(&c.name) == n, None => day::meant(name, &c.name) }).collect()
}

/// The number over these times, of samples that are numbers. The mean is over time and comes from `day::measure`.
fn number(of: Of, s: &Series, spans: &[Span], mean: Option<f64>) -> (Option<f64>, usize) {
    let v: Vec<f64> = s.t.iter().zip(&s.v).filter(|(t, v)| v.is_finite() && spans.iter().any(|p| **t >= p.from && **t <= p.to)).map(|x| *x.1).collect();
    let value = match of {
        Of::Mean => mean,
        Of::Max => v.iter().copied().reduce(f64::max),
        Of::Min => v.iter().copied().reduce(f64::min),
        Of::Worst => v.iter().copied().reduce(|a, b| if b.abs() > a.abs() { b } else { a }),
        Of::Deviation => deviation(&v),
    };
    (value, v.len())
}

/// Why a flight cannot stand in one line with the others: its log gives the signal, or one of the condition, in W and another log in
/// mW, or gives no unit where another one gives mW. Pilot knows neither, and a rule with "no unit" takes the raw numbers.
fn other_unit(a: &Asked, d: &Day, flights: &[usize], i: usize, name: &str) -> Option<String> {
    a.names().iter().enumerate().find_map(|(at, n)| {
        channels(&d.files[i], n).into_iter().filter(|c| at > 0 || c.name == name).find_map(|c| {
            let (k, first) = flights.iter().find_map(|k| channels(&d.files[*k], n).into_iter().find(|o| o.name == c.name && !o.odd_unit.is_empty()).map(|o| (*k, o.odd_unit.as_str())))?;
            let mine = if c.odd_unit.is_empty() { c.unit.as_deref().unwrap_or("") } else { c.odd_unit.as_str() };
            let says = if mine.is_empty() { format!("The log gives no unit for {}", c.name) } else { format!("The log has {} in {mine}", c.name) };
            (mine != first).then(|| format!("{says}, and {} has it in {first}.", d.files[k].name))
        })
    })
}

fn measured(a: &Asked, d: &Day, flights: &[usize], i: usize, name: &str, unit: &str) -> Point {
    let f = &d.files[i];
    let mut p = Point { file: i, number: 0, value: None, seconds: 0., samples: 0, why: String::new(), without: String::new(), doubt: 0. };
    let whole = f.all(d.whole);
    let all = f.spans(whole);
    if !whole && f.knows_air && f.air.is_empty() {
        p.without = "It never took off.".into();
        return p;
    }
    if let Some(why) = day::no_time(f, whole, &all, None) {
        p.why = why;
        return p;
    }
    let Some(c) = channels(f, &a.name).into_iter().find(|c| c.name == name) else {
        p.why = "The log has no such signal.".into();
        return p;
    };
    if !c.why.is_empty() {
        p.why = c.why.clone();
        return p;
    }
    if c.unit.as_deref().unwrap_or("") != unit {
        p.why = match &c.unit {
            None => "The log gives no unit for this signal.".into(),
            Some(u) => format!("The log has this signal in {}, and the trend is {}.", if u.is_empty() { "no unit" } else { u }, if unit.is_empty() { "without a unit".into() } else { format!("in {unit}") }),
        };
        return p;
    }
    if let Some(why) = other_unit(a, d, flights, i, name) {
        p.why = why;
        return p;
    }
    let missing = |n: &str| d.near(n);
    let mode = match &a.time { Time::Mode(m) => Some(m.as_str()), Time::Hover(_) => f.modes.iter().map(|m| m.name.as_str()).find(|m| m.eq_ignore_ascii_case("hover")), _ => None };
    let spans = match (&a.time, mode) {
        (Time::All, _) => all,
        (_, Some(m)) => day::in_mode(&all, &f.modes, m),
        (Time::While(part) | Time::Hover(part), None) => match joined::times(part, (a.name.as_str(), c), f, &all, whole, &missing) {
            Ok(s) => s,
            Err(why) => {
                p.why = why;
                return p;
            }
        },
        (Time::Mode(_), None) => vec![],
    };
    if spans.is_empty() {
        // Without any mode in the log nobody knows whether it was in this one.
        match mode {
            Some(m) if f.modes.is_empty() => p.why = format!("The log gives no flight modes, so \"{m}\" cannot be found."),
            Some(m) => p.without = format!("It was never in {m}."),
            None => p.without = format!("There was no such time of {} s or longer.", joined::STRETCH_S),
        }
        return p;
    }
    let n = day::measure(c, &spans, whole);
    // What makes any limit on this channel open makes its number open too. This limit asks for nothing, so it only says that.
    let plain = Limit { text: String::new(), file: None, of: c.name.clone(), what: ALL, least: None, most: None, unit: unit.into(), requirement: None };
    if let Answer::NotChecked(why) = day::judge(&plain, f, c, n.as_ref(), whole, (&spans, mode, None)).1 {
        p.why = why;
    } else if let Some(why) = c.far(&spans).filter(|_| a.of == Of::Max) {
        p.why = why;
    } else if !f.skipped.is_empty() {
        p.why = format!("A part of the log could not be read: {}.", f.skipped.join("; "));
    }
    // The highest cell stands in a curve of its own.
    let s: Cow<Series> = match &c.cells { Some(cells) if a.of == Of::Max => Cow::Borrowed(&cells.high), _ => c.shown(&spans) };
    (p.value, p.samples) = number(a.of, &s, &spans, n.as_ref().map(|n| n.mean));
    p.value = p.value.filter(|v| v.is_finite());
    p.seconds = spans.iter().map(|s| s.to - s.from).sum();
    p.doubt = c.doubt;
    if p.why.is_empty() {
        if p.value.is_none() {
            p.why = "It has too few samples in that time.".into();
        }
        for o in &c.others {
            let mean = day::measure(&Channel { series: o.series.clone(), ..Channel::default() }, &spans, whole).map(|n| n.mean);
            let theirs = number(a.of, &o.series, &spans, mean).0;
            if p.value.zip(theirs).is_none_or(|(a, b)| (a - b).abs() > c.doubt.max(1e-9 * a.abs())) {
                p.why = format!("{} different, so its number is not certain.", o.says);
            }
        }
    }
    p
}

/// The answer to a rule, with its value and what is said of it.
fn decide(r: &Rule, t: &Trend, last: usize) -> (Option<f64>, Answer, String) {
    let used: Vec<&Point> = t.points.iter().filter(|p| p.counts()).collect();
    let open = |v, why: String| (v, Answer::NotChecked(why), String::new());
    let Some(l) = t.line.filter(|_| used.len() >= LEAST) else {
        return open(None, format!("A trend needs {LEAST} flights with a value, and there {}.", match used.len() { 1 => "is 1".to_string(), n => format!("are {n}") }));
    };
    // The dust of a sum in a computer is not beyond a limit, as quarter_report::limits::hold has it.
    let over = |a: f64, b: f64| a - b > 1e-12 * a.abs().max(b.abs());
    let beyond = |v: f64| r.most.is_some_and(|m| over(v, m)) || r.least.is_some_and(|m| over(m, v));
    let per = |v: f64| text(v, &format!("{} per flight", r.unit).trim().to_string());
    let Some(more) = r.later else {
        let (low, high) = (l.slope - l.off, l.slope + l.off);
        let says = format!("{} flights, {} ± {} with 95 % confidence", l.n, per(l.slope), per(l.off));
        return if r.most.is_some_and(|m| over(low, m)) || r.least.is_some_and(|m| over(m, high)) {
            (Some(l.slope), Answer::Crossed, says)
        } else if beyond(low) || beyond(high) {
            open(Some(l.slope), format!("The change is between {} and {} with 95 % confidence, from {} flights. It takes more flights to tell.", per(low), per(high), l.n))
        } else {
            (Some(l.slope), Answer::Held, says)
        };
    };
    let of = |v: f64| text(v, r.unit);
    // A flight that is there already with this limit crossed: nothing has to be worked out.
    if let Some(p) = used.iter().find(|p| p.value.is_some_and(|v| beyond(v) && r.most.into_iter().chain(r.least).all(|m| (v - m).abs() >= p.doubt))) {
        return (p.value, Answer::Crossed, format!("flight {} of {} is beyond it already", p.number, last));
    }
    // No line is drawn on by more flights than there are.
    let reach = more.min(l.n);
    let ends = [last as f64 + 1., (last + reach) as f64];
    // The furthest of both ends to the side of the limit: how far a line and its doubt go is never more in between.
    let worst = |one: bool, k: f64| ends.iter().map(|x| (l.at(*x), k * l.off_at(*x, one))).map(|(v, e)| if r.most.is_some() { v + e } else { v - e }).reduce(|a, b| if r.most.is_some() { a.max(b) } else { a.min(b) }).unwrap_or(f64::NAN);
    let then = l.at(ends[1]);
    let says = format!("{} flights, at flight {} it is {} ± {} for a single flight with 95 % confidence", l.n, last + reach, of(then), of(l.off_at(ends[1], true)));
    if beyond(worst(false, -1.)) {
        (Some(then), Answer::Crossed, says)
    } else if beyond(worst(true, 1.)) {
        open(Some(then), format!("At flight {} it is {} ± {} for a single flight with 95 % confidence, from {} flights. That may be beyond the limit.", last + reach, of(then), of(l.off_at(ends[1], true)), l.n))
    } else if reach < more {
        open(Some(then), format!("{more} more flights are further than {} flights can tell. For {reach} more it keeps the limit.", l.n))
    } else {
        (Some(then), Answer::Held, says)
    }
}

/// Holds one line of the limits against the flights that it is for: one trend for each channel that it means, with its answer when
/// it has a rule or when nothing could be found.
pub(crate) fn judge(d: &Day, limit: usize, l: &Limit, fitting: &[usize]) -> Vec<(Trend, Option<(Option<f64>, Answer)>)> {
    let Ok(Some((a, _))) = read(&l.text) else { return vec![] };
    // The same flight twice is one flight.
    let flights: Vec<usize> = fitting.iter().copied().filter(|i| d.copy_of(*i).is_none_or(|k| !fitting.contains(&k))).collect();
    let readable: Vec<usize> = flights.iter().copied().filter(|i| d.files[*i].refused.is_none()).collect();
    let mut all: Vec<String> = vec![];
    for c in readable.iter().flat_map(|i| channels(&d.files[*i], &a.name)) {
        if !all.contains(&c.name) {
            all.push(c.name.clone());
        }
    }
    all.sort_by_cached_key(|n| day::by_number(n));
    let empty = |channel: String| Trend { limit, title: a.title(&channel), channel, unit: String::new(), points: vec![], line: None, says: String::new(), order: String::new(), later: a.rule.as_ref().and_then(|r| r.later) };
    if all.is_empty() {
        let why = format!("No log has a signal with this name.{}", d.near(&a.name));
        return vec![(Trend { says: why.clone(), ..empty(day::today(&a.name)) }, Some((None, Answer::NotChecked(why))))];
    }
    // One of these makes every trend open: which flight is which has to be known.
    let unread = flights.iter().find(|i| d.files[**i].refused.is_some()).map(|i| format!("{} could not be read, so its number is missing.", d.files[*i].name));
    let mut vehicles: Vec<&str> = readable.iter().filter_map(|i| d.files[*i].aircraft.as_deref()).collect();
    vehicles.sort_unstable();
    vehicles.dedup();
    let mixed = (vehicles.len() > 1).then(|| format!("The flights are of {} different vehicles. Put each vehicle in a folder of its own, or name its logs in front, such as a*.ulg: Trend: ...", vehicles.len()));
    // A log of the bench is no flight, and has no place among them.
    let flew: Vec<usize> = readable.iter().copied().filter(|i| { let f = &d.files[*i]; f.all(d.whole) || !f.knows_air || !f.air.is_empty() }).collect();
    let ordered = order(d, &flew);
    all.into_iter().map(|channel| {
        let mut t = empty(channel);
        let first = readable.iter().flat_map(|i| channels(&d.files[*i], &a.name)).find(|c| c.name == t.channel && c.why.is_empty());
        t.unit = a.rule.as_ref().map_or_else(|| first.and_then(|c| c.unit.clone()).unwrap_or_default(), |r| r.unit.into());
        let (row, how) = match &ordered { Ok((o, how)) => (o.clone(), *how), Err(_) => (flew.clone(), "") };
        t.order = how.into();
        t.points = row.iter().enumerate().map(|(n, i)| Point { number: if how.is_empty() { 0 } else { n + 1 }, ..measured(&a, d, &row, *i, &t.channel, &t.unit) }).collect();
        if ordered.is_ok() && mixed.is_none() {
            let used: Vec<&Point> = t.points.iter().filter(|p| p.counts()).collect();
            let (x, y): (Vec<f64>, Vec<f64>) = used.iter().filter_map(|p| Some((p.number as f64, p.value?))).unzip();
            t.line = line(&x, &y, used.iter().map(|p| p.doubt).fold(0., f64::max)).filter(|_| x.len() >= LEAST);
        }
        let Some(r) = &a.rule else {
            let l = t.line.map(|l| format!("{} flights, {} ± {} per flight with 95 % confidence", l.n, text(l.slope, &t.unit), text(l.off, &t.unit)));
            t.says = mixed.clone().or_else(|| ordered.as_ref().err().cloned()).or(l).unwrap_or_else(|| format!("Fewer than {LEAST} flights have a value, so there is no trend"));
            return (t, None);
        };
        let (value, mut answer, says) = match mixed.as_ref().or(ordered.as_ref().err()) {
            Some(why) => (None, Answer::NotChecked(why.clone()), String::new()),
            None => decide(r, &t, row.len()),
        };
        // A number that should be there and is not could have changed what held.
        let lost = unread.clone().or_else(|| t.points.iter().find(|p| !p.why.is_empty()).map(|p| format!("{} does not count: {}", d.files[p.file].name, p.why)));
        if let Some(lost) = lost {
            answer = match answer {
                Answer::NotChecked(why) if mixed.is_none() && ordered.is_ok() => Answer::NotChecked(format!("{why} {lost}")),
                Answer::Held => Answer::NotChecked(lost),
                other => other,
            };
        }
        t.says = if says.is_empty() { answer.why().to_string() } else { says };
        (t, Some((value, answer)))
    }).collect()
}

// ---- What is shown ----

/// One line for each flight: its place, its name, its number, and why it has none.
pub fn rows(d: &Day, t: &Trend) -> Vec<(String, String, String, String)> {
    t.points.iter().map(|p| {
        let note = if p.why.is_empty() { p.without.clone() } else { format!("Does not count. {}", p.why) };
        (if p.number == 0 { String::new() } else { p.number.to_string() }, d.files[p.file].name.clone(), p.value.map_or(String::new(), |v| text(v, &t.unit)), note)
    }).collect()
}

/// The table of a trend, and its picture when the flights are in order.
fn parts_of(d: &Day, t: &Trend) -> Vec<Part> {
    let table = Table {
        title: format!("Trend: {}", t.title),
        head: ["No.", "Flight", "Began", "Value", "Time", "Samples", "Note"].map(String::from).to_vec(),
        rows: t.points.iter().zip(rows(d, t)).map(|(p, (number, name, value, note))| {
            vec![number.into(), name.into(), crate::day_rows::began(&d.files[p.file]).into(), p.value.map_or(Cell::Empty, |v| Cell::Shown(v, value)), if p.seconds > 0. { Cell::Shown(p.seconds, format!("{:.1} s", p.seconds)) } else { Cell::Empty }, if p.samples > 0 { Cell::Shown(p.samples as f64, p.samples.to_string()) } else { Cell::Empty }, note.into()]
        }).collect(),
    };
    let mut out = vec![Part::Table(table)];
    let l = &d.limits.all[t.limit];
    let said = format!("{}.", crate::day_out::upper(t.says.trim_end_matches('.')));
    let used: Vec<&Point> = t.points.iter().filter(|p| p.counts() && p.number > 0).collect();
    if used.len() < 2 {
        out.push(Part::Text(said));
        return out;
    }
    // As far as the line is drawn on.
    let more = t.later.zip(t.line).map_or(0, |(m, l)| m.min(l.n));
    let x: Vec<f64> = (1..=t.points.len() + more).map(|n| n as f64).collect();
    let y: Vec<f64> = x.iter().map(|x| used.iter().find(|p| p.number as f64 == *x).and_then(|p| p.value).unwrap_or(f64::NAN)).collect();
    let mut over: Vec<(String, Vec<f64>)> = vec![];
    if let Some(l) = t.line {
        over.push(("Line".into(), x.iter().map(|x| l.at(*x)).collect()));
    }
    if t.later.is_some() {
        over.extend(l.most.or(l.least).map(|m| ("Limit".to_string(), vec![m; x.len()])));
    }
    let plot = Plot { x_label: "Flight".into(), y_label: t.channel.clone(), y_unit: t.unit.clone(), name: "One flight".into(), dots: true, over, ..Plot::default() };
    out.push(Part::Curve(Curve { title: t.title.clone(), aside: l.text.clone(), x, y, facts: vec![("Flights in order".into(), t.order.clone())], note: said, plot: Some(plot), ..Curve::default() }));
    out
}

pub fn parts(d: &Day) -> Vec<Part> {
    d.trends.iter().flat_map(|t| parts_of(d, t)).collect()
}

/// For a terminal: each flight in a line, and what the line through them says.
pub fn words(d: &Day) -> String {
    let mut out = String::new();
    for t in &d.trends {
        out += &format!("Trend: {}{}\n", t.title, if t.order.is_empty() { String::new() } else { format!(", {}", t.order) });
        for (number, name, value, note) in rows(d, t) {
            out += format!("  {number:>3}  {name}  {value}  {note}").trim_end();
            out += "\n";
        }
        out += &format!("  {}.\n", crate::day_out::upper(t.says.trim_end_matches('.')));
    }
    out
}

pub fn json(d: &Day) -> Vec<Value> {
    d.trends.iter().map(|t| {
        let points: Vec<Value> = t.points.iter().map(|p| json!({"number": (p.number > 0).then_some(p.number), "file": d.files[p.file].name, "value": p.value, "seconds": p.seconds, "samples": p.samples, "counts": p.counts(), "why_not": if p.why.is_empty() { &p.without } else { &p.why }})).collect();
        json!({"limit": d.limits.all[t.limit].text, "channel": t.channel, "of": t.title, "unit": t.unit, "order": t.order, "says": t.says, "flights": points, "line": t.line.map(|l| json!({"flights": l.n, "at_flight_0": l.start, "per_flight": l.slope, "per_flight_off_95": l.off, "scatter": l.scatter}))})
    }).collect()
}
