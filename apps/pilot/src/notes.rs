//! Notes of a person at moments of a flight (row 25), in a text file beside the log, so that the log stays as the vehicle wrote it
//! and Git shows who added what. The window shows them on the curves; `pilot note` writes and lists them.

use std::path::{Path, PathBuf};

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot note LOG [--at 34.2 s --text TEXT] [--json]
  with --at and --text: keeps a note at that second of the log, in LOG.notes.txt beside it, one line for each: `34.2 s | text`. The second is the one of the window and of `pilot flight`. Without them: lists the notes. The log is never changed. The file can be edited by hand.
  exit 0 written or listed, 2 bad input";

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// Seconds of the log, as the window counts them.
    pub t: f64,
    pub text: String,
}

/// The file beside a log: "flight.ulg.notes.txt".
pub fn file_for(log: &Path) -> PathBuf {
    let mut n = log.as_os_str().to_owned();
    n.push(".notes.txt");
    n.into()
}

/// The log that this file has the notes of. None when it is no file of notes, or when no such log lies beside it.
pub fn log_of(file: &Path) -> Option<PathBuf> {
    let log = file.with_file_name(file.file_name()?.to_str()?.strip_suffix(".notes.txt")?);
    (crate::day::is_log(&log) && log.is_file()).then_some(log)
}

pub fn read(text: &str) -> Result<Vec<Note>, String> {
    let mut out = vec![];
    for (i, l) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let bad = || format!("line {}: a note is written as 34.2 s | text", i + 1);
        let (t, words) = l.split_once('|').ok_or_else(bad)?;
        let t = t.trim().strip_suffix('s').and_then(calc::number).ok_or_else(bad)?;
        if words.trim().is_empty() {
            return Err(bad());
        }
        out.push(Note { t, text: words.trim().into() });
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(out)
}

fn text_of(file: &Path) -> Result<String, String> {
    match quarter_report::read_text(file, 16 << 20) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// The notes of a log, in the order of time. None is no error.
pub fn load(log: &Path) -> Result<Vec<Note>, String> {
    let file = file_for(log);
    read(&text_of(&file)?).map_err(|e| format!("{}: {e}", file.display()))
}

/// One more note. What a person wrote into the file stays as it is. A file that cannot be read is not written to.
pub fn add(log: &Path, t: f64, text: &str) -> Result<Vec<Note>, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || !t.is_finite() {
        return Err("a note needs a time and some words".into());
    }
    let file = file_for(log);
    let mut all = text_of(&file)?;
    read(&all).map_err(|e| format!("{}: {e}", file.display()))?;
    if !all.is_empty() && !all.ends_with('\n') {
        all.push('\n');
    }
    all += &format!("{t} s | {text}\n");
    quarter_link::whole(&file, all.clone()).map_err(|e| format!("{} was not written: {e}", file.display()))?;
    read(&all)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--at", "--text"], &["--json"])?;
    let file = a.file("note needs a log")?;
    let path = Path::new(file);
    let notes = match (a.q("--at", &[Dim::Time])?, a.one("--text")?) {
        (Some(at), Some(text)) => {
            let mut log = field::open(file, None)?;
            // A table counts from its own first row there, and the window from 0.
            crate::flight::from_start(&mut log);
            let first = log.signals.values().filter_map(|s| s.t.first().copied()).fold(f64::INFINITY, f64::min);
            let last = log.signals.values().filter_map(|s| s.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
            if !(first..=last).contains(&at.si) {
                return Err(format!("{} s is not in the log, which has {} to {} s", num(at.si), num(first), num(last)));
            }
            add(path, at.si, text)?
        }
        (None, None) => {
            std::fs::metadata(path).map_err(|e| format!("{file}: {e}"))?;
            load(path)?
        }
        _ => return Err("--at and --text belong together".into()),
    };
    if a.has("--json") {
        println!("{:#}", json!({"file": file_for(path).display().to_string(), "notes": notes.iter().map(|n| json!({"at_s": n.t, "text": n.text})).collect::<Vec<_>>()}));
    } else if notes.is_empty() {
        println!("No notes for {file}");
    } else {
        notes.iter().for_each(|n| println!("{:>9} s  {}", num(n.t), n.text));
    }
    Ok(0)
}
