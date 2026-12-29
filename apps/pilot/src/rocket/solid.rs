//! The rocket in three dimensions: every part with its real size, lying with its tip at the left as it is drawn.

use std::f32::consts::TAU;

use quarter_solid::Model;
use quarter_solid::make::{sheet, tube, turn};

use super::motor::Motor;
use super::shape::{Form, Part, Rocket};

/// The name of the body that is the motor, and not a part.
pub const MOTOR: &str = "Motor";

const NOSE: [u8; 3] = [66, 133, 244];
const TUBE: [u8; 3] = [222, 226, 234];
const FINS: [u8; 3] = [46, 98, 196];
const INSIDE: [u8; 3] = [196, 178, 148];
const CHUTE: [u8; 3] = [224, 98, 84];
const WEIGHT: [u8; 3] = [232, 178, 72];
const ENGINE: [u8; 3] = [208, 82, 42];

/// The model, and for each body the part it is, or none for the motor. `size` gives a size of a part from its file,
/// in metres, by the name it has there.
pub fn model(r: &Rocket, m: &Motor, size: impl Fn(&Part, &str) -> Option<f64>) -> (Model, Vec<Option<usize>>) {
    const ROUND: usize = 72;
    let mm = |x: f64| (x * 1e3) as f32;
    let (mut out, mut of) = (Model::default(), vec![]);
    // How wide it is inside at a spot, for parts that only say that they fill it.
    let room = |x: f64| r.parts.iter().filter(|p| matches!(p.form, Form::Cone { .. } | Form::Tube { .. }) && x >= p.at - 1e-6 && x <= p.at + p.length + 1e-6).map(|p| p.form.radius((x - p.at) / p.length.max(1e-9), p.length) - size(p, "thickness").unwrap_or(4e-4)).fold(0., f64::max);
    for (i, p) in r.parts.iter().enumerate() {
        let (from, to) = (mm(p.at), mm(p.at + p.length));
        let wall = mm(size(p, "thickness").unwrap_or(4e-4)).max(0.15);
        let mut add = |colour: [u8; 3], (points, faces): (Vec<[f32; 3]>, Vec<[u32; 3]>)| out.push(p.name.clone(), Some(colour), &points, &faces);
        match &p.form {
            Form::Cone { front, back, .. } => {
                let n = 48;
                let outside: Vec<(f32, f32)> = (0..=n).map(|k| { let x = k as f64 / n as f64; (from + (to - from) * x as f32, mm(p.form.radius(x, p.length))) }).collect();
                let mut all = outside.clone();
                if size(p, "thickness").is_some() && wall < mm(front.max(*back)) * 0.9 {
                    let inner: Vec<(f32, f32)> = outside.iter().map(|&(x, r)| (x, r - wall)).filter(|p| p.1 > 0.05).collect();
                    let tip = inner.first().map_or(to, |p| p.0);
                    all.extend(inner.iter().rev());
                    if *front == 0. {
                        all.push((tip, 0.));
                    }
                } else {
                    all.push((to, 0.));
                    if *front > 0. {
                        all.push((from, 0.));
                    }
                }
                add(NOSE, turn(&all, ROUND));
            }
            Form::Tube { radius } => add(TUBE, tube(from, to, mm(*radius), (mm(*radius) - wall).max(0.), ROUND)),
            Form::Fins { count, root, tip, span, sweep, thickness, body, .. } => {
                let shape = [(from, 0.), (from + mm(*root), 0.), (from + mm(sweep + tip), mm(*span)), (from + mm(*sweep), mm(*span))];
                let (mut points, mut faces) = (vec![], vec![]);
                for k in 0..*count {
                    let (s, c) = (k as f32 / *count as f32 * TAU + TAU / 4.).sin_cos();
                    // A little into the body, so there is no slit between them.
                    let b = mm(*body) - 0.2;
                    let (p, f) = sheet(&shape, &[], [0., c * b, s * b], [1., 0., 0.], [0., c, s], mm(*thickness).max(0.2));
                    let at = points.len() as u32;
                    points.extend(p);
                    faces.extend(f.iter().map(|f| f.map(|i| i + at)));
                }
                add(FINS, (points, faces));
            }
            Form::Lug { .. } => {
                let (outer, b) = (mm(size(p, "outerradius").or_else(|| size(p, "radius")).unwrap_or(2.2e-3)), mm(room(p.at + p.length / 2.)));
                let (mut points, faces) = tube(from, to.max(from + 1.), outer, (outer - wall).max(0.), 24);
                points.iter_mut().for_each(|q| q[2] += b + outer + wall);
                add(TUBE, (points, faces));
            }
            Form::Inside | Form::Chute { .. } => {
                let fits = room(p.at + p.length / 2.).max(1e-3);
                let outer = mm(size(p, "outerradius").or_else(|| size(p, "packedradius")).filter(|r| *r > 0. && *r <= fits * 1.05).unwrap_or(fits * if p.kind == "parachute" { 0.8 } else { 1. }).min(fits));
                let hollow = matches!(p.kind, "inner tube" | "coupler" | "ring" | "centering ring");
                let inner = if hollow { size(p, "innerradius").map_or(outer - wall, mm).clamp(0., outer - 0.1) } else { 0. };
                let colour = match p.kind { "parachute" | "streamer" => CHUTE, "weight" => WEIGHT, _ => INSIDE };
                add(colour, tube(from, to.max(from + 1.), outer, inner, 48));
            }
        }
        of.push(Some(i));
    }
    if let Some((_, back, _)) = r.mount {
        let (a, b, wide) = (mm(back - m.length), mm(back), mm(m.diameter / 2.));
        let (points, faces) = turn(&[(a, 0.), (a, wide), (b, wide), (b, wide * 0.45), (b - wide * 0.8, 0.)], 48);
        out.push(MOTOR, Some(ENGINE), &points, &faces);
        of.push(None);
    }
    (out, of)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rocket::{motor, ork};
    use quarter_solid::Shape;

}
