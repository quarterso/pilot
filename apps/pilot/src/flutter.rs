//! `pilot flutter --shear-modulus 2.6 GPa --root-chord 150 mm --tip-chord 75 mm --span 100 mm --thickness 3 mm --max-speed 250 m/s --factor 1.5`
//! (row 87): the flutter speed of a rocket fin, and its strength, against the highest speed of the flight.
//!
//! THE FORMULA, AS I RECALL IT. NACA TN 4197 was NOT opened here. The form that rocketry uses for the flutter speed of a trapezoidal
//! fin fixed at its root is
//!   Vf = a * sqrt( G / ( 1.337 * AR^3 * P * (lambda + 1) / ( (AR + 2) * (t / c)^3 ) ) )
//! with a the speed of sound and P the static pressure at the altitude (standard atmosphere), G the shear modulus of the fin material,
//! AR = b^2 / S the aspect ratio of one fin (b its span, S its area, (root + tip chord) / 2 times b), lambda = tip chord / root chord,
//! t the thickness and c the root chord. I am fairly sure of the form and of the number 1.337, and not certain; the output says so.
//! The report writes it as G / (39.3 AR^3 / ((t/c)^3 (AR + 2)) * (lambda + 1) / 2 * P / P0), G in psi. 39.3 / 14.696 / 2 is 1.337:
//! the halving of (lambda + 1) is in that number already. An older form of the hobby formula halves it a second time, which puts
//! the flutter speed sqrt(2) too high.
//! It is the flutter speed of a thin flat fin of one material. It does not know a fin that is swept (only the two chords, the span and
//! the thickness go in), a fin of composite layers, a fin whose root is not rigid (a tube that gives way), a fin with a bonded edge
//! that holds less than the fin, or the heat of a fast flight.
//! Pilot's own limits for using it (Pilot's choice, not the report's, and printed): the tip chord is at most the root chord (lambda 0 to
//! 1), AR from 0.2 to 4, t / c from 0.005 to 0.1, and a Mach number of 1 or less at the speed and altitude that are judged. Outside any
//! of them the flutter check is Not checked: never PASS and never FAIL, since the formula says nothing there; a sample above Mach 1 is left out of the
//! check in the same way (the others still count, and a FAIL among them stands, but a PASS needs none above Mach 1). Within the limits it can still be wrong by the error of the formula; the factor is
//! yours (--factor 1.5 means that the flutter speed must be at least 1.5 times the highest speed).
//! Atmosphere: the standard atmosphere, 288.15 K and 101325 Pa at sea level, 6.5 K per km up to 11 km, 216.65 K up to 20 km, R 287.05287,
//! gamma 1.4, g 9.80665. Above 20 km the values of 20 km are used (the flutter speed only rises with height, so that is the cautious side);
//! below -1000 m is Not checked. The speed: --max-speed (and --at-altitude, sea level when it is not typed: the lowest flutter speed of a
//! flight is at the lowest height, so that is the cautious side) or --sim FLIGHT.csv with --speed and --altitude columns (a
//! simulation of the flight: every sample is judged at its own height, a speed below 0 (a fall) by its size, and the worst ratio counts; the height is taken as above sea
//! level, plus --launch-altitude when typed).
//! Strength (only with --allowable): the root of the fin as a plate fixed at its root under a uniform pressure --load on one face: the
//! bending moment at the root is p c_root b^2 (1/2 - (1 - lambda) / 3), the section modulus c_root t^2 / 6, so the stress is
//! 6 p b^2 (1/2 - (1 - lambda) / 3) / t^2. The glue, the fillet and the stress at the corner are not modelled. The stress must be at
//! most --allowable (yours, with its own safety); exactly equal passes.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot flutter --shear-modulus 2.6 GPa --root-chord 150 mm --tip-chord 75 mm --span 100 mm --thickness 3 mm --factor 1.5 (--max-speed 250 m/s [--at-altitude 1500 m] | --sim FLIGHT.csv --speed COLUMN --altitude COLUMN [--launch-altitude 300 m]) [--load 5 kPa --allowable 20 MPa] [--json]
  flutter speed of a trapezoidal rocket fin by the formula that rocketry takes from NACA TN 4197, as I recall it (the report was not opened), in the standard atmosphere, against the highest speed times your factor; and, with --allowable, the root bending stress under a uniform pressure. Outside the limits of the formula (printed) the flutter check is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const R: f64 = 287.052_87;
const G0: f64 = 9.80665;

/// Temperature (K), pressure (Pa) and speed of sound (m/s) at an altitude in the standard atmosphere; None below -1000 m.
fn isa(h: f64) -> Option<(f64, f64, f64)> {
    if h < -1000. {
        return None;
    }
    let h = h.min(20_000.);
    let (t0, p0, l) = (288.15, 101_325., 0.0065);
    let (t, p) = if h <= 11_000. {
        let t = t0 - l * h;
        (t, p0 * (t / t0).powf(G0 / (R * l)))
    } else {
        let p11 = p0 * (216.65 / t0).powf(G0 / (R * l));
        (216.65, p11 * (-G0 * (h - 11_000.) / (R * 216.65)).exp())
    };
    Some((t, p, (1.4 * R * t).sqrt()))
}

fn pressure(s: &str, what: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("{what}: {e}"))?;
    let per = match u.as_str() {
        "pa" => 1.,
        "kpa" => 1e3,
        "mpa" => 1e6,
        "gpa" => 1e9,
        "psi" => 6_894.757_293_168,
        "" => return Err(format!("{what}: \"{}\" has no unit. Write Pa, kPa, MPa, GPa or psi", s.trim())),
        _ => return Err(format!("{what}: the unit \"{u}\" of \"{}\" is not a pressure. Write Pa, kPa, MPa, GPa or psi", s.trim())),
    };
    if !(v * per > 0.) {
        return Err(format!("{what}: the value must be above 0"));
    }
    Ok(v * per)
}

fn length(a: &Args, k: &str, what: &str) -> Result<f64, String> {
    let q = a.q(k, &[Dim::Length])?.ok_or_else(|| format!("give {what}: {k} 100 mm"))?;
    Ok(field::positive(q, k)?.si)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--shear-modulus", "--root-chord", "--tip-chord", "--span", "--thickness", "--factor", "--max-speed", "--at-altitude", "--sim", "--speed", "--altitude", "--launch-altitude", "--load", "--allowable", "--time"], &["--json"])?;
    if !a.pos.is_empty() {
        return Err(format!("flutter takes only flags, and \"{}\" is none", a.pos.join(" ")));
    }
    let g = pressure(a.one("--shear-modulus")?.ok_or("give the shear modulus of the fin material: --shear-modulus 2.6 GPa. It is yours: Pilot does not know the material")?, "--shear-modulus")?;
    let (cr, ct_raw, b, t) = (length(&a, "--root-chord", "the root chord")?, a.q("--tip-chord", &[Dim::Length])?.ok_or("give the tip chord: --tip-chord 75 mm (0 mm for a point)")?, length(&a, "--span", "the span of the fin")?, length(&a, "--thickness", "the thickness of the fin")?);
    if ct_raw.si < 0. {
        return Err("--tip-chord cannot be below 0".into());
    }
    let ct = ct_raw.si;
    let factor = a.one("--factor")?.ok_or("give the factor that the flutter speed must have over the highest speed: --factor 1.5")?;
    let factor = calc::number(factor).filter(|f| *f > 0.).ok_or("--factor is a number above 0, such as 1.5")?;
    let sim = a.one("--sim")?;
    let (max_speed, at_alt) = (a.q("--max-speed", &[Dim::Speed])?, a.q("--at-altitude", &[Dim::Length])?);
    if sim.is_some() == max_speed.is_some() {
        return Err("give the highest speed either typed (--max-speed 250 m/s) or from a simulation (--sim FLIGHT.csv --speed COLUMN --altitude COLUMN), and not both".into());
    }
    if sim.is_none() && (a.one("--speed")?.is_some() || a.one("--altitude")?.is_some() || a.one("--launch-altitude")?.is_some()) {
        return Err("--speed, --altitude and --launch-altitude are for --sim".into());
    }
    if sim.is_some() && at_alt.is_some() {
        return Err("--at-altitude is for --max-speed; a simulation has its own altitudes".into());
    }
    let allowable = a.one("--allowable")?.map(|s| pressure(s, "--allowable")).transpose()?;
    let load = a.one("--load")?.map(|s| pressure(s, "--load")).transpose()?;
    if allowable.is_some() != load.is_some() {
        return Err("the strength check needs both --load 5 kPa (the pressure on the fin) and --allowable 20 MPa (the stress it may carry)".into());
    }
    let s_area = (cr + ct) / 2. * b;
    let (ar, lam, tc) = (b * b / s_area, ct / cr, t / cr);
    // The points to judge: (speed, altitude, label).
    let mut pts: Vec<(f64, f64, String)> = vec![];
    let mut notes = vec![];
    let mut doubts: Vec<String> = vec![];
    if let Some(v) = &max_speed {
        let h = at_alt.as_ref().map_or(0., |q| q.si);
        notes.push(format!("the highest speed {} at {} m{}", v.show(v.si), num(h), if at_alt.is_some() { "" } else { " (no altitude typed: sea level, where the flutter speed is lowest)" }));
        pts.push((v.si, h, "the highest speed".to_string()));
    } else if let Some(f) = sim {
        let log = field::open(f, a.one("--time")?)?;
        let cn = a.one("--speed")?.ok_or("--sim needs --speed COLUMN: the speed of the flight")?;
        let hn = a.one("--altitude")?.ok_or("--sim needs --altitude COLUMN: the altitude of the flight")?;
        let (sk, ss) = field::find(&log, cn)?;
        let (hk, hs) = field::find(&log, hn)?;
        field::sound(sk, ss)?;
        field::sound(hk, hs)?;
        if ss.t != hs.t {
            return Err("the speed and the altitude have other times: they must share one time base".into());
        }
        let (su, hu) = (field::signal_unit(&log, sk, None)?, field::signal_unit(&log, hk, None)?);
        if su.dim != Some(Dim::Speed) {
            return Err(format!("\"{sk}\" is in {}, which is not a speed", su.text));
        }
        if hu.dim != Some(Dim::Length) {
            return Err(format!("\"{hk}\" is in {}, which is not a length", hu.text));
        }
        let launch = a.q("--launch-altitude", &[Dim::Length])?.map_or(0., |q| q.si);
        if ss.t.len() < 5 {
            return Err(format!("{f}: only {} samples: at least 5 are needed", ss.t.len()));
        }
        for k in 0..ss.t.len() {
            // A vertical speed is below 0 on the way down, and the air passes the fin as fast.
            pts.push(((ss.v[k] * su.per).abs(), hs.v[k] * hu.per + launch, format!("the sample at {} s", num(ss.t[k]))));
        }
        if let Some(w) = field::doubt(&log, &[sk.as_str(), hk.as_str()]) {
            doubts.push(w);
        }
        doubts.extend(field::partial(&log, sk, ss, f64::NEG_INFINITY, f64::INFINITY));
        if let Some(g) = field::first_gap(&ss.t) {
            doubts.push(field::gap_words(g, "the simulation"));
        }
        notes.push(format!("simulation {f}: {} samples; \"{sk}\" and \"{hk}\"; the altitude is taken as above sea level{}", ss.t.len(), if a.one("--launch-altitude")?.is_some() { " plus the launch altitude typed" } else { " (add --launch-altitude if it is above the launch site)" }));
    }
    // The geometry is within the limits of the formula, or not.
    let mut outside: Vec<String> = vec![];
    if lam > 1. {
        outside.push(format!("the tip chord is longer than the root chord (taper {})", num(lam)));
    }
    if !(0.2..=4.).contains(&ar) {
        outside.push(format!("the aspect ratio of the fin is {}, outside 0.2 to 4", num(ar)));
    }
    if !(0.005..=0.1).contains(&tc) {
        outside.push(format!("the thickness over the root chord is {}, outside 0.005 to 0.1", num(tc)));
    }
    notes.push(format!("fin: root chord {} m, tip chord {} m, span {} m, thickness {} m; area {} m2, aspect ratio {}, taper {}, thickness over chord {}; shear modulus {} Pa", num(cr), num(ct), num(b), num(t), num(s_area), num(ar), num(lam), num(tc), num(g)));
    notes.push("flutter: Vf = a sqrt(G / (1.337 AR^3 P (lambda + 1) / ((AR + 2) (t/c)^3))), as I recall it from the formula that rocketry takes from NACA TN 4197; the report was NOT opened and I am not certain of it. Limits of use are Pilot's own: taper 0 to 1, aspect ratio 0.2 to 4, thickness over chord 0.005 to 0.1, Mach 1 or less".to_string());
    let mut checks = vec![];
    let mut extra = json!({"aspect_ratio": ar, "taper": lam, "thickness_over_chord": tc, "area_m2": s_area, "factor": factor});
    // Flutter at each point. Outside the limits of the formula it says nothing, either way: Not checked, and never a FAIL from it.
    let k_geom = 1.337 * ar.powi(3) * (lam + 1.) / ((ar + 2.) * tc.powi(3));
    let mut worst: Option<(f64, f64, f64, f64, String)> = None;
    let mut beaten = false;
    let mut mach_out: Option<(f64, String)> = None;
    let mut cold = false;
    if outside.is_empty() {
        for (v, h, label) in &pts {
            if !(*v > 0.) {
                continue;
            }
            let Some((_, p, a_s)) = isa(*h) else {
                cold = true;
                continue;
            };
            let mach = v / a_s;
            if mach > 1. {
                // The formula is not used here: this sample neither passes nor fails.
                if mach_out.as_ref().is_none_or(|m| mach > m.0) {
                    mach_out = Some((mach, label.clone()));
                }
                continue;
            }
            let vf = a_s * (g / (k_geom * p)).sqrt();
            let ratio = vf / v;
            if ratio < factor - 1e-9 * factor {
                beaten = true;
            }
            if worst.as_ref().is_none_or(|w| ratio < w.0) {
                worst = Some((ratio, vf, *v, *h, label.clone()));
            }
        }
    }
    let name = "Flutter speed";
    match &worst {
        None => {
            let why = if !outside.is_empty() {
                outside.join("; ")
            } else if let Some((m, l)) = &mach_out {
                format!("{l} is at Mach {}: the formula is not used above Mach 1, and no speed is below it", num(*m))
            } else if cold {
                "the altitude is below -1000 m: outside the standard atmosphere of Pilot".to_string()
            } else {
                "no speed above 0: nothing to judge".to_string()
            };
            checks.push(Check::new(name, Res::Not, why));
        }
        Some((ratio, vf, v, h, label)) => {
            let mut d = doubts.clone();
            if let Some((m, l)) = &mach_out {
                d.push(format!("{l} is at Mach {}: the formula is not used above Mach 1", num(*m)));
            }
            if cold {
                d.push("a sample is below -1000 m".to_string());
            }
            let text = format!("the flutter speed is {} m/s at {} ({} m/s, {} m): {} times the speed there; at least {} times is wanted, margin {} m/s (formula as I recall it, not checked against the report)", num(*vf), label, num(*v), num(*h), num(*ratio), num(factor), num(vf - factor * v));
            extra["flutter_speed_m_s"] = json!(vf);
            extra["worst_speed_m_s"] = json!(v);
            extra["worst_altitude_m"] = json!(h);
            extra["ratio"] = json!(ratio);
            checks.push(field::make(name, beaten, &d, text, Some((*vf, factor * v, vf - factor * v, "m/s"))));
        }
    }
    if let (Some(p), Some(al)) = (load, allowable) {
        let sigma = 6. * p * b * b * (0.5 - (1. - lam) / 3.) / (t * t);
        let text = format!("the stress at the root is {} MPa under {} kPa on one face, at most {} MPa is allowed, margin {} MPa (a plate fixed at its root, uniform pressure; the glue and the corner are not modelled)", num(sigma / 1e6), num(p / 1e3), num(al / 1e6), num((al - sigma) / 1e6));
        extra["root_stress_pa"] = json!(sigma);
        checks.push(field::make("Fin strength", field::over(sigma, al), &[], text, Some((sigma / 1e6, al / 1e6, (al - sigma) / 1e6, "MPa"))));
    }
    if let Some(v) = &max_speed {
        if let Some((_, p, a_s)) = isa(at_alt.as_ref().map_or(0., |q| q.si)) {
            let rho = p / (R * (a_s * a_s / (1.4 * R)));
            notes.push(format!("for judging a load: the dynamic pressure at the highest speed is {} kPa", num(0.5 * rho * v.si * v.si / 1e3)));
        }
    }
    Ok(calc::show("Fin flutter and strength", &notes, &checks, extra, a.has("--json")))
}
