//! `pilot cpcg FILE.ork` (row 81): where the centre of gravity and the centre of pressure of a rocket are, what each part does
//! to them, and how both move when a part is changed. Barrowman's method, as `pilot rocket` uses it.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::parachute;
use crate::rocket::motor::Motor;
use crate::rocket::ork::File;
use crate::rocket::shape::Rocket;
use crate::rocket::{fly, ork, ready};
use serde_json::{json, Value};

pub const HELP: &str = "pilot cpcg FILE.ork [--config ID] [--set \"PART | FIELD | VALUE\" ...] [--min-stability 1] [--max-stability 2.5] [--json]
  the center of gravity (with the motor full and burned out), the center of pressure and the stability in calibers of an OpenRocket design; for each part its mass, its own center, its share of the air's push, and what 10 g more at its place do to the stability. --set changes a part and shows everything before and after; the file is not changed. FIELD: height, rootchord, tipchord, sweeplength, length, thickness (lengths, such as 50 mm) or mass (of a mass item). The motor is the one of the default configuration of the file, or of the one that --config names. --min-stability and --max-stability hold for the full and the burned-out rocket. Barrowman's method at Mach 0.3 and a small angle of attack. A design with stages, clusters, pods or a motor that Pilot does not know is Not checked.
  exit 0 shown and inside your limits, 3 outside, 5 Not checked, 2 bad input";

/// The numbers of a part that can be changed.
const LENGTHS: [&str; 6] = ["height", "rootchord", "tipchord", "sweeplength", "length", "thickness"];
const MACH: f64 = 0.3;

/// A number of a part in the file.
pub(crate) struct Spot {
    pub part: String,
    pub field: String,
    pub node: Vec<usize>,
    /// In m or kg.
    pub now: f64,
}

impl Spot {
    pub fn is_mass(&self) -> bool {
        self.field == "mass"
    }
    /// A typed value of this number, in m or kg.
    pub fn value(&self, text: &str) -> Result<f64, String> {
        let what = format!("{}, {}", self.part, self.field);
        let v = if self.is_mass() { parachute::mass(text)? } else { field::qty(text, &[Dim::Length], &what)?.si };
        if v > 0. { Ok(v) } else { Err(format!("{what}: the value must be above 0")) }
    }
    pub fn show(&self, v: f64) -> String {
        if self.is_mass() { format!("{} g", num(v * 1e3)) } else { format!("{} mm", num(v * 1e3)) }
    }
}

/// The place of a number in the file: the part by its name, which only one part may have.
pub(crate) fn spot(file: &File, part: &str, name: &str) -> Result<Spot, String> {
    let wanted = name.trim().to_lowercase();
    if wanted != "mass" && !LENGTHS.contains(&wanted.as_str()) {
        return Err(format!("\"{}\" is not a number that can be changed here: {}, mass", name.trim(), LENGTHS.join(", ")));
    }
    let rocket = file.rocket();
    let mut nodes: Vec<&Vec<usize>> = rocket.parts.iter().filter(|p| p.name.trim().eq_ignore_ascii_case(part.trim()) && !p.node.is_empty()).map(|p| &p.node).collect();
    nodes.sort();
    nodes.dedup();
    let node = match nodes.as_slice() {
        [one] => (*one).clone(),
        [] => return Err(format!("the design has no part named \"{}\". It has: {}", part.trim(), rocket.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))),
        many => return Err(format!("{} parts are named \"{}\": give each its own name in the design", many.len(), part.trim())),
    };
    let now = file.get(&node, &wanted).and_then(|t| calc::number(&t)).ok_or_else(|| format!("{} has no {wanted} as a plain number in the file", part.trim()))?;
    Ok(Spot { part: part.trim().to_string(), field: wanted, node, now })
}

/// Puts a value in. What the file says elsewhere can keep the change from doing what a person expects: that is an error when
/// nothing changes at all, and words when the shape changes and its mass does not.
pub(crate) fn put(file: &mut File, s: &Spot, v: f64) -> Result<Option<String>, String> {
    let before = file.rocket();
    if !file.set(&s.node, &s.field, &format!("{v}")) {
        return Err(format!("{}: its place in the file was not found", s.part));
    }
    let after = file.rocket();
    if (v - s.now).abs() <= 1e-12 {
        return Ok(None);
    }
    if before.parts == after.parts {
        return Err(format!("{}: a change of its {} changes nothing: the file has a typed mass for it, or does not use this number", s.part, s.field));
    }
    Ok((!s.is_mass() && (before.mass() - after.mass()).abs() <= 1e-12).then(|| format!("{}: its mass is typed in the file and does not follow its {}", s.part, s.field)))
}

/// Where the centres are, in m from the tip of the nose.
struct Centers {
    mass: f64,
    full: f64,
    empty: f64,
    cp: f64,
    push: f64,
    wide: f64,
}

impl Centers {
    fn of(r: &Rocket, m: &Motor) -> Result<Centers, String> {
        let wide = r.width();
        let (cp, push) = r.cp(MACH).filter(|_| wide > 0.).ok_or("the design has no nose and no fins that the air could push on")?;
        let (mass, full) = fly::loaded(r, m, 0.);
        Ok(Centers { mass, full, empty: fly::loaded(r, m, m.burn()).1, cp, push, wide })
    }
    fn stable(&self) -> [f64; 2] {
        [(self.cp - self.full) / self.wide, (self.cp - self.empty) / self.wide]
    }
}

fn told(word: &str, r: &Rocket, c: &Centers, notes: &mut Vec<String>) -> Value {
    let [full, empty] = c.stable();
    notes.push(format!("{word}: CG {} mm with the motor full and {} mm burned out, CP {} mm from the tip, stability {} and {} calibers", num(c.full * 1e3), num(c.empty * 1e3), num(c.cp * 1e3), num(full), num(empty)));
    let mut parts = vec![];
    for p in &r.parts {
        let air = r.push_on(p, MACH);
        // A mass d at x moves the centre from g to (m g + d x) / (m + d).
        let moved = 0.01 * (p.cg - c.full) / (c.mass + 0.01);
        let more = -moved / c.wide;
        notes.push(format!("  {} ({}): {} g at {} mm{}; 10 g more there: {}{} calibers", p.name, p.kind, num(p.mass * 1e3), num(p.cg * 1e3), air.map_or(String::new(), |(n, x)| format!(", {} % of the air's push at {} mm", num(n / c.push * 100.), num(x * 1e3))), if more >= 0. { "+" } else { "" }, num(more)));
        parts.push(json!({"part": p.name, "kind": p.kind, "mass_kg": p.mass, "cg_m": p.cg, "push": air.map(|a| a.0), "push_at_m": air.map(|a| a.1), "calibers_for_10_g": more}));
    }
    json!({"mass_kg": c.mass, "cg_full_m": c.full, "cg_empty_m": c.empty, "cp_m": c.cp, "push": c.push, "calibers_full": full, "calibers_empty": empty, "parts": parts})
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--set", "--min-stability", "--max-stability", "--config"], &["--json"])?;
    let name = a.file("cpcg needs an OpenRocket file")?;
    let limit = |k: &str| -> Result<Option<f64>, String> { a.one(k)?.map(|s| calc::number(s).ok_or_else(|| format!("{k} is a number of calibers"))).transpose() };
    let (least, most) = (limit("--min-stability")?, limit("--max-stability")?);
    if least.zip(most).is_some_and(|(l, m)| l > m) {
        return Err("--min-stability is above --max-stability".into());
    }
    let bytes = quarter_report::read_file(name, crate::LARGEST_FILE).map_err(|e| format!("{name}: {e}"))?;
    let mut file = ork::open(&bytes).map_err(|e| format!("{name}: {e}"))?;
    if let Some(c) = a.one("--config")? {
        file.pick(c).map_err(|e| format!("{name}: {e}"))?;
    }
    let (first, motors, at, _) = ready(&file);
    let mut notes = vec![if motors[at].pushes() { format!("Motor {} {}", motors[at].maker, motors[at].name) } else { "There is no thrust data for a motor, so the centers are without a motor.".to_string() }];
    notes.extend(file.told().map(|t| format!("{t} Choose one with --config ID.")));
    let before = Centers::of(&first, &motors[at]).map_err(|e| format!("{name}: {e}"))?;
    let changes = a.all("--set");
    let mut extra = json!({"now": told(if changes.is_empty() { "The design" } else { "Before" }, &first, &before, &mut notes)});
    let (mut last, mut doubts) = (before, vec![]);
    let mut seen: Vec<(Vec<usize>, String)> = vec![];
    for c in &changes {
        let f: Vec<&str> = c.split('|').collect();
        let [part, field, value] = f.as_slice() else { return Err(format!("--set \"{c}\": write PART | FIELD | VALUE, such as Fins | height | 50 mm")) };
        let s = spot(&file, part, field)?;
        if seen.contains(&(s.node.clone(), s.field.clone())) {
            return Err(format!("--set changes the {} of {} twice", s.field, s.part));
        }
        let v = s.value(value)?;
        doubts.extend(put(&mut file, &s, v)?);
        notes.push(format!("Changed: {}, {} from {} to {}", s.part, s.field, s.show(s.now), s.show(v)));
        seen.push((s.node, s.field));
    }
    let after = file.rocket();
    if !changes.is_empty() {
        last = Centers::of(&after, &motors[at]).map_err(|e| format!("after the change: {e}"))?;
        extra["after"] = told("After", &after, &last, &mut notes);
    }
    doubts.extend(first.not_this().into_iter().map(str::to_string));
    let mut checks = vec![];
    let [full, empty] = last.stable();
    for (title, v, limit, low) in [("Lowest stability", full.min(empty), least, true), ("Highest stability", full.max(empty), most, false)] {
        let Some(l) = limit else { continue };
        let bad = if low { field::under(v, l) } else { field::over(v, l) };
        let res = if !doubts.is_empty() { Res::Not } else if bad { Res::Fail } else { Res::Pass };
        checks.push(Check::new(title, res, format!("{} calibers, at {} {}", num(v), if low { "least" } else { "most" }, num(l))).numbers(v, l, if low { v - l } else { l - v }, "calibers"));
    }
    if !doubts.is_empty() {
        checks.push(Check::new("The design", Res::Not, doubts.join("; ")));
    }
    Ok(calc::show("Center of gravity and center of pressure", &notes, &checks, extra, a.has("--json")))
}
