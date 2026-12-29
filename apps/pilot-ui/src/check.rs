//! The page of a list before a flight: press an item when it is done, write a number where one is wanted, and say why
//! something was left out. The sum at the right says what stands against it. The record is a text file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{Context, Div, Entity, FontWeight, Role, SharedString, Stateful, div, prelude::*, px, relative};
use pilot::check::{LISTS, List, State, Want};
use quarter_kit::FollowsFocus;
use quarter_kit::area::{Area, AreaEvent, Tongue};
use quarter_kit::disk::OnDisk;
use quarter_kit::drafts::{Work, said, unfiled};
use quarter_kit::input::{Input, InputEvent};
use quarter_kit::{Kind, button, c, icon, icon_button, small_title};

use crate::kept::{History, Loss};
use crate::state::Pilot;

pub struct Run {
    pub title: String,
    pub path: Option<PathBuf>,
    /// The file of the list as it was read, to write it back with care.
    disk: Option<OnDisk>,
    text: String,
    list: List,
    /// Boxes for numbers, and for why something was left out or is bad.
    boxes: HashMap<(usize, usize), Entity<Input>>,
    who: Entity<Input>,
    craft: Entity<Input>,
    /// The list itself is being changed.
    edit: Option<Entity<Area>>,
    kept: Option<PathBuf>,
    /// The person was told that something would be lost, and changed nothing since.
    pub closing: bool,
    /// What was said about each item before every change.
    steps: History<Vec<Vec<State>>>,
}

impl Run {
    fn states(&self) -> Vec<Vec<State>> {
        self.list.parts.iter().map(|p| p.items.iter().map(|i| i.state.clone()).collect()).collect()
    }

    /// Marks that are in no record, and text of the list that was changed.
    pub fn unsaved(&self, cx: &gpui::App) -> Option<Work> {
        let edit = self.edit.as_ref().map(|a| a.read(cx).text()).filter(|t| *t != self.text);
        let begun = self.kept.is_none() && self.list.parts.iter().flat_map(|p| &p.items).any(|i| i.state != State::Open);
        if edit.is_none() && !begun {
            return None;
        }
        let marks: Vec<serde_json::Value> = self.list.parts.iter().flat_map(|p| &p.items).map(|i| match &i.state {
            State::Open => serde_json::Value::Null,
            State::Done => "done".into(),
            State::Measured(v) => (*v).into(),
            State::Left(why) => serde_json::json!({"left": why}),
            State::Bad(why) => serde_json::json!({"bad": why}),
        }).collect();
        let text = serde_json::json!({"title": self.title, "list": self.text, "marks": marks, "edit": edit}).to_string();
        Some(Work { file: self.place(), text, was: self.text.clone() })
    }

    fn place(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(|| unfiled("checklist"))
    }

    pub fn dress(&self, t: &quarter_shell::theme::Theme, cx: &mut Context<Pilot>) {
        for i in self.boxes.values().chain([&self.who, &self.craft]) {
            i.update(cx, |i, _| i.theme = t.clone());
        }
        if let Some(a) = &self.edit {
            a.update(cx, |a, _| a.theme = t.clone());
        }
    }
}

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// A mark as it was kept.
fn state_of(v: &serde_json::Value) -> State {
    let word = |k: &str| v[k].as_str().map(String::from);
    match (v.as_str(), v.as_f64()) {
        (Some("done"), _) => State::Done,
        (_, Some(n)) => State::Measured(n),
        _ => word("left").map(State::Left).or_else(|| word("bad").map(State::Bad)).unwrap_or(State::Open),
    }
}

/// Whether what was kept of a list can be put back.
fn readable(kept: &serde_json::Value) -> bool {
    kept["list"].as_str().is_some_and(|t| List::read(t).is_ok())
}

/// What an item is: the name of its part, its words and what it wants.
fn keys(list: &List) -> Vec<(&str, &str, &Want)> {
    list.parts.iter().flat_map(|p| p.items.iter().map(move |i| (p.name.as_str(), i.text.as_str(), &i.want))).collect()
}

/// The marks of a list on the same list after its text was changed, item for item. A mark stays with the item of the
/// same words in the same part. Where a part now has more or fewer items of those words, nobody can say which is which,
/// so all of them are open.
fn carried(old: &List, new: &List) -> Vec<State> {
    let (before, after) = (keys(old), keys(new));
    let states: Vec<&State> = old.parts.iter().flat_map(|p| &p.items).map(|i| &i.state).collect();
    after.iter().enumerate().map(|(n, key)| {
        let was: Vec<usize> = (0..before.len()).filter(|i| before[*i] == *key).collect();
        let same = after.iter().filter(|k| *k == key).count();
        let nth = after[..n].iter().filter(|k| *k == key).count();
        if was.len() == same { states[was[nth]].clone() } else { State::Open }
    }).collect()
}

/// The sentence under the count: how the list stands.
fn standing(list: &List) -> String {
    let sum = list.sum();
    let items = || list.parts.iter().flat_map(|p| &p.items);
    // A list that marks no item with "!" says nothing of what may be left out: then every item is needed.
    let none_marked = !items().any(|i| i.must);
    let required_left = items().filter(|i| (i.must || none_marked) && !i.good()).count();
    if sum.all == 0 { "Nothing to check.".to_string() } else if required_left == 0 && sum.against.is_empty() { "All required items are done. The decision to fly is yours.".to_string() } else if required_left == 0 { "All required items are looked at, and some are not good.".to_string() } else { format!("{required_left} required left") }
}

impl Pilot {
    pub fn open_check(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match OnDisk::read(&path) {
            Ok((disk, t)) => {
                let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if self.show_check(title, Some(path.clone()), t, cx) {
                    if let Some(r) = &mut self.check {
                        r.disk = Some(disk);
                    }
                    self.remember(&path);
                    self.bring_back_check(&path, cx);
                }
            }
            Err(e) => self.say(format!("Could not open {}: {e}.", path.display()), false, cx),
        }
    }

    /// Marks, and changed text, that were not saved in this list last time.
    fn bring_back_check(&mut self, at: &Path, cx: &mut Context<Self>) {
        let Some(r) = &self.check else { return };
        let Some(found) = self.drafts.find(at, &r.text) else { return };
        let name = at.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !serde_json::from_str(&found.text).is_ok_and(|v: serde_json::Value| readable(&v)) {
            let told = self.unread(&name, at);
            return self.say(told, false, cx);
        }
        if found.moved_on
            && let Some(d) = self.check.as_mut().and_then(|r| r.disk.as_mut())
        {
            d.behind();
        }
        self.put_back(&found.text, cx);
        let (told, good) = said(&name, found.moved_on);
        self.say(told, good, cx);
    }

    /// The checklist of last time that has no file. False when there is none, and a sentence when it cannot be read.
    pub(crate) fn bring_back_new_check(&mut self, cx: &mut Context<Self>) -> Result<bool, String> {
        let file = unfiled("checklist");
        let Some(found) = self.drafts.find(&file, "") else { return Ok(false) };
        let v: serde_json::Value = serde_json::from_str(&found.text).unwrap_or_default();
        let (Some(title), Some(list), true) = (v["title"].as_str(), v["list"].as_str(), readable(&v)) else { return Err(self.unread("the new checklist", &file)) };
        if !self.show_check(title.into(), None, list.into(), cx) {
            return Err(self.unread("the new checklist", &file));
        }
        self.put_back(&found.text, cx);
        Ok(true)
    }

    /// Puts what was kept onto the list that is open. A mark stays with the item of the same words.
    fn put_back(&mut self, kept: &str, cx: &mut Context<Self>) {
        let v: serde_json::Value = serde_json::from_str(kept).unwrap_or_default();
        let Some(new) = self.check.as_ref().map(|r| r.list.clone()) else { return };
        if let Some(mut old) = v["list"].as_str().and_then(|t| List::read(t).ok()) {
            let marks = v["marks"].as_array().into_iter().flatten().map(state_of);
            for (item, mark) in old.parts.iter_mut().flat_map(|p| &mut p.items).zip(marks) {
                item.state = mark;
            }
            let places = new.parts.iter().enumerate().flat_map(|(p, x)| (0..x.items.len()).map(move |i| (p, i)));
            for ((p, i), state) in places.zip(carried(&old, &new)) {
                if state != State::Open {
                    self.put_item(p, i, state, cx);
                }
            }
        }
        if let Some(typed) = v["edit"].as_str() {
            self.change_list(cx);
            if let Some(a) = self.check.as_ref().and_then(|r| r.edit.clone()) {
                a.update(cx, |a, cx| a.set(typed, cx));
            }
        }
        cx.notify();
    }

    /// Whether the list may be left. Marks that are in no record, and changed text, ask once.
    /// A checklist that was typed, or a record that was begun and is not kept: what the close button would lose.
    pub fn check_unsaved(&self, cx: &gpui::App) -> bool {
        self.check.as_ref().is_some_and(|r| r.edit.as_ref().is_some_and(|a| a.read(cx).text() != r.text) || r.kept.is_none() && r.list.parts.iter().flat_map(|p| &p.items).any(|i| i.state != State::Open))
    }

    pub fn may_leave_check(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.check.as_ref().and_then(|r| {
            let typed = r.edit.as_ref().is_some_and(|a| a.read(cx).text() != r.text);
            let begun = r.kept.is_none() && r.list.parts.iter().flat_map(|p| &p.items).any(|i| i.state != State::Open);
            Loss::of(typed.then_some(Loss::Checklist), begun.then_some(Loss::Record))
        });
        self.asks(loss, |s| s.check.as_mut().map(|r| &mut r.closing), cx)
    }

    /// The box for the number of an item.
    fn number_box(&self, p: usize, i: usize, unit: &str, cx: &mut Context<Self>) -> Entity<Input> {
        let theme = self.theme.clone();
        let b = cx.new(|cx| Input::new(unit, theme, cx));
        cx.subscribe(&b, move |s: &mut Self, b, e, cx| if matches!(e, InputEvent::Changed) {
            let v = quarter_units::typed::number(b.read(cx).text());
            s.set_item(p, i, v.map_or(State::Open, State::Measured), cx);
        }).detach();
        b
    }

    /// Looks at an item again: what was said about it goes, and a number has its box back.
    fn again(&mut self, p: usize, i: usize, cx: &mut Context<Self>) {
        let want = self.check.as_ref().and_then(|r| r.list.parts.get(p)?.items.get(i)).map(|x| x.want.clone());
        let b = match want { Some(Want::Number { unit, .. }) => Some(self.number_box(p, i, &unit, cx)), _ => None };
        if let Some(r) = &mut self.check {
            match b { Some(b) => _ = r.boxes.insert((p, i), b), None => _ = r.boxes.remove(&(p, i)) }
        }
        self.set_item(p, i, State::Open, cx);
    }

    pub fn first_check(&mut self, n: usize, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.first_check(n, cx)) { return }
        let old = self.bring_back_new_check(cx);
        if old != Ok(true) && let Some((name, text)) = LISTS.get(n) {
            self.show_check((*name).into(), None, (*text).into(), cx);
        }
        self.say_back("the new checklist", old, cx);
    }

    fn show_check(&mut self, title: String, path: Option<PathBuf>, text: String, cx: &mut Context<Self>) -> bool {
        let list = match List::read(&text) {
            Ok(l) => l,
            Err(e) => {
                self.say(format!("{title} is not a checklist: {e}."), false, cx);
                return false;
            }
        };
        // Who it is and what flies stays the same from one list to the next.
        let (who, craft) = (self.who.clone(), self.craft.clone());
        let mut boxes = HashMap::new();
        for (p, part) in list.parts.iter().enumerate() {
            for (i, item) in part.items.iter().enumerate() {
                if let Want::Number { unit, .. } = &item.want {
                    boxes.insert((p, i), self.number_box(p, i, unit, cx));
                }
            }
        }
        self.page_changes();
        self.check = Some(Run { title, path, disk: None, text, list, boxes, who, craft, edit: None, kept: None, closing: false, steps: History::default() });
        (self.home, self.open, self.rocket, self.plane, self.book, self.part, self.notice) = (false, None, None, None, None, None, None);
        self.day = None;
        cx.notify();
        true
    }

    fn set_item(&mut self, p: usize, i: usize, s: State, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.check {
            let was = r.states();
            let Some(x) = r.list.parts.get_mut(p).and_then(|x| x.items.get_mut(i)).filter(|x| x.state != s) else { return cx.notify() };
            x.state = s;
            r.steps.push(was);
            (r.kept, r.closing) = (None, false);
        }
        cx.notify();
    }

    /// A name that is typed after the record was saved is not in that record, so it no longer stands for the page.
    pub(crate) fn name_typed(&mut self, e: &InputEvent, cx: &mut Context<Self>) {
        if matches!(e, InputEvent::Changed) && let Some(r) = &mut self.check {
            (r.kept, r.closing) = (None, false);
        }
        cx.notify();
    }

    /// One mark, number or reason back or forth, with its box and what was typed in it.
    pub fn step_check(&mut self, forth: bool, cx: &mut Context<Self>) {
        let Some(r) = self.check.as_mut() else { return };
        if r.edit.is_some() {
            return self.say(format!("Click in the text first. Then {} undoes a change and {} redoes it.", quarter_kit::key_text("ctrl-z"), quarter_kit::key_text("ctrl-y")), true, cx);
        }
        let now = r.states();
        let old = now.clone();
        let Some(to_be) = r.steps.go(forth, || now) else { return };
        for (p, part) in to_be.into_iter().enumerate() {
            for (i, state) in part.into_iter().enumerate() {
                if old.get(p).and_then(|o| o.get(i)) != Some(&state) {
                    self.put_item(p, i, state, cx);
                }
            }
        }
        if let Some(r) = &mut self.check {
            (r.kept, r.closing) = (None, false);
        }
        cx.notify();
    }

    /// Puts an item as it was said to be, with the box that belongs to that. It is no new step.
    fn put_item(&mut self, p: usize, i: usize, state: State, cx: &mut Context<Self>) {
        let want = self.check.as_ref().and_then(|r| r.list.parts.get(p)?.items.get(i)).map(|x| x.want.clone());
        let (b, text) = match (&state, want) {
            (State::Bad(t) | State::Left(t), _) => (Some(self.why_box(p, i, matches!(state, State::Bad(_)), cx)), t.clone()),
            (_, Some(Want::Number { unit, .. })) => (Some(self.number_box(p, i, &unit, cx)), if let State::Measured(v) = state { v.to_string() } else { String::new() }),
            _ => (None, String::new()),
        };
        if let Some(b) = &b {
            b.update(cx, |b, cx| b.set(&text, cx));
        }
        if let Some(r) = &mut self.check {
            match b { Some(b) => _ = r.boxes.insert((p, i), b), None => _ = r.boxes.remove(&(p, i)) }
            if let Some(x) = r.list.parts.get_mut(p).and_then(|x| x.items.get_mut(i)) {
                x.state = state;
            }
        }
    }

    fn why_box(&self, p: usize, i: usize, bad: bool, cx: &mut Context<Self>) -> Entity<Input> {
        let theme = self.theme.clone();
        let b = cx.new(|cx| Input::new(if bad { "What is wrong?" } else { "Why is it not done?" }, theme, cx));
        cx.subscribe(&b, move |s: &mut Self, b, e, cx| if matches!(e, InputEvent::Changed) {
            let t = b.read(cx).text().trim().to_string();
            s.set_item(p, i, if bad { State::Bad(t) } else { State::Left(t) }, cx);
        }).detach();
        b
    }

    /// Asks why, in a box under the item.
    fn why(&mut self, p: usize, i: usize, bad: bool, cx: &mut Context<Self>) {
        let b = self.why_box(p, i, bad, cx);
        if let Some(r) = &mut self.check {
            r.boxes.insert((p, i), b);
        }
        self.set_item(p, i, if bad { State::Bad(String::new()) } else { State::Left(String::new()) }, cx);
    }

    /// Writes the record into the folder "checks" beside the list, or where it is asked for.
    fn keep_check(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.check else { return };
        let text = r.list.record(r.who.read(cx).text().trim(), r.craft.read(cx).text().trim(), &now());
        let name = format!("{}.md", chrono::Local::now().format("%Y-%m-%d-%H%M"));
        if let Some(dir) = r.path.as_ref().and_then(|p| p.parent()).map(|d| d.join("checks")) {
            let to = (1..).map(|n| dir.join(if n == 1 { name.clone() } else { name.replace(".md", &format!("-{n}.md")) })).find(|p| !p.exists());
            return self.write_check(&to.unwrap_or_else(|| dir.join(name)), &text, cx);
        }
        let rx = cx.prompt_for_new_path(&quarter_kit::save::dir(None), Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(f))) = rx.await {
                match crate::kept::with_end(f, "md") {
                    Ok(f) => {
                        quarter_kit::save::used(&f);
                        this.update(cx, |s, cx| s.write_check(&f, &text, cx)).ok();
                    }
                    Err(e) => drop(this.update(cx, |s, cx| s.say(e, false, cx))),
                }
            }
        })
        .detach();
    }

    fn write_check(&mut self, to: &Path, text: &str, cx: &mut Context<Self>) {
        let made = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| quarter_link::whole(to, text));
        match made {
            Ok(()) => {
                if let Some(r) = &mut self.check {
                    r.kept = Some(to.into());
                    self.drafts.done(&r.place());
                }
                self.keep_names(cx);
                self.say(format!("Record saved to {}.", to.display()), true, cx);
            }
            Err(e) => self.say(format!("Record not saved: {e}."), false, cx),
        }
    }

    fn change_list(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme.clone();
        let Some(r) = &mut self.check else { return };
        if let Some(a) = &r.edit {
            let loss = (a.read(cx).text() != r.text).then_some(Loss::Checklist);
            // After Don't save the same step is taken again.
            self.after = Some(Box::new(|s, cx| s.change_list(cx)));
            if self.asks(loss, |s| s.check.as_mut().map(|r| &mut r.closing), cx)
                && let Some(r) = &mut self.check
            {
                // What was discarded is the text. The marks are still there, and have their own question.
                (r.edit, r.closing) = (None, false);
                self.after = None;
            }
            return cx.notify();
        }
        let a = cx.new(|cx| Area::new(&r.text, "", Tongue::Plain, theme, cx));
        cx.subscribe(&a, |s: &mut Self, _, e: &AreaEvent, cx| {
            if let (AreaEvent::Changed, Some(r)) = (e, &mut s.check) {
                r.closing = false;
            }
            cx.notify();
        }).detach();
        r.edit = Some(a);
        cx.notify();
    }

    pub fn save_check(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.check else { return };
        let Some(text) = r.edit.as_ref().map(|a| a.read(cx).text().to_string()) else { return self.keep_check(cx) };
        if let Err(e) = List::read(&text) {
            return self.say(format!("This is not a checklist yet: {e}."), false, cx);
        }
        if let Some(p) = r.path.clone() {
            return self.write_list(p, text, cx);
        }
        let rx = cx.prompt_for_new_path(&quarter_kit::save::dir(None), Some("preflight.check"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(f))) = rx.await {
                this.update(cx, |s, cx| {
                    // The dialog asked only about the name that was typed.
                    let to = if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("check")) {
                        f
                    } else {
                        let to = PathBuf::from(format!("{}.check", f.display()));
                        if to.exists() {
                            return s.say(format!("{} already exists. Choose a different name.", to.display()), false, cx);
                        }
                        to
                    };
                    s.write_list(to, text, cx)
                }).ok();
            }
        })
        .detach();
    }

    fn write_list(&mut self, to: PathBuf, text: String, cx: &mut Context<Self>) {
        // The file that is open is written with care for what somebody else did to it. A new one is just written.
        let done = match self.check.as_mut().and_then(|r| r.disk.as_mut()).filter(|d| d.path == to) {
            Some(d) => d.write(&text).map_err(|e| e.to_string()),
            None => quarter_link::whole(&to, &text).map_err(|e| format!("Not saved: {e}")),
        };
        match done {
            Ok(()) => {
                self.drafts.done(&to);
                self.drafts.done(&unfiled("checklist"));
                // What was ticked and measured stays, for every item that is still the same one.
                let old = self.check.as_ref().map(|r| r.list.clone()).unwrap_or_default();
                self.open_check(to, cx);
                self.carry(&old, cx);
            }
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }

    /// Puts the marks of a list as it was onto the one that is open, on every item that is still the same one.
    fn carry(&mut self, old: &List, cx: &mut Context<Self>) {
        let Some(new) = self.check.as_ref().map(|r| r.list.clone()) else { return };
        let places = new.parts.iter().enumerate().flat_map(|(p, x)| (0..x.items.len()).map(move |i| (p, i)));
        for ((p, i), state) in places.zip(carried(old, &new)) {
            if state != State::Open {
                self.put_item(p, i, state, cx);
            }
        }
        cx.notify();
    }

    /// Shows the list as it is now, when somebody changed its file. A list that is being edited stays, and its Save asks.
    pub fn wake_check(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.check.as_ref().filter(|r| r.edit.is_none() && r.disk.as_ref().is_some_and(OnDisk::changed)) else { return };
        let (Some(path), old) = (r.path.clone(), r.list.clone()) else { return };
        if !path.is_file() {
            return;
        }
        self.open_check(path, cx);
        // One that cannot be read has said why, and the list from before stays.
        if self.check.as_ref().is_some_and(|r| !r.disk.as_ref().is_some_and(OnDisk::changed)) {
            self.carry(&old, cx);
            self.say("The checklist changed on disk. The new version is shown.", false, cx);
        }
    }

    pub fn check_page(&self, r: &Run, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        if let Some(a) = &r.edit {
            return div().flex().flex_1().min_h_0().child(quarter_kit::dock::region(t).flex().flex_col().flex_1().min_h_0()
                .child(div().flex().flex_none().items_center().gap_2().px_4().py_2().child(div().flex_1().text_color(c(t.ink_2)).child("A line with ! is required. \"Battery >= 4.1 V\" asks for a number and checks it.")).child(button(t, "list-leave", "Cancel", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.change_list(cx)))).child(button(t, "list-save", "Save checklist", Some("save"), Kind::Primary, cx.listener(|s, _, _, cx| s.save_check(cx)))))
                .child(div().id("list-text").flex_1().min_h_0().overflow_y_scroll().follows_focus().p_4().child(a.clone())));
        }
        let sum = r.list.sum();
        let next = r.list.next();
        let fill = crate::fill(t);
        let (white, rise) = (c(quarter_kit::tokens::colour(t, "pill")), quarter_kit::float_shadow(t));
        let parts = r.list.parts.iter().enumerate().map(|(p, part)| {
            let good = part.items.iter().filter(|i| i.good()).count();
            div().flex().flex_col().gap(px(quarter_kit::scale::S1)).pt(px(quarter_kit::scale::S5))
                .child(div().flex().items_center().gap_2().pb_1().child(div().text_size(px(quarter_kit::scale::TITLE)).font_weight(FontWeight::SEMIBOLD).child(part.name.clone())).child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("{good} of {}", part.items.len()))))
                .children(part.items.iter().enumerate().map(|(i, x)| {
                    let good = x.good();
                    let bad = matches!(x.state, State::Bad(_)) || (matches!(x.state, State::Measured(_)) && !good) || (x.must && matches!(x.state, State::Left(_)));
                    let number = matches!(x.want, Want::Number { .. });
                    let asks = matches!(x.state, State::Bad(_) | State::Left(_));
                    let up = next == Some((p, i));
                    let group = SharedString::from(format!("row {p} {i}"));
                    let mark = div().flex().flex_none().items_center().justify_center().size(px(22.)).rounded_full().bg(if good { c(t.added_edge) } else { c(quarter_kit::tokens::colour(t, "fill_hover")) }).when(good, |d| d.child(icon("check", 15., c(t.surface)))).when(bad, |d| d.child(icon("x", 14., c(t.removed_edge)))).when(matches!(x.state, State::Left(_)) && !bad, |d| d.child(icon("minus", 14., c(t.ink_3))));
                    let hold = |d: Stateful<Div>| d.invisible().group_hover(group.clone(), |s| s.visible());
                    div().id(SharedString::from(format!("item {p} {i}"))).group(group.clone()).role(Role::CheckBox).aria_label(SharedString::from(x.text.clone())).aria_selected(good).flex().items_center().gap_3().min_h(px(44.)).px_3().py_1().rounded(px(12.))
                        .when(bad, |d| d.bg(c(t.removed_bg)))
                        .when(up && !bad, |d| d.bg(white).shadow(rise.clone()))
                        .when(!up && !bad, |d| d.hover(|h| h.bg(c(t.surface_hover))))
                        .when(!number && !asks, |d| quarter_kit::reach(t, d).cursor_pointer().on_click(cx.listener(move |s, _, _, cx| s.set_item(p, i, if good { State::Open } else { State::Done }, cx))))
                        .child(mark)
                        .child(div().flex_1().min_w_0().child(div().flex().items_center().gap_2().child(div().text_size(px(quarter_kit::scale::BODY)).child(x.text.clone())).when(x.must, |d| d.child(div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child("required")))).when(number, |d| d.child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(x.limit()))))
                        .when(number || asks, |d| d.children(r.boxes.get(&(p, i)).map(|b| div().flex().flex_none().items_center().h(px(32.)).w(px(if asks { 260. } else { 110. })).px_3().rounded_full().bg(fill).child(div().flex_1().min_w_0().child(b.clone())))))
                        .when(!good && !asks, |d| d
                            .child(hold(icon_button(t, SharedString::from(format!("left {p} {i}")), "minus", "Not done. Enter the reason", false, cx.listener(move |s, _, _, cx| { cx.stop_propagation(); s.why(p, i, false, cx) }))))
                            .child(hold(icon_button(t, SharedString::from(format!("bad {p} {i}")), "x", "Failed. Enter the reason", false, cx.listener(move |s, _, _, cx| { cx.stop_propagation(); s.why(p, i, true, cx) })))))
                        .when(asks, |d| d.child(icon_button(t, SharedString::from(format!("again {p} {i}")), "undo-2", "Check again", false, cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.again(p, i, cx);
                        }))))
                }))
        });
        let room = |b: &Entity<Input>| div().flex().items_center().h(px(36.)).px_4().rounded_full().bg(fill).child(div().flex_1().min_w_0().child(b.clone()));
        let part = if sum.all == 0 { 0. } else { sum.done as f32 / sum.all as f32 };
        let items = || r.list.parts.iter().flat_map(|p| p.items.iter());
        // Only what was failed or left out is listed. What is simply not done yet is counted, not repeated.
        let stood: Vec<(bool, String)> = items().filter_map(|i| match &i.state {
            State::Bad(why) => Some((true, if why.is_empty() { i.text.clone() } else { format!("{}: {why}", i.text) })),
            State::Left(why) => Some((false, if why.is_empty() { i.text.clone() } else { format!("{}: {why}", i.text) })),
            State::Measured(_) if !i.good() => Some((true, format!("{}: {}", i.text, i.limit()))),
            _ => None,
        }).collect();
        let side = quarter_kit::dock::region(t).flex().flex_col().flex_none().w(px(320.)).min_h_0().child(div().id("check-side").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_4().gap_3()
            .child(div().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child(format!("{} of {}", sum.done, sum.all)))
            .child(div().h(px(8.)).w_full().rounded_full().bg(fill).child(div().h_full().w(relative(part)).rounded_full().bg(c(if sum.against.is_empty() { t.added_edge } else { t.action }))))
            .child(div().text_color(c(t.ink_2)).line_height(relative(1.45)).child(standing(&r.list)))
            .when(!stood.is_empty(), |d| d.child(div().flex().flex_col().gap_1().pt_2().child(small_title(t, "Failed or not included")).children(stood.iter().take(30).map(|(bad, a)| div().flex().items_start().gap_2().text_size(px(quarter_kit::scale::LABEL)).line_height(relative(1.4)).child(div().flex_none().pt_0p5().child(icon(if *bad { "circle-x" } else { "minus" }, 13., c(if *bad { t.removed_edge } else { t.ink_3 })))).child(div().flex_1().min_w_0().child(a.clone()))))))
            .child(div().pt_2().child(small_title(t, "Record")))
            .child(room(&r.craft)).child(room(&r.who))
            .child(div().flex().justify_end().gap_2().child(button(t, "change-list", "Edit checklist", Some("list-todo"), Kind::Quiet, cx.listener(|s, _, _, cx| s.change_list(cx)))).child(button(t, "keep-check", "Save record", Some("save"), Kind::Primary, cx.listener(|s, _, _, cx| s.keep_check(cx)))))
            .children(r.kept.as_ref().map(|k| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(k.display().to_string())))
            .child(div().pt_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child(if r.path.is_some() { "Records are saved in the folder \"checks\" beside the checklist." } else { "This is a checklist from Pilot. Edit it and save your own copy. Its records are saved beside it." })));
        quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0()
            .child(quarter_kit::dock::region(t).flex_1().min_w_0().min_h_0().child(div().id("check").size_full().overflow_y_scroll().follows_focus().child(div().flex().justify_center().child(div().w_full().max_w(px(720.)).px_5().pt_6().pb_6().child(div().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child(r.list.title.clone())).child(div().pb_4().pt_1().text_color(c(t.ink_2)).line_height(relative(1.45)).child(r.list.about.clone())).children(parts)))))
            .child(side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same words in two parts are two items: a tick or a number stays on the one it was made on when the list is saved.
    #[gpui::test]
    fn a_mark_stays_with_the_item_it_was_made_on(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-check-marks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("quad.check");
        let text = "## Arm 1\n- [ ] ! Prop tight\n## Arm 2\n- [ ] ! Prop tight\n## Battery A\n- [ ] Voltage >= 4.1 V\n## Battery B\n- [ ] Voltage >= 4.1 V\n";
        std::fs::write(&file, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_check(file.clone(), cx));
        s.update(cx, |s, cx| {
            s.set_item(0, 0, State::Done, cx);
            s.set_item(3, 0, State::Measured(4.2), cx);
        });
        // Edit checklist, then Save checklist, with nothing changed.
        s.update(cx, |s, cx| s.change_list(cx));
        s.update(cx, |s, cx| s.save_check(cx));
        cx.run_until_parked();
        let states = |s: &Pilot| s.check.as_ref().unwrap().states().concat();
        assert_eq!(s.read_with(cx, |s, _| states(s)), [State::Done, State::Open, State::Open, State::Measured(4.2)]);
        // A second item of the same words in a part: nobody can say which of the two was ticked, so neither is.
        s.update(cx, |s, cx| s.change_list(cx));
        s.update(cx, |s, cx| {
            let area = s.check.as_ref().unwrap().edit.clone().unwrap();
            area.update(cx, |a, cx| a.set(&text.replace("## Arm 1\n", "## Arm 1\n- [ ] ! Prop tight\n"), cx));
            s.save_check(cx);
        });
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| states(s)), [State::Open, State::Open, State::Open, State::Open, State::Measured(4.2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn keeping<'a>(cx: &'a mut gpui::TestAppContext, drafts: &Path, file: &Path) -> (Entity<Pilot>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| {
            s.drafts.dir = Some(drafts.into());
            s.open_check(file.into(), cx);
        });
        cx.run_until_parked();
        (s, cx)
    }

    fn found(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> (String, Vec<State>, String) {
        s.read_with(cx, |s, cx| {
            let r = s.check.as_ref().unwrap();
            (r.edit.as_ref().map(|a| a.read(cx).text().to_string()).unwrap_or_default(), r.states().concat(), s.notice.clone().map(|n| n.0).unwrap_or_default())
        })
    }

    /// A tick and changed text that are not saved come back after a window that went without a question. The file is
    /// not touched, and when it changed meanwhile that is said and the first Save does not write over it.
    #[gpui::test]
    fn a_typed_checklist_comes_back_after_a_crash(cx0: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("pilot-draft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, drafts) = (dir.join("quad.check"), dir.join("kept"));
        let was = "## Arm\n- [ ] ! Prop tight\n";
        let typed = "## Arm\n- [ ] ! Prop tight\n- [ ] Motor free\n";
        std::fs::write(&file, was).unwrap();
        {
            let (s, cx) = keeping(cx0, &drafts, &file);
            s.update(cx, |s, cx| {
                s.set_item(0, 0, State::Done, cx);
                s.change_list(cx);
            });
            let area = s.read_with(cx, |s, _| s.check.as_ref().unwrap().edit.clone().unwrap());
            area.update(cx, |a, cx| a.set_by_automation(typed, cx));
            cx.run_until_parked();
            cx.executor().advance_clock(std::time::Duration::from_millis(1500));
            cx.run_until_parked();
            cx.update(|w, _| w.remove_window());
        }
        cx0.run_until_parked();
        {
            let (s, cx) = keeping(cx0, &drafts, &file);
            let (text, marks, said) = found(&s, cx);
            assert_eq!((text.as_str(), marks), (typed, vec![State::Done]));
            assert!(said.contains("is back") && !said.contains("changed on disk"), "{said}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), was, "nothing was written to the file");
            cx.update(|w, _| w.remove_window());
        }
        cx0.run_until_parked();
        let other = "## Arm\n- [ ] ! Prop tight\n- [ ] Frame whole\n";
        std::fs::write(&file, other).unwrap();
        let (s, cx) = keeping(cx0, &drafts, &file);
        let (text, marks, said) = found(&s, cx);
        assert_eq!((text.as_str(), marks), (typed, vec![State::Done, State::Open]));
        assert!(said.contains("changed on disk"), "{said}");
        s.update(cx, |s, cx| s.save_check(cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), other, "the first Save asks");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A list that somebody changed is shown as it is now, with the marks that were made.
    #[gpui::test]
    fn a_changed_list_is_shown_and_keeps_its_marks(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-check-woken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("quad.check");
        std::fs::write(&file, "## Arm\n- [ ] ! Prop tight\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_check(file.clone(), cx));
        s.update(cx, |s, cx| s.set_item(0, 0, State::Done, cx));
        std::fs::write(&file, "## Arm\n- [ ] ! Prop tight\n- [ ] ! Frame whole\n").unwrap();
        s.update(cx, |s, cx| s.wake_check(cx));
        assert_eq!(s.read_with(cx, |s, _| s.check.as_ref().unwrap().states().concat()), [State::Done, State::Open]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    fn a_name_typed_after_the_record_is_not_in_it(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_check(0, cx));
        s.update(cx, |s, _| s.check.as_mut().unwrap().kept = Some("record.md".into()));
        s.update(cx, |s, cx| s.who.clone().update(cx, |i, cx| i.set_by_automation("Ana Ruiz", cx)));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.check.as_ref().unwrap().kept.is_none()));
    }

    /// A list that marks no item with "!" needs every item, and nothing is said to be looked at before it is.
    #[test]
    fn a_list_without_marks_counts_what_is_left() {
        let mut l = List::read("- [ ] Props tight\n- [ ] Battery charged\n").unwrap();
        assert_eq!(standing(&l), "2 required left");
        l.parts[0].items[0].state = State::Done;
        assert_eq!(standing(&l), "1 required left");
        l.parts[0].items[1].state = State::Done;
        assert_eq!(standing(&l), "All required items are done. The decision to fly is yours.");
        // With marks, an item without one that failed is looked at and not good.
        let mut l = List::read("- [ ] ! Props tight\n- [ ] Battery charged\n").unwrap();
        l.parts[0].items[0].state = State::Done;
        l.parts[0].items[1].state = State::Bad(String::new());
        assert_eq!(standing(&l), "All required items are looked at, and some are not good.");
    }
}
