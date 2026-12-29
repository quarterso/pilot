//! `pilot loops DESIGN.txt` (row 93): the gains of an autopilot by successive loop closure, inner loop first, each outer loop
//! slower than the one inside it (the method of Beard and McLain, Small Unmanned Aircraft, chapter 6).
//!
//! Roll: phi / aileron = a2 / (s (s + a1)). aileron = kp (phi_c - phi) - kd p. Course: chi / phi = g / (V s), with a PI.
//! Pitch: theta / elevator = a3 / (s^2 + a1 s + a2). elevator = kp (theta_c - theta) - kd q. Altitude: h / theta = V / s, PI.
//! Speed: V / throttle = a2 / (s + a1), PI. kp of an inner loop is the largest deflection over the largest error, so the
//! surface just reaches its limit at that error. The gains of an outer loop are chosen as if the inner one were perfect; then
//! the whole loop, with the inner one in it, is checked by its poles and its phase margin.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::model::{self, Stable, C};
use crate::records::{self, Line};
use serde_json::{json, Value};

pub const HELP: &str = "pilot loops DESIGN.txt --pm-min 45 deg [--json]
  DESIGN.txt, the lines that you need, each once, and last `End: N`:
  `Roll: a1 | a2 | 45 deg | 15 deg | 0.8`  roll / aileron = a2 / (s (s + a1)); largest aileron, roll error at which it is reached, damping
  `Course: 20 m/s | 10 | 1`  ground speed, how many times slower than roll, damping (needs Roll)
  `Pitch: a1 | a2 | a3 | 30 deg | 10 deg | 0.75`  pitch / elevator = a3 / (s^2 + a1 s + a2)
  `Altitude: 16 m/s | 8 | 1`  airspeed, how many times slower than pitch, damping (needs Pitch)
  `Speed: a1 | a2 | 1 rad/s | 1`  airspeed / throttle = a2 / (s + a1) in m/s for full throttle (0 to 1); natural frequency, damping
  a1 is in 1/s, a2 and a3 of roll and pitch in 1/s^2, angles in and out in one unit: take them from `pilot identify` or a model of your aircraft.
  Gives kp, kd and ki of each loop: surface angle for each of roll or pitch angle (kd: for each of angle per second), roll for each of course error, radians of pitch for each meter. Then it checks each whole loop, the inner one included: stable, and its phase margin against --pm-min. A gain that would take away the aircraft's own damping is Not checked. A linear model: servo speed, delay, sensor filters, wind and limits are not in it, so begin in a simulation or with a safety pilot.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;

/// The smallest phase margin of num / den closed with unity feedback, and where. None without a crossover.
fn margin(top: &[f64], bottom: &[f64], poles: &[C]) -> Option<(f64, f64)> {
    let h = |w: f64| model::at(top, C(0., w)).div(model::at(bottom, C(0., w)));
    let size = |w: f64| h(w).size().ln();
    let corner = poles.iter().map(|p| p.size()).fold(0., f64::max);
    if !(corner > 0.) {
        return None;
    }
    let grid: Vec<f64> = (0..=4000).map(|i| corner * 10f64.powf(-5. + f64::from(i) / 500.)).collect();
    let mut worst: Option<(f64, f64)> = None;
    for w in grid.windows(2) {
        let (p, q) = (size(w[0]), size(w[1]));
        if !(p.is_finite() && q.is_finite() && (p > 0.) != (q > 0.)) {
            continue;
        }
        let at = model::between(&size, w[0], w[1]);
        let v = h(at);
        let mut pm = 180. + v.1.atan2(v.0).to_degrees();
        if pm > 180. {
            pm -= 360.;
        }
        if worst.is_none_or(|b| pm < b.1) {
            worst = Some((at, pm));
        }
    }
    worst
}

/// The closed loop of num / den: whether it is stable, and its margin.
fn whole(name: &str, top: &[f64], bottom: &[f64], least: f64, checks: &mut Vec<Check>, notes: &mut Vec<String>) -> Result<Value, String> {
    let mut closed = bottom.to_vec();
    let from = closed.len() - top.len();
    for (i, t) in top.iter().enumerate() {
        closed[from + i] += t;
    }
    let poles = model::roots(&closed)?;
    notes.push(format!("{name}: closed-loop poles {}", poles.iter().map(model::pole_words).collect::<Vec<_>>().join(", ")));
    let state = model::stable(&poles);
    checks.push(match state {
        Stable::Yes => Check::new(&format!("{name} stable"), Res::Pass, "every closed-loop pole is left of the imaginary axis"),
        Stable::No => Check::new(&format!("{name} stable"), Res::Fail, "a closed-loop pole is right of the imaginary axis: choose a larger separation"),
        Stable::Edge => Check::new(&format!("{name} stable"), Res::Not, "a closed-loop pole is on the imaginary axis, as far as the numbers can show"),
    });
    let title = format!("{name} phase margin");
    let found = margin(top, bottom, &poles);
    checks.push(match found {
        _ if state != Stable::Yes => Check::new(&title, Res::Not, "the margin of a loop that is not stable says nothing"),
        None => Check::new(&title, Res::Not, "the open loop has no gain crossover, so there is no margin to compare"),
        Some((w, pm)) => Check::new(&title, if field::under(pm, least) { Res::Fail } else { Res::Pass }, format!("{} deg at {} rad/s, at least {} deg", num(pm), num(w), num(least))).numbers(pm, least, pm - least, "deg"),
    });
    Ok(json!({"poles": poles.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(), "phase_margin_deg": found.map(|f| f.1), "crossover_rad_s": found.map(|f| f.0)}))
}

/// A gain that pushes the wrong way: the aircraft has more damping by itself than was asked for, and the loop takes some of
/// it away. The linear model calls that stable, and an autopilot may not accept such a gain.
fn against(name: &str, gain: f64, effect: f64, checks: &mut Vec<Check>) {
    if gain * effect < 0. {
        checks.push(Check::new(&format!("{name} direction"), Res::Not, format!("the gain {} takes away damping that the aircraft has by itself. Ask for more damping or a faster loop", num(gain))));
    }
}

/// A closed inner loop: gain / (s^2 + b1 s + b0).
struct Inner {
    gain: f64,
    b1: f64,
    b0: f64,
}

impl Inner {
    fn frequency(&self) -> f64 {
        self.b0.sqrt()
    }
}

struct Reader<'a> {
    file: &'a str,
    line: &'a Line,
}

impl Reader<'_> {
    fn bad(&self, e: String) -> String {
        format!("{}: line {}: {e}", self.file, self.line.n)
    }
    fn number(&self, i: usize) -> Result<f64, String> {
        calc::number(&self.line.f[i]).ok_or_else(|| self.bad(format!("\"{}\" is not a number", self.line.f[i])))
    }
    fn above(&self, i: usize, what: &str) -> Result<f64, String> {
        let v = self.number(i)?;
        if v > 0. { Ok(v) } else { Err(self.bad(format!("{what} must be above 0"))) }
    }
    fn not_zero(&self, i: usize, what: &str) -> Result<f64, String> {
        let v = self.number(i)?;
        if v != 0. { Ok(v) } else { Err(self.bad(format!("{what} is 0, so the surface does nothing"))) }
    }
    fn quantity(&self, i: usize, dim: Dim, what: &str) -> Result<f64, String> {
        field::qty(&self.line.f[i], &[dim], what).and_then(|q| field::positive(q, what)).map(|q| q.si).map_err(|e| self.bad(e))
    }
}

/// kp, kd and the closed inner loop of a2 / (s^2 + a1 s + a0) with the deflection limit and the damping wanted.
fn inner(a1: f64, a0: f64, a2: f64, most: f64, error: f64, damping: f64) -> Result<(f64, f64, Inner), String> {
    let kp = most / error * a2.signum();
    let b0 = a0 + a2 * kp;
    if !(b0 > 0.) {
        return Err("this much deflection does not overcome the instability of the aircraft: allow more, or a smaller error".into());
    }
    let b1 = 2. * damping * b0.sqrt();
    Ok((kp, (b1 - a1) / a2, Inner { gain: a2 * kp, b1, b0 }))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--pm-min"], &["--json"])?;
    let file = a.file("loops needs a design file")?;
    let least = calc::plain(a.one("--pm-min")?.ok_or("--pm-min is needed, such as --pm-min 45 deg")?, "deg").map_err(|e| format!("--pm-min: {e}"))?;
    if !(least > 0. && least < 180.) {
        return Err("--pm-min is above 0 and below 180 deg".into());
    }
    let lines = records::load(file, &["roll", "course", "pitch", "altitude", "speed"])?;
    let one = |key: &str, n: usize, shape: &str| -> Result<Option<Reader>, String> {
        let all: Vec<&Line> = lines.iter().filter(|l| l.key == key).collect();
        match all.as_slice() {
            [] => Ok(None),
            [l] => {
                l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
                Ok(Some(Reader { file, line: *l }))
            }
            [_, l, ..] => Err(format!("{file}: line {}: there are two {key} lines", l.n)),
        }
    };
    let (mut checks, mut notes) = (vec![], vec![]);
    let mut out = serde_json::Map::new();
    let mut tell = |name: &str, gains: Value, loop_: Value, words: String, notes: &mut Vec<String>| {
        notes.push(format!("{name}: {words}"));
        out.insert(name.to_lowercase(), json!({"gains": gains, "loop": loop_}));
    };

    let mut roll = None;
    if let Some(r) = one("roll", 5, "Roll: a1 | a2 | 45 deg | 15 deg | 0.8")? {
        let (a1, a2) = (r.number(0)?, r.not_zero(1, "a2")?);
        let (kp, kd, i) = inner(a1, 0., a2, r.quantity(2, Dim::Angle, "the largest aileron")?, r.quantity(3, Dim::Angle, "the roll error")?, r.above(4, "the damping")?).map_err(|e| r.bad(e))?;
        against("Roll kd", kd, a2, &mut checks);
        let l = whole("Roll", &[a2 * kd, a2 * kp], &[1., a1, 0.], least, &mut checks, &mut notes)?;
        tell("Roll", json!({"kp": kp, "kd": kd, "rad_s": i.frequency()}), l, format!("kp {}, kd {} s, natural frequency {} rad/s", num(kp), num(kd), num(i.frequency())), &mut notes);
        roll = Some(i);
    }
    if let Some(r) = one("course", 3, "Course: 20 m/s | 10 | 1")? {
        let i = roll.as_ref().ok_or_else(|| r.bad("Course needs a Roll line".into()))?;
        let (v, slower, damping) = (r.quantity(0, Dim::Speed, "the ground speed")?, r.above(1, "the separation")?, r.above(2, "the damping")?);
        let w = i.frequency() / slower;
        let (kp, ki) = (2. * damping * w * v / G, w * w * v / G);
        let c = i.gain * G / v;
        let l = whole("Course", &[c * kp, c * ki], &[1., i.b1, i.b0, 0., 0.], least, &mut checks, &mut notes)?;
        tell("Course", json!({"kp": kp, "ki": ki, "rad_s": w}), l, format!("kp {}, ki {} 1/s, natural frequency {} rad/s", num(kp), num(ki), num(w)), &mut notes);
    }
    let mut pitch = None;
    if let Some(r) = one("pitch", 6, "Pitch: a1 | a2 | a3 | 30 deg | 10 deg | 0.75")? {
        let (a1, a2, a3) = (r.number(0)?, r.number(1)?, r.not_zero(2, "a3")?);
        let (kp, kd, i) = inner(a1, a2, a3, r.quantity(3, Dim::Angle, "the largest elevator")?, r.quantity(4, Dim::Angle, "the pitch error")?, r.above(5, "the damping")?).map_err(|e| r.bad(e))?;
        let steady = i.gain / i.b0;
        against("Pitch kd", kd, a3, &mut checks);
        let l = whole("Pitch", &[a3 * kd, a3 * kp], &[1., a1, a2], least, &mut checks, &mut notes)?;
        tell("Pitch", json!({"kp": kp, "kd": kd, "rad_s": i.frequency(), "steady_gain": steady}), l, format!("kp {}, kd {} s, natural frequency {} rad/s; it holds {} of the pitch that is asked for", num(kp), num(kd), num(i.frequency()), num(steady)), &mut notes);
        pitch = Some(i);
    }
    if let Some(r) = one("altitude", 3, "Altitude: 16 m/s | 8 | 1")? {
        let i = pitch.as_ref().ok_or_else(|| r.bad("Altitude needs a Pitch line".into()))?;
        let (v, slower, damping) = (r.quantity(0, Dim::Speed, "the airspeed")?, r.above(1, "the separation")?, r.above(2, "the damping")?);
        let (w, steady) = (i.frequency() / slower, i.gain / i.b0);
        let (kp, ki) = (2. * damping * w / (steady * v), w * w / (steady * v));
        let c = i.gain * v;
        let l = whole("Altitude", &[c * kp, c * ki], &[1., i.b1, i.b0, 0., 0.], least, &mut checks, &mut notes)?;
        tell("Altitude", json!({"kp": kp, "ki": ki, "rad_s": w}), l, format!("kp {} rad/m, ki {} rad/(m s), natural frequency {} rad/s", num(kp), num(ki), num(w)), &mut notes);
    }
    if let Some(r) = one("speed", 4, "Speed: a1 | a2 | 1 rad/s | 1")? {
        let (a1, a2) = (r.number(0)?, r.not_zero(1, "a2")?);
        let (w, damping) = (r.quantity(2, Dim::AngVel, "the natural frequency")?, r.above(3, "the damping")?);
        let (kp, ki) = ((2. * damping * w - a1) / a2, w * w / a2);
        against("Speed kp", kp, a2, &mut checks);
        let l = whole("Speed", &[a2 * kp, a2 * ki], &[1., a1, 0.], least, &mut checks, &mut notes)?;
        tell("Speed", json!({"kp": kp, "ki": ki, "rad_s": w}), l, format!("kp {} s/m, ki {} 1/m", num(kp), num(ki)), &mut notes);
    }
    notes.push("A linear model without servos, delay, filters or wind. Try the gains in a simulation first".into());
    Ok(calc::show("Autopilot loops", &notes, &checks, Value::Object(out), a.has("--json")))
}
