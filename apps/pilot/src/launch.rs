//! The flight of a rocket out of its altimeter's log: launch, burnout, the top, the parachutes, the way down and the
//! landing, and the same numbers of a simulation beside them.
//!
//! All of it comes from the curve of the height, and from the accelerometer where there is one. What the computer says
//! that it did is kept apart from what the rocket did: an output that fired is no parachute that opened.

use crate::altimeter::{HEIGHT, PUSH, STACK, UP};
use crate::flight::{Event, Fact, Flight, Grade, Look, Span, View, clock};
use crate::log::{FlightLog, Message, ReadError, Series};

pub const CAUTION: &str = "Do not use this for safety decisions. It shows what an altimeter recorded, and an altimeter can be wrong. Whether a rocket may fly again is for the people at the range to decide, with the rocket in front of them.";

const G: f64 = 9.80665;

/// A part of the way down.
#[derive(Debug, Clone, PartialEq)]
pub struct Down {
    pub from: f64,
    pub to: f64,
    /// Metres a second, down is positive.
    pub rate: f64,
    pub name: &'static str,
}

/// Times are seconds of the log, heights are metres above the pad.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ascent {
    pub launch: f64,
    /// The log has the moment of the launch, and did not begin in the air.
    pub launch_seen: bool,
    pub burnout: Option<f64>,
    pub top: f64,
    pub top_at: f64,
    pub fastest: Option<(f64, f64)>,
    /// The speed is the computer's own column, and not worked out from the height here.
    pub own_speed: bool,
    /// Without gravity, m/s². Only from an accelerometer.
    pub hardest: Option<(f64, f64)>,
    /// When the computer says it fired the drogue and the main.
    pub drogue: Option<f64>,
    pub main: Option<f64>,
    pub downs: Vec<Down>,
    /// The second part of the way down was found in the curve, and not said by the computer.
    pub found: bool,
    pub landing: Option<f64>,
    pub landing_speed: Option<f64>,
    /// Where the log ends.
    pub last: f64,
    pub ground: f64,
}

fn between(s: &Series, a: f64, b: f64) -> (&[f64], &[f64]) {
    let (i, j) = (s.t.partition_point(|t| *t < a), s.t.partition_point(|t| *t <= b));
    let j = j.max(i);
    (&s.t[i..j], &s.v[i..j])
}

fn median(v: &[f64]) -> Option<f64> {
    let mut v: Vec<f64> = v.iter().copied().filter(|v| v.is_finite()).collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// How fast it changes between two moments: the straight line that fits best.
fn slope(s: &Series, a: f64, b: f64) -> Option<f64> {
    let (t, v) = between(s, a, b);
    let n = t.len() as f64;
    if t.len() < 2 || t[t.len() - 1] - t[0] < (b - a) * 0.3 {
        return None;
    }
    let (mt, mv) = (t.iter().sum::<f64>() / n, v.iter().sum::<f64>() / n);
    let (top, low) = t.iter().zip(v).fold((0., 0.), |(x, y), (t, v)| (x + (t - mt) * (v - mv), y + (t - mt) * (t - mt)));
    (low > 0.).then(|| top / low)
}

/// Without its blanks. A table with a plain name for its time keeps them as NaN, and the reader of altimeters leaves them out: both
/// have to tell the same flight. Who gives a verdict on it asks [`crate::usable::lacks`] too.
pub(crate) fn measured(s: &Series) -> Series {
    let (t, v) = s.t.iter().zip(&s.v).filter(|(_, v)| v.is_finite()).map(|(t, v)| (*t, *v)).unzip();
    Series { t, v }
}

/// Without single jumps, such as the pressure of an ejection charge.
fn calm(s: &Series) -> Series {
    Series { t: s.t.clone(), v: s.t.iter().zip(&s.v).map(|(t, v)| { let w = between(s, t - 0.13, t + 0.13).1; if w.len() < 3 { *v } else { median(w).unwrap_or(*v) } }).collect() }
}

/// The speed out of the height, over half a second, or longer when the log has few points.
fn climb(h: &Series) -> Series {
    let mut out = Series::default();
    for t in &h.t {
        let v = [0.25, 0.5, 1., 2.].into_iter().find_map(|w| if between(h, t - w, t + w).0.len() >= 4 { slope(h, t - w, t + w) } else { None });
        if let Some(v) = v {
            out.t.push(*t);
            out.v.push(v);
        }
    }
    out
}

fn most(s: &Series, a: f64, b: f64) -> Option<(f64, f64)> {
    let (t, v) = between(s, a, b);
    t.iter().zip(v).filter(|(_, v)| v.is_finite()).max_by(|a, b| a.1.total_cmp(b.1)).map(|(t, v)| (*v, *t))
}

/// Where the way down bends, when two straight lines fit it much better than one and the second is the slower one.
fn bend(h: &Series, a: f64, b: f64) -> Option<f64> {
    let (t, v) = between(h, a, b);
    let step = (t.len() / 300).max(1);
    let p: Vec<(f64, f64)> = t.iter().zip(v).step_by(step).map(|(t, v)| (*t, *v)).collect();
    if p.len() < 12 || b - a < 5. {
        return None;
    }
    let miss = |p: &[(f64, f64)]| {
        let n = p.len() as f64;
        let (mt, mv) = (p.iter().map(|p| p.0).sum::<f64>() / n, p.iter().map(|p| p.1).sum::<f64>() / n);
        let (tv, tt, vv) = p.iter().fold((0., 0., 0.), |s, p| (s.0 + (p.0 - mt) * (p.1 - mv), s.1 + (p.0 - mt).powi(2), s.2 + (p.1 - mv).powi(2)));
        let k = if tt > 0. { tv / tt } else { 0. };
        ((vv - k * tv).max(0.), k)
    };
    let (all, _) = miss(&p);
    let best = (4..p.len() - 4).filter(|i| p[*i].0 - a >= 2. && b - p[*i].0 >= 2.).map(|i| { let (x, y) = (miss(&p[..i]), miss(&p[i..])); (x.0 + y.0, i, x.1, y.1) }).min_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 < all * 0.15 && best.2 < best.3 * 1.5 && best.3 < 0.).then(|| p[best.1].0)
}

/// The signals of this log that the way up and down comes from: the height, the acceleration, and the columns that say when an
/// output fired. The speed column gives the highest speed and the burnout only, so who shows these adds [`UP`].
pub(crate) fn read_by_ascent(log: &FlightLog) -> Vec<String> {
    let fired = ["apo fired", "main fired", "drogue", "main"];
    log.signals.keys().filter(|k| [HEIGHT, PUSH].contains(&k.as_str()) || fired.contains(&crate::altimeter::split_name(k).0.as_str())).cloned().collect()
}

/// Reads a flight out of the log. `None` when nothing in it goes up like a rocket.
pub fn ascent(log: &FlightLog) -> Option<Ascent> {
    let h = log.signals.get(HEIGHT).map(measured).filter(|s| s.len() > 5)?;
    let (begin, end) = (*h.t.first()?, *h.t.last()?);
    let h = calm(&h);
    let climb = climb(&h);
    // A table can count from the sea. The altimeters count from the pad themselves.
    let pad = log.info.get("heights").is_some_and(|s| s == "pad");
    let mut ground = if pad { 0. } else { median(&h.v[..h.v.len().min(5)])? };
    let up = h.t.iter().zip(&h.v).find(|(t, v)| **v > ground + 5. && slope(&h, **t - 0.6, **t + 0.6).is_some_and(|s| s > 8.)).map(|(t, _)| *t)?;
    // Back from there to where it stood. An accelerometer knows it best.
    let push = log.signals.get(PUSH).filter(|s| s.len() > 5).map(|s| if pad { s.clone() } else { net(s, begin, up) });
    let still = match &push {
        Some(a) => { let (t, v) = between(a, begin, up); t.iter().zip(v).rev().find(|(_, v)| **v < 5.).map(|(t, _)| *t) }
        None => None,
    };
    let still = still.or_else(|| { let (t, v) = between(&h, begin, up); t.iter().zip(v).rev().find(|(_, v)| **v < ground + 1.).map(|(t, _)| *t) });
    // A simulation begins with the launch.
    let sim = is_simulation(log) && h.v[0].abs() < 2.;
    let still = if sim { Some(begin) } else { still };
    let launch = still.unwrap_or(begin);
    // Where the log begins it can already be on its way.
    let seen = sim || still.is_some() && slope(&h, begin, begin + 0.3).is_none_or(|s| s < 5.);
    if !pad && seen {
        ground = median(between(&h, begin, launch).1).unwrap_or(ground);
    }
    let (top, top_at) = most(&h, launch, end)?;
    let mut a = Ascent { launch, launch_seen: seen, top: top - ground, top_at, last: h.v.last()? - ground, ground, ..Ascent::default() };
    let own = log.signals.get(UP).filter(|s| between(s, launch, top_at).0.len() > 3);
    a.own_speed = own.is_some();
    a.fastest = most(own.unwrap_or(&climb), launch, top_at).filter(|f| f.0 > 0.);
    if let Some(p) = &push {
        a.hardest = most(p, launch, top_at).filter(|p| p.0 > 0.);
        // The push has ended when drag and weight win, and stay so.
        if let Some((_, from)) = a.hardest {
            let (t, v) = between(p, from, top_at);
            a.burnout = t.iter().zip(v).find(|(t, v)| **v < 0. && between(p, **t, **t + 0.15).1.iter().all(|v| *v < 0.)).map(|(t, _)| *t);
        }
    }
    a.burnout = a.burnout.or(a.fastest.map(|f| f.1)).filter(|t| *t > launch && *t < top_at);

    let said = |words: &[&str]| log.messages.iter().find(|m| m.t >= launch && words.contains(&m.text.as_str())).map(|m| m.t);
    a.drogue = said(&["Drogue output fired", "State: drogue"]);
    a.main = said(&["Main output fired", "State: main"]);

    // Down: it lies where the height does not change any more.
    let floor = median(between(&h, end - 1.5, end).1)?;
    let rests = slope(&h, end - 2., end).is_some_and(|s| s.abs() < 1.) && end - top_at > 3. && floor - ground < a.top * 0.5;
    if rests {
        a.landing = h.t.iter().zip(&h.v).find(|(t, v)| **t > top_at && **v <= floor + (a.top * 0.005).clamp(1., 3.)).map(|(t, _)| *t);
    }
    // A simulation stops when it touches the ground.
    if is_simulation(log) && a.landing.is_none() && a.last.abs() < 2. {
        a.landing = Some(end);
    }
    let down = a.landing.unwrap_or(end);
    let split = match a.main.filter(|m| *m > top_at + 1.5 && *m < down - 1.) {
        Some(m) => Some(m),
        None => bend(&h, top_at + 1., down).inspect(|_| a.found = true),
    };
    let first = if split.is_some() || a.drogue.is_some() && a.main.is_none() { "drogue" } else { "way down" };
    for (from, to, name) in match split { Some(m) => vec![(top_at, m, first), (m, down, "main")], None => vec![(top_at, down, first)] } {
        let long = to - from;
        // Just after something opened, the speed is still that of before.
        if let Some(s) = slope(&h, from + (long * 0.25).min(3.), to - (long * 0.05).min(0.5)).filter(|s| long > 1. && *s < 0.) {
            a.downs.push(Down { from, to, rate: -s, name });
        }
    }
    if a.landing.is_some() {
        a.landing_speed = slope(&h, (down - 4.).max(top_at), down - 0.2).map(|s| (-s).max(0.));
    }
    Some(a)
}

/// The acceleration of a plain table without gravity. One that feels 1 g while it stands has gravity in it. AltOS and
/// the simulations leave it out themselves.
fn net(s: &Series, from: f64, to: f64) -> Series {
    let (_, v) = between(s, from, to);
    let rest = median(&v[..v.len().min(20)]).unwrap_or(0.);
    let off = if (0.85 * G..1.15 * G).contains(&rest) { G } else { 0. };
    Series { t: s.t.clone(), v: s.v.iter().map(|v| v - off).collect() }
}

/// Where [`FlightLog::info`] keeps what the file itself calls the columns that `adopt` gives a new name, and what one of its unit
/// of height is in metres.
pub(crate) const HEIGHT_COLUMN: &str = "column of the height";
const HEIGHT_SIZE: &str = "unit of the height column in meters";
const UP_COLUMN: &str = "column of the speed up";

/// The columns that `adopt` gave a new name, with their own name and the numbers of the file. A limit can ask for "alt_ft".
pub(crate) fn own_columns(log: &FlightLog) -> Vec<(String, Series)> {
    let Some((name, size)) = log.info.get(HEIGHT_COLUMN).zip(log.info.get(HEIGHT_SIZE).and_then(|s| s.parse::<f64>().ok())) else { return vec![] };
    // Times 0.3048 and back again leaves dust behind the last digit of the file.
    let raw = |v: f64| if size == 1. { v } else { (v / size * 1e9).round() / 1e9 };
    let height = log.signals.get(HEIGHT).map(|s| (name.clone(), Series { t: s.t.clone(), v: s.v.iter().map(|v| raw(*v)).collect() }));
    let up = log.info.get(UP_COLUMN).zip(log.signals.get(UP)).map(|(n, s)| (n.clone(), s.clone()));
    height.into_iter().chain(up).collect()
}

/// Who wrote a table that `adopt` takes for a rocket's.
const TABLE: &str = "table of time and altitude";

/// Whether nothing but the names of its columns, or the shape of its curve, makes a rocket's log of it. No known altimeter wrote
/// it, so it can be a drone's.
pub(crate) fn only_a_table(log: &FlightLog) -> bool {
    log.stack == STACK && log.info.get("firmware").is_some_and(|f| f == TABLE || f == crate::altimeter::TABLE)
}

/// Whether it goes up as only a rocket does: it is fastest early on its way up, and it is there within a minute and a half.
fn like_a_rocket(a: &Ascent) -> bool {
    let (up, fast) = (a.top_at - a.launch, a.fastest.map_or(0., |f| f.0));
    fast > 20. && up > 0.5 && up < 90. && a.fastest.is_some_and(|f| f.1 - a.launch < up * 0.6) && fast * up > a.top
}

/// Whether the height in such a table is that of one flight of a rocket and nothing else: it goes up like one, and it stays on
/// the ground before the launch and after the landing. A second flight there would be left out, and nobody would know.
fn one_rocket_flight(log: &FlightLog, a: &Ascent) -> bool {
    let Some(height) = log.signals.get(HEIGHT) else { return false };
    // Out of the height alone: a column that is called speed can be the speed over the ground.
    let mut x = FlightLog { stack: STACK, ..FlightLog::default() };
    x.signals.insert(HEIGHT.into(), height.clone());
    if !ascent(&x).is_some_and(|a| like_a_rocket(&a)) {
        return false;
    }
    let h = calm(&measured(height));
    let flat = |from: f64, to: f64, by: f64| {
        let v = between(&h, from, to).1;
        let low = v.iter().copied().fold(f64::INFINITY, f64::min);
        v.iter().all(|v| *v <= low + by)
    };
    // `ascent` puts the landing where the height is 1 to 3 m above its last one.
    flat(f64::NEG_INFINITY, a.launch, 3.) && a.landing.is_none_or(|t| flat(t, f64::INFINITY, (a.top * 0.005).clamp(1., 3.) + 2.))
}

/// In `info` of a plain table that `adopt` left alone: how high it ends, when it is [`still_up`].
pub(crate) const END_HEIGHT: &str = "height at the end of a table without a landing";

/// How high over the ground a table ends that went up fast and shows no landing. Cut in the push or soon after it, a rocket's is
/// fastest near its end, so it does not look like one. A table that begins on the way up has its ground too high, so it can end
/// below that.
fn still_up(a: &Ascent) -> Option<f64> {
    Some(a.last).filter(|h| a.landing.is_none() && *h > 2.)
}

/// The same for a table with about one row a second or fewer, in which [`ascent`] sees no climb. Here two rows say how fast it went
/// up, so it has to be as fast as a rocket ([`like_a_rocket`]). A table with more rows that ends before its rocket is 5 m up shows
/// no climb there either: it ends at its highest, over 2 m higher than a quarter of a second before.
fn still_up_in_few_rows(log: &FlightLog) -> Option<f64> {
    let h = measured(log.signals.get(HEIGHT)?);
    let (first, last, end) = (*h.v.first()?, *h.v.last()?, *h.t.last()?);
    let few = h.t.windows(2).zip(h.v.windows(2)).any(|(t, v)| t[1] - t[0] > 0.4 && v[1] - v[0] > 20. * (t[1] - t[0]));
    let from = h.t.partition_point(|t| *t < end - 0.25).min(h.t.len().checked_sub(2)?);
    let leaves = end - h.t[from] <= 0.4 && last > h.v[from] + 2. && h.v.iter().all(|v| *v <= last);
    if !few && !leaves {
        return None;
    }
    let (top, top_at) = most(&h, f64::NEG_INFINITY, end)?;
    let from = h.t[h.t.len().saturating_sub(3)].min(end - 2.);
    let landed = slope(&h, from, end).is_some_and(|s| s.abs() < 1.) && end - top_at > 3. && last - first < (top - first) * 0.5;
    Some(last - first).filter(|h| !landed && *h > 2.)
}

/// In `info` of a table that is no rocket's, when it [`begins_up`].
pub(crate) const BEGINS_UP: &str = "a table that begins on the way up";

/// Whether a table begins on the way up: its first height is not 0, and from there it climbs with 20 m/s or more at once. How high it
/// was over the ground is then not known. A table of a simulation begins with the launch, at 0 or with no speed. An altimeter that
/// counts from the pad says the height itself.
fn begins_up(log: &FlightLog) -> bool {
    if is_simulation(log) || log.info.get("heights").is_some_and(|s| s == "pad") {
        return false;
    }
    let Some(h) = log.signals.get(HEIGHT).map(measured) else { return false };
    let (Some(begin), Some(first)) = (h.t.first().copied(), h.v.first().copied()) else { return false };
    // With few rows it is the first second.
    let speed = slope(&h, begin, begin + 0.3).or_else(|| slope(&h, begin, begin + 1.));
    first.abs() > 2. && speed.is_some_and(|s| s >= 20.)
}

/// In `info` of a log that a person calls the launch of a rocket.
const SURE: &str = "a rocket by a person's word";

/// A plain table that goes up as only a rocket does. An aircraft's log stays what it is, unless a person is `sure`.
pub fn adopt(log: &mut FlightLog, sure: bool) {
    if sure {
        log.info.insert(SURE.into(), "yes".into());
    }
    if !log.stack.is_empty() || log.signals.contains_key(HEIGHT) {
        return;
    }
    let Some((name, size, named)) = crate::altimeter::height_in(log) else { return };
    let scaled = |s: &Series, by: f64| Series { t: s.t.clone(), v: s.v.iter().map(|v| v * by).collect() };
    let mut x = FlightLog { stack: STACK, ..FlightLog::default() };
    x.signals.insert(HEIGHT.into(), scaled(&log.signals[&name], size));
    if begins_up(&x) {
        log.info.insert(BEGINS_UP.into(), "yes".into());
    }
    let Some(a) = ascent(&x) else {
        if let Some(h) = still_up_in_few_rows(&x) {
            log.info.insert(END_HEIGHT.into(), h.to_string());
        }
        return;
    };
    if sure || like_a_rocket(&a) {
        log.signals.remove(&name);
        log.signals.extend(x.signals);
        if let Some(s) = log.signals.remove("climb_m_s") {
            log.signals.insert(UP.into(), s);
            log.info.insert(UP_COLUMN.into(), "climb_m_s".into());
        }
        // Where a column had two numbers at one time, its curve has them under the new name too.
        for (own, new) in [(name.as_str(), HEIGHT), ("climb_m_s", UP)] {
            if let Some(t) = log.twice.get(own).cloned() {
                log.twice.insert(new.into(), t);
            }
        }
        log.info.insert(HEIGHT_COLUMN.into(), name.clone());
        log.info.insert(HEIGHT_SIZE.into(), size.to_string());
        if !named {
            log.messages.push(Message { t: 0., level: 5, text: format!("The file gives no unit for {name}. Meters assumed.") });
            // For the eye only. With no unit here, a limit in meters is Not checked.
            log.units.insert(HEIGHT.into(), String::new());
        }
        log.stack = STACK;
        log.info.entry("firmware".into()).or_insert_with(|| TABLE.into());
    } else if let Some(h) = still_up(&a) {
        log.info.insert(END_HEIGHT.into(), h.to_string());
    }
}

/// The flight that Pilot works out for a rocket of OpenRocket, as a log like the one of the altimeter.
pub fn simulated(bytes: &[u8]) -> Result<FlightLog, ReadError> {
    simulated_with(bytes, None)
}

/// The same for one configuration of the design, by its id or its name. None is the default of the file.
fn simulated_with(bytes: &[u8], config: Option<&str>) -> Result<FlightLog, ReadError> {
    let bad = |e: String| ReadError::new("bad_format", e);
    let mut file = crate::rocket::ork::open(bytes).map_err(bad)?;
    if let Some(c) = config {
        file.pick(c).map_err(bad)?;
    }
    let (r, m, l, trip, _) = crate::rocket::fly_file(&file);
    if !m.pushes() {
        return Err(bad(format!("{}: there is no thrust data for the motor of this design.", crate::rocket::fly::NOT_WORKED_OUT)));
    }
    let mut log = FlightLog { stack: STACK, ..FlightLog::default() };
    let (mut h, mut up, mut a) = (Series::default(), Series::default(), Series::default());
    for p in &trip.points {
        if h.t.last().is_some_and(|t| p.t <= *t) {
            continue;
        }
        if let (Some(t), Some(v)) = (up.t.last(), up.v.last()) {
            a.t.push(p.t);
            a.v.push((p.up - v) / (p.t - t));
        }
        for (s, v) in [(&mut h, p.height), (&mut up, p.up)] {
            s.t.push(p.t);
            s.v.push(v);
        }
    }
    for (n, s) in [(HEIGHT, h), (UP, up), (PUSH, a)] {
        log.signals.insert(n.into(), s);
    }
    log.info.insert("heights".into(), "pad".into());
    log.info.insert("firmware".into(), format!("Pilot, a simulation of {} with the motor {}", r.name, m.name));
    log.messages.push(Message { t: 0., level: 5, text: format!("Simulated by Pilot with {:.0} m/s of wind, {:.0} °C and {:.0} m above sea level. Conditions on the day of the launch were different.", l.wind, l.warm, l.ground) });
    if let Some(t) = file.told() {
        log.messages.push(Message { t: 0., level: 5, text: format!("{t} `pilot launch LOG --against ROCKET.ork --config ID` takes a different one.") });
    }
    Ok(log)
}

pub fn is_simulation(log: &FlightLog) -> bool {
    log.info.get("firmware").is_some_and(|f| f.contains("a simulation"))
}

/// A log, or a rocket of OpenRocket that is flown first.
pub fn read_path(path: &std::path::Path) -> Result<FlightLog, ReadError> {
    read_with(path, None)
}

/// The same with a configuration of the rocket, which only a design has.
pub fn read_with(path: &std::path::Path, config: Option<&str>) -> Result<FlightLog, ReadError> {
    let b = quarter_report::read_file(path, crate::LARGEST_FILE).map_err(|e| ReadError::new("read_error", format!("{}: {e}", path.display())))?;
    if config.is_some() && !is_design(path) {
        return Err(ReadError::new("bad_format", "--config belongs to an OpenRocket design (.ork)".to_string()));
    }
    if is_design(path) { simulated_with(&b, config) } else { read_opened(path, &b) }
}

fn is_design(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ork"))
}

/// The same for the bytes of the file at `path`, for a caller that read them already.
pub fn read_opened(path: &std::path::Path, bytes: &[u8]) -> Result<FlightLog, ReadError> {
    if is_design(path) {
        return simulated(bytes);
    }
    crate::log::read_opened(path, bytes, None)
}

/// One number of the flight beside the same one of another.
#[derive(Debug, Clone, PartialEq)]
pub struct Beside {
    pub name: &'static str,
    pub unit: &'static str,
    pub flown: Option<f64>,
    pub other: Option<f64>,
}

impl Beside {
    /// How much more the flight had than the other, in percent of the other.
    pub fn off(&self) -> Option<f64> {
        let (a, b) = (self.flown?, self.other?);
        (b.abs() > 1e-9).then(|| (a - b) / b * 100.)
    }
}

/// Both logs go through the same sums, so that the same thing is held against the same thing.
pub fn beside(a: &Ascent, b: &Ascent) -> Vec<Beside> {
    // Time from a launch that nobody saw is no time.
    let since = |x: &Ascent, t: Option<f64>| t.filter(|_| x.launch_seen).map(|t| t - x.launch);
    let row = |name, unit, f: &dyn Fn(&Ascent) -> Option<f64>| Beside { name, unit, flown: f(a), other: f(b) };
    let rate = |x: &Ascent, n: &str| x.downs.iter().find(|d| d.name == n).map(|d| d.rate);
    let mut v = vec![
        row("Apogee", "m", &|x| Some(x.top)),
        row("Time to apogee", "s", &|x| since(x, Some(x.top_at))),
        row("Max speed", "m/s", &|x| x.fastest.map(|f| f.0)),
        row("Max acceleration", "m/s²", &|x| x.hardest.map(|f| f.0)),
        row("Burnout", "s", &|x| since(x, x.burnout)),
        row("Landing speed", "m/s", &|x| x.landing_speed),
        row("Flight time", "s", &|x| since(x, x.landing)),
    ];
    // With one parachute it does not matter what each of them calls it.
    let one = a.downs.len() < 2 && b.downs.len() < 2;
    let downs = if one { vec![row("Descent rate", "m/s", &|x| x.downs.first().map(|d| d.rate))] } else { vec![row("Descent rate, drogue", "m/s", &|x| rate(x, "drogue")), row("Descent rate, main", "m/s", &|x| rate(x, "main"))] };
    v.splice(5..5, downs);
    v.retain(|r| r.flown.is_some() || r.other.is_some());
    v
}

/// Fills in what a person asks for first.
pub fn tell(f: &mut Flight) {
    let end = f.end();
    f.events = f.log.messages.iter().map(|m| Event { t: m.t, level: m.level, text: m.text.clone() }).collect();
    f.facts = f.log.info.get("firmware").map(|w| Fact { name: "Written by", value: w.clone() }).into_iter().collect();
    f.views = views(&f.log);
    f.not_checked = vec![CAUTION.into()];
    let a = ascent(&f.log);
    f.unclear = only_a_table(&f.log) && !a.as_ref().is_some_and(|a| one_rocket_flight(&f.log, a));
    if f.unclear {
        f.not_checked.push("When the vehicle was airborne: this table does not say what flew, and its altitude is not that of one rocket flight. To check limits on it, select \"Whole log\".".into());
    }
    f.ends_at = match &a {
        Some(a) if f.unclear => still_up(a),
        Some(a) if a.landing.is_none() => Some(a.last),
        Some(_) => None,
        None => still_up_in_few_rows(&f.log),
    };
    f.begins_up = begins_up(&f.log);
    // An apogee counted from a guessed launch would be too low, so an unclear table gets none, unless a person says that it is a launch.
    let sure = f.log.info.contains_key(SURE);
    let Some(a) = a.filter(|_| !f.unclear || sure) else {
        f.facts.push(Fact { name: "Log", value: clock(end) });
        if f.unclear {
            f.not_checked.extend(f.log.messages.iter().filter(|m| m.level == 5).map(|m| m.text.clone()));
        }
        if !f.unclear {
            f.not_checked.push("Flight: no rocket launch found in this log.".into());
        }
        // The height can be in one of these.
        f.not_checked.extend(f.log.topics_not_read(usize::MAX));
        return;
    };
    let mut fact = |name, value: Option<String>| f.facts.extend(value.map(|value| Fact { name, value }));
    let since = |t: f64| if a.launch_seen { format!("{:.1} s after launch", t - a.launch) } else { format!("at {t:.1} s in the log") };
    fact("Apogee", Some(format!("{:.0} m ({:.0} ft), {}", a.top, a.top / 0.3048, since(a.top_at))));
    fact("Max speed", a.fastest.map(|(v, _)| format!("{v:.0} m/s ({:.0} ft/s)", v / 0.3048)));
    fact("Max acceleration", a.hardest.map(|(v, _)| format!("{v:.0} m/s² ({:.1} g)", v / G)));
    fact("Burnout", a.burnout.map(since));
    for (name, what) in [("Descent, drogue", "drogue"), ("Descent, main", "main"), ("Descent rate", "way down")] {
        fact(name, a.downs.iter().find(|d| d.name == what).map(|d| format!("{:.1} m/s ({:.0} ft/s)", d.rate, d.rate / 0.3048)));
    }
    fact("Landing", a.landing.map(|t| format!("{}{}", a.landing_speed.map_or(String::new(), |v| format!("{v:.1} m/s, ")), since(t))));
    fact("Flight time", a.landing.filter(|_| a.launch_seen).map(|t| clock(t - a.launch)));

    let down = a.landing.unwrap_or(end);
    f.air = vec![Span { from: a.launch, to: down, name: "Flight".into() }];
    let mut at = f.log.signals[HEIGHT].t[0];
    let mut step = |to: f64, name: &str| {
        if to > at {
            f.modes.push(Span { from: at, to, name: name.into() });
            at = to;
        }
    };
    step(a.launch, "Pad");
    if let Some(b) = a.burnout {
        step(b, "Boost");
    }
    step(a.top_at, "Coast");
    for d in &a.downs {
        step(d.to, match d.name { "drogue" => "Drogue", "main" => "Main", _ => "Descent" });
    }
    step(down, "Descent");
    step(end, "Landed");

    for (t, text) in [(a.launch_seen.then_some(a.launch), "Launch".to_string()), (a.burnout, "Burnout".into()), (Some(a.top_at), format!("Apogee, {:.0} m", a.top)), (a.landing, "Landing".into())] {
        f.events.extend(t.map(|t| Event { t, level: 6, text: format!("{text}, calculated from the curves") }));
    }
    f.events.sort_by(|a, b| a.t.total_cmp(&b.t));
    look(&a, f);
    f.looks.sort_by_key(|l| l.grade);
}

fn look(a: &Ascent, f: &mut Flight) {
    let h = f.log.signals[HEIGHT].clone();
    let end = f.end();
    let above = |t: f64| h.at(t).map(|v| v - a.ground);
    let mut out: Vec<Look> = vec![];
    let mut not: Vec<String> = vec![];
    let mut say = |grade, title: String, detail: String, at: Option<f64>, signal: &str| out.push(Look { grade, title, detail, at, signals: vec![signal.into()] });

    if a.landing.is_none() {
        if a.last > (a.top * 0.02).max(15.) {
            say(Grade::Watch, format!("The log ends {:.0} m above the pad", a.last), "The log does not show the landing. Possible causes: the memory was full, the radio link was lost, or the power failed.".into(), Some(end), HEIGHT);
        } else {
            say(Grade::Note, "The log ends before the rocket came to rest".into(), "It ends close to the altitude of the pad, so this can be a normal end of the log.".into(), Some(end), HEIGHT);
        }
    }
    if let Some(v) = a.landing_speed.filter(|v| *v > 6.) {
        say(if v > 15. { Grade::Bad } else { Grade::Watch }, format!("Landing speed {v:.1} m/s"), "3 to 6 m/s is usual for small rockets. Above about 6 m/s parts break. Your team may have its own limit.".into(), a.landing, HEIGHT);
    }
    if let Some((t, v)) = a.drogue.and_then(|t| Some((t, slope(&h, t - 0.6, t + 0.1)?))) {
        if v.abs() > 20. {
            say(Grade::Watch, format!("The drogue output fired at {:.0} m/s", v.abs()), format!("{:.1} s {} apogee. A parachute that opens at high speed can tear. Pilot reports more than 20 m/s.", (t - a.top_at).abs(), if t < a.top_at { "before" } else { "after" }), Some(t), HEIGHT);
        }
    }
    if let Some(t) = a.main.filter(|t| *t > a.top_at + 1.5) {
        let at = above(t).map_or(String::new(), |v| format!(" at {v:.0} m above the pad"));
        say(Grade::Note, format!("The main output fired{at}"), "This is what the flight computer recorded. The descent rate after it shows whether the parachute opened.".into(), Some(t), HEIGHT);
        if let (Some(x), Some(y)) = (a.downs.iter().find(|d| d.name == "drogue"), a.downs.iter().find(|d| d.name == "main")) {
            if y.rate > x.rate * 0.8 {
                say(Grade::Bad, "No slower descent after the main output fired".into(), format!("{:.1} m/s before and {:.1} m/s after. The parachute may not have opened.", x.rate, y.rate), Some(t), HEIGHT);
            }
        }
    }
    if a.found {
        if let Some(d) = a.downs.iter().find(|d| d.name == "main") {
            say(Grade::Note, "Descent slowed down".into(), format!("{:.1} m/s from there on. The log gives no reason. Found in the curve, main parachute assumed.", d.rate), Some(d.from), HEIGHT);
        }
    }
    if let Some((v, t)) = a.fastest.filter(|f| f.0 > 240.) {
        say(Grade::Note, format!("{v:.0} m/s is close to or above the speed of sound"), "The barometer is disturbed there. Do not trust altitude and speed at that moment.".into(), Some(t), HEIGHT);
    }
    if !a.launch_seen {
        say(Grade::Note, "The log starts after the launch".into(), "Times since launch are unknown, and the first part of the boost is missing.".into(), Some(h.t[0]), HEIGHT);
    }
    // What the computer wrote above its own table.
    let own = f.log.info.get("apogee").and_then(|v| v.split(['\'', ' ']).next()?.parse::<f64>().ok()).map(|v| v * 0.3048);
    if let Some(v) = own.filter(|v| (v - a.top).abs() > (a.top * 0.02).max(2.)) {
        say(Grade::Watch, format!("The altimeter gives {v:.0} m as apogee, its curve {:.0} m", a.top), "The difference is more than 2 %.".into(), Some(a.top_at), HEIGHT);
    }
    let hole = h.t.windows(2).filter(|w| w[0] >= a.launch && w[1] <= a.landing.unwrap_or(end)).map(|w| (w[1] - w[0], w[0])).max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((long, t)) = hole.filter(|h| h.0 > 1.) {
        say(Grade::Watch, format!("{long:.1} s of the flight are missing"), "This is the longest gap. What happened in it cannot be determined, and the real apogee can be higher than shown.".into(), Some(t), HEIGHT);
    }
    for m in f.log.messages.iter().filter(|m| m.level == 5) {
        not.push(m.text.clone());
    }
    if a.hardest.is_none() {
        not.push("Acceleration: not in this log. Burnout assumed at max speed.".into());
    }
    if !a.own_speed {
        not.push("Speed: calculated from altitude, so it reads slightly low where it changes fast.".into());
    }
    if a.drogue.is_none() && a.main.is_none() {
        not.push("Fired outputs: not in this log.".into());
    }
    f.looks.extend(out);
    f.not_checked.extend(not);
}

fn views(l: &FlightLog) -> Vec<View> {
    [("Altitude", HEIGHT, "altitude", "m"), ("Speed", UP, "up", "m/s"), ("Acceleration", PUSH, "along the rocket", "m/s²"), ("Battery", "battery, V", "voltage", "V")]
        .into_iter()
        .filter(|v| l.signals.get(v.1).is_some_and(|s| s.len() > 1))
        .map(|(name, s, n, u)| View { name, curves: vec![(s.into(), n.into(), u)] })
        .collect()
}
