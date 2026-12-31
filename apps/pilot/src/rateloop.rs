//! The frequency response of the three rate loops of a flight, from the rate setpoint to the measured rate: gain, phase and
//! coherence over frequency, the bandwidth, and the phase and gain margins.
//!
//! The response is T = Sxy / Sxx, the cross spectrum over the spectrum of the setpoint, averaged over segments with a Hann
//! window that overlap by half (Welch). The coherence |Sxy|^2 / (Sxx Syy) is how much of the rate follows the setpoint. A
//! frequency with a coherence under [`MIN_COHERENCE`] is not used. Both signals are put on one even time step, the longer of
//! their two usual steps, with straight lines between samples. No segment goes across a hole.
//!
//! Bandwidth is where the gain of T is first 3 dB under 1. The margins are those of the open loop L = T / (1 - T): they take
//! the loop as acting on the setpoint minus the rate. A controller with feed forward, or with a D term on the rate only, is not
//! of that form, and its own margins differ. Nothing is extrapolated, and no number is given across a frequency of poor
//! coherence.

use crate::log::{FlightLog, Series};

pub const MIN_COHERENCE: f64 = 0.8;
/// The fewest segments that are averaged: with fewer, noise alone looks coherent.
const LEAST_SEGMENTS: usize = 8;

/// The words under the numbers.
pub const METHOD: &str = "From setpoint to measured rate, where coherence is 0.8 or more. Margins assume the loop acts on setpoint minus rate: with feed forward, or a D term on the rate only, the controller's own margins differ.";

/// One rate loop as a log names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// The name of its view.
    pub view: &'static str,
    /// The name of the view of its step response.
    pub step: &'static str,
    pub setpoint: &'static str,
    pub rate: &'static str,
}

const fn pair((view, step): (&'static str, &'static str), setpoint: &'static str, rate: &'static str) -> Pair {
    Pair { view, step, setpoint, rate }
}

const ROLL: (&str, &str) = ("Roll response", "Roll step");
const PITCH: (&str, &str) = ("Pitch response", "Pitch step");
const YAW: (&str, &str) = ("Yaw response", "Yaw step");

/// PX4, ArduPilot, then a table of a Betaflight blackbox.
const KNOWN: [[Pair; 3]; 3] = [
    [pair(ROLL, "vehicle_rates_setpoint.roll", "vehicle_angular_velocity.xyz[0]"), pair(ROLL, "RATE.RDes", "RATE.R"), pair(ROLL, "setpoint[0]", "gyroADC[0]")],
    [pair(PITCH, "vehicle_rates_setpoint.pitch", "vehicle_angular_velocity.xyz[1]"), pair(PITCH, "RATE.PDes", "RATE.P"), pair(PITCH, "setpoint[1]", "gyroADC[1]")],
    [pair(YAW, "vehicle_rates_setpoint.yaw", "vehicle_angular_velocity.xyz[2]"), pair(YAW, "RATE.YDes", "RATE.Y"), pair(YAW, "setpoint[2]", "gyroADC[2]")],
];

pub fn is_view(name: &str) -> bool {
    [ROLL, PITCH, YAW].iter().any(|v| v.0 == name || v.1 == name)
}

pub fn is_step(name: &str) -> bool {
    [ROLL, PITCH, YAW].iter().any(|v| v.1 == name)
}

/// The rate loops that this log has both signals of.
pub fn pairs(log: &FlightLog) -> Vec<Pair> {
    let have = |n: &str| log.signals.get(n).is_some_and(|s| s.v.len() > 1);
    KNOWN.iter().filter_map(|axis| axis.iter().find(|p| have(p.setpoint) && have(p.rate)).copied()).collect()
}

/// One frequency of the response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bin {
    pub f: f64,
    pub re: f64,
    pub im: f64,
    pub coherence: f64,
}

impl Bin {
    pub fn good(&self) -> bool {
        self.coherence >= MIN_COHERENCE && self.re.hypot(self.im) > 0.
    }

    pub fn gain_db(&self) -> f64 {
        20. * self.re.hypot(self.im).log10()
    }

    /// Gain in dB of the open loop T / (1 - T), and how far its phase is above -180 degrees.
    fn open(&self) -> (f64, f64) {
        let (a, b) = (1. - self.re, -self.im);
        let d = a * a + b * b;
        let (re, im) = ((self.re * a + self.im * b) / d, (self.im * a - self.re * b) / d);
        (20. * re.hypot(im).log10(), wrap(180. + im.atan2(re).to_degrees()))
    }
}

/// An angle in degrees brought to between -180 and 180.
fn wrap(d: f64) -> f64 {
    d - 360. * (d / 360.).round()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub bins: Vec<Bin>,
    /// Samples a second of the common time step.
    pub rate: f64,
    pub segments: usize,
}

impl Response {
    /// Frequency and phase in degrees at the good frequencies, without jumps of 360.
    pub fn phase(&self) -> (Vec<f64>, Vec<f64>) {
        let mut before = 0.;
        self.bins.iter().filter(|b| b.good()).map(|b| {
            let raw = b.im.atan2(b.re).to_degrees();
            before += wrap(raw - before);
            (b.f, before)
        }).unzip()
    }
}

/// A signal at a time, by a straight line between samples. `j` walks along with times that rise.
fn value(s: &[(f64, f64)], j: &mut usize, t: f64) -> f64 {
    while *j + 2 < s.len() && s[*j + 1].0 < t {
        *j += 1;
    }
    let ((t0, v0), (t1, v1)) = (s[*j], s[(*j + 1).min(s.len() - 1)]);
    if t1 > t0 { v0 + (v1 - v0) * ((t - t0) / (t1 - t0)).clamp(0., 1.) } else { v0 }
}

/// The averaged spectra of setpoint and rate, at the frequencies below half the sample rate.
struct Spectra {
    sxx: Vec<f64>,
    syy: Vec<f64>,
    /// The cross spectrum, real and imaginary part.
    sr: Vec<f64>,
    si: Vec<f64>,
    dt: f64,
    /// The samples of one segment.
    l: usize,
    segments: usize,
}

fn spectra(setpoint: &Series, rate: &Series, from: f64, to: f64) -> Result<Spectra, String> {
    let take = |s: &Series| -> Vec<(f64, f64)> { s.t.iter().zip(&s.v).filter(|(t, v)| **t >= from && **t <= to && v.is_finite()).map(|(t, v)| (*t, *v)).collect() };
    let (x, y) = (take(setpoint), take(rate));
    if x.len() < 64 || y.len() < 64 {
        return Err(format!("only {} setpoint and {} rate samples in the span", x.len(), y.len()));
    }
    let step = |s: &[(f64, f64)]| crate::field::median_step(&s.iter().map(|p| p.0).collect::<Vec<_>>());
    let (Some(dx), Some(dy)) = (step(&x), step(&y)) else { return Err("the times of the signals do not rise".into()) };
    let dt = dx.max(dy);
    let (start, end) = (x[0].0.max(y[0].0), x[x.len() - 1].0.min(y[y.len() - 1].0));
    if !(dt > 0.) || !(end > start) {
        return Err("the setpoint and the rate are not logged over the same time".into());
    }
    // Where either signal has no samples for five steps, nothing is drawn across.
    let mut holes: Vec<(f64, f64)> = [&x, &y].iter().flat_map(|s| s.windows(2).filter(move |w| w[1].0 - w[0].0 > 5. * dt).map(|w| (w[0].0, w[1].0))).collect();
    holes.sort_by(|a, b| a.0.total_cmp(&b.0));
    holes.push((end, end));
    let mut stretches: Vec<(Vec<f64>, Vec<f64>)> = vec![];
    let (mut at, mut jx, mut jy) = (start, 0, 0);
    for (a, b) in holes {
        let stop = a.min(end);
        if stop > at {
            let n = (((stop - at) / dt + 1e-6) as usize + 1).min(4_000_000);
            stretches.push((0..n).map(|k| {
                let t = at + k as f64 * dt;
                (value(&x, &mut jx, t), value(&y, &mut jy, t))
            }).unzip());
        }
        at = at.max(b);
    }
    let count = |l: usize| stretches.iter().map(|s| if s.0.len() >= l { (s.0.len() - l) / (l / 2) + 1 } else { 0 }).sum::<usize>();
    let mut l = 128;
    while l < 4096 && count(l * 2) >= 2 * LEAST_SEGMENTS {
        l *= 2;
    }
    let segments = count(l);
    if segments < LEAST_SEGMENTS {
        return Err(format!("too little data in one piece: at least {:.0} s are needed at this log rate", (l / 2 * (LEAST_SEGMENTS + 1)) as f64 * dt));
    }
    let all = || stretches.iter().flat_map(|s| s.0.iter().zip(&s.1));
    let range = |v: (f64, f64), a: f64| (v.0.min(a), v.1.max(a));
    let (xr, yr) = all().fold(((f64::MAX, f64::MIN), (f64::MAX, f64::MIN)), |m, (p, q)| (range(m.0, *p), range(m.1, *q)));
    if xr.1 - xr.0 <= 1e-9 {
        return Err("the setpoint never changes, so nothing can be said of the loop".into());
    }
    if yr.1 - yr.0 <= 1e-9 {
        return Err("the measured rate never changes, so nothing can be said of the loop".into());
    }
    if all().all(|(p, q)| (p - q).abs() <= 1e-9) {
        return Err("the measured rate is a copy of the setpoint: it was not measured".into());
    }
    let hann: Vec<f64> = (0..l).map(|i| 0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / l as f64).cos()).collect();
    let h = l / 2;
    let (mut sxx, mut syy, mut sr, mut si) = (vec![0.; h], vec![0.; h], vec![0.; h], vec![0.; h]);
    for (xs, ys) in &stretches {
        let mut at = 0;
        while at + l <= xs.len() {
            let windowed = |v: &[f64]| -> Vec<f64> {
                let mean = v.iter().sum::<f64>() / l as f64;
                v.iter().zip(&hann).map(|(v, w)| (v - mean) * w).collect()
            };
            let (mut ar, mut br) = (windowed(&xs[at..at + l]), windowed(&ys[at..at + l]));
            let (mut ai, mut bi) = (vec![0.; l], vec![0.; l]);
            crate::spectrum::fft(&mut ar, &mut ai);
            crate::spectrum::fft(&mut br, &mut bi);
            for k in 0..h {
                sxx[k] += ar[k] * ar[k] + ai[k] * ai[k];
                syy[k] += br[k] * br[k] + bi[k] * bi[k];
                sr[k] += ar[k] * br[k] + ai[k] * bi[k];
                si[k] += ar[k] * bi[k] - ai[k] * br[k];
            }
            at += h;
        }
    }
    Ok(Spectra { sxx, syy, sr, si, dt, l, segments })
}

/// The response from `setpoint` to `rate` between two times. Errors say why in words.
pub fn estimate(setpoint: &Series, rate: &Series, from: f64, to: f64) -> Result<Response, String> {
    let Spectra { sxx, syy, sr, si, dt, l, segments } = spectra(setpoint, rate, from, to)?;
    let bins = (1..l / 2).map(|k| {
        let (re, im) = (sr[k] / sxx[k], si[k] / sxx[k]);
        let coherence = (sr[k] * sr[k] + si[k] * si[k]) / (sxx[k] * syy[k]);
        let ok = re.is_finite() && im.is_finite() && coherence.is_finite();
        Bin { f: k as f64 / (l as f64 * dt), re: if ok { re } else { 0. }, im: if ok { im } else { 0. }, coherence: if ok { coherence } else { 0. } }
    }).collect();
    Ok(Response { bins, rate: 1. / dt, segments })
}

/// The numbers of one loop. Each is the value, or why it is not checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Margins {
    /// Hz.
    pub bandwidth: Result<f64, String>,
    /// Degrees, and the frequency in Hz where the open loop gain is 1.
    pub phase: Result<(f64, f64), String>,
    /// dB, and the frequency in Hz where the open loop phase is -180 degrees.
    pub gain: Result<(f64, f64), String>,
}

/// A frequency the part `t` of the way from `a` to `b`, on a log axis.
fn between(a: f64, b: f64, t: f64) -> f64 {
    a * (b / a).powf(t)
}

pub fn margins(r: &Response) -> Margins {
    let b = &r.bins;
    // The first place where three frequencies in a row are good: one alone may be chance.
    let Some(first) = b.windows(3).position(|w| w.iter().all(Bin::good)) else {
        let why = format!("coherence is under {MIN_COHERENCE} at all frequencies: the rate does not follow the setpoint closely enough, or the setpoint moved too little");
        return Margins { bandwidth: Err(why.clone()), phase: Err(why.clone()), gain: Err(why) };
    };
    let end = b[first..].iter().position(|x| !x.good()).map_or(b.len(), |n| first + n);
    let run = &b[first..end];
    let stops = if end < b.len() { format!("coherence falls to {:.2} at {:.1} Hz", b[end].coherence, b[end].f) } else { format!("the data ends at {:.1} Hz", run[run.len() - 1].f) };
    let bandwidth = match run.iter().position(|x| x.gain_db() < -3.) {
        Some(0) => Err(format!("the gain is already 3 dB down at {:.2} Hz, the lowest frequency with good coherence", run[0].f)),
        Some(k) => {
            let (p, q) = (run[k - 1], run[k]);
            Ok(between(p.f, q.f, (-3. - p.gain_db()) / (q.gain_db() - p.gain_db())))
        }
        None => Err(format!("{stops} before the gain is 3 dB down")),
    };
    let crossover = match run.iter().position(|x| x.open().0 <= 0.) {
        Some(0) => Err(format!("the open loop gain is already under 1 at {:.2} Hz, the lowest frequency with good coherence", run[0].f)),
        Some(k) => {
            let ((g0, a0), (g1, a1)) = (run[k - 1].open(), run[k].open());
            let t = g0 / (g0 - g1);
            Ok((k, between(run[k - 1].f, run[k].f, t), a0 + wrap(a1 - a0) * t))
        }
        None => Err(format!("{stops} before the open loop gain falls to 1")),
    };
    let (phase, gain) = match crossover {
        Err(why) => (Err(why.clone()), Err(why)),
        Ok((k, fc, pm)) => {
            let gain = (|| {
                if pm <= 0. {
                    return Err("the phase is past -180° where the open loop gain is 1, so there is no gain margin to give".to_string());
                }
                let (mut f, mut g, mut a) = (fc, 0., pm);
                for x in &run[k..] {
                    let (g1, a1) = x.open();
                    let next = a + wrap(a1 - a);
                    if next <= 0. {
                        let t = a / (a - next);
                        return Ok((-(g + (g1 - g) * t), between(f, x.f, t)));
                    }
                    (f, g, a) = (x.f, g1, next);
                }
                Err(format!("{stops} before the phase reaches -180°"))
            })();
            (Ok((pm, fc)), gain)
        }
    };
    Margins { bandwidth, phase, gain }
}

impl Margins {
    /// The three lines as the window shows them.
    pub fn lines(&self) -> [String; 3] {
        let not = |w: &String| format!("Not checked: {w}");
        [
            format!("Bandwidth (-3 dB): {}", self.bandwidth.as_ref().map_or_else(not, |f| format!("{f:.1} Hz"))),
            format!("Phase margin: {}", self.phase.as_ref().map_or_else(not, |(d, f)| format!("{d:.0}° at {f:.1} Hz"))),
            format!("Gain margin: {}", self.gain.as_ref().map_or_else(not, |(d, f)| format!("{d:.1} dB at {f:.1} Hz"))),
        ]
    }
}

// ---------- the step response

/// How long after the step the response is shown, in seconds.
const STEP_SPAN: f64 = 0.5;

/// The response of the loop to a step of 1 in the setpoint, as the flight shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub t: Vec<f64>,
    pub y: Vec<f64>,
    /// Seconds until the response is first at 0.5.
    pub half: Option<f64>,
    /// How far the peak is over 1, in percent.
    pub overshoot: f64,
    /// The mean of the last fifth.
    pub end: f64,
}

/// The step response from the response over frequency, turned back into time. It is the sum of the impulse response, with the
/// frequencies above those of good coherence faded out.
pub fn step(setpoint: &Series, rate: &Series, from: f64, to: f64) -> Result<Step, String> {
    let Spectra { sxx, syy, sr, si, dt, l, .. } = spectra(setpoint, rate, from, to)?;
    let h = l / 2;
    let good = |k: usize| (sr[k] * sr[k] + si[k] * si[k]) / (sxx[k] * syy[k]) >= MIN_COHERENCE;
    // The top of the frequencies that the flight shows well: from the first three good ones up to the next poor one.
    let first = (1..h.saturating_sub(2)).find(|k| good(*k) && good(*k + 1) && good(*k + 2)).ok_or_else(|| format!("coherence is under {MIN_COHERENCE} at all frequencies"))?;
    let top = (first..h).take_while(|k| good(*k)).last().unwrap_or(first);
    let hz = |k: usize| k as f64 / (l as f64 * dt);
    if hz(top) < 5. {
        return Err(format!("coherence is good only up to {:.1} Hz, too low to show a step response", hz(top)));
    }
    let quiet = 1e-4 * sxx.iter().sum::<f64>() / sxx.len() as f64;
    let (mut re, mut im) = (vec![0.; l], vec![0.; l]);
    for k in 1..h {
        let over = (hz(k) - hz(top)) / (0.5 * hz(top));
        let fade = if over <= 0. { 1. } else if over >= 1. { 0. } else { 0.5 + 0.5 * (std::f64::consts::PI * over).cos() };
        let (a, b) = (fade * sr[k] / (sxx[k] + quiet), fade * si[k] / (sxx[k] + quiet));
        // The inverse transform is the transform of the conjugate, divided by the length.
        (re[k], im[k]) = (a, -b);
        (re[l - k], im[l - k]) = (a, b);
    }
    // The mean was taken off each segment, so the value at 0 Hz is that of the lowest frequency.
    re[0] = re[1].hypot(im[1]);
    crate::spectrum::fft(&mut re, &mut im);
    let impulse: Vec<f64> = re.iter().map(|v| v / l as f64).collect();
    let n = ((STEP_SPAN / dt) as usize).clamp(4, l / 2);
    // The fade puts a little of the response before time 0, which is at the end of the list.
    let mut sum: f64 = impulse[l - l / 8..].iter().sum();
    let (mut t, mut y) = (vec![], vec![]);
    for (i, v) in impulse.iter().take(n + 1).enumerate() {
        sum += v;
        t.push(i as f64 * dt);
        y.push(sum);
    }
    let half = y.iter().position(|v| *v >= 0.5).map(|i| if i == 0 { 0. } else { t[i - 1] + dt * (0.5 - y[i - 1]) / (y[i] - y[i - 1]) });
    let overshoot = (y.iter().fold(f64::MIN, |a, b| a.max(*b)) - 1.).max(0.) * 100.;
    let tail = &y[y.len() - (y.len() / 5).max(1)..];
    let end = tail.iter().sum::<f64>() / tail.len() as f64;
    Ok(Step { t, y, half, overshoot, end })
}

impl Step {
    pub fn lines(&self) -> Vec<String> {
        vec![
            format!("Delay to half of the step: {}", self.half.map_or_else(|| "Not checked: the response does not reach half".into(), |s| format!("{:.0} ms", s * 1e3))),
            format!("Overshoot: {:.0} %", self.overshoot),
            format!("Level after {:.1} s: {:.2} of the step", STEP_SPAN, self.end),
        ]
    }
}

/// The delay that the gyro filters add, in seconds, from the unfiltered to the filtered gyro: the slope of the phase below
/// 80 Hz.
pub fn filter_delay(raw: &Series, filtered: &Series, from: f64, to: f64) -> Result<f64, String> {
    let r = estimate(raw, filtered, from, to)?;
    let (f, phase) = r.phase();
    let (mut a, mut b) = (0., 0.);
    for (f, p) in f.iter().zip(&phase).filter(|(f, _)| **f <= 80.) {
        a += f * p;
        b += f * f;
    }
    if b <= 0. {
        return Err("coherence is poor below 80 Hz".into());
    }
    Ok(-a / b / 360.)
}

// ---------- the example

/// The samples a second of the example, and the delay of its loop in samples.
const EXAMPLE_RATE: f64 = 250.;
const EXAMPLE_DELAY: usize = 4;

/// A loop whose response is known: the rate is the sum of `k` times the error of [`EXAMPLE_DELAY`] samples ago, fed back
/// with no other term. The setpoint is noise with most of its strength under 8 Hz. Returns setpoint and measured rate, at
/// [`EXAMPLE_RATE`], with a little sensor noise on the measurement only.
pub(crate) fn simulate(k: f64, seconds: f64, seed: u64) -> (Vec<f64>, Vec<f64>) {
    let dt = 1. / EXAMPLE_RATE;
    let n = (seconds * EXAMPLE_RATE) as usize;
    let mut state = seed;
    let mut random = move || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (state >> 11) as f64 / (1u64 << 53) as f64 * 2. - 1.
    };
    let smooth = 1. - (-2. * std::f64::consts::PI * 8. * dt).exp();
    let (mut r, mut y) = (0., 0.);
    let mut late = [0.; EXAMPLE_DELAY];
    let (mut setpoint, mut rate) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        r += smooth * (4. * random() - r);
        setpoint.push(r);
        rate.push(y + 0.02 * random());
        let slot = i % EXAMPLE_DELAY;
        let old = late[slot];
        late[slot] = r - y;
        y += k * dt * old;
    }
    (setpoint, rate)
}

/// The log of an example flight as PX4 writes one: 80 s in the air with the three rate loops, with loop gains `k` in 1/s for
/// roll, pitch and yaw. Made-up data, and the log says so.
pub fn example(k: [f64; 3]) -> Vec<u8> {
    use crate::ulog::write::{data, header, info_str, message, msg, subscribe};
    const START: u64 = 5_000_000;
    let mut v = header(START);
    let topics: [(&str, &str); 5] = [
        ("vehicle_land_detected", "uint64_t timestamp;bool landed;"),
        ("vehicle_rates_setpoint", "uint64_t timestamp;float roll;float pitch;float yaw;"),
        ("vehicle_angular_velocity", "uint64_t timestamp;float[3] xyz;"),
        ("vehicle_thrust_setpoint", "uint64_t timestamp;float[3] xyz;"),
        ("sensor_combined", "uint64_t timestamp;float[3] gyro_rad;"),
    ];
    for (n, f) in topics {
        msg(&mut v, b'F', format!("{n}:{f}").as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    info_str(&mut v, "ver_hw", "Simulated quad, example data");
    for (i, (n, _)) in topics.iter().enumerate() {
        subscribe(&mut v, 0, i as u16 + 1, n);
    }
    message(&mut v, START + 100_000, 6, "Example data generated by Pilot. Not a real flight.");
    let axes: Vec<(Vec<f64>, Vec<f64>)> = k.iter().enumerate().map(|(i, k)| simulate(*k, 80., 11 + i as u64)).collect();
    let step = (1e6 / EXAMPLE_RATE) as u64;
    let row = |v: &mut Vec<u8>, id: u16, at: u64, body: &[u8]| {
        let mut b = at.to_le_bytes().to_vec();
        b.extend_from_slice(body);
        data(v, id, &b);
    };
    let floats = |i: usize, measured: bool| -> Vec<u8> { axes.iter().flat_map(|a| (if measured { a.1[i] } else { a.0[i] } as f32).to_le_bytes()).collect() };
    let flown = axes[0].0.len();
    row(&mut v, 1, START, &[1]);
    // The throttle swells and falls, and the motors shake the gyro at a frequency that follows it.
    let mut turn = 0.;
    for i in 0..flown {
        let at = START + 2_000_000 + i as u64 * step;
        if i % 250 == 0 {
            row(&mut v, 1, at, &[0]);
        }
        row(&mut v, 2, at, &floats(i, false));
        row(&mut v, 3, at, &floats(i, true));
        let gas = 0.45 + 0.25 * (i as f64 / EXAMPLE_RATE * 0.35).sin();
        turn += 2. * std::f64::consts::PI * (20. + 130. * gas) / EXAMPLE_RATE;
        let shake = (0.08 * gas * f64::sin(turn)) as f32;
        let thrust: Vec<u8> = [0f32, 0., -(gas as f32)].iter().flat_map(|x| x.to_le_bytes()).collect();
        row(&mut v, 4, at, &thrust);
        let gyro: Vec<u8> = axes.iter().flat_map(|a| (a.1[i] as f32 + shake).to_le_bytes()).collect();
        row(&mut v, 5, at, &gyro);
    }
    row(&mut v, 1, START + 2_000_000 + flown as u64 * step, &[1]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn series(v: Vec<f64>) -> Series {
        Series { t: (0..v.len()).map(|i| 3. + i as f64 / EXAMPLE_RATE).collect(), v }
    }

    /// Gain of the closed loop of [`simulate`] at a frequency, from its formula.
    fn gain(k: f64, f: f64) -> f64 {
        let (w, dt) = (2. * PI * f, 1. / EXAMPLE_RATE);
        // L = k dt z^-d / (z - 1)
        let size = k * dt / (2. * (w * dt / 2.).sin());
        let angle = -PI / 2. - (EXAMPLE_DELAY as f64 + 0.5) * w * dt;
        let (re, im) = (size * angle.cos(), size * angle.sin());
        size / (1. + re).hypot(im)
    }

    #[test]
    fn a_loop_with_a_known_answer_gives_its_bandwidth_and_margins() {
        let (k, dt, d) = (30., 1. / EXAMPLE_RATE, EXAMPLE_DELAY as f64 + 0.5);
        let (sp, rate) = simulate(k, 80., 7);
        let r = estimate(&series(sp), &series(rate), 0., 1e9).unwrap();
        let m = margins(&r);
        let wc = 2. / dt * (k * dt / 2.).asin();
        let (pm, fc) = m.phase.clone().unwrap();
        assert!((fc - wc / (2. * PI)).abs() < 0.2, "{fc}");
        assert!((pm - (90. - (d * wc * dt).to_degrees())).abs() < 3., "{pm}");
        let w180 = PI / (2. * dt * d);
        let want = 20. * (2. * (w180 * dt / 2.).sin() / (k * dt)).log10();
        let (gm, f180) = m.gain.clone().unwrap();
        assert!((gm - want).abs() < 0.8 && (f180 - w180 / (2. * PI)).abs() < 0.6, "{gm} dB at {f180} Hz, want {want}");
        let down = (1..6000).map(|i| i as f64 * 0.01).find(|f| 20. * gain(k, *f).log10() < -3.).unwrap();
        let bw = m.bandwidth.clone().unwrap();
        assert!((bw - down).abs() < 0.06 * down, "{bw} Hz, want {down}");
    }

    #[test]
    fn the_step_response_of_a_known_loop_is_found() {
        let (k, dt) = (30., 1. / EXAMPLE_RATE);
        let (sp, rate) = simulate(k, 80., 7);
        let found = step(&series(sp), &series(rate), 0., 1e9).unwrap();
        // The same loop, given a step.
        let (mut y, mut late, mut want) = (0., [0.; EXAMPLE_DELAY], vec![]);
        for i in 0..found.y.len() {
            want.push(y);
            let slot = i % EXAMPLE_DELAY;
            let old = late[slot];
            late[slot] = 1. - y;
            y += k * dt * old;
        }
        let half = want.iter().position(|v| *v >= 0.5).unwrap() as f64 * dt;
        let over = (want.iter().fold(0f64, |a, b| a.max(*b)) - 1.).max(0.) * 100.;
        assert!((found.half.unwrap() - half).abs() < 0.012, "{:?} want {half}", found.half);
        assert!((found.overshoot - over).abs() < 8., "{} want {over}", found.overshoot);
        assert!((found.end - 1.).abs() < 0.08, "{}", found.end);
    }

    #[test]
    fn a_delay_between_two_gyros_is_the_filter_delay() {
        let (sp, _) = simulate(30., 40., 5);
        let late: Vec<f64> = (0..sp.len()).map(|i| sp[i.saturating_sub(2)]).collect();
        let d = filter_delay(&series(sp), &series(late), 0., 1e9).unwrap();
        assert!((d - 2. / EXAMPLE_RATE).abs() < 0.001, "{d}");
    }

    #[test]
    fn a_rate_that_does_not_follow_is_not_checked() {
        let (sp, _) = simulate(30., 80., 7);
        let (other, _) = simulate(30., 80., 99);
        let m = margins(&estimate(&series(sp.clone()), &series(other), 0., 1e9).unwrap());
        assert!(m.bandwidth.is_err() && m.phase.is_err() && m.gain.is_err(), "{m:?}");
        assert!(m.lines().iter().all(|l| l.contains("Not checked")));
        assert!(estimate(&series(sp.clone()), &series(sp.clone()), 0., 1e9).unwrap_err().contains("copy"));
        assert!(estimate(&series(vec![0.; sp.len()]), &series(sp.clone()), 0., 1e9).unwrap_err().contains("never changes"));
        assert!(estimate(&series(sp.clone()), &series(sp), 0., 4.).is_err());
    }

    #[test]
    fn the_example_log_has_the_three_loops_and_more_gain_means_less_margin() {
        let read = |k| crate::flight::Flight::new(crate::log::read_bytes(&example(k), None).unwrap());
        let margin = |f: &crate::flight::Flight| {
            let p = pairs(&f.log);
            assert_eq!(p.len(), 3, "{:?}", f.log.signals.keys().collect::<Vec<_>>());
            margins(&estimate(&f.log.signals[p[0].setpoint], &f.log.signals[p[0].rate], f.air[0].from, f.air[0].to).unwrap()).phase.unwrap().0
        };
        let (soft, hard) = (read([30., 26., 12.]), read([45., 39., 18.]));
        assert!(margin(&soft) > margin(&hard) + 10.);
        assert!(soft.views.iter().any(|v| v.name == "Roll response"));
    }
}
