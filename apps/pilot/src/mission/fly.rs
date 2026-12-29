//! `pilot mission fly FILE` (row 101): a planned mission flown in a simulation before the real flight: item after item, against the
//! wind, with your speeds, and what it needs in time, distance, height and battery.
//!
//! The vehicle here is a point that holds its track and flies at the speeds that were given. It is not the autopilot: no control
//! loop, no acceleration, no failsafe and no setting of the vehicle is in it.

use super::{above_home, crosses, inside, read, Item, Mission, WITH_PLACE};
use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot mission fly FILE --speed 10 m/s --climb 3 m/s --sink 1.5 m/s [--wind \"5 m/s from 270\"] [--home LAT,LON[,HEIGHT]] [--return-height 40 m] [--max-time 15 min] [--max-distance 500 m] [--max-height 120 m] [--battery 90 Wh --power 250 W --reserve 20 %] [--out SIM.csv] [--json]
  fly: flies the mission in a simulation, item after item, with its jumps, holds and changes of speed, and lands. --speed is through the air; with wind the vehicle leans into it to stay on its line. FAIL: a mission that does not end on the ground, wind that it cannot fly against or stand still in, a geofence of the plan that is crossed, or one of your limits. --power is the mean power in flight, from a log or a hover test. --out writes the flight as a table with lat, lon and alt above the home, which opens in Pilot as a log does.
  Without acceleration, so a real flight takes longer. Return is flown as: up to --return-height, straight home, down. A VTOL takeoff and landing are flown as plain ones, and items that are not flown here (loiter with turns or to an altitude, a survey as a complex item, commands that Pilot does not know) are left out; both make the answer Not checked. It is not the software of the autopilot: that needs its own simulator.";

const R: f64 = 6_371_008.8;
const STEP: f64 = 0.2;
const DAY: f64 = 86_400.;

struct Craft {
    /// East, north and up from the home, in m.
    at: [f64; 3],
    t: f64,
    speed: f64,
    climb: f64,
    sink: f64,
    /// Where the air moves to, east and north.
    wind: [f64; 2],
    far: f64,
    high: f64,
    way: f64,
    rows: Vec<(f64, [f64; 3], f64, usize)>,
}

impl Craft {
    fn note(&mut self, item: usize, ground: f64) {
        self.far = self.far.max(self.at[0].hypot(self.at[1]));
        self.high = self.high.max(self.at[2]);
        // Two rows of one moment would be two values at one time.
        if self.rows.last().is_some_and(|r| self.t - r.0 < 1e-3) {
            self.rows.pop();
        }
        self.rows.push((self.t, self.at, ground, item));
    }

    /// The speed over the ground along a direction, leaning into the wind. None when the wind is too strong for it.
    fn over_ground(&self, dir: [f64; 2]) -> Option<f64> {
        let along = self.wind[0] * dir[0] + self.wind[1] * dir[1];
        let across = self.wind[0] * dir[1] - self.wind[1] * dir[0];
        let left = self.speed * self.speed - across * across;
        Some(left.max(0.).sqrt() + along).filter(|v| left > 0. && *v > 0.05)
    }

    /// Whether it can stay over one spot: the wind has to be slower than it flies.
    fn stay(&self, item: usize) -> Result<(), String> {
        let wind = self.wind[0].hypot(self.wind[1]);
        if wind < self.speed { Ok(()) } else { Err(format!("item {item}: it cannot stay over one spot at {} m/s in a wind of {} m/s", num(self.speed), num(wind))) }
    }

    /// Straight to a place, up or down at the same time.
    fn go(&mut self, to: [f64; 3], item: usize) -> Result<(), String> {
        let from = self.at;
        let (e, n, up) = (to[0] - from[0], to[1] - from[1], to[2] - from[2]);
        let long = e.hypot(n);
        let ground = if long > 1e-6 { self.over_ground([e / long, n / long]).ok_or_else(|| format!("item {item}: against this wind it does not get ahead at {} m/s", num(self.speed)))? } else { 0. };
        let flat = if long > 1e-6 { long / ground } else { 0. };
        let rate = if up >= 0. { self.climb } else { self.sink };
        let steep = up.abs() / rate;
        if steep > flat {
            self.stay(item)?;
        }
        let (start, all) = (self.t, flat.max(steep));
        // A place far off, or almost no speed: no battery lasts a day, and each step is a row in memory.
        if !(all <= DAY) {
            return Err(format!("item {item}: the way to it takes {} s, more than a day", num(all)));
        }
        let mut s = STEP;
        while s < all {
            let (k, j) = (if flat > 0. { (s / flat).min(1.) } else { 1. }, if steep > 0. { (s / steep).min(1.) } else { 1. });
            self.t = start + s;
            self.at = [from[0] + e * k, from[1] + n * k, from[2] + up * j];
            self.note(item, if s < flat { ground } else { 0. });
            s += STEP;
        }
        (self.t, self.at) = (start + all, to);
        self.way += long;
        self.note(item, 0.);
        Ok(())
    }

    fn hold(&mut self, seconds: f64, item: usize) -> Result<(), String> {
        if seconds > 0. {
            self.stay(item)?;
        }
        let start = self.t;
        let mut s = STEP;
        while s < seconds {
            self.t = start + s;
            self.note(item, 0.);
            s += STEP;
        }
        self.t = start + seconds;
        self.note(item, 0.);
        Ok(())
    }
}

/// "5 m/s from 270": where the air moves to, east and north.
fn wind(text: &str) -> Result<[f64; 2], String> {
    let bad = || format!("--wind \"{text}\": write it as \"5 m/s from 270\"");
    let (v, d) = text.split_once("from").ok_or_else(bad)?;
    let v = calc::speed(v).map_err(|e| format!("--wind: {e}"))?;
    let d = calc::number(d.trim().trim_end_matches("deg")).filter(|d| (0. ..=360.).contains(d)).ok_or_else(bad)?.to_radians();
    if v < 0. {
        return Err(bad());
    }
    Ok([-v * d.sin(), -v * d.cos()])
}

/// How it ended: on the ground, or why not.
fn fly(m: &Mission, c: &mut Craft, base: f64, flat: &dyn Fn(f64, f64) -> [f64; 2], back: Option<f64>, doubts: &mut Vec<String>) -> Result<(), String> {
    let mut left: Vec<Option<i64>> = m.items.iter().map(|i| if i.command == 177 { i.p[1].map(|v| v as i64) } else { None }).collect();
    let (mut k, mut steps, mut flying) = (0usize, 0usize, false);
    let mut seen = vec![false; m.items.len()];
    c.note(0, 0.);
    while k < m.items.len() {
        steps += 1;
        if steps > 20_000 || c.t > DAY {
            return Err(format!("the mission does not end: it is still at item {} after {} s", k + 1, num(c.t)));
        }
        let it: &Item = &m.items[k];
        let n = k + 1;
        seen[k] = true;
        let high_now = c.at[2];
        let mut doubt = |d: String| if !doubts.contains(&d) { doubts.push(d) };
        // Its height above the home.
        let up = |doubt: &mut dyn FnMut(String)| match it.frame {
            _ if it.no_alt => {
                doubt(format!("item {n}: it has no altitude in the file (null), and was flown at the height before it"));
                high_now
            }
            0 => it.alt - base,
            3 => it.alt,
            10 => {
                doubt("heights above the terrain were flown as heights above the home".into());
                it.alt
            }
            f => {
                doubt(format!("item {n}: the altitude frame {f} is not known"));
                it.alt
            }
        };
        let here = [c.at[0], c.at[1]];
        let place = if it.has_place() { flat(it.lat, it.lon) } else { here };
        if !flying && [16, 17, 19, 82].contains(&it.command) {
            return Err(format!("item {n}: a place to fly to, before any takeoff"));
        }
        match it.command {
            22 | 84 => {
                if it.command == 84 {
                    doubt(format!("item {n}: a VTOL takeoff was flown as a plain one"));
                }
                if it.no_alt {
                    return Err(format!("item {n}: the takeoff has no altitude in the file (null)"));
                }
                let h = up(&mut doubt);
                if h <= 0. {
                    return Err(format!("item {n}: the takeoff goes to {} m above the home", num(h)));
                }
                flying = true;
                c.go([here[0], here[1], h], n)?;
                c.go([place[0], place[1], h], n)?;
            }
            16 | 17 | 19 | 82 => {
                let h = up(&mut doubt);
                if h < 0. {
                    return Err(format!("item {n}: it lies {} m below the home", num(-h)));
                }
                if h == 0. {
                    doubt(format!("item {n}: it lies at the height of the home, so it was flown along the ground"));
                }
                if it.command == 82 {
                    doubt("a spline was flown as straight lines".into());
                }
                c.go([place[0], place[1], h], n)?;
                match it.command {
                    17 => return Err(format!("item {n}: it loiters there without an end")),
                    16 | 19 => c.hold(it.p[0].unwrap_or(0.).clamp(0., DAY), n)?,
                    _ => {}
                }
            }
            21 | 20 | 85 => {
                if it.command == 85 {
                    doubt(format!("item {n}: a VTOL landing was flown as a plain one"));
                }
                if !flying {
                    return Err(format!("item {n}: a landing or a return, before any takeoff"));
                }
                if it.command == 20 {
                    let high = back.ok_or_else(|| format!("item {n} is a return: enter --return-height, as it is set in the vehicle"))?.max(c.at[2]);
                    c.go([here[0], here[1], high], n)?;
                    c.go([0., 0., high], n)?;
                } else {
                    let high = c.at[2];
                    c.go([place[0], place[1], high], n)?;
                }
                // Down to the height of the home, where the ground is taken to be.
                let down = [c.at[0], c.at[1], 0.];
                c.go(down, n)?;
                // A second takeoff, or a jump back to the first one: that part of the mission was not flown.
                let rest: Vec<String> = m.items.iter().enumerate().skip(n).filter(|(j, i)| !seen[*j] && (i.complex() || i.is_nav_place() || [20, 21, 22, 84, 85, 177].contains(&i.command))).map(|(j, _)| (j + 1).to_string()).collect();
                if !rest.is_empty() {
                    doubt(format!("item(s) {} come after the landing at item {n}, and were not flown", rest.join(", ")));
                }
                return Ok(());
            }
            177 => {
                let target = it.p[0].and_then(|v| m.items.iter().position(|o| o.id == Some(v as i64)));
                let Some(to) = target else { return Err(format!("item {n}: it jumps to an item that is not there")) };
                match left[k] {
                    Some(-1) => {
                        k = to;
                        continue;
                    }
                    Some(x) if x > 0 => {
                        left[k] = Some(x - 1);
                        k = to;
                        continue;
                    }
                    None => doubt(format!("item {n}: the jump does not say how often, and it was not flown")),
                    _ => {}
                }
            }
            // Which speed: SPEED_TYPE of MAVLink's common.xml (opened 2026-12-24): 0 air, 1 ground, 2 climb, 3 descent.
            178 => {
                if let Some(v) = it.p[1].filter(|v| *v > 0.) {
                    match it.p[0].map_or(0, |k| k as i64) {
                        0 => c.speed = v,
                        1 => {
                            c.speed = v;
                            doubt(format!("item {n}: a speed over the ground was flown as one through the air"));
                        }
                        2 => c.climb = v,
                        3 => c.sink = v,
                        k => doubt(format!("item {n}: the kind of speed {k} is not known, and it was not changed")),
                    }
                }
            }
            115 | 183 => {}
            _ if it.complex() => doubt(format!("item {n}: a complex item (a survey, a corridor) was not flown")),
            x => doubt(format!("item {n}: the command {x} was not flown")),
        }
        k += 1;
    }
    Err(format!("the mission ends in the air at {} m: it has no landing and no return", num(c.at[2])))
}

pub fn run(a: &Args) -> Result<i32, String> {
    let [_, file] = a.pos.as_slice() else { return Err("mission fly needs one mission file".into()) };
    let m = read(file)?;
    let speed = |k: &str| -> Result<f64, String> { calc::speed(a.one(k)?.ok_or_else(|| format!("{k} is needed, such as {k} 3 m/s"))?).map_err(|e| format!("{k}: {e}")).and_then(|v| if v > 0. { Ok(v) } else { Err(format!("{k} is above 0")) }) };
    let (v, climb, sink) = (speed("--speed")?, speed("--climb")?, speed("--sink")?);
    let air = a.one("--wind")?.map(wind).transpose()?;
    let home = match a.one("--home")? {
        // 0, 0 is what a ground station writes when it has no home.
        None => m.home.filter(|h| h[0] != 0. || h[1] != 0.).ok_or_else(|| format!("{file}: it has no home position. Enter --home LAT,LON"))?,
        Some(t) => {
            let x: Vec<f64> = t.split(',').map(calc::number).collect::<Option<_>>().filter(|x: &Vec<f64>| (2..=3).contains(&x.len()) && x[0].abs() <= 89. && x[1].abs() <= 180.).ok_or("--home is LAT,LON or LAT,LON,HEIGHT above the sea in m")?;
            [x[0], x[1], x.get(2).copied().or(m.home.map(|h| h[2])).unwrap_or(f64::NAN)]
        }
    };
    if home[2].is_nan() && m.items.iter().any(|i| i.frame == 0 && i.is_nav_place()) {
        return Err("the mission has heights above the sea: enter the height of the home too, --home LAT,LON,HEIGHT".into());
    }
    // The takeoff and the places that are flown at a height. A landing goes down to the ground whatever its height says.
    let uses = |frame: i64| m.items.iter().any(|i| i.frame == frame && !i.complex() && !i.no_alt && WITH_PLACE.contains(&i.command) && !matches!(i.command, 21 | 85));
    let length = |k: &str| a.q(k, &[Dim::Length]).and_then(|q| q.map(|q| field::positive(q, k)).transpose());
    let (back, far, high) = (length("--return-height")?, length("--max-distance")?, length("--max-height")?);
    let long = a.q("--max-time", &[Dim::Time])?.map(|q| field::positive(q, "--max-time")).transpose()?;
    let battery = match (a.q("--battery", &[Dim::Energy])?, a.q("--power", &[Dim::Power])?, a.q("--reserve", &[Dim::Ratio])?) {
        (Some(b), Some(p), Some(r)) => Some((field::positive(b, "--battery")?, field::positive(p, "--power")?, r.si)),
        (None, None, None) => None,
        _ => return Err("--battery, --power and --reserve belong together".into()),
    };
    if battery.as_ref().is_some_and(|b| !(0. ..1.).contains(&b.2)) {
        return Err("--reserve is from 0 to less than 100 %".into());
    }
    let cos = home[0].to_radians().cos();
    let flat = move |lat: f64, lon: f64| [((lon - home[1] + 540.).rem_euclid(360.) - 180.).to_radians() * cos * R, (lat - home[0]).to_radians() * R];
    let mut doubts: Vec<String> = vec![];
    if m.cut {
        doubts.push("the last line has no line end, so the file may be cut".into());
    }
    // A ground station that does not know the height of the home writes 0. A height that was typed is known, also 0.
    if home[2] == 0. && uses(0) && a.one("--home")?.is_none_or(|t| t.split(',').count() < 3) {
        doubts.push("the mission does not state the height of its home (0 m), so its heights above sea level were flown as heights above the home. Enter the height of the home too, --home LAT,LON,HEIGHT".into());
    }
    let mut c = Craft { at: [0.; 3], t: 0., speed: v, climb, sink, wind: air.unwrap_or([0.; 2]), far: 0., high: 0., way: 0., rows: vec![] };
    let end = fly(&m, &mut c, home[2], &flat, back.as_ref().map(|q| q.si), &mut doubts);
    let mut checks = vec![match &end {
        Err(why) => Check::new("Mission", Res::Fail, why.clone()),
        Ok(()) => field::make("Mission", false, &doubts, format!("flown to the end: on the ground after {} min, {} m of way", num(c.t / 60.), num(c.way)), None),
    }];
    // The limits hold for all that was flown. Without an end, or with something left out, that is not the whole flight.
    let mut open = doubts.clone();
    if end.is_err() {
        open.push("the mission was not flown to its end".into());
    }
    let mut most = |name: &str, value: f64, limit: Option<&field::Q>| if let Some(q) = limit {
        checks.push(field::make(name, field::over(value, q.si), &open, format!("{}, limit {}", q.show(value), q.show(q.si)), Some((q.user(value), q.user(q.si), q.user(q.si - value), q.unit.as_str()))));
    };
    most("Flight time", c.t, long.as_ref());
    most("Distance from the home", c.far, far.as_ref());
    most("Height above the home", c.high, high.as_ref());
    if let Some((b, p, reserve)) = &battery {
        let (used, may) = (p.si * c.t, b.si * (1. - reserve));
        checks.push(field::make("Battery", field::over(used, may), &open, format!("{} of the {} that leave {} % in reserve", b.show(used), b.show(may), num(reserve * 100.)), Some((b.user(used), b.user(may), b.user(may - used), b.unit.as_str()))));
    }
    // The geofence that the plan carries.
    let fence = m.doc.as_ref().map(|d| &d["geoFence"]);
    let areas = fence.and_then(|f| f["polygons"].as_array()).cloned().unwrap_or_default();
    if fence.and_then(|f| f["circles"].as_array()).is_some_and(|x| !x.is_empty()) {
        checks.push(Check::new("Geofence circles", Res::Not, "circles of a geofence are not read"));
    }
    for (i, area) in areas.iter().enumerate() {
        let name = format!("Geofence {}", i + 1);
        let corners: Option<Vec<(f64, f64)>> = area["polygon"].as_array().and_then(|v| v.iter().map(|p| Some(flat(p[0].as_f64()?, p[1].as_f64()?)).map(|x| (x[0], x[1]))).collect());
        let (Some(poly), Some(keep_in)) = (corners.filter(|p| p.len() >= 3), area["inclusion"].as_bool()) else {
            checks.push(Check::new(&name, Res::Not, "it cannot be read"));
            continue;
        };
        // Also between two rows: a small area can lie between them.
        let bad = c.rows.iter().enumerate().find(|(k, r)| {
            let here = (r.1[0], r.1[1]);
            let before = k.checked_sub(1).map(|j| (c.rows[j].1[0], c.rows[j].1[1]));
            inside(&poly, here) != keep_in || before.is_some_and(|b| (0..poly.len()).any(|i| crosses(b, here, poly[i], poly[(i + 1) % poly.len()])))
        }).map(|x| x.1);
        checks.push(field::make(&name, bad.is_some(), &open, match bad {
            Some(r) => format!("{} at {} s, on the way to item {}", if keep_in { "left" } else { "entered" }, num(r.0), r.3),
            None => "kept".into(),
        }, None));
    }
    let mut notes = vec![format!("{} m/s through the air, {}. A point that holds its track, without acceleration: a real flight takes longer. It is not the software of the autopilot", num(v), if air.is_some() { "with the wind that you gave" } else { "no wind" })];
    if let Some(each) = above_home(&m.items, &(1..=m.items.len()).map(|n| n.to_string()).collect::<Vec<_>>(), home[2]).filter(|_| home[2] != 0. && home[2].is_finite() && uses(0) && (uses(3) || uses(10))) {
        notes.push(format!("the mission has heights above sea level and others. Look at each height: {each}"));
    }
    if let Some(out) = a.one("--out")? {
        let mut s = String::from("time,lat,lon,alt,ground speed (m/s),item\n");
        for (t, at, ground, item) in &c.rows {
            s += &format!("{t:.3},{:.8},{:.8},{:.3},{ground:.3},{item}\n", home[0] + (at[1] / R).to_degrees(), home[1] + (at[0] / R / cos).to_degrees(), at[2]);
        }
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}, a simulated flight"));
    }
    Ok(calc::show("Mission in simulation", &notes, &checks, json!({"seconds": c.t, "way_m": c.way, "farthest_m": c.far, "highest_m": c.high}), a.has("--json")))
}
