//! `pilot require REQS.txt FILE.plane ...` (row 62): aircraft designs compared with a list of requirements.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::plane::{Foils, Grade, Plane, Study};
use crate::records;
use serde_json::{json, Value};

pub const HELP: &str = "pilot require REQS.txt FILE.plane [FILE2.plane ...] [--json]
  REQS.txt: one line for each requirement, `Require: stall speed <= 12 m/s`, and last `End: N` (the number of requirements). Quantities: mass (kg, g, lb, oz), span, wing area (m2, dm2), wing loading (kg/m2, g/dm2), stall speed, top speed, climb rate, range, flight time, cruise power (W), static margin (%). Each takes <= or >=. Every design is calculated as `pilot plane` does it, with the values of its own file (usable part of the battery and efficiency are 0.8 and 0.5 when the file has none). A quantity that needs data which the file lacks is Not checked, and so is an aerodynamic one when the airfoil data is not reliable for the design. A design that the calculation says to stop on FAILS.
  exit 0 every design meets every requirement, 3 one does not, 5 something not checked, 2 bad input";

const NAMES: [&str; 11] = ["mass", "span", "wing area", "wing loading", "stall speed", "top speed", "climb rate", "range", "flight time", "cruise power", "static margin"];

struct Need {
    name: &'static str,
    most: bool,
    /// In the base unit.
    limit: f64,
    /// Base units in one of the unit that was written.
    per: f64,
    unit: String,
}

fn amount(name: &str, text: &str) -> Result<(f64, f64, String), String> {
    let word = |per: f64, unit: &str, v: f64| Ok((v * per, per, unit.to_string()));
    match name {
        "mass" | "wing area" | "wing loading" => {
            let (v, u) = calc::quantity(text)?;
            let per = match (name, u.as_str()) {
                ("mass", "kg") => 1.,
                ("mass", "g") => 0.001,
                ("mass", "lb") => 0.453_592_37,
                ("mass", "oz") => 0.028_349_523_125,
                ("wing area", "m2" | "m²") => 1.,
                ("wing area", "dm2" | "dm²") => 0.01,
                ("wing loading", "kg/m2" | "kg/m²") => 1.,
                ("wing loading", "g/dm2" | "g/dm²") => 0.1,
                _ => return Err(format!("\"{text}\": the unit of {name} is not recognized")),
            };
            word(per, &u, v)
        }
        "stall speed" | "top speed" | "climb rate" => {
            let si = calc::speed(text)?;
            let (v, u) = calc::quantity(text)?;
            let per = if v != 0. { si / v } else { calc::speed(&format!("1 {u}"))? };
            word(per, &u, v)
        }
        "static margin" => {
            let v = text.trim().strip_suffix('%').and_then(calc::number).ok_or_else(|| format!("\"{text}\": write the margin in percent, such as 10 %"))?;
            word(1., "%", v)
        }
        _ => {
            let dim = match name {
                "flight time" => Dim::Time,
                "cruise power" => Dim::Power,
                _ => Dim::Length,
            };
            let q = field::qty(text, &[dim], name)?;
            Ok((q.si, q.per, q.unit))
        }
    }
}

fn need(text: &str) -> Result<Need, String> {
    let text = text.replace('≤', "<=").replace('≥', ">=");
    let (name, most, rest) = match (text.split_once("<="), text.split_once(">=")) {
        (Some((n, r)), None) => (n, true, r),
        (None, Some((n, r))) => (n, false, r),
        _ => return Err(format!("\"{text}\": a requirement has one <= or >=")),
    };
    let wanted = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let name = NAMES.iter().copied().find(|n| *n == wanted).ok_or_else(|| format!("\"{wanted}\" is not recognized. The quantities are: {}", NAMES.join(", ")))?;
    let (limit, per, unit) = amount(name, rest.trim())?;
    Ok(Need { name, most, limit, per, unit })
}

/// The value of a quantity in the base unit, or why there is none.
fn value(name: &str, p: &Plane, s: &Study) -> Result<f64, String> {
    let aero = !["mass", "span", "wing area", "wing loading", "static margin"].contains(&name);
    if aero && (s.least_re < 6e4 || s.cruise.sure < 0.8) {
        return Err("the airfoil data is not reliable for this design (small chord or low speed)".to_string());
    }
    let motor = |v: f64| if p.power.most > 0. { Ok(v) } else { Err("the file gives no motor power".to_string()) };
    let energy = |v: f64| match p.power.battery > 0. {
        true if s.energy_beyond(p) => Err("no battery of this weight holds that much: check battery under [power], in Wh".to_string()),
        true => Ok(v),
        false => Err("the file gives no battery energy".to_string()),
    };
    let v = match name {
        "mass" => s.weight.mass,
        "span" => s.span,
        "wing area" => s.area,
        "wing loading" => s.weight.mass / s.area,
        "stall speed" => s.stall,
        "top speed" => motor(s.top_speed.ok_or("the calculation found no top speed")?)?,
        "climb rate" if s.climb_beyond() => return Err("it would climb faster than it flies: check most under [power], in W".to_string()),
        "climb rate" => motor(s.climb)?,
        "range" => energy(s.furthest.range)?,
        "flight time" => energy(s.longest.time)?,
        "cruise power" => s.cruise.power,
        _ => s.margin() * 100.,
    };
    if v.is_finite() { Ok(v) } else { Err("the calculation gives no number".to_string()) }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let (list, designs) = match a.pos.split_first() {
        Some((l, d)) if !d.is_empty() => (l, d),
        _ => return Err("write require REQS.txt FILE.plane".into()),
    };
    let (checks, mut notes, table, all_met) = held(list, designs)?;
    notes.push(format!("Meet every requirement: {}", if all_met.is_empty() { "none".to_string() } else { all_met.join(", ") }));
    Ok(calc::show("Designs and requirements", &notes, &checks, json!({"table": table, "meet_all": all_met}), a.has("--json")))
}

/// Each design against each requirement: the checks, a line for each quantity, the same as a table, and the designs that meet all.
pub(crate) fn held(list: &str, designs: &[String]) -> Result<(Vec<Check>, Vec<String>, Vec<Value>, Vec<String>), String> {
    let mut needs: Vec<Need> = vec![];
    for l in records::load(list, &["require"])? {
        l.want(1, "Require: stall speed <= 12 m/s")?;
        let n = need(&l.f[0]).map_err(|e| format!("{list}: line {}: {e}", l.n))?;
        if needs.iter().any(|m| m.name == n.name && m.most == n.most) {
            return Err(format!("{list}: line {}: {} has that limit twice", l.n, n.name));
        }
        needs.push(n);
    }
    let mut studies = vec![];
    for (i, file) in designs.iter().enumerate() {
        if designs[..i].contains(file) {
            return Err(format!("{file} is written twice"));
        }
        let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
        let p = Plane::whole(&text).map_err(|e| format!("{file}: {e}"))?;
        let s = Study::new(&p, &mut Foils::beside(Path::new(file).parent())).map_err(|e| format!("{file}: {e}"))?;
        studies.push((file.clone(), p, s));
    }
    let mut checks = vec![];
    let mut notes = vec![];
    let mut table: Vec<Value> = vec![];
    let mut all_met = vec![];
    for (file, p, s) in &studies {
        let from = checks.len();
        for n in &needs {
            let name = format!("{file}: {} {} {} {}", n.name, if n.most { "<=" } else { ">=" }, num(n.limit / n.per), n.unit);
            match value(n.name, p, s) {
                Err(why) => {
                    table.push(json!({"design": file, "quantity": n.name, "value": null}));
                    checks.push(Check::new(&name, Res::Not, why));
                }
                Ok(v) => {
                    let bad = if n.most { field::over(v, n.limit) } else { field::under(v, n.limit) };
                    let margin = if n.most { n.limit - v } else { v - n.limit };
                    let text = format!("{} {}, margin {} {}", num(v / n.per), n.unit, num(margin / n.per), n.unit);
                    table.push(json!({"design": file, "quantity": n.name, "value": v / n.per, "unit": n.unit}));
                    checks.push(Check::new(&name, if bad { Res::Fail } else { Res::Pass }, text).numbers(v / n.per, n.limit / n.per, margin / n.per, &n.unit));
                }
            }
        }
        let stops: Vec<&str> = s.checks.iter().filter(|c| c.grade == Grade::Stop).map(|c| c.title.as_str()).collect();
        if !stops.is_empty() {
            checks.push(Check::new(&format!("{file}: the aircraft"), Res::Fail, stops.join("; ")));
        }
        if checks[from..].iter().all(|c| c.res == Res::Pass) {
            all_met.push(file.clone());
        }
    }
    for n in &needs {
        let row: Vec<String> = table.iter().filter(|r| r["quantity"] == n.name).map(|r| format!("{} {}", r["design"].as_str().unwrap_or(""), r["value"].as_f64().map_or("-".to_string(), num))).collect();
        notes.push(format!("{} ({}): {}", n.name, n.unit, row.join(" | ")));
    }
    Ok((checks, notes, table, all_met))
}
