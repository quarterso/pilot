//! From one flying day to the next: the folders of earlier days, the limits that can be taken over from one, and the last good
//! flight when it is not in the folder of today.
//!
//! Nothing here writes. A limit counts only when a person took it over, and a flight of an earlier day is only compared with: it
//! is in no count, headline or report of today.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use quarter_report::limits::{fits, Limits};

use crate::day::{self, Answer, Channel, Day, File, Verdict, LIMITS};
use crate::since::Since;

/// How many earlier folders are offered, at most.
pub const MOST: usize = 3;
/// So many entries of a folder are looked at to see whether it is one of a flying day. A larger one is a store of other things.
const LOOKED_AT: usize = 2_000;

/// The folder of an earlier day.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub folder: PathBuf,
    /// Its name. With the folder around it, when that is not the one around today's.
    pub name: String,
    /// The date in its name, as days since 1970, or the day that it was last changed.
    pub date: Option<i64>,
    pub changed: Option<i64>,
    /// Its limits as they stand in the file, and how many of them can be read.
    pub text: String,
    pub limits: usize,
    pub logs: usize,
}

impl Place {
    /// "day-23, 2026-12-23": the name says the day itself, or else when the folder was changed.
    pub fn says(&self) -> String {
        match (self.date, self.changed) {
            (Some(_), _) | (None, None) => self.name.clone(),
            (None, Some(day)) => format!("{}, last changed {}", self.name, crate::vehicle::date(day)),
        }
    }

    /// Where limits are from, with the day: "the folder P1 (last changed 2026-12-24)". The day stands once when the name has it.
    pub fn whence(&self) -> String {
        let day = match (self.date, self.changed) {
            (Some(day), _) => crate::vehicle::date(day),
            (None, Some(day)) => format!("last changed {}", crate::vehicle::date(day)),
            (None, None) => String::new(),
        };
        if day.is_empty() || self.name.contains(&day) { format!("the folder {}", self.name) } else { format!("the folder {} ({day})", self.name) }
    }

    pub fn limits_text(&self) -> String {
        format!("{} {}", self.limits, if self.limits == 1 { "limit" } else { "limits" })
    }

    pub fn logs_text(&self) -> String {
        format!("{} {}", self.logs, if self.logs == 1 { "log" } else { "logs" })
    }

    /// The limits to put into the box of today, with where they are from in the first line. The title of that day goes: it would
    /// else stand over the report of today.
    pub fn taken(&self) -> String {
        let mut titled = false;
        let rest: Vec<&str> = self.text.trim_start_matches('\u{feff}').lines().filter(|l| {
            let title = !titled && l.trim_start().strip_prefix('#').is_some_and(|t| !t.trim().is_empty());
            titled |= title;
            !title
        }).collect();
        format!("# From {}/{LIMITS}\n{}\n", self.name, rest.join("\n").trim_end())
    }
}

/// Whether a line of the limits only says where they were taken from. It is no title.
pub fn says_where_from(title: &str) -> bool {
    title.starts_with("From ") && title.ends_with(&format!("/{LIMITS}"))
}

/// The folder around another one, which may be written in two ways: with a link in it, or with "..".
fn whole(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// A name without its digits: "day-23" and "day-24" are days of one row.
fn stem(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// Whether limits or logs lie right in this folder.
fn holds_a_day(folder: &Path) -> bool {
    let Ok(all) = std::fs::read_dir(folder) else { return false };
    all.take(LOOKED_AT).flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        !name.starts_with('.') && (name == LIMITS || day::is_log(Path::new(&name)))
    })
}

/// The folders of earlier days: those beside this one, and those that were opened lately. The nearest first. A folder that is
/// known to be of a later day is not in it, and none of Pilot's own `examples`, but for the days that belong to an example that
/// is open. Slow with a network folder, so never on the thread of a window.
pub fn places(folder: &Path, recent: &[PathBuf], examples: &Path) -> Vec<Place> {
    let (me, own) = (whole(folder), whole(examples));
    let my_name = me.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let my_date = crate::vehicle::find_day(&my_name);
    let example = me.starts_with(&own);
    let mut all: Vec<PathBuf> = vec![];
    if let Some(up) = me.parent().filter(|up| *up != own) {
        // A link may lead in a circle, or to another computer.
        let beside = std::fs::read_dir(up).into_iter().flatten().take(LOOKED_AT).flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.'));
        all.extend(beside.map(|e| e.path()));
    }
    let beside = all.len();
    if !example {
        all.extend(recent.iter().filter(|p| p.is_dir()).map(|p| whole(p)).filter(|p| !p.starts_with(&own)));
    }
    // What is known of the order, then beside this folder before elsewhere, then the nearest day, then the nearest name.
    let mut found: Vec<((bool, bool, Reverse<i64>, Reverse<String>), PathBuf)> = vec![];
    for (i, p) in all.into_iter().enumerate() {
        if p.starts_with(&me) || me.starts_with(&p) || found.iter().any(|f| f.1 == p) {
            continue;
        }
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (date, key) = (crate::vehicle::find_day(&name), day::by_number(&name));
        let known = match (date, my_date) {
            (Some(theirs), Some(mine)) if theirs > mine => continue,
            // Two folders of one day: the name decides, when it can.
            (Some(theirs), Some(mine)) if theirs < mine => true,
            _ if stem(&name) == stem(&my_name) => {
                if key > day::by_number(&my_name) {
                    continue;
                }
                true
            }
            // A folder beside this one with some other name is not looked into: beside it may lie all that a person has.
            _ if i < beside && date.is_none() => continue,
            _ => false,
        };
        found.push(((!known, i >= beside, Reverse(date.unwrap_or(i64::MIN)), Reverse(key)), p));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let place = |p: PathBuf, elsewhere: bool| {
        if !holds_a_day(&p) {
            return None;
        }
        let own_name = p.file_name()?.to_string_lossy().into_owned();
        let around = p.parent().and_then(Path::file_name).filter(|_| elsewhere).map(|n| format!("{}/", n.to_string_lossy()));
        // Not there, or not to be read: there is nothing to take over.
        let text = quarter_report::read_text(p.join(LIMITS), 1 << 20).unwrap_or_default();
        let logs = day::list(&p).map_or(0, |l| l.logs.len());
        let limits = day::written(&text).limits.all.len();
        let changed = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| (t.as_secs() / 86_400) as i64);
        (limits + logs > 0).then(|| Place { date: crate::vehicle::find_day(&own_name), name: format!("{}{own_name}", around.unwrap_or_default()), changed, text, limits, logs, folder: p.clone() })
    };
    // Some have limits and some have logs, and of both the nearest are wanted.
    let (mut out, mut with_limits, mut with_logs) = (vec![], 0, 0);
    for ((_, elsewhere, ..), p) in found {
        if with_limits >= MOST && with_logs >= MOST || out.len() >= 4 * MOST {
            break;
        }
        if let Some(x) = place(p, elsewhere) {
            with_limits += usize::from(x.limits > 0);
            with_logs += usize::from(x.logs > 0);
            out.push(x);
        }
    }
    out
}

/// A log without its curves: what `since` reads of it, and no more, so that the logs of many days do not fill the memory.
fn light(f: &File, name: String) -> File {
    File {
        path: f.path.clone(),
        name,
        sha256: f.sha256.clone(),
        refused: f.refused.clone(),
        software: f.software.clone(),
        length: f.length,
        knows_air: f.knows_air,
        plain: f.plain,
        landed: f.landed,
        channels: f.channels.iter().map(|c| Channel { name: c.name.clone(), from: c.from.clone(), unit: c.unit.clone(), why: c.why.clone(), ..Channel::default() }).collect(),
        signals: f.signals.clone(),
        skipped: f.skipped.clone(),
        undecoded: f.undecoded.clone(),
        cut: f.cut.clone(),
        build: f.build.clone(),
        hardware: f.hardware.clone(),
        aircraft: f.aircraft.clone(),
        utc: f.utc,
        params: f.params.clone(),
        whole: f.whole.clone(),
        changed: f.changed.clone(),
        // A good flight with a failsafe is named with it.
        looks: f.looks.clone(),
        ..File::default()
    }
}

/// An earlier day, read and checked against the limits of today. It has no curves.
#[derive(Debug, Clone, PartialEq)]
pub struct Back {
    /// The name of its folder, as it is shown.
    pub name: String,
    pub day: Day,
}

/// Reads the logs of an earlier folder one after the other and checks each against `limits`. `each` hears which log it is at,
/// from 0, and of how many. None when `stop` said so: then nothing is known of that day.
pub fn read(folder: &Path, name: &str, limits: &Limits, over_all: bool, each: &dyn Fn(usize, usize), stop: &dyn Fn() -> bool) -> Result<Option<Back>, String> {
    let mut l = day::list(folder)?;
    let mut d = Day::new(folder, &mut l, over_all);
    let ask = day::asked(limits);
    for (n, (path, file)) in l.logs.iter().enumerate() {
        if stop() {
            return Ok(None);
        }
        each(n, l.logs.len());
        let f = day::open(path, file, &ask);
        // Each log is checked by itself and then loses its curves.
        let mut one = Day::default();
        one.whole = over_all;
        let numbers = f.numbers(over_all);
        one.put(None, f, (numbers, over_all));
        one.hold((limits.clone(), over_all));
        d.verdicts.extend(one.verdicts.into_iter().filter(|v| v.file.is_some()).map(|v| Verdict { file: Some(n), ..v }));
        d.numbers.push(vec![]);
        d.files.push(light(&one.files[0], file.clone()));
    }
    if stop() {
        return Ok(None);
    }
    // A limit that a log has no signal for has no answer when the log is checked alone. It is not checked there, and never as if
    // it had not been asked: else a flight would be called good that nobody checked.
    // A trend is about all flights of its own folder, and no answer of one flight.
    for (k, limit) in limits.all.iter().enumerate().filter(|(_, l)| !crate::trends::is(&l.text)) {
        for i in 0..d.files.len() {
            let n = &d.files[i].name;
            let meant = limit.file.as_ref().is_none_or(|p| fits(p, n) || fits(p, n.rsplit(['/', '\\']).next().unwrap_or(n)));
            if meant && d.files[i].refused.is_none() && !d.verdicts.iter().any(|v| v.limit == k && v.file == Some(i)) {
                d.verdicts.push(Verdict { limit: k, file: Some(i), channel: None, value: None, at: None, answer: Answer::NotChecked("The log has no such signal.".into()), crossings: vec![] });
            }
        }
    }
    d.limits = limits.clone();
    Ok(Some(Back { name: name.into(), day: d }))
}

/// Today and the earlier days in one [`Day`], which is used for the comparison and for nothing else. The flights of today keep
/// their places.
fn joined(today: &Day, backs: &[Back]) -> Day {
    let mut d = Day::default();
    d.folder.clone_from(&today.folder);
    d.book.clone_from(&today.book);
    d.limits = today.limits.clone();
    d.whole = today.whole;
    d.files = today.files.iter().map(|f| light(f, f.name.clone())).collect();
    d.verdicts.clone_from(&today.verdicts);
    for b in backs {
        let from = d.files.len();
        d.files.extend(b.day.files.iter().map(|f| light(f, format!("{}/{}", b.name, f.name))));
        d.verdicts.extend(b.day.verdicts.iter().map(|v| Verdict { file: v.file.map(|i| i + from), ..v.clone() }));
        if d.book.is_none() {
            d.book.clone_from(&b.day.book);
        }
    }
    d.numbers = vec![vec![]; d.files.len()];
    d
}

/// What changed since the last good flight before `picked`, with the earlier days that were read. A good flight of today goes
/// first: then those days are not looked at.
pub fn since(today: &Day, backs: &[Back], picked: usize) -> Since {
    let own = crate::since::since(today, picked);
    if own.good.is_some() || backs.is_empty() {
        return own;
    }
    let d = joined(today, backs);
    let mut s = crate::since::since(&d, picked);
    // Which of the days a flight in the joined list is from.
    let mut end = today.files.len();
    let from = s.good.and_then(|g| backs.iter().find(|b| {
        end += b.day.files.len();
        g < end
    }));
    if let Some(b) = from {
        s.from = Some(format!("{} is from {}. It was checked against the limits of {}, and it is not in the result of this folder.", s.good_flight.clone().unwrap_or_default(), b.name, today.folder));
    }
    if today.book.is_none() {
        if let (Some(b), Some(note)) = (backs.iter().find(|b| b.day.book.is_some()), &mut s.work_note) {
            *note = format!("The logbook is the one of {}. {note}", b.name);
        }
    }
    s.counter = s.counter.map(|c| c.replace("in this folder", "in these folders"));
    s
}
