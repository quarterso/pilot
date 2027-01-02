//! A flight, worked out step by step: up the rod, through the burn, coasting to the top, and down under the
//! parachute. The rocket is taken to point where it goes as soon as it leaves the rod, so it turns into the wind a
//! little more than a real one would. It does not spin, and it does not swing.

use super::motor::Motor;
use super::shape::{Air, Deploy, Form, Rocket};

const G: f64 = 9.80665;
/// Seconds that a flight is followed.
const LONGEST: f64 = 1200.;
/// What is said, once, in place of everything about a flight when there is no thrust data.
pub const NOT_WORKED_OUT: &str = "The flight is not calculated";

#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    /// Metres.
    pub rod: f64,
    /// Degrees from straight up, into the wind.
    pub lean: f64,
    /// Metres a second, the same at all heights.
    pub wind: f64,
    /// Height of the place above the sea.
    pub ground: f64,
    /// Degrees Celsius.
    pub warm: f64,
    /// Seconds between the end of the burn and the ejection.
    pub delay: Option<f64>,
}

impl Default for Launch {
    fn default() -> Self {
        Launch { rod: 1., lean: 0., wind: 2., ground: 0., warm: 15., delay: None }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub t: f64,
    pub height: f64,
    /// Away from the rod, with the wind.
    pub away: f64,
    pub up: f64,
    pub speed: f64,
    pub push: f64,
    /// Without gravity, as an accelerometer feels it.
    pub felt: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trip {
    pub points: Vec<Point>,
    pub top: f64,
    pub top_at: f64,
    pub fastest: f64,
    pub mach: f64,
    pub hardest: f64,
    /// Speed at the end of the rod.
    pub rod_speed: f64,
    pub burn: f64,
    /// Speed when the parachute comes out. `None` when it never does.
    pub eject: Option<(f64, f64)>,
    /// The highest speed at which any parachute comes out: a main under a small drogue can be the fast one.
    pub fastest_open: f64,
    /// The delay that would have put it at the top.
    pub best_delay: f64,
    pub landing: f64,
    pub time: f64,
    pub drift: f64,
    /// Push over weight at the start, with the average push.
    pub lift: f64,
    /// Calibres between the centre of mass and the centre of pressure: at the rod's end and after the burn.
    pub stable: Option<(f64, f64)>,
    pub liftoff: f64,
}

/// Mass and its centre with the motor in, at a moment of the burn.
pub fn loaded(r: &Rocket, m: &Motor, t: f64) -> (f64, f64) {
    let (dry, motor) = (r.mass(), m.mass(t));
    let middle = r.mount.map_or_else(|| r.length() - m.length / 2., |(_, back, _)| back - m.length / 2.);
    let all = dry + motor;
    (all, (dry * r.cg() + motor * middle) / all)
}

fn chutes(r: &Rocket) -> Vec<(f64, Deploy)> {
    r.parts.iter().filter_map(|p| if let Form::Chute { diameter, cd, at } = p.form { Some((cd * std::f64::consts::PI * diameter * diameter / 4., at)) } else { None }).collect()
}

pub fn fly(r: &Rocket, m: &Motor, l: &Launch) -> Trip {
    const STEP: f64 = 0.002;
    let mut out = Trip { burn: m.burn(), ..Trip::default() };
    let warmer = l.warm - (15. - 0.0065 * l.ground);
    let (w0, _) = loaded(r, m, 0.);
    out.liftoff = w0;
    out.lift = m.average() / (w0 * G);
    let wide = r.width();
    let balance = || {
        r.cp(0.3).filter(|_| wide > 0.).map(|(cp, _)| {
            let margin = |t: f64| (cp - loaded(r, m, t).1) / wide;
            (margin(0.), margin(m.burn()))
        })
    };
    if !m.pushes() {
        // No flight: the mass and the balance are all that the shape says.
        return Trip { liftoff: w0, stable: balance(), ..Trip::default() };
    }
    let front = std::f64::consts::PI * wide * wide / 4.;
    let tilt = l.lean.to_radians();
    // Into the wind is against its direction: `away` grows with the wind.
    let mut way = (-tilt.sin(), tilt.cos());
    let (mut x, mut y, mut vx, mut vy, mut t) = (0f64, 0f64, 0f64, 0f64, 0f64);
    let mut on_rod = true;
    let mut open = 0f64;
    let parts = chutes(r);
    let mut out_already = vec![false; parts.len()];
    let eject = l.delay.map(|d| m.burn() + d);
    let mut top: Option<f64> = None;
    let mut next = 0.;
    while t < LONGEST {
        let air = Air::at(y, l.ground, warmer);
        let push = m.thrust(t);
        let (mass, _) = loaded(r, m, t);
        // The air as the rocket feels it.
        let (rx, ry) = (vx - if on_rod { 0. } else { l.wind }, vy);
        let rel = rx.hypot(ry);
        if !on_rod && open == 0. && rel > 0.5 {
            way = (rx / rel, ry / rel);
        }
        let (mut ax, mut ay) = (push * way.0 / mass, push * way.1 / mass);
        let body = if open > 0. { 0. } else { r.cd(rel, &air) * front };
        let drag = 0.5 * air.density * rel * rel * (body + open);
        if rel > 0. {
            // A step must not turn the rocket around.
            let d = (drag / mass).min(rel / STEP);
            ax -= d * rx / rel;
            ay -= d * ry / rel;
        }
        let felt = ax.hypot(ay);
        ay -= G;
        if on_rod {
            // The rod takes all that is not along it, and the ground holds it until the push is enough.
            let a = ax * way.0 + ay * way.1;
            let a = if vy <= 0. && a < 0. { 0. } else { a };
            (ax, ay) = (a * way.0, a * way.1);
        }
        vx += ax * STEP;
        vy += ay * STEP;
        x += vx * STEP;
        y += vy * STEP;
        t += STEP;
        let speed = vx.hypot(vy);
        if on_rod && x.hypot(y) >= l.rod {
            on_rod = false;
            out.rod_speed = speed;
        }
        if open == 0. {
            out.fastest = out.fastest.max(speed);
            out.mach = out.mach.max(speed / air.sound);
            out.hardest = out.hardest.max(ax.hypot(ay));
        }
        if t >= next {
            out.points.push(Point { t, height: y, away: x, up: vy, speed, push, felt });
            next += if t < 30. { 0.02 } else { 0.1 };
        }
        if y > out.top {
            (out.top, out.top_at) = (y, t);
        }
        if top.is_none() && vy < 0. && !on_rod {
            top = Some(t);
        }
        for (i, (area, at)) in parts.iter().enumerate() {
            let now = match at {
                Deploy::Ejection => eject.is_some_and(|e| t >= e),
                Deploy::Apogee => top.is_some(),
                Deploy::Height(h) => top.is_some() && y <= *h,
                Deploy::Never => false,
            };
            if now && !out_already[i] {
                out_already[i] = true;
                if out.eject.is_none() {
                    out.eject = Some((t, speed));
                }
                out.fastest_open = out.fastest_open.max(speed);
                open += area;
            }
        }
        if y < 0. && !on_rod {
            out.landing = speed.min(vy.abs().max(0.));
            break;
        }
        if on_rod && t > m.burn() + 1. {
            break; // It never left the rod.
        }
    }
    if t >= LONGEST && !on_rod {
        // Still in the air: it lands about as fast as it falls now, and 0 would look like a soft landing.
        out.landing = vy.abs();
    }
    (out.time, out.drift) = (t, x);
    out.best_delay = (out.top_at - m.burn()).max(0.);
    out.stable = balance();
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Stop,
    Look,
    Fine,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub grade: Grade,
    pub title: String,
    pub detail: String,
}

/// The rules of the hobby against this flight. The numbers are the usual ones of the National Association of Rocketry
/// and of those who fly; the rules where a person launches come first.
pub fn check(r: &Rocket, m: &Motor, l: &Launch, f: &Trip) -> Vec<Check> {
    let mut out = vec![];
    let mut say = |grade, title: String, detail: &str| out.push(Check { grade, title, detail: detail.into() });
    let flies = m.pushes();
    if !flies {
        say(Grade::Look, NOT_WORKED_OUT.into(), "There is no thrust data for a motor. Stability and mass are without a motor. Open a design that carries the thrust curve of its motor.");
    }
    // With nothing flown, what is wrong with the motor alone says nothing.
    let not_this = if flies { r.not_this() } else { r.not_this_with_any_motor() };
    if !not_this.is_empty() {
        say(Grade::Stop, "These results are not for this rocket".into(), &not_this.join(" "));
    }
    let numbers = [f.top, f.fastest, f.rod_speed, f.lift, f.landing, f.stable.map_or(0., |s| s.0 + s.1)];
    if numbers.iter().any(|v| !v.is_finite()) {
        say(Grade::Stop, if flies { "This flight cannot be calculated" } else { "Where it balances cannot be calculated" }.into(), "A result is not a number. A size or a mass in the design is missing or wrong.");
    }
    if f.time >= LONGEST {
        say(Grade::Look, "Still airborne after 20 minutes".into(), "The simulation ends there. The landing, its speed and the drift are not known. Use a smaller parachute.");
    }
    let mut body: Vec<_> = r.parts.iter().filter(|p| matches!(p.form, Form::Cone { .. } | Form::Tube { .. })).collect();
    body.sort_by(|a, b| a.at.total_cmp(&b.at));
    for pair in body.windows(2) {
        let (a, b) = (pair[0].form.radius(1., pair[0].length), pair[1].form.radius(0., pair[1].length));
        if (a - b).abs() > 5e-4 {
            say(Grade::Look, format!("Step in the body behind {}", pair[0].name), &format!("It is {:.1} mm wide there, and {} is {:.1} mm wide. Make the two diameters the same, or use a transition.", a * 2e3, pair[1].name, b * 2e3));
        }
    }
    // Up to 0.05 mm is how a size was rounded.
    for s in r.shoulders.iter().filter(|s| s.radius - s.bore > 2.5e-5) {
        say(Grade::Look, format!("Shoulder of {} is too wide", s.of), &format!("It is {:.2} mm wide, and {} is {:.2} mm wide inside. Use a wider tube or a thinner wall, or make the shoulder narrower in OpenRocket.", s.radius * 2e3, s.tube, s.bore * 2e3));
    }
    // The lower of the two: the burn can also move the center of gravity back.
    let when = |s: &(f64, f64)| if s.1 < s.0 { " after burnout" } else { "" };
    let bare = if flies { "" } else { " This is without a motor. A motor at the back moves the CG back, so the real margin is smaller." };
    match f.stable {
        None => say(Grade::Stop, "No fins found".into(), "Nothing keeps it straight, so it would tumble."),
        Some(s) if s.0.min(s.1) < 0. => say(Grade::Stop, format!("Not stable: {:.2} calibers{}", s.0.min(s.1), when(&s)), &format!("The center of pressure (CP) is ahead of the center of gravity (CG), so it would turn around. Add weight in the nose, or use larger fins further back.{bare}")),
        Some(s) if s.0.min(s.1) < 1. => say(Grade::Look, format!("Barely stable: {:.2} calibers{}", s.0.min(s.1), when(&s)), &format!("The CG should be at least one caliber (one body diameter) ahead of the center of pressure (CP).{bare}")),
        Some((a, _)) if a > 2.5 => say(Grade::Look, format!("Very stable: {a:.2} calibers"), &format!("Above about 2.5 calibers it turns strongly into the wind. Use smaller fins, or less weight in the nose.{bare}")),
        Some((a, _)) => say(Grade::Fine, format!("Stable: {a:.2} calibers"), &format!("1 to 2.5 calibers is the usual target.{bare}")),
    }
    if flies {
        if f.rod_speed <= 0. {
            say(Grade::Stop, "Does not leave the rod".into(), "Thrust is too low for this mass.");
        } else if f.rod_speed < 13. {
            say(Grade::Look, format!("Low rod exit speed: {:.1} m/s", f.rod_speed), "Below about 13 m/s (30 mph) the fins do not keep it straight yet. Use a longer rod, a stronger motor, or less mass.");
        } else {
            say(Grade::Fine, format!("Rod exit speed {:.1} m/s", f.rod_speed), "The usual minimum is about 13 m/s (30 mph).");
        }
    }
    if l.wind > 0. && f.rod_speed > 0. && l.wind > f.rod_speed / 4. {
        say(Grade::Look, format!("High wind for this rod exit speed: {:.0} m/s", l.wind), "If the wind is more than a quarter of the rod exit speed, the rocket turns far into the wind.");
    }
    if l.wind > 8.94 {
        say(Grade::Stop, "Too much wind to launch".into(), "The limit in the NAR safety code is 20 mph (8.9 m/s).");
    }
    if flies {
        if f.lift < 5. {
            say(if f.lift < 3. { Grade::Stop } else { Grade::Look }, format!("Average thrust-to-weight ratio {:.1}", f.lift), "The usual minimum for launch is 5.");
        } else {
            say(Grade::Fine, format!("Average thrust-to-weight ratio {:.1}", f.lift), "The usual minimum is 5.");
        }
        match f.eject {
            None => say(Grade::Stop, "No parachute is deployed".into(), "It would fall without braking. Add a parachute, and use a motor with a delay."),
            Some((_, v)) if v.max(f.fastest_open) > 20. => say(Grade::Look, format!("Parachute deploys at {:.0} m/s", v.max(f.fastest_open)), "That can tear it. Choose the delay closest to the best one."),
            Some(_) => {}
        }
    }
    if l.delay.is_some() && f.eject.is_some() {
        let best = m.delays.iter().copied().filter(|d| *d > 0.).min_by(|a, b| (a - f.best_delay).abs().total_cmp(&(b - f.best_delay).abs()));
        if let Some(b) = best.filter(|b| Some(*b) != l.delay) {
            say(Grade::Look, format!("A delay of {b:.0} s fits better"), &format!("The best delay is {:.1} s, for ejection at apogee.", f.best_delay));
        }
    }
    if f.eject.is_some() {
        if f.landing > 6. {
            say(Grade::Look, format!("Landing speed {:.1} m/s", f.landing), "Above about 6 m/s parts break. Use a larger parachute.");
        } else {
            say(Grade::Fine, format!("Landing speed {:.1} m/s", f.landing), "3 to 6 m/s is usual.");
        }
    }
    if f.mach > 0.8 {
        say(Grade::Look, format!("Max speed Mach {:.2}", f.mach), "Do not trust this simulation close to and above the speed of sound.");
    }
    if f.liftoff > 1.5 || m.propellant > 0.125 {
        say(Grade::Stop, "Larger than a model rocket".into(), "Above 1.5 kg, or above 125 g of propellant, different rules apply. In the United States you need a certified flyer and an FAA authorization.");
    }
    if let Some((_, _, wide)) = r.mount.filter(|(_, _, w)| m.diameter > w + 5e-4) {
        say(Grade::Stop, format!("The {} does not fit", m.name), &format!("Its diameter is {:.0} mm, and the motor mount is {:.0} mm.", m.diameter * 1e3, wide * 1e3));
    }
    out.sort_by_key(|c| c.grade);
    out
}

#[cfg(test)]
mod tests {
    use super::super::shape::{Nose, Part};
    use super::*;

    fn dart(chute: f64) -> Rocket {
        let part = |name: &str, kind, at, length, mass, form| Part { name: name.into(), kind, at, length, mass, cg: at + length / 2., form, rough: 6e-5, node: vec![] };
        let mut parts = vec![
            part("Nose", "nose cone", 0., 0.1, 0.012, Form::Cone { shape: Nose::Ogive, front: 0., back: 0.0125 }),
            part("Body", "body tube", 0.1, 0.3, 0.02, Form::Tube { radius: 0.0125 }),
            part("Fins", "fins", 0.35, 0.05, 0.006, Form::Fins { count: 3, root: 0.05, tip: 0.05, span: 0.03, sweep: 0.025, thickness: 0.002, edge: super::super::shape::Edge::Rounded, body: 0.0125 }),
        ];
        if chute > 0. {
            parts.push(part("Chute", "parachute", 0.13, 0.04, 0.005, Form::Chute { diameter: chute, cd: 0.8, at: Deploy::Ejection }));
        }
        Rocket { name: "Dart".into(), parts, mount: Some((0.325, 0.4, 0.018)), left_out: vec![], shoulders: vec![] }
    }

    fn motor() -> Motor {
        Motor { name: "T1".into(), maker: "Test".into(), diameter: 0.018, length: 0.07, delays: vec![3., 5., 7.], propellant: 0.01, total: 0.024, curve: vec![(0.1, 10.), (1., 5.), (1.5, 5.), (1.6, 0.)] }
    }

    #[test]
    fn without_air_it_would_fly_as_newton_says() {
        // A heavy thin body: the air hardly matters, so the height is known by hand.
        let mut r = dart(0.);
        r.parts[1].mass = 100.;
        let m = Motor { curve: vec![(0.0001, 5000.), (1., 5000.), (1.0001, 0.)], ..motor() };
        let f = fly(&r, &m, &Launch { wind: 0., ..Launch::default() });
        let a = 5000. / loaded(&r, &m, 0.5).0 - G;
        let by_hand = a / 2. + a * a / (2. * G);
        assert!((f.top - by_hand).abs() / by_hand < 0.01, "{} and {by_hand}", f.top);
    }

    #[test]
    fn a_small_rocket_goes_up_and_comes_down_softly() {
        let (r, m) = (dart(0.3), motor());
        let l = Launch { delay: Some(5.), ..Launch::default() };
        let f = fly(&r, &m, &l);
        assert!((120. ..400.).contains(&f.top) && f.rod_speed > 10. && f.lift > 5., "{:?}", (f.top, f.rod_speed, f.lift));
        assert!((3. ..7.).contains(&f.landing) && f.drift > 20. && f.time > 25., "{:?}", (f.landing, f.drift, f.time));
        let c = check(&r, &m, &l, &f);
        assert!(!c.iter().any(|c| c.grade == Grade::Stop), "{c:#?}");
        let none = fly(&dart(0.), &m, &l);
        assert!(none.landing > 25. && check(&dart(0.), &m, &l, &none)[0].title == "No parachute is deployed");
    }

    #[test]
    fn what_is_unsafe_is_said_first() {
        let m = motor();
        let l = Launch { delay: Some(5.), ..Launch::default() };
        let mut heavy_tail = dart(0.3);
        heavy_tail.parts[2].mass = 0.2;
        let f = fly(&heavy_tail, &m, &l);
        assert!(check(&heavy_tail, &m, &l, &f)[0].title.starts_with("Not stable"));
        let wide = Motor { diameter: 0.024, ..m.clone() };
        assert!(check(&dart(0.3), &wide, &l, &fly(&dart(0.3), &wide, &l)).iter().any(|c| c.title == "The T1 does not fit"));
        let mut lead = dart(0.3);
        lead.parts[0].mass = 1.;
        assert_eq!(fly(&lead, &m, &l).rod_speed, 0.);
    }

    #[test]
    fn a_rocket_that_the_burn_makes_unstable_is_not_stable() {
        let (r, m) = (dart(0.3), motor());
        let l = Launch { delay: Some(5.), ..Launch::default() };
        let f = Trip { stable: Some((1.5, -0.2)), ..fly(&r, &m, &l) };
        assert!(check(&r, &m, &l, &f)[0].title == "Not stable: -0.20 calibers after burnout", "{:?}", check(&r, &m, &l, &f));
        let f = Trip { stable: Some((f64::NAN, f64::NAN)), ..f };
        assert_eq!(check(&r, &m, &l, &f)[0].title, "This flight cannot be calculated");
    }

    /// A canopy of 20 m under 50 g comes down at some centimetres a second. The simulation stopped first, and said 0.0 m/s, fine.
    #[test]
    fn a_flight_that_does_not_land_in_time_says_so() {
        let (r, m) = (dart(20.), motor());
        let l = Launch { delay: Some(5.), ..Launch::default() };
        let f = fly(&r, &m, &l);
        assert!(f.time >= LONGEST && f.landing > 0., "{:?}", (f.time, f.landing));
        assert!(check(&r, &m, &l, &f).iter().any(|c| c.title.starts_with("Still airborne") && c.grade == Grade::Look));
    }

    /// The drogue comes out at the top, slowly. The main comes out under it, at the speed of the drogue.
    #[test]
    fn a_main_that_opens_fast_under_a_small_drogue_is_said() {
        let mut r = dart(0.05);
        let main = Part { name: "Main".into(), form: Form::Chute { diameter: 0.5, cd: 0.8, at: Deploy::Height(50.) }, ..r.parts[3].clone() };
        r.parts[3].form = Form::Chute { diameter: 0.02, cd: 0.8, at: Deploy::Apogee };
        r.parts.push(main);
        let (m, l) = (motor(), Launch { wind: 0., ..Launch::default() });
        let f = fly(&r, &m, &l);
        assert!(f.eject.is_some_and(|e| e.1 < 20.) && f.fastest_open > 20., "{:?} {}", f.eject, f.fastest_open);
        assert!(check(&r, &m, &l, &f).iter().any(|c| c.title.starts_with("Parachute deploys at")));
    }

    #[test]
    fn a_landing_faster_than_the_text_allows_is_not_fine() {
        let (r, m) = (dart(0.3), motor());
        let l = Launch { delay: Some(5.), ..Launch::default() };
        let mut f = fly(&r, &m, &l);
        assert!(f.eject.is_some());
        f.landing = 6.8;
        let c = check(&r, &m, &l, &f);
        let land = c.iter().find(|c| c.title.starts_with("Landing speed")).expect("said");
        assert!(land.grade != Grade::Fine, "6.8 m/s, and the page says parts break above 6: {land:?}");
    }
}

