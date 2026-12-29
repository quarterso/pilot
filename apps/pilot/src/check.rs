//! Lists to go through before a flight. A list is a Markdown file with boxes, so it can be changed by anybody and Git
//! shows what changed in it. Each run is kept as a record of its own: what was ticked, by whom, what was measured, and
//! what was left out and why.

use quarter_units::typed::{number, two_ways};

/// What an item wants.
#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    Tick,
    /// A number, with the least and the most it may be, and its unit.
    Number { least: Option<f64>, most: Option<f64>, unit: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub text: String,
    pub want: Want,
    /// Without this one the list is not done.
    pub must: bool,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum State {
    #[default]
    Open,
    Done,
    Measured(f64),
    /// Left out, and why.
    Left(String),
    /// Looked at, and not good: what was found.
    Bad(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Part {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct List {
    pub title: String,
    pub about: String,
    pub parts: Vec<Part>,
}

/// What a list comes to.
#[derive(Debug, Clone, PartialEq)]
pub struct Sum {
    pub done: usize,
    pub all: usize,
    /// What stands against it: items that must be done and are not, and everything that was found to be bad.
    pub against: Vec<String>,
}

/// The lists that come with Pilot.
pub const LISTS: &[(&str, &str)] = &[("Multirotor", include_str!("../data/lists/multirotor.check")), ("Aircraft", include_str!("../data/lists/plane.check")), ("Small rocket", include_str!("../data/lists/rocket.check")), ("Test card", include_str!("../data/lists/testcard.check"))];

/// The title and one line about each of them, for the first page.
pub const ABOUT: &[(&str, &str)] = &[
    ("Preflight checklist: multirotor", "Battery, propellers, failsafe, wind limit."),
    ("Preflight checklist: aircraft", "CG, control directions, battery, failsafe."),
    ("Prelaunch checklist: small rocket", "Motor, stability, parachute, wind limit."),
    ("Test card", "One question, the limits of the flight, and who may stop it."),
];

/// "Battery >= 4.1 V", "Wind <= 8 m/s", "Mass 2.4..2.6 kg".
fn want(text: &str) -> Result<(String, Want), String> {
    let two = std::cell::Cell::new(false);
    let plain = |s: &str| { if two_ways(s) { two.set(true) } number(s) };
    let number = |s: &str| { let s = s.trim(); let n = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))).unwrap_or(s.len()); plain(&s[..n]).map(|v| (v, s[n..].trim().to_string())) };
    let sure = |w: (String, Want)| if two.get() { Err(format!("\"{text}\": write the number without a comma, because it can be read in two ways")) } else { Ok(w) };
    for (sign, least) in [(">=", true), ("≥", true), ("<=", false), ("≤", false)] {
        if let Some((a, b)) = text.split_once(sign) {
            if let Some((v, unit)) = number(b) {
                return sure((a.trim().into(), Want::Number { least: least.then_some(v), most: (!least).then_some(v), unit }));
            }
        }
    }
    if let Some((a, b)) = text.split_once("..") {
        let (head, low) = a.rsplit_once(' ').unwrap_or(("", a));
        if let (Some(l), Some((m, unit))) = (plain(low), number(b)) {
            if !head.is_empty() && l <= m {
                return sure((head.trim().into(), Want::Number { least: Some(l), most: Some(m), unit }));
            }
            if !head.is_empty() {
                return Err(format!("\"{text}\": the smaller number comes first, as in {} {}..{}", head.trim(), say(m), say(l)));
            }
        }
    }
    // "<" and ">" alone would be a box to tick, which passes with no number at all.
    for sign in ['<', '>'] {
        if let Some((_, b)) = text.split_once(sign) {
            if number(b).is_some() {
                return Err(format!("\"{text}\": write {sign}= with the number. A limit that is not read would be a box to tick"));
            }
        }
    }
    sure((text.trim().into(), Want::Tick))
}

/// Eight digits that count are enough for anything that is measured at a field.
fn say(v: f64) -> String {
    format!("{}", (v * 1e6).round() / 1e6)
}

impl Item {
    /// Whether it is settled in the way that it wants.
    pub fn good(&self) -> bool {
        match (&self.state, &self.want) {
            (State::Done, Want::Tick) => true,
            (State::Measured(v), Want::Number { least, most, .. }) => v.is_finite() && least.map_or(true, |l| *v >= l) && most.map_or(true, |m| *v <= m),
            _ => false,
        }
    }

    /// "≥ 4.1 V"
    pub fn limit(&self) -> String {
        match &self.want {
            Want::Tick => String::new(),
            Want::Number { least: Some(l), most: Some(m), unit } => format!("{} to {} {unit}", say(*l), say(*m)),
            Want::Number { least: Some(l), unit, .. } => format!("≥ {} {unit}", say(*l)),
            Want::Number { most: Some(m), unit, .. } => format!("≤ {} {unit}", say(*m)),
            Want::Number { unit, .. } => unit.clone(),
        }.trim().to_string()
    }
}

impl List {
    pub fn read(text: &str) -> Result<List, String> {
        let mut l = List::default();
        for line in text.lines() {
            let t = line.trim();
            if let Some(h) = t.strip_prefix("## ") {
                l.parts.push(Part { name: h.trim().into(), items: vec![] });
            } else if let Some(h) = t.strip_prefix("# ") {
                l.title = h.trim().into();
            } else if let Some(i) = ["- [ ]", "- [x]", "- [X]", "* [ ]", "- []"].iter().find_map(|p| t.strip_prefix(p)) {
                let i = i.trim();
                let (must, i) = match i.strip_prefix('!') { Some(r) => (true, r.trim()), None => (false, i) };
                if i.is_empty() {
                    continue;
                }
                if l.parts.is_empty() {
                    l.parts.push(Part::default());
                }
                let (text, want) = want(i)?;
                l.parts.last_mut().expect("there is one").items.push(Item { text, want, must, state: State::Open });
            } else if !t.is_empty() && l.parts.is_empty() {
                l.about = format!("{} {t}", l.about).trim().into();
            }
        }
        l.parts.retain(|p| !p.items.is_empty());
        if l.parts.is_empty() {
            return Err("it has no line that starts with \"- [ ]\"".into());
        }
        Ok(l)
    }

    pub fn sum(&self) -> Sum {
        let all: Vec<&Item> = self.parts.iter().flat_map(|p| &p.items).collect();
        // A list that marks no item with "!" says nothing of what may be left out: then every item is needed.
        let none_marked = !all.iter().any(|i| i.must);
        let against = all.iter().filter_map(|i| match &i.state {
            State::Bad(why) => Some(if why.is_empty() { i.text.clone() } else { format!("{}: {why}", i.text) }),
            State::Measured(v) if !i.good() => Some(format!("{} is {}, limit {}", i.text, say(*v), i.limit())),
            State::Left(why) if i.must || none_marked => Some(format!("{} not done{}", i.text, if why.is_empty() { String::new() } else { format!(": {why}") })),
            State::Open if i.must || none_marked => Some(format!("{} not checked", i.text)),
            // Ticked where a number was asked for: nothing was measured.
            _ if (i.must || none_marked) && !i.good() => Some(format!("{} not measured", i.text)),
            _ => None,
        }).collect();
        Sum { done: all.iter().filter(|i| i.good()).count(), all: all.len(), against }
    }

    /// The first one that nobody looked at yet.
    pub fn next(&self) -> Option<(usize, usize)> {
        self.parts.iter().enumerate().find_map(|(p, x)| x.items.iter().position(|i| i.state == State::Open).map(|i| (p, i)))
    }

    /// The record of one run, to keep beside the log of the flight.
    pub fn record(&self, who: &str, craft: &str, when: &str) -> String {
        let s = self.sum();
        let mut o = format!("# {}\n\n- Vehicle: {}\n- Checked by: {}\n- Date: {when}\n- Done: {} of {}\n", self.title, if craft.is_empty() { "not given" } else { craft }, if who.is_empty() { "not given" } else { who }, s.done, s.all);
        if s.against.is_empty() {
            o += "- All required items are done.\n";
        } else {
            o += "\n**Not met:**\n";
            s.against.iter().for_each(|a| o += &format!("- {a}\n"));
        }
        for p in &self.parts {
            o += &format!("\n## {}\n", if p.name.is_empty() { "Items" } else { &p.name });
            for i in &p.items {
                let limit = i.limit();
                let what = match &i.state {
                    State::Open => "  (not checked)".into(),
                    State::Done => String::new(),
                    State::Measured(v) => format!(": **{}**", say(*v)),
                    State::Left(w) => format!("  (not done{})", if w.is_empty() { String::new() } else { format!(": {w}") }),
                    State::Bad(w) => format!("  (**failed**{})", if w.is_empty() { String::new() } else { format!(": {w}") }),
                };
                o += &format!("- [{}] {}{}{what}\n", if i.good() { "x" } else { " " }, i.text, if limit.is_empty() { String::new() } else { format!(", {limit}") });
            }
        }
        o + "\nThis record shows what was checked. The decision to fly is for the person who flies.\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_that_come_along_can_be_read() {
        assert_eq!(LISTS.len(), ABOUT.len());
        for (name, text) in LISTS {
            let l = List::read(text).unwrap();
            assert!(l.parts.len() >= 4 && !l.about.is_empty(), "{name}");
            assert!(l.parts.iter().flat_map(|p| &p.items).filter(|i| i.must).count() >= 8, "{name}");
            assert!(l.parts.iter().flat_map(|p| &p.items).any(|i| matches!(i.want, Want::Number { .. })), "{name}");
        }
    }

    #[test]
    fn a_comma_in_a_limit_is_read_or_refused() {
        let limit = |t: &str| List::read(&format!("- [ ] ! {t}\n")).map(|l| l.parts[0].items[0].limit());
        assert_eq!(limit("Battery >= 4,1 V").unwrap(), "≥ 4.1 V");
        assert_eq!(limit("Mass 2,4..2,6 kg").unwrap(), "2.4 to 2.6 kg");
        assert!(limit("Motor <= 10,000 rpm").unwrap_err().contains("without a comma"));
        assert_eq!(limit("Motor <= 10000 rpm").unwrap(), "≤ 10000 rpm");
        // Words with a comma are words.
        assert_eq!(limit("Look at the props, and the arms").unwrap(), "");
    }

    #[test]
    fn a_list_is_gone_through() {
        let mut l = List::read("# Morning\nWords.\n## A\n- [ ] ! Battery >= 4.1 V\n- [ ] Mass 2.4..2.6 kg\n- [x] ! Look <= here\n## Empty\n## B\n- [ ] ! Wind <= 8 m/s\n").unwrap();
        assert_eq!((l.title.as_str(), l.about.as_str(), l.parts.len()), ("Morning", "Words.", 2));
        assert_eq!(l.parts[0].items.iter().map(|i| (i.text.as_str(), i.limit(), i.must)).collect::<Vec<_>>(), [("Battery", "≥ 4.1 V".to_string(), true), ("Mass", "2.4 to 2.6 kg".into(), false), ("Look <= here", String::new(), true)]);
        assert_eq!((l.next(), l.sum().against.len()), (Some((0, 0)), 3));
        l.parts[0].items[0].state = State::Measured(4.05);
        l.parts[0].items[1].state = State::Left("no scale".into());
        l.parts[0].items[2].state = State::Done;
        l.parts[1].items[0].state = State::Bad("gusts".into());
        assert_eq!(l.next(), None);
        let s = l.sum();
        assert_eq!((s.done, s.all), (1, 4));
        assert_eq!(s.against, ["Battery is 4.05, limit ≥ 4.1 V", "Wind: gusts"]);
        l.parts[0].items[0].state = State::Measured(4.1);
        l.parts[1].items[0].state = State::Measured(8.);
        assert!(l.sum().against.is_empty());
        let r = l.record("Morgan", "Quad 2", "2026-12-13 21:00");
        assert!(r.contains("- [x] Battery, ≥ 4.1 V: **4.1**") && r.contains("Mass, 2.4 to 2.6 kg  (not done: no scale)") && r.contains("All required items are done."), "{r}");
        // A tick is no number, and a number is no tick.
        l.parts[0].items[0].state = State::Done;
        assert!(!l.parts[0].items[0].good());
        // A record is a list again.
        assert!(List::read(&r).is_ok());
        assert!(List::read("# only words\n").is_err());
    }

    #[test]
    fn a_list_without_marks_needs_every_item() {
        // A list of one's own, with no "!": nothing ticked is not "all required items are done".
        let mut l = List::read("# Mine\n- [ ] Props tight\n- [ ] Battery >= 4.1 V\n- [ ] Wind check\n").unwrap();
        let s = l.sum();
        assert_eq!((s.done, s.all, s.against.len()), (0, 3, 3), "{:?}", s.against);
        assert!(!l.record("", "", "today").contains("All required items are done."));
        // A tick where a number is wanted is not a measurement, also on a marked item.
        l.parts[0].items[0].state = State::Done;
        l.parts[0].items[1].state = State::Done;
        l.parts[0].items[2].state = State::Done;
        assert_eq!(l.sum().against, ["Battery not measured"]);
        l.parts[0].items[1].state = State::Measured(4.2);
        assert!(l.sum().against.is_empty());
        let mut m = List::read("- [ ] ! Battery >= 4.1 V\n").unwrap();
        m.parts[0].items[0].state = State::Done;
        assert_eq!(m.sum().against, ["Battery not measured"]);
    }

    #[test]
    fn a_limit_that_is_not_read_is_refused_and_not_a_tick() {
        // "<" and ">" and a range the wrong way round would be a box to tick, and pass with no number.
        for t in ["Wind < 8 m/s", "Battery > 4.1 V", "Mass 2.6..2.4 kg"] {
            assert!(List::read(&format!("- [ ] ! {t}\n")).is_err(), "{t}");
        }
        assert!(List::read("- [ ] ! Look at the props <- this one\n").is_ok(), "words with an arrow are words");
    }
}
