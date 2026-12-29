//! A model rocket: what it weighs, whether it is stable, and how it would fly.
//!
//! - [`ork`] reads and writes OpenRocket's files, so a rocket opens in both.
//! - [`shape`] has the parts, their mass and the air's hold on them (Barrowman's method, and the drag formulas that
//!   Sampo Niskanen published for OpenRocket in 2009).
//! - [`motor`] has thrust curves of motors that are sold.
//! - [`fly`] simulates a flight, and says what does not fit the rules of the hobby.

pub mod fly;
pub mod motor;
pub mod ork;
pub mod pick;
pub mod shape;
pub mod solid;

use fly::{Check, Grade, Launch, Trip};
use motor::Motor;
use shape::Rocket;

/// Whether a motor is the one of the design: its name, and its maker as far as both are known. "Estes Industries" is Estes, and a
/// C6 of Quest is no C6 of Estes: its curve is another one.
fn is_design(design: &ork::Choice, m: &Motor) -> bool {
    let (a, b) = (design.maker.trim().to_lowercase(), m.maker.trim().to_lowercase());
    m.name == design.motor && (a.contains(&b) || b.contains(&a))
}

/// The motors to pick from, the one of the file, and how it is launched: the file's own motor by its name, else the
/// first that fits, and its own delay. A plugged motor keeps none: it fires no ejection charge. The file's own motor is the one of
/// the configuration that [`ork::File::flown`] gives, and [`ork::File::pick`] chooses another.
pub fn ready(file: &ork::File) -> (Rocket, Vec<Motor>, usize, Launch) {
    let mut motors = motor::known();
    let choice = file.flown().motor.unwrap_or_default();
    let mut rocket = file.rocket();
    let wide = rocket.mount.map_or(0., |m| m.2);
    // No motor file is included: a stand-in without thrust keeps the page working, and says so below.
    if motors.is_empty() {
        motors.push(Motor { name: motor::NONE.into(), maker: String::new(), diameter: if wide > 0. { wide } else { 0.018 }, length: 0., delays: vec![], propellant: 0., total: 0., curve: vec![(0., 0.), (0.001, 0.)] });
    }
    let at = motors.iter().position(|m| is_design(&choice, m)).or_else(|| motors.iter().position(|m| m.name == choice.motor)).or_else(|| motors.iter().position(|m| wide > 0. && (m.diameter - wide).abs() < 1e-3)).unwrap_or(0);
    if let Some(t) = file.theirs().into_iter().find(|t| is_design(&choice, &t.motor) && !is_design(&choice, &motors[at])) {
        motors.push(Motor { length: 0.07, diameter: wide, ..t.motor });
        // The curve of the file stops short of zero: a cut burn flies with less impulse than the motor has, and in silence.
        if file.curve_is_cut(&choice.motor) {
            rocket.left_out.push(shape::CUT_CURVE.into());
        }
    }
    let motor = motors.iter().position(|m| is_design(&choice, m)).unwrap_or(at);
    rocket.left_out.extend(other_motor(&choice, &motors[motor]));
    let delay = if choice.plugged { None } else { choice.delay.or_else(|| motors[motor].delays.iter().copied().find(|d| *d > 0.)) };
    (rocket, motors, motor, Launch { delay, ..Launch::default() })
}

/// Another motor than the one of the design is another flight, so it is said and never only done. None when the motor
/// that is flown is the one of the design.
pub fn other_motor(design: &ork::Choice, flown: &Motor) -> Option<String> {
    if flown.name == motor::NONE && flown.maker.is_empty() {
        return Some(format!("{}no motor file is included with this program, so this flight is not worked out. Open a design that carries the thrust curve of its motor.", shape::OTHER_MOTOR));
    }
    if is_design(design, flown) {
        return None;
    }
    let here = format!("{} {}", flown.maker, flown.name);
    Some(if design.motor.is_empty() { format!("{}the design gives none. Simulated with {here}.", shape::OTHER_MOTOR) } else { format!("{}simulated with {} instead of {}.", shape::OTHER_MOTOR, here, format!("{} {}", design.maker, design.motor).trim()) })
}

/// A rocket from its file, flown with the motor of its default configuration.
pub fn flown(bytes: &[u8]) -> Result<(Rocket, Motor, Launch, Trip, Vec<Check>), String> {
    Ok(fly_file(&ork::open(bytes)?))
}

/// The same for a file that is open, in the configuration that is picked in it.
pub fn fly_file(file: &ork::File) -> (Rocket, Motor, Launch, Trip, Vec<Check>) {
    let (r, mut motors, i, l) = ready(file);
    let m = motors.swap_remove(i);
    let t = fly::fly(&r, &m, &l);
    let c = fly::check(&r, &m, &l, &t);
    (r, m, l, t, c)
}

/// The flight as a table: what a barometer and an accelerometer would see. For the test of a flight computer.
pub fn table(l: &Launch, t: &Trip) -> String {
    let mut s = String::from("time_s,altitude_m,climb_m_s,accel_felt_m_s2,pressure_pa\n");
    let warmer = l.warm - (15. - 0.0065 * l.ground);
    let mut next = 0.;
    for p in &t.points {
        if p.t + 1e-9 >= next {
            next = p.t + 0.05;
            s += &format!("{:.2},{:.2},{:.2},{:.2},{:.0}\n", p.t, p.height, p.up, p.felt, shape::Air::at(p.height, l.ground, warmer).pressure);
        }
    }
    s
}

/// What changed between two rockets, and what it does to the flight: the thing, the number, before, after.
pub fn changes(a: &[u8], b: &[u8]) -> Result<Vec<(String, String, String, String)>, String> {
    let ((ra, ma, _, ta, ca), (rb, mb, _, tb, cb)) = (flown(a)?, flown(b)?);
    let mut out = vec![];
    // Parts of one name and kind (two centering rings, several bulkheads) are told apart by their order in the file and by what
    // they are, never by name alone: the ones that are equal on both sides are paired first, and only what is left over is a change.
    let mut groups: Vec<(String, &'static str)> = vec![];
    for p in rb.parts.iter().chain(&ra.parts) {
        if !groups.iter().any(|g| g.0 == p.name && g.1 == p.kind) {
            groups.push((p.name.clone(), p.kind));
        }
    }
    let same = |p: &&shape::Part, q: &&shape::Part| (p.mass - q.mass).abs() * 1e3 <= 0.05 && (p.length - q.length).abs() * 1e3 <= 0.05 && (p.at - q.at).abs() * 1e3 <= 0.05;
    for (name, kind) in groups {
        let before: Vec<&shape::Part> = ra.parts.iter().filter(|p| p.name == name && p.kind == kind).collect();
        let after: Vec<&shape::Part> = rb.parts.iter().filter(|p| p.name == name && p.kind == kind).collect();
        // The longest run of parts that are the same on both sides, in order.
        let (n, m) = (before.len(), after.len());
        let mut lcs = vec![vec![0usize; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i][j] = if same(&before[i], &after[j]) { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        let (mut gone, mut came): (Vec<&shape::Part>, Vec<&shape::Part>) = (vec![], vec![]);
        // Between two kept parts: the ones left over on each side. Equal numbers are the same parts changed, in order.
        let settle = |gone: &mut Vec<&shape::Part>, came: &mut Vec<&shape::Part>, out: &mut Vec<(String, String, String, String)>| {
            if !gone.is_empty() && !came.is_empty() && gone.len() != came.len() {
                out.push((name.clone(), "which of the parts of this name changed cannot be told".into(), format!("{} before", gone.len()), format!("{} after", came.len())));
            } else if gone.len() == came.len() {
                for (q, p) in gone.iter().zip(came.iter()) {
                    for (n, x, y, u) in [("mass", q.mass * 1e3, p.mass * 1e3, "g"), ("length", q.length * 1e3, p.length * 1e3, "mm"), ("position from nose tip", q.at * 1e3, p.at * 1e3, "mm")] {
                        if (x - y).abs() > 0.05 {
                            out.push((name.clone(), n.into(), format!("{x:.1} {u}"), format!("{y:.1} {u}")));
                        }
                    }
                }
            } else {
                out.extend(gone.iter().map(|q| (name.clone(), kind.to_string(), format!("{:.1} g", q.mass * 1e3), String::new())));
                out.extend(came.iter().map(|p| (name.clone(), kind.to_string(), String::new(), format!("{:.1} g", p.mass * 1e3))));
            }
            gone.clear();
            came.clear();
        };
        while i < n || j < m {
            if i < n && j < m && same(&before[i], &after[j]) && lcs[i][j] == lcs[i + 1][j + 1] + 1 {
                settle(&mut gone, &mut came, &mut out);
                (i, j) = (i + 1, j + 1);
            } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
                came.push(after[j]);
                j += 1;
            } else {
                gone.push(before[i]);
                i += 1;
            }
        }
        settle(&mut gone, &mut came, &mut out);
    }
    if ma.name != mb.name {
        out.push(("Motor".into(), String::new(), ma.name.clone(), mb.name.clone()));
    }
    let steady = |t: &Trip| t.stable.map_or("not stable".into(), |s| format!("{:.2} calibers", s.0));
    for (n, x, y) in [("Liftoff mass", format!("{:.0} g", ta.liftoff * 1e3), format!("{:.0} g", tb.liftoff * 1e3)), ("Apogee", format!("{:.0} m", ta.top), format!("{:.0} m", tb.top)), ("Stability", steady(&ta), steady(&tb)), ("Rod exit speed", format!("{:.1} m/s", ta.rod_speed), format!("{:.1} m/s", tb.rod_speed)), ("Landing speed", format!("{:.1} m/s", ta.landing), format!("{:.1} m/s", tb.landing))] {
        if x != y {
            out.push(("Flight".into(), n.into(), x, y));
        }
    }
    let stops = |c: &[Check]| c.iter().filter(|c| c.grade == Grade::Stop).map(|c| c.title.clone()).collect::<Vec<_>>();
    let old = stops(&ca);
    out.extend(stops(&cb).into_iter().filter(|t| !old.contains(t)).map(|t| ("Flight".into(), String::new(), String::new(), t)));
    Ok(out)
}

/// One change of `changes` as a line: "Fins, mass: 10.0 g -> 20.0 g".
pub fn change_line(c: &(String, String, String, String)) -> String {
    let (what, field, before, after) = (&c.0, &c.1, &c.2, &c.3);
    match (before.is_empty(), after.is_empty(), field.is_empty()) {
        (false, false, true) => format!("{what}: {before} -> {after}"),
        (false, false, false) => format!("{what}, {field}: {before} -> {after}"),
        (true, false, false) => format!("added: {what}, {field}: {after}"),
        (false, true, false) => format!("removed: {what}, {field}: {before}"),
        (true, false, true) => format!("{what}: now {after}"),
        _ => format!("{what} {field} {before} {after}").trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_to_a_rocket_is_told_with_what_it_does() {
        let a = ork::open(ork::FIRST.as_bytes()).unwrap();
        let mut b = a.clone();
        let fins = a.rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap();
        assert!(b.set(&fins.node, "height", "0.02"));
        let (a, b) = (a.write().unwrap(), b.write().unwrap());
        let v = changes(&a, &b).unwrap();
        assert!(v.iter().any(|c| c.0 == "Flight" && c.1 == "Stability"), "{v:?}");
        assert!(changes(&a, &a).unwrap().is_empty());
        assert!(changes(b"not a rocket", &a).is_err());
    }

    /// Two stages, several motors and a motor that is not known here: the numbers are not those of the rocket, and that
    /// stands first and is no "fine".
    #[test]
    fn a_rocket_that_is_not_worked_out_says_so_first() {
        let first = ork::FIRST;
        let stage = &first[first.find("<stage>").unwrap()..first.find("</stage>").unwrap() + "</stage>".len()];
        let two = first.replace(stage, &format!("{stage}{stage}"));
        let four = first.replace("<clusterconfiguration>single<", "<clusterconfiguration>4-ring<");
        let other = first.replace("<designation>D12</designation>", "<designation>G74W</designation>");
        let none = first.replace("<designation>D12</designation>", "<designation></designation>");
        for (file, want) in [(two, "more than one stage"), (four, "several motors"), (other, "instead of Estes G74W"), (none, "the design gives none")] {
            assert_ne!(file, first, "{want}");
            let (r, _, _, _, c) = flown(file.as_bytes()).unwrap();
            assert!(c[0].grade == Grade::Stop && c[0].title == "These results are not for this rocket" && c[0].detail.contains(want), "{want}: {:?} {:?}", c[0].detail, r.left_out);
        }
        assert!(flown(first.as_bytes()).unwrap().4.iter().all(|c| c.grade == Grade::Fine));
    }

    #[test]
    fn a_motor_of_another_maker_with_the_same_name_is_another_motor() {
        let of = |maker: &str| flown(ork::FIRST.replace("<manufacturer>Estes<", &format!("<manufacturer>{maker}<")).as_bytes()).unwrap().4;
        let c = of("Quest");
        assert!(c[0].grade == Grade::Stop && c[0].detail.contains("simulated with Estes D12 instead of Quest D12"), "{:?}", c[0]);
        assert!(of("Estes Industries").iter().all(|c| c.grade == Grade::Fine));
    }

    #[test]
    fn the_table_is_the_flight() {
        let (_, _, l, t, _) = flown(ork::FIRST.as_bytes()).unwrap();
        let text = table(&l, &t);
        let rows: Vec<Vec<f64>> = text.lines().skip(1).map(|r| r.split(',').map(|x| x.parse().unwrap()).collect()).collect();
        let top = rows.iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
        assert!((top[1] - t.top).abs() < 0.5 && (top[0] - t.top_at).abs() < 0.1);
        assert!(top[4] < rows[0][4] - 2000., "the pressure falls on the way up");
    }
}
