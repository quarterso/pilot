//! `pilot bandwidth SWEEP.csv --command NAME --answer NAME --band 0.5 .. 20 Hz --reference 0 dB` (row 157): the closed-loop
//! bandwidth, the resonance peak and the rejection of disturbances at given frequencies, from a logged sweep or a typed table.
//!
//! The loop is closed with the answer fed back against the command (unity feedback) and the answer is in the same kind of unit
//! as the command: then T = answer / command is the closed-loop response, and a disturbance that acts on the answer is cut by
//! S = 1 - T (complex), the sensitivity. Pilot does not know the loop; it reads these two signals only.
//! Sweep (the default): the response is H = Sxy / Sxx, the cross spectrum over the input spectrum, averaged over segments of
//! --segment samples (a power of two; by default the largest that leaves 8 or more) with a Hann window, the mean taken off each
//! segment and a hop of half a segment (Welch). The coherence |Sxy|^2 / (Sxx Syy) says how much of the answer follows the command:
//! a bin below --min-coherence (default 0.8, printed) is not used for a PASS. Samples must be even in time (within 2 %), at least
//! 4 segments, and at least 8 bins in --band. --band says where the sweep excited the loop; Pilot does not guess it.
//! Table (--table): a typed table with a heading line: frequency (Hz, kHz or rad/s), gain (dB or ratio) and phase (deg or rad);
//! every row is trusted as typed and the band is the table's.
//! The reference (0 dB of the gain) is typed: --reference 0 dB (the gain at zero frequency is 1) or --reference lowest (the gain at
//! the lowest bin of the band, which must be good). Bandwidth: the first frequency, from the bottom of the band, where the gain is
//! 3 dB below the reference, by a straight line in dB over log frequency between two bins (as typed: 3 dB, not 3.0103). Peak: the
//! largest gain above the reference. Rejection: |S| in dB at a typed frequency, between the two bins around it (the complex T
//! straight in log frequency); a limit such as -20 dB means |S| at most that. Nothing is extrapolated: a frequency outside the
//! band, or a bin with low coherence in the way, is Not checked; a bandwidth that is not reached in the band can only PASS a
//! minimum that is below the end of the band; a peak with a low-coherence bin in the band cannot PASS.
//! Two points more than an octave apart (a frequency ratio above 2) are not joined by a line: a bandwidth or a rejection between them is
//! Not checked. Where the response at two such points differs by more than a quarter, a bandwidth above them and the peak are Not checked too:
//! nobody measured what the gain did in between. The estimate has the error of any estimate from noisy data, and the band between two bins is not seen.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use serde_json::json;

pub const HELP: &str = "pilot bandwidth SWEEP.csv --command NAME --answer NAME --band 0.5 .. 20 Hz --reference 0 dB|lowest [--bandwidth-min 5 Hz] [--peak-max 3 dB] [--rejection \"-20 dB at 1 Hz\"]... [--segment 1024] [--min-coherence 0.8] [--time COLUMN] [--json]
usage: pilot bandwidth TABLE.csv --table --reference 0 dB|lowest [limits as above]
  closed-loop bandwidth (-3 dB), peak and disturbance rejection |1 - T| of a loop that is closed against its command. From a logged sweep (command and answer in one kind of unit; averaged spectra; bins of low coherence are never used for a PASS) or from a typed table with frequency, gain (dB or ratio) and phase (deg or rad) in its heading. The reference is typed. Nothing is extrapolated; a bandwidth, peak or frequency that the data cannot show is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

struct Bin {
    f: f64,
    re: f64,
    im: f64,
    coh: f64,
    good: bool,
    rel: f64,
}

fn hz(s: &str, what: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("{what}: {e}"))?;
    let per = match u.as_str() {
        "hz" => 1.,
        "khz" => 1e3,
        "" => return Err(format!("{what}: \"{}\" has no unit. Write Hz or kHz", s.trim())),
        _ => return Err(format!("{what}: the unit \"{u}\" of \"{}\" is not a frequency. Write Hz or kHz", s.trim())),
    };
    if !(v * per > 0.) {
        return Err(format!("{what}: a frequency must be above 0"));
    }
    Ok(v * per)
}

fn db(s: &str, what: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("{what}: {e}"))?;
    if u != "db" {
        return Err(format!("{what}: \"{}\" must be in dB, such as 3 dB", s.trim()));
    }
    Ok(v)
}

fn band(s: &str) -> Result<(f64, f64), String> {
    let (lo, hi) = s.split_once("..").ok_or_else(|| format!("--band: \"{s}\" is written as 0.5 .. 20 Hz"))?;
    let unit = calc::quantity(hi).map(|q| q.1).unwrap_or_default();
    let lo = if calc::number(lo).is_some() { format!("{} {unit}", lo.trim()) } else { lo.to_string() };
    let (lo, hi) = (hz(&lo, "--band")?, hz(hi, "--band")?);
    if lo >= hi {
        return Err("--band ends before it begins".into());
    }
    Ok((lo, hi))
}

fn all_not(names: &[String], why: &str) -> Vec<Check> {
    names.iter().map(|n| Check::new(n, Res::Not, why.to_string())).collect()
}

/// The sweep, as bins of the response in the band, or why it cannot be read.
fn sweep(a: &Args, file: &str, lo: f64, hi: f64, doubt_out: &mut Vec<String>, extra: &mut serde_json::Value) -> Result<Result<Vec<Bin>, String>, String> {
    let log = field::open(file, a.one("--time")?)?;
    let cn = a.one("--command")?.ok_or("say the command signal of the sweep: --command NAME")?;
    let an = a.one("--answer")?.ok_or("say the answer signal of the sweep: --answer NAME")?;
    let (ck, cs) = field::find(&log, cn)?;
    let (ak, asr) = field::find(&log, an)?;
    if ck == ak {
        return Err(format!("--command and --answer are the same signal, \"{ck}\": the answer is what the loop did, measured by a sensor"));
    }
    field::sound(ck, cs)?;
    field::sound(ak, asr)?;
    if cs.t != asr.t {
        return Err("the command and the answer have other times: they must share one time base".into());
    }
    let (cu, au) = (field::signal_unit(&log, ck, None)?, field::signal_unit(&log, ak, None)?);
    if !field::same_kind(&cu, &au) {
        return Err(format!("\"{ck}\" is in {} and \"{ak}\" in {}: for a closed-loop response the answer must be in the kind of unit of the command", cu.text, au.text));
    }
    let (x, y): (Vec<f64>, Vec<f64>) = (cs.v.iter().map(|v| v * cu.per).collect(), asr.v.iter().map(|v| v * au.per).collect());
    let n = x.len();
    let t = &cs.t;
    let Some(usual) = field::median_step(t) else { return Ok(Err("the log has fewer than two samples".into())) };
    if let Some(i) = t.windows(2).position(|w| ((w[1] - w[0]) - usual).abs() > 0.02 * usual) {
        return Ok(Err(format!("the samples are not even in time (the step at {} s is {} s against the usual {} s): the spectra need an even rate and Pilot does not resample", num(t[i]), num(t[i + 1] - t[i]), num(usual))));
    }
    let fs = 1. / usual;
    let count = |l: usize| if n >= l { (n - l) / (l / 2) + 1 } else { 0 };
    let l = match a.whole("--segment", 64.)? {
        Some(l) => {
            if !l.is_power_of_two() {
                return Err("--segment is a power of two (64, 128, ... 1024)".into());
            }
            l
        }
        None => {
            let mut l = 64;
            while count(l * 2) >= 8 {
                l *= 2;
            }
            l
        }
    };
    let segs = count(l);
    if segs < 4 {
        return Ok(Err(format!("the log of {n} samples gives only {segs} segment(s) of {l}: at least 4 are needed to average (a longer sweep, or a smaller --segment)")));
    }
    if hi > fs / 2. {
        return Err(format!("--band goes up to {} Hz, above half the sample rate ({} Hz)", num(hi), num(fs / 2.)));
    }
    let w: Vec<f64> = (0..l).map(|i| 0.5 * (1. - (2. * std::f64::consts::PI * i as f64 / (l as f64 - 1.)).cos())).collect();
    let h = l / 2;
    let (mut sxx, mut syy, mut sxy_r, mut sxy_i) = (vec![0.; h + 1], vec![0.; h + 1], vec![0.; h + 1], vec![0.; h + 1]);
    for s in 0..segs {
        let at = s * l / 2;
        let (mx, my) = (x[at..at + l].iter().sum::<f64>() / l as f64, y[at..at + l].iter().sum::<f64>() / l as f64);
        let (mut xr, mut xi, mut yr, mut yi): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) = ((0..l).map(|i| (x[at + i] - mx) * w[i]).collect(), vec![0.; l], (0..l).map(|i| (y[at + i] - my) * w[i]).collect(), vec![0.; l]);
        crate::spectrum::fft(&mut xr, &mut xi);
        crate::spectrum::fft(&mut yr, &mut yi);
        for k in 0..=h {
            sxx[k] += xr[k] * xr[k] + xi[k] * xi[k];
            syy[k] += yr[k] * yr[k] + yi[k] * yi[k];
            sxy_r[k] += xr[k] * yr[k] + xi[k] * yi[k];
            sxy_i[k] += xr[k] * yi[k] - xi[k] * yr[k];
        }
    }
    let min_coh = match a.one("--min-coherence")? {
        None => 0.8,
        Some(s) => calc::number(s).filter(|v| *v > 0. && *v <= 1.).ok_or("--min-coherence is a number above 0 and at most 1")?,
    };
    let mut bins = vec![];
    for k in 1..=h {
        let f = k as f64 * fs / l as f64;
        if f < lo || f > hi {
            continue;
        }
        let (re, im) = (sxy_r[k] / sxx[k], sxy_i[k] / sxx[k]);
        let coh = (sxy_r[k].powi(2) + sxy_i[k].powi(2)) / (sxx[k] * syy[k]);
        let finite = re.is_finite() && im.is_finite() && coh.is_finite();
        bins.push(Bin { f, re: if finite { re } else { 0. }, im: if finite { im } else { 0. }, coh: if finite { coh } else { 0. }, good: finite && coh >= min_coh, rel: 0. });
    }
    if bins.len() < 8 {
        return Ok(Err(format!("only {} bin(s) of {} Hz in the band {} .. {} Hz: at least 8 are needed (a longer segment, or a wider band)", bins.len(), num(fs / l as f64), num(lo), num(hi))));
    }
    if let Some(w) = field::doubt(&log, &[ck.as_str(), ak.as_str()]) {
        return Ok(Err(w));
    }
    let flat = |v: &[f64]| {
        let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(*x), m.1.max(*x)));
        hi - lo <= 1e-9 * hi.abs().max(lo.abs())
    };
    if flat(&x) || sxx[1..].iter().all(|v| *v == 0.) {
        return Ok(Err("the command has no energy at any frequency: it never moved, so nothing can be said of the loop".into()));
    }
    if flat(&y) {
        return Ok(Err("the answer never changes: a dead or frozen sensor, or a loop that did not move, so nothing can be said of the loop".into()));
    }
    // A real loop never gives its command back exactly: this is a column that was written twice.
    let r = x.iter().zip(&y).map(|(p, q)| p * q).sum::<f64>() / x.iter().map(|p| p * p).sum::<f64>();
    let top = y.iter().fold(0f64, |m, q| m.max(q.abs()));
    if x.iter().zip(&y).all(|(p, q)| (q - r * p).abs() <= 1e-9 * top) {
        return Ok(Err(format!("the answer is a copy of the command ({} times it at every sample): it was not measured, so nothing can be said of the loop", num(r))));
    }
    doubt_out.push(format!("sweep {file}: command \"{ck}\", answer \"{ak}\"; {n} samples at {} Hz, {segs} segments of {l} (Hann window, hop {}), {} Hz between bins, coherence limit {} (default 0.8 when not typed)", num(fs), l / 2, num(fs / l as f64), num(min_coh)));
    let add = json!({"segments": segs, "segment": l, "sample_rate_hz": fs, "bin_hz": fs / l as f64, "min_coherence": min_coh, "lowest_coherence_in_band": bins.iter().map(|b| b.coh).fold(f64::INFINITY, f64::min)});
    if let (Some(m), Some(n)) = (extra.as_object_mut(), add.as_object()) {
        m.extend(n.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    Ok(Ok(bins))
}

fn table(text: &str, file: &str) -> Result<Vec<Bin>, String> {
    let t = calc::table(text).map_err(|e| format!("{file}: {e}"))?;
    let head = t.head.clone().ok_or_else(|| format!("{file}: the table needs a heading line with the units: frequency (Hz), gain (dB), phase (deg)"))?;
    if head.len() != 3 {
        return Err(format!("{file}: the table has {} columns, and 3 are wanted: frequency, gain, phase", head.len()));
    }
    let find = |keys: &[&str]| -> Result<(usize, String), String> {
        let i = head.iter().position(|h| {
            let n = field::strip_unit(h).0.to_lowercase();
            keys.iter().any(|k| n.starts_with(k))
        });
        let i = i.ok_or_else(|| format!("{file}: no column for {}. The columns are: {}", keys[0], head.join(", ")))?;
        let u = field::strip_unit(&head[i]).1.ok_or_else(|| format!("{file}: the unit of \"{}\" is not stated: write it in the heading, such as \"{} (dB)\"", head[i], keys[0]))?;
        Ok((i, u.to_lowercase().replace(' ', "")))
    };
    let (fi, fu) = find(&["freq"])?;
    let (gi, gu) = find(&["gain", "mag"])?;
    let (pi, pu) = find(&["phase"])?;
    if fi == gi || fi == pi || gi == pi {
        return Err(format!("{file}: the columns of frequency, gain and phase must be three different columns"));
    }
    let fper = match fu.as_str() {
        "hz" => 1.,
        "khz" => 1e3,
        "rad/s" => 1. / (2. * std::f64::consts::PI),
        u => return Err(format!("{file}: the frequency is in \"{u}\": write Hz, kHz or rad/s")),
    };
    if !matches!(gu.as_str(), "db" | "ratio" | "1") {
        return Err(format!("{file}: the gain is in \"{gu}\": write dB or ratio"));
    }
    let pper = match pu.as_str() {
        "deg" | "°" => std::f64::consts::PI / 180.,
        "rad" => 1.,
        u => return Err(format!("{file}: the phase is in \"{u}\": write deg or rad")),
    };
    if t.rows.len() < 5 {
        return Err(format!("{file}: only {} rows: at least 5 points are needed for a response", t.rows.len()));
    }
    if t.cut {
        return Err(format!("{file}: the last line has no line end, so the table may be cut. Write the whole last line and a line end"));
    }
    let mut out: Vec<Bin> = vec![];
    for (r, line) in t.rows.iter().zip(&t.at) {
        let f = r[fi] * fper;
        if !(f > 0.) {
            return Err(format!("{file}: line {line}: a frequency must be above 0"));
        }
        if out.last().is_some_and(|b| f <= b.f) {
            return Err(format!("{file}: line {line}: the frequencies must rise (this one is not above the line before)"));
        }
        let mag = if gu == "db" { 10f64.powf(r[gi] / 20.) } else if r[gi] > 0. { r[gi] } else { return Err(format!("{file}: line {line}: a gain as a ratio must be above 0")) };
        let ph = r[pi] * pper;
        out.push(Bin { f, re: mag * ph.cos(), im: mag * ph.sin(), coh: 1., good: true, rel: 0. });
    }
    Ok(out)
}

fn gain_db(b: &Bin) -> f64 {
    10. * (b.re * b.re + b.im * b.im).log10()
}

fn crossing(b: &[Bin], k: usize) -> f64 {
    let (p, q) = (&b[k - 1], &b[k]);
    let t = (-3. - p.rel) / (q.rel - p.rel);
    p.f * (q.f / p.f).powf(t)
}

/// T at a frequency by a straight line in log frequency between the two bins around it; the bins used.
fn at(b: &[Bin], f0: f64) -> Option<(f64, f64, usize, usize)> {
    let k = b.iter().position(|x| x.f >= f0)?;
    if b[k].f == f0 {
        return Some((b[k].re, b[k].im, k, k));
    }
    if k == 0 {
        return None;
    }
    let (p, q) = (&b[k - 1], &b[k]);
    let t = (f0.ln() - p.f.ln()) / (q.f.ln() - p.f.ln());
    Some((p.re + (q.re - p.re) * t, p.im + (q.im - p.im) * t, k - 1, k))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--command", "--answer", "--band", "--reference", "--bandwidth-min", "--peak-max", "--rejection", "--segment", "--min-coherence", "--time"], &["--table", "--json"])?;
    let file = a.file("bandwidth needs a sweep log or a table")?.to_string();
    let reference = a.one("--reference")?.ok_or("say what 0 dB is: --reference 0 dB (the gain at zero frequency is 1) or --reference lowest (the gain at the lowest bin of the band). Pilot never assumes it")?;
    let ref_typed = if reference.trim().eq_ignore_ascii_case("lowest") { None } else { Some(db(reference, "--reference")?) };
    let bw_min = a.one("--bandwidth-min")?.map(|s| hz(s, "--bandwidth-min")).transpose()?;
    let peak_max = a.one("--peak-max")?.map(|s| db(s, "--peak-max")).transpose()?;
    let mut rej: Vec<(f64, f64)> = vec![];
    for s in a.all("--rejection") {
        let (l, f) = s.split_once(" at ").ok_or_else(|| format!("--rejection: \"{s}\" is written as -20 dB at 1 Hz"))?;
        let (l, f) = (db(l, "--rejection")?, hz(f, "--rejection")?);
        if rej.iter().any(|r| r.1 == f) {
            return Err(format!("--rejection: {} Hz is written twice", num(f)));
        }
        rej.push((l, f));
    }
    let mut names = vec!["Bandwidth".to_string(), "Peak".to_string()];
    names.extend(rej.iter().map(|r| format!("Disturbance rejection at {} Hz", num(r.1))));
    let mut notes = vec![];
    let mut extra = json!({"file": file});
    let table_mode = a.has("--table");
    let (mut bins, band_text) = if table_mode {
        for f in ["--command", "--answer", "--band", "--segment", "--min-coherence", "--time"] {
            if a.one(f)?.is_some() {
                return Err(format!("{f} is for a sweep log, and --table reads a typed table"));
            }
        }
        let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
        let b = table(&text, &file)?;
        notes.push(format!("table {file}: {} points from {} Hz to {} Hz, gain and phase as typed", b.len(), num(b[0].f), num(b[b.len() - 1].f)));
        let bt = format!("{} .. {} Hz", num(b[0].f), num(b[b.len() - 1].f));
        (b, bt)
    } else {
        let (lo, hi) = band(a.one("--band")?.ok_or("say where the sweep excited the loop: --band 0.5 .. 20 Hz. Pilot does not guess it")?)?;
        match sweep(&a, &file, lo, hi, &mut notes, &mut extra)? {
            Ok(b) => (b, format!("{} .. {} Hz", num(lo), num(hi))),
            Err(why) => {
                let checks = all_not(&names, &why);
                notes.push(format!("sweep {file}"));
                return Ok(calc::show("Closed-loop bandwidth", &notes, &checks, extra, a.has("--json")));
            }
        }
    };
    notes.push(format!("band {band_text}; the loop is taken as closed against its command, with the answer in the unit of the command; S = 1 - T; estimates between bins are straight lines in log frequency"));
    let ref_db = match ref_typed {
        Some(v) => Some(v),
        None if bins[0].good => Some(gain_db(&bins[0])),
        None => None,
    };
    let Some(ref_db) = ref_db else {
        let why = format!("--reference lowest needs a good bin at the bottom of the band, and the one at {} Hz has a coherence of {}", num(bins[0].f), num(bins[0].coh));
        return Ok(calc::show("Closed-loop bandwidth", &notes, &all_not(&names, &why), extra, a.has("--json")));
    };
    notes.push(format!("0 dB of the gain is {} dB ({})", num(ref_db), if ref_typed.is_some() { "typed" } else { "the gain at the lowest bin" }));
    for b in bins.iter_mut() {
        b.rel = gain_db(b) - ref_db;
    }
    let tol = 1e-9;
    let mut checks = vec![];
    // Two points more than an octave apart with another response at each: what the gain did between them was not measured, and a
    // resonance there turns the phase, so it shows in the two ends. Ends that are nearly the same are a loop that stands flat.
    let empty: Vec<(f64, f64)> = bins.windows(2).filter(|w| w[1].f > 2. * w[0].f * (1. + tol)).filter(|w| {
        let apart = (w[1].re - w[0].re).hypot(w[1].im - w[0].im);
        apart > 0.25 * w[0].re.hypot(w[0].im).max(w[1].re.hypot(w[1].im))
    }).map(|w| (w[0].f, w[1].f)).collect();
    let nothing = |g: &(f64, f64)| format!("nothing was measured between {} and {} Hz, more than an octave, and the response is different at the two ends", num(g.0), num(g.1));
    // Bandwidth.
    let p = bins.iter().position(|b| !b.good).unwrap_or(bins.len());
    let cross = bins[..p].iter().position(|b| b.rel < -3. - tol);
    // A crossing between two points more than an octave apart is not located: a straight line over that span says too little.
    let wide = cross.filter(|k| *k > 0).filter(|k| bins[*k].f > 2. * bins[*k - 1].f);
    let est = cross.filter(|k| *k > 0 && wide.is_none()).map(|k| crossing(&bins, k));
    let last = &bins[bins.len() - 1];
    let mut doubts: Vec<String> = vec![];
    let mut beaten = false;
    let known = match (est, cross) {
        (Some(e), _) => e,
        (None, Some(_)) => bins[0].f,
        (None, None) if p == bins.len() => last.f,
        (None, None) => if p > 0 { bins[p - 1].f } else { 0. },
    };
    let said = match (est, cross) {
        (Some(e), _) => format!("the gain falls 3 dB below the reference at {} Hz", num(e)),
        (None, Some(k)) if k > 0 => format!("the gain falls 3 dB below the reference between {} and {} Hz", num(bins[k - 1].f), num(bins[k].f)),
        (None, Some(_)) => format!("the gain is already more than 3 dB below the reference at {} Hz, the bottom of the band: the bandwidth is below it", num(bins[0].f)),
        (None, None) if p == bins.len() => format!("the gain stays within 3 dB of the reference up to {} Hz, the top of the band: the bandwidth is at least that", num(last.f)),
        (None, None) => format!("the gain stays within 3 dB of the reference up to {} Hz; above it a bin has low coherence (coherence {} at {} Hz) and the bandwidth is not seen", num(known), num(bins[p].coh), num(bins[p].f)),
    };
    let mut text = said.clone();
    if let Some(k) = wide {
        doubts.push(format!("the points at {} and {} Hz, between which the gain falls 3 dB, are more than an octave apart: a straight line over that span does not locate the bandwidth", num(bins[k - 1].f), num(bins[k].f)));
        text += " (not located)";
    } else {
    match bw_min {
        None => {
            if est.is_none() {
                doubts.push(match cross { Some(_) => "the bandwidth is below the band".to_string(), None => "the bandwidth is not located inside the band".to_string() });
            }
            text += " (figure only: no limit was typed)";
        }
        Some(f) => {
            text += &format!("; at least {} Hz is wanted", num(f));
            if let Some(e) = est {
                beaten = field::under(e, f);
            } else if cross == Some(0) {
                if f >= bins[0].f {
                    beaten = true;
                } else {
                    doubts.push(format!("the response is already low at the bottom of the band, {} Hz, and the limit is below it", num(bins[0].f)));
                }
            } else if cross.is_none() && p == bins.len() {
                if f > last.f {
                    doubts.push(format!("the band ends at {} Hz, below the limit: the response above it was not measured", num(last.f)));
                }
            } else if p > 0 && f <= bins[p - 1].f && cross.is_none() {
                // The response is within 3 dB up to a bin that is above the limit.
            } else if let Some(b) = bins[p..].iter().find(|b| b.good && b.f <= f && b.rel < -3. - tol) {
                beaten = true;
                text += &format!(" (a good bin at {} Hz is {} dB below the reference)", num(b.f), num(-b.rel));
            } else {
                doubts.push(format!("a bin at {} Hz has a coherence of {}, under the limit, and the response there is not known", num(bins[p].f), num(bins[p].coh)));
            }
        }
    }
    // The gain may fall and come back where nothing was measured.
    if let Some(g) = empty.iter().find(|g| g.0 < bw_min.unwrap_or(known)) {
        doubts.push(nothing(g));
    }
    }
    extra["bandwidth_hz"] = est.map_or(json!(null), |e| json!(e));
    checks.push(field::make("Bandwidth", beaten, &doubts, text, bw_min.filter(|_| wide.is_none()).map(|f| (known, f, known - f, "Hz"))));
    // Peak.
    let good_peak = bins.iter().filter(|b| b.good).fold(None, |m: Option<(f64, f64)>, b| if m.is_none_or(|x| b.rel > x.0) { Some((b.rel, b.f)) } else { m });
    let bad: Vec<&Bin> = bins.iter().filter(|b| !b.good).collect();
    match good_peak {
        None => checks.push(Check::new("Peak", Res::Not, "no bin has a coherence at or above the limit")),
        Some((pk, pf)) => {
            let mut doubts = vec![];
            if !bad.is_empty() {
                doubts.push(format!("{} bin(s) of the band have low coherence (the first at {} Hz): a higher peak could hide there", bad.len(), num(bad[0].f)));
            }
            if let Some(g) = empty.first() {
                doubts.push(format!("{}: a higher peak could hide there", nothing(g)));
            }
            let mut text = format!("the gain peaks {} dB above the reference at {} Hz (at the bins; between two bins it can be a little higher)", num(pk), num(pf));
            let beaten = match peak_max {
                Some(l) => {
                    text += &format!("; at most {} dB is allowed, margin {} dB", num(l), num(l - pk));
                    field::over(pk, l)
                }
                None => {
                    text += " (figure only: no limit was typed)";
                    false
                }
            };
            extra["peak_db"] = json!(pk);
            extra["peak_hz"] = json!(pf);
            checks.push(field::make("Peak", beaten, &doubts, text, peak_max.map(|l| (pk, l, l - pk, "dB"))));
        }
    }
    // Rejection.
    for (l, f0) in &rej {
        let name = format!("Disturbance rejection at {} Hz", num(*f0));
        let Some((re, im, p, q)) = (if *f0 < bins[0].f || *f0 > last.f { None } else { at(&bins, *f0) }) else {
            checks.push(Check::new(&name, Res::Not, format!("{} Hz is outside the band {band_text}: nothing is extrapolated", num(*f0))));
            continue;
        };
        let (sr, si) = (1. - re, -im);
        let s = 20. * (sr * sr + si * si).sqrt().max(1e-12).log10();
        let mut doubts: Vec<String> = [p, q].iter().filter(|k| !bins[**k].good).map(|k| format!("the bin at {} Hz has a coherence of {}, under the limit", num(bins[*k].f), num(bins[*k].coh))).collect();
        if bins[q].f > 2. * bins[p].f {
            doubts.push(format!("the points at {} and {} Hz are more than an octave apart: a straight line over that span does not say what the gain and phase are between them", num(bins[p].f), num(bins[q].f)));
        }
        let text = format!("|S| = |1 - T| is {} dB at {} Hz (from the bins at {} and {} Hz); at most {} dB is allowed, margin {} dB", num(s), num(*f0), num(bins[p].f), num(bins[q].f), num(*l), num(l - s));
        // A bin that does not follow the command says nothing, in either direction: no FAIL from it either.
        if doubts.is_empty() {
            checks.push(field::make(&name, field::over(s, *l), &doubts, text, Some((s, *l, l - s, "dB"))));
        } else {
            checks.push(Check::new(&name, Res::Not, format!("{}. Not checked, because {}", text.split(';').next().unwrap_or(""), doubts.join("; "))));
        }
    }
    extra["reference_db"] = json!(ref_db);
    extra["bins"] = json!(bins.len());
    Ok(calc::show("Closed-loop bandwidth", &notes, &checks, extra, a.has("--json")))
}
