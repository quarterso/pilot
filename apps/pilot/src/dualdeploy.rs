//! `pilot dualdeploy` (row 147): a dual deploy recovery planned, and the black powder of each ejection charge sized.
//!
//! Way down: at every height the rocket falls at its steady speed, m g = 1/2 rho Cd A v^2, in the standard atmosphere, under
//! the drogue from apogee to the main, and under the main alone from there. Time is the sum of dh / v, and drift is time
//! times wind. Charge: the gas has to push the bay apart, p A = factor x (pins + friction), and p V = m R T gives the mass.
//! R = 22.16 ft lbf/(lbm R) and T = 3307 R are the usual numbers for FFFFg black powder: R T = 219048 J/kg.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::parachute;
use crate::rocket::shape::Air;
use serde_json::{json, Value};

pub const HELP: &str = "pilot dualdeploy --mass 3 kg --apogee 1000 m --main-at 150 m --ground 0 m --drogue \"0.5 m | 1.5\" --main \"2 m | 2\" --max-at-main 25 m/s --max-landing 6 m/s [--wind 5 m/s --max-drift 700 m] --bay \"NAME | 98 mm | 300 mm | 3 x 150 N | 40 N\" [--bay ...] --factor 1.5 [--max-pressure 150 kPa] [--json]
  mass: the rocket after the burn. Heights are above the pad; --ground is the pad above sea level. --drogue and --main: diameter and drag coefficient by the nominal area pi D^2 / 4, of YOUR canopies. --max-at-main: the fastest that the main may open. --bay: inner diameter, free length, shear pins (count x the force that breaks one, or none) and the friction of the joint. --factor: how many times the force of pins and friction the charge must give, 1 or more. --max-pressure: what your tube and bulkheads hold; without it each bay is Not checked.
  Steady descent in the standard atmosphere, the main alone after it opens, the same wind at all heights; the height lost while a canopy opens, opening shock and swing are not in it. The charge is FFFFg black powder that burns whole in a closed bay; leaks, vent holes and heat lost are not in it. It is a first size for a ground test, never a replacement for one. Black powder can burn badly in thin air: with the apogee above 6000 m over the sea the charges are Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;
/// J/kg: 22.16 x 3307 ft lbf/lbm.
const POWDER: f64 = 22.16 * 3307. * 1.355_817_948_331_400_4 / 0.453_592_37;
const THIN_AIR: f64 = 6000.;

struct Canopy {
    /// Cd times area.
    drag: f64,
}

fn canopy(text: &str, flag: &str) -> Result<Canopy, String> {
    let shape = || format!("{flag} is written as \"0.5 m | 1.5\": diameter and drag coefficient");
    let (d, cd) = text.split_once('|').ok_or_else(shape)?;
    let d = field::positive(field::qty(d, &[Dim::Length], flag)?, flag)?.si;
    let cd = calc::number(cd).filter(|c| *c > 0. && *c <= 3.).ok_or_else(|| format!("{flag}: the drag coefficient is a number above 0 and at most 3"))?;
    Ok(Canopy { drag: cd * std::f64::consts::PI * d * d / 4. })
}

fn steady(mass: f64, c: &Canopy, height: f64, ground: f64) -> f64 {
    (2. * mass * G / (Air::at(height, ground, 0.).density * c.drag)).sqrt()
}

/// Seconds from one height down to a lower one.
fn fall(mass: f64, c: &Canopy, from: f64, to: f64, ground: f64) -> f64 {
    const N: usize = 2000;
    let d = (from - to) / N as f64;
    (0..N).map(|i| d / steady(mass, c, to + (i as f64 + 0.5) * d, ground)).sum()
}

fn pressure(text: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(text)?;
    let per = match u.as_str() {
        "pa" => 1.,
        "kpa" => 1e3,
        "bar" => 1e5,
        "psi" => 6_894.757_293_168,
        _ => return Err(format!("--max-pressure: \"{text}\" is a pressure in Pa, kPa, bar or psi")),
    };
    if v > 0. { Ok(v * per) } else { Err("--max-pressure must be above 0".into()) }
}

struct Bay {
    name: String,
    area: f64,
    volume: f64,
    /// What holds the joint together, N.
    hold: f64,
}

fn bay(text: &str) -> Result<Bay, String> {
    let f: Vec<&str> = text.split('|').map(str::trim).collect();
    let [name, dia, long, pins, rub] = f.as_slice() else {
        return Err(format!("--bay \"{text}\": write NAME | inner diameter | free length | 3 x 150 N | friction"));
    };
    if name.is_empty() {
        return Err("--bay: the bay has no name".into());
    }
    let what = format!("--bay {name}");
    let size = |t: &str| -> Result<f64, String> { Ok(field::positive(field::qty(t, &[Dim::Length], &what)?, &what)?.si) };
    let (dia, long) = (size(dia)?, size(long)?);
    let force = |t: &str| -> Result<f64, String> {
        let q = field::qty(t, &[Dim::Force], &what)?;
        if q.si < 0. { Err(format!("{what}: a force is not below 0")) } else { Ok(q.si) }
    };
    let pins = if pins.eq_ignore_ascii_case("none") {
        0.
    } else {
        let (n, one) = pins.split_once(" x ").ok_or_else(|| format!("{what}: shear pins are written as 3 x 150 N, or none"))?;
        let n = calc::number(n).filter(|n| *n >= 1. && n.fract() == 0.).ok_or_else(|| format!("{what}: \"{n}\" is not a number of pins"))?;
        n * force(one)?
    };
    let hold = pins + force(rub)?;
    if !(hold > 0.) {
        return Err(format!("{what}: nothing holds this joint, so there is no force to size a charge for"));
    }
    let area = std::f64::consts::PI * dia * dia / 4.;
    Ok(Bay { name: name.to_string(), area, volume: area * long, hold })
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--apogee", "--main-at", "--ground", "--drogue", "--main", "--max-at-main", "--max-landing", "--wind", "--max-drift", "--bay", "--factor", "--max-pressure"], &["--json"])?;
    if !a.pos.is_empty() {
        return Err(format!("dualdeploy takes no file: {}", a.pos.join(", ")));
    }
    let need = |k: &str| -> Result<&str, String> { a.one(k)?.ok_or_else(|| format!("{k} is needed")) };
    let height = |k: &str| -> Result<f64, String> { calc::length(need(k)?).map_err(|e| format!("{k}: {e}")) };
    let limit = |k: &str| -> Result<f64, String> {
        let v = calc::speed(need(k)?).map_err(|e| format!("{k}: {e}"))?;
        if v > 0. { Ok(v) } else { Err(format!("{k} must be above 0")) }
    };
    let mass = parachute::mass(need("--mass")?)?;
    if !(mass > 0.) {
        return Err("--mass must be above 0".into());
    }
    let (apogee, main_at, ground) = (height("--apogee")?, height("--main-at")?, height("--ground")?);
    if !(main_at > 0. && main_at < apogee) {
        return Err("--main-at is above 0 and below --apogee".into());
    }
    if ground < 0. || ground + apogee > 11_000. {
        return Err("--ground is 0 or more, and the apogee at most 11000 m above the sea".into());
    }
    let (drogue, main) = (canopy(need("--drogue")?, "--drogue")?, canopy(need("--main")?, "--main")?);
    let (most_open, most_land) = (limit("--max-at-main")?, limit("--max-landing")?);
    let drift = match (a.one("--wind")?, a.one("--max-drift")?) {
        (None, None) => None,
        (Some(w), Some(d)) => {
            let (w, d) = (calc::speed(w).map_err(|e| format!("--wind: {e}"))?, calc::length(d).map_err(|e| format!("--max-drift: {e}"))?);
            if w < 0. || !(d > 0.) {
                return Err("--wind is 0 or more, and --max-drift is above 0".into());
            }
            Some((w, d))
        }
        _ => return Err("--wind and --max-drift go together".into()),
    };
    let bays = a.all("--bay").into_iter().map(bay).collect::<Result<Vec<_>, _>>()?;
    if bays.is_empty() {
        return Err("--bay is needed, one for each ejection charge".into());
    }
    if bays.iter().enumerate().any(|(i, b)| bays[..i].iter().any(|c| c.name.eq_ignore_ascii_case(&b.name))) {
        return Err("two bays have one name".into());
    }
    let factor = calc::number(need("--factor")?).filter(|f| *f >= 1.).ok_or("--factor is a number, 1 or more")?;
    let most_pressure = a.one("--max-pressure")?.map(pressure).transpose()?;

    let (at_apogee, at_main, landing) = (steady(mass, &drogue, apogee, ground), steady(mass, &drogue, main_at, ground), steady(mass, &main, 0., ground));
    let (t1, t2) = (fall(mass, &drogue, apogee, main_at, ground), fall(mass, &main, main_at, 0., ground));
    let mut notes = vec![
        format!("Under the drogue: {} m/s near apogee, {} m/s where the main opens, {} s", num(at_apogee), num(at_main), num(t1)),
        format!("Under the main: {} m/s at landing, {} s. {} s from apogee to landing", num(landing), num(t2), num(t1 + t2)),
    ];
    let held = |name: &str, v: f64, most: f64, unit: &str| Check::new(name, if field::over(v, most) { Res::Fail } else { Res::Pass }, format!("{} {unit}, at most {} {unit}", num(v), num(most))).numbers(v, most, most - v, unit);
    let mut checks = vec![held("Speed when the main opens", at_main, most_open, "m/s"), held("Landing speed", landing, most_land, "m/s")];
    match drift {
        Some((w, d)) => checks.push(held("Drift", w * (t1 + t2), d, "m")),
        None => notes.push("Drift: not calculated. Give --wind and --max-drift".into()),
    }
    let mut out: Vec<Value> = vec![];
    for b in &bays {
        let force = factor * b.hold;
        let p = force / b.area;
        let powder = p * b.volume / POWDER;
        notes.push(format!("Charge {}: {} g of FFFFg black powder for {} N, which is {} kPa ({} psi) in {} cm3. Test it on the ground before flight", b.name, num(powder * 1e3), num(force), num(p / 1e3), num(p / 6_894.757_293_168), num(b.volume * 1e6)));
        let name = format!("Pressure in {}", b.name);
        checks.push(if ground + apogee > THIN_AIR {
            Check::new(&name, Res::Not, "above 6000 m black powder can burn badly in the thin air, so this size cannot be relied on")
        } else if let Some(m) = most_pressure {
            held(&name, p / 1e3, m / 1e3, "kPa")
        } else {
            Check::new(&name, Res::Not, format!("{} kPa. Give --max-pressure, what the tube and its bulkheads hold", num(p / 1e3)))
        });
        out.push(json!({"bay": b.name, "force_n": force, "pressure_pa": p, "powder_g": powder * 1e3}));
    }
    let extra = json!({"speed_at_main_m_s": at_main, "landing_m_s": landing, "drogue_s": t1, "main_s": t2, "charges": out});
    Ok(calc::show("Dual deploy", &notes, &checks, extra, a.has("--json")))
}
