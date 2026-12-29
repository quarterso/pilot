//! Lift of wings, tails and fins together: a vortex lattice. Every surface is cut into small panels with a horseshoe
//! vortex each, strong enough that no air goes through the middle line of the section. Air without friction, slow
//! enough not to be pressed together, and no flow torn off.
//!
//! Axes: x to the back, y to the right, z up. Speeds are in parts of the flight speed, and the air has density 1.

pub type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn mix(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

/// A place along a surface where its shape is given.
#[derive(Debug, Clone)]
pub struct Edge {
    pub nose: V3,
    pub chord: f64,
    /// Radians, nose up.
    pub twist: f64,
    /// The slope of the middle line of its section at the middle of each tenth of the chord.
    pub slopes: [f64; 10],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flap {
    /// The moving part of the chord.
    pub part: f64,
    /// Where it begins and ends, as parts of the way from the first edge to the last.
    pub from: f64,
    pub to: f64,
    /// How far it turns, trailing edge down, for a radian of elevator, of aileron and of rudder.
    pub gain: V3,
}

/// One surface, or one half of it, from its root to its tip.
#[derive(Debug, Clone)]
pub struct Sheet {
    /// Halves of one surface have the same number.
    pub surface: usize,
    pub edges: Vec<Edge>,
    pub flap: Option<Flap>,
    /// Panels from end to end, and from front to back.
    pub across: usize,
    pub along: usize,
    /// The left half: its vortices have to run the other way, from the tip to the root.
    pub left: bool,
}

#[derive(Debug, Clone)]
struct Panel {
    /// The ends of its vortex, its middle, and where no air may pass.
    a: V3,
    b: V3,
    mid: V3,
    check: V3,
    /// Straight up from it without any turning, and to the back.
    up: V3,
    back: V3,
    /// How it is turned: twist, less the slope of the middle line.
    turn: f64,
    /// And how the elevator, the aileron and the rudder turn it.
    gain: V3,
    surface: usize,
    width: f64,
}

#[derive(Debug, Clone)]
pub struct Strip {
    pub surface: usize,
    /// The middle of its quarter line.
    pub at: V3,
    pub chord: f64,
    pub width: f64,
    /// From 0 at the first edge of its sheet to 1 at the last.
    pub way: f64,
    a: V3,
    b: V3,
    first: usize,
    count: usize,
}

/// How the aircraft moves through the air.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    /// Radians: nose up, and the wind from the right.
    pub alpha: f64,
    pub beta: f64,
    /// Turning about the middle of mass: right wing down, nose up, nose right. Radians for the time in which it flies
    /// half its span, half its mean chord, half its span.
    pub rates: V3,
    /// Elevator, aileron and rudder in radians.
    pub controls: V3,
}

/// Forces and moments as parts of the dynamic pressure and the sizes of the aircraft.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loads {
    pub lift: f64,
    /// Only what lift costs.
    pub drag: f64,
    pub side: f64,
    /// Right wing down, nose up, nose right, about the middle of mass.
    pub roll: f64,
    pub pitch: f64,
    pub yaw: f64,
    /// The lift of each strip for its own chord.
    pub strips: Vec<f64>,
    /// The lift of each surface, as a part of the whole.
    pub surfaces: Vec<f64>,
}

pub struct Lattice {
    panels: Vec<Panel>,
    pub strips: Vec<Strip>,
    /// The influences, taken apart to solve them often, and the order of the rows.
    lu: Vec<f64>,
    order: Vec<usize>,
    /// What each vortex does at the middle of each other one.
    at_mid: Vec<[f32; 3]>,
    pub area: f64,
    pub chord: f64,
    pub span: f64,
    pub cg: V3,
    surfaces: usize,
}

/// What a horseshoe vortex of strength 1 does at a point. Its legs go straight to the back. `core` keeps the wake of
/// one surface from doing endless things to another that flies through it.
fn horseshoe(p: V3, a: V3, b: V3, core: f64) -> V3 {
    let (a, b) = (sub(p, a), sub(p, b));
    let (la, lb) = (dot(a, a).sqrt(), dot(b, b).sqrt());
    let mut v = [0.; 3];
    let (c, d) = (cross(a, b), la * lb + dot(a, b));
    // On the line of the vortex itself it does nothing.
    let long = { let l = sub(a, b); dot(l, l) };
    if d > 1e-9 * la * lb && dot(c, c) > 1e-18 * long * long {
        v = scale(c, (1. / la + 1. / lb) / d);
    }
    let leg = |r: V3, l: f64| {
        // (r × x) / (l − r·x) / l, with l − r·x written so that it stays exact far behind.
        let off = r[1] * r[1] + r[2] * r[2];
        if off + core * core < 1e-18 * long { return [0.; 3] }
        scale([0., r[2], -r[1]], (l + r[0]) / (off + core * core) / l)
    };
    let (x, y) = (leg(a, la), leg(b, lb));
    scale(add(v, sub(x, y)), 1. / (4. * std::f64::consts::PI))
}

impl Lattice {
    pub fn new(sheets: &[Sheet], area: f64, chord: f64, span: f64, cg: V3) -> Result<Lattice, String> {
        let (mut panels, mut strips) = (vec![], vec![]);
        for s in sheets {
            // How far along each edge is, across the flow.
            let mut way = vec![0.];
            for w in s.edges.windows(2) {
                let d = sub(w[1].nose, w[0].nose);
                way.push(way[way.len() - 1] + d[1].hypot(d[2]));
            }
            let whole = *way.last().unwrap_or(&0.);
            if !(whole > 0.) || s.edges.iter().any(|e| !(e.chord >= 0.)) {
                return Err("a surface has no size".into());
            }
            // Cuts at every edge and at the ends of the flap, so that nothing is smeared over them.
            let mut cuts: Vec<f64> = way.iter().map(|w| w / whole).collect();
            cuts.extend(s.flap.iter().flat_map(|f| [f.from, f.to]).filter(|x| *x > 0.005 && *x < 0.995));
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 5e-3);
            let mut ends = vec![0.];
            let free = |x: f64| (std::f64::consts::FRAC_PI_2 * x).sin();
            for w in cuts.windows(2) {
                let n = ((w[1] - w[0]) * s.across as f64).round().max(1.) as usize;
                for i in 1..=n {
                    // The last piece gets finer towards the free end.
                    let t = i as f64 / n as f64;
                    ends.push(w[0] + (w[1] - w[0]) * if w[1] > 0.999 && n > 2 { free(t) } else { t });
                }
            }
            let at = |x: f64| {
                let w = x * whole;
                let i = way.partition_point(|v| *v < w).clamp(1, way.len() - 1);
                let t = ((w - way[i - 1]) / (way[i] - way[i - 1]).max(1e-12)).clamp(0., 1.);
                let (a, b) = (&s.edges[i - 1], &s.edges[i]);
                (mix(a.nose, b.nose, t), a.chord + (b.chord - a.chord) * t, a.twist + (b.twist - a.twist) * t, std::array::from_fn::<f64, 10, _>(|k| a.slopes[k] + (b.slopes[k] - a.slopes[k]) * t))
            };
            for w in ends.windows(2) {
                let (p, q, m) = (at(w[0]), at(w[1]), at((w[0] + w[1]) / 2.));
                let (p, q) = if s.left { (q, p) } else { (p, q) };
                let across = sub(q.0, p.0);
                let wide = across[1].hypot(across[2]);
                if wide < 1e-9 || p.1 + q.1 < 1e-9 {
                    continue;
                }
                // Up and across, as seen from the front.
                let (side, up) = ([0., across[1] / wide, across[2] / wide], [0., -across[2] / wide, across[1] / wide]);
                let up = if dot(cross([1., 0., 0.], side), up) > 0. { up } else { scale(up, -1.) };
                let first = panels.len();
                for k in 0..s.along {
                    let x = |part: f64| (k as f64 + part) / s.along as f64;
                    let back = |e: &(V3, f64, f64, [f64; 10]), part: f64| add(e.0, [e.1 * part, 0., 0.]);
                    let (a, b) = (back(&p, x(0.25)), back(&q, x(0.25)));
                    let share = s.flap.filter(|f| m_in(w, f)).map_or(0., |f| ((x(1.) - (1. - f.part)) * s.along as f64).clamp(0., 1.));
                    let slope = { let i = (x(0.75) * 10. - 0.5).clamp(0., 9.); let j = (i as usize).min(8); m.3[j] + (m.3[j + 1] - m.3[j]) * (i - j as f64) };
                    panels.push(Panel { a, b, mid: mix(a, b, 0.5), check: back(&m, x(0.75)), up, back: [1., 0., 0.], turn: m.2 - slope.atan(), gain: s.flap.map_or([0.; 3], |f| scale(f.gain, share)), surface: s.surface, width: wide });
                }
                strips.push(Strip { surface: s.surface, at: back_of(&m), chord: m.1, width: wide, way: (w[0] + w[1]) / 2., a: p.0, b: q.0, first, count: s.along });
            }
        }
        let n = panels.len();
        if n == 0 || n > 1500 {
            return Err(format!("{n} panels are too many to calculate"));
        }
        let core = |i: &Panel, j: &Panel| if i.surface == j.surface { 0. } else { 0.3 * j.width };
        let mut lu = vec![0.; n * n];
        let mut at_mid = vec![[0f32; 3]; n * n];
        // The influences are worked out with the surfaces turned as they stand, and the controls in the middle.
        for (i, p) in panels.iter().enumerate() {
            let up = normal(p, [0.; 3]);
            for (j, q) in panels.iter().enumerate() {
                lu[i * n + j] = dot(horseshoe(p.check, q.a, q.b, core(p, q)), up);
                at_mid[i * n + j] = horseshoe(p.mid, q.a, q.b, core(p, q)).map(|v| v as f32);
            }
        }
        let order = apart(&mut lu, n).ok_or("two panels are in the same position")?;
        let surfaces = sheets.iter().map(|s| s.surface + 1).max().unwrap_or(0);
        Ok(Lattice { panels, strips, lu, order, at_mid, area, chord, span, cg, surfaces })
    }

    pub fn panels(&self) -> usize {
        self.panels.len()
    }

    pub fn loads(&self, s: &State) -> Loads {
        let n = self.panels.len();
        let wind = [s.alpha.cos() * s.beta.cos(), -s.beta.sin(), s.alpha.sin() * s.beta.cos()];
        let spin = [-s.rates[0] * 2. / self.span, s.rates[1] * 2. / self.chord, -s.rates[2] * 2. / self.span];
        let flow = |p: V3| sub(wind, cross(spin, sub(p, self.cg)));
        let mut g: Vec<f64> = self.panels.iter().map(|p| -dot(flow(p.check), normal(p, s.controls))).collect();
        solve(&self.lu, &self.order, n, &mut g);
        let (mut force, mut turn, mut per) = ([0.; 3], [0.; 3], vec![0.; self.surfaces]);
        let lifts = [-s.alpha.sin(), 0., s.alpha.cos()];
        for (i, p) in self.panels.iter().enumerate() {
            let mut v = [0.; 3];
            for (w, g) in self.at_mid[i * n..(i + 1) * n].iter().zip(&g) {
                v[0] += f64::from(w[0]) * g;
                v[1] += f64::from(w[1]) * g;
                v[2] += f64::from(w[2]) * g;
            }
            let f = scale(cross(add(flow(p.mid), v), sub(p.b, p.a)), g[i]);
            force = add(force, f);
            turn = add(turn, cross(sub(p.mid, self.cg), f));
            per[p.surface] += dot(f, lifts) * 2. / self.area;
        }
        let sums: Vec<f64> = self.strips.iter().map(|s| g[s.first..s.first + s.count].iter().sum()).collect();
        let k = 2. / self.area;
        Loads {
            lift: dot(force, lifts) * k,
            drag: self.wake(&sums) * k,
            side: force[1] * k,
            roll: -turn[0] * k / self.span,
            pitch: turn[1] * k / self.chord,
            yaw: -turn[2] * k / self.span,
            strips: self.strips.iter().zip(&sums).map(|(s, g)| 2. * g / s.chord.max(1e-9)).collect(),
            surfaces: per,
        }
    }

    /// What the lift costs, read far behind, where only the wake is left. The near field is too coarse for this.
    fn wake(&self, sums: &[f64]) -> f64 {
        let mut drag = 0.;
        for (i, s) in self.strips.iter().enumerate() {
            let m = mix(s.a, s.b, 0.5);
            let mut v = [0.; 3];
            for (q, g) in self.strips.iter().zip(sums) {
                let core = if q.surface == s.surface { 0. } else { 0.3 * q.width };
                let one = |p: V3| { let (y, z) = (m[1] - p[1], m[2] - p[2]); let r = y * y + z * z + core * core; if r < 1e-18 { [0.; 3] } else { [0., z / r, -y / r] } };
                v = add(v, scale(sub(one(q.a), one(q.b)), g / (2. * std::f64::consts::PI)));
            }
            drag -= 0.5 * sums[i] * dot(v, cross([1., 0., 0.], sub(s.b, s.a)));
        }
        drag
    }
}

fn m_in(w: &[f64], f: &Flap) -> bool {
    let m = (w[0] + w[1]) / 2.;
    m > f.from && m < f.to
}

fn back_of(e: &(V3, f64, f64, [f64; 10])) -> V3 {
    add(e.0, [e.1 / 4., 0., 0.])
}

/// Straight away from a panel that is turned by its twist, its camber and its flap.
fn normal(p: &Panel, controls: V3) -> V3 {
    let (s, c) = (p.turn + dot(p.gain, controls)).sin_cos();
    add(scale(p.up, c), scale(p.back, s))
}

/// Takes a matrix apart in place, with the best row first each time.
fn apart(m: &mut [f64], n: usize) -> Option<Vec<usize>> {
    let mut order: Vec<usize> = (0..n).collect();
    for k in 0..n {
        let best = (k..n).max_by(|a, b| m[a * n + k].abs().total_cmp(&m[b * n + k].abs()))?;
        if m[best * n + k].abs() < 1e-12 {
            return None;
        }
        if best != k {
            (0..n).for_each(|j| m.swap(k * n + j, best * n + j));
            order.swap(k, best);
        }
        let (top, rest) = m.split_at_mut((k + 1) * n);
        let row = &top[k * n..];
        for r in rest.chunks_exact_mut(n) {
            let f = r[k] / row[k];
            r[k] = f;
            if f != 0. {
                r[k + 1..].iter_mut().zip(&row[k + 1..]).for_each(|(a, b)| *a -= f * b);
            }
        }
    }
    Some(order)
}

fn solve(lu: &[f64], order: &[usize], n: usize, b: &mut [f64]) {
    let mut x: Vec<f64> = order.iter().map(|i| b[*i]).collect();
    for i in 1..n {
        let s: f64 = lu[i * n..i * n + i].iter().zip(&x).map(|(a, b)| a * b).sum();
        x[i] -= s;
    }
    for i in (0..n).rev() {
        let s: f64 = lu[i * n + i + 1..(i + 1) * n].iter().zip(&x[i + 1..]).map(|(a, b)| a * b).sum();
        x[i] = (x[i] - s) / lu[i * n + i];
    }
    b.copy_from_slice(&x);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat wing from tip to tip, as two halves.
    fn wing(half: f64, root: f64, tip: f64, back: f64, across: usize, along: usize, cg: V3) -> Lattice {
        let e = |y: f64, x: f64, chord: f64| Edge { nose: [x, y, 0.], chord, twist: 0., slopes: [0.; 10] };
        let right = vec![e(0., 0., root), e(half, back, tip)];
        let left = vec![e(0., 0., root), e(-half, back, tip)];
        let sheet = |edges, left| Sheet { surface: 0, edges, flap: None, across, along, left };
        let (area, mean) = ((root + tip) * half, 2. / 3. * (root + tip - root * tip / (root + tip)));
        Lattice::new(&[sheet(left, true), sheet(right, false)], area, mean, 2. * half, cg).unwrap()
    }

    const A: f64 = 0.05;

    #[test]
    fn a_long_wing_lifts_like_the_theory_says() {
        // Aspect ratio 10, rectangular. Glauert's lifting line gives 4.93 a radian and 1.049 times the least drag.
        let l = wing(5., 1., 1., 0., 30, 6, [0.25, 0., 0.]);
        let f = l.loads(&State { alpha: A, ..State::default() });
        let slope = f.lift / A;
        assert!((4.6..5.0).contains(&slope), "{slope}");
        let e = f.lift * f.lift / (std::f64::consts::PI * 10. * f.drag);
        assert!((0.93..1.0).contains(&e), "{e}");
        // No side force and no turning out of a straight wing, and its lift sits a quarter back.
        assert!(f.side.abs() < 1e-9 && f.roll.abs() < 1e-9 && f.yaw.abs() < 1e-9, "{f:?}");
        assert!(f.pitch.abs() < 0.01 * f.lift, "{f:?}");
    }

    #[test]
    fn the_warren_12_wing_gives_its_published_numbers() {
        // The wing that lattice programs are held against: span and area 2.828, root 1.5, tip 0.5, its nose line
        // 53.54 degrees back. 2.743 of lift and -3.10 of moment about the nose of the root for a radian, with 1 as the
        // chord for the moment.
        let half = 2f64.sqrt();
        let mut l = wing(half, 1.5, 0.5, half * 53.54f64.to_radians().tan(), 40, 8, [0.; 3]);
        l.chord = 1.;
        let f = l.loads(&State { alpha: 0.01, ..State::default() });
        assert!((f.lift / 0.01 - 2.743).abs() < 0.04, "{}", f.lift / 0.01);
        assert!((f.pitch / 0.01 + 3.10).abs() < 0.05, "{}", f.pitch / 0.01);
    }

    #[test]
    fn turning_pushes_back_and_flaps_lift() {
        let l = wing(5., 1., 1., 0., 24, 4, [0.25, 0., 0.]);
        // Rolling right makes the right wing lift more. The theory of a strip would say -6.28/12·... ; about -0.5.
        let f = l.loads(&State { rates: [0.05, 0., 0.], ..State::default() });
        assert!((-0.6..-0.35).contains(&(f.roll / 0.05)), "{}", f.roll / 0.05);
        // Wind from the side does nothing much to a flat straight wing without lift.
        let f = l.loads(&State { beta: 0.1, ..State::default() });
        assert!(f.lift.abs() < 1e-9 && f.roll.abs() < 1e-9);
        let e = |y: f64| Edge { nose: [0., y, 0.], chord: 1., twist: 0., slopes: [0.; 10] };
        let flap = Flap { part: 0.25, from: 0., to: 1., gain: [1., 0., 0.] };
        let s = Sheet { surface: 0, edges: vec![e(-50.), e(50.)], flap: Some(flap), across: 60, along: 8, left: false };
        let l = Lattice::new(&[s], 100., 1., 100., [0.25, 0., 0.]).unwrap();
        // Thin wing theory for a flap of a quarter: 0.609 of what turning the whole wing does. Eight panels along the
        // chord come 5 % below it, and air with friction does too.
        let (one, all) = (l.loads(&State { controls: [0.02, 0., 0.], ..State::default() }).lift, l.loads(&State { alpha: 0.02, ..State::default() }).lift);
        assert!((one / all - 0.609).abs() < 0.035, "{}", one / all);
        assert!((all / 0.02 - 6.1).abs() < 0.15, "{}", all / 0.02);
    }

    #[test]
    fn a_bent_section_lifts_at_no_angle_as_thin_wing_theory_says() {
        use crate::plane::foil::Foil;
        // The angle at which each gives no lift, from Glauert's integral over its middle line.
        for (name, none) in [("2412", -2.077), ("4412", -4.153), ("23012", -1.1)] {
            let f = Foil::naca(name).unwrap();
            let e = |y: f64| Edge { nose: [0., y, 0.], chord: 1., twist: 0., slopes: std::array::from_fn(|k| f.slope((k as f64 + 0.5) / 10.)) };
            let l = Lattice::new(&[Sheet { surface: 0, edges: vec![e(-50.), e(50.)], flap: None, across: 60, along: 5, left: false }], 100., 1., 100., [0.25, 0., 0.]).unwrap();
            let (a, b) = (l.loads(&State::default()).lift, l.loads(&State { alpha: 0.02, ..State::default() }).lift);
            let at = -(a / ((b - a) / 0.02)).to_degrees();
            assert!((at - none).abs() < 0.12, "{name}: {at}");
        }
    }

    #[test]
    fn a_wing_with_its_tips_up_rolls_out_of_the_wind() {
        let e = |y: f64| Edge { nose: [0., y, y.abs() * 0.1], chord: 1., twist: 0., slopes: [0.; 10] };
        let s = Sheet { surface: 0, edges: vec![e(-5.), e(0.), e(5.)], flap: None, across: 40, along: 4, left: false };
        let l = Lattice::new(&[s], 10., 1., 10., [0.25, 0., 0.]).unwrap();
        let f = l.loads(&State { alpha: 0.05, beta: 0.05, ..State::default() });
        // Wind from the right lifts the right wing, so it rolls to the left.
        assert!(f.roll < -0.001, "{}", f.roll);
    }
}
