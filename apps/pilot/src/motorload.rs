//! `pilot motor-current LOG --current NAME --continuous 20 A --i2t 400 A2s [--speed NAME --command NAME ...]` (row 161): the
//! current of a motor against its command, from a log of a robot, a drone or a stand. Two checks.
//!
//! Thermal: the size of the current is taken (the sign is ignored: many drives write a current with a minus sign). The current
//! may go above --continuous (the rating that the motor takes for ever), but the part above it is paid for in heat: the overload
//! is the integral of (I^2 - continuous^2) dt over the time that |I| is above --continuous, in A2s, and must be at most --i2t,
//! the I squared t limit that you type. The integral is exact for a current that is a straight line between samples. There is
//! NO cooling in this model: the overload is only added up, never given back, so it is cautious. The two limits are yours;
//! Pilot does not know the motor.
//!
//! Stall (only with --speed): a stall is a time when, at the same samples, the current is at least --stall-current, the command
//! is at least --command-min (the motor is asked to turn) and the speed is at most --speed-low (it does not). All three are taken
//! by size, so a stall in reverse counts and a motor that spins fast in reverse is not slow. It FAILS when one
//! stall lasts longer than --stall-time. A stall runs from the first to the last sample that meets all three, and the true
//! stall can be up to two steps longer (and one that no sample saw, up to one step), so a PASS needs the step of the log small
//! enough for that: otherwise it is Not checked, and so is a log where the motor was never commanded, where the speed never
//! changes (a dead sensor), a gap of more than three usual steps, or a log that may be cut. Without --speed the log has no
//! speed and only the thermal part is judged (said in the output).
//! A log of fewer than 10 samples, or a current that never changes (a dead sensor), is Not checked for a PASS.
//! The signals must share one time base. Units are in the headings or on the command line, never guessed.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim, Q, U};
use serde_json::json;

pub const HELP: &str = "pilot motor-current LOG --current NAME --continuous 20 A --i2t 400 A2s [--speed NAME --command NAME --stall-current 15 A --command-min 20 % --speed-low 500 rpm --stall-time 0.5 s] [--current-unit A] [--speed-unit rpm] [--command-unit %] [--time COLUMN] [--json]
  thermal: the part of the current above --continuous is added up as I squared t (A2s) and judged against --i2t; no cooling is counted, the sign of the current is ignored. stall (needs --speed and --command): current high while the speed is low against the command, for longer than --stall-time. The stall takes the size of the speed and of the command too, so reverse counts. A log without speed judges the thermal part only. Every limit is typed by you; units are in the headings or on the command line.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// The overload I^2 - c^2 in A2s and the seconds that |I| is above c, for a current that is straight between the samples.
fn overload(t: &[f64], i: &[f64], c: f64) -> (f64, f64) {
    let (mut sum, mut above) = (0., 0.);
    for k in 0..t.len().saturating_sub(1) {
        let (a, b, h) = (i[k], i[k + 1], t[k + 1] - t[k]);
        let mut cuts = vec![0., 1.];
        if a != b {
            for level in [c, -c] {
                let s = (level - a) / (b - a);
                if s > 0. && s < 1. {
                    cuts.push(s);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let (p, q) = (a + (b - a) * w[0], a + (b - a) * w[1]);
            if ((p + q) / 2.).abs() > c {
                sum += h * (w[1] - w[0]) * ((p * p + p * q + q * q) / 3. - c * c);
                above += h * (w[1] - w[0]);
            }
        }
    }
    (sum, above)
}

fn i2t(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("--i2t: {e}"))?;
    if !matches!(u.as_str(), "a2s" | "a^2s" | "a^2.s" | "a2.s" | "a²s") {
        return Err(format!("--i2t: \"{}\" must be in A2s (the current squared times the time), such as 400 A2s", s.trim()));
    }
    if !(v > 0.) {
        return Err("--i2t: the value must be above 0".into());
    }
    Ok(v)
}

/// A typed limit in the base unit, when it is of the kind of the signal.
fn in_kind(q: &Q, u: &U, what: &str) -> Result<f64, String> {
    if !field::same_kind(&q.as_u(), u) {
        return Err(format!("{what} is in {}, but the signal is in {}: write it in the unit of the signal", q.unit, u.text));
    }
    Ok(q.si)
}

/// A signal of the log with the same times as the current, and its unit.
fn same_base<'a>(log: &'a crate::log::FlightLog, name: &str, said: Option<&str>, t: &[f64]) -> Result<(&'a String, Vec<f64>, U), String> {
    let (key, s) = field::find(log, name)?;
    field::sound(key, s)?;
    if s.t != t {
        return Err(format!("\"{key}\" has other times than the current: the signals must share one time base, and Pilot does not resample"));
    }
    let u = field::signal_unit(log, key, said)?;
    Ok((key, s.v.iter().map(|x| x * u.per).collect(), u))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--current", "--current-unit", "--continuous", "--i2t", "--speed", "--speed-unit", "--command", "--command-unit", "--stall-current", "--command-min", "--speed-low", "--stall-time", "--time"], &["--json"])?;
    let file = a.file("motor-current needs a log file")?.to_string();
    let cur_name = a.one("--current")?.ok_or("say the signal of the motor current: --current NAME")?;
    let cont = field::positive(a.q("--continuous", &[Dim::Current])?.ok_or("give the continuous current of the motor: --continuous 20 A")?, "--continuous")?;
    let i2t_limit = i2t(a.one("--i2t")?.ok_or("give the I squared t limit of the motor: --i2t 400 A2s")?)?;
    let want_stall = a.one("--speed")?.is_some();
    if !want_stall {
        for f in ["--command", "--stall-current", "--command-min", "--speed-low", "--stall-time", "--speed-unit", "--command-unit"] {
            if a.one(f)?.is_some() {
                return Err(format!("{f} is for the stall check, which needs the speed of the motor: --speed NAME. A log without speed judges the thermal part only"));
            }
        }
    }
    let log = field::open(&file, a.one("--time")?)?;
    let (ckey, cs) = field::find(&log, cur_name)?;
    field::sound(ckey, cs)?;
    let cu = field::signal_unit(&log, ckey, a.one("--current-unit")?)?;
    if cu.dim != Some(Dim::Current) {
        return Err(format!("\"{ckey}\" is in {}, which is not a current (A, mA)", cu.text));
    }
    let t = &cs.t;
    let n = t.len();
    let amps: Vec<f64> = cs.v.iter().map(|x| x * cu.per).collect();
    let usual = field::median_step(t).ok_or_else(|| format!("{file}: \"{ckey}\" has fewer than two samples"))?;
    let gap = field::first_gap(t);
    let mut checks = vec![];
    let mut notes = vec![format!("log {file}; current \"{ckey}\" in {}; {n} samples from {} s to {} s, usual step {} s", cu.text, num(t[0]), num(t[n - 1]), num(usual))];
    let mut keys: Vec<&str> = vec![ckey.as_str()];

    // Thermal.
    let (over, above) = overload(t, &amps, cont.si);
    let peak = amps.iter().fold(0., |m: f64, x| m.max(x.abs()));
    let mut doubts = vec![];
    if n < 10 {
        doubts.push(format!("the log has only {n} samples: at least 10 are needed"));
    }
    if amps.iter().all(|x| *x == amps[0]) {
        doubts.push(format!("the current is {} A at every sample: a dead or frozen sensor, or a log of a motor that did not run", num(amps[0])));
    }
    if let Some(g) = gap {
        doubts.push(field::gap_words(g, &format!("\"{ckey}\"")));
    }
    let partial = field::partial(&log, ckey, cs, f64::NEG_INFINITY, f64::INFINITY);
    doubts.extend(partial.clone());
    let mut extra = json!({"file": file, "samples": n, "peak_current_a": peak, "continuous_a": cont.si, "overload_a2s": over, "seconds_above_continuous": above});
    // Stall.
    let mut stalled = false;
    if want_stall {
        let s_name = a.one("--speed")?.unwrap_or_default();
        let c_name = a.one("--command")?.ok_or("--speed needs --command: the stall is current high while the speed is low against the command")?;
        let (skey, speed, su) = same_base(&log, s_name, a.one("--speed-unit")?, t)?;
        let (mkey, cmd, mu) = same_base(&log, c_name, a.one("--command-unit")?, t)?;
        for (one, other, flags) in [(skey, mkey, "--speed and --command"), (skey, ckey, "--speed and --current"), (mkey, ckey, "--command and --current")] {
            if one == other {
                return Err(format!("{flags} are the same signal, \"{one}\": a stall is seen only when each is measured on its own"));
            }
        }
        let sc = field::positive(a.q("--stall-current", &[Dim::Current])?.ok_or("give the current that counts as high: --stall-current 15 A")?, "--stall-current")?;
        let cmin = in_kind(&field::qty_any(a.one("--command-min")?.ok_or("give the command from which the motor is asked to turn: --command-min 20 %")?, "--command-min")?, &mu, "--command-min")?;
        let slow = in_kind(&field::qty_any(a.one("--speed-low")?.ok_or("give the speed that counts as low: --speed-low 500 rpm")?, "--speed-low")?, &su, "--speed-low")?;
        if cmin < 0. || slow < 0. {
            return Err("--command-min and --speed-low are sizes, the same forward and reverse: write them without a minus sign".into());
        }
        let tt = field::positive(a.q("--stall-time", &[Dim::Time])?.ok_or("give the longest stall that is allowed: --stall-time 0.5 s")?, "--stall-time")?;
        keys.push(skey.as_str());
        keys.push(mkey.as_str());
        let cond: Vec<bool> = (0..n).map(|k| amps[k].abs() >= sc.si && cmd[k].abs() >= cmin && speed[k].abs() <= slow).collect();
        let mut runs: Vec<(usize, usize)> = vec![];
        let mut k = 0;
        while k < n {
            if cond[k] {
                let s = k;
                while k + 1 < n && cond[k + 1] && t[k + 1] - t[k] <= 3. * usual {
                    k += 1;
                }
                runs.push((s, k));
            }
            k += 1;
        }
        let best = runs.iter().copied().max_by(|x, y| (t[x.1] - t[x.0]).total_cmp(&(t[y.1] - t[y.0])));
        let d = best.map_or(0., |(s, e)| t[e] - t[s]);
        let tt_s = tt.si;
        let bound = if best.is_some() { d + 2. * usual } else { usual };
        let mut sd = vec![];
        if let Some(g) = gap {
            sd.push(field::gap_words(g, "the log"));
        }
        sd.extend(partial);
        if !cmd.iter().any(|c| c.abs() >= cmin) {
            sd.push(format!("the motor was never commanded: no sample of \"{mkey}\" reaches {}", mu_show(cmin, &mu)));
        }
        if speed.iter().all(|x| *x == speed[0]) {
            sd.push("the speed is the same at every sample: a dead or frozen sensor".to_string());
        }
        if n < 10 {
            sd.push(format!("the log has only {n} samples: at least 10 are needed"));
        }
        let fail = field::over(d, tt_s);
        if !fail && field::over(bound, tt_s) {
            sd.push(format!("the step of {} s is too coarse to say that no stall lasted longer than {} s (the longest seen is {} s and the true one can be {} s longer)", num(usual), num(tt_s), num(d), num(bound - d)));
        }
        if let Some(w) = field::doubt(&log, &keys) {
            sd.push(w);
        }
        let text = match best {
            Some((s, e)) => format!("the longest stall runs from {} s to {} s: {} s, at most {} s allowed; there the current is up to {} A, the speed down to {} {} and the command {} {}", num(t[s]), num(t[e]), num(d), num(tt_s), num(amps[s..=e].iter().fold(0., |m: f64, x| m.max(x.abs()))), num(speed[s..=e].iter().fold(f64::INFINITY, |m: f64, x| m.min(x.abs())) / su.per), su.text, num(cmd[s..=e].iter().fold(f64::INFINITY, |m: f64, x| m.min(x.abs())) / mu.per), mu.text),
            None => format!("no sample has a current of {} A or more with the command at {} {} or more and the speed at {} {} or less", num(sc.si), num(cmin / mu.per), mu.text, num(slow / su.per), su.text),
        };
        stalled = true;
        checks.push(field::make("Stall", fail, &sd, text, Some((d, tt_s, tt_s - d, "s"))));
        extra["stall"] = json!({"longest_s": d, "limit_s": tt_s, "runs": runs.len(), "speed_signal": skey, "command_signal": mkey});
    } else {
        notes.push("the log has no speed (none was named): the stall part is not judged, only the thermal part".to_string());
    }
    if let Some(w) = field::doubt(&log, &keys[..1]) {
        doubts.push(w);
    }
    let text = format!("above {} A for {} s; the overload is {} A2s, at most {} A2s allowed (peak {} A); no cooling is counted", num(cont.si), num(above), num(over), num(i2t_limit), num(peak));
    checks.insert(0, field::make("Thermal rating", field::over(over, i2t_limit), &doubts, text, Some((over, i2t_limit, i2t_limit - over, "A2s"))));
    notes.push("thermal: overload = integral of (I^2 - continuous^2) dt where |I| is above the continuous current; the sign of the current is ignored; both limits are yours, Pilot does not know the motor; a peak shorter than a step of the log is not seen".to_string());
    if stalled {
        notes.push("stall: the samples where current >= stall current, command >= command minimum and speed <= speed limit, each by its size (forward and reverse alike); one run is the first to the last such sample; the true stall can be up to two steps longer".to_string());
    }
    Ok(calc::show("Motor current against command", &notes, &checks, extra, a.has("--json")))
}

fn mu_show(v: f64, u: &U) -> String {
    format!("{} {}", num(v / u.per), u.text)
}
