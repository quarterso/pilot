//! `pilot motorclass FILE.eng --liftoff-mass M` (row 54): a rocket classed by propellant mass, total mass and impulse, and held
//! against the limits of the launch site. The classes are those of 14 CFR 101.22 https://www.law.cornell.edu/cfr/text/14/101.22: Class 1 (model
//! rocket) at most 125 g of propellant and 1500 g at lift-off; Class 2 (high power) a total impulse of at most 40960 Ns;
//! Class 3 above that.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use crate::rocket::motor::{self, Motor};
use serde_json::json;

pub const HELP: &str = "pilot motorclass FILE.eng --liftoff-mass 900 g [--motor NAME]... [--max-propellant 125 g] [--max-mass 1500 g] [--max-impulse 160 Ns] [--json]
  sums the motors (name each one that flies, a name twice for two of them; a file with one motor needs no --motor), says the letter class and the class of 14 CFR 101.22 (law.cornell.edu/cfr/text/14/101.22; materials, metal parts and the type of propellant are not checked), and holds propellant mass, lift-off mass and total impulse against the limits of the site that you type: all three are needed to PASS. A curve that may be cut is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn letter(i: f64) -> String {
    if i <= 1.25 {
        return "1/2A or less".into();
    }
    (0..15u8).find(|n| i <= 2.5 * f64::from(1u32 << n) * (1. + 1e-9)).map_or_else(|| "beyond O".into(), |n| char::from(b'A' + n).to_string())
}

/// A mass as typed, `900 g` or `1.2 kg`.
struct M {
    /// In kg.
    si: f64,
    per: f64,
    unit: &'static str,
}

impl M {
    fn user(&self, si: f64) -> f64 {
        si / self.per
    }

    fn show(&self, si: f64) -> String {
        format!("{} {}", num(self.user(si)), self.unit)
    }
}

fn mass(a: &Args, k: &str) -> Result<Option<M>, String> {
    let Some(s) = a.one(k)? else { return Ok(None) };
    let (v, u) = calc::quantity(s).map_err(|e| format!("{k}: {e}"))?;
    let (per, unit) = match u.as_str() {
        "g" => (1e-3, "g"),
        "kg" => (1., "kg"),
        _ => return Err(format!("{k}: \"{s}\" is a mass in g or kg, such as 900 g")),
    };
    if !(v > 0. && v.is_finite()) {
        return Err(format!("{k}: the value must be above 0"));
    }
    Ok(Some(M { si: v * per, per, unit }))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--liftoff-mass", "--motor", "--max-propellant", "--max-mass", "--max-impulse"], &["--json"])?;
    let file = a.file("motorclass needs a .eng file")?.to_string();
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let all = motor::read(&text).map_err(|e| format!("{file}: {e}"))?;
    let names = a.all("--motor");
    let used: Vec<&Motor> = if names.is_empty() {
        if all.len() != 1 {
            return Err(format!("{file} holds {} motors: name each one that flies with --motor", all.len()));
        }
        vec![&all[0]]
    } else {
        names.iter().map(|n| {
            let found: Vec<&Motor> = all.iter().filter(|m| m.name == *n).collect();
            match found.as_slice() {
                [m] => Ok(*m),
                [] => Err(format!("{file} has no motor {n}")),
                _ => Err(format!("{file} has {n} more than once")),
            }
        }).collect::<Result<_, _>>()?
    };
    let liftoff = mass(&a, "--liftoff-mass")?.ok_or("--liftoff-mass is needed: the whole rocket with its motors")?;
    let (mut propellant, mut motors, mut impulse) = (0., 0., 0.);
    let mut cut = vec![];
    for (i, m) in used.iter().enumerate() {
        if !(m.propellant > 0. && m.total >= m.propellant && m.total.is_finite()) || !(m.impulse() > 0.) {
            return Err(format!("{}: its propellant mass, total mass or impulse is missing or cannot be", m.name));
        }
        let at_end = motor::cut_reason(&text).is_some() && all.last().is_some_and(|l| std::ptr::eq(l, used[i]));
        if m.curve.last().is_some_and(|p| p.1 != 0.) || at_end {
            cut.push(m.name.clone());
        }
        propellant += m.propellant;
        motors += m.total;
        impulse += m.impulse();
    }
    if field::under(liftoff.si, motors) {
        return Err(format!("the lift-off mass is less than the motors alone ({} g)", num(motors * 1e3)));
    }
    let model = !field::over(propellant, 0.125) && !field::over(liftoff.si, 1.5);
    let faa = if model { "Class 1, model rocket" } else if !field::over(impulse, 40960.) { "Class 2, high-power rocket" } else { "Class 3, advanced high-power rocket" };
    let notes = vec![
        format!("{} motor(s): propellant {} g, motors {} g, total impulse {} Ns, letter {}", used.len(), num(propellant * 1e3), num(motors * 1e3), num(impulse), letter(impulse)),
        format!("14 CFR 101.22 (https://www.law.cornell.edu/cfr/text/14/101.22), by mass and impulse only: {faa}"),
        "Not checked: materials, metal parts and the type of propellant (Class 1 asks for slow-burning propellant)".to_string(),
    ];
    let mut checks = vec![];
    if let Some(m) = mass(&a, "--max-propellant")? {
        let res = if field::over(propellant, m.si) { Res::Fail } else { Res::Pass };
        checks.push(Check::new("Propellant mass", res, format!("{}, limit {}", m.show(propellant), m.show(m.si))).numbers(m.user(propellant), m.user(m.si), m.user(m.si - propellant), m.unit));
    }
    if let Some(m) = mass(&a, "--max-mass")? {
        let res = if field::over(liftoff.si, m.si) { Res::Fail } else { Res::Pass };
        checks.push(Check::new("Lift-off mass", res, format!("{}, limit {}", m.show(liftoff.si), m.show(m.si))).numbers(m.user(liftoff.si), m.user(m.si), m.user(m.si - liftoff.si), m.unit));
    }
    if let Some(s) = a.one("--max-impulse")? {
        let v = s.trim().strip_suffix("Ns").and_then(|x| calc::number(x.trim())).filter(|v| *v > 0.).ok_or("--max-impulse is written as 160 Ns")?;
        let res = if field::over(impulse, v) { Res::Fail } else { Res::Pass };
        checks.push(Check::new("Total impulse", res, format!("{} Ns, limit {} Ns", num(impulse), num(v))).numbers(impulse, v, v - impulse, "Ns"));
    }
    for k in ["--max-propellant", "--max-mass", "--max-impulse"] {
        if a.one(k)?.is_none() {
            checks.push(Check::new("Site limits", Res::Not, format!("{k} was not typed, so that limit was not held")));
        }
    }
    if !cut.is_empty() {
        for c in checks.iter_mut().filter(|c| c.res == Res::Pass) {
            c.res = Res::Not;
        }
        checks.push(Check::new("Thrust curves", Res::Not, format!("{}: the curve may be cut, so the impulse may be more", cut.join(", "))));
    }
    let extra = json!({"propellant_g": propellant * 1e3, "liftoff_g": liftoff.si * 1e3, "impulse_ns": impulse, "letter": letter(impulse), "faa_class": faa});
    Ok(calc::show("Motor and rocket class", &notes, &checks, extra, a.has("--json")))
}
