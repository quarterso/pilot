//! The take-off and landing points of `pilot standard` (row 69): a distance on the ground, or in the air to an obstacle, brought
//! to one mass, one air density, no wind and a level runway, with its uncertainty.
//!
//! All of it is the mean of a run. On the ground: a = (V - wind)^2 / (2 S), and a slope adds or takes g sin(slope). At the same
//! lift coefficient V' = V sqrt(q r), with q = standard mass / mass and r = density / standard density, and drag and friction for
//! each unit of weight (k) stay the same. The thrust of a propeller at the same rpm goes with the density, so for a take-off
//! a' + g k = (a + g k) / (q r). A landing has no thrust, so its a stays. Then S' = V'^2 / (2 a').
//! In the air: e = (h + change of V^2 / 2g) / (S + wind t) is the mean excess of force for each unit of weight, and
//! e' + k = (e + k) / (q r) for a take-off, e' = e for a landing without thrust.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Dim};
use crate::records::Line;
use crate::standard::{celsius, ratios};
use serde_json::{json, Value};

const G: f64 = 9.80665;

pub(crate) const KEYS: [&str; 8] = ["takeoff roll", "landing roll", "takeoff air", "landing air", "ground uncertainty", "air uncertainty", "ground resistance", "air drag"];
const GROUND: &str = "1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 0.5 % | 30 m";
const AIR: &str = "1000 m | 18.5 degC | 14 m/s | 2 kg | 2 m/s | 16 m/s | 15 m | 60 m | 4 s";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    TakeoffRoll,
    LandingRoll,
    TakeoffAir,
    LandingAir,
}

impl Kind {
    fn of(key: &str) -> Option<Kind> {
        Some(match key {
            "takeoff roll" => Kind::TakeoffRoll,
            "landing roll" => Kind::LandingRoll,
            "takeoff air" => Kind::TakeoffAir,
            "landing air" => Kind::LandingAir,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Kind::TakeoffRoll => "Takeoff roll",
            Kind::LandingRoll => "Landing roll",
            Kind::TakeoffAir => "Takeoff air",
            Kind::LandingAir => "Landing air",
        }
    }

    fn ground(self) -> bool {
        matches!(self, Kind::TakeoffRoll | Kind::LandingRoll)
    }
}

/// The fields in base units: altitude, temperature, airspeed on leaving or touching the ground, mass, headwind, and then slope and
/// roll, or airspeed at the obstacle, its height, the distance over the ground and the time.
fn read(l: &Line, ground: bool) -> Result<Vec<f64>, String> {
    let (n, shape) = if ground { (7, GROUND) } else { (9, AIR) };
    l.want(n, &format!("{}: {shape}", l.key))?;
    l.f.iter()
        .enumerate()
        .map(|(i, s)| {
            match i {
                0 => calc::length(s),
                1 => celsius(s),
                2 | 4 => calc::speed(s),
                3 => crate::parachute::mass(s),
                5 if ground => field::qty(s, &[Dim::Ratio], "the slope").map(|q| q.si),
                5 => calc::speed(s),
                8 => field::qty(s, &[Dim::Time], "the time").map(|q| q.si),
                _ => calc::length(s),
            }
            .map_err(|e| format!("line {}: {e}", l.n))
        })
        .collect()
}

/// Airspeed and distance at the standard mass and density, without wind and slope. None when the numbers do not belong together:
/// an aircraft that would not get faster, or not climb.
fn reduce(kind: Kind, x: &[f64], k: f64, mass: f64, density: f64) -> Option<[f64; 2]> {
    let (q, r) = ratios(&[x[0], x[1], x[2], x[3], 0., 0.], mass, density);
    let grows = q * r;
    let (v, wind) = (x[2], x[4]);
    let speed = v * grows.sqrt();
    let distance = if kind.ground() {
        let uphill = G * x[5] / (1. + x[5] * x[5]).sqrt();
        let net = (v - wind).powi(2) / (2. * x[6]);
        let a = if kind == Kind::TakeoffRoll { (net + uphill + G * k) / grows - G * k } else { net - uphill };
        if !(a > 0.) || !(v > wind) {
            return None;
        }
        speed * speed / (2. * a)
    } else {
        let still = x[7] + wind * x[8];
        // Height for the speed that is won on the way up, or lost on the way down: both are the speed at the obstacle above that at the ground.
        let faster = (x[5] * x[5] - v * v) / (2. * G);
        let e = (x[6] + faster) / still;
        let e = if kind == Kind::TakeoffAir { (e + k) / grows - k } else { e };
        let high = x[6] + faster * grows;
        if !(still > 0.) || !(e > 0.) || !(high > 0.) {
            return None;
        }
        high / e
    };
    (speed.is_finite() && distance.is_finite()).then_some([speed, distance])
}

/// The points in the lines: words, checks and rows are added. Gives how many there were.
pub(crate) fn work(lines: &[Line], mass: f64, density: f64, notes: &mut Vec<String>, checks: &mut Vec<Check>, out: &mut Vec<Value>) -> Result<usize, String> {
    let one = |key: &str| -> Result<Option<&Line>, String> {
        let mine: Vec<&Line> = lines.iter().filter(|l| l.key == key).collect();
        if mine.len() > 1 { Err(format!("line {}: {key} is written twice", mine[1].n)) } else { Ok(mine.first().copied()) }
    };
    // How well each input is known, for the ground and for the air, and the resistance with its uncertainty.
    let sure = |key: &str, ground: bool| -> Result<Option<Vec<f64>>, String> {
        let Some(l) = one(key)? else { return Ok(None) };
        let v = read(l, ground)?;
        if v.iter().any(|x| *x < 0.) { Err(format!("line {}: an uncertainty is 0 or more", l.n)) } else { Ok(Some(v)) }
    };
    let part = |key: &str| -> Result<Option<(f64, f64)>, String> {
        let Some(l) = one(key)? else { return Ok(None) };
        l.want(2, &format!("{key}: 0.08 | 0.02"))?;
        match (calc::number(&l.f[0]), calc::number(&l.f[1])) {
            (Some(k), Some(by)) if (0. ..1.).contains(&k) && by >= 0. => Ok(Some((k, by))),
            _ => Err(format!("line {}: {key} is a part of the weight from 0 to 1, and its uncertainty", l.n)),
        }
    };
    let (sure_ground, sure_air) = (sure("ground uncertainty", true)?, sure("air uncertainty", false)?);
    let (rolls, drags) = (part("ground resistance")?, part("air drag")?);
    let mut count = 0;
    for l in lines {
        let Some(kind) = Kind::of(&l.key) else { continue };
        count += 1;
        let x = read(l, kind.ground())?;
        let bad = |why: &str| Err(format!("line {}: {why}", l.n));
        if !(-500. ..=11_000.).contains(&x[0]) || !(-80. ..=70.).contains(&x[1]) || !(x[2] > 0. && x[3] > 0.) {
            return bad("altitude is from -500 to 11000 m, temperature from -80 to 70 degC, and airspeed and mass are above 0");
        }
        if kind.ground() && !(x[5].abs() <= 0.1 && x[6] > 0.) {
            return bad("the slope is 10 % at most, and the roll is above 0");
        }
        if !kind.ground() && !(x[5] > 0. && x[6] > 0. && x[7] > 0. && x[8] > 0.) {
            return bad("the airspeed at the obstacle, its height, the distance and the time are above 0");
        }
        let (by, by_key) = if kind.ground() { (&sure_ground, "Ground uncertainty") } else { (&sure_air, "Air uncertainty") };
        let by = by.as_ref().ok_or_else(|| format!("line {}: there is no {by_key} line. Write what each input is known to", l.n))?;
        let takeoff = matches!(kind, Kind::TakeoffRoll | Kind::TakeoffAir);
        let (k, k_by) = match (takeoff, if kind.ground() { rolls } else { drags }) {
            (false, _) => (0., 0.),
            (true, Some(k)) => k,
            (true, None) => return bad(if kind.ground() { "a take-off needs the line Ground resistance: 0.08 | 0.02" } else { "a take-off needs the line Air drag: 0.1 | 0.02" }),
        };
        let name = format!("Line {}, {}", l.n, kind.word());
        let Some(at) = reduce(kind, &x, k, mass, density) else {
            checks.push(Check::new(&name, Res::Not, "these numbers do not belong together at the standard: the aircraft would not get faster, stop or climb. Check wind, slope and distance"));
            continue;
        };
        let mut squares = [0.; 2];
        let mut lost = false;
        for i in 0..=x.len() {
            let step = |way: f64| -> Option<[f64; 2]> {
                let mut y = x.clone();
                let mut k = k;
                if i < y.len() { y[i] += way * by[i] } else { k += way * k_by }
                (y[3] > 0.).then(|| reduce(kind, &y, k, mass, density)).flatten()
            };
            match (step(1.), step(-1.)) {
                (Some(u), Some(d)) => (0..2).for_each(|m| squares[m] += ((u[m] - d[m]) / 2.).powi(2)),
                _ => lost = true,
            }
        }
        let (speed_by, distance_by) = (squares[0].sqrt(), squares[1].sqrt());
        let place = if kind == Kind::LandingRoll || kind == Kind::LandingAir { "touchdown" } else { "lift-off" };
        notes.push(format!("line {}, {}: {place} at {} +/- {} m/s, distance {} +/- {} m", l.n, kind.word(), num(at[0]), num(speed_by), num(at[1]), num(distance_by)));
        out.push(json!({"line": l.n, "kind": kind.word(), "speed_m_s": at[0], "speed_by": speed_by, "distance_m": at[1], "distance_by": distance_by}));
        let (q, r) = ratios(&[x[0], x[1], x[2], x[3], 0., 0.], mass, density);
        let mut why = vec![];
        if [q, r].iter().any(|v| !(0.8..=1.25).contains(v)) {
            why.push(format!("the standard mass is {} times the mass of the test, and the air was {} times the standard density: too far to rely on", num(q), num(r)));
        }
        if x[4].abs() > 0.25 * x[2] {
            why.push("the wind was more than a quarter of the airspeed".to_string());
        }
        if lost || distance_by > 0.5 * at[1] {
            why.push("the inputs are not known well enough for a distance".to_string());
        }
        if !why.is_empty() {
            checks.push(Check::new(&name, Res::Not, why.join("; ")));
        }
    }
    Ok(count)
}
