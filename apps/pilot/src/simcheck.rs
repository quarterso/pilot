//! `pilot simcheck SIM REAL --signal "NAME:0.5 m"` (rows 164, 95): a simulated run or a model's output against a real one.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot simcheck SIM REAL --signal \"NAME:0.5 m\" [--signal ...] (--align start | --offset \"1.5 s\") [--unit \"NAME:m\"]... [--json]
  SIM and REAL: a ROS bag or MCAP, a PX4 or ArduPilot log, or a table. Each signal has the same name in both (a model's output is a table with those names) and a tolerance with its unit. The unit of the signal is that of its heading or log, or what you say with --unit (PX4 logs name none). Both runs must begin and end together, to within one sample step of the one that falls short. --align start: the first sample of the named signals in each file is the same instant. --offset: what to add to a real time to get the simulation's. The simulation is read at each real sample, on a straight line between samples no farther apart than 3 of its usual steps. The same log given for both is refused. PASS: every real sample within the tolerance, the simulation there for all of them, and both files whole. A signal named as a yaw or heading, in deg or rad, is held the short way round, and is not read across a step of more than half a turn (180 deg, or pi rad) between two samples.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--signal", "--align", "--offset", "--unit"], &["--json"])?;
    let [sim_file, real_file] = a.pos.as_slice() else { return Err("simcheck needs the simulated log and the real one".into()) };
    let offset = match (a.one("--align")?, a.q("--offset", &[Dim::Time])?) {
        (Some("start"), None) => None,
        (None, Some(q)) => Some(q.si),
        _ => return Err("say how the two clocks meet: --align start, or --offset \"1.5 s\"".into()),
    };
    // A run held against itself agrees, and shows nothing. A bag can be a folder, which is known by its path alone.
    let place = |f: &String| std::fs::canonicalize(f).ok();
    let bytes = |f: &String| quarter_report::read_file(f, crate::LARGEST_FILE).ok();
    if place(sim_file).is_some_and(|p| place(real_file) == Some(p)) || bytes(sim_file).is_some_and(|b| bytes(real_file) == Some(b)) {
        return Err(format!("{sim_file} and {real_file} are the same log: a run compared with itself shows nothing"));
    }
    let sim = field::open(sim_file, None)?;
    let real = field::open(real_file, None)?;
    let mut said = vec![];
    for u in a.all("--unit") {
        said.push(u.rsplit_once(':').ok_or_else(|| format!("write --unit \"NAME:m\", not \"{u}\""))?);
    }
    let mut wanted = vec![];
    for s in a.all("--signal") {
        let (name, tol) = s.rsplit_once(':').ok_or_else(|| format!("write --signal \"NAME:0.5 m\", not \"{s}\""))?;
        let q = field::qty_any(tol, "the tolerance")?;
        if !(q.si >= 0.) {
            return Err(format!("{name}: a tolerance is not below 0"));
        }
        let (rk, r) = field::find(&real, name)?;
        let (sk, m) = field::find(&sim, name)?;
        for (s, k) in [(r, rk), (m, sk)] {
            if s.t.windows(2).any(|w| w[1] <= w[0]) {
                return Err(format!("the times of \"{k}\" do not rise"));
            }
        }
        // The unit of each signal comes from its file or from --unit, never from the tolerance.
        let unit = said.iter().find(|u| u.0 == name).map(|u| u.1);
        let ur = field::signal_unit(&real, rk, unit)?;
        let um = field::signal_unit(&sim, sk, unit)?;
        if !(field::same_kind(&ur, &q.as_u()) && field::same_kind(&um, &q.as_u())) {
            return Err(format!("{name}: the tolerance is in {}, and the signal is in {} (real) and {} (simulation)", q.unit, ur.text, um.text));
        }
        wanted.push((name.to_string(), q, rk, r, sk, m, ur.per, um.per));
    }
    if wanted.is_empty() {
        return Err("name at least one signal: --signal \"NAME:0.5 m\"".into());
    }
    let real_first = wanted.iter().filter_map(|w| w.3.t.first().copied()).fold(f64::INFINITY, f64::min);
    let sim_first = wanted.iter().filter_map(|w| w.5.t.first().copied()).fold(f64::INFINITY, f64::min);
    let shift = offset.unwrap_or(sim_first - real_first);
    let mut doubts: Vec<String> = usable::doubts(&real).into_iter().map(|d| format!("real: {d}")).collect();
    doubts.extend(usable::doubts(&sim).into_iter().map(|d| format!("simulation: {d}")));
    let mut checks = vec![];
    for (name, q, rk, r, sk, m, ur, um) in &wanted {
        let tol = q.user(q.si);
        let around = if usable::heading(rk) {
            match q.dim {
                Some(Dim::Angle) => Some(std::f64::consts::TAU),
                _ => None,
            }
        } else {
            None
        };
        let allowed = usable::step_allowed(m);
        let half = usable::half_turn(sk, m, (q.dim == Some(Dim::Angle)).then_some(*um));
        let (mut n, mut missing, mut worst, mut worst_at, mut squares) = (0usize, 0usize, 0f64, 0f64, 0f64);
        for (&t, &v) in r.t.iter().zip(&r.v) {
            let other = usable::at(m, t + shift, allowed, half);
            let (true, Some(o)) = (v.is_finite(), other) else {
                missing += 1;
                continue;
            };
            // In the base unit.
            let mut d = o * um - v * ur;
            if let Some(p) = around {
                d -= p * (d / p).round();
            }
            n += 1;
            squares += d * d;
            if d.abs() > worst {
                worst = d.abs();
                worst_at = t;
            }
        }
        let mut why = doubts.clone();
        why.extend(usable::short(&real, rk, r).map(|w| format!("real: {w}")));
        why.extend(usable::short(&sim, sk, m).map(|w| format!("simulation: {w}")));
        why.extend(usable::doubled(&real, rk).map(|w| format!("real: {w}")));
        why.extend(usable::doubled(&sim, sk).map(|w| format!("simulation: {w}")));
        // One run that goes on after the other has ended is a part that was not compared.
        if let (Some(rf), Some(rl), Some(mf), Some(ml)) = (r.t.first(), r.t.last(), m.t.first(), m.t.last()) {
            // The run that falls short may do so by one of its own sample steps, no more.
            let step = |x: &crate::log::Series| field::median_step(&x.t).unwrap_or(0.) * (1. + 1e-9) + 1e-9;
            let (real_step, sim_step) = (step(r), step(m));
            // Above 0: the real run begins late, or ends early. Below 0: the simulation does.
            let (late, early) = (rf + shift - mf, ml - (rl + shift));
            if late > real_step || -late > sim_step || early > real_step || -early > sim_step {
                why.push("the two runs do not begin and end together".to_string());
            }
        }
        if missing > 0 {
            why.push(format!("{missing} real sample(s) have nothing to be compared with"));
        }
        if field::first_gap(&r.t).is_some() {
            why.push("the real signal has a gap".to_string());
        }
        if n < 2 {
            why.push("fewer than 2 samples were compared".to_string());
        }
        let text = if n == 0 {
            "nothing was compared".to_string()
        } else {
            format!("largest difference {} {} at {} s, RMS {} {}, tolerance {} {}, {n} samples", num(q.user(worst)), q.unit, num(worst_at), num(q.user((squares / n as f64).sqrt())), q.unit, num(tol), q.unit)
        };
        let beaten = n > 0 && field::over(worst, q.si);
        checks.push(field::make(name, beaten, &why, text, (n > 0).then(|| (q.user(worst), tol, tol - q.user(worst), q.unit.as_str()))));
    }
    let notes = vec![format!("{sim_file} (simulated) against {real_file} (real); real time + {} s = simulation time", num(shift))];
    Ok(calc::show("Simulation against the real run", &notes, &checks, json!({"shift_s": shift}), a.has("--json")))
}
