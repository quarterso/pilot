//! One flight log in memory: named signals, each with its own time base.
//!
//! A CSV log gives every signal the same time column. A ULog gives each topic its
//! own timestamps, so a signal carries its own time vector either way.

use std::collections::BTreeMap;
use std::fmt;

/// One signal: time in seconds (strictly increasing) and its values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    pub t: Vec<f64>,
    pub v: Vec<f64>,
}

// len and is_empty are for the app screens; tests use them today.
#[allow(dead_code)]
impl Series {
    pub fn len(&self) -> usize {
        self.t.len()
    }

    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }

    /// The value at time `x` by linear interpolation, or None outside the series.
    pub fn at(&self, x: f64) -> Option<f64> {
        let n = self.t.len();
        if n == 0 || x < self.t[0] || x > self.t[n - 1] {
            return None;
        }
        // First index with t >= x.
        let i = self.t.partition_point(|&ti| ti < x);
        if i < n && self.t[i] == x {
            return Some(self.v[i]);
        }
        if i == 0 {
            return Some(self.v[0]);
        }
        let (t0, t1) = (self.t[i - 1], self.t[i]);
        let (v0, v1) = (self.v[i - 1], self.v[i]);
        Some(v0 + (v1 - v0) * (x - t0) / (t1 - t0))
    }
}

/// The longest gap in a signal that is still read across, from its usual step: three steps, and a tenth of a second for a
/// fast one. An aircraft can roll over and back in a dropout of 0.9 s, so a limit is not judged across one. Pilot's choice.
pub fn allowed_gap(usual: f64) -> f64 {
    (3. * usual).max(0.1) * (1. + 1e-9)
}

/// A flight log: where it came from and its signals by name.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FlightLog {
    pub source: String,
    /// The first and last time of the rows of a table. A column that stops early keeps no trace of the rows after it.
    pub span: Option<(f64, f64)>,
    pub signals: BTreeMap<String, Series>,
    /// The vehicle's settings as the log has them. Only ULog has any.
    pub params: BTreeMap<String, f64>,
    /// Those of them that the vehicle keeps as whole numbers.
    pub whole: std::collections::BTreeSet<String>,
    /// The MAVLink type of a setting (6 is INT32, 9 is REAL32), where the log says it. A DataFlash log does not.
    pub param_types: BTreeMap<String, u8>,
    /// The MAVLink system and component that the settings belong to. Only a telemetry log says it.
    pub owner: Option<(u8, u8)>,
    /// Settings whose value, or whose value at the start of the log, cannot be determined. Nothing is written from such a log.
    pub params_unread: Vec<String>,
    /// How many settings the vehicle has, by its own word. Only a telemetry log says it, and it may hold fewer.
    pub params_of: Option<usize>,
    /// "PX4", "ArduPilot", "ROS", "Rocket" for an altimeter, or empty for a table.
    pub stack: &'static str,
    /// Units that the log itself names, by signal. Only newer ArduPilot logs do.
    pub units: BTreeMap<String, String>,
    /// What the log says of the vehicle and its software.
    pub info: BTreeMap<String, String>,
    /// When the logging began, by the log's own word and on its own clock. Only ULog says it.
    pub began: Option<f64>,
    /// The clock begins with the log, not when the vehicle was switched on (flight::from_start).
    pub from_start: bool,
    /// What the vehicle said while it flew.
    pub messages: Vec<Message>,
    /// Settings that somebody changed while it was on.
    pub changed: Vec<Setting>,
    /// Where the logger could not keep up.
    pub gaps: Vec<Gap>,
    /// Signals with two different numbers at one time, and when. Only the first was kept.
    pub twice: BTreeMap<String, Vec<f64>>,
    /// Bytes that belong to no message: the file is damaged there.
    pub torn: usize,
    /// The end of the file, when it could not be read.
    pub unread: Option<Unread>,
    /// The last line of a table has no line end and was read, so its last number may be cut inside (125 written, 12 kept).
    /// The line, counted from 1. A limit that the last row could change is then Not checked.
    pub perhaps_cut: Option<usize>,
    /// The last record of the log may be cut: every reader says so here, in the same way. A limit or a comparison that the
    /// signals it names could change is then Not checked.
    pub cut: Option<Cut>,
    /// What `cut` tells of can be missing anywhere in the log, and not only at its end. A part that ends before the last time
    /// that was read is then in doubt too.
    pub holes: bool,
    /// Kinds of message that were not read, and why. Only ULog has any.
    pub skipped: Vec<(String, String)>,
    /// The topics of a recording of a robot whose messages were passed over, because nobody here can decode them, and why. A topic
    /// that was read in full can still pass a limit. So this has to be said wherever an answer on the recording is given.
    pub undecoded: Vec<(String, String)>,
    /// The topics of a recording with messages that are not built as the file says, of which no number was read: no signal
    /// shows that something is missing. `compare` says so.
    pub silent: Vec<String>,
    /// The topics of a recording that were read and have more than their signals show: text, a list of more than 32 values,
    /// numbers over the limit of a recording, or a number that another of the same moment replaced. No limit asks for these.
    /// `compare` has to.
    pub partly: Vec<String>,
}

/// How the sentence on the topics that were not read begins. It is found again by this.
pub(crate) const TOPICS: &str = "Topics not read: ";

impl FlightLog {
    /// The topics that were not read, in a sentence that names `most` of them. None when each of them was read.
    pub fn topics_not_read(&self, most: usize) -> Option<String> {
        let named: Vec<String> = self.undecoded.iter().take(most).map(|(t, why)| format!("{t} ({})", why.trim_end_matches('.').chars().take(200).collect::<String>())).collect();
        let more = self.undecoded.len() - named.len();
        (!self.undecoded.is_empty()).then(|| format!("{TOPICS}{}{}. Damage in them can go unnoticed, and no result covers them.", named.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }))
    }
}

/// Signals of a binary log whose clock went back by more than a second and ran on from there, as when two logs stand in one file.
/// Only samples in the order of their time are kept, so that part was not read. One damaged time does not make such a signal.
#[derive(Debug, Clone, Default)]
pub(crate) struct Back {
    at: std::collections::HashMap<String, f64>,
    pub signals: std::collections::BTreeSet<String>,
}

impl Back {
    /// A sample at `t` that was not kept, after one at `last`.
    pub fn dropped(&mut self, signal: &str, t: f64, last: f64) {
        if last - t > 1. && self.at.insert(signal.to_string(), t).is_some_and(|p| t > p) {
            self.signals.insert(signal.to_string());
        }
    }

    /// Marks the log as not whole. A log that was already cut or damaged may then miss anything.
    pub fn mark(self, log: &mut FlightLog) {
        if self.signals.is_empty() {
            return;
        }
        log.holes = true;
        let signals = log.cut.is_none().then(|| self.signals.into_iter().collect());
        log.cut = Some(Cut {
            signals,
            dropped: true,
            why: "the clock of the log goes back and runs on from there, and what was written after that was not read".into(),
            fix: "Two logs may stand in one file. Copy the log off the vehicle again".into(),
        });
    }
}

/// The last record of a log may be cut: written only in part, as when the power went. A table's last line can lose the
/// end of its last number (125 written, 12 kept), or not be readable at all. A binary log's last message is lost whole.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cut {
    /// The signals whose values the cut record could change or hide. None: any signal, as when the reader cannot tell
    /// what kind of record it was.
    pub signals: Option<Vec<String>>,
    /// The record was not read at all. Otherwise it was read and a number in it may be short.
    pub dropped: bool,
    /// What happened, in words: "the file ends with no line end after line 31, so its last row may be cut".
    pub why: String,
    /// How to get a whole log.
    pub fix: String,
}

impl Cut {
    /// Whether the cut record could change this signal.
    pub fn touches(&self, signal: &str) -> bool {
        self.signals.as_ref().is_none_or(|s| s.iter().any(|x| x == signal))
    }

    /// The signals of a binary log that belong to one kind of message: "ATT" has "ATT.Roll", and "ATT_1.Roll" of its
    /// second instance.
    pub fn of_kind(log: &FlightLog, kind: &str) -> Vec<String> {
        log.signals.keys().filter(|s| s.split_once('.').is_some_and(|(k, _)| k == kind || k.strip_prefix(kind).and_then(|r| r.strip_prefix('_')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))).cloned().collect()
    }

    /// For a log with bytes inside it that belong to no message: a message of any kind can have been there.
    pub fn damaged(bytes: usize) -> Cut {
        Cut {
            signals: None,
            dropped: true,
            why: format!("the file is damaged inside ({bytes} bytes were not read), so messages may be missing"),
            fix: "Copy the log off the vehicle again. If the copy is the same, the log itself is damaged".into(),
        }
    }

    /// For a binary log whose last message was lost: of what kind it was, when the reader could tell.
    pub fn message(kind: Option<&str>, log: &FlightLog) -> Cut {
        Cut {
            signals: kind.map(|k| Cut::of_kind(log, k)),
            dropped: true,
            why: match kind {
                Some(k) => format!("the file ends in the middle of its last message, of {k}, so that message was not read"),
                None => "the file ends in the middle of its last message, and of what kind it was cannot be told, so it was not read".into(),
            },
            fix: "Copy the log off the vehicle again. If the copy ends the same way, the vehicle lost power while it wrote".into(),
        }
    }
}

/// The one path of every check of a single log (vibe, gps, track, rate, step, sensors, ending) for a last record that may be
/// cut. The check is run on the log without the value that may be cut, so a limit crossed before it stays FAIL and the cut
/// value decides nothing. A limit that held is then run again with the signals the cut could change taken away: when that
/// changes it, it read them, and it is Not checked, with what happened and how to get a whole log. One that does not
/// change stands as PASS.
///
/// A file that ends with bytes that were not read (it stops inside a message, or is damaged at the end) also does not know what came
/// after: a limit that holds is Not checked, unless `settled` says that its answer is about a part that ends before the last
/// time that was read (the person's own Span). In a log with `holes`, not even that is known. `settled` answers for each verdict: (stands over a cut last record, stands over bytes not read). A limit that was crossed in what was read stays crossed.
pub fn mind_cut<S, D>(log: &FlightLog, table: fn(&[quarter_report::Verdict]) -> quarter_report::Table, settled: impl Fn(&S, &D, &quarter_report::Verdict, f64) -> (bool, bool), run: impl Fn(&FlightLog) -> Result<(S, D, quarter_report::Report), String>) -> Result<(S, D, quarter_report::Report), String> {
    use quarter_report::{Answer, Part};
    let last = log.signals.values().filter_map(|s| s.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
    let (spec, done, mut r) = mind_record(log, table, &settled, last, &run)?;
    let topics = log.topics_not_read(3);
    if let Some(u) = log.unread {
        let why = format!("the file ends in the middle of a message, {} of {} bytes not read: what came after is not known. Copy the log off the vehicle again; if the copy ends the same way, the vehicle lost power while it wrote", u.bytes, u.of);
        let mut changed = false;
        for v in r.verdicts.iter_mut().filter(|v| v.answer == Answer::Held) {
            if !settled(&spec, &done, v, last).1 {
                v.answer = Answer::NotChecked(why.clone());
                changed = true;
            }
        }
        if changed {
            let t = table(&r.verdicts);
            if let Some(p) = r.parts.iter_mut().find(|p| matches!(p, Part::Table(x) if x.title == t.title)) {
                *p = Part::Table(t);
            }
            r.summary = r.worst_margin_line();
            if r.summary.is_empty() {
                r.summary = r.headline();
            }
        }
    }
    // A limit on a topic that was read in full may pass. The summary is on the page, in the words and in the JSON.
    if let Some(said) = topics {
        r.summary = format!("{} {said}", r.summary).trim_start().to_string();
    }
    Ok((spec, done, r))
}

fn mind_record<S, D>(log: &FlightLog, table: fn(&[quarter_report::Verdict]) -> quarter_report::Table, settled: &impl Fn(&S, &D, &quarter_report::Verdict, f64) -> (bool, bool), last: f64, run: &impl Fn(&FlightLog) -> Result<(S, D, quarter_report::Report), String>) -> Result<(S, D, quarter_report::Report), String> {
    use quarter_report::{Answer, Part};
    let Some(cut) = &log.cut else { return run(log) };
    // A value that was read and may be short (125 written as 12) is taken out. A record that was lost is not in the log.
    let mut kept = log.clone();
    if !cut.dropped {
        let end = log.signals.values().filter_map(|s| s.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
        for (_, s) in kept.signals.iter_mut().filter(|(n, _)| cut.touches(n)) {
            if s.t.last() == Some(&end) {
                s.t.pop();
                s.v.pop();
            }
        }
    }
    let (spec, done, mut r) = run(&kept)?;
    let settled_now: Vec<bool> = r.verdicts.iter().map(|v| { let (a, b) = settled(&spec, &done, v, last); !log.holes && if log.unread.is_some() { b } else { a } }).collect();
    let mut blind = kept.clone();
    blind.signals.retain(|n, _| !cut.touches(n));
    let other = run(&blind).ok().map(|o| o.2.verdicts);
    let mut why = cut.why.clone();
    if let Some(first) = why.get(..1).map(str::to_uppercase) {
        why.replace_range(..1, &first);
    }
    let why = format!("{why}, and that could change this result. {}.", cut.fix.trim_end_matches('.'));
    let margin = r.worst_margin_line();
    let mut changed = false;
    for (i, v) in r.verdicts.iter_mut().enumerate().filter(|(i, v)| v.answer == Answer::Held && !settled_now[*i]) {
        let same = |b: &&quarter_report::Verdict| b.place == v.place && b.what == v.what;
        let theirs = other.as_ref().and_then(|o| o.get(i).filter(same).or_else(|| o.iter().find(same)));
        if theirs != Some(&*v) {
            v.answer = Answer::NotChecked(why.clone());
            changed = true;
        }
    }
    if changed {
        let t = table(&r.verdicts);
        if let Some(p) = r.parts.iter_mut().find(|p| matches!(p, Part::Table(x) if x.title == t.title)) {
            *p = Part::Table(t);
        }
        if r.summary == margin {
            let now = r.worst_margin_line();
            r.summary = if now.is_empty() { r.headline() } else { now };
        }
    }
    Ok((spec, done, r))
}

/// Turns every limit that held into Not checked where `doubt` knows why what was read does not tell all of it, and writes the
/// table and the summary anew. A limit that was crossed in what was read stays crossed.
pub fn mind_doubts(r: &mut quarter_report::Report, table: fn(&[quarter_report::Verdict]) -> quarter_report::Table, doubt: impl Fn(&quarter_report::Verdict) -> Option<String>) {
    use quarter_report::{Answer, Part};
    let mut changed = false;
    for v in r.verdicts.iter_mut().filter(|v| v.answer == Answer::Held) {
        if let Some(why) = doubt(&*v) {
            v.answer = Answer::NotChecked(why);
            changed = true;
        }
    }
    if !changed {
        return;
    }
    let t = table(&r.verdicts);
    if let Some(p) = r.parts.iter_mut().find(|p| matches!(p, Part::Table(x) if x.title == t.title)) {
        *p = Part::Table(t);
    }
    // The topics that were not read stand at the end of the summary, and they still were not.
    let topics = r.summary.find(TOPICS).map(|i| r.summary[i..].to_string());
    r.summary = r.worst_margin_line();
    if r.summary.is_empty() {
        r.summary = r.headline();
    }
    if let Some(said) = topics {
        r.summary = format!("{} {said}", r.summary);
    }
}

/// The last line of a sheet of limits when no line end stands after it and a cut there may have made it looser: "350 mm" cut
/// to "350 m" or to "350", ">= 12" cut to ">= 1". A cut that makes a limit stricter is no matter, and so is a unit that no
/// other one begins with. `bare`: words of the limits that take a number without a unit as metres or seconds.
/// The second value says that the line is the Span, which every limit is held in.
pub fn half_written(text: &str, bare: &[&str]) -> Option<(String, bool)> {
    if text.is_empty() || text.ends_with(['\n', '\r']) {
        return None;
    }
    let line = text.lines().last()?.trim().to_string();
    if line.starts_with('#') || line.contains(" #") {
        return None;
    }
    let low = line.to_lowercase();
    let front = low.trim_end_matches(char::is_alphabetic);
    let unit = &low[front.len()..];
    let front = front.trim_end();
    if !front.ends_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let span = low.starts_with("span");
    let loose = match unit {
        "m" => true,
        "" => span || low.contains(">=") || bare.iter().any(|w| low.contains(w)),
        _ => false,
    };
    loose.then(|| (format!("no line end stands after the last line of the file of limits, \"{line}\", so it may be cut and the real limit stricter. Look at that line, press Enter at its end and save the file"), span))
}

/// What stands at the end of a file and was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread {
    pub bytes: usize,
    /// How large the whole file is.
    pub of: usize,
    /// It is damaged there. Otherwise it only stops in the middle of a message, as when the power went.
    pub damaged: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub t: f64,
    /// As in syslog: 3 is an error, 4 a warning, 6 a note. Smaller is worse.
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub t: f64,
    pub name: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub t: f64,
    /// How long, when the log says so.
    pub seconds: Option<f64>,
    /// How many messages were dropped, when it says that instead.
    pub count: u64,
}

/// Why a log could not be read. Maps to the engine's refused report.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadError {
    /// read_error, no_time, no_unit, bad_time, bad_value, bad_format, unsupported
    pub kind: &'static str,
    pub message: String,
}

impl ReadError {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        ReadError { kind, message: message.into() }
    }

    /// Whether one line of a table is what is wrong, and not the table as a whole. The readers name the line first.
    fn names_a_line(&self) -> bool {
        self.message.strip_prefix("line ").is_some_and(|m| m.starts_with(|c: char| c.is_ascii_digit()))
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for ReadError {}

/// Read a log by its first bytes: ULog magic means ULog, otherwise CSV. A recording of a robot can have any size.
pub fn read_path(path: &std::path::Path, time_column: Option<&str>) -> Result<FlightLog, ReadError> {
    // Looked for first: a recorder that is closed in the meantime takes its second file away.
    let second = beside(path);
    let mut log = if is_recording(path) {
        recording(path, second)?
    } else {
        let bytes = quarter_report::read_file(path, crate::LARGEST_FILE)
            .map_err(|e| ReadError::new("read_error", format!("{}: {e}", path.display())))?;
        with_second(&bytes, time_column, second)?
    };
    log.source = path.display().to_string();
    Ok(log)
}

/// The first bytes of an SQLite file.
const SQLITE: &[u8] = b"SQLite format 3\0";

/// The first bytes of a file, as many as say what it is. None are taken from something that is no file, such as a pipe: it would
/// not give them a second time.
fn begins(path: &std::path::Path) -> Vec<u8> {
    use std::io::Read;
    let mut b = vec![];
    let file = std::fs::metadata(path).is_ok_and(|m| m.is_file()).then(|| std::fs::File::open(path));
    if let Some(Ok(f)) = file {
        if f.take(16).read_to_end(&mut b).is_err() {
            b.clear();
        }
    }
    b
}

/// Whether this file is a recording of a robot (.mcap, .bag or .db3) by its first bytes. [`recording`] reads it.
pub(crate) fn is_recording(path: &std::path::Path) -> bool {
    quarter_bag::is(&begins(path))
}

/// Which file it is, how long it is and when it was last written. None when there is no such file.
pub(crate) type Stamp = Option<(u64, Option<std::time::SystemTime>, Place)>;

/// Its disk and its number there (inode), and when anything of it was last changed, in seconds and nanoseconds. A program can put the
/// time of writing back, and not this one. A new name or new permissions change it too: the file is then read again.
#[cfg(unix)]
type Place = (u64, u64, i64, i64);
/// When it was made: a file that was put in its place has a different time. The standard library gives neither its number nor the
/// time of its last change here. [`hold`] keeps others from writing to it. Its attributes are left out: they change when a
/// file that is kept online is read for the first time.
#[cfg(windows)]
type Place = u64;
#[cfg(not(any(unix, windows)))]
type Place = ();

#[cfg(unix)]
fn place(m: &std::fs::Metadata) -> Place {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}

#[cfg(windows)]
fn place(m: &std::fs::Metadata) -> Place {
    std::os::windows::fs::MetadataExt::creation_time(m)
}

#[cfg(not(any(unix, windows)))]
fn place(_: &std::fs::Metadata) -> Place {}

pub(crate) fn stamp(path: &std::path::Path) -> Stamp {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok(), place(&m)))
}

/// Opens the file for the time that it is read, and has to be kept until the last look at its [`stamp`]. Its number then
/// belongs to no different file meanwhile, also on the memory cards on which a number is only given while a file is in use.
/// On Windows no other program can write to it, delete it or give it a new name until this is dropped, and a file that a
/// program has open to write to it is refused.
pub(crate) fn hold(path: &std::path::Path) -> Result<Option<std::fs::File>, ReadError> {
    let mut how = std::fs::OpenOptions::new();
    how.read(true);
    #[cfg(windows)]
    {
        // Others may read it (FILE_SHARE_READ), and nothing more.
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut how, 1);
    }
    match how.open(path) {
        Ok(f) => Ok(Some(f)),
        // ERROR_SHARING_VIOLATION.
        Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) => Err(ReadError::new("read_error", "a different program has it open and can write to it. Stop the recorder or close that program, then check it again")),
        // Whoever reads it next says what is wrong with it.
        Err(_) => Ok(None),
    }
}

/// Whether the file is the one that it was. One that somebody writes while it is read can give messages of two moments, and
/// SQLite is told that nobody does.
pub(crate) fn unchanged(path: &std::path::Path, was: &Stamp) -> Result<(), ReadError> {
    if stamp(path) == *was { Ok(()) } else { Err(ReadError::new("read_error", "it changed while it was read. Wait until the recorder or the copy has finished, then check it again")) }
}

/// Reads a recording of a robot from the disk, a piece at a time, so there is no limit for its size. `second`: the file beside
/// it, as [`beside`] found it before.
pub(crate) fn recording(path: &std::path::Path, second: Option<String>) -> Result<FlightLog, ReadError> {
    let _held = hold(path)?;
    let (head, was) = (begins(path), stamp(path));
    let read = crate::bag::read_path(path);
    unchanged(path, &was)?;
    // Looked for again: a large file is read for minutes, and a recorder that starts meanwhile writes into the second file only.
    not_closed(read, second.or_else(|| beside(path)).filter(|_| head.starts_with(SQLITE)))
}

/// The second file of an SQLite recording that has a part of it, by its name. A recorder of ROS 2 that was stopped in the middle
/// leaves its last messages in `FILE-wal`, and what it was about to undo in `FILE-journal`. An empty one has nothing, and a
/// journal without its first mark was closed. A recorder writes it beside the file itself, so for a link it is also looked for there.
pub(crate) fn beside(path: &std::path::Path) -> Option<String> {
    let link = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    second_of(path).or_else(|| link.then(|| std::fs::canonicalize(path).ok()).flatten().and_then(|real| second_of(&real)))
}

/// The endings of the two second files.
const SECOND: [&str; 2] = ["-wal", "-journal"];

fn with_end(path: &std::path::Path, end: &str) -> std::path::PathBuf {
    let mut second = path.as_os_str().to_owned();
    second.push(end);
    second.into()
}

/// Every place where [`beside`] looks for the second file of `path`, whether one is there or not: a copy can bring it later.
pub fn seconds(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let link = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    let real = link.then(|| std::fs::canonicalize(path).ok()).flatten();
    std::iter::once(path.to_path_buf()).chain(real).flat_map(|p| SECOND.map(|end| with_end(&p, end))).collect()
}

/// The second file at this very name.
fn second_of(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let [wal, journal] = SECOND.map(|end| with_end(path, end));
    let open = |f: &std::path::Path| {
        let mut mark = [0u8; 8];
        std::fs::File::open(f).and_then(|mut f| f.read_exact(&mut mark)).is_ok() && mark == [0xD9, 0xD5, 0x05, 0xF9, 0x20, 0xA1, 0x63, 0xD7]
    };
    let second = if std::fs::metadata(&wal).is_ok_and(|m| m.is_file() && m.len() > 0) {
        wal
    } else if open(&journal) {
        journal
    } else {
        return None;
    };
    second.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Reads the bytes of a file that has `second` beside it (see [`beside`]). It counts for an SQLite file only.
pub(crate) fn with_second(bytes: &[u8], time_column: Option<&str>, second: Option<String>) -> Result<FlightLog, ReadError> {
    not_closed(read_bytes(bytes, time_column), second.filter(|_| bytes.starts_with(SQLITE)))
}

/// What was read of a recording that has a part of it in `second`. What is in there is not read, so nothing passes on the log.
fn not_closed(read: Result<FlightLog, ReadError>, second: Option<String>) -> Result<FlightLog, ReadError> {
    let Some(second) = second else { return read };
    let mut log = read.map_err(|e| ReadError::new(e.kind, format!("{}. The recorder was not closed: a part of this recording is in {second}, which Pilot does not read", e.message.trim_end_matches('.'))))?;
    log.messages.insert(0, Message { t: 0., level: 4, text: format!("The recorder was not closed. Its last messages are in {second} and are not shown here") });
    log.holes = true;
    log.cut = Some(Cut {
        signals: None,
        dropped: true,
        why: format!("the recorder was not closed, so a part of this recording is in {second}, which Pilot does not read"),
        fix: "Put both files in one folder and open the .db3 file once with a program that can write it, such as sqlite3 with the command PRAGMA wal_checkpoint(TRUNCATE). Then check it again".into(),
    });
    Ok(log)
}

/// The same for the bytes of the file at `path`, for a caller that read them already.
pub fn read_opened(path: &std::path::Path, bytes: &[u8], time_column: Option<&str>) -> Result<FlightLog, ReadError> {
    let mut log = with_second(bytes, time_column, beside(path))?;
    log.source = path.display().to_string();
    Ok(log)
}

/// Why bytes that are not UTF-8 are not read. A spreadsheet on Windows can save a good table like that, with ° as one byte. Such a
/// table is told by its row of names, and the person is told what to do.
fn not_text(bytes: &[u8], time_column: Option<&str>) -> &'static str {
    let begin = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 16)]);
    let names = begin.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#')).unwrap_or("");
    if crate::csv_log::parse(names, time_column).is_ok() || crate::csv_log::parse(names, None).is_ok() || crate::altimeter::has_header(&begin) {
        "the text of this table is not saved as UTF-8. Save it again as UTF-8. In Excel, choose the file type \"CSV UTF-8\""
    } else {
        "not UTF-8 text, and no log of PX4, ArduPilot or ROS"
    }
}

/// The same, for a log that is not a file of its own, such as an earlier version out of Git.
pub fn read_bytes(bytes: &[u8], time_column: Option<&str>) -> Result<FlightLog, ReadError> {
    if crate::ulog::is_ulog(bytes) {
        return Ok(crate::ulog::read(bytes)?.into_flight_log());
    }
    if crate::tlog::is_tlog(bytes) {
        return crate::tlog::read(bytes);
    }
    if crate::dataflash::is_dataflash(bytes) {
        return crate::dataflash::read(bytes);
    }
    if quarter_bag::is(bytes) {
        return crate::bag::read(bytes);
    }
    if bytes.starts_with(b"H Product:Blackbox flight data recorder") {
        return Err(ReadError::new("unsupported", "it is a raw Betaflight log, which Pilot does not read. Make a table of it with the program blackbox_decode, then open that .csv file"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ReadError::new("bad_format", not_text(bytes, time_column)))?;
    // ArduPilot's log as text has the same messages as lines. It is not read, and it is no broken table.
    if text.trim_start().starts_with("FMT,") {
        return Err(ReadError::new("unsupported", "it is ArduPilot's text log, which Pilot does not read. Open the .bin log of the same flight"));
    }
    if let Some(why) = crate::csv_log::blackbox_time(text) {
        return Err(ReadError::new("no_unit", why));
    }
    if time_column.is_some() {
        return crate::csv_log::parse(text, time_column);
    }
    if crate::altimeter::knows(text) {
        return crate::altimeter::read(text);
    }
    // A table whose names have their unit in brackets, or that begins with lines of its own, is an altimeter's when it
    // has a height. Otherwise it is a table of signals.
    if !crate::csv_log::has_time_name(text) {
        match crate::altimeter::read(text) {
            Ok(l) => return Ok(l),
            // It has the time and the height of an altimeter's table: what is wrong with it stands.
            Err(e) if crate::altimeter::has_header(text) => return Err(e),
            Err(_) => {}
        }
    }
    // The altimeter's reader would take a time without a unit for seconds. And it leaves out a row that it cannot use, so
    // what is wrong with one line stands when it would lose something: a log of a drone with one bad row is no altimeter's
    // table. A good table with a comma at the end of each row, or a line of words under it, loses nothing.
    crate::csv_log::parse(text, None).or_else(|e| {
        if e.kind == "no_unit" {
            return Err(e);
        }
        let line = e.names_a_line();
        crate::altimeter::read(text).ok().filter(|l| !line || l.cut.is_none()).ok_or(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_inside_and_refuses_outside() {
        let s = Series { t: vec![0.0, 1.0, 2.0], v: vec![0.0, 10.0, 30.0] };
        assert_eq!(s.at(0.5), Some(5.0));
        assert_eq!(s.at(1.0), Some(10.0));
        assert_eq!(s.at(1.5), Some(20.0));
        assert_eq!(s.at(2.0), Some(30.0));
        assert_eq!(s.at(-0.1), None);
        assert_eq!(s.at(2.1), None);
    }

    /// Excel on Windows saves the degree sign as the single byte 0xB0. The row of names shows that it is a table.
    #[test]
    fn a_table_in_the_code_page_of_windows_is_told_what_to_do() {
        let why = |b: &[u8]| read_bytes(b, None).unwrap_err().message;
        for table in [&b"time,Temperature (\xb0C),voltage_v\n0,20,16\n1,20,16\n"[..], b"Time (s);Temperature (\xb0C)\n0;20\n1;20\n", b"Flight of 3 May, 20 \xb0C\nTime (s),Altitude (m)\n0,0\n1,5\n"] {
            assert!(why(table).contains("CSV UTF-8"), "{}", why(table));
        }
        for other in [&b"\xff\xd8\xff\xe0"[..], b"\xb0 nothing here\n1,2\n"] {
            assert!(why(other).starts_with("not UTF-8 text"), "{}", why(other));
        }
    }

    /// The three files that a Betaflight flight comes in. The two that are not read say what to do, and what they say works.
    #[test]
    fn a_betaflight_log_is_read_in_microseconds_or_says_what_to_do() {
        let raw = b"H Product:Blackbox flight data recorder by Nicholas Sherlock\nH Data version:2\nI\x00\xff\xfe";
        assert!(read_bytes(raw, None).unwrap_err().message.contains("blackbox_decode"));
        let rows = "\"0\",\"1000000\",\"1610\"\n\"1\",\"1000500\",\"1600\"\n\"2\",\"1001000\",\"1590\"\n";
        let above = "\"Product\",\"Blackbox flight data recorder by Nicholas Sherlock\"\n\"minthrottle\",\"1070\"\n";
        let names = "\"loopIteration\",\"time\",\"vbatLatest\"\n";
        for (table, time) in [(format!("{above}{names}{rows}"), None), (format!("{names}{rows}"), None), (format!("{names}{rows}"), Some("time"))] {
            let e = read_bytes(table.as_bytes(), time).unwrap_err();
            assert!(e.kind == "no_unit" && e.message.contains("time (us)") && e.message.contains("loopIteration"), "{e}");
        }
        // With the line changed as it says, and as blackbox_decode writes it.
        for table in [format!("{}{rows}", names.replace("time", "time (us)")), "loopIteration, time (us), vbatLatest (V)\n0, 1000000, 16.10\n1, 1000500, 16.00\n2, 1001000, 15.90\n".to_string()] {
            let l = read_bytes(table.as_bytes(), None).unwrap();
            let volts = l.signals.iter().find(|s| s.0.starts_with("vbatLatest")).unwrap().1;
            assert_eq!(volts.t, [1., 1.0005, 1.001], "{table}");
        }
        // Another table with a bare time is one in seconds, as before.
        assert_eq!(read_bytes(b"time,load\n0,1\n1,2\n", None).unwrap().signals["load"].t, [0., 1.]);
    }

    /// A recording that is opened through a link has its second file beside the file itself.
    #[cfg(unix)]
    #[test]
    fn the_second_file_beside_the_target_of_a_link_is_seen() {
        let d = std::env::temp_dir().join(format!("pilot-link-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("real")).unwrap();
        let (real, link) = (d.join("real").join("a.db3"), d.join("b.db3"));
        std::fs::write(&real, SQLITE).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(beside(&link), None);
        let target = std::fs::canonicalize(&real).unwrap();
        assert_eq!(seconds(&link), [d.join("b.db3-wal"), d.join("b.db3-journal"), target.with_file_name("a.db3-wal"), target.with_file_name("a.db3-journal")]);
        std::fs::write(d.join("real").join("a.db3-wal"), b"pages").unwrap();
        assert_eq!((beside(&link).as_deref(), beside(&real).as_deref()), (Some("a.db3-wal"), Some("a.db3-wal")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_file_that_is_written_while_it_is_read_is_not_the_same() {
        let f = std::env::temp_dir().join(format!("pilot-stamp-{}.mcap", std::process::id()));
        std::fs::write(&f, b"\x89MCAP0\r\n and more").unwrap();
        assert!(is_recording(&f));
        let was = stamp(&f);
        assert!(unchanged(&f, &was).is_ok());
        std::fs::write(&f, b"\x89MCAP0\r\n and more, and more").unwrap();
        assert!(unchanged(&f, &was).unwrap_err().message.contains("changed while it was read"));
        std::fs::write(&f, b"time,a\n0,1\n").unwrap();
        assert!(!is_recording(&f));
        std::fs::remove_file(&f).ok();
        assert!(!is_recording(&f) && unchanged(&f, &was).is_err());
    }

    /// A writer that keeps the size and puts the time of writing back. Only the time of the last change of the file knows it.
    /// And a different file with the same size and time, put in its place, has a different number.
    #[cfg(unix)]
    #[test]
    fn a_change_that_puts_the_time_of_writing_back_is_seen() {
        let d = std::env::temp_dir().join(format!("pilot-back-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        let (f, other) = (d.join("a.mcap"), d.join("b.mcap"));
        let write = |f: &std::path::Path, last: u8, time: std::time::SystemTime| {
            let mut all = b"\x89MCAP0\r\n and more".to_vec();
            all.push(last);
            std::fs::write(f, all).unwrap();
            std::fs::OpenOptions::new().write(true).open(f).unwrap().set_modified(time).unwrap();
        };
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        write(&f, b'1', time);
        let held = hold(&f).unwrap();
        assert!(held.is_some());
        let was = stamp(&f);
        // Reading it changes nothing.
        assert_eq!(std::fs::read(&f).unwrap().len(), 18);
        assert!(unchanged(&f, &was).is_ok());
        // A clock of a file system can be as slow as 10 ms.
        std::thread::sleep(std::time::Duration::from_millis(50));
        write(&f, b'2', time);
        let now = std::fs::metadata(&f).unwrap();
        assert_eq!((now.len(), now.modified().unwrap()), (18, time), "size and time of writing are those from before");
        assert!(unchanged(&f, &was).unwrap_err().message.contains("changed while it was read"));
        let was = stamp(&f);
        write(&other, b'2', time);
        std::fs::rename(&other, &f).unwrap();
        assert!(unchanged(&f, &was).is_err());
        drop(held);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Nobody can write to a recording while it is read, and one that somebody can write to is refused.
    #[cfg(windows)]
    #[test]
    fn a_file_that_is_read_cannot_be_written_to() {
        let f = std::env::temp_dir().join(format!("pilot-held-{}.mcap", std::process::id()));
        std::fs::write(&f, b"\x89MCAP0\r\n and more").unwrap();
        let held = hold(&f).unwrap();
        assert!(held.is_some() && is_recording(&f) && std::fs::OpenOptions::new().write(true).open(&f).is_err());
        drop(held);
        let writer = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
        assert!(hold(&f).unwrap_err().message.contains("a different program has it open"));
        drop(writer);
        assert!(hold(&f).unwrap().is_some());
        std::fs::remove_file(&f).ok();
    }

    /// A limit that held on a topic that was read stays, and the summary names the topics that were not: also when a doubt
    /// writes the summary anew.
    #[test]
    fn a_check_of_one_log_names_the_topics_that_were_not_read() {
        use quarter_report::{Answer, Cell, Report, Table, Verdict};
        let table: fn(&[Verdict]) -> Table = |v| Table { title: "Checks".into(), head: vec!["Result".into()], rows: v.iter().map(|v| vec![Cell::from(v.answer.word())]).collect() };
        let run = |_: &FlightLog| Ok(((), (), Report { verdicts: vec![Verdict { place: vec!["Roll".into()], what: "Worst error".into(), value: None, found: String::new(), least: None, most: Some(5.), unit: "deg".into(), answer: Answer::Held }], summary: "1 axes.".into(), ..Report::default() }));
        let whole = FlightLog::default();
        let part = FlightLog { undecoded: vec![("/camera".into(), "it is odd.".into())], ..FlightLog::default() };
        let of = |log: &FlightLog| mind_cut(log, table, |_, _, _, _| (false, false), run).unwrap().2;
        assert_eq!(of(&whole).summary, "1 axes.");
        let mut r = of(&part);
        let said = "Topics not read: /camera (it is odd). Damage in them can go unnoticed, and no result covers them.";
        assert_eq!((r.summary.clone(), r.exit_code()), (format!("1 axes. {said}"), 0));
        mind_doubts(&mut r, table, |_| Some("a doubt".into()));
        assert!(r.exit_code() == 5 && r.summary.ends_with(said), "{}", r.summary);
        // Three of five are named.
        let five = FlightLog { undecoded: (1..6).map(|i| (format!("/t{i}"), "odd".to_string())).collect(), ..FlightLog::default() };
        assert!(five.topics_not_read(3).unwrap().starts_with("Topics not read: /t1 (odd), /t2 (odd), /t3 (odd) and 2 more. "));
    }
}
