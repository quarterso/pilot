//! OpenRocket's files (`.ork`): XML, alone or in a zip. All that is in one is kept when it is written again, also what
//! Pilot does not know. Pilot writes plain XML, which OpenRocket opens too, and which Git can show line by line.

use std::f64::consts::PI;
use std::io::{Cursor, Read};

use xmltree::{Element, XMLNode};

use super::fly::{Launch, Trip};
use super::motor::Motor;
use super::shape::{Deploy, Edge, Form, Nose, Part, Rocket, Shoulder, shell};

mod build;
pub use build::{BLANK, KINDS};

#[derive(Debug, Clone)]
pub struct File {
    root: Element,
    /// What else stood in the zip beside the rocket, such as the pictures of decals: written back with it.
    kept: Vec<(String, Vec<u8>)>,
    /// OpenRocket's stored results were taken out since this was last asked.
    dropped: bool,
    /// The id of the configuration that was asked for. None flies the default of the file.
    picked: Option<String>,
    /// The shoulders beside a diameter that was changed here. It goes with the file through undo, and is not written.
    fits: Vec<Fit>,
}

/// How a shoulder fitted before the first change of the diameter beside it. A number is typed sign by sign: a nose that is
/// 1 mm wide on the way to 100 mm has no room for a shoulder, and the gap cannot be read from it any more.
#[derive(Debug, Clone)]
struct Fit {
    node: Vec<usize>,
    /// The name of its radius in the file.
    side: &'static str,
    /// The two radii as they were written here. Others in the file mean that somebody else changed them.
    radius: f64,
    shoulder: f64,
    /// How much narrower the shoulder is. None for one that did not fit, or that is not there: it stays as it is.
    gap: Option<f64>,
}

/// A way that the rocket is flown: its motor and the delay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub id: String,
    pub motor: String,
    pub maker: String,
    pub delay: Option<f64>,
    /// The file says that the delay is "none": the motor is plugged and has no ejection charge.
    pub plugged: bool,
}

/// One configuration of the design: the motors that are put in for one flight.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub id: String,
    /// The name that the file gives it. Most have none.
    pub name: String,
    /// The file marks it as its default.
    pub default: bool,
    /// Its first motor, which is the one that is flown.
    pub motor: Option<Choice>,
    /// Its motors in words, one for each place that has one.
    pub motors: Vec<String>,
}

impl Config {
    /// The name in the file, or else its motors, as OpenRocket shows it. A name with {motors} in it is a pattern and no name.
    pub fn title(&self) -> String {
        if !self.name.is_empty() && !self.name.contains('{') {
            self.name.clone()
        } else if self.motors.is_empty() {
            "no motor".into()
        } else {
            self.motors.join(" + ")
        }
    }

    /// What names it on the command line, and what it is.
    pub fn label(&self) -> String {
        let title = self.title();
        if self.id.is_empty() || self.id == title { title } else { format!("{} ({title})", self.id) }
    }
}

const LARGEST: u64 = 64 * 1024 * 1024;

/// The most parts of a rocket that is read. A large real one has some hundreds; comparing two takes memory for every pair.
const MOST_PARTS: usize = 5000;

/// The most levels of elements inside each other that is read. A real file has about a dozen; a file with a hundred thousand
/// would take the stack of the reader down with it.
const DEEPEST: usize = 200;

/// Whether the XML nests deeper than [`DEEPEST`]: counted by its tags alone, before anything is built from it.
pub(crate) fn too_deep(b: &[u8]) -> bool {
    let (mut depth, mut i) = (0usize, 0usize);
    let skip = |i: usize, end: &[u8]| b[i..].windows(end.len()).position(|w| w == end).map_or(b.len(), |p| i + p + end.len());
    while let Some(p) = b[i..].iter().position(|c| *c == b'<') {
        i += p;
        let rest = &b[i + 1..];
        i = match rest.first() {
            Some(b'/') => {
                depth = depth.saturating_sub(1);
                skip(i, b">")
            }
            Some(b'?') => skip(i, b"?>"),
            Some(b'!') if rest.starts_with(b"!--") => skip(i, b"-->"),
            Some(b'!') if rest.starts_with(b"![CDATA[") => skip(i, b"]]>"),
            Some(b'!') => skip(i, b">"),
            _ => {
                // A start tag, to its ">" outside the quotes of its attributes.
                let (mut quote, mut j) = (None, i + 1);
                while j < b.len() && (quote.is_some() || b[j] != b'>') {
                    match (quote, b[j]) {
                        (None, q @ (b'"' | b'\'')) => quote = Some(q),
                        (Some(q), c) if c == q => quote = None,
                        _ => {}
                    }
                    j += 1;
                }
                if j > i + 1 && b[j - 1] != b'/' {
                    depth += 1;
                    if depth > DEEPEST {
                        return true;
                    }
                }
                // A file that is cut inside this tag has no ">" to step over.
                (j + 1).min(b.len())
            }
        };
    }
    false
}

pub fn open(bytes: &[u8]) -> Result<File, String> {
    let mut kept = vec![];
    let text = if bytes.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("the zip is damaged: {e}"))?;
        let mut out = vec![];
        z.by_name("rocket.ork").map_err(|_| "the zip has no rocket in it".to_string())?.take(LARGEST).read_to_end(&mut out).map_err(|e| e.to_string())?;
        // Everything else in it is kept, so that saving cannot lose it.
        let mut room = LARGEST.saturating_sub(out.len() as u64);
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| format!("the zip is damaged: {e}"))?;
            if f.name() == "rocket.ork" {
                continue;
            }
            let (name, mut b) = (f.name().to_string(), vec![]);
            (&mut f).take(room + 1).read_to_end(&mut b).map_err(|e| format!("{name} in the zip cannot be read: {e}"))?;
            room = room.checked_sub(b.len() as u64).ok_or("the zip is too large")?;
            kept.push((name, b));
        }
        out
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = vec![];
        flate2::read::GzDecoder::new(bytes).take(LARGEST).read_to_end(&mut out).map_err(|e| e.to_string())?;
        out
    } else {
        bytes.to_vec()
    };
    if too_deep(&text) {
        return Err(format!("it is nested more than {DEEPEST} levels deep, which no OpenRocket file is"));
    }
    let root = Element::parse(Cursor::new(text)).map_err(|e| format!("it is not an OpenRocket file: {e}"))?;
    if root.name != "openrocket" || root.get_child("rocket").is_none() {
        return Err("it is not an OpenRocket file".into());
    }
    let file = File { root, kept, dropped: false, picked: None, fits: vec![] };
    let parts = file.rocket().parts.len();
    if parts > MOST_PARTS {
        return Err(format!("it has {parts} parts, and Pilot reads at most {MOST_PARTS}"));
    }
    Ok(file)
}

fn say(e: &Element, name: &str) -> Option<String> {
    e.get_child(name).and_then(|c| c.get_text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// A number, also behind "auto", where OpenRocket writes what it worked out.
fn num(e: &Element, name: &str) -> Option<f64> {
    say(e, name)?.split_whitespace().last()?.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Without rounding noise in the file: a tenth of a micrometre.
fn tidy(v: f64) -> f64 {
    (v * 1e7).round() / 1e7
}

/// The wall of a part. One that is filled is thicker than any part is wide.
fn wall(e: &Element) -> f64 {
    num(e, "thickness").unwrap_or_else(|| if say(e, "thickness").as_deref() == Some("filled") { 1. } else { 0. })
}

/// The children with one of these names, and their places in the list.
fn named<'a>(e: &'a Element, names: &'a [&'a str]) -> impl Iterator<Item = (usize, &'a Element)> + 'a {
    e.children.iter().enumerate().filter_map(|(i, c)| c.as_element().map(|c| (i, c))).filter(move |(_, c)| names.contains(&c.name.as_str()))
}

/// The names of the radius at the front and at the back of a nose, a tube or a transition. A nose has one, where it is wide:
/// that is the front of one that is turned around at the tail.
fn edges(e: &Element) -> (Option<&'static str>, Option<&'static str>) {
    match e.name.as_str() {
        "bodytube" => (Some("radius"), Some("radius")),
        "transition" => (Some("foreradius"), Some("aftradius")),
        _ if say(e, "isflipped").as_deref() == Some("true") => (Some("aftradius"), None),
        _ => (None, Some("aftradius")),
    }
}

/// The names of the radius and the length of the shoulder that is beside a radius.
fn shoulder_at(field: &str) -> Option<(&'static str, &'static str)> {
    match field {
        "aftradius" => Some(("aftshoulderradius", "aftshoulderlength")),
        "foreradius" => Some(("foreshoulderradius", "foreshoulderlength")),
        _ => None,
    }
}

/// Whether OpenRocket works this size out from a part beside it, and wrote what came out behind the "auto". An "auto" alone, as
/// older versions write it, stays alone: they cannot read a number there.
fn automatic(e: &Element, name: &str) -> bool {
    say(e, name).is_some_and(|v| v.starts_with("auto")) && num(e, name).is_some()
}

/// The radius that a part of the row gives to an automatic one behind it (`back`) or before it. An automatic tube hands on what
/// it gets from its other side; an automatic end of a nose or a transition has nothing to give.
fn gives(row: &[(Vec<usize>, &Element)], mut i: usize, back: bool) -> Option<f64> {
    loop {
        let (_, e) = row.get(i)?;
        let (front, rear) = edges(e);
        let edge = if back { rear } else { front };
        let field = edge?;
        if !say(e, field)?.starts_with("auto") {
            return num(e, field);
        }
        if e.name != "bodytube" {
            return None;
        }
        i = if back { i.checked_sub(1)? } else { i + 1 };
    }
}

fn density(e: &Element, name: &str) -> f64 {
    e.get_child(name).and_then(|m| m.attributes.get("density")).and_then(|d| d.parse().ok()).unwrap_or(0.)
}

fn rough(e: &Element) -> f64 {
    match say(e, "finish").as_deref() {
        // Finish.MIRROR of ExternalComponent.java (opened 2026-12-24).
        Some("mirror") => 0.,
        Some("rough") => 500e-6,
        Some("roughunfinished") => 250e-6,
        Some("unfinished") => 150e-6,
        Some("smooth") => 20e-6,
        Some("polished") => 2e-6,
        Some("finishpolished") => 0.5e-6,
        Some("optimum") => 5e-6,
        _ => 60e-6,
    }
}

/// Where a part begins, from the tip, by how its file says it: from the front, the middle or the back of what holds it.
fn place(e: &Element, up: (f64, f64), length: f64) -> f64 {
    let p = e.get_child("axialoffset").or_else(|| e.get_child("position"));
    let off = p.and_then(|p| p.get_text()).and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.);
    let how = p.and_then(|p| p.attributes.get("method").or_else(|| p.attributes.get("type"))).map(String::as_str).unwrap_or("top");
    match how {
        "absolute" => off,
        "middle" => up.0 + (up.1 - length) / 2. + off,
        "bottom" => up.0 + up.1 - length + off,
        "after" => up.0 + up.1 + off,
        _ => up.0 + off,
    }
}

struct Walk {
    parts: Vec<Part>,
    /// Each place for a motor, with the ids of the configurations that have a motor in it.
    mounts: Vec<(Vec<String>, (f64, f64, f64))>,
    left_out: Vec<String>,
}

impl Walk {
    fn left(&mut self, what: &str) {
        if !self.left_out.iter().any(|l| l == what) {
            self.left_out.push(what.into());
        }
    }

    /// Reads the parts inside `e`, which is from `up.0` on and `up.1` long, with these radii outside and inside.
    fn inside(&mut self, e: &Element, up: (f64, f64), outer: f64, inner: f64, node: &[usize]) {
        let Some((si, subs)) = e.children.iter().enumerate().find_map(|(i, c)| c.as_element().filter(|c| c.name == "subcomponents").map(|c| (i, c))) else { return };
        let mut tube = 0f64;
        for c in subs.children.iter().filter_map(XMLNode::as_element).filter(|c| c.name == "innertube") {
            tube = tube.max(num(c, "outerradius").unwrap_or(0.));
        }
        let mut next = up.0;
        for (i, c) in subs.children.iter().enumerate().filter_map(|(i, c)| c.as_element().map(|c| (i, c))) {
            let mut at: Vec<usize> = node.to_vec();
            at.extend([si, i]);
            next = self.one(c, up, outer, inner, tube, next, &at);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn one(&mut self, e: &Element, up: (f64, f64), outer: f64, inner: f64, tube: f64, next: f64, node: &[usize]) -> f64 {
        let name = say(e, "name").unwrap_or_else(|| e.name.clone());
        let length = num(e, "length").or_else(|| num(e, "packedlength")).unwrap_or(0.);
        let d = density(e, "material");
        let thick = wall(e);
        let many = num(e, "instancecount").unwrap_or(1.).max(1.);
        let rough = rough(e);
        let from = self.parts.len();
        let put = |w: &mut Walk, kind: &'static str, at: f64, length: f64, mass: f64, cg: f64, form: Form| w.parts.push(Part { name: name.clone(), kind, at, length, mass, cg, form, rough, node: node.to_vec() });
        // Older files write "auto" and no number: what the size is cannot be read, and 0 is not it.
        let open = |field: &str| say(e, field).is_some() && num(e, field).is_none();
        let ring = |ro: f64, ri: f64, l: f64| PI * (ro * ro - ri * ri).max(0.) * l * d;
        let mut end = next;
        let mut own = (up.0, up.1, outer, inner);
        match e.name.as_str() {
            "stage" => {
                own = (next, 0., 0., 0.);
            }
            "nosecone" | "transition" => {
                if open("aftradius") || e.name == "transition" && open("foreradius") {
                    self.left(super::shape::AUTO_SIZE);
                }
                let aft = num(e, "aftradius").unwrap_or(outer);
                let fore = if e.name == "nosecone" { 0. } else { num(e, "foreradius").unwrap_or(outer) };
                let k = num(e, "shapeparameter").unwrap_or(0.);
                let shape = match say(e, "shape").as_deref() {
                    Some("ogive") => Nose::Ogive,
                    Some("ellipsoid") => Nose::Ellipsoid,
                    Some("power") => Nose::Power(k),
                    Some("parabolic") => Nose::Parabolic,
                    Some("haack") => Nose::Haack(k),
                    _ => Nose::Cone,
                };
                let form = Form::Cone { shape, front: fore, back: aft };
                let (m, cg) = shell(&form, length, thick, d);
                // The shoulder sits in the tube behind.
                let (sr, sl, st) = (num(e, "aftshoulderradius").unwrap_or(0.), num(e, "aftshoulderlength").unwrap_or(0.), num(e, "aftshoulderthickness").unwrap_or(0.));
                let cap = if say(e, "aftshouldercapped").as_deref() == Some("true") { PI * (sr - st).max(0.).powi(2) * st * d } else { 0. };
                let sm = ring(sr, (sr - st).max(0.), sl) + cap;
                let all = m + sm;
                let c = if all > 0. { (m * cg + ring(sr, (sr - st).max(0.), sl) * (length + sl / 2.) + cap * (length + sl - st / 2.)) / all } else { length / 2. };
                put(self, if e.name == "nosecone" { "nose cone" } else { "transition" }, next, length, all, next + c, form);
                end = next + length;
                own = (next, length, aft, (aft - thick).max(0.));
            }
            "bodytube" => {
                if open("radius") {
                    self.left(super::shape::AUTO_SIZE);
                }
                let r = num(e, "radius").unwrap_or(outer);
                put(self, "body tube", next, length, ring(r, (r - thick).max(0.), length), next + length / 2., Form::Tube { radius: r });
                end = next + length;
                own = (next, length, r, (r - thick).max(0.));
                if e.get_child("motormount").is_some() {
                    self.mounts.push((configs_in(e), (next, next + length + num_in(e, "motormount", "overhang"), 2. * (r - thick))));
                }
            }
            "trapezoidfinset" | "ellipticalfinset" | "freeformfinset" => {
                let count = num(e, "fincount").or(num(e, "instancecount")).unwrap_or(3.).max(1.);
                let (root, tip, span, sweep) = match e.name.as_str() {
                    "trapezoidfinset" => (num(e, "rootchord").unwrap_or(0.), num(e, "tipchord").unwrap_or(0.), num(e, "height").unwrap_or(0.), num(e, "sweeplength").unwrap_or(0.)),
                    "ellipticalfinset" => {
                        // A trapezoid of the same area and middle.
                        let (r, h) = (num(e, "rootchord").unwrap_or(0.), num(e, "height").unwrap_or(0.));
                        (r, r * (PI / 2. - 1.), h, r * (1. - (PI / 2. - 1.)) / 2.)
                    }
                    _ => {
                        self.left("Freeform fins are approximated by the closest trapezoid.");
                        free(e)
                    }
                };
                let at = place(e, up, root);
                let area = (root + tip) / 2. * span;
                let cg = if root + tip > 0. { (root * root + root * tip + tip * tip + sweep * (root + 2. * tip)) / (3. * (root + tip)) } else { 0. };
                let edge = match say(e, "crosssection").as_deref() { Some("rounded") => Edge::Rounded, Some("airfoil") => Edge::Airfoil, _ => Edge::Square };
                put(self, "fins", at, root, count * area * thick * d, at + cg, Form::Fins { count: count as u32, root, tip, span, sweep, thickness: thick, edge, body: outer });
            }
            "launchlug" => {
                let (ro, at) = (num(e, "radius").unwrap_or(0.), place(e, up, length));
                let ri = (ro - thick).max(0.);
                let front = PI * (ro * ro - ri * ri * (1. - length / (4. * ro).max(1e-9)).max(0.));
                put(self, "launch lug", at, length, many * ring(ro, ri, length), at + length / 2., Form::Lug { front: many * front * (1.3 - 0.3 * length / (2. * ro).max(1e-9)).max(1.), skin: many * 2. * PI * (ro + ri) * length });
            }
            "railbutton" => {
                let (r, h) = (num(e, "outerdiameter").unwrap_or(0.) / 2., num(e, "height").unwrap_or(0.));
                let at = place(e, up, 2. * r);
                put(self, "rail button", at, 2. * r, many * PI * r * r * h * d, at + r, Form::Lug { front: many * 2. * r * h, skin: 0. });
            }
            "innertube" | "tubecoupler" | "engineblock" | "centeringring" | "bulkhead" => {
                let ro = num(e, "outerradius").unwrap_or(inner);
                let ri = match e.name.as_str() {
                    "bulkhead" => 0.,
                    "centeringring" => num(e, "innerradius").unwrap_or(tube),
                    _ => (ro - thick).max(0.),
                };
                let at = place(e, up, length);
                let kind = match e.name.as_str() { "innertube" => "inner tube", "tubecoupler" => "coupler", "engineblock" => "motor block", "bulkhead" => "bulkhead", _ => "centering ring" };
                put(self, kind, at, length, many * ring(ro, ri, length), at + length / 2., Form::Inside);
                own = (at, length, ro, ri);
                if e.get_child("motormount").is_some() {
                    if say(e, "clusterconfiguration").is_some_and(|c| c != "single") {
                        self.left(super::shape::MOTORS);
                    }
                    self.mounts.push((configs_in(e), (at, at + length + num_in(e, "motormount", "overhang"), 2. * ri)));
                }
            }
            "parachute" | "streamer" => {
                let at = place(e, up, length);
                let w = if e.name == "parachute" { num(e, "diameter").unwrap_or(0.) } else { 0. };
                let (sl, sw) = (num(e, "striplength").unwrap_or(0.), num(e, "stripwidth").unwrap_or(0.));
                let cloth = if w > 0. { PI * w * w / 4. } else { sl * sw };
                let lines = num(e, "linecount").unwrap_or(0.) * num(e, "linelength").unwrap_or(0.) * density(e, "linematerial");
                let cd = num(e, "cd").filter(|_| say(e, "cd").is_some_and(|c| !c.starts_with("auto"))).unwrap_or(if w > 0. { 0.8 } else { 0.034 * ((density(e, "material") + 0.025) / 0.105) * (sl + 1.) / sl.max(0.01) });
                let when = match say(e, "deployevent").as_deref() {
                    Some("apogee") => Deploy::Apogee,
                    Some("altitude") => Deploy::Height(num(e, "deployaltitude").unwrap_or(200.)),
                    Some("never") => Deploy::Never,
                    _ => Deploy::Ejection,
                };
                let odd = |x: &Element| num(x, "deploydelay").is_some_and(|d| d > 0.) || say(x, "deployevent").is_some_and(|d| !["ejection", "apogee", "altitude", "never"].contains(&d.as_str()));
                // One flight configuration can have a deployment of its own.
                let own = |c: &Element| odd(c) || say(c, "deployevent") != say(e, "deployevent") || matches!(when, Deploy::Height(_)) && num(c, "deployaltitude") != num(e, "deployaltitude");
                if odd(e) || e.children.iter().filter_map(XMLNode::as_element).any(|c| c.name == "deploymentconfiguration" && own(c)) {
                    self.left(super::shape::LATE_CHUTE);
                }
                // A streamer's hold on the air, as a circle that has the same.
                let wide = if w > 0. { w } else { (4. * cloth / PI).sqrt() };
                put(self, if w > 0. { "parachute" } else { "streamer" }, at, length, cloth * d + lines, at + length / 2., Form::Chute { diameter: wide, cd, at: when });
            }
            "shockcord" => {
                let at = place(e, up, length);
                put(self, "shock cord", at, length, num(e, "cordlength").unwrap_or(0.) * d, at + length / 2., Form::Inside);
            }
            "masscomponent" => {
                let at = place(e, up, length);
                put(self, "weight", at, length, num(e, "mass").unwrap_or(0.), at + length / 2., Form::Inside);
            }
            "tubefinset" => self.left(super::shape::TUBES),
            "parallelstage" | "boosterset" | "podset" => {
                self.left(super::shape::BESIDE);
                return next;
            }
            _ => self.left(&format!("Parts of type {} are not supported.", e.name)),
        }
        // What somebody weighed counts more than what the shape says.
        let set = num(e, "overridemass");
        let all = ["overridesubcomponents", "overridesubcomponentsmass"].iter().any(|n| say(e, n).as_deref() == Some("true"));
        let cg = num(e, "overridecg");
        if e.name == "stage" {
            let mut at = next;
            if let Some((si, subs)) = e.children.iter().enumerate().find_map(|(i, c)| c.as_element().filter(|c| c.name == "subcomponents").map(|c| (i, c))) {
                for (i, c) in subs.children.iter().enumerate().filter_map(|(i, c)| c.as_element().map(|c| (i, c))) {
                    let mut n = node.to_vec();
                    n.extend([si, i]);
                    at = self.one(c, (at, 0.), 0., 0., 0., at, &n);
                }
            }
            end = at;
        } else {
            self.inside(e, (own.0, own.1), own.2, own.3, node);
        }
        // Every tube of a cluster is there, with all that is in it (MassCalculation.java of OpenRocket, opened 2026-12-24).
        if let Some(n) = say(e, "clusterconfiguration").filter(|_| e.name == "innertube").and_then(|c| cluster(&c)) {
            self.parts[from..].iter_mut().for_each(|p| p.mass *= f64::from(n));
        }
        if set.is_some() || cg.is_some() {
            let first = self.parts[from..].first().map(|p| p.at).unwrap_or(next);
            if e.name == "stage" || all {
                let parts = &mut self.parts[from..];
                let (m, c) = parts.iter().fold((0., 0.), |(m, c), p| (m + p.mass, c + p.mass * p.cg));
                let (m, c) = (set.unwrap_or(m), cg.map(|g| first + g).unwrap_or(if m > 0. { c / m } else { first }));
                for p in parts.iter_mut() {
                    p.mass = 0.;
                }
                if let Some(p) = parts.first_mut() {
                    (p.mass, p.cg) = (m, c);
                }
            } else if let Some(p) = self.parts.get_mut(from) {
                p.mass = set.unwrap_or(p.mass);
                p.cg = cg.map_or(p.cg, |g| p.at + g);
            }
        }
        end
    }
}

/// How many tubes a cluster has. The names are those of ClusterConfiguration.java of OpenRocket (opened 2026-12-24).
fn cluster(name: &str) -> Option<u32> {
    Some(match name {
        "single" => 1,
        "double" => 2,
        "3-row" | "3-ring" => 3,
        "4-row" | "4-ring" | "3-star" => 4,
        "5-ring" | "4-star" => 5,
        "6-ring" | "5-star" => 6,
        "6-star" => 7,
        "9-grid" | "9-star" => 9,
        _ => return None,
    })
}

/// One stage of a rocket, the top one first: its motors, and when they ignite and when it is let go.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub name: String,
    /// The place of the stage in the file: the second number of the node of each of its parts.
    pub child: usize,
    /// The motor, how many of it, and where their back is from the tip.
    pub motor: Option<(Choice, u32, f64)>,
    /// The event and the delay after it, as OpenRocket names them ("automatic", "burnout").
    pub ignition: (String, f64),
    /// None for the top stage.
    pub separation: Option<(String, f64)>,
}

/// Every place below `e` that can hold a motor: where it is, and its element.
fn mounts<'a>(e: &'a Element, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, &'a Element)>) {
    for (i, c) in e.children.iter().enumerate() {
        let Some(c) = c.as_element() else { continue };
        if c.name == "motormount" {
            out.push((path.clone(), e));
        }
        path.push(i);
        mounts(c, path, out);
        path.pop();
    }
}

fn config_id(e: &Element) -> String {
    e.attributes.get("configid").cloned().unwrap_or_default()
}

/// The configurations that have a motor in this tube.
fn configs_in(e: &Element) -> Vec<String> {
    e.get_child("motormount").map(|m| m.children.iter().filter_map(XMLNode::as_element).filter(|m| m.name == "motor").map(config_id).collect()).unwrap_or_default()
}

fn num_in(e: &Element, a: &str, b: &str) -> f64 {
    e.get_child(a).and_then(|m| num(m, b)).unwrap_or(0.)
}

/// The trapezoid with the root, the span and the area of fins drawn by points.
fn free(e: &Element) -> (f64, f64, f64, f64) {
    let p: Vec<(f64, f64)> = e.get_child("finpoints").map(|f| f.children.iter().filter_map(XMLNode::as_element).filter_map(|p| Some((p.attributes.get("x")?.parse().ok()?, p.attributes.get("y")?.parse().ok()?))).collect()).unwrap_or_default();
    let root = p.last().map_or(0., |p| p.0);
    let span = p.iter().map(|p| p.1).fold(0., f64::max);
    if p.len() < 3 || span <= 0. {
        return (root, 0., 0., 0.);
    }
    let (mut a, mut cx) = (0., 0.);
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        let c = u.0 * v.1 - v.0 * u.1;
        a += c / 2.;
        cx += (u.0 + v.0) * c / 6.;
    }
    let (area, cx) = (a.abs(), if a != 0. { cx / a } else { root / 2. });
    let tip = (2. * area / span - root).max(0.);
    let sweep = ((cx * 3. * (root + tip) - root * root - root * tip - tip * tip) / (root + 2. * tip).max(1e-9)).max(0.);
    (root, tip, span, sweep)
}

impl File {
    /// The rocket, with the place of the motor that is flown.
    pub fn rocket(&self) -> Rocket {
        let r = self.root.get_child("rocket").expect("looked at when it was opened");
        let mut w = Walk { parts: vec![], mounts: vec![], left_out: vec![] };
        w.inside(r, (0., 0.), 0., 0., &[]);
        if r.get_child("subcomponents").map_or(0, |s| s.children.iter().filter_map(XMLNode::as_element).filter(|c| c.name == "stage").count()) > 1 {
            w.left(super::shape::STAGES);
        }
        // Motors in two tubes are as many as in one cluster. With more than one stage the line above says it.
        let own = self.flown();
        if own.motors.len() > 1 && !w.left_out.iter().any(|l| l == super::shape::STAGES) {
            w.left(super::shape::MOTORS);
        }
        let mount = w.mounts.iter().find(|m| own.motor.is_some() && m.0.contains(&own.id)).or(w.mounts.last()).map(|m| m.1);
        // Two sets of two are four fins. One or two fins in all leave a direction in which nothing holds it.
        let fins: u32 = w.parts.iter().map(|p| if let Form::Fins { count, .. } = p.form { count } else { 0 }).sum();
        if (1..3).contains(&fins) {
            w.left(super::shape::FEW_FINS);
        }
        Rocket { name: say(r, "name").unwrap_or_else(|| "Rocket".into()), parts: w.parts, mount, left_out: w.left_out, shoulders: self.shoulders() }
    }

    /// The noses, tubes and transitions of the stages, from the front to the back.
    fn row(&self) -> Vec<(Vec<usize>, &Element)> {
        let mut out = vec![];
        let Some(r) = self.root.get_child("rocket") else { return out };
        for (a, list) in named(r, &["subcomponents"]).take(1) {
            for (b, stage) in named(list, &["stage"]) {
                for (c, subs) in named(stage, &["subcomponents"]).take(1) {
                    out.extend(named(subs, &["nosecone", "transition", "bodytube"]).map(|(d, e)| (vec![a, b, c, d], e)));
                }
            }
        }
        out
    }

    /// The shoulders that go into a tube beside them, each with that tube.
    fn shoulders(&self) -> Vec<Shoulder> {
        let row = self.row();
        let name = |e: &Element| say(e, "name").unwrap_or_else(|| e.name.clone());
        let mut out = vec![];
        for (i, (_, e)) in row.iter().enumerate() {
            let (front, back) = edges(e);
            for (edge, beside) in [(front, i.checked_sub(1)), (back, Some(i + 1))] {
                let Some((side, long)) = edge.and_then(shoulder_at) else { continue };
                let Some((_, tube)) = beside.and_then(|i| row.get(i)).filter(|t| t.1.name == "bodytube") else { continue };
                let (Some(radius), Some(outer)) = (num(e, side), num(tube, "radius")) else { continue };
                if num(e, long).is_some_and(|l| l > 0.) {
                    out.push(Shoulder { of: name(e), radius, tube: name(tube), bore: (outer - wall(tube)).max(0.) });
                }
            }
        }
        out
    }

    fn motors(e: &Element, out: &mut Vec<Choice>) {
        for c in e.children.iter().filter_map(XMLNode::as_element) {
            if c.name == "motormount" {
                out.extend(c.children.iter().filter_map(XMLNode::as_element).filter(|m| m.name == "motor").map(|m| Choice { id: m.attributes.get("configid").cloned().unwrap_or_default(), motor: say(m, "designation").unwrap_or_default(), maker: say(m, "manufacturer").unwrap_or_default(), delay: num(m, "delay"), plugged: say(m, "delay").is_some_and(|d| d.eq_ignore_ascii_case("none")) }));
            }
            Self::motors(c, out);
        }
    }

    /// Every configuration of the design, in the order of the file: those it names, and those that only a motor names.
    pub fn configs(&self) -> Vec<Config> {
        let r = self.root.get_child("rocket").expect("looked at when it was opened");
        let mut all: Vec<Config> = vec![];
        let mut at = std::collections::HashMap::<String, usize>::new();
        for c in r.children.iter().filter_map(XMLNode::as_element).filter(|c| c.name == "motorconfiguration") {
            let (id, next) = (config_id(c), all.len());
            if *at.entry(id.clone()).or_insert(next) == next {
                all.push(Config { id, name: say(c, "name").unwrap_or_default(), default: c.attributes.get("default").is_some_and(|d| d == "true"), ..Config::default() });
            }
        }
        for m in self.choices() {
            let i = *at.entry(m.id.clone()).or_insert_with(|| {
                all.push(Config { id: m.id.clone(), ..Config::default() });
                all.len() - 1
            });
            let delay = match m.delay {
                Some(d) => format!("-{d}"),
                None if m.plugged => "-P".into(),
                None => String::new(),
            };
            all[i].motors.push(format!("{} {}{delay}", m.maker, m.motor).trim().to_string());
            if all[i].motor.is_none() {
                all[i].motor = Some(m);
            }
        }
        all
    }

    /// The configuration that is flown: the one that was asked for, else the default of the file, as OpenRocket opens it. When that
    /// one has no motor, or the file marks none, it is the first with a motor, and [`Self::told`] says so.
    pub fn flown(&self) -> Config {
        let all = self.configs();
        let own = match &self.picked {
            Some(id) => all.iter().find(|c| c.id == *id),
            None => {
                let default = all.iter().find(|c| c.default);
                default.filter(|c| c.motor.is_some()).or_else(|| all.iter().find(|c| c.motor.is_some())).or(default).or(all.first())
            }
        };
        own.cloned().unwrap_or_default()
    }

    /// Flies another configuration from here on, by its id or its name. The file itself stays as it is.
    pub fn pick(&mut self, named: &str) -> Result<(), String> {
        let (named, all) = (named.trim(), self.configs());
        let mut found: Vec<&Config> = all.iter().filter(|c| c.id == named).collect();
        if found.is_empty() {
            found = all.iter().filter(|c| c.title() == named).collect();
        }
        let list = |v: &[&Config]| v.iter().map(|c| c.label()).collect::<Vec<_>>().join(", ");
        match found.as_slice() {
            [one] => self.picked = Some(one.id.clone()),
            [] => return Err(format!("the design has no configuration \"{named}\". It has: {}", list(&all.iter().collect::<Vec<_>>()))),
            many => return Err(format!("{} configurations are named \"{named}\". Give the id of one: {}", many.len(), list(many))),
        }
        Ok(())
    }

    /// The other configurations of the design.
    pub fn others(&self) -> Vec<Config> {
        let own = self.flown().id;
        self.configs().into_iter().filter(|c| c.id != own).collect()
    }

    /// Which configuration is flown, why that one, and which others there are. None for a design that has only one.
    pub fn told(&self) -> Option<String> {
        let (own, others) = (self.flown(), self.others());
        if others.is_empty() {
            return None;
        }
        let why = if self.picked.is_some() {
            "as asked for"
        } else if own.default {
            "the default of the file"
        } else if others.iter().any(|c| c.default) {
            "the first with a motor, because the default of the file has none"
        } else {
            "the first with a motor, because the file marks no default"
        };
        let list = others.iter().map(Config::label).collect::<Vec<_>>().join(", ");
        Some(format!("Configuration {}, {why}. The design has {} other{}: {list}.", own.label(), others.len(), if others.len() == 1 { "" } else { "s" }))
    }

    /// The stages of the rocket in one of its configurations: the one named, else the default of the file, else its only one.
    pub fn stages(&self, config: Option<&str>) -> Result<Vec<Stage>, String> {
        let r = self.root.get_child("rocket").expect("looked at when it was opened");
        let configs: Vec<&Element> = r.children.iter().filter_map(XMLNode::as_element).filter(|c| c.name == "motorconfiguration").collect();
        let id_of = |c: &Element| c.attributes.get("configid").cloned().unwrap_or_default();
        let chosen = match config {
            Some(w) => configs.iter().copied().find(|c| id_of(c) == w || say(c, "name").as_deref() == Some(w)).ok_or_else(|| format!("the design has no configuration \"{w}\". It has: {}", configs.iter().map(|c| id_of(c)).collect::<Vec<_>>().join(", ")))?,
            None => configs.iter().copied().find(|c| c.attributes.get("default").is_some_and(|d| d == "true")).or(match configs.as_slice() { [c] => Some(*c), _ => None }).ok_or("the design has no default configuration. Name one with --config")?,
        };
        if chosen.children.iter().filter_map(XMLNode::as_element).any(|s| s.name == "stage" && s.attributes.get("active").is_some_and(|a| a == "false")) {
            return Err("a stage is switched off in this configuration: that is not supported".into());
        }
        let id = id_of(chosen);
        let parts = self.rocket().parts;
        // The numbers of this configuration stand in an element of their own, and else those of all of them count.
        let own = |e: &Element, name: &str, field: &str| -> Option<String> { e.children.iter().filter_map(XMLNode::as_element).find(|c| c.name == name && id_of(c) == id).and_then(|c| say(c, field)).or_else(|| say(e, field)) };
        let delay = |t: Option<String>| t.and_then(|t| t.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.).unwrap_or(0.);
        let Some((si, subs)) = r.children.iter().enumerate().find_map(|(i, c)| c.as_element().filter(|c| c.name == "subcomponents").map(|c| (i, c))) else { return Err("the design has no stage".into()) };
        let mut out: Vec<Stage> = vec![];
        for (i, s) in subs.children.iter().enumerate().filter_map(|(i, c)| c.as_element().filter(|c| c.name == "stage").map(|c| (i, c))) {
            let name = say(s, "name").unwrap_or_else(|| format!("Stage {}", out.len() + 1));
            let mut found = vec![];
            mounts(s, &mut vec![si, i], &mut found);
            let mut stage = Stage { name: name.clone(), child: i, motor: None, ignition: ("automatic".into(), 0.), separation: None };
            for (node, holder) in found {
                let Some(mount) = holder.get_child("motormount") else { continue };
                let Some(m) = mount.children.iter().filter_map(XMLNode::as_element).find(|m| m.name == "motor" && id_of(m) == id) else { continue };
                if stage.motor.is_some() {
                    return Err(format!("{name} has motors in two places: that is not supported"));
                }
                let set = say(holder, "clusterconfiguration").unwrap_or_else(|| "single".into());
                let n = cluster(&set).ok_or_else(|| format!("{name}: the cluster \"{set}\" is not known"))?;
                let part = parts.iter().find(|p| p.node == node).ok_or_else(|| format!("{name}: the tube of its motor was not found"))?;
                let choice = Choice { id: id.clone(), motor: say(m, "designation").unwrap_or_default(), maker: say(m, "manufacturer").unwrap_or_default(), delay: num(m, "delay"), plugged: say(m, "delay").is_some_and(|d| d.eq_ignore_ascii_case("none")) };
                stage.motor = Some((choice, n, part.at + part.length + num(mount, "overhang").unwrap_or(0.)));
                stage.ignition = (own(mount, "ignitionconfiguration", "ignitionevent").unwrap_or_else(|| "automatic".into()), delay(own(mount, "ignitionconfiguration", "ignitiondelay")));
            }
            if !out.is_empty() {
                let event = own(s, "separationconfiguration", "separationevent").ok_or_else(|| format!("{name}: the file does not say when it separates"))?;
                stage.separation = Some((event, delay(own(s, "separationconfiguration", "separationdelay"))));
            }
            out.push(stage);
        }
        if out.is_empty() { Err("the design has no stage".into()) } else { Ok(out) }
    }

    /// Puts another motor or delay in the way the file is flown here: the motor of the configuration that
    /// [`Self::flown`] gives. The other configurations and stages stay as the designer made them. Picking what
    /// is there already changes nothing. A motor of the same name keeps its size and fingerprint: only the delay is
    /// written, so a stand-in for a motor that Pilot does not know is never written into the file.
    pub fn choose(&mut self, m: &Motor, delay: Option<f64>) {
        /// Where the first motor of a configuration is: the index of each child on the way down.
        fn first(e: &Element, id: &str) -> Option<Vec<usize>> {
            for (i, c) in e.children.iter().enumerate() {
                let Some(c) = c.as_element() else { continue };
                if c.name == "motormount" {
                    if let Some(j) = c.children.iter().position(|m| m.as_element().is_some_and(|m| m.name == "motor" && config_id(m) == id)) {
                        return Some(vec![i, j]);
                    }
                }
                if let Some(mut rest) = first(c, id) {
                    rest.insert(0, i);
                    return Some(rest);
                }
            }
            None
        }
        fn put(c: &mut Element, n: &str, v: String) {
            let text = vec![XMLNode::Text(v)];
            match c.get_mut_child(n) {
                Some(x) => x.children = text,
                None => {
                    let mut x = Element::new(n);
                    x.children = text;
                    c.children.push(XMLNode::Element(x));
                }
            }
        }
        let own = self.flown().id;
        // A tube for a motor that has none in it yet gets one.
        if self.root.get_child("rocket").and_then(|r| first(r, &own)).is_none() && !self.make_motor(&own) {
            return;
        }
        let own = self.flown().id;
        let Some(way) = self.root.get_child("rocket").and_then(|r| first(r, &own)) else { return };
        let Some(mut c) = self.root.get_mut_child("rocket") else { return };
        for i in way {
            let Some(next) = c.children.get_mut(i).and_then(XMLNode::as_mut_element) else { return };
            c = next;
        }
        let same_motor = say(c, "designation").as_deref() == Some(m.name.as_str()) && say(c, "manufacturer").unwrap_or_default() == m.maker;
        let same_delay = num(c, "delay") == delay || (delay.is_none() && say(c, "delay").is_none_or(|d| d == "none"));
        if same_motor && same_delay {
            return;
        }
        let id = c.attributes.get("configid").cloned().unwrap_or_default();
        if !same_motor {
            // OpenRocket finds its own curve by these. The old one's fingerprint would point to another.
            c.children.retain(|x| x.as_element().is_none_or(|x| x.name != "digest"));
            for (n, v) in [("manufacturer", m.maker.clone()), ("designation", m.name.clone()), ("diameter", m.diameter.to_string()), ("length", m.length.to_string())] {
                put(c, n, v);
            }
        }
        put(c, "delay", delay.map_or("none".into(), |d| d.to_string()));
        // What OpenRocket worked out for this configuration was for the motor before. The others still hold.
        if let Some(sims) = self.root.get_mut_child("simulations") {
            let n = sims.children.len();
            sims.children.retain(|x| x.as_element().is_none_or(|x| x.get_child("conditions").and_then(|c| say(c, "configid")).is_some_and(|c| c != id)));
            self.dropped |= sims.children.len() != n;
            if !sims.children.iter().any(|x| x.as_element().is_some()) {
                self.root.children.retain(|c| c.as_element().is_none_or(|c| c.name != "simulations"));
            }
        }
    }

    /// What OpenRocket worked out before was for the rocket as it was.
    fn drop_results(&mut self) {
        let n = self.root.children.len();
        self.root.children.retain(|c| c.as_element().is_none_or(|c| c.name != "simulations"));
        self.dropped |= self.root.children.len() != n;
    }

    /// Whether OpenRocket's stored results were taken out since this was last asked.
    pub fn take_dropped(&mut self) -> bool {
        std::mem::take(&mut self.dropped)
    }

    pub fn choices(&self) -> Vec<Choice> {
        let mut v = vec![];
        Self::motors(self.root.get_child("rocket").expect("looked at when it was opened"), &mut v);
        v
    }

    fn at(&mut self, node: &[usize]) -> Option<&mut Element> {
        let mut e = self.root.get_mut_child("rocket")?;
        for i in node {
            e = e.children.get_mut(*i)?.as_mut_element()?;
        }
        Some(e)
    }

    /// The automatic radii in the row whose number is not the one of the part beside them: where, the name, and the radius. A tube
    /// takes it from the part before it, or else from the one behind it (BodyTube.java of OpenRocket, opened 2027-01-01). The rings
    /// inside a tube have an "auto" alone, and are read as wide as it is inside.
    fn stale(&self) -> Vec<(Vec<usize>, &'static str, f64)> {
        let row = self.row();
        let mut out = vec![];
        for (i, (node, e)) in row.iter().enumerate() {
            let (front, back) = edges(e);
            let tube = e.name == "bodytube";
            for (field, last) in [(front, false), (back, true)] {
                // A tube has one radius for both ends.
                let Some(field) = field.filter(|f| automatic(e, f) && !(tube && last)) else { continue };
                let ahead = if last { None } else { i.checked_sub(1).and_then(|i| gives(&row, i, true)) };
                let now = if tube || last { ahead.or_else(|| gives(&row, i + 1, false)) } else { ahead };
                if let Some(now) = now.filter(|now| num(e, field).is_some_and(|v| (v - now).abs() > 1e-9)) {
                    out.push((node.clone(), field, now));
                }
            }
        }
        out
    }

    /// Writes the radius of the part beside it behind each "auto". To be called when a radius or the row has changed.
    fn refresh(&mut self) {
        for (node, field, now) in self.stale() {
            self.follow(&node, field, now);
            if let Some(r) = self.at(&node).and_then(|e| e.get_mut_child(field)) {
                r.children = vec![XMLNode::Text(format!("auto {now}"))];
            }
        }
    }

    /// A shoulder that fitted into the tube beside it keeps fitting when the part gets wider or narrower there. To be called
    /// before the new radius is written.
    fn follow(&mut self, node: &[usize], field: &str, now: f64) {
        let Some((side, _)) = shoulder_at(field) else { return };
        let Some((was, shoulder)) = self.at(node).and_then(|e| Some((num(e, field)?, num(e, side)?))) else { return };
        let before = self.fits.iter().position(|f| f.node == node && f.side == side).map(|i| self.fits.swap_remove(i));
        let gap = match before {
            Some(f) if f.radius == was && f.shoulder == shoulder => f.gap,
            _ => Some(was - shoulder).filter(|g| shoulder > 0. && (0. ..=0.002).contains(g)),
        };
        let fitted = gap.map_or(shoulder, |g| tidy((now - g).max(0.)));
        if gap.is_some() {
            if let Some(s) = self.at(node).and_then(|e| e.get_mut_child(side)) {
                s.children = vec![XMLNode::Text(format!("{fitted}"))];
            }
        }
        self.fits.push(Fit { node: node.to_vec(), side, radius: now, shoulder: fitted, gap });
    }

    /// Changes one value of a part, such as "length" or "overridemass". All else stays as it is, but for the shoulder beside a
    /// radius and the parts that the file gives an automatic radius.
    pub fn set(&mut self, node: &[usize], field: &str, value: &str) -> bool {
        if let Some(now) = value.parse::<f64>().ok().filter(|v| v.is_finite()) {
            self.follow(node, field, now);
        }
        let Some(e) = self.at(node) else { return false };
        let text = vec![XMLNode::Text(value.into())];
        match e.get_mut_child(field) {
            Some(c) => c.children = text,
            None => {
                let mut c = Element::new(field);
                c.children = text;
                // Before the parts inside, where OpenRocket looks for it.
                let i = e.children.iter().position(|c| c.as_element().is_some_and(|c| c.name == "subcomponents")).unwrap_or(e.children.len());
                e.children.insert(i, XMLNode::Element(c));
            }
        }
        if matches!(field, "radius" | "foreradius" | "aftradius") {
            self.refresh();
        }
        // The rocket is another one now: OpenRocket's results would be held against it.
        self.drop_results();
        true
    }

    /// Takes one value of a part out of the file, such as "overridemass", so that the part has what its shape says again.
    pub fn unset(&mut self, node: &[usize], field: &str) -> bool {
        let Some(e) = self.at(node) else { return false };
        let n = e.children.len();
        e.children.retain(|c| c.as_element().is_none_or(|c| c.name != field));
        let gone = e.children.len() != n;
        if gone {
            self.drop_results();
        }
        gone
    }

    pub fn get(&self, node: &[usize], field: &str) -> Option<String> {
        let mut e = self.root.get_child("rocket")?;
        for i in node {
            e = e.children.get(*i)?.as_element()?;
        }
        say(e, field)
    }

    pub fn write(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![];
        let c = xmltree::EmitterConfig::new().perform_indent(true);
        self.root.write_with_config(&mut out, c).map_err(|e| e.to_string())?;
        out.push(b'\n');
        if self.kept.is_empty() {
            return Ok(out);
        }
        // A zip it came in, a zip it goes out in, with all that was in it. Always the same bytes for the same file.
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
        z.start_file("rocket.ork", o).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut z, &out).map_err(|e| e.to_string())?;
        for (name, b) in &self.kept {
            if name.ends_with('/') {
                z.add_directory(name.as_str(), o).map_err(|e| e.to_string())?;
            } else {
                z.start_file(name.as_str(), o).map_err(|e| e.to_string())?;
                std::io::Write::write_all(&mut z, b).map_err(|e| e.to_string())?;
            }
        }
        Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
    }

    /// Whether the thrust curve that the file keeps for this motor (in the results of a simulation) stops above zero thrust. A
    /// curve of a whole burn ends at zero. One that does not was cut, and flying it as it stands has less impulse than the motor.
    pub fn curve_is_cut(&self, motor: &str) -> bool {
        let Some(sims) = self.root.get_child("simulations") else { return false };
        let choices = self.choices();
        sims.children.iter().filter_map(XMLNode::as_element).any(|s| {
            let (Some(c), Some(b)) = (s.get_child("conditions"), s.get_child("flightdata").and_then(|f| f.get_child("databranch"))) else { return false };
            let id = say(c, "configid");
            if !choices.iter().any(|x| Some(&x.id) == id.as_ref() && x.motor == motor) {
                return false;
            }
            let Some(col) = b.attributes.get("types").and_then(|t| t.split(',').position(|t| t == "thrust_force")) else { return false };
            let last = b.children.iter().filter_map(XMLNode::as_element).filter(|e| e.name == "datapoint").filter_map(|e| e.get_text()).last();
            // A last number that is not zero, or that cannot be read, is not an end at zero.
            last.is_some_and(|row| row.split(',').nth(col).and_then(|v| v.trim().parse::<f64>().ok()) != Some(0.))
        })
    }

    /// What OpenRocket itself worked out and kept in the file: for holding this simulation against its.
    pub fn theirs(&self) -> Vec<Theirs> {
        let Some(s) = self.root.get_child("simulations") else { return vec![] };
        let choices = self.choices();
        s.children
            .iter()
            .filter_map(XMLNode::as_element)
            .filter_map(|s| {
                let (c, f) = (s.get_child("conditions")?, s.get_child("flightdata")?);
                let a = |n: &str| f.attributes.get(n).and_then(|v| v.parse::<f64>().ok());
                let b = f.get_child("databranch")?;
                let types: Vec<&str> = b.attributes.get("types")?.split(',').collect();
                let col = |names: &[&str]| types.iter().position(|t| names.contains(t));
                let rows: Vec<Vec<f64>> = b.children.iter().filter_map(XMLNode::as_element).filter(|e| e.name == "datapoint").filter_map(|e| Some(e.get_text()?.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect())).collect();
                let (t, push, mm) = (col(&["time"])?, col(&["thrust_force"])?, col(&["motor_mass"])?);
                let choice = choices.iter().find(|x| Some(&x.id) == say(c, "configid").as_ref())?.clone();
                let mut curve: Vec<(f64, f64)> = rows.iter().map(|r| (r[t], r[push])).filter(|p| p.0 > 0.).collect();
                let last = curve.iter().rposition(|p| p.1 > 0.)?;
                curve.truncate(last + 1);
                curve.push((curve.last()?.0 + 0.001, 0.));
                curve.dedup_by(|a, b| a.0 <= b.0);
                let (full, empty) = (rows.first()?[mm], rows.last()?[mm]);
                let motor = Motor { name: choice.motor.clone(), maker: choice.maker.clone(), diameter: 0., length: 0., delays: choice.delay.into_iter().collect(), propellant: full - empty, total: full, curve };
                let mid = rows.iter().find(|r| col(&["cp_location"]).is_some_and(|i| r[i].is_finite()) && col(&["velocity_total"]).is_some_and(|i| r[i] > 20.))?;
                let pick = |n: &str| col(&[n]).map(|i| mid[i]).unwrap_or(f64::NAN);
                Some(Theirs {
                    name: say(s, "name").unwrap_or_default(),
                    launch: Launch { rod: num(c, "launchrodlength").unwrap_or(1.), lean: num(c, "launchrodangle").unwrap_or(0.), wind: num(c, "windaverage").unwrap_or(0.), ground: num(c, "launchaltitude").unwrap_or(0.), warm: 15., delay: choice.delay },
                    motor,
                    top: a("maxaltitude")?,
                    fastest: a("maxvelocity")?,
                    rod_speed: a("launchrodvelocity")?,
                    landing: a("groundhitvelocity")?,
                    mass: rows.first()?[col(&["mass"])?],
                    cg: rows.first()?[col(&["cg_location"])?],
                    cp: pick("cp_location"),
                    cd: pick("drag_coeff"),
                    speed: pick("velocity_total"),
                })
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theirs {
    pub name: String,
    pub launch: Launch,
    pub motor: Motor,
    pub top: f64,
    pub fastest: f64,
    pub rod_speed: f64,
    pub landing: f64,
    pub mass: f64,
    pub cg: f64,
    pub cp: f64,
    pub cd: f64,
    /// The speed that `cp` and `cd` are for.
    pub speed: f64,
}

/// This simulation beside OpenRocket's, as parts of one: 0.02 is two percent more here. Its landing speed has the wind
/// in it.
pub fn beside(t: &Theirs, f: &Trip) -> [f64; 4] {
    [f.top / t.top - 1., f.fastest / t.fastest - 1., f.rod_speed / t.rod_speed - 1., f.landing.hypot(t.launch.wind) / t.landing - 1.]
}

/// The rocket that a person begins with.
pub const FIRST: &str = include_str!("../../samples/first-rocket.ork");

#[cfg(test)]
mod tests {
    use super::super::fly::{Grade, check, fly};
    use super::super::motor::known;
    use super::*;



    /// The first rocket with a stored simulation of OpenRocket in it.
    fn with_results() -> String {
        FIRST.replacen("</openrocket>", "<simulations><simulation status=\"uptodate\"><name>Old</name></simulation></simulations>\n</openrocket>", 1)
    }

    /// Two fins counted as one on average and could be "Stable". A radius that is only "auto" was read as 0. A chute that opens
    /// three seconds late was opened at once.
    #[test]
    fn a_design_that_is_flown_as_another_one_says_so() {
        use super::super::shape::{AUTO_SIZE, FEW_FINS, LATE_CHUTE};
        let says = |text: String| {
            assert_ne!(text, FIRST);
            open(text.as_bytes()).unwrap().rocket().not_this().into_iter().map(str::to_string).collect::<Vec<_>>()
        };
        assert!(open(FIRST.as_bytes()).unwrap().rocket().not_this().is_empty());
        assert_eq!(says(FIRST.replace("<fincount>3<", "<fincount>2<")), [FEW_FINS]);
        assert!(says(FIRST.replace("<fincount>3<", "<fincount>4<")).is_empty());
        assert_eq!(says(FIRST.replace("<deploydelay>0.0<", "<deploydelay>3.0<")), [LATE_CHUTE]);
        assert_eq!(says(FIRST.replace("<deployevent>ejection<", "<deployevent>launch<")), [LATE_CHUTE]);
        let own = |event: &str| FIRST.replace("<deploydelay>0.0</deploydelay>", &format!("<deploydelay>0.0</deploydelay><deploymentconfiguration configid=\"x\"><deployevent>{event}</deployevent></deploymentconfiguration>"));
        assert_eq!(says(own("never")), [LATE_CHUTE]);
        assert!(says(own("ejection")).is_empty());
        let body = FIRST.find("<bodytube>").unwrap();
        let at = body + FIRST[body..].find("<radius>").unwrap() + "<radius>".len();
        let end = at + FIRST[at..].find('<').unwrap();
        assert_eq!(says(format!("{}auto{}", &FIRST[..at], &FIRST[end..])), [AUTO_SIZE]);
    }

    #[test]
    fn a_changed_part_takes_the_old_results_out() {
        let mut f = open(with_results().as_bytes()).unwrap();
        assert!(String::from_utf8(f.write().unwrap()).unwrap().contains("<simulations"));
        let fins = f.rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap();
        assert!(f.set(&fins.node, "height", "0.06"));
        let out = String::from_utf8(f.write().unwrap()).unwrap();
        assert!(!out.contains("<simulations"), "results for the rocket before the change are still in the file");
        assert!(f.take_dropped() && !f.take_dropped(), "said once");
        // Without results there is nothing to say.
        let mut g = open(FIRST.as_bytes()).unwrap();
        g.set(&fins.node, "height", "0.07");
        assert!(!g.take_dropped());
    }

    #[test]
    fn a_zipped_rocket_keeps_its_pictures() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("rocket.ork", o).unwrap();
        z.write_all(FIRST.as_bytes()).unwrap();
        z.start_file("decals/logo.png", o).unwrap();
        z.write_all(b"\x89PNG picture").unwrap();
        let bytes = z.finish().unwrap().into_inner();
        let mut f = open(&bytes).unwrap();
        let fins = f.rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap();
        f.set(&fins.node, "height", "0.06");
        let out = f.write().unwrap();
        assert_eq!(out, f.write().unwrap(), "the same file is the same bytes");
        let mut back = zip::ZipArchive::new(Cursor::new(out.clone())).expect("written as a zip again");
        let mut pic = vec![];
        back.by_name("decals/logo.png").expect("the picture is kept").read_to_end(&mut pic).unwrap();
        assert_eq!(pic, b"\x89PNG picture");
        let again = open(&out).unwrap();
        assert!(matches!(again.rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap().form, Form::Fins { span, .. } if span == 0.06));
    }


    /// Security review L2: comparing two files makes a table of parts times parts, so a small file could ask for all memory.
    #[test]
    fn a_file_with_more_parts_than_any_rocket_is_refused() {
        let many = |n: usize| FIRST.replacen("<subcomponents>", &format!("<subcomponents>{}", "<masscomponent><name>w</name></masscomponent>".repeat(n)), 1);
        let room = MOST_PARTS - open(FIRST.as_bytes()).unwrap().rocket().parts.len();
        assert!(open(many(room).as_bytes()).is_ok(), "at the limit");
        let why = open(many(room + 1).as_bytes()).unwrap_err();
        assert!(why.contains("at most 5000"), "{why}");
    }

    #[test]
    fn xml_nested_very_deep_is_refused_before_it_is_built() {
        let deep = format!("<openrocket><rocket>{}{}</rocket></openrocket>", "<a>".repeat(5000), "</a>".repeat(5000));
        assert!(open(deep.as_bytes()).unwrap_err().contains("nested"));
        // Comments, text and attributes with tags in them are no levels, and a real file is far from the limit.
        let calm = FIRST.replacen("<rocket>", &format!("<rocket><!-- {} --><x a=\"{}\"/>", "<b>".repeat(5000), "<c>".repeat(5000)), 1);
        assert!(!too_deep(calm.as_bytes()) && too_deep(deep.as_bytes()));
        assert!(open(FIRST.as_bytes()).is_ok());
    }

    #[test]
    fn what_is_no_rocket_is_refused() {
        for b in [&b"<a/>"[..], b"", b"PK\x03\x04junk", b"\x1f\x8bjunk", b"<openrocket></openrocket>"] {
            assert!(open(b).is_err());
        }
    }
}
