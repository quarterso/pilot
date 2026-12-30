//! `pilot optimise FILE.ork` (row 80): one or two numbers of a rocket design chosen for the most altitude or speed, inside your
//! limits. Every try is a whole flight as `pilot rocket` flies it: a grid over the ranges, then finer steps around the best.

use crate::calc::{self, num, Check, Res};
use crate::cpcg::{put, spot, Spot};
use crate::field::{self, Args};
use crate::rocket::fly::{self, Grade, Launch, Trip};
use crate::rocket::motor::Motor;
use crate::rocket::ork::{self, File};
use crate::rocket::ready;
use serde_json::json;

pub const HELP: &str = "pilot optimise FILE.ork --for altitude|speed --vary \"PART | FIELD | FROM | TO\" [--vary ...] --min-stability 1 --min-rod-speed 13 m/s --max-landing 6 m/s [--rod 1 m] [--wind 2 m/s] [--config ID] [--out NEW.ork] [--json]
  changes one or two numbers of an OpenRocket design between FROM and TO and gives the values with the most altitude or speed that keep your three limits (stability in calibers at the end of the rod and after the burn) and that `pilot rocket` does not stop. FIELD as in `pilot cpcg`: height, rootchord, tipchord, sweeplength, length, thickness or mass. Steps are 0.1 mm or 0.1 g. Motor and delay stay those of the default configuration of the file, or of the one that --config names. --rod 1 m and --wind 2 m/s when you do not say. It tries a grid of 9 values for each number and then smaller steps around the best: with two numbers a better place between the grid points can be missed. The fin's strength and flutter are not checked. --out writes the design, never one that is Not checked and never over a file that is there.
  exit 0 found, 3 no design keeps the limits, 5 the flight is not that of this rocket or is too fast for the simulation, 2 bad input";

/// 0.1 mm, 0.1 g.
const FINE: f64 = 1e-4;

struct Limits {
    stable: f64,
    rod: f64,
    landing: f64,
}

struct Try {
    at: Vec<f64>,
    trip: Trip,
    /// Which limits it breaks.
    broken: Vec<String>,
}

struct Range {
    spot: Spot,
    from: f64,
    to: f64,
}

/// A flight that never came down has no landing speed, and 0 is not a soft landing.
fn too_hard(landing: f64, most: f64) -> bool {
    !(landing > 0.) || field::over(landing, most)
}

fn stability(t: &Trip) -> f64 {
    t.stable.map_or(f64::NEG_INFINITY, |s| s.0.min(s.1))
}

fn attempt(file: &File, ranges: &[Range], at: &[f64], motor: &Motor, launch: &Launch, limits: &Limits, doubts: &mut Vec<String>) -> Result<Try, String> {
    let mut one = file.clone();
    for (r, v) in ranges.iter().zip(at) {
        if let Some(d) = put(&mut one, &r.spot, *v)? {
            if !doubts.contains(&d) {
                doubts.push(d);
            }
        }
    }
    // The motor is the one of the file as it was: its own curve goes out of the file with the first change.
    let rocket = one.rocket();
    let trip = fly::fly(&rocket, motor, launch);
    let mut broken = vec![];
    if field::under(stability(&trip), limits.stable) {
        broken.push("stability".to_string());
    }
    if field::under(trip.rod_speed, limits.rod) {
        broken.push("rod exit speed".to_string());
    }
    if too_hard(trip.landing, limits.landing) {
        broken.push("landing speed".to_string());
    }
    broken.extend(fly::check(&rocket, motor, launch, &trip).into_iter().filter(|c| c.grade == Grade::Stop).map(|c| c.title));
    Ok(Try { at: at.to_vec(), trip, broken })
}

/// Every combination of the values of each number.
fn grid(values: &[Vec<f64>]) -> Vec<Vec<f64>> {
    values.iter().fold(vec![vec![]], |all, v| all.iter().flat_map(|a| v.iter().map(move |x| [a.as_slice(), &[*x]].concat())).collect())
}

/// `n` values around a middle, a step apart, inside the range and in whole fine steps.
fn around(r: &Range, middle: f64, step: f64, n: i32) -> Vec<f64> {
    let mut v: Vec<f64> = (-n..=n).map(|i| ((middle + f64::from(i) * step).clamp(r.from, r.to) / FINE).round() * FINE).map(|x| x.clamp(r.from, r.to)).collect();
    v.dedup();
    v
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--for", "--vary", "--min-stability", "--min-rod-speed", "--max-landing", "--rod", "--wind", "--config", "--out"], &["--json"])?;
    let name = a.file("optimise needs an OpenRocket file")?;
    let need = |k: &str| -> Result<&str, String> { a.one(k)?.ok_or_else(|| format!("{k} is needed")) };
    let fast = match need("--for")? {
        "altitude" => false,
        "speed" => true,
        _ => return Err("--for is altitude or speed".into()),
    };
    let speed = |k: &str| -> Result<f64, String> {
        let v = calc::speed(need(k)?).map_err(|e| format!("{k}: {e}"))?;
        if v > 0. { Ok(v) } else { Err(format!("{k} must be above 0")) }
    };
    let limits = Limits { stable: calc::number(need("--min-stability")?).filter(|v| *v > 0.).ok_or("--min-stability is a number of calibers above 0")?, rod: speed("--min-rod-speed")?, landing: speed("--max-landing")? };
    let mut base = Launch::default();
    if let Some(r) = a.one("--rod")? {
        base.rod = calc::length(r).map_err(|e| format!("--rod: {e}"))?;
    }
    if let Some(w) = a.one("--wind")? {
        base.wind = calc::speed(w).map_err(|e| format!("--wind: {e}"))?;
    }
    if !(base.rod > 0. && (0. ..=100.).contains(&base.wind)) {
        return Err("--rod is above 0, and --wind from 0 to 100 m/s".into());
    }
    let bytes = quarter_report::read_file(name, crate::LARGEST_FILE).map_err(|e| format!("{name}: {e}"))?;
    let mut file = ork::open(&bytes).map_err(|e| format!("{name}: {e}"))?;
    if let Some(c) = a.one("--config")? {
        file.pick(c).map_err(|e| format!("{name}: {e}"))?;
    }
    let mut ranges: Vec<Range> = vec![];
    for text in a.all("--vary") {
        let f: Vec<&str> = text.split('|').collect();
        let [part, field, from, to] = f.as_slice() else { return Err(format!("--vary \"{text}\": write PART | FIELD | FROM | TO, such as Fins | height | 30 mm | 60 mm")) };
        let spot = spot(&file, part, field)?;
        let (from, to) = (spot.value(from)?, spot.value(to)?);
        if !(to - from >= FINE) {
            return Err(format!("--vary \"{text}\": TO is above FROM, by 0.1 mm or 0.1 g at least"));
        }
        if ranges.iter().any(|r| r.spot.node == spot.node && r.spot.field == spot.field) {
            return Err(format!("--vary names the {} of {} twice", spot.field, spot.part));
        }
        ranges.push(Range { spot, from, to });
    }
    if ranges.is_empty() || ranges.len() > 2 {
        return Err("--vary is needed, once or twice".into());
    }
    let score = |t: &Try| if fast { t.trip.fastest } else { t.trip.top };
    let (ours, motors, i, flown) = ready(&file);
    let motor = &motors[i];
    base.delay = flown.delay;
    if !motor.pushes() {
        return Err(format!("{}: there is no thrust data for the motor of this design, so no design can be compared", fly::NOT_WORKED_OUT));
    }
    let mut doubts: Vec<String> = ours.not_this().into_iter().map(str::to_string).collect();
    let show = |at: &[f64]| ranges.iter().zip(at).map(|(r, v)| format!("{}, {} {}", r.spot.part, r.spot.field, r.spot.show(*v))).collect::<Vec<_>>().join("; ");
    if !doubts.is_empty() {
        return Ok(calc::show("Best design", &[], &[Check::new("The design", Res::Not, doubts.join("; "))], json!({"best": null}), a.has("--json")));
    }

    let own: Vec<f64> = ranges.iter().map(|r| r.spot.now).collect();
    let first = attempt(&file, &ranges, &own, motor, &base, &limits, &mut doubts)?;
    let mut steps: Vec<f64> = ranges.iter().map(|r| (r.to - r.from) / 8.).collect();
    let mut tried = 1;
    let mut reasons = std::collections::BTreeMap::<String, usize>::new();
    // The design as it is stays the best when it is inside the ranges and nothing beats it.
    let within = ranges.iter().zip(&own).all(|(r, v)| (r.from..=r.to).contains(v));
    let first_score = score(&first);
    let first_words = format!("As it is: {}, {} m/s at most, stability {} calibers{}", format!("{} m", num(first.trip.top)), num(first.trip.fastest), num(stability(&first.trip)), if first.broken.is_empty() { String::new() } else { format!(", breaks: {}", first.broken.join(", ")) });
    let mut best: Option<Try> = (within && first.broken.is_empty()).then_some(first);
    for round in 0..8 {
        let values: Vec<Vec<f64>> = if round == 0 {
            ranges.iter().zip(&steps).map(|(r, s)| around(r, (r.from + r.to) / 2., *s, 4)).collect()
        } else {
            let Some(b) = &best else { break };
            steps.iter_mut().for_each(|s| *s /= 2.);
            ranges.iter().zip(&steps).zip(&b.at).map(|((r, s), m)| around(r, *m, *s, if ranges.len() == 1 { 2 } else { 1 })).collect()
        };
        for at in grid(&values) {
            if best.as_ref().is_some_and(|b| b.at == at) {
                continue;
            }
            let t = attempt(&file, &ranges, &at, motor, &base, &limits, &mut doubts)?;
            tried += 1;
            if !t.broken.is_empty() {
                t.broken.iter().for_each(|b| *reasons.entry(b.clone()).or_insert(0) += 1);
            } else if best.as_ref().is_none_or(|b| score(&t) > score(b)) {
                best = Some(t);
            }
        }
    }
    let mut notes = vec![format!("Motor {} {}", motor.maker, motor.name)];
    notes.extend(file.told().map(|t| format!("{t} Choose one with --config ID.")));
    notes.extend([first_words, format!("{tried} flights were calculated, with a rod of {} m and a wind of {} m/s", num(base.rod), num(base.wind))]);
    let Some(b) = best else {
        let why = reasons.iter().map(|(k, n)| format!("{k} ({n} times)")).collect::<Vec<_>>().join(", ");
        return Ok(calc::show("Best design", &notes, &[Check::new("Limits", Res::Fail, format!("no design that was tried keeps them. What broke: {why}"))], json!({"best": null}), a.has("--json")));
    };
    notes.push(format!("Best: {}", show(&b.at)));
    notes.push(format!("  {} m, {} m/s at most, stability {} calibers, {} m/s off the rod, landing at {} m/s", num(b.trip.top), num(b.trip.fastest), num(stability(&b.trip)), num(b.trip.rod_speed), num(b.trip.landing)));
    notes.push(format!("  The delay that fits it is {} s", num(b.trip.best_delay)));
    for (r, v) in ranges.iter().zip(&b.at) {
        if (v - r.from).abs() < FINE / 2. || (v - r.to).abs() < FINE / 2. {
            notes.push(format!("  {}, {} is at the end of its range: a wider range may give more", r.spot.part, r.spot.field));
        }
    }
    if b.trip.mach > 0.8 {
        doubts.push(format!("it reaches Mach {}, and the simulation cannot be trusted close to the speed of sound", num(b.trip.mach)));
    }
    let gain = score(&b) - first_score;
    let mut checks = vec![Check::new("Limits", if doubts.is_empty() { Res::Pass } else { Res::Not }, if doubts.is_empty() { "the best design keeps every one".to_string() } else { doubts.join("; ") })];
    if let Some(out) = a.one("--out")?.filter(|_| !doubts.is_empty()) {
        notes.push(format!("{out} was not written, because the best design is Not checked"));
    } else if let Some(out) = a.one("--out")? {
        let mut new = file.clone();
        for (r, v) in ranges.iter().zip(&b.at) {
            put(&mut new, &r.spot, *v)?;
        }
        let text = new.write()?;
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, &text)).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    checks[0].text += &format!(". {} {} against the design as it is", if gain >= 0. { format!("+{}", num(gain)) } else { num(gain) }, if fast { "m/s" } else { "m" });
    let extra = json!({"best": ranges.iter().zip(&b.at).map(|(r, v)| json!({"part": r.spot.part, "field": r.spot.field, "value_si": v})).collect::<Vec<_>>(), "altitude_m": b.trip.top, "speed_m_s": b.trip.fastest, "stability": stability(&b.trip), "gain": gain, "flights": tried});
    Ok(calc::show("Best design", &notes, &checks, extra, a.has("--json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_that_never_landed_is_not_a_soft_landing() {
        assert!(too_hard(0., 6.) && too_hard(f64::NAN, 6.) && too_hard(6.1, 6.) && !too_hard(6., 6.));
    }
}
