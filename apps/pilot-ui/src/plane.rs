//! The page of an aircraft: what it is made of at the left, the aircraft and its curves in the middle, what there is to
//! say about it at the right. Every change is worked out again at once, away from the window.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, Context, Div, Entity, FontWeight, Role, SharedString, Stateful, div, prelude::*, px, relative};
use pilot::plane::balance::{self, Sheet};
use pilot::plane::doc::{self, Body, Control, Item, Moves, Pick, Sort, Station, Surface};
use pilot::plane::section::Section;
use pilot::plane::study::{DIVERGES, DUTCH, NOD, ROLL, SPIRAL, WAVE};
use pilot::plane::{Foils, Grade, Plane, Study};
use quarter_kit::FollowsFocus;
use quarter_kit::chart::{Curve, INKS};
use quarter_kit::disk::Watch;
use quarter_kit::drafts::{Work, said, unfiled};
use quarter_kit::input::{Input, InputEvent};
use quarter_kit::report::{As, keep};
use quarter_kit::solid::{SolidEvent, SolidView};
use quarter_kit::{Kind, button, c, icon, icon_button, small_title};
use quarter_shell::theme::Theme;
use quarter_solid::{Layer, Shape};

use crate::kept::{History, Loss};
use crate::state::Pilot;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Checks,
    Change,
    Motion,
    Balance,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Power,
    Glide,
    Along,
    Foil,
}

/// What the Balance tab shows of the file beside the aircraft.
pub enum Weighed {
    /// The aircraft has no file yet, so there is no place beside it.
    Unsaved,
    /// There is no balance file yet.
    NoFile(PathBuf),
    /// It cannot be read: the reason, with its line.
    Bad(String),
    /// The file, and what is written in it.
    Read(PathBuf, Sheet),
}

/// The weight and balance sheet of an aircraft, kept in a file beside it.
#[derive(Default)]
pub struct Balance {
    pub shown: Option<Weighed>,
    /// Weighed by, Checked by, Approved by: kept in the file beside the limits.
    signers: Option<[Entity<Input>; 3]>,
    /// The names that the boxes were given from the file.
    named: [String; 3],
}

pub struct Craft {
    pub plane: Plane,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    study: Option<Arc<Study>>,
    /// Why it could not be worked out.
    wrong: Option<String>,
    pick: Pick,
    pub tab: Tab,
    pub show: Show,
    boxes: Vec<(usize, Entity<Input>)>,
    name: Option<Entity<Input>>,
    foil: Option<Entity<Input>>,
    undo: History<Plane>,
    /// As it is in its file, or as it was when it was begun.
    saved: Plane,
    pub closing: bool,
    solid: Option<Entity<SolidView>>,
    bodies: Vec<Option<Pick>>,
    foils: Foils,
    ticket: usize,
    watch: Watch,
    bal: Balance,
    /// Why the last change was not taken: Pilot could not open a file with it again.
    refused: Option<String>,
}

impl Craft {
    /// The aircraft when it is not saved.
    pub fn unsaved(&self) -> Option<Work> {
        self.dirty.then(|| Work { file: self.path.clone().unwrap_or_else(|| unfiled("aircraft")), text: self.plane.write(), was: self.saved.write() })
    }

    /// What the Change tab says of a value that was not taken. The first digits of it may have been, so it does not say
    /// that nothing changed.
    fn not_used(&self) -> Option<String> {
        self.refused.as_ref().map(|why| format!("Not used: {why}."))
    }

    /// A name under the weight and balance was typed and is in no file yet.
    fn names_typed(&self, cx: &gpui::App) -> bool {
        self.bal.signers.as_ref().is_some_and(|b| b.iter().zip(&self.bal.named).any(|(i, n)| i.read(cx).text().trim() != n.as_str()))
    }

    /// What would be lost if this page went now.
    pub fn loss(&self, cx: &gpui::App) -> Option<Loss> {
        Loss::of(self.dirty.then_some(Loss::Aircraft), self.names_typed(cx).then_some(Loss::Names))
    }

    pub fn dress(&self, t: &Theme, cx: &mut Context<Pilot>) {
        if let Some(v) = &self.solid {
            v.update(cx, |v, cx| {
                v.theme = t.clone();
                v.again(cx);
            });
        }
        if let Some(i) = &self.bal.signers {
            i.iter().for_each(|i| { i.update(cx, |i, _| i.theme = t.clone()); });
        }
    }
}

/// The way from a folder to a file, with "/" on every system. None when there is none.
fn between(dir: &Path, file: &Path) -> Option<String> {
    let (a, b): (Vec<_>, Vec<_>) = (dir.components().collect(), file.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same == 0 {
        return None;
    }
    let up = std::iter::repeat_n("..".to_string(), a.len() - same);
    Some(up.chain(b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned())).collect::<Vec<_>>().join("/"))
}

/// Whether the text of a box is the number that the aircraft has.
fn used_as_typed(value: f64, text: &str) -> bool {
    quarter_units::typed::number(text.trim()).is_some_and(|v| (v - value).abs() <= 1e-4)
}

fn name_of(p: &Plane, pick: Pick) -> String {
    match pick {
        Pick::Day => "Flight conditions".into(),
        Pick::Power => "Battery and motor".into(),
        Pick::Body => "Fuselage".into(),
        Pick::Surface(i) => p.surfaces.get(i).map_or(String::new(), |s| s.name.clone()),
        Pick::Station(i, k) => p.surfaces.get(i).map_or(String::new(), |s| format!("{}, {}", s.name, station(s, k).to_lowercase())),
        Pick::Control(i) => p.surfaces.get(i).and_then(|s| s.control.as_ref()).map_or(String::new(), |c| control(c.moves).into()),
        Pick::Item(i) => p.items.get(i).map_or(String::new(), |s| s.name.clone()),
    }
}

fn station(s: &Surface, k: usize) -> String {
    if k == 0 { "Root".into() } else if k + 1 == s.stations.len() { "Tip".into() } else { format!("Station {}", k + 1) }
}

fn control(m: Moves) -> &'static str {
    match m {
        Moves::Elevator => "Elevator",
        Moves::Aileron => "Ailerons",
        Moves::Rudder => "Rudder",
        Moves::Elevon => "Elevons",
    }
}

impl Pilot {
    pub fn open_plane(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let watch = Watch::of(&path);
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Plane::whole(&t)) {
            Ok(p) => {
                self.remember(&path);
                self.show_plane(p, Some(path), watch, cx);
            }
            Err(e) => self.say(format!("Could not open {}: {e}.", path.file_name().unwrap_or_default().to_string_lossy()), false, cx),
        }
    }

    pub fn first_plane(&mut self, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.first_plane(cx)) { return }
        let old = self.bring_back_new_plane(cx);
        if old != Ok(true) && let Ok(p) = Plane::read(doc::FIRST) {
            self.show_plane(p, None, Watch::default(), cx);
        }
        self.say_back("the new aircraft", old, cx);
    }

    /// The new aircraft of last time that was never saved. False when there is none, and a sentence when it cannot be read.
    pub(crate) fn bring_back_new_plane(&mut self, cx: &mut Context<Self>) -> Result<bool, String> {
        let file = unfiled("aircraft");
        let Some(found) = self.drafts.find(&file, "") else { return Ok(false) };
        let Ok(plane) = Plane::read(&found.text) else { return Err(self.unread("the new aircraft", &file)) };
        self.show_plane(plane, None, Watch::default(), cx);
        if let (Some(d), Ok(first)) = (&mut self.plane, Plane::read(doc::FIRST)) {
            d.dirty = d.plane != first;
            d.saved = first;
        }
        Ok(true)
    }

    /// Shows the file as it is now, when somebody else changed it and nothing here would be lost.
    pub fn wake_plane(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.plane.as_ref().filter(|d| !d.dirty).and_then(|d| d.path.clone().filter(|p| d.watch.changed(p))) else { return };
        if p.is_file() {
            // Names that were typed belong to the balance file, so a new aircraft file does not take them away.
            let typed = self.plane.as_mut().filter(|d| d.names_typed(cx)).map(|d| std::mem::take(&mut d.bal));
            self.open_plane(p, cx);
            if let (Some(bal), Some(d)) = (typed, &mut self.plane) {
                d.bal = bal;
            }
        }
    }

    /// Weighs the parts again that came from Statics: when the file is opened, and when the window comes to the front.
    pub fn weigh_plane(&mut self, cx: &mut Context<Self>) {
        if self.plane.as_ref().is_some_and(|d| d.tab == Tab::Balance) {
            self.load_balance(cx);
        }
        let Some(d) = &mut self.plane else { return };
        let Some(dir) = d.path.as_deref().and_then(Path::parent).map(Path::to_path_buf) else { return };
        let old = d.plane.clone();
        let (moved, say) = d.plane.weigh(&dir);
        if moved {
            d.undo.push(old);
            (d.dirty, d.closing) = (d.plane != d.saved, false);
            self.plane_boxes(cx);
            self.work_plane(cx);
            self.say("The CG now uses the mass from Statics.", true, cx);
        }
        if let Some(s) = say.into_iter().next() {
            self.say(format!("{s}."), false, cx);
        }
    }

    /// Which item of which file is in this place.
    fn item_named(&self, i: usize) -> Option<(Option<PathBuf>, String)> {
        self.plane.as_ref().and_then(|d| d.plane.items.get(i).map(|x| (d.path.clone(), x.name.clone())))
    }

    /// Asks for the part that an item is.
    fn item_part(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(dir) = self.plane.as_ref().and_then(|d| d.path.as_deref()).and_then(Path::parent).map(Path::to_path_buf) else {
            return self.say("Save the aircraft first. The link to the part is relative to its folder.", false, cx);
        };
        let asked = self.item_named(i);
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Use its mass".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let Some(f) = p.into_iter().next() else { return };
            this.update(cx, |s, cx| {
                // Another aircraft, or another item in this place, must not get the mass.
                if s.item_named(i) != asked {
                    return s.say("The item is not there any more, so nothing was changed.", false, cx);
                }
                // Seen from the aircraft, so that the folder can be moved as a whole.
                let Some(from) = between(&dir, &f) else { return s.say("That part is on a different drive, so the link would break when the folder moves.", false, cx) };
                if f.extension().is_none_or(|e| !e.eq_ignore_ascii_case("part")) {
                    return s.say("Only Statics parts (.part) have a mass. Draw the part in Statics, or save it there as a .part file.", false, cx);
                }
                let Some(g) = quarter_link::told::ask(&f).and_then(|t| t.one(quarter_link::told::MASS)) else { return s.say("This part has no mass yet. Open it in Statics and save it once.", false, cx) };
                s.change_plane(cx, |d| if let Some(x) = d.plane.items.get_mut(i) { (x.from, x.mass) = (from, (g * 100.).round() / 100.) });
                s.plane_boxes(cx);
                s.weigh_plane(cx);
            })
            .ok();
        })
        .detach();
    }

    fn show_plane(&mut self, plane: Plane, path: Option<PathBuf>, watch: Watch, cx: &mut Context<Self>) {
        self.page_changes();
        // What was changed in it last time and not saved is in it again, one step after the file as it is.
        let saved = plane.clone();
        let (mut plane, mut watch, mut undo, mut back, mut lost) = (plane, watch, History::default(), None, None);
        if let Some(p) = &path
            && let Some(found) = self.drafts.find(p, &saved.write())
        {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match Plane::read(&found.text) {
                Ok(changed) => {
                    undo.push(std::mem::replace(&mut plane, changed));
                    if found.moved_on {
                        watch.behind();
                    }
                    back = Some((name, found.moved_on));
                }
                Err(_) => lost = Some(self.unread(&name, p)),
            }
        }
        let foils = Foils::beside(path.as_deref().and_then(Path::parent));
        self.plane = Some(Craft { dirty: back.is_some(), saved, plane, path, study: None, wrong: None, pick: Pick::Surface(0), tab: Tab::Checks, show: Show::Power, boxes: vec![], name: None, foil: None, undo, closing: false, solid: None, bodies: vec![], foils, ticket: self.ticket.wrapping_mul(1 << 20), watch, bal: Balance::default(), refused: None });
        (self.home, self.open, self.other, self.rocket, self.check, self.book, self.part, self.notice) = (false, None, None, None, None, None, None, None);
        self.day = None;
        self.plane_boxes(cx);
        self.work_plane(cx);
        if let Some((name, moved_on)) = back {
            let (told, good) = said(&name, moved_on);
            self.say(told, good, cx);
        }
        self.weigh_plane(cx);
        if let Some(told) = lost {
            self.say(told, false, cx);
        }
        cx.notify();
    }

    /// Works it out away from the window. While a newer change is on its way, an older answer is thrown away.
    fn work_plane(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        d.ticket += 1;
        let (p, mut foils, ticket) = (d.plane.clone(), d.foils.clone(), d.ticket);
        let work = cx.background_spawn(async move {
            let s = Study::new(&p, &mut foils);
            let (solid, of, ghost) = pilot::plane::solid::model(&p, s.as_ref().ok(), &mut foils);
            (s, Shape::new(solid), of, Shape::new(ghost), foils)
        });
        cx.spawn(async move |this, cx| {
            let (study, solid, of, ghost, foils) = work.await;
            this.update(cx, |s, cx| {
                let Some(d) = s.plane.as_mut().filter(|d| d.ticket == ticket) else { return };
                d.foils = foils;
                d.bodies = of;
                match study {
                    Ok(x) => (d.study, d.wrong) = (Some(Arc::new(x)), None),
                    Err(e) => d.wrong = Some(e),
                }
                let mut layers = vec![Layer::of(Arc::new(solid))];
                if !ghost.model.points.is_empty() {
                    layers.push(Layer { ghost: true, ..Layer::of(Arc::new(ghost)) });
                }
                s.plane_solid(layers, cx);
                s.draw_plane(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn plane_solid(&mut self, layers: Vec<Layer>, cx: &mut Context<Self>) {
        let theme = self.theme.clone();
        let Some(d) = &mut self.plane else { return };
        if let Some(v) = &d.solid {
            return v.update(cx, |v, cx| v.show(layers, cx));
        }
        let v = cx.new(|cx| {
            let mut v = SolidView::new(theme, layers);
            v.hint = "Drag to rotate. Click a part to change it. Blue is the CG, red the neutral point.".into();
            v.edges = false;
            v.look_from(-38., 24., cx);
            v
        });
        cx.subscribe(&v, |s, v, _: &SolidEvent, cx| {
            let Some((layer, face)) = v.read(cx).picked.last().map(|p| (p.layer, p.face as usize)) else { return };
            let Some(d) = &mut s.plane else { return };
            let body = v.read(cx).layers.get(layer).and_then(|l| l.shape.body_of(face));
            let pick = if layer == 0 { body.and_then(|b| d.bodies.get(b).copied().flatten()) } else { Some(Pick::Body) };
            if let Some(p) = pick {
                s.pick_plane(p, cx);
            }
        })
        .detach();
        d.solid = Some(v);
    }

    fn pick_plane(&mut self, p: Pick, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        (d.pick, d.tab, d.refused) = (p, Tab::Change, None);
        if matches!(p, Pick::Station(..)) && d.show == Show::Foil {
            self.draw_plane(cx);
        }
        self.plane_boxes(cx);
        cx.notify();
    }

    /// Keeps the aircraft as it was, changes it, and works it out again. A change that Pilot's own reader refuses is not
    /// taken: saved, it would be a file that cannot be opened again. The page says why.
    fn change_plane(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Craft)) {
        let Some(d) = &mut self.plane else { return };
        let (old, at) = (d.plane.clone(), (d.pick, d.tab));
        f(d);
        d.refused = None;
        if d.plane == old {
            return cx.notify();
        }
        if let Err(why) = Plane::read(&d.plane.write()) {
            (d.plane, (d.pick, d.tab)) = (old, at);
            d.refused = Some(why);
            return cx.notify();
        }
        d.undo.push(old);
        (d.dirty, d.closing) = (d.plane != d.saved, false);
        self.work_plane(cx);
        cx.notify();
    }

    /// One step back or forth. What was saved meanwhile is not what is shown then, so it counts as changed.
    pub fn step_plane(&mut self, forth: bool, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        let now = d.plane.clone();
        let Some(p) = d.undo.go(forth, || now) else { return };
        d.plane = p;
        d.refused = None;
        (d.dirty, d.closing) = (d.plane != d.saved, false);
        let there = match d.pick {
            Pick::Surface(i) | Pick::Control(i) => i < d.plane.surfaces.len(),
            Pick::Station(i, k) => d.plane.surfaces.get(i).is_some_and(|s| k < s.stations.len()),
            Pick::Item(i) => i < d.plane.items.len(),
            _ => true,
        };
        if !there {
            d.pick = Pick::Surface(0);
        }
        self.plane_boxes(cx);
        self.work_plane(cx);
        cx.notify();
    }

    fn one_box(&self, value: &str, hint: &str, cx: &mut Context<Self>, then: impl Fn(&mut Self, String, &mut Context<Self>) + 'static) -> Entity<Input> {
        let t = self.theme.clone();
        let input = cx.new(|cx| {
            let mut i = Input::new(hint, t, cx);
            i.set(value, cx);
            i
        });
        cx.subscribe(&input, move |s: &mut Self, i, e, cx| {
            if matches!(e, InputEvent::Changed) {
                let text = i.read(cx).text().trim().to_string();
                then(s, text, cx);
            }
        })
        .detach();
        input
    }

    fn plane_boxes(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        let pick = d.pick;
        let values: Vec<f64> = d.plane.fields(pick).into_iter().map(|f| *f.value).collect();
        let name = match pick {
            Pick::Surface(_) | Pick::Item(_) => Some(name_of(&d.plane, pick)),
            _ => None,
        };
        let foil = if let Pick::Station(i, k) = pick { d.plane.surfaces.get(i).and_then(|s| s.stations.get(k)).map(|t| t.foil.clone()) } else { None };
        let boxes = values.into_iter().enumerate().map(|(i, v)| {
            let text = pilot::flight::short((v * 1e4).round() / 1e4);
            (i, self.one_box(&text, "", cx, move |s, text, cx| {
                // Half a number changes nothing yet.
                let Some(v) = quarter_units::typed::number(&text).filter(|v| v.abs() < 1e7) else { return };
                s.change_plane(cx, |d| {
                    let Some(f) = d.plane.fields(pick).into_iter().nth(i) else { return };
                    let own = f.name == "Mass" && *f.value != v;
                    *f.value = v;
                    // A weight of its own, from now on: else the one from Statics would come back over it.
                    if let (true, Pick::Item(k)) = (own, pick) {
                        d.plane.items[k].from.clear();
                    }
                });
            }))
        }).collect();
        let name = name.map(|n| self.one_box(&n, "Name", cx, move |s, text, cx| {
            if !text.is_empty() {
                s.change_plane(cx, |d| match pick {
                    Pick::Surface(i) => d.plane.surfaces[i].name = text,
                    Pick::Item(i) => d.plane.items[i].name = text,
                    _ => {}
                });
            }
        }));
        let foil = foil.map(|n| self.one_box(&n, "naca2412, or a .dat file", cx, move |s, text, cx| {
            let Some(d) = &mut s.plane else { return };
            // Only one that exists, so that a half-typed number does not empty the page.
            if let (Pick::Station(i, k), Ok(_)) = (pick, d.foils.get(&text)) {
                s.change_plane(cx, |d| d.plane.surfaces[i].stations[k].foil = text);
            }
        }));
        if let Some(d) = &mut self.plane {
            (d.boxes, d.name, d.foil) = (boxes, name, foil);
        }
    }

    /// Whether it may be left: one with changes asks once.
    pub fn may_leave_plane(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.plane.as_ref().and_then(|d| d.loss(cx));
        self.asks(loss, |s| s.plane.as_mut().map(|d| &mut d.closing), cx)
    }

    pub fn save_plane(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.plane else { return };
        if let Some(p) = d.path.clone() {
            let (changed, names) = (d.dirty, d.names_typed(cx));
            // With only a name typed, the file of the aircraft stays as it is.
            if changed || !names {
                self.plane_to(&p, cx);
            }
            // An aircraft that was not saved has said why.
            if names && self.plane.as_ref().is_some_and(|d| !d.dirty) {
                self.save_plane_names(&p, changed, cx);
            }
            return;
        }
        let rx = cx.prompt_for_new_path(&quarter_kit::save::dir(None), Some(&format!("{}.plane", d.plane.name.to_lowercase().replace(' ', "-"))));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                match crate::kept::with_end(p, "plane") {
                    Ok(p) => {
                        quarter_kit::save::used(&p);
                        this.update(cx, |s, cx| s.plane_to(&p, cx)).ok();
                    }
                    Err(e) => drop(this.update(cx, |s, cx| s.say(e, false, cx))),
                }
            }
        })
        .detach();
    }

    /// Save on this page, for the names under the weight and balance. `changed`: the aircraft was saved just now too.
    fn save_plane_names(&mut self, path: &Path, changed: bool, cx: &mut Context<Self>) {
        let file = balance::file_for(path);
        let saved = if changed { format!("Saved {}. ", path.file_name().unwrap_or_default().to_string_lossy()) } else { String::new() };
        match self.balance_names(&file, cx) {
            Ok(_) => {
                self.load_balance(cx);
                self.say(format!("{saved}Names saved to {}.", file.display()), true, cx);
            }
            Err(e) => self.say(format!("{saved}{e}. The names under Balance are not saved."), false, cx),
        }
    }

    fn plane_to(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        if !d.watch.may_write(path) {
            return self.say(quarter_kit::disk::CHANGED, false, cx);
        }
        match quarter_link::whole(path, d.plane.write()) {
            Ok(()) => {
                d.saved = d.plane.clone();
                (d.path, d.dirty, d.closing) = (Some(path.to_path_buf()), false, false);
                self.drafts.done(path);
                self.drafts.done(&unfiled("aircraft"));
                d.watch.set(Some(path));
                d.foils.dir = path.parent().map(Path::to_path_buf);
                self.remember(path);
                self.say(format!("Saved {}.", path.file_name().unwrap_or_default().to_string_lossy()), true, cx);
            }
            Err(e) => {
                self.say(format!("Not saved: {e}."), false, cx);
            }
        }
    }

    /// The section that the curves of an airfoil are about: that of the picked station, or the root of the wing.
    fn plane_foil(d: &Craft) -> Option<(String, f64)> {
        let (i, k) = match d.pick { Pick::Station(i, k) => (i, k), Pick::Surface(i) | Pick::Control(i) => (i, 0), _ => (0, 0) };
        let t = d.plane.surfaces.get(i)?.stations.get(k)?;
        let (rho, thick) = d.plane.day.air();
        Some((t.foil.clone(), rho * d.study.as_ref()?.cruise.speed * t.chord / 1e3 / thick))
    }

    fn draw_plane(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.plane else { return };
        let Some(s) = d.study.clone() else { return };
        let curve = |name: &str, unit, i: usize, x: &Rc<Vec<f64>>, y: Vec<f64>, dashed| Curve { name: name.to_string().into(), unit, ink: c(INKS[i]), x: x.clone(), y: Rc::new(y), run: 0, dashed };
        let of = |f: &dyn Fn(&pilot::plane::study::Point) -> f64| s.speeds.iter().map(f).collect::<Vec<_>>();
        let (axis, unit, curves, at) = match d.show {
            Show::Power => {
                let x = Rc::new(of(&|p| p.speed));
                let mut v = vec![curve("power", "W", 0, &x, of(&|p| p.power), false)];
                if d.plane.power.most > 0. {
                    v.push(curve("max power", "W", 1, &x, of(&|_| d.plane.power.most + d.plane.power.systems), true));
                }
                if d.plane.power.battery > 0. && !s.energy_beyond(&d.plane) {
                    v.push(curve("range", "m", 2, &x, of(&|p| p.range), false));
                }
                ("speed", "m/s", v, Some(s.cruise.speed))
            }
            Show::Glide => {
                let x = Rc::new(of(&|p| p.speed));
                ("speed", "m/s", vec![curve("glide", "", 0, &x, of(&|p| p.glide()), false), curve("drag", "N", 1, &x, of(&|p| p.force), false), curve("induced drag", "N", 2, &x, of(&|p| p.force * p.induced / p.drag), false), curve("fuselage drag", "N", 3, &x, of(&|p| p.force * p.body / p.drag), false)], Some(s.cruise.speed))
            }
            Show::Along => {
                let x = Rc::new(s.along.iter().map(|a| a[0] * 100.).collect::<Vec<_>>());
                ("half span", "%", vec![curve("local lift coefficient", "", 0, &x, s.along.iter().map(|a| a[1]).collect(), false), curve("max of the airfoil", "", 1, &x, s.along.iter().map(|a| a[2]).collect(), true)], None)
            }
            Show::Foil => {
                let Some((name, re)) = Self::plane_foil(d) else { return };
                let Some(f) = d.foils.get(&name).ok().and_then(|f| Section::new(&f.0).ok()) else { return };
                let v: Vec<_> = (-20..=36).map(|i| f.at(f64::from(i) * 0.5, re)).collect();
                let x = Rc::new(v.iter().map(|a| a.angle).collect::<Vec<_>>());
                ("angle", "°", vec![curve("lift", "", 0, &x, v.iter().map(|a| a.lift).collect(), false), curve("lift-to-drag ratio", " ", 2, &x, v.iter().map(|a| a.lift / a.drag).collect(), false), curve("drag", "  ", 1, &x, v.iter().map(|a| a.drag).collect(), false)], None)
            }
        };
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            h.hole = None;
            (h.axis, h.axis_unit) = (axis.into(), unit);
            h.cursors = at.into_iter().collect();
            h.fit(cx);
        });
    }

    // ---------- drawing

    pub fn plane_page(&self, d: &Craft, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let facts = d.study.as_ref().map(|s| {
            // A range and a climb that cannot be stand under Not checked, and not here.
            let (p, has) = (&d.plane.power, d.plane.power.battery > 0. && !s.energy_beyond(&d.plane));
            let mut cells: Vec<(&'static str, String, String)> = vec![
                ("Mass", format!("{:.0} g", s.weight.mass * 1e3), format!("{:.0} g/dm²", s.loading / 9.80665 * 10.)),
                ("CG", format!("{:.0} mm", s.weight.at[0] * 1e3), format!("static margin {:.0} %", s.margin() * 100.)),
                ("Stall speed", format!("{:.1} m/s", s.stall), format!("CL max {:.2}", s.most_lift)),
                (if d.plane.day.speed > 0. { "Cruise speed" } else { "Best range speed" }, format!("{:.1} m/s", s.cruise.speed), format!("{:.0} W, pitch {:.1}°", s.cruise.power, s.cruise.angle)),
                ("Glide ratio", format!("{:.1}", s.cruise.glide()), format!("drag {:.2} N", s.cruise.force)),
            ];
            if has {
                cells.push(("Range", format!("{:.0} km", s.cruise.range / 1e3), format!("in {:.0} min", s.cruise.time / 60.)));
                cells.push(("Max flight time", format!("{:.0} min", s.longest.time / 60.), format!("at {:.1} m/s", s.longest.speed)));
            }
            if p.most > 0. && !s.climb_beyond() {
                cells.push(("Climb rate", format!("{:.1} m/s", s.climb), s.top_speed.map_or(String::new(), |v| format!("max speed {v:.0} m/s"))));
            }
            crate::cards::stat_card(t, cells)
        });
        let me = cx.entity().downgrade();
        let shown = [Show::Power, Show::Glide, Show::Along, Show::Foil];
        let track = quarter_kit::pieces::text_segments(t, "plane-curves", &["Power", "Drag", "Lift distribution", "Airfoil"], shown.iter().position(|x| *x == d.show).unwrap_or(0), self.at[3], 114., move |i, _, cx| {
            _ = me.update(cx, |s, cx| {
                if let Some(d) = &mut s.plane {
                    d.show = shown[i];
                }
                s.draw_plane(cx);
                cx.notify();
            })
        });
        let legend: Vec<(SharedString, gpui::Hsla)> = self.chart.read(cx).curves.iter().map(|x| (x.name.clone(), x.ink)).collect();
        let about = match d.show {
            Show::Foil => Self::plane_foil(d).map(|(n, re)| format!("{n} at a Reynolds number of {:.0} 000", re / 1e3)),
            Show::Along => Some("Stall starts where the two lines are closest".into()),
            _ => None,
        };
        let curves = div().flex().flex_none().flex_wrap().min_w_0().items_center().gap_x_1().gap_y_1p5().px_3().pt_1p5()
            .child(track)
            .child(div().w(px(14.)))
            .children(legend.into_iter().map(|(n, ink)| div().flex().items_center().gap_1p5().pr_3().text_size(px(quarter_kit::scale::LABEL)).child(div().w(px(14.)).h(px(3.)).rounded_full().bg(ink)).child(n)))
            .child(div().flex_1())
            .children(about.map(|a| div().min_w_0().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(a)));
        quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0()
            .child(self.plane_parts(d, cx))
            .child(
                quarter_kit::dock::region(t).flex().flex_col().flex_1().min_w_0().min_h_0()
                    .child(div().relative().flex_none().h(relative(0.42)).children(d.solid.clone()).when(d.solid.is_none(), |x| x.child(div().p_4().child(quarter_kit::busy(t, "pilot", d.ticket, cx)))))
                    .children(d.wrong.as_ref().map(|w| div().flex().flex_none().items_center().gap_2().px_4().py_2().bg(c(t.removed_bg)).text_color(c(t.removed_ink)).child(icon("circle-x", 16., c(t.removed_edge))).child(div().flex_1().child(format!("Calculation failed: {w}. The numbers shown are from before this change.")))))
                    .children(facts)
                    .child(curves)
                    .child(div().flex_1().min_h_0().px_1().pb_1().child(self.chart.clone())),
            )
            .child(self.plane_side(d, cx))
    }

    fn plane_parts(&self, d: &Craft, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let row = |id: String, name: String, more: String, deep: bool, p: Pick| -> Stateful<Div> {
            let on = d.pick == p && d.tab == Tab::Change;
            quarter_kit::reach(t, div().id(SharedString::from(id))).role(Role::ListItem).aria_label(SharedString::from(name.clone())).aria_selected(on).flex().flex_none().items_center().gap_2().h(px(32.)).pr_3().pl(px(if deep { 28. } else { 12. })).rounded_full().cursor_pointer().when(on, |d| d.bg(crate::fill(&t)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover))))
                .child(div().flex_1().min_w_0().truncate().when(deep, |d| d.text_color(c(t.ink_2))).child(name))
                .child(div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(more))
                .on_click(cx.listener(move |s, _, _, cx| s.pick_plane(p, cx)))
        };
        let head = |name: &'static str| div().flex_none().px_3().pt_3().pb_1().child(small_title(t, name));
        let g = |m: f64| format!("{m:.0} g");
        let p = &d.plane;
        let mut list: Vec<AnyElement> = vec![row("p-day".into(), "Flight conditions".into(), String::new(), false, Pick::Day).into_any_element(), row("p-power".into(), "Battery and motor".into(), format!("{:.0} Wh", p.power.battery), false, Pick::Power).into_any_element(), head("Shape").into_any_element()];
        if let Some(b) = &p.body {
            list.push(row("p-body".into(), "Body".into(), g(b.mass), false, Pick::Body).into_any_element());
        }
        for (i, s) in p.surfaces.iter().enumerate() {
            list.push(row(format!("p-s{i}"), s.name.clone(), g(s.mass), false, Pick::Surface(i)).into_any_element());
            list.extend((0..s.stations.len()).map(|k| row(format!("p-s{i}-{k}"), station(s, k), format!("{:.0}", s.stations[k].chord), true, Pick::Station(i, k)).into_any_element()));
            list.extend(s.control.as_ref().map(|c| row(format!("p-c{i}"), control(c.moves).into(), format!("{:.0} %", c.part * 100.), true, Pick::Control(i)).into_any_element()));
        }
        list.push(head("Payload and systems").into_any_element());
        list.extend(p.items.iter().enumerate().map(|(i, x)| row(format!("p-i{i}"), x.name.clone(), g(x.mass), false, Pick::Item(i)).into_any_element()));
        let more = |id: &'static str, name: &'static str| quarter_kit::reach(t, div().id(id)).role(Role::Button).aria_label(SharedString::from(format!("Add: {name}"))).flex().items_center().gap_1().h(px(32.)).px_3().rounded_full().bg(crate::fill(&t)).cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).hover(|h| h.bg(c(t.surface_hover))).child(icon("plus", 13., c(t.ink))).child(name);
        quarter_kit::dock::region(t).flex().flex_col().flex_none().w(px(246.)).min_h_0()
            .child(div().flex_none().px_4().pt_4().pb_2().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child("Aircraft"))
            .child(div().id("plane-parts").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_3().pb_2().children(list))
            .child(
                div().flex().flex_none().flex_wrap().gap_1p5().p_2p5()
                    .child(more("add-item", "Part").on_click(cx.listener(|s, _, _, cx| {
                        s.change_plane(cx, |d| {
                            let at = d.study.as_ref().map_or(0., |s| s.weight.at[0] * 1e3).round();
                            d.plane.items.push(Item { name: format!("Part {}", d.plane.items.len() + 1), mass: 50., from: String::new(), at: [at, 0., 0.], size: [40., 40., 30.] });
                            (d.pick, d.tab) = (Pick::Item(d.plane.items.len() - 1), Tab::Change);
                        });
                        s.plane_boxes(cx);
                    })))
                    .child(more("add-tail", "Tail").on_click(cx.listener(|s, _, _, cx| s.add_surface(Sort::Tail, cx))))
                    .child(more("add-fin", "Fin").on_click(cx.listener(|s, _, _, cx| s.add_surface(Sort::Fin, cx))))
                    .child(more("add-wing", "Wing").on_click(cx.listener(|s, _, _, cx| s.add_surface(Sort::Wing, cx))))
                    .when(p.body.is_none(), |d| d.child(more("add-body", "Fuselage").on_click(cx.listener(|s, _, _, cx| {
                        s.change_plane(cx, |d| {
                            d.plane.body = Some(Body { at: [0.; 3], length: 1000., width: 100., height: 100., mass: 300. });
                            (d.pick, d.tab) = (Pick::Body, Tab::Change);
                        });
                        s.plane_boxes(cx);
                    })))),
            )
    }

    fn add_surface(&mut self, sort: Sort, cx: &mut Context<Self>) {
        self.change_plane(cx, |d| {
            let wing = d.plane.surfaces.iter().find(|s| s.sort == Sort::Wing).cloned();
            // Sizes that suit the wing that is there.
            let (half, chord, at) = wing.map_or((1000., 200., [300., 0., 50.]), |w| (w.stations.last().map_or(1000., |s| s.y), w.stations[0].chord, w.at));
            let round = |x: f64| (x / 5.).round() * 5.;
            let (name, long, root, moves, back) = match sort {
                Sort::Wing => ("Second wing", half * 0.8, chord * 0.8, Moves::Aileron, half * 0.6),
                Sort::Tail => ("Tailplane", half * 0.3, chord * 0.6, Moves::Elevator, half * 0.75),
                Sort::Fin => ("Fin", half * 0.22, chord * 0.7, Moves::Rudder, half * 0.75),
            };
            let foil = if sort == Sort::Wing { "naca2412" } else { "naca0010" };
            let st = |y: f64, x: f64, chord: f64| Station { y: round(y), x: round(x), z: 0., chord: round(chord), twist: 0., foil: foil.into() };
            let n = d.plane.surfaces.iter().filter(|s| s.name.starts_with(name)).count();
            d.plane.surfaces.push(Surface { name: if n == 0 { name.into() } else { format!("{name} {}", n + 1) }, sort, at: [round(at[0] + back), 0., round(at[2])], set: 0., mass: 60., pair: false, stations: vec![st(0., 0., root), st(long, root * 0.2, root * 0.7)], control: Some(Control { moves, part: 0.3, from: if sort == Sort::Wing { 0.55 } else { 0. }, to: if sort == Sort::Wing { 0.95 } else { 1. }, travel: 20. }) });
            (d.pick, d.tab) = (Pick::Surface(d.plane.surfaces.len() - 1), Tab::Change);
        });
        if let Some(why) = self.plane.as_ref().and_then(|d| d.refused.clone()) {
            return self.say(format!("Not added: {why}. Its size comes from the wing, so make the wing larger first."), false, cx);
        }
        self.plane_boxes(cx);
    }

    fn plane_side(&self, d: &Craft, cx: &Context<Self>) -> AnyElement {
        let t = &self.theme;
        let bad = d.study.as_ref().map_or(0, |s| s.checks.iter().filter(|c| c.grade != Grade::Fine).count());
        let me = cx.entity().downgrade();
        let body: AnyElement = match d.tab {
            Tab::Checks => self.plane_checks(d),
            Tab::Change => self.plane_change(d, cx),
            Tab::Motion => self.plane_motion(d),
            Tab::Balance => self.plane_balance(d, cx),
        };
        let (title, at) = match d.tab {
            Tab::Checks => (if bad > 0 { format!("Checks ({bad})") } else { "Checks".into() }, 0),
            Tab::Change => ("Change".to_string(), 1),
            Tab::Motion => ("Stability".to_string(), 2),
            Tab::Balance => ("Weight and balance".to_string(), 3),
        };
        let track = quarter_kit::pieces::text_segments(t, "plane-track", &["Checks", "Change", "Stability", "Balance"], at, self.at[1], 80., move |i, _, cx| {
            _ = me.update(cx, |s, cx| {
                if let Some(d) = &mut s.plane {
                    d.tab = [Tab::Checks, Tab::Change, Tab::Motion, Tab::Balance][i];
                }
                if i == 3 {
                    s.load_balance(cx);
                }
                cx.notify();
            })
        });
        quarter_kit::pieces::side_panel(t, "plane-side", title, track, body)
    }

    fn plane_checks(&self, d: &Craft) -> AnyElement {
        let t = &self.theme;
        let Some(s) = &d.study else { return div().into_any_element() };
        div().id("plane-checks").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px(px(24.)).py_2().gap_1()
            .children(s.checks.iter().map(|k| {
                let (name, ink, bg) = match k.grade { Grade::Stop => ("circle-x", t.removed_edge, t.removed_bg), Grade::Look => ("alert", t.changed_edge, t.changed_bg), Grade::Fine => ("circle-check", t.added_edge, quarter_kit::tokens::colour(t, "fill")) };
                crate::cards::finding(t, name, ink, bg, k.title.clone(), k.detail.clone())
            }))
            .child(div().px_1().pt_1().child(small_title(t, "Not checked")))
            .children(s.not_checked.iter().map(|n| div().px_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(n.clone())))
            .child(div().p_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child("This is a calculation, not permission to fly. Weigh the finished aircraft and measure its CG before the first flight."))
            .into_any_element()
    }

    fn plane_change(&self, d: &Craft, cx: &Context<Self>) -> AnyElement {
        let t = &self.theme;
        let field = |input: &Entity<Input>| div().h(px(28.)).px_2().flex().items_center().rounded(px(10.)).bg(c(t.surface_hover)).child(input.clone());
        let line = |name: &str, unit: &str, input: &Entity<Input>| div().flex().flex_none().items_center().gap_2().child(div().flex_1().child(name.to_string())).child(field(input).w(px(96.))).child(div().w(px(34.)).text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(unit.to_string()));
        let mut p = d.plane.clone();
        let names: Vec<(&str, &str, f64)> = p.fields(d.pick).into_iter().map(|f| (f.name, f.unit, *f.value)).collect();
        // Half a number changes nothing, and that is said under its box.
        let kept = |value: f64, input: &Entity<Input>| (!used_as_typed(value, input.read(cx).text())).then(|| div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(format!("Not used as typed. The calculation uses {}.", pilot::flight::short((value * 1e4).round() / 1e4))));
        let quiet = |s: String| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child(s);
        let pick = d.pick;
        let act = |id: &'static str, name: &'static str, mark: &'static str, f: fn(&mut Craft)| button(t, id, name, Some(mark), Kind::Quiet, cx.listener(move |s, _, _, cx| {
            s.change_plane(cx, f);
            s.plane_boxes(cx);
        }));
        let mut extra: Vec<AnyElement> = vec![];
        match pick {
            Pick::Surface(i) => if let Some(s) = d.plane.surfaces.get(i) {
                let (area, mean, _) = s.plan();
                let sides = if s.sort == Sort::Fin && !s.pair { 1. } else { 2. };
                extra.push(quiet(format!("{:.1} dm², {:.0} mm mean chord{}", area * sides * 100., mean * 1e3, if s.sort == Sort::Fin { String::new() } else { format!(", aspect ratio {:.1}", (2. * s.stations.last().map_or(0., |s| s.y) / 1e3).powi(2) / (2. * area)) })).into_any_element());
                extra.push(act("more-station", "Add a station", "plus", |d| if let Pick::Surface(i) = d.pick {
                    let v = &mut d.plane.surfaces[i].stations;
                    let n = v.len();
                    // Halfway between the last two, so the shape stays as it is.
                    let m = |f: fn(&Station) -> f64| (f(&v[n - 2]) + f(&v[n - 1])) / 2.;
                    let s = Station { y: m(|s| s.y), x: m(|s| s.x), z: m(|s| s.z), chord: m(|s| s.chord), twist: m(|s| s.twist), foil: v[n - 2].foil.clone() };
                    v.insert(n - 1, s);
                    d.pick = Pick::Station(i, n - 1);
                }).into_any_element());
                if s.control.is_none() {
                    extra.push(act("more-control", "Add a control", "plus", |d| if let Pick::Surface(i) = d.pick {
                        let s = &mut d.plane.surfaces[i];
                        let wing = s.sort == Sort::Wing;
                        s.control = Some(Control { moves: match s.sort { Sort::Wing => Moves::Aileron, Sort::Tail => Moves::Elevator, Sort::Fin => Moves::Rudder }, part: 0.25, from: if wing { 0.55 } else { 0. }, to: if wing { 0.95 } else { 1. }, travel: 20. });
                        d.pick = Pick::Control(i);
                    }).into_any_element());
                }
                if s.sort == Sort::Fin {
                    extra.push(act("pair", if s.pair { "Single fin" } else { "Fin on each side" }, "columns-2", |d| if let Pick::Surface(i) = d.pick {
                        let s = &mut d.plane.surfaces[i];
                        s.pair = !s.pair;
                        if s.pair && s.at[1] == 0. {
                            s.at[1] = 150.;
                        }
                    }).into_any_element());
                }
                if d.plane.surfaces.iter().filter(|x| x.sort == Sort::Wing).count() > 1 || s.sort != Sort::Wing {
                    extra.push(act("no-surface", "Remove", "trash", |d| if let Pick::Surface(i) = d.pick {
                        d.plane.surfaces.remove(i);
                        d.pick = Pick::Surface(0);
                    }).into_any_element());
                }
            },
            Pick::Station(i, k) => {
                if let Some(f) = &d.foil {
                    extra.push(div().pt_1().child(small_title(t, "Airfoil")).into_any_element());
                    extra.push(field(f).into_any_element());
                    let typed = f.read(cx).text().trim().to_string();
                    let known = d.foils.clone().get(&typed);
                    extra.push(match &known {
                        Ok(f) => quiet(format!("{:.1} % thick at {:.0} %, {:.1} % camber at {:.0} %", f.0.thick().0 * 100., f.0.thick().1 * 100., f.0.camber().0 * 100., f.0.camber().1 * 100.)),
                        Err(e) => quiet(e.clone()).text_color(c(t.removed_ink)),
                    }.into_any_element());
                    extra.push(div().flex().flex_wrap().gap_1p5().children(["naca0009", "naca0012", "naca2412", "naca4412", "naca4415", "naca23012"].into_iter().enumerate().map(|(n, name)| {
                        let on = typed == name;
                        quarter_kit::reach(t, div().id(("foil", n))).role(Role::RadioButton).aria_label(name).aria_selected(on).flex().items_center().h(px(24.)).px_2().rounded_full().cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).when(on, |d| d.bg(crate::fill(&t)).text_color(c(t.ink))).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover)))).child(name.trim_start_matches("naca"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.change_plane(cx, |d| d.plane.surfaces[i].stations[k].foil = name.into());
                                s.plane_boxes(cx);
                            }))
                    })).into_any_element());
                    extra.push(quiet("A NACA number, or a .dat file in the folder of the aircraft.".into()).into_any_element());
                }
                if d.plane.surfaces.get(i).is_some_and(|s| s.stations.len() > 2) {
                    extra.push(act("no-station", "Remove station", "trash", |d| if let Pick::Station(i, k) = d.pick {
                        d.plane.surfaces[i].stations.remove(k);
                        d.pick = Pick::Surface(i);
                    }).into_any_element());
                }
            }
            Pick::Control(i) => {
                let now = d.plane.surfaces.get(i).and_then(|s| s.control.as_ref()).map(|c| c.moves);
                extra.push(div().flex().flex_wrap().gap_1p5().children([Moves::Elevator, Moves::Aileron, Moves::Rudder, Moves::Elevon].into_iter().enumerate().map(|(n, m)| {
                    let on = now == Some(m);
                    quarter_kit::reach(t, div().id(("moves", n))).role(Role::RadioButton).aria_label(control(m)).aria_selected(on).flex().items_center().h(px(24.)).px_2().rounded_full().cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).when(on, |d| d.bg(crate::fill(&t)).text_color(c(t.ink))).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover)))).child(control(m))
                        .on_click(cx.listener(move |s, _, _, cx| s.change_plane(cx, |d| if let Some(c) = &mut d.plane.surfaces[i].control { c.moves = m })))
                })).into_any_element());
                extra.push(act("no-control", "Remove", "trash", |d| if let Pick::Control(i) = d.pick {
                    d.plane.surfaces[i].control = None;
                    d.pick = Pick::Surface(i);
                }).into_any_element());
            }
            Pick::Item(i) => {
                let from = d.plane.items.get(i).map(|x| x.from.clone()).unwrap_or_default();
                if from.is_empty() {
                    extra.push(button(t, "item-part", "Use mass from a Statics part…", Some("link"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.item_part(i, cx))).into_any_element());
                } else {
                    extra.push(quiet(format!("Mass from {from}, calculated by Statics. If you change and save the part there, it updates here.")).into_any_element());
                    extra.push(act("item-own", "Enter mass manually", "x", |d| if let Pick::Item(i) = d.pick { d.plane.items[i].from.clear() }).into_any_element());
                }
                extra.push(act("no-item", "Remove", "trash", |d| if let Pick::Item(i) = d.pick {
                    d.plane.items.remove(i);
                    d.pick = Pick::Day;
                }).into_any_element());
            }
            Pick::Power => extra.push(quiet("Propulsion efficiency from battery to thrust: 0.4 to 0.6 is usual for small electric aircraft. Measure it on a test stand if you can.".into()).into_any_element()),
            Pick::Day => extra.push(quiet("For wheels, antennas and cameras: the drag is about that of a flat plate with the same frontal area.".into()).into_any_element()),
            Pick::Body => {}
        }
        div().id("plane-change").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_3().gap_2()
            .child(div().text_size(px(quarter_kit::scale::TITLE)).font_weight(FontWeight::SEMIBOLD).child(name_of(&d.plane, d.pick)))
            .children(d.name.as_ref().map(field))
            .children(names.iter().enumerate().filter_map(|(i, (name, unit, value))| {
                let input = &d.boxes.iter().find(|b| b.0 == i)?.1;
                Some(div().flex().flex_col().flex_none().child(line(name, unit, input)).children(kept(*value, input)))
            }))
            .children(d.not_used().map(|said| div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(said)))
            .children(extra)
            .into_any_element()
    }

    /// How it moves when it is left alone, and how it answers.
    /// Reads the file beside the aircraft again, for the Balance tab.
    pub fn load_balance(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme.clone();
        let Some(d) = &mut self.plane else { return };
        let Some(path) = d.path.clone() else {
            d.bal.shown = Some(Weighed::Unsaved);
            return;
        };
        let file = balance::file_for(&path);
        let shown = match std::fs::read_to_string(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Weighed::NoFile(file),
            Err(e) => Weighed::Bad(format!("{}: {e}", file.display())),
            Ok(text) => match balance::read(&text) {
                Ok(sheet) => {
                    match &d.bal.signers {
                        // The boxes are there: one that nobody typed in shows the name of the file as it is now.
                        Some(boxes) => {
                            crate::kept::signers(boxes, &mut d.bal.named, &sheet.names, cx);
                        }
                        None => {
                            d.bal.named = std::array::from_fn(|i| sheet.names[i].0.clone());
                            d.bal.signers = Some(std::array::from_fn(|i| {
                                let (theme, name) = (theme.clone(), sheet.names[i].0.clone());
                                cx.new(|cx| {
                                    let mut input = Input::new(balance::ROLES[i], theme, cx);
                                    input.set(&name, cx);
                                    input
                                })
                            }));
                        }
                    }
                    Weighed::Read(file, sheet)
                }
                Err(e) => Weighed::Bad(format!("{}: {e}", file.file_name().unwrap_or_default().to_string_lossy())),
            },
        };
        d.bal.shown = Some(shown);
        cx.notify();
    }

    /// Writes a first balance file beside the aircraft. One that is there is never written over.
    fn first_balance(&mut self, cx: &mut Context<Self>) {
        let Some(Weighed::NoFile(file)) = self.plane.as_ref().and_then(|d| d.bal.shown.as_ref()) else { return };
        let file = file.clone();
        match std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, balance::FIRST.as_bytes())) {
            Ok(()) => {
                self.load_balance(cx);
                self.say(format!("Wrote {}. Fill in the limits and the load cases, then come back here.", file.display()), true, cx);
            }
            Err(e) => self.say(format!("{} was not written: {e}.", file.display()), false, cx),
        }
    }

    /// Writes the names that were typed into the balance file, and gives the text of that file as it is then. Or why not.
    fn balance_names(&mut self, file: &Path, cx: &mut Context<Self>) -> Result<String, String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let before = balance::read(&text).map_err(|e| format!("{}: {e}", file.file_name().unwrap_or_default().to_string_lossy()))?.names;
        let Some(d) = &mut self.plane else { return Ok(text) };
        let Some(inputs) = d.bal.signers.clone() else { return Ok(text) };
        let names = crate::kept::signers(&inputs, &mut d.bal.named, &before, cx);
        let text = if names == before {
            text
        } else {
            let new = balance::with_names(&text, &names);
            quarter_link::whole(file, &new).map_err(|e| format!("The names were not saved to {}: {e}", file.display()))?;
            new
        };
        d.bal.named = std::array::from_fn(|i| names[i].0.clone());
        Ok(text)
    }

    /// The page to sign, or the workbook: the names are written into the balance file first, as the dates stay as they are.
    pub fn write_balance(&mut self, kind: As, cx: &mut Context<Self>) {
        let Some(d) = &self.plane else { return };
        let Some(path) = d.path.clone() else { return self.say("Save the aircraft first. The sheet is kept in a file beside it.", false, cx) };
        // The sheet carries the sum of the aircraft file, so it is only made of what is in that file.
        if d.dirty { return self.say("Save the aircraft first. Your changes are not in its file yet, and the sheet names that file. The report was not written.", false, cx) }
        if d.bal.signers.is_none() { return self.say("There is no weight and balance sheet to report yet.", false, cx) }
        let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
        // Made of the bytes that are in the file now, as on the command line, so that the sum on the page is that of the file.
        let bytes = match quarter_report::read_file(&path, pilot::LARGEST_FILE) {
            Ok(b) => b,
            Err(e) => return self.say(format!("{}: {e}. The report was not written.", path.display()), false, cx),
        };
        let plane = match Plane::whole(&String::from_utf8_lossy(&bytes)) {
            Ok(p) if p.write() == d.plane.write() => p,
            Ok(_) => return self.say(format!("{} changed on disk after you opened it. Open it again, then save the report. The report was not written.", name(&path)), false, cx),
            Err(e) => return self.say(format!("{}: {e}. The report was not written.", name(&path)), false, cx),
        };
        let file = balance::file_for(&path);
        let text = match self.balance_names(&file, cx) {
            Ok(t) => t,
            Err(e) => return self.say(format!("{e}. The report was not written."), false, cx),
        };
        let made = balance::make(&plane, &bytes, &name(&path), &text, &name(&file), "");
        let (title, folder) = (format!("{} weight and balance", plane.name), path.parent().map(Path::to_path_buf).unwrap_or_default());
        match made {
            Ok((_, _, report)) => {
                self.load_balance(cx);
                keep(&report, kind, &folder, &title, cx, |s, text, good, cx| s.say(text, good, cx));
            }
            Err(e) => self.say(format!("{e}. The report was not written."), false, cx),
        }
    }

    fn plane_balance(&self, d: &Craft, cx: &Context<Self>) -> AnyElement {
        let t = &self.theme;
        let note = |text: String| div().px_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(text);
        let mut body = div().id("plane-balance").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px(px(24.)).py_2().gap_1();
        match &d.bal.shown {
            None => body = body.child(note("Open this tab to weigh the load cases.".into())),
            Some(Weighed::Unsaved) => body = body.child(note("Save the aircraft first. Its limits and load cases are kept in a file beside it, so that Git shows who changed them.".into())),
            Some(Weighed::NoFile(f)) => {
                body = body
                    .child(note(format!("There is no {} beside this aircraft yet. It holds the CG limits, the most mass, and the load cases, as plain text. Pilot writes no limit for you: a case without its limits is Not checked.", f.file_name().unwrap_or_default().to_string_lossy())))
                    .child(div().pt_2().child(button(t, "balance-first", "Create the file", Some("file-text"), Kind::Primary, cx.listener(|s, _, _, cx| s.first_balance(cx)))));
            }
            Some(Weighed::Bad(e)) => body = body.child(div().p_2().rounded(px(10.)).bg(c(t.removed_bg)).text_color(c(t.removed_ink)).text_size(px(quarter_kit::scale::LABEL)).child(format!("{e}. Nothing was checked."))),
            Some(Weighed::Read(file, sheet)) => match balance::work(&d.plane, sheet) {
                Err(e) => body = body.child(div().p_2().rounded(px(10.)).bg(c(t.removed_bg)).text_color(c(t.removed_ink)).text_size(px(quarter_kit::scale::LABEL)).child(format!("{e}. Nothing was checked."))),
                Ok(rows) => {
                    let fmt = balance::fmt;
                    let sign = |v: Option<f64>| v.map_or("-".to_string(), |v| if v > 0. { format!("+{}", fmt(v)) } else { fmt(v) });
                    for r in &rows {
                        let (icon_name, ink, bg, word) = match r.answer() {
                            balance::Answer::Held => ("circle-check", t.added_edge, quarter_kit::tokens::colour(t, "fill"), "PASS"),
                            balance::Answer::Crossed => ("circle-x", t.removed_edge, t.removed_bg, "FAIL"),
                            balance::Answer::NotChecked(_) => ("alert", t.changed_edge, t.changed_bg, "Not checked"),
                        };
                        let numbers = format!(
                            "{} g, CG {} mm{}. To the forward limit {} mm, to the aft limit {} mm, to the most mass {} g.",
                            r.mass.map_or("?".into(), fmt), r.cg.map_or("?".into(), fmt), r.cg_mac.map_or(String::new(), |v| format!(" ({v:.1} % MAC)")), sign(r.to_forward), sign(r.to_aft), sign(r.to_mass)
                        );
                        let why = match r.answer() { balance::Answer::Held => String::new(), _ => format!(" {}", [r.fails.clone(), r.open.clone()].concat().join("; ") + ".") };
                        body = body.child(crate::cards::finding(t, icon_name, ink, bg, format!("{}: {word}", r.name), format!("{numbers}{why}")));
                    }
                    let names = file.file_name().unwrap_or_default().to_string_lossy().to_string();
                    body = body.child(div().px_1().pt_1().child(small_title(t, format!("Signed by, kept in {names}"))));
                    if let Some(inputs) = &d.bal.signers {
                        body = body.children(inputs.iter().map(|i| div().flex().flex_none().items_center().h(px(30.)).px_2().rounded(px(10.)).bg(c(t.surface_hover)).child(div().flex_1().min_w_0().child(i.clone()))));
                    }
                    body = body.child(div().flex().gap_2().pt_2()
                        .child(button(t, "balance-report", "Save report…", Some("file-text"), Kind::Primary, cx.listener(|s, _, _, cx| s.write_balance(As::Page, cx))))
                        .child(button(t, "balance-excel", "Export to Excel…", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.write_balance(As::Excel, cx)))));
                }
            },
        }
        body.child(div().p_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child("A calculation from the masses and places of the .plane file and of balance.txt. Weigh the finished aircraft before flight.")).into_any_element()
    }

    fn plane_motion(&self, d: &Craft) -> AnyElement {
        let t = &self.theme;
        let Some(s) = &d.study else { return div().into_any_element() };
        let say = |m: &pilot::plane::study::Mode| -> (&'static str, &'static str) {
            match m.name {
                NOD => ("Short period", "fast pitch oscillation"),
                WAVE => ("Phugoid", "slow change of altitude and speed"),
                DUTCH => ("Dutch roll", "yaw and roll oscillation"),
                ROLL => ("Roll mode", "roll damping"),
                SPIRAL => ("Spiral mode", if m.real > 0. { "unstable, bank angle grows" } else { "stable" }),
                DIVERGES => ("Divergence", "does not return"),
                _ => ("", ""),
            }
        };
        let time = |v: f64| if v < 1. { format!("{v:.2} s") } else if v < 100. { format!("{v:.1} s") } else { format!("{:.0} min", v / 60.) };
        let k = &s.slopes;
        let n = |v: f64| format!("{v:.3}");
        let rows: Vec<(&str, String)> = vec![("CL α", n(k.lift)), ("CD α", n(k.drag)), ("Cm α", n(k.pitch)), ("CL q", n(k.nosing[0])), ("Cm q", n(k.nosing[1])), ("CY β", n(k.side_wind[0])), ("Cl β", n(k.side_wind[1])), ("Cn β", n(k.side_wind[2])), ("CY p", n(k.rolling[0])), ("Cl p", n(k.rolling[1])), ("Cn p", n(k.rolling[2])), ("CY r", n(k.yawing[0])), ("Cl r", n(k.yawing[1])), ("Cn r", n(k.yawing[2])), ("CL elevator", n(k.elevator[0])), ("Cm elevator", n(k.elevator[1])), ("Cl aileron", n(k.aileron[0])), ("Cn aileron", n(k.aileron[1])), ("Cl rudder", n(k.rudder[0])), ("Cn rudder", n(k.rudder[1]))];
        div().id("plane-motion").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_3().gap_2()
            .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(format!("Response to a disturbance without control input, at {:.1} m/s:", s.cruise.speed)))
            .children(s.modes.iter().map(|m| {
                let (title, name) = say(m);
                let way = if m.real > 0. { "doubles in" } else { "halves in" };
                div().flex().flex_col().flex_none().p_2p5().rounded(px(14.)).when(m.real > 0., |d| d.bg(c(t.changed_bg)))
                    .child(div().flex().items_center().justify_between().gap_2().child(div().font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(name)))
                    .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(m.period().map_or(format!("{way} {}", time(m.half())), |p| format!("period {}, damping {:.2}, {way} {}", time(p), m.damping(), time(m.half())))))
            }))
            .child(div().pt_2().child(small_title(t, "Derivatives, per radian")))
            .child(div().flex().flex_wrap().children(rows.into_iter().map(|(a, b)| div().flex().justify_between().w(relative(0.5)).pr_4().py(px(2.)).text_size(px(quarter_kit::scale::LABEL)).child(div().text_color(c(t.ink_2)).child(a)).child(div().font_family(t.font_mono).child(b)))))
            .child(div().pt_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child(format!("Rates are normalized with half the span or half the mean chord. Moments of inertia: roll {:.4}, pitch {:.4}, yaw {:.4} kg m².", s.weight.inertia[0], s.weight.inertia[1], s.weight.inertia[2])))
            .into_any_element()
    }

    pub fn plane_tools(&self, d: &Craft, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = &self.theme;
        vec![
            icon_button(t, "plane-undo", "undo-2", format!("Undo   {}", quarter_kit::key_text("ctrl-z")), false, cx.listener(|s, _, _, cx| s.step_plane(false, cx))).into_any_element(),
            icon_button(t, "plane-redo", "redo-2", format!("Redo   {}", quarter_kit::key_text("ctrl-y")), false, cx.listener(|s, _, _, cx| s.step_plane(true, cx))).into_any_element(),
            button(t, "plane-save", "Save", Some("save"), if d.dirty { Kind::Primary } else { Kind::Quiet }, cx.listener(|s, _, _, cx| s.save_plane(cx))).into_any_element(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet to sign is not made of changes that are in no file.
    #[gpui::test]
    fn a_sheet_is_not_made_of_an_aircraft_that_is_not_saved(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-balance-dirty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.plane");
        std::fs::write(&path, doc::FIRST).unwrap();
        std::fs::write(dir.join(balance::FILE), balance::FIRST).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_plane(path.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.load_balance(cx);
            s.plane.as_mut().unwrap().dirty = true;
            s.write_balance(As::Text, cx);
        });
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.0.starts_with("Save the aircraft first"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder with this aircraft and a first balance file, and the window with the aircraft open on its Balance tab.
    fn weighed<'a>(name: &str, plane: &str, cx: &'a mut gpui::TestAppContext) -> (PathBuf, Entity<Pilot>, &'a mut gpui::VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-plane-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.plane"), plane).unwrap();
        std::fs::write(dir.join(balance::FILE), balance::FIRST).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| {
            s.open_plane(dir.join("a.plane"), cx);
            if let Some(d) = &mut s.plane {
                d.tab = Tab::Balance;
            }
            s.load_balance(cx);
        });
        cx.run_until_parked();
        (dir, s, cx)
    }

    fn told(s: &Entity<Pilot>, cx: &mut gpui::VisualTestContext) -> String {
        s.read_with(cx, |s, _| s.notice.clone().map(|n| n.0).unwrap_or_default())
    }

    /// The command line refuses a file that may be cut in its last number. The window gives the same PASS, so it does too.
    #[gpui::test]
    fn an_aircraft_file_that_may_be_cut_is_not_opened(cx: &mut gpui::TestAppContext) {
        let cut = format!("{}\n[[item]]\nname = \"Ballast\"\nat = [0, 0, 0]\nmass = 12", doc::FIRST);
        let (dir, s, cx) = weighed("cut", &cut, cx);
        assert!(s.read_with(cx, |s, _| s.plane.is_none()), "a mass of 1200 may be read as 12");
        assert!(told(&s, cx).contains("the last line, \"mass = 12\""), "{}", told(&s, cx));
        std::fs::write(dir.join("a.plane"), format!("{cut}00\n")).unwrap();
        s.update(cx, |s, cx| s.open_plane(dir.join("a.plane"), cx));
        assert!(s.read_with(cx, |s, _| s.plane.is_some()), "the whole file is opened");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What is in the window can always be saved and opened again.
    #[gpui::test]
    fn a_value_that_the_reader_refuses_is_not_taken(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.first_plane(cx));
        let changes: [fn(&mut Craft); 3] = [
            |d| d.plane.surfaces[0].control.as_mut().unwrap().part = 1.,
            |d| d.plane.surfaces[0].control.as_mut().unwrap().from = 0.99,
            |d| d.plane.surfaces[0].stations[2].y = 10.,
        ];
        for change in changes {
            s.update(cx, |s, cx| s.change_plane(cx, change));
            s.read_with(cx, |s, _| {
                let d = s.plane.as_ref().unwrap();
                assert_eq!(Plane::read(&d.plane.write()).as_ref(), Ok(&d.plane));
                assert!(!d.dirty && d.refused.is_some(), "it is as it was, and the reason is said");
            });
        }
        s.update(cx, |s, cx| s.change_plane(cx, |d| d.plane.surfaces[0].control.as_mut().unwrap().part = 0.3));
        assert!(s.read_with(cx, |s, _| s.plane.as_ref().is_some_and(|d| d.dirty && d.refused.is_none())), "a good value is taken");
    }

    /// Typing 1100 over 550 uses 1, 11 and 110 on the way. The last is refused, and the line must not say "Not changed".
    #[gpui::test]
    fn a_refused_number_whose_first_digits_were_used_is_not_called_unchanged(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| {
            s.first_plane(cx);
            s.pick_plane(Pick::Station(0, 1), cx);
        });
        let distance = s.read_with(cx, |s, _| s.plane.as_ref().unwrap().boxes[0].1.clone());
        for text in ["1", "11", "110", "1100"] {
            distance.update(cx, |i, cx| i.set_by_automation(text, cx));
            cx.run_until_parked();
        }
        s.read_with(cx, |s, _| {
            let d = s.plane.as_ref().unwrap();
            assert_eq!(d.plane.surfaces[0].stations[1].y, 110.);
            assert!(d.not_used().is_some_and(|said| said.starts_with("Not used: ") && said.contains("run outward")), "{:?}", d.not_used());
        });
    }

    /// The sum on the sheet is that of the file on the disk, as `shasum -a 256` gives it.
    #[gpui::test]
    fn the_sheet_has_the_sum_of_the_aircraft_file(cx: &mut gpui::TestAppContext) {
        let mine = format!("# mine\n{}", doc::FIRST);
        let (dir, s, cx) = weighed("sum", &mine, cx);
        s.update(cx, |s, cx| s.write_balance(As::Whole, cx));
        cx.run_until_parked();
        let text = cx.read_from_clipboard().and_then(|i| i.text()).unwrap_or_default();
        assert!(text.contains(&quarter_report::sha256(mine.as_bytes())), "{text}");
        // Somebody else changed the file: no sheet of the old numbers is made with its sum.
        std::fs::write(dir.join("a.plane"), mine.replace("mass = 560", "mass = 960")).unwrap();
        s.update(cx, |s, cx| s.write_balance(As::Whole, cx));
        assert!(told(&s, cx).starts_with("a.plane changed on disk"), "{}", told(&s, cx));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A name that is typed under the balance goes into balance.txt with Save, and is asked about before the page goes.
    #[gpui::test]
    fn a_typed_name_is_saved_and_asked_about(cx: &mut gpui::TestAppContext) {
        let mine = format!("# mine\n{}", doc::FIRST);
        let (dir, s, cx) = weighed("names", &mine, cx);
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None);
        s.update(cx, |s, cx| s.plane.as_ref().unwrap().bal.signers.as_ref().unwrap()[0].clone().update(cx, |i, cx| i.set("Ana Ruiz", cx)));
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)).as_deref(), Some("the signer names"));
        // The aircraft file is changed by somebody else and shown again: the name stays.
        let other = mine.replace("mass = 560", "mass = 580");
        std::fs::write(dir.join("a.plane"), &other).unwrap();
        s.update(cx, |s, cx| {
            s.plane.as_mut().unwrap().watch.behind();
            s.wake_plane(cx);
            s.save_plane(cx);
        });
        assert!(std::fs::read_to_string(dir.join(balance::FILE)).unwrap().contains("Weighed by: Ana Ruiz\n"), "{}", told(&s, cx));
        assert_eq!(std::fs::read_to_string(dir.join("a.plane")).unwrap(), other, "the aircraft had no change to save");
        assert_eq!(s.read_with(cx, |s, cx| s.close_question(cx)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn half_a_number_is_not_the_number_that_is_used() {
        assert!(used_as_typed(12.5, "12.5") && used_as_typed(12.5, " 12.50 "));
        assert!(!used_as_typed(12.5, "") && !used_as_typed(12.5, "abc") && !used_as_typed(12.5, "1"));
    }

    /// The same for the weight and balance sheet: a name that somebody else added to the file stays.
    #[gpui::test]
    fn a_name_in_the_balance_file_is_not_written_over(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-balance-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.plane");
        std::fs::write(&path, doc::FIRST).unwrap();
        let file = dir.join(balance::FILE);
        std::fs::write(&file, "# weighed after the repair\nWeighed by: Ana Ruiz\nChecked by: \nApproved by: \nCase: Empty\n").unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_plane(path.clone(), cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| {
            s.plane.as_mut().unwrap().tab = Tab::Balance;
            s.load_balance(cx);
        });
        let theirs = "# weighed after the repair\nWeighed by: Ana Ruiz\nChecked by: \nApproved by: Cy Doe | 2026-12-23\nCase: Empty\n";
        std::fs::write(&file, theirs).unwrap();
        s.update(cx, |s, cx| s.write_balance(As::Text, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        // What the window does when it comes to the front, after another change to the file.
        std::fs::write(&file, theirs.replace("Ana Ruiz", "Dee Fox")).unwrap();
        s.update(cx, |s, cx| s.weigh_plane(cx));
        let first = s.read_with(cx, |s, cx| s.plane.as_ref().unwrap().bal.signers.as_ref().unwrap()[0].read(cx).text().to_string());
        assert_eq!(first, "Dee Fox");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
