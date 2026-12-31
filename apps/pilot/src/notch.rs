//! `pilot notch LOG` (row 96): the frequency and width of a notch filter for the strongest vibration of a signal, read from
//! its spectrum. The spectrum is the one of `spectrum.rs`: Hann windows that overlap by half, averaged.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use crate::spectrum::{spectrum, Spectrum};
use crate::usable;
use serde_json::{json, Value};

pub const HELP: &str = "pilot notch LOG --signal NAME [--signal NAME2 ...] --low 40 Hz --high 200 Hz [--loop 15 Hz] [--from 10 s] [--to 60 s] [--time COLUMN] [--json]
  for the strongest peak of each signal inside the band: the center of a notch filter, its width (where the peak has fallen to 0.707 of its height on each side), Q = center / width, and the next strong peaks. A peak counts when it is at least 3 times the middle value of the band (the choice of Pilot). A peak narrower than 2 points of the spectrum, as of a steady tone, has the width of the analysis window and not of the vibration: its width and Q are Not checked. Look at a span in which the motors run steadily. A vibration above half of the logging rate shows at a wrong frequency, and the log cannot tell. Set the values in the autopilot yourself, and fly and log again to see the effect.
  --loop: the crossover frequency of your control loop. The answer then has the phase that the notch takes from the loop there: atan(f width / (center^2 - f^2)), for the filter (s^2 + w0^2) / (s^2 + (w0 / Q) s + w0^2).
  exit 0 a notch for every signal, 5 one has no clear answer or the log is in doubt, 2 bad input";

struct Notch {
    center: f64,
    width: f64,
    amplitude: f64,
    others: Vec<(f64, f64)>,
}

fn read(sp: &Spectrum, low: f64, high: f64) -> Result<Notch, String> {
    let n = sp.freq.len().min(sp.amp.len());
    if n < 3 {
        return Err("the spectrum is too short".into());
    }
    let step = sp.freq[1] - sp.freq[0];
    if high >= sp.rate / 2. {
        return Err(format!("the signal has {} samples a second, which shows frequencies below {} Hz only: lower --high", num(sp.rate), num(sp.rate / 2.)));
    }
    let band: Vec<usize> = (1..n - 1).filter(|&i| sp.freq[i] >= low && sp.freq[i] <= high).collect();
    if band.len() < 3 {
        return Err(format!("the band holds fewer than 3 points of the spectrum, which are {} Hz apart: widen it or take a longer span", num(step)));
    }
    let k = band.iter().copied().fold(band[0], |b, i| if sp.amp[i] > sp.amp[b] { i } else { b });
    let peak = sp.amp[k];
    if sp.amp[k - 1] > peak || sp.amp[k + 1] > peak {
        return Err("the signal is stronger just outside the band: widen it".into());
    }
    let mut sorted: Vec<f64> = band.iter().map(|&i| sp.amp[i]).collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted[sorted.len() / 2];
    if !(peak > 0. && peak >= 3. * middle) {
        return Err("there is no clear peak in the band".into());
    }
    let half = peak / std::f64::consts::SQRT_2;
    let mut i = k;
    while i > 0 && sp.amp[i] >= half {
        i -= 1;
    }
    let mut j = k;
    while j + 1 < n && sp.amp[j] >= half {
        j += 1;
    }
    if sp.amp[i] >= half || sp.amp[j] >= half {
        return Err("the peak does not fall off on both sides, so it has no width".into());
    }
    let left = sp.freq[i] + (half - sp.amp[i]) / (sp.amp[i + 1] - sp.amp[i]) * step;
    let right = sp.freq[j - 1] + (sp.amp[j - 1] - half) / (sp.amp[j - 1] - sp.amp[j]) * step;
    let mut others: Vec<(f64, f64)> = band.iter().copied().filter(|&m| (m < i || m > j) && sp.amp[m] >= sp.amp[m - 1] && sp.amp[m] > sp.amp[m + 1] && sp.amp[m] >= 3. * middle && sp.amp[m] >= 0.25 * peak).map(|m| (sp.freq[m], sp.amp[m])).collect();
    others.sort_by(|a, b| b.1.total_cmp(&a.1));
    others.truncate(3);
    Ok(Notch { center: (left + right) / 2., width: right - left, amplitude: peak, others })
}

/// The notch for the strongest vibration above 30 Hz of a signal between two times, in words for the window.
pub fn suggest(s: &crate::log::Series, from: f64, to: f64) -> Result<String, String> {
    let sp = spectrum(s, from, to)?;
    let n = read(&sp, 30., 0.49 * sp.rate)?;
    Ok(if n.width < 2. * (sp.freq[1] - sp.freq[0]) {
        format!("Notch filter: center {:.0} Hz. Width: Not checked, the peak is as narrow as the analysis can show", n.center)
    } else {
        format!("Notch filter for the strongest vibration above 30 Hz: center {:.0} Hz, width {:.0} Hz, Q {:.1}", n.center, n.width, n.center / n.width)
    })
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--signal", "--low", "--high", "--loop", "--from", "--to", "--time"], &["--json"])?;
    let file = a.file("notch needs a log")?.to_string();
    let signals = a.all("--signal");
    if signals.is_empty() {
        return Err("name a signal: --signal NAME".into());
    }
    let hz = |flag: &str| -> Result<f64, String> {
        let text = a.one(flag)?.ok_or_else(|| format!("{flag} is needed, such as {flag} 40 Hz"))?;
        calc::plain(text, "hz").map_err(|e| format!("{flag}: {e}"))
    };
    let (low, high) = (hz("--low")?, hz("--high")?);
    if !(low > 0. && high > low) {
        return Err("--low is above 0, and --high is above --low".into());
    }
    let crossover = a.one("--loop")?.map(|_| hz("--loop")).transpose()?;
    if crossover.is_some_and(|f| !(f > 0.)) {
        return Err("--loop is above 0".into());
    }
    let from = a.q("--from", &[Dim::Time])?.map(|q| q.si);
    let to = a.q("--to", &[Dim::Time])?.map(|q| q.si);
    let log = field::open(&file, a.one("--time")?)?;
    let mut rows = vec![];
    let mut unsure = false;
    for name in signals {
        let (key, s) = field::find(&log, name)?;
        field::sound(key, s)?;
        let mut doubts = usable::doubts_on(&log, &[key]);
        let step = field::median_step(&s.t).unwrap_or(0.);
        match from {
            Some(f) if s.t.first().is_some_and(|t| *t > f + 1.5 * step) => doubts.push(format!("the signal begins after --from, at {} s", num(s.t[0]))),
            _ => {}
        }
        match to {
            Some(f) if s.t.last().is_some_and(|t| *t < f - 1.5 * step) => doubts.push(format!("the signal ends before --to, at {} s", num(s.t[s.t.len() - 1]))),
            _ => {}
        }
        if from.is_none() && to.is_none() {
            doubts.extend(usable::short(&log, key, s));
        }
        let (start, end) = (from.unwrap_or(f64::NEG_INFINITY), to.unwrap_or(f64::INFINITY));
        let span: Vec<(f64, f64)> = s.t.iter().copied().zip(s.v.iter().copied()).filter(|p| p.0 >= start && p.0 <= end).collect();
        if let Some(g) = field::first_gap(&span.iter().map(|p| p.0).collect::<Vec<_>>()).or_else(|| field::gap_over(&s.t, start, end)) {
            doubts.push(field::gap_words(g, key));
        }
        let mean = span.iter().map(|p| p.1).sum::<f64>() / span.len().max(1) as f64;
        let spread = (span.iter().map(|p| (p.1 - mean).powi(2)).sum::<f64>() / span.len().max(1) as f64).sqrt();
        let answer = if !(spread > 1e-9 * (1. + mean.abs())) { Err("the signal does not change in the span".to_string()) } else { spectrum(s, start, end).and_then(|sp| read(&sp, low, high).map(|n| (n, sp.freq[1] - sp.freq[0]))) };
        // What is left of the arithmetic is no vibration, however it is shaped.
        let answer = answer.and_then(|(n, apart)| if n.amplitude > 1e-6 * spread { Ok((n, apart)) } else { Err("there is no vibration in the band".to_string()) });
        let row = match answer {
            Ok((n, apart)) => {
                let narrow = n.width < 2. * apart;
                // Phase is asked for below the notch only: a loop that crosses over at or above it needs a different design.
                let lag = crossover.filter(|f| !narrow && *f < n.center).map(|f| (f * n.width / (n.center * n.center - f * f)).atan().to_degrees());
                unsure |= narrow || !doubts.is_empty() || crossover.is_some() && lag.is_none();
                json!({"signal": key, "center_hz": n.center, "width_hz": (!narrow).then_some(n.width), "q": (!narrow).then(|| n.center / n.width), "amplitude": n.amplitude, "resolution_hz": apart, "phase_lost_at_loop_deg": lag, "as_narrow_as_the_data_can_show": narrow, "other_peaks": n.others.iter().map(|p| json!({"hz": p.0, "amplitude": p.1})).collect::<Vec<Value>>(), "doubts": doubts})
            }
            Err(why) => {
                unsure = true;
                json!({"signal": key, "center_hz": null, "why": why, "doubts": doubts})
            }
        };
        rows.push(row);
    }
    let code = if unsure { 5 } else { 0 };
    if a.has("--json") {
        println!("{:#}", json!({"band_hz": [low, high], "signals": rows, "exit": code}));
    } else {
        for r in &rows {
            let n = |k: &str| r[k].as_f64().map_or("-".to_string(), num);
            let key = r["signal"].as_str().unwrap_or("");
            match r["center_hz"].as_f64() {
                Some(_) => {
                    if r["as_narrow_as_the_data_can_show"] == true {
                        println!("{key}: notch at {} Hz, peak amplitude {}", n("center_hz"), n("amplitude"));
                        println!("  Width and Q: Not checked. The peak is as narrow as the analysis window (points {} Hz apart), so its width is that of the window and not of the vibration", n("resolution_hz"));
                    } else {
                        println!("{key}: notch at {} Hz, width {} Hz, Q {}, peak amplitude {}", n("center_hz"), n("width_hz"), n("q"), n("amplitude"));
                    }
                    if let Some(f) = crossover {
                        println!("  Phase lost at the loop's {} Hz: {}", num(f), r["phase_lost_at_loop_deg"].as_f64().map_or("Not checked, there is no width or the loop is not below the notch".to_string(), |d| format!("{} deg", num(d))));
                    }
                    for p in r["other_peaks"].as_array().into_iter().flatten() {
                        println!("  Another peak at {} Hz, amplitude {}", p["hz"].as_f64().map_or("-".to_string(), num), p["amplitude"].as_f64().map_or("-".to_string(), num));
                    }
                }
                None => println!("{key}: Not checked, {}", r["why"].as_str().unwrap_or("")),
            }
            for d in r["doubts"].as_array().into_iter().flatten() {
                println!("  In doubt: {}", d.as_str().unwrap_or(""));
            }
        }
    }
    Ok(code)
}
