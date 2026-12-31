//! The numbers of the curves in front between two times, and those curves as a table (CSV) for other programs.

use crate::log::Series;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Numbers {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub rms: f64,
    pub samples: usize,
}

/// The numbers of the samples of a signal between two times. None when it has none there.
pub fn numbers(s: &Series, from: f64, to: f64) -> Option<Numbers> {
    let (mut min, mut max, mut sum, mut squares, mut samples) = (f64::INFINITY, f64::NEG_INFINITY, 0., 0., 0usize);
    for (t, v) in s.t.iter().zip(&s.v) {
        if *t >= from && *t <= to && v.is_finite() {
            (min, max) = (min.min(*v), max.max(*v));
            sum += v;
            squares += v * v;
            samples += 1;
        }
    }
    (samples > 0).then(|| Numbers { min, max, mean: sum / samples as f64, rms: (squares / samples as f64).sqrt(), samples })
}

/// The most points of one XY plot: a long log is stepped through.
const POINTS: usize = 6000;

/// One signal against a different one between two times: a point at each sample of `x` where `y` has a value within its
/// usual step.
pub fn against(x: &Series, y: &Series, from: f64, to: f64) -> Vec<(f64, f64)> {
    let gap = crate::usable::step_allowed(y);
    let all: Vec<(f64, f64)> = x.t.iter().zip(&x.v).filter(|(t, v)| **t >= from && **t <= to && v.is_finite()).filter_map(|(t, v)| Some((*v, crate::usable::at(y, *t, gap, None).filter(|y| y.is_finite())?))).collect();
    let every = all.len().div_ceil(POINTS).max(1);
    all.into_iter().step_by(every).collect()
}

fn quoted(name: &str) -> String {
    if name.contains([',', '"']) { format!("\"{}\"", name.replace('"', "\"\"")) } else { name.to_string() }
}

/// The signals between two times as one table: a row for each time that any of them has a sample at, and a blank where one
/// has none there. No value is calculated between samples.
pub fn table(signals: &[(&str, &Series)], from: f64, to: f64) -> String {
    let mut out = String::from("time (s)");
    for (name, _) in signals {
        out.push(',');
        out.push_str(&quoted(name));
    }
    out.push('\n');
    let mut at: Vec<usize> = signals.iter().map(|(_, s)| s.t.partition_point(|t| *t < from)).collect();
    loop {
        let next = signals.iter().zip(&at).filter_map(|((_, s), i)| s.t.get(*i).copied()).fold(f64::INFINITY, f64::min);
        if !next.is_finite() || next > to {
            return out;
        }
        out.push_str(&next.to_string());
        for ((_, s), i) in signals.iter().zip(at.iter_mut()) {
            out.push(',');
            if s.t.get(*i) == Some(&next) {
                if let Some(v) = s.v.get(*i).filter(|v| v.is_finite()) {
                    out.push_str(&v.to_string());
                }
                *i += 1;
            }
        }
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_signal_against_a_different_one() {
        let x = Series { t: vec![0., 1., 2., 3.], v: vec![10., 11., 12., 13.] };
        let y = Series { t: vec![0., 1., 2., 3.], v: vec![0., 2., 4., 6.] };
        assert_eq!(against(&x, &y, 1., 2.), [(11., 2.), (12., 4.)]);
    }

    #[test]
    fn numbers_and_table_of_two_signals() {
        let a = Series { t: vec![0., 1., 2., 3.], v: vec![1., -3., 3., 100.] };
        let b = Series { t: vec![1., 2.5], v: vec![5., 6.] };
        let n = numbers(&a, 0., 2.).unwrap();
        assert_eq!((n.min, n.max, n.samples), (-3., 3., 3));
        assert!((n.mean - 1. / 3.).abs() < 1e-12 && (n.rms - (19f64 / 3.).sqrt()).abs() < 1e-12);
        assert_eq!(numbers(&a, 10., 20.), None);
        assert_eq!(table(&[("a", &a), ("roll, °", &b)], 1., 2.5), "time (s),a,\"roll, °\"\n1,-3,5\n2,3,\n2.5,,6\n");
    }
}
