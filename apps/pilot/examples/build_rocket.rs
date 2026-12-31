//! Builds a small rocket part by part and flies it. Give a thrust curve file of your own, or it flies a built-in motor.
//!
//! cargo run -p pilot --example build_rocket -- MOTOR.eng|MOTOR.rse [OUT.ork]

use pilot::rocket::{self, fly, motor, ork};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let own = match args.next() {
        Some(p) => motor::usable(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?)?.0,
        None => vec![],
    };
    let mut file = ork::open(ork::BLANK.as_bytes())?;
    for kind in ["fins", "motor tube", "parachute"] {
        file.add(kind, None)?;
    }
    let m = own.first().cloned().or_else(|| motor::known().into_iter().find(|m| m.name == "D12")).ok_or("there is no motor: give a file")?;
    file.choose(&m, m.delays.first().copied());
    let (r, motors, i, launch) = rocket::ready_with(&file, &own);
    let trip = fly::fly(&r, &motors[i], &launch);
    for p in &r.parts {
        println!("{:>7.1} mm  {:>6.1} g  {}", p.at * 1e3, p.mass * 1e3, p.name);
    }
    println!("{} {}: apogee {:.0} m, stability {:.2} cal", motors[i].maker, motors[i].name, trip.top, trip.stable.map_or(0., |s| s.0));
    for c in fly::check(&r, &motors[i], &launch, &trip) {
        println!("{:?}: {}", c.grade, c.title);
    }
    if let Some(out) = args.next() {
        std::fs::write(&out, file.write()?).map_err(|e| format!("{out}: {e}"))?;
    }
    Ok(())
}
