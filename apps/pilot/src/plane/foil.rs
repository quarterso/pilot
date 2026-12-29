//! The outline of an airfoil: a NACA number, or a file of points as the airfoil collections have them.

#[derive(Debug, Clone, PartialEq)]
pub struct Foil {
    pub name: String,
    /// From the trailing edge over the top to the nose and back below, with the nose at 0, 0 and the chord 1 long.
    pub points: Vec<[f64; 2]>,
    /// How far the outline was turned to lie like that, in degrees. An angle of attack is against the drawing.
    pub turned: f64,
}

/// Points along the chord, closer together at both ends.
fn spread(n: usize) -> impl DoubleEndedIterator<Item = f64> {
    (0..=n).map(move |i| (1. - (std::f64::consts::PI * i as f64 / n as f64).cos()) / 2.)
}

impl Foil {
    /// "naca2412", "NACA 23012". Four digits and the plain five-digit ones.
    pub fn naca(name: &str) -> Result<Foil, String> {
        let digits: String = name.chars().filter(|c| c.is_ascii_digit()).collect();
        let d: Vec<f64> = digits.bytes().map(|b| f64::from(b - b'0')).collect();
        let thick = match d.len() {
            4 | 5 => (d[d.len() - 2] * 10. + d[d.len() - 1]) / 100.,
            _ => return Err(format!("\"{name}\" is not a NACA number with four or five digits")),
        };
        if !(0.02..=0.4).contains(&thick) {
            return Err(format!("{name} is {:.0} % thick, which is not a usable airfoil", thick * 100.));
        }
        // The middle line and its slope.
        let line: Box<dyn Fn(f64) -> (f64, f64)> = if d.len() == 4 {
            let (m, p) = (d[0] / 100., d[1] / 10.);
            if m > 0. && p == 0. {
                return Err(format!("{name} has camber without a position for it"));
            }
            Box::new(move |x| {
                if m == 0. {
                    (0., 0.)
                } else if x < p {
                    (m / (p * p) * (2. * p * x - x * x), 2. * m / (p * p) * (p - x))
                } else {
                    let k = m / ((1. - p) * (1. - p));
                    (k * (1. - 2. * p + 2. * p * x - x * x), 2. * k * (p - x))
                }
            })
        } else {
            let (m, k) = match digits.get(1..3) {
                Some("10") => (0.0580, 361.4),
                Some("20") => (0.1260, 51.64),
                Some("30") => (0.2025, 15.957),
                Some("40") => (0.2900, 6.643),
                Some("50") => (0.3910, 3.230),
                _ => return Err(format!("{name}: of the five-digit sections only 210, 220, 230, 240 and 250 are supported. Use a .dat file instead")),
            };
            let k = k * d[0] / 2. / 6.;
            Box::new(move |x: f64| if x < m { (k * (x.powi(3) - 3. * m * x * x + m * m * (3. - m) * x), k * (3. * x * x - 6. * m * x + m * m * (3. - m))) } else { (k * m.powi(3) * (1. - x), -k * m.powi(3)) })
        };
        let half = |x: f64| 5. * thick * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3) - 0.1015 * x.powi(4));
        let at = |x: f64, side: f64| {
            let ((y, s), t) = (line(x), half(x));
            let a = s.atan();
            [x - side * t * a.sin(), y + side * t * a.cos()]
        };
        let mut points: Vec<[f64; 2]> = spread(200).rev().map(|x| at(x, 1.)).collect();
        points.extend(spread(200).skip(1).map(|x| at(x, -1.)));
        Foil::of(&format!("NACA {digits}"), points)
    }

    /// A file of points, as the collections of airfoils have them: one way around, or first the top and then the
    /// bottom, both from the nose.
    pub fn read(text: &str, name: &str) -> Result<Foil, String> {
        let mut title = None;
        let mut blocks: Vec<Vec<[f64; 2]>> = vec![vec![]];
        for l in text.lines() {
            let n: Vec<f64> = l.split([' ', '\t', ',', ';']).filter(|w| !w.is_empty()).map_while(|w| w.parse().ok()).collect();
            match n.as_slice() {
                [x, y] if x.is_finite() && y.is_finite() => blocks.last_mut().expect("one at least").push([*x, *y]),
                _ if l.trim().is_empty() => blocks.push(vec![]),
                _ => title = title.or(Some(l.trim().to_string())),
            }
        }
        blocks.retain(|b| !b.is_empty());
        // The other kind has a line with how many points each side has, such as "17. 17."
        if blocks.first().is_some_and(|b| b[0][0] > 1.5 && b[0][1] > 1.5) {
            blocks[0].remove(0);
            blocks.retain(|b| !b.is_empty());
        }
        let points = match blocks.as_slice() {
            [one] => one.clone(),
            [top, bottom] if top[0][0] < 0.5 && bottom[0][0] < 0.5 => top.iter().rev().chain(bottom.iter().skip(1)).copied().collect(),
            _ => return Err("no airfoil found. Two columns of numbers are needed, once around the section".into()),
        };
        Foil::of(title.filter(|t| !t.is_empty()).as_deref().unwrap_or(name), points)
    }

    /// Puts an outline in its place: nose at the origin, trailing edge at 1.
    fn of(name: &str, mut p: Vec<[f64; 2]>) -> Result<Foil, String> {
        if p.len() < 15 || p.len() > 5000 {
            return Err(format!("{name} has {} points. 15 to 5000 are needed", p.len()));
        }
        let end = [(p[0][0] + p[p.len() - 1][0]) / 2., (p[0][1] + p[p.len() - 1][1]) / 2.];
        let far = |q: &[f64; 2]| (q[0] - end[0]).hypot(q[1] - end[1]);
        let nose = *p.iter().max_by(|a, b| far(a).total_cmp(&far(b))).ok_or("no points")?;
        let long = far(&nose);
        if !(long > 0.) || (p[0][0] - p[p.len() - 1][0]).abs() > 0.1 * long {
            return Err(format!("{name} does not go once around from the trailing edge"));
        }
        let turn = (end[1] - nose[1]).atan2(end[0] - nose[0]);
        let (s, c) = turn.sin_cos();
        for q in &mut p {
            let (x, y) = ((q[0] - nose[0]) / long, (q[1] - nose[1]) / long);
            *q = [x * c + y * s, y * c - x * s];
        }
        let nose = p.iter().position(|q| q[0].hypot(q[1]) < 1e-12).unwrap_or(p.len() / 2);
        // Over the top first. Some files go the other way.
        let mean = |v: &[[f64; 2]]| v.iter().map(|q| q[1]).sum::<f64>() / v.len().max(1) as f64;
        if mean(&p[..nose.max(1)]) < mean(&p[nose..]) {
            p.reverse();
        }
        let f = Foil { name: name.to_string(), points: p, turned: -turn.to_degrees() };
        let t = f.thick().0;
        if !(0.01..0.5).contains(&t) {
            return Err(format!("{name} is {:.1} % thick, which is not a usable airfoil", t * 100.));
        }
        Ok(f)
    }

    fn nose(&self) -> usize {
        (0..self.points.len()).min_by(|a, b| self.points[*a][0].total_cmp(&self.points[*b][0])).unwrap_or(0)
    }

    /// Top and bottom at a place along the chord.
    pub fn at(&self, x: f64) -> (f64, f64) {
        let side = |p: &mut dyn Iterator<Item = &[f64; 2]>| {
            let mut last: Option<[f64; 2]> = None;
            for q in p {
                if let Some(l) = last.filter(|l| q[0] >= x && q[0] > l[0]) {
                    return l[1] + (q[1] - l[1]) * ((x - l[0]) / (q[0] - l[0])).clamp(0., 1.);
                }
                last = Some(*q);
            }
            last.map_or(0., |l| l[1])
        };
        let n = self.nose();
        (side(&mut self.points[..=n].iter().rev()), side(&mut self.points[n..].iter()))
    }

    /// The greatest thickness, and where it is.
    pub fn thick(&self) -> (f64, f64) {
        self.most(|_, (u, l)| u - l)
    }

    /// The greatest height of the middle line over the chord as it was drawn, and where it is.
    pub fn camber(&self) -> (f64, f64) {
        let lean = self.turned.to_radians().tan();
        self.most(|x, (u, l)| (u + l) / 2. + lean * (1. - x))
    }

    fn most(&self, f: impl Fn(f64, (f64, f64)) -> f64) -> (f64, f64) {
        (1..200).map(|i| i as f64 / 200.).map(|x| (f(x, self.at(x)), x)).max_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).unwrap_or_default()
    }

    /// How steep the middle line is.
    pub fn slope(&self, x: f64) -> f64 {
        let (a, b) = ((x - 0.01).max(0.), (x + 0.01).min(1.));
        let m = |x| { let (u, l) = self.at(x); (u + l) / 2. };
        (m(b) - m(a)) / (b - a) - self.turned.to_radians().tan()
    }

    /// The same outline in the way of Kulfan, which is what the network reads: eight weights for the top, eight for
    /// the bottom, one for the nose, and how thick the trailing edge is.
    pub fn weights(&self) -> Option<[f64; 18]> {
        let nose = self.nose();
        let row = |i: usize, p: &[f64; 2]| {
            let (x, top) = (p[0].clamp(0., 1.), i <= nose);
            let mut r = [0.; 18];
            for (k, n) in [1., 7., 21., 35., 35., 21., 7., 1.].into_iter().enumerate() {
                r[if top { k } else { 8 + k }] = x.sqrt() * (1. - x) * n * x.powi(k as i32) * (1. - x).powi(7 - k as i32);
            }
            r[16] = x * (1. - x).powf(8.5);
            r[17] = if top { x / 2. } else { -x / 2. };
            r
        };
        let rows: Vec<[f64; 18]> = self.points.iter().enumerate().map(|(i, p)| row(i, p)).collect();
        let want: Vec<f64> = self.points.iter().map(|p| p[1]).collect();
        let mut w = fit(&rows, &want, 18)?;
        // A trailing edge cannot be thinner than nothing.
        if w[17] < 0. {
            w = fit(&rows, &want, 17)?;
        }
        Some(w)
    }
}

/// Least squares by Householder's way, over the first `n` columns.
fn fit(rows: &[[f64; 18]], want: &[f64], n: usize) -> Option<[f64; 18]> {
    let (mut a, mut b, m) = (rows.to_vec(), want.to_vec(), rows.len());
    if m < n {
        return None;
    }
    for k in 0..n {
        let long = (k..m).map(|i| a[i][k] * a[i][k]).sum::<f64>().sqrt();
        if long < 1e-12 {
            return None;
        }
        let head = if a[k][k] > 0. { -long } else { long };
        let mut v: Vec<f64> = (k..m).map(|i| a[i][k]).collect();
        v[0] -= head;
        let vv = v.iter().map(|x| x * x).sum::<f64>();
        if vv == 0. {
            continue;
        }
        for j in k..n {
            let s = 2. * (k..m).map(|i| v[i - k] * a[i][j]).sum::<f64>() / vv;
            (k..m).for_each(|i| a[i][j] -= s * v[i - k]);
        }
        let s = 2. * (k..m).map(|i| v[i - k] * b[i]).sum::<f64>() / vv;
        (k..m).for_each(|i| b[i] -= s * v[i - k]);
    }
    let mut x = [0.; 18];
    for k in (0..n).rev() {
        x[k] = (b[k] - (k + 1..n).map(|j| a[k][j] * x[j]).sum::<f64>()) / a[k][k];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naca_numbers_have_the_shape_they_say() {
        let f = Foil::naca("naca2412").unwrap();
        let ((t, at), (m, p)) = (f.thick(), f.camber());
        assert!((t - 0.12).abs() < 2e-3 && (at - 0.3).abs() < 0.03, "{t} {at}");
        assert!((m - 0.02).abs() < 5e-4 && (p - 0.4).abs() < 0.05, "{m} {p}");
        let f = Foil::naca("NACA 23012").unwrap();
        assert!((f.thick().0 - 0.12).abs() < 2e-3 && (f.camber().0 - 0.0184).abs() < 1e-3 && (f.camber().1 - 0.15).abs() < 0.04, "{:?}", f.camber());
        for bad in ["naca12", "naca0000", "naca20012", "clark y", "naca231122"] {
            assert!(Foil::naca(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn both_kinds_of_files_are_read() {
        let f = Foil::naca("4415").unwrap();
        let line = |p: &[f64; 2]| format!("  {:.6}  {:.6}\n", p[0], p[1]);
        let around: String = std::iter::once("My section\n".to_string()).chain(f.points.iter().map(line)).collect();
        let a = Foil::read(&around, "file").unwrap();
        assert_eq!(a.name, "My section");
        let n = f.nose();
        let two: String = std::iter::once(format!("My section\n  {}.  {}.\n\n", n + 1, f.points.len() - n)).chain(f.points[..=n].iter().rev().map(line)).chain(std::iter::once("\n".into())).chain(f.points[n..].iter().map(line)).collect();
        let b = Foil::read(&two, "file").unwrap();
        for g in [&a, &b] {
            for x in [0.05, 0.3, 0.7] {
                assert!((g.at(x).0 - f.at(x).0).abs() < 1e-4 && (g.at(x).1 - f.at(x).1).abs() < 1e-4);
            }
        }
        assert!(Foil::read("no numbers here", "x").is_err());
        assert!(Foil::read("", "x").is_err());
    }

    #[test]
    fn the_weights_make_the_same_outline_again() {
        for name in ["0012", "2412", "4415", "23012", "6409"] {
            let f = Foil::naca(name).unwrap();
            let w = f.weights().unwrap();
            // At the very nose, top and bottom are the same point.
            for p in f.points.iter().filter(|p| p[0] > 2e-3) {
                let (x, top) = (p[0].clamp(0., 1.), p[1] >= (f.at(p[0]).0 + f.at(p[0]).1) / 2.);
                let s: f64 = [1., 7., 21., 35., 35., 21., 7., 1.].iter().enumerate().map(|(k, n)| w[if top { k } else { 8 + k }] * n * x.powi(k as i32) * (1. - x).powi(7 - k as i32)).sum();
                let y = x.sqrt() * (1. - x) * s + w[16] * x * (1. - x).powf(8.5) + if top { x } else { -x } * w[17] / 2.;
                assert!((y - p[1]).abs() < 1e-3, "{name} at {x}: {y} {}", p[1]);
            }
        }
    }
}
