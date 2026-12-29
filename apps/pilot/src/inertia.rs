//! `pilot inertia bifilar|pendulum|ballast` (row 71): moments of inertia from a swing test, and what ballast does to them
//! and to the centre of gravity.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records::{self, Line};
use serde_json::json;

pub const HELP: &str = "pilot inertia bifilar --mass 2 kg --wires 40 cm --length 1 m --time 24.6 s --swings 10 [--json]
usage: pilot inertia pendulum --mass 1.5 kg --arm 30 cm --time 24 s --swings 20 [--json]
usage: pilot inertia ballast FILE [--json]
  bifilar: two equal wires, --wires apart, --length long, the centre of gravity midway between them, turning about the vertical through it: I = m g d^2 T^2 / (16 pi^2 L). pendulum: swung about an axis --arm from the centre of gravity: I = m g a T^2 / (4 pi^2) - m a^2. --time is the time of --swings whole swings. Small swings; the air that moves with the craft is not counted.
  ballast FILE: `Base: 2 kg | x y z | Ixx Iyy Izz Ixy Ixz Iyz` (metres; kg m2 about its own centre; products as a tensor, Ixy = -sum m x y), `Ballast: NAME | 500 g | x y z`, `Case: NAME | BALLAST, BALLAST` (or - for none), `Limit: x | 0.10 | 0.14` (where the centre of gravity may be, m), `Limit: mass | 2.5 kg` (the most it may weigh), and `End: N`. A ballast is a point. An axis on which a case moves the centre and that has no limit is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;
const PI: f64 = std::f64::consts::PI;

fn mass(s: &str, what: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    let per = match u.as_str() {
        "kg" => 1.,
        "g" => 0.001,
        "lb" => 0.453_592_37,
        _ => return Err(format!("{what}: \"{s}\" is not a mass in kg, g or lb")),
    };
    if !(v > 0.) {
        return Err(format!("{what}: the mass must be above 0"));
    }
    Ok(v * per)
}

fn numbers<const N: usize>(s: &str, at: usize) -> Result<[f64; N], String> {
    let v: Option<Vec<f64>> = s.split_whitespace().map(calc::number).collect();
    v.and_then(|v| <[f64; N]>::try_from(v).ok()).ok_or_else(|| format!("line {at}: \"{s}\" should be {N} numbers"))
}

/// What a point of mass m at r from the centre adds: Ixx Iyy Izz Ixy Ixz Iyz.
fn point(m: f64, r: [f64; 3]) -> [f64; 6] {
    let [x, y, z] = r;
    [m * (y * y + z * z), m * (x * x + z * z), m * (x * x + y * y), -m * x * y, -m * x * z, -m * y * z]
}

fn swing(a: &Args, kind: &str) -> Result<i32, String> {
    let len = |k: &str| -> Result<f64, String> { Ok(field::positive(a.q(k, &[Dim::Length])?.ok_or_else(|| format!("{k} is needed, such as {k} 40 cm"))?, k)?.si) };
    let m = mass(a.one("--mass")?.ok_or("--mass is needed, such as --mass 2 kg")?, "--mass")?;
    let time = field::positive(a.q("--time", &[Dim::Time])?.ok_or("--time is needed: the time of all the swings")?, "--time")?.si;
    let swings = a.whole("--swings", 1.)?.ok_or("--swings is needed: how many whole swings were timed")?;
    let period = time / swings as f64;
    let other: &[&str] = if kind == "bifilar" { &["--arm"] } else { &["--wires", "--length"] };
    if let Some(k) = other.iter().find(|k| !a.all(k).is_empty()) {
        return Err(format!("{k} is not used for a {kind} test"));
    }
    let i = if kind == "bifilar" {
        let (d, l) = (len("--wires")?, len("--length")?);
        m * G * d * d * period * period / (16. * PI * PI * l)
    } else {
        let arm = len("--arm")?;
        let i = m * G * arm * period * period / (4. * PI * PI) - m * arm * arm;
        if !(i > 0.) {
            return Err("the swing is faster than a point mass on that arm: check the arm, the time and the number of swings".into());
        }
        i
    };
    if !i.is_finite() {
        return Err("the numbers are too large".into());
    }
    if a.has("--json") {
        println!("{:#}", json!({"test": kind, "period_s": period, "inertia_kg_m2": i}));
    } else {
        println!("Moment of inertia {} kg m2 (period {} s). Small swings; air is not counted", num(i), num(period));
    }
    Ok(0)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--wires", "--length", "--arm", "--time", "--swings"], &["--json"])?;
    match a.pos.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["bifilar"] => swing(&a, "bifilar"),
        ["pendulum"] => swing(&a, "pendulum"),
        ["ballast", file] => {
            if !a.opts.is_empty() {
                return Err("ballast takes only the file".into());
            }
            ballast(file, a.has("--json"))
        }
        _ => Err("inertia bifilar, inertia pendulum, or inertia ballast FILE".into()),
    }
}

fn ballast(file: &str, json_out: bool) -> Result<i32, String> {
    let lines = records::load(file, &["base", "ballast", "case", "limit"])?;
    let base: Vec<&Line> = lines.iter().filter(|l| l.key == "base").collect();
    let [base] = base.as_slice() else { return Err("write one Base line".into()) };
    base.want(3, "Base: 2 kg | x y z | Ixx Iyy Izz Ixy Ixz Iyz")?;
    let m0 = mass(&base.f[0], "Base")?;
    let r0 = numbers::<3>(&base.f[1], base.n)?;
    let i0 = numbers::<6>(&base.f[2], base.n)?;
    if i0[..3].iter().any(|x| !(*x > 0.)) {
        return Err(format!("line {}: Ixx, Iyy and Izz must be above 0", base.n));
    }
    let mut weights: Vec<(String, f64, [f64; 3])> = vec![];
    for l in lines.iter().filter(|l| l.key == "ballast") {
        l.want(3, "Ballast: NAME | 500 g | x y z")?;
        if weights.iter().any(|w| w.0 == l.f[0]) {
            return Err(format!("line {}: {} is written twice", l.n, l.f[0]));
        }
        weights.push((l.f[0].clone(), mass(&l.f[1], "Ballast")?, numbers::<3>(&l.f[2], l.n)?));
    }
    let mut limits: [Option<(f64, f64)>; 3] = [None; 3];
    let mut heaviest = None;
    for l in lines.iter().filter(|l| l.key == "limit") {
        if l.f.first().is_some_and(|f| f.eq_ignore_ascii_case("mass")) {
            l.want(2, "Limit: mass | 2.5 kg")?;
            if heaviest.replace(mass(&l.f[1], "Limit")?).is_some() {
                return Err(format!("line {}: the mass has two limits", l.n));
            }
            continue;
        }
        l.want(3, "Limit: x | 0.10 | 0.14")?;
        let k = ["x", "y", "z"].iter().position(|x| l.f[0].eq_ignore_ascii_case(x)).ok_or_else(|| format!("line {}: the axis is x, y or z", l.n))?;
        let (lo, hi) = calc::number(&l.f[1]).zip(calc::number(&l.f[2])).filter(|(a, b)| a <= b).ok_or_else(|| format!("line {}: write the least and then the most", l.n))?;
        if limits[k].replace((lo, hi)).is_some() {
            return Err(format!("line {}: the axis {} has two limits", l.n, l.f[0]));
        }
    }
    let cases: Vec<&Line> = lines.iter().filter(|l| l.key == "case").collect();
    if cases.is_empty() {
        return Err("write at least one Case line".into());
    }
    let (mut checks, mut rows, mut notes) = (vec![], vec![], vec![]);
    for c in cases {
        c.want(2, "Case: NAME | BALLAST, BALLAST")?;
        let mut on = vec![(m0, r0)];
        let mut taken: Vec<&str> = vec![];
        for n in c.f[1].split(',').map(str::trim).filter(|n| *n != "-") {
            let w = weights.iter().find(|w| w.0 == n).ok_or_else(|| format!("line {}: there is no ballast {n}", c.n))?;
            if taken.contains(&n) {
                return Err(format!("line {}: {n} is taken twice", c.n));
            }
            taken.push(n);
            on.push((w.1, w.2));
        }
        let m: f64 = on.iter().map(|x| x.0).sum();
        let cg: [f64; 3] = std::array::from_fn(|k| on.iter().map(|x| x.0 * x.1[k]).sum::<f64>() / m);
        let mut i = i0;
        for (mass, r) in &on {
            let add = point(*mass, std::array::from_fn(|k| r[k] - cg[k]));
            for k in 0..6 {
                i[k] += add[k];
            }
        }
        let words = format!("mass {} kg, center x {} y {} z {} m, Ixx {} Iyy {} Izz {} Ixy {} Ixz {} Iyz {} kg m2", num(m), num(cg[0]), num(cg[1]), num(cg[2]), num(i[0]), num(i[1]), num(i[2]), num(i[3]), num(i[4]), num(i[5]));
        notes.push(format!("{}: {words}", c.f[0]));
        let name = format!("{} mass", c.f[0]);
        checks.push(match heaviest {
            Some(most) => Check::new(&name, if field::over(m, most) { Res::Fail } else { Res::Pass }, format!("{} kg, at most {}", num(m), num(most))),
            None => Check::new(&name, Res::Not, "there is no line Limit: mass, so the mass is compared with nothing"),
        });
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            let name = format!("{} center {axis}", c.f[0]);
            match limits[k] {
                Some((lo, hi)) => {
                    let out = field::under(cg[k], lo) || field::over(cg[k], hi);
                    checks.push(Check::new(&name, if out { Res::Fail } else { Res::Pass }, format!("{} m, allowed {} to {}", num(cg[k]), num(lo), num(hi))));
                }
                None if (cg[k] - r0[k]).abs() > 1e-9 => checks.push(Check::new(&name, Res::Not, format!("it moved to {} m and there is no limit for this axis", num(cg[k])))),
                None => {}
            }
        }
        rows.push(json!({"case": c.f[0], "mass_kg": m, "cg_m": cg, "inertia_kg_m2": i}));
    }
    Ok(calc::show("Ballast cases", &notes, &checks, json!({"cases": rows}), json_out))
}
