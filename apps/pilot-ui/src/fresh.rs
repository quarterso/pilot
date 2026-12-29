//! The answer stays true by itself. The files under it are looked at by a clock: the log that is open, the one it is compared
//! with, the file of settings that it is held against, the limits of its tabs, the logs and limits.txt of a folder, and the logs
//! and vehicle.toml of a logbook. When one of them changes, what rests on it is Not checked at once, and the file is read again as
//! soon as nobody writes it any more. What a person typed is never touched.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, Context};
use pilot::day::{self, Answer, Day, File, LIMITS, Listing, Numbers};
use pilot::flight::Flight;
use pilot::log::ReadError;
use pilot::params::{self, Params};
use pilot::vehicle::{self, Book, Flown};
use quarter_kit::disk::OnDisk;
use quarter_kit::inputs::{Inputs, Look, Moved, say};
use quarter_kit::work::{Job, Signal, run};

use crate::day::{MOVED, Stamps, stamps};
use crate::gps::Gps;
use crate::sensors::Sensors;
use crate::state::{Open, Pilot, in_words, nothing_in, read_summed};
use crate::steps::Steps;
use crate::track::Track;
use crate::vibes::Vibes;

/// The files of the five tabs, in the order of their checks.
const FILES: [&str; 5] = [pilot::step::FILE, pilot::vibe::FILE, pilot::gps::FILE, pilot::track::FILE, pilot::sensors::FILE];
/// A file that moved in more looks than this is written by a recorder or a copy and not by an editor.
const LONG: u32 = 2;
/// So many quiet looks more are waited for then: a recorder writes in pieces, and each piece would else be read as the whole.
const MORE: u32 = 3;
/// While another window is in front, a whole folder is looked through only every so many looks.
const SELDOM: u32 = 5;

/// What to do after a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Do {
    Nothing,
    /// The file moves. The answer goes, and nothing is read yet.
    TakeAway,
    /// The file rests: read it now.
    Read,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Same,
    Moving,
    Settled,
}

/// How long a file has to rest before it is read.
#[derive(Debug, Clone, Default)]
struct Rest {
    moves: u32,
    due: Option<u32>,
}

impl Rest {
    fn step(&mut self, s: Step) -> Do {
        match s {
            Step::Moving => {
                self.moves += 1;
                self.due = None;
                return Do::TakeAway;
            }
            Step::Settled if self.due.is_none() => self.due = Some(if self.moves > LONG { MORE } else { 0 }),
            _ => {}
        }
        match self.due {
            Some(0) => {
                *self = Rest::default();
                Do::Read
            }
            Some(n) => {
                self.due = Some(n - 1);
                Do::Nothing
            }
            None => Do::Nothing,
        }
    }
}

/// The file under one answer.
#[derive(Debug, Clone, Default)]
pub(crate) struct Basis {
    files: Inputs,
    rest: Rest,
    /// Why what rests on it is not checked now, in whole sentences. None: the file is the one that was read.
    pub why: Option<String>,
    /// It could not be opened, as when another program holds it. It is tried again at the next look.
    pub again: bool,
}

/// What is said while files move.
fn words(v: &[(PathBuf, Moved)]) -> Option<String> {
    // The second file of a recording goes when the recorder is closed: nobody waits for it.
    let second = |p: &Path| p.extension().is_some_and(|e| ["db3-wal", "db3-journal"].contains(&e.to_string_lossy().to_lowercase().as_str()));
    let then = if v.iter().all(|m| m.1 == Moved::Gone && !second(&m.0)) { "It is read when it is back." } else { "It is read again once it stops changing." };
    (!v.is_empty()).then(|| format!("{} {then}", say(v)))
}

fn name_of(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Whether it can be opened. A lock of Excel, of a sync program or of an antivirus program says no.
fn opens(file: &Path) -> bool {
    // Opening a pipe would wait for ever. What is no file is refused by the reader, with its words.
    std::fs::metadata(file).is_ok_and(|m| !m.is_file() || std::fs::File::open(file).is_ok())
}

impl Basis {
    /// Of files that are about to be read. One that is not there may be named too: it counts when it appears.
    pub fn of<P: AsRef<Path>>(files: impl IntoIterator<Item = P>) -> Basis {
        Basis { files: Inputs::of(files), ..Basis::default() }
    }

    /// Of a log that is about to be read. A part of a .db3 recording can lie in a second file beside it, and nothing passes then.
    /// That file can come after the log, so it is looked at too.
    pub fn of_log(log: &Path) -> Basis {
        Basis::of(std::iter::once(log.to_path_buf()).chain(pilot::log::seconds(log)))
    }

    pub fn look(&mut self) -> Do {
        let l = self.files.look();
        self.judge(l)
    }

    fn judge(&mut self, l: Look) -> Do {
        let step = match l {
            Look::Same => Step::Same,
            Look::Settled(_) => Step::Settled,
            Look::Moving(v) => {
                self.again = false;
                self.why = words(&v).or(self.why.take());
                Step::Moving
            }
        };
        match self.rest.step(step) {
            Do::Nothing if self.again => Do::Read,
            d => d,
        }
    }

    /// The file was read, and the answer is about it.
    pub fn taken(&mut self) {
        (self.why, self.again) = (None, false);
    }

    /// It cannot be opened now, or it is not there. It is tried again at each look. True when there is something new to say.
    fn shut(&mut self, file: &Path) -> bool {
        self.again = true;
        let was = self.why.clone();
        // That it is no longer there is said already.
        if file.exists() {
            self.why = Some(format!("{} changed on disk and cannot be opened now. Pilot tries again.", name_of(file)));
        }
        self.why != was
    }

    /// This is why it could not be read again.
    pub fn unread(&mut self, file: &str, e: &std::io::Error) {
        self.failed(file, Bad { why: e.to_string(), closed: e.kind() != std::io::ErrorKind::InvalidData });
    }

    /// It was opened and not understood: it is read again when it changes. Or it could not be opened after all.
    fn failed(&mut self, file: &str, bad: Bad) {
        self.again = bad.closed;
        let e = bad.why.trim_end_matches('.');
        self.why = Some(if bad.closed { format!("{file} changed on disk and cannot be opened: {e}. Pilot tries again.") } else { format!("{file} changed on disk and cannot be read: {e}.") });
    }

    /// The last look, right before something is written: whether the file is still the one that was read. The reason is no
    /// whole sentence, so that more can follow.
    pub fn stands(&self) -> Result<(), String> {
        if let Some(w) = &self.why {
            return Err(w.trim_end_matches('.').to_string());
        }
        match self.files.clone().look() {
            Look::Same => Ok(()),
            Look::Moving(v) | Look::Settled(v) if v.is_empty() => Ok(()),
            Look::Moving(v) | Look::Settled(v) => Err(say(&v).trim_end_matches('.').to_string()),
        }
    }
}

/// The files that the answers on the open flight rest on.
#[derive(Default)]
pub(crate) struct Fresh {
    /// The log that is open, and the flight or prediction that it is compared with.
    pub log: Basis,
    pub other: Basis,
    /// The file of settings that the flight is held against.
    pub held: Basis,
    /// The limits of the five tabs.
    pub tabs: [Basis; 5],
    /// Both logs while they are read again. An answer for an older file is dropped with its job.
    reading: Option<Job>,
    pub reading_other: Option<Job>,
    /// A log as it was right before it was read, for the page that shows it next.
    pub next: Option<(PathBuf, Basis)>,
    /// The looks so far.
    turn: u32,
}

impl Fresh {
    /// How this file was before it was read just now.
    pub fn begun(&mut self, file: &Path) -> Basis {
        match self.next.take() {
            Some((f, b)) if f == file => b,
            _ => Basis::of_log(file),
        }
    }

    /// For another flight that comes in front. An example is in no file.
    pub fn of_flight(&mut self, file: Option<&Path>) -> Fresh {
        let log = file.map(|f| self.begun(f)).unwrap_or_default();
        Fresh { log, turn: self.turn, ..Fresh::default() }
    }

    /// Beside the name of the flight.
    pub fn chip(&self, other: &str) -> String {
        if self.other.why.is_some() { format!("not compared with {other} now") } else { format!("compared with {other}") }
    }

    /// The lines above the flight.
    pub fn says(&self, compared: bool) -> Vec<String> {
        let log = self.log.why.as_ref().map(|w| format!("Not checked: {w} What is shown is of the file as it was."));
        let other = self.other.why.as_ref().filter(|_| compared).map(|w| format!("Not compared: {w}"));
        log.into_iter().chain(other).collect()
    }
}

/// The settings of the open flight against a file of them.
pub struct Held {
    pub name: String,
    pub file: PathBuf,
    pub params: Params,
    /// What differs: the name, the value in the file and the one in the flight.
    pub differ: Vec<(String, Option<f64>, Option<f64>)>,
}

/// The settings in a file. One that was read and is not understood is `InvalidData`: it is read again when it changes.
fn settings_in(file: &Path) -> std::io::Result<Params> {
    let bad = |e: String| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
    let text = std::fs::read_to_string(file)?;
    match params::cut_reason(&text) {
        Some(why) => Err(bad(why)),
        None => params::read(&text).map_err(bad),
    }
}

/// The book in a vehicle.toml, with the same kinds of errors.
fn book_in(file: &Path) -> std::io::Result<Book> {
    let bad = |e: String| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
    let (disk, text) = OnDisk::read(file)?;
    if disk.foreign {
        return Err(bad("it is not written as UTF-8. Save it as that first".into()));
    }
    Book::read(&text).map_err(bad)
}

/// So much later the other flight took off: its clock is moved by this. Where one of them has no takeoff, each keeps its own.
pub(crate) fn apart(a: &Flight, b: &Flight) -> f64 {
    // A log that begins in flight has no takeoff in it: the start of its first span in the air is not one.
    let up = |f: &Flight| f.air.first().filter(|_| f.seen().0).map(|a| a.from);
    up(a).zip(up(b)).map_or(0., |(a, b)| a - b)
}

/// Why a log was not read again, and whether it could not even be opened.
#[derive(Debug, PartialEq)]
struct Bad {
    why: String,
    closed: bool,
}

type Read = Result<(Flight, String), ReadError>;

fn readable(out: Read) -> Result<(Flight, String), Bad> {
    match out {
        Ok((f, _)) if nothing_in(&f) => Err(Bad { why: "it has no measurements that can be read".into(), closed: false }),
        Ok(x) => Ok(x),
        Err(e) => Err(Bad { why: in_words(&e.message), closed: e.kind == "read_error" }),
    }
}

/// Only touched, or written again with the same bytes: the flight is the same one. The second file of a recording is not in the
/// sum, and with it the log is cut.
fn same_log(o: &Open, f: &Flight, sum: &str) -> bool {
    o.sum.as_deref() == Some(sum) && o.flight.log.cut == f.log.cut
}

/// The two places where the limits of a tab can be: for this log alone, and for its folder.
fn check_files(log: &Path, file: &str) -> [PathBuf; 2] {
    let dir = log.parent().unwrap_or(Path::new(""));
    let own = log.file_stem().map(|s| format!("{}.{file}", s.to_string_lossy())).unwrap_or_else(|| file.to_string());
    [dir.join(own), dir.join(file)]
}

impl Pilot {
    /// The flight that this one is compared with, while its file is the one that was read.
    pub(crate) fn against(&self) -> Option<&(Open, f64)> {
        self.other.as_ref().filter(|_| self.fresh.other.why.is_none())
    }

    /// The last look before a page about the open flight is written: an error is why it is not written.
    pub(crate) fn still_true(&self) -> Result<(), String> {
        self.fresh.log.stands()?;
        if self.other.is_some() { self.fresh.other.stands() } else { Ok(()) }
    }

    /// The look of the clock, also while another window is in front.
    pub(crate) fn look_at_files(&mut self, front: bool, cx: &mut Context<Self>) {
        self.fresh.turn = self.fresh.turn.wrapping_add(1);
        self.look_at_flight(cx);
        self.look_at_held(cx);
        self.look_at_limits(cx);
        self.look_at_vehicle(cx);
        if front || self.fresh.turn.is_multiple_of(SELDOM) {
            self.look_at_day(false, cx);
            self.look_at_flown(cx);
        }
    }

    // ---------- the open flight

    fn look_at_flight(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.open.as_ref().and_then(|o| o.path.clone()) else {
            (self.fresh.reading, self.fresh.reading_other) = (None, None);
            return;
        };
        match self.fresh.log.look() {
            Do::Nothing => {}
            Do::TakeAway => {
                self.fresh.reading = None;
                self.tabs_are_old();
                cx.notify();
            }
            Do::Read => self.read_log_again(path.clone(), cx),
        }
        if let Some(other) = self.other.as_ref().and_then(|(o, _)| o.path.clone()) {
            let was = self.fresh.other.why.is_some();
            match self.fresh.other.look() {
                Do::Nothing => {}
                Do::TakeAway => {
                    self.fresh.reading_other = None;
                    if !was {
                        self.draw(false, cx);
                    }
                    cx.notify();
                }
                Do::Read => self.read_other_again(other, cx),
            }
        }
        for i in 0..FILES.len() {
            let retry = self.fresh.tabs[i].again;
            match self.fresh.tabs[i].look() {
                Do::Nothing => {}
                Do::TakeAway => {
                    self.checks[i] = None;
                    let why = self.fresh.tabs[i].why.clone().unwrap_or_else(|| format!("{} changed on disk.", FILES[i]));
                    self.tab_says(i, &format!("Not checked: {why}"));
                    cx.notify();
                }
                // Still held by the other program.
                Do::Read if retry && check_files(&path, FILES[i]).iter().any(|f| f.exists() && !opens(f)) => {}
                Do::Read => self.load_tab(i, cx),
            }
        }
    }

    /// The tabs were checked on the log as it was.
    fn tabs_are_old(&mut self) {
        let Some(why) = self.fresh.log.why.as_ref().map(|w| format!("Not checked: {w}")) else { return };
        self.checks = Default::default();
        for i in 0..FILES.len() {
            self.tab_says(i, &why);
        }
    }

    /// Puts this in the place of a result. A tab that nobody opened yet stays so.
    fn tab_says(&mut self, i: usize, why: &str) {
        match i {
            0 => if self.steps.is_some() { self.steps = Some(Steps::Refused(why.into())) },
            1 => if self.vibes.is_some() { self.vibes = Some(Vibes::Refused(why.into())) },
            2 => if self.gps.is_some() { self.gps = Some(Gps::Refused(why.into())) },
            3 => if self.track.is_some() { self.track = Some(Track::Refused(why.into())) },
            _ => if self.sensors.is_some() { self.sensors = Some(Sensors::Refused(why.into())) },
        }
    }

    fn load_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        match i {
            0 => if self.steps.is_some() { self.load_steps(cx) },
            1 => if self.vibes.is_some() { self.load_vibes(cx) },
            2 => if self.gps.is_some() { self.load_gps(cx) },
            3 => if self.track.is_some() { self.load_track(cx) },
            _ => if self.sensors.is_some() { self.load_sensors(cx) },
        }
    }

    /// Right before a tab is checked: from here on its file is looked at. An error is why the log cannot be checked now.
    pub(crate) fn begin_tab(&mut self, i: usize, log: &Path) -> Result<(), String> {
        self.fresh.tabs[i] = Basis::of(check_files(log, FILES[i]));
        match &self.fresh.log.why {
            Some(w) => {
                self.checks[i] = None;
                Err(format!("Not checked: {w}"))
            }
            None => Ok(()),
        }
    }

    fn read_log_again(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !opens(&path) {
            if self.fresh.log.shut(&path) {
                self.tabs_are_old();
                cx.notify();
            }
            return;
        }
        self.fresh.log.again = false;
        run(self, |s| &mut s.fresh.reading, "Reading the log again", cx, move |signal: &Signal| read_summed(&path, signal.flag()), |s, out, cx| s.take_log(out, cx));
    }

    /// The log as it is now, in the place of the one before. The curves, the cursors and the typed note stay.
    fn take_log(&mut self, out: Read, cx: &mut Context<Self>) {
        let Some(o) = &mut self.open else { return };
        let (f, sum) = match readable(out) {
            Ok(x) => x,
            Err(bad) => {
                self.fresh.log.failed(&o.title, bad);
                self.tabs_are_old();
                return cx.notify();
            }
        };
        self.fresh.log.taken();
        if !same_log(o, &f, &sum) {
            (o.flight, o.sum) = (Arc::new(f), Some(sum));
            let view = self.view.filter(|n| o.flight.views.iter().any(|v| v.name == *n));
            // The person held it against a file of settings, and that goes on with those of the new log.
            if let Some(h) = &mut self.held {
                h.differ = params::changes(&h.params, &o.flight.log.params);
            }
            self.place_other();
            self.list(cx);
            match view {
                Some(v) => self.show_view(v, cx),
                None => self.draw(false, cx),
            }
        }
        if let Some(Ok(n)) = self.open.as_ref().and_then(|o| o.path.as_deref()).map(pilot::notes::load) {
            self.notes = n;
        }
        for i in 0..FILES.len() {
            self.load_tab(i, cx);
        }
        cx.notify();
    }

    /// Both flights from the moment they take off.
    fn place_other(&mut self) {
        if let (Some(o), Some((x, shift))) = (&self.open, &mut self.other) {
            *shift = apart(&o.flight, &x.flight);
        }
    }

    fn read_other_again(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !opens(&path) {
            if self.fresh.other.shut(&path) {
                cx.notify();
            }
            return;
        }
        self.fresh.other.again = false;
        run(self, |s| &mut s.fresh.reading_other, "Reading the other flight again", cx, move |signal: &Signal| read_summed(&path, signal.flag()), |s, out, cx| s.take_other(out, cx));
    }

    fn take_other(&mut self, out: Read, cx: &mut Context<Self>) {
        let Some((o, _)) = &mut self.other else { return };
        match readable(out) {
            Ok((f, sum)) => {
                self.fresh.other.taken();
                if !same_log(o, &f, &sum) {
                    (o.flight, o.sum) = (Arc::new(f), Some(sum));
                    self.place_other();
                }
                self.draw(false, cx);
            }
            Err(bad) => self.fresh.other.failed(&o.title, bad),
        }
        cx.notify();
    }

    /// The file of settings that the flight, also an example, is held against.
    fn look_at_held(&mut self, cx: &mut Context<Self>) {
        let Some(h) = &self.held else { return };
        let file = h.file.clone();
        match self.fresh.held.look() {
            Do::Nothing => {}
            Do::TakeAway => cx.notify(),
            Do::Read => self.read_held_again(&file, cx),
        }
    }

    fn read_held_again(&mut self, file: &Path, cx: &mut Context<Self>) {
        let (Some(h), Some(o)) = (&mut self.held, &self.open) else { return };
        let seen = Basis::of([file]);
        let was = self.fresh.held.why.clone();
        match settings_in(file) {
            Ok(p) => {
                h.differ = params::changes(&p, &o.flight.log.params);
                h.params = p;
                self.fresh.held = seen;
            }
            // That is said already, and it is read when it is back.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => self.fresh.held.unread(&h.name, &e),
        }
        if self.fresh.held.why != was {
            cx.notify();
        }
    }

    // ---------- the logbook of a vehicle

    fn look_at_vehicle(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &mut self.book else { return };
        match b.fresh.limits.look() {
            Do::Nothing => {}
            Do::TakeAway => cx.notify(),
            Do::Read => self.read_vehicle(cx),
        }
    }

    /// vehicle.toml as it is now. When it is gone or cannot be read, the parts that are shown stay, and their hours are Not checked.
    pub(crate) fn read_vehicle(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &mut self.book else { return };
        let file = b.dir.join("vehicle.toml");
        let seen = Basis::of([&file]);
        match book_in(&file) {
            Ok(new) => (b.book, b.fresh.limits) = (new, seen),
            // The clock says so.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => b.fresh.limits.unread("vehicle.toml", &e),
        }
        cx.notify();
    }

    /// Looks through the folder away from the window, and reads no log.
    fn look_at_flown(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.book.as_mut().filter(|b| !b.reading && !b.fresh.looking) else { return };
        b.fresh.looking = true;
        let (run, dir, was) = (b.run, b.dir.clone(), b.lies.clone());
        let look = cx.background_spawn(async move { Lies::of(&dir, &was) });
        cx.spawn(async move |this, cx| {
            let now = look.await;
            this.update(cx, |s, cx| s.flown_was_looked_at(run, now, cx)).ok();
        })
        .detach();
    }

    fn flown_was_looked_at(&mut self, run: usize, now: Option<Lies>, cx: &mut Context<Self>) {
        // Another logbook may be open, or the flights may be read again, since the look began.
        let Some(b) = self.book.as_mut().filter(|b| b.run == run) else { return };
        b.fresh.looking = false;
        let there = now.as_ref().map(|n| &n.logs);
        let news = News::of(&b.lies.logs, there);
        let go = b.fresh.judge(&b.lies.logs, there);
        let mut other = b.fresh.news != news;
        b.fresh.news = news;
        if let Some(n) = now {
            other |= b.skipped != n.skipped;
            (b.skipped, b.lies.tables) = (n.skipped, n.tables);
        }
        if other {
            cx.notify();
        }
        if go == Do::Read {
            self.read_flights(cx);
        }
    }

    /// The folder right before its flights are read. When it is not as it was, the hours on the screen are Not checked until the
    /// new ones are there. False: nothing is to be read.
    pub(crate) fn before_flights(&mut self, run: usize, now: Option<&Lies>, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.book.as_mut().filter(|b| b.run == run) else { return false };
        if b.flown.is_none() {
            return true;
        }
        b.fresh.news = News::of(&b.lies.logs, now.map(|n| &n.logs));
        // A card that was pulled out does not empty the list. The clock reads it when it is back.
        b.reading = now.is_some();
        cx.notify();
        b.reading
    }

    // ---------- the folder of a day

    fn look_at_limits(&mut self, cx: &mut Context<Self>) {
        let Some(k) = self.day.as_mut().filter(|k| k.day.is_some()) else { return };
        let was = k.fresh.limits.why.is_some();
        match k.fresh.limits.look() {
            Do::Nothing => {}
            Do::TakeAway if was => {}
            Do::TakeAway => self.judge_day(cx),
            Do::Read => self.limits_again(cx),
        }
    }

    /// Looks through the folder away from the window: it may have hundreds of logs. `woken`: the window came to the front, so
    /// what changed is said at once, and the clock reads it.
    pub(crate) fn look_at_day(&mut self, woken: bool, cx: &mut Context<Self>) {
        let Some(k) = self.day.as_mut().filter(|k| !k.reading()) else { return };
        // A slow disk: the look before is not done.
        if k.fresh.looking && !woken {
            return;
        }
        let Some(d) = &k.day else { return };
        k.fresh.looking = true;
        let (run, dir, whole, ask) = (k.run, k.folder.clone(), d.whole, day::asked(&k.written.limits));
        let closed = if k.moved { vec![] } else { shut_logs(d) };
        let look = cx.background_spawn(async move {
            let now = day::list(&dir).ok().map(|l| (stamps(&l.logs), l));
            // A log that another program held is tried again. One that was opened is only read again when it changes.
            let opened: Vec<Opened> = closed.into_iter().filter_map(|(i, path, name)| {
                let f = day::open(&path, &name, &ask);
                let n = f.numbers(whole);
                (!f.sha256.is_empty()).then_some((i, f, n))
            }).collect();
            (now, opened)
        });
        cx.spawn(async move |this, cx| {
            let (now, opened) = look.await;
            this.update(cx, |s, cx| s.day_was_looked_at(run, woken, now, (opened, whole), cx)).ok();
        })
        .detach();
    }

    fn day_was_looked_at(&mut self, run: usize, woken: bool, now: Option<(Stamps, Listing)>, (opened, whole): (Vec<Opened>, bool), cx: &mut Context<Self>) {
        // Another folder may be open, or logs may be read again, since the look began.
        let Some(k) = self.day.as_mut().filter(|k| k.run == run) else { return };
        k.fresh.looking = false;
        if k.reading() {
            return;
        }
        // A folder that had no log when it was opened, and has none now.
        let now = now.or_else(|| k.stamps.is_empty().then(Default::default));
        let there = now.as_ref().map(|n| &n.0);
        let (moved, news) = (there != Some(&k.stamps), News::of(&k.stamps, there));
        let go = if woken { Do::Nothing } else { k.fresh.judge(&k.stamps, there) };
        if go == Do::Read && let Some((seen, l)) = now {
            return self.read_day_again(seen, l, cx);
        }
        let mut other = (k.moved, &k.fresh.news) != (moved, &news);
        (k.moved, k.fresh.news) = (moved, news);
        if let Some(d) = k.day.as_mut().filter(|_| !moved) {
            for (i, f, n) in opened {
                if d.files.get(i).is_some_and(|x| x.name == f.name) {
                    d.put(Some(i), f, (n, whole));
                    other = true;
                }
            }
        }
        if other {
            self.judge_day(cx);
            // The limits may ask for more than when the look began.
            self.read_more(cx);
        }
        if !moved {
            self.unsay_moved();
        } else if woken {
            self.say(MOVED, false, cx);
        }
        cx.notify();
    }

    /// The folder rests: its new and changed logs are read, and the others stay as they are.
    fn read_day_again(&mut self, seen: Stamps, l: Listing, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        let Some(d) = &mut k.day else { return };
        let name = |d: &Day, i: usize| d.files.get(i).map(|f| f.name.clone());
        let picked = k.picked.and_then(|(i, j, at)| Some((name(d, i)?, j, at)));
        let row = k.row.and_then(|i| name(d, i));
        let todo = take_in(d, l, &k.stamps, &seen);
        let place = |n: &str| d.files.iter().position(|f| f.name == n);
        // The person's pick stays on its flight. A moment of the log before is none of this one.
        k.picked = picked.and_then(|(n, j, at)| {
            let i = place(&n)?;
            Some((i, j, at.filter(|_| todo.iter().all(|t| t.0 != Some(i)))))
        });
        k.row = row.and_then(|n| place(&n));
        k.chosen &= k.row.is_some();
        // A review of a result that is gone is not written.
        if k.reviewing.as_ref().is_some_and(|r| d.files.iter().all(|f| f.sha256 != r.sha256)) {
            k.reviewing = None;
        }
        (k.stamps, k.moved, k.fresh.news) = (seen, false, News::default());
        self.unsay_moved();
        self.read_logs(todo, cx);
        self.judge_day(cx);
    }

    fn unsay_moved(&mut self) {
        if self.notice.as_ref().is_some_and(|n| n.0.starts_with(MOVED)) {
            self.notice = None;
        }
    }
}

/// A log that could be opened at last, with its place in the day and its numbers.
type Opened = (usize, File, Vec<Option<Numbers>>);

/// The logs that could not be opened. One that was opened has a sum, also when it was not understood.
fn shut_logs(d: &Day) -> Vec<(usize, PathBuf, String)> {
    d.files.iter().enumerate().filter(|(_, f)| f.refused.is_some() && f.sha256.is_empty()).map(|(i, f)| (i, f.path.clone(), f.name.clone())).collect()
}

/// What lies in the folder of a vehicle, by the names of the files in it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lies {
    logs: Stamps,
    /// Tables that are no flights.
    tables: Stamps,
    /// What was not searched, with the reason.
    skipped: Vec<String>,
}

impl Lies {
    /// None when the folder cannot be opened. Only a table that is not as it `was` is opened: its first lines say whether it is a
    /// flight. Of every other file the time and the size are enough.
    pub fn of(dir: &Path, was: &Lies) -> Option<Lies> {
        std::fs::read_dir(dir).ok()?;
        let (files, skipped) = vehicle::found(dir);
        let named: Vec<(PathBuf, String)> = files.into_iter().filter(|p| vehicle::may_be_log(p)).map(|p| {
            let name = quarter_report::place::within(&p, dir);
            (p, name)
        }).collect();
        let seen = stamps(&named);
        Some(Lies::sorted(named, &seen, skipped, was, vehicle::ask_log))
    }

    /// `ask` says whether a file is a flight, or that it cannot be opened now. Such a file is in neither list, so that the next
    /// look asks again: when it is let go, its size and time are the same as before.
    fn sorted(named: Vec<(PathBuf, String)>, seen: &Stamps, skipped: Vec<String>, was: &Lies, ask: impl Fn(&Path) -> std::io::Result<bool>) -> Lies {
        let mut now = Lies { skipped, ..Lies::default() };
        for (path, name) in named {
            let Some(stamp) = seen.get(&name).copied() else { continue };
            let known = |all: &Stamps| all.get(&name) == Some(&stamp);
            let log = if known(&was.logs) { Ok(true) } else if known(&was.tables) { Ok(false) } else { ask(&path) };
            match log {
                Ok(true) => {
                    now.logs.insert(name, stamp);
                }
                Ok(false) => {
                    now.tables.insert(name, stamp);
                }
                // It was a flight, and it changed. It is not gone.
                Err(_) if was.logs.contains_key(&name) => {
                    now.logs.insert(name, stamp);
                }
                Err(e) => now.skipped.push(vehicle::unopened(&name, &e)),
            }
        }
        now.skipped.sort();
        now
    }

    /// After the flights were read. A table that could not be opened just then is not among them, so it is new when it opens.
    pub fn after_reading(mut self, flown: &[Flown], dir: &Path) -> Lies {
        let read: BTreeSet<String> = flown.iter().map(|f| quarter_report::place::within(&f.file, dir)).collect();
        self.logs.retain(|name, _| read.contains(name));
        self
    }
}

/// What is looked at beside a folder of logs: that of a day, or that of a vehicle, whose vehicle.toml is `limits` here.
#[derive(Default)]
pub(crate) struct DayWatch {
    /// The logs at the last look, while they are not those that were read.
    waiting: Option<Stamps>,
    rest: Rest,
    pub looking: bool,
    pub news: News,
    pub limits: Basis,
}

impl DayWatch {
    /// Of a folder whose limits.txt is about to be read.
    pub fn of(limits: Basis) -> DayWatch {
        DayWatch { limits, ..DayWatch::default() }
    }

    /// The logs were read as they are now. What was seen of the limits stays.
    pub fn logs_taken(&mut self) {
        *self = DayWatch::of(std::mem::take(&mut self.limits));
    }

    /// The look of the clock at a whole folder. `now` is None when it could not be looked through or has no log any more.
    fn judge(&mut self, read: &Stamps, now: Option<&Stamps>) -> Do {
        let Some(now) = now else {
            // Never at rest: a card that was pulled out does not empty the list.
            self.waiting = Some(Stamps::new());
            return self.rest.step(Step::Moving);
        };
        let step = match &self.waiting {
            None if now == read => Step::Same,
            Some(w) if w == now => Step::Settled,
            _ => {
                self.waiting = Some(now.clone());
                Step::Moving
            }
        };
        let go = self.rest.step(step);
        if go == Do::Read {
            self.waiting = None;
        }
        go
    }
}

/// What is different in a folder since its logs were read.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct News {
    /// Each log that changed or is gone, and why its answers do not count.
    old: BTreeMap<String, String>,
    /// Why an answer about all flights together does not count.
    all: Option<String>,
    /// For the page: "Changed: a.csv. New: b.csv."
    pub said: String,
}

impl News {
    fn of(read: &Stamps, now: Option<&Stamps>) -> News {
        let Some(now) = now else {
            let why = "The folder of this log could not be looked through";
            return News { old: read.keys().map(|n| (n.clone(), format!("{why}."))).collect(), all: Some(format!("{why}.")), said: "The folder cannot be looked through now, or it has no log any more.".into() };
        };
        let changed: Vec<&String> = read.iter().filter(|(n, s)| now.get(*n).is_some_and(|x| x != *s)).map(|(n, _)| n).collect();
        let gone: Vec<&String> = read.keys().filter(|n| !now.contains_key(*n)).collect();
        let new: Vec<&String> = now.keys().filter(|n| !read.contains_key(*n)).collect();
        let why = changed.iter().map(|n| ((*n).clone(), format!("{n} changed on disk after it was read."))).chain(gone.iter().map(|n| ((*n).clone(), format!("{n} is no longer there."))));
        let old: BTreeMap<String, String> = why.collect();
        let all = old.values().next().cloned().or_else(|| new.first().map(|n| format!("{n} is new and is not read yet.")));
        let said = [("Changed", changed), ("Gone", gone), ("New", new)].into_iter().filter(|(_, v)| !v.is_empty()).map(|(what, v)| format!("{what}: {}.", few(&v))).collect::<Vec<_>>().join(" ");
        News { old, all, said }
    }
}

/// The first names, and how many more there are.
fn few(v: &[&String]) -> String {
    const FEW: usize = 4;
    let first = v.iter().take(FEW).map(|n| n.as_str()).collect::<Vec<_>>().join(", ");
    if v.len() > FEW { format!("{first} and {} more", v.len() - FEW) } else { first }
}

/// Takes the answers back that rest on a file that is not the one that was read. `limits` is said when that is limits.txt,
/// under all of them. An answer that was open keeps its own reason, unless its log is the one that changed.
pub(crate) fn withhold(d: &mut Day, news: &News, limits: Option<&str>) {
    let files = &d.files;
    for v in &mut d.verdicts {
        let why = match (limits, v.file) {
            (Some(w), _) => Some(w.to_string()),
            (None, Some(i)) => files.get(i).and_then(|f| news.old.get(&f.name)).cloned(),
            (None, None) => news.all.clone().filter(|_| !matches!(v.answer, Answer::NotChecked(_))),
        };
        if let Some(why) = why {
            (v.value, v.at, v.answer) = (None, None, Answer::NotChecked(why));
            v.crossings.clear();
        }
    }
}

/// Logs that are to be read, each with its place in the day.
type Todo = Vec<(Option<usize>, PathBuf, String)>;

/// Puts the folder as it is now in the place of the one before. A log that did not change keeps what was read of it. Each
/// new or changed one stands there as not read, and is given back to be read.
fn take_in(d: &mut Day, l: Listing, read: &Stamps, now: &Stamps) -> Todo {
    let mut had: BTreeMap<String, (File, Vec<Option<Numbers>>)> = std::mem::take(&mut d.files).into_iter().zip(std::mem::take(&mut d.numbers)).map(|(f, n)| (f.name.clone(), (f, n))).collect();
    // They are about places in the list before.
    d.verdicts.clear();
    let mut todo = vec![];
    for (i, (path, name)) in l.logs.into_iter().enumerate() {
        let same = read.get(&name).is_some_and(|s| now.get(&name) == Some(s));
        let (f, n) = match had.remove(&name).filter(|_| same) {
            Some(x) => x,
            None => {
                todo.push((Some(i), path.clone(), name.clone()));
                (File { path, name, refused: Some("it is being read".into()), ..File::default() }, vec![])
            }
        };
        d.files.push(f);
        d.numbers.push(n);
    }
    (d.others, d.skipped) = (l.others, l.skipped);
    todo
}

/// The reason for answers under a limits.txt that was changed while the text in the box has changes of its own.
pub(crate) fn not_the_one_shown() -> String {
    format!("{LIMITS} changed on disk and is not the one that is shown here.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn changed(n: &str) -> Look {
        Look::Moving(vec![(n.into(), Moved::Changed)])
    }

    #[test]
    fn a_change_takes_the_answer_away_at_once_and_the_file_is_read_when_it_rests() {
        let mut b = Basis::default();
        assert_eq!((b.judge(Look::Same), b.why.clone()), (Do::Nothing, None));
        assert_eq!(b.judge(changed("run.csv")), Do::TakeAway);
        assert_eq!(b.why.as_deref(), Some("run.csv changed on disk. It is read again once it stops changing."));
        assert_eq!(b.stands().unwrap_err(), "run.csv changed on disk. It is read again once it stops changing");
        assert_eq!(b.judge(Look::Settled(vec![])), Do::Read);
        assert!(b.why.is_some(), "until it was read, nothing is checked");
        b.taken();
        assert_eq!((b.why.clone(), b.stands(), b.judge(Look::Same)), (None, Ok(()), Do::Nothing));
    }

    /// A recorder writes in pieces with a pause between them. One rest is not the end of the file.
    #[test]
    fn a_log_that_grows_for_minutes_is_not_read_at_its_first_pause() {
        let mut b = Basis::default();
        for _ in 0..100 {
            assert_eq!(b.judge(changed("run.csv")), Do::TakeAway);
        }
        assert_eq!(b.judge(Look::Settled(vec![])), Do::Nothing, "a pause");
        assert_eq!(b.judge(changed("run.csv")), Do::TakeAway, "it goes on");
        let after = [Look::Settled(vec![]), Look::Same, Look::Same, Look::Same, Look::Same].map(|l| b.judge(l));
        assert_eq!(after, [Do::Nothing, Do::Nothing, Do::Nothing, Do::Read, Do::Nothing]);
        // Then it is a file like any other one again.
        assert_eq!([b.judge(changed("run.csv")), b.judge(Look::Settled(vec![]))], [Do::TakeAway, Do::Read]);
    }

    #[test]
    fn a_file_that_could_not_be_opened_is_tried_at_each_look_and_a_bad_one_is_not() {
        let mut b = Basis::default();
        b.failed("run.csv", Bad { why: "access denied.".into(), closed: true });
        assert_eq!(b.why.as_deref(), Some("run.csv changed on disk and cannot be opened: access denied. Pilot tries again."));
        assert_eq!([b.judge(Look::Same), b.judge(Look::Same)], [Do::Read, Do::Read]);
        assert_eq!((b.judge(changed("run.csv")), b.again), (Do::TakeAway, false), "it is written again: that comes first");
        b.failed("run.csv", Bad { why: "line 3 has 2 cells".into(), closed: false });
        assert_eq!(b.why.as_deref(), Some("run.csv changed on disk and cannot be read: line 3 has 2 cells."));
        assert_eq!([b.judge(Look::Same), b.judge(Look::Same)], [Do::Nothing, Do::Nothing]);
        assert!(b.stands().is_err());
    }

    #[test]
    fn a_file_that_is_gone_is_said_to_be_gone() {
        let mut b = Basis::default();
        b.judge(Look::Moving(vec![("run.csv".into(), Moved::Gone)]));
        assert_eq!(b.why.as_deref(), Some("run.csv is no longer there. It is read when it is back."));
        assert_eq!(b.judge(Look::Settled(vec![])), Do::Read);
        assert!(!b.shut(Path::new("no-such-folder/run.csv")), "nothing new to say, so the window is not drawn again");
        assert_eq!(b.why.as_deref(), Some("run.csv is no longer there. It is read when it is back."));
        assert_eq!(b.judge(Look::Same), Do::Read, "and it is looked for again");
    }

    /// A log that another program holds is said once, and not drawn again at each look.
    #[test]
    fn a_log_that_is_held_is_said_once() {
        let mut b = Basis::default();
        b.judge(changed("run.csv"));
        // Any file that is there: its words are the same whether it opens or not.
        let there = std::env::current_exe().unwrap();
        assert_eq!([b.shut(&there), b.shut(&there), b.shut(&there)], [true, false, false]);
        assert!(b.again && b.why.is_some_and(|w| w.ends_with("cannot be opened now. Pilot tries again.")));
    }

    /// A copy brings the log first, and later the second file, in which the recorder left the last messages.
    #[test]
    fn a_second_file_that_comes_after_the_log_takes_its_answer_away() {
        let d = std::env::temp_dir().join(format!("pilot-second-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (log, wal) = (d.join("run.db3"), d.join("run.db3-wal"));
        std::fs::write(&log, "a recording").unwrap();
        let logs = [(log.clone(), "run.db3".to_string())];
        let (mut b, was) = (Basis::of_log(&log), stamps(&logs));
        assert_eq!((b.look(), b.stands()), (Do::Nothing, Ok(())));
        // An empty one has nothing in it.
        std::fs::write(&wal, "").unwrap();
        assert_eq!(stamps(&logs), was);
        std::fs::write(&wal, "pages").unwrap();
        assert_eq!((b.stands(), b.look(), b.look()), (Err("run.db3-wal changed on disk".to_string()), Do::TakeAway, Do::Read));
        assert!(News::of(&was, Some(&stamps(&logs))).old.contains_key("run.db3"));
        b.taken();
        // The recorder was closed: the log is read again now, and not when that file is back.
        std::fs::remove_file(&wal).unwrap();
        assert_eq!((b.look(), stamps(&logs)), (Do::TakeAway, was));
        assert_eq!(b.why.as_deref(), Some("run.db3-wal is no longer there. It is read again once it stops changing."));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The bytes of the log are the same, and what may pass on it is not.
    #[test]
    fn a_log_with_a_second_file_is_not_the_one_before() {
        let flight = |cut| Flight::new(pilot::log::FlightLog { cut, ..Default::default() });
        let o = Open { title: "run.db3".into(), path: None, sum: Some("a".into()), flight: Arc::new(flight(None)) };
        assert!(same_log(&o, &flight(None), "a") && !same_log(&o, &flight(None), "b"));
        assert!(!same_log(&o, &flight(Some(Default::default())), "a"));
    }

    /// The last look needs no look of the clock before it.
    #[test]
    fn the_last_look_sees_a_change_by_itself() {
        let f = std::env::temp_dir().join(format!("pilot-stands-{}.csv", std::process::id()));
        std::fs::write(&f, "time,a\n").unwrap();
        let b = Basis::of([&f]);
        assert_eq!(b.stands(), Ok(()));
        std::fs::write(&f, "time,a\n0,1\n").unwrap();
        assert_eq!(b.stands(), Err(format!("{} changed on disk", name_of(&f))));
        std::fs::remove_file(&f).unwrap();
        assert_eq!(b.stands(), Err(format!("{} is no longer there", name_of(&f))));
    }

    #[test]
    fn the_limits_of_a_tab_can_be_in_two_places() {
        assert_eq!(check_files(Path::new("day/run.csv"), "gps.txt"), [PathBuf::from("day/run.gps.txt"), PathBuf::from("day/gps.txt")]);
        for (n, own) in FILES.iter().zip([pilot::step::file_for, pilot::vibe::file_for, pilot::gps::file_for, pilot::track::file_for, pilot::sensors::file_for]) {
            assert_eq!(own(Path::new("no-such-day/run.csv")), check_files(Path::new("no-such-day/run.csv"), n)[1]);
        }
    }

    #[test]
    fn only_a_file_that_could_not_be_opened_is_called_closed() {
        let bad = |e: Read| readable(e).err().expect("it was not read");
        assert!(bad(Err(ReadError::new("read_error", "run.csv: in use"))).closed);
        assert!(!bad(Err(ReadError::new("bad_format", "line 3"))).closed);
        let empty = Flight::new(pilot::log::FlightLog::default());
        assert_eq!(bad(Ok((empty, String::new()))), Bad { why: "it has no measurements that can be read".into(), closed: false });
    }

    #[test]
    fn the_page_says_which_file_moved() {
        let mut f = Fresh::default();
        assert!(f.says(true).is_empty() && f.chip("b.csv") == "compared with b.csv");
        f.log.judge(changed("a.csv"));
        f.other.judge(changed("b.csv"));
        assert_eq!(f.says(true), ["Not checked: a.csv changed on disk. It is read again once it stops changing. What is shown is of the file as it was.", "Not compared: b.csv changed on disk. It is read again once it stops changing."]);
        assert_eq!((f.says(false).len(), f.chip("b.csv")), (1, "not compared with b.csv now".to_string()));
    }

    /// Names with a size, all written at the same moment.
    fn seen(v: &[(&str, u64)]) -> Stamps {
        v.iter().map(|(n, size)| (n.to_string(), (*size, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1))))).collect()
    }

    #[test]
    fn a_folder_is_read_again_when_it_rests_and_never_when_it_cannot_be_looked_through() {
        let (was, one, two) = (seen(&[("a", 1)]), seen(&[("a", 1), ("b", 1)]), seen(&[("a", 1), ("b", 2)]));
        let mut w = DayWatch::default();
        assert_eq!(w.judge(&was, Some(&was)), Do::Nothing);
        assert_eq!([&one, &two, &two].map(|n| w.judge(&was, Some(n))), [Do::TakeAway, Do::TakeAway, Do::Read]);
        assert_eq!(w.judge(&two, Some(&two)), Do::Nothing);
        // The card is pulled out for a long time, and comes back as it was.
        for _ in 0..10 {
            assert_eq!(w.judge(&two, None), Do::TakeAway);
        }
        let back: Vec<Do> = (0..6).map(|_| w.judge(&two, Some(&two))).collect();
        assert_eq!(back, [Do::TakeAway, Do::Nothing, Do::Nothing, Do::Nothing, Do::Read, Do::Nothing]);
    }

    /// Any table can lie in the folder of a vehicle. Its first lines are read once, and it is no flight.
    #[test]
    fn a_table_in_the_folder_of_a_vehicle_is_opened_only_when_it_changed() {
        let d = std::env::temp_dir().join(format!("pilot-lies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("day 1")).unwrap();
        for (n, t) in [("day 1/a.ulg", "a log"), ("costs.csv", "part,price\nmotor,20\n"), ("vehicle.toml", "")] {
            std::fs::write(d.join(n), t).unwrap();
        }
        let names = |s: &Stamps| s.keys().cloned().collect::<Vec<_>>();
        let first = Lies::of(&d, &Lies::default()).unwrap();
        assert_eq!((names(&first.logs), names(&first.tables)), (vec!["day 1/a.ulg".to_string()], vec!["costs.csv".to_string()]));
        // What was found out before counts, as long as the table is the same one.
        let was = Lies { logs: first.tables.clone(), ..Lies::default() };
        assert!(Lies::of(&d, &was).unwrap().logs.contains_key("costs.csv"), "it was not opened");
        std::fs::write(d.join("costs.csv"), "part,price\nmotor,20\nframe,90\n").unwrap();
        assert!(!Lies::of(&d, &was).unwrap().logs.contains_key("costs.csv"), "it was opened again");
        std::fs::remove_dir_all(&d).unwrap();
        assert!(Lies::of(&d, &first).is_none(), "a folder that cannot be opened is not an empty one");
    }

    /// An antivirus or sync program holds a table for a while and lets it go without changing it. It is asked at each look until
    /// it opens, and until then it is said not to be searched.
    #[test]
    fn a_table_that_is_held_is_asked_again() {
        let held = |_: &Path| Err::<bool, _>(std::io::Error::other("held"));
        let look = |stamps: &Stamps, was: &Lies, ask: &dyn Fn(&Path) -> std::io::Result<bool>| {
            let named = stamps.keys().map(|n| (PathBuf::from(n), n.clone())).collect();
            Lies::sorted(named, stamps, vec![], was, ask)
        };
        let there = seen(&[("a.csv", 1)]);
        let first = look(&there, &Lies::default(), &held);
        assert_eq!((first.logs.len(), first.tables.len(), first.skipped.clone()), (0, 0, vec!["a.csv: it could not be opened: held".to_string()]));
        let then = look(&there, &first, &|_| Ok(true));
        assert_eq!((then.logs.clone(), then.skipped.len()), (there.clone(), 0), "the same size and time, and it is a flight");
        // What was found out stays while the table is the same one.
        assert_eq!(look(&there, &then, &held).logs, there);
        // A flight that changed and is held is not gone.
        let newer = seen(&[("a.csv", 2)]);
        assert_eq!(News::of(&then.logs, Some(&look(&newer, &then, &held).logs)).said, "Changed: a.csv.");
        // It was held when the flights were read, so it is not one of them, and it is new at the next look.
        assert!(then.after_reading(&[], Path::new("folder")).logs.is_empty());
    }

    #[test]
    fn what_changed_in_a_folder_is_named() {
        let was = seen(&[("a", 1), ("b", 1), ("c", 1)]);
        assert_eq!(News::of(&was, Some(&was)), News::default());
        let n = News::of(&was, Some(&seen(&[("a", 1), ("b", 2), ("d", 1)])));
        assert_eq!(n.said, "Changed: b. Gone: c. New: d.");
        assert_eq!(n.old.into_iter().collect::<Vec<_>>(), [("b".to_string(), "b changed on disk after it was read.".to_string()), ("c".to_string(), "c is no longer there.".to_string())]);
        let many = seen(&[("a", 1), ("b", 1), ("c", 1), ("1", 1), ("2", 1), ("3", 1), ("4", 1), ("5", 1), ("6", 1)]);
        let n = News::of(&was, Some(&many));
        assert_eq!((n.said.as_str(), n.old.len(), n.all.as_deref()), ("New: 1, 2, 3, 4 and 2 more.", 0, Some("1 is new and is not read yet.")));
        assert_eq!(News::of(&was, None).old.len(), 3, "a folder that is gone leaves no answer");
    }

    fn verdict(file: Option<usize>, answer: Answer) -> day::Verdict {
        day::Verdict { limit: 0, file, channel: Some(0), value: Some(3.), at: Some(1.), answer, crossings: vec![day::Crossing { from: 1., to: 2., worst: 3., at: 1. }] }
    }

    fn day_of(names: &[&str]) -> Day {
        let mut d = Day::default();
        for n in names {
            d.files.push(File { path: PathBuf::from(n), name: n.to_string(), sha256: format!("sum of {n}"), ..File::default() });
            d.numbers.push(vec![None]);
        }
        d
    }

    #[test]
    fn only_the_answers_on_a_file_that_changed_are_taken_back() {
        let mut d = day_of(&["a", "b"]);
        let open = Answer::NotChecked("No log matches this name.".into());
        let all = vec![verdict(Some(0), Answer::Held), verdict(Some(1), Answer::Held), verdict(Some(1), Answer::Crossed), verdict(None, Answer::Held), verdict(None, open.clone())];
        d.verdicts = all.clone();
        withhold(&mut d, &News::default(), None);
        assert_eq!(d.verdicts, all, "nothing changed");
        let news = News::of(&seen(&[("a", 1), ("b", 1)]), Some(&seen(&[("a", 1), ("b", 2)])));
        withhold(&mut d, &news, None);
        let why = Answer::NotChecked("b changed on disk after it was read.".into());
        assert_eq!(d.verdicts.iter().map(|v| v.answer.clone()).collect::<Vec<_>>(), [Answer::Held, why.clone(), why.clone(), why, open]);
        assert!(d.verdicts[2].value.is_none() && d.verdicts[2].crossings.is_empty(), "no number of the old file stays");
        assert!(d.verdicts[0].value.is_some());
        // The limits are under every answer.
        d.verdicts = all;
        withhold(&mut d, &News::default(), Some("limits.txt changed on disk."));
        assert!(d.verdicts.iter().all(|v| v.answer == Answer::NotChecked("limits.txt changed on disk.".into())));
    }

    #[test]
    fn a_log_that_did_not_change_is_not_read_again() {
        let mut d = day_of(&["a", "b", "c"]);
        d.verdicts = vec![verdict(Some(2), Answer::Held)];
        let logs = ["0", "a", "c"].map(|n| (PathBuf::from(n), n.to_string())).to_vec();
        let l = Listing { logs, others: vec!["x.txt".into()], skipped: vec![] };
        let todo = take_in(&mut d, l, &seen(&[("a", 1), ("b", 1), ("c", 1)]), &seen(&[("0", 1), ("a", 1), ("c", 2)]));
        assert_eq!(todo, [(Some(0), PathBuf::from("0"), "0".to_string()), (Some(2), PathBuf::from("c"), "c".to_string())]);
        assert_eq!(d.files.iter().map(|f| (f.name.as_str(), f.refused.is_none())).collect::<Vec<_>>(), [("0", false), ("a", true), ("c", false)]);
        assert_eq!((d.files[1].sha256.as_str(), d.files[2].sha256.as_str()), ("sum of a", ""), "nothing of the old file stays");
        assert_eq!((d.numbers.iter().map(Vec::len).collect::<Vec<_>>(), d.verdicts.len()), (vec![0, 1, 0], 0));
        assert_eq!(d.others, ["x.txt"]);
    }

    #[test]
    fn a_log_that_was_opened_is_not_tried_again() {
        let mut d = day_of(&["good", "bad", "held"]);
        d.files[1].refused = Some("line 3".into());
        d.files[2].refused = Some("access denied".into());
        d.files[2].sha256.clear();
        assert_eq!(shut_logs(&d), [(2, PathBuf::from("held"), "held".to_string())]);
    }
}

/// The window, from a changed file to the new answer. Each look is the one that the clock makes.
#[cfg(test)]
mod window_tests {
    use super::*;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use quarter_kit::report::As;

    const LIMIT: &str = "Receiver: GPS | satellites = sats | fix = fix\nSpan: whole record\nSatellites >= 8\n";

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pilot-fresh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// So many rows of a table, with this many satellites.
    fn table(rows: usize, sats: usize) -> String {
        (0..rows).fold("time,sats,fix\n".to_string(), |a, i| a + &format!("{},{sats},3\n", i as f64 / 5.))
    }

    fn window(cx: &mut TestAppContext) -> (Entity<Pilot>, &mut VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        cx.add_window_view(|window, cx| Pilot::new(None, window, cx))
    }

    fn look(s: &Entity<Pilot>, cx: &mut VisualTestContext) {
        s.update(cx, |s, cx| s.look_at_files(true, cx));
        cx.run_until_parked();
    }

    /// The first answer of the GPS tab, or what stands in its place.
    fn gps(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> String {
        s.read_with(cx, |s, _| match &s.gps {
            Some(Gps::Checked { rows, .. }) => rows[0].answer.word().to_string(),
            Some(Gps::Refused(w)) => w.clone(),
            Some(Gps::Missing(_)) => "missing".into(),
            _ => "nothing".into(),
        })
    }

    /// A log open with its GPS checked.
    fn opened(s: &Entity<Pilot>, dir: &Path, cx: &mut VisualTestContext) -> PathBuf {
        let log = dir.join("run.csv");
        std::fs::write(&log, table(50, 12)).unwrap();
        std::fs::write(dir.join("gps.txt"), LIMIT).unwrap();
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        assert_eq!(gps(s, cx), "PASS");
        log
    }

    #[gpui::test]
    fn a_log_that_is_written_again_gives_its_new_answer_without_a_click(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("log");
        let log = opened(&s, &dir, cx);
        s.update(cx, |s, cx| {
            s.chart.update(cx, |h, _| h.cursors = vec![4.]);
            s.note.update(cx, |i, cx| i.set("half typed", cx));
        });
        std::fs::write(&log, table(60, 5)).unwrap();
        look(&s, cx);
        assert_eq!(gps(&s, cx), "Not checked: run.csv changed on disk. It is read again once it stops changing.");
        assert!(cx.debug_bounds("file-moved").is_some(), "the page says so");
        // Check again does not bring the PASS of the old log back.
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        assert!(gps(&s, cx).starts_with("Not checked: run.csv changed"));
        look(&s, cx);
        assert_eq!(gps(&s, cx), "FAIL");
        assert!(cx.debug_bounds("file-moved").is_none());
        s.read_with(cx, |s, cx| {
            assert_eq!(s.open.as_ref().unwrap().flight.log.signals["sats"].len(), 60);
            assert_eq!(s.note.read(cx).text(), "half typed", "a typed note stays");
            assert_eq!(s.chart.read(cx).cursors, [4.]);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A person opens an own log by itself and wants to hold a limit against it: one press opens its folder, where limits are written.
    #[gpui::test]
    fn a_log_that_is_opened_by_itself_leads_to_its_limits(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("way");
        std::fs::write(dir.join("run.csv"), table(50, 12)).unwrap();
        s.update(cx, |s, cx| s.read(dir.join("run.csv"), cx));
        cx.run_until_parked();
        // The panel slides in on the clock of the test. The press is on the page as it stands after that.
        cx.executor().advance_clock(2 * quarter_kit::tokens::tokens().slow);
        s.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let at = cx.debug_bounds("way-to-limits").expect("the way is on the page");
        assert!(at.size.width > gpui::px(100.), "the panel is open: {at:?}");
        cx.simulate_click(gpui::point(at.left() + gpui::px(40.), at.center().y), gpui::Modifiers::default());
        cx.run_until_parked();
        s.read_with(cx, |s, _| {
            let k = s.day.as_ref().expect("the folder is open");
            assert_eq!((k.folder.clone(), k.day.as_ref().map(|d| d.files.len()), s.open.is_none()), (dir.clone(), Some(1), true));
        });
        // From the folder the flight has its way back, and no second one.
        s.update(cx, |s, cx| s.read(dir.join("run.csv"), cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.open.is_some() && s.day.is_some()));
        assert!(cx.debug_bounds("way-to-limits").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Another window is in front, as the editor is in which the file is written.
    #[gpui::test]
    fn the_clock_looks_also_while_another_window_is_in_front(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("clock");
        opened(&s, &dir, cx);
        cx.deactivate_window();
        std::fs::write(dir.join("gps.txt"), LIMIT.replace(">= 8", ">= 20")).unwrap();
        cx.executor().advance_clock(quarter_kit::inputs::EVERY);
        cx.run_until_parked();
        assert!(gps(&s, cx).starts_with("Not checked: gps.txt changed on disk."), "{}", gps(&s, cx));
        cx.executor().advance_clock(quarter_kit::inputs::EVERY);
        cx.run_until_parked();
        assert_eq!(gps(&s, cx), "FAIL");
        // Taken away, and the tab offers a first file.
        std::fs::remove_file(dir.join("gps.txt")).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(gps(&s, cx), "missing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn the_flight_that_it_is_compared_with_is_read_again_too(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("other");
        opened(&s, &dir, cx);
        let other = dir.join("before.csv");
        std::fs::write(&other, table(40, 9)).unwrap();
        s.update(cx, |s, cx| s.hold_against(other.clone(), cx));
        cx.run_until_parked();
        let rows = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.against().map(|(o, _)| o.flight.log.signals["sats"].len()));
        assert_eq!(rows(&s, cx), Some(40));
        std::fs::write(&other, table(45, 9)).unwrap();
        look(&s, cx);
        assert_eq!(rows(&s, cx), None, "the old one is not compared any more");
        assert!(s.read_with(cx, |s, _| s.still_true()).unwrap_err().starts_with("before.csv changed on disk"));
        look(&s, cx);
        assert_eq!(rows(&s, cx), Some(45));
        assert_eq!(gps(&s, cx), "PASS", "the open log did not change");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The log changes while the save dialog is open, and no look of the clock came before the name was chosen.
    #[gpui::test]
    fn no_report_is_written_of_a_log_that_changed_behind_the_dialog(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("report");
        let log = opened(&s, &dir, cx);
        s.update(cx, |s, cx| s.report(cx));
        cx.run_until_parked();
        std::fs::write(&log, table(60, 5)).unwrap();
        let to = dir.join("run.html");
        let name = to.clone();
        cx.simulate_new_path_selection(move |_| Some(name));
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| s.notice.clone()), Some(("run.csv changed on disk. No file was written.".to_string(), false)));
        assert!(!to.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The answers of the day: each log with the words of its first check.
    fn answers(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
        s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            d.verdicts.iter().map(|v| (v.file.map_or(String::new(), |i| d.files[i].name.clone()), v.answer.word().to_string())).collect()
        })
    }

    fn told(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    /// Two logs with 12 satellites under a limit of 8.
    fn day(s: &Entity<Pilot>, dir: &Path, cx: &mut VisualTestContext) {
        for n in ["a.csv", "b.csv"] {
            std::fs::write(dir.join(n), table(50, 12).replace(",12,", if n == "a.csv" { ",12,3" } else { ",12," })).unwrap();
        }
        std::fs::write(dir.join(LIMITS), "over the whole log\nsats min >= 8 no unit\n").unwrap();
        s.update(cx, |s, cx| s.open_day(dir.to_path_buf(), cx));
        cx.run_until_parked();
        assert_eq!(answers(s, cx), told(&[("a.csv", "PASS"), ("b.csv", "PASS")]));
    }

    #[gpui::test]
    fn the_logs_of_a_day_are_read_again_and_a_new_one_comes_in(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("day");
        day(&s, &dir, cx);
        s.update(cx, |s, cx| s.pick_channel(1, 0, None, cx));
        std::fs::write(dir.join("b.csv"), table(60, 5)).unwrap();
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("a.csv", "PASS"), ("b.csv", "Not checked")]));
        assert!(cx.debug_bounds("logs-moved").is_some());
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("a.csv", "PASS"), ("b.csv", "FAIL")]));
        assert!(cx.debug_bounds("logs-moved").is_none());
        // One before the others: the pick stays on its flight.
        std::fs::write(dir.join("0.csv"), table(50, 9)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("0.csv", "PASS"), ("a.csv", "PASS"), ("b.csv", "FAIL")]));
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().row), Some(2));
        std::fs::remove_file(dir.join("a.csv")).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("0.csv", "PASS"), ("b.csv", "FAIL")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn limits_of_a_day_that_somebody_else_wrote_are_used_and_typed_ones_stay(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("limits");
        day(&s, &dir, cx);
        let text = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().to_string());
        std::fs::write(dir.join(LIMITS), "over the whole log\nsats min >= 20 no unit\n").unwrap();
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("a.csv", "Not checked"), ("b.csv", "Not checked")]));
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("a.csv", "FAIL"), ("b.csv", "FAIL")]));
        // Typed and not saved: it is not written over, and the answers are about it.
        let mine = "over the whole log\nsats min >= 10 no unit\n";
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set(mine, cx));
            s.limits_changed(cx);
        });
        std::fs::write(dir.join(LIMITS), "over the whole log\nsats min >= 5 no unit\n").unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!((text(&s, cx).as_str(), answers(&s, cx)), (mine, told(&[("a.csv", "PASS"), ("b.csv", "PASS")])));
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| !n.1 && n.0.starts_with("limits.txt changed on disk after you opened it"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Copy and Keep ask for no name. A log that came in since the last look of the clock is not left out of them.
    #[gpui::test]
    fn a_result_is_not_copied_or_kept_without_a_log_that_just_came(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("just-came");
        day(&s, &dir, cx);
        std::fs::write(dir.join("c.csv"), table(50, 5)).unwrap();
        s.update(cx, |s, cx| s.write_day(As::Text, cx));
        cx.run_until_parked();
        let notice = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.notice.clone());
        assert_eq!(notice(&s, cx), Some((format!("{MOVED} Nothing was written."), false)));
        assert!(cx.read_from_clipboard().is_none());
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        cx.run_until_parked();
        assert_eq!(notice(&s, cx), Some((MOVED.to_string(), false)));
        assert!(!dir.join(pilot::kept::FILE).exists());
        // With the new log read, both go on.
        look(&s, cx);
        look(&s, cx);
        s.update(cx, |s, cx| s.write_day(As::Text, cx));
        cx.run_until_parked();
        assert!(cx.read_from_clipboard().and_then(|i| i.text()).is_some_and(|t| t.contains("c.csv")));
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        cx.run_until_parked();
        assert!(dir.join(pilot::kept::FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A limits.txt that is gone leaves its text in the box, and that is work that is in no file now.
    #[gpui::test]
    fn limits_whose_file_is_gone_are_not_lost(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("gone");
        day(&s, &dir, cx);
        let was = std::fs::read_to_string(dir.join(LIMITS)).unwrap();
        std::fs::remove_file(dir.join(LIMITS)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(answers(&s, cx), told(&[("a.csv", "PASS"), ("b.csv", "PASS")]));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the limits of this day"));
        // It comes back as it was, such as after a checkout.
        std::fs::write(dir.join(LIMITS), &was).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file goes, and another one comes later. Nobody typed, so no PASS against the old text stays, and the new file is read.
    /// What a person did type stays.
    #[gpui::test]
    fn other_limits_that_come_after_the_file_was_gone_are_read(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("gone-then-new");
        day(&s, &dir, cx);
        let text = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().to_string());
        let limit = |n: usize| format!("over the whole log\nsats min >= {n} no unit\n");
        let both = |w: &str| told(&[("a.csv", w), ("b.csv", w)]);
        std::fs::remove_file(dir.join(LIMITS)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(answers(&s, cx), both("PASS"), "against the text that is shown");
        std::fs::write(dir.join(LIMITS), limit(20)).unwrap();
        look(&s, cx);
        assert_eq!(answers(&s, cx), both("Not checked"));
        s.update(cx, |s, cx| s.write_day(As::Text, cx));
        cx.run_until_parked();
        assert!(cx.read_from_clipboard().is_none(), "no result goes out in between");
        look(&s, cx);
        assert_eq!((text(&s, cx), answers(&s, cx)), (limit(20), both("FAIL")));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None, "nobody typed anything");
        // Typed while the file was away: it is not written over, and the answers are about it.
        std::fs::remove_file(dir.join(LIMITS)).unwrap();
        look(&s, cx);
        look(&s, cx);
        let type_in = |s: &Entity<Pilot>, cx: &mut VisualTestContext, t: String| {
            s.update(cx, |s, cx| {
                s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set(&t, cx));
                s.limits_changed(cx);
            });
            cx.run_until_parked();
        };
        type_in(&s, cx, limit(10));
        std::fs::write(dir.join(LIMITS), limit(5)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!((text(&s, cx), answers(&s, cx)), (limit(10), both("PASS")));
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| !n.1 && n.0.starts_with("limits.txt changed on disk after you opened it"))));
        // Taken back to the text of the file that went: nothing typed is left, so the file is read.
        type_in(&s, cx, limit(20));
        assert_eq!(answers(&s, cx), both("Not checked"));
        look(&s, cx);
        assert_eq!((text(&s, cx), answers(&s, cx)), (limit(5), both("PASS")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file goes, Pilot ends without a word, and another file comes before the next start. The old text was not typed, so it
    /// does not come back over the new file. What a person typed while the file was away does come back.
    #[gpui::test]
    fn limits_of_a_file_that_went_do_not_come_back_after_a_crash(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let (dir, kept) = (folder("gone-crash"), folder("gone-crash-kept"));
        s.update(cx, |s, _| s.drafts.dir = Some(kept.clone()));
        day(&s, &dir, cx);
        let text = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().to_string());
        let limit = |n: usize| format!("over the whole log\nsats min >= {n} no unit\n");
        let both = |w: &str| told(&[("a.csv", w), ("b.csv", w)]);
        // What the window does a second after a change. The number of drafts that are there then.
        let keep = |s: &Entity<Pilot>, cx: &mut VisualTestContext| {
            s.update(cx, |s, cx| {
                let now = s.unsaved_work(cx);
                s.drafts.put(now);
                s.drafts.left().len()
            })
        };
        let start_again = |s: &Entity<Pilot>, cx: &mut VisualTestContext| {
            s.update(cx, |s, cx| {
                s.drafts = Default::default();
                s.drafts.dir = Some(kept.clone());
                s.day = None;
                s.open_day(dir.clone(), cx);
            });
            cx.run_until_parked();
        };
        std::fs::remove_file(dir.join(LIMITS)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the limits of this day"), "a close still asks");
        assert_eq!(keep(&s, cx), 0, "nobody typed anything");
        std::fs::write(dir.join(LIMITS), limit(20)).unwrap();
        start_again(&s, cx);
        assert_eq!((text(&s, cx), answers(&s, cx)), (limit(20), both("FAIL")));
        // Typed while the file is away.
        std::fs::remove_file(dir.join(LIMITS)).unwrap();
        look(&s, cx);
        look(&s, cx);
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set(&limit(10), cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        assert_eq!(keep(&s, cx), 1);
        start_again(&s, cx);
        assert_eq!((text(&s, cx), answers(&s, cx)), (limit(10), both("PASS")));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&kept);
    }

    /// A comparison with a file of settings goes on when the log is read again, and follows that file too.
    #[gpui::test]
    fn a_comparison_with_a_parameter_file_stays_and_is_worked_out_anew(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("held");
        let (log, file) = (dir.join("a.ulg"), dir.join("base.param"));
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(&file, "MC_ROLL_P 6.5\n").unwrap();
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.hold_settings(file.clone(), cx));
        // None: nothing is compared. Else what is said of the one setting: None when it is the same.
        let roll = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.held.as_ref().map(|h| h.differ.iter().find(|d| d.0 == "MC_ROLL_P").map(|d| (d.1, d.2))));
        let why = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.fresh.held.why.clone().unwrap_or_default());
        assert_eq!(roll(&s, cx), Some(None));
        std::fs::write(&log, pilot::sample::flight(8., 20., false)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(roll(&s, cx), Some(Some((Some(6.5), Some(8.)))));
        std::fs::write(&file, "MC_ROLL_P 8\n").unwrap();
        look(&s, cx);
        assert_eq!(why(&s, cx), "base.param changed on disk. It is read again once it stops changing.");
        look(&s, cx);
        assert_eq!((roll(&s, cx), why(&s, cx)), (Some(None), String::new()));
        std::fs::remove_file(&file).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(why(&s, cx), "base.param is no longer there. It is read when it is back.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One part that is from the day after the first of two flights.
    fn vehicle(hours: &str) -> String {
        format!("name = \"Quad\"\n\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"\nhours = {hours}\n")
    }

    /// The first part of the logbook: whether it is due, how many doubts it has, and its hours in words.
    fn part(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> (bool, usize, String) {
        s.read_with(cx, |s, _| {
            let a = &s.book.as_ref().unwrap().ages()[0];
            (a.due, a.doubts.len(), a.words())
        })
    }

    fn logbook(s: &Entity<Pilot>, dir: &Path, cx: &mut VisualTestContext) {
        std::fs::write(dir.join("2026-11-01 a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(dir.join("2026-12-01 b.ulg"), pilot::sample::flight(7., 19., false)).unwrap();
        std::fs::write(dir.join("vehicle.toml"), vehicle("1")).unwrap();
        s.update(cx, |s, cx| s.open_book(dir.to_path_buf(), cx));
        cx.run_until_parked();
        assert_eq!(part(s, cx), (false, 0, "0.0 of 1 h".to_string()));
    }

    /// Somebody writes a shorter interval into vehicle.toml beside the window. The part was not due until a click on the window.
    #[gpui::test]
    fn a_part_is_due_as_soon_as_its_new_interval_is_on_the_disk(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("book-toml");
        logbook(&s, &dir, cx);
        cx.deactivate_window();
        std::fs::write(dir.join("vehicle.toml"), vehicle("0.001")).unwrap();
        cx.executor().advance_clock(quarter_kit::inputs::EVERY);
        cx.run_until_parked();
        assert_eq!(part(&s, cx), (false, 1, "at least 0.0 of 1 h, not checked".to_string()));
        assert!(cx.debug_bounds("book-moved").is_some(), "the page says so");
        cx.executor().advance_clock(quarter_kit::inputs::EVERY);
        cx.run_until_parked();
        assert_eq!(part(&s, cx), (true, 0, "0.0 of 0.001 h".to_string()));
        // One that cannot be read, and then none: the part stays, and it is not said to have hours left.
        std::fs::write(dir.join("vehicle.toml"), "nme = 1\n").unwrap();
        look(&s, cx);
        look(&s, cx);
        let why = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.book.as_ref().unwrap().fresh.limits.why.clone().unwrap_or_default());
        assert!(why(&s, cx).starts_with("vehicle.toml changed on disk and cannot be read: "), "{}", why(&s, cx));
        assert_eq!(part(&s, cx).1, 1);
        std::fs::remove_file(dir.join("vehicle.toml")).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!((why(&s, cx).as_str(), part(&s, cx).1), ("vehicle.toml is no longer there. It is read when it is back.", 1));
        std::fs::write(dir.join("vehicle.toml"), vehicle("1")).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(part(&s, cx), (false, 0, "0.0 of 1 h".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn a_new_log_of_a_vehicle_counts_while_another_window_is_in_front(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("book-logs");
        logbook(&s, &dir, cx);
        let flown = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.book.as_ref().unwrap().flown.as_ref().map_or(0, Vec::len));
        std::fs::write(dir.join("2026-12-02 c.ulg"), pilot::sample::flight(8., 20., false)).unwrap();
        look(&s, cx);
        assert_eq!((flown(&s, cx), part(&s, cx)), (2, (false, 1, "at least 0.0 of 1 h, not checked".to_string())));
        look(&s, cx);
        assert_eq!((flown(&s, cx), part(&s, cx)), (3, (false, 0, "0.0 of 1 h".to_string())));
        // The clock does it alone too, with fewer looks.
        cx.deactivate_window();
        std::fs::write(dir.join("2026-12-03 d.ulg"), pilot::sample::flight(9., 21., false)).unwrap();
        for _ in 0..3 * SELDOM {
            cx.executor().advance_clock(quarter_kit::inputs::EVERY);
            cx.run_until_parked();
        }
        assert_eq!((flown(&s, cx), part(&s, cx).1), (4, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The table of an altimeter comes while another program holds it, and is let go with the same size and time.
    #[cfg(unix)]
    #[gpui::test]
    fn a_table_of_a_vehicle_that_was_held_counts_when_it_is_let_go(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt;
        let (s, cx) = window(cx);
        let dir = folder("book-held");
        logbook(&s, &dir, cx);
        let table = dir.join("2026-12-02 c.csv");
        let lock = |to: u32| std::fs::set_permissions(&table, std::fs::Permissions::from_mode(to)).unwrap();
        // How many flights there are, and how many files are said not to be searched.
        let shown = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| {
            let b = s.book.as_ref().unwrap();
            (b.flown.as_ref().map_or(0, Vec::len), b.skipped.len())
        });
        std::fs::write(&table, "time,height,state_name\n0,0,pad\n").unwrap();
        lock(0);
        if std::fs::File::open(&table).is_ok() {
            // The administrator opens every file.
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        look(&s, cx);
        look(&s, cx);
        assert_eq!((shown(&s, cx), part(&s, cx).2), ((2, 1), "at least 0.0 of 1 h, not checked".to_string()));
        lock(0o644);
        look(&s, cx);
        look(&s, cx);
        assert_eq!(shown(&s, cx), (3, 0));
        // Held again while the flights are read for another log: it is missing then, and comes back.
        lock(0);
        std::fs::write(dir.join("2026-12-03 d.ulg"), pilot::sample::flight(8., 20., false)).unwrap();
        look(&s, cx);
        look(&s, cx);
        assert_eq!(shown(&s, cx), (3, 1));
        look(&s, cx);
        assert_eq!(shown(&s, cx), (3, 1), "it is still said");
        lock(0o644);
        look(&s, cx);
        look(&s, cx);
        assert_eq!(shown(&s, cx), (4, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn no_page_of_a_day_is_written_when_a_log_changed_behind_the_dialog(cx: &mut TestAppContext) {
        let (s, cx) = window(cx);
        let dir = folder("behind");
        day(&s, &dir, cx);
        for kind in [As::Page, As::Excel] {
            s.update(cx, |s, cx| s.write_day(kind, cx));
            cx.run_until_parked();
            let rows = if kind == As::Page { 61 } else { 62 };
            std::fs::write(dir.join("b.csv"), table(rows, 5)).unwrap();
            let to = dir.with_extension("out");
            let name = to.clone();
            cx.simulate_new_path_selection(move |_| Some(name));
            cx.run_until_parked();
            let said = s.read_with(cx, |s, _| s.notice.clone()).expect("a message");
            assert!(!said.1 && said.0.starts_with("Not saved: Logs were added"), "{said:?}");
            assert!(!to.with_extension("html").exists() && !to.with_extension("xlsx").exists());
            look(&s, cx);
            look(&s, cx);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
