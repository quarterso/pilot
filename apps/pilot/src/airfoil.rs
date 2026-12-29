//! `pilot airfoil NAME...` (row 59): airfoils side by side at the lift and the Reynolds number of a design, against its needs,
//! and their polars as a table. Lift, drag and moment are those of the network of NeuralFoil (plane/section.rs).

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use crate::plane::section::Section;
use crate::plane::Foils;
use serde_json::{json, Value};

pub const HELP: &str = "pilot airfoil NAME NAME2 ... --re 200000 --cl 0.6 [--clmax-min 1.2] [--ld-min 50] [--thickness-min 10 %] [--cm-min -0.08] [--folder FOLDER] [--polars OUT.csv] [--json]
  NAME: a NACA number (naca2412) or a file of points in FOLDER (NAME.dat; the folder you are in when it is not given). --re: the Reynolds number, speed times chord over the kinematic viscosity of the air (1.46e-5 m2/s at sea level and 15 C). --cl: the lift coefficient at which the wing flies most.
  For each airfoil: angle, drag, lift to drag and moment at that lift, the most lift before the stall, and the thickness. The ones that meet every need are ranked by lift to drag. --polars writes angle, lift, drag and moment from -8 to 18 degrees of each airfoil, for this Reynolds number; never over a file that is there.
  Calculated for a smooth surface in calm air, for the section alone: a wing has more drag and less lift. An airfoil for which the calculation is less than 80 % sure is Not checked.
  exit 0 at least one meets every need, 3 none does, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--re", "--cl", "--clmax-min", "--ld-min", "--thickness-min", "--cm-min", "--folder", "--polars"], &["--json"])?;
    if a.pos.is_empty() {
        return Err("name an airfoil, such as naca2412".into());
    }
    if let Some(n) = a.pos.iter().enumerate().find(|(i, n)| a.pos[..*i].iter().any(|m| m.eq_ignore_ascii_case(n))) {
        return Err(format!("{} is written twice", n.1));
    }
    let number = |flag: &str| -> Result<Option<f64>, String> { a.one(flag)?.map(|t| calc::number(t).ok_or_else(|| format!("{flag} is a plain number, not \"{t}\""))).transpose() };
    // What the network was asked for here: the range of the polars in section.rs.
    let re = number("--re")?.filter(|r| (2e4..=4e6).contains(r)).ok_or("--re is needed: a Reynolds number from 20000 to 4000000")?;
    let cl = number("--cl")?.filter(|c| (0. ..=2.).contains(c)).ok_or("--cl is needed: a lift coefficient from 0 to 2")?;
    let (most_min, glide_min, moment_min) = (number("--clmax-min")?, number("--ld-min")?, number("--cm-min")?);
    let thick_min = a.q("--thickness-min", &[field::Dim::Ratio])?.map(|q| q.si);
    let mut foils = Foils::beside(Some(Path::new(a.one("--folder")?.unwrap_or("."))));
    let mut checks = vec![];
    let mut rows: Vec<(f64, bool, Value)> = vec![];
    let mut table = String::from("airfoil,reynolds,angle_deg,cl,cd,cm,sure\n");
    for name in &a.pos {
        let foil = foils.get(name)?;
        let (shape, polars) = (&foil.0, &foil.1);
        let section = Section::new(shape)?;
        let most = polars.most(re);
        let x = polars.lifting(cl, re);
        let thick = shape.thick().0;
        let mut short = vec![];
        if most <= cl {
            short.push(format!("it stalls at CL {}, below the {} of the design", num(most), num(cl)));
        }
        let glide = x.lift / x.drag;
        let mut need = |what: &str, value: f64, least: Option<f64>| {
            if let Some(l) = least.filter(|l| field::under(value, *l)) {
                short.push(format!("{what} {} is below {}", num(value), num(l)));
            }
        };
        need("max CL", most, most_min);
        need("L/D", glide, glide_min);
        need("thickness %", thick * 100., thick_min.map(|t| t * 100.));
        need("moment", x.moment, moment_min);
        let sure = x.sure >= 0.8 && [x.lift, x.drag, x.moment, most].iter().all(|v| v.is_finite()) && x.drag > 0.;
        let text = format!("at CL {}: angle {} deg, CD {}, L/D {}, moment {}; max CL {}, thickness {} %", num(cl), num(x.angle), num(x.drag), num(glide), num(x.moment), num(most), num(thick * 100.));
        checks.push(if !sure {
            Check::new(name, Res::Not, format!("the calculation is only {} % sure. {text}", num(x.sure * 100.)))
        } else if short.is_empty() {
            Check::new(name, Res::Pass, text)
        } else {
            Check::new(name, Res::Fail, format!("{}. {text}", short.join("; ")))
        });
        rows.push((glide, sure && short.is_empty(), json!({"airfoil": name, "angle_deg": x.angle, "cd": x.drag, "l_over_d": glide, "cm": x.moment, "cl_max": most, "thickness_percent": thick * 100., "sure": x.sure, "meets_all": sure && short.is_empty()})));
        for i in -16..=36 {
            let y = section.at(f64::from(i) * 0.5, re);
            table += &format!("{name},{re},{},{},{},{},{}\n", y.angle, y.lift, y.drag, y.moment, y.sure);
        }
    }
    rows.sort_by(|x, y| y.1.cmp(&x.1).then(y.0.total_cmp(&x.0)));
    let good: Vec<&str> = rows.iter().filter(|r| r.1).filter_map(|r| r.2["airfoil"].as_str()).collect();
    let mut notes = vec![
        format!("Reynolds number {}, CL {}. Calculated for the section alone, smooth and in calm air", num(re), num(cl)),
        format!("Meet every need, the highest lift to drag first: {}", if good.is_empty() { "none".to_string() } else { good.join(", ") }),
    ];
    // One that fits is an answer, also when a different one does not.
    let code = if !good.is_empty() { 0 } else if checks.iter().any(|c| c.res == Res::Not) { 5 } else { 3 };
    if let Some(out) = a.one("--polars")? {
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, table.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    let choice = good.first().map(|s| s.to_string());
    let list: Vec<&Value> = rows.iter().map(|r| &r.2).collect();
    let extra = json!({"choice": choice, "airfoils": list, "exit": code, "result": match code { 0 => "PASS", 3 => "FAIL", _ => "Not checked" }});
    calc::show("Airfoils for a design", &notes, &checks, extra, a.has("--json"));
    Ok(code)
}
