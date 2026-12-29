//! `pilot parachute --mass 2 kg --altitude 0 m --cd 1.5 --rate 5 m/s --energy 75 J [--diameter 1.0 m]` (row 146).
//!
//! A canopy in steady descent: weight = drag, m g = 1/2 rho Cd A v^2, with A the nominal canopy area pi D^2 / 4 (the area that
//! the Cd you state is for: Cd must be the one of your canopy by that area). So v = sqrt(2 m g / (rho Cd A)) and the landing
//! energy is m v^2 / 2. For a rate limit, A = 2 m g / (rho Cd v^2); for an energy limit, v = sqrt(2 E / m) and the same. The
//! diameter that holds both is the larger. Air: --density kg/m3, or --altitude of the landing place in the standard atmosphere
//! (ISA, rho = 1.225 (1 - 2.25577e-5 h)^4.25588, h in metres, -500 to 11000; the real density that day differs with the
//! weather). g = 9.80665. Not in it: opening shock, swing, wind drift, the speed before the canopy is full, a canopy that is not
//! round, the mass of the canopy.

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot parachute --mass M --cd CD (--altitude H | --density RHO) [--rate V] [--energy E] [--diameter D] [--json]
  mass: kg, g, lb or oz. Cd: the drag coefficient of YOUR canopy by its nominal area pi D^2 / 4 (stated, never assumed).
  air: --density 1.1 kg/m3, or --altitude 1500 m (or ft) of the landing place in the standard atmosphere, not corrected for weather.
  --rate: the most descent speed you allow (m/s, ft/s, kt, mph, km/h). --energy: the most landing energy (J or ft-lbf), 1/2 m v^2.
  Without --diameter it gives the smallest diameter that holds the limits you gave, and which one rules. With --diameter it
  checks that canopy against each limit you gave: PASS, FAIL with its margin. At least one limit is needed.
  Steady descent only: no opening shock, wind drift or swing.
  exit 0 sized or PASS, 3 FAIL, 2 bad input";

const G: f64 = 9.80665;

pub(crate) fn mass(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    let per = match u.as_str() {
        "kg" => 1.,
        "g" => 1e-3,
        "lb" | "lbs" => 0.45359237,
        "oz" => 0.028349523125,
        "" => return Err(format!("\"{}\" has no unit. Write kg, g, lb or oz", s.trim())),
        _ => return Err(format!("\"{}\": the unit \"{u}\" of a mass is not known. Write kg, g, lb or oz", s.trim())),
    };
    Ok(v * per)
}

fn energy(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    let per = match u.as_str() {
        "j" | "joule" | "joules" => 1.,
        "ft-lbf" | "ftlbf" | "ft-lb" | "ft·lbf" => 1.3558179483314004,
        "" => return Err(format!("\"{}\" has no unit. Write J or ft-lbf", s.trim())),
        _ => return Err(format!("\"{}\": the unit \"{u}\" of an energy is not known. Write J or ft-lbf", s.trim())),
    };
    Ok(v * per)
}

pub(crate) fn density(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    match u.as_str() {
        "kg/m3" | "kg/m^3" | "kg/m³" => Ok(v),
        _ => Err(format!("\"{}\": a density is in kg/m3", s.trim())),
    }
}

fn above_zero(name: &str, v: f64) -> Result<f64, String> {
    if v > 0. { Ok(v) } else { Err(format!("{name} must be above 0")) }
}

/// Diameter of a canopy with this area.
fn diameter(area: f64) -> f64 {
    (4. * area / std::f64::consts::PI).sqrt()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut m, mut alt, mut rho, mut cd, mut rate, mut en, mut dia, mut json) = (None, None, None, None, None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--mass" => m = Some(above_zero("the mass", mass(val()?)?)?),
            "--altitude" => alt = Some(calc::length(val()?)?),
            "--density" => rho = Some(density(val()?).and_then(|r| if r > 0. && r <= 2. { Ok(r) } else { Err(format!("a density of {} kg/m3 is not air you fly in (above 0, at most 2; it is about 1.2 at the ground)", num(r))) })?),
            "--cd" => cd = Some(calc::number(val()?).ok_or("--cd needs a number")?),
            "--rate" => rate = Some(above_zero("the rate limit", calc::speed(val()?)?)?),
            "--energy" => en = Some(above_zero("the energy limit", energy(val()?)?)?),
            "--diameter" => dia = Some(above_zero("the diameter", calc::length(val()?)?)?),
            s => return Err(format!("{s} is not an option of parachute. {HELP}")),
        }
    }
    let m = m.ok_or("parachute needs --mass, with its unit")?;
    let cd = cd.ok_or("parachute needs --cd: the drag coefficient of your canopy is not assumed")?;
    if !(cd > 0. && cd <= 3.) {
        return Err(format!("--cd {cd} is not a drag coefficient of a canopy (above 0, at most 3)"));
    }
    let (rho, air) = match (rho, alt) {
        (Some(r), None) => (r, format!("air density {} kg/m3 as stated", num(r))),
        (None, Some(h)) => {
            if !(-500. ..=11000.).contains(&h) {
                return Err("--altitude is from -500 m to 11000 m (the standard atmosphere used here ends at 11 km)".into());
            }
            (1.225 * (1. - 2.25577e-5 * h).powf(4.25588), format!("standard atmosphere at {} m: air density {} kg/m3 (weather not corrected)", num(h), num(1.225 * (1. - 2.25577e-5 * h).powf(4.25588))))
        }
        (None, None) => return Err("say the air: --altitude of the landing place, or --density in kg/m3".into()),
        (Some(_), Some(_)) => return Err("give --altitude or --density, not both".into()),
    };
    if rate.is_none() && en.is_none() {
        return Err("give a limit: --rate and/or --energy".into());
    }
    let area_for = |v: f64| 2. * m * G / (rho * cd * v * v);
    let mut notes = vec![format!("mass {} kg, Cd {} by the nominal area pi D^2 / 4, {air}", num(m), num(cd)), "steady descent: m g = 1/2 rho Cd A v^2; no opening shock, wind drift or swing".to_string()];
    let mut need: Vec<(&str, f64)> = vec![];
    if let Some(v) = rate {
        need.push(("the descent rate limit", diameter(area_for(v))));
    }
    if let Some(e) = en {
        let v = (2. * e / m).sqrt();
        notes.push(format!("{} J at {} kg is a landing speed of {} m/s", num(e), num(m), num(v)));
        need.push(("the landing energy limit", diameter(area_for(v))));
    }
    let (rules, d_need) = need.iter().fold(("", 0.), |b, x| if x.1 > b.1 { (x.0, x.1) } else { b });
    let mut checks = vec![];
    let mut out = serde_json::json!({"mass_kg": m, "cd": cd, "air_density_kg_m3": rho, "required_diameter_m": d_need, "ruled_by": rules});
    if dia.is_none() {
        notes.push(format!("smallest diameter that holds the limits: {} m ({} ft), ruled by {rules}", num(d_need), num(d_need / 0.3048)));
        for (n, d) in &need {
            notes.push(format!("  {n} alone needs {} m", num(*d)));
        }
    } else if let Some(d) = dia {
        let v = (2. * m * G / (rho * cd * std::f64::consts::PI * d * d / 4.)).sqrt();
        let e = 0.5 * m * v * v;
        notes.push(format!("diameter {} m: descent {} m/s, landing energy {} J. The diameter that holds the limits is {} m", num(d), num(v), num(e), num(d_need)));
        if let Some(lim) = rate {
            let ok = v <= lim + 1e-9 * lim;
            checks.push(Check::new("Descent rate", if ok { Res::Pass } else { Res::Fail }, format!("{} m/s against at most {} m/s, {} m/s {}", num(v), num(lim), num((lim - v).abs()), if ok { "to spare" } else { "too fast" })).numbers(v, lim, lim - v, "m/s"));
        }
        if let Some(lim) = en {
            let ok = e <= lim + 1e-9 * lim;
            checks.push(Check::new("Landing energy", if ok { Res::Pass } else { Res::Fail }, format!("{} J against at most {} J, {} J {}", num(e), num(lim), num((lim - e).abs()), if ok { "to spare" } else { "too much" })).numbers(e, lim, lim - e, "J"));
        }
        out["given_diameter_m"] = serde_json::json!(d);
        out["descent_rate_m_s"] = serde_json::json!(v);
        out["landing_energy_j"] = serde_json::json!(e);
    }
    Ok(calc::show("Parachute", &notes, &checks, out, json))
}
