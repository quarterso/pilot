//! `pilot linear FILE.plane` (row 64): level flight of an aircraft at one speed, and the linear model of small motions about it,
//! as matrices for a control design tool.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::plane::study::linear;
use crate::plane::{Foils, Grade, Plane, Study};
use serde_json::json;

pub const HELP: &str = "pilot linear FILE.plane [--speed 18 m/s] [--out MODEL.json|MODEL.m] [--json]
  trims the aircraft in level flight at the speed (without --speed: the one of the file, or the one for the longest range) and gives x' = A x + B u for small motions about it. Longitudinal: x = u m/s (ahead), w m/s (down), q rad/s, theta rad; the input is the elevator in rad, trailing edge down. Lateral: x = beta rad, p rad/s, r rad/s, phi rad; the inputs are aileron and rudder in rad. Every state is an output. --out: the matrices as JSON, or as a file for MATLAB and Octave; never over a file that is there.
  Not in the model: the drag of a moved elevator, the side force of a moved rudder, the motor, the bending of the structure and the servos. The coefficients are calculated and not measured. Do not use this for safety decisions.
  exit 0 trimmed, 3 it cannot be trimmed at that speed, 5 Not checked, 2 bad input";

type M4 = [[f64; 4]; 4];

fn matlab(name: &str, rows: &[Vec<f64>]) -> String {
    let body: Vec<String> = rows.iter().map(|r| r.iter().map(|v| format!("{v:e}")).collect::<Vec<_>>().join(" ")).collect();
    format!("{name} = [{}];\n", body.join("; "))
}

fn rows(a: &M4) -> Vec<Vec<f64>> {
    a.iter().map(|r| r.to_vec()).collect()
}

/// Columns side by side: one row for each state.
fn columns(c: &[[f64; 4]]) -> Vec<Vec<f64>> {
    (0..4).map(|i| c.iter().map(|x| x[i]).collect()).collect()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--speed", "--out"], &["--json"])?;
    let file = a.file("linear needs an aircraft file")?.to_string();
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let mut p = Plane::whole(&text).map_err(|e| format!("{file}: {e}"))?;
    if let Some(q) = a.q("--speed", &[Dim::Speed])? {
        p.day.speed = field::positive(q, "--speed")?.si;
    }
    let out = a.one("--out")?;
    let ending = out.map(|o| Path::new(o).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default());
    if ending.as_deref().is_some_and(|e| !["json", "m"].contains(&e)) {
        return Err("--out ends with .json or .m".into());
    }
    let s = Study::new(&p, &mut Foils::beside(Path::new(&file).parent())).map_err(|e| format!("{file}: {e}"))?;
    let c = s.cruise;
    let mut checks = vec![];
    // The study flies just above the stall when a slower speed is asked for.
    if p.day.speed > 0. && field::under(c.speed, p.day.speed) || p.day.speed > 0. && field::over(c.speed, p.day.speed) {
        checks.push(Check::new("Trim", Res::Fail, format!("{} m/s is below the stall speed of {} m/s: there is no level flight to linearize about", num(p.day.speed), num(s.stall))));
    }
    if p.power.most > 0. && c.climb < 0. {
        checks.push(Check::new("Trim", Res::Fail, format!("level flight at {} m/s needs more power than the motor limit of {} W", num(c.speed), num(p.power.most))));
    }
    let stops: Vec<&str> = s.checks.iter().filter(|c| c.grade == Grade::Stop && c.title.starts_with("Not enough elevator")).map(|c| c.title.as_str()).collect();
    if !stops.is_empty() {
        checks.push(Check::new("Trim", Res::Fail, stops.join("; ")));
    }
    if s.slopes.elevator[1] == 0. {
        checks.push(Check::new("Trim", Res::Not, "no surface has an elevator, so a trimmed aircraft was assumed"));
    }
    if s.least_re < 6e4 || c.sure < 0.8 {
        checks.push(Check::new("Coefficients", Res::Not, "the airfoil data is not reliable for this design at this speed (small chord or low speed)"));
    }
    let l = linear(&s.slopes, &s.weight, [s.area, s.chord, s.span], p.day.air().0, c.speed, c.lift, c.drag, s.aspect);
    let b_long = columns(&[l.elevator]);
    let b_lat = columns(&[l.aileron, l.rudder]);
    let (a_long, a_lat) = (rows(&l.long), rows(&l.wide));
    if [&a_long, &a_lat, &b_long, &b_lat].iter().any(|m| m.iter().flatten().any(|v| !v.is_finite())) {
        return Err(format!("{file}: the calculation gives no number for the model"));
    }
    if checks.is_empty() {
        checks.push(Check::new("Trim", Res::Pass, format!("level flight at {} m/s: angle of attack {} deg, elevator {} deg, CL {}, thrust {} N", num(c.speed), num(c.angle), num(c.elevator), num(c.lift), num(c.force))));
    }
    let code = calc::exit_code(&checks);
    let model = json!({
        "aircraft": p.name, "speed_m_s": c.speed, "altitude_m": p.day.height, "air_density_kg_m3": p.day.air().0, "mass_kg": s.weight.mass,
        "trim": {"angle_of_attack_deg": c.angle, "elevator_deg": c.elevator, "cl": c.lift, "cd": c.drag, "thrust_n": c.force},
        "longitudinal": {"states": ["u m/s", "w m/s", "q rad/s", "theta rad"], "inputs": ["elevator rad"], "a": a_long, "b": b_long},
        "lateral": {"states": ["beta rad", "p rad/s", "r rad/s", "phi rad"], "inputs": ["aileron rad", "rudder rad"], "a": a_lat, "b": b_lat},
    });
    let mut notes = vec!["Calculated and not measured. Not in the model: drag of a moved elevator, side force of a moved rudder, motor, structure and servos".to_string()];
    for (name, m) in [("A, longitudinal (u, w, q, theta)", &a_long), ("B, longitudinal (elevator)", &b_long), ("A, lateral (beta, p, r, phi)", &a_lat), ("B, lateral (aileron, rudder)", &b_lat)] {
        notes.push(name.to_string());
        notes.extend(m.iter().map(|r| format!("  {}", r.iter().map(|v| format!("{:>10}", num(*v))).collect::<Vec<_>>().join(" "))));
    }
    if let Some(out) = out {
        // A design tool shows no doubt, so a model in doubt is not handed on.
        if code != 0 {
            return Err(format!("{out} was not written: {}", checks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("; ")));
        }
        let body = if ending.as_deref() == Some("json") {
            format!("{model:#}\n")
        } else {
            let head = "% Linear model by Pilot, calculated and not measured. x' = A x + B u\n% Longitudinal: u m/s, w m/s, q rad/s, theta rad; elevator rad\n% Lateral: beta rad, p rad/s, r rad/s, phi rad; aileron rad, rudder rad\n";
            format!("{head}V = {:e};\n{}{}{}{}", c.speed, matlab("A_long", &a_long), matlab("B_long", &b_long), matlab("A_lat", &a_lat), matlab("B_lat", &b_lat))
        };
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, body.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Trim and linear model", &notes, &checks, model, a.has("--json")))
}
