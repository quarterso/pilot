//! Lift, drag and moment of a wing section, with its boundary layer, from the network of NeuralFoil (Peter Sharpe, MIT).
//! It was trained on XFOIL's results and says how sure it is. See `data/neuralfoil`.

use std::sync::LazyLock;

use crate::plane::foil::Foil;

const WIDTHS: [usize; 6] = [25, 128, 128, 128, 128, 6];

struct Net {
    /// Weights by rows, and biases, of each layer.
    layers: Vec<(Vec<f32>, Vec<f32>)>,
    middle: Vec<f32>,
    /// Inverse spread of what it was trained on.
    spread: Vec<f32>,
}

static NET: LazyLock<Net> = LazyLock::new(|| {
    let bytes = include_bytes!("../../data/neuralfoil/neuralfoil-large.bin");
    let mut all = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let mut take = |n: usize| all.by_ref().take(n).collect::<Vec<f32>>();
    let layers = WIDTHS.windows(2).map(|w| (take(w[0] * w[1]), take(w[1]))).collect();
    Net { layers, middle: take(25), spread: take(625) }
});

impl Net {
    fn run(&self, x: &[f32; 25]) -> [f64; 6] {
        let mut v = x.to_vec();
        for (n, (w, b)) in self.layers.iter().enumerate() {
            v = w.chunks_exact(v.len()).zip(b).map(|(row, b)| row.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>() + b).collect();
            if n + 1 < self.layers.len() {
                v.iter_mut().for_each(|x| *x /= 1. + (-*x).exp());
            }
        }
        // Far from what it was trained on, it is less sure than it says itself.
        let d: Vec<f32> = x.iter().zip(&self.middle).map(|(a, b)| a - b).collect();
        let far: f32 = self.spread.chunks_exact(25).zip(&d).map(|(row, a)| a * row.iter().zip(&d).map(|(a, b)| a * b).sum::<f32>()).sum();
        std::array::from_fn(|i| f64::from(v[i]) - if i == 0 { f64::from(far) / 50. } else { 0. })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Air {
    /// Degrees.
    pub angle: f64,
    pub lift: f64,
    pub drag: f64,
    /// About a quarter of the chord, positive nose up.
    pub moment: f64,
    /// Where the flow turns turbulent on top and below, as a part of the chord.
    pub turbulent: (f64, f64),
    /// 0 to 1.
    pub sure: f64,
}

/// A section that is ready to be asked.
#[derive(Debug, Clone)]
pub struct Section {
    weights: [f64; 18],
    turned: f64,
}

impl Section {
    pub fn new(f: &Foil) -> Result<Section, String> {
        Ok(Section { weights: f.weights().ok_or_else(|| format!("{} could not be prepared for the calculation", f.name))?, turned: f.turned })
    }

    /// At an angle in degrees and a Reynolds number, in air as calm as in an average wind tunnel.
    pub fn at(&self, angle: f64, re: f64) -> Air {
        let w = &self.weights;
        let a = (angle + self.turned).to_radians();
        let mut x = [0f32; 25];
        (0..17).for_each(|i| x[i] = w[i] as f32);
        x[17] = (w[17] * 50.) as f32;
        x[18] = (2. * a).sin() as f32;
        x[19] = a.cos() as f32;
        x[20] = (1. - a.cos().powi(2)) as f32;
        x[21] = ((re.max(1.).ln() - 12.5) / 3.5) as f32;
        x[22] = 0.;
        x[23] = 1.;
        x[24] = 1.;
        // The same section upside down has to give the same with its signs changed. The mean of both is better than one.
        let mut f = x;
        (0..8).for_each(|i| (f[i], f[8 + i]) = (-x[8 + i], -x[i]));
        (f[16], f[18]) = (-x[16], -x[18]);
        let (p, q) = (NET.run(&x), NET.run(&f));
        let m = |i: usize, j: usize, s: f64| (p[i] + s * q[j]) / 2.;
        Air { angle, lift: m(1, 1, -1.) / 2., drag: ((m(2, 2, 1.) - 2.) * 2.).exp(), moment: m(3, 3, -1.) / 20., turbulent: (m(4, 5, 1.).clamp(0., 1.), m(5, 4, 1.).clamp(0., 1.)), sure: 1. / (1. + (-m(0, 0, 1.)).exp()) }
    }
}

/// A section worked out over angles and Reynolds numbers once, to be asked often.
#[derive(Debug, Clone)]
pub struct Polars {
    /// Logarithms of the Reynolds numbers, rising by the same step.
    res: Vec<f64>,
    /// For each, from the angle of the least lift to that of the most.
    sets: Vec<Vec<Air>>,
}

impl Polars {
    pub fn new(s: &Section, least: f64, most: f64) -> Polars {
        let (a, b) = (least.clamp(1e3, 1e8).ln(), most.clamp(1e3, 1e8).ln());
        let n = (((b - a) / 0.35).ceil() as usize).clamp(1, 14);
        let res: Vec<f64> = (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect();
        let sets = res.iter().map(|re| {
            let all: Vec<Air> = (-32..=44).map(|i| s.at(f64::from(i) * 0.5, re.exp())).collect();
            // Only up to the stall on both sides of the middle. After it the flow is torn off and lift means little.
            let zero = (0..all.len()).min_by(|a, b| all[*a].lift.abs().total_cmp(&all[*b].lift.abs())).unwrap_or(0);
            let (mut top, mut low) = (zero, zero);
            while top + 1 < all.len() && all[top + 1].lift > all[top].lift {
                top += 1;
            }
            while low > 0 && all[low - 1].lift < all[low].lift {
                low -= 1;
            }
            all[low..=top].to_vec()
        }).collect();
        Polars { res, sets }
    }

    /// The set at the nearest Reynolds numbers, and how far between them.
    fn between(&self, re: f64) -> (&[Air], &[Air], f64) {
        let n = self.res.len() - 1;
        let (a, b) = (self.res[0], self.res[n]);
        let at = if b > a { (re.max(1.).ln() - a) / (b - a) * n as f64 } else { 0. };
        let i = (at.max(0.) as usize).min(n.saturating_sub(1));
        (&self.sets[i], &self.sets[(i + 1).min(n)], (at - i as f64).clamp(0., 1.))
    }

    /// The most lift it gives before it stalls.
    pub fn most(&self, re: f64) -> f64 {
        let (a, b, t) = self.between(re);
        let m = |s: &[Air]| s.last().map_or(0., |a| a.lift);
        m(a) * (1. - t) + m(b) * t
    }

    pub fn least(&self, re: f64) -> f64 {
        let (a, b, t) = self.between(re);
        let m = |s: &[Air]| s.first().map_or(0., |a| a.lift);
        m(a) * (1. - t) + m(b) * t
    }

    /// The section at the angle where it gives this lift. Beyond the stall it is the one at the stall.
    pub fn lifting(&self, lift: f64, re: f64) -> Air {
        let (a, b, t) = self.between(re);
        let one = |s: &[Air]| {
            let i = s.partition_point(|a| a.lift < lift);
            if i == 0 { return s.first().copied().unwrap_or_default() }
            if i == s.len() { return s.last().copied().unwrap_or_default() }
            mix(&s[i - 1], &s[i], (lift - s[i - 1].lift) / (s[i].lift - s[i - 1].lift).max(1e-12))
        };
        mix(&one(a), &one(b), t)
    }
}

fn mix(a: &Air, b: &Air, t: f64) -> Air {
    let m = |a: f64, b: f64| a + (b - a) * t;
    Air { angle: m(a.angle, b.angle), lift: m(a.lift, b.lift), drag: m(a.drag, b.drag), moment: m(a.moment, b.moment), turbulent: (m(a.turbulent.0, b.turbulent.0), m(a.turbulent.1, b.turbulent.1)), sure: a.sure.min(b.sure) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What NeuralFoil 0.3.3 itself says with the same network, run in Python on 2026-12-13.
    #[test]
    fn it_says_what_neuralfoil_says() {
        for (name, angle, re, lift, drag, moment, top, below, sure) in [
            ("0012", 0., 1e6, 0., 0.005351, 0., 0.679691, 0.679691, 0.958149),
            ("0012", 4., 2e5, 0.537176, 0.011981, -0.013816, 0.444574, 1., 0.977885),
            ("0012", 14., 1e6, 1.364614, 0.025002, 0.026055, 0.016528, 1., 0.977548),
            ("2412", 0., 1e6, 0.241797, 0.005583, -0.051877, 0.661762, 0.659034, 0.957853),
            ("2412", 8., 5e5, 1.066314, 0.014735, -0.038742, 0.086647, 1., 0.984793),
            ("2412", -3., 1e5, -0.2917, 0.018059, -0.024586, 1., 0.447354, 0.974047),
            ("4415", 4., 2e5, 0.916113, 0.013725, -0.098127, 0.56609, 1., 0.98771),
            ("4415", 14., 1e6, 1.610223, 0.032845, -0.04587, 0.05499, 1., 0.975115),
        ] {
            let a = Section::new(&Foil::naca(name).unwrap()).unwrap().at(angle, re);
            let near = |x: f64, y: f64, tol: f64| assert!((x - y).abs() < tol, "{name} at {angle}°, {re}: {x} and not {y}: {a:?}");
            near(a.lift, lift, 0.004);
            near(a.drag, drag, 0.01 * drag);
            near(a.moment, moment, 0.001);
            near(a.turbulent.0, top, 0.01);
            near(a.turbulent.1, below, 0.01);
            near(a.sure, sure, 0.005);
        }
    }

    #[test]
    fn a_table_gives_the_same_as_the_section() {
        let s = Section::new(&Foil::naca("2412").unwrap()).unwrap();
        let p = Polars::new(&s, 8e4, 1.2e6);
        for (angle, re) in [(0., 1e5), (3.3, 2.4e5), (7.1, 9e5), (-2.2, 5e5)] {
            let a = s.at(angle, re);
            let b = p.lifting(a.lift, re);
            assert!((a.drag - b.drag).abs() < 0.03 * a.drag && (a.angle - b.angle).abs() < 0.1, "{a:?}\n{b:?}");
        }
        assert!((1.2..1.8).contains(&p.most(5e5)) && p.least(5e5) < -0.6, "{} {}", p.most(5e5), p.least(5e5));
        assert!((p.lifting(5., 5e5).lift - p.most(5e5)).abs() < 1e-9);
    }
}
