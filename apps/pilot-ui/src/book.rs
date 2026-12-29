//! The book of a vehicle: its flights, its hours, how old its parts are, and what was done to it. And what Pilot writes
//! out of one flight: the page to send, and the settings as a file.

use std::path::{Path, PathBuf};

use gpui::{Context, Div, Entity, FontWeight, PathPromptOptions, Role, SharedString, div, prelude::*, px, relative};
use pilot::params;
use pilot::vehicle::{Age, Book, Change, Did, Flown, Part, date, flights_told, typed_part, unknown};
use quarter_kit::FollowsFocus;
use quarter_kit::disk::OnDisk;
use quarter_kit::drafts::{Work, said};
use quarter_kit::input::{Input, InputEvent};
use quarter_kit::work::{Job, Signal, run};
use quarter_kit::{Kind, button, c, icon, icon_button};

use crate::day::MOVED;
use crate::fresh::{Basis, DayWatch, Held, Lies, News};
use crate::kept::{History, Loss};
use crate::state::Pilot;

/// Makes the text of a file, away from the window's thread.
pub(crate) type Make = Box<dyn FnOnce(&Signal) -> Result<String, String> + Send>;

pub struct Shelf {
    pub title: String,
    pub dir: PathBuf,
    pub(crate) book: Book,
    /// What the clock saw of the logs and of vehicle.toml, which stands in the place of the limits.
    pub(crate) fresh: DayWatch,
    pub(crate) flown: Option<Vec<Flown>>,
    /// What of the folder was not searched, with the reason.
    pub(crate) skipped: Vec<String>,
    /// The logs as they were right before they were read.
    pub(crate) lies: Lies,
    /// The flights are read now. Until then the clock leaves the folder alone.
    pub(crate) reading: bool,
    pub(crate) did: Entity<Input>,
    part: Entity<Input>,
    /// The text of the book before each change, and the one that was written last.
    steps: History<String>,
    wrote: Option<String>,
    pub closing: bool,
    /// Of this reading of the flights: an answer of an older one is thrown away.
    pub(crate) run: usize,
}

impl Shelf {
    /// What is not as it was read: in short for each part, and in whole sentences for the page.
    fn moved(&self) -> Vec<(&'static str, String)> {
        let book = self.fresh.limits.why.clone().map(|why| ("vehicle.toml is not the one that was read", why));
        let logs = (self.fresh.news != News::default()).then(|| ("the logs in this folder are not the ones that were read", format!("{MOVED} {}", self.fresh.news.said).trim_end().to_string()));
        book.into_iter().chain(logs).collect()
    }

    /// The parts and their hours. While a file under them is not the one that was read, no part is said to have hours left.
    pub(crate) fn ages(&self) -> Vec<Age> {
        let mut ages = self.book.ages_told(self.flown.as_deref().unwrap_or_default(), &self.skipped);
        for (short, _) in self.moved() {
            ages.iter_mut().for_each(|a| a.doubts.push(short.into()));
        }
        ages
    }

    /// A line of the logbook that was typed and not entered.
    pub fn unsaved(&self, cx: &gpui::App) -> Option<Work> {
        let of = |i: &Entity<Input>| i.read(cx).text().to_string();
        let (did, part) = (of(&self.did), of(&self.part));
        let typed = !did.trim().is_empty() || !part.trim().is_empty();
        typed.then(|| Work { file: self.dir.join("vehicle.toml"), text: serde_json::json!({"did": did, "part": part}).to_string(), was: String::new() })
    }

    pub fn dress(&self, t: &quarter_shell::theme::Theme, cx: &mut Context<Pilot>) {
        for i in [&self.did, &self.part] {
            i.update(cx, |i, _| i.theme = t.clone());
        }
    }
}

/// The file of a book and its text, or the beginning of a new one when there is none.
fn read_book(dir: &Path) -> Result<(Option<OnDisk>, String), String> {
    let file = dir.join("vehicle.toml");
    match OnDisk::read(&file) {
        Ok((d, _)) if d.foreign => Err(format!("{} is not written as UTF-8. Save it as that first.", file.display())),
        Ok((d, t)) => Book::read(&t).map(|_| (Some(d), t)).map_err(|e| format!("Could not read {}: {e}.", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((None, Book::fresh(&dir.file_name().unwrap_or_default().to_string_lossy()))),
        Err(e) => Err(format!("Could not read {}: {e}.", file.display())),
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// How the line in the box of the parts will be read, said under it while it is typed. `false` when it will not be added.
fn reading_of(t: &str) -> (String, bool) {
    match typed_part(t) {
        Err(why) => (why, false),
        Ok((name, hours)) if hours > 0. => {
            // One digit at the end may belong to the name, as in "Motor 2".
            let number = t.split_whitespace().last().is_some_and(|w| w.len() == 1 && w.bytes().all(|c| c.is_ascii_digit()));
            let hint = if number { format!(" If {hours} belongs to the name, type {t} 0.") } else { String::new() };
            (format!("Press Enter to add {name} with a service interval of {hours} h.{hint}"), true)
        }
        Ok((name, _)) => (format!("Press Enter to add {name} with no service interval."), true),
    }
}

impl Pilot {
    pub fn ask_book(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await
                && let Some(d) = p.into_iter().next()
            {
                this.update(cx, |s, cx| s.open_book(d, cx)).ok();
            }
        })
        .detach();
    }

    pub fn open_book(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let again = dir.clone();
        if !self.may_go_then(cx, move |s, cx| s.open_book(again, cx)) { return }
        let file = dir.join("vehicle.toml");
        let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let fresh = DayWatch::of(Basis::of([&file]));
        let book = match read_book(&dir) {
            Ok((_, t)) => Book::read(&t).unwrap_or_default(),
            Err(e) => return self.say(e, false, cx),
        };
        let mut field = |hint: &str, then: fn(&mut Self, String, &mut Context<Self>) -> bool| {
            let theme = self.theme.clone();
            let i = cx.new(|cx| Input::new(hint, theme, cx));
            cx.subscribe(&i, move |s: &mut Self, i, e, cx| {
                if matches!(e, InputEvent::Changed) {
                    if let Some(b) = &mut s.book { b.closing = false }
                    cx.notify();
                }
                if matches!(e, InputEvent::Enter { .. }) {
                    let t = i.read(cx).text().trim().to_string();
                    // The box is empty again when it is in the file, and not before.
                    if !t.is_empty() && then(s, t, cx) {
                        i.update(cx, |i, cx| i.set("", cx));
                        s.entry_done(cx);
                    }
                }
            })
            .detach();
            i
        };
        let did = field("What was done? Press Enter to save it with the date", Self::enter_did);
        let part = field("Part and service interval in hours, such as Propellers 25", Self::enter_part);
        self.page_changes();
        self.book = Some(Shelf { fresh, lies: Lies::default(), reading: false, title: if book.name.is_empty() { name } else { book.name.clone() }, dir: dir.clone(), book, flown: None, skipped: vec![], did, part, steps: History::default(), wrote: None, closing: false, run: 0 });
        (self.home, self.open, self.rocket, self.plane, self.check, self.part, self.notice) = (false, None, None, None, None, None, None);
        self.day = None;
        // Without a vehicle.toml, Recent would open the folder as a folder of logs.
        if file.exists() {
            self.remember(&dir);
        }
        self.bring_back_entry(cx);
        self.read_flights(cx);
        cx.notify();
    }

    /// Reads the flights of the book in front, away from the window.
    pub(crate) fn read_flights(&mut self, cx: &mut Context<Self>) {
        // A number of its own, not the one of the pages: a log that is opened and cannot be read leaves this book in front.
        static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(b) = &mut self.book else { return };
        // An answer of a look that began before is thrown away.
        (b.run, b.reading, b.fresh.looking) = (run, true, false);
        let (dir, folder, was) = (b.dir.clone(), b.dir.clone(), b.lies.clone());
        let look = cx.background_spawn(async move { Lies::of(&folder, &was) });
        cx.spawn(async move |this, cx| {
            // Looked at before they are read: a change in between is then seen as one.
            let lies = look.await;
            if !this.update(cx, |s, cx| s.before_flights(run, lies.as_ref(), cx)).unwrap_or(false) {
                return;
            }
            let (out, skipped) = cx.background_spawn(async move { flights_told(&dir, |_, _| {}) }).await;
            this.update(cx, |s, cx| {
                if let Some(b) = s.book.as_mut().filter(|b| b.run == run) {
                    let lies = lies.unwrap_or_default().after_reading(&out, &b.dir);
                    (b.flown, b.skipped, b.lies, b.reading) = (Some(out), skipped, lies, false);
                    b.fresh.logs_taken();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Makes one change in the file as it is now, and not as it was when the page was opened: a person or a synced folder
    /// may have changed it since.
    fn change_book(&mut self, c: Change, cx: &mut Context<Self>) -> bool {
        self.write_book(cx, |_, text| Book::change(text, &c).map(|n| (n, true)).map_err(|e| format!("Logbook not changed: {e}.")))
    }

    /// One change back or forth. Only when the file is as Pilot wrote it: what somebody else did to it stays.
    pub fn step_book(&mut self, forth: bool, cx: &mut Context<Self>) {
        self.write_book(cx, |b, text| {
            if b.wrote.as_deref().is_some_and(|w| w != text) {
                return Err("vehicle.toml was changed outside Pilot, so the last change cannot be undone here.".into());
            }
            b.steps.go(forth, || text.to_string()).map(|n| (n, false)).ok_or_else(|| String::from(if forth { "There is nothing to redo." } else { "There is nothing to undo." }))
        });
    }

    /// Writes the book that is made of the one in the file. `true` beside the new text keeps the old one as a step.
    fn write_book(&mut self, cx: &mut Context<Self>, make: impl FnOnce(&mut Shelf, &str) -> Result<(String, bool), String>) -> bool {
        let Some(b) = &mut self.book else { return false };
        let done = read_book(&b.dir).and_then(|(disk, text)| {
            let (new, step) = make(b, &text)?;
            match disk {
                Some(mut d) => d.write(&new).map_err(|e| format!("{e}."))?,
                // There was none yet. One that came this very moment is not written over.
                None => std::fs::File::create_new(b.dir.join("vehicle.toml")).and_then(|mut f| std::io::Write::write_all(&mut f, new.as_bytes())).map_err(|e| format!("Logbook not saved: {e}."))?,
            }
            if step {
                b.steps.push(text);
            }
            b.wrote = Some(new.clone());
            Book::read(&new)
        });
        let good = done.is_ok();
        let dir = b.dir.clone();
        match done {
            Ok(new) => {
                b.book = new;
                // Only now: when nothing was written, a change by somebody else is still to be read.
                b.fresh.limits = Basis::of([&dir.join("vehicle.toml")]);
                // Also a logbook that has its file only now.
                self.remember(&dir);
            }
            Err(e) => self.say(e, false, cx),
        }
        cx.notify();
        good
    }

    fn enter_did(&mut self, t: String, cx: &mut Context<Self>) -> bool {
        self.change_book(Change::Did(Did { when: today(), what: t }), cx)
    }

    fn enter_part(&mut self, t: String, cx: &mut Context<Self>) -> bool {
        match typed_part(&t) {
            Ok((name, hours)) => self.change_book(Change::Part(Part { name, since: today(), hours }), cx),
            // The box keeps the line, to be corrected.
            Err(why) => {
                self.say(why, false, cx);
                false
            }
        }
    }

    /// The part counts from today and an entry says so, as one change: one Ctrl+Z takes both back. The entry is written only
    /// when the hours did start again.
    fn replaced_today(&mut self, i: usize, name: String, cx: &mut Context<Self>) -> bool {
        let day = today();
        let did = Change::Did(Did { when: day.clone(), what: format!("{name} replaced") });
        let renew = Change::Renew(i, name, day);
        self.write_book(cx, move |_, text| Book::change(text, &renew).and_then(|t| Book::change(&t, &did)).map(|n| (n, true)).map_err(|e| format!("Logbook not changed: {e}.")))
    }

    /// What was typed in the boxes and not entered, entered as Enter would: for Save in the close question.
    pub fn save_typed_book(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.book else { return };
        let boxes: [(Entity<Input>, fn(&mut Self, String, &mut Context<Self>) -> bool); 2] = [(b.did.clone(), Self::enter_did), (b.part.clone(), Self::enter_part)];
        for (i, enter) in boxes {
            let t = i.read(cx).text().trim().to_string();
            if !t.is_empty() && enter(self, t, cx) {
                i.update(cx, |i, cx| i.set("", cx));
            }
        }
        self.entry_done(cx);
    }

    /// Once nothing typed is left in the boxes, nothing is kept: it would be entered twice.
    fn entry_done(&mut self, cx: &mut Context<Self>) {
        if !self.book_typed(cx)
            && let Some(at) = self.book.as_ref().map(|b| b.dir.join("vehicle.toml"))
        {
            self.drafts.done(&at);
        }
    }

    /// What was typed into the boxes last time and not entered.
    fn bring_back_entry(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.book else { return };
        let Some(found) = self.drafts.find(&b.dir.join("vehicle.toml"), "") else { return };
        let v: serde_json::Value = serde_json::from_str(&found.text).unwrap_or_default();
        for (i, key) in [(&b.did, "did"), (&b.part, "part")] {
            i.update(cx, |i, cx| i.set(v[key].as_str().unwrap_or_default(), cx));
        }
        let (told, good) = said("the logbook entry", false);
        self.say(told, good, cx);
    }

    /// A line that was typed and not entered is in no file yet.
    /// An entry of the logbook that was typed and not added.
    pub fn book_typed(&self, cx: &gpui::App) -> bool {
        self.book.as_ref().is_some_and(|b| [&b.did, &b.part].iter().any(|i| !i.read(cx).text().trim().is_empty()))
    }

    pub fn may_leave_book(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.book.as_ref().filter(|b| [&b.did, &b.part].iter().any(|i| !i.read(cx).text().trim().is_empty())).map(|_| Loss::Entry);
        self.asks(loss, |s| s.book.as_mut().map(|b| &mut b.closing), cx)
    }

    /// The window came to the front: the book as it is now, without waiting for the clock.
    pub fn wake_book(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.book else { return };
        let (reading, moved) = (b.reading, b.fresh.limits.stands().is_err());
        // Also when no log changed: one that another program held may open now.
        if !reading {
            self.read_flights(cx);
        }
        if moved {
            self.read_vehicle(cx);
        }
    }

    // ---------- what is written out of a flight

    /// One file at a time: a second one would stop the first.
    fn still_saving(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.saving.is_some();
        if busy {
            self.say("The last file is still being saved. Wait for it, or stop it.", false, cx);
        }
        busy
    }

    /// Stop while a file is made. One that is being written is not stopped, and says so itself.
    pub fn stop_saving(&mut self, cx: &mut Context<Self>) {
        if self.saving.as_ref().is_some_and(Job::stop) {
            self.saving = None;
            self.say("Stopped. No file was written.", false, cx);
        }
    }

    /// Asks for a place and writes a text there. `gather` takes from the window what the text is made of, and gives the work
    /// that makes it. That work and the writing are a job, so the window goes on.
    pub(crate) fn write_to(&mut self, name: String, cx: &mut Context<Self>, gather: impl FnOnce(&mut Self, &Path) -> Result<Make, String> + 'static) {
        self.write_one_of(name, &[], cx, gather);
    }

    /// [`Self::write_to`], where a name that was typed with one of the endings in `also` keeps it: `gather` makes that kind too.
    fn write_one_of(&mut self, name: String, also: &'static [&'static str], cx: &mut Context<Self>, gather: impl FnOnce(&mut Self, &Path) -> Result<Make, String> + 'static) {
        if self.still_saving(cx) {
            return;
        }
        let dir = quarter_kit::save::dir(self.open.as_ref().and_then(|o| o.path.as_deref()).and_then(Path::parent).map(crate::state::save_beside));
        let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(f))) = rx.await else { return };
            let f = if ext.is_empty() || f.extension().is_some_and(|e| also.iter().any(|a| e.eq_ignore_ascii_case(a))) { f } else {
                match crate::kept::with_end(f, &ext) {
                    Ok(f) => f,
                    Err(e) => return drop(this.update(cx, |s, cx| s.say(e, false, cx))),
                }
            };
            quarter_kit::save::used(&f);
            this.update(cx, |s, cx| {
                // Two dialogs may stand open.
                if s.still_saving(cx) {
                    return;
                }
                // What cannot be made is said: a person who chose a file name would else think that it is written.
                let none = |e: String| format!("{}. No file was written.", e.trim_end_matches('.'));
                let make = match gather(s, &f) {
                    Ok(m) => m,
                    Err(e) => return s.say(none(e), false, cx),
                };
                run(s, |s| &mut s.saving, "Saving the file", cx, move |signal: &Signal| -> Result<String, String> {
                    let text = make(signal).map_err(none)?;
                    if !signal.may_write() {
                        return Err(none("It was stopped".into()));
                    }
                    let warning = text.lines().next().and_then(|l| l.strip_prefix(params::WARNING)).map(|w| format!(" {w}")).unwrap_or_default();
                    quarter_link::whole(&f, text).map(|()| format!("Saved {}.{warning}", f.display())).map_err(|e| format!("Not saved: {e}."))
                }, |s, out, cx| match out {
                    Ok(said) => s.say(said, true, cx),
                    Err(e) => s.say(e, false, cx),
                });
            })
            .ok();
        })
        .detach();
    }

    /// One page about the flight in front, against the other one when there is one.
    pub fn report(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        let title = o.path.as_deref().and_then(Path::file_stem).map_or_else(|| o.title.clone(), |n| n.to_string_lossy().into_owned());
        let (asked, from) = (o.flight.clone(), o.path.clone());
        self.write_one_of(format!("{title}.html"), &["md"], cx, move |s, f| {
            // Another flight may be in front by now. Its report must not get the name of this one.
            let o = s.open.as_ref().filter(|o| std::sync::Arc::ptr_eq(&o.flight, &asked)).ok_or_else(|| if from.is_some() && s.open.as_ref().is_some_and(|o| o.path == from) { READ_AGAIN } else { CLOSED })?;
            // The last look after the dialog: a log that was changed meanwhile has another report.
            s.still_true()?;
            let (flight, other) = (o.flight.clone(), s.other.as_ref().map(|(x, _)| (x.title.clone(), x.flight.clone())));
            let md = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
            Ok(Box::new(move |_: &Signal| {
                let before = other.as_ref().map(|(t, x)| (t.as_str(), &**x));
                Ok(if md { pilot::report::markdown(&title, &flight, before) } else { pilot::report::html(&title, &flight, before) })
            }))
        });
    }

    /// The flight in front played again on a map and in 3D: a page that is written into Pilot's own folder and opened in
    /// the browser. A flight of a folder has its times out of limits marked.
    pub fn replay_3d(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.still_true() {
            return self.say(format!("The 3D replay was not made: {e}."), false, cx);
        }
        let Some(o) = &self.open else { return };
        let of_day = self.day.as_ref().filter(|k| !k.reading()).and_then(|k| {
            let d = k.day.as_ref()?;
            Some((d, d.files.iter().position(|f| Some(&f.path) == o.path.as_ref())?))
        });
        let (marks, notes) = pilot::replay::marks_of(of_day);
        let (flight, title) = (o.flight.clone(), o.title.clone());
        let name = format!("{}-3d.html", Path::new(&title).file_stem().map_or_else(|| "flight".into(), |n| n.to_string_lossy().into_owned()));
        let dir = quarter_kit::settings::quarter_dir().unwrap_or_else(std::env::temp_dir).join("Pilot").join("replays");
        cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move {
                let page = pilot::replay::html(&flight, &title, &marks, &notes)?;
                let file = dir.join(name);
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                quarter_link::whole(&file, page).map_err(|e| e.to_string())?;
                Ok::<_, String>(file)
            })
            .await;
            this.update(cx, |s, cx| match made {
                Ok(file) => {
                    cx.open_with_system(&file);
                    s.say(format!("The 3D replay opens in your browser. It holds the positions of the flight: {}", file.display()), true, cx);
                }
                Err(e) => s.say(format!("No 3D replay: {}.", e.trim_end_matches('.')), false, cx),
            })
            .ok();
        })
        .detach();
    }

    /// The report of one flight on the clipboard, as text with a few signs of Markdown.
    pub fn copy_flight(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.still_true() {
            return self.say(format!("Not copied: {e}."), false, cx);
        }
        let Some(o) = &self.open else { return };
        let before = self.other.as_ref().map(|(x, _)| (x.title.as_str(), &*x.flight));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(pilot::report::markdown(&o.title, &o.flight, before)));
        self.say("The result is copied as text. Paste it where you need it.", true, cx);
    }

    /// The settings of the log as a file for its ground station: those at its start or at its end. With None a log in which
    /// settings changed is refused, with what changed, because the file goes into an aircraft.
    pub fn write_settings(&mut self, at: Option<params::At>, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_ref().filter(|o| !o.flight.log.params.is_empty()) else { return self.say("This log has no parameters.", false, cx) };
        let form = if o.flight.log.stack == "ArduPilot" { params::Form::ArduPilot } else { params::Form::QGroundControl };
        let of = params::Loaded::of_log(o.title.clone(), &o.flight.log);
        // Before a file name is asked for: what cannot be written is said at once.
        if let Err(why) = params::export(&of, at, form) {
            return self.say(format!("{}.", why.trim_end_matches('.')), false, cx);
        }
        let log = self.fresh.log.clone();
        // The log that was checked is the one that is written, also when a different one is opened meanwhile.
        self.write_to(if form == params::Form::ArduPilot { "vehicle.param" } else { "vehicle.params" }.into(), cx, move |_, _| {
            log.stands()?;
            Ok(Box::new(move |_: &Signal| params::export(&of, at, form).map(|(text, _)| text)))
        });
    }

    /// Holds the settings of the flight against a file of them.
    pub fn settings_against(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Compare".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let Some(f) = p.into_iter().next() else { return };
            this.update(cx, |s, cx| s.hold_settings(f, cx)).ok();
        })
        .detach();
    }

    pub(crate) fn hold_settings(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Looked at before it is read: a change in between is then seen as one.
        let seen = Basis::of([&file]);
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string());
        if let Some(c) = text.as_ref().ok().and_then(|t| params::cut_reason(t)) {
            return self.say(format!("{name} was not compared: {c}."), false, cx);
        }
        match text.and_then(|t| params::read(&t)) {
            Ok(p) => {
                // The flight may have been closed while the file was chosen.
                let Some(o) = &self.open else { return };
                let differ = params::changes(&p, &o.flight.log.params);
                self.held = Some(Held { name, file, params: p, differ });
                self.fresh.held = seen;
                self.side = crate::state::Side::Settings;
                cx.notify();
            }
            Err(e) => self.say(format!("{name} is not a parameter file: {e}."), false, cx),
        }
    }

    pub fn book_page(&self, b: &Shelf, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let none = vec![];
        let flown = b.flown.as_ref().unwrap_or(&none);
        let good = flown.iter().filter(|f| f.wrong.is_none()).count();
        // An empty sum is -0.0, which would be written "-0.0 h".
        let hours = flown.iter().filter_map(|f| f.air).sum::<f64>() / 3600. + 0.;
        // The flights as the kit's rows: an icon tile, the file, what came of it, and the day at the right.
        let rows = flown.iter().take(1000).enumerate().map(|(i, f)| {
            let open = f.file.clone();
            let name = quarter_report::place::within(&f.file, &b.dir);
            let glyph = if f.wrong.is_some() { "file" } else if f.bad > 0 { "circle-x" } else if f.watch > 0 { "alert" } else { "circle-check" };
            let air = match &f.wrong { Some(w) => w.chars().take(60).collect::<String>(), None => f.air.map_or("flight time not logged".into(), |a| format!("{:.1} min", a / 60.)) };
            let line = match (&f.wrong, f.bad, f.watch) { (None, 0, 0) | (Some(_), _, _) => air, (None, bad, 0) => format!("{air}, {bad} to look at"), (None, 0, w) => format!("{air}, {w} to watch"), (None, bad, w) => format!("{air}, {bad} to look at, {w} to watch") };
            quarter_kit::pieces::list_row(t, ("flown", i), glyph, name, line, date(f.day)).on_click(cx.listener(move |s, _, _, cx| s.read(open.clone(), cx)))
        });
        let reading = b.flown.is_none();
        let ages = b.ages();
        let parts = ages.into_iter().enumerate().map(|(i, a)| {
            // While the flights are read nothing is known of them, so nothing is said of the hours yet.
            let hours = if reading { "reading the flights".to_string() } else { a.words() };
            let (p, used) = (a.part, a.used);
            let unread = p.unread().map(|why| format!("Not checked: {why}."));
            let doubts = if reading { vec![] } else { a.doubts };
            let (new, gone) = (p.name.clone(), p.name.clone());
            let ink = match used { Some(u) if u >= 1. => t.removed_edge, _ if !doubts.is_empty() => t.changed_edge, Some(u) if u >= 0.8 => t.changed_edge, _ => t.action };
            div().flex().flex_none().flex_col().gap_1().p_3().rounded(px(quarter_kit::tokens::tokens().radius_card)).bg(crate::fill(&t))
                .child(div().flex().items_center().gap_2().child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(p.name.clone())).child(div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(hours))
                    .child(icon_button(t, ("part-new", i), "refresh-cw", "Replaced today. Restart the hours", false, cx.listener(move |s, _, _, cx| {
                        s.replaced_today(i, new.clone(), cx);
                    })))
                    .child(icon_button(t, ("part-gone", i), "x", "Remove from the logbook", false, cx.listener(move |s, _, _, cx| if s.change_book(Change::Gone(i, gone.clone()), cx) { s.say(format!("Removed {gone}. Ctrl+Z brings it back."), true, cx) }))))
                .when_some(used, |d, u| d.child(div().h(px(5.)).w_full().rounded_full().bg(c(quarter_kit::tokens::colour(t, "pill"))).child(div().h_full().w(relative(u.clamp(0., 1.) as f32)).rounded_full().bg(c(ink)))))
                .child(div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(format!("since {}{}", p.since, if used.is_some_and(|u| u >= 1.) { ", due now" } else { "" })))
                .children(doubts.into_iter().chain(unread).map(|d| div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.changed_ink)).line_height(relative(1.4)).child(d)))
        });
        let room = |i: &Entity<Input>| div().flex().items_center().h(px(30.)).px_2().rounded(px(10.)).bg(c(t.surface_hover)).child(div().flex_1().min_w_0().child(i.clone()));
        quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0().min_w_0()
            .child(quarter_kit::dock::region(t).flex().flex_col().flex_1().min_w_0().min_h_0()
                .child(crate::cards::stat_card(t, {
                    let mut v = vec![("Flights", good.to_string(), String::new())];
                    if good < flown.len() {
                        v.push(("Not counted", (flown.len() - good).to_string(), String::new()));
                    }
                    v.push(("Flight time", format!("{hours:.1} h"), String::new()));
                    v.push(("With problems", flown.iter().filter(|f| f.bad > 0).count().to_string(), String::new()));
                    v.extend(flown.first().map(|f| ("Last flight", date(f.day), String::new())));
                    v
                }))
                .child(div().id("flown").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_5().pb_4().gap_1()
                    .when(b.flown.is_none(), |d| d.child(div().py_4().text_color(c(t.ink_3)).child("Reading the flights. This is slow only the first time.")))
                    .when(b.flown.as_ref().is_some_and(Vec::is_empty), |d| d.child(div().py_4().text_color(c(t.ink_3)).child("No logs in this folder yet. Put the .ulg, .bin or .mcap files of this vehicle here.")))
                    .children(rows)))
            .child(quarter_kit::dock::region(t).flex().flex_col().flex_none().w(px(340.)).min_h_0().child(div().id("book-side").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_4().gap_2()
                .child(div().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child("Parts and hours"))
                .children(b.moved().into_iter().map(|(_, why)| div().debug_selector(|| "book-moved".into()).text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(format!("Not checked: {why}"))))
                .children(parts)
                .children(unknown(flown).map(|s| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(s)))
                // With parts, each says this itself.
                .children(b.skipped.iter().filter(|_| b.book.parts.is_empty()).map(|s| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(format!("Not searched: {s}"))))
                .child(room(&b.part))
                .children(Some(b.part.read(cx).text().trim()).filter(|s| !s.is_empty()).map(reading_of).map(|(said, good)| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(if good { t.ink_3 } else { t.changed_ink })).line_height(relative(1.45)).child(said)))
                .child(div().pt_4().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child("Maintenance")).child(room(&b.did))
                .child({
                    // What was done, by the day it was done.
                    let mut days: Vec<(String, Vec<quarter_kit::pieces::Event>)> = vec![];
                    for d in b.book.history().into_iter().take(200) {
                        let e = quarter_kit::pieces::Event::new(d.what.clone(), "", "");
                        match days.last_mut() {
                            Some((day, list)) if *day == d.when => list.push(e),
                            _ => days.push((d.when.clone(), vec![e])),
                        }
                    }
                    quarter_kit::pieces::timeline(t, days)
                })
                .child(div().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child("The logbook is the file vehicle.toml in this folder. Hours come from the logs, so a flight without a log is missing."))
                .child(button(t, "book-check", "Preflight checklist", Some("list-todo"), Kind::Quiet, cx.listener(|s, _, _, cx| s.first_check(0, cx))))))
    }
}

/// Why nothing can be written from a flight that was closed while the file name was asked for.
pub(crate) const CLOSED: &str = "The flight is not open any more";
/// Its file changed while the dialog stood open, and the flight is another one by now.
const READ_AGAIN: &str = "The log was read again after the report was asked for";

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said under the box while a part is typed.
    #[test]
    fn the_line_of_a_part_says_how_it_will_be_read() {
        assert_eq!(reading_of("Propellers 25 h"), ("Press Enter to add Propellers with a service interval of 25 h.".to_string(), true));
        assert_eq!(reading_of("Motor 2"), ("Press Enter to add Motor with a service interval of 2 h. If 2 belongs to the name, type Motor 2 0.".to_string(), true));
        assert_eq!(reading_of("Motor 2 0"), ("Press Enter to add Motor 2 with no service interval.".to_string(), true));
        assert_eq!(reading_of("Frame"), ("Press Enter to add Frame with no service interval.".to_string(), true));
        let (said, good) = reading_of("Propellers 25 flights");
        assert!(!good && said.starts_with("This interval cannot be read."), "{said}");
    }

    /// One press of "Replaced today" is one change: one Ctrl+Z, and the part is as old as before.
    #[gpui::test]
    fn one_undo_takes_back_a_replaced_part(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-book-replaced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let was = "name = \"Quad 2\"\n\n[[part]]\nname = \"Propellers\"\nsince = \"2026-11-02\"\nhours = 25\n";
        std::fs::write(dir.join("vehicle.toml"), was).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_book(dir.clone(), cx));
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| s.recent.first().cloned()), Some(dir.clone()), "the logbook is under Recent");
        assert!(s.update(cx, |s, cx| s.replaced_today(0, "Propellers".into(), cx)));
        let now = Book::read(&std::fs::read_to_string(dir.join("vehicle.toml")).unwrap()).unwrap();
        assert_eq!((now.parts[0].since.clone(), now.did[0].what.as_str()), (today(), "Propellers replaced"));
        s.update(cx, |s, cx| s.step_book(false, cx));
        assert_eq!(std::fs::read_to_string(dir.join("vehicle.toml")).unwrap(), was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The guide promises Markdown: a name that ends in .md gets it, and not a page under the name x.md.html.
    #[gpui::test]
    fn a_report_named_md_is_markdown(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-book-md-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(dir.join("a.ulg"), cx));
        cx.run_until_parked();
        for (typed, to, begins) in [("x.md", "x.md", "# "), ("y", "y.html", "<")] {
            s.update(cx, |s, cx| s.report(cx));
            cx.run_until_parked();
            let name = dir.join(typed);
            cx.simulate_new_path_selection(move |_| Some(name));
            cx.run_until_parked();
            let text = std::fs::read_to_string(dir.join(to)).unwrap_or_default();
            assert!(text.starts_with(begins), "{to}: {text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A log that cannot be read leaves the logbook in front, and its flights still arrive.
    #[gpui::test]
    fn the_flights_arrive_although_a_log_could_not_be_opened(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-book-reading-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bad.ulg"), b"not a log").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| {
            s.open_book(dir.clone(), cx);
            s.read(dir.join("bad.ulg"), cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.book.as_ref().is_some_and(|b| b.flown.is_some())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
