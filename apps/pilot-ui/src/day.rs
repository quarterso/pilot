//! The flights of a test day: the limits at the left, the answers at the right, the curve of the one that is picked under
//! them, and one press for the report page or the Excel table. `pilot::day` does the work.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Context, Div, Entity, FontWeight, PathPromptOptions, Role, SharedString, canvas, div, fill, point, prelude::*, px, relative};
use pilot::day::{self, Answer, Day, File, LIMITS, Numbers};
use pilot::flight::clock;
use pilot::day_out;
use pilot::day_rows::{Row, Show};
use pilot::kept as result;
use pilot::signoff;
use quarter_kit::FollowsFocus;
use quarter_kit::area::{Area, AreaEvent, Offer, Tongue};
use quarter_kit::chart::{Chart, Curve, INKS};
use quarter_kit::disk::OnDisk;
use quarter_kit::drafts::{Work, said};
use quarter_kit::input::Input;
use quarter_kit::report::{As, keep, keep_if};
use quarter_kit::{Kind, button, c, icon, message, small_title};
use quarter_report::Report;

use crate::earlier::Before;
use crate::fresh::{Basis, DayWatch, not_the_one_shown, withhold};
use crate::kept::Loss;
use crate::state::Pilot;

const HINT: &str = "Roll -30..30 deg\nAltitude max <= 120 m\nBattery voltage >= 14 V\nVibration <= 30 m/s2";
/// More lines than this are in the report and the table, not on the screen.
pub(crate) const MOST: usize = 400;

/// The two tabs under the flight that is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Curve,
    Since,
}

/// The two lists of a folder: a row for each flight, or a row for each check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Flights,
    Checks,
}

pub struct Flights {
    pub folder: PathBuf,
    pub(crate) limits: Entity<Area>,
    company: Entity<Input>,
    /// Flown by, Checked by, Approved by: kept in signoff.txt beside the logs.
    signers: [Entity<Input>; 3],
    /// The names that the boxes were given from the file.
    named: [String; 3],
    /// What a person wants done before the next flight, and what the box was given from the same file.
    next: Entity<Input>,
    stepped: String,
    /// Nothing while the folder is looked through.
    pub day: Option<Day>,
    /// Logs that are read, and all of this round.
    done: usize,
    all: usize,
    /// The limits as they stand, with the lines that could not be read.
    pub(crate) written: day::Written,
    /// Logs with a signal that the limits ask for and that was not kept. Worked out when one of both changes, because it
    /// takes long with many logs.
    again: Vec<usize>,
    /// The file of the limits as it was read or written last. None when there was none.
    disk: Option<OnDisk>,
    saved: String,
    /// The text of a limits.txt that went. While the box still holds it nobody typed, so other limits that come later are read.
    gone: Option<String>,
    /// The flight, its channel, and the moment to go to.
    pub(crate) picked: Option<(usize, usize, Option<f64>)>,
    /// The person picked it. Until then the first of the list is shown, whichever that is by now.
    pub(crate) chosen: bool,
    /// Which list is in front, and which flights it shows.
    pub list: List,
    pub show: Show,
    /// A row for each flight, the worst first. Worked out when the limits or a log changes, and not when the page is drawn.
    pub rows: Vec<Row>,
    /// The flight whose row is marked. It is also the picked one, but for a log that was not read: that one has no curve.
    pub(crate) row: Option<usize>,
    /// Where the list of flights is scrolled to. It stays while a flight is open.
    pub(crate) scroll: gpui::ScrollHandle,
    /// The days before this one: their limits, and their flights that the picked one is compared with.
    pub(crate) before: Before,
    /// Of this page, and of the newest change in the limits.
    pub(crate) run: usize,
    typed: usize,
    pub asked: bool,
    /// The logs as they were when the folder was looked through, and whether the folder has others or changed ones since.
    pub(crate) stamps: Stamps,
    pub(crate) moved: bool,
    /// What the clock saw of the folder and of limits.txt.
    pub(crate) fresh: DayWatch,
    /// Which tab of the picked flight is in front.
    pub tab: Tab,
    /// What changed since the last good flight before the picked one. Worked out when the pick, the limits or a log changes,
    /// and not when the page is drawn.
    pub since: Option<pilot::since::Since>,
    /// The kept result beside the logs, or why it was not read, with its file.
    kept: Option<(Option<OnDisk>, Result<result::Kept, String>)>,
    /// What of it still counts. Worked out when every log is read, and when the limits change.
    pub still: Option<result::Still>,
    /// The check whose review is open, and the reason that is typed for it.
    pub(crate) reviewing: Option<pilot::marks::Key>,
    pub(crate) reason: Entity<Input>,
    /// The text on how limits are written is open.
    help: bool,
    /// Where the box of the limits and the column around it are scrolled to, and the text of the box before the last key.
    box_scroll: gpui::ScrollHandle,
    column: gpui::ScrollHandle,
    shown: String,
}

/// The height of one line of the limits, and the room below the last one for the bar of a line that is longer than the box.
const LINE: f32 = 20.;
const BELOW: f32 = 12.;
/// The least height of the box: six lines and that bar, with a little room.
const BOX: f32 = 136.;

/// The line, from 0, where a change of the text ends: there the cursor is.
fn changed_line(old: &str, new: &str) -> usize {
    let same = old.bytes().rev().zip(new.bytes().rev()).take_while(|(a, b)| a == b).count();
    new.as_bytes()[..new.len() - same].iter().filter(|b| **b == b'\n').count()
}

/// How far down a box of this height is scrolled so that this line is seen. It moves no more than it has to.
fn line_in_view(line: usize, now: f32, high: f32) -> f32 {
    let top = line as f32 * LINE;
    if top < now { top } else { now.max(top + LINE + BELOW - high) }
}

/// Whether a person typed what is in the box: it is neither the text of the file nor that of the file that went.
fn by_hand(text: &str, saved: &str, gone: Option<&str>) -> bool {
    text != saved && gone != Some(text)
}

/// How long each log is and when it was written last, by its name in the folder.
pub(crate) type Stamps = BTreeMap<String, (u64, Option<std::time::SystemTime>)>;

pub(crate) fn stamps(logs: &[(PathBuf, String)]) -> Stamps {
    let of = |p: &Path| std::fs::metadata(p).map_or((0, None), |m| (m.len(), m.modified().ok()));
    logs.iter().map(|(p, name)| {
        let mut all = of(p);
        // A part of such a recording can lie in a second file, also in one that a copy brings later. An empty one has nothing.
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("db3")) {
            for (size, time) in pilot::log::seconds(p).iter().map(|f| of(f)).filter(|s| s.0 > 0) {
                all = (all.0 + size, all.1.max(time));
            }
        }
        (name.clone(), all)
    }).collect()
}

pub(crate) const MOVED: &str = "Logs were added to this folder, taken out of it or changed since it was read. They are read again once they stop changing.";

/// The names and the next step as they are now. None when there is no such file yet, and an error is a sentence.
fn signoff_in(file: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {e}. Nothing was written.", file.display())),
    }
}

/// Reads the kept result of a folder. None when there is none.
fn kept_in(folder: &Path) -> Option<(Option<OnDisk>, Result<result::Kept, String>)> {
    match OnDisk::read(&folder.join(result::FILE)) {
        Ok((d, t)) => Some((Some(d), result::read(&t))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some((None, Err(e.to_string()))),
    }
}

impl Flights {
    pub fn dress(&self, t: &quarter_shell::theme::Theme, cx: &mut Context<Pilot>) {
        self.limits.update(cx, |i, _| i.theme = t.clone());
        self.company.update(cx, |i, _| i.theme = t.clone());
        self.signers.iter().chain([&self.next, &self.reason]).for_each(|s| { s.update(cx, |i, _| i.theme = t.clone()); });
    }

    /// A next step was typed and is in no file yet.
    pub fn step_typed(&self, cx: &gpui::App) -> bool {
        self.next.read(cx).text().trim() != self.stepped
    }

    /// A name under the report was typed and is in no file yet.
    fn names_typed(&self, cx: &gpui::App) -> bool {
        self.signers.iter().zip(&self.named).any(|(i, n)| i.read(cx).text().trim() != n.as_str())
    }

    /// What would be lost if this page went now.
    pub fn loss(&self, cx: &gpui::App) -> Option<Loss> {
        let typed = Loss::of(self.dirty(cx).then_some(Loss::Limits), self.step_typed(cx).then_some(Loss::Step));
        Loss::of(typed, self.names_typed(cx).then_some(Loss::Names))
    }

    /// The next step to write, from the box and from signoff.txt as it is now. A box that nobody typed in shows the file. When
    /// somebody else wrote another one meanwhile, that is said once and nothing is written: the next try writes the one typed here.
    fn step(&mut self, file: Option<&str>, cx: &mut Context<Pilot>) -> Result<String, String> {
        let theirs = file.map_or_else(|| self.stepped.clone(), signoff::next_step);
        let typed = self.next.read(cx).text().trim().to_string();
        if typed == self.stepped {
            self.step_is(&theirs, cx);
            return Ok(theirs);
        }
        if theirs != self.stepped && theirs != typed {
            let said = if theirs.is_empty() {
                format!("Somebody else took the next step out of {}. Nothing was written. Save again to write yours.", signoff::FILE)
            } else {
                format!("{} has another next step now: \"{theirs}\". Nothing was written. Save again to replace it with yours.", signoff::FILE)
            };
            self.stepped = theirs;
            return Err(said);
        }
        Ok(typed.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// This next step is in the file, so the box shows it.
    fn step_is(&mut self, next: &str, cx: &mut Context<Pilot>) {
        if self.next.read(cx).text().trim() != next {
            self.next.update(cx, |i, cx| i.set(next, cx));
        }
        self.stepped = next.into();
    }

    pub fn dirty(&self, cx: &gpui::App) -> bool {
        self.limits.read(cx).text() != self.saved
    }

    /// The answers are about limits that a person typed here, whatever the file says. Not the same as [`Self::dirty`]: the text
    /// of a file that went is in no file, and nobody typed it.
    fn typed_here(&self, cx: &gpui::App) -> bool {
        by_hand(self.limits.read(cx).text(), &self.saved, self.gone.as_deref())
    }

    /// The last look before something is written about this day. None when all is as it was read, or else why nothing is.
    fn old(&mut self, cx: &gpui::App) -> Option<String> {
        if !self.typed_here(cx) && let Err(e) = self.fresh.limits.stands() {
            return Some(format!("{e}."));
        }
        if let Some(d) = &self.day {
            let logs: Vec<_> = d.files.iter().map(|f| (f.path.clone(), f.name.clone())).collect();
            self.moved |= stamps(&logs).iter().any(|(n, s)| self.stamps.get(n).is_some_and(|was| was != s));
        }
        self.moved.then(|| MOVED.to_string())
    }

    /// The limits that a person typed and did not save, to be kept for a crash. The text of a file that went is not among them:
    /// at the next start it would count as typed, and the logs would pass against it whatever a new file says.
    pub fn unsaved(&self, cx: &gpui::App) -> Option<Work> {
        self.typed_here(cx).then(|| Work { file: self.folder.join(LIMITS), text: self.limits.read(cx).text().to_string(), was: self.saved.clone() })
    }

    /// The same for the next step, under the name of the file that it goes into. The names are not kept: a name under a page is
    /// typed by a person each time.
    pub fn step_unsaved(&self, cx: &gpui::App) -> Option<Work> {
        self.step_typed(cx).then(|| Work { file: self.folder.join(signoff::FILE), text: self.next.read(cx).text().trim().to_string(), was: self.stepped.clone() })
    }

    /// There is a limits.txt in the folder, as far as this page knows.
    pub(crate) fn on_disk(&self) -> bool {
        self.disk.is_some()
    }

    pub fn title(&self) -> String {
        self.folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Not every answer is there yet.
    pub(crate) fn reading(&self) -> bool {
        self.day.is_none() || self.done < self.all || !self.again.is_empty()
    }

    /// The sign beside the result of the day: "x", "alert" or "check". None while nothing was held against a limit.
    pub(crate) fn mark(&self, d: &Day) -> &'static str {
        // A flight with a problem that no limit asked about is never under a green mark.
        let problems = self.rows.iter().any(|r| r.problems > 0);
        if d.limits.all.is_empty() && self.written.bad.is_empty() && !problems || self.reading() {
            ""
        } else if d.crossed() > 0 {
            "x"
        } else if d.open() + d.refused() + d.skipped.len() + self.written.bad.len() > 0 || problems || self.moved {
            "alert"
        } else if d.verdicts.is_empty() {
            // Trends without a rule stand among the limits, and nothing passed.
            ""
        } else {
            "check"
        }
    }
}

impl Pilot {
    pub fn ask_day(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Open".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await
                && let Some(d) = p.into_iter().next()
            {
                this.update(cx, |s, cx| s.open_day(d, cx)).ok();
            }
        })
        .detach();
    }

    pub fn open_day(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let again = folder.clone();
        if !self.may_go_then(cx, move |s, cx| s.open_day(again, cx)) { return }
        let file = folder.join(LIMITS);
        let seen = Basis::of([&file]);
        let (disk, text) = match OnDisk::read(&file) {
            Ok((d, t)) => (Some(d), t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, String::new()),
            // Saving would write over limits that nobody saw.
            Err(e) => return self.say(format!("Could not read {}: {e}.", file.display()), false, cx),
        };
        let theme = self.theme.clone();
        let limits = cx.new(|cx| Area::new(&text, HINT, Tongue::Plain, theme.clone(), cx));
        // Limits typed here last time and not saved.
        let mut disk = disk;
        let back = self.drafts.find(&file, &text);
        if let Some(found) = &back {
            limits.update(cx, |a, cx| a.set(&found.text, cx));
            if found.moved_on && let Some(d) = &mut disk {
                d.behind();
            }
        }
        cx.subscribe(&limits, |s: &mut Self, _, e, cx| {
            if matches!(e, AreaEvent::Changed | AreaEvent::Run) {
                s.follow_typing(cx);
                s.limits_changed(cx);
            }
        })
        .detach();
        let company = self.company.clone();
        let sign = std::fs::read_to_string(folder.join(signoff::FILE)).unwrap_or_default();
        let (kept, stepped) = (signoff::read(&sign), signoff::next_step(&sign));
        let signers = std::array::from_fn(|i| {
            let (theme, name) = (theme.clone(), kept[i].0.clone());
            cx.new(|cx| {
                let mut input = Input::new(signoff::ROLES[i], theme, cx);
                input.set(&name, cx);
                input
            })
        });
        // A next step typed here last time and not saved.
        let step_back = self.drafts.find(&folder.join(signoff::FILE), &stepped);
        let next = cx.new(|cx| {
            let mut input = Input::new(signoff::NEXT, theme.clone(), cx);
            input.set(step_back.as_ref().map_or(stepped.as_str(), |found| found.text.as_str()), cx);
            input
        });
        // The file has another step by now, and nobody saw it yet. No step is a line break, so the first save says it and writes nothing.
        let stepped = if step_back.as_ref().is_some_and(|found| found.moved_on) { "\n".to_string() } else { stepped };
        let reason = cx.new(|cx| Input::new("Reason", theme.clone(), cx));
        self.page_changes();
        self.looking = None;
        let run = self.ticket;
        self.remember(&folder);
        (self.home, self.open, self.other, self.rocket, self.plane, self.check, self.book, self.part, self.notice) = (false, None, None, None, None, None, None, None, None);
        let written = day::written(back.as_ref().map_or(text.as_str(), |found| found.text.as_str()));
        let whole = written.whole;
        let shown = limits.read(cx).text().to_string();
        self.day = Some(Flights { folder: folder.clone(), limits, company, signers, named: std::array::from_fn(|i| kept[i].0.clone()), next, stepped, day: None, done: 0, all: 0, written, again: vec![], disk, saved: text, gone: None, picked: None, chosen: false, list: List::Flights, show: Show::All, rows: vec![], row: None, scroll: gpui::ScrollHandle::new(), before: Before::default(), run, typed: 0, asked: false, stamps: Stamps::new(), moved: false, fresh: DayWatch::of(seen), tab: Tab::Curve, since: None, kept: kept_in(&folder), still: None, reviewing: None, reason, help: false, box_scroll: gpui::ScrollHandle::new(), column: gpui::ScrollHandle::new(), shown });
        let told: Vec<(String, bool)> = [(back, LIMITS), (step_back, "the next step")].into_iter().filter_map(|(found, what)| Some(said(what, found?.moved_on))).collect();
        if !told.is_empty() {
            let words: Vec<&str> = told.iter().map(|t| t.0.as_str()).collect();
            self.say(words.join(" "), told.iter().all(|t| t.1), cx);
        }
        self.find_places(&folder, run, cx);
        let dir = folder.clone();
        let list = cx.background_spawn(async move { day::list(&dir).map(|l| (stamps(&l.logs), l)) });
        cx.spawn(async move |this, cx| {
            let l = list.await;
            this.update(cx, |s, cx| {
                // Another folder may have been opened since.
                let Some(k) = s.day.as_mut().filter(|k| k.run == run) else { return };
                match l {
                    Ok((seen, mut l)) => {
                        k.stamps = seen;
                        k.day = Some(Day::new(&folder, &mut l, whole));
                        let opened = k.before.dropped.then(|| format!("Opened {} with its {} {}.", k.title(), l.logs.len(), if l.logs.len() == 1 { "log" } else { "logs" }));
                        s.read_logs(l.logs.into_iter().map(|(p, n)| (None, p, n)).collect(), cx);
                        // What the page has to say itself, such as limits that were brought back, comes first.
                        if let Some(opened) = opened.filter(|_| s.notice.is_none()) {
                            s.say(opened, true, cx);
                        }
                    }
                    // Limits and a next step that were typed while the folder was searched, or last time, stay with the page.
                    Err(e) if k.dirty(cx) || k.step_typed(cx) => {
                        k.day = Some(Day::new(&folder, &mut Default::default(), whole));
                        s.say(format!("{e}."), false, cx);
                    }
                    Err(e) => {
                        (s.day, s.home) = (None, true);
                        s.say(format!("{e}."), false, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads these logs one after the other, away from the window, and shows each as soon as it is there. One at a time,
    /// because a long log fills a lot of memory while it is read.
    pub(crate) fn read_logs(&mut self, logs: Vec<(Option<usize>, PathBuf, String)>, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        (k.done, k.all) = (0, logs.len());
        let run = k.run;
        cx.spawn(async move |this, cx| {
            for (at, path, name) in logs {
                let Ok(Some((ask, whole))) = this.update(cx, |s, _| {
                    let k = s.day.as_ref().filter(|k| k.run == run)?;
                    let ask = day::asked(&k.written.limits);
                    Some((ask, k.day.as_ref()?.whole))
                }) else {
                    return;
                };
                let read: (File, Vec<Option<Numbers>>) = cx.background_spawn(async move {
                    let f = day::open(&path, &name, &ask);
                    let n = f.numbers(whole);
                    (f, n)
                }).await;
                let there = this.update(cx, |s, cx| {
                    let Some(k) = s.day.as_mut().filter(|k| k.run == run) else { return false };
                    k.done += 1;
                    if let Some(d) = &mut k.day {
                        d.put(at, read.0, (read.1, whole));
                    }
                    s.judge_day(cx);
                    true
                });
                if !there.unwrap_or(false) {
                    return;
                }
            }
            // A limit that came while they were read may ask for more.
            this.update(cx, |s, cx| if s.day.as_ref().is_some_and(|k| k.run == run) {
                s.offer_signals(cx);
                s.read_more(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads again the logs that have a signal which nobody asked for before.
    pub(crate) fn read_more(&mut self, cx: &mut Context<Self>) {
        let Some(k) = self.day.as_ref().filter(|k| k.done == k.all) else { return };
        let Some(d) = &k.day else { return };
        let again: Vec<_> = k.again.iter().copied().map(|i| (Some(i), d.files[i].path.clone(), d.files[i].name.clone())).collect();
        if !again.is_empty() {
            self.read_logs(again, cx);
        }
    }

    pub(crate) fn limits_changed(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        k.shown = k.limits.read(cx).text().to_string();
        k.typed += 1;
        k.asked = false;
        // What was typed is taken back, and the file is another one by now: it is read at the next look.
        if k.fresh.limits.why.is_some() && !k.typed_here(cx) {
            k.fresh.limits.again = true;
        }
        let (run, typed) = (k.run, k.typed);
        self.judge_day(cx);
        // Not with every key: somebody may still be typing the name.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
            this.update(cx, |s, cx| if s.day.as_ref().is_some_and(|k| k.run == run && k.typed == typed) { s.read_more(cx) }).ok();
        })
        .detach();
    }

    /// Keeps the line that is typed in view, in a text that is longer than its box.
    fn follow_typing(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let text = k.limits.read(cx).text();
        let (seen, now) = (k.box_scroll.bounds(), k.box_scroll.offset());
        if text == k.shown || seen.size.height <= px(0.) {
            return;
        }
        let to = line_in_view(changed_line(&k.shown, text), -f32::from(now.y), f32::from(seen.size.height));
        k.box_scroll.set_offset(point(now.x, px(-to)));
        // The box itself can be scrolled away with the column around it. It stands near the top of that.
        if seen.top() < k.column.bounds().top() {
            k.column.set_offset(point(px(0.), px(0.)));
        }
    }

    /// While a limit is typed, the names that the logs have are offered.
    fn offer_signals(&mut self, cx: &mut Context<Self>) {
        let Some((k, d)) = self.day.as_ref().and_then(|k| Some((k, k.day.as_ref()?))) else { return };
        let names: Vec<String> = d.files.iter().flat_map(|f| &f.signals).collect::<std::collections::BTreeSet<_>>().into_iter().cloned().collect();
        k.limits.clone().update(cx, |a, _| {
            a.offers = Some(Rc::new(move |text, at, asked| {
                day::offers(text, at, asked, &names).into_iter().map(|(name, about, from)| Offer { put: format!("{name} "), cursor: name.len() + 1, about: about.into(), from, name }).collect()
            }))
        });
    }

    /// Holds everything against the limits as they stand. A line that cannot be read holds nothing, and the others do.
    pub(crate) fn judge_day(&mut self, cx: &mut Context<Self>) {
        // What was read of earlier days was checked against the limits before.
        self.forget_back();
        let Some(k) = &mut self.day else { return };
        let Some(d) = &mut k.day else { return };
        k.written = day::written(k.limits.read(cx).text());
        d.hold((k.written.limits.clone(), k.written.whole));
        // Limits that are typed here are judged as they are typed, whatever the file says.
        let limits = k.fresh.limits.why.clone().filter(|_| !by_hand(k.limits.read(cx).text(), &k.saved, k.gone.as_deref()));
        withhold(d, &k.fresh.news, limits.as_deref());
        d.unread = k.written.bad.iter().map(|b| b.0).collect();
        k.again = d.to_read_again(&d.limits);
        k.rows = pilot::day_rows::rows(d);
        if !k.chosen {
            // The first row that has a curve, at its worst moment: with a failed check it is the one that the headline names.
            k.picked = k.rows.iter().find_map(|r| r.go.map(|(j, at)| (r.file, j, at))).or_else(|| day_out::first(d));
            k.row = k.picked.map(|p| p.0);
        }
        self.refresh_since();
        self.refresh_kept();
        if let Some(k) = self.day.as_mut().filter(|_| limits.is_some()) {
            // Nothing was held against it.
            k.still = None;
        }
        // Another flight may be in front, and the chart is its own then.
        if self.open.is_none() {
            self.show_channel(cx);
        }
        cx.notify();
    }

    pub(crate) fn pick_channel(&mut self, file: usize, channel: usize, at: Option<f64>, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            (k.picked, k.row, k.chosen) = (Some((file, channel, at)), Some(file), true);
        }
        self.refresh_since();
        self.show_channel(cx);
    }

    /// What of the kept result still counts. Nothing is said while logs are read: a log that is not there yet is not gone.
    fn refresh_kept(&mut self) {
        let Some(k) = &mut self.day else { return };
        k.still = match (&k.kept, &k.day) {
            (Some((_, Ok(r))), Some(d)) if !k.reading() => Some(result::still(r, d)),
            _ => None,
        };
    }

    /// The button: keeps the result as it stands. One that is there already is written over only after a question.
    pub(crate) fn ask_to_keep(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        if k.kept.is_none() {
            return self.after_a_look(cx, |s, cx| s.keep_result(cx));
        }
        let this = cx.entity().downgrade();
        quarter_kit::ask::risky(window, "Replace the kept result?", format!("{} is in this folder already. The old result is lost, unless Git or a copy has it.", result::FILE), "Replace", move |_, cx| {
            this.update(cx, |s, cx| s.after_a_look(cx, |s, cx| s.keep_result(cx))).ok();
        });
    }

    /// One more look at the whole folder, for what is written without a dialog: a log that came in since the last look of the
    /// clock counts too. The folder is looked through away from the window, and then `go` has the last word.
    fn after_a_look(&mut self, cx: &mut Context<Self>, go: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let Some(k) = &self.day else { return };
        let (run, dir) = (k.run, k.folder.clone());
        let look = cx.background_spawn(async move { day::list(&dir).map(|l| stamps(&l.logs)).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let now = look.await;
            this.update(cx, |s, cx| {
                // Another folder may be open by now.
                let Some(k) = s.day.as_mut().filter(|k| k.run == run) else { return };
                k.moved |= !k.reading() && now != k.stamps;
                go(s, cx);
            })
            .ok();
        })
        .detach();
    }

    fn keep_result(&mut self, cx: &mut Context<Self>) {
        let Some(k) = self.day.as_mut().filter(|k| k.day.is_some()) else { return };
        if let Some(n) = k.written.bad.first().map(|b| b.0) {
            return self.say(format!("Line {n} of the limits cannot be read. Correct or delete it first, so that no limit is missing from the result."), false, cx);
        }
        if k.reading() {
            return self.say("Logs are still being read. Wait until all are read, so that none is missing from the result.", false, cx);
        }
        if let Some(why) = k.old(cx) {
            return self.say(why, false, cx);
        }
        let Some(d) = &k.day else { return };
        let text = match result::keep(d) {
            Ok(r) => result::write(&r),
            Err(e) => return self.say(format!("Not kept: {e}."), false, cx),
        };
        let file = k.folder.join(result::FILE);
        let done = match &mut k.kept {
            Some((Some(disk), _)) => disk.write(&text).map_err(|e| e.to_string()),
            Some((None, Err(e))) => Err(e.clone()),
            _ => std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())).map_err(|e| e.to_string()),
        };
        // What is shown next is what the file says, also when somebody else wrote it.
        k.kept = kept_in(&k.folder);
        self.refresh_kept();
        match done {
            Ok(()) => self.say(format!("Result kept in {}.", file.display()), true, cx),
            Err(e) => self.say(format!("The result was not kept: {}.", e.trim_end_matches('.')), false, cx),
        }
    }

    /// Opens the review of a check, or closes the one that is open.
    fn review(&mut self, key: pilot::marks::Key, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        k.reviewing = if k.reviewing.as_ref().is_some_and(|r| r.same_check(&key)) { None } else { Some(key) };
        cx.notify();
    }

    /// Writes the mark of the check whose review is open, or takes it away.
    pub(crate) fn mark(&mut self, kind: Option<pilot::marks::Kind>, cx: &mut Context<Self>) {
        let by = self.who.read(cx).text().trim().to_string();
        let Some(k) = &mut self.day else { return };
        let Some(key) = k.reviewing.clone() else { return };
        if k.reading() {
            return self.say("Logs are still being read. Wait until all are read, then review the results.", false, cx);
        }
        if let Some(why) = k.old(cx) {
            return self.say(why, false, cx);
        }
        let reason = k.reason.read(cx).text().trim().to_string();
        let done = pilot::marks::save(&k.folder, &[key], kind.map(|m| (m, reason.as_str())), &by);
        // What is shown next is what the file says, also when somebody else wrote it.
        if let Some(d) = &mut k.day {
            d.review = pilot::marks::load(&k.folder);
        }
        match done {
            Ok(()) => {
                k.reviewing = None;
                k.reason.clone().update(cx, |i, cx| i.set("", cx));
                let told = format!("{} {}.", if kind.is_some() { "Mark saved in" } else { "Mark taken out of" }, k.folder.join(pilot::marks::FILE).display());
                self.say(told, true, cx);
            }
            Err(e) => self.say(format!("Not marked: {}.", e.trim_end_matches('.')), false, cx),
        }
    }

    /// The open review is of this breach from now on, or of the whole check.
    fn review_part(&mut self, key: pilot::marks::Key, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            k.reviewing = Some(key);
        }
        cx.notify();
    }

    /// The lines under a check in which a person reviews it, the whole check or one breach of it.
    fn review_box(&self, k: &Flights, d: &Day, own: &day::Verdict, cx: &Context<Self>) -> Div {
        /// More breaches of one check than this are for the command line.
        const FEW: usize = 40;
        let t = &self.theme;
        let on = k.reviewing.as_ref();
        let marked = on.is_some_and(|r| pilot::marks::marked(d, r).is_some());
        let single = pilot::marks::breaches(d, own);
        let more = single.len().saturating_sub(FEW);
        let parts: Vec<pilot::marks::Key> = if single.is_empty() { vec![] } else { std::iter::once(pilot::marks::key(d, own)).chain(single.into_iter().take(FEW)).collect() };
        let line = |i: &Entity<Input>| div().flex().items_center().h(px(30.)).px_2().rounded(px(10.)).bg(c(t.surface_hover)).child(div().flex_1().min_w_0().child(i.clone()));
        div().flex().flex_col().flex_none().gap_2().px_4().pt_1().pb_3()
            .when(!parts.is_empty(), |x| x.child(div().id("review parts").debug_selector(|| "review-parts".into()).flex().flex_wrap().flex_none().gap_2().max_h(px(130.)).overflow_y_scroll().follows_focus()
                .children(parts.into_iter().enumerate().map(|(n, key)| {
                    let label = key.breach.as_ref().map_or("The whole check".to_string(), |b| format!("Breach {n}: {b}"));
                    let icon = on.is_some_and(|r| r.same(&key)).then_some("check");
                    button(t, ("review-part", n), SharedString::from(label), icon, Kind::Quiet, cx.listener(move |s, _, _, cx| s.review_part(key.clone(), cx)))
                }))))
            .when(more > 0, |x| x.child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(format!("And {more} more breaches. pilot review marks them on the command line."))))
            .child(line(&k.reason))
            .child(line(&self.who))
            .child(div().flex().flex_wrap().gap_2()
                .child(button(t, "review-accept", "Accept", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.mark(Some(pilot::marks::Kind::Accepted), cx))))
                .child(button(t, "review-action", "Needs action", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.mark(Some(pilot::marks::Kind::Action), cx))))
                .when(marked, |d| d.child(button(t, "review-clear", "Take the mark away", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.mark(None, cx))))))
            .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(format!("Kept in {} with the date of today. A mark changes no result: an accepted FAIL stays a FAIL.", pilot::marks::FILE)))
    }

    /// What the page says of the kept result: the sentence, then each reason with the number of its checks.
    fn kept_lines(k: &Flights) -> Vec<String> {
        if let Some((_, Err(e))) = &k.kept {
            return vec![format!("{} was not used: {e}.", result::FILE)];
        }
        // It was held against the logs as they were read, and the folder has other ones now. The page says that above.
        if k.moved {
            return vec![];
        }
        let Some(s) = &k.still else { return vec![] };
        let all = result::reasons(s);
        let mut out = vec![s.sentence()];
        out.extend(all.iter().take(3).map(|(why, rows)| match rows.as_slice() {
            [(own, one)] => format!("{why}. {own}: {}.", result::change(one)),
            _ => format!("{why}. {} checks.", rows.len()),
        }));
        if all.len() > 3 {
            out.push(format!("And {} more reasons. On the command line, --kept lists all of them.", all.len() - 3));
        }
        out
    }

    /// Works out what changed since the last good flight, for the flight that is picked: in this folder, and in the earlier ones
    /// that were looked in.
    pub(crate) fn refresh_since(&mut self) {
        let Some(k) = &mut self.day else { return };
        k.since = k.picked.and_then(|(i, _, _)| k.day.as_ref().filter(|d| i < d.files.len() && d.files[i].refused.is_none()).map(|d| pilot::earlier::since(d, &k.before.looked, i)));
    }

    pub(crate) fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            k.tab = tab;
        }
        cx.notify();
    }

    /// The curve of the channel that is picked, with its limits as lines, in the chart that a single flight uses too.
    pub fn show_channel(&mut self, cx: &mut Context<Self>) {
        let Some((d, (i, j, at))) = self.day.as_ref().and_then(|k| Some((k.day.as_ref()?, k.picked?))) else { return };
        let Some(ch) = d.files.get(i).and_then(|f| f.channels.get(j)) else { return };
        let unit = ch.unit.as_deref().and_then(pilot::joined::unit).map_or("", |u| u.1);
        let curve = ch.shown(&d.files[i].spans(d.whole)).into_owned();
        let mut curves = vec![Curve { name: format!("{} {}", d.files[i].name, ch.name).into(), unit, ink: c(INKS[0]), x: Rc::new(curve.t), y: Rc::new(curve.v), run: 0, dashed: false }];
        for l in day_out::lines(d, i, j) {
            curves.push(Curve { name: "limit".into(), unit, ink: c(self.theme.removed_edge), x: Rc::new(vec![0., d.files[i].length]), y: Rc::new(vec![l, l]), run: 0, dashed: true });
        }
        self.chart.update(cx, |h, cx| {
            (h.curves, h.axis, h.axis_unit, h.log) = (curves, "time".into(), "s", false);
            h.hole = None;
            h.cursors = at.into_iter().collect();
            h.fit(cx);
            cx.notify();
        });
        cx.notify();
    }

    /// The whole flight with all its signals, at the moment that is picked. The way back leads to the day.
    pub(crate) fn open_from_day(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let Some(f) = k.row.zip(k.day.as_ref()).and_then(|(i, d)| d.files.get(i)) else { return };
        if let Some(why) = &f.refused {
            let said = format!("{} cannot be opened: {why}.", f.name);
            return self.say(said, false, cx);
        }
        // Without a curve the flight still opens, at its beginning.
        let (at, from) = k.picked.filter(|p| Some(p.0) == k.row).map_or((None, String::new()), |(_, j, at)| (at, f.channels.get(j).map(|ch| ch.from.clone()).unwrap_or_default()));
        let path = f.path.clone();
        self.work(path, cx, move |s, path, (f, sum), cx| {
            if s.day.is_none() {
                return;
            }
            // The curves that this channel is made of.
            let signals: Vec<String> = f.log.signals.keys().filter(|n| from.split([',', ' ']).any(|w| w == n.split_once(", ").map_or(n.as_str(), |(n, _)| n))).cloned().collect();
            s.before = None;
            let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            s.show(crate::state::Open { title, path: Some(path), sum: Some(sum), flight: std::sync::Arc::new(f) }, cx);
            // A note that came back belongs to its own moment, and Enter would put it at this one.
            let at = if s.note_typed(cx).is_some() { s.chart.read(cx).cursors.first().copied().or(at) } else { at };
            s.go_to(at, &signals, cx);
        });
    }

    /// Limits, a next step and names that are not saved ask once. The company name is kept by itself.
    pub fn may_leave_day(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.day.as_ref().and_then(|k| k.loss(cx));
        self.asks(loss, |s| s.day.as_mut().map(|k| &mut k.asked), cx)
    }

    /// Save on this page: the next step and the names when one was typed, and the limits.
    pub fn save_day(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let (limits, file) = (k.dirty(cx), k.folder.join(signoff::FILE));
        let typed = match (k.step_typed(cx), k.names_typed(cx)) {
            (true, true) => Some("Next step and names"),
            (true, false) => Some("Next step"),
            (false, true) => Some("Names"),
            (false, false) => None,
        };
        if typed.is_some() && let Err(e) = self.save_signoff(cx) {
            return self.say(e, false, cx);
        }
        match typed {
            Some(what) if !limits => self.say(format!("{what} saved to {}.", file.display()), true, cx),
            _ => self.save_limits(cx),
        }
    }

    /// Writes the names and the next step into signoff.txt, and gives them as they are there. Or why nothing was written.
    fn save_signoff(&mut self, cx: &mut Context<Self>) -> Result<(signoff::Names, String), String> {
        let Some(k) = &mut self.day else { return Err("The folder is not open any more. Nothing was written.".into()) };
        // The file as it is now: somebody else may have signed since the folder was opened.
        let file = k.folder.join(signoff::FILE);
        let was = signoff_in(&file)?;
        let next = k.step(was.as_deref(), cx)?;
        // The dates stay as they are in the file: they are written by hand on a printed page.
        let before: signoff::Names = was.as_deref().map_or_else(|| std::array::from_fn(|i| (k.named[i].clone(), String::new())), signoff::read);
        let names = crate::kept::signers(&k.signers, &mut k.named, &before, cx);
        // Written only when a name changed, and never an empty file where there was none. All other lines stay.
        let mut text = match &was {
            Some(t) => (names != before).then(|| signoff::with_names(t, &names)),
            None => names.iter().any(|n| !n.0.is_empty()).then(|| signoff::write(&names)),
        };
        if signoff::next_step(was.as_deref().unwrap_or_default()) != next {
            let base = text.or(was).unwrap_or_default();
            text = Some(signoff::with_next(&base, &next));
        }
        if let Some(text) = text {
            quarter_link::whole(&file, &text).map_err(|e| format!("The names and the next step were not saved to {}: {e}. Nothing was written.", file.display()))?;
        }
        k.named = std::array::from_fn(|i| names[i].0.clone());
        k.step_is(&next, cx);
        self.drafts.done(&file);
        Ok((names, next))
    }

    /// Writes the limits beside the logs. What somebody else wrote there meanwhile is not lost without a word: the second
    /// time it is written over.
    pub fn save_limits(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        let (file, text) = (k.folder.join(LIMITS), k.limits.read(cx).text().to_string());
        // An empty limits.txt would say that limits were written here, and no limits would be offered for this folder again.
        if k.disk.is_none() && text.trim().is_empty() {
            self.drafts.done(&file);
            k.saved = text;
            return self.say("There is no limit to save yet.", false, cx);
        }
        let done = match &mut k.disk {
            Some(d) => d.write(&text).map_err(|e| e.to_string()),
            None => match std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())) {
                Ok(()) => {
                    k.disk = OnDisk::read(&file).ok().map(|d| d.0);
                    Ok(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    k.disk = OnDisk::read(&file).ok().map(|d| d.0);
                    // The person wants the text in the box, also when it is that of the file that went.
                    k.gone = None;
                    Err(format!("{LIMITS} was added or changed in this folder after you opened it. Save again to overwrite it"))
                }
                Err(e) => Err(format!("Limits not saved: {e}")),
            },
        };
        match done {
            Ok(()) => {
                self.drafts.done(&file);
                (k.saved, k.gone) = (text, None);
                let old = k.fresh.limits.why.is_some();
                k.fresh.limits = Basis::of([&file]);
                if old {
                    self.judge_day(cx);
                }
                self.say(format!("Limits saved to {}.", file.display()), true, cx);
            }
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }

    /// Shows the limits as they are now, when somebody changed the file. What was typed here and not saved stays.
    pub fn wake_day(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        // A kept result may have come with a pull, and logs may have been added.
        k.kept = kept_in(&k.folder);
        if let Some(d) = &mut k.day {
            d.review = pilot::marks::load(&k.folder);
        }
        self.refresh_kept();
        self.look_at_day(true, cx);
        cx.notify();
        let Some(k) = &mut self.day else { return };
        // The names too may have been added to by somebody else. Gone, or not to be read: what is shown stays.
        if let Ok(text) = std::fs::read_to_string(k.folder.join(signoff::FILE)) {
            crate::kept::signers(&k.signers, &mut k.named, &signoff::read(&text), cx);
            // One that was typed here stays, and what somebody else wrote is said when it is saved. Said here, the next message
            // could cover it, and that save would write over theirs without a word.
            if !k.step_typed(cx) {
                k.step_is(&signoff::next_step(&text), cx);
            }
        }
        let Some(k) = &self.day else { return };
        let file = k.folder.join(LIMITS);
        if !k.disk.as_ref().map_or_else(|| file.exists(), OnDisk::changed) {
            return;
        }
        let seen = Basis::of([&file]);
        // Gone, or not to be read: the clock says so when it stays like that.
        if let Ok((disk, text)) = OnDisk::read(&file) {
            self.limits_are(disk, text, seen, cx);
        }
    }

    /// The clock found limits.txt changed and at rest, or it could not be opened before and is tried again.
    pub(crate) fn limits_again(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        let file = k.folder.join(LIMITS);
        let seen = Basis::of([&file]);
        match OnDisk::read(&file) {
            Ok((disk, text)) => self.limits_are(disk, text, seen, cx),
            // What is shown stays, and is work that is in no file now.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                k.fresh.limits = seen;
                let was = std::mem::take(&mut k.saved);
                // Only the first time: after that nothing is known of a file.
                if k.disk.take().is_some() {
                    k.gone = Some(was);
                }
                let left = k.dirty(cx);
                self.judge_day(cx);
                if left {
                    self.say(format!("{LIMITS} is no longer there. The limits that are shown here are in no file until you save them."), false, cx);
                }
            }
            Err(e) => {
                let was = k.fresh.limits.why.clone();
                k.fresh.limits.unread(LIMITS, &e);
                if k.fresh.limits.why != was {
                    self.judge_day(cx);
                }
            }
        }
    }

    /// Takes limits.txt as it is on the disk now. What was typed here and not saved stays, and that is said.
    fn limits_are(&mut self, disk: OnDisk, text: String, seen: Basis, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        k.fresh.limits = seen;
        if k.limits.read(cx).text() == text {
            let file = k.folder.join(LIMITS);
            (k.disk, k.saved, k.gone) = (Some(disk), text, None);
            self.drafts.done(&file);
            return self.judge_day(cx);
        }
        if k.typed_here(cx) {
            k.fresh.limits.why = Some(not_the_one_shown());
            return self.say(format!("{LIMITS} changed on disk after you opened it, and your changes here are not saved. Save will ask before it overwrites the file."), false, cx);
        }
        (k.disk, k.saved, k.gone) = (Some(disk), text.clone(), None);
        k.limits.clone().update(cx, |a, cx| a.load(&text, cx));
        self.limits_changed(cx);
        self.say(format!("{LIMITS} changed on disk. The new version is shown."), true, cx);
    }

    pub fn write_day(&mut self, kind: As, cx: &mut Context<Self>) {
        // A page has its last look after the dialog.
        if kind == As::Text { self.after_a_look(cx, |s, cx| s.write_signed(As::Text, cx)) } else { self.write_signed(kind, cx) }
    }

    fn write_signed(&mut self, kind: As, cx: &mut Context<Self>) {
        let Some((names, _)) = self.signed_off(cx) else { return };
        let Some((k, d)) = self.day.as_ref().and_then(|k| Some((k, k.day.as_ref()?))) else { return };
        let report = day_out::signed(d, k.company.read(cx).text().trim(), &names);
        let name = d.folder.clone();
        self.keep_names(cx);
        self.keep_day(report, kind, &name, cx);
    }

    /// Writes a page of the day, unless its logs or limits are other ones by the time the place is chosen.
    fn keep_day(&mut self, report: Report, kind: As, name: &str, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let beside = crate::state::save_beside(k.folder.parent().unwrap_or(&k.folder));
        // No dialog, so the look that was made just now is the last one.
        if kind == As::Text {
            return keep(&report, kind, beside, name, cx, |s, text, good, cx| s.say(text, good, cx));
        }
        let (dir, was) = (k.folder.clone(), k.stamps.clone());
        let limits = (!k.typed_here(cx)).then(|| k.fresh.limits.clone());
        keep_if(report, kind, beside, name, |s| &mut s.saving, cx, move |_| {
            limits.map_or(Ok(()), |l| l.stands())?;
            let now = day::list(&dir).map(|l| stamps(&l.logs)).unwrap_or_default();
            if now == was { Ok(()) } else { Err(MOVED.trim_end_matches('.').to_string()) }
        }, |s, text, good, cx| s.say(text, good, cx));
    }

    /// The one page that is handed over, with the notes and the next step that a person typed. The full report has the rest.
    pub fn write_brief(&mut self, cx: &mut Context<Self>) {
        let Some((names, next)) = self.signed_off(cx) else { return };
        let Some((k, d)) = self.day.as_ref().and_then(|k| Some((k, k.day.as_ref()?))) else { return };
        let report = day_out::brief(d, k.company.read(cx).text().trim(), &day_out::Typed { names, next, notes: day_out::notes(d) });
        let name = format!("{} one page", d.folder);
        self.keep_names(cx);
        self.keep_day(report, As::Page, &name, cx);
    }

    /// What every page of a day begins with. None, and the reason is said, while a line of the limits cannot be read, a log is
    /// still being read or the logs changed on the disk: a page never goes out with something missing. Else the names and the
    /// next step, which are in signoff.txt then.
    fn signed_off(&mut self, cx: &mut Context<Self>) -> Option<(signoff::Names, String)> {
        let k = self.day.as_mut()?;
        let not_yet = if let Some((n, _)) = k.written.bad.first() {
            Some(format!("Line {n} of the limits cannot be read. Correct or delete it first, so that no limit is missing from the report."))
        } else if k.reading() {
            Some("Logs are still being read. Wait until all are read, so that none is missing from the report.".to_string())
        } else {
            k.old(cx).map(|why| format!("{why} Nothing was written."))
        };
        match not_yet.map_or_else(|| self.save_signoff(cx), Err) {
            Ok(signed) => Some(signed),
            Err(why) => {
                self.say(why, false, cx);
                None
            }
        }
    }

    fn hold_over(&mut self, whole: bool, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let area = k.limits.clone();
        let text = day::held_over(area.read(cx).text(), whole);
        area.update(cx, |a, cx| a.set(&text, cx));
        self.limits_changed(cx);
    }

    /// One word beside each line of the limits: how it stands, or that it was not read. A line of the text is 20 high.
    fn beside_lines(&self, k: &Flights, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let lines = k.limits.read(cx).text().matches('\n').count() + 1;
        // Wider only when a line has both: what failed must not hide what is open.
        let both = k.day.as_ref().is_some_and(|d| (0..d.limits.all.len()).any(|i| { let of = |f: fn(&Answer) -> bool| d.verdicts.iter().any(|v| v.limit == i && f(&v.answer)); of(|a| *a == Answer::Crossed) && of(|a| matches!(a, Answer::NotChecked(_))) }));
        div().flex().flex_col().flex_none().w(px(if both { 150. } else { 92. })).pl_2().pr_2().text_size(px(quarter_kit::scale::NOTE)).children((1..=lines).map(|n| {
            let word = if k.written.bad.iter().any(|b| b.0 == n) {
                Some((t.removed_ink, "not read".to_string()))
            } else {
                let limit = k.written.lines.iter().position(|l| *l == n);
                limit.zip(k.day.as_ref()).map(|(i, d)| {
                    let count = |f: fn(&Answer) -> bool| d.verdicts.iter().filter(|v| v.limit == i && f(&v.answer)).count();
                    let (crossed, open, held) = (count(|a| *a == Answer::Crossed), count(|a| matches!(a, Answer::NotChecked(_))), count(|a| *a == Answer::Held));
                    if crossed > 0 { (t.removed_ink, if open > 0 { format!("{crossed} failed, {open} not checked") } else { format!("{crossed} failed") }) } else if open > 0 { (t.changed_ink, format!("{open} not checked")) } else if held > 0 { (t.added_ink, "passed".into()) } else { (t.ink_3, String::new()) }
                })
            };
            div().flex_none().h(px(20.)).line_height(px(20.)).truncate().children(word.map(|(ink, w)| div().text_color(c(ink)).font_weight(FontWeight::MEDIUM).child(w)))
        }))
    }

    /// A veil over the parts of the curve that were not checked: before the takeoff, after the landing, and between flights.
    fn not_flown(&self, air: Vec<(f64, f64)>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (a, b) = self.chart.read(cx).range();
        let (left, right) = Chart::EDGES;
        // Where the drawing area of the chart begins and ends from above and below.
        const TOP: f32 = 8.;
        const BOTTOM: f32 = 24.;
        let (veil, edge) = (crate::fill(&self.theme).opacity(0.72), c(self.theme.line_strong));
        canvas(|_, _, _| (), move |r, (), w, _| {
            if air.is_empty() || b <= a {
                return;
            }
            let wide = f64::from(f32::from(r.size.width) - left - right);
            let x = |v: f64| r.left() + px(left + (((v - a) / (b - a)).clamp(0., 1.) * wide) as f32);
            let (top, bottom) = (r.top() + px(TOP), r.bottom() - px(BOTTOM));
            let starts = std::iter::once(f64::NEG_INFINITY).chain(air.iter().map(|s| s.1));
            let ends = air.iter().map(|s| s.0).chain(std::iter::once(f64::INFINITY));
            for (from, to) in starts.zip(ends) {
                let (x0, x1) = (x(from), x(to));
                if x1 > x0 {
                    w.paint_quad(fill(gpui::Bounds::from_corners(point(x0, top), point(x1, bottom)), veil));
                }
                for (v, at) in [(from, x0), (to, x1)] {
                    if v > a && v < b {
                        w.paint_quad(fill(gpui::Bounds::from_corners(point(at, top), point(at + px(1.), bottom)), edge));
                    }
                }
            }
        }).size_full()
    }

    pub fn day_page(&self, k: &Flights, roomy: bool, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let whole = k.day.as_ref().is_some_and(|d| d.whole);
        let me = cx.entity().downgrade();
        let over = quarter_kit::pieces::text_segments(t, "over", &["From takeoff to landing", "Whole log"], usize::from(whole), self.at[4], 170., move |i, _, cx| _ = me.update(cx, |s, cx| s.hold_over(i == 1, cx)));
        let left = quarter_kit::dock::region(t).flex().flex_col().flex_none().w(relative(0.32)).min_w(px(380.)).max_w(px(440.)).min_h_0()
            // In a low window the column scrolls, and the box of the limits keeps its lines.
            .id("day-left").overflow_y_scroll().follows_focus().track_scroll(&k.column)
            .child(div().flex().flex_none().items_center().h(px(40.)).px_3().child(div().flex_1().child(small_title(t, "Limits, one per line"))).when(k.dirty(cx) || !k.limits.read(cx).text().is_empty(), |d| d.child(button(t, "save-limits", if k.dirty(cx) { "Save" } else { "Saved" }, None, Kind::Quiet, cx.listener(|s, _, _, cx| s.save_limits(cx))))))
            .child(div().flex().flex_none().mx_2().mb_2().child(over))
            .children(self.limits_strip(k, cx))
            .children(self.vehicle_strip(k, cx))
            // The two sides keep the height of their lines. Stretched to the box, there would be nothing to scroll to.
            .child(div().id("limits").debug_selector(|| "limits-box".into()).flex().items_start().flex_1().min_h(px(BOX)).mx_2().rounded(px(14.)).bg(crate::fill(&t)).overflow_scroll().track_scroll(&k.box_scroll)
                // The wheel moves the lines and not the column too.
                .on_scroll(cx.listener(|s, _, _, cx| if s.day.as_ref().is_some_and(|k| k.box_scroll.max_offset().y > px(0.)) { cx.stop_propagation() }))
                .child(div().flex_1().min_w_0().child(k.limits.clone())).child(self.beside_lines(k, cx)))
            .when(!k.written.bad.is_empty(), |d| d.child(div().id("bad-limits").flex().flex_col().flex_none().max_h(px(130.)).overflow_y_scroll().follows_focus().mx_2().mt_2().p_2().gap_1().rounded(px(10.)).bg(c(t.removed_bg)).text_color(c(t.removed_ink)).text_size(px(quarter_kit::scale::LABEL)).children(k.written.bad.iter().map(|(n, e)| div().child(format!("Line {n} was not read: {e}. The other lines are checked."))))))
            .child(div().flex().flex_none().px_3().py_1().child(quarter_kit::reach(t, div().id("limits-help")).debug_selector(|| "limits-help".into()).role(Role::Button).aria_label("How to write limits").aria_expanded(k.help).flex().items_center().gap_1().h(px(20.)).rounded(px(6.)).cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2))
                .child(icon(if k.help { "chevron-down" } else { "chevron-right" }, 12., c(t.ink_3))).child("How to write limits")
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(k) = &mut s.day {
                        k.help = !k.help;
                    }
                    cx.notify();
                }))))
            .when(k.help, |d| d.child(div().debug_selector(|| "limits-help-text".into()).flex_none().px_3().pb_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("Write a channel, then max, min or mean, then the limit with its unit: Altitude max <= 120 m. Without max, min or mean, every sample is checked: Roll -35..35 deg. To limit one log only, start with its name and a colon. * matches any text. Add \"for 2 s\" to allow a short crossing. Start with \"in Mission:\" to check one flight mode only. Join conditions with and, or and brackets: Never: Battery current > 40 A while Cell voltage < 3.5 V. A formula can stand in place of a channel: Battery voltage * Battery current <= 900 W. For a change from flight to flight: Trend: Vibration mean in hover rises <= 0.5 m/s² per flight. Channels: {}. For any other signal, use its name in the log.", day::CHANNELS.iter().map(|c| match c.0 { "Altitude" => "altitude (above takeoff)".to_string(), n if n.starts_with("GPS") => n.into(), n => n.to_lowercase() }).collect::<Vec<_>>().join(", ")))))
            .child(div().flex().flex_col().flex_none().gap_2().p_3()
                .child(div().flex().items_center().h(px(30.)).px_2().rounded(px(10.)).bg(c(t.surface_hover)).child(div().flex_1().min_w_0().child(k.company.clone())))
                .child(div().flex().flex_col().gap_1().child(small_title(t, "Signed by, and the next step, kept in signoff.txt"))
                    .children(k.signers.iter().chain([&k.next]).map(|i| div().flex().items_center().h(px(30.)).px_2().rounded(px(10.)).bg(c(t.surface_hover)).child(div().flex_1().min_w_0().child(i.clone())))))
                .child(div().flex().flex_wrap().gap_2().child(button(t, "day-brief", "Save one page…", Some("file-text"), Kind::Primary, cx.listener(|s, _, _, cx| s.write_brief(cx)))).child(button(t, "day-report", "Full report…", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.write_day(As::Page, cx)))).child(button(t, "day-excel", "Export to Excel…", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.write_day(As::Excel, cx)))).child(button(t, "day-keep", "Keep result", None, Kind::Quiet, cx.listener(|s, _, w, cx| s.ask_to_keep(w, cx))))));
        let Some(d) = &k.day else {
            return quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0().child(left).child(quarter_kit::dock::region(t).flex_1().child(message(t, "pilot", "Searching for flight logs", &[], None)));
        };
        let cell = |w: f32| div().flex_none().w(px(w)).pr_3().truncate();
        let line = |id: SharedString, on: bool| quarter_kit::reach(t, div().id(id)).role(Role::ListItem).aria_selected(on).flex().flex_none().items_center().min_h(px(32.)).px_4().cursor_pointer().when(on, |d| d.bg(crate::fill(&t))).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover))));
        let head = |names: &[(&'static str, f32)]| div().flex().flex_none().items_center().h(px(28.)).px_4().children(names.iter().map(|(n, w)| if *w > 0. { cell(*w).child(small_title(t, *n)) } else { div().flex_1().min_w_0().child(small_title(t, *n)) }));
        let flights = k.list == List::Flights;
        let mut rows = vec![];
        let mut total = 0;
        if flights {
            rows = self.flight_rows(k, roomy, cx);
        } else if d.limits.all.is_empty() {
            // Without a limit there is no result, and the page says how to get one.
            if k.written.bad.is_empty() {
                rows.push(div().px_4().pb_2().text_color(c(t.ink_2)).line_height(relative(1.45)).child("No limits yet, so nothing was checked. Write one in the box at the left, such as Altitude max <= 120 m. Each flight then says PASS, FAIL or Not checked.").into_any_element());
            }
            rows.push(head(&[("Flight", 230.), ("Flight time", 100.), ("Summary", 0.)]).into_any_element());
            total = d.files.len() - d.refused();
            for (i, f) in d.files.iter().enumerate().filter(|(_, f)| f.refused.is_none()).take(MOST) {
                let facts = [("Altitude", false), ("Ground speed", false), ("Battery voltage", true), ("Vibration", false)].into_iter().filter_map(|(n, l)| day_out::extreme(d, i, n, l)).collect::<Vec<_>>().join(",  ");
                let show = f.channels.iter().position(|c| c.name == "Altitude" && c.why.is_empty()).or_else(|| f.channels.iter().position(|c| c.why.is_empty()));
                let air = if f.knows_air { clock(f.air.iter().map(|s| s.to - s.from).sum()) } else { "not logged".into() };
                rows.push(line(format!("flight {i}").into(), k.picked.is_some_and(|p| p.0 == i)).child(cell(230.).child(day_out::both_ends(&f.name))).child(cell(100.).text_color(c(t.ink_2)).child(air)).child(div().flex_1().min_w_0().truncate().text_color(c(t.ink_2)).child(if facts.is_empty() { "No measurements in the checked period.".into() } else { facts }))
                    .when_some(show, |d, j| d.on_click(cx.listener(move |s, _, _, cx| s.pick_channel(i, j, None, cx)))).into_any_element());
            }
        } else {
            // The name of the flight has the room that is left, also in a narrow window.
            let wide = |d: Div| d.flex_1().min_w_0().pr_3().truncate();
            const WIDE: [f32; 4] = [170., 95., 140., 110.];
            // In a narrow window the name of the flight has the second line for itself, whole: logs differ at both ends.
            let first = |name: &'static str| if roomy { vec![wide(div()).child(small_title(t, "Flight")), cell(WIDE[0]).child(small_title(t, name))] } else { vec![wide(div()).child(small_title(t, name))] };
            rows.push(div().flex().flex_none().items_center().h(px(28.)).px_4().children(first("Channel")).children(["Value", "Limit", "Result"].into_iter().zip([WIDE[1], WIDE[2], WIDE[3]]).map(|(n, w)| cell(w).child(small_title(t, n)))).into_any_element());
            total = d.verdicts.len();
            let all = day_out::verdicts(d);
            let asked = pilot::marks::to_review(d);
            for i in day_out::order(d).into_iter().take(MOST) {
                let (v, own) = (&all[i], &d.verdicts[i]);
                let file = if v.place[0].is_empty() { "all flights" } else { v.place[0].as_str() };
                let channel = day_out::channel(d, own).map_or_else(|| v.place[1].clone(), day_out::full_name);
                let (ink, sign) = match v.answer { Answer::Held => (t.added_ink, "check"), Answer::Crossed => (t.removed_ink, "x"), Answer::NotChecked(_) => (t.changed_ink, "alert") };
                let to = own.file.zip(own.channel);
                // The moment of the value that stands in the row.
                let at = own.at;
                let below = if roomy { day_out::below(d, own) } else { format!("{file}. {}", day_out::below(d, own)).trim_end().to_string() };
                // What failed and what was not checked is for a person to review.
                let key = asked.contains(&i).then(|| pilot::marks::key(d, own));
                let open = key.as_ref().is_some_and(|key| k.reviewing.as_ref().is_some_and(|r| r.same_check(key)));
                rows.push(line(format!("answer {i}").into(), to.is_some() && k.picked.map(|p| (p.0, p.1)) == to).flex_col().items_start().justify_center().py_1()
                    .child(div().flex().items_center().w_full().min_h(px(24.))
                        .children(if roomy { vec![wide(div()).child(day_out::both_ends(file)), cell(WIDE[0]).child(day_out::both_ends(&channel))] } else { vec![wide(div()).child(day_out::both_ends(&channel))] }).child(cell(WIDE[1]).font_family(t.font_mono).child(v.found.clone())).child(cell(WIDE[2]).text_color(c(t.ink_2)).child(if v.what == day::ALL { v.range() } else { format!("{} {}", v.what, v.range()) }))
                        .child(div().flex().flex_none().w(px(WIDE[3])).items_center().gap_2().child(icon(sign, 15., c(ink))).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c(ink)).child(v.answer.word()))))
                    // When, with what, or why: over the whole width, so that a long reason is no narrow column.
                    .when(!below.is_empty() || key.is_some(), |d| d.child(div().flex().items_center().gap_2().w_full().pb_1()
                        .child(div().flex_1().min_w_0().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(below))
                        .when_some(key, |d, key| d.child(button(t, SharedString::from(format!("review {i}")), "Review", None, Kind::Quiet, cx.listener(move |s, _, _, cx| {
                            // The row under the button goes to the curve, and this does not.
                            cx.stop_propagation();
                            s.review(key.clone(), cx);
                        }))))))
                    .when_some(to, |d, (f, j)| d.on_click(cx.listener(move |s, _, _, cx| s.pick_channel(f, j, at, cx)))).into_any_element());
                if open {
                    rows.push(self.review_box(k, d, own, cx).into_any_element());
                }
            }
            // The numbers behind each trend, one line for each flight.
            for tr in &d.trends {
                let said = format!("{}.", day_out::upper(tr.says.trim_end_matches('.')));
                rows.push(div().flex().flex_col().px_4().pt_3().child(small_title(t, format!("Trend: {}", tr.title))).child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(said))
                    .children(pilot::trends::rows(d, tr).into_iter().take(MOST).map(|(number, name, value, note)| div().flex().items_center().min_h(px(24.)).text_size(px(quarter_kit::scale::LABEL))
                        .child(cell(40.).text_color(c(t.ink_2)).child(number)).child(cell(230.).child(day_out::both_ends(&name))).child(cell(110.).font_family(t.font_mono).child(value)).child(div().flex_1().min_w_0().text_color(c(t.ink_2)).child(note)))).into_any_element());
            }
        }
        if total > MOST {
            rows.push(div().px_4().py_2().text_color(c(t.ink_2)).child(format!("And {} more. The report and the workbook list all of them.", total - MOST)).into_any_element());
        }
        let notes: Vec<String> = d.files.iter().filter_map(|f| f.refused.as_ref().map(|e| format!("{} was not read: {e}.", f.name))).chain(d.skipped.iter().map(|s| format!("{s}."))).chain((0..d.files.len()).flat_map(|i| d.notes(i).into_iter().map(move |n| format!("{}: {n}", d.files[i].name)))).chain((!d.others.is_empty()).then(|| format!("Not used, because they are not flight logs: {}.", d.others.join(", ")))).chain(if k.reading() { vec![] } else { pilot::marks::stale(d) }).collect();
        let reading = k.reading();
        let sign = k.mark(d);
        let worst = (match sign { "" => t.ink, "x" => t.removed_ink, "alert" => t.changed_ink, _ => t.added_ink }, sign);
        let first = if k.done < k.all { format!("Reading log {} of {}. {}", k.done + 1, k.all, day_out::summary(d)) } else { day_out::headline(d) };
        // The result first, and under it what was read.
        let (first, under) = if first.is_empty() { (day_out::line(d), String::new()) } else if k.done < k.all { (first, String::new()) } else { (first, day_out::line(d)) };
        let below = k.picked.and_then(|(i, j, _)| Some((i, j, d.files.get(i)?))).filter(|(_, j, f)| *j < f.channels.len()).map(|(i, j, f)| {
            quarter_kit::dock::region(t).flex().flex_col().flex_none().h(px(if k.tab == Tab::Since { 420. } else { 300. }))
                .child(div().flex().flex_none().flex_wrap().items_center().gap_1().min_h(px(38.)).px_4().py_1()
                    .child(div().flex_none().max_w(px(240.)).truncate().pr_2().font_weight(FontWeight::SEMIBOLD).child(day_out::both_ends(&f.name)))
                    .child(div().id("channels").flex().flex_wrap().flex_1().min_w(px(200.)).gap_0p5().children(f.channels.iter().enumerate().filter(|(_, c)| c.why.is_empty()).map(|(n, ch)| {
                        let on = n == j;
                        quarter_kit::reach(t, div().id(("channel", n))).role(Role::Tab).aria_label(SharedString::from(ch.name.clone())).flex().flex_none().items_center().h(px(28.)).px_3().rounded_full().cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).when(on, |d| d.bg(crate::fill(&t)).text_color(c(t.ink)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.text_color(c(t.ink_2)).hover(|h| h.bg(c(t.surface_hover)))).child(ch.name.clone())
                            .on_click(cx.listener(move |s, _, _, cx| s.pick_channel(i, n, None, cx)))
                    })))
                    .child(button(t, "whole-flight", "Open flight", Some("chart-line"), Kind::Quiet, cx.listener(|s, _, _, cx| s.open_from_day(cx)))))
                .child(div().flex().flex_none().gap_1().px_4().pb_1().children([(Tab::Curve, "Curve"), (Tab::Since, "Since the last good flight")].map(|(tab, name)| {
                    let on = k.tab == tab;
                    quarter_kit::reach(t, div().id(("tab", tab as usize))).role(Role::Tab).aria_label(SharedString::from(name)).aria_selected(on).flex().flex_none().items_center().h(px(28.)).px_3().rounded_full().cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).when(on, |d| d.bg(crate::fill(&t)).text_color(c(t.ink)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.text_color(c(t.ink_2)).hover(|h| h.bg(c(t.surface_hover)))).child(name)
                        .on_click(cx.listener(move |s, _, _, cx| s.set_tab(tab, cx)))
                })))
                // A column of its own, or the page is as high as its text and cannot scroll.
                .child(div().relative().flex_1().min_h_0().px_2().when(k.tab == Tab::Since, |x| x.flex().flex_col()).when(k.tab == Tab::Curve, |x| x.child(self.chart.clone()).child(div().absolute().top_0().bottom_0().left_2().right_2().child(self.not_flown(if d.whole || f.air.is_empty() { vec![] } else { f.air.iter().map(|a| (a.from, a.to)).collect() }, cx))))
                    .when(k.tab == Tab::Since, |x| x.children(k.since.as_ref().map(|s| crate::since::page(t, s, self.back_offer(k, cx))))))
                .when(k.tab == Tab::Curve, |r| r.child(div().flex().flex_none().flex_wrap().gap_x_5().gap_y_1().px_4().py_2()
                    .children(day_out::facts(d, i, j).into_iter().map(|(n, v)| div().child(div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(n)).child(div().font_weight(FontWeight::MEDIUM).text_size(px(quarter_kit::scale::LABEL)).child(v))))
                    .child(div().flex_1().min_w_0().child(div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child("Log signal")).child(div().truncate().text_size(px(quarter_kit::scale::LABEL)).child(f.channels[j].from.clone())))))
        });
        // Each list keeps its own place. The rows of the flights are the first in theirs, so that the arrows can bring one into view.
        let list = div().id(if flights { "flights" } else { "answers" }).flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus();
        let list = if flights { list.track_scroll(&k.scroll) } else { list };
        let right = quarter_kit::dock::split(&t).flex_col().flex_1().min_w_0().min_h_0()
            .child(quarter_kit::dock::region(t).flex().flex_col().flex_1().min_h_0()
                .child(div().flex().flex_none().items_center().gap_3().px_4().py_3().min_h(px(48.)).when(reading, |d| d.child(quarter_kit::busy(t, "pilot", k.done, cx))).when(!worst.1.is_empty(), |d| d.child(div().flex().flex_none().items_center().justify_center().size(px(36.)).rounded_full().bg(c(match worst.1 { "x" => t.removed_bg, "alert" => t.changed_bg, _ => t.added_bg })).child(icon(worst.1, 18., c(worst.0))))).child(div().flex_1().min_w_0().child(div().text_size(px(quarter_kit::scale::TITLE)).font_weight(FontWeight::SEMIBOLD).child(first)).when(!under.is_empty(), |d| d.child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(under))))
                    .child(self.list_switch(k, cx)))
                .when_some(day_out::unread_files(d), |x, n| x.child(div().flex_none().px_4().pb_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(n)))
                // It stays after the message is gone: the marks below are of the logs as they were read.
                .when(k.moved, |x| x.child(div().debug_selector(|| "logs-moved".into()).flex_none().px_4().pb_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(format!("{MOVED} {}", k.fresh.news.said).trim_end().to_string())))
                .when_some(k.fresh.limits.why.clone().filter(|_| !k.typed_here(cx)), |x, why| x.child(div().flex_none().px_4().pb_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(format!("Not checked: {why}"))))
                .children(Self::kept_lines(k).into_iter().map(|l| div().flex_none().px_4().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(if k.still.as_ref().is_some_and(|s| s.whole()) { t.ink_2 } else { t.changed_ink })).child(l)))
                .children(flights.then(|| self.flights_head(k, roomy, cx)))
                .child(list.children(rows).children(notes.into_iter().take(MOST).map(|n| div().px_4().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(n)))))
            .children(below);
        quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0().min_w_0().child(left).child(right)
    }

    /// A folder is the book of a vehicle when it has one, and else the flights of a day.
    pub fn is_day(folder: &Path) -> bool {
        folder.join(LIMITS).exists() || !folder.join("vehicle.toml").exists()
    }
}

#[cfg(test)]
mod since_tests {
    use super::*;
    use crate::state::Pilot;

    /// The text of a file that went was typed by nobody, and an empty box is not that text.
    #[test]
    fn only_what_a_person_typed_is_typed_by_hand() {
        assert!(!by_hand("a", "a", None) && by_hand("b", "a", None));
        assert!(!by_hand("a", "", Some("a")) && by_hand("b", "", Some("a")) && by_hand("a", "", None));
    }

    fn opened<'a>(cx: &'a mut gpui::TestAppContext, name: &str) -> (PathBuf, gpui::Entity<Pilot>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let place = std::env::temp_dir().join(format!("pilot-since-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let folder = pilot::examples::test_day(&place).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(folder, cx));
        cx.run_until_parked();
        (place, s, cx)
    }

    /// The button writes the mark beside the logs, the page says it, and the FAIL stays.
    #[gpui::test]
    fn a_failed_check_is_reviewed_and_stays_a_fail(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "review");
        let key = s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            pilot::marks::key(d, d.verdicts.iter().find(|v| v.answer == Answer::Crossed).expect("the third flight fails"))
        });
        s.update(cx, |s, cx| s.review(key, cx));
        s.update(cx, |s, cx| s.mark(Some(pilot::marks::Kind::Accepted), cx));
        assert!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().day.as_ref().unwrap().review.is_none()), "without a reason nothing is written");
        let (reason, who) = s.read_with(cx, |s, _| (s.day.as_ref().unwrap().reason.clone(), s.who.clone()));
        reason.update(cx, |i, cx| i.set("A gust in the landing", cx));
        who.update(cx, |i, cx| i.set("Ana Ruiz", cx));
        let before = s.read_with(cx, |s, _| s.day.as_ref().unwrap().day.as_ref().unwrap().crossed());
        s.update(cx, |s, cx| s.mark(Some(pilot::marks::Kind::Accepted), cx));
        s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            assert_eq!((d.crossed(), pilot::marks::count(d).1, d.exit()), (before, 1, 3));
            assert!(day_out::line(d).contains("1 of "), "{}", day_out::line(d));
        });
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Made-up numbers: a load of 5 that is 50 from 2 s to 3 s and 60 from 6 s to 7 s, with a limit of 40. One check with two
    /// breaches. The second one needs action, and the first one is not reviewed.
    #[gpui::test]
    fn one_breach_of_a_check_is_marked_by_itself(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "breach");
        let folder = place.join("bench");
        std::fs::create_dir_all(&folder).unwrap();
        let rows: String = (0..=100).map(|i| format!("{:.1},{}\n", f64::from(i) / 10., match i { 20..=30 => 50, 60..=70 => 60, _ => 5 })).collect();
        std::fs::write(folder.join("a.csv"), format!("time,load\n{rows}")).unwrap();
        std::fs::write(folder.join(LIMITS), "load max <= 40 no unit\n").unwrap();
        s.update(cx, |s, cx| s.open_day(folder.clone(), cx));
        cx.run_until_parked();
        let (whole, second) = s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            let all = pilot::marks::breaches(d, &d.verdicts[0]);
            assert_eq!((all.len(), d.exit()), (2, 3));
            (pilot::marks::key(d, &d.verdicts[0]), all[1].clone())
        });
        // A folder opens on its flights. The review stands under its row in the list of checks.
        s.update(cx, |s, cx| s.set_list(List::Checks, cx));
        s.update(cx, |s, cx| s.review(whole.clone(), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("review-parts").is_some(), "the breaches are drawn");
        s.update(cx, |s, cx| s.review_part(second, cx));
        let (reason, who) = s.read_with(cx, |s, _| (s.day.as_ref().unwrap().reason.clone(), s.who.clone()));
        reason.update(cx, |i, cx| i.set("Look at the arm", cx));
        who.update(cx, |i, cx| i.set("Ana Ruiz", cx));
        s.update(cx, |s, cx| s.mark(Some(pilot::marks::Kind::Action), cx));
        s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            assert_eq!((pilot::marks::count(d), d.exit()), ((1, 0, 1), 3));
            let says = pilot::marks::says(d, &d.verdicts[0]);
            assert!(says.starts_with("Breach 2 of 2 (6.000 s to ") && says.contains("Needs action, marked by Ana Ruiz on ") && says.ends_with("1 of 2 breaches not reviewed."), "{says}");
            assert!(pilot::marks::marked(d, &whole).is_none(), "the whole check has no mark");
        });
        // Review opens on the whole check. Accept there does not take the mark of the breach away.
        s.update(cx, |s, cx| s.review(whole.clone(), cx));
        reason.update(cx, |i, cx| i.set("Planned", cx));
        s.update(cx, |s, cx| s.mark(Some(pilot::marks::Kind::Accepted), cx));
        s.read_with(cx, |s, _| {
            let k = s.day.as_ref().unwrap();
            assert_eq!(pilot::marks::count(k.day.as_ref().unwrap()), (1, 0, 1));
            assert!(k.reviewing.is_some(), "the review stays open");
            assert!(s.notice.as_ref().is_some_and(|n| !n.1 && n.0.starts_with("Not marked: 1 breach is marked as needing action in a.csv, ")), "the reason is said");
        });
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Picks the flight of this name and presses the second tab.
    fn press(s: &gpui::Entity<Pilot>, cx: &mut gpui::VisualTestContext, name: &str) {
        let i = s.read_with(cx, |s, _| s.day.as_ref().unwrap().day.as_ref().unwrap().files.iter().position(|f| f.name == name).unwrap());
        s.update(cx, |s, cx| s.pick_channel(i, 0, None, cx));
        s.update(cx, |s, cx| s.set_tab(Tab::Since, cx));
    }

    fn since_of(s: &gpui::Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> pilot::since::Since {
        s.read_with(cx, |s, _| s.day.as_ref().unwrap().since.clone().expect("the page has worked it out"))
    }

    #[gpui::test]
    fn the_tab_tells_which_flight_was_the_last_good_one_and_what_is_different(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "story");
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().map(|k| (k.done, k.all, k.tab))), Some((3, 3, Tab::Curve)), "all three logs are read, and the curve is the first tab");
        press(&s, cx, "example-flight-3.ulg");
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().tab), Tab::Since);
        let since = since_of(&s, cx);
        assert_eq!(since.sentence, "example-flight-2.ulg passed all 8 limits, 2 days before. 3 settings and the firmware are different. The logbook has 1 entry from that time.");
        let roll = since.settings.iter().find(|c| c.name == "MC_ROLL_P").unwrap();
        assert_eq!((roll.was_text().as_str(), roll.now_text().as_str()), ("6.5", "8"));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Seen in a picture of the window: the page was as high as its text, so the wheel did nothing and the end was never seen.
    #[gpui::test]
    fn the_page_about_the_last_good_flight_fits_its_place_and_scrolls(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "scroll");
        press(&s, cx, "example-flight-3.ulg");
        let page = cx.debug_bounds("since").expect("the page is drawn");
        assert!(page.size.height > px(100.) && page.size.height < px(420.), "{page:?}");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Keep, change a limit, open the folder anew: the page says how many checks no longer count, and a kept result is
    /// written over only after a question.
    #[gpui::test]
    fn a_result_is_kept_and_the_page_says_when_it_no_longer_counts(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "keep");
        let folder = s.read_with(cx, |s, _| s.day.as_ref().unwrap().folder.clone());
        let lines = |s: &gpui::Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, _| Pilot::kept_lines(s.day.as_ref().unwrap()));
        assert!(lines(&s, cx).is_empty(), "nothing is kept yet, and nothing is said");
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        cx.run_until_parked();
        let file = folder.join(result::FILE);
        let first = std::fs::read_to_string(&file).unwrap();
        assert_eq!(lines(&s, cx), ["The kept result still counts: 24 checks."]);
        let limit = |s: &gpui::Entity<Pilot>, cx: &mut gpui::VisualTestContext, from: &str, to: &str| {
            s.update(cx, |s, cx| {
                let a = s.day.as_ref().unwrap().limits.clone();
                let text = a.read(cx).text().replace(from, to);
                a.update(cx, |a, cx| a.set(&text, cx));
                s.limits_changed(cx);
            });
            cx.run_until_parked();
        };
        limit(&s, cx, "Altitude max <= 20 m", "Altitude max <= 30 m");
        let said = lines(&s, cx);
        assert_eq!(said[0], "3 of 24 checks in the kept result no longer count. 3 checks of now are not in it.");
        assert_eq!(said[1..], ["Altitude max <= 20 m: this limit is not in the limits any more. 3 checks."]);
        // Cancel leaves the file, Replace writes it.
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)));
        cx.update(|w, cx| quarter_kit::ask::answer(0, w, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), first);
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        cx.update(|w, cx| quarter_kit::ask::answer(1, w, cx));
        cx.run_until_parked();
        assert_ne!(std::fs::read_to_string(&file).unwrap(), first);
        assert_eq!(lines(&s, cx), ["The kept result still counts: 24 checks."]);
        // Opened anew with the first limits, which are the ones on disk. While logs are read nothing is said of it.
        limit(&s, cx, "Altitude max <= 30 m", "Altitude max <= 20 m");
        s.update(cx, |s, cx| s.open_day(folder.clone(), cx));
        assert!(lines(&s, cx).is_empty());
        cx.run_until_parked();
        assert!(lines(&s, cx)[0].starts_with("3 of 24 checks"), "{:?}", lines(&s, cx));
        // A damaged one is told, and holds nothing.
        std::fs::write(&file, "{").unwrap();
        s.update(cx, |s, cx| s.open_day(folder.clone(), cx));
        cx.run_until_parked();
        assert!(lines(&s, cx).len() == 1 && lines(&s, cx)[0].starts_with("kept-result.json was not used:"), "{:?}", lines(&s, cx));
        // A line that cannot be read: nothing is kept.
        std::fs::remove_file(&file).unwrap();
        s.update(cx, |s, cx| s.open_day(folder.clone(), cx));
        cx.run_until_parked();
        limit(&s, cx, "Altitude max <= 20 m", "Altitude max <= 20 furlongs");
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().written.bad.len()), 1);
        s.update_in(cx, |s, w, cx| s.ask_to_keep(w, cx));
        cx.run_until_parked();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&place);
    }

    #[gpui::test]
    fn changing_a_limit_so_that_the_good_flight_fails_moves_the_page_to_an_earlier_one(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "limit");
        press(&s, cx, "example-flight-3.ulg");
        assert_eq!(since_of(&s, cx).good_flight.as_deref(), Some("example-flight-2.ulg"));
        // Flight 2 reached 18.5 m and flight 1 18 m: under 18.2 m only the first one is good.
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 18.2 m", cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        let since = since_of(&s, cx);
        assert_eq!(since.good_flight.as_deref(), Some("example-flight-1.ulg"), "{since:#?}");
        assert!(since.sentence.starts_with("example-flight-1.ulg passed all 1 limit, 5 days before."), "{}", since.sentence);
        let _ = std::fs::remove_dir_all(&place);
    }

    #[gpui::test]
    fn a_flight_with_no_good_one_before_it_says_why(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "none");
        press(&s, cx, "example-flight-3.ulg");
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 10 m", cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        let since = since_of(&s, cx);
        assert_eq!(since.good, None);
        assert_eq!(since.sentence, "No good flight before example-flight-3.ulg was found.");
        for n in ["example-flight-1.ulg", "example-flight-2.ulg"] {
            assert!(since.not_compared.iter().any(|l| l.starts_with(n) && l.contains("failed")), "{n}: {:#?}", since.not_compared);
        }
        let _ = std::fs::remove_dir_all(&place);
    }
}

/// The end of a flying day: the next step is typed, and the one page is saved.
#[cfg(test)]
mod handover_tests {
    use super::*;

    fn opened<'a>(cx: &'a mut gpui::TestAppContext, name: &str) -> (PathBuf, Entity<Pilot>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let place = std::env::temp_dir().join(format!("pilot-handover-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let folder = pilot::examples::test_day(&place).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(folder, cx));
        cx.run_until_parked();
        (place, s, cx)
    }

    fn file(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> PathBuf {
        s.read_with(cx, |s, _| s.day.as_ref().unwrap().folder.join(signoff::FILE))
    }

    fn step(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> String {
        s.read_with(cx, |s, cx| s.day.as_ref().unwrap().next.read(cx).text().to_string())
    }

    fn write_step(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext, text: &str) {
        s.update(cx, |s, cx| s.day.as_ref().unwrap().next.clone().update(cx, |i, cx| i.set(text, cx)));
    }

    fn notice(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> (String, bool) {
        s.read_with(cx, |s, _| s.notice.clone()).expect("a message")
    }

    #[gpui::test]
    fn the_one_page_of_the_example_is_saved_with_the_next_step(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "page");
        let file = file(&s, cx);
        assert!(step(&s, cx).ends_with("fly flight 3 again (made up)"), "the box shows the file");
        write_step(&s, cx, "Weigh it, then fly flight 3 again");
        let to = place.join("one.html");
        s.update_in(cx, |s, w, cx| s.command("file.brief", w, cx));
        cx.run_until_parked();
        let name = to.clone();
        cx.simulate_new_path_selection(move |_| Some(name));
        cx.run_until_parked();
        let page = std::fs::read_to_string(&to).expect("the page is written");
        for part in ["Failed flights", "example-flight-3.ulg", "Climbed faster than planned (made-up note)", "Weigh it, then fly flight 3 again<small>Typed by a person.</small>", "Sam Example (made up)", "The full report has every check"] {
            assert!(page.contains(part), "{part}: {page}");
        }
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(kept.contains("Flown by: Sam Example (made up)\n") && kept.contains("Next step: Weigh it, then fly flight 3 again\n"), "{kept}");
        assert!(!s.read_with(cx, |s, cx| s.day.as_ref().unwrap().step_typed(cx)), "it is in the file now");
        // The full report stays what it was: every check and every hash.
        let to = place.join("full.html");
        s.update_in(cx, |s, w, cx| s.command("file.report", w, cx));
        cx.run_until_parked();
        let name = to.clone();
        cx.simulate_new_path_selection(move |_| Some(name));
        cx.run_until_parked();
        let page = std::fs::read_to_string(&to).expect("the report is written");
        assert!(page.contains("SHA-256") && page.contains("<h2>Limits</h2>") && !page.contains("Typed by a person"));
        let _ = std::fs::remove_dir_all(&place);
    }

    #[gpui::test]
    fn no_page_is_written_while_a_line_of_the_limits_cannot_be_read(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "line");
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 20 m\nRoll tays <= 3 deg", cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        s.update_in(cx, |s, w, cx| s.command("file.brief", w, cx));
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_new_path());
        let said = notice(&s, cx);
        assert!(!said.1 && said.0.starts_with("Line 2 of the limits cannot be read."), "{said:?}");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Two people write into one signoff.txt. A box that was not typed in follows the file, and a step that somebody else
    /// wrote is written over only at the second try.
    #[gpui::test]
    fn the_next_step_of_somebody_else_is_not_lost_without_a_word(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "two");
        let file = file(&s, cx);
        std::fs::write(&file, "# debrief\nFlown by: Ana Ruiz\nNext step: Check the props\n").unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        assert_eq!(step(&s, cx), "Check the props");
        write_step(&s, cx, "Weigh it");
        std::fs::write(&file, "# debrief\nFlown by: Ana Ruiz\nNext step: Change the battery\n").unwrap();
        s.update_in(cx, |s, w, cx| s.command("file.brief", w, cx));
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_new_path());
        let said = notice(&s, cx);
        assert!(!said.1 && said.0.contains("\"Change the battery\""), "{said:?}");
        assert!(std::fs::read_to_string(&file).unwrap().contains("Next step: Change the battery\n") && step(&s, cx) == "Weigh it");
        // Save writes the one typed here, and every other line stays.
        s.update_in(cx, |s, w, cx| s.command("file.save", w, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# debrief\nFlown by: Ana Ruiz\nNext step: Weigh it\n");
        assert!(notice(&s, cx).0.starts_with("Next step saved to "));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The window comes to the front, and the limits changed on the disk as well. That message must not hide that somebody else
    /// wrote another next step: the first Save says it and writes nothing.
    #[gpui::test]
    fn another_message_does_not_hide_the_next_step_of_somebody_else(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "hidden");
        let file = file(&s, cx);
        write_step(&s, cx, "Weigh it");
        std::fs::write(&file, "Next step: Change the battery\n").unwrap();
        std::fs::write(file.with_file_name(LIMITS), "Altitude max <= 25 m\n").unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        cx.run_until_parked();
        assert!(notice(&s, cx).0.starts_with("limits.txt changed on disk.") && step(&s, cx) == "Weigh it");
        s.update_in(cx, |s, w, cx| s.command("file.save", w, cx));
        assert!(notice(&s, cx).0.contains("\"Change the battery\""), "{:?}", notice(&s, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Next step: Change the battery\n");
        // Taken out by somebody else: that is said in words too.
        std::fs::write(&file, "Flown by: Ana Ruiz\n").unwrap();
        s.update_in(cx, |s, w, cx| s.command("file.save", w, cx));
        assert!(notice(&s, cx).0.starts_with("Somebody else took the next step out of signoff.txt."), "{:?}", notice(&s, cx));
        s.update_in(cx, |s, w, cx| s.command("file.save", w, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Flown by: Ana Ruiz\nNext step: Weigh it\n");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The buttons are there while the folder is still searched. A press says why no page is written yet.
    #[gpui::test]
    fn a_page_that_is_asked_for_too_early_says_why_there_is_none(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "early");
        let folder = s.read_with(cx, |s, _| s.day.as_ref().unwrap().folder.clone());
        for id in ["file.brief", "file.report", "file.excel"] {
            let (day, said) = s.update_in(cx, |s, w, cx| {
                s.open_day(folder.clone(), cx);
                s.command(id, w, cx);
                (s.day.as_ref().unwrap().day.is_some(), s.notice.clone())
            });
            assert!(!day && said.as_ref().is_some_and(|n| !n.1 && n.0.starts_with("Logs are still being read.")), "{id}: {said:?}");
            cx.run_until_parked();
        }
        assert!(!cx.did_prompt_for_new_path());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// A log is copied over the one that was read, under the same name. The PASS on the page is of the old one.
    #[gpui::test]
    fn no_page_is_written_from_logs_that_changed_on_the_disk(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "changed");
        let folder = s.read_with(cx, |s, _| s.day.as_ref().unwrap().folder.clone());
        s.update(cx, |s, cx| s.wake_day(cx));
        cx.run_until_parked();
        assert!(!s.read_with(cx, |s, _| s.day.as_ref().unwrap().moved), "nothing changed yet");
        let mut log = std::fs::read(folder.join("example-flight-1.ulg")).unwrap();
        log.truncate(log.len() / 2);
        std::fs::write(folder.join("example-flight-1.ulg"), log).unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        cx.run_until_parked();
        assert_eq!(notice(&s, cx), (MOVED.to_string(), false));
        assert!(cx.debug_bounds("logs-moved").is_some(), "it stays on the page when the message is closed");
        s.update_in(cx, |s, w, cx| s.command("file.brief", w, cx));
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_new_path() && notice(&s, cx).0.ends_with(" Nothing was written."));
        // Opened again, the page is about the logs as they are.
        s.update(cx, |s, cx| s.open_day(folder.clone(), cx));
        cx.run_until_parked();
        s.update_in(cx, |s, w, cx| s.command("file.brief", w, cx));
        cx.run_until_parked();
        assert!(cx.did_prompt_for_new_path());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// What was kept was held against the logs as they were read. About other logs nothing is said to still count.
    #[gpui::test]
    fn a_kept_result_is_not_said_to_count_for_logs_that_changed(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "kept-moved");
        let folder = s.read_with(cx, |s, _| s.day.as_ref().unwrap().folder.clone());
        s.update(cx, |s, cx| s.keep_result(cx));
        let lines = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, _| Pilot::kept_lines(s.day.as_ref().unwrap()));
        assert_eq!(lines(&s, cx), ["The kept result still counts: 24 checks."]);
        let mut log = std::fs::read(folder.join("example-flight-1.ulg")).unwrap();
        log.truncate(log.len() / 2);
        std::fs::write(folder.join("example-flight-1.ulg"), log).unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        cx.run_until_parked();
        assert!(lines(&s, cx).is_empty(), "{:?}", lines(&s, cx));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Ctrl+S with nothing typed writes no file: an empty one would take away the limits that are offered.
    #[gpui::test]
    fn save_with_no_limit_writes_no_file(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-no-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        s.update_in(cx, |s, w, cx| s.command("file.save", w, cx));
        cx.run_until_parked();
        assert!(!dir.join(LIMITS).exists());
        assert!(!s.read_with(cx, |s, _| s.day.as_ref().unwrap().on_disk()));
        assert_eq!(notice(&s, cx), ("There is no limit to save yet.".to_string(), false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn a_next_step_that_is_not_saved_asks_before_the_page_goes(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "leave");
        let file = file(&s, cx);
        write_step(&s, cx, "Weigh it");
        s.update(cx, |s, cx| s.go_home(cx));
        cx.run_until_parked();
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)) && !s.read_with(cx, |s, _| s.home));
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save, in the kit's own question
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.home), "saved, and then the start page");
        assert!(std::fs::read_to_string(&file).unwrap().contains("Next step: Weigh it\n"));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Pilot ends without a word while a next step is in its box only. It comes back with the folder, and goes for good when it is saved.
    #[gpui::test]
    fn a_typed_next_step_comes_back_after_a_crash(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "step-crash");
        let (file, drafts) = (file(&s, cx), place.join("kept"));
        s.update(cx, |s, _| s.drafts.dir = Some(drafts.clone()));
        // What the window does a second after a change. The number of drafts that are there then.
        let keep = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.update(cx, |s, cx| {
            let now = s.unsaved_work(cx);
            s.drafts.put(now);
            s.drafts.left().len()
        });
        let start_again = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| {
            s.update(cx, |s, cx| {
                s.drafts = Default::default();
                s.drafts.dir = Some(drafts.clone());
                (s.day, s.notice) = (None, None);
                // The message at the start names this file, so opening it leads to its folder.
                s.read(file.clone(), cx);
            });
            cx.run_until_parked();
        };
        assert_eq!(keep(&s, cx), 0, "what the file says is not kept");
        write_step(&s, cx, "Weigh it, then fly flight 3 again");
        assert_eq!(keep(&s, cx), 1);
        start_again(&s, cx);
        assert_eq!(step(&s, cx), "Weigh it, then fly flight 3 again");
        assert!(notice(&s, cx).0.contains("the next step is back"), "{:?}", notice(&s, cx));
        assert!(!std::fs::read_to_string(&file).unwrap().contains("Weigh it"), "it is in no file until it is saved");
        s.update(cx, |s, cx| s.save_day(cx));
        assert!(std::fs::read_to_string(&file).unwrap().contains("Next step: Weigh it, then fly flight 3 again\n"));
        assert_eq!(keep(&s, cx), 0);
        start_again(&s, cx);
        assert_eq!(step(&s, cx), "Weigh it, then fly flight 3 again");
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_none_or(|n| !n.0.contains("is back"))));
        // Somebody else writes another one before the folder is opened again. The first Save says it and writes nothing, also when
        // more was typed and Pilot ended once more.
        write_step(&s, cx, "Weigh it");
        assert_eq!(keep(&s, cx), 1);
        std::fs::write(&file, "Next step: Change the battery\n").unwrap();
        start_again(&s, cx);
        assert_eq!(step(&s, cx), "Weigh it");
        write_step(&s, cx, "Weigh it twice");
        assert_eq!(keep(&s, cx), 1);
        start_again(&s, cx);
        assert_eq!(step(&s, cx), "Weigh it twice");
        s.update(cx, |s, cx| s.save_day(cx));
        assert!(notice(&s, cx).0.contains("\"Change the battery\""), "{:?}", notice(&s, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Next step: Change the battery\n");
        s.update(cx, |s, cx| s.save_day(cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Next step: Weigh it twice\n");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Names that were typed for the report are kept by Save too, and not only by a page that is saved.
    #[gpui::test]
    fn typed_names_are_saved_and_asked_about(cx: &mut gpui::TestAppContext) {
        let (place, s, cx) = opened(cx, "names");
        let file = file(&s, cx);
        let was = std::fs::read_to_string(&file).unwrap();
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None);
        s.update(cx, |s, cx| s.day.as_ref().unwrap().signers[1].clone().update(cx, |i, cx| i.set("Ben Lee", cx)));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the signer names of this day"));
        s.update(cx, |s, cx| s.go_home(cx));
        cx.run_until_parked();
        assert!(cx.update(|w, _| quarter_kit::ask::is_open(w)) && !s.read_with(cx, |s, _| s.home));
        cx.update(|w, cx| quarter_kit::ask::answer(2, w, cx)); // Save, in the kit's own question
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.home), "saved, and then the start page");
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.contains("Checked by: Ben Lee"), "{now}");
        assert_eq!((signoff::next_step(&now), &signoff::read(&now)[0]), (signoff::next_step(&was), &signoff::read(&was)[0]), "the rest stays");
        let _ = std::fs::remove_dir_all(&place);
    }
}

/// The first ten minutes of a new person: the example in one press, its failed flight, a changed limit, and a saved report.
#[cfg(test)]
mod first_run_tests {
    use super::*;

    #[gpui::test]
    fn the_example_opens_in_one_press_and_ends_in_a_saved_report(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let place = std::env::temp_dir().join(format!("pilot-first-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        let head = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, _| day_out::headline(s.day.as_ref().unwrap().day.as_ref().unwrap()));
        // The press asks for no folder.
        s.update(cx, |s, cx| s.try_test_day(place.join("examples"), cx));
        assert!(!cx.did_prompt_for_paths());
        let said = s.read_with(cx, |s, _| s.notice.clone()).expect("a message");
        assert!(said.1 && said.0.starts_with("Example data, not real flights."), "{said:?}");
        cx.run_until_parked();
        let failed = "1 of 24 checks failed. Failed: example-flight-3.ulg Altitude max: 24 m, limit ≤ 20 m";
        assert_eq!(head(&s, cx), failed);
        // The failed flight is picked already: Open flight shows it, and the way back leads to the folder.
        s.update(cx, |s, cx| s.open_from_day(cx));
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| s.open.as_ref().map(|o| o.title.clone())).as_deref(), Some("example-flight-3.ulg"));
        s.update(cx, |s, cx| {
            (s.open, s.other) = (None, None);
            s.show_channel(cx);
        });
        // The report of the failed day.
        let to = place.join("report.html");
        s.update_in(cx, |s, w, cx| s.command("file.report", w, cx));
        cx.run_until_parked();
        let name = to.clone();
        cx.simulate_new_path_selection(move |_| Some(name));
        cx.run_until_parked();
        let page = std::fs::read_to_string(&to).expect("the report is written");
        assert!(page.contains("example data, not real flights") && page.contains("The decision to fly is for the engineer."));
        // A higher limit, and nothing fails.
        s.update(cx, |s, cx| {
            let a = s.day.as_ref().unwrap().limits.clone();
            let text = a.read(cx).text().replace("Altitude max <= 20 m", "Altitude max <= 30 m");
            a.update(cx, |a, cx| a.set(&text, cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        assert_eq!(head(&s, cx), "All 24 checks passed");
        let _ = std::fs::remove_dir_all(&place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_log_that_is_added_later_is_said(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-day-added-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.csv"), "time,alt_m\n0,0\n1,5\n2,9\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        std::fs::write(dir.join("b.csv"), "time,alt_m\n0,0\n1,500\n2,9\n").unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.0.starts_with("Logs were added"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The names under a day are in a file that others write too. A name that came from outside, and every line that is no
    /// role, stay. A name typed here is written.
    #[gpui::test]
    fn a_name_added_by_somebody_else_is_not_written_over(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-day-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.csv"), "time,alt_m\n0,0\n1,5\n2,9\n").unwrap();
        let file = dir.join(signoff::FILE);
        std::fs::write(&file, "# signed after debrief\nFlown by: Ana Ruiz\nChecked by: \nApproved by: \n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        // A pull brings the approval.
        let theirs = "# signed after debrief\nFlown by: Ana Ruiz\nChecked by: \nApproved by: Cy Doe | 2026-12-23\n";
        std::fs::write(&file, theirs).unwrap();
        s.update(cx, |s, cx| s.write_day(As::Text, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        let name = |s: &Entity<Pilot>, i: usize, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().signers[i].read(cx).text().to_string());
        assert_eq!(name(&s, 2, cx), "Cy Doe", "the box shows what the report says");
        // A name typed here is written, and the rest of the file stays.
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().signers[1].clone().update(cx, |i, cx| i.set("Ben Lee", cx));
            s.write_day(As::Text, cx);
        });
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs.replace("Checked by: \n", "Checked by: Ben Lee\n"));
        // The window comes to the front after another pull: a box that was not typed in shows the file.
        std::fs::write(&file, "Flown by: Dee Fox\nChecked by: Ben Lee\nApproved by: Cy Doe | 2026-12-23\n").unwrap();
        s.update(cx, |s, cx| s.wake_day(cx));
        assert_eq!(name(&s, 0, cx), "Dee Fox");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_changed_line_is_found_and_the_box_moves_no_more_than_it_has_to() {
        assert_eq!([("", "a"), ("a", "a\n"), ("a\nb", "a\n\nb"), ("a\n\nb", "a\nb"), ("a\nb\nc", "a\nbx\nc"), ("a\na", "a\naa")].map(|(old, new)| changed_line(old, new)), [0, 1, 1, 0, 1, 1]);
        assert_eq!([(0, 0.), (5, 0.), (6, 0.), (13, 0.), (13, 200.), (2, 100.)].map(|(line, now)| line_in_view(line, now, 136.)), [0., 0., 16., 156., 200., 40.]);
    }

    /// Seen in a rehearsal: in a low window the help left room for one line, and what was typed could not be seen.
    #[gpui::test]
    fn the_box_of_the_limits_keeps_six_lines_and_the_one_that_is_typed(cx: &mut gpui::TestAppContext) {
        use gpui::Focusable;
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-day-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.csv"), "time,alt_m\n0,0\n1,5\n2,9\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(dir.clone(), cx));
        cx.run_until_parked();
        // Fourteen lines, one of them not read, so that the reason under the box takes room too.
        let text = vec!["Altitude max <= 20 m"; 13].join("\n") + "\nRoll <= 30";
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set(&text, cx));
            s.limits_changed(cx);
        });
        for (wide, high) in [(1366., 768.), (960., 600.)] {
            cx.simulate_resize(gpui::size(px(wide), px(high)));
            cx.run_until_parked();
            let b = cx.debug_bounds("limits-box").expect("the box is drawn");
            assert!(b.size.height >= px(6. * LINE) && b.top() >= px(0.) && b.bottom() <= px(high), "{wide} x {high}: {b:?}");
            assert!(cx.debug_bounds("limits-help-text").is_none(), "the help is closed at first");
        }
        let in_view = |s: &Entity<Pilot>, line: usize, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, _| {
            let k = s.day.as_ref().unwrap();
            let top = line as f32 * LINE + f32::from(k.box_scroll.offset().y);
            top >= 0. && top + LINE <= f32::from(k.box_scroll.bounds().size.height)
        });
        assert!(!in_view(&s, 13, cx), "the last line is below the edge at first");
        assert!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().box_scroll.max_offset().y > px(0.)), "the box scrolls");
        s.update_in(cx, |s, window, cx| {
            let focus = s.day.as_ref().unwrap().limits.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        let typed = |s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().to_string());
        cx.simulate_input("0");
        cx.run_until_parked();
        assert!(typed(&s, cx).ends_with("\nRoll <= 300") && in_view(&s, 13, cx), "the end is typed");
        s.update(cx, |s, cx| s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.line(1, cx)));
        cx.simulate_input("#");
        cx.run_until_parked();
        assert!(typed(&s, cx).starts_with("#\nAltitude") && in_view(&s, 0, cx), "the first line is typed");
        // One press opens the help, and the box keeps its lines.
        let line = cx.debug_bounds("limits-help").expect("the line of the help is drawn");
        cx.simulate_click(line.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("limits-help-text").is_some());
        assert!(cx.debug_bounds("limits-box").is_some_and(|b| b.size.height >= px(6. * LINE)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
