//! `pilot packs PACKS.txt` (row 126): the records of battery packs: cycles, temperatures, capacity and retirement.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot packs PACKS.txt [--json]
  PACKS.txt: `Retire: cycles 300 | capacity 80 % | temperature 60 degC` (your own limits), `Pack: ID | 5000 mAh | cycles before 0`, one `Use: ID | 2026-12-01 | 41 degC | 4800 mAh` for each charge and flight (highest temperature, and the capacity measured; write - for one that was not measured; a use with no reading after the last one makes a PASS Not checked, and so does a use on a day still to come, whose capacity is not counted), `Retired: ID | 2026-12-10 | why`, and last `End: N`. A pack FAILS (retire it) at the cycle limit, under the capacity limit or above the temperature limit, or when it was used after it was retired. A Retired day that is still to come retires nothing yet: the limits hold until then.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// The highest temperature in degrees C, written as `41 degC`.
fn temperature(s: &str, at: usize) -> Result<f64, String> {
    let v = s.strip_suffix("degC").or_else(|| s.strip_suffix(" C")).and_then(|x| calc::number(x.trim()));
    v.filter(|v| (-60.0..=300.0).contains(v)).ok_or_else(|| format!("line {at}: \"{s}\" is not a temperature such as 41 degC"))
}

fn charge(s: &str, at: usize) -> Result<f64, String> {
    let q = field::qty(s, &[Dim::Charge], "the capacity").map_err(|e| format!("line {at}: {e}"))?;
    if !(q.si > 0.) {
        return Err(format!("line {at}: the capacity must be above 0"));
    }
    Ok(q.si / 3.6)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("packs needs a file of records")?.to_string();
    let lines = records::load(&file, &["retire", "pack", "use", "retired"])?;
    let rule: Vec<&Line> = lines.iter().filter(|l| l.key == "retire").collect();
    if rule.len() != 1 {
        return Err("write one Retire line with your limits: Retire: cycles 300 | capacity 80 % | temperature 60 degC".into());
    }
    let r = rule[0];
    r.want(3, "Retire: cycles 300 | capacity 80 % | temperature 60 degC")?;
    let max_cycles = r.f[0].strip_prefix("cycles ").and_then(|x| x.trim().parse::<u32>().ok()).filter(|x| *x > 0).ok_or("the cycle limit is written as: cycles 300")?;
    let least = r.f[1].strip_prefix("capacity ").and_then(|x| x.trim().strip_suffix('%')).and_then(|x| calc::number(x.trim())).filter(|x| *x > 0. && *x <= 100.).ok_or("the capacity limit is written as: capacity 80 %")?;
    let hottest = temperature(r.f[2].strip_prefix("temperature ").ok_or("the temperature limit is written as: temperature 60 degC")?.trim(), r.n)?;
    let packs: Vec<&Line> = lines.iter().filter(|l| l.key == "pack").collect();
    if packs.is_empty() {
        return Err("there is no Pack line".into());
    }
    for l in lines.iter().filter(|l| l.key == "use" || l.key == "retired") {
        if !packs.iter().any(|p| p.f.first() == l.f.first()) {
            return Err(format!("line {}: there is no Pack line for {}", l.n, l.f.first().map_or("", String::as_str)));
        }
    }
    let today = chrono::Local::now().date_naive();
    let mut checks = vec![];
    let mut rows = vec![];
    for (i, p) in packs.iter().enumerate() {
        p.want(3, "Pack: ID | 5000 mAh | cycles before 0")?;
        let id = p.f[0].as_str();
        if packs[..i].iter().any(|q| q.f[0] == id) {
            return Err(format!("line {}: the pack {id} is written twice", p.n));
        }
        let rated = charge(&p.f[1], p.n)?;
        let before = p.f[2].strip_prefix("cycles before ").and_then(|x| x.trim().parse::<u32>().ok()).ok_or_else(|| format!("line {}: write cycles before N", p.n))?;
        let (mut uses, mut top, mut measured, mut unknown_temp) = (vec![], None::<f64>, None::<(chrono::NaiveDate, f64)>, 0u32);
        let mut unmeasured = None::<chrono::NaiveDate>;
        let mut later = None::<chrono::NaiveDate>;
        for l in lines.iter().filter(|l| l.key == "use" && l.f.first().map(String::as_str) == Some(id)) {
            l.want(4, "Use: ID | 2026-12-01 | 41 degC | 4800 mAh")?;
            let d = day(&l.f[1], l.n)?;
            uses.push(d);
            if d > today {
                later = Some(d);
            }
            if l.f[2] == "-" {
                unknown_temp += 1;
            } else {
                let t = temperature(&l.f[2], l.n)?;
                top = Some(top.map_or(t, |x| x.max(t)));
            }
            if l.f[3] == "-" {
                unmeasured = Some(unmeasured.map_or(d, |x| x.max(d)));
            } else {
                let c = charge(&l.f[3], l.n)?;
                // The latest day counts; on one day, the later line. A day still to come is a slip, and nothing was measured on it.
                if d <= today && measured.map_or(true, |m| d >= m.0) {
                    measured = Some((d, c));
                    // A reading on the same day or later than a use with none covers it.
                    if unmeasured.is_some_and(|u| u <= d) {
                        unmeasured = None;
                    }
                }
            }
        }
        let cycles = u64::from(before) + uses.len() as u64;
        let retired: Vec<&Line> = lines.iter().filter(|l| l.key == "retired" && l.f.first().map(String::as_str) == Some(id)).collect();
        // The first day counts when it is written twice. A day that is still to come is a plan: the pack is in use, and its limits hold.
        let mut out = None::<(chrono::NaiveDate, &str)>;
        for x in &retired {
            x.want(3, "Retired: ID | 2026-12-10 | why")?;
            let d = day(&x.f[1], x.n)?;
            if out.is_none_or(|o| d < o.0) {
                out = Some((d, x.f[2].as_str()));
            }
        }
        if let Some((d, why)) = out.filter(|o| o.0 <= today) {
            let after = uses.iter().filter(|u| **u > d).count();
            let res = if after > 0 { Res::Fail } else { Res::Pass };
            checks.push(Check::new(id, res, format!("retired on {d} ({}); {after} use(s) after that day; {cycles} cycles", why.trim())));
            rows.push(json!({"pack": id, "cycles": cycles, "retired": d.to_string()}));
            continue;
        }
        let mut bad = vec![];
        let mut missing = vec![];
        if cycles >= u64::from(max_cycles) {
            bad.push(format!("{cycles} cycles, the limit is {max_cycles}"));
        }
        if let (Some(u), Some(m)) = (unmeasured, measured) {
            if u >= m.0 {
                missing.push(format!("the capacity was last measured on {}, and it was used since without a reading", m.0));
            }
        }
        match measured {
            Some((d, c)) => {
                let percent = c / rated * 100.;
                if field::under(percent, least) {
                    bad.push(format!("{} % of its capacity on {d}, under {} %", num(percent), num(least)));
                }
            }
            None => missing.push("no capacity was measured".to_string()),
        }
        if let Some(d) = later {
            missing.push(format!("a use is dated {d}, a day that is still to come"));
        }
        match top {
            Some(t) if field::over(t, hottest) => bad.push(format!("it reached {} degC, above {}", num(t), num(hottest))),
            None => missing.push("no temperature was recorded".to_string()),
            _ => {}
        }
        if unknown_temp > 0 && top.is_some() {
            missing.push(format!("{unknown_temp} use(s) have no temperature"));
        }
        let res = if !bad.is_empty() { Res::Fail } else if !missing.is_empty() { Res::Not } else { Res::Pass };
        let plan = out.map_or(String::new(), |o| format!("still in use, to be retired on {}: ", o.0));
        let state = format!("{plan}{cycles} cycles, highest {}, last measured {}", top.map_or("-".into(), |t| format!("{} degC", num(t))), measured.map_or("-".into(), |m| format!("{} mAh", num(m.1))));
        let why = if bad.is_empty() { missing.join("; ") } else { format!("RETIRE: {}", bad.join("; ")) };
        checks.push(Check::new(id, res, if why.is_empty() { state } else { format!("{state}. {why}") }));
        rows.push(json!({"pack": id, "cycles": cycles, "highest_c": top, "measured_mah": measured.map(|m| m.1)}));
    }
    Ok(calc::show("Battery packs", &[], &checks, json!({"packs": rows}), a.has("--json")))
}
