//! `pilot inputs doublet|sweep` (row 37): the input signal of a system identification test, written as a table.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot inputs doublet --axis roll --amplitude 5 deg --max-amplitude 10 deg --half 0.5 s --lead 2 s --tail 3 s --rate 50 Hz --out FILE.csv [--json]
usage: pilot inputs sweep --axis roll --amplitude 5 deg --max-amplitude 10 deg --from 0.2 Hz --to 4 Hz --duration 40 s --lead 2 s --tail 3 s --rate 50 Hz --out FILE.csv [--json]
  doublet: zero for --lead, +amplitude for --half, -amplitude for --half, zero for --tail. sweep: a sine whose frequency rises in a straight line from --from to --to. It stops at the last zero within --duration. --max-amplitude is your own limit (Pilot has none): more is refused. The rate is at least 10 samples in one period of the fastest frequency. The table is added on top of your pilot or autopilot command by your own tools; nothing is sent to a vehicle, and what the structure or the flight envelope can take is not checked. Never over a file that is there.
  exit 0 written, 2 bad input";

/// "4 Hz", above 0.
fn hertz(a: &Args, k: &str) -> Result<f64, String> {
    let s = a.one(k)?.ok_or_else(|| format!("{k} is needed, in Hz"))?;
    let (v, u) = calc::quantity(s)?;
    if u != "hz" || !(v > 0.) {
        return Err(format!("{k}: \"{s}\" is not a number above 0 with Hz"));
    }
    Ok(v)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--axis", "--amplitude", "--max-amplitude", "--half", "--from", "--to", "--duration", "--lead", "--tail", "--rate", "--out"], &["--json"])?;
    let kind = a.file("inputs needs doublet or sweep")?.to_string();
    let axis = a.one("--axis")?.map(str::trim).filter(|s| !s.is_empty() && !s.contains(['\n', ','])).ok_or("--axis is needed: which input is moved, such as --axis roll")?;
    let amp = field::positive(a.q_any("--amplitude")?.ok_or("--amplitude is needed, with its unit")?, "--amplitude")?;
    let most = field::positive(a.q_any("--max-amplitude")?.ok_or("--max-amplitude is needed: the most your aircraft may be given")?, "--max-amplitude")?;
    if !field::same_kind(&amp.as_u(), &most.as_u()) {
        return Err("--amplitude and --max-amplitude are different kinds of unit".into());
    }
    if field::over(amp.si, most.si) {
        return Err(format!("{} is above your {}. No file was written", amp.show(amp.si), most.show(most.si)));
    }
    let time = |k: &str| -> Result<f64, String> { Ok(field::positive(a.q(k, &[Dim::Time])?.ok_or_else(|| format!("{k} is needed, such as {k} 2 s"))?, k)?.si) };
    let (lead, tail, rate) = (time("--lead")?, time("--tail")?, hertz(&a, "--rate")?);
    let peak = amp.user(amp.si);
    let not = |keys: &[&str]| -> Result<(), String> {
        match keys.iter().find(|k| !a.all(k).is_empty()) {
            Some(k) => Err(format!("{k} is not used for a {kind}")),
            None => Ok(()),
        }
    };
    let (length, fastest, f0, half): (f64, f64, f64, f64) = match kind.as_str() {
        "doublet" => {
            not(&["--from", "--to", "--duration"])?;
            let half = time("--half")?;
            (2. * half, 1. / (2. * half), 0., half)
        }
        "sweep" => {
            not(&["--half"])?;
            let (f0, f1, d) = (hertz(&a, "--from")?, hertz(&a, "--to")?, time("--duration")?);
            if !(f1 > f0) {
                return Err("--to must be above --from".into());
            }
            (d, f1, f0, 0.)
        }
        _ => return Err("inputs needs doublet or sweep".into()),
    };
    if field::under(rate, 10. * fastest) {
        return Err(format!("--rate {} Hz is under 10 samples a period at {} Hz", num(rate), num(fastest)));
    }
    // A sweep ends where the sine is at zero, the last such place within --duration: no jump back.
    let length = if kind == "sweep" {
        let k = (fastest - f0) / length;
        let halves = (2. * (f0 * length + k * length * length / 2.) + 1e-9).floor();
        if halves < 1. {
            return Err("--duration is shorter than half a period".into());
        }
        ((f0 * f0 + k * halves).sqrt() - f0) / k
    } else {
        length
    };
    let total = lead + length + tail;
    let count = (total * rate + 1e-9).floor();
    if !(count <= 1e6) {
        return Err("the table would have more than a million rows".into());
    }
    // A step is at a sample: a half that is no whole number of samples would change the doublet.
    if kind == "doublet" && [lead, half].iter().any(|x| (x * rate - (x * rate).round()).abs() > 1e-6) {
        return Err("--lead and --half must be a whole number of samples at this --rate".into());
    }
    let mut text = format!("# {kind} on {axis}, amplitude {} {}\ntime_s,input_{}\n", num(peak), amp.unit, amp.unit.replace([',', ' '], ""));
    let rise = if kind == "sweep" { (fastest - f0) / time("--duration")? } else { 0. };
    let lead_n = (lead * rate).round() as usize;
    let half_n = (half * rate).round() as usize;
    for i in 0..=count as usize {
        let t = i as f64 / rate;
        let v = if kind == "doublet" {
            if i < lead_n || i >= lead_n + 2 * half_n {
                0.
            } else if i < lead_n + half_n {
                peak
            } else {
                -peak
            }
        } else {
            let s = t - lead;
            if s < 0. || s > length {
                0.
            } else {
                peak * (2. * std::f64::consts::PI * (f0 * s + rise * s * s / 2.)).sin()
            }
        };
        text += &format!("{t},{v}\n");
    }
    let out = a.one("--out")?.ok_or("--out is needed: the file to write")?;
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    if a.has("--json") {
        println!("{:#}", json!({"written": out, "rows": count as usize + 1, "length_s": total, "amplitude": peak, "unit": amp.unit, "axis": axis}));
    } else {
        println!("{kind} on {axis}: {} rows, {} s, amplitude {} {}, written to {out}", count as usize + 1, num(total), num(peak), amp.unit);
    }
    Ok(0)
}
