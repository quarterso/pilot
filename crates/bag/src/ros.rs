//! Messages of ROS. Their description stands in the file as text: the fields of the message, then those of every kind
//! that it uses. It is turned into a layout once, and then each message is read along it.

use std::collections::HashMap;
use std::rc::Rc;

use crate::Sink;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Plain {
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}

impl Plain {
    fn size(self) -> usize {
        match self { Plain::Bool | Plain::I8 | Plain::U8 => 1, Plain::I16 | Plain::U16 => 2, Plain::I32 | Plain::U32 | Plain::F32 => 4, _ => 8 }
    }

    fn value(self, b: &[u8], little: bool) -> f64 {
        let mut a = [0u8; 8];
        let n = self.size();
        for i in 0..n {
            a[i] = b[if little { i } else { n - 1 - i }];
        }
        let u = u64::from_le_bytes(a);
        match self {
            Plain::Bool | Plain::U8 | Plain::U16 | Plain::U32 | Plain::U64 => u as f64,
            Plain::I8 => f64::from(u as u8 as i8),
            Plain::I16 => f64::from(u as u16 as i16),
            Plain::I32 => f64::from(u as u32 as i32),
            Plain::I64 => u as i64 as f64,
            Plain::F32 => f64::from(f32::from_bits(u as u32)),
            Plain::F64 => f64::from_bits(u),
        }
    }
}

#[derive(Debug, Clone)]
enum Kind {
    Plain(Plain),
    Text,
    Wide,
    /// Seconds and nanoseconds, told as one number.
    Time { signed: bool },
    Group(Rc<Vec<Field>>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Many {
    One,
    Fixed(usize),
    /// Its number stands before it.
    Open,
}

#[derive(Debug)]
struct Field {
    name: String,
    kind: Kind,
    many: Many,
}

pub struct Layout {
    all: Rc<Vec<Field>>,
    two: bool,
    /// The places of the channels in the order in which they are met, so that names are looked up only once.
    slots: HashMap<(usize, usize), usize>,
    /// A JointState: its lists are told apart by the names of the joints, which are kept for the topic in [`Sink::joints`].
    joint_state: bool,
    /// The bytes that the fields take. A description of a few bytes for each field gives many times its own length.
    size: usize,
}

/// Longer lists are pictures and clouds of points, and no channels.
const SHOWN: usize = 32;

impl Layout {
    pub fn new(name: &str, text: &str, two: bool) -> Result<Layout, String> {
        let mut parts: HashMap<String, String> = HashMap::new();
        let mut now = short(name);
        for l in text.lines() {
            if l.len() > 20 && l.bytes().all(|b| b == b'=') {
                continue;
            }
            if let Some(n) = l.strip_prefix("MSG: ") {
                now = short(n.trim());
                // One without fields has no line after this one, and is known all the same.
                parts.entry(now.clone()).or_default();
                continue;
            }
            let part = parts.entry(now.clone()).or_default();
            part.push_str(l);
            part.push('\n');
        }
        // The message that is empty on purpose. Any other empty description is one that the recorder did not know.
        if short(name) == "std_msgs/Empty" {
            parts.entry(short(name)).or_default();
        }
        let mut built = HashMap::new();
        let all = group(&short(name), &parts, two, 0, &mut built)?;
        let size = built.values().flatten().flat_map(|g| g.iter()).map(|f| size_of::<Field>() + f.name.len()).sum();
        let joint_state = short(name) == "sensor_msgs/JointState";
        Ok(Layout { all, two, slots: HashMap::new(), joint_state, size })
    }

    /// The bytes that it takes, with the places of the channels that were met so far.
    pub fn size(&self) -> usize {
        self.size + self.slots.len() * size_of::<((usize, usize), usize)>()
    }

    pub fn read(&mut self, data: &[u8], topic: &str, to: &mut Sink) -> bool {
        let Some(mut r) = Reading::new(data, self.two) else { return false };
        let mut path = topic.to_string();
        let all = self.all.clone();
        if self.joint_state
            && let Some(named) = r.names(&all)
        {
            // Without a name for each, or with one that stands twice, the place in the list is all there is.
            let clear = named.iter().enumerate().all(|(i, n)| !n.is_empty() && !named[..i].contains(n)) && named.len() <= SHOWN;
            if clear {
                // A recorder that writes new names in each message would fill the memory with them, so they count.
                let known = to.joints.entry(topic.to_string()).or_default();
                let new: Vec<String> = named.iter().filter(|n| !known.contains(n)).cloned().collect();
                let room = new.is_empty() || to.room(new.iter().map(|n| n.len() + size_of::<String>()).sum());
                let known = to.joints.entry(topic.to_string()).or_default();
                if room {
                    known.extend(new);
                }
                r.places = named.iter().filter_map(|n| known.iter().position(|k| k == n)).collect();
            }
        }
        r.group(&all, &mut path, &mut Some((to, &mut self.slots))).is_some()
    }

    /// The level, the sender and the words of a line of the log.
    pub fn line(&self, data: &[u8]) -> Option<(u8, String, String)> {
        let mut r = Reading::new(data, self.two)?;
        let (mut level, mut who, mut text) = (20, String::new(), String::new());
        for f in self.all.iter() {
            match (&f.kind, f.name.as_str()) {
                (Kind::Plain(p), "level") => {
                    let v = r.plain(*p)? as u32;
                    // ROS 1 has 1, 2, 4, 8, 16 for what ROS 2 calls 10 to 50.
                    level = if self.two { v as u8 } else { (v.max(1).ilog2() as u8 + 1) * 10 };
                }
                (Kind::Text, "name") => who = r.text()?,
                (Kind::Text, "msg") => text = r.text()?,
                _ => r.field(f, &mut String::new(), &mut None)?,
            }
        }
        (!text.is_empty()).then_some((level, who, text))
    }
}

/// "nav_msgs/msg/Odometry" and "nav_msgs/Odometry" are the same.
fn short(n: &str) -> String {
    n.replace("/msg/", "/")
}

/// Each kind is built once and shared, in `built`: 40 kinds that each hold the next one twice were 2^40 layouts (audit:
/// a message definition of about 1 KB expands without end).
fn group(name: &str, parts: &HashMap<String, String>, two: bool, deep: usize, built: &mut HashMap<String, Option<Rc<Vec<Field>>>>) -> Result<Rc<Vec<Field>>, String> {
    if deep > 40 {
        return Err(format!("{name} holds itself"));
    }
    match built.get(name) {
        Some(Some(done)) => return Ok(done.clone()),
        // It is being built just now, further up.
        Some(None) => return Err(format!("{name} holds itself")),
        None => built.insert(name.to_string(), None),
    };
    let text = parts.get(name).ok_or_else(|| format!("the file does not say how {name} is built"))?;
    let package = name.rsplit_once('/').map_or("", |x| x.0);
    let mut out = vec![];
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("").trim();
        let Some((kind, rest)) = l.split_once(char::is_whitespace) else { continue };
        let rest = rest.trim();
        let field = rest.split(|c: char| c.is_whitespace() || c == '=').next().unwrap_or("");
        // A constant is a name with a value, and not in the message.
        if rest[field.len()..].trim_start().starts_with('=') || field.is_empty() {
            continue;
        }
        let (kind, many) = match kind.strip_suffix(']').and_then(|k| k.rsplit_once('[')) {
            Some((k, n)) => (k, n.parse().map_or(Many::Open, Many::Fixed)),
            None => (kind, Many::One),
        };
        let kind = kind.split("<=").next().unwrap_or(kind);
        let plain = |p| Kind::Plain(p);
        let kind = match kind {
            "bool" | "boolean" => plain(Plain::Bool),
            "int8" => plain(Plain::I8),
            "byte" if !two => plain(Plain::I8),
            "uint8" | "byte" | "char" | "octet" => plain(Plain::U8),
            "int16" | "short" => plain(Plain::I16),
            "uint16" => plain(Plain::U16),
            "int32" | "long" => plain(Plain::I32),
            "uint32" => plain(Plain::U32),
            "int64" => plain(Plain::I64),
            "uint64" => plain(Plain::U64),
            "float32" | "float" => plain(Plain::F32),
            "float64" | "double" => plain(Plain::F64),
            "string" => Kind::Text,
            "wstring" => Kind::Wide,
            "time" => Kind::Time { signed: false },
            "duration" => Kind::Time { signed: true },
            k => {
                let k = short(k);
                let full = if k.contains('/') { k } else if k == "Header" { "std_msgs/Header".into() } else { format!("{package}/{k}") };
                if matches!(full.as_str(), "builtin_interfaces/Time" | "builtin_interfaces/Duration") { Kind::Time { signed: true } } else { Kind::Group(group(&full, parts, two, deep + 1, built)?) }
            }
        };
        out.push(Field { name: field.into(), kind, many });
    }
    let out = Rc::new(out);
    built.insert(name.to_string(), Some(out.clone()));
    Ok(out)
}

type To<'a> = Option<(&'a mut Sink, &'a mut HashMap<(usize, usize), usize>)>;

/// Something of the message is in no channel, and whoever compares two recordings has to know.
fn passed(to: &mut To) {
    if let Some((sink, _)) = to {
        sink.passed = true;
    }
}

struct Reading<'a> {
    b: &'a [u8],
    at: usize,
    little: bool,
    /// ROS 2 puts each number at a place that its size divides.
    two: bool,
    /// How many numbers were met, to know their channel again.
    n: usize,
    /// How many fields and items of lists were gone through. A kind with nothing in it takes no byte, so a list of
    /// 10^12 of them, or kinds that double 40 times down to an empty one, never run out of the message.
    steps: usize,
    /// For the lists of a JointState: the place of each joint of this message by its name. Empty for all else.
    places: Vec<usize>,
}

/// More steps than this no message takes: the largest are pictures and clouds, which are skipped in one.
const MOST_STEPS: usize = 2_000_000;

impl<'a> Reading<'a> {
    fn new(data: &'a [u8], two: bool) -> Option<Reading<'a>> {
        if !two {
            return Some(Reading { b: data, at: 0, little: true, two, n: 0, steps: 0, places: vec![] });
        }
        Some(Reading { little: data.get(1)? & 1 == 1, b: data.get(4..)?, at: 0, two, n: 0, steps: 0, places: vec![] })
    }

    /// The names of a JointState, read ahead: the message is read again from its start after this.
    fn names(&mut self, all: &[Field]) -> Option<Vec<String>> {
        let at = self.at;
        let mut out = None;
        for f in all {
            if f.name == "name" && matches!((&f.kind, &f.many), (Kind::Text, Many::Open)) {
                self.align(4);
                out = self.count().filter(|n| *n <= SHOWN).and_then(|n| (0..n).map(|_| { self.align(4); self.text() }).collect());
                break;
            }
            if self.field(f, &mut String::new(), &mut None).is_none() {
                break;
            }
        }
        (self.at, self.n) = (at, 0);
        out
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn align(&mut self, n: usize) {
        if self.two {
            self.at = self.at.next_multiple_of(n);
        }
    }

    fn plain(&mut self, p: Plain) -> Option<f64> {
        self.align(p.size());
        let little = self.little;
        self.take(p.size()).map(|b| p.value(b, little))
    }

    fn count(&mut self) -> Option<usize> {
        self.plain(Plain::U32).map(|n| n as usize)
    }

    fn text(&mut self) -> Option<String> {
        let n = self.count()?;
        let b = self.take(n)?;
        Some(String::from_utf8_lossy(b.strip_suffix(&[0]).unwrap_or(b)).into_owned())
    }

    fn group(&mut self, all: &[Field], path: &mut String, to: &mut To) -> Option<()> {
        // A message without fields still has one byte in ROS 2.
        if all.is_empty() && self.two {
            self.take(1)?;
        }
        all.iter().try_for_each(|f| self.field(f, path, to))
    }

    fn step(&mut self) -> Option<()> {
        self.steps += 1;
        (self.steps <= MOST_STEPS).then_some(())
    }

    fn field(&mut self, f: &Field, path: &mut String, to: &mut To) -> Option<()> {
        self.step()?;
        let was = path.len();
        path.push('.');
        path.push_str(&f.name);
        let n = match f.many {
            Many::One => {
                self.one(&f.kind, path, to, true)?;
                path.truncate(was);
                return Some(());
            }
            Many::Fixed(n) => n,
            Many::Open => self.count()?,
        };
        if n > SHOWN {
            passed(to);
        }
        match (&f.kind, n > SHOWN) {
            (_, _) if n == 0 => {}
            (Kind::Plain(p), true) => {
                self.align(p.size());
                self.take(n.checked_mul(p.size())?)?;
            }
            (_, many) => {
                let inside = path.len();
                for i in 0..n {
                    self.step()?;
                    let place = if n == self.places.len() { self.places[i] } else { i };
                    path.push_str(&format!("[{place}]"));
                    self.one(&f.kind, path, to, !many)?;
                    path.truncate(inside);
                }
            }
        }
        path.truncate(was);
        Some(())
    }

    fn one(&mut self, k: &Kind, path: &mut String, to: &mut To, shown: bool) -> Option<()> {
        let v = match k {
            Kind::Plain(p) => self.plain(*p)?,
            Kind::Time { signed } => {
                let s = self.plain(if *signed { Plain::I32 } else { Plain::U32 })?;
                s + self.plain(if *signed && !self.two { Plain::I32 } else { Plain::U32 })? * 1e-9
            }
            Kind::Text => {
                let n = self.count()?;
                // ROS 2 ends a text with a zero, also an empty one.
                if self.take(n)?.iter().any(|b| *b != 0) {
                    passed(to);
                }
                return Some(());
            }
            Kind::Wide => {
                let n = self.count()?;
                if self.take(n.checked_mul(2)?)?.iter().any(|b| *b != 0) {
                    passed(to);
                }
                return Some(());
            }
            Kind::Group(g) => return if shown { self.group(g, path, to) } else { self.group(g, path, &mut None) },
        };
        if let Some((sink, slots)) = to.as_mut().filter(|_| shown) {
            // Lists of changing length move the others along, so the length of the name is a part of the key.
            let s = *slots.entry((self.n, path.len())).or_insert_with(|| sink.slot(path));
            // The same number of numbers can still be another one: then its name is asked for.
            let s = if sink.channels.get(s).is_none_or(|c| c.name == *path) { s } else { sink.slot(path) };
            sink.put(s, v);
        }
        self.n += 1;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audit of 16 December. Each of these ran for ever, or until the memory was gone.
    #[test]
    fn kinds_that_double_and_lists_of_nothing_end() {
        let mut to = Sink::default();
        let rule = "================================================================================\n";
        // 40 kinds, each with two fields of the next one, the last with a number: built once each.
        let mut text = "a0 x\na0 y\n".to_string();
        for i in 0..40 {
            text += &format!("{rule}MSG: p/a{i}\n{}", if i == 39 { "uint8 n\n".to_string() } else { format!("a{} x\na{} y\n", i + 1, i + 1) });
        }
        let mut l = Layout::new("p/Top", &text, false).expect("each kind is built once");
        // A message of four bytes is not such a message, and reading it ends.
        assert!(!l.read(&[1, 2, 3, 4], "/t", &mut to));
        // The same down to a kind with nothing in it: no byte is taken, and it ends all the same.
        let mut l = Layout::new("p/Top", &text.replace("uint8 n\n", ""), false).unwrap();
        assert!(!l.read(&[1, 2, 3, 4], "/t", &mut to));
        // A list of 10^12 of a kind with nothing in it.
        let mut l = Layout::new("p/Top", &format!("p/E[999999999999] x\nuint8 n\n{rule}MSG: p/E\n"), false).unwrap();
        assert!(!l.read(&[7], "/t", &mut to));
        // A kind that holds itself is still refused.
        assert!(Layout::new("p/Top", &format!("p/S s\n{rule}MSG: p/S\np/S s\n"), false).is_err());
        assert!(Layout::new("p/Top", &format!("p/S s\n{rule}MSG: p/S\np/S a\np/S b\n"), false).is_err());
    }

    #[test]
    fn a_joint_keeps_its_place_whatever_the_order_of_the_message() {
        let text = "string[] name\nfloat64[] position\nfloat64[] velocity\nfloat64[] effort\n";
        // Two joints and no speeds or efforts, as ROS 2 writes them: each text and number at a place that its size divides.
        let message = |names: [&str; 2], at: [f64; 2]| {
            let mut b = 2u32.to_le_bytes().to_vec();
            for n in names {
                b.resize(b.len().next_multiple_of(4), 0);
                b.extend((n.len() as u32 + 1).to_le_bytes());
                b.extend(n.as_bytes());
                b.push(0);
            }
            b.resize(b.len().next_multiple_of(4), 0);
            b.extend(2u32.to_le_bytes());
            b.resize(b.len().next_multiple_of(8), 0);
            at.iter().for_each(|v| b.extend(v.to_le_bytes()));
            b.extend([0; 8]);
            [&[0, 1, 0, 0][..], &b].concat()
        };
        let mut to = Sink::default();
        let mut l = Layout::new("sensor_msgs/msg/JointState", text, true).unwrap();
        assert!(l.read(&message(["elbow", "wrist"], [1., 2.]), "/j", &mut to));
        assert!(l.read(&message(["wrist", "elbow"], [20., 10.]), "/j", &mut to));
        // Another node writes the same topic with a joint of its own.
        assert!(l.read(&message(["grip", "elbow"], [300., 100.]), "/j", &mut to));
        let of = |n: &str| to.channels.iter().find(|c| c.name == n).map(|c| c.v.clone());
        assert_eq!(of("/j.position[0]"), Some(vec![1., 10., 100.]));
        assert_eq!(of("/j.position[1]"), Some(vec![2., 20.]));
        assert_eq!(of("/j.position[2]"), Some(vec![300.]));
        assert_eq!(to.joints_of("/j").as_deref(), Some("[0] elbow, [1] wrist, [2] grip"));
        // The same name twice says nothing: the place in the list is all there is.
        let mut l = Layout::new("sensor_msgs/msg/JointState", text, true).unwrap();
        assert!(l.read(&message(["a", "a"], [1., 2.]), "/k", &mut to));
        assert!(to.channels.iter().any(|c| c.name == "/k.position[1]" && c.v == [2.]));
    }

    #[test]
    fn a_message_without_fields_is_read() {
        let mut to = Sink::default();
        // By itself: in ROS 2 it is one byte behind the head, and nothing in ROS 1.
        assert!(Layout::new("std_msgs/msg/Empty", "", true).unwrap().read(&[0, 1, 0, 0, 0], "/e", &mut to));
        assert!(Layout::new("std_msgs/Empty", "", false).unwrap().read(&[], "/e", &mut to));
        // Inside of another one, and the last in the description.
        let text = "std_msgs/Empty go\nuint8 n\n================================================================================\nMSG: std_msgs/Empty";
        assert!(Layout::new("a_msgs/msg/Go", text, true).unwrap().read(&[0, 1, 0, 0, 0, 7], "/g", &mut to));
        assert_eq!((to.channels.len(), to.channels[0].name.as_str(), to.channels[0].v[0]), (1, "/g.n", 7.));
        // Any other kind without a description is one that nobody described.
        assert!(Layout::new("a_msgs/msg/Other", "", true).is_err());
    }
}
