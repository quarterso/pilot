//! What the five check tabs of a flight (Steps, Shake, GPS, Track and Sensors) have in common: the check of the log against
//! the file beside it, and the page to sign. Both are work for a job, away from the window's thread: a log can be long.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pilot::flight::Flight;
use pilot::log::FlightLog;
use quarter_kit::disk;
use quarter_kit::work::Signal;
use quarter_report::{Report, Verdict};

use crate::gps::Gps;
use crate::sensors::Sensors;
use crate::state::Pilot;
use crate::steps::Steps;
use crate::track::Track;
use crate::vibes::Vibes;

impl Pilot {
    /// A check file that was changed, written or removed since its tab looked is checked again: a PASS of the file that was
    /// there before does not stay on the screen.
    pub(crate) fn wake_checks(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(log) = self.open.as_ref().and_then(|o| o.path.clone()) else { return };
        let stale = |file: PathBuf, sum: Option<&String>| match std::fs::read(&file) {
            Ok(b) => sum.is_none_or(|s| *s != quarter_report::sha256(&b)),
            Err(_) => sum.is_some(),
        };
        let steps = match &self.steps { Some(Steps::Checked { sum, .. }) => stale(pilot::step::file_for(&log), Some(sum)), Some(Steps::Missing(f)) => stale(f.clone(), None), _ => false };
        let vibes = match &self.vibes { Some(Vibes::Checked { sum, .. }) => stale(pilot::vibe::file_for(&log), Some(sum)), Some(Vibes::Missing(f)) => stale(f.clone(), None), _ => false };
        let gps = match &self.gps { Some(Gps::Checked { sum, .. }) => stale(pilot::gps::file_for(&log), Some(sum)), Some(Gps::Missing(f)) => stale(f.clone(), None), _ => false };
        let track = match &self.track { Some(Track::Checked { sum, .. }) => stale(pilot::track::file_for(&log), Some(sum)), Some(Track::Missing(f)) => stale(f.clone(), None), _ => false };
        let sensors = match &self.sensors { Some(Sensors::Checked { sum, .. }) => stale(pilot::sensors::file_for(&log), Some(sum)), Some(Sensors::Missing(f)) => stale(f.clone(), None), _ => false };
        if steps {
            self.load_steps(cx);
        }
        if vibes {
            self.load_vibes(cx);
        }
        if gps {
            self.load_gps(cx);
        }
        if track {
            self.load_track(cx);
        }
        if sensors {
            self.load_sensors(cx);
        }
    }
}

/// What came of a check.
pub(crate) enum Found {
    /// There is no such file beside the log yet.
    Missing(PathBuf),
    /// The file is there and could not be opened, as when Excel or a sync program holds it. It is tried again by itself.
    Closed(String),
    /// The file is there and cannot be used: the words say why.
    Refused(String),
    /// `sum` is of the check file as it was read.
    Checked { file: String, sum: String, result: String, headline: String, rows: Vec<Verdict> },
}

/// Said on the tab when the person stopped its check.
pub(crate) const STOPPED: &str = "Not checked: the check was stopped.";

/// Said on a tab of an example flight, which is in no file: what to open instead.
pub(crate) fn no_file(name: &str) -> String {
    format!("Not checked. The limits for this tab are kept in {name} beside a log file, and this example is not a file. Open a log of your own, or click \"Try an example\" on the start page and open one of its flights.")
}

/// Reads the text of a check file, runs it on a log and reports it under a title.
pub(crate) type Check = fn(&str, &FlightLog, &str) -> Result<Report, String>;

/// Holds the flight against the check file.
pub(crate) fn hold(flight: &Flight, file: PathBuf, title: &str, check: Check) -> Found {
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Missing(file),
        // It opened and is no text. It is read again when it changes.
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return Found::Refused(format!("Could not read {}: {e}.", file.display())),
        Err(e) => return Found::Closed(format!("Could not read {}: {e}. Pilot tries again.", file.display())),
    };
    let name = name(&file);
    match check(&text, &flight.log, title) {
        Err(e) => Found::Refused(format!("{name}: {e}")),
        Ok(r) => Found::Checked { file: name, sum: quarter_report::sha256(text.as_bytes()), result: with_what_was_not_read(r.result(), &flight.log), headline: r.headline(), rows: r.verdicts },
    }
}

/// The result, and behind it what of the log was not read: a PASS stands beside it and says nothing about that.
fn with_what_was_not_read(result: String, log: &FlightLog) -> String {
    [Some(result), log.topics_not_read(3)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Makes the report of a log, its bytes and its name, and of the text of the check file and its name.
pub(crate) type Make = fn(&FlightLog, &[u8], &str, &str, &str) -> Result<Report, String>;

/// What a page to sign is made of.
pub(crate) struct Source {
    pub flight: Arc<Flight>,
    pub log: PathBuf,
    /// The sum of the log as it was opened.
    pub sum: Option<String>,
    pub file: PathBuf,
    /// The sum of the check file as the tab shows its results, when it shows some.
    pub checked: Option<String>,
}

impl Source {
    /// The page. Both files are read again, and the page is only made when they are still the ones that are on the screen: it
    /// has their sums in it, and verdicts of an older file must never stand beside the sum of a newer one.
    pub fn page(self, signal: &Signal, make: Make) -> Result<String, String> {
        let (log, file) = (name(&self.log), name(&self.file));
        let read = || std::fs::read_to_string(&self.file).map_err(|e| format!("Could not read {file}: {e}"));
        let text = read()?;
        if self.checked.as_ref().is_some_and(|c| *c != quarter_report::sha256(text.as_bytes())) {
            return Err(format!("{file} changed since it was checked. Press Check again and look at the results first"));
        }
        let size = std::fs::metadata(&self.log).map_or(0, |m| m.len());
        let o = disk::open(&self.log, pilot::LARGEST_FILE, signal.flag(), &|n| signal.far(n, size)).map_err(|e| format!("Could not read {log}: {e}"))?;
        let moved = || format!("{log} changed since it was opened. Open it again and look at the results first");
        if self.sum.as_ref() != Some(&o.print.sha256) {
            return Err(moved());
        }
        let page = quarter_report::page::page(&make(&self.flight.log, &o.bytes, &log, &text, &file)?);
        // The report of a long log takes a while, and either file may have changed in it.
        if !o.print.stands(&self.log) {
            return Err(moved());
        }
        if read()? != text {
            return Err(format!("{file} changed while the report was made. Press Check again and look at the results first"));
        }
        Ok(page)
    }
}

fn name(f: &Path) -> String {
    f.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pilot::log::{Cut, Series};
    use quarter_report::Answer;

    /// The tabs show this line under the headline. A limit that passes says nothing about a topic that nobody read.
    #[test]
    fn the_result_of_a_tab_names_the_topics_that_were_not_read() {
        let whole = FlightLog::default();
        assert_eq!(with_what_was_not_read("1 limit passes.".into(), &whole), "1 limit passes.");
        let part = FlightLog { undecoded: vec![("/camera".into(), "it is odd".into())], ..FlightLog::default() };
        assert_eq!(with_what_was_not_read("1 limit passes.".into(), &part), "1 limit passes. Topics not read: /camera (it is odd). Damage in them can go unnoticed, and no result covers them.");
    }

    /// One that cannot be opened is tried again at the next look. One that opened and is no text is not, until it changes.
    #[test]
    fn a_file_that_cannot_be_opened_is_told_from_one_that_is_no_text() {
        let dir = std::env::temp_dir().join(format!("pilot-closed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let flight = Flight::new(FlightLog::default());
        let of = |file: PathBuf| hold(&flight, file, "t", crate::gps::CHECK);
        assert!(matches!(of(dir.join("gps.txt")), Found::Missing(_)));
        // A folder stands in for the lock of another program: no system reads it as a file.
        assert!(matches!(of(dir.clone()), Found::Closed(why) if why.ends_with("Pilot tries again.")));
        std::fs::write(dir.join("gps.txt"), [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(of(dir.join("gps.txt")), Found::Refused(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The angle is 50 and what it should be is 0.5: the worst error is 49.5, under 60. Messages of the angle are missing in the
    /// second log, so the same limit is not checked on the tab.
    #[test]
    fn a_tab_passes_no_limit_on_a_log_that_was_read_in_part() {
        let text = "Axis: Roll | measured = nav.data, deg | setpoint = nav.want, deg\nSpan: 1 s to 2 s\nWorst error <= 60 deg\n";
        let of = |v: f64| Series { t: (0..30).map(|i| f64::from(i) / 10.).collect(), v: vec![v; 30] };
        let whole = FlightLog { stack: "ROS", signals: [("nav.data".to_string(), of(50.)), ("nav.want".to_string(), of(0.5))].into(), ..FlightLog::default() };
        let cut = Cut { signals: Some(vec!["nav.data".into()]), dropped: true, why: "only a part of the messages of /nav could be read".into(), fix: "Record it again".into() };
        let part = FlightLog { holes: true, cut: Some(cut), ..whole.clone() };
        let answers = |log: &FlightLog| (crate::track::CHECK)(text, log, "t").unwrap().verdicts.into_iter().map(|v| v.answer).collect::<Vec<_>>();
        assert_eq!(answers(&whole), [Answer::Held]);
        assert!(matches!(answers(&part).as_slice(), [Answer::NotChecked(why)] if why.contains("part of the messages of /nav")), "{:?}", answers(&part));
    }
}
