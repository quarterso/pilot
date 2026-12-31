//! Where the noise of the gyro is, over the time of the flight and over the throttle: windows of the signal, each with its
//! spectrum (Hann window, half of it shared with the next), as maps of frequency against time and against throttle. A
//! vibration that follows the throttle is the motors'; one that stays at one frequency is of the frame or of a part.

use crate::log::{FlightLog, Series};

/// The frequency rows of a map and the most columns of one.
pub const ROWS: usize = 64;
const COLS: usize = 128;
const THROTTLE_COLS: usize = 50;
/// Samples of one window.
const WINDOW: usize = 256;

const AXES: [&str; 3] = ["Roll noise", "Pitch noise", "Yaw noise"];

pub fn is_view(name: &str) -> bool {
    AXES.contains(&name)
}

/// The gyro of each axis that the log has, as (name of the view, signal): before the filters where the log has that.
pub fn axes(log: &FlightLog) -> Vec<(&'static str, String)> {
    let names = |i: usize| {
        let c = ["X", "Y", "Z"][i];
        [format!("gyroUnfilt[{i}]"), format!("ISBD.Gyr{c}"), format!("sensor_combined.gyro_rad[{i}]"), format!("IMU.Gyr{c}"), format!("gyroADC[{i}]")]
    };
    (0..3).filter_map(|i| names(i).into_iter().find(|n| log.signals.get(n).is_some_and(|s| s.v.len() >= WINDOW * 4)).map(|n| (AXES[i], n))).collect()
}

/// Amplitudes in dB over an x axis and frequency. A column without data is NaN.
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    pub cols: usize,
    /// Column by column, from 0 Hz up: `cols * ROWS` values.
    pub db: Vec<f32>,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Noise {
    pub signal: String,
    /// The frequency of the top row.
    pub top_hz: f64,
    /// The levels of the ends of the color scale.
    pub low_db: f32,
    pub high_db: f32,
    pub by_time: Map,
    /// Absent when the log has no throttle.
    pub by_throttle: Option<Map>,
    /// The notch filter for the strongest vibration, or why none is given.
    pub notch: String,
}

/// The throttle in percent, from whichever signal the log has.
fn throttle(log: &FlightLog) -> Option<Series> {
    let (s, sign) = [("vehicle_thrust_setpoint.xyz[2]", -1.), ("vehicle_rates_setpoint.thrust_body[2]", -1.), ("CTUN.ThO", 1.), ("rcCommand[3]", 1.), ("setpoint[3]", 1.)].iter().find_map(|(n, k)| log.signals.get(*n).filter(|s| s.v.len() > 1).map(|s| (s, *k)))?;
    let mut v: Vec<f64> = s.v.iter().map(|v| v * sign).collect();
    let (lo, hi) = v.iter().filter(|v| v.is_finite()).fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
    if hi <= 1.5 {
        v.iter_mut().for_each(|v| *v *= 100.);
    } else if lo >= 900. {
        // Microseconds of a radio channel, 1000 to 2000.
        v.iter_mut().for_each(|v| *v = (*v - 1000.) / 10.);
    } else if hi > 150. {
        // Betaflight's throttle of 0 to 1000.
        v.iter_mut().for_each(|v| *v /= 10.);
    }
    Some(Series { t: s.t.clone(), v })
}

/// Means of the columns, in dB.
fn finish(cols: usize, sum: &[f64], count: &[usize], from: f64, to: f64) -> Map {
    let db = (0..cols * ROWS).map(|i| if count[i / ROWS] == 0 { f32::NAN } else { (20. * (sum[i] / count[i / ROWS] as f64).max(1e-9).log10()) as f32 }).collect();
    Map { cols, db, from, to }
}

/// The maps of a signal between two times.
pub fn noise(log: &FlightLog, signal: &str, from: f64, to: f64) -> Result<Noise, String> {
    let s = log.signals.get(signal).ok_or_else(|| format!("the log has no {signal}"))?;
    let at: Vec<(f64, f64)> = s.t.iter().zip(&s.v).filter(|(t, v)| **t >= from && **t <= to && v.is_finite()).map(|(t, v)| (*t, *v)).collect();
    if at.len() < WINDOW * 4 {
        return Err(format!("only {} samples in the span: at least {} are needed", at.len(), WINDOW * 4));
    }
    let rate = crate::spectrum::rate(s).ok_or("the times of the signal do not rise")?;
    let dt = 1. / rate;
    let (start, end) = (at[0].0, at[at.len() - 1].0);
    let gas = throttle(log);
    let hann: Vec<f64> = (0..WINDOW).map(|i| 0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / WINDOW as f64).cos()).collect();
    let gain: f64 = hann.iter().sum();
    let windows = (at.len() - WINDOW) / (WINDOW / 2) + 1;
    // A long log is stepped through, so that no more than 4000 windows are worked on.
    let every = windows.div_ceil(4000);
    let cols = windows.div_ceil(every).min(COLS);
    let (mut time, mut time_n) = (vec![0.; cols * ROWS], vec![0usize; cols]);
    let (mut gassed, mut gas_n) = (vec![0.; THROTTLE_COLS * ROWS], vec![0usize; THROTTLE_COLS]);
    let mut j = 0;
    for w in (0..windows).step_by(every) {
        let part = &at[w * (WINDOW / 2)..w * (WINDOW / 2) + WINDOW];
        // A window with a hole in it says nothing about its frequencies.
        if part[WINDOW - 1].0 - part[0].0 > 1.2 * (WINDOW - 1) as f64 * dt {
            continue;
        }
        let mean = part.iter().map(|p| p.1).sum::<f64>() / WINDOW as f64;
        let mut re: Vec<f64> = part.iter().zip(&hann).map(|(p, h)| (p.1 - mean) * h).collect();
        let mut im = vec![0.; WINDOW];
        crate::spectrum::fft(&mut re, &mut im);
        let per = WINDOW / 2 / ROWS;
        // The strongest of the points of each row, so that a narrow peak stays.
        let amp: Vec<f64> = (0..ROWS).map(|r| (r * per..(r + 1) * per).map(|k| 2. * re[k].hypot(im[k]) / gain).fold(0., f64::max)).collect();
        let middle = part[WINDOW / 2].0;
        let col = (((middle - start) / (end - start) * cols as f64) as usize).min(cols - 1);
        time_n[col] += 1;
        amp.iter().enumerate().for_each(|(r, a)| time[col * ROWS + r] += a);
        if let Some(g) = &gas {
            while j + 1 < g.t.len() && g.t[j + 1] <= middle {
                j += 1;
            }
            let pct = g.v[j];
            if pct.is_finite() && (g.t[j] - middle).abs() < 1. {
                let col = ((pct / 100. * THROTTLE_COLS as f64).max(0.) as usize).min(THROTTLE_COLS - 1);
                gas_n[col] += 1;
                amp.iter().enumerate().for_each(|(r, a)| gassed[col * ROWS + r] += a);
            }
        }
    }
    let by_time = finish(cols, &time, &time_n, start, end);
    let by_throttle = gas.map(|_| finish(THROTTLE_COLS, &gassed, &gas_n, 0., 100.));
    let mut all: Vec<f32> = by_time.db.iter().copied().filter(|v| v.is_finite()).collect();
    if all.is_empty() {
        return Err("no window of the span is without a hole".into());
    }
    all.sort_by(f32::total_cmp);
    let low_db = all[all.len() / 10];
    let high_db = all[all.len() - 1].max(low_db + 10.);
    let notch = crate::notch::suggest(s, start, end).unwrap_or_else(|why| format!("Notch filter: Not checked: {why}"));
    Ok(Noise { signal: signal.into(), top_hz: rate / 2., low_db, high_db, by_time, by_throttle, notch })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_that_follows_the_throttle_is_found_where_it_is() {
        let rate = 1000.;
        let n = 40_000;
        let t: Vec<f64> = (0..n).map(|i| i as f64 / rate).collect();
        // The throttle goes from 0 to 100 % and the tone from 100 to 300 Hz with it.
        let mut phase = 0.;
        let v: Vec<f64> = (0..n).map(|i| {
            phase += 2. * std::f64::consts::PI * (100. + 200. * i as f64 / n as f64) / rate;
            f64::sin(phase)
        }).collect();
        let mut log = FlightLog::default();
        log.signals.insert("gyroADC[0]".into(), Series { t: t.clone(), v });
        log.signals.insert("CTUN.ThO".into(), Series { t, v: (0..n).map(|i| i as f64 / n as f64).collect() });
        let m = noise(&log, "gyroADC[0]", 0., 1e9).unwrap();
        let map = m.by_throttle.unwrap();
        for (col, hz) in [(5, 122.), (25, 202.), (45, 282.)] {
            let column = &map.db[col * ROWS..(col + 1) * ROWS];
            let row = (0..ROWS).max_by(|a, b| column[*a].total_cmp(&column[*b])).unwrap();
            let found = (row as f64 + 0.5) * m.top_hz / ROWS as f64;
            assert!((found - hz).abs() < 12., "throttle column {col}: {found} Hz, want {hz}");
        }
        assert_eq!(axes(&log), [("Roll noise", "gyroADC[0]".to_string())]);
    }
}
