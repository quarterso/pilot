//! Vibration spectrum (next version, feature 3): what frequencies shake the gyros and the accelerometers, per axis,
//! over a span of the flight. Welch's way: Hann windows of 1024 points that overlap by half, averaged, as an amplitude
//! (a sine of amplitude A shows a peak of about A). The fastest sensor data in the log is taken: ArduPilot's batch
//! samples (ISBD) first, then the IMU or PX4's sensor_combined. A log that is too slow for the motors' band says so.

use crate::log::{FlightLog, Series};

/// Points of one window.
const WINDOW: usize = 1024;
/// Below this sample rate the motors' band (about 80 Hz and up on a small copter) is not seen: Nyquist is under 100 Hz.
pub const MOTOR_BAND_RATE: f64 = 200.;

#[derive(Debug, Clone, PartialEq)]
pub struct Spectrum {
    pub freq: Vec<f64>,
    pub amp: Vec<f64>,
    /// Samples a second it was worked out at.
    pub rate: f64,
}

impl Spectrum {
    /// The frequency of the highest peak above `from` Hz.
    pub fn peak(&self, from: f64) -> Option<(f64, f64)> {
        self.freq.iter().zip(&self.amp).filter(|(f, _)| **f >= from).map(|(f, a)| (*f, *a)).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The spectrum of a signal between two times. Errors say why in words.
pub fn spectrum(s: &Series, from: f64, to: f64) -> Result<Spectrum, String> {
    let at: Vec<(f64, f64)> = s.t.iter().zip(&s.v).filter(|(t, v)| **t >= from && **t <= to && v.is_finite()).map(|(t, v)| (*t, *v)).collect();
    if at.len() < 64 {
        return Err(format!("only {} samples in the span", at.len()));
    }
    // The usual step between samples: the logger may drop some.
    let mut steps: Vec<f64> = at.windows(2).map(|w| w[1].0 - w[0].0).filter(|d| *d > 0.).collect();
    steps.sort_by(f64::total_cmp);
    let dt = *steps.get(steps.len() / 2).ok_or("no time steps")?;
    let rate = 1. / dt;
    // Batch samples come in bursts with gaps between them: each burst is cut into windows of its own, on even steps with
    // straight lines between the samples.
    let mut runs: Vec<&[(f64, f64)]> = vec![];
    let mut begin = 0;
    for i in 1..=at.len() {
        if i == at.len() || at[i].0 - at[i - 1].0 > 3. * dt {
            runs.push(&at[begin..i]);
            begin = i;
        }
    }
    let longest = runs.iter().map(|r| ((r.last().expect("one").0 - r[0].0) / dt) as usize + 1).max().unwrap_or(0);
    let w = WINDOW.min(longest.next_power_of_two() / 2).max(64);
    let hann: Vec<f64> = (0..w).map(|i| 0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / w as f64).cos()).collect();
    let gain: f64 = hann.iter().sum();
    let mut sum = vec![0.; w / 2 + 1];
    let mut count = 0;
    for run in runs {
        let n = (((run.last().expect("one").0 - run[0].0) / dt) as usize + 1).min(4_000_000);
        if n < w {
            continue;
        }
        let mut even = Vec::with_capacity(n);
        let mut j = 0;
        for k in 0..n {
            let t = run[0].0 + k as f64 * dt;
            while j + 2 < run.len() && run[j + 1].0 < t {
                j += 1;
            }
            let ((t0, v0), (t1, v1)) = (run[j], run[(j + 1).min(run.len() - 1)]);
            even.push(if t1 > t0 { v0 + (v1 - v0) * (t - t0) / (t1 - t0) } else { v0 });
        }
        let mut start = 0;
        while start + w <= even.len() {
            let part = &even[start..start + w];
            let mean = part.iter().sum::<f64>() / w as f64;
            let mut re: Vec<f64> = part.iter().zip(&hann).map(|(v, h)| (v - mean) * h).collect();
            let mut im = vec![0.; w];
            fft(&mut re, &mut im);
            for (k, s) in sum.iter_mut().enumerate() {
                *s += re[k].hypot(im[k]) * if k == 0 || k == w / 2 { 1. } else { 2. } / gain;
            }
            count += 1;
            start += w / 2;
        }
    }
    if count == 0 {
        return Err("the span is shorter than one window".into());
    }
    let freq = (0..sum.len()).map(|k| k as f64 * rate / w as f64).collect();
    Ok(Spectrum { freq, amp: sum.into_iter().map(|s| s / count as f64).collect(), rate })
}

/// In place, radix 2. The length is a power of two.
pub(crate) fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -2. * std::f64::consts::PI / len as f64;
        for s in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (c, si) = ((a * k as f64).cos(), (a * k as f64).sin());
                let (p, q) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[q] * c - im[q] * si, re[q] * si + im[q] * c);
                (re[q], im[q]) = (re[p] - tr, im[p] - ti);
                (re[p], im[p]) = (re[p] + tr, im[p] + ti);
            }
        }
        len <<= 1;
    }
}

/// The gyro and accelerometer signals to take, the fastest kind the log has: (signal, name to show, unit).
pub fn sources(log: &FlightLog) -> Vec<(String, String, &'static str)> {
    let sets: [&[(&str, &str, &'static str)]; 3] = [
        &[("ISBD.GyrX", "gyro x", "rad/s"), ("ISBD.GyrY", "gyro y", "rad/s"), ("ISBD.GyrZ", "gyro z", "rad/s"), ("ISBD.AccX", "accel x", "m/s²"), ("ISBD.AccY", "accel y", "m/s²"), ("ISBD.AccZ", "accel z", "m/s²")],
        &[("sensor_combined.gyro_rad[0]", "gyro x", "rad/s"), ("sensor_combined.gyro_rad[1]", "gyro y", "rad/s"), ("sensor_combined.gyro_rad[2]", "gyro z", "rad/s"), ("sensor_combined.accelerometer_m_s2[0]", "accel x", "m/s²"), ("sensor_combined.accelerometer_m_s2[1]", "accel y", "m/s²"), ("sensor_combined.accelerometer_m_s2[2]", "accel z", "m/s²")],
        &[("IMU.GyrX", "gyro x", "rad/s"), ("IMU.GyrY", "gyro y", "rad/s"), ("IMU.GyrZ", "gyro z", "rad/s"), ("IMU.AccX", "accel x", "m/s²"), ("IMU.AccY", "accel y", "m/s²"), ("IMU.AccZ", "accel z", "m/s²")],
    ];
    for set in sets {
        let have: Vec<_> = set.iter().filter(|(n, ..)| log.signals.get(*n).is_some_and(|s| s.v.len() >= 64)).map(|(n, w, u)| (n.to_string(), w.to_string(), *u)).collect();
        if !have.is_empty() {
            return have;
        }
    }
    vec![]
}

/// The sample rate of a signal, by its usual step.
pub fn rate(s: &Series) -> Option<f64> {
    let mut steps: Vec<f64> = s.t.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.).collect();
    steps.sort_by(f64::total_cmp);
    steps.get(steps.len() / 2).map(|d| 1. / d)
}

/// Why the spectrum of a log does not reach the motors' band, or None when it does.
pub fn too_slow(log: &FlightLog) -> Option<String> {
    let src = sources(log);
    let Some((name, ..)) = src.first() else { return Some("Vibration spectrum: the log has no gyro or accelerometer samples.".into()) };
    let r = rate(&log.signals[name])?;
    (r < MOTOR_BAND_RATE).then(|| format!("Vibration spectrum: {name} is logged at {r:.0} Hz, so only up to {:.0} Hz is seen, below the band of the motors. Log faster IMU data (ArduPilot: INS_LOG_BAT_MASK; PX4: SDLOG_PROFILE high rate).", r / 2.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: f64, seconds: f64, f: f64, a: f64) -> Series {
        let n = (rate * seconds) as usize;
        let t: Vec<f64> = (0..n).map(|i| 10. + i as f64 / rate).collect();
        // A slow drift and a second, smaller sine: neither is the peak.
        let v = t.iter().map(|t| a * (2. * std::f64::consts::PI * f * t).sin() + 0.3 * (2. * std::f64::consts::PI * 13. * t).sin() + 0.5 * t).collect();
        Series { t, v }
    }

    #[test]
    fn a_known_sine_peaks_at_its_frequency_within_one_bin() {
        let s = spectrum(&sine(1000., 20., 87.3, 2.), 10., 30.).unwrap();
        let bin = s.rate / 1024.;
        let (f, a) = s.peak(30.).unwrap();
        assert!((f - 87.3).abs() <= bin, "{f} Hz, bin {bin}");
        // Hann loses at most 15 % between two bins.
        assert!(a > 2. * 0.84 && a < 2. * 1.02, "{a}");
        let low = s.peak(0.).unwrap();
        assert!((low.0 - 87.3).abs() <= bin, "the drift is taken out: {low:?}");
    }

    #[test]
    fn a_span_with_too_few_samples_says_so() {
        assert!(spectrum(&sine(1000., 2., 50., 1.), 100., 200.).unwrap_err().contains("samples"));
    }

    #[test]
    fn a_slow_log_is_named_with_its_rate() {
        let mut log = FlightLog::default();
        log.signals.insert("IMU.GyrX".into(), sine(25., 60., 3., 1.));
        let said = too_slow(&log).unwrap();
        assert!(said.contains("logged at 25 Hz") && said.contains("up to 1"), "{said}");
        log.signals.insert("ISBD.GyrX".into(), sine(1000., 5., 80., 1.));
        assert_eq!(too_slow(&log), None);
        assert_eq!(sources(&log)[0].0, "ISBD.GyrX");
        assert!(too_slow(&FlightLog::default()).is_some());
    }
}
