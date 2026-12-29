//! The aircraft in three dimensions: its surfaces with their real sections, its body, and what is in it. Two models:
//! what is solid, and the body, which is seen through.

use quarter_solid::Model;

use super::doc::{Moves, Pick, Plane, Sort, Surface};
use super::study::{Foils, Study};

const WING: [u8; 3] = [222, 226, 234];
const MOVING: [u8; 3] = [66, 133, 244];
const BODY: [u8; 3] = [150, 164, 190];
const ITEMS: [[u8; 3]; 5] = [[232, 178, 72], [208, 82, 42], [46, 140, 110], [150, 92, 170], [90, 110, 140]];
const BALANCE: [u8; 3] = [66, 133, 244];
const NEUTRAL: [u8; 3] = [207, 46, 72];

type Loop = Vec<[f32; 3]>;
type Mesh = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// A closed skin over loops with the same number of points. Its ends are closed by going from side to side, which is
/// right for every loop that is as tall as it is wide, or flat like a wing.
fn skin(loops: &[Loop]) -> Mesh {
    let n = loops.first().map_or(0, Vec::len);
    let points: Vec<[f32; 3]> = loops.iter().flatten().copied().collect();
    let mut faces = vec![];
    let at = |l: usize, i: usize| (l * n + i % n) as u32;
    for l in 0..loops.len() - 1 {
        for i in 0..n {
            faces.extend([[at(l, i), at(l + 1, i), at(l + 1, i + 1)], [at(l, i), at(l + 1, i + 1), at(l, i + 1)]]);
        }
    }
    for (l, turn) in [(0, false), (loops.len() - 1, true)] {
        for i in 0..(n - 1) / 2 {
            let (a, b, c, d) = (at(l, i), at(l, i + 1), at(l, n - 1 - i), at(l, n - 2 - i));
            let mut two = vec![[a, b, c], [b, d, c]];
            two.retain(|f| f[0] != f[1] && f[1] != f[2] && f[0] != f[2]);
            if turn {
                two.iter_mut().for_each(|f| f.swap(0, 1));
            }
            faces.extend(two);
        }
    }
    // Seen from outside all faces go the same way around. Which way that is depends on how the loops were given.
    let vol: f64 = faces.iter().map(|f| { let [a, b, c] = f.map(|i| points[i as usize].map(f64::from)); a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]) }).sum();
    if vol < 0. {
        faces.iter_mut().for_each(|f| f.swap(0, 1));
    }
    (points, faces)
}

/// One section of a surface, between two parts of its chord. `side` is -1 for the left.
fn section(s: &Surface, way: f64, part: (f64, f64), side: f64, foils: &mut Foils) -> Option<Loop> {
    const N: usize = 20;
    let i = ((way.floor() as usize).min(s.stations.len() - 2), way);
    let (a, b, t) = (&s.stations[i.0], &s.stations[i.0 + 1], (way - i.0 as f64).clamp(0., 1.));
    let m = |x: f64, y: f64| x + (y - x) * t;
    let (f, g) = (foils.get(&a.foil).ok()?, foils.get(&b.foil).ok()?);
    let (chord, turn) = (m(a.chord, b.chord), (s.set + m(a.twist, b.twist)).to_radians());
    let xs = |k: usize| part.0 + (part.1 - part.0) * (1. - (std::f64::consts::PI * k as f64 / N as f64).cos()) / 2.;
    let mut out = vec![];
    let mut put = |x: f64, top: bool| {
        let (p, q) = (f.0.at(x), g.0.at(x));
        // A little thickness where there is none, so that the skin closes.
        let thin = if x > 0.98 { 8e-4 } else { 0. };
        let h = if top { m(p.0, q.0) + thin } else { m(p.1, q.1) - thin };
        let (u, v) = ((x - 0.25) * chord, h * chord);
        let (u, v) = (u * turn.cos() + v * turn.sin() + 0.25 * chord, v * turn.cos() - u * turn.sin());
        let (along, lift) = (m(a.y, b.y), m(a.z, b.z));
        let p = if s.sort == Sort::Fin { [s.at[0] + m(a.x, b.x) + u, (s.at[1] + lift + v) * side, s.at[2] + along] } else { [s.at[0] + m(a.x, b.x) + u, (s.at[1] + along) * side, s.at[2] + lift + v] };
        out.push(p.map(|x| x as f32));
    };
    (0..=N).rev().for_each(|k| put(xs(k), true));
    (0..=N).for_each(|k| put(xs(k), false));
    Some(out)
}

/// A ball with a pin under it, to mark a point on the axis of the aircraft from above.
fn mark(x: f64, from: f64, to: f64, wide: f64) -> Mesh {
    let outline: Vec<(f32, f32)> = std::iter::once((from as f32, 0.)).chain([(from as f32, wide as f32 * 0.16), (to as f32 - wide as f32 * 0.98, wide as f32 * 0.16)]).chain((1..=12).map(|i| { let a = std::f32::consts::PI * (1. - i as f32 / 12.) + 0.17 * (1. - i as f32 / 12.) * -1.; (to as f32 + wide as f32 * a.cos(), (wide as f32 * a.sin()).max(0.)) })).collect();
    let (mut p, f) = quarter_solid::make::turn(&outline, 24);
    // It was turned about x; stand it up.
    p.iter_mut().for_each(|q| *q = [x as f32 - q[2], q[1], q[0]]);
    (p, f)
}

/// What is solid, with what each of its bodies is, and the body of the aircraft, which is seen through.
pub fn model(p: &Plane, s: Option<&Study>, foils: &mut Foils) -> (Model, Vec<Option<Pick>>, Model) {
    let (mut solid, mut of, mut ghost) = (Model::default(), vec![], Model::default());
    for (n, f) in p.surfaces.iter().enumerate() {
        let last = (f.stations.len() - 1) as f64;
        // How far each station is, as the control says where it begins.
        let long: Vec<f64> = f.stations.windows(2).scan(0., |a, w| { *a += (w[1].y - w[0].y).hypot(w[1].z - w[0].z); Some(*a) }).collect();
        let whole = *long.last().unwrap_or(&1.);
        let to_way = |t: f64| { let d = t * whole; let i = long.partition_point(|l| *l < d).min(long.len() - 1); let from = if i == 0 { 0. } else { long[i - 1] }; i as f64 + (d - from) / (long[i] - from).max(1e-9) };
        let control = f.control.as_ref().map(|c| (to_way(c.from), to_way(c.to), c.part));
        let sides: &[f64] = match f.sort { Sort::Fin if !f.pair => &[1.], _ => &[1., -1.] };
        // Every station, and where the control begins and ends.
        let mut cuts: Vec<f64> = (0..=last as usize).map(|i| i as f64).chain(control.iter().flat_map(|c| [c.0, c.1])).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let (mut fixed, mut moving): (Mesh, Mesh) = Default::default();
        let add = |to: &mut Mesh, loops: Vec<Loop>| {
            if loops.len() > 1 {
                let (p, f) = skin(&loops);
                let at = to.0.len() as u32;
                to.0.extend(p);
                to.1.extend(f.iter().map(|f| f.map(|i| i + at)));
            }
        };
        for side in sides {
            for w in cuts.windows(2) {
                let mid = (w[0] + w[1]) / 2.;
                let part = control.filter(|c| mid > c.0 && mid < c.1).map(|c| c.2);
                let mut pair = |part| w.iter().filter_map(|x| section(f, *x, part, *side, foils)).collect::<Vec<_>>();
                match part {
                    Some(c) => {
                        let (a, b) = (pair((0., 1. - c)), pair((1. - c + 0.006, 1.)));
                        add(&mut fixed, a);
                        add(&mut moving, b);
                    }
                    None => { let a = pair((0., 1.)); add(&mut fixed, a) }
                }
            }
        }
        solid.push(f.name.clone(), Some(WING), &fixed.0, &fixed.1);
        of.push(Some(Pick::Surface(n)));
        if !moving.0.is_empty() {
            solid.push(format!("{}, {}", f.name, match f.control.as_ref().map(|c| c.moves) { Some(Moves::Aileron) => "ailerons", Some(Moves::Rudder) => "rudder", Some(Moves::Elevon) => "elevons", _ => "elevator" }), Some(MOVING), &moving.0, &moving.1);
            of.push(Some(Pick::Control(n)));
        }
    }
    for (n, i) in p.items.iter().enumerate() {
        let [l, w, h] = i.size.map(|s| (s as f32).max(6.) / 2.);
        let at = i.at.map(|x| x as f32);
        let end = |x: f32| -> Loop { [(-w, -h), (w, -h), (w, h), (-w, h)].iter().map(|(y, z)| [at[0] + x, at[1] + y, at[2] + z]).collect() };
        let (points, faces) = skin(&[end(-l), end(l)]);
        solid.push(i.name.clone(), Some(ITEMS[n % ITEMS.len()]), &points, &faces);
        of.push(Some(Pick::Item(n)));
    }
    if let Some(b) = &p.body {
        // Round at the front, slim at the back.
        let wide = |t: f64| if t < 0.22 { (1. - (1. - t / 0.22).powi(2)).max(0.).sqrt().max(0.02) } else if t < 0.5 { 1. } else { 1. - 0.68 * ((t - 0.5) / 0.5).powf(1.5) };
        let loops: Vec<Loop> = (0..=40).map(|k| {
            let t = { let t = k as f64 / 40.; t * t * (0.4) + t * 0.6 };
            let r = wide(t);
            (0..40).map(|i| { let a = std::f64::consts::TAU * (i as f64 + 0.5) / 40.; [b.at[0] + b.length * t, b.at[1] + b.width / 2. * r * a.cos(), b.at[2] + b.height / 2. * r * a.sin()].map(|x| x as f32) }).collect()
        }).collect();
        let (points, faces) = skin(&loops);
        ghost.push("Body", Some(BODY), &points, &faces);
    }
    if let Some(s) = s {
        let top = p.surfaces.iter().filter(|s| s.sort == Sort::Wing).map(|s| s.at[2]).fold(0., f64::max);
        let r = s.span * 1e3 * 0.009;
        for (name, x, ink, up) in [("Balance", s.weight.at[0], BALANCE, 0.075), ("Neutral point", s.neutral, NEUTRAL, 0.075)] {
            let (points, faces) = mark(x * 1e3, top, top + s.span * 1e3 * up, r);
            solid.push(name, Some(ink), &points, &faces);
            of.push(None);
        }
    }
    (solid, of, ghost)
}

#[cfg(test)]
mod tests {
    use super::super::doc::FIRST;
    use super::*;
    use quarter_solid::Shape;

    #[test]
    fn every_part_of_the_aircraft_is_closed_and_has_its_size() {
        let p = Plane::read(FIRST).unwrap();
        let mut f = Foils::default();
        let s = Study::new(&p, &mut f).unwrap();
        let (m, of, g) = model(&p, Some(&s), &mut f);
        assert_eq!((m.bodies.len(), of.len()), (3 + 3 + 4 + 2, 12));
        let (m, g) = (Shape::new(m), Shape::new(g));
        assert_eq!((m.loose, g.loose), (0, 0));
        assert!((m.high[1] - 1000.).abs() < 0.5 && (m.low[1] + 1000.).abs() < 0.5, "{} {}", m.low[1], m.high[1]);
        assert!((g.low[0]).abs() < 0.5 && (g.high[0] - 1150.).abs() < 0.5);
        // A 12 % section is about 0.082 of its chord squared in area.
        let w = &p.surfaces[0];
        let one = section(w, 0., (0., 1.), 1., &mut f).unwrap();
        let area: f32 = one.iter().zip(one.iter().cycle().skip(1)).map(|(a, b)| (a[0] * b[2] - b[0] * a[2]) / 2.).sum();
        assert!((area.abs() / (240. * 240.) - 0.082).abs() < 0.003, "{}", area / 240. / 240.);
    }
}
