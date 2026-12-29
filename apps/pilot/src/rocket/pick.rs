//! Which motors take a rocket to a height. Every motor of every `.eng` file is flown in the rocket as it is; the ones that reach
//! the height are listed with their rod exit speed and best delay, and every other one is named with the reason it was left out.
//! A motor is judged on its own curve: a file with ten motors is ten answers, never one.

use super::fly::{check, fly, Grade, Launch};
use super::motor;
use super::shape::Rocket;

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub file: String,
    pub name: String,
    pub class: String,
    pub impulse: f64,
    /// Metres, with the delay that is sold nearest to the best one.
    pub top: f64,
    pub rod_speed: f64,
    pub lift: f64,
    /// Seconds from burnout to the top.
    pub best_delay: f64,
    /// The delay that is sold nearest to it.
    pub sold: Option<f64>,
    /// What the checks say to look at, and what could not be checked.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub file: String,
    pub name: String,
    pub why: String,
    /// The motor could not be judged at all (a curve that may be cut, a file that is no motor): not the same as "does not reach".
    pub unjudged: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pick {
    pub reach: Vec<Row>,
    pub left: Vec<Left>,
    /// Motors that were looked at, reached or not.
    pub motors: usize,
    /// Reached, but the diameter could not be held against a mount that the file does not give.
    pub no_mount: bool,
}

impl Pick {
    pub fn unjudged(&self) -> usize {
        self.left.iter().filter(|l| l.unjudged).count() + usize::from(self.no_mount && !self.reach.is_empty())
    }

    /// 0 something reaches it and every motor was judged, 1 nothing does, 5 not every motor could be judged.
    pub fn exit(&self) -> i32 {
        if self.unjudged() > 0 { 5 } else if self.reach.is_empty() { 1 } else { 0 }
    }
}

/// The total impulse that ends a class: A is up to 2.5 Ns, and each letter has twice that of the one before.
pub fn class_limit(letter: char) -> Option<f64> {
    letter.is_ascii_uppercase().then(|| 2.5 * 2f64.powi(i32::from(letter as u8 - b'A')))
}

pub fn pick(r: &Rocket, l: &Launch, files: &[(String, Result<String, String>)], height: f64, max_class: Option<char>) -> Pick {
    let mut out = Pick::default();
    // Two stages or side boosters are flown as another rocket, so no height here is its height, with any motor.
    let other = r.not_this_with_any_motor().join(" ");
    // What is wrong with the motor of the design says nothing of the motors that are tried in its place.
    let mut r = r.clone();
    let own: Vec<String> = r.not_this().iter().map(|l| l.to_string()).collect();
    r.left_out.retain(|l| !own.contains(l));
    let r = &r;
    for (file, text) in files {
        let text = match text {
            Ok(t) => t,
            Err(e) => {
                out.left.push(Left { file: file.clone(), name: "the whole file".into(), why: format!("it could not be read: {e}"), unjudged: true });
                continue;
            }
        };
        let all = match motor::read(text) {
            Ok(a) => a,
            Err(e) => {
                out.left.push(Left { file: file.clone(), name: "the whole file".into(), why: format!("it is not a thrust curve: {e}"), unjudged: true });
                continue;
            }
        };
        let may_be_cut = motor::cut_reason(text);
        let n = all.len();
        for (i, m) in all.iter().enumerate() {
            out.motors += 1;
            let left = |why: String, unjudged: bool| Left { file: file.clone(), name: m.name.clone(), why, unjudged };
            if let Some(why) = may_be_cut.as_ref().filter(|_| i + 1 == n) {
                out.left.push(left(format!("not judged: {why}"), true));
                continue;
            }
            if let Err(e) = m.told() {
                out.left.push(left(format!("not judged: {e}"), true));
                continue;
            }
            if m.curve.last().is_some_and(|p| p.1 != 0.) {
                out.left.push(left("not judged: the curve does not end at zero thrust, as a RASP file does, so it may be cut".into(), true));
                continue;
            }
            if !other.is_empty() {
                out.left.push(left(format!("not judged: this rocket cannot be simulated as it is. {other}"), true));
                continue;
            }
            match r.mount {
                Some((front, back, wide)) => {
                    if m.diameter > wide + 5e-4 {
                        out.left.push(left(format!("does not fit: it is {:.0} mm and the motor mount is {:.0} mm", m.diameter * 1e3, wide * 1e3), false));
                        continue;
                    }
                    if m.diameter < wide - 5e-4 {
                        out.left.push(left(format!("does not fit: it is {:.0} mm and the motor mount is {:.0} mm. It would need an adapter, which this does not calculate", m.diameter * 1e3, wide * 1e3), false));
                        continue;
                    }
                    if m.length > back - front + 1e-3 {
                        out.left.push(left(format!("does not fit: it is {:.0} mm long and the motor mount is {:.0} mm", m.length * 1e3, (back - front) * 1e3), false));
                        continue;
                    }
                }
                None => out.no_mount = true,
            }
            if let (Some(c), Some(limit)) = (max_class, max_class.and_then(class_limit)) {
                if m.impulse() > limit * (1. + 1e-9) {
                    out.left.push(left(format!("class {} ({:.1} Ns) is above the largest class that may be used, {c} ({limit:.1} Ns)", m.class(), m.impulse()), false));
                    continue;
                }
            }
            // First without any ejection, so that the top is the motor's own.
            let t = fly(r, m, &Launch { delay: None, ..l.clone() });
            if t.rod_speed <= 0. {
                out.left.push(left("does not leave the rod: its thrust is too low for the weight".into(), false));
                continue;
            }
            if t.top < height {
                out.left.push(left(format!("reaches {:.0} m, which is {:.0} m short of {:.0} m", t.top, height - t.top, height), false));
                continue;
            }
            // Then with the delay that is sold nearest to the best one: that is the flight that a person would fly.
            let sold = m.delays.iter().copied().filter(|d| *d > 0.).min_by(|a, b| (a - t.best_delay).abs().total_cmp(&(b - t.best_delay).abs()));
            let flown = Launch { delay: sold, ..l.clone() };
            let t2 = fly(r, m, &flown);
            if t2.top < height {
                out.left.push(left(format!("reaches {:.0} m with no ejection, but the delay that is sold nearest to the best one ({:.1} s), {:.0} s, ejects early: {:.0} m, {:.0} m short", t.top, t.best_delay, sold.unwrap_or(0.), t2.top, height - t2.top), false));
                continue;
            }
            let checks = check(r, m, &flown, &t2);
            let stops: Vec<&str> = checks.iter().filter(|c| c.grade == Grade::Stop).map(|c| c.title.as_str()).collect();
            if !stops.is_empty() {
                out.left.push(left(format!("reaches {:.0} m, but a check says stop: {}", t2.top, stops.join("; ")), false));
                continue;
            }
            let mut notes: Vec<String> = checks.iter().filter(|c| c.grade == Grade::Look).map(|c| c.title.clone()).collect();
            if sold.is_none() {
                notes.push("it has no delay with an ejection charge".into());
            }
            out.reach.push(Row { file: file.clone(), name: m.name.clone(), class: m.class(), impulse: m.impulse(), top: t2.top, rod_speed: t2.rod_speed, lift: t2.lift, best_delay: t.best_delay, sold, notes });
        }
    }
    out.reach.sort_by(|a, b| a.impulse.total_cmp(&b.impulse).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The words of the command.
pub fn words(r: &Rocket, l: &Launch, height: f64, p: &Pick) -> String {
    let mut s = format!("{}: target {height} m, rod {:.1} m, wind {} m/s\n", r.name, l.rod, l.wind);
    s += &format!("{} of {} motors reach it:\n", p.reach.len(), p.motors);
    for x in &p.reach {
        let sold = x.sold.map_or("none sold".to_string(), |d| format!("{d:.0} s is sold nearest"));
        s += &format!("  {} ({})  class {}, {:.1} Ns  apogee {:.0} m  rod exit {:.1} m/s  best delay {:.1} s ({sold})\n", x.name, x.file, x.class, x.impulse, x.top, x.rod_speed, x.best_delay);
        for n in &x.notes {
            s += &format!("    look: {n}\n");
        }
    }
    if p.no_mount && !p.reach.is_empty() {
        s += "Not checked: the rocket file has no motor mount, so the diameter and the length of these motors were not compared with it.\n";
    }
    if !p.left.is_empty() {
        s += &format!("Not on the list ({}):\n", p.left.len());
        for x in &p.left {
            s += &format!("  {} ({}): {}\n", x.name, x.file, x.why);
        }
    }
    s
}

pub fn json(r: &Rocket, height: f64, p: &Pick) -> serde_json::Value {
    serde_json::json!({
        "rocket": r.name,
        "height_m": height,
        "motors": p.motors,
        "reach": p.reach.iter().map(|x| serde_json::json!({"motor": x.name, "file": x.file, "class": x.class, "impulse_ns": x.impulse, "apogee_m": x.top, "rod_exit_m_s": x.rod_speed, "thrust_to_weight": x.lift, "best_delay_s": x.best_delay, "nearest_sold_delay_s": x.sold, "look": x.notes})).collect::<Vec<_>>(),
        "left_out": p.left.iter().map(|x| serde_json::json!({"motor": x.name, "file": x.file, "why": x.why, "not_judged": x.unjudged})).collect::<Vec<_>>(),
        "not_checked_diameter": p.no_mount,
        "exit": p.exit(),
    })
}
