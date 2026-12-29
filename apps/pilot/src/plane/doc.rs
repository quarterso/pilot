//! An aircraft as text. It is TOML, so a person can write it, an agent can, and Git shows what changed line by line.
//! Lengths are millimetres, masses grams, angles degrees. x goes to the back, y to the right, z up.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Lies across, on both sides.
    Wing,
    Tail,
    /// Stands up.
    Fin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moves {
    Elevator,
    Aileron,
    Rudder,
    /// Both at once, as on a flying wing.
    Elevon,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    /// How far out from the middle, or how far up for a fin.
    pub y: f64,
    /// The nose of this section, from the nose of the surface.
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub z: f64,
    pub chord: f64,
    /// Nose up.
    #[serde(default)]
    pub twist: f64,
    /// A NACA number or a file of points beside this one. Left out: the one before it.
    #[serde(default)]
    pub foil: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub moves: Moves,
    /// The moving part of the chord, from 0 to 1.
    pub part: f64,
    /// Where it begins and ends on the way to the tip, from 0 to 1.
    #[serde(default)]
    pub from: f64,
    #[serde(default = "one")]
    pub to: f64,
    /// How far it can turn each way.
    #[serde(default = "twenty")]
    pub travel: f64,
}

fn one() -> f64 {
    1.
}
fn twenty() -> f64 {
    20.
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub name: String,
    pub sort: Sort,
    /// Where the nose of its first section is.
    pub at: [f64; 3],
    /// The whole surface nose up.
    #[serde(default)]
    pub set: f64,
    #[serde(default)]
    pub mass: f64,
    /// Two of them, one on each side: the fins of a twin tail.
    #[serde(default)]
    pub pair: bool,
    pub stations: Vec<Station>,
    #[serde(default)]
    pub control: Option<Control>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    /// Where its nose is.
    #[serde(default)]
    pub at: [f64; 3],
    pub length: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub mass: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub name: String,
    #[serde(default)]
    pub mass: f64,
    /// A part of Statics that it is, seen from this file. Its weight is then the one of the part.
    #[serde(default)]
    pub from: String,
    /// Its middle.
    pub at: [f64; 3],
    #[serde(default)]
    pub size: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Power {
    /// Watt hours in the battery.
    pub battery: f64,
    /// How much of it may be used, from 0 to 1.
    pub usable: f64,
    /// From the battery to the push of the propeller, from 0 to 1.
    pub efficiency: f64,
    /// The most the motor takes, in watts.
    pub most: f64,
    /// What everything else takes all the time, in watts.
    pub systems: f64,
}

impl Default for Power {
    fn default() -> Self {
        Power { battery: 0., usable: 0.8, efficiency: 0.5, most: 0., systems: 0. }
    }
}

impl Power {
    /// Which of these numbers cannot be, by its name in the file. 80 for 80 % would give a hundred times the range.
    pub fn wrong(&self) -> Option<String> {
        for (name, v) in [("usable", self.usable), ("efficiency", self.efficiency)] {
            if !(0.0..=1.0).contains(&v) {
                let way = if (2.0..=100.0).contains(&v) { format!(": write {} for {v} %", v / 100.) } else { String::new() };
                return Some(format!("{name} under [power] is {v}. It is a part from 0 to 1{way}"));
            }
        }
        for (name, v) in [("battery", self.battery), ("most", self.most), ("systems", self.systems)] {
            if !(v >= 0. && v.is_finite()) {
                return Some(format!("{name} under [power] is {v}. It is a number of 0 or more"));
            }
        }
        (self.efficiency == 0. && (self.battery > 0. || self.most > 0.)).then(|| "efficiency under [power] is 0, so nothing reaches the propeller. It is a part above 0 and up to 1, such as 0.5".into())
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Day {
    /// Metres above the sea.
    pub height: f64,
    /// Degrees Celsius on the ground there.
    pub warm: f64,
    /// The speed it is meant to fly at, in metres a second. 0: where it flies the furthest.
    pub speed: f64,
}

impl Default for Day {
    fn default() -> Self {
        Day { height: 0., warm: 15., speed: 0. }
    }
}

impl Day {
    /// Density and thickness of the air, in the units of the world.
    pub fn air(&self) -> (f64, f64) {
        let k = (self.warm + 273.15).max(200.);
        let p = 101_325. * (1. - 2.25577e-5 * self.height.clamp(-400., 10_000.)).powf(5.25588);
        (p / (287.05 * k), 1.458e-6 * k.powf(1.5) / (k + 110.4))
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub name: String,
    #[serde(default)]
    pub day: Day,
    #[serde(default)]
    pub power: Power,
    /// The drag of wheels, antennas and cameras, as the size of a flat plate in square centimetres.
    #[serde(default)]
    pub extra: f64,
    #[serde(default)]
    pub body: Option<Body>,
    #[serde(default, rename = "surface")]
    pub surfaces: Vec<Surface>,
    #[serde(default, rename = "item")]
    pub items: Vec<Item>,
}

pub const FIRST: &str = include_str!("../../data/survey.plane");

impl Plane {
    /// The same for a command that gives a verdict. A last line that ends in a number, with no line end behind it, may be cut
    /// inside that number (a mass of 3000 read as 300), and is refused.
    pub fn whole(text: &str) -> Result<Plane, String> {
        let last = text.lines().last().unwrap_or("").trim();
        if !text.ends_with('\n') && !last.contains('#') && last.ends_with(|c: char| c.is_ascii_digit()) {
            return Err(format!("the last line, \"{last}\", has no line end, so its number may be cut (3000 read as 300). Write the whole line and a line end"));
        }
        Plane::read(text)
    }

    pub fn read(text: &str) -> Result<Plane, String> {
        let mut p: Plane = toml::from_str(text).map_err(|e| {
            let line = e.span().map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
            format!("{}{}", line.map_or(String::new(), |l| format!("line {l}: ")), e.message())
        })?;
        for s in &mut p.surfaces {
            if s.stations.len() < 2 {
                return Err(format!("{} needs at least two stations", s.name));
            }
            if s.stations.iter().any(|t| !(t.chord >= 0.)) || s.stations.windows(2).any(|w| !(w[1].y > w[0].y)) {
                return Err(format!("the stations of {} must run outward, and each needs a chord", s.name));
            }
            let mut last = String::from("naca0010");
            for t in &mut s.stations {
                if t.foil.is_empty() {
                    t.foil = last.clone();
                }
                last = t.foil.clone();
            }
            if let Some(c) = s.control.as_ref().filter(|c| !(c.part > 0. && c.part < 0.9 && c.from < c.to && c.from >= 0. && c.to <= 1.)) {
                return Err(format!("the control of {} does not fit on it: part {}, from {} to {}", s.name, c.part, c.from, c.to));
            }
        }
        if !p.surfaces.iter().any(|s| s.sort == Sort::Wing) {
            return Err("it has no wing".into());
        }
        Ok(p)
    }

    pub fn write(&self) -> String {
        let n = |v: f64| { let s = format!("{:.4}", v); let s = s.trim_end_matches('0').trim_end_matches('.'); if s == "-0" { "0".to_string() } else { s.to_string() } };
        let q = |s: &str| toml::Value::String(s.into()).to_string();
        let three = |a: &[f64; 3]| format!("[{}, {}, {}]", n(a[0]), n(a[1]), n(a[2]));
        let mut s = format!("# Aircraft for Pilot. Millimeters, grams, degrees. x to the back, y to the right, z up.\nname = {}\n", q(&self.name));
        if self.extra != 0. {
            s += &format!("extra = {}\n", n(self.extra));
        }
        s += &format!("\n[day]\nheight = {}\nwarm = {}\nspeed = {}\n", n(self.day.height), n(self.day.warm), n(self.day.speed));
        let p = &self.power;
        s += &format!("\n[power]\nbattery = {}\nusable = {}\nefficiency = {}\nmost = {}\nsystems = {}\n", n(p.battery), n(p.usable), n(p.efficiency), n(p.most), n(p.systems));
        if let Some(b) = &self.body {
            s += &format!("\n[body]\nat = {}\nlength = {}\nwidth = {}\nheight = {}\nmass = {}\n", three(&b.at), n(b.length), n(b.width), n(b.height), n(b.mass));
        }
        for f in &self.surfaces {
            s += &format!("\n[[surface]]\nname = {}\nsort = \"{}\"\nat = {}\nset = {}\nmass = {}\n", q(&f.name), match f.sort { Sort::Wing => "wing", Sort::Tail => "tail", Sort::Fin => "fin" }, three(&f.at), n(f.set), n(f.mass));
            if f.pair {
                s += "pair = true\n";
            }
            s += "stations = [\n";
            for t in &f.stations {
                s += &format!("  {{ y = {}, x = {}, z = {}, chord = {}, twist = {}, foil = {} }},\n", n(t.y), n(t.x), n(t.z), n(t.chord), n(t.twist), q(&t.foil));
            }
            s += "]\n";
            if let Some(c) = &f.control {
                s += &format!("control = {{ moves = \"{}\", part = {}, from = {}, to = {}, travel = {} }}\n", match c.moves { Moves::Elevator => "elevator", Moves::Aileron => "aileron", Moves::Rudder => "rudder", Moves::Elevon => "elevon" }, n(c.part), n(c.from), n(c.to), n(c.travel));
            }
        }
        for i in &self.items {
            s += &format!("\n[[item]]\nname = {}\nmass = {}\nat = {}\nsize = {}\n", q(&i.name), n(i.mass), three(&i.at), three(&i.size));
            if !i.from.is_empty() {
                s += &format!("from = {}\n", q(&i.from));
            }
        }
        s
    }
}

impl Plane {
    /// Takes the weights of parts from what Statics left beside them. Says what could not be weighed, or is older than
    /// its part. True when a weight changed.
    pub fn weigh(&mut self, dir: &std::path::Path) -> (bool, Vec<String>) {
        use quarter_link::told::{ask, MASS};
        let (mut moved, mut say) = (false, vec![]);
        for i in self.items.iter_mut().filter(|i| !i.from.is_empty()) {
            let file = quarter_engine::reach::beside(dir, &i.from);
            match ask(&file).map(|t| (t.one(MASS), t.fresh)) {
                Some((Some(g), fresh)) => {
                    if (g - i.mass).abs() > 0.005 {
                        (i.mass, moved) = ((g * 100.).round() / 100., true);
                    }
                    if !fresh {
                        say.push(format!("{} changed after its mass was calculated. Open it in Statics and save it once", i.from));
                    }
                }
                _ if file.exists() => say.push(format!("{} has no mass yet. Open it in Statics and save it once", i.from)),
                _ => say.push(format!("{} was moved or removed, so {} keeps its last mass", i.from, i.name)),
            }
        }
        (moved, say)
    }
}

/// What is picked in the list: the whole aircraft, its body, a surface, a station of it, an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Day,
    Power,
    Body,
    Surface(usize),
    Station(usize, usize),
    Control(usize),
    Item(usize),
}

/// A number that can be changed: what a person reads, its unit, and the number itself.
pub struct Field<'a> {
    pub name: &'static str,
    pub unit: &'static str,
    pub value: &'a mut f64,
}

impl Plane {
    /// The numbers of what is picked, to show and to change.
    pub fn fields(&mut self, pick: Pick) -> Vec<Field<'_>> {
        let f = |name, unit, value| Field { name, unit, value };
        match pick {
            Pick::Day => vec![f("Cruise speed (0: best range)", "m/s", &mut self.day.speed), f("Altitude above sea level", "m", &mut self.day.height), f("Temperature", "°C", &mut self.day.warm), f("Drag of other parts, as flat plate area", "cm²", &mut self.extra)],
            Pick::Power => {
                let p = &mut self.power;
                vec![f("Battery", "Wh", &mut p.battery), f("Usable fraction", "0-1", &mut p.usable), f("Propulsion efficiency", "0-1", &mut p.efficiency), f("Motor power (max)", "W", &mut p.most), f("Power of other systems", "W", &mut p.systems)]
            }
            Pick::Body => self.body.as_mut().map_or(vec![], |b| {
                let [x, _, z] = &mut b.at;
                vec![f("Length", "mm", &mut b.length), f("Width", "mm", &mut b.width), f("Height", "mm", &mut b.height), f("Mass", "g", &mut b.mass), f("Nose position, x", "mm", x), f("Nose position, z", "mm", z)]
            }),
            Pick::Surface(i) => self.surfaces.get_mut(i).map_or(vec![], |s| {
                let [x, y, z] = &mut s.at;
                let mut v = vec![f("Position, x", "mm", x), f("Position, z", "mm", z), f(if s.sort == Sort::Fin { "Toe angle" } else { "Incidence" }, "°", &mut s.set), f("Mass", "g", &mut s.mass)];
                if s.sort == Sort::Fin {
                    v.insert(1, f("Position, y", "mm", y));
                }
                v
            }),
            Pick::Station(i, k) => self.surfaces.get_mut(i).and_then(|s| Some((s.sort, s.stations.get_mut(k)?))).map_or(vec![], |(sort, t)| vec![
                f(if sort == Sort::Fin { "Height" } else { "Distance from center" }, "mm", &mut t.y),
                f("Chord", "mm", &mut t.chord),
                f("Sweep offset", "mm", &mut t.x),
                f(if sort == Sort::Fin { "Side offset" } else { "Height offset" }, "mm", &mut t.z),
                f("Twist (nose up +)", "°", &mut t.twist),
            ]),
            Pick::Control(i) => self.surfaces.get_mut(i).and_then(|s| s.control.as_mut()).map_or(vec![], |c| vec![f("Chord fraction", "0-1", &mut c.part), f("Span fraction, start", "0-1", &mut c.from), f("Span fraction, end", "0-1", &mut c.to), f("Travel ±", "°", &mut c.travel)]),
            Pick::Item(i) => self.items.get_mut(i).map_or(vec![], |i| {
                let ([x, y, z], [l, w, h]) = (&mut i.at, &mut i.size);
                vec![f("Mass", "g", &mut i.mass), f("Center, x", "mm", x), f("Center, y", "mm", y), f("Center, z", "mm", z), f("Length", "mm", l), f("Width", "mm", w), f("Height", "mm", h)]
            }),
        }
    }
}

/// What changed between two aircraft, in the words of one: the thing, the number, before, after, its unit.
pub fn changes(a: &Plane, b: &Plane) -> Vec<(String, String, String, String)> {
    let mut out = vec![];
    let n = |v: f64, u: &str| format!("{}{}{u}", crate::flight::short((v * 1e4).round() / 1e4), if u == "°" || u == "0-1" || u.is_empty() { "" } else { " " }).replace("0-1", "");
    let pair = |what: &str, p: Pick, q: Pick, out: &mut Vec<_>| {
        let (mut a, mut b) = (a.clone(), b.clone());
        let old: Vec<(&str, &str, f64)> = a.fields(p).into_iter().map(|f| (f.name, f.unit, *f.value)).collect();
        for (o, f) in old.iter().zip(b.fields(q)) {
            if (o.2 - *f.value).abs() > 1e-9 {
                out.push((what.to_string(), o.0.to_string(), n(o.2, o.1), n(*f.value, f.unit)));
            }
        }
    };
    pair("Flight", Pick::Day, Pick::Day, &mut out);
    pair("Power", Pick::Power, Pick::Power, &mut out);
    match (&a.body, &b.body) {
        (Some(_), Some(_)) => pair("Body", Pick::Body, Pick::Body, &mut out),
        (None, Some(_)) => out.push(("Body".into(), String::new(), String::new(), "added".into())),
        (Some(_), None) => out.push(("Body".into(), String::new(), "removed".into(), String::new())),
        _ => {}
    }
    for (j, s) in b.surfaces.iter().enumerate() {
        let Some(i) = a.surfaces.iter().position(|o| o.name == s.name) else {
            out.push((s.name.clone(), String::new(), String::new(), "added".into()));
            continue;
        };
        let o = &a.surfaces[i];
        pair(&s.name, Pick::Surface(i), Pick::Surface(j), &mut out);
        if o.stations.len() != s.stations.len() {
            out.push((s.name.clone(), "stations".into(), o.stations.len().to_string(), s.stations.len().to_string()));
        } else {
            for k in 0..s.stations.len() {
                let what = format!("{}, {}", s.name, if k == 0 { "root".into() } else if k + 1 == s.stations.len() { "tip".into() } else { format!("station {}", k + 1) });
                pair(&what, Pick::Station(i, k), Pick::Station(j, k), &mut out);
                if o.stations[k].foil != s.stations[k].foil {
                    out.push((what, "airfoil".into(), o.stations[k].foil.clone(), s.stations[k].foil.clone()));
                }
            }
        }
        match (&o.control, &s.control) {
            (Some(_), Some(_)) => pair(&format!("{}, control", s.name), Pick::Control(i), Pick::Control(j), &mut out),
            (None, None) => {}
            (x, _) => out.push((s.name.clone(), "control".into(), if x.is_some() { "yes" } else { "none" }.into(), if x.is_some() { "none" } else { "yes" }.into())),
        }
    }
    for (j, s) in b.items.iter().enumerate() {
        match a.items.iter().position(|o| o.name == s.name) {
            Some(i) => pair(&s.name, Pick::Item(i), Pick::Item(j), &mut out),
            None => out.push((s.name.clone(), String::new(), String::new(), n(s.mass, "g"))),
        }
    }
    for s in a.surfaces.iter().filter(|s| !b.surfaces.iter().any(|o| o.name == s.name)) {
        out.push((s.name.clone(), String::new(), "removed".into(), String::new()));
    }
    for s in a.items.iter().filter(|s| !b.items.iter().any(|o| o.name == s.name)) {
        out.push((s.name.clone(), String::new(), n(s.mass, "g"), String::new()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_aircraft_is_written_as_it_is_read() {
        let p = Plane::read(FIRST).unwrap();
        assert_eq!(Plane::read(&p.write()).unwrap(), p);
        assert_eq!(p.write(), FIRST.replace("\r\n", "\n"), "the sample is in the same form, so a change shows as one line");
    }

    #[test]
    fn a_part_brings_its_weight() {
        let d = std::env::temp_dir().join(format!("pilot-weigh-{}", std::process::id()));
        std::fs::create_dir_all(d.join("frame")).unwrap();
        let mut p = Plane::read(FIRST).unwrap();
        p.items[0].from = "frame/tray.part".into();
        assert_eq!(Plane::read(&p.write()).unwrap(), p);
        assert!(p.weigh(&d).1[0].contains("moved or removed"));
        let part = d.join("frame/tray.part");
        std::fs::write(&part, "a").unwrap();
        assert!(p.weigh(&d).1[0].contains("has no mass yet"));
        quarter_link::told::tell(&part, "Statics", &[(quarter_link::told::MASS, &[81.234])]).unwrap();
        assert_eq!((p.weigh(&d), p.items[0].mass), ((true, vec![]), 81.23));
        assert_eq!(p.weigh(&d), (false, vec![]));
        std::fs::write(&part, "b").unwrap();
        assert!(p.weigh(&d).1[0].contains("changed after its mass was calculated"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn mistakes_say_where_they_are() {
        let bad = |from: &str, to: &str| Plane::read(&FIRST.replacen(from, to, 1)).unwrap_err();
        assert!(bad("sort = \"wing\"", "sort = \"wheel\"").starts_with("line "));
        assert!(bad("chord = 240", "cord = 240").contains("cord"));
        assert!(bad("part = 0.25", "part = 1.25").contains("does not fit"));
    }

    #[test]
    fn a_change_is_told_in_the_words_of_an_aircraft() {
        let a = Plane::read(FIRST).unwrap();
        let mut b = a.clone();
        b.surfaces[0].stations[1].chord += 12.;
        b.items[0].at[0] -= 20.;
        b.items.remove(1);
        let v = changes(&a, &b);
        assert_eq!(v.len(), 3, "{v:?}");
        assert_eq!((v[0].1.as_str(), v[1].1.as_str()), ("Chord", "Center, x"));
        assert!(changes(&a, &a).is_empty());
    }
}
