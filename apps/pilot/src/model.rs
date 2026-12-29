//! `pilot model` (row 92): a controller tuned on a model. The open loop is a transfer function K num(s) / den(s), closed with
//! unity negative feedback. Bode values, gain and phase margin, the closed-loop poles and the root locus.

use std::f64::consts::{PI, TAU};

use crate::calc::{self, num, Check, Res};
use crate::field::Args;
use serde_json::json;

pub const HELP: &str = "pilot model --num \"1\" --den \"1 3 2 0\" [--gain K] [--pm-min 45 deg] [--gm-min 6 dB] [--locus \"1 2 6\"] [--out BODE.csv] [--page PAGE.html] [--json]
  the open loop is K num(s) / den(s), with unity negative feedback; the coefficients go from the highest power of s to the constant, with spaces between them, and den has order 10 at most. No time delay. It gives whether the closed loop is stable (from its poles), every gain and phase crossover with its margin, the closed-loop poles, and the poles at each gain of --locus. A negative gain margin means that less gain makes the loop unstable; its size is compared with --gm-min. --out writes the Bode values; --page draws Bode and root locus. Neither is written over a file that is there.
  exit 0 PASS, 3 FAIL (also an unstable closed loop), 5 Not checked (a pole on the imaginary axis, or no crossover to compare), 2 bad input";

#[derive(Clone, Copy)]
pub(crate) struct C(pub(crate) f64, pub(crate) f64);

impl C {
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
    pub(crate) fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    pub(crate) fn div(self, o: C) -> C {
        let d = o.0 * o.0 + o.1 * o.1;
        C((self.0 * o.0 + self.1 * o.1) / d, (self.1 * o.0 - self.0 * o.1) / d)
    }
    pub(crate) fn size(self) -> f64 {
        self.0.hypot(self.1)
    }
}

/// The polynomial at z, coefficients from the highest power.
pub(crate) fn at(c: &[f64], z: C) -> C {
    c.iter().fold(C(0., 0.), |s, &a| s.mul(z).add(C(a, 0.)))
}

/// All roots, by the method of Durand and Kerner.
pub(crate) fn roots(c: &[f64]) -> Result<Vec<C>, String> {
    let mut c = c.to_vec();
    while c.first() == Some(&0.) {
        c.remove(0);
    }
    let mut out = vec![];
    while c.len() > 1 && c.last() == Some(&0.) {
        c.pop();
        out.push(C(0., 0.));
    }
    if c.len() < 2 {
        return Ok(out);
    }
    let n = c.len() - 1;
    let a: Vec<f64> = c.iter().map(|x| x / c[0]).collect();
    let r = 1. + a[1..].iter().fold(0., |m: f64, x| m.max(x.abs()));
    let mut z: Vec<C> = (0..n).map(|k| { let t = TAU * k as f64 / n as f64 + 0.4; C(0.5 * r * t.cos(), 0.5 * r * t.sin()) }).collect();
    for _ in 0..5000 {
        let mut most: f64 = 0.;
        for i in 0..n {
            let mut under = C(1., 0.);
            for j in 0..n {
                if i != j {
                    under = under.mul(z[i].sub(z[j]));
                }
            }
            if under.size() == 0. {
                z[i] = z[i].add(C(1e-9 * r, 1e-9 * r));
                most = r;
                continue;
            }
            let step = at(&a, z[i]).div(under);
            z[i] = z[i].sub(step);
            most = most.max(step.size());
        }
        if most < 1e-14 * r {
            break;
        }
    }
    for x in &mut z {
        let whole: f64 = a.iter().enumerate().map(|(k, v)| v.abs() * x.size().powi((n - k) as i32)).sum();
        if !(at(&a, *x).size() <= 1e-6 * whole) {
            return Err("the poles cannot be calculated accurately for these coefficients".into());
        }
        if x.1.abs() < 1e-9 * x.size().max(1.) {
            x.1 = 0.;
        }
    }
    out.extend(z);
    Ok(out)
}

struct Loop {
    top: Vec<f64>,
    bottom: Vec<f64>,
    gain: f64,
}

impl Loop {
    fn at(&self, w: f64) -> C {
        at(&self.top, C(0., w)).mul(C(self.gain, 0.)).div(at(&self.bottom, C(0., w)))
    }

    /// The poles of the closed loop at this gain: den + K num = 0.
    fn closed(&self, gain: f64) -> Result<Vec<C>, String> {
        let mut c = self.bottom.clone();
        let from = c.len() - self.top.len();
        for (i, t) in self.top.iter().enumerate() {
            c[from + i] += gain * t;
        }
        if c.first().is_none_or(|x| x.abs() < 1e-12) {
            return Err("with this gain the highest power cancels, so the loop is not well defined".into());
        }
        roots(&c)
    }
}

/// The frequency between a and b where f changes sign, halving in the logarithm.
pub(crate) fn between(f: &dyn Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let low = f(a);
    for _ in 0..100 {
        let m = (a * b).sqrt();
        if (f(m) < 0.) == (low < 0.) { a = m } else { b = m }
    }
    (a * b).sqrt()
}

fn coefficients(text: Option<&str>, flag: &str) -> Result<Vec<f64>, String> {
    let text = text.ok_or_else(|| format!("{flag} is needed, such as {flag} \"1 2 0\""))?;
    let mut v = text.split_whitespace().map(|x| calc::number(x).ok_or_else(|| format!("{flag}: \"{x}\" is not a number (spaces go between the coefficients)"))).collect::<Result<Vec<_>, _>>()?;
    while v.first() == Some(&0.) {
        v.remove(0);
    }
    if v.is_empty() {
        return Err(format!("{flag}: every coefficient is 0"));
    }
    Ok(v)
}

#[derive(PartialEq)]
pub(crate) enum Stable {
    Yes,
    No,
    Edge,
}

pub(crate) fn stable(poles: &[C]) -> Stable {
    let edge = |p: &C| 1e-6 * p.size().max(1.);
    if poles.iter().any(|p| p.0 > edge(p)) {
        Stable::No
    } else if poles.iter().any(|p| p.0 >= -edge(p)) {
        Stable::Edge
    } else {
        Stable::Yes
    }
}

pub(crate) fn pole_words(p: &C) -> String {
    if p.1 == 0. { num(p.0) } else { format!("{}{}{}j", num(p.0), if p.1 < 0. { "-" } else { "+" }, num(p.1.abs())) }
}

/// A drawing of points in a box, each with its mark.
fn plot(title: &str, sets: &[(Vec<(f64, f64)>, &str, bool)]) -> String {
    let all: Vec<(f64, f64)> = sets.iter().flat_map(|s| s.0.iter().copied()).filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
    let (x0, x1, y0, y1) = all.iter().fold((f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p.0), m.1.max(p.0), m.2.min(p.1), m.3.max(p.1)));
    if all.is_empty() {
        return String::new();
    }
    let x = |v: f64| 10. + (v - x0) / (x1 - x0).max(1e-12) * 700.;
    let y = |v: f64| 290. - (v - y0) / (y1 - y0).max(1e-12) * 280.;
    let mut body = String::new();
    for (points, colour, joined) in sets {
        let at: Vec<String> = points.iter().filter(|p| p.0.is_finite() && p.1.is_finite()).map(|p| format!("{:.1},{:.1}", x(p.0), y(p.1))).collect();
        if *joined {
            body += &format!("<polyline fill=\"none\" stroke=\"{colour}\" points=\"{}\"/>", at.join(" "));
        } else {
            for p in &at {
                if let Some((a, b)) = p.split_once(',') {
                    body += &format!("<circle cx=\"{a}\" cy=\"{b}\" r=\"2.5\" fill=\"{colour}\"/>");
                }
            }
        }
    }
    format!("<h2>{title}</h2><p>across {} to {}, up {} to {}</p><svg viewBox=\"0 0 720 300\" width=\"720\">{body}</svg>", num(x0), num(x1), num(y0), num(y1))
}

fn fresh(path: &str, text: &str) -> Result<(), String> {
    std::fs::File::create_new(path).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{path} was not written: {e}"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--num", "--den", "--gain", "--pm-min", "--gm-min", "--locus", "--out", "--page"], &["--json"])?;
    if !a.pos.is_empty() {
        return Err(format!("model takes no file: {}", a.pos.join(", ")));
    }
    let top = coefficients(a.one("--num")?, "--num")?;
    let bottom = coefficients(a.one("--den")?, "--den")?;
    if top.len() > bottom.len() {
        return Err("num has a higher order than den: no real system does that".into());
    }
    if bottom.len() < 2 || bottom.len() > 11 {
        return Err("den has order 1 to 10".into());
    }
    let gain = match a.one("--gain")? {
        None => 1.,
        Some(s) => calc::number(s).filter(|k| *k != 0.).ok_or("--gain is a number that is not 0")?,
    };
    let want = |flag: &str, unit: &str| -> Result<Option<f64>, String> { a.one(flag)?.map(|s| calc::plain(s, unit).map_err(|e| format!("{flag}: {e}"))).transpose() };
    let (pm_min, gm_min) = (want("--pm-min", "deg")?, want("--gm-min", "db")?);
    let l = Loop { top, bottom, gain };
    let poles = l.closed(gain)?;
    let state = stable(&poles);
    let open = roots(&l.bottom)?;
    let zeros = roots(&l.top)?;
    let corners: Vec<f64> = open.iter().chain(&zeros).chain(&poles).flat_map(|r| [r.size(), r.1.abs()]).filter(|w| *w > 1e-9).collect();
    let low = 1e-3 * corners.iter().copied().reduce(f64::min).unwrap_or(1.);
    let high = 1e3 * corners.iter().copied().reduce(f64::max).unwrap_or(1.);
    let decades = (high / low).log10();
    if !(decades > 0. && decades <= 24.) {
        return Err("the corner frequencies of this model are too far apart".into());
    }
    let count = (decades * 400.).ceil() as usize;
    let mut grid: Vec<f64> = (0..=count).map(|i| low * 10f64.powf(decades * i as f64 / count as f64)).chain(corners.iter().copied()).collect();
    grid.sort_by(f64::total_cmp);
    grid.dedup();
    let size = |w: f64| l.at(w).size().ln();
    let across = |w: f64| l.at(w).1;
    let (mut phase_margins, mut gain_margins) = (vec![], vec![]);
    for w in grid.windows(2) {
        let (p, q) = (size(w[0]), size(w[1]));
        if p.is_finite() && !q.is_nan() && (p * q < 0. || q == 0. && p != 0.) {
            let at_w = between(&size, w[0], w[1]);
            let h = l.at(at_w);
            if h.size().ln().abs() < 1e-6 {
                let mut pm = 180. + h.1.atan2(h.0) * 180. / PI;
                if pm > 180. {
                    pm -= 360.;
                }
                phase_margins.push((at_w, pm));
            }
        }
        let (p, q) = (across(w[0]), across(w[1]));
        if p * q < 0. || q == 0. && p != 0. {
            let at_w = between(&across, w[0], w[1]);
            let h = l.at(at_w);
            if h.0 < 0. && h.1.abs() <= 1e-6 * h.size() {
                gain_margins.push((at_w, -20. * h.size().log10()));
            }
        }
    }
    // The ends of the frequency axis are not on the grid. At 0 rad/s, and at an infinite frequency when num and den have the
    // same order, the open loop is a real number, and a negative one is a phase crossover.
    let zero = l.top[l.top.len() - 1] / l.bottom[l.bottom.len() - 1] * gain;
    if zero.is_finite() && zero < 0. {
        gain_margins.insert(0, (0., -20. * (-zero).log10()));
    }
    let far = l.top[0] / l.bottom[0] * gain;
    if l.top.len() == l.bottom.len() && far < 0. {
        gain_margins.push((f64::INFINITY, -20. * (-far).log10()));
    }
    let freq = |w: f64| if w.is_infinite() { "infinite frequency".to_string() } else { format!("{} rad/s", num(w)) };
    let mut checks = vec![match state {
        Stable::Yes => Check::new("Closed loop stable", Res::Pass, "every closed-loop pole is left of the imaginary axis"),
        Stable::No => Check::new("Closed loop stable", Res::Fail, "a closed-loop pole is right of the imaginary axis"),
        Stable::Edge => Check::new("Closed loop stable", Res::Not, "a closed-loop pole is on the imaginary axis, as far as the numbers can show"),
    }];
    let mut margin = |name: &str, found: Option<(f64, f64, f64)>, limit: Option<f64>, unit: &str| {
        let Some(limit) = limit else { return };
        checks.push(match found {
            _ if state != Stable::Yes => Check::new(name, Res::Not, "the margins of a loop that is not stable say nothing"),
            None => Check::new(name, Res::Not, "there is no crossover, so there is no margin to compare"),
            Some((w, signed, value)) => Check::new(name, if value + 1e-9 < limit { Res::Fail } else { Res::Pass }, format!("{} {unit} at {}", num(signed), freq(w))).numbers(value, limit, value - limit, unit),
        });
    };
    let worst_pm = phase_margins.iter().map(|m| (m.0, m.1, m.1)).min_by(|a, b| a.2.total_cmp(&b.2));
    let worst_gm = gain_margins.iter().map(|m| (m.0, m.1, m.1.abs())).min_by(|a, b| a.2.total_cmp(&b.2));
    margin("Phase margin", worst_pm, pm_min, "deg");
    margin("Gain margin", worst_gm, gm_min, "dB");
    let mut notes = vec![format!("Closed-loop poles: {}", poles.iter().map(pole_words).collect::<Vec<_>>().join(", "))];
    for (w, pm) in &phase_margins {
        notes.push(format!("Gain crossover at {} rad/s: phase margin {} deg", num(*w), num(*pm)));
    }
    for (w, gm) in &gain_margins {
        notes.push(format!("Phase crossover at {}: gain margin {} dB", freq(*w), num(*gm)));
    }
    if phase_margins.is_empty() {
        notes.push("No gain crossover: the open loop does not reach 0 dB anywhere, or stays on it".into());
    }
    if gain_margins.is_empty() {
        notes.push("No phase crossover: the phase does not cross -180 deg".into());
    }
    let mut locus = vec![];
    for k in a.one("--locus")?.unwrap_or("").split_whitespace() {
        let k = calc::number(k).ok_or_else(|| format!("--locus: \"{k}\" is not a number"))?;
        let p = l.closed(k)?;
        notes.push(format!("Gain {}: poles {}", num(k), p.iter().map(pole_words).collect::<Vec<_>>().join(", ")));
        locus.push(json!({"gain": k, "poles": p.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(), "stable": stable(&p) == Stable::Yes}));
    }
    let bode: Vec<(f64, f64, f64)> = grid.iter().map(|&w| { let h = l.at(w); (w, 20. * h.size().log10(), h.1.atan2(h.0) * 180. / PI) }).collect();
    if let Some(out) = a.one("--out")? {
        let mut text = String::from("frequency (rad/s),gain (dB),phase (deg)\n");
        for b in bode.iter().filter(|b| b.1.is_finite()) {
            text += &format!("{},{},{}\n", b.0, b.1, b.2);
        }
        fresh(out, &text)?;
    }
    if let Some(page) = a.one("--page")? {
        let mut path = vec![];
        for i in 0..=300 {
            if let Ok(p) = l.closed(gain * 10f64.powf(-3. + i as f64 / 50.)) {
                path.extend(p.iter().map(|p| (p.0, p.1)));
            }
        }
        let size_line: Vec<(f64, f64)> = bode.iter().map(|b| (b.0.log10(), b.1)).collect();
        let phase_line: Vec<(f64, f64)> = bode.iter().map(|b| (b.0.log10(), b.2)).collect();
        let text = format!(
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Model</title><style>body{{font:14px system-ui,sans-serif;margin:30px}}svg{{border:1px solid #ccc}}</style></head><body><h1>Model</h1><p>{}</p>{}{}{}</body></html>\n",
            notes.join("<br>"),
            plot("Bode: gain in dB against log10 of rad/s", &[(size_line, "#2B7FF5", true)]),
            plot("Bode: phase in degrees against log10 of rad/s", &[(phase_line, "#2B7FF5", true)]),
            plot("Root locus, 0.001 to 1000 times the gain: black open-loop poles, red poles at the gain", &[(path, "#2B7FF5", false), (open.iter().map(|p| (p.0, p.1)).collect(), "#000000", false), (poles.iter().map(|p| (p.0, p.1)).collect(), "#cf2e48", false)]),
        );
        fresh(page, &text)?;
    }
    let extra = json!({
        "poles": poles.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(),
        "stable": state == Stable::Yes,
        "phase_margins": phase_margins.iter().map(|m| json!({"rad_s": m.0, "deg": m.1})).collect::<Vec<_>>(),
        "gain_margins": gain_margins.iter().map(|m| json!({"rad_s": m.0, "db": m.1})).collect::<Vec<_>>(),
        "locus": locus,
    });
    Ok(calc::show("Model of the loop", &notes, &checks, extra, a.has("--json")))
}
