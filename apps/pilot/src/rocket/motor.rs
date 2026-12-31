//! Motors as they are sold: thrust over time, and how their weight goes. Rocketeers share curves as `.eng` files
//! (RASP); this reads those. No motor file is included in this build. Motors are bought, never made: nothing here says
//! how one is built.

/// The name of the stand-in that is held when there is no curve at all. It has no thrust, so no flight is worked out.
pub const NONE: &str = "none";

#[derive(Debug, Clone, PartialEq)]
pub struct Motor {
    pub name: String,
    pub maker: String,
    /// Metres.
    pub diameter: f64,
    pub length: f64,
    /// The delays it is sold with, in seconds.
    pub delays: Vec<f64>,
    /// Of the propellant, and of all of it before the flight, in kilograms.
    pub propellant: f64,
    pub total: f64,
    /// Seconds and newtons.
    pub curve: Vec<(f64, f64)>,
}

impl Motor {
    pub fn burn(&self) -> f64 {
        self.curve.last().map_or(0., |p| p.0)
    }

    pub fn thrust(&self, t: f64) -> f64 {
        if t < 0. || t > self.burn() {
            return 0.;
        }
        let i = self.curve.partition_point(|p| p.0 < t);
        let (a, b) = (if i == 0 { (0., 0.) } else { self.curve[i - 1] }, self.curve[i.min(self.curve.len() - 1)]);
        if b.0 <= a.0 { b.1 } else { a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0) }
    }

    /// Newton seconds up to this moment.
    pub fn impulse_to(&self, t: f64) -> f64 {
        let mut sum = 0.;
        let mut last = (0., 0.);
        for p in &self.curve {
            // Two points of one moment are a step: it has no width, and the curve goes on behind it.
            if p.0 <= last.0 {
                last = *p;
                continue;
            }
            let end = p.0.min(t);
            if end <= last.0 {
                break;
            }
            sum += (end - last.0) * (last.1 + self.thrust(end)) / 2.;
            last = *p;
        }
        sum
    }

    pub fn impulse(&self) -> f64 {
        self.impulse_to(f64::INFINITY.min(self.burn()))
    }

    pub fn average(&self) -> f64 {
        if self.burn() > 0. { self.impulse() / self.burn() } else { 0. }
    }

    /// The most thrust of the curve, in newtons.
    pub fn peak(&self) -> f64 {
        self.curve.iter().map(|p| p.1).fold(0., f64::max)
    }

    /// Whether there is thrust data to fly with. Without it nothing of a flight is known.
    pub fn pushes(&self) -> bool {
        self.peak() > 0.
    }

    /// The class of the hobby: A is up to 2.5 Ns and each letter has twice the impulse of the one before.
    pub fn class(&self) -> String {
        let i = self.impulse();
        if i <= 1.25 {
            return "1/2A or less".into();
        }
        (0..15u8).find(|n| i <= 2.5 * f64::from(1u32 << n)).map_or_else(|| "beyond O".into(), |n| char::from(b'A' + n).to_string())
    }

    /// What a person asks of a motor, as lines: the size, the delays, the burn, the impulse, the thrust and the weight. A curve
    /// with no thrust, or with an impulse that is no number a motor has, gives no line.
    pub fn told(&self) -> Result<(String, bool), String> {
        let (i, burn) = (self.impulse(), self.burn());
        if !i.is_finite() || !burn.is_finite() || !self.peak().is_finite() {
            return Err(format!("{}: the impulse is not a number that a motor has", self.name));
        }
        if i <= 0. || burn <= 0. {
            return Err(format!("{}: the curve has no thrust in it", self.name));
        }
        let size = format!("{}, {}\n  size: {:.0} mm by {:.0} mm\n", self.name, self.maker, self.diameter * 1e3, self.length * 1e3);
        // A RASP curve ends at zero thrust. One that does not may be cut: the burn, the impulse and the thrust are then not the
        // motor's. A last row at zero is whole without a line end too: its time stands before the thrust.
        let last = self.curve.last().map_or(0., |p| p.1);
        if last != 0. {
            let why = "the curve does not end at zero thrust, as a RASP file does";
            return Ok((format!("{size}  Not checked: burn time, total impulse, class, average thrust and peak thrust: {why}, so the file may be cut.\n"), false));
        }
        let delays = if self.delays.is_empty() { "none".to_string() } else { format!("{} s", self.delays.iter().map(|d| format!("{d}")).collect::<Vec<_>>().join(", ")) };
        Ok((format!(
            "{}, {}\n  size: {:.0} mm by {:.0} mm\n  delays: {delays}\n  burn time: {burn:.1} s\n  total impulse: {i:.1} Ns, class {}\n  average thrust: {:.1} N\n  peak thrust: {:.1} N\n  propellant: {:.0} g of {:.0} g\n",
            self.name, self.maker, self.diameter * 1e3, self.length * 1e3, self.class(), self.average(), self.peak(), self.propellant * 1e3, self.total * 1e3
        ), true))
    }

    /// Its weight at a moment: the propellant goes as the thrust does.
    pub fn mass(&self, t: f64) -> f64 {
        let all = self.impulse();
        self.total - if all > 0. { self.propellant * (self.impulse_to(t.max(0.)) / all).min(1.) } else { 0. }
    }
}

/// A motor whose curve was lost is not left out in silence: the file would look as if it had been read whole.
fn whole(m: Motor) -> Result<Motor, String> {
    if m.curve.len() > 1 { Ok(m) } else { Err(format!("{}: it has no thrust curve, so the file may be cut", m.name)) }
}

/// Reads a RockSim `.rse` file, which is XML: each `engine` with its sizes in millimetres, its masses in grams and
/// the points of its curve. One file can hold several.
pub fn read_rse(text: &str) -> Result<Vec<Motor>, String> {
    use xmltree::{Element, XMLNode};
    fn engines<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
        if e.name == "engine" {
            out.push(e);
        }
        e.children.iter().filter_map(XMLNode::as_element).for_each(|c| engines(c, out));
    }
    if super::ork::too_deep(text.as_bytes()) {
        return Err("it is nested too deep".into());
    }
    let root = Element::parse(text.trim_start_matches('\u{feff}').trim_start().as_bytes()).map_err(|e| format!("it is not a RockSim motor file, or it is cut: {e}"))?;
    let mut all = vec![];
    engines(&root, &mut all);
    let mut out = vec![];
    for e in all {
        let text = |n: &str| e.attributes.get(n).map(|v| v.trim().to_string()).unwrap_or_default();
        let name = text("code");
        let num = |n: &str| text(n).parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{name}: {n} is not a number"));
        let (wide, long, propellant, total) = (num("dia")?, num("len")?, num("propWt")? / 1e3, num("initWt")? / 1e3);
        if name.is_empty() || wide <= 0. || long < 0. || propellant < 0. || total <= 0. || propellant > total {
            return Err(format!("{name}: it has a size or a mass that no motor has"));
        }
        let mut curve: Vec<(f64, f64)> = vec![];
        for p in e.get_child("data").iter().flat_map(|d| d.children.iter().filter_map(XMLNode::as_element)).filter(|p| p.name == "eng-data") {
            let at = |n: &str| p.attributes.get(n).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
            let (Some(t), Some(f)) = (at("t"), at("f")) else { return Err(format!("{name}: a point of its curve is not two numbers")) };
            if t < curve.last().map_or(0., |p| p.0) || f < 0. {
                return Err(format!("{name}: time must increase and thrust cannot be negative"));
            }
            curve.push((t, f));
        }
        let delays = text("delays").split(['-', ',']).filter_map(|d| d.trim().parse().ok()).collect();
        out.push(whole(Motor { name, maker: text("mfg"), diameter: wide / 1e3, length: long / 1e3, delays, propellant, total, curve })?);
    }
    if out.is_empty() { Err("there is no motor in it".into()) } else { Ok(out) }
}

/// A `.rse` file when it begins with a tag, else a `.eng` file.
pub fn read_any(text: &str) -> Result<Vec<Motor>, String> {
    if text.trim_start_matches('\u{feff}').trim_start().starts_with('<') { read_rse(text) } else { read(text) }
}

/// The motors of a file that somebody gives, which can be flown as they are, and why the others of it are left out. A
/// curve that may be cut is left out: flown as it stands it has less impulse than the motor.
pub fn usable(text: &str) -> Result<(Vec<Motor>, Vec<String>), String> {
    let mut all = read_any(text)?;
    let mut out = vec![];
    if let Some(why) = cut_reason(text).filter(|_| !text.trim_start_matches('\u{feff}').trim_start().starts_with('<')) {
        out.extend(all.pop().map(|m| format!("{}: {why}", m.name)));
    }
    let mut good = vec![];
    for m in all {
        match m.told() {
            Ok((_, true)) => good.push(m),
            Ok(_) => out.push(format!("{}: the curve does not end at zero thrust, so it may be cut", m.name)),
            Err(e) => out.push(e),
        }
    }
    if good.is_empty() { Err(out.join(". ")) } else { Ok((good, out)) }
}

/// Reads a `.eng` file: comments, a line about the motor, then time and thrust. One file can hold several.
pub fn read(text: &str) -> Result<Vec<Motor>, String> {
    let mut out: Vec<Motor> = vec![];
    let mut now: Option<Motor> = None;
    for (n, l) in text.lines().enumerate() {
        let l = l.split(';').next().unwrap_or_default().trim();
        if l.is_empty() {
            continue;
        }
        let w: Vec<&str> = l.split_whitespace().collect();
        let numbers: Vec<f64> = w.iter().filter_map(|w| w.parse().ok()).collect();
        if w.len() == 2 && numbers.len() == 2 {
            let m = now.as_mut().ok_or_else(|| format!("line {}: thrust before any motor", n + 1))?;
            if !(numbers[0].is_finite() && numbers[1].is_finite()) || numbers[0] < m.curve.last().map_or(0., |p| p.0) || numbers[1] < 0. {
                return Err(format!("line {}: time must increase and thrust cannot be negative", n + 1));
            }
            m.curve.push((numbers[0], numbers[1]));
            if numbers[1] == 0. && m.curve.len() > 1 {
                out.extend(now.take());
            }
        } else if w.len() >= 7 {
            out.extend(now.take().map(whole).transpose()?);
            let num = |i: usize| w[i].parse::<f64>().map_err(|_| format!("line {}: {} is not a number", n + 1, w[i]));
            let (wide, long, propellant, total) = (num(1)?, num(2)?, num(4)?, num(5)?);
            // With more propellant than motor it would weigh less than nothing at burnout, and fly too high.
            if ![wide, long, propellant, total].iter().all(|v| v.is_finite()) || wide <= 0. || long < 0. || propellant < 0. || total <= 0. || propellant > total {
                return Err(format!("line {}: {} has a size or a mass that no motor has ({propellant} kg of propellant in {total} kg)", n + 1, w[0]));
            }
            now = Some(Motor { name: w[0].into(), maker: w[6..].join(" "), diameter: wide / 1e3, length: long / 1e3, delays: w[3].split(['-', ',']).filter_map(|d| d.parse().ok()).collect(), propellant, total, curve: vec![] });
        } else {
            return Err(format!("line {}: {l} is neither a motor nor a point of its curve", n + 1));
        }
    }
    out.extend(now.map(whole).transpose()?);
    if out.is_empty() { Err("there is no motor in it".into()) } else { Ok(out) }
}

/// Whether a file of curves ends inside its last row: no line end behind it, so its last number may be cut (0.448 would read as 0,
/// and a curve cut so would end at zero thrust, and look whole).
pub fn cut_reason(text: &str) -> Option<String> {
    if text.is_empty() || text.ends_with('\n') {
        return None;
    }
    let last = text.lines().last()?.split(';').next().unwrap_or_default().trim();
    let w: Vec<&str> = last.split_whitespace().collect();
    (w.len() == 2 && w.iter().all(|x| x.parse::<f64>().is_ok())).then(|| "the file ends inside its last row, with no line end, so its last number may be cut".to_string())
}

/// What `pilot motor` tells of every motor of a file, and whether it is vouched for. The last motor of a file that may be cut
/// at its end is not.
pub fn told_all(text: &str) -> Result<Vec<(String, bool)>, String> {
    let all = read_any(text)?;
    let may = cut_reason(text).filter(|_| !text.trim_start_matches('\u{feff}').trim_start().starts_with('<'));
    let n = all.len();
    all.iter().enumerate().map(|(i, m)| {
        let (t, ok) = m.told().map_err(|e| e.to_string())?;
        match (&may, i + 1 == n) {
            (Some(why), true) if ok => Ok((format!("{}, {}\n  size: {:.0} mm by {:.0} mm\n  Not checked: burn time, total impulse, class, average thrust and peak thrust: {why}.\n", m.name, m.maker, m.diameter * 1e3, m.length * 1e3), false)),
            _ => Ok((t, ok)),
        }
    }).collect()
}

/// No motor file is included in this build, so the list is empty.
pub fn known() -> Vec<Motor> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn a_curve_is_read_and_a_broken_one_is_refused() {
        let m = &read("; a comment\nX1 18 70 3-5 0.01 0.02 Me & Co\n 0.1 10\n 0.5 10\n 0.6 0\n").unwrap()[0];
        assert_eq!((m.maker.as_str(), m.delays.as_slice(), m.burn()), ("Me & Co", &[3., 5.][..], 0.6));
        assert!((m.impulse() - (0.5 + 4. + 0.5)).abs() < 1e-9 && m.thrust(0.05) == 5. && m.thrust(0.7) == 0.);
        assert!(read("0.1 10").is_err() && read("X 1 2 3").is_err() && read("").is_err());
        assert!(read("X1 18 70 3 0.01 0.02 Me\n0.5 1\n0.4 1\n").is_err());
        for masses in ["0.02 0.01", "nan 0.02", "0.01 inf", "-0.01 0.02", "0 0"] {
            let e = read(&format!("X1 18 70 3 {masses} Me\n 0.1 10\n 0.6 0\n")).unwrap_err();
            assert!(e.contains("line 1") && e.contains("no motor has"), "{masses}: {e}");
        }
    }

    #[test]
    fn a_step_or_a_start_at_zero_does_not_end_the_sum() {
        // Trapezoids by hand: 0.1 * 10 / 2 + 0.4 * 10 + 0.5 * 5 + 0.1 * 5 / 2 = 0.5 + 4 + 2.5 + 0.25 = 7.25 Ns.
        // The thrust steps down at 0.5 s: two points of one moment, which the reader takes.
        let step = &read("X1 18 70 3 0.01 0.02 Me\n0.1 10\n0.5 10\n0.5 5\n1.0 5\n1.1 0\n").unwrap()[0];
        assert!((step.impulse() - 7.25).abs() < 1e-9, "{} Ns", step.impulse());
        assert!((step.average() - 7.25 / 1.1).abs() < 1e-9);
        // Up to the step it gave 4.5 of 7.25 Ns, so that share of the 10 g of propellant is gone.
        assert!((step.mass(0.5) - (0.02 - 0.01 * 4.5 / 7.25)).abs() < 1e-12, "{}", step.mass(0.5));
        // A curve whose first point is the start itself: 0.1 * 10 / 2 + 0.4 * 10 + 0.1 * 10 / 2 = 5 Ns.
        let zero = &read("X2 18 70 3 0.01 0.02 Me\n0 0\n0.1 10\n0.5 10\n0.6 0\n").unwrap()[0];
        assert!((zero.impulse() - 5.).abs() < 1e-9, "{} Ns", zero.impulse());
        assert!((zero.mass(0.6) - 0.01).abs() < 1e-12, "burnt out, it weighs what is left: {}", zero.mass(0.6));
    }
}
