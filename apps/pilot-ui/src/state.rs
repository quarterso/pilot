//! What Pilot's window knows: the flight in front, one to hold it against, and the curves that are picked.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui::{Context, Entity, FocusHandle, KeyDownEvent, PathPromptOptions, Subscription, UniformListScrollHandle, Window, prelude::*};
use pilot::flight::Flight;
use pilot::launch::read_opened;
use pilot::log::{ReadError, read_bytes};
use pilot::sample::{self, SAMPLES, Sample};
use crate::fresh::Basis;
use crate::kept::Loss;
use quarter_kit::drafts::{Work, is_unfiled, said, unfiled, unfiled_waits, waiting};
use quarter_kit::chart::{Chart, Curve, INKS};
use quarter_kit::disk;
use quarter_kit::input::{Input, InputEvent};
use quarter_kit::work::Job;
use quarter_kit::{BarState, c};
use quarter_shell::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Looks,
    Events,
    Settings,
    Steps,
    Vibes,
    Gps,
    Track,
    Sensors,
}

#[derive(Clone, PartialEq)]
pub struct Picked {
    pub signal: String,
    pub name: String,
    pub unit: &'static str,
}

/// A row of the list of signals.
pub enum Row {
    Topic(String, usize),
    Signal { whole: String, field: String },
}

pub struct Open {
    pub title: String,
    pub path: Option<PathBuf>,
    /// The SHA-256 of the file as it was read. A report is only made of a file that still has it.
    pub sum: Option<String>,
    pub flight: Arc<Flight>,
}

pub struct Pilot {
    pub focus: FocusHandle,
    pub menu: gpui::Entity<quarter_kit::menu::MenuBar>,
    pub theme: Theme,
    pub home: bool,
    pub open: Option<Open>,
    /// A rocket is in front, not a flight.
    pub rocket: Option<crate::rocket::Desk>,
    /// Motors that were read from files of the person, for every rocket that is opened from here on.
    pub motor_files: Vec<pilot::rocket::motor::Motor>,
    /// An aircraft is in front.
    pub plane: Option<crate::plane::Craft>,
    /// A list before a flight is in front.
    pub check: Option<crate::check::Run>,
    /// The book of a vehicle is in front.
    pub book: Option<crate::book::Shelf>,
    /// The step response of the open flight, as the Steps tab shows it.
    pub steps: Option<crate::steps::Steps>,
    /// The vibration check of the open flight, as the Shake tab shows it.
    pub vibes: Option<crate::vibes::Vibes>,
    /// The GPS check of the open flight, as the GPS tab shows it.
    pub gps: Option<crate::gps::Gps>,
    /// The attitude tracking check of the open flight, as the Track tab shows it.
    pub track: Option<crate::track::Track>,
    /// The sensor check of the open flight, as the Sensors tab shows it.
    pub sensors: Option<crate::sensors::Sensors>,
    /// The checks of the five tabs that run now, each in the place of its tab: Steps, Vibes, Gps, Track, Sensors.
    pub checks: [Option<Job>; 5],
    /// A file that is made and written now.
    pub saving: Option<Job>,
    /// The logs of an earlier folder that are read now, to find a good flight.
    pub looking: Option<Job>,
    /// The flights of a day. They stay when one of them is opened from there.
    pub day: Option<crate::day::Flights>,
    /// A part is in front, to look at: its name and its page.
    pub part: Option<(String, Entity<quarter_kit::part::PartPage>, PathBuf)>,
    /// The settings of the flight against a file of them.
    pub held: Option<crate::fresh::Held>,
    /// The flight it is held against, with its clock moved so both take off together.
    pub other: Option<(Open, f64)>,
    /// The files that the answers on a flight rest on, and what was seen of them last.
    pub(crate) fresh: crate::fresh::Fresh,
    /// The one before it in its folder, to offer.
    pub before: Option<PathBuf>,
    pub view: Option<&'static str>,
    /// The span of time the spectrum is worked out over: between the two cursors when it was opened, else the flight.
    pub span: Option<(f64, f64)>,
    /// The rate loop of the view in front, of this flight and of the one it is compared with: a name and its numbers in words.
    pub response: Vec<(String, Vec<String>)>,
    /// The points of the XY plot in front, of this flight and of the one it is compared with, and the two names.
    pub xy: Vec<(String, Rc<Vec<(f64, f64)>>)>,
    pub xy_names: (String, String),
    /// The noise maps of the view in front, of this flight and of the one it is compared with.
    pub noise: Vec<(String, Result<Rc<pilot::spectrogram::Noise>, String>)>,
    pub picked: Vec<Picked>,
    pub chart: Entity<Chart>,
    pub side: Side,
    /// Where the white pill of each segmented switch is going and where it is this frame, in places from the left: the side
    /// panel of a flight, of an aircraft and of a rocket, the curves of an aircraft, the span of a folder's limits, and the list
    /// of a folder.
    pub glide: [quarter_kit::Glide; 6],
    pub at: [f32; 6],
    pub find: Entity<Input>,
    pub rows: Vec<Row>,
    pub unfolded: std::collections::HashSet<String>,
    pub scroll: UniformListScrollHandle,
    pub bar: Entity<BarState>,
    pub find_setting: Entity<Input>,
    /// A signal of your own, typed as NAME = FORMULA.
    pub formula: Entity<Input>,
    pub recent: Vec<PathBuf>,
    pub notice: Option<(String, bool)>,
    /// Reading a log takes long enough to say so.
    pub slow: bool,
    pub ticket: usize,
    /// Names that are typed once and stay for every report and record: the company, the person, the vehicle.
    pub company: Entity<Input>,
    pub who: Entity<Input>,
    pub craft: Entity<Input>,
    /// A note that is typed for the moment of the cursor, and the notes of the open flight, from the file beside its log.
    pub note: Entity<Input>,
    pub notes: Vec<pilot::notes::Note>,
    _seen: Vec<Subscription>,
    /// The question before a loss stands on the screen. Nothing else leaves a page until it is answered.
    asking: bool,
    /// The question on the screen is about the note, and Don't save was its answer: no other question lets a note go.
    note_asked: bool,
    note_let_go: bool,
    /// What happens when the question before leaving a page is answered so that it may go.
    pub after: Option<Box<dyn FnOnce(&mut Pilot, &mut Context<Pilot>)>>,
    handle: gpui::AnyWindowHandle,
    /// What is not saved, kept beside the settings until it is.
    pub drafts: quarter_kit::drafts::Keeper,
}

/// The name of the view of one signal against a different one.
pub(crate) const XY: &str = "XY";

/// Whether what a view draws is not curves over the time of the flight.
fn over_frequency(view: Option<&str>) -> bool {
    view.is_some_and(|v| v == "Spectrum" || v == XY || pilot::rateloop::is_view(v) || pilot::spectrogram::is_view(v))
}

/// Whether a menu has this command on this page: only where it does something. What needs a flight or a folder is only there
/// with one.
pub fn report_offered(id: &str, home: bool, open: bool, day: bool) -> bool {
    match id {
        "file.report" | "file.copy-result" => !home && (open || day),
        "file.excel" | "file.brief" => !home && day && !open,
        // These are about a flight that is open.
        "file.compare" | "file.settings" | "view.next" => !home && open,
        // A rocket and an aircraft have curves too.
        "view.fit" => !home,
        // A flight log is never changed.
        "edit.undo" | "edit.redo" => !home && !open,
        _ => true,
    }
}

/// Commands, their words and their keys.
pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("file.day", "Check folder of logs…", "ctrl-d"),
    ("file.open", "Open file…", "ctrl-o"),
    ("file.book", "Vehicle logbook…", "ctrl-b"),
    ("file.check", "Preflight checklist", "ctrl-l"),
    ("file.compare", "Compare with a flight or an OpenRocket file…", "ctrl-shift-o"),
    ("file.settings", "Export parameters…", ""),
    ("file.versions", "Versions of this project…", "ctrl-alt-s"),
    ("file.save", "Save", "ctrl-s"),
    ("file.report", "Save report…", "ctrl-e"),
    ("file.excel", "Export to Excel…", ""),
    ("file.brief", "Save one page…", "ctrl-shift-e"),
    ("file.copy-result", "Copy the result as text", "ctrl-shift-c"),
    ("edit.undo", "Undo", "ctrl-z"),
    ("edit.redo", "Redo", "ctrl-shift-z"),
    ("view.home", "Start page", ""),
    ("view.fit", "Show whole flight", "f"),
    ("view.next", "Next finding", "n"),
    ("app.settings", "Settings", "ctrl-,"),
    ("help.about", "About Pilot", ""),
];

fn names_file() -> Option<PathBuf> {
    Some(quarter_kit::settings::quarter_dir()?.join("Pilot").join("names.json"))
}

fn recent_file() -> Option<PathBuf> {
    Some(quarter_kit::settings::quarter_dir()?.join("Pilot").join("recent.json"))
}

/// Where the example that opens in one press is kept: beside the settings, not among a person's own files.
pub fn examples_place() -> PathBuf {
    quarter_kit::settings::quarter_dir().unwrap_or_else(std::env::temp_dir).join("Pilot").join("examples")
}

/// The folder that a save dialog starts in for work on something in `dir`. The place of the example is hidden on most
/// computers, so a report of it goes where the last file was used, or home: an empty path says that.
pub fn save_beside(dir: &Path) -> &Path {
    if dir.starts_with(examples_place()) { Path::new("") } else { dir }
}

impl Pilot {
    pub fn new(file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = quarter_kit::theme_for(window, cx);
        let menu = cx.new(|_| quarter_kit::menu::MenuBar::new(theme.clone(), vec![]));
        cx.subscribe_in(&menu, window, |s: &mut Self, _, e: &quarter_kit::menu::Pick, w, cx| s.command(&e.0, w, cx)).detach();
        let chart = cx.new(|cx| Chart::new(theme.clone(), cx));
        let find = cx.new(|cx| Input::new("Find a signal", theme.clone(), cx));
        let find_setting = cx.new(|cx| Input::new("Find a parameter", theme.clone(), cx));
        let formula = cx.new(|cx| Input::new("New signal: name = formula", theme.clone(), cx));
        let names = names_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).unwrap_or_default();
        let mut name = |key: &str, hint: &str| {
            let was = names.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            cx.new(|cx| {
                let mut i = Input::new(hint, theme.clone(), cx);
                i.set(&was, cx);
                i
            })
        };
        let (company, who, craft) = (name("company", "Company name on the report"), name("person", "Your name"), name("vehicle", "Vehicle"));
        let note = cx.new(|cx| Input::new("Note at the cursor", theme.clone(), cx));
        let seen = vec![
            cx.subscribe(&note, |s: &mut Self, _, e, cx| {
                // What is typed is kept for a crash, and that follows this window.
                if matches!(e, InputEvent::Changed) {
                    cx.notify();
                }
                if matches!(e, InputEvent::Enter { .. }) {
                    s.add_note(cx);
                }
            }),
            cx.observe(&chart, |_, _, cx| cx.notify()),
            cx.subscribe(&find, |s: &mut Self, _, e, cx| {
                if matches!(e, InputEvent::Changed) {
                    s.list(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&find_setting, |_, _, _, cx| cx.notify()),
            cx.subscribe(&formula, |s: &mut Self, _, e, cx| {
                if matches!(e, InputEvent::Enter { .. }) {
                    s.add_signal(cx);
                }
            }),
            cx.subscribe(&who, |s: &mut Self, _, e, cx| s.name_typed(e, cx)),
            cx.subscribe(&craft, |s: &mut Self, _, e, cx| s.name_typed(e, cx)),
            cx.observe_global_in::<quarter_kit::Prefs>(window, |s, w, cx| s.look(w, cx)),
            cx.observe_window_appearance(window, |s, w, cx| s.look(w, cx)),
            cx.observe_window_activation(window, |s, w, cx| {
                if w.is_window_active() {
                    quarter_kit::settings::reload(cx);
                    s.wake_plane(cx);
                    s.wake_book(cx);
                    s.wake_day(cx);
                    s.wake_rocket(cx);
                    s.weigh_plane(cx);
                    s.wake_checks(cx);
                    s.wake_check(cx);
                }
            }),
        ];
        let recent = recent_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Vec<PathBuf>>(&t).ok()).unwrap_or_default().into_iter().filter(|p| p.exists()).collect();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        quarter_kit::keep_focus(&focus, window, cx);
        let mut s = Pilot {
            focus, menu, theme, home: true, open: None, rocket: None, motor_files: vec![], plane: None, check: None, book: None, steps: None, vibes: None, gps: None, track: None, sensors: None, checks: Default::default(), saving: None, looking: None, day: None, part: None, held: None, other: None, fresh: Default::default(), before: None, view: None, span: None, response: vec![], noise: vec![], xy: vec![], xy_names: Default::default(), picked: vec![], chart, side: Side::Looks, glide: [quarter_kit::Glide::at(0.); 6], at: [0.; 6], find, rows: vec![], unfolded: Default::default(),
            scroll: UniformListScrollHandle::new(), bar: BarState::new(cx), find_setting, formula, recent, notice: None, slow: false, ticket: 0, company, who, craft, note, notes: vec![], _seen: seen, asking: false, note_asked: false, note_let_go: false, after: None, handle: window.window_handle(),
            // A test keeps nothing unless it says where.
            drafts: if cfg!(test) { Default::default() } else { quarter_kit::drafts::Keeper::new("Pilot") },
        };
        quarter_kit::drafts::follow(cx, |s| &mut s.drafts, Pilot::unsaved_work);
        // The other Quarter apps find this one by its card.
        cx.background_spawn(async {
            if let (Some(dir), Ok(me)) = (quarter_link::cards_dir(), std::env::current_exe()) {
                let _ = quarter_link::announce_answering(&dir, quarter_shell::theme::AppId::Pilot, env!("CARGO_PKG_VERSION"), &me, &["explain", "params"]);
            }
        })
        .detach();
        if let Some(r) = quarter_kit::settings::quarter_dir().and_then(|d| quarter_kit::crash::last(&d.join("Pilot"))) {
            s.notice = Some((format!("Pilot closed unexpectedly last time. Details are in {}. Nothing was sent.", r.display()), false));
        }
        match file {
            Some(f) => {
                s.read(f, cx);
                s.new_work_waits(cx);
            }
            None => s.restore_left(cx),
        }
        // The files behind the answers are looked at also while another window is in front: an editor or a ground station
        // beside this one is the normal case.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(quarter_kit::inputs::EVERY).await;
                let looked = this.update_in(cx, |s, w, cx| s.look_at_files(w.is_window_active(), cx));
                // The window is gone.
                if looked.is_err() {
                    break;
                }
            }
        })
        .detach();
        let weak = cx.entity().downgrade();
        let (ask, save, gone) = (weak.clone(), weak.clone(), weak.clone());
        quarter_kit::titlebar::before_close_ask_then(
            window,
            cx,
            move |cx| ask.update(cx, |s, cx| { let q = s.close_question(cx); if q.is_none() { s.keep_names(cx); } q }).ok().flatten(),
            move |_, cx| save.update(cx, |s, cx| { s.save_for_close(cx); s.close_question(cx).is_none() }).unwrap_or(false),
            move |_, cx| _ = gone.update(cx, |s, _| s.drafts.forget()),
        );
        s
    }

    /// Whether what is open may be left. Anything typed that is in no file yet asks once.
    /// What would be lost if the window closed now, for the question that is asked: None when nothing is.
    pub fn close_question(&self, cx: &gpui::App) -> Option<String> {
        let (typed, entry) = (self.check_unsaved(cx), self.book_typed(cx));
        let page: Option<String> = match () {
            _ if self.plane.as_ref().is_some_and(|d| d.loss(cx).is_some()) => self.plane.as_ref().and_then(|d| d.loss(cx)).map(|l| l.what().into()),
            _ if self.rocket.as_ref().is_some_and(|d| d.dirty) => Some("this rocket".into()),
            _ if self.rocket.as_ref().is_some_and(|d| d.other_day()) => Some("the launch conditions (they are not part of a rocket file)".into()),
            _ if self.day.as_ref().is_some_and(|k| k.loss(cx).is_some()) => self.day.as_ref().and_then(|k| k.loss(cx)).map(|l| format!("{} of this day", l.what())),
            _ if typed => Some("this checklist".into()),
            _ if entry => Some("the logbook entry".into()),
            _ => None,
        };
        if self.note_typed(cx).is_none() {
            return page;
        }
        // Don't save closes the window with all of it, so the note is named beside the rest.
        let note = Loss::Note.what();
        Some(page.map_or_else(|| note.into(), |p| format!("{p} and {note}")))
    }

    /// What stands in the box for a note, while a flight that can keep one is in front.
    pub(crate) fn note_typed(&self, cx: &gpui::App) -> Option<String> {
        self.open.as_ref().filter(|o| o.path.is_some())?;
        let text = self.note.read(cx).text().trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Asks before the flight in front goes with a note that is not kept.
    fn may_leave_note(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.note_typed(cx).map(|_| Loss::Note);
        self.asks(loss, |s| Some(&mut s.note_let_go), cx)
    }

    /// [`Self::may_go_then`] for a way out that leaves only the flight, and keeps the folder behind it.
    pub(crate) fn may_leave_note_then(&mut self, cx: &mut Context<Self>, retry: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) -> bool {
        self.after = Some(Box::new(retry));
        if self.may_leave_note(cx) {
            self.after = None;
            return true;
        }
        false
    }

    /// The note in its box with the moment that it is for, under the name of its log: opening that log brings it back.
    fn note_work(&self, cx: &gpui::App) -> Option<Work> {
        let text = self.note_typed(cx)?;
        let file = self.open.as_ref()?.path.clone()?;
        let chart = self.chart.read(cx);
        let at = chart.cursors.first().copied().filter(|_| chart.axis.as_ref() == "time");
        Some(Work { file, text: serde_json::json!({"note": text, "at": at}).to_string(), was: String::new() })
    }

    /// What was typed last time for the flight in front and not kept, with its moment.
    fn bring_back_note(&mut self, cx: &mut Context<Self>) {
        let Some(log) = self.open.as_ref().and_then(|o| o.path.clone()) else { return };
        let Some(found) = self.drafts.find(&log, "") else { return };
        let v: serde_json::Value = serde_json::from_str(&found.text).unwrap_or_default();
        let Some(text) = v["note"].as_str() else {
            let told = self.unread("the note", &log);
            return self.say_too(told, cx);
        };
        self.note.update(cx, |i, cx| i.set(text, cx));
        let (mut told, good) = said("the note", false);
        let over_time = self.chart.read(cx).axis.as_ref() == "time";
        if let Some(at) = v["at"].as_f64().filter(|_| over_time) {
            self.chart.update(cx, |h, cx| {
                h.cursors = vec![at];
                cx.notify();
            });
            told = format!("{told} It is for {}.", pilot::flight::clock(at));
        }
        if self.notice.is_some() { self.say_too(told, cx) } else { self.say(told, good, cx) }
    }

    /// All that is in no file yet.
    pub fn unsaved_work(&self, cx: &gpui::App) -> Vec<Work> {
        let mut all = self.page_work(cx);
        all.extend(self.note_work(cx));
        all
    }

    /// The same without the note.
    fn page_work(&self, cx: &gpui::App) -> Vec<Work> {
        let all = [
            self.plane.as_ref().and_then(|d| d.unsaved()),
            self.rocket.as_ref().and_then(|d| d.unsaved()),
            self.day.as_ref().and_then(|k| k.unsaved(cx)),
            self.day.as_ref().and_then(|k| k.step_unsaved(cx)),
            self.check.as_ref().and_then(|r| r.unsaved(cx)),
            self.book.as_ref().and_then(|b| b.unsaved(cx)),
        ];
        all.into_iter().flatten().collect()
    }

    /// At a start with no file: what was begun and never saved is opened again, and work in files is named.
    pub fn restore_left(&mut self, cx: &mut Context<Self>) {
        type Bring = fn(&mut Pilot, &mut Context<Pilot>) -> Result<bool, String>;
        let kinds: [(&str, &str, Bring); 3] = [("the new aircraft", "aircraft", Pilot::bring_back_new_plane), ("the new rocket", "rocket", Pilot::bring_back_new_rocket), ("the new checklist", "checklist", Pilot::bring_back_new_check)];
        let mut told = vec![];
        for (what, name, bring) in kinds {
            match bring(self, cx) {
                Ok(false) => {}
                Ok(true) => {
                    // One page is shown. The others stay on the disk: found and not shown, the next change here would drop them.
                    told.push(said(what, false).0);
                    if self.drafts.left().iter().any(|f| is_unfiled(f) && *f != unfiled(name)) {
                        told.push("Other new work from last time is kept too. When this one is saved, click Design aircraft, Design rocket or Preflight checklist to get it back.".into());
                    }
                    return self.say(told.join(" "), told.len() == 1, cx);
                }
                Err(e) => told.push(e),
            }
        }
        // Limits and a next step whose file was never written: there is no file to open, so the folder is named.
        let (typed, left): (Vec<PathBuf>, Vec<PathBuf>) = self.drafts.left().into_iter().partition(|f| !f.is_file() && f.parent().is_some_and(Path::is_dir) && f.file_name().is_some_and(|n| n == pilot::day::LIMITS || n == pilot::signoff::FILE));
        told.extend(waiting(&left));
        let mut folders: Vec<String> = typed.iter().filter_map(|f| Some(f.parent()?.display().to_string())).collect();
        folders.sort();
        folders.dedup();
        if !folders.is_empty() {
            told.push(format!("Not saved last time: limits or a next step in {}. To get them back, click Check folder of logs… and choose the folder.", folders.join(", ")));
        }
        if !told.is_empty() {
            self.say_too(told.join(" "), cx);
        }
    }

    /// At a start with a file: new work of last time is not on the screen, so it is said how to get it back.
    fn new_work_waits(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = unfiled_waits("Pilot", &self.drafts.left()) {
            self.say_too(t, cx);
        }
    }

    /// Says it after what is said already, and stays until it is closed.
    fn say_too(&mut self, t: String, cx: &mut Context<Self>) {
        let t = match &self.notice {
            Some((before, _)) => format!("{before} {t}"),
            None => t,
        };
        self.say(t, false, cx);
    }

    /// Says what became of the new work of last time, when a new page of its kind was asked for.
    pub(crate) fn say_back(&mut self, what: &str, old: Result<bool, String>, cx: &mut Context<Self>) {
        match old {
            Ok(true) => {
                let (told, good) = said(what, false);
                self.say(told, good, cx);
            }
            Ok(false) => {}
            Err(e) => self.say(e, false, cx),
        }
    }

    /// Work that was kept and cannot be read any more: its text goes to a file of its own. The sentence that says where.
    pub(crate) fn unread(&mut self, what: &str, file: &Path) -> String {
        match self.drafts.unread(file) {
            Some(to) => format!("What you had not saved in {what} cannot be read any more. Its text is in {}. Open that file in a text editor to look for your work.", to.display()),
            None => format!("What you had not saved in {what} cannot be read any more, and its text could not be written to a file of its own. Make room on the disk, then start Pilot again."),
        }
    }

    /// Save in the close question: everything that the question is about, whatever page is in front. Limits behind an
    /// open flight, and a logbook entry that was typed and not entered, are saved too.
    pub fn save_for_close(&mut self, cx: &mut Context<Self>) {
        if self.day.as_ref().is_some_and(|k| k.loss(cx).is_some()) {
            self.save_day(cx);
        }
        if self.book_typed(cx) {
            self.save_typed_book(cx);
        }
        if self.plane.as_ref().is_some_and(|d| d.loss(cx).is_some()) {
            self.save_plane(cx);
        }
        if self.rocket.as_ref().is_some_and(|d| d.dirty) {
            self.save_rocket(false, cx);
        }
        if self.check_unsaved(cx) {
            self.save_check(cx);
        }
        // Last, and only when the day is saved: what the note says about itself must not cover why the day was not.
        if self.note_typed(cx).is_some() && self.day.as_ref().is_none_or(|k| k.loss(cx).is_none()) {
            self.add_note(cx);
        }
        self.say_conditions_stay(cx);
    }

    /// Save was pressed and only the launch conditions are left: no file takes them, and that is said, so that Save is not a
    /// button that does nothing.
    fn say_conditions_stay(&mut self, cx: &mut Context<Self>) {
        if self.rocket.as_ref().is_some_and(|d| !d.dirty && d.other_day()) {
            self.say("The launch conditions are not part of a rocket file, so they cannot be saved. Choose Don't save to leave them.", false, cx);
        }
    }

    pub fn may_go(&mut self, cx: &mut Context<Self>) -> bool {
        let goes = self.may_leave(cx) && self.may_leave_plane(cx) && self.may_leave_check(cx) && self.may_leave_day(cx) && self.may_leave_book(cx) && self.may_leave_note(cx);
        if goes {
            self.keep_names(cx);
        }
        goes
    }

    /// Asks before something is lost, with the flag of the page that says Don't save was the answer. A way out that is tried
    /// again while the question stands waits: only the answer lets work go.
    pub fn asks(&mut self, loss: Option<Loss>, flag: impl Fn(&mut Self) -> Option<&mut bool>, cx: &mut Context<Self>) -> bool {
        let Some(let_go) = flag(self).map(|f| *f) else { return true };
        match crate::kept::way(loss, let_go, self.asking) {
            crate::kept::Way::Go => true,
            crate::kept::Way::Wait => false,
            crate::kept::Way::Ask => {
                self.asking = true;
                self.question(loss.map_or("this", Loss::what), cx);
                false
            }
        }
    }

    /// Like [`Self::may_go`], and when a question has to be asked first, `retry` is what happens after the answer that lets it go.
    pub fn may_go_then(&mut self, cx: &mut Context<Self>, retry: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) -> bool {
        self.after = Some(Box::new(retry));
        if self.may_go(cx) {
            self.after = None;
            return true;
        }
        false
    }

    /// Save, Don't save, Cancel, in the window. The window is in use right now, so the question comes up a moment later.
    fn question(&mut self, what: &'static str, cx: &mut Context<Self>) {
        self.note_asked = what == Loss::Note.what();
        let (me, handle) = (cx.entity().downgrade(), self.handle);
        cx.defer(move |cx| {
            let again = me.clone();
            let shown = handle.update(cx, move |_, w, _| {
                quarter_kit::ask::unsaved(w, what, move |i, w, cx| _ = me.update(cx, |s, cx| s.answered(i, w, cx)));
            });
            if shown.is_err() {
                // No question can be answered now, so none may keep the page from leaving for ever.
                _ = again.update(cx, |s, _| s.asking = false);
            }
        });
    }

    /// 0 saved it, 1 let it go, 2 stays.
    fn answered(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.asking = false;
        match i {
            // The question named the note and nothing else, so nothing else is written: limits and names have a question of
            // their own when the folder is left.
            0 if self.note_asked => {
                self.unasked();
                w.focus(&self.focus, cx);
                self.add_note(cx);
                if self.note_typed(cx).is_none() {
                    self.go_on(cx);
                } else {
                    self.after = None;
                }
            }
            0 => {
                self.unasked();
                self.command("file.save", w, cx);
                match self.close_question(cx) {
                    None => self.go_on(cx),
                    Some(_) => {
                        self.after = None;
                        self.say_conditions_stay(cx);
                    }
                }
            }
            1 => {
                // Don't save: this one try goes through, and then every page asks again.
                self.drafts.forget();
                self.let_go();
                self.go_on(cx);
                self.unasked();
            }
            _ => {
                self.unasked();
                self.after = None;
            }
        }
        cx.notify();
    }

    /// Don't save was the answer: what is on the pages may go, for the try that follows.
    fn let_go(&mut self) {
        if let Some(d) = &mut self.rocket { d.closing = true }
        if let Some(d) = &mut self.plane { d.closing = true }
        if let Some(d) = &mut self.check { d.closing = true }
        if let Some(d) = &mut self.book { d.closing = true }
        if let Some(d) = &mut self.day { d.asked = true }
        self.note_let_go = self.note_asked;
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.after.take() {
            f(self, cx);
        }
    }

    /// The question is gone from the window, so it has to be asked again.
    pub fn unasked(&mut self) {
        if let Some(d) = &mut self.rocket { d.closing = false }
        if let Some(d) = &mut self.plane { d.closing = false }
        if let Some(d) = &mut self.check { d.closing = false }
        if let Some(d) = &mut self.book { d.closing = false }
        if let Some(d) = &mut self.day { d.asked = false }
        self.note_let_go = false;
    }

    /// The names that were typed, for the next time. They stay on this computer.
    pub fn keep_names(&self, cx: &Context<Self>) {
        let of = |i: &Entity<Input>| i.read(cx).text().trim().to_string();
        let text = serde_json::json!({"company": of(&self.company), "person": of(&self.who), "vehicle": of(&self.craft)}).to_string();
        if let Some(f) = names_file().filter(|f| std::fs::read_to_string(f).map_or(text.contains(|c: char| c.is_alphanumeric()), |t| t != text)) {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = quarter_link::whole(&f, text);
        }
    }

    /// The way to the start page: from every page the same, and with the same question.
    pub fn go_home(&mut self, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.go_home(cx)) { return }
        self.page_changes();
        self.looking = None;
        (self.home, self.notice) = (true, None);
        (self.open, self.other, self.rocket, self.plane, self.check, self.book, self.day, self.part) = (None, None, None, None, None, None, None, None);
        cx.notify();
    }

    /// Another page takes the place of what is there, so a log that is still being read is not shown any more.
    pub fn page_changes(&mut self) {
        self.ticket += 1;
        self.slow = false;
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let t = quarter_kit::theme_for(window, cx);
        if t != self.theme {
            self.theme = t.clone();
            self.chart.update(cx, |c, _| c.theme = t.clone());
            if let Some(d) = &self.rocket {
                d.dress(&t, cx);
            }
            if let Some(d) = &self.plane {
                d.dress(&t, cx);
            }
            if let Some(d) = &self.check {
                d.dress(&t, cx);
            }
            if let Some(d) = &self.book {
                d.dress(&t, cx);
            }
            if let Some(d) = &self.day {
                d.dress(&t, cx);
            }
            if let Some((_, p, _)) = &self.part {
                p.update(cx, |p, cx| p.dress(t.clone(), cx));
            }
            for i in [&self.find, &self.find_setting, &self.formula, &self.company, &self.who, &self.craft, &self.note] {
                i.update(cx, |i, _| i.theme = t.clone());
            }
            cx.notify();
        }
    }

    pub fn say(&mut self, text: impl Into<String>, good: bool, cx: &mut Context<Self>) {
        self.unasked();
        let text: String = text.into();
        self.notice = Some((text.clone(), good));
        if good {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
                this.update(cx, |s, cx| {
                    if s.notice.as_ref().is_some_and(|n| n.1 && n.0 == text) {
                        s.notice = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    // ---------- flights

    pub fn ask_open(&mut self, compare: bool, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Open".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await
                && let Some(f) = p.into_iter().next()
            {
                this.update(cx, |s, cx| if compare { s.hold_against(f, cx) } else { s.read(f, cx) }).ok();
            }
        })
        .detach();
    }

    /// Reads a log away from the window's thread: a long one is a hundred megabytes. `done` gets it with the sum of the bytes
    /// that it was read from.
    pub fn work(&mut self, path: PathBuf, cx: &mut Context<Self>, done: impl FnOnce(&mut Self, PathBuf, (Flight, String), &mut Context<Self>) + 'static) {
        self.ticket += 1;
        let ticket = self.ticket;
        self.notice = None;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            this.update(cx, |s, cx| {
                if s.ticket == ticket {
                    s.slow = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        let file = path.clone();
        // Looked at before it is read: a change in between is then seen as one.
        let seen = Basis::of_log(&path);
        cx.spawn(async move |this, cx| {
            let out = cx.background_spawn(async move { read_summed(&file, &AtomicBool::new(false)) }).await;
            this.update(cx, |s, cx| {
                if s.ticket != ticket {
                    return;
                }
                s.ticket += 1;
                s.slow = false;
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match out {
                    // Names of columns and no rows would read as a flight with no warnings.
                    Ok((f, _)) if nothing_in(&f) => s.say(format!("{name} has no measurements that can be read, so there is nothing to show."), false, cx),
                    Ok(f) => {
                        s.fresh.next = Some((path.clone(), seen));
                        done(s, path, f, cx)
                    }
                    Err(e) => match other_kind(&path, e.kind) {
                        Some(why) => s.say(format!("{name} was not opened: {why}."), false, cx),
                        None => s.say(format!("Could not read {name}: {}.", in_words(&e.message)), false, cx),
                    },
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn read(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let again = path.clone();
        if !self.may_go_then(cx, move |s, cx| s.read(again, cx)) { return }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ork")) {
            return self.open_rocket(path, cx);
        }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("plane")) {
            return self.open_plane(path, cx);
        }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("check")) {
            return self.open_check(path, cx);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() && Self::is_day(&path) {
            return self.open_day(path, cx);
        }
        // The files of a folder of logs that a person writes in. The message about work that was not saved names them.
        if name == pilot::day::LIMITS || name == pilot::signoff::FILE {
            return self.open_day(path.parent().unwrap_or(Path::new(".")).into(), cx);
        }
        if name == "vehicle.toml" || path.is_dir() {
            return self.open_book(if path.is_dir() { path } else { path.parent().unwrap_or(Path::new(".")).into() }, cx);
        }
        if quarter_solid::reads(&name) {
            return self.open_part(path, name, cx);
        }
        // What may be lost was asked about just now. It is asked again only when it changed while the log was read, so that
        // Don't save is not asked a second time with nowhere to go.
        let was = (self.page_work(cx), self.note_typed(cx));
        self.work(path, cx, move |s, path, (f, sum), cx| {
            let again = path.clone();
            if (s.page_work(cx), s.note_typed(cx)) != was && !s.may_go_then(cx, move |s, cx| s.read(again, cx)) {
                return;
            }
            s.remember(&path);
            s.before = if quarter_kit::prefs(cx).on("compare.before") { the_one_before(&path) } else { None };
            let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            s.show(Open { title, path: Some(path), sum: Some(sum), flight: Arc::new(f) }, cx);
        });
    }

    /// A part or an assembly from any CAD program: turn it, cut it open, measure and weigh it.
    fn open_part(&mut self, path: PathBuf, name: String, cx: &mut Context<Self>) {
        self.page_changes();
        self.remember(&path);
        let theme = self.theme.clone();
        let (title, place) = (name.clone(), path.clone());
        let page = cx.new(|cx| {
            let mut p = quarter_kit::part::PartPage::new(theme, "pilot", cx);
            p.load(name, move || quarter_kit::disk::read_whole(&path, quarter_kit::disk::LARGEST_PART).map(|b| (b, None)), cx);
            p
        });
        (self.home, self.open, self.rocket, self.plane, self.check, self.book, self.notice) = (false, None, None, None, None, None, None);
        self.part = Some((title, page, place));
        self.day = None;
        cx.notify();
    }

    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(30);
        if let Some(file) = recent_file() {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = quarter_link::whole(&file, serde_json::json!(self.recent).to_string());
        }
    }

    /// The test day in one press: no folder is asked for. Where its files are is said.
    pub fn try_test_day(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        let again = place.clone();
        if !self.may_go_then(cx, move |s, cx| s.try_test_day(again, cx)) { return }
        match pilot::examples::test_day_again(&place) {
            Ok(f) => {
                self.open_day(f.clone(), cx);
                // What the page itself has to say, such as limits that were brought back, comes first.
                if self.day.is_some() && self.notice.is_none() {
                    self.say(format!("Example data, not real flights. The files are in {}.", f.display()), true, cx);
                }
            }
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }

    pub fn open_sample(&mut self, x: &'static Sample, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.open_sample(x, cx)) { return }
        self.before = None;
        // A log that is still being read does not come over the example.
        self.page_changes();
        match read_bytes(&sample::flight(6.5, 18., x.wrong), None) {
            Ok(l) => self.show(Open { title: x.title.into(), path: None, sum: None, flight: Arc::new(Flight::new(l)) }, cx),
            Err(e) => self.say(format!("Could not open the example: {}.", e.message), false, cx),
        }
    }

    /// Two made-up flights with known rate loops, the second tune in front and the first beside it.
    pub fn try_loops(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        let again = place.clone();
        if !self.may_go_then(cx, move |s, cx| s.try_loops(again, cx)) { return }
        match pilot::examples::loops(&place) {
            Ok((first, second)) => self.work(second, cx, move |s, path, (f, sum), cx| {
                s.before = None;
                let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                s.show(Open { title, path: Some(path), sum: Some(sum), flight: Arc::new(f) }, cx);
                s.show_view("Roll response", cx);
                s.hold_against(first, cx);
                s.say("Example data, not real flights.", true, cx);
            }),
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }

    /// A made-up raw log of Betaflight, opened as a file of one's own is.
    pub fn try_raw(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        let again = place.clone();
        if !self.may_go_then(cx, move |s, cx| s.try_raw(again, cx)) { return }
        match pilot::examples::raw_log(&place) {
            Ok(f) => self.read(f, cx),
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }

    pub fn show(&mut self, o: Open, cx: &mut Context<Self>) {
        // The note of the flight before was kept or let go: the same log, opened again, does not bring it back.
        if let Some(was) = self.open.as_ref().and_then(|o| o.path.clone()).filter(|p| self.drafts.holds(p)) {
            self.drafts.done(&was);
        }
        self.home = false;
        (self.rocket, self.plane, self.check, self.book, self.part, self.held) = (None, None, None, None, None, None);
        if !self.day.as_ref().is_some_and(|d| o.path.as_ref().is_some_and(|p| p.starts_with(&d.folder))) {
            self.day = None;
        }
        self.other = None;
        // What was read again for the flight before is not about this one.
        self.fresh = self.fresh.of_flight(o.path.as_deref());
        self.side = Side::Looks;
        // The span and the spectrum of the flight before are not those of this one.
        (self.view, self.span) = (None, None);
        self.steps = None;
        self.vibes = None;
        self.gps = None;
        self.track = None;
        self.sensors = None;
        // The checks of the flight before stop. A report of it that is being saved goes on.
        self.checks = Default::default();
        self.unfolded.clear();
        let first = o.flight.views.first().map(|v| v.name);
        // Nor are the cursors and the zoom: a note would be put at a moment that was picked in another flight.
        self.chart.update(cx, |h, cx| {
            h.cursors.clear();
            h.fit(cx);
        });
        // What stood in the box was about the flight before, and was kept or let go.
        self.note.update(cx, |i, cx| i.set("", cx));
        self.notes = vec![];
        if let Some(p) = &o.path {
            match pilot::notes::load(p) {
                Ok(n) => self.notes = n,
                Err(e) => self.say(format!("The notes of this flight are not shown: {e}."), false, cx),
            }
        }
        self.open = Some(o);
        self.list(cx);
        match first {
            Some(v) => self.show_view(v, cx),
            None => {
                self.picked = self.open.iter().flat_map(|o| o.flight.log.signals.keys()).take(1).map(|n| Picked { signal: n.clone(), name: n.clone(), unit: "" }).collect();
                self.draw(true, cx);
            }
        }
        self.bring_back_note(cx);
    }

    /// Keeps what is typed as a note at the time of the cursor, in a text file beside the log. The log is not changed.
    pub fn add_note(&mut self, cx: &mut Context<Self>) {
        let text = self.note.read(cx).text().trim().to_string();
        let Some(o) = self.open.as_ref().filter(|_| !text.is_empty()) else { return };
        let Some(path) = o.path.clone() else { return self.say("This example is not a file, so a note cannot be kept beside it. Click \"Try an example\" on the start page and open one of its flights to add notes.", false, cx) };
        let chart = self.chart.read(cx);
        let Some(at) = chart.cursors.first().copied().filter(|_| chart.axis.as_ref() == "time") else { return self.say("Click a moment on the curves first. The note goes there.", false, cx) };
        match pilot::notes::add(&path, at, &text) {
            Ok(n) => {
                self.notes = n;
                self.note.update(cx, |i, cx| i.set("", cx));
                self.drafts.done(&path);
                self.say(format!("Note kept at {}.", pilot::flight::clock(at)), true, cx);
            }
            Err(e) => self.say(format!("The note was not kept: {e}."), false, cx),
        }
    }

    /// Lays another flight over this one, both from the moment they take off. Where one of them has no takeoff, each
    /// keeps its own clock.
    pub fn hold_against(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.work(path, cx, |s, path, (f, sum), cx| {
            let Some(o) = &s.open else { return };
            let shift = crate::fresh::apart(&o.flight, &f);
            s.fresh.reading_other = None;
            s.fresh.other = s.fresh.begun(&path);
            s.other = Some((Open { title: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: Some(path), sum: Some(sum), flight: Arc::new(f) }, shift));
            s.draw(false, cx);
        });
    }

    pub fn forget_other(&mut self, cx: &mut Context<Self>) {
        self.other = None;
        (self.fresh.other, self.fresh.reading_other) = (Basis::default(), None);
        self.draw(false, cx);
        cx.notify();
    }

    // ---------- curves

    pub fn show_view(&mut self, name: &'static str, cx: &mut Context<Self>) {
        let Some(v) = self.open.as_ref().and_then(|o| o.flight.views.iter().find(|v| v.name == name)) else { return };
        self.picked = v.curves.iter().map(|(s, n, u)| Picked { signal: s.clone(), name: n.clone(), unit: u }).collect();
        let was_spectrum = over_frequency(self.view);
        self.view = Some(name);
        if over_frequency(self.view) {
            // Two cursors on the time curves choose the span. Going between views over frequency keeps the one it has.
            if !was_spectrum {
                let ch = self.chart.read(cx);
                self.span = (ch.axis.as_ref() == "time" && ch.cursors.len() >= 2).then(|| (ch.cursors[0].min(ch.cursors[1]), ch.cursors[0].max(ch.cursors[1])));
            }
            self.draw(true, cx);
            return cx.notify();
        }
        self.draw(was_spectrum, cx);
        cx.notify();
    }

    /// Makes the signal that is typed, shows it, and lists it with the others. A signal of the log is never written over.
    pub fn add_signal(&mut self, cx: &mut Context<Self>) {
        let line = self.formula.read(cx).text().trim().to_string();
        if line.is_empty() {
            return;
        }
        let Some(o) = &self.open else { return };
        let made = pilot::formulas::signal(&o.flight.log, &line).and_then(|(name, s)| {
            if o.flight.log.signals.contains_key(&name) { Err(format!("there is a signal named {name} already: use a different name")) } else { Ok((name, s)) }
        });
        let (name, series) = match made {
            Ok(x) => x,
            Err(why) => return self.say(format!("Not made: {why}."), false, cx),
        };
        // The flight it is compared with gets the same signal where it has what the formula names.
        if let Some((x, _)) = &mut self.other
            && let Ok((n, s)) = pilot::formulas::signal(&x.flight.log, &line)
            && !x.flight.log.signals.contains_key(&n)
        {
            Arc::make_mut(&mut x.flight).log.signals.insert(n, s);
        }
        if let Some(o) = &mut self.open {
            Arc::make_mut(&mut o.flight).log.signals.insert(name.clone(), series);
        }
        let was_spectrum = over_frequency(self.view);
        self.view = None;
        self.picked = vec![Picked { signal: name.clone(), name, unit: "" }];
        self.formula.update(cx, |i, cx| i.set("", cx));
        self.list(cx);
        self.draw(was_spectrum, cx);
        cx.notify();
    }

    pub fn toggle(&mut self, signal: &str, cx: &mut Context<Self>) {
        // Cursors and zoom of the spectrum are in Hz, and are no moments of the flight.
        let was_spectrum = over_frequency(self.view);
        if self.picked.iter().any(|p| p.signal == signal) {
            self.picked.retain(|p| p.signal != signal);
        } else {
            // Curves of a ready view make room: a person who picks one wants to see that one.
            if self.view.take().is_some() {
                self.picked.clear();
            }
            self.picked.push(Picked { signal: signal.into(), name: signal.into(), unit: "" });
        }
        self.view = None;
        self.draw(was_spectrum, cx);
        cx.notify();
    }

    pub(crate) fn draw(&mut self, fit: bool, cx: &mut Context<Self>) {
        if self.view == Some("Spectrum") {
            return self.draw_spectrum(cx);
        }
        if self.view == Some(XY) {
            return self.draw_xy(cx);
        }
        if self.view.is_some_and(pilot::spectrogram::is_view) {
            return self.draw_noise(cx);
        }
        if self.view.is_some_and(pilot::rateloop::is_step) {
            return self.draw_step(cx);
        }
        if self.view.is_some_and(pilot::rateloop::is_view) {
            return self.draw_response(cx);
        }
        let Some(o) = &self.open else { return };
        let mut curves = vec![];
        let mut unbroken = vec![];
        for (i, p) in self.picked.iter().enumerate() {
            let before = curves.len();
            let ink = c(INKS[i % INKS.len()]);
            if let Some(s) = o.flight.log.signals.get(&p.signal) {
                curves.push(Curve { name: p.name.clone().into(), unit: p.unit, ink, x: Rc::new(s.t.clone()), y: Rc::new(s.v.clone()), run: 0, dashed: false });
            }
            if let Some((x, shift)) = self.against()
                && let Some(s) = x.flight.log.signals.get(&p.signal)
            {
                curves.push(Curve { name: format!("{}, {}", p.name, x.title).into(), unit: p.unit, ink: ink.opacity(0.6), x: Rc::new(s.t.iter().map(|t| t + shift).collect()), y: Rc::new(s.v.clone()), run: 0, dashed: true });
            }
            if pilot::gps::on_change(&p.signal) {
                unbroken.extend(curves[before..].iter().map(|c: &Curve| c.x.clone()));
            }
        }
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            (h.axis, h.axis_unit) = ("time".into(), "s");
            h.log = false;
            h.empty = "No curve is picked".into();
            // A signal is not drawn across a time with no data.
            h.hole = Some(pilot::gps::longest_step);
            h.unbroken = unbroken;
            if fit {
                h.cursors.clear();
                h.fit(cx);
            }
            cx.notify();
        });
    }

    /// The vibration spectrum of the picked gyro and accelerometer axes, over the span; the other flight's dashed.
    fn draw_spectrum(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        let air = (o.flight.air.first().map(|a| a.from), o.flight.air.last().map(|a| a.to));
        let (from, to) = self.span.or(match air { (Some(a), Some(b)) => Some((a, b)), _ => None }).unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
        let mut curves = vec![];
        let mut why = vec![];
        let mut add = |log: &pilot::log::FlightLog, p: &Picked, ink: gpui::Hsla, other: Option<&str>, shift: f64| {
            let Some(s) = log.signals.get(&p.signal) else { return };
            match pilot::spectrum::spectrum(s, from - shift, to - shift) {
                Ok(sp) => curves.push(Curve { name: other.map_or_else(|| p.name.clone(), |o| format!("{}, {o}", p.name)).into(), unit: p.unit, ink: if other.is_some() { ink.opacity(0.6) } else { ink }, x: Rc::new(sp.freq), y: Rc::new(sp.amp), run: 0, dashed: other.is_some() }),
                Err(e) => why.push(format!("{}: {e}", p.name)),
            }
        };
        for (i, p) in self.picked.iter().enumerate() {
            let ink = c(INKS[i % INKS.len()]);
            add(&o.flight.log, p, ink, None, 0.);
            if let Some((x, shift)) = self.against() {
                add(&x.flight.log, p, ink, Some(&x.title), *shift);
            }
        }
        let empty = if why.is_empty() { String::new() } else { why.join(". ") };
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            (h.axis, h.axis_unit) = ("frequency".into(), "Hz");
            h.log = false;
            h.hole = None;
            h.unbroken.clear();
            h.empty = empty.into();
            h.cursors.clear();
            h.fit(cx);
            cx.notify();
        });
    }

    /// Gain, phase and coherence of the rate loop of the view, over the span or else the time in the air; the other
    /// flight's dashed. Gain and phase are drawn only where coherence is good.
    fn draw_response(&mut self, cx: &mut Context<Self>) {
        let (Some(o), Some(view)) = (&self.open, self.view) else { return };
        let mut flights = vec![(o.title.clone(), &o.flight, 0.)];
        if let Some((x, shift)) = self.against() {
            flights.push((x.title.clone(), &x.flight, *shift));
        }
        let (mut gain, mut phase, mut coherence, mut found) = (vec![], vec![], vec![], vec![]);
        for (i, (title, flight, shift)) in flights.into_iter().enumerate() {
            let air = flight.air.first().zip(flight.air.last()).map(|(a, b)| (a.from, b.to));
            let (from, to) = self.span.map(|(a, b)| (a - shift, b - shift)).or(air).unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
            let out = pilot::rateloop::pairs(&flight.log).into_iter().find(|p| p.view == view).ok_or_else(|| "this log does not have the setpoint and the rate of this loop".to_string()).and_then(|p| {
                if let Some(why) = pilot::field::doubt_in(&flight.log, &[p.setpoint, p.rate], from, to) {
                    return Err(why);
                }
                pilot::rateloop::estimate(&flight.log.signals[p.setpoint], &flight.log.signals[p.rate], from, to)
            });
            let out = out.map(|r| {
                let ink = c(INKS[i % INKS.len()]);
                let curve = |name: &str, unit: &'static str, (x, y): (Vec<f64>, Vec<f64>)| Curve { name: format!("{name}, {title}").into(), unit, ink, x: Rc::new(x), y: Rc::new(y), run: 0, dashed: i > 0 };
                gain.push(curve("gain", "dB", r.bins.iter().filter(|b| b.good()).map(|b| (b.f, b.gain_db())).unzip()));
                phase.push(curve("phase", "°", r.phase()));
                coherence.push(curve("coherence", "", r.bins.iter().map(|b| (b.f, b.coherence)).unzip()));
                pilot::rateloop::margins(&r).lines().to_vec()
            });
            found.push((title, out.unwrap_or_else(|why| vec![format!("Not checked: {why}")])));
        }
        self.response = found;
        let curves: Vec<Curve> = gain.into_iter().chain(phase).chain(coherence).collect();
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            (h.axis, h.axis_unit) = ("frequency".into(), "Hz");
            h.log = true;
            // A line is not drawn across frequencies that are left out for their coherence.
            h.hole = Some(|step| step * 1.5);
            h.unbroken.clear();
            h.empty = "Not checked, see above".into();
            h.cursors.clear();
            h.fit(cx);
            cx.notify();
        });
    }

    /// Plots the first picked signal to the right and the second upwards, between cursors A and B when both are set.
    pub(crate) fn plot_xy(&mut self, cx: &mut Context<Self>) {
        self.span = match self.chart.read(cx).cursors.as_slice() {
            &[a, b] => Some((a.min(b), a.max(b))),
            _ => None,
        };
        self.view = Some(XY);
        self.draw(true, cx);
    }

    fn draw_xy(&mut self, cx: &mut Context<Self>) {
        let (Some(o), [x, y]) = (&self.open, self.picked.as_slice()) else { return };
        let mut flights = vec![(o.title.clone(), &o.flight, 0.)];
        if let Some((other, shift)) = self.against() {
            flights.push((other.title.clone(), &other.flight, *shift));
        }
        let found = flights.into_iter().map(|(title, flight, shift)| {
            let (from, to) = self.span.map_or((f64::NEG_INFINITY, f64::INFINITY), |(a, b)| (a - shift, b - shift));
            let points = match (flight.log.signals.get(&x.signal), flight.log.signals.get(&y.signal)) {
                (Some(x), Some(y)) => pilot::curves::against(x, y, from, to),
                _ => vec![],
            };
            (title, Rc::new(points))
        }).collect();
        self.xy_names = (x.name.clone(), y.name.clone());
        self.xy = found;
        cx.notify();
    }

    /// The noise maps of the gyro of the view, over the same span. They stand in place of the curves.
    fn draw_noise(&mut self, cx: &mut Context<Self>) {
        let (Some(o), Some(view)) = (&self.open, self.view) else { return };
        let mut flights = vec![(o.title.clone(), &o.flight, 0.)];
        if let Some((x, shift)) = self.against() {
            flights.push((x.title.clone(), &x.flight, *shift));
        }
        let found = flights.into_iter().map(|(title, flight, shift)| {
            let air = flight.air.first().zip(flight.air.last()).map(|(a, b)| (a.from, b.to));
            let (from, to) = self.span.map(|(a, b)| (a - shift, b - shift)).or(air).unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
            let signal = pilot::spectrogram::axes(&flight.log).into_iter().find(|a| a.0 == view);
            let out = signal.ok_or_else(|| "this log does not have this gyro".to_string()).and_then(|(_, s)| pilot::spectrogram::noise(&flight.log, &s, from, to));
            (title, out.map(Rc::new))
        }).collect();
        self.noise = found;
        cx.notify();
    }

    /// The step response of the rate loop of the view, over the same span, with the other flight's dashed.
    fn draw_step(&mut self, cx: &mut Context<Self>) {
        let (Some(o), Some(view)) = (&self.open, self.view) else { return };
        let mut flights = vec![(o.title.clone(), &o.flight, 0.)];
        if let Some((x, shift)) = self.against() {
            flights.push((x.title.clone(), &x.flight, *shift));
        }
        let (mut curves, mut found) = (vec![], vec![]);
        for (i, (title, flight, shift)) in flights.into_iter().enumerate() {
            let air = flight.air.first().zip(flight.air.last()).map(|(a, b)| (a.from, b.to));
            let (from, to) = self.span.map(|(a, b)| (a - shift, b - shift)).or(air).unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
            let pair = pilot::rateloop::pairs(&flight.log).into_iter().find(|p| p.step == view);
            let out = pair.ok_or_else(|| "this log does not have the setpoint and the rate of this loop".to_string()).and_then(|p| {
                if let Some(why) = pilot::field::doubt_in(&flight.log, &[p.setpoint, p.rate], from, to) {
                    return Err(why);
                }
                pilot::rateloop::step(&flight.log.signals[p.setpoint], &flight.log.signals[p.rate], from, to)
            });
            let mut lines = match out {
                Ok(s) => {
                    let lines = s.lines();
                    curves.push(Curve { name: format!("response, {title}").into(), unit: "", ink: c(INKS[i % INKS.len()]), x: Rc::new(s.t), y: Rc::new(s.y), run: 0, dashed: i > 0 });
                    lines
                }
                Err(why) => vec![format!("Not checked: {why}")],
            };
            // A Betaflight table has the gyro before and after its filters.
            let axis = if view.starts_with("Roll") { 0 } else if view.starts_with("Pitch") { 1 } else { 2 };
            if let (Some(raw), Some(filtered)) = (flight.log.signals.get(&format!("gyroUnfilt[{axis}]")), flight.log.signals.get(&format!("gyroADC[{axis}]"))) {
                lines.push(match pilot::rateloop::filter_delay(raw, filtered, from, to) {
                    Ok(d) => format!("Gyro filter delay: {:.1} ms", d * 1e3),
                    Err(why) => format!("Gyro filter delay: Not checked: {why}"),
                });
            }
            found.push((title, lines));
        }
        self.response = found;
        if let Some(end) = curves.iter().filter_map(|c: &Curve| c.x.last().copied()).reduce(f64::max) {
            curves.push(Curve { name: "setpoint".into(), unit: "", ink: c(self.theme.ink_3), x: Rc::new(vec![0., end]), y: Rc::new(vec![1., 1.]), run: 0, dashed: false });
        }
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            (h.axis, h.axis_unit) = ("after".into(), "s");
            h.log = false;
            h.hole = None;
            h.unbroken.clear();
            h.empty = "Not checked, see above".into();
            h.cursors.clear();
            h.fit(cx);
            cx.notify();
        });
    }

    /// The spectrum of whatever curves are picked, between cursors A and B when both are set, else over the time in the air.
    pub(crate) fn spectrum_of_picked(&mut self, cx: &mut Context<Self>) {
        self.span = match self.chart.read(cx).cursors.as_slice() {
            &[a, b] => Some((a.min(b), a.max(b))),
            _ => None,
        };
        self.view = Some("Spectrum");
        self.draw(true, cx);
        cx.notify();
    }

    /// Writes the picked curves as a CSV table: between cursors A and B when both are set, else what is in sight.
    pub(crate) fn save_curves(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        let chart = self.chart.read(cx);
        let (from, to) = match chart.cursors.as_slice() {
            &[a, b] => (a.min(b), a.max(b)),
            _ => chart.range(),
        };
        let title = o.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| o.title.clone(), |n| n.to_string_lossy().into_owned());
        let flight = o.flight.clone();
        let names: Vec<String> = self.picked.iter().map(|p| p.signal.clone()).collect();
        self.write_to(format!("{title}.curves.csv"), cx, move |_, _| {
            Ok(Box::new(move |_: &quarter_kit::work::Signal| {
                let signals: Vec<(&str, &pilot::log::Series)> = names.iter().filter_map(|n| Some((n.as_str(), flight.log.signals.get(n)?))).collect();
                Ok(pilot::curves::table(&signals, from, to))
            }))
        });
    }

    /// Goes to a moment, and to the curves that show what is meant.
    pub fn go_to(&mut self, t: Option<f64>, signals: &[String], cx: &mut Context<Self>) {
        // A moment is not a place on the axis of the spectrum, so a moment is shown on curves over time.
        let over_time = |name: &str| !pilot::rateloop::is_view(name) && !pilot::spectrogram::is_view(name) && (t.is_none() || name != "Spectrum");
        let view = self.open.as_ref().and_then(|o| o.flight.views.iter().find(|v| over_time(v.name) && signals.iter().any(|s| v.curves.iter().any(|(n, ..)| n == s))).map(|v| v.name));
        let was_spectrum = over_frequency(self.view);
        match view {
            Some(v) => self.show_view(v, cx),
            None if !signals.is_empty() => {
                self.view = None;
                self.picked = signals.iter().map(|s| Picked { signal: s.clone(), name: s.clone(), unit: "" }).collect();
                self.draw(was_spectrum, cx);
            }
            None if was_spectrum && t.is_some() => {
                if let Some(v) = self.open.as_ref().and_then(|o| o.flight.views.iter().find(|v| !over_frequency(Some(v.name))).map(|v| v.name)) {
                    self.show_view(v, cx);
                }
            }
            None => {}
        }
        if let Some(t) = t {
            self.chart.update(cx, |h, cx| h.look_at(t, 24., cx));
        }
        cx.notify();
    }

    /// The rows of the list: topics with their signals, or all that fit what is typed.
    pub fn list(&mut self, cx: &Context<Self>) {
        let Some(o) = &self.open else { return };
        let words: Vec<String> = self.find.read(cx).text().to_lowercase().split_whitespace().map(String::from).collect();
        let mut rows = vec![];
        for (topic, fields) in pilot::flight::topics(&o.flight.log) {
            let whole = |f: &str| if topic.is_empty() { f.to_string() } else { format!("{topic}.{f}") };
            let fit: Vec<&str> = fields.into_iter().filter(|f| words.iter().all(|w| whole(f).to_lowercase().contains(w))).collect();
            if fit.is_empty() {
                continue;
            }
            let name = if topic.is_empty() { "Signals" } else { topic };
            rows.push(Row::Topic(name.into(), fit.len()));
            if !words.is_empty() || self.unfolded.contains(name) || topic.is_empty() {
                rows.extend(fit.into_iter().map(|f| Row::Signal { whole: whole(f), field: f.into() }));
            }
        }
        self.rows = rows;
    }

    // ---------- commands

    pub fn key_of(&self, id: &str, cx: &gpui::App) -> String {
        let own = quarter_kit::prefs(cx).own_keys().into_iter().find(|k| k.0 == id).map(|k| k.1);
        own.unwrap_or_else(|| COMMANDS.iter().find(|c| c.0 == id).map(|c| c.2.to_string()).unwrap_or_default())
    }

    pub fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if quarter_kit::tab_moves(e, window, cx) {
            return;
        }
        if quarter_kit::ask::escape(e, window, cx) {
            return cx.notify();
        }
        let k = &e.keystroke;
        let (typing, held) = (!self.focus.is_focused(window), k.modifiers.control || k.modifiers.platform);
        if k.key == "escape" {
            window.focus(&self.focus, cx);
            self.notice = None;
            self.unasked();
            return cx.notify();
        }
        if typing && !held {
            return;
        }
        if self.flight_key(None, e, window, cx) {
            return cx.stop_propagation();
        }
        let mut name = String::new();
        for (on, n) in [(held, "ctrl-"), (k.modifiers.alt, "alt-"), (k.modifiers.shift, "shift-")] {
            if on {
                name += n;
            }
        }
        name += &k.key;
        // Both keys for it are in use, so both work, unless a person gave this one to another command.
        if name == "ctrl-y" && !COMMANDS.iter().any(|c| self.key_of(c.0, cx) == name) {
            name = self.key_of("edit.redo", cx);
        }
        if let Some((id, ..)) = COMMANDS.iter().find(|c| self.key_of(c.0, cx) == name) {
            self.command(id, window, cx);
            cx.stop_propagation();
        }
    }

    pub fn command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        match id {
            // The question about unsaved work comes when a file was chosen: asked before, Don't save led nowhere.
            "file.open" => self.ask_open(false, cx),
            "app.settings" => self.settings("look", cx),
            "help.about" => self.settings("about", cx),
            "file.book" => self.ask_book(cx),
            "file.day" => self.ask_day(cx),
            "file.check" => self.first_check(0, cx),
            "file.versions" => {
                // Of what is in front, and never of something that was open some other day.
                let file = if self.home { None } else {
                    self.plane.as_ref().and_then(|d| d.path.clone())
                        .or_else(|| self.rocket.as_ref().and_then(|d| d.path.clone()))
                        .or_else(|| self.check.as_ref().and_then(|r| r.path.clone()))
                        .or_else(|| self.book.as_ref().map(|b| b.dir.clone()))
                        .or_else(|| self.part.as_ref().map(|p| p.2.clone()))
                        .or_else(|| self.open.as_ref().and_then(|o| o.path.clone()))
                        .or_else(|| self.day.as_ref().map(|d| d.folder.clone()))
                };
                // Also limits, a checklist and a logbook entry: going back to a version must not leave them behind.
                let unsaved = self.close_question(cx).is_some();
                if let Err(e) = quarter_kit::versions::show(file.as_deref(), unsaved, "quarter.pilot", cx) {
                    self.say(e, false, cx);
                }
            }
            "view.home" => self.go_home(cx),
            "file.report" | "file.excel" | "file.brief" | "file.copy-result" | "file.save" if self.home => self.say("There is nothing to save yet. Open a file or check a folder of logs first.", false, cx),
            "file.compare" | "file.settings" if self.open.is_none() => self.say("Open a flight log first. This command works on the flight that is open.", false, cx),
            _ if self.home => {}
            "file.report" if self.open.is_some() => self.report(cx),
            "file.report" if self.day.is_some() => self.write_day(quarter_kit::report::As::Page, cx),
            "file.excel" if self.day.is_some() && self.open.is_none() => self.write_day(quarter_kit::report::As::Excel, cx),
            "file.brief" if self.day.is_some() && self.open.is_none() => self.write_brief(cx),
            "file.brief" => self.say(if self.day.is_some() { "The one page is about the whole folder. Go back to the list of flights first." } else { "The one page is for a folder of logs. Click \"Check folder of logs…\" first." }, false, cx),
            "file.copy-result" if self.open.is_some() => self.copy_flight(cx),
            "file.copy-result" if self.day.is_some() => self.write_day(quarter_kit::report::As::Text, cx),
            "file.copy-result" => self.say("There is no result here to copy. Open a flight log or check a folder of logs.", false, cx),
            "file.report" if self.check.is_some() => self.say("A checklist has a record instead of a report. Click \"Save record\".", false, cx),
            "file.report" | "file.excel" => self.say(if self.open.is_some() { "One flight has no Excel export. Check a folder of logs to export its results." } else { "This page has no report. Reports are for flight logs and for a folder of logs." }, false, cx),
            "file.save" if self.day.is_some() && self.open.is_none() => self.save_day(cx),
            // A note in its box, and the day behind the flight first, so that what the note says about itself covers nothing.
            "file.save" if self.note_typed(cx).is_some() => {
                if self.day.as_ref().is_some_and(|k| k.loss(cx).is_some()) {
                    self.save_day(cx);
                }
                if self.day.as_ref().is_none_or(|k| k.loss(cx).is_none()) {
                    self.add_note(cx);
                }
            }
            // A flight opened from a folder: its limits, its next step and its names are what can be saved.
            "file.save" if self.day.as_ref().is_some_and(|k| k.loss(cx).is_some()) => self.save_day(cx),
            "file.save" if self.open.is_some() => self.say("Pilot does not change flight logs, so there is nothing to save. Use \"Save report…\" for a report.", false, cx),
            "file.save" if self.book_typed(cx) => self.save_typed_book(cx),
            "file.save" if self.book.is_some() => self.say("The logbook is saved after each entry. Press Enter in a box to add one.", false, cx),
            "file.settings" if self.open.is_some() => self.write_settings(None, cx),
            "file.save" if self.check.is_some() => self.save_check(cx),
            "file.save" if self.plane.is_some() => self.save_plane(cx),
            "file.save" if self.rocket.is_some() => self.save_rocket(false, cx),
            "file.save" if self.part.is_some() => self.say("Pilot shows a part and does not change it, so there is nothing to save.", false, cx),
            "edit.undo" | "edit.redo" => {
                let forth = id == "edit.redo";
                if self.open.is_some() {
                } else if self.plane.is_some() {
                    self.step_plane(forth, cx)
                } else if self.rocket.is_some() {
                    self.step_rocket(forth, cx)
                } else if self.check.is_some() {
                    self.step_check(forth, cx)
                } else if self.book.is_some() {
                    self.step_book(forth, cx)
                } else if self.day.is_some() {
                    self.say(format!("Click in the limits first. Then {} undoes a change and {} redoes it.", quarter_kit::key_text("ctrl-z"), quarter_kit::key_text("ctrl-y")), true, cx)
                }
            }
            "file.compare" => self.ask_open(true, cx),
            "view.fit" => self.chart.update(cx, |h, cx| h.fit(cx)),
            "view.next" => {
                let now = self.chart.read(cx).cursors.first().copied().unwrap_or(-1.);
                let next = self.open.as_ref().and_then(|o| {
                    let mut v: Vec<_> = o.flight.looks.iter().filter_map(|l| Some((l.at?, l.signals.clone()))).collect();
                    v.sort_by(|a, b| a.0.total_cmp(&b.0));
                    v.iter().find(|(t, _)| *t > now + 0.01).or(v.first()).cloned()
                });
                match next {
                    Some((t, s)) => self.go_to(Some(t), &s, cx),
                    None if self.open.is_some() => self.say("No finding of this flight has a time to go to.", true, cx),
                    None => {}
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn settings(&mut self, page: &str, cx: &mut Context<Self>) {
        use quarter_kit::settings::{About, Command, Extra};
        let me = cx.entity();
        let about = About {
            name: "Pilot",
            app_id: "quarter.pilot",
            extras: vec![Extra {
                page: "about",
                title: "Pilot",
                about: "version about licence",
                draw: Rc::new(|t, _, _| {
                    let pair = |a: &str, b: String| gpui::div().flex().gap_4().px_4().py_2().child(gpui::div().w(gpui::px(150.)).text_color(c(t.ink_2)).child(a.to_string())).child(b);
                    gpui::div()
                        .child(pair("Made by", "Quarter".into()))
                        .children(quarter_kit::settings::company(t))
                        .child(pair("Version", format!("{}, in development", env!("CARGO_PKG_VERSION"))))
                        .child(pair("Files", "PX4 logs (.ulg), ArduPilot logs (.bin), Betaflight logs (.bbl, .bfl), MAVLink telemetry (.tlog), ROS bags (.mcap, .bag, .db3), altimeter tables (AltOS, Blue Raven, Eggtimer, StratoLogger .pf2), other tables (.csv), OpenRocket rockets (.ork), aircraft (.plane), checklists (.check), STEP, STL, 3MF and OBJ, airfoils (.dat)".into()))
                        .child(pair("Airfoils", "NeuralFoil by Peter Sharpe (MIT), trained on XFOIL".into()))
                        .child(pair("Built with", quarter_kit::settings::drawn_with()))
                        .into_any_element()
                }),
            }],
            commands: Rc::new(move |cx| COMMANDS.iter().map(|(id, title, _)| Command { id, title, keys: me.read(cx).key_of(id, cx) }).collect()),
            act: Rc::new(|_, _, _| {}),
        };
        let page = page.to_string();
        cx.defer(move |cx| quarter_kit::settings::open(about, &page, cx));
    }

    pub fn samples(&self) -> &'static [Sample] {
        SAMPLES
    }
}

/// The log of the same kind right before this one by name: flight-011 for flight-012.
fn the_one_before(path: &Path) -> Option<PathBuf> {
    let (dir, name, ext) = (path.parent()?, path.file_name()?.to_str()?, path.extension()?);
    let key = natural(name);
    let mut v: Vec<String> = std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| natural(n) < key && Path::new(n).extension() == Some(ext)).collect();
    v.sort_by_cached_key(|n| natural(n));
    v.pop().map(|n| dir.join(n))
}

/// What a file is that lies beside flight logs and is none. Asked only when it could not be read as one.
fn other_kind(path: &Path, why: &str) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "param" | "params" | "parm" => Some("it is a file of parameters, not a flight log. Open a flight log first, then Param and \"Compare with parameter file…\""),
        "eng" => Some("it is a motor's thrust curve, not a flight log. Open it on the page of a rocket, under Motor and launch"),
        "plan" | "waypoints" => Some("it is a mission, not a flight log. This window does not open missions"),
        "dat" if why == "no_time" => Some("it is not a flight log. If it is an airfoil, put it in the folder of an aircraft and type its name as the airfoil at the root or tip of a wing"),
        _ => None,
    }
}

/// What a file is, for the Recent list: its icon and its kind in words.
pub fn kind_of(f: &Path) -> (&'static str, String) {
    let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (icon, kind) = match ext.as_str() {
        "ork" => ("rocket", "Rocket design"),
        "plane" => ("plane", "Aircraft design"),
        "check" => ("list-todo", "Checklist"),
        "ulg" => ("chart-line", "PX4 flight log"),
        "bbl" | "bfl" => ("chart-line", "Betaflight log"),
        "bin" | "log" => ("chart-line", "ArduPilot flight log"),
        "tlog" => ("chart-line", "MAVLink telemetry log"),
        "mcap" | "bag" | "db3" => ("chart-line", "Robot recording"),
        "pf2" => ("chart-line", "Altimeter table"),
        "csv" => ("chart-line", "Table"),
        _ if name == "vehicle.toml" => ("book-open", "Vehicle logbook"),
        _ if f.is_dir() => if Pilot::is_day(f) { ("folder-open", "Folder of logs") } else { ("book-open", "Vehicle logbook") },
        _ if quarter_solid::reads(&name) => ("box", "3D part"),
        _ => ("chart-line", "Flight log"),
    };
    (icon, kind.into())
}

/// A name with its numbers padded, so that flight-9 comes before flight-10.
fn natural(s: &str) -> String {
    let (mut out, mut digits) = (String::new(), String::new());
    for c in s.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out += &format!("{:0>20}", digits.trim_start_matches('0'));
            digits.clear();
        }
        out.push(c);
    }
    out
}

/// A log with the sum of the bytes that it was read from.
pub(crate) fn read_summed(file: &Path, stop: &AtomicBool) -> Result<(Flight, String), ReadError> {
    let disk::Opened { bytes, print } = disk::open(file, pilot::LARGEST_FILE, stop, &|_| {}).map_err(|e| ReadError::new("read_error", format!("{}: {e}", file.display())))?;
    let log = read_opened(file, &bytes)?;
    // Before the flight is worked out, which needs room of its own.
    drop(bytes);
    Ok((Flight::new(log), print.sha256))
}

/// Names of columns and no rows: a flight without anything in it.
pub(crate) fn nothing_in(f: &Flight) -> bool {
    f.log.signals.values().all(|s| s.is_empty()) && f.log.params.is_empty() && f.log.messages.is_empty()
}

/// What the window says for a reason that was written for the command line.
pub(crate) fn in_words(message: &str) -> String {
    if message.starts_with("no time column") {
        return "no time column. Name one time, t or timestamp".into();
    }
    if message.starts_with("not UTF-8 text") {
        return "it is not a flight log or a table that Pilot can read. Open a .ulg, .bin, .tlog, .mcap, .bag, .db3 or .csv file".into();
    }
    message.to_string()
}

#[cfg(test)]
mod tests {
    use super::{COMMANDS, in_words, kind_of, natural};

    #[test]
    fn each_kind_of_file_is_named_for_what_it_is() {
        let kind = |n: &str| kind_of(std::path::Path::new(n)).1;
        assert_eq!(kind("survey.plane"), "Aircraft design");
        assert_eq!(kind("first-rocket.ork"), "Rocket design");
        assert_eq!(kind("preflight.check"), "Checklist");
        assert_eq!(kind("flight-1.ulg"), "PX4 flight log");
        assert_eq!(kind("flight-1.BIN"), "ArduPilot flight log");
        assert_eq!(kind("run.mcap"), "Robot recording");
        assert_eq!(kind("parts.csv"), "Table");
        assert_eq!(kind("a/vehicle.toml"), "Vehicle logbook");
        assert_ne!(kind("a.plane"), "Flight log");
    }

    #[test]
    fn numbers_in_names_are_in_order_and_the_window_does_not_say_a_command_line_flag() {
        assert!(natural("flight-9.ulg") < natural("flight-10.ulg"));
        assert!(natural("flight-011.ulg") < natural("flight-012.ulg"));
        assert!(!in_words("no time column (give one with --time)").contains("--time"));
        assert_eq!(in_words("something else"), "something else");
        // A picture opened by mistake: the reason says which files work.
        let e = pilot::log::read_bytes(&[0xff, 0xd8, 0xff, 0xe0], None).err().expect("no log");
        assert!(in_words(&e.message).contains("Open a .ulg"), "{}", in_words(&e.message));
        // A table that Excel saved in the code page of Windows is a .csv file already. The reason says how to save it.
        let e = pilot::log::read_bytes(b"time,Temperature (\xb0C),voltage_v\n0,20,16\n1,20,16\n", None).err().expect("no log");
        assert!(in_words(&e.message).contains("CSV UTF-8"), "{}", in_words(&e.message));
    }

    #[test]
    fn the_file_menu_is_the_one_of_all_apps() {
        let of = |id: &str| COMMANDS.iter().find(|c| c.0 == id).map(|c| (c.1, c.2)).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(of("file.brief"), ("Save one page…", "ctrl-shift-e"));
        assert_eq!([of("file.report"), of("file.excel"), of("view.home"), of("edit.redo")], [("Save report…", "ctrl-e"), ("Export to Excel…", ""), ("Start page", ""), ("Redo", "ctrl-shift-z")]);
        let at = |id: &str| COMMANDS.iter().position(|c| c.0 == id).unwrap();
        assert_eq!((at("file.report") - at("file.save"), at("file.excel") - at("file.save")), (1, 2));
        // The main job has the words of the blue button.
        assert!(include_str!("view.rs").contains(&format!("button(t, \"day\", \"{}\", Some(\"folder-open\"), Kind::Primary", of("file.day").0)));
        let keys: Vec<&str> = COMMANDS.iter().map(|c| c.2).filter(|k| !k.is_empty()).collect();
        assert_eq!(keys.iter().collect::<std::collections::BTreeSet<_>>().len(), keys.len(), "{keys:?}");
    }
}

#[cfg(test)]
mod report_tests {
    use super::report_offered;

    /// A design page, the checklist and the logbook have no report: the menu does not offer one there.
    #[test]
    fn a_report_is_offered_only_where_it_can_be_made() {
        // id, home, open flight, open day
        assert!(report_offered("file.report", false, true, false), "one flight");
        assert!(report_offered("file.report", false, false, true), "a day of logs");
        assert!(report_offered("file.excel", false, false, true));
        assert!(!report_offered("file.excel", false, true, false), "one flight has no workbook");
        assert!(report_offered("file.brief", false, false, true) && !report_offered("file.brief", false, true, true) && !report_offered("file.brief", true, false, false), "the one page is about a day");
        assert!(!report_offered("file.report", false, false, false), "a design page");
        assert!(!report_offered("file.report", true, true, true), "the start page");
        assert!(report_offered("file.save", true, false, false), "other commands stay");
        for id in ["file.compare", "file.settings", "view.next", "view.fit", "edit.undo"] {
            assert!(!report_offered(id, true, false, false), "{id} does nothing on the start page");
        }
        assert!(report_offered("file.compare", false, true, false) && report_offered("view.fit", false, false, true));
        assert!(report_offered("edit.undo", false, false, false) && !report_offered("file.compare", false, false, true));
    }
}

#[cfg(test)]
mod draft_tests {
    use super::*;

    const CHECK: &str = r###"{"title":"Mine","list":"## Arm\n- [ ] ! Prop tight\n","marks":["done"],"edit":null}"###;

    fn mine() -> String {
        pilot::plane::doc::FIRST.replace("Small survey plane", "Mine")
    }

    /// A folder with what a run before kept, and a window that keeps its work there too.
    fn window<'a>(name: &str, work: &[(PathBuf, &str)], cx: &'a mut gpui::TestAppContext) -> (PathBuf, Entity<Pilot>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-left-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in work {
            quarter_kit::drafts::keep(&dir, file, text, "").unwrap();
        }
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, _| s.drafts.dir = Some(dir.clone()));
        (dir, s, cx)
    }

    /// What the window does a second after a change.
    fn keep(s: &mut Pilot, cx: &Context<Pilot>) -> usize {
        let now = s.unsaved_work(cx);
        s.drafts.put(now);
        s.drafts.left().len()
    }

    fn told(s: &Pilot) -> String {
        s.notice.clone().map(|n| n.0).unwrap_or_default()
    }

    /// Two new things from last time: one is shown, and the other is neither dropped nor written over by a new page.
    #[gpui::test]
    fn each_new_work_comes_back_and_none_is_dropped(cx: &mut gpui::TestAppContext) {
        let (dir, s, cx) = window("two", &[(unfiled("aircraft"), mine().as_str()), (unfiled("checklist"), CHECK)], cx);
        s.update(cx, |s, cx| {
            s.restore_left(cx);
            assert_eq!(s.plane.as_ref().map(|d| d.plane.name.as_str()), Some("Mine"));
            assert!(told(s).contains("is back") && told(s).contains("kept too"), "{}", told(s));
            assert_eq!(keep(s, cx), 2, "the checklist that is not shown is still kept");
            // The aircraft is saved, and a new checklist is asked for.
            s.drafts.done(&unfiled("aircraft"));
            s.plane = None;
            s.first_check(1, cx);
            assert_eq!(s.check.as_ref().map(|r| r.title.as_str()), Some("Mine"));
            assert!(told(s).contains("is back"), "{}", told(s));
            assert_eq!(keep(s, cx), 1);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Started with a file, nothing is brought back: it is said, and the new page that is asked for then is the one of last time.
    #[gpui::test]
    fn a_start_with_a_file_does_not_cost_the_new_work(cx: &mut gpui::TestAppContext) {
        let (dir, s, cx) = window("file", &[(unfiled("aircraft"), mine().as_str())], cx);
        s.update(cx, |s, cx| {
            s.new_work_waits(cx);
            assert!(told(s).contains("Start Pilot without a file"), "{}", told(s));
            s.first_plane(cx);
            assert_eq!(s.plane.as_ref().map(|d| (d.plane.name.as_str(), d.dirty)), Some(("Mine", true)));
            assert!(told(s).contains("is back"), "{}", told(s));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A note that was typed and not entered went with a crash. It comes back with its log and its moment, and goes for good when
    /// it is kept or let go.
    #[gpui::test]
    fn a_typed_note_comes_back_with_its_log(cx: &mut gpui::TestAppContext) {
        let (dir, s, cx) = window("note", &[], cx);
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let open = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| {
            s.update(cx, |s, cx| s.read(log.clone(), cx));
            cx.run_until_parked();
        };
        let box_of = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, cx| (s.note.read(cx).text().to_string(), s.chart.read(cx).cursors.clone()));
        open(&s, cx);
        s.update(cx, |s, cx| s.chart.update(cx, |h, _| h.cursors = vec![12.]));
        // What opening the log set going is over.
        cx.executor().advance_clock(std::time::Duration::from_millis(1500));
        cx.run_until_parked();
        // Typed as with the keys: a second later it is kept, with no other change in the window.
        let note = s.read_with(cx, |s, _| s.note.clone());
        note.update(cx, |i, cx| i.set_by_automation("front left prop hit", cx));
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_millis(1500));
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| s.drafts.left()), [log.clone()]);
        // The program ends without a word, and the next one opens the log.
        s.update(cx, |s, cx| {
            s.drafts = Default::default();
            s.drafts.dir = Some(dir.clone());
            s.note.update(cx, |i, cx| i.set("", cx));
            (s.open, s.home) = (None, true);
        });
        open(&s, cx);
        assert_eq!(box_of(&s, cx), ("front left prop hit".to_string(), vec![12.]));
        s.update(cx, |s, cx| {
            assert!(told(s).contains("the note is back") && told(s).contains(&pilot::flight::clock(12.)), "{}", told(s));
            s.add_note(cx);
            assert_eq!((s.notes.len(), keep(s, cx)), (1, 0), "it is in its file and nowhere else");
            // Let go with the flight: the same log does not bring it back.
            s.note.update(cx, |i, cx| i.set("never mind", cx));
            assert_eq!(keep(s, cx), 1);
            s.note_let_go = true;
        });
        open(&s, cx);
        assert_eq!(box_of(&s, cx).0, "");
        assert_eq!(s.update(cx, |s, cx| keep(s, cx)), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Limits and a next step of a folder that has neither file yet. No such file can be opened, so the message names the folder.
    #[gpui::test]
    fn work_whose_file_was_never_written_names_its_folder(cx: &mut gpui::TestAppContext) {
        let (dir, s, cx) = window("folder", &[], cx);
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        let sign = logs.join("signoff.txt");
        quarter_kit::drafts::keep(&dir, &logs.join("limits.txt"), "Altitude max <= 120 m\n", "").unwrap();
        quarter_kit::drafts::keep(&dir, &sign, "Weigh it", "").unwrap();
        s.update(cx, |s, cx| {
            s.restore_left(cx);
            let way = format!("Not saved last time: limits or a next step in {}. To get them back, click Check folder of logs… and choose the folder.", logs.display());
            assert!(told(s).contains(&way) && !told(s).contains("signoff.txt") && !told(s).contains("limits.txt"), "{}", told(s));
            // A file that is there is named itself: it can be opened.
            std::fs::write(&sign, "").unwrap();
            s.notice = None;
            s.restore_left(cx);
            assert!(told(s).contains(&format!("Not saved last time: {}. Open it", sign.display())) && told(s).contains(&way), "{}", told(s));
            // What that button does with the folder that is chosen.
            s.open_day(logs.clone(), cx);
            assert!(told(s).contains("in limits.txt is back") && told(s).contains("in the next step is back"), "{}", told(s));
        });
        cx.run_until_parked();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same for a rocket, whose kept form only the window makes.
    #[gpui::test]
    fn a_new_rocket_comes_back_when_one_is_asked_for(cx: &mut gpui::TestAppContext) {
        let (dir, s, cx) = window("rocket", &[], cx);
        s.update(cx, |s, cx| {
            s.first_rocket(cx);
            s.rocket.as_mut().unwrap().launch.wind = 7.;
            let text = s.rocket.as_ref().unwrap().unsaved().unwrap().text;
            quarter_kit::drafts::keep(&dir, &unfiled("rocket"), &text, "").unwrap();
            s.rocket = None;
            s.first_rocket(cx);
            assert_eq!(s.rocket.as_ref().map(|d| d.launch.wind), Some(7.));
            assert!(told(s).contains("is back"), "{}", told(s));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What was kept and cannot be read any more was dropped a second later without a word. Its text is in a file now, and the
    /// message names it.
    #[gpui::test]
    fn work_that_cannot_be_read_any_more_is_kept_as_text(cx: &mut gpui::TestAppContext) {
        let news = ["aircraft", "rocket", "checklist"].map(|n| (unfiled(n), "an hour of work"));
        let (dir, s, cx) = window("unread", &news, cx);
        let files = [("a.plane", pilot::plane::doc::FIRST), ("a.ork", pilot::rocket::ork::FIRST), ("a.check", "- [ ] Prop tight\n")];
        let texts = || std::fs::read_dir(dir.join("drafts")).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect::<Vec<_>>();
        s.update(cx, |s, cx| {
            s.restore_left(cx);
            assert_eq!(texts().len(), 3);
            assert!(texts().iter().all(|p| told(s).contains(&p.display().to_string())), "{}", told(s));
            for (n, (name, text)) in files.into_iter().enumerate() {
                let file = dir.join(name);
                std::fs::write(&file, text).unwrap();
                quarter_kit::drafts::keep(&dir, &file, "an hour of work", text).unwrap();
                s.read(file, cx);
                assert!(told(s).contains(&format!("in {name} cannot be read any more")), "{name}: {}", told(s));
                keep(s, cx);
                assert_eq!(texts().len(), 4 + n, "{name}");
            }
        });
        assert!(texts().iter().all(|p| std::fs::read_to_string(p).unwrap() == "an hour of work"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod close_tests {
    use super::*;

    /// The launch conditions are in no rocket file: closing the window would lose them without a word.
    #[gpui::test]
    fn changed_launch_conditions_are_asked_about_on_close(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_rocket(cx));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None, "nothing changed yet");
        s.update(cx, |s, _| s.rocket.as_mut().unwrap().launch.wind = 7.);
        let q = s.read_with(cx, |s, cx| s.close_question(cx));
        assert!(q.is_some_and(|q| q.contains("launch conditions")));
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "the window asks before it closes");
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx)); // Don't save, in the kit's own question
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 0);
    }

    /// Save cannot keep the launch conditions, and says so instead of doing nothing.
    #[gpui::test]
    fn save_says_that_the_launch_conditions_stay(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_rocket(cx));
        s.update(cx, |s, _| s.rocket.as_mut().unwrap().launch.wind = 7.);
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.0.contains("cannot be saved"))));
    }

    /// An aircraft that was changed and is not saved is not thrown away by the close button: the window asks.
    #[gpui::test]
    fn closing_an_aircraft_with_changes_asks_save_dont_save_or_cancel(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_plane(cx));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None, "nothing changed yet");
        s.update(cx, |s, _| s.plane.as_mut().unwrap().dirty = true);
        assert!(s.read_with(cx, |s, cx| s.close_question(cx)).is_some());
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "the window asks before it closes");
        cx.update(|w, cx| quarter_kit::ask::answer(0, w, cx));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1, "Cancel keeps the window");
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 0, "Don't save lets it go");
    }

    /// A log is read away from the window. Don't save was the answer before that, and it is not asked for again.
    #[gpui::test]
    fn dont_save_then_the_log_is_opened(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("dontsave");
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_plane(cx));
        s.update(cx, |s, _| s.plane.as_mut().unwrap().dirty = true);
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx)); // Don't save
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.open.is_some() && s.plane.is_none()), "the log is in front");
        assert!(!cx.update(|w, _| quarter_kit::ask::is_open(w)), "asked twice");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Changes to an aircraft, and a double click on the way home: the second click is no answer to the question.
    #[gpui::test]
    fn a_double_click_does_not_throw_changes_away(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_plane(cx));
        s.update(cx, |s, _| s.plane.as_mut().unwrap().dirty = true);
        s.update(cx, |s, cx| s.go_home(cx));
        s.update(cx, |s, cx| s.go_home(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.plane.is_some()), "the changes were thrown away by a double click");
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "the question stands");
        // However late, asking again is no answer.
        for _ in 0..3 {
            s.update(cx, |s, cx| s.go_home(cx));
        }
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.plane.is_some()), "a third and a fourth try threw the changes away");
        // Cancel keeps them, and the next try asks again.
        cx.update(|w, cx| quarter_kit::ask::answer(0, w, cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.plane.is_some()));
        s.update(cx, |s, cx| s.go_home(cx));
        cx.run_until_parked();
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "asked again after Cancel");
        // Don't save is the answer that lets them go.
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.plane.is_none() && s.home));
    }

    /// Open another file, a new rocket, an example, a checklist: each asks, and none of them is let through by a second try.
    #[gpui::test]
    fn no_way_out_is_let_through_by_trying_it_twice(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("ways");
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_plane(cx));
        s.update(cx, |s, _| s.plane.as_mut().unwrap().dirty = true);
        for way in 0..4 {
            for _ in 0..3 {
                s.update(cx, |s, cx| match way {
                    0 => s.read(log.clone(), cx),
                    1 => s.first_rocket(cx),
                    2 => s.open_sample(&SAMPLES[0], cx),
                    _ => s.first_check(0, cx),
                });
                cx.run_until_parked();
            }
            assert!(s.read_with(cx, |s, _| s.plane.as_ref().is_some_and(|p| p.dirty)), "way {way}: the changes are gone");
            assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "way {way}: the question stands");
            cx.update(|w, cx| quarter_kit::ask::answer(0, w, cx)); // Cancel
            cx.run_until_parked();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pilot-close-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The question on the way back from a flight names the note. Save keeps the note, writes no file of the folder that was
    /// not named, and goes back.
    #[gpui::test]
    fn save_of_a_note_writes_only_the_note(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("onlynote");
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 120 m", cx)));
        let flight = Arc::new(read_summed(&log, &AtomicBool::new(false)).unwrap().0);
        s.update(cx, |s, cx| s.show(Open { title: "a.ulg".into(), path: Some(log.clone()), sum: None, flight }, cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.open.is_some() && s.day.is_some()));
        s.update(cx, |s, cx| {
            s.chart.update(cx, |h, _| h.cursors = vec![12.]);
            s.note.update(cx, |i, cx| i.set("gust here", cx));
            s.back(cx);
        });
        cx.run_until_parked();
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)), "leaving asks");
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save
        cx.run_until_parked();
        assert_eq!(pilot::notes::load(&log).unwrap().len(), 1);
        assert!(!dir.join(pilot::day::LIMITS).exists() && !dir.join(pilot::signoff::FILE).exists(), "a file that the question did not name was written");
        assert!(s.read_with(cx, |s, cx| s.open.is_none() && s.day.as_ref().is_some_and(|k| k.dirty(cx))), "back at the folder, with the limits still typed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Limits typed for a folder, then one flight of it opened: Save in the close question saves the limits and closes.
    #[gpui::test]
    fn save_on_close_saves_the_limits_behind_an_open_flight(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("limits");
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.day.as_ref().unwrap().limits.update(cx, |a, cx| a.set("Altitude max <= 120 m", cx)));
        let flight = std::sync::Arc::new(Flight::new(read_bytes(&std::fs::read(&log).unwrap(), None).unwrap()));
        s.update(cx, |s, cx| s.show(Open { title: "a.ulg".into(), path: Some(log.clone()), sum: None, flight }, cx));
        assert!(s.read_with(cx, |s, _| s.open.is_some() && s.day.is_some()), "the flight is in front of its day");
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the limits of this day"));
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save, in the kit's own question
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(dir.join(pilot::day::LIMITS)).ok().as_deref(), Some("Altitude max <= 120 m"), "Save saved the limits");
        assert_eq!(cx.windows().len(), 0, "and the window closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Steps tab: a log with a step file beside it is held against its limits in the window, a log without one is offered a
    /// first file, and a file that is there is never written over.
    #[gpui::test]
    fn the_steps_tab_shows_pass_fail_and_not_checked(cx: &mut gpui::TestAppContext) {
        use crate::steps::Steps;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("steps");
        // A command that steps 0 to 1 at 1.0 s, and a response that rises in a straight line to 1 at 2.0 s: rise time 0.8 s.
        let mut text = String::from("time,cmd,y\n");
        for i in 0..=600 {
            let t = f64::from(i) / 100.;
            text += &format!("{t},{},{}\n", u8::from(t >= 1.), (t - 1.).clamp(0., 1.));
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.side = Side::Steps;
            s.load_steps(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.steps, Some(Steps::Missing(_)))), "no step file yet");
        std::fs::write(dir.join("step.txt"), "Loop: L | cmd | y\nRise time <= 1 s\nOvershoot <= 10 %\nSettling time <= 0.5 s\nFinal error <= 1 %\n").unwrap();
        s.update(cx, |s, cx| s.load_steps(cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| match &s.steps {
            Some(Steps::Checked { rows, .. }) => rows.iter().map(|v| v.answer.word()).collect::<Vec<_>>(),
            _ => vec!["not checked at all"],
        });
        assert_eq!(words, ["PASS", "PASS", "FAIL", "PASS"], "rise 0.8 s, overshoot 0, settling 0.98 s against 0.5 s, error 0");
        std::fs::write(dir.join("step.txt"), "Loop: L | cmd | speed\nRise time <= 1 s\n").unwrap();
        s.update(cx, |s, cx| s.load_steps(cx));
        cx.run_until_parked();
        let open = s.read_with(cx, |s, _| match &s.steps {
            Some(Steps::Checked { rows, .. }) => rows.iter().map(|v| (v.answer.word(), v.answer.why().to_string())).collect::<Vec<_>>(),
            _ => vec![],
        });
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, "Not checked");
        assert!(open[0].1.contains("no signal named \"speed\""), "{open:?}");
        std::fs::write(dir.join("step.txt"), "Rise time <= 1 s\n").unwrap();
        s.update(cx, |s, cx| s.load_steps(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.steps, Some(Steps::Refused(w)) if w.contains("no loop"))), "a file that cannot be used says why");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Shake tab: a log with a vibe file beside it is held against its limits in the window, a log without one is offered a
    /// first file, and a file that cannot be used says why.
    #[gpui::test]
    fn the_shake_tab_shows_pass_fail_and_not_checked(cx: &mut gpui::TestAppContext) {
        use crate::vibes::Vibes;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("vibes");
        // A 50 Hz sine of amplitude 2 on x, 1000 samples a second, 3 s: RMS 1.414 and peak 2.
        let mut text = String::from("time,ax\n");
        for i in 0..=3000 {
            let t = f64::from(i) / 1000.;
            text += &format!("{t},{}\n", 2. * (std::f64::consts::TAU * 50. * t).sin());
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.side = Side::Vibes;
            s.load_vibes(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.vibes, Some(Vibes::Missing(_)))), "no vibe file yet");
        std::fs::write(dir.join("vibe.txt"), "Sensor: A | ax, m/s2\nSpan: whole record\nRMS <= 1.5 m/s2\nPeak <= 1.5 m/s2\n").unwrap();
        s.update(cx, |s, cx| s.load_vibes(cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| match &s.vibes {
            Some(Vibes::Checked { rows, .. }) => rows.iter().map(|v| v.answer.word()).collect::<Vec<_>>(),
            _ => vec!["not checked at all"],
        });
        assert_eq!(words, ["PASS", "FAIL"], "RMS 1.414 inside 1.5, peak 2 beyond 1.5");
        std::fs::write(dir.join("vibe.txt"), "Sensor: A | gone\nSpan: whole record\nPeak <= 5 m/s2\n").unwrap();
        s.update(cx, |s, cx| s.load_vibes(cx));
        cx.run_until_parked();
        let open = s.read_with(cx, |s, _| match &s.vibes {
            Some(Vibes::Checked { rows, .. }) => rows.iter().map(|v| (v.answer.word(), v.answer.why().to_string())).collect::<Vec<_>>(),
            _ => vec![],
        });
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, "Not checked");
        assert!(open[0].1.contains("no signal named \"gone\""), "{open:?}");
        std::fs::write(dir.join("vibe.txt"), "RMS <= 1 m/s2\n").unwrap();
        s.update(cx, |s, cx| s.load_vibes(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.vibes, Some(Vibes::Refused(w)) if w.contains("no sensor"))), "a file that cannot be used says why");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The GPS tab: a log with a gps file beside it is held against its limits in the window, a log without one is offered a
    /// first file, and a file that cannot be used says why.
    #[gpui::test]
    fn the_gps_tab_shows_pass_fail_and_not_checked(cx: &mut gpui::TestAppContext) {
        use crate::gps::Gps;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("gps");
        // 0 to 10 s at 5 samples a second. Satellites 12 all the way but 8 at 4 s. Fix type 3.
        let mut text = String::from("time,sats,fix\n");
        for i in 0..=50 {
            let t = f64::from(i) / 5.;
            text += &format!("{t},{},3\n", if i == 20 { 8 } else { 12 });
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.side = Side::Gps;
            s.load_gps(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.gps, Some(Gps::Missing(_)))), "no gps file yet");
        std::fs::write(dir.join("gps.txt"), "Receiver: GPS | satellites = sats | fix = fix\nSpan: whole record\nSatellites >= 8\nSatellites >= 9\nFix >= 3\n").unwrap();
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| match &s.gps {
            Some(Gps::Checked { rows, .. }) => rows.iter().map(|v| v.answer.word()).collect::<Vec<_>>(),
            _ => vec!["not checked at all"],
        });
        assert_eq!(words, ["PASS", "FAIL", "PASS"], "fewest is 8: on the limit of 8, beyond 9; fix 3 on its limit");
        std::fs::write(dir.join("gps.txt"), "Receiver: GPS | satellites = gone\nSpan: whole record\nSatellites >= 6\n").unwrap();
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        let open = s.read_with(cx, |s, _| match &s.gps {
            Some(Gps::Checked { rows, .. }) => rows.iter().map(|v| (v.answer.word(), v.answer.why().to_string())).collect::<Vec<_>>(),
            _ => vec![],
        });
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, "Not checked");
        assert!(open[0].1.contains("no signal named \"gone\""), "{open:?}");
        std::fs::write(dir.join("gps.txt"), "Satellites >= 6\n").unwrap();
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.gps, Some(Gps::Refused(w)) if w.contains("no receiver"))), "a file that cannot be used says why");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Track tab: angle against setpoint over the span, held against limits in the window; a log without a file is offered
    /// a first one, a file that cannot be used says why.
    #[gpui::test]
    fn the_track_tab_shows_pass_fail_and_not_checked(cx: &mut gpui::TestAppContext) {
        use crate::track::Track;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("track");
        // 0 to 10 s at 5 samples a second. The setpoint is 0. The roll is 0 but 8 degrees at 4 s (one sample).
        let mut text = String::from("time,roll,want\n");
        for i in 0..=50 {
            text += &format!("{},{},0\n", f64::from(i) / 5., if i == 20 { 8 } else { 0 });
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.side = Side::Track;
            s.load_track(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.track, Some(Track::Missing(_)))), "no track file yet");
        std::fs::write(dir.join("track.txt"), "Axis: Roll | measured = roll, deg | setpoint = want, deg\nSpan: whole record\nWorst error <= 8 deg\nWorst error <= 7 deg\n").unwrap();
        s.update(cx, |s, cx| s.load_track(cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| match &s.track {
            Some(Track::Checked { rows, .. }) => rows.iter().map(|v| v.answer.word()).collect::<Vec<_>>(),
            _ => vec!["not checked at all"],
        });
        assert_eq!(words, ["PASS", "FAIL"], "worst error is 8: on the limit of 8, beyond 7");
        std::fs::write(dir.join("track.txt"), "Axis: Roll | measured = roll, deg | setpoint = gone\nSpan: whole record\nWorst error <= 8 deg\n").unwrap();
        s.update(cx, |s, cx| s.load_track(cx));
        cx.run_until_parked();
        let open = s.read_with(cx, |s, _| match &s.track {
            Some(Track::Checked { rows, .. }) => rows.iter().map(|v| (v.answer.word(), v.answer.why().to_string())).collect::<Vec<_>>(),
            _ => vec![],
        });
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, "Not checked");
        assert!(open[0].1.contains("no signal named \"gone\""), "{open:?}");
        std::fs::write(dir.join("track.txt"), "Worst error <= 8 deg\n").unwrap();
        s.update(cx, |s, cx| s.load_track(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.track, Some(Track::Refused(w)) if w.contains("no axis"))), "a file that cannot be used says why");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Sensors tab: a first file is offered and is one that can be read, a FAIL and an extrapolated number are shown as what
    /// they are, and a file that cannot be used says why.
    #[gpui::test]
    fn the_sensors_tab_shows_fail_and_never_passes_an_extrapolated_number(cx: &mut gpui::TestAppContext) {
        use crate::sensors::Sensors;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("sensors");
        // The throttle goes from 0 to 50 % and the field from 400 to 440: 20 % at full throttle. One clip at 5 s.
        let mut text = String::from("time,CTUN.ThO,MAG.MagX,MAG.MagY,MAG.MagZ,VIBE.Clip\n");
        for i in 0..=100 {
            let th = f64::from(i) / 200.;
            text += &format!("{},{th},{},0,0,{}\n", f64::from(i) / 10., 400. + 80. * th, i32::from(i >= 50));
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.side = Side::Sensors;
            s.load_sensors(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.sensors, Some(Sensors::Missing(_)))), "no sensors file yet");
        std::fs::write(dir.join("sensors.txt"), "Span: whole record\nCompass change at full throttle <= 30 %\nCompass change at full throttle <= 10 %\nClipping events <= 0\nClipping events <= 1\n").unwrap();
        s.update(cx, |s, cx| s.load_sensors(cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| match &s.sensors {
            Some(Sensors::Checked { rows, .. }) => rows.iter().map(|v| v.answer.word()).collect::<Vec<_>>(),
            _ => vec!["not checked at all"],
        });
        assert_eq!(words, ["Not checked", "FAIL", "FAIL", "PASS"]);
        assert!(s.read_with(cx, |s, _| matches!(&s.sensors, Some(Sensors::Checked { rows, .. }) if rows[1].what.ends_with("(extrapolated)"))));
        std::fs::write(dir.join("sensors.txt"), "Clipping events >= 0\n").unwrap();
        s.update(cx, |s, cx| s.load_sensors(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.sensors, Some(Sensors::Refused(w)) if w.contains("line 1"))), "a file that cannot be used says why");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two tables have no takeoff to lay over each other, so the legend does not say they were.
    #[gpui::test]
    fn the_legend_says_how_the_other_flight_lies(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("legend");
        let table = |late: u32| (0u32..=20).fold("time,x\n".to_string(), |a, t| a + &format!("{t},{}\n", t.saturating_sub(late)));
        std::fs::write(dir.join("run1.csv"), table(0)).unwrap();
        std::fs::write(dir.join("run2.csv"), table(8)).unwrap();
        std::fs::write(dir.join("a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(dir.join("b.ulg"), pilot::sample::flight(5.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        for (one, two, words) in [("run1.csv", "run2.csv", "Dashed: the other flight, on its own clock (no takeoff found)"), ("a.ulg", "b.ulg", "Dashed: the other flight, aligned at takeoff")] {
            s.update(cx, |s, cx| s.read(dir.join(one), cx));
            cx.run_until_parked();
            s.update(cx, |s, cx| s.hold_against(dir.join(two), cx));
            cx.run_until_parked();
            assert_eq!(s.read_with(cx, |s, _| s.dashed_words()), Some(words), "{one} and {two}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Save report on a check tab, after the check file was broken: it says what is wrong, and the older report stays.
    #[gpui::test]
    fn a_report_that_cannot_be_made_says_why(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("unmade");
        let log = dir.join("run.csv");
        std::fs::write(&log, "time,ax\n0,1\n1,2\n2,1\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        type Save = fn(&mut Pilot, &mut Context<Pilot>);
        let tabs: [(&str, Save); 5] = [("vibe.txt", Pilot::save_vibes_report), ("gps.txt", Pilot::save_gps_report), ("step.txt", Pilot::save_steps_report), ("track.txt", Pilot::save_track_report), ("sensors.txt", Pilot::save_sensors_report)];
        for (file, save) in tabs {
            std::fs::write(dir.join(file), "this line is not one\n").unwrap();
            let old = dir.join(format!("run.{}.html", file.trim_end_matches(".txt")));
            std::fs::write(&old, "yesterday").unwrap();
            s.update(cx, |s, cx| {
                s.notice = None;
                save(s, cx);
            });
            cx.run_until_parked();
            let to = old.clone();
            cx.simulate_new_path_selection(move |_| Some(to));
            cx.run_until_parked();
            let said = s.read_with(cx, |s, _| s.notice.as_ref().map(|n| n.0.clone())).unwrap_or_default();
            assert!(said.contains(file) && said.contains("No file was written"), "{file}: {said:?}");
            assert_eq!(std::fs::read_to_string(&old).unwrap(), "yesterday", "{file}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The tabs of the side panel are one strip that fits the width the panel has, and each word fits its tab.
    #[test]
    fn the_side_tabs_fit_the_panel() {
        use crate::view::{SIDE_TABS, SIDE_TAB_WIDTHS};
        let room = quarter_kit::tokens::tokens().side - 2. * quarter_kit::scale::S5;
        let strip = 6. + SIDE_TAB_WIDTHS.iter().sum::<f32>();
        assert!(strip <= room, "the strip is {strip} wide and the panel has {room}: the last tab is cut off");
        assert_eq!(SIDE_TABS.len(), 8, "every tab in the one strip, none on a second row");
        // A letter of the note type is under 6.2 wide on average in these words.
        for (w, wide) in SIDE_TABS.iter().zip(SIDE_TAB_WIDTHS) {
            assert!(w.len() as f32 * 6.2 <= wide, "{w} does not fit a tab of {wide}");
        }
        let view = include_str!("view.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!view.contains("side-more"), "a second row of tabs");
    }

    /// What is written only when it happens is never cut, and no other page keeps the rule of the time curves.
    #[test]
    fn events_are_not_cut_and_other_pages_have_no_holes() {
        use pilot::gps::on_change;
        assert!(["ERR.Subsys", "EV.Id", "MODE.ModeNum", "vehicle_command_1.command"].into_iter().all(on_change));
        assert!(!["GPS.Spd", "BAT[1].Volt", "sensor_gps.eph", "vehicle_status.nav_state"].into_iter().any(on_change));
        assert!(include_str!("state.rs").split("fn draw(&mut self").nth(1).unwrap().split("fn draw_spectrum").next().unwrap().contains("pilot::gps::on_change(&p.signal)"));
        for (name, src) in [("day.rs", include_str!("day.rs")), ("plane.rs", include_str!("plane.rs")), ("rocket.rs", include_str!("rocket.rs"))] {
            assert!(src.contains("h.hole = None;"), "{name} keeps the holes of the flight before it");
        }
    }

    /// A time with no data is a hole in the curve on screen, not a straight line, and has no value under the cursor.
    #[gpui::test]
    fn a_hole_in_a_signal_is_not_drawn_across(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        let x: Vec<f64> = (0..100).map(|i| f64::from(i) * 0.1 + if i < 50 { 0. } else { 60. }).collect();
        let curve = quarter_kit::chart::Curve { name: "a".into(), unit: "", ink: gpui::black(), y: std::rc::Rc::new(vec![1.; x.len()]), x: std::rc::Rc::new(x), run: 0, dashed: false };
        let chart = s.read_with(cx, |s, _| s.chart.clone());
        chart.update(cx, |h, _| h.hole = Some(pilot::gps::longest_step));
        chart.read_with(cx, |h, _| {
            assert_eq!(h.value(&curve, 2.), Some(1.));
            assert_eq!(h.value(&curve, 30.), None, "inside the hole");
            assert_eq!(h.value(&curve, 66.), Some(1.));
        });
        let src = include_str!("state.rs");
        assert!(src.contains("h.hole = Some(pilot::gps::longest_step);"), "the time curves use the rule");
    }

    /// A note in its box that was not confirmed with Enter: closing and leaving ask, Save keeps it, and it does not go on to
    /// the next flight.
    #[gpui::test]
    fn a_typed_note_is_asked_about_and_saved(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("note-typed");
        let log = dir.join("a.ulg");
        std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.chart.update(cx, |h, _| h.cursors = vec![12.]);
            s.note.update(cx, |i, cx| i.set("front left prop hit", cx));
        });
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the note"));
        s.update(cx, |s, cx| s.go_home(cx));
        cx.run_until_parked();
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)) && !s.read_with(cx, |s, _| s.home), "leaving asks");
        cx.update(|w, cx| quarter_kit::ask::answer(0, w, cx)); // Cancel, in the kit's own question
        cx.run_until_parked();
        cx.update(|w, cx| s.update(cx, |s, cx| s.command("file.save", w, cx)));
        assert_eq!(s.read_with(cx, |s, cx| (s.notes.len(), s.note.read(cx).text().to_string())), (1, String::new()));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None, "it is in its file");
        // Let go on the way to another flight, it is not in the box of that one.
        s.update(cx, |s, cx| {
            s.note.update(cx, |i, cx| i.set("never mind", cx));
            s.open_sample(&SAMPLES[0], cx);
        });
        cx.run_until_parked();
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx)); // Don't save
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, cx| (s.open.as_ref().map(|o| o.path.clone()), s.note.read(cx).text().to_string())), (Some(None), String::new()));
        assert_eq!(pilot::notes::load(&log).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A logbook entry that was typed and not entered: Save in the close question enters it and closes.
    #[gpui::test]
    fn save_on_close_enters_a_typed_logbook_entry(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("book");
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_book(dir.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.book.as_ref().unwrap().did.update(cx, |i, cx| i.set("Changed the props", cx)));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the logbook entry"));
        cx.update(|w, cx| quarter_kit::titlebar::close(w, cx));
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save, in the kit's own question
        cx.run_until_parked();
        assert!(std::fs::read_to_string(dir.join("vehicle.toml")).unwrap_or_default().contains("Changed the props"), "Save put the entry in the logbook");
        assert_eq!(cx.windows().len(), 0, "and the window closed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Round 2: logs and a day opened in the window, with the same files as the command-line tests of the engine.
#[cfg(test)]
mod round2_window {
    use super::*;
    use pilot::dataflash::write::{fmt, message};
    use pilot::tlog::write::packet;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pilot-round2-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 50 steps of 0.1 s of a copter over MAVLink: roll i degrees, 5.5 m/s over the ground, a heartbeat of the vehicle each time.
    fn tlog() -> Vec<u8> {
        let t0 = 1_765_000_000_000_000u64;
        let mut v = vec![];
        for i in 0..50u64 {
            let t = t0 + i * 100_000;
            packet(&mut v, t, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 128 | 1, 4, 3]].concat());
            packet(&mut v, t + 1, true, 1, 1, 30, &[&0u32.to_le_bytes()[..], &(i as f32).to_radians().to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
            let mut gps = vec![0u8; 30];
            gps[24..26].copy_from_slice(&550u16.to_le_bytes());
            (gps[28], gps[29]) = (3, 12);
            packet(&mut v, t + 2, true, 1, 1, 24, &gps);
        }
        v
    }

    fn opened(name: &str, bytes: &[u8], cx: &mut gpui::TestAppContext) -> (String, Vec<String>, Vec<String>, Option<String>) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        // A folder of its own for each call: the tests of this module run side by side.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = folder(&format!("open-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let file = dir.join(name);
        std::fs::write(&file, bytes).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(file.clone(), cx));
        cx.run_until_parked();
        let out = s.read_with(cx, |s, _| {
            let facts = s.open.as_ref().map(|o| o.flight.facts.iter().map(|f| format!("{} {}", f.name, f.value)).collect()).unwrap_or_default();
            let looks = s.open.as_ref().map(|o| o.flight.looks.iter().map(|l| l.title.clone()).collect()).unwrap_or_default();
            (s.open.as_ref().map_or(String::new(), |o| o.title.clone()), facts, looks, s.notice.as_ref().map(|n| n.0.clone()))
        });
        let _ = std::fs::remove_dir_all(&dir);
        out
    }

    /// Rows 3 and 5: a telemetry log, and an MCAP recording, are opened by name in the window; a log that cannot be opened says
    /// why in the window and shows no flight.
    #[gpui::test]
    fn a_telemetry_log_is_opened_in_the_window_and_a_bad_one_says_why(cx: &mut gpui::TestAppContext) {
        let (title, facts, _, notice) = opened("flight.tlog", &tlog(), cx);
        assert!(title == "flight.tlog", "title {title:?}, notice {notice:?}, facts {facts:?}");
        assert!(facts.iter().any(|f| f.starts_with("Software ArduCopter, from MAVLink telemetry")) && facts.iter().any(|f| f == "Max ground speed 5.5 m/s"), "{facts:?}");
        assert_eq!(notice, None);
        // A ground station's heartbeat only: no vehicle, no flight, and the words say so.
        let mut g = vec![];
        packet(&mut g, 1_765_000_000_000_000, true, 255, 190, 0, &[0, 0, 0, 0, 6, 8, 0, 0, 3]);
        let (title, _, _, notice) = opened("ground.tlog", &g, cx);
        assert_eq!(title, "");
        assert!(notice.is_some_and(|n| n.contains("Could not read ground.tlog")));
    }

    /// Rows 12, 14 and 7: the findings of a log are on its page in the window. An ArduPilot log with a motor at its limit, a
    /// GPS innovation ratio over 1 and a crash call of the vehicle shows all three; a clean one shows none.
    #[gpui::test]
    fn the_findings_of_motors_estimator_and_crash_are_on_the_page(cx: &mut gpui::TestAppContext) {
        let make = |bad: bool| {
            let mut v = vec![];
            fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
            fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
            fmt(&mut v, 20, 3 + 8 + 8, "RCOU", "QHHHH", "TimeUS,C1,C2,C3,C4");
            fmt(&mut v, 21, 3 + 8 + 16, "XKF4", "Qffff", "TimeUS,SM,SP,SV,SH");
            fmt(&mut v, 22, 3 + 8 + 2, "ERR", "QBB", "TimeUS,Subsys,ECode");
            let mut m = 1_000_000u64.to_le_bytes().to_vec();
            let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
            words.resize(64, 0);
            m.extend(words);
            message(&mut v, 12, &m);
            for i in 0..300u64 {
                let t = i as f64 / 10.;
                let us = (1_000_000 + i * 100_000).to_le_bytes();
                let one = if bad && (10. ..15.).contains(&t) { 2000u16 } else { 1500 };
                let mut b = us.to_vec();
                [one, 1500, 1500, 1500].iter().for_each(|x| b.extend(x.to_le_bytes()));
                message(&mut v, 20, &b);
                let mut b = us.to_vec();
                [0.2f32, if bad && (10. ..13.).contains(&t) { 1.5 } else { 0.2 }, 0.2, 0.2].iter().for_each(|x| b.extend(x.to_le_bytes()));
                message(&mut v, 21, &b);
            }
            if bad {
                let mut b = 21_000_000u64.to_le_bytes().to_vec();
                b.extend([12, 1]);
                message(&mut v, 22, &b);
            }
            v
        };
        let (_, _, looks, notice) = opened("bad.bin", &make(true), cx);
        for want in ["Motor 1 at its limit for 5.0 s", "GPS position innovation test ratio over 1 for 3 s", "Crash or loss of control at 20 s"] {
            assert!(looks.iter().any(|l| l == want), "{want}: {looks:?} {notice:?}");
        }
        let (_, _, looks, _) = opened("good.bin", &make(false), cx);
        assert!(!looks.iter().any(|l| l.starts_with("Motor") || l.contains("innovation") || l.starts_with("Crash")), "{looks:?}");
    }

    /// Row 20: a folder of three flights with the limits of the day beside them is held in the window as on the command line:
    /// 3 PASS, 1 FAIL and 2 not checked (b is on its limit), and the folder's own limits file is what was read.
    #[gpui::test]
    fn a_day_is_held_against_its_limits_in_the_window(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("day");
        let table = |top: f64, speed: Option<f64>| (0..=10).fold(if speed.is_some() { "time,alt_m,speed\n" } else { "time,alt_m\n" }.to_string(), |a, t| a + &format!("{t},{}{}\n", top * f64::from(t) / 10., speed.map_or(String::new(), |v| format!(",{v}"))));
        std::fs::write(dir.join("a.csv"), table(20., Some(5.))).unwrap();
        std::fs::write(dir.join("b.csv"), table(100., Some(5.))).unwrap();
        std::fs::write(dir.join("c.csv"), table(101., None)).unwrap();
        std::fs::write(dir.join(pilot::day::LIMITS), "over the whole log\nalt_m stays <= 100 m\nspeed stays <= 10 no unit\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        let words = s.read_with(cx, |s, _| {
            let d = s.day.as_ref().and_then(|k| k.day.as_ref()).expect("the day was read");
            let mut w: Vec<(String, &'static str)> = pilot::day_out::verdicts(d).iter().map(|v| (v.place[0].clone(), v.answer.word())).collect();
            w.sort();
            w
        });
        let count = |word: &str| words.iter().filter(|w| w.1 == word).count();
        assert_eq!((count("PASS"), count("FAIL"), count("Not checked")), (3, 1, 2), "{words:?}");
        assert!(words.contains(&("c.csv".to_string(), "FAIL")) && words.contains(&("c.csv".to_string(), "Not checked")) && words.contains(&("b.csv".to_string(), "PASS")), "{words:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod fixture {
    /// Not a test: writes the test day (three logs and their limits) into the folder that `PILOT_FIXTURE` names, so a window
    /// can be opened on a folder of logs for a picture. `cargo test -p pilot-ui fixture -- --ignored`.
    #[test]
    #[ignore]
    fn write_the_test_day_where_pilot_fixture_says() {
        if let Some(p) = std::env::var_os("PILOT_FIXTURE") {
            let folder = pilot::examples::test_day(std::path::Path::new(&p)).expect("the test day is written");
            println!("fixture {}", folder.display());
        }
    }
}

/// The scale plan of 24 December, F2 and F3: a large log is checked and its report is made while the window goes on.
#[cfg(test)]
mod large_window {
    use super::*;

    /// A made-up log beside the five check files. 4 MB, so that a test build is done within a minute; `QUARTER_LARGE_MB=300`
    /// makes one of that size.
    fn large(name: &str) -> (PathBuf, PathBuf) {
        let mb = std::env::var("QUARTER_LARGE_MB").ok().and_then(|m| m.parse::<usize>().ok()).unwrap_or(4);
        let dir = std::env::temp_dir().join(format!("pilot-large-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = String::from("time,sats,fix,roll,want,ax,CTUN.ThO,VIBE.Clip\n");
        let mut i = 0u32;
        while text.len() < mb * 1_000_000 {
            text += &format!("{:.3},{},3,{:.2},0,{:.3},0.4,0\n", f64::from(i) / 1000., 12 - i % 3, f64::from(i % 9) * 0.5, f64::from(i % 20) * 0.1 - 1.);
            i += 1;
        }
        let log = dir.join("run.csv");
        std::fs::write(&log, text).unwrap();
        for (file, words) in [
            ("gps.txt", "Receiver: GPS | satellites = sats | fix = fix\nSpan: whole record\nSatellites >= 8\nFix >= 3\n"),
            ("track.txt", "Axis: Roll | measured = roll, deg | setpoint = want, deg\nSpan: whole record\nWorst error <= 8 deg\n"),
            ("vibe.txt", "Sensor: A | ax, m/s2\nSpan: whole record\nPeak <= 5 m/s2\n"),
            ("step.txt", "Loop: L | want | roll\nOvershoot <= 10 %\n"),
            ("sensors.txt", "Span: whole record\nClipping events <= 0\n"),
        ] {
            std::fs::write(dir.join(file), words).unwrap();
        }
        (dir, log)
    }

    #[gpui::test]
    fn the_five_checks_never_hold_the_window(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (dir, log) = large("held");
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        type Load = fn(&mut Pilot, &mut Context<Pilot>);
        let tabs: [(&str, Load); 5] = [("steps", Pilot::load_steps), ("vibration", Pilot::load_vibes), ("gps", Pilot::load_gps), ("track", Pilot::load_track), ("sensors", Pilot::load_sensors)];
        let mut all = vec![];
        for (name, load) in tabs {
            // A test has one thread, so what is put aside for the background is not in the number. On Windows the
            // shortest of ten: work that the load itself does is in each of them, and a moment in which the computer was busy with
            // the tests beside this one is not (283 and 180 ms there on 25 December 2026, and 7 to 15 alone). Elsewhere the first load counts.
            let ms = (0..if cfg!(windows) { 10 } else { 1 }).map(|_| {
                let from = std::time::Instant::now();
                s.update(cx, |s, cx| load(s, cx));
                let ms = from.elapsed().as_millis();
                cx.run_until_parked();
                ms
            });
            let ms = ms.min().unwrap_or(u128::MAX);
            eprintln!("MEASURED pilot {name}: the window's thread was held for {ms} ms");
            all.push((name, ms));
        }
        // What the save step of one report has to do, on whatever thread it is.
        let from = std::time::Instant::now();
        let bytes = std::fs::read(&log).unwrap();
        let text = std::fs::read_to_string(dir.join("gps.txt")).unwrap();
        let flight = s.read_with(cx, |s, _| s.open.as_ref().expect("the log is open").flight.clone());
        pilot::gps::make(&flight.log, &bytes, "run.csv", &text, "gps.txt", "").unwrap();
        eprintln!("MEASURED pilot: the work of one GPS report is {} ms", from.elapsed().as_millis());
        s.read_with(cx, |s, _| {
            let words = |r: &[quarter_report::Verdict]| r.iter().map(|v| v.answer.word()).collect::<Vec<_>>();
            assert!(matches!(&s.gps, Some(crate::gps::Gps::Checked { rows, .. }) if words(rows) == ["PASS", "PASS"]));
            assert!(matches!(&s.track, Some(crate::track::Track::Checked { rows, .. }) if words(rows) == ["PASS"]));
            assert!(matches!(&s.vibes, Some(crate::vibes::Vibes::Checked { rows, .. }) if words(rows) == ["PASS"]));
            assert!(matches!(&s.steps, Some(crate::steps::Steps::Checked { .. })) && matches!(&s.sensors, Some(crate::sensors::Sensors::Checked { .. })));
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(all.iter().all(|a| a.1 <= 100), "a check held the window for more than 100 ms: {all:?}");
    }
}

/// The checks and reports as jobs: what changed on the disk blocks the report, and what was stopped is Not checked.
#[cfg(test)]
mod job_tests {
    use super::*;
    use crate::gps::Gps;

    const LIMITS: &str = "Receiver: GPS | satellites = sats | fix = fix\nSpan: whole record\nSatellites >= 8\n";

    /// A window with a small log open and its GPS checked. The folder, the log, and where the report goes.
    fn checked<'a>(cx: &'a mut gpui::TestAppContext, name: &str) -> (Entity<Pilot>, PathBuf, PathBuf, PathBuf, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-job-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("run.csv");
        std::fs::write(&log, (0..=50).fold("time,sats,fix\n".to_string(), |a, i| a + &format!("{},12,3\n", f64::from(i) / 5.))).unwrap();
        std::fs::write(dir.join("gps.txt"), LIMITS).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.gps, Some(Gps::Checked { rows, .. }) if rows[0].answer.word() == "PASS")));
        let to = dir.join("run.gps.html");
        (s, dir, log, to, cx)
    }

    /// Presses Save report and chooses the name. What the window says then.
    fn save(s: &Entity<Pilot>, to: &Path, cx: &mut gpui::VisualTestContext) -> (String, bool) {
        s.update(cx, |s, cx| s.save_gps_report(cx));
        cx.run_until_parked();
        let to = to.to_path_buf();
        cx.simulate_new_path_selection(move |_| Some(to));
        cx.run_until_parked();
        s.read_with(cx, |s, _| s.notice.clone()).expect("a message")
    }

    /// The report was made of the flight in memory, with the sum of whatever log lay on the disk: the PASS of one file beside
    /// the sum of another.
    #[gpui::test]
    fn a_log_or_a_check_file_that_changed_blocks_the_report(cx: &mut gpui::TestAppContext) {
        let (s, dir, log, to, cx) = checked(cx, "changed");
        let was = std::fs::read_to_string(&log).unwrap();
        // One sample, and the file is as long as before.
        std::fs::write(&log, was.replacen(",12,3", ",02,3", 1)).unwrap();
        let said = save(&s, &to, cx);
        assert!(!said.1 && said.0.contains("run.csv changed") && said.0.contains("No file was written"), "{said:?}");
        assert!(!to.exists());
        std::fs::write(&log, was).unwrap();
        std::fs::write(dir.join("gps.txt"), LIMITS.replace(">= 8", ">= 9")).unwrap();
        let said = save(&s, &to, cx);
        assert!(!said.1 && said.0.contains("gps.txt changed"), "{said:?}");
        assert!(!to.exists());
        // Checked again, it is the file on the screen, and its report has the sum of the log.
        s.update(cx, |s, cx| s.load_gps(cx));
        cx.run_until_parked();
        let said = save(&s, &to, cx);
        assert!(said.1, "{said:?}");
        assert!(std::fs::read_to_string(&to).unwrap().contains(&quarter_report::sha256(&std::fs::read(&log).unwrap())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The window comes to the front after the check file was changed: the PASS of the old file does not stay.
    #[gpui::test]
    fn a_changed_check_file_is_checked_again(cx: &mut gpui::TestAppContext) {
        let (s, dir, _, _, cx) = checked(cx, "woken");
        std::fs::write(dir.join("gps.txt"), LIMITS.replace(">= 8", ">= 13")).unwrap();
        s.update(cx, |s, cx| s.wake_checks(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.gps, Some(Gps::Checked { rows, .. }) if rows[0].answer.word() == "FAIL")));
        std::fs::remove_file(dir.join("gps.txt")).unwrap();
        s.update(cx, |s, cx| s.wake_checks(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(s.gps, Some(Gps::Missing(_)))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn what_was_stopped_is_not_checked_and_writes_nothing(cx: &mut gpui::TestAppContext) {
        let (s, dir, _, to, cx) = checked(cx, "stopped");
        s.update(cx, |s, cx| {
            s.load_gps(cx);
            assert!(matches!(s.gps, Some(Gps::Reading)), "the old result is not shown while it is checked again");
            s.stop_gps(cx);
        });
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| matches!(&s.gps, Some(Gps::Refused(w)) if w.starts_with("Not checked"))));
        s.update(cx, |s, cx| s.save_gps_report(cx));
        cx.run_until_parked();
        let name = to.clone();
        cx.simulate_new_path_selection(move |_| Some(name));
        // One step at a time, until the job is there and has not run to its end.
        let mut there = false;
        for _ in 0..1000 {
            there = s.read_with(cx, |s, _| s.saving.is_some());
            if there || !cx.executor().tick() {
                break;
            }
        }
        assert!(there, "saving is a job");
        s.update(cx, |s, cx| s.stop_saving(cx));
        cx.run_until_parked();
        let said = s.read_with(cx, |s, _| s.notice.clone()).expect("a message");
        assert_eq!(said, ("Stopped. No file was written.".to_string(), false));
        assert!(!to.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The tabs and what is written out of a flight read no log on the window's thread.
    #[test]
    fn no_log_is_read_in_a_click() {
        for (name, src) in [("gps.rs", include_str!("gps.rs")), ("steps.rs", include_str!("steps.rs")), ("vibes.rs", include_str!("vibes.rs")), ("track.rs", include_str!("track.rs")), ("sensors.rs", include_str!("sensors.rs"))] {
            assert!(!src.contains("fs::read") && src.contains("run(self, |s| &mut s.checks["), "{name}: read outside a job");
        }
    }
}

#[cfg(test)]
mod row_tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pilot-rows-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Row 6: a signal is found by a part of its name and drawn, the next finding is jumped to in the order of time, and the
    /// whole flight is shown again.
    #[gpui::test]
    fn row_6_a_signal_is_found_and_plotted_and_the_next_finding_is_jumped_to(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_sample(&SAMPLES[1], cx));
        cx.run_until_parked();
        // Typed as a person types it: the list has what fits, with all of the words in any order.
        s.update(cx, |s, cx| s.find.update(cx, |i, cx| i.set_by_automation("voltage batt", cx)));
        cx.run_until_parked();
        let found = |s: &Pilot| s.rows.iter().filter_map(|r| match r { Row::Signal { whole, .. } => Some(whole.clone()), Row::Topic(..) => None }).collect::<Vec<_>>();
        assert_eq!(s.read_with(cx, |s, _| found(s)), ["battery_status.voltage_v"]);
        s.update(cx, |s, cx| s.toggle("battery_status.voltage_v", cx));
        s.update(cx, |s, cx| s.toggle("battery_status.current_a", cx));
        s.read_with(cx, |s, cx| {
            let (log, h) = (&s.open.as_ref().unwrap().flight.log, s.chart.read(cx));
            assert_eq!(h.curves.iter().map(|c| c.name.to_string()).collect::<Vec<_>>(), ["battery_status.voltage_v", "battery_status.current_a"]);
            // The curve is the signal of the log, sample by sample.
            assert_eq!((&*h.curves[0].x, &*h.curves[0].y), (&log.signals["battery_status.voltage_v"].t, &log.signals["battery_status.voltage_v"].v));
        });
        s.update(cx, |s, cx| s.toggle("battery_status.current_a", cx));
        assert_eq!(s.read_with(cx, |s, cx| s.chart.read(cx).curves.len()), 1, "a second click takes it away");
        // Next finding: each time later, and from the last one back to the first.
        let mut times: Vec<f64> = s.read_with(cx, |s, _| s.open.as_ref().unwrap().flight.looks.iter().filter_map(|l| l.at).collect());
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| *a <= *b + 0.01);
        assert!(times.len() >= 2, "{times:?}");
        s.update(cx, |s, cx| s.chart.update(cx, |h, _| h.cursors.clear()));
        for want in times.iter().chain(times.first()) {
            cx.update(|w, cx| s.update(cx, |s, cx| s.command("view.next", w, cx)));
            assert_eq!(s.read_with(cx, |s, cx| s.chart.read(cx).cursors.clone()), [*want]);
            let (a, b) = s.read_with(cx, |s, cx| s.chart.read(cx).range());
            assert!(a <= *want && *want <= b, "{want} is outside {a} to {b}");
        }
        cx.update(|w, cx| s.update(cx, |s, cx| s.command("view.fit", w, cx)));
        let ((a, b), end) = s.read_with(cx, |s, cx| (s.chart.read(cx).range(), s.open.as_ref().unwrap().flight.end()));
        assert!(b - a > 0.9 * end, "the whole flight: {a} to {b} of {end}");
    }

    /// A cursor of the spectrum is in Hz: it is not carried to the curves over time, where a note would be put at it.
    #[gpui::test]
    fn no_frequency_is_taken_for_a_moment(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_sample(&SAMPLES[1], cx));
        s.update(cx, |s, cx| s.show_view("Spectrum", cx));
        s.update(cx, |s, cx| {
            s.chart.update(cx, |h, _| h.cursors = vec![7.]);
            s.toggle("battery_status.voltage_v", cx);
        });
        s.read_with(cx, |s, cx| {
            let h = s.chart.read(cx);
            assert!(h.axis.as_ref() == "time" && h.cursors.is_empty(), "{:?}", h.cursors);
        });
        // A moment picked from the list leaves the spectrum for curves over time.
        s.update(cx, |s, cx| s.show_view("Spectrum", cx));
        s.update(cx, |s, cx| s.go_to(Some(12.), &[], cx));
        s.read_with(cx, |s, cx| {
            let h = s.chart.read(cx);
            assert!(s.view != Some("Spectrum") && h.axis.as_ref() == "time", "{:?}", s.view);
            assert_eq!(h.cursors, [12.]);
        });
    }

    #[gpui::test]
    fn a_new_flight_has_no_cursor_of_the_one_before(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_sample(&SAMPLES[0], cx));
        s.update(cx, |s, cx| s.chart.update(cx, |h, _| h.cursors = vec![7.]));
        s.update(cx, |s, cx| s.open_sample(&SAMPLES[1], cx));
        assert!(s.read_with(cx, |s, cx| s.chart.read(cx).cursors.is_empty()));
    }

    /// Row 25: a note is typed at the moment of the cursor, stands on the curves and in the findings, and is there when the log
    /// is opened again. The log itself is not changed.
    #[gpui::test]
    fn row_25_a_note_is_kept_at_a_time_of_the_plot(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("notes");
        let log = dir.join("a.ulg");
        let bytes = pilot::sample::flight(6.5, 18., false);
        std::fs::write(&log, &bytes).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        let write = |s: &mut Pilot, text: &str, cx: &mut Context<Pilot>| {
            s.note.update(cx, |i, cx| i.set(text, cx));
            // Enter in the box.
            s.note.update(cx, |_, cx| cx.emit(InputEvent::Enter { shift: false }));
        };
        // Without a moment there is no place for it, and what was typed stays.
        s.update(cx, |s, cx| { s.chart.update(cx, |h, _| h.cursors.clear()); write(s, "gust from the left", cx) });
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, cx| (s.notes.len(), s.note.read(cx).text().to_string())), (0, "gust from the left".to_string()));
        for (at, text) in [(42.5, "gust from the left"), (12.25, "pilot changed the mode")] {
            s.update(cx, |s, cx| { s.chart.update(cx, |h, _| h.cursors = vec![at]); write(s, text, cx) });
            cx.run_until_parked();
        }
        let both = vec![(12.25, "pilot changed the mode".to_string()), (42.5, "gust from the left".to_string())];
        let has = |s: &Pilot| s.notes.iter().map(|n| (n.t, n.text.clone())).collect::<Vec<_>>();
        assert_eq!(s.read_with(cx, |s, _| has(s)), both);
        assert_eq!(s.read_with(cx, |s, _| s.note_marks()), [12.25, 42.5], "the marks above the curves");
        // A fresh window reads them from the file beside the log.
        let (t, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        t.update(cx, |s, cx| s.read(log.clone(), cx));
        cx.run_until_parked();
        assert_eq!(t.read_with(cx, |s, _| has(s)), both);
        assert_eq!(std::fs::read(&log).unwrap(), bytes, "the log is as it was");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Row 72: a part and an assembly from a CAD program are opened in the window, with their bodies and their size. A file
    /// that is damaged shows no part.
    #[gpui::test]
    fn row_72_a_part_and_an_assembly_are_opened_in_three_dimensions(cx: &mut gpui::TestAppContext) {
        use quarter_solid::make::{one, tube};
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = folder("parts");
        // A tube of 100 x 40 mm as STL, and as OBJ an assembly of two tubes, one 20 mm behind the other.
        let shape = one("tube", tube(0., 100., 20., 18., 48));
        std::fs::write(dir.join("tube.stl"), quarter_solid::make::stl(&shape, "tube")).unwrap();
        let mut obj = String::new();
        let mut from = 1;
        for (name, x) in [("front", 0f32), ("back", 120.)] {
            obj += &format!("o {name}\n");
            shape.model.points.iter().for_each(|p| obj += &format!("v {} {} {}\n", p[0] + x, p[1], p[2]));
            shape.model.faces.iter().for_each(|f| obj += &format!("f {} {} {}\n", f[0] + from, f[1] + from, f[2] + from));
            from += shape.model.points.len() as u32;
        }
        std::fs::write(dir.join("two.obj"), obj).unwrap();
        std::fs::write(dir.join("stands.step"), include_bytes!("../../../crates/solid/tests/step/stands.step")).unwrap();
        std::fs::write(dir.join("bad.stl"), [0u8; 90]).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        for (name, bodies, long) in [("tube.stl", 1, Some(100.)), ("two.obj", 2, Some(220.)), ("stands.step", 0, None)] {
            s.update(cx, |s, cx| s.read(dir.join(name), cx));
            cx.run_until_parked();
            s.read_with(cx, |s, cx| {
                let (title, page, _) = s.part.as_ref().unwrap_or_else(|| panic!("{name} is not open: {:?}", s.notice));
                assert!(title == name && !s.home && !page.read(cx).reading(), "{name}");
                let view = page.read(cx).view.read(cx);
                assert_eq!(view.layers.len(), 1, "{name} is drawn");
                let m = &view.layers[0].shape;
                assert!(!m.model.faces.is_empty(), "{name}");
                // How many the assembly of OpenCASCADE has is its own matter: more than one.
                assert!(if bodies == 0 { m.model.bodies.len() > 1 } else { m.model.bodies.len() == bodies }, "{name}: {} bodies", m.model.bodies.len());
                // The longest side, whatever way the part lies.
                assert!(long.is_none_or(|l: f32| (m.sides().into_iter().fold(0., f32::max) - l).abs() < 0.01), "{name}: {:?}", m.sides());
            });
        }
        s.update(cx, |s, cx| s.read(dir.join("bad.stl"), cx));
        cx.run_until_parked();
        s.read_with(cx, |s, cx| {
            let page = s.part.as_ref().unwrap().1.read(cx);
            assert!(!page.reading() && page.view.read(cx).layers.is_empty(), "nothing is drawn of a damaged file");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
