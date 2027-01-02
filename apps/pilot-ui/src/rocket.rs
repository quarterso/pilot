//! The page of a rocket: drawn to scale with its balance, its parts to change, its motor, and the flight, worked out
//! again at every change.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, Div, Entity, FontWeight, PathBuilder, Pixels, Point, Role, SharedString, Stateful, Window, canvas, div, fill, font, point, prelude::*, px, relative, size};
use pilot::rocket::fly::{self, Check, Grade, Launch, Trip};
use pilot::rocket::motor::Motor;
use pilot::rocket::ork::{self, File};
use pilot::rocket::shape::{CUT_CURVE, Form, Nose, Part, Rocket, profile};
use quarter_kit::FollowsFocus;
use quarter_kit::chart::{Curve, INKS};
use quarter_kit::disk::Watch;
use quarter_kit::drafts::{Work, said, unfiled};
use quarter_kit::input::{Input, InputEvent};
use quarter_kit::solid::{SolidEvent, SolidView};
use quarter_solid::{Layer, Shape};
use quarter_kit::{Kind, button, c, icon, icon_button, small_title};
use quarter_shell::theme::Theme;

use crate::kept::{History, Loss};
use crate::state::Pilot;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Checks,
    Part,
    Launch,
}

/// A value of a part that can be changed here: its name in the file, what a person reads, the unit, and how many of
/// that unit are one of the file's.
type Field = (&'static str, &'static str, &'static str, f64);

/// Where a part begins. No value of the file by this name: the file says it from the front, the middle or the back.
const AT: Field = ("at", "From nose tip", "mm", 1e3);

fn fields(kind: &str) -> &'static [Field] {
    const WEIGHED: Field = ("overridemass", "Weighed", "g", 1e3);
    match kind {
        // A radius in the file is shown as the diameter, which is what a tube is sold by.
        "nose cone" => &[("length", "Length", "mm", 1e3), ("aftradius", "Outer diameter", "mm", 2e3), ("thickness", "Wall", "mm", 1e3), WEIGHED],
        "transition" => &[("length", "Length", "mm", 1e3), ("foreradius", "Front diameter", "mm", 2e3), ("aftradius", "Back diameter", "mm", 2e3), ("thickness", "Wall", "mm", 1e3), WEIGHED],
        "body tube" => &[("length", "Length", "mm", 1e3), ("radius", "Outer diameter", "mm", 2e3), ("thickness", "Wall", "mm", 1e3), WEIGHED],
        "inner tube" | "coupler" => &[AT, ("length", "Length", "mm", 1e3), ("outerradius", "Outer diameter", "mm", 2e3), ("thickness", "Wall", "mm", 1e3), WEIGHED],
        "fins" => &[AT, ("fincount", "Number of fins", "", 1.), ("rootchord", "Root chord", "mm", 1e3), ("tipchord", "Tip chord", "mm", 1e3), ("height", "Span", "mm", 1e3), ("sweeplength", "Sweep", "mm", 1e3), ("thickness", "Thickness", "mm", 1e3), WEIGHED],
        "parachute" => &[AT, ("diameter", "Diameter", "mm", 1e3), WEIGHED],
        "weight" => &[AT, ("mass", "Mass", "g", 1e3)],
        "shock cord" => &[AT, ("cordlength", "Length", "mm", 1e3), WEIGHED],
        _ => &[AT, ("length", "Length", "mm", 1e3), WEIGHED],
    }
}

pub struct Desk {
    pub file: File,
    pub path: Option<PathBuf>,
    pub rocket: Rocket,
    pub motors: Vec<Motor>,
    pub motor: usize,
    /// The motor whose curve comes from the file and may be cut.
    cut: Option<usize>,
    pub launch: Launch,
    pub trip: Trip,
    pub checks: Vec<Check>,
    pub picked: Option<usize>,
    pub tab: Tab,
    pub dirty: bool,
    boxes: Vec<(String, Entity<Input>)>,
    /// Before each change: the file, the picked part, the conditions and the motor that was flown.
    undo: History<(File, Option<usize>, Launch, usize)>,
    /// The file as it was opened or saved, and the conditions that it was opened with.
    saved: Option<Vec<u8>>,
    calm: Launch,
    pub closing: bool,
    solid: Option<Entity<SolidView>>,
    /// The part that each body of the picture is.
    bodies: Vec<Option<usize>>,
    /// Drawn from the side, with the balance marks, and not in 3D.
    flat: bool,
    watch: Watch,
}

/// A rocket file and the conditions of its launch as one text. The file can be a zip, so its bytes are written as hex.
fn packed(file: &[u8], l: &Launch) -> String {
    let file: String = file.iter().map(|b| format!("{b:02x}")).collect();
    serde_json::json!({"file": file, "launch": [l.rod, l.lean, l.wind, l.ground, l.warm], "delay": l.delay}).to_string()
}

fn unpacked(kept: &str) -> Option<(File, Launch)> {
    let v: serde_json::Value = serde_json::from_str(kept).ok()?;
    let hex = v["file"].as_str()?;
    let bytes = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?;
    let l: [f64; 5] = serde_json::from_value(v["launch"].clone()).ok()?;
    let launch = Launch { rod: l[0], lean: l[1], wind: l[2], ground: l[3], warm: l[4], delay: v["delay"].as_f64() };
    Some((ork::open(&bytes).ok()?, launch))
}

impl Desk {
    pub fn dress(&self, t: &Theme, cx: &mut Context<Pilot>) {
        if let Some(v) = &self.solid {
            v.update(cx, |v, cx| {
                v.theme = t.clone();
                v.again(cx);
            });
        }
    }
}

impl Desk {
    fn new(file: File, path: Option<PathBuf>) -> Desk {
        let (rocket, motors, motor, launch) = pilot::rocket::ready(&file);
        Desk::with(file, path, rocket, motors, motor, launch)
    }

    /// Takes in motors from a person's own file. The one that the design names is flown from here on.
    fn take_motors(&mut self, more: &[Motor]) {
        pilot::rocket::add_motors(&mut self.motors, more);
        let design = self.file.flown().motor.unwrap_or_default();
        if let Some(i) = self.motors.iter().position(|m| more.iter().any(|x| x.name == m.name && x.maker == m.maker) && pilot::rocket::is_design(&design, m)) {
            (self.motor, self.cut) = (i, None);
        }
        self.work();
    }

    fn with(file: File, path: Option<PathBuf>, rocket: Rocket, motors: Vec<Motor>, motor: usize, launch: Launch) -> Desk {
        let cut = rocket.left_out.iter().any(|l| l == CUT_CURVE).then_some(motor);
        let mut d = Desk { file, path, rocket, motors, motor, cut, launch, trip: Trip::default(), checks: vec![], picked: None, tab: Tab::Checks, dirty: false, boxes: vec![], undo: History::default(), saved: None, calm: Launch::default(), closing: false, solid: None, bodies: vec![], flat: false, watch: Watch::default() };
        (d.saved, d.calm) = (d.file.write().ok(), d.launch.clone());
        d.work();
        d
    }

    /// The rocket or the conditions of its launch when they are not saved.
    pub fn unsaved(&self) -> Option<Work> {
        if !self.dirty && !self.other_day() {
            return None;
        }
        let text = packed(&self.file.write().ok()?, &self.launch);
        Some(Work { file: self.path.clone().unwrap_or_else(|| unfiled("rocket")), text, was: self.as_saved() })
    }

    /// The file and the conditions as they were opened or saved, in the form that is kept.
    fn as_saved(&self) -> String {
        packed(self.saved.as_deref().unwrap_or_default(), &self.calm)
    }

    /// Puts what was kept into the rocket, one step after what it holds. False when it cannot be read.
    fn take(&mut self, kept: &str) -> bool {
        let Some((file, launch)) = unpacked(kept) else { return false };
        let drawn = Desk::new(file, None);
        let was = (std::mem::replace(&mut self.file, drawn.file), self.picked, std::mem::replace(&mut self.launch, launch), self.motor);
        self.undo.push(was);
        (self.rocket, self.motors, self.motor, self.cut) = (drawn.rocket, drawn.motors, drawn.motor, drawn.cut);
        self.dirty = self.changed();
        self.work();
        true
    }

    /// Whether the file would be another one when it is saved now.
    fn changed(&self) -> bool {
        self.file.write().ok() != self.saved
    }

    /// The conditions of the launch are in no rocket file. The delay is: it belongs to the motor.
    pub fn other_day(&self) -> bool {
        Launch { delay: None, ..self.launch.clone() } != Launch { delay: None, ..self.calm.clone() }
    }

    /// The words for a box whose text is not what the numbers are worked out with: not a number, not allowed, or cut to
    /// the range. None when the two agree.
    fn not_used(&self, field: &str, text: &str) -> Option<String> {
        let used = if self.tab == Tab::Launch {
            let l = &self.launch;
            Some(match field { "rod" => l.rod, "lean" => l.lean, "wind" => l.wind, "ground" => l.ground, "warm" => l.warm, _ => return None })
        } else {
            let p = self.picked.and_then(|i| self.rocket.parts.get(i))?;
            let (name, _, _, k) = fields(p.kind).iter().find(|f| f.0 == field).copied()?;
            shown(&self.file, p, name, k)
        };
        let typed = if quarter_units::typed::two_ways(text) { None } else { text.trim().replace(',', ".").parse::<f64>().ok() };
        match (used, typed) {
            (None, _) if text.trim().is_empty() => None,
            (Some(u), Some(v)) if (u - v).abs() <= 5e-4 => None,
            (Some(u), _) => Some(format!("Not used as typed. The calculation uses {}.", pilot::flight::short(u))),
            (None, _) => Some("Not used as typed. The calculated value stays.".into()),
        }
    }

    fn work(&mut self) {
        self.rocket = self.file.rocket();
        let m = &self.motors[self.motor];
        // What the motor leaves open is in no part of the file, so it is said again after every change.
        if self.cut == Some(self.motor) {
            self.rocket.left_out.push(CUT_CURVE.into());
        }
        let design = self.file.flown().motor.unwrap_or_default();
        self.rocket.left_out.extend(pilot::rocket::other_motor(&design, m));
        self.trip = fly::fly(&self.rocket, m, &self.launch);
        self.checks = fly::check(&self.rocket, m, &self.launch, &self.trip);
    }
}

/// The value of a box as the rocket has it now, in the unit of the box.
fn shown(file: &File, p: &Part, name: &str, k: f64) -> Option<f64> {
    let v = if name == AT.0 { Some(p.at) } else { file.get(&p.node, name).and_then(|v| v.split_whitespace().last()?.parse::<f64>().ok()) };
    v.map(|v| (v * k * 1000.).round() / 1000.)
}

impl Pilot {
    /// The rocket in three dimensions, again after each change.
    fn rocket_solid(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.rocket else { return };
        let file = &d.file;
        let (model, of) = pilot::rocket::solid::model(&d.rocket, &d.motors[d.motor], |p, name| file.get(&p.node, name)?.split_whitespace().last()?.parse().ok());
        d.bodies = of;
        let layers = vec![Layer::of(std::sync::Arc::new(Shape::new(model)))];
        match d.solid.clone() {
            Some(v) => v.update(cx, |v, cx| v.show(layers, cx)),
            None => {
                let theme = self.theme.clone();
                let v = cx.new(|cx| {
                    let mut v = SolidView::new(theme, layers);
                    v.room = 180.;
                    v.hint = "Drag to rotate. Click a part to select it. The knife shows a section.".into();
                    v.look_from(-24., 18., cx);
                    v
                });
                cx.subscribe(&v, |s, v, _: &SolidEvent, cx| {
                    let face = v.read(cx).picked.last().map(|p| p.face as usize);
                    let Some(d) = &mut s.rocket else { return };
                    let body = face.and_then(|f| v.read(cx).layers.first()?.shape.body_of(f));
                    if let Some(i) = body.and_then(|b| d.bodies.get(b).copied().flatten()) {
                        (d.picked, d.tab) = (Some(i), Tab::Part);
                        s.rocket_boxes(cx);
                        cx.notify();
                    }
                })
                .detach();
                d.solid = Some(v);
            }
        }
    }

    pub fn open_rocket(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let watch = Watch::of(&path);
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| ork::open(&b)) {
            Ok(f) => {
                self.remember(&path);
                let mut d = Desk::new(f, Some(path.clone()));
                d.watch = watch;
                // What was changed in it last time and not saved.
                let back = self.drafts.find(&path, &d.as_saved()).map(|found| d.take(&found.text).then_some(found.moved_on));
                if back == Some(Some(true)) {
                    d.watch.behind();
                }
                self.show_rocket(d, cx);
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if let Some(back) = back {
                    let (told, good) = match back {
                        Some(moved_on) => said(&name, moved_on),
                        None => (self.unread(&name, &path), false),
                    };
                    self.say(told, good, cx);
                }
            }
            Err(e) => self.say(format!("Could not open {}: {e}.", path.file_name().unwrap_or_default().to_string_lossy()), false, cx),
        }
    }

    pub fn first_rocket(&mut self, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.first_rocket(cx)) { return }
        let old = self.bring_back_new_rocket(cx);
        if old != Ok(true) && let Ok(f) = ork::open(ork::FIRST.as_bytes()) {
            self.show_rocket(Desk::new(f, None), cx);
        }
        self.say_back("the new rocket", old, cx);
    }

    /// A rocket of one's own, from a nose and one tube.
    pub fn new_rocket(&mut self, cx: &mut Context<Self>) {
        if !self.may_go_then(cx, move |s, cx| s.new_rocket(cx)) { return }
        if let Ok(f) = ork::open(ork::BLANK.as_bytes()) {
            self.show_rocket(Desk::new(f, None), cx);
        }
    }

    /// Adds a part, into or behind the picked one, and picks it.
    fn add_part(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        let near = d.picked.and_then(|i| d.rocket.parts.get(i)).map(|p| p.node.clone());
        let mut file = d.file.clone();
        match file.add(kind, near.as_deref()) {
            Ok(node) => {
                self.change(cx, |d| d.file = file);
                if let Some(d) = &mut self.rocket {
                    d.picked = d.rocket.parts.iter().position(|p| p.node == node);
                    d.tab = Tab::Part;
                }
                self.rocket_boxes(cx);
            }
            Err(e) => self.say(e, false, cx),
        }
    }

    fn remove_part(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        let Some(node) = d.picked.and_then(|i| d.rocket.parts.get(i)).map(|p| p.node.clone()) else { return };
        let mut file = d.file.clone();
        match file.remove(&node) {
            Ok(()) => {
                self.change(cx, |d| (d.file, d.picked) = (file, None));
                self.rocket_boxes(cx);
            }
            Err(e) => self.say(e, false, cx),
        }
    }

    fn ask_motor(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Open".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await
                && let Some(f) = p.into_iter().next()
            {
                this.update(cx, |s, cx| s.load_motor(&f, cx)).ok();
            }
        })
        .detach();
    }

    /// Reads a thrust curve file and flies its motor: the one that the design names, else the first that fits.
    pub fn load_motor(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let read = std::fs::metadata(path).map_err(|e| e.to_string()).and_then(|m| if m.len() > 4 << 20 { Err("it is too large for a motor file".into()) } else { std::fs::read_to_string(path).map_err(|e| e.to_string()) });
        let (motors, out) = match read.and_then(|t| pilot::rocket::motor::usable(&t)) {
            Ok(m) => m,
            Err(e) => return self.say(format!("Could not use {name}: {e}."), false, cx),
        };
        pilot::rocket::add_motors(&mut self.motor_files, &motors);
        let Some(d) = &mut self.rocket else { return };
        d.take_motors(&motors);
        let design = d.file.flown().motor.unwrap_or_default();
        let ours = |x: &Motor| motors.iter().any(|m| m.name == x.name && m.maker == x.maker);
        let width = d.rocket.mount.map(|m| m.2);
        let named = d.motors.iter().position(|m| ours(m) && pilot::rocket::is_design(&design, m));
        let pick = named.or_else(|| d.motors.iter().position(|m| ours(m) && width.is_some_and(|w| m.diameter <= w + 5e-4))).or_else(|| d.motors.iter().position(ours));
        match (named, pick) {
            (None, Some(i)) => self.pick_motor(i, cx),
            _ => {
                self.draw_trip(false, cx);
                self.rocket_solid(cx);
            }
        }
        self.rocket_boxes(cx);
        let mut left = if out.is_empty() { String::new() } else { format!(" Not used: {}.", out.join(". ")) };
        if self.rocket.as_ref().is_some_and(|d| d.rocket.mount.is_none()) {
            left += " Add a motor tube and press the motor to put it in the design.";
        }
        self.say(format!("Read {} motor{} from {name}.{left}", motors.len(), if motors.len() == 1 { "" } else { "s" }), true, cx);
    }

    fn show_rocket(&mut self, mut d: Desk, cx: &mut Context<Self>) {
        d.take_motors(&self.motor_files);
        self.page_changes();
        self.rocket = Some(d);
        (self.home, self.open, self.other, self.plane, self.check, self.book, self.part, self.notice) = (false, None, None, None, None, None, None, None);
        self.day = None;
        self.rocket_boxes(cx);
        self.draw_trip(true, cx);
        self.rocket_solid(cx);
        cx.notify();
    }

    /// The new rocket of last time that was never saved. False when there is none, and a sentence when it cannot be read.
    pub(crate) fn bring_back_new_rocket(&mut self, cx: &mut Context<Self>) -> Result<bool, String> {
        let file = unfiled("rocket");
        let Ok(f) = ork::open(ork::FIRST.as_bytes()) else { return Ok(false) };
        let Some(found) = self.drafts.find(&file, "") else { return Ok(false) };
        let mut d = Desk::new(f, None);
        if !d.take(&found.text) {
            return Err(self.unread("the new rocket", &file));
        }
        self.show_rocket(d, cx);
        Ok(true)
    }

    /// Shows the file as it is now, when somebody else changed it and nothing here would be lost.
    pub fn wake_rocket(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.rocket.as_ref().filter(|d| !d.dirty).and_then(|d| d.path.clone().filter(|p| d.watch.changed(p))) else { return };
        if p.is_file() {
            let typed = self.rocket.as_ref().filter(|d| d.other_day()).map(|d| d.launch.clone());
            // The new file is shown, and not what was kept of the old one.
            self.drafts.done(&p);
            self.open_rocket(p, cx);
            // The conditions that somebody typed are in no file, so a new file does not take them away.
            if let (Some(l), Some(d)) = (typed, &mut self.rocket) {
                d.launch = Launch { delay: d.launch.delay, ..l };
                d.work();
                self.draw_trip(true, cx);
            }
        }
    }

    /// Whether it may be left: one with changes asks once.
    pub fn may_leave(&mut self, cx: &mut Context<Self>) -> bool {
        let loss = self.rocket.as_ref().and_then(|d| Loss::of(d.dirty.then_some(Loss::Rocket), d.other_day().then_some(Loss::Conditions)));
        self.asks(loss, |s| s.rocket.as_mut().map(|d| &mut d.closing), cx)
    }

    pub fn save_rocket(&mut self, elsewhere: bool, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        if let Some(p) = d.path.clone().filter(|p| !elsewhere && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ork"))) {
            return self.rocket_to(&p, cx);
        }
        let dir = quarter_kit::save::dir(d.path.as_ref().and_then(|p| p.parent()));
        let rx = cx.prompt_for_new_path(&dir, Some(&format!("{}.ork", d.rocket.name.to_lowercase().replace(' ', "-"))));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                match crate::kept::with_end(p, "ork") {
                    Ok(p) => {
                        quarter_kit::save::used(&p);
                        this.update(cx, |s, cx| s.rocket_to(&p, cx)).ok();
                    }
                    Err(e) => drop(this.update(cx, |s, cx| s.say(e, false, cx))),
                }
            }
        })
        .detach();
    }

    fn rocket_to(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(d) = &mut self.rocket else { return };
        if !d.watch.may_write(path) {
            return self.say(quarter_kit::disk::CHANGED, false, cx);
        }
        let out = d.file.write().and_then(|b| quarter_link::whole(path, b).map_err(|e| e.to_string()));
        match out {
            Ok(()) => {
                let removed = if d.file.take_dropped() { " The results stored by OpenRocket were removed, because they were for the rocket before this change." } else { "" };
                d.saved = d.file.write().ok();
                (d.path, d.dirty, d.closing) = (Some(path.to_path_buf()), false, false);
                self.drafts.done(path);
                self.drafts.done(&unfiled("rocket"));
                d.watch.set(Some(path));
                self.remember(path);
                self.say(format!("Saved {}.{removed}", path.file_name().unwrap_or_default().to_string_lossy()), true, cx);
            }
            Err(e) => {
                self.say(format!("Not saved: {e}."), false, cx);
            }
        }
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Desk)) {
        let Some(d) = &mut self.rocket else { return };
        d.undo.push((d.file.clone(), d.picked, d.launch.clone(), d.motor));
        f(d);
        (d.dirty, d.closing) = (d.changed(), false);
        d.work();
        self.draw_trip(false, cx);
        self.rocket_solid(cx);
        cx.notify();
    }

    /// One step back or forth, of the parts, the motor and the launch conditions.
    pub fn step_rocket(&mut self, forth: bool, cx: &mut Context<Self>) {
        let Some(d) = &mut self.rocket else { return };
        let now = (d.file.clone(), d.picked, d.launch.clone(), d.motor);
        let Some((f, p, l, m)) = d.undo.go(forth, || now) else { return };
        if let Some(d) = &mut self.rocket {
            (d.file, d.picked, d.launch, d.motor) = (f, p, l, m);
            (d.dirty, d.closing) = (d.changed(), false);
            d.work();
        }
        self.rocket_boxes(cx);
        self.draw_trip(false, cx);
        self.rocket_solid(cx);
        cx.notify();
    }

    /// The boxes for what is picked, with the values of the file.
    fn rocket_boxes(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        let t = self.theme.clone();
        let mut made: Vec<(String, String, &'static str)> = vec![];
        match (d.tab, d.picked.and_then(|i| d.rocket.parts.get(i))) {
            (Tab::Part, Some(p)) => made.extend(fields(p.kind).iter().map(|(f, _, _, k)| {
                (f.to_string(), shown(&d.file, p, f, *k).map(pilot::flight::short).unwrap_or_default(), if *f == "overridemass" { "not entered" } else { "" })
            })),
            (Tab::Launch, _) => {
                let l = &d.launch;
                made.extend([("rod", l.rod), ("lean", l.lean), ("wind", l.wind), ("ground", l.ground), ("warm", l.warm)].map(|(n, v)| (n.to_string(), pilot::flight::short(v), "")));
            }
            _ => {}
        }
        let boxes = made
            .into_iter()
            .map(|(name, value, hint)| {
                let input = cx.new(|cx| {
                    let mut i = Input::new(hint, t.clone(), cx);
                    i.set(&value, cx);
                    i
                });
                let field = name.clone();
                cx.subscribe(&input, move |s: &mut Self, i, e, cx| {
                    if matches!(e, InputEvent::Changed) {
                        // A comma that can mean two numbers changes nothing: words such as a name may have one.
                        let text = i.read(cx).text().trim();
                        let text = if quarter_units::typed::two_ways(text) { text.to_string() } else { text.replace(',', ".") };
                        s.typed(&field, &text, cx);
                    }
                })
                .detach();
                (name, input)
            })
            .collect();
        if let Some(d) = &mut self.rocket {
            d.boxes = boxes;
        }
    }

    /// A box was typed in. Half a number changes nothing yet.
    fn typed(&mut self, field: &str, text: &str, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        let number = text.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= if field == "warm" || field == "lean" || field == "ground" { -500. } else { 0. });
        if d.tab == Tab::Launch {
            let Some(v) = number else { return };
            if let Some(d) = &mut self.rocket {
                let mut l = d.launch.clone();
                match field {
                    "rod" if v > 0. => l.rod = v,
                    "lean" => l.lean = v.clamp(-30., 30.),
                    "wind" => l.wind = v,
                    "ground" => l.ground = v,
                    "warm" => l.warm = v.clamp(-40., 60.),
                    _ => return,
                }
                if l == d.launch { return }
                d.undo.push((d.file.clone(), d.picked, std::mem::replace(&mut d.launch, l), d.motor));
                d.closing = false;
                d.work();
            }
            self.draw_trip(false, cx);
            return cx.notify();
        }
        let Some(p) = d.picked.and_then(|i| d.rocket.parts.get(i)).cloned() else { return };
        let Some((name, _, _, k)) = fields(p.kind).iter().find(|f| f.0 == field).copied() else { return };
        // An emptied box of the weighed mass takes it out of the file: the box says "not entered", and so it is.
        if name == "overridemass" && text.is_empty() {
            if d.file.get(&p.node, name).is_some() {
                self.change(cx, |d| {
                    d.file.unset(&p.node, name);
                });
            }
            return;
        }
        if name == AT.0 {
            let Some(to) = number.map(|v| v / k).filter(|to| (to - p.at).abs() > 5e-7) else { return };
            return self.change(cx, |d| {
                d.file.move_to(&p.node, to);
            });
        }
        let same = d.file.get(&p.node, name).and_then(|v| v.split_whitespace().last()?.parse::<f64>().ok());
        let Some(v) = number.filter(|v| *v > 0.).map(|v| v / k) else { return };
        if same.is_some_and(|s| (s - v).abs() < 1e-12) {
            return;
        }
        self.change(cx, |d| {
            d.file.set(&p.node, name, &if name == "fincount" { format!("{:.0}", v.clamp(1., 8.)) } else { format!("{v}") });
        });
    }

    fn pick_motor(&mut self, i: usize, cx: &mut Context<Self>) {
        // The motor that the design has already: a press must not put the best delay over the one that was chosen.
        // A stand-in is not yet in the design, and a press on it puts it there.
        let has = self.rocket.as_ref().is_some_and(|d| d.motor == i && pilot::rocket::other_motor(&d.file.flown().motor.unwrap_or_default(), &d.motors[i]).is_none());
        if has {
            return;
        }
        self.change(cx, |d| {
            let m = &d.motors[i];
            // The delay that comes nearest to the best one for this motor.
            let trip = fly::fly(&d.rocket, m, &Launch { delay: None, ..d.launch.clone() });
            d.launch.delay = m.delays.iter().copied().filter(|d| *d > 0.).min_by(|a, b| (a - trip.best_delay).abs().total_cmp(&(b - trip.best_delay).abs()));
            d.motor = i;
            d.file.choose(m, d.launch.delay);
        });
    }

    fn pick_delay(&mut self, delay: f64, cx: &mut Context<Self>) {
        self.change(cx, |d| {
            d.launch.delay = Some(delay);
            // A delay is no motor: one that stands in for the design's is not written into the file by it.
            let design = d.file.flown().motor.unwrap_or_default();
            if d.motors[d.motor].pushes() && pilot::rocket::other_motor(&design, &d.motors[d.motor]).is_none() {
                d.file.choose(&d.motors[d.motor], Some(delay));
            }
        });
    }

    fn draw_trip(&mut self, fit: bool, cx: &mut Context<Self>) {
        let Some(d) = &self.rocket else { return };
        let x = Rc::new(d.trip.points.iter().map(|p| p.t).collect::<Vec<_>>());
        let curve = |name: &'static str, unit, i: usize, y: Vec<f64>| Curve { name: name.into(), unit, ink: c(INKS[i]), x: x.clone(), y: Rc::new(y), run: 0, dashed: false };
        let p = &d.trip.points;
        let curves = vec![curve("height", "m", 0, p.iter().map(|p| p.height).collect()), curve("up", "m/s", 1, p.iter().map(|p| p.up).collect())];
        self.chart.update(cx, |h, cx| {
            h.curves = curves;
            h.hole = None;
            (h.axis, h.axis_unit) = ("time".into(), "s");
            if fit {
                h.cursors.clear();
            }
            h.fit(cx);
        });
    }

    // ---------- drawing

    pub fn rocket_page(&self, d: &Desk, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let m = &d.motors[d.motor];
        let f = &d.trip;
        // One that turns around goes nowhere near as high, and nobody can say how high.
        let straight = f.stable.is_some_and(|s| s.0 >= 0.);
        // Without thrust data there is no flight: only the balance and the mass are shown, and the check says why.
        let flies = m.pushes();
        let facts = crate::cards::stat_card(t, if !flies { vec![
            ("Stability without motor", f.stable.map_or("no fins".into(), |s| format!("{:.2} cal", s.0)), String::new()),
            ("Mass without motor", format!("{:.0} g", f.liftoff * 1e3), String::new()),
        ] } else { vec![
            ("Apogee", if straight { format!("{:.0} m", f.top) } else { "not known".into() }, if straight { format!("after {:.1} s", f.top_at) } else { "it would turn around".into() }),
            ("Max speed", format!("{:.0} m/s", f.fastest), format!("Mach {:.2}", f.mach)),
            ("Max acceleration", format!("{:.0} g", f.hardest / 9.80665), format!("thrust-to-weight {:.1}", f.lift)),
            ("Rod exit speed", format!("{:.1} m/s", f.rod_speed), format!("{:.1} m rod", d.launch.rod)),
            ("Stability", f.stable.map_or("no fins".into(), |s| format!("{:.2} cal", s.0)), f.stable.map_or(String::new(), |s| format!("{:.2} after burnout", s.1))),
            ("Best delay", format!("{:.1} s", f.best_delay), f.eject.map_or("no parachute".into(), |e| format!("deploys at {:.0} m/s", e.1))),
            ("Landing speed", format!("{:.1} m/s", f.landing), format!("{:.0} m drift, after {:.0} s", f.drift.abs(), f.time)),
            ("Liftoff mass", format!("{:.0} g", f.liftoff * 1e3), format!("{:.0} g without motor", d.rocket.mass() * 1e3)),
        ] });
        let r = d.rocket.clone();
        let motor = m.clone();
        let (theme, picked) = (t.clone(), d.picked);
        let shape = canvas(|_, _, _| (), move |b, (), w, cx| draw(&r, &motor, picked, &theme, b, w, cx)).size_full();
        quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0()
            .child(self.rocket_parts(d, cx))
            .child(quarter_kit::dock::region(t).flex().flex_col().flex_1().min_w_0().min_h_0().child(div().relative().flex_none().h(relative(if d.flat { 0.36 } else { 0.42 }))
                .child(match &d.solid {
                    Some(v) if !d.flat => v.clone().into_any_element(),
                    _ => shape.into_any_element(),
                })
                .child(div().absolute().top_2().right_2().child(button(t, "rocket-flat", if d.flat { "3D view" } else { "Side view" }, Some(if d.flat { "rotate-3d" } else { "ruler" }), Kind::Quiet, cx.listener(|s, _, _, cx| {
                    if let Some(d) = &mut s.rocket {
                        d.flat = !d.flat;
                    }
                    cx.notify();
                }))))).child(facts).when(flies, |region| region.child(div().flex().flex_none().items_center().gap_4().px_4().pt_2().when(!straight, |x| x.child(div().text_size(px(quarter_kit::scale::LABEL)).font_weight(FontWeight::MEDIUM).text_color(c(t.removed_ink)).child("Valid only for a straight flight. This rocket would turn around:"))).children(["altitude", "vertical speed"].into_iter().enumerate().map(|(i, n)| div().flex().items_center().gap_1p5().text_size(px(quarter_kit::scale::LABEL)).child(div().w(px(14.)).h(px(3.)).rounded_full().bg(c(INKS[i]))).child(n)))).child(div().flex_1().min_h_0().px_1().pb_1().child(self.chart.clone()))))
            .child(self.rocket_side(d, cx))
    }

    fn rocket_parts(&self, d: &Desk, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        quarter_kit::dock::region(t).flex().flex_col().flex_none().w(px(246.)).min_h_0()
            .child(div().flex().items_center().justify_between().px_4().pt_4().pb_2().child(div().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child("Parts")).child(button(t, "rocket-new", "New", Some("plus"), Kind::Quiet, cx.listener(|s, _, _, cx| s.new_rocket(cx)))).child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("{:.1} g", d.rocket.mass() * 1e3))))
            .child(div().id("parts").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_3().pb_2().children(d.rocket.parts.iter().enumerate().map(|(i, p)| {
                let on = d.picked == Some(i);
                let outside = matches!(p.form, Form::Cone { .. } | Form::Tube { .. });
                quarter_kit::reach(t, div().id(("part", i))).role(Role::ListItem).aria_label(SharedString::from(p.name.clone())).aria_selected(on).flex().flex_none().items_center().gap_2().h(px(32.)).pr_3().pl(px(if outside { 12. } else { 28. })).rounded_full().cursor_pointer().when(on, |d| d.bg(crate::fill(&t)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover))))
                    .child(div().flex_1().min_w_0().truncate().child(p.name.clone()))
                    .child(div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("{:.1} g", p.mass * 1e3)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(d) = &mut s.rocket {
                            (d.picked, d.tab) = (Some(i), Tab::Part);
                            let body = d.bodies.iter().position(|b| *b == Some(i));
                            if let Some(v) = &d.solid {
                                v.update(cx, |v, cx| v.light(body, cx));
                            }
                        }
                        s.rocket_boxes(cx);
                        cx.notify();
                    }))
            })))
            .child(div().flex_none().px_3().pb_3().child(small_title(t, "Add a part")).child(div().pt_1().flex().flex_wrap().gap_1p5().children(ork::KINDS.iter().enumerate().map(|(i, kind)| {
                let kind: &'static str = kind;
                let fits = match kind { "nose cone" => !d.rocket.parts.iter().any(|p| p.kind == kind), "motor tube" => d.rocket.mount.is_none(), _ => true };
                let mut name = kind.to_string();
                name[..1].make_ascii_uppercase();
                chip(t, ("add", i), name, false, fits).role(Role::Button).on_click(cx.listener(move |s, _, _, cx| s.add_part(kind, cx)))
            }))))
            .when(!d.rocket.left_out.is_empty(), |x| x.child(div().flex_none().p_3().child(small_title(t, "Not simulated")).children(d.rocket.left_out.iter().map(|l| div().pt_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(l.clone())))))
    }

    fn rocket_side(&self, d: &Desk, cx: &Context<Self>) -> AnyElement {
        let t = &self.theme;
        let bad = d.checks.iter().filter(|c| c.grade != Grade::Fine).count();
        let me = cx.entity().downgrade();
        let line = |name: String, unit: &str, input: &Entity<Input>| {
            div().flex().flex_none().items_center().gap_2().child(div().flex_1().child(name)).child(div().w(px(96.)).h(px(28.)).px_2().flex().items_center().rounded(px(10.)).bg(c(t.surface_hover)).child(input.clone())).child(div().w(px(34.)).text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(unit.to_string()))
        };
        let not_used = |field: &str, input: &Entity<Input>| d.not_used(field, input.read(cx).text()).map(|w| div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(w));
        let body: AnyElement = match d.tab {
            Tab::Checks => div().id("checks").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px(px(24.)).py_2().gap_1()
                .children(d.checks.iter().map(|k| {
                    let (name, ink, bg) = match k.grade { Grade::Stop => ("circle-x", t.removed_edge, t.removed_bg), Grade::Look => ("alert", t.changed_edge, t.changed_bg), Grade::Fine => ("circle-check", t.added_edge, quarter_kit::tokens::colour(t, "fill")) };
                    crate::cards::finding(t, name, ink, bg, k.title.clone(), k.detail.clone())
                }))
                .child(div().p_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child("This is a calculation, not permission to fly. Weigh the real parts, and measure the CG of the finished rocket. Use certified commercial motors, and never make or modify one. Follow the safety code of your national rocketry association and the rules of the launch site."))
                .into_any_element(),
            Tab::Part => match d.picked.and_then(|i| d.rocket.parts.get(i)) {
                None => div().p_4().text_color(c(t.ink_3)).child("Select a part on the left.").into_any_element(),
                Some(p) => div().id("part").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_3().gap_2()
                    .child(div().text_size(px(quarter_kit::scale::TITLE)).font_weight(FontWeight::SEMIBOLD).child(p.name.clone()))
                    .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("{}, {:.0} mm from the nose tip, {:.2} g", p.kind, p.at * 1e3, p.mass * 1e3)))
                    .children(fields(p.kind).iter().filter_map(|(f, name, unit, _)| {
                        let input = &d.boxes.iter().find(|b| b.0 == *f)?.1;
                        Some(div().flex().flex_col().flex_none().child(line(name.to_string(), unit, input)).children(not_used(f, input)))
                    }))
                    .child(div().pt_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child("A measured mass is better than the calculated one. Enter it as soon as the part exists."))
                    .child(div().flex().flex_none().pt_2().child(button(t, "rocket-remove", "Remove part", Some("trash"), Kind::Quiet, cx.listener(|s, _, _, cx| s.remove_part(cx)))))
                    .into_any_element(),
            },
            Tab::Launch => {
                let names = [("rod", "Launch rod length", "m"), ("lean", "Rod angle into the wind", "°"), ("wind", "Wind", "m/s"), ("ground", "Altitude above sea level", "m"), ("warm", "Temperature", "°C")];
                let m = &d.motors[d.motor];
                div().id("launch").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().p_3().gap_2()
                    .child(small_title(t, "Motor"))
                    .child(div().flex().flex_wrap().gap_1p5().children(d.motors.iter().enumerate().filter(|(_, x)| x.pushes()).map(|(i, x)| chip(t, ("motor", i), x.name.clone(), i == d.motor, d.rocket.mount.is_none_or(|(_, _, w)| x.diameter <= w + 5e-4)).on_click(cx.listener(move |s, _, _, cx| s.pick_motor(i, cx))))))
                    .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(if m.pushes() { format!("{} {}: {:.1} Ns, average {:.1} N, burn time {:.1} s, {:.0} mm diameter", m.maker, m.name, m.impulse(), m.average(), m.burn(), m.diameter * 1e3) } else { "There is no thrust data for a motor.".to_string() }))
                    .children(d.file.told().map(|x| div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).line_height(relative(1.45)).child(format!("{x} The page changes only this one. To fly a different one, make it the default in OpenRocket, or use `pilot rocket FILE.ork --config ID`."))))
                    .child(div().flex().flex_none().child(button(t, "rocket-motor-file", "Open motor file (.eng, .rse)", Some("folder-open"), Kind::Quiet, cx.listener(|s, _, _, cx| s.ask_motor(cx)))))
                    .when(m.pushes(), |x| x.child(div().pt_1().child(small_title(t, "Delay (s)"))))
                    .child(div().flex().flex_wrap().gap_1p5().children(m.delays.iter().enumerate().filter(|(_, d)| **d > 0.).map(|(i, x)| { let x = *x; chip(t, ("delay", i), format!("{x:.0}"), d.launch.delay == Some(x), true).on_click(cx.listener(move |s, _, _, cx| s.pick_delay(x, cx))) })))
                    .child(div().pt_2().child(small_title(t, "Launch conditions")))
                    .children(names.iter().filter_map(|(f, name, unit)| {
                        let input = &d.boxes.iter().find(|b| b.0 == *f)?.1;
                        Some(div().flex().flex_col().flex_none().child(line(name.to_string(), unit, input)).children(not_used(f, input)))
                    }))
                    .into_any_element()
            }
        };
        let (title, at) = match d.tab {
            Tab::Checks => (if bad > 0 { format!("Checks ({bad})") } else { "Checks".into() }, 0),
            Tab::Part => ("Part".to_string(), 1),
            Tab::Launch => ("Motor and launch".to_string(), 2),
        };
        let track = quarter_kit::pieces::text_segments(t, "rocket-track", &["Checks", "Part", "Launch"], at, self.at[2], 88., move |i, _, cx| {
            _ = me.update(cx, |s, cx| {
                if let Some(d) = &mut s.rocket {
                    d.tab = [Tab::Checks, Tab::Part, Tab::Launch][i];
                }
                s.rocket_boxes(cx);
                cx.notify();
            })
        });
        quarter_kit::pieces::side_panel(t, "rocket-side", title, track, body)
    }

    pub fn rocket_tools(&self, d: &Desk, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = &self.theme;
        vec![
            icon_button(t, "rocket-undo", "undo-2", format!("Undo   {}", quarter_kit::key_text("ctrl-z")), false, cx.listener(|s, _, _, cx| s.step_rocket(false, cx))).into_any_element(),
            icon_button(t, "rocket-redo", "redo-2", format!("Redo   {}", quarter_kit::key_text("ctrl-y")), false, cx.listener(|s, _, _, cx| s.step_rocket(true, cx))).into_any_element(),
            button(t, "rocket-save", "Save", Some("save"), if d.dirty { Kind::Primary } else { Kind::Quiet }, cx.listener(|s, _, _, cx| s.save_rocket(false, cx))).into_any_element(),
        ]
    }
}

fn chip(t: &Theme, id: (&'static str, usize), name: String, on: bool, fits: bool) -> Stateful<Div> {
    quarter_kit::reach(t, div().id(id)).role(Role::RadioButton).aria_label(SharedString::from(name.clone())).aria_selected(on).flex().items_center().h(px(26.)).px_2p5().rounded_full().cursor_pointer().text_size(px(quarter_kit::scale::LABEL)).when(on, |d| d.bg(crate::fill(&t)).text_color(c(t.ink)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover)))).when(!fits, |d| d.text_color(c(t.ink_3))).child(name)
}

/// The rocket from the side, to scale, its tip at the left.
fn draw(r: &Rocket, m: &Motor, picked: Option<usize>, t: &Theme, b: Bounds<Pixels>, w: &mut Window, cx: &mut gpui::App) {
    let long = r.length().max(r.mount.map_or(0., |m| m.1));
    if long <= 0. {
        return;
    }
    let tall = 2. * r.parts.iter().map(|p| if let Form::Fins { span, body, .. } = p.form { span + body } else { p.form.radius(0., p.length).max(p.form.radius(1., p.length)) }).fold(0., f64::max);
    let (wide, high) = (f64::from(f32::from(b.size.width)), f64::from(f32::from(b.size.height)));
    let k = ((wide - 70.) / long).min((high - 78.) / tall.max(1e-6));
    let (left, mid) = (f64::from(f32::from(b.left())) + (wide - long * k) / 2., f64::from(f32::from(b.top())) + high / 2. - 4.);
    let at = |x: f64, y: f64| -> Point<Pixels> { point(px((left + x * k) as f32), px((mid + y * k) as f32)) };
    let area = |w: &mut Window, p: &[(f64, f64)], bg: gpui::Hsla, ink: gpui::Hsla| {
        let mut path = PathBuilder::fill();
        let mut edge = PathBuilder::stroke(px(1.5));
        for (i, (x, y)) in p.iter().enumerate() {
            if i == 0 {
                path.move_to(at(*x, *y));
                edge.move_to(at(*x, *y));
            } else {
                path.line_to(at(*x, *y));
                edge.line_to(at(*x, *y));
            }
        }
        path.close();
        edge.close();
        if let Ok(p) = path.build() {
            w.paint_path(p, bg);
        }
        if let Ok(p) = edge.build() {
            w.paint_path(p, ink);
        }
    };
    let (skin, line, blue) = (crate::fill(&t), c(t.ink_2), c(t.action));
    let look = |i: usize| if picked == Some(i) { (blue.opacity(0.22), blue) } else { (skin, line) };
    let order = |p: &Part| match p.form { Form::Fins { .. } => 0, Form::Cone { .. } | Form::Tube { .. } => 1, _ => 2 };
    let mut list: Vec<(usize, &Part)> = r.parts.iter().enumerate().collect();
    list.sort_by_key(|(_, p)| order(p));
    for (i, p) in list {
        let (bg, ink) = look(i);
        match &p.form {
            Form::Cone { shape, front, back } => {
                let edge = |x: f64| if *front == 0. { profile(*shape, x, p.length, *back) * back } else { front + (back - front) * x };
                let n = if *shape == Nose::Cone && *front == 0. { 1 } else { 40 };
                let up: Vec<(f64, f64)> = (0..=n).map(|i| { let x = i as f64 / n as f64; (p.at + x * p.length, -edge(x)) }).collect();
                let mut all = up.clone();
                all.extend(up.iter().rev().map(|(x, y)| (*x, -y)));
                area(w, &all, bg, ink);
            }
            Form::Tube { radius } => area(w, &[(p.at, -radius), (p.at + p.length, -radius), (p.at + p.length, *radius), (p.at, *radius)], bg, ink),
            Form::Fins { root, tip, span, sweep, body, .. } => {
                for s in [-1., 1.] {
                    area(w, &[(p.at, s * body), (p.at + sweep, s * (body + span)), (p.at + sweep + tip, s * (body + span)), (p.at + root, s * body)], bg, ink);
                }
            }
            Form::Inside | Form::Chute { .. } => {
                // Inside things are drawn small and faint, wide enough to be seen.
                let half = r.width() * if matches!(p.form, Form::Chute { .. }) || p.kind == "weight" { 0.3 } else { 0.42 };
                let (bg, ink) = if picked == Some(i) { (blue.opacity(0.3), blue) } else if p.kind == "weight" { (c(t.changed_bg), c(t.changed_edge).opacity(0.7)) } else { (gpui::transparent_black(), c(t.ink_3).opacity(0.45)) };
                area(w, &[(p.at, -half), (p.at + p.length, -half), (p.at + p.length, half), (p.at, half)], bg, ink);
            }
            Form::Lug { .. } => {}
        }
    }
    if let Some((_, back, _)) = r.mount {
        let (a, h) = (back - m.length, m.diameter / 2.);
        area(w, &[(a, -h), (back, -h), (back, h), (a, h)], quarter_kit::palette::series(1).opacity(0.22), quarter_kit::palette::series(1));
    }
    let mut mark = |x: f64, name: &str, ink: gpui::Hsla, below: bool| {
        let p = at(x, 0.);
        w.paint_quad(fill(Bounds::centered_at(p, size(px(13.), px(13.))), c(t.surface)).corner_radii(px(6.5)));
        w.paint_quad(fill(Bounds::centered_at(p, size(px(9.), px(9.))), ink).corner_radii(px(4.5)));
        let s = format!("{name} {:.0} mm", x * 1e3);
        let run = gpui::TextRun { len: s.len(), font: font(t.font_ui), color: ink, background_color: None, underline: None, strikethrough: None };
        let l = w.text_system().shape_line(s.into(), px(11.5), &[run], None);
        let y = if below { b.bottom() - px(20.) } else { b.top() + px(8.) };
        w.paint_quad(fill(Bounds::from_corners(point(p.x - px(0.5), if below { p.y } else { y + px(16.) }), point(p.x + px(0.5), if below { y } else { p.y })), ink.opacity(0.5)));
        l.paint(point((p.x - l.width / 2.).max(b.left() + px(6.)), y), px(14.), gpui::TextAlign::Left, None, w, cx).ok();
    };
    mark(fly::loaded(r, m, 0.).1, "balance", blue, false);
    if let Some((x, _)) = r.cp(0.3) {
        mark(x, "pressure of the air", c(t.removed_edge), true);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    const NOT_THIS: &str = "These results are not for this rocket";

    /// The window with this file open as a rocket.
    fn opened<'a>(name: &str, text: &str, cx: &'a mut TestAppContext) -> (Entity<Pilot>, &'a mut VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let dir = std::env::temp_dir().join(format!("pilot-rocket-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{name}.ork"));
        std::fs::write(&file, text).unwrap();
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_rocket(file, cx));
        cx.run_until_parked();
        let _ = std::fs::remove_dir_all(&dir);
        (s, cx)
    }

    /// The first rocket with a motor that is not in the list.
    fn unknown_motor() -> String {
        ork::FIRST.replace("<designation>D12</designation>", "<designation>G74W</designation>")
    }

    /// The same, with OpenRocket's stored curve of that motor, which stops while it still pushes.
    fn cut_curve() -> String {
        let row = |t: f64, push: f64, motor: f64, speed: f64| format!("<datapoint>{t},{push},{motor},0.3,0.35,0.5,0.6,{speed}</datapoint>");
        let rows = [row(0., 0., 0.15, 0.), row(0.1, 80., 0.14, 30.), row(0.5, 80., 0.12, 90.)].concat();
        let sim = format!("<simulations><simulation><name>Old</name><conditions><configid>c6-5</configid></conditions><flightdata maxaltitude=\"500\" maxvelocity=\"150\" launchrodvelocity=\"20\" groundhitvelocity=\"5\"><databranch types=\"time,thrust_force,motor_mass,mass,cg_location,cp_location,drag_coeff,velocity_total\">{rows}</databranch></flightdata></simulation></simulations>");
        unknown_motor().replace("</openrocket>", &format!("{sim}\n</openrocket>"))
    }

    /// The first check, and what stands under Not simulated.
    fn said(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> (String, String, String) {
        s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().expect("a rocket is open");
            (d.checks[0].title.clone(), d.checks[0].detail.clone(), d.rocket.left_out.join(" "))
        })
    }

    fn design_motor(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> String {
        s.read_with(cx, |s, _| s.rocket.as_ref().unwrap().file.choices()[0].motor.clone())
    }


    /// The first rocket with a C6 for a second configuration, and it stands before the D12 of the default one.
    fn two_configurations() -> String {
        let own = "<motor configid=\"c6-5\">";
        assert_eq!(ork::FIRST.matches(own).count(), 1);
        ork::FIRST.replace(own, &format!("<motor configid=\"small\"><type>single</type><manufacturer>Estes</manufacturer><designation>C6</designation><diameter>0.018</diameter><length>0.07</length><delay>3.0</delay></motor>{own}"))
    }




    #[gpui::test]
    fn a_number_that_is_not_used_as_typed_is_said(cx: &mut TestAppContext) {
        let (s, cx) = opened("unused", ork::FIRST, cx);
        s.update(cx, |s, cx| {
            s.rocket.as_mut().unwrap().tab = Tab::Launch;
            s.typed("lean", "45", cx);
        });
        s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            assert!(d.not_used("lean", "45").is_some_and(|w| w.ends_with("uses 30.")), "cut to 30");
            assert_eq!(d.not_used("lean", "30"), None);
            assert!(d.not_used("wind", "gusty").is_some());
        });
    }

    /// Picks the nose cone, as a click on it does.
    fn pick_nose(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> Vec<usize> {
        s.update(cx, |s, cx| {
            let d = s.rocket.as_mut().unwrap();
            let i = d.rocket.parts.iter().position(|p| p.kind == "nose cone").unwrap();
            (d.picked, d.tab) = (Some(i), Tab::Part);
            let node = d.rocket.parts[i].node.clone();
            s.rocket_boxes(cx);
            node
        })
    }

    /// The shoulder of a nose is not shown, so nobody sees it go wrong: its gap is the one of the nose before the typing, also when
    /// the typing goes on after an undo in the middle of it.
    #[gpui::test]
    fn a_diameter_typed_key_by_key_keeps_the_shoulder_in_its_tube(cx: &mut TestAppContext) {
        let (s, cx) = opened("shoulder", ork::FIRST, cx);
        let nose = pick_nose(&s, cx);
        let now = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            (d.file.get(&nose, "aftradius").unwrap(), d.file.get(&nose, "aftshoulderradius").unwrap(), d.dirty)
        });
        let first = now(&s, cx);
        let of = |radius: &str, shoulder: &str| (radius.to_string(), shoulder.to_string(), true);
        for text in ["1", "10", "100"] {
            s.update(cx, |s, cx| s.typed("aftradius", text, cx));
        }
        assert_eq!(now(&s, cx), of("0.05", "0.0491"));
        for _ in 0..2 {
            s.update(cx, |s, cx| s.step_rocket(false, cx));
        }
        assert_eq!(now(&s, cx), of("0.0005", "0"), "1 mm");
        s.update(cx, |s, cx| s.typed("aftradius", "100", cx));
        assert_eq!(now(&s, cx), of("0.05", "0.0491"));
        for _ in 0..2 {
            s.update(cx, |s, cx| s.step_rocket(false, cx));
        }
        assert_eq!(now(&s, cx), first, "undo gives the nose back as it was opened");
        assert!(!first.2);
    }

    /// The weighed mass in the file, the mass without the motor and the mass on the pad.
    fn weighs(s: &Entity<Pilot>, node: &[usize], cx: &mut VisualTestContext) -> (Option<String>, f64, f64) {
        s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            (d.file.get(node, "overridemass"), d.rocket.mass(), d.trip.liftoff)
        })
    }

    #[gpui::test]
    fn a_weighed_mass_that_is_erased_is_gone_from_the_file(cx: &mut TestAppContext) {
        let (s, cx) = opened("weighed", ork::FIRST, cx);
        let nose = pick_nose(&s, cx);
        let computed = weighs(&s, &nose, cx);
        assert_eq!(computed.0, None);
        // 250 is typed, and then erased one sign at a time.
        for text in ["2", "25", "250"] {
            s.update(cx, |s, cx| s.typed("overridemass", text, cx));
        }
        assert_eq!(weighs(&s, &nose, cx).0.as_deref(), Some("0.25"));
        for text in ["25", "2", ""] {
            s.update(cx, |s, cx| s.typed("overridemass", text, cx));
        }
        assert_eq!(weighs(&s, &nose, cx), computed, "the computed mass again");
        assert!(!s.read_with(cx, |s, _| s.rocket.as_ref().unwrap().dirty), "the file is as it was opened");
    }

    #[gpui::test]
    fn a_weighed_mass_of_the_opened_file_can_be_cleared(cx: &mut TestAppContext) {
        let with = ork::FIRST.replace("<name>Nose</name>", "<name>Nose</name><overridemass>0.002</overridemass>");
        let computed = ork::open(ork::FIRST.as_bytes()).unwrap().rocket().mass();
        let (s, cx) = opened("cleared", &with, cx);
        let nose = pick_nose(&s, cx);
        assert!((weighs(&s, &nose, cx).1 - computed).abs() > 0.001);
        s.update(cx, |s, cx| s.typed("overridemass", "", cx));
        let after = weighs(&s, &nose, cx);
        assert!(after.0.is_none() && (after.1 - computed).abs() < 1e-12, "{after:?} {computed}");
    }

    /// A rocket is built from a nose and a tube, flown with a motor of a person's own file, saved and opened again.
    #[gpui::test]
    fn a_rocket_is_built_part_by_part_and_flown_with_an_own_motor(cx: &mut TestAppContext) {
        let (s, cx) = opened("build", ork::FIRST, cx);
        s.update(cx, |s, cx| s.new_rocket(cx));
        let parts = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.rocket.as_ref().unwrap().rocket.parts.iter().map(|p| p.kind).collect::<Vec<_>>());
        assert_eq!(parts(&s, cx), ["nose cone", "body tube"]);
        for kind in ["fins", "motor tube", "parachute", "weight"] {
            s.update(cx, |s, cx| s.add_part(kind, cx));
        }
        assert_eq!(parts(&s, cx).len(), 6);
        // The weight is picked, since it was added last: it is moved, and undo puts it back.
        let at = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            d.rocket.parts.iter().find(|p| p.kind == "weight").map(|p| p.at)
        });
        let was = at(&s, cx);
        s.update(cx, |s, cx| s.typed("at", "50", cx));
        assert!(at(&s, cx).is_some_and(|a| (a - 0.05).abs() < 1e-9), "{:?}", at(&s, cx));
        s.update(cx, |s, cx| s.step_rocket(false, cx));
        assert_eq!(at(&s, cx), was);
        // 0.1 s up to 20 N, 1 s flat, 0.1 s down: 1 + 20 + 1 = 22 Ns.
        let dir = std::env::temp_dir().join(format!("pilot-motor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let eng = dir.join("own.eng");
        std::fs::write(&eng, "T20 24 70 3-5-7 0.012 0.040 Test\n0.1 20\n1.1 20\n1.2 0\n").unwrap();
        s.update(cx, |s, cx| s.load_motor(&eng, cx));
        let (name, impulse, top, liftoff, dry, written, saved) = s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            let m = &d.motors[d.motor];
            (m.name.clone(), m.impulse(), d.trip.top, d.trip.liftoff, d.rocket.mass(), d.file.flown().motor.unwrap_or_default().motor, d.file.write().unwrap())
        });
        assert_eq!((name.as_str(), written.as_str()), ("T20", "T20"));
        assert!((impulse - 22.).abs() < 1e-9 && (liftoff - dry - 0.040).abs() < 1e-12 && top > 20., "{impulse} {liftoff} {dry} {top}");
        // Opened again in the same window, the motor is still there and no other one stands in for it.
        let file = dir.join("built.ork");
        std::fs::write(&file, &saved).unwrap();
        s.update(cx, |s, cx| {
            s.rocket = None;
            s.open_rocket(file.clone(), cx);
        });
        s.read_with(cx, |s, _| {
            let d = s.rocket.as_ref().unwrap();
            assert_eq!(d.motors[d.motor].name, "T20");
            assert_eq!(d.trip.top, top);
            assert!(!d.dirty && d.rocket.not_this().is_empty(), "{:?}", d.rocket.not_this());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
