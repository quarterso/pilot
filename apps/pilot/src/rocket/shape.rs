//! The parts of a rocket. Lengths are in metres from the tip of the nose, masses in kilograms.

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Nose {
    Cone,
    Ogive,
    Ellipsoid,
    /// x to this power.
    Power(f64),
    Parabolic,
    Haack(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Square,
    Rounded,
    Airfoil,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// A nose, or a change of width: radius in front and behind.
    Cone { shape: Nose, front: f64, back: f64 },
    Tube { radius: f64 },
    Fins { count: u32, root: f64, tip: f64, span: f64, sweep: f64, thickness: f64, edge: Edge, body: f64 },
    /// Something small on the outside, such as a launch lug: how much of it stands against the wind, and its skin.
    Lug { front: f64, skin: f64 },
    /// Inside, so only its weight counts.
    Inside,
    Chute { diameter: f64, cd: f64, at: Deploy },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Deploy {
    Ejection,
    Apogee,
    /// On the way down, at this height.
    Height(f64),
    Never,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    /// What it is, in a word: "nose cone".
    pub kind: &'static str,
    pub at: f64,
    pub length: f64,
    pub mass: f64,
    /// Its centre of mass, from the tip.
    pub cg: f64,
    pub form: Form,
    /// How rough its skin is, in metres.
    pub rough: f64,
    /// Where it is in the file.
    pub node: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rocket {
    pub name: String,
    pub parts: Vec<Part>,
    /// Where the front and the back of the motor are, and how wide its place is.
    pub mount: Option<(f64, f64, f64)>,
    /// What this reader left out, in words.
    pub left_out: Vec<String>,
    pub shoulders: Vec<Shoulder>,
}

/// A shoulder of a nose or a transition, and the tube that it goes into.
#[derive(Debug, Clone, PartialEq)]
pub struct Shoulder {
    /// The name of the part that has it.
    pub of: String,
    pub radius: f64,
    pub tube: String,
    /// The radius of the tube inside.
    pub bore: f64,
}

/// What makes the flight that is worked out here another one than that of the rocket.
pub const STAGES: &str = "It has more than one stage. Simulated as one stage with one motor.";
pub const MOTORS: &str = "It has several motors. Only one is simulated.";
pub const BESIDE: &str = "Side boosters and pods are not supported.";
pub const TUBES: &str = "Tube fins are not supported.";
pub const FEW_FINS: &str = "It has fewer than three fins. The stability here is an average over the roll, and such a rocket is not stable in every direction.";
pub const AUTO_SIZE: &str = "The file gives a radius as automatic, without its number. Save the design again with a newer OpenRocket.";
pub const LATE_CHUTE: &str = "A parachute or streamer opens after a delay, on another event, or differently in one configuration. That is not simulated.";
const SHAPES: [&str; 7] = [STAGES, MOTORS, BESIDE, TUBES, FEW_FINS, AUTO_SIZE, LATE_CHUTE];
pub const OTHER_MOTOR: &str = "Its motor is not in the list: ";
pub const CUT_CURVE: &str = "The thrust curve of its motor in the file does not end at zero thrust, so it may be cut. Flown as it stands it has less impulse than the motor, so this flight cannot be trusted and is not checked.";

impl Rocket {
    /// Why the numbers are not those of this rocket. Nothing for what is only a little less exact.
    pub fn not_this(&self) -> Vec<&str> {
        self.left_out.iter().map(String::as_str).filter(|l| SHAPES.contains(l) || *l == CUT_CURVE || l.starts_with(OTHER_MOTOR)).collect()
    }

    /// The same without what is wrong with its own motor alone: what stays true whichever motor is put in it.
    pub fn not_this_with_any_motor(&self) -> Vec<&str> {
        self.not_this().into_iter().filter(|l| SHAPES.contains(l)).collect()
    }
}

/// The radius of a nose at `x` from 0 to 1 of its length, as a part of its width.
pub fn profile(n: Nose, x: f64, length: f64, radius: f64) -> f64 {
    let x = x.clamp(0., 1.);
    match n {
        Nose::Cone => x,
        Nose::Ellipsoid => (1. - (1. - x).powi(2)).max(0.).sqrt(),
        Nose::Power(p) => x.powf(p.max(0.01)),
        Nose::Parabolic => 2. * x - x * x,
        Nose::Ogive => {
            let rho = (radius * radius + length * length) / (2. * radius);
            ((rho * rho - (length - x * length).powi(2)).max(0.).sqrt() + radius - rho) / radius
        }
        Nose::Haack(c) => {
            let t = (1. - 2. * x).clamp(-1., 1.).acos();
            ((t - (2. * t).sin() / 2. + c * t.sin().powi(3)) / PI).max(0.).sqrt()
        }
    }
}

impl Form {
    pub fn radius(&self, part: f64, length: f64) -> f64 {
        match self {
            Form::Tube { radius } => *radius,
            Form::Cone { shape, front, back } if *front == 0. => profile(*shape, part, length, *back) * back,
            Form::Cone { front, back, .. } => front + (back - front) * part.clamp(0., 1.),
            _ => 0.,
        }
    }
}

/// Volume, its centre from the front, and the skin, of a body that turns around its axis.
fn solid(f: &Form, length: f64, inset: f64) -> (f64, f64, f64) {
    const N: usize = 200;
    let h = length / N as f64;
    let (mut v, mut m, mut s) = (0., 0., 0.);
    for i in 0..N {
        let (a, b) = ((f.radius(i as f64 / N as f64, length) - inset).max(0.), (f.radius((i + 1) as f64 / N as f64, length) - inset).max(0.));
        let dv = PI * h * (a * a + a * b + b * b) / 3.;
        v += dv;
        m += dv * (i as f64 + 0.5) * h;
        s += PI * (a + b) * (h * h + (b - a) * (b - a)).sqrt();
    }
    (v, if v > 0. { m / v } else { length / 2. }, s)
}

/// Mass and centre of a shell of this thickness. One thicker than the part is wide is solid.
pub fn shell(f: &Form, length: f64, thickness: f64, density: f64) -> (f64, f64) {
    let (v, c, _) = solid(f, length, 0.);
    let (vi, ci, _) = solid(f, length, thickness);
    let m = (v - vi) * density;
    (m, if v > vi { (v * c - vi * ci) / (v - vi) } else { length / 2. })
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Air {
    pub density: f64,
    pub sound: f64,
    /// Kinematic viscosity.
    pub nu: f64,
    /// Pascals.
    pub pressure: f64,
}

impl Air {
    /// The standard atmosphere, with another temperature and height of the ground.
    pub fn at(height: f64, ground: f64, warmer: f64) -> Air {
        // Colder with height up to 11 km. From there to 20 km the standard air is equally cold all the way, and
        // the pressure falls by the same share with every metre. Above 20 km it is taken as at 20 km.
        let h = (height + ground).clamp(0., 20_000.);
        let std = 288.15 - 0.0065 * h.min(11_000.);
        let p = 101_325. * (std / 288.15).powf(5.25588) * (-9.80665 * (h - 11_000.).max(0.) / (287.053 * std)).exp();
        let t = std + warmer;
        let mu = 1.458e-6 * t.powf(1.5) / (t + 110.4);
        let density = p / (287.053 * t);
        Air { density, sound: (1.4 * 287.053 * t).sqrt(), nu: mu / density, pressure: p }
    }
}

impl Rocket {
    pub fn length(&self) -> f64 {
        self.parts.iter().filter(|p| matches!(p.form, Form::Cone { .. } | Form::Tube { .. })).map(|p| p.at + p.length).fold(0., f64::max)
    }

    /// The widest place of the body: "one calibre" is this wide.
    pub fn width(&self) -> f64 {
        2. * self.parts.iter().map(|p| p.form.radius(0., p.length).max(p.form.radius(1., p.length))).fold(0., f64::max)
    }

    pub fn mass(&self) -> f64 {
        self.parts.iter().map(|p| p.mass).sum()
    }

    /// The centre of mass without a motor.
    pub fn cg(&self) -> f64 {
        let m = self.mass();
        if m > 0. { self.parts.iter().map(|p| p.mass * p.cg).sum::<f64>() / m } else { 0. }
    }

    fn area(&self) -> f64 {
        PI * (self.width() / 2.).powi(2)
    }

    /// How hard the air pushes on one part when the rocket leans a little, on the width of the body, and where. None for a
    /// part that the air does not push aside.
    pub fn push_on(&self, p: &Part, mach: f64) -> Option<(f64, f64)> {
        let area = self.area();
        if area <= 0. {
            return None;
        }
        match &p.form {
            Form::Cone { front, back, .. } if (front - back).abs() > 1e-9 => {
                let (a, b) = (PI * front * front, PI * back * back);
                let (v, ..) = solid(&p.form, p.length, 0.);
                Some((2. * (b - a) / area, p.at + (p.length * b - v) / (b - a)))
            }
            // Fins with no area push nothing, and their middle would be no number.
            Form::Fins { count, root, tip, span, sweep, body, .. } if *span > 0. && root + tip > 0. => {
                // One or two fins in a set are part of a ring made of several sets: each counts for half, on average
                // over the roll.
                let fin = (root + tip) / 2. * span;
                let beta = (1. - mach * mach).max(0.05).sqrt();
                let middle = ((sweep + tip / 2. - root / 2.) / span).atan().cos();
                let one = 2. * PI * span * span / area / (1. + (1. + (beta * span * span / (fin * middle)).powi(2)).sqrt());
                // More than four fins are in each other's way.
                let many = match count { 5 => 0.948, 6 => 0.913, 7 => 0.854, 8 => 0.81, n if *n > 8 => 0.75, _ => 1. };
                let n = f64::from(*count) / 2. * one * many * (1. + body / (span + body));
                let x = sweep / 3. * (root + 2. * tip) / (root + tip) + (root + tip - root * tip / (root + tip)) / 6.;
                Some((n, p.at + x))
            }
            _ => None,
        }
    }

    /// Where the air pushes when the rocket leans a little, by Barrowman: the centre of pressure, and how hard.
    pub fn cp(&self, mach: f64) -> Option<(f64, f64)> {
        let (mut cn, mut moment) = (0., 0.);
        for (n, x) in self.parts.iter().filter_map(|p| self.push_on(p, mach)) {
            cn += n;
            moment += n * x;
        }
        (cn > 0.).then(|| (moment / cn, cn))
    }

    /// The drag coefficient on the width of the body, at no lean.
    pub fn cd(&self, speed: f64, air: &Air) -> f64 {
        let area = self.area();
        if area <= 0. || speed <= 0.01 {
            return 0.;
        }
        let m = speed / air.sound;
        let length = self.length();
        let re = speed * length / air.nu;
        // Skin friction: turbulent all along, and rough skin does not get better with speed.
        let skin = |rough: f64| {
            let limit = 51. * (rough / length).powf(-1.039);
            let c = if re < 1e4 { 1.48e-2 } else if re < limit { 1. / (1.5 * re.ln() - 5.6).powi(2) } else { 0.032 * (rough / length).powf(0.2) };
            c * if m < 1. { 1. - 0.1 * m * m } else { (1. + 0.15 * m * m).powf(-0.58) }
        };
        let base = if m < 1. { 0.12 + 0.13 * m * m } else { 0.25 / m };
        let stop = 0.85 * if m < 1. { 1. + m * m / 4. + m.powi(4) / 40. } else { 1.84 - 0.76 / (m * m) + 0.166 / m.powi(4) + 0.035 / m.powi(6) };
        let slender = 1. + 1. / (2. * length / self.width());
        let (mut cd, mut back) = (0., 0.);
        for p in &self.parts {
            match &p.form {
                Form::Cone { shape, front, back: aft } => {
                    cd += skin(p.rough) * slender * solid(&p.form, p.length, 0.).2 / area;
                    // A cone pushes the air aside; round noses do it for almost nothing below the speed of sound.
                    if *front == 0. && *shape == Nose::Cone {
                        cd += 0.8 * (aft / aft.hypot(p.length)).powi(2);
                    } else if aft < front {
                        // Behind a step in, the air tears off, the more the shorter it is.
                        let g = p.length / (2. * (front - aft));
                        cd += base * PI * (front * front - aft * aft) / area * ((3. - g) / 2.).clamp(0., 1.);
                    }
                    back = PI * aft * aft;
                }
                Form::Tube { radius } => {
                    cd += skin(p.rough) * slender * 2. * PI * radius * p.length / area;
                    back = PI * radius * radius;
                }
                Form::Fins { count, root, tip, span, sweep, thickness, edge, .. } if *span > 0. && root + tip > 0. => {
                    let n = f64::from(*count);
                    let chord = 2. / 3. * (root + tip - root * tip / (root + tip));
                    cd += skin(p.rough) * (1. + 2. * thickness / chord) * n * (root + tip) * span / area;
                    let front = n * thickness * span / area;
                    let lean = (sweep / span).atan().cos().powi(2);
                    cd += match edge {
                        Edge::Square => front * (stop * lean + base),
                        Edge::Rounded => front * (((1. - m.min(0.95).powi(2)).powf(-0.417) - 1.) * lean + base / 2.),
                        Edge::Airfoil => front * ((1. - m.min(0.95).powi(2)).powf(-0.417) - 1.) * lean,
                    };
                }
                Form::Lug { front, skin: s } => cd += (stop * front + skin(p.rough) * s) / area,
                Form::Inside | Form::Chute { .. } | Form::Fins { .. } => {}
            }
        }
        cd + base * back / area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noses_weigh_and_balance_as_geometry_says() {
        let cone = Form::Cone { shape: Nose::Cone, front: 0., back: 0.02 };
        let (v, c, s) = solid(&cone, 0.1, 0.);
        assert!((v - PI * 0.02 * 0.02 * 0.1 / 3.).abs() / v < 1e-4 && (c - 0.075).abs() < 1e-4);
        assert!((s - PI * 0.02 * 0.1f64.hypot(0.02)).abs() / s < 1e-4);
        let r = Rocket { parts: vec![Part { name: "n".into(), kind: "nose cone", at: 0., length: 0.1, mass: 0.01, cg: 0.06, form: cone, rough: 6e-5, node: vec![] }], ..Rocket::default() };
        let (x, n) = r.cp(0.).unwrap();
        assert!((x - 0.0666).abs() < 1e-3 && (n - 2.).abs() < 1e-6, "Barrowman: two thirds down a cone");
        let o = Form::Cone { shape: Nose::Ogive, front: 0., back: 0.0125 };
        let (v, ..) = solid(&o, 0.1, 0.);
        assert!((0.1 - v / (PI * 0.0125f64.powi(2)) - 0.0466).abs() < 5e-4, "and 0.466 down an ogive");
    }

    #[test]
    fn fins_with_no_area_leave_every_number_a_number() {
        let part = |name: &str, at, length, form| Part { name: name.into(), kind: "part", at, length, mass: 0.01, cg: at + length / 2., form, rough: 6e-5, node: vec![] };
        let bare = Rocket { parts: vec![part("Nose", 0., 0.1, Form::Cone { shape: Nose::Ogive, front: 0., back: 0.0125 }), part("Body", 0.1, 0.3, Form::Tube { radius: 0.0125 })], ..Rocket::default() };
        let mut r = bare.clone();
        r.parts.push(part("Fins", 0.35, 0., Form::Fins { count: 3, root: 0., tip: 0., span: 0.03, sweep: 0., thickness: 0.002, edge: Edge::Rounded, body: 0.0125 }));
        let air = Air::at(0., 0., 0.);
        assert_eq!((r.cp(0.3), r.cd(50., &air)), (bare.cp(0.3), bare.cd(50., &air)));
        assert!(r.cd(50., &air).is_finite());
    }

    #[test]
    fn the_air_is_thinner_up_there() {
        let (a, b) = (Air::at(0., 0., 0.), Air::at(1000., 0., 0.));
        assert!((a.density - 1.225).abs() < 1e-3 && (a.sound - 340.3).abs() < 0.2 && (b.density - 1.1117).abs() < 2e-3);
    }

    #[test]
    fn above_eleven_kilometres_the_air_goes_on_thinning() {
        // U.S. Standard Atmosphere 1976 (NASA-TM-X-74335, https://ntrs.nasa.gov/citations/19770009539): from 11 to
        // 20 km the air is 216.65 K all the way, so the pressure falls as exp(-g h / (R T)) from its 22 632 Pa at 11 km.
        // At 15 km: 22632 * exp(-9.80665 * 4000 / (287.053 * 216.65)) = 12 045 Pa, and 12045 / (287.053 * 216.65) =
        // 0.1937 kg/m³. At 20 km: 5 475 Pa and 0.0880 kg/m³. The tables of the standard say the same.
        let (a, b) = (Air::at(15_000., 0., 0.), Air::at(18_000., 2_000., 0.));
        assert!((a.pressure - 12_045.).abs() < 5. && (a.density - 0.1937).abs() < 2e-4, "{a:?}");
        assert!((b.pressure - 5_475.).abs() < 3. && (b.density - 0.0880).abs() < 1e-4, "{b:?}");
        // Sound is as fast as at 11 km: sqrt(1.4 * 287.053 * 216.65) = 295.07 m/s.
        assert!((a.sound - 295.07).abs() < 0.01);
        // Below, nothing moves: 11 km itself is 22 632 Pa and 0.3639 kg/m³.
        let c = Air::at(11_000., 0., 0.);
        assert!((c.pressure - 22_632.).abs() < 2. && (c.density - 0.3639).abs() < 1e-4, "{c:?}");
    }
}
