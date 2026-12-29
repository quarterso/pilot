//! `pilot standard POINTS.txt` (row 69): level speed, climb, take-off (runway.rs) and landing points of a flight test brought to one mass and one standard
//! altitude, with the uncertainty of each result.
//!
//! At the same lift coefficient (so the same drag coefficient) every force grows with the weight, and speed with the root of
//! weight over density: V' = V sqrt(q r), P' = P q^1.5 r^0.5 and climb' = climb sqrt(q r), with q = standard mass / mass and
//! r = density / standard density. A pressure altimeter counts too little height in warm air, so the true rate of climb is
//! first dHp/dt x T / T_standard. The uncertainty is the root of the sum of squares of what each input's own moves the result.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::{parachute, records, runway};
use serde_json::{json, Value};

pub const HELP: &str = "pilot standard POINTS.txt --mass 2.2 kg --altitude 0 m [--json]
  POINTS.txt: `Uncertainty: 10 m | 1 degC | 0.5 m/s | 0.02 kg | 5 W | 0.1 m/s` (pressure altitude, temperature, true airspeed, mass, power, rate of climb: what you know each to, one standard deviation, 0 for one that you take as exact), then for each steady test point `Level: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W` or `Climb: 1000 m | 18.5 degC | 18 m/s | 2 kg | 400 W | 2 m/s` (the last is the rate of the pressure altitude), and last `End: N`. Pressure altitude is that of an altimeter set to 1013.25 hPa. Power is shaft power, or battery power when motor and propeller work equally well at both conditions.
  Take-off and landing, with a headwind above 0, a tailwind below 0, and a slope above 0 for uphill:
  `Takeoff roll: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 0.5 % | 30 m` (pressure altitude, temperature, true airspeed at lift-off, mass, wind, slope, distance on the ground)    `Landing roll:` the same from touchdown to the stop
  `Takeoff air: 1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 16 m/s | 15 m | 60 m | 4 s` (the first five as before, then true airspeed at the obstacle, its height, distance over the ground from lift-off to it, time)    `Landing air:` the same from the obstacle to touchdown, with the airspeed at touchdown third
  `Ground uncertainty:` and `Air uncertainty:` have the same fields as the points, each what you know that input to. A take-off also needs `Ground resistance: 0.08 | 0.02` (mean drag and friction on the ground as a part of the weight, and its uncertainty) or `Air drag: 0.1 | 0.02` (mean drag in the climb-out as a part of the weight).
  These distances come out for no wind and a level runway. They are means of the whole run, for a propeller whose rpm and pitch are the same at both conditions; a landing counts as one without thrust and with the same braking. A wind of more than a quarter of the airspeed is Not checked.
  Gives speed, power and true rate of climb at the standard mass and altitude, each with its uncertainty (one standard deviation, inputs independent of each other). Same lift coefficient, so Reynolds and Mach number effects are not in it. A point whose mass or air density is more than 20 % from the standard one is given and is Not checked (the choice of Pilot).
  exit 0 reduced, 5 a point is Not checked, 2 bad input";

pub(crate) fn celsius(s: &str) -> Result<f64, String> {
    s.trim().strip_suffix("degC").or_else(|| s.trim().strip_suffix("°C")).and_then(calc::number).ok_or_else(|| format!("\"{s}\" is not a temperature such as 18.5 degC"))
}

fn rate(s: &str) -> Result<f64, String> {
    match s.trim().strip_suffix("ft/min") {
        Some(n) => calc::number(n).map(|v| v * 0.3048 / 60.).ok_or_else(|| format!("\"{s}\" is not a rate of climb such as 500 ft/min")),
        None => calc::speed(s),
    }
}

/// One number in the base unit: 0 pressure altitude, 1 temperature, 2 airspeed, 3 mass, 4 power, 5 rate of climb.
fn input(i: usize, s: &str) -> Result<f64, String> {
    match i {
        0 => calc::length(s),
        1 => celsius(s),
        2 => calc::speed(s),
        3 => parachute::mass(s),
        4 => Ok(field::qty(s, &[Dim::Power], "the power")?.si),
        _ => rate(s),
    }
}

/// Temperature and density of the standard atmosphere below 11 km.
fn standard_air(h: f64) -> (f64, f64) {
    let t = 288.15 - 0.0065 * h;
    (t, 101_325. * (t / 288.15).powf(5.25588) / (287.053 * t))
}

/// Mass ratio and density ratio of a point against the standard.
pub(crate) fn ratios(x: &[f64; 6], mass: f64, density: f64) -> (f64, f64) {
    let (ts, rs) = standard_air(x[0]);
    (mass / x[3], rs * ts / (x[1] + 273.15) / density)
}

/// Speed, power and true rate of climb at the standard mass and density.
fn reduce(x: &[f64; 6], mass: f64, density: f64) -> [f64; 3] {
    let (q, r) = ratios(x, mass, density);
    let climb = x[5] * (x[1] + 273.15) / standard_air(x[0]).0;
    [x[2] * (q * r).sqrt(), x[4] * q.powf(1.5) * r.sqrt(), climb * (q * r).sqrt()]
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--altitude"], &["--json"])?;
    let file = a.file("standard needs a file of test points")?;
    let mass = parachute::mass(a.one("--mass")?.ok_or("--mass is needed: the standard mass")?)?;
    let altitude = calc::length(a.one("--altitude")?.ok_or("--altitude is needed: the standard altitude")?)?;
    let inside = |h: f64| (-500. ..=11_000.).contains(&h);
    if !(mass > 0.) || !inside(altitude) {
        return Err("--mass is above 0, and --altitude from -500 to 11000 m".into());
    }
    let density = standard_air(altitude).1;
    let mut sure: Option<[f64; 6]> = None;
    let mut points = vec![];
    let lines = records::load(file, &[&["uncertainty", "level", "climb"][..], &runway::KEYS[..]].concat())?;
    for l in &lines {
        if runway::KEYS.contains(&l.key.as_str()) {
            continue;
        }
        let (n, shape) = match l.key.as_str() {
            "uncertainty" => (6, "Uncertainty: 10 m | 1 degC | 0.5 m/s | 0.02 kg | 5 W | 0.1 m/s"),
            "level" => (5, "Level: 1000 m | 18.5 degC | 20 m/s | 2 kg | 200 W"),
            _ => (6, "Climb: 1000 m | 18.5 degC | 18 m/s | 2 kg | 400 W | 2 m/s"),
        };
        l.want(n, shape)?;
        let mut x = [0.; 6];
        for (i, s) in l.f.iter().enumerate() {
            x[i] = input(i, s).map_err(|e| format!("{file}: line {}: {e}", l.n))?;
        }
        if l.key == "uncertainty" {
            if x.iter().any(|v| *v < 0.) {
                return Err(format!("{file}: line {}: an uncertainty is 0 or more", l.n));
            }
            if sure.replace(x).is_some() {
                return Err(format!("{file}: line {}: there are two Uncertainty lines", l.n));
            }
            continue;
        }
        if !inside(x[0]) || !(-80. ..=70.).contains(&x[1]) || !(x[2] > 0. && x[3] > 0. && x[4] > 0.) {
            return Err(format!("{file}: line {}: altitude is from -500 to 11000 m, temperature from -80 to 70 degC, and airspeed, mass and power are above 0", l.n));
        }
        if x[5].abs() > x[2] {
            return Err(format!("{file}: line {}: the rate of climb is more than the airspeed", l.n));
        }
        points.push((l.n, l.key == "climb", x));
    }
    // Without a Level or Climb point its Uncertainty line is not needed: runway.rs asks for its own.
    if !points.is_empty() && sure.is_none() {
        return Err(format!("{file}: it has no Uncertainty line. Write what each input is known to"));
    }
    let sure = sure.unwrap_or([0.; 6]);
    if points.iter().any(|(_, _, x)| sure[3] >= x[3] || sure[0] > 1000. || sure[1] > 50.) {
        return Err(format!("{file}: an uncertainty is as large as what it belongs to"));
    }
    let mut notes = vec![format!("Standard: {} kg at {} m, air density {} kg/m3", num(mass), num(altitude), num(density))];
    let mut checks = vec![];
    let mut out: Vec<Value> = vec![];
    for (line, climbs, x) in &points {
        let at = reduce(x, mass, density);
        let mut squares = [0.; 3];
        for i in 0..6 {
            let (mut up, mut down) = (*x, *x);
            up[i] += sure[i];
            down[i] -= sure[i];
            let (u, d) = (reduce(&up, mass, density), reduce(&down, mass, density));
            for k in 0..3 {
                squares[k] += ((u[k] - d[k]) / 2.).powi(2);
            }
        }
        let by = squares.map(f64::sqrt);
        let kind = if *climbs { "Climb" } else { "Level" };
        let mut words = format!("line {line}, {kind}: {} +/- {} m/s, {} +/- {} W", num(at[0]), num(by[0]), num(at[1]), num(by[1]));
        let mut row = json!({"line": line, "kind": kind, "speed_m_s": at[0], "speed_by": by[0], "power_w": at[1], "power_by": by[1]});
        if *climbs {
            words += &format!(", climb {} +/- {} m/s", num(at[2]), num(by[2]));
            row["climb_m_s"] = at[2].into();
            row["climb_by"] = by[2].into();
        }
        notes.push(words);
        out.push(row);
        let (q, r) = ratios(x, mass, density);
        if [q, r].iter().any(|v| !(0.8..=1.25).contains(v)) {
            checks.push(Check::new(&format!("Line {line}"), Res::Not, format!("the standard mass is {} times the mass of the test, and the air was {} times the standard density: too far to rely on", num(q), num(r))));
        }
    }
    let runs = runway::work(&lines, mass, density, &mut notes, &mut checks, &mut out).map_err(|e| format!("{file}: {e}"))?;
    if points.is_empty() && runs == 0 {
        return Err(format!("{file}: it has no test point: Level, Climb, Takeoff roll, Takeoff air, Landing roll or Landing air"));
    }
    Ok(calc::show("Test points at standard conditions", &notes, &checks, json!({"points": out}), a.has("--json")))
}
