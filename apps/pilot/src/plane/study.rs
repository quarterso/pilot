//! What an aircraft will do: where it balances, how slow and how far it flies, and how it behaves when it is left alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::doc::{Moves, Plane, Sort, Surface};
use super::foil::Foil;
use super::lattice::{Edge, Flap, Lattice, Loads, Sheet, State, V3};
use super::section::{Air, Polars, Section};

const G: f64 = 9.80665;

/// Watt hours for each kg. The best battery cells hold less, and an aircraft is never all battery.
const MOST_ENERGY: f64 = 500.;

/// Airfoils by their names, worked out once.
#[derive(Default, Clone)]
pub struct Foils {
    /// Where the files of points are: beside the aircraft.
    pub dir: Option<PathBuf>,
    known: HashMap<String, Arc<(Foil, Polars)>>,
}

impl Foils {
    /// For an aircraft in this folder.
    pub fn beside(dir: Option<&Path>) -> Foils {
        Foils { dir: dir.map(Path::to_path_buf), ..Foils::default() }
    }

    pub fn get(&mut self, name: &str) -> Result<Arc<(Foil, Polars)>, String> {
        if let Some(f) = self.known.get(name) {
            return Ok(f.clone());
        }
        let f = if name.to_ascii_lowercase().starts_with("naca") { Foil::naca(name)? } else { self.file(name)? };
        let p = Polars::new(&Section::new(&f)?, 2e4, 4e6);
        let f = Arc::new((f, p));
        self.known.insert(name.into(), f.clone());
        Ok(f)
    }

    fn file(&self, name: &str) -> Result<Foil, String> {
        let dir = self.dir.as_deref().unwrap_or(Path::new("."));
        // A name from a file never reaches out of the folder that the file is in.
        if Path::new(name).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(format!("the airfoil file {name} is not in the folder of the aircraft"));
        }
        let p = [dir.join(name), dir.join(format!("{name}.dat"))].into_iter().find(|p| p.is_file()).ok_or_else(|| format!("there is no airfoil {name}. Enter a NACA number such as naca2412, or put the .dat file in the folder of the aircraft"))?;
        let b = quarter_report::read_file(&p, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", p.display()))?;
        Foil::read(&String::from_utf8_lossy(&b), name)
    }
}

/// Mass, where its middle is, and how hard it is to turn: about the length, across, and about the height, and what
/// couples the first with the last.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Weight {
    pub mass: f64,
    pub at: V3,
    pub inertia: [f64; 4],
}

/// How the forces answer, for a radian each. Turning is for half the span or half the mean chord flown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Slopes {
    pub lift: f64,
    pub drag: f64,
    pub pitch: f64,
    pub side_wind: V3,
    /// Lift and pitch while the nose goes up.
    pub nosing: [f64; 2],
    /// Side force, roll and yaw while it rolls, and while it yaws.
    pub rolling: V3,
    pub yawing: V3,
    /// Lift and pitch of the elevator, roll and yaw of the aileron, roll and yaw of the rudder.
    pub elevator: [f64; 2],
    pub aileron: [f64; 2],
    pub rudder: [f64; 2],
}

/// Level flight at one speed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub speed: f64,
    /// Degrees of the body, and of the elevator with its trailing edge down.
    pub angle: f64,
    pub elevator: f64,
    pub lift: f64,
    pub drag: f64,
    /// Of that: what lift costs, and the body with all that hangs out.
    pub induced: f64,
    pub body: f64,
    /// Newtons, watts out of the battery, metres, seconds, metres a second.
    pub force: f64,
    pub power: f64,
    pub range: f64,
    pub time: f64,
    pub climb: f64,
    pub sure: f64,
}

impl Point {
    pub fn glide(&self) -> f64 {
        self.lift / self.drag
    }

    /// It would climb faster than it moves through the air, which nothing does.
    pub fn too_steep(&self) -> bool {
        self.climb > self.speed
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub name: &'static str,
    /// 1/s and rad/s.
    pub real: f64,
    pub turns: f64,
}

impl Mode {
    /// Seconds for one swing.
    pub fn period(&self) -> Option<f64> {
        (self.turns > 1e-6).then(|| std::f64::consts::TAU / self.turns)
    }
    pub fn damping(&self) -> f64 {
        -self.real / self.real.hypot(self.turns).max(1e-12)
    }
    /// Seconds until it is half as large, or twice when it grows.
    pub fn half(&self) -> f64 {
        std::f64::consts::LN_2 / self.real.abs().max(1e-12)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Fine,
    Look,
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub grade: Grade,
    pub title: String,
    pub detail: String,
}

#[derive(Clone)]
pub struct Study {
    pub area: f64,
    pub span: f64,
    pub chord: f64,
    /// The nose of the mean chord.
    pub chord_at: f64,
    pub aspect: f64,
    pub weight: Weight,
    /// Where it would not care which way its nose points.
    pub neutral: f64,
    /// Newtons on a square metre.
    pub loading: f64,
    pub most_lift: f64,
    pub stall: f64,
    /// How far out the flow tears off first, from 0 to 1, and the elevator it takes to get there.
    pub stalls_at: f64,
    pub stall_elevator: f64,
    pub speeds: Vec<Point>,
    pub cruise: Point,
    pub furthest: Point,
    pub longest: Point,
    pub top_speed: Option<f64>,
    pub climb: f64,
    pub slopes: Slopes,
    pub modes: Vec<Mode>,
    /// At the speed to fly at: the place along the half span, the lift there, and the most the section gives there.
    pub along: Vec<[f64; 3]>,
    pub least_re: f64,
    pub checks: Vec<Check>,
    pub not_checked: Vec<String>,
    pub panels: usize,
}

/// One strip's sections: those at its two stations, and how far it is between them.
struct Cut {
    a: usize,
    b: usize,
    t: f64,
    wing: bool,
}

struct Work<'a> {
    p: &'a Plane,
    foils: Vec<Arc<(Foil, Polars)>>,
    lattice: Lattice,
    cuts: Vec<Cut>,
    rho: f64,
    thick: f64,
    /// What the body does to the pitch and the yaw, for a radian.
    body_pitch: f64,
    body_yaw: f64,
    weight: f64,
    /// How lift and pitch answer to the nose and to the elevator.
    answer: [[f64; 2]; 2],
    trims: bool,
}

fn m(v: V3) -> V3 {
    v.map(|x| x / 1e3)
}

/// A place of a station in the world, on the right side.
fn place(s: &Surface, i: usize) -> V3 {
    let t = &s.stations[i];
    if s.sort == Sort::Fin { m([s.at[0] + t.x, s.at[1] + t.z, s.at[2] + t.y]) } else { m([s.at[0] + t.x, s.at[1] + t.y, s.at[2] + t.z]) }
}

impl Surface {
    /// Area of one side in square metres, its mean chord, and the nose of that.
    pub fn plan(&self) -> (f64, f64, f64) {
        let (mut area, mut square, mut at) = (0., 0., 0.);
        for w in self.stations.windows(2) {
            let wide = (w[1].y - w[0].y) / 1e3;
            // Simpson's rule is exact for what is at most a square.
            for (t, k) in [(0., 1.), (0.5, 4.), (1., 1.)] {
                let (c, x) = ((w[0].chord + (w[1].chord - w[0].chord) * t) / 1e3, (self.at[0] + w[0].x + (w[1].x - w[0].x) * t) / 1e3);
                area += c * wide * k / 6.;
                square += c * c * wide * k / 6.;
                at += c * x * wide * k / 6.;
            }
        }
        (area, square / area.max(1e-12), at / area.max(1e-12))
    }
}

pub fn weigh(p: &Plane) -> Weight {
    // Everything as boxes: mass, middle, size.
    let mut v: Vec<(f64, V3, V3)> = p.items.iter().map(|i| (i.mass / 1e3, m(i.at), m(i.size))).collect();
    if let Some(b) = &p.body {
        v.push((b.mass / 1e3, m([b.at[0] + b.length * 0.47, b.at[1], b.at[2]]), m([b.length * 0.85, b.width * 0.85, b.height * 0.85])));
    }
    for s in &p.surfaces {
        let mut pieces = vec![];
        for (i, w) in s.stations.windows(2).enumerate() {
            let (a, b) = (place(s, i), place(s, i + 1));
            for k in 0..8 {
                let t = (k as f64 + 0.5) / 8.;
                let c = (w[0].chord + (w[1].chord - w[0].chord) * t) / 1e3;
                let at: V3 = std::array::from_fn(|j| a[j] + (b[j] - a[j]) * t);
                pieces.push((c * (w[1].y - w[0].y), [at[0] + 0.42 * c, at[1], at[2]], c));
            }
        }
        let all: f64 = pieces.iter().map(|x| x.0).sum();
        let sides: &[f64] = if s.sort != Sort::Fin || s.pair { &[1., -1.] } else { &[1.] };
        for side in sides {
            v.extend(pieces.iter().map(|(a, at, c)| (s.mass / 1e3 * a / all / sides.len() as f64, [at[0], at[1] * side, at[2]], [c * 0.8, 0., 0.])));
        }
    }
    let mass: f64 = v.iter().map(|x| x.0).sum();
    if !(mass > 0.) {
        return Weight::default();
    }
    let at: V3 = std::array::from_fn(|j| v.iter().map(|x| x.0 * x.1[j]).sum::<f64>() / mass);
    let mut i = [0.; 4];
    for (k, p, s) in &v {
        let d: V3 = std::array::from_fn(|j| p[j] - at[j]);
        i[0] += k * (d[1] * d[1] + d[2] * d[2] + (s[1] * s[1] + s[2] * s[2]) / 12.);
        i[1] += k * (d[0] * d[0] + d[2] * d[2] + (s[0] * s[0] + s[2] * s[2]) / 12.);
        i[2] += k * (d[0] * d[0] + d[1] * d[1] + (s[0] * s[0] + s[1] * s[1]) / 12.);
        i[3] += k * d[0] * d[2];
    }
    Weight { mass, at, inertia: i }
}

impl Work<'_> {
    fn loads(&self, s: &State) -> Loads {
        let mut f = self.lattice.loads(s);
        f.pitch += self.body_pitch * s.alpha;
        f.yaw += self.body_yaw * s.beta;
        f
    }

    /// The nose and the elevator that carry this much lift without turning.
    fn trim(&self, lift: f64) -> (State, Loads) {
        let mut s = State::default();
        let [[la, le], [pa, pe]] = self.answer;
        for _ in 0..6 {
            let f = self.loads(&s);
            let (dl, dp) = (lift - f.lift, if self.trims { -f.pitch } else { 0. });
            if dl.abs() < 1e-6 && dp.abs() < 1e-6 {
                return (s, f);
            }
            let d = la * pe - le * pa;
            if self.trims {
                s.alpha += (dl * pe - le * dp) / d;
                s.controls[0] += (la * dp - dl * pa) / d;
            } else {
                s.alpha += dl / la;
            }
            s.alpha = s.alpha.clamp(-0.6, 0.6);
            s.controls[0] = s.controls[0].clamp(-1., 1.);
        }
        let f = self.loads(&s);
        (s, f)
    }

    fn section(&self, i: usize, lift: f64, speed: f64) -> Air {
        let (c, re) = (&self.cuts[i], self.re(i, speed));
        let (a, b) = (self.foils[c.a].1.lifting(lift, re), self.foils[c.b].1.lifting(lift, re));
        Air { drag: a.drag * (1. - c.t) + b.drag * c.t, sure: a.sure.min(b.sure), ..a }
    }

    /// The most lift of the section at a strip, and the least.
    fn limits(&self, i: usize, speed: f64) -> (f64, f64) {
        let (c, re) = (&self.cuts[i], self.re(i, speed));
        let (a, b) = (&self.foils[c.a].1, &self.foils[c.b].1);
        (a.most(re) * (1. - c.t) + b.most(re) * c.t, a.least(re) * (1. - c.t) + b.least(re) * c.t)
    }

    fn re(&self, i: usize, speed: f64) -> f64 {
        self.rho * speed * self.lattice.strips[i].chord / self.thick
    }

    /// The drag of the body and of all that hangs out, for the area of the wing.
    fn rest(&self, speed: f64) -> f64 {
        let body = self.p.body.as_ref().map_or(0., |b| {
            let (l, w, h) = (b.length / 1e3, b.width / 1e3, b.height / 1e3);
            let re = (self.rho * speed * l / self.thick).max(1e3);
            // Smooth to half a million, then turbulent. And more for a body that is not slim (Raymer).
            let skin = if re < 5e5 { 1.328 / re.sqrt() } else { 0.455 / re.log10().powf(2.58) - 1700. / re };
            let f = l / (w * h).sqrt().max(1e-6);
            skin.max(1.328 / re.sqrt()) * (1. + 60. / f.powi(3) + f / 400.) * std::f64::consts::PI * (w + h) / 2. * l * 0.85
        });
        (body + self.p.extra / 1e4) / self.lattice.area
    }

    fn drag(&self, f: &Loads, speed: f64) -> (f64, f64, f64) {
        let mut sure: f64 = 1.;
        let skin: f64 = self.lattice.strips.iter().enumerate().map(|(i, s)| {
            let a = self.section(i, f.strips[i], speed);
            sure = sure.min(a.sure);
            a.drag * s.chord * s.width
        }).sum();
        let rest = self.rest(speed);
        (skin / self.lattice.area + f.drag + rest, rest, sure)
    }

    fn speed(&self, lift: f64) -> f64 {
        (2. * self.weight / (self.rho * self.lattice.area * lift)).sqrt()
    }

    fn at(&self, speed: f64) -> Point {
        let press = 0.5 * self.rho * speed * speed * self.lattice.area;
        let lift = self.weight / press;
        let (s, f) = self.trim(lift);
        let (drag, body, sure) = self.drag(&f, speed);
        let p = &self.p.power;
        let force = press * drag;
        let power = force * speed / p.efficiency.max(0.01) + p.systems;
        let time = p.battery * 3600. * p.usable / power;
        let climb = if p.most > 0. { (p.most * p.efficiency - force * speed) / self.weight } else { 0. };
        Point { speed, angle: s.alpha.to_degrees(), elevator: s.controls[0].to_degrees(), lift, drag, induced: f.drag, body, force, power, range: time * speed, time, climb, sure }
    }

    /// How near the wing is to its stall when it carries this much: 1 is there. And where that is.
    fn near_stall(&self, lift: f64) -> (f64, f64) {
        let (_, f) = self.trim(lift);
        let v = self.speed(lift);
        // The outermost strips say little: the theory of a thin edge ends there.
        self.lattice.strips.iter().enumerate().filter(|(i, s)| self.cuts[*i].wing && s.way < 0.97).map(|(i, s)| (f.strips[i] / self.limits(i, v).0.max(0.05), s.way)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0., 0.))
    }
}

impl Study {
    /// Whether it would climb faster than it flies at every speed. Then there is no climb rate to go by.
    pub fn climb_beyond(&self) -> bool {
        self.speeds.iter().all(Point::too_steep)
    }

    /// Whether the battery holds more than any battery of the weight of the whole aircraft could.
    pub fn energy_beyond(&self, p: &Plane) -> bool {
        p.power.battery > MOST_ENERGY * self.weight.mass
    }

    pub fn new(p: &Plane, foils: &mut Foils) -> Result<Study, String> {
        if let Some(w) = p.power.wrong() {
            return Err(w);
        }
        let weight = weigh(p);
        if !(weight.mass > 0.) {
            return Err("it has no mass yet. Enter the mass of the parts".into());
        }
        let wing = p.surfaces.iter().enumerate().filter(|(_, s)| s.sort == Sort::Wing).max_by(|a, b| a.1.plan().0.total_cmp(&b.1.plan().0)).map(|x| x.0).ok_or("it has no wing")?;
        let (half, chord, chord_at) = p.surfaces[wing].plan();
        let (area, span) = (2. * half, 2. * p.surfaces[wing].stations.last().map_or(0., |s| s.y) / 1e3);
        if !(area > 1e-4 && span > 1e-2) {
            return Err("its wing has no area".into());
        }
        let mut names: Vec<String> = vec![];
        let (mut sheets, mut of) = (vec![], vec![]);
        for (n, s) in p.surfaces.iter().enumerate() {
            let mut edges = vec![];
            for (i, t) in s.stations.iter().enumerate() {
                let f = foils.get(&t.foil).map_err(|e| format!("{}: {e}", s.name))?;
                if !names.contains(&t.foil) {
                    names.push(t.foil.clone());
                }
                edges.push(Edge { nose: place(s, i), chord: t.chord / 1e3, twist: (s.set + t.twist).to_radians(), slopes: std::array::from_fn(|k| f.0.slope((k as f64 + 0.5) / 10.)) });
            }
            let across = match s.sort { Sort::Wing => 18, Sort::Tail => 9, Sort::Fin => 8 };
            let mirror = |v: &[Edge]| v.iter().cloned().map(|mut e| { e.nose[1] = -e.nose[1]; e }).collect::<Vec<_>>();
            let flap = |side: f64| s.control.as_ref().map(|c| Flap { part: c.part, from: c.from, to: c.to, gain: match c.moves { Moves::Elevator => [1., 0., 0.], Moves::Aileron => [0., -side, 0.], Moves::Rudder => [0., 0., 1.], Moves::Elevon => [1., -side, 0.] } });
            let one = |edges, side, left| Sheet { surface: n, edges, flap: flap(side), across, along: if s.sort == Sort::Wing { 5 } else { 4 }, left };
            match s.sort {
                Sort::Fin => {
                    if s.pair {
                        sheets.push(one(mirror(&edges), 1., false));
                        of.push(n);
                    }
                    sheets.push(one(edges, 1., false));
                    of.push(n);
                }
                _ => {
                    sheets.push(one(mirror(&edges), -1., true));
                    sheets.push(one(edges, 1., false));
                    of.extend([n, n]);
                }
            }
        }
        let lattice = Lattice::new(&sheets, area, chord, span, weight.at)?;
        let cuts = lattice.strips.iter().map(|s| {
            let f = &p.surfaces[s.surface];
            let mut way = vec![0.];
            for i in 1..f.stations.len() {
                let (a, b) = (place(f, i - 1), place(f, i));
                way.push(way[i - 1] + (b[1] - a[1]).hypot(b[2] - a[2]));
            }
            let w = s.way * way[way.len() - 1];
            let i = way.partition_point(|v| *v < w).clamp(1, way.len() - 1);
            let n = |k: usize| names.iter().position(|n| *n == f.stations[k].foil).unwrap_or(0);
            Cut { a: n(i - 1), b: n(i), t: ((w - way[i - 1]) / (way[i] - way[i - 1]).max(1e-12)).clamp(0., 1.), wing: f.sort == Sort::Wing }
        }).collect();
        let (rho, thick) = p.day.air();
        // A slim body has no lift of its own here, and still wants to turn across the wind (Munk).
        let turn = p.body.as_ref().map_or(0., |b| {
            let (l, w, h) = (b.length / 1e3, b.width / 1e3, b.height / 1e3);
            let slim = (1. - 1.5 * (l / (w * h).sqrt().max(1e-6)).powf(-1.4)).clamp(0., 1.);
            2. * slim * 0.7 * std::f64::consts::FRAC_PI_4 * w * h * l
        });
        let foils = names.iter().map(|n| foils.get(n)).collect::<Result<Vec<_>, _>>()?;
        let trims = p.surfaces.iter().any(|s| s.control.as_ref().is_some_and(|c| matches!(c.moves, Moves::Elevator | Moves::Elevon)));
        let mut w = Work { p, foils, lattice, cuts, rho, thick, body_pitch: turn / (area * chord), body_yaw: -turn / (area * span), weight: weight.mass * G, answer: [[0.; 2]; 2], trims };
        let (zero, a, e) = (w.loads(&State::default()), w.loads(&State { alpha: 0.02, ..State::default() }), w.loads(&State { controls: [0.02, 0., 0.], ..State::default() }));
        w.answer = [[(a.lift - zero.lift) / 0.02, (e.lift - zero.lift) / 0.02], [(a.pitch - zero.pitch) / 0.02, (e.pitch - zero.pitch) / 0.02]];
        if !(w.answer[0][0] > 0.1) || trims && (w.answer[0][0] * w.answer[1][1] - w.answer[0][1] * w.answer[1][0]).abs() < 1e-6 {
            return Err("its surfaces cannot trim it: more angle of attack gives no lift, or the elevator has no effect".into());
        }

        // The stall: halving between what it surely can carry and what it surely cannot.
        let (mut low, mut high) = (0.05, 3.5);
        for _ in 0..22 {
            let mid = (low + high) / 2.;
            if w.near_stall(mid).0 < 1. { low = mid } else { high = mid }
        }
        let most_lift = low;
        let stall = w.speed(most_lift);
        let stalls_at = w.near_stall(most_lift).1;
        let slowest = w.at(stall);

        let mut speeds = vec![];
        let mut top_speed = None;
        for i in 0..64 {
            let q = w.at(stall * 1.03 * 1.035f64.powi(i));
            if p.power.most > 0. && q.climb < 0. && speeds.last().is_some_and(|l: &Point| l.climb >= 0.) {
                // Between this one and the last it runs out of power.
                let l: &Point = &speeds[speeds.len() - 1];
                top_speed = Some(l.speed + (q.speed - l.speed) * l.climb / (l.climb - q.climb).max(1e-9));
                speeds.push(q);
                break;
            }
            speeds.push(q);
            if q.speed > 3.2 * stall && p.power.most <= 0. || q.speed > 6. * stall {
                break;
            }
        }
        let best = |f: &dyn Fn(&Point) -> f64| *speeds.iter().min_by(|a, b| f(a).total_cmp(&f(b))).expect("one at least");
        // The power of everything else counts too, so the furthest is not the best glide.
        let (furthest, longest) = (best(&|p| p.power / p.speed), best(&|p| p.power));
        let climb = speeds.iter().filter(|p| !p.too_steep()).map(|p| p.climb).fold(f64::NEG_INFINITY, f64::max);
        let cruise = if p.day.speed > 0. { w.at(p.day.speed.max(stall * 1.001)) } else { furthest };

        let (state, loads) = w.trim(cruise.lift);
        let slope = |f: &dyn Fn(&mut State, f64), h: f64| {
            let go = |h: f64| { let mut s = state; f(&mut s, h); (s, w.loads(&s)) };
            let ((_, a), (_, b)) = (go(-h), go(h));
            let d = |x: f64, y: f64| (y - x) / (2. * h);
            let (da, db) = (w.drag(&a, cruise.speed).0, w.drag(&b, cruise.speed).0);
            (d(a.lift, b.lift), d(da, db), d(a.side, b.side), d(a.roll, b.roll), d(a.pitch, b.pitch), d(a.yaw, b.yaw))
        };
        let a = slope(&|s, h| s.alpha += h, 0.01);
        let b = slope(&|s, h| s.beta += h, 0.01);
        let (rp, rq, rr) = (slope(&|s, h| s.rates[0] += h, 0.01), slope(&|s, h| s.rates[1] += h, 0.005), slope(&|s, h| s.rates[2] += h, 0.01));
        let (e, l, r) = (slope(&|s, h| s.controls[0] += h, 0.01), slope(&|s, h| s.controls[1] += h, 0.01), slope(&|s, h| s.controls[2] += h, 0.01));
        let slopes = Slopes { lift: a.0, drag: a.1, pitch: a.4, side_wind: [b.2, b.3, b.5], nosing: [rq.0, rq.4], rolling: [rp.2, rp.3, rp.5], yawing: [rr.2, rr.3, rr.5], elevator: [e.0, e.4], aileron: [l.3, l.5], rudder: [r.3, r.5] };
        let aspect = span * span / area;
        let modes = modes(&slopes, &weight, [area, chord, span], rho, cruise.speed, cruise.lift, cruise.drag, aspect);
        let along = w.lattice.strips.iter().enumerate().filter(|(_, s)| s.surface == wing && s.at[1] > 0.).map(|(i, s)| [s.way, loads.strips[i], w.limits(i, cruise.speed).0]).collect();
        let least_re = (0..w.cuts.len()).filter(|i| w.cuts[*i].wing && w.lattice.strips[*i].way < 0.97).map(|i| w.re(i, cruise.speed)).fold(f64::MAX, f64::min);
        // Does the tail still work when the wing is about to stall?
        let (_, f) = w.trim(most_lift);
        let tail = (0..w.cuts.len()).filter(|i| !w.cuts[*i].wing && p.surfaces[w.lattice.strips[*i].surface].sort == Sort::Tail).map(|i| { let (hi, lo) = w.limits(i, stall); if f.strips[i] > 0. { f.strips[i] / hi } else { f.strips[i] / lo } }).fold(0., f64::max);

        let mut s = Study {
            area, span, chord, chord_at, aspect, weight, neutral: weight.at[0] - slopes.pitch / slopes.lift * chord, loading: weight.mass * G / area, most_lift, stall, stalls_at, stall_elevator: slowest.elevator,
            speeds, cruise, furthest, longest, top_speed, climb, slopes, modes, along, least_re, checks: vec![], not_checked: vec![], panels: w.lattice.panels(),
        };
        s.check(p, trims, tail);
        Ok(s)
    }

    /// How far the balance is in front of the neutral point, in parts of the mean chord.
    pub fn margin(&self) -> f64 {
        (self.neutral - self.weight.at[0]) / self.chord
    }

    fn check(&mut self, p: &Plane, trims: bool, tail: f64) {
        let mut v = vec![];
        let mut say = |grade, title: String, detail: String| v.push(Check { grade, title, detail });
        let (k, c) = (self.margin() * 100., self.chord * 1e3);
        let at = format!("CG at {:.0} mm from the nose, neutral point at {:.0} mm.", self.weight.at[0] * 1e3, self.neutral * 1e3);
        let move_to = |want: f64| (self.neutral - want * self.chord) * 1e3;
        match k {
            _ if k < 0. => say(Grade::Stop, format!("Unstable in pitch: CG is {:.0} % of the mean chord behind the neutral point", -k), format!("{at} Move the CG forward to {:.0} mm or less.", move_to(0.05))),
            _ if k < 5. => say(Grade::Look, format!("Low static margin: {k:.0} %"), format!("{at} 5 to 20 % of the mean chord ({c:.0} mm) is usual. A CG at {:.0} mm gives 10 %.", move_to(0.1))),
            _ if k > 25. => say(Grade::Look, format!("Nose heavy: static margin {k:.0} %"), format!("{at} It is stable, but needs a lot of elevator at low speed. A CG at {:.0} mm gives 15 %.", move_to(0.15))),
            _ => say(Grade::Fine, format!("Static margin {k:.0} %"), format!("{at} 5 to 20 % of the mean chord is usual.")),
        }
        if !trims {
            say(Grade::Look, "No elevator".into(), "No surface has an elevator, so a trimmed aircraft was assumed. Add an elevator to the tail.".into());
        } else {
            let travel = p.surfaces.iter().filter_map(|s| s.control.as_ref()).filter(|c| matches!(c.moves, Moves::Elevator | Moves::Elevon)).map(|c| c.travel).fold(0., f64::max);
            let (now, slow) = (self.cruise.elevator, self.stall_elevator);
            let word = |e: f64| format!("{:.0}° {}", e.abs(), if e < 0. { "up" } else { "down" });
            if now.abs() > travel || slow.abs() > travel {
                say(if now.abs() > travel { Grade::Stop } else { Grade::Look }, format!("Not enough elevator travel: {} needed, {travel:.0}° available", word(if now.abs() > travel { now } else { slow })), format!("It needs {} at cruise speed and {} near the stall. Move the CG back, or make the tail larger.", word(now), word(slow)));
            } else if now.abs() > travel * 0.4 {
                say(Grade::Look, format!("High elevator deflection at cruise speed: {}", word(now)), format!("This adds drag and leaves little travel for control. Change the tail incidence by {:.1}°.", now.abs() * self.slopes.elevator[1].abs() / self.slopes.pitch.abs().max(0.1) * 0.5));
            } else {
                say(Grade::Fine, format!("Elevator travel is enough: {} at cruise speed", word(now)), format!("{} near the stall, {travel:.0}° available.", word(slow)));
            }
        }
        let rolls = p.surfaces.iter().filter(|s| s.sort == Sort::Wing).filter_map(|s| s.control.as_ref()).find(|c| matches!(c.moves, Moves::Aileron | Moves::Elevon));
        let place = format!("Stall starts at {:.0} % of the half span, at {:.1} m/s.", self.stalls_at * 100., self.stall);
        if self.stalls_at > 0.7 || rolls.is_some_and(|c| self.stalls_at > c.from + 0.05 && self.stalls_at > 0.5) {
            say(Grade::Look, "Stall starts near the wing tip".into(), format!("{place} One wing can then drop, and the ailerons lose effect. Use 1 to 3° of washout, or a larger tip chord."));
        } else {
            say(Grade::Fine, "Stall starts near the wing root".into(), format!("{place} The ailerons still work at that point."));
        }
        if tail > 1. {
            say(Grade::Look, "The tail stalls before the wing".into(), "At low speed the tail needs more lift than its airfoil can give. Make the tail larger or move it back.".into());
        }
        if self.cruise.speed < self.stall * 1.25 {
            say(Grade::Look, format!("Cruise speed close to the stall: {:.1} m/s", self.cruise.speed), format!("Stall speed is {:.1} m/s. 1.3 times the stall speed allows for gusts and turns.", self.stall));
        }
        let w = &p.power;
        if w.most > 0. {
            if self.climb_beyond() {
                say(Grade::Look, format!("Motor power too high for this calculation: {:.0} W", w.most), "At every speed that was calculated, the climb rate would be higher than the airspeed.".into());
                self.not_checked.push("Climb rate: with this motor power it would be faster than the aircraft flies. Check the motor power (most under [power], in W and not in mW).".into());
            } else if self.climb <= 0. {
                say(Grade::Stop, "Not enough power for level flight".into(), format!("It needs at least {:.0} W, and the motor limit is {:.0} W.", self.longest.power, w.most));
            } else if self.climb < 1. {
                say(Grade::Look, format!("Low climb rate: {:.1} m/s", self.climb), "Less than 1 m/s is little margin in sinking air.".into());
            } else {
                say(Grade::Fine, format!("Climb rate {:.1} m/s", self.climb), self.top_speed.map_or(String::new(), |t| format!("Max speed in level flight is {t:.0} m/s.")));
            }
        } else {
            self.not_checked.push("Climb rate and max speed: motor power not given. Enter it under Battery and motor.".into());
        }
        if w.battery <= 0. {
            self.not_checked.push("Range and flight time: battery energy not given. Enter it under Battery and motor.".into());
        } else if self.energy_beyond(p) {
            say(Grade::Look, format!("Battery energy too high for the weight: {:.0} Wh", w.battery), format!("That is {:.0} Wh for each kg of the whole aircraft. The best batteries alone hold less than {MOST_ENERGY:.0}.", w.battery / self.weight.mass));
            self.not_checked.push("Range and flight time: no battery of this weight holds that much. Check the battery energy (battery under [power], in Wh and not in mWh or mAh).".into());
        }
        let yaw = self.slopes.side_wind[2];
        if yaw <= 0. {
            say(Grade::Stop, "Unstable in yaw".into(), "The fin is too small for the fuselage, or the CG is too far back. Make the fin larger.".into());
        } else if yaw < 0.03 {
            say(Grade::Look, "Low yaw stability".into(), format!("Cn β is {yaw:.3} per radian. 0.05 to 0.15 is usual. A larger fin raises it."));
        }
        for d in &self.modes {
            match (d.name, d.period()) {
                (NOD, Some(_)) if !(0.3..=2.).contains(&d.damping()) => say(Grade::Look, format!("Short period damping {:.2}", d.damping()), "MIL-F-8785C requires 0.3 to 2 for small manned aircraft. A longer or larger tail helps.".into()),
                (DUTCH, Some(t)) if d.damping() < 0.08 => say(if d.real > 0. { Grade::Stop } else { Grade::Look }, format!("Dutch roll damping {:.2}", d.damping()), format!("Period {t:.1} s. MIL-F-8785C requires 0.08 or more for small manned aircraft. A larger fin or less dihedral helps.")),
                (SPIRAL, None) if d.real > 0. && d.half() < 20. => say(Grade::Look, format!("Spiral mode unstable: bank angle doubles in {:.0} s", d.half()), "An autopilot can control this. For manual flight, more dihedral helps.".into()),
                (DIVERGES, _) => say(Grade::Stop, "Diverges after a disturbance".into(), format!("Without control input the deviation doubles in {:.2} s.", d.half())),
                _ => {}
            }
        }
        if !self.modes.iter().any(|d| d.real > 0.) {
            say(Grade::Fine, "All modes are stable".into(), "Without control input, every calculated oscillation decays.".into());
        }
        if self.least_re < 6e4 {
            self.not_checked.push(format!("Drag and stall at low Reynolds number: the smallest wing section is at {:.0}. Below 60,000 the flow separates and reattaches, and these results are not reliable.", self.least_re));
        }
        if self.cruise.sure < 0.8 {
            self.not_checked.push(format!("Airfoil data: the calculation gives only {:.0} % confidence for one section.", self.cruise.sure * 100.));
        }
        if self.speeds.last().is_some_and(|s| s.speed > 100.) {
            self.not_checked.push("Compressibility above 100 m/s: not included.".into());
        }
        self.not_checked.extend(["Strength and flutter of the wing: not included.".to_string(), "Propeller wash, and interference drag between wing and fuselage: not included.".into()]);
        v.sort_by_key(|c| std::cmp::Reverse(c.grade as u8));
        self.checks = v;
    }
}

pub const NOD: &str = "Short period";
pub const WAVE: &str = "Phugoid";
pub const ROLL: &str = "Roll";
pub const DUTCH: &str = "Dutch roll";
pub const SPIRAL: &str = "Spiral";
pub const DIVERGES: &str = "Diverges";

/// How it moves when it is left alone, from the small motions around steady flight (Nelson, Flight Stability and
/// Automatic Control). Angles and turns are about the axes of the body, which lie near those of the wind.
#[allow(clippy::too_many_arguments)]
pub fn modes(s: &Slopes, w: &Weight, size: V3, rho: f64, v: f64, lift: f64, drag: f64, aspect: f64) -> Vec<Mode> {
    let l = linear(s, w, size, rho, v, lift, drag, aspect);
    long(l.long).into_iter().chain(wide(l.wide)).collect()
}

/// Small motions about level flight, x' = A x + B u, in m/s, rad and rad/s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Linear {
    /// The speed ahead, the speed down, the pitch rate and the pitch angle.
    pub long: [[f64; 4]; 4],
    /// The sideslip angle, the roll rate, the yaw rate and the roll angle.
    pub wide: [[f64; 4]; 4],
    /// For a radian of each control.
    pub elevator: [f64; 4],
    pub aileron: [f64; 4],
    pub rudder: [f64; 4],
}

#[allow(clippy::too_many_arguments)]
pub fn linear(s: &Slopes, w: &Weight, [area, chord, span]: V3, rho: f64, v: f64, lift: f64, drag: f64, aspect: f64) -> Linear {
    let press = 0.5 * rho * v * v * area;
    let [ix, iy, iz, ixz] = w.inertia;
    let k = press / (w.mass * v);
    let t = chord / (2. * v);
    let (xu, xw) = (-2. * drag * k, (lift - s.drag) * k);
    let (zu, zw) = (-2. * lift * k, -(s.lift + drag) * k);
    let mw = s.pitch * press * chord / (v * iy);
    let mq = s.nosing[1] * t * press * chord / iy;
    // The tail feels the wash of the wing a moment late.
    let late = mq / v * (2. * s.lift / (std::f64::consts::PI * aspect)).min(0.8);
    // Roll and yaw are coupled when the mass is not even from front to back.
    let d = ix * iz - ixz * ixz;
    let solve = |l: f64, n: f64| ((iz * l + ixz * n) / d, (ixz * l + ix * n) / d);
    let turn = span / (2. * v);
    let (y, l) = (press / (w.mass * v), press * span);
    let (lb, nb) = solve(s.side_wind[1] * l, s.side_wind[2] * l);
    let (lp, np) = solve(s.rolling[1] * turn * l, s.rolling[2] * turn * l);
    let (lr, nr) = solve(s.yawing[1] * turn * l, s.yawing[2] * turn * l);
    let (la, na) = solve(s.aileron[0] * l, s.aileron[1] * l);
    let (ld, nd) = solve(s.rudder[0] * l, s.rudder[1] * l);
    let down = -s.elevator[0] * press / w.mass;
    Linear {
        long: [[xu, xw, 0., -G], [zu, zw, v, 0.], [late * zu, mw + late * zw, mq + late * v, 0.], [0., 0., 1., 0.]],
        wide: [[s.side_wind[0] * y, s.rolling[0] * turn * y, s.yawing[0] * turn * y - 1., G / v], [lb, lp, lr, 0.], [nb, np, nr, 0.], [0., 1., 0., 0.]],
        elevator: [0., down, s.elevator[1] * press * chord / iy + late * down, 0.],
        aileron: [0., la, na, 0.],
        rudder: [0., ld, nd, 0.],
    }
}

fn long(a: [[f64; 4]; 4]) -> Vec<Mode> {
    let roots = roots(a);
    let mut pairs: Vec<(f64, f64)> = roots.iter().copied().filter(|r| r.1 > 1e-6).collect();
    pairs.sort_by(|a, b| b.0.hypot(b.1).total_cmp(&a.0.hypot(a.1)));
    let single: Vec<f64> = roots.iter().filter(|r| r.1.abs() <= 1e-6).map(|r| r.0).collect();
    match pairs.as_slice() {
        [a, b] => vec![Mode { name: NOD, real: a.0, turns: a.1 }, Mode { name: WAVE, real: b.0, turns: b.1 }],
        [a] if single.iter().all(|r| *r < 0.) => vec![Mode { name: if a.0.hypot(a.1) > single.iter().fold(0., |m: f64, r| m.max(r.abs())) { NOD } else { WAVE }, real: a.0, turns: a.1 }],
        _ => single.iter().filter(|r| **r > 0.).map(|r| Mode { name: DIVERGES, real: *r, turns: 0. }).collect(),
    }
}

fn wide(a: [[f64; 4]; 4]) -> Vec<Mode> {
    let r = roots(a);
    let mut out: Vec<Mode> = r.iter().filter(|r| r.1 > 1e-6).map(|r| Mode { name: DUTCH, real: r.0, turns: r.1 }).collect();
    let mut single: Vec<f64> = r.iter().filter(|r| r.1.abs() <= 1e-6).map(|r| r.0).collect();
    single.sort_by(|a, b| b.abs().total_cmp(&a.abs()));
    if let [a, b] = single.as_slice() {
        out.extend([Mode { name: ROLL, real: *a, turns: 0. }, Mode { name: SPIRAL, real: *b, turns: 0. }]);
    }
    out
}

/// The eigenvalues of a small matrix: its polynomial by Faddeev and LeVerrier, and the roots of that all at once by
/// Durand and Kerner.
fn roots(a: [[f64; 4]; 4]) -> Vec<(f64, f64)> {
    let times = |x: &[[f64; 4]; 4], y: &[[f64; 4]; 4]| -> [[f64; 4]; 4] { std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| x[i][k] * y[k][j]).sum())) };
    let mut c = [1., 0., 0., 0., 0.];
    let mut m: [[f64; 4]; 4] = std::array::from_fn(|i| std::array::from_fn(|j| f64::from(i == j)));
    for k in 1..=4 {
        let am = times(&a, &m);
        c[k] = -(0..4).map(|i| am[i][i]).sum::<f64>() / k as f64;
        m = std::array::from_fn(|i| std::array::from_fn(|j| am[i][j] + if i == j { c[k] } else { 0. }));
    }
    type C = (f64, f64);
    let mul = |a: C, b: C| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let div = |a: C, b: C| { let d = b.0 * b.0 + b.1 * b.1; ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d) };
    let size = c[1..].iter().enumerate().map(|(i, v)| v.abs().powf(1. / (i + 1) as f64)).fold(1e-9, f64::max);
    let mut r: Vec<C> = (0..4).map(|i| { let t = 0.4 + i as f64 * std::f64::consts::FRAC_PI_2; (size * t.cos(), size * t.sin()) }).collect();
    for _ in 0..400 {
        let mut far: f64 = 0.;
        for i in 0..4 {
            let mut p = (1., 0.);
            for k in &c[1..] {
                p = mul(p, r[i]);
                p.0 += k;
            }
            let mut q = (1., 0.);
            for j in (0..4).filter(|j| *j != i) {
                q = mul(q, (r[i].0 - r[j].0, r[i].1 - r[j].1));
            }
            let d = div(p, q);
            if d.0.is_finite() && d.1.is_finite() {
                r[i] = (r[i].0 - d.0, r[i].1 - d.1);
                far = far.max(d.0.hypot(d.1));
            }
        }
        if far < 1e-13 * size {
            break;
        }
    }
    r.iter_mut().filter(|x| x.1.abs() < 1e-7 * size).for_each(|x| x.1 = 0.);
    r
}

#[cfg(test)]
mod tests {
    use super::super::doc::FIRST;
    use super::*;

    /// The general aviation aircraft that Nelson works out in his book, with his numbers in pounds, slugs and feet, and
    /// the roots he gives for it.
    #[test]
    fn the_motions_are_those_in_the_textbook() {
        let s = Slopes { lift: 4.44, drag: 0.33, pitch: -0.683, side_wind: [-0.564, -0.074, 0.071], nosing: [3.8, -9.96], rolling: [0., -0.41, -0.0575], yawing: [0., 0.107, -0.125], ..Slopes::default() };
        let (slug, ft) = (14.593903, 0.3048);
        let w = Weight { mass: 2750. * 0.45359237, at: [0.; 3], inertia: [1048. * slug * ft * ft, 3000. * slug * ft * ft, 3530. * slug * ft * ft, 0.] };
        let v = modes(&s, &w, [184. * ft * ft, 5.7 * ft, 33.4 * ft], 1.225, 176. * ft, 0.41, 0.05, 33.4 * 33.4 / 184.);
        let get = |n: &str| v.iter().find(|m| m.name == n).copied().unwrap_or_else(|| panic!("{n}: {v:?}"));
        let near = |n: &str, real: f64, turns: f64, tol: f64| { let m = get(n); assert!((m.real - real).abs() < tol && (m.turns - turns).abs() < tol, "{m:?}"); };
        near(NOD, -2.51, 2.59, 0.12);
        near(WAVE, -0.017, 0.213, 0.006);
        near(ROLL, -8.435, 0., 0.1);
        near(SPIRAL, -0.00877, 0., 0.003);
        near(DUTCH, -0.487, 2.335, 0.03);
    }

    /// The same aircraft, with the elevator (0.355 and -0.923), aileron (-0.134) and rudder (-0.072) that the book gives it.
    /// The numbers were worked apart from this code, in Python, from the definitions of the derivatives.
    #[test]
    fn the_matrices_are_those_worked_apart() {
        let s = Slopes { lift: 4.44, drag: 0.33, pitch: -0.683, side_wind: [-0.564, -0.074, 0.071], nosing: [3.8, -9.96], rolling: [0., -0.41, -0.0575], yawing: [0., 0.107, -0.125], elevator: [0.355, -0.923], aileron: [-0.134, 0.], rudder: [0., -0.072] };
        let (slug, ft) = (14.593903, 0.3048);
        let w = Weight { mass: 2750. * 0.45359237, at: [0.; 3], inertia: [1048. * slug * ft * ft, 3000. * slug * ft * ft, 3530. * slug * ft * ft, 0.] };
        let l = linear(&s, &w, [184. * ft * ft, 5.7 * ft, 33.4 * ft], 1.225, 176. * ft, 0.41, 0.05, 33.4 * 33.4 / 184.);
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-3 * (1. + b.abs()), "{a} and not {b}: {l:?}");
        near(l.long[1][1], -2.02176);
        near(l.long[2][1], -0.127387);
        near(l.long[2][2], -3.043449);
        near(l.elevator[1], -8.575097);
        near(l.elevator[2], -11.724256);
        near(l.aileron[1], -28.927618);
        near(l.rudder[2], -4.614524);
    }

    fn first() -> (Plane, Study) {
        let p = Plane::read(FIRST).unwrap();
        let s = Study::new(&p, &mut Foils::default()).unwrap();
        (p, s)
    }

    #[test]
    fn the_first_aircraft_flies() {
        let (p, s) = first();
        assert!(s.checks.iter().all(|c| c.grade != Grade::Stop), "{:#?}", s.checks);
        let sum: f64 = p.items.iter().map(|i| i.mass).sum::<f64>() + p.surfaces.iter().map(|s| s.mass).sum::<f64>() + 420.;
        assert!((s.weight.mass - sum / 1e3).abs() < 1e-9);
        assert!((0.05..0.25).contains(&s.margin()), "{}", s.margin());
        assert!((1.1..1.5).contains(&s.most_lift) && (7.0..13.0).contains(&s.stall), "{} {}", s.most_lift, s.stall);
        assert!((9.0..20.0).contains(&s.furthest.glide()), "{:?}", s.furthest);
        assert!(s.longest.speed <= s.furthest.speed && s.stall < s.longest.speed);
        // In steady flight the lift is the weight and the drag is the push.
        let (rho, _) = p.day.air();
        let q = 0.5 * rho * s.cruise.speed.powi(2) * s.area;
        assert!((q * s.cruise.lift - s.weight.mass * G).abs() < 1e-6 && (q * s.cruise.drag - s.cruise.force).abs() < 1e-9);
        assert_eq!(s.modes.len(), 5, "{:?}", s.modes);
    }

    #[test]
    fn moving_the_battery_moves_the_balance_and_not_the_neutral_point() {
        let (mut p, a) = first();
        p.items[0].at[0] += 150.;
        let b = Study::new(&p, &mut Foils::default()).unwrap();
        assert!((b.weight.at[0] - a.weight.at[0] - 0.15 * 0.56 / a.weight.mass).abs() < 1e-9);
        assert!((a.neutral - b.neutral).abs() < 0.006, "{} {}", a.neutral, b.neutral);
        assert!(b.margin() < a.margin());
        p.items[0].at[0] += 600.;
        let c = Study::new(&p, &mut Foils::default()).unwrap();
        assert!(c.margin() < 0. && c.checks[0].grade == Grade::Stop, "{:#?}", c.checks);
    }

    #[test]
    fn an_aircraft_is_the_same_on_both_sides() {
        let (_, s) = first();
        // Nothing sideways in steady flight, and aileron to the right rolls it to the right.
        assert!(s.slopes.aileron[0] > 0.1, "{:?}", s.slopes);
        assert!(s.slopes.rudder[1] > 0.01 && s.slopes.elevator[1] < -0.3, "{:?}", s.slopes);
        assert!(s.slopes.side_wind[2] > 0.02 && s.slopes.side_wind[1] < 0., "{:?}", s.slopes);
        assert!(s.slopes.rolling[1] < -0.3 && s.slopes.nosing[1] < -3. && s.slopes.yawing[2] < 0., "{:?}", s.slopes);
    }

    #[test]
    fn airfoils_do_not_reach_out_of_the_folder() {
        let mut f = Foils { dir: Some(std::env::temp_dir()), ..Foils::default() };
        for n in ["../secret", "/etc/passwd", "clarky"] {
            assert!(f.get(n).is_err(), "{n}");
        }
    }
}
