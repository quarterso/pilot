//! ArduPilot's log (`.bin`): messages that describe themselves. A message is `A3 95`, its type, and its fields one
//! after the other; a `FMT` message says which fields a type has. Text logs (`.log`) have the same messages as lines.
//!
//! Format: https://ardupilot.org/dev/docs/code-overview-adding-a-new-log-message.html and the `FMT` messages
//! themselves. Signals are named `NAME.Field`, and `NAME_N.Field` for the second and later of a kind.

use std::collections::{BTreeMap, HashMap};

use crate::log::{FlightLog, Gap, Message, ReadError, Series, Setting, Unread};

const HEAD: [u8; 2] = [0xA3, 0x95];
const FMT: u8 = 128;

/// A log begins with the message that describes messages.
pub fn is_dataflash(b: &[u8]) -> bool {
    b.len() > 89 && b[..3] == [HEAD[0], HEAD[1], FMT]
}

struct Kind {
    name: String,
    /// The whole message with its three first bytes.
    len: usize,
    types: Vec<u8>,
    fields: Vec<String>,
    time: Option<usize>,
}

impl Kind {
    /// The field that says which of several sensors or cores this is: the one that the log marks so, or else one with a
    /// usual name. The estimator has its cores in "C".
    fn instance(&self, units: Option<&str>) -> Option<usize> {
        let whole = |n: &usize| !matches!(self.types.get(*n), None | Some(b'f' | b'd' | b'n' | b'N' | b'Z'));
        let core = self.name.starts_with("XK") || self.name.starts_with("NK");
        units.and_then(|u| u.bytes().position(|u| u == b'#')).filter(whole)
            .or_else(|| self.fields.iter().position(|f| matches!(f.as_str(), "I" | "Instance" | "IMU" | "Inst") || core && f == "C").filter(whole))
    }

    fn values(&self, body: &[u8]) -> Vec<Option<Value>> {
        let (mut out, mut at) = (Vec::with_capacity(self.fields.len()), 0);
        for ty in &self.types {
            let Some(part) = size(*ty).and_then(|n| body.get(at..at + n)) else { break };
            out.push(value(*ty, part));
            at += part.len();
        }
        out
    }

    fn at<'a>(&self, values: &'a [Option<Value>], name: &str) -> Option<&'a Value> {
        values.get(self.fields.iter().position(|f| f == name)?)?.as_ref()
    }

    fn number(&self, values: &[Option<Value>], name: &str) -> Option<f64> {
        if let Some(Value::Number(v)) = self.at(values, name) { Some(*v) } else { None }
    }

    fn word(&self, values: &[Option<Value>], name: &str) -> Option<String> {
        if let Some(Value::Text(v)) = self.at(values, name) { Some(v.clone()) } else { None }
    }
}

/// Whether this is what a logger fills the end of its file with: zeros, or FF.
fn filled(b: &[u8]) -> bool {
    b.iter().all(|b| *b == 0) || b.iter().all(|b| *b == 0xFF)
}

/// Goes through the messages one by one, and learns from the log how each kind looks.
struct Walk<'a> {
    b: &'a [u8],
    i: usize,
    kinds: HashMap<u8, Kind>,
    lost: usize,
    /// Where the last whole message ends, and what was lost before that.
    whole: (usize, usize),
}

impl<'a> Walk<'a> {
    fn new(b: &'a [u8]) -> Walk<'a> {
        Walk { b, i: 0, kinds: HashMap::new(), lost: 0, whole: (0, 0) }
    }

    /// The next message: its type and what is in it. At the end `i` stands behind the last whole one.
    fn step(&mut self) -> Option<(u8, &'a [u8])> {
        let b = self.b;
        while self.i + 3 <= b.len() {
            let i = self.i;
            if b[i..i + 2] != HEAD {
                self.i += 1; // A torn message: look for the next one.
                self.lost += 1;
                continue;
            }
            let t = b[i + 2];
            if t == FMT {
                let m = b.get(i + 3..i + 89)?;
                let (name, types, labels) = (text(&m[2..6]), text(&m[6..22]).into_bytes(), text(&m[22..86]));
                let fields: Vec<String> = labels.split(',').map(|f| f.trim().to_string()).collect();
                let time = fields.iter().position(|f| f == "TimeUS" || f == "TimeMS");
                self.kinds.insert(m[0], Kind { name, len: usize::from(m[1]), types, fields, time });
                self.i += 89;
                self.whole = (self.i, self.lost);
                continue;
            }
            let Some(len) = self.kinds.get(&t).map(|k| k.len).filter(|n| *n > 3) else {
                self.i += 1;
                self.lost += 1;
                continue;
            };
            let body = b.get(i + 3..i + len)?;
            // The next message must begin right after this one. If it does not, this was no message, unless the rest of the file
            // is only filled up.
            if b.get(i + len..i + len + 2).is_some_and(|n| n != HEAD) && !filled(&b[i + len..]) {
                self.i += 1;
                self.lost += 1;
                continue;
            }
            self.i += len;
            self.whole = (self.i, self.lost);
            return Some((t, body));
        }
        None
    }
}

/// What the log says of its units: the unit behind each letter, and for each kind of message the letters of its fields,
/// units and what a number is multiplied with. It often says so only after the first messages of a kind.
type Units = (HashMap<u8, String>, HashMap<u8, (String, String)>);

fn units(b: &[u8]) -> Units {
    let (mut labels, mut letters): Units = Default::default();
    let mut w = Walk::new(b);
    while let Some((t, body)) = w.step() {
        let k = &w.kinds[&t];
        match k.name.as_str() {
            "UNIT" => {
                let v = k.values(body);
                labels.extend(k.number(&v, "Id").zip(k.word(&v, "Label")).map(|(id, l)| (id as u8, l)));
            }
            "FMTU" => {
                let v = k.values(body);
                letters.extend(k.number(&v, "FmtType").zip(k.word(&v, "UnitIds").zip(k.word(&v, "MultIds"))).map(|(t, l)| (t as u8, l)));
            }
            _ => {}
        }
    }
    (labels, letters)
}

enum Value {
    Number(f64),
    Text(String),
}

fn size(t: u8) -> Option<usize> {
    Some(match t {
        b'b' | b'B' | b'M' => 1,
        b'h' | b'H' | b'c' | b'C' | b'g' => 2,
        b'i' | b'I' | b'f' | b'e' | b'E' | b'L' | b'n' => 4,
        b'd' | b'q' | b'Q' => 8,
        b'N' => 16,
        b'Z' | b'a' => 64,
        _ => return None,
    })
}

fn half(b: [u8; 2]) -> f64 {
    let v = u16::from_le_bytes(b);
    let (sign, e, m) = (if v >> 15 == 1 { -1. } else { 1. }, i32::from(v >> 10 & 31), f64::from(v & 1023));
    sign * match e {
        0 => m * 2f64.powi(-24),
        31 => f64::NAN,
        _ => (1. + m / 1024.) * 2f64.powi(e - 15),
    }
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

fn value(t: u8, b: &[u8]) -> Option<Value> {
    let n = |v: f64| Some(Value::Number(v));
    match t {
        b'b' => n(f64::from(b[0] as i8)),
        b'B' | b'M' => n(f64::from(b[0])),
        b'h' => n(f64::from(i16::from_le_bytes([b[0], b[1]]))),
        b'H' => n(f64::from(u16::from_le_bytes([b[0], b[1]]))),
        // Hundredths, to save room.
        b'c' => n(f64::from(i16::from_le_bytes([b[0], b[1]])) / 100.),
        b'C' => n(f64::from(u16::from_le_bytes([b[0], b[1]])) / 100.),
        b'g' => n(half([b[0], b[1]])),
        b'i' => n(f64::from(i32::from_le_bytes(b[..4].try_into().ok()?))),
        b'I' => n(f64::from(u32::from_le_bytes(b[..4].try_into().ok()?))),
        b'f' => n(f64::from(f32::from_le_bytes(b[..4].try_into().ok()?))),
        b'e' => n(f64::from(i32::from_le_bytes(b[..4].try_into().ok()?)) / 100.),
        b'E' => n(f64::from(u32::from_le_bytes(b[..4].try_into().ok()?)) / 100.),
        // Degrees of latitude and longitude.
        b'L' => n(f64::from(i32::from_le_bytes(b[..4].try_into().ok()?)) * 1e-7),
        b'd' => n(f64::from_le_bytes(b[..8].try_into().ok()?)),
        b'q' => n(i64::from_le_bytes(b[..8].try_into().ok()?) as f64),
        b'Q' => n(u64::from_le_bytes(b[..8].try_into().ok()?) as f64),
        b'n' | b'N' | b'Z' => Some(Value::Text(text(b))),
        _ => None, // 'a' is a list of 32 numbers: not a signal.
    }
}

pub fn read(b: &[u8]) -> Result<FlightLog, ReadError> {
    if !is_dataflash(b) {
        return Err(ReadError::new("bad_format", "not an ArduPilot log"));
    }
    let (labels, letters) = units(b);
    let mut out = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    let mut last = 0f64;
    let mut seen: BTreeMap<String, f64> = BTreeMap::new();
    // What each setting is now. `params` keeps what it took off with.
    let mut current: BTreeMap<String, f64> = BTreeMap::new();
    // Batch samples: each ISBH says what its ISBD lists hold. By N: kind (0 accelerometer), instance, multiplier, rate,
    // and when the first sample was taken.
    let mut batch: BTreeMap<i64, (f64, f64, f64, f64, f64)> = BTreeMap::new();
    let mut back = crate::log::Back::default();
    let mut w = Walk::new(b);
    while let Some((t, body)) = w.step() {
        let k = &w.kinds[&t];
        let values = k.values(body);
        let (number, word) = (|name: &str| k.number(&values, name), |name: &str| k.word(&values, name));
        let instance = k.instance(letters.get(&t).map(|l| l.0.as_str()));
        let time = k.time.and_then(|n| if let Some(Value::Number(v)) = values.get(n)?.as_ref() { Some(v / if k.fields[n] == "TimeMS" { 1e3 } else { 1e6 }) } else { None });
        let now = time.unwrap_or(last);
        last = last.max(now);
        match k.name.as_str() {
            "PARM" => {
                if let (Some(n), Some(v)) = (word("Name"), number("Value")) {
                    match current.insert(n.clone(), v) {
                        Some(old) if old != v => out.changed.push(Setting { t: now, name: n.clone(), from: old, to: v }),
                        _ => {}
                    }
                    out.params.entry(n).or_insert(v);
                }
                continue;
            }
            "MSG" => {
                if let Some(m) = word("Message").filter(|m| !m.is_empty()) {
                    // The first messages say what flies: "ArduCopter V4.5.7 (2a3dc4b7)".
                    if out.info.len() < 2 && m.contains(" V") && m.starts_with(|c: char| c.is_ascii_uppercase()) {
                        out.info.entry("firmware".into()).or_insert_with(|| m.clone());
                    }
                    out.messages.push(Message { t: now, level: level_of(&m), text: m });
                }
                continue;
            }
            "FMT" | "FMTU" | "UNIT" | "MULT" | "PART" | "FILE" => continue,
            "ISBH" => {
                if let (Some(n), Some(ty), Some(mul), Some(rate), Some(first)) = (number("N"), number("type"), number("mul"), number("smp_rate"), number("SampleUS")) {
                    if mul != 0. && rate > 0. {
                        batch.insert(n as i64, (ty, number("instance").unwrap_or(0.), mul, rate, first / 1e6));
                    }
                }
                continue;
            }
            "ISBD" => {
                let head = number("N").and_then(|n| batch.get(&(n as i64)).copied());
                if let (Some(seq), Some((ty, inst, mul, rate, first))) = (number("seqno"), head) {
                    let kind = if ty == 0. { "Acc" } else { "Gyr" };
                    let topic = if inst > 0. { format!("ISBD_{}", inst as i64) } else { "ISBD".into() };
                    let mut off = 0;
                    for (ty, f) in k.types.iter().zip(&k.fields) {
                        let size = size(*ty).unwrap_or(0);
                        if let (b'a', Some(list)) = (*ty, body.get(off..off + 64)) {
                            let name = format!("{topic}.{kind}{}", f.to_ascii_uppercase());
                            out.units.entry(name.clone()).or_insert_with(|| if ty_is_acc(kind) { "m/s²".into() } else { "rad/s".into() });
                            let s: &mut Series = out.signals.entry(name).or_default();
                            for j in 0..32 {
                                let v = f64::from(i16::from_le_bytes([list[2 * j], list[2 * j + 1]])) / mul;
                                let at = first + (seq * 32. + j as f64) / rate;
                                if s.t.last().map_or(true, |l| at > *l) {
                                    s.t.push(at);
                                    s.v.push(v);
                                }
                            }
                        }
                        off += size;
                    }
                }
                continue;
            }
            "DSF" => {
                // Bytes the logger had to drop because the card was too slow.
                if let Some(d) = number("Dp") {
                    let before = seen.insert("dropped".into(), d).unwrap_or(0.);
                    if d > before {
                        out.gaps.push(Gap { t: now, seconds: None, count: (d - before) as u64 });
                    }
                }
            }
            _ => {}
        }
        let Some(now) = time else { continue };
        let which = instance.and_then(|n| if let Some(Value::Number(v)) = values.get(n)?.as_ref() { Some(*v as i64) } else { None }).unwrap_or(0);
        let topic = if which > 0 { format!("{}_{which}", k.name) } else { k.name.clone() };
        for (n, v) in values.iter().enumerate() {
            let (Some(Value::Number(v)), Some(f)) = (v, k.fields.get(n)) else { continue };
            if Some(n) == k.time || Some(n) == instance || f.is_empty() {
                continue;
            }
            // ArduCopter before 3.3 wrote volts and amperes here as hundredths, in whole numbers and without a word.
            let cents = k.name == "CURR" && matches!(f.as_str(), "Volt" | "Curr") && k.types.get(n) == Some(&b'h') && !letters.contains_key(&t);
            let v = &if cents { v / 100. } else { *v };
            let name = format!("{topic}.{f}");
            let s: &mut Series = out.signals.entry(name.clone()).or_default();
            if s.t.last().is_none_or(|l| now > *l) {
                s.t.push(now);
                s.v.push(*v);
            } else if s.t.last() == Some(&now) {
                if s.v.last().is_some_and(|l| l.to_bits() != v.to_bits()) {
                    out.twice.entry(format!("{topic}.{f}")).or_default().push(now);
                }
            } else if let [.., before, last] = s.t.as_mut_slice() {
                // If it fits after the sample before the last, the last had the wrong time (a damaged
                // message, far ahead) and goes instead. Otherwise nothing after it would ever be kept.
                if now < *last && now > *before {
                    *last = now;
                    *s.v.last_mut().expect("as long as t") = *v;
                } else {
                    back.dropped(&name, now, *last);
                }
            }
        }
    }
    // ArduPilot writes in blocks, so most logs end inside a message. Zeros behind the last one are no message.
    let rest = &b[w.i.min(b.len())..];
    // Bytes that only fill the end of the file are no damage. Anything else that is no message is.
    let full = filled(&b[w.whole.0.min(b.len())..]);
    let damage = if full { w.whole.1 } else { w.lost };
    if !full && rest.iter().any(|b| *b != 0) {
        out.unread = Some(Unread { bytes: rest.len(), of: b.len(), damaged: false });
    }
    // The kind of the message that was cut, when its head is there: only its signals could have changed.
    let cut_kind = match rest {
        [0xA3, 0x95, t, ..] => w.kinds.get(t).map(|k| k.name.clone()),
        _ => None,
    };
    let (kinds, lost) = (w.kinds, w.lost);
    if out.signals.is_empty() && out.params.is_empty() {
        return Err(ReadError::new("bad_format", "it has no messages with a time"));
    }
    out.torn = lost;
    for name in out.signals.keys() {
        let (kind, field) = name.split_once('.').unwrap_or((name, ""));
        let kind = kind.rsplit_once('_').filter(|(_, n)| n.parse::<u32>().is_ok()).map_or(kind, |(k, _)| k);
        let Some((id, k)) = kinds.iter().find(|(_, k)| k.name == kind) else { continue };
        let Some((n, (units, mults))) = k.fields.iter().position(|f| f == field).zip(letters.get(id)) else { continue };
        // A number that still has to be multiplied is not in that unit. The hundredths of c, C, e, E and L were, above.
        let ready = matches!(k.types.get(n), Some(b'c' | b'C' | b'e' | b'E' | b'L')) || matches!(mults.as_bytes().get(n), Some(b'0' | b'-'));
        if let Some(l) = units.as_bytes().get(n).and_then(|u| labels.get(u)).filter(|l| ready && !l.is_empty()) {
            out.units.insert(name.clone(), l.clone());
        }
    }
    if damage > 0 {
        out.holes = true;
        out.cut = Some(crate::log::Cut::damaged(damage));
    } else if out.unread.is_some() {
        out.cut = Some(crate::log::Cut::message(cut_kind.as_deref(), &out));
    }
    back.mark(&mut out);
    Ok(out)
}

/// ArduPilot's messages have no level in the log, so the words decide.
fn level_of(m: &str) -> u8 {
    let l = m.to_lowercase();
    if ["failsafe", "crash", "error", "failed", "lost", "emergency", "thrust loss"].iter().any(|w| l.contains(w)) {
        3
    } else if ["unhealthy", "warning", "bad", "inconsistent", "variance", "low battery", "prearm"].iter().any(|w| l.contains(w)) {
        4
    } else {
        6
    }
}

/// A tiny writer, for tests and samples.
pub mod write {
    pub fn fmt(out: &mut Vec<u8>, id: u8, len: u8, name: &str, types: &str, fields: &str) {
        out.extend([0xA3, 0x95, 128, id, len]);
        for (s, n) in [(name, 4), (types, 16), (fields, 64)] {
            let mut b = s.as_bytes().to_vec();
            b.resize(n, 0);
            out.extend(b);
        }
    }

    pub fn message(out: &mut Vec<u8>, id: u8, body: &[u8]) {
        out.extend([0xA3, 0x95, id]);
        out.extend(body);
    }
}

#[cfg(test)]
mod tests {
    use super::write::*;
    use super::*;

    pub fn sample() -> Vec<u8> {
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 10, 3 + 8 + 6, "ATT", "Qccc", "TimeUS,Roll,Pitch,Yaw");
        fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
        fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
        fmt(&mut v, 13, 3 + 8 + 1 + 4, "BAT", "QBf", "TimeUS,Instance,Volt");
        let parm = |v: &mut Vec<u8>, t: u64, n: &str, x: f32| {
            let mut b = t.to_le_bytes().to_vec();
            let mut name = n.as_bytes().to_vec();
            name.resize(16, 0);
            b.extend(name);
            b.extend(x.to_le_bytes());
            message(v, 11, &b);
        };
        parm(&mut v, 1, "ATC_RAT_RLL_P", 0.135);
        let mut m = 2u64.to_le_bytes().to_vec();
        let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
        words.resize(64, 0);
        m.extend(words);
        message(&mut v, 12, &m);
        for i in 0..5u64 {
            let mut b = (1_000_000 * (i + 1)).to_le_bytes().to_vec();
            for x in [150i16 * i as i16, -20, 9000] {
                b.extend(x.to_le_bytes());
            }
            message(&mut v, 10, &b);
            for n in 0..2u8 {
                let mut b = (1_000_000 * (i + 1)).to_le_bytes().to_vec();
                b.push(n);
                b.extend((16.8 - i as f32 * 0.1 - f32::from(n)).to_le_bytes());
                message(&mut v, 13, &b);
            }
        }
        parm(&mut v, 4_000_000, "ATC_RAT_RLL_P", 0.2);
        v
    }

    #[test]
    fn a_log_that_describes_itself_is_read() {
        let l = read(&sample()).unwrap();
        assert_eq!((l.stack, l.info["firmware"].as_str()), ("ArduPilot", "ArduCopter V4.5.7 (2a3dc4b7)"));
        assert_eq!(l.signals["ATT.Roll"].v, [0., 1.5, 3., 4.5, 6.]);
        assert_eq!((l.signals["ATT.Roll"].t[0], l.signals["ATT.Pitch"].v[0]), (1., -0.2));
        assert!((l.signals["BAT.Volt"].v[0] - 16.8).abs() < 1e-5 && (l.signals["BAT_1.Volt"].v[0] - 15.8).abs() < 1e-5, "{:?}", l.signals.keys());
        assert!((l.params["ATC_RAT_RLL_P"] - 0.135).abs() < 1e-6, "what it took off with");
        assert_eq!((l.changed[0].t, (l.changed[0].to * 1000.).round()), (4., 200.));
    }

    #[test]
    fn torn_and_made_up_bytes_do_no_harm() {
        let mut b = sample();
        let cut = b.len() / 2;
        b.splice(cut..cut, [0xA3, 0x95, 10, 1, 2, 3, 0xFF]);
        let l = read(&b).unwrap();
        assert!(l.torn > 0 && l.signals["ATT.Roll"].v.len() >= 4);
        for n in 0..b.len() {
            let _ = read(&b[..n]);
        }
        assert!(read(b"A3 95 nothing").is_err());
        assert_eq!((half([0x00, 0x3C]), half([0x00, 0xC0]), half([0, 0])), (1., -2., 0.));
    }

    #[test]
    fn damage_inside_is_a_doubt_and_a_filled_end_is_none() {
        let whole = read(&sample()).unwrap();
        assert!(whole.cut.is_none() && !whole.holes);
        // The last message is a setting that was changed. With zeros or FF behind it, it was not read.
        for fill in [0u8, 0xFF] {
            let l = read(&[sample(), vec![fill; 40]].concat()).unwrap();
            assert!(l.cut.is_none() && !l.holes && l.unread.is_none(), "{fill}: {:?} {:?}", l.cut, l.unread);
            assert_eq!(l.changed.len(), 1, "{fill}");
        }
        // The head of the last roll is damaged, with good messages behind it: any signal can have been there.
        let mut b = sample();
        let at = b.windows(3).rposition(|w| w == [0xA3u8, 0x95, 10]).unwrap();
        b[at] = 0;
        let l = read(&b).unwrap();
        assert_eq!((l.signals["ATT.Roll"].v.len(), whole.signals["ATT.Roll"].v.len()), (4, 5));
        assert!(l.holes && l.cut.is_some_and(|c| c.signals.is_none() && c.dropped && c.why.contains("damaged inside")));
    }

    #[test]
    fn every_change_of_a_setting_is_kept_with_what_it_was_before() {
        // 0.25 at the start, then 0.5 at 2 s, back to 0.25 at 3 s, then 0.75 at 4 s. All exact in a float.
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
        for (t, x) in [(1u64, 0.25f32), (2_000_000, 0.5), (3_000_000, 0.25), (4_000_000, 0.75)] {
            let mut b = t.to_le_bytes().to_vec();
            let mut name = b"ATC_RAT_RLL_P".to_vec();
            name.resize(16, 0);
            b.extend(name);
            b.extend(x.to_le_bytes());
            message(&mut v, 11, &b);
        }
        let l = read(&v).unwrap();
        assert_eq!(l.changed.iter().map(|c| (c.t, c.from, c.to)).collect::<Vec<_>>(), [(2., 0.25, 0.5), (3., 0.5, 0.25), (4., 0.25, 0.75)]);
        assert_eq!(l.params["ATC_RAT_RLL_P"], 0.25, "what it took off with");
    }

    #[test]
    fn one_wrong_time_does_not_silence_the_rest_of_a_signal() {
        // Six samples, 1 s to 6 s. The third has a damaged time, far ahead. The three after it are good.
        let mut v = vec![];
        fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
        fmt(&mut v, 10, 3 + 8 + 4, "BARO", "Qf", "TimeUS,Alt");
        for i in 0..6u64 {
            let t = if i == 2 { 1u64 << 42 } else { 1_000_000 * (i + 1) };
            let mut b = t.to_le_bytes().to_vec();
            b.extend((i as f32).to_le_bytes());
            message(&mut v, 10, &b);
        }
        let l = read(&v).unwrap();
        assert_eq!((l.signals["BARO.Alt"].t.as_slice(), l.signals["BARO.Alt"].v.as_slice()), ([1., 2., 4., 5., 6.].as_slice(), [0., 1., 3., 4., 5.].as_slice()));
    }
}

fn ty_is_acc(kind: &str) -> bool {
    kind == "Acc"
}
