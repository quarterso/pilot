//! PX4 ULog reader: header, definitions (flags, formats, info, params) and the
//! data section's subscriptions and data messages, decoded into numeric signals.
//!
//! Format: https://docs.px4.io/main/en/dev_log/ulog_file_format.html (public).
//! Signals are named `topic.field` (`topic_N.field` for multi-instance N > 0,
//! `field[i]` for arrays, `outer.inner` for nested types). Time is each message's
//! `timestamp` field (microseconds) turned into seconds. Samples whose time does not
//! increase are dropped and counted. Not read: `char` fields as signals, logged
//! strings with a tag ('C'), and appended data.

use std::collections::BTreeMap;

use crate::log::{Cut, FlightLog, Gap, Message, ReadError, Series, Setting, Unread};

pub const MAGIC: [u8; 7] = [b'U', b'L', b'o', b'g', 0x01, 0x12, 0x35];

pub fn is_ulog(bytes: &[u8]) -> bool {
    bytes.len() >= 16 && bytes[..7] == MAGIC
}

/// One field of a format: `float[4] q` is ty "float", array Some(4), name "q".
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub ty: String,
    pub array: Option<usize>,
    pub name: String,
}

/// version and start_us are for the app's log header view; nothing reads them yet.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct ULog {
    pub version: u8,
    pub start_us: u64,
    pub compat_flags: [u8; 8],
    pub incompat_flags: [u8; 8],
    pub formats: BTreeMap<String, Vec<Field>>,
    /// Size in bytes and number of signals of each checked type.
    sizes: BTreeMap<String, (usize, usize)>,
    /// Info ('I') values that are strings or numbers, as text.
    pub info: BTreeMap<String, String>,
    /// Parameters ('P') that are int32 or float.
    pub params: BTreeMap<String, f64>,
    pub whole: std::collections::BTreeSet<String>,
    /// Settings that stand in the log only after its first data: what they were at the start is not known.
    pub late: std::collections::BTreeSet<String>,
    pub signals: BTreeMap<String, Series>,
    pub dropouts: usize,
    pub messages: Vec<Message>,
    pub changed: Vec<Setting>,
    pub gaps: Vec<Gap>,
    pub dropped_samples: usize,
    /// Signals with a part that was not read because the clock went back.
    pub(crate) back: crate::log::Back,
    /// Signals with two different numbers at one time, and when.
    pub twice: BTreeMap<String, Vec<f64>>,
    pub unread: Option<Unread>,
    /// With `unread`: the format of the data message that the file ends in, when that can be told.
    pub cut_kind: Option<String>,
    /// Types that were not read, and why. The rest of the log was.
    pub skipped: Vec<(String, String)>,
}

impl ULog {
    pub fn into_flight_log(self) -> FlightLog {
        // A ULog has settings of two types only: int32_t and float.
        let param_types = self.params.keys().map(|k| (k.clone(), if self.whole.contains(k) { 6 } else { 9 })).collect();
        let mut log = FlightLog { param_types, began: Some(self.start_us as f64 * 1e-6), twice: self.twice, signals: self.signals, params: self.params, params_unread: self.late.into_iter().collect(), whole: self.whole, stack: "PX4", info: self.info, messages: self.messages, changed: self.changed, gaps: self.gaps, unread: self.unread, skipped: self.skipped, ..FlightLog::default() };
        log.cut = self.unread.map(|u| {
            if u.damaged {
                // What lies behind the damage was not read, of any kind.
                Cut { why: "the file is damaged near its end, and what follows was not read".into(), ..Cut::message(None, &log) }
            } else if self.cut_kind.as_deref() == Some("") {
                Cut { signals: Some(vec![]), why: "the file ends in the middle of its last message, which holds no signal".into(), ..Cut::message(None, &log) }
            } else {
                Cut::message(self.cut_kind.as_deref(), &log)
            }
        });
        self.back.mark(&mut log);
        log
    }
}

fn bad(msg: impl Into<String>) -> ReadError {
    ReadError::new("bad_format", msg)
}

fn prim_size(ty: &str) -> Option<usize> {
    Some(match ty {
        "int8_t" | "uint8_t" | "bool" | "char" => 1,
        "int16_t" | "uint16_t" => 2,
        "int32_t" | "uint32_t" | "float" => 4,
        "int64_t" | "uint64_t" | "double" => 8,
        _ => return None,
    })
}

fn prim_value(ty: &str, b: &[u8]) -> Option<f64> {
    Some(match ty {
        "int8_t" => b[0] as i8 as f64,
        "uint8_t" | "bool" => b[0] as f64,
        "int16_t" => i16::from_le_bytes(b[..2].try_into().ok()?) as f64,
        "uint16_t" => u16::from_le_bytes(b[..2].try_into().ok()?) as f64,
        "int32_t" => i32::from_le_bytes(b[..4].try_into().ok()?) as f64,
        "uint32_t" => u32::from_le_bytes(b[..4].try_into().ok()?) as f64,
        "float" => f32::from_le_bytes(b[..4].try_into().ok()?) as f64,
        "int64_t" => i64::from_le_bytes(b[..8].try_into().ok()?) as f64,
        "uint64_t" => u64::from_le_bytes(b[..8].try_into().ok()?) as f64,
        "double" => f64::from_le_bytes(b[..8].try_into().ok()?),
        _ => return None,
    })
}

/// The longest name of a format, a type or a field. PX4's own are far shorter. A nested field's name is put in front of
/// every signal in it, so one of 60,000 bytes under 4,000 signals and 256 instances was 61 GB (hunt of 23 December).
const MAX_NAME: usize = 255;
/// The longest name of a signal, with the names of all the types that it is in.
const MAX_SIGNAL_NAME: usize = 1_024;
/// The most signals one log may have. Each instance of a topic makes a new set of them.
const MAX_LOG_SIGNALS: usize = 65_536;

/// Parse `name:type field;type field;`.
pub fn parse_format(s: &str) -> Result<(String, Vec<Field>), ReadError> {
    let (name, rest) = s.split_once(':').ok_or_else(|| bad(format!("format without ':': {s:?}")))?;
    if name.len() > MAX_NAME {
        return Err(bad(format!("a format name is longer than {MAX_NAME} bytes")));
    }
    let mut fields = Vec::new();
    for part in rest.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (ty, fname) = part.split_once(' ').ok_or_else(|| bad(format!("field {part:?} in {name}")))?;
        if ty.len() > MAX_NAME || fname.trim().len() > MAX_NAME {
            return Err(bad(format!("a field of {name} has a name longer than {MAX_NAME} bytes")));
        }
        let (ty, array) = match ty.split_once('[') {
            Some((t, n)) => {
                let n = n.trim_end_matches(']').parse::<usize>().map_err(|_| bad(format!("array size in {part:?}")))?;
                (t.to_string(), Some(n))
            }
            None => (ty.to_string(), None),
        };
        fields.push(Field { ty, array, name: fname.trim().to_string() });
    }
    Ok((name.to_string(), fields))
}

/// The most a message can hold (its size is a u16), so no type may be larger.
const MAX_TYPE: usize = 65_535;
/// The most signals one type may make: a message is not worth thousands of curves.
const MAX_SIGNALS: usize = 4_096;

impl ULog {
    /// The size of a type in bytes, worked out once and kept in `memo`. A type of size 0, one larger than a message,
    /// one that holds itself, and sums that overflow are refused with the reason.
    fn type_size(&self, ty: &str, stack: &mut Vec<String>, memo: &mut BTreeMap<String, (usize, usize)>) -> Result<(usize, usize), ReadError> {
        if let Some(n) = prim_size(ty) {
            return Ok((n, 1));
        }
        if let Some(&n) = memo.get(ty) {
            return Ok(n);
        }
        if stack.iter().any(|s| s == ty) {
            return Err(bad(format!("type {ty:?} holds itself")));
        }
        if stack.len() > 16 {
            return Err(bad("formats nest too deep"));
        }
        let fields = self.formats.get(ty).ok_or_else(|| bad(format!("unknown type {ty:?}")))?;
        stack.push(ty.to_string());
        let (mut total, mut signals) = (0usize, 0usize);
        for f in fields {
            let (one, leaves) = self.type_size(&f.ty, stack, memo)?;
            signals = leaves
                .checked_mul(f.array.unwrap_or(1))
                .and_then(|n| signals.checked_add(n))
                .filter(|&n| n <= MAX_SIGNALS)
                .ok_or_else(|| bad(format!("type {ty:?} would make more than {MAX_SIGNALS} signals out of one message")))?;
            total = one
                .checked_mul(f.array.unwrap_or(1))
                .and_then(|n| total.checked_add(n))
                .filter(|&n| n <= MAX_TYPE)
                .ok_or_else(|| bad(format!("type {ty:?} is larger than a message ({MAX_TYPE} bytes)")))?;
        }
        stack.pop();
        if total == 0 {
            return Err(bad(format!("type {ty:?} has size 0")));
        }
        memo.insert(ty.to_string(), (total, signals));
        Ok((total, signals))
    }

    /// Checks a subscribed type once, before its first data message is decoded.
    fn check_type(&mut self, ty: &str) -> Result<(), ReadError> {
        if self.sizes.contains_key(ty) {
            return Ok(());
        }
        let mut memo = std::mem::take(&mut self.sizes);
        let r = self.type_size(ty, &mut Vec::new(), &mut memo);
        self.sizes = memo;
        r.map(|_| ())
    }

    /// Decode one message body into (name, value) pairs. Stops cleanly when the
    /// body is short (trailing padding is not always logged). The type was checked by `check_type`.
    fn decode(&self, ty: &str, body: &[u8], prefix: &str, out: &mut Vec<(String, f64)>) -> Result<usize, ReadError> {
        let fields = self.formats.get(ty).ok_or_else(|| bad(format!("unknown type {ty:?}")))?;
        let mut off = 0;
        for f in fields {
            let one = prim_size(&f.ty).or_else(|| self.sizes.get(&f.ty).map(|s| s.0)).ok_or_else(|| bad(format!("type {:?} was not checked", f.ty)))?;
            let count = f.array.unwrap_or(1);
            for i in 0..count {
                if off + one > body.len() {
                    return Ok(off);
                }
                let name = match f.array {
                    Some(_) => format!("{prefix}{}[{i}]", f.name),
                    None => format!("{prefix}{}", f.name),
                };
                if f.name.starts_with("_padding") || f.ty == "char" {
                    // not a signal
                } else if prim_size(&f.ty).is_some() {
                    if let Some(v) = prim_value(&f.ty, &body[off..off + one]) {
                        out.push((name, v));
                    }
                } else {
                    self.decode(&f.ty, &body[off..off + one], &format!("{name}."), out)?;
                }
                off += one;
            }
        }
        Ok(off)
    }
}

fn key_and_value(body: &[u8]) -> Result<(String, String, &[u8]), ReadError> {
    let klen = *body.first().ok_or_else(|| bad("empty info message"))? as usize;
    let key = body.get(1..1 + klen).ok_or_else(|| bad("info key past end"))?;
    let key = std::str::from_utf8(key).map_err(|_| bad("info key not UTF-8"))?;
    let (ty, name) = key.split_once(' ').ok_or_else(|| bad(format!("info key {key:?}")))?;
    Ok((ty.to_string(), name.to_string(), &body[1 + klen..]))
}

/// Read a whole ULog file.
pub fn read(bytes: &[u8]) -> Result<ULog, ReadError> {
    if !is_ulog(bytes) {
        return Err(bad("not a ULog (magic bytes)"));
    }
    let mut u = ULog { version: bytes[7], start_us: u64::from_le_bytes(bytes[8..16].try_into().unwrap()), ..Default::default() };
    // msg_id -> (format name, signal prefix)
    let mut subs: BTreeMap<u16, (String, String)> = BTreeMap::new();
    let mut pos = 16;
    // Some messages have no time of their own: they came right after the last one that has.
    let mut now = u.start_us as f64 * 1e-6;
    // A time that leaps ahead by more than LEAP seconds, which no second message has confirmed yet, and how many gaps and
    // changes there were before it. One damaged message would otherwise move the clock for everything after it. Messages
    // of different topics are written a few ms out of order, so 1 s is far beyond what is usual, and a leap that is true
    // costs nothing: what was stamped in between gets its time with the next message.
    const LEAP: f64 = 1.;
    let mut leap: Option<(f64, usize, usize)> = None;
    // What each setting is now. `params` keeps what it took off with.
    let mut current: BTreeMap<String, f64> = BTreeMap::new();
    // Whether the first data message is behind us. PX4 writes the settings before it.
    let mut flying = false;
    // Where the message begins that is being read. What lies behind it was not read when it goes wrong.
    let mut from = pos;
    // After a crash PX4 writes more behind the log, and the first message says where each part begins. The message in
    // front of such a place can be cut off there: what follows is the next part, and never the rest of that message.
    let mut parts: Vec<usize> = vec![];
    // Damage after good data ends the reading there. Before any data it is a refusal: there is nothing to keep.
    let all = (|| -> Result<(), ReadError> {
    while pos + 3 <= bytes.len() {
        from = pos;
        let size = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        parts.retain(|p| *p > pos);
        if let Some(&next) = parts.first().filter(|next| pos + 3 + size > **next) {
            pos = next;
            continue;
        }
        let kind = bytes[pos + 2];
        let start = pos + 3;
        let Some(body) = bytes.get(start..start + size) else {
            // A log cut short (power loss) ends mid-message: keep what was read.
            break;
        };
        pos = start + size;
        match kind {
            b'B' => {
                if body.len() < 16 {
                    return Err(bad("flag bits message too short"));
                }
                u.compat_flags.copy_from_slice(&body[..8]);
                u.incompat_flags.copy_from_slice(&body[8..16]);
                // Bit 0 of byte 0 is "appended data": the places where it begins follow. Any other bit: refuse.
                if u.incompat_flags[0] & !1 != 0 || u.incompat_flags[1..].iter().any(|&b| b != 0) {
                    return Err(ReadError::new("unsupported", "ULog has unknown incompatible flags"));
                }
                if u.incompat_flags[0] & 1 == 1 && body.len() >= 40 {
                    parts = body[16..40].chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()) as usize).filter(|p| *p > pos && *p < bytes.len()).collect();
                    parts.sort_unstable();
                }
            }
            b'F' => {
                let s = std::str::from_utf8(body).map_err(|_| bad("format not UTF-8"))?;
                let (name, fields) = parse_format(s)?;
                u.formats.insert(name, fields);
                u.sizes.clear();
            }
            b'I' => {
                let (ty, name, val) = key_and_value(body)?;
                let text = if ty.starts_with("char[") {
                    String::from_utf8_lossy(val).trim_end_matches('\0').to_string()
                } else if let Some(v) = prim_size(&ty).filter(|&n| val.len() >= n).and_then(|_| prim_value(&ty, val)) {
                    v.to_string()
                } else {
                    continue;
                };
                u.info.insert(name, text);
            }
            b'P' => {
                let (ty, name, val) = key_and_value(body)?;
                if (ty == "int32_t" || ty == "float") && val.len() >= 4 {
                    if ty == "int32_t" {
                        u.whole.insert(name.clone());
                    }
                    if let Some(v) = prim_value(&ty, val) {
                        // In the data a setting is there because somebody changed it.
                        match current.insert(name.clone(), v) {
                            Some(old) if old != v => u.changed.push(Setting { t: now, name, from: old, to: v }),
                            Some(_) => {}
                            None => {
                                if flying {
                                    u.late.insert(name.clone());
                                }
                                u.params.insert(name, v);
                            }
                        }
                    }
                }
            }
            b'A' => {
                if body.len() < 3 {
                    return Err(bad("subscription too short"));
                }
                let multi = body[0];
                let id = u16::from_le_bytes([body[1], body[2]]);
                let name = String::from_utf8_lossy(&body[3..]).to_string();
                if !u.formats.contains_key(&name) {
                    return Err(bad(format!("subscription to unknown format {name:?}")));
                }
                let prefix = if multi == 0 { format!("{name}.") } else { format!("{name}_{multi}.") };
                subs.insert(id, (name, prefix));
            }
            b'R' => {
                if body.len() >= 2 {
                    subs.remove(&u16::from_le_bytes([body[0], body[1]]));
                }
            }
            b'D' => {
                flying = true;
                if body.len() < 2 {
                    return Err(bad("data message too short"));
                }
                let id = u16::from_le_bytes([body[0], body[1]]);
                let Some((ty, prefix)) = subs.get(&id) else { continue };
                if u.skipped.iter().any(|s| s.0 == *ty) {
                    continue;
                }
                if let Err(e) = u.check_type(ty) {
                    // One type that cannot be read does not take the log with it: it is skipped, and the log says so.
                    u.skipped.push((ty.clone(), e.message));
                    continue;
                }
                let mut vals = Vec::new();
                u.decode(ty, &body[2..], prefix, &mut vals)?;
                let ts_name = format!("{prefix}timestamp");
                // Types nested deep make long names, and instances make new signals. Past a limit the type is skipped.
                if vals.iter().any(|(n, _)| n.len() > MAX_SIGNAL_NAME) {
                    u.skipped.push((ty.clone(), format!("its signals have names longer than {MAX_SIGNAL_NAME} bytes")));
                    continue;
                }
                if u.signals.len() + vals.len() > MAX_LOG_SIGNALS && u.signals.len() + vals.iter().filter(|(n, _)| *n != ts_name && !u.signals.contains_key(n)).count() > MAX_LOG_SIGNALS {
                    u.skipped.push((ty.clone(), format!("the log would have more than {MAX_LOG_SIGNALS} signals")));
                    continue;
                }
                let Some(t) = vals.iter().find(|(n, _)| *n == ts_name).map(|(_, v)| v * 1e-6) else {
                    continue;
                };
                if let Some((far, gaps, changed)) = leap.take().filter(|l| t >= l.0 - LEAP) {
                    now = far;
                    u.gaps[gaps..].iter_mut().for_each(|g| g.t = far);
                    u.changed[changed..].iter_mut().for_each(|c| c.t = far);
                }
                if t > now + LEAP {
                    leap = Some((t, u.gaps.len(), u.changed.len()));
                } else {
                    now = now.max(t);
                }
                for (name, v) in vals.into_iter().filter(|(n, _)| *n != ts_name) {
                    let s = u.signals.entry(name.clone()).or_default();
                    if s.t.last().is_some_and(|&last| t <= last) {
                        u.dropped_samples += 1;
                        if s.t.last() == Some(&t) && s.v.last().is_some_and(|l| l.to_bits() != v.to_bits()) {
                            u.twice.entry(name.clone()).or_default().push(t);
                        }
                        // If it fits after the sample before the last, the last had the wrong time (a damaged
                        // message, far ahead) and goes instead. Otherwise nothing after it would ever be kept.
                        let n = s.t.len();
                        if t < s.t[n - 1] && (n < 2 || t > s.t[n - 2]) {
                            (s.t[n - 1], s.v[n - 1]) = (t, v);
                        } else {
                            u.back.dropped(&name, t, s.t[n - 1]);
                        }
                        continue;
                    }
                    s.t.push(t);
                    s.v.push(v);
                }
            }
            b'O' => {
                u.dropouts += 1;
                let ms = body.get(..2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
                u.gaps.push(Gap { t: now, seconds: Some(f64::from(ms) / 1000.), count: 1 });
            }
            b'L' => {
                if body.len() > 9 {
                    // The level is a letter from '0', and the time follows it.
                    let t = u64::from_le_bytes(body[1..9].try_into().unwrap_or_default()) as f64 * 1e-6;
                    u.messages.push(Message { t, level: body[0].saturating_sub(b'0').min(7), text: String::from_utf8_lossy(&body[9..]).trim().to_string() });
                }
            }
            // Zeros up to the end are no messages.
            0 if bytes[from..].iter().all(|b| *b == 0) => pos = bytes.len(),
            // 'M', 'Q', 'C', 'S' and unknown types: skipped, as the spec allows. Every type is a letter, so anything else means
            // that a size before it was damaged and this is the middle of some message. All that follows would be noise.
            k if !k.is_ascii_alphabetic() => return Err(bad("a message of no known kind: the file is damaged there")),
            _ => {}
        }
    }
    // Every whole message is behind us, also one that was skipped.
    from = pos;
    Ok(())
    })();
    // Nobody may take a flight for whole whose end is missing. One or two zeros behind the last message are no message.
    let rest = &bytes[from..];
    if all.is_err() || rest.len() > 2 || rest.iter().any(|b| *b != 0) {
        u.unread = Some(Unread { bytes: rest.len(), of: bytes.len(), damaged: all.is_err() });
        // A data message names its subscription in its first two bytes: then it is known which signals it could change.
        // Another kind of message (a text, a setting) changes no signal. Too few bytes to tell: any signal.
        u.cut_kind = match rest {
            [_, _, b'D', a, b, ..] => subs.get(&u16::from_le_bytes([*a, *b])).map(|s| s.0.clone()),
            [_, _, k, ..] if *k != b'D' && all.is_ok() => Some(String::new()),
            _ => None,
        };
    }
    if let Err(e) = all {
        if u.signals.is_empty() {
            return Err(e);
        }
    }
    // Nothing but skipped types: there is no log to keep, so it is refused with the first reason.
    if u.signals.is_empty() {
        if let Some((ty, why)) = u.skipped.first() {
            return Err(bad(format!("nothing could be read: {ty}: {why}")));
        }
    }
    Ok(u)
}

/// A tiny ULog writer, for tests and for the sample project.
pub mod write {
    pub fn msg(out: &mut Vec<u8>, kind: u8, body: &[u8]) {
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.push(kind);
        out.extend_from_slice(body);
    }

    pub fn header(start_us: u64) -> Vec<u8> {
        let mut v = super::MAGIC.to_vec();
        v.push(1);
        v.extend_from_slice(&start_us.to_le_bytes());
        let mut flags = vec![0u8; 40];
        flags[0] = 0;
        msg(&mut v, b'B', &flags);
        v
    }

    pub fn info_str(out: &mut Vec<u8>, key: &str, val: &str) {
        let k = format!("char[{}] {key}", val.len());
        let mut b = vec![k.len() as u8];
        b.extend_from_slice(k.as_bytes());
        b.extend_from_slice(val.as_bytes());
        msg(out, b'I', &b);
    }

    /// A number in the info of the log, such as the version of the software.
    pub fn info_u32(out: &mut Vec<u8>, key: &str, val: u32) {
        let k = format!("uint32_t {key}");
        let mut b = vec![k.len() as u8];
        b.extend_from_slice(k.as_bytes());
        b.extend_from_slice(&val.to_le_bytes());
        msg(out, b'I', &b);
    }

    /// Something the vehicle said. `level` is as in syslog.
    pub fn message(out: &mut Vec<u8>, t_us: u64, level: u8, text: &str) {
        let mut b = vec![b'0' + level];
        b.extend_from_slice(&t_us.to_le_bytes());
        b.extend_from_slice(text.as_bytes());
        msg(out, b'L', &b);
    }

    /// A setting of the vehicle.
    pub fn param(out: &mut Vec<u8>, name: &str, v: f32) {
        let k = format!("float {name}");
        let mut b = vec![k.len() as u8];
        b.extend_from_slice(k.as_bytes());
        b.extend_from_slice(&v.to_le_bytes());
        msg(out, b'P', &b);
    }

    pub fn subscribe(out: &mut Vec<u8>, multi: u8, id: u16, name: &str) {
        let mut b = vec![multi];
        b.extend_from_slice(&id.to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        msg(out, b'A', &b);
    }

    pub fn data(out: &mut Vec<u8>, id: u16, payload: &[u8]) {
        let mut b = id.to_le_bytes().to_vec();
        b.extend_from_slice(payload);
        msg(out, b'D', &b);
    }
}

#[cfg(test)]
mod tests {
    use super::write::*;
    use super::*;

    /// A synthetic log: one attitude topic (timestamp, float[2] rates, float roll, padding),
    /// one nested topic, and one param.
    pub fn synthetic(roll_bias: f32) -> Vec<u8> {
        let mut v = header(1_000);
        msg(&mut v, b'F', b"vehicle_attitude:uint64_t timestamp;float[2] rate;float roll;uint8_t[4] _padding0;");
        msg(&mut v, b'F', b"vec2:float x;float y;");
        msg(&mut v, b'F', b"wind:uint64_t timestamp;vec2 w;");
        info_str(&mut v, "sys_name", "PX4");
        let mut p = b"\x0efloat MPC_XY_P".to_vec();
        p.extend_from_slice(&0.95f32.to_le_bytes());
        msg(&mut v, b'P', &p);
        subscribe(&mut v, 0, 1, "vehicle_attitude");
        subscribe(&mut v, 1, 2, "wind");
        for i in 0..10u64 {
            let t_us = 1_000_000 + i * 100_000;
            let mut d = t_us.to_le_bytes().to_vec();
            d.extend_from_slice(&(i as f32).to_le_bytes());
            d.extend_from_slice(&(2.0 * i as f32).to_le_bytes());
            d.extend_from_slice(&(0.1 * i as f32 + roll_bias).to_le_bytes());
            // trailing padding left out, as PX4 does
            data(&mut v, 1, &d);
            let mut w = t_us.to_le_bytes().to_vec();
            w.extend_from_slice(&3.0f32.to_le_bytes());
            w.extend_from_slice(&(-1.0f32).to_le_bytes());
            data(&mut v, 2, &w);
        }
        msg(&mut v, b'L', b"\x34\x40\x42\x0f\0\0\0\0\0hello");
        param(&mut v, "MPC_XY_P", 1.1);
        msg(&mut v, b'O', &120u16.to_le_bytes());
        v
    }

    #[test]
    fn reads_header_definitions_and_data() {
        let u = read(&synthetic(0.0)).unwrap();
        assert_eq!(u.version, 1);
        assert_eq!(u.start_us, 1_000);
        assert_eq!(u.formats.len(), 3);
        assert_eq!(u.formats["vehicle_attitude"][1], Field { ty: "float".into(), array: Some(2), name: "rate".into() });
        assert_eq!(u.info["sys_name"], "PX4");
        assert!((u.params["MPC_XY_P"] - 0.95).abs() < 1e-6, "what it took off with");
        assert!((u.changed[0].to - 1.1).abs() < 1e-6);
        assert_eq!((u.messages[0].t, u.messages[0].level, u.messages[0].text.as_str(), u.gaps[0].seconds), (1., 4, "hello", Some(0.12)));
        let roll = &u.signals["vehicle_attitude.roll"];
        assert_eq!(roll.len(), 10);
        assert_eq!(roll.t[0], 1.0);
        assert!((roll.v[9] - 0.9).abs() < 1e-6);
        assert_eq!(u.signals["vehicle_attitude.rate[1]"].v[3], 6.0);
        assert_eq!(u.signals["wind_1.w.y"].v[0], -1.0);
        assert!(!u.signals.keys().any(|k| k.contains("_padding")));
    }

    #[test]
    fn truncated_file_keeps_what_was_read() {
        let mut b = synthetic(0.0);
        b.truncate(b.len() - 20);
        let u = read(&b).unwrap();
        assert!(u.signals["vehicle_attitude.roll"].len() >= 9);
    }

    /// After a crash PX4 writes a report behind the log and says in the first message where it begins
    /// (https://docs.px4.io/main/en/dev_log/ulog_file_format: flag bits, "appended data"). The last message of the log can
    /// be cut off there. Read straight on, three bytes of the report filled it up, and a temperature of 205 706 272 °C
    /// stood at the end of a real log of PX4's own reader.
    #[test]
    fn a_crash_report_behind_the_log_is_read_as_its_own_part() {
        let whole = synthetic(0.0);
        let roll = read(&whole).unwrap().signals["vehicle_attitude.roll"].clone();
        // One more attitude, with a roll of 999, cut off by three bytes: the report begins right there.
        let mut b = whole.clone();
        let mut d = 99_000_000u64.to_le_bytes().to_vec();
        [1f32, 2., 999.].iter().for_each(|v| d.extend_from_slice(&v.to_le_bytes()));
        data(&mut b, 1, &d);
        let at = b.len() - 3;
        b.truncate(at);
        info_str(&mut b, "hardfault_plain", "Hard fault in task commander");
        msg(&mut b, b'L', b"0\x01\x02\x03\x04\x05\x06\x07\x08It crashed");
        // The flag bits: byte 8 of the message, bit 0, and the first place behind it.
        let flags = 16 + 3;
        b[flags + 8] |= 1;
        b[flags + 16..flags + 24].copy_from_slice(&(at as u64).to_le_bytes());
        let u = read(&b).unwrap();
        // The cut message is left out, so the curve has no value that is half of something else.
        assert_eq!(u.signals["vehicle_attitude.roll"], roll);
        // The report itself is read, and the file is whole.
        assert_eq!(u.info.get("hardfault_plain").map(String::as_str), Some("Hard fault in task commander"));
        assert!(u.messages.iter().any(|m| m.text == "It crashed"));
        assert_eq!(u.unread, None);
    }

    /// The two logs with a crash report of PX4's own reader (https://github.com/PX4/pyulog, folder test, BSD licence).
    /// They are not kept here: give their folder in PILOT_ULOG_SAMPLES.
    #[test]
    #[ignore = "needs the two public files"]
    fn the_crash_reports_of_px4s_own_reader() {
        let Ok(dir) = std::env::var("PILOT_ULOG_SAMPLES") else { return };
        for (name, last) in [("sample_appended.ulg", 42.97), ("sample_appended_multiple.ulg", f64::NAN)] {
            let u = read(&std::fs::read(std::path::Path::new(&dir).join(name)).unwrap()).unwrap();
            assert_eq!(u.unread, None, "{name}");
            if let Some(t) = u.signals.get("sensor_combined.baro_temp_celcius").filter(|_| last.is_finite()) {
                assert!((t.v.last().unwrap() - last).abs() < 0.01, "{name}: the last temperature is {}", t.v.last().unwrap());
            }
        }
    }

    #[test]
    fn a_log_that_stops_in_the_middle_says_so_and_a_whole_one_does_not() {
        let whole = synthetic(0.0);
        assert_eq!(read(&whole).unwrap().unread, None);
        // Two zeros behind the last message, as a logger leaves them that fills its blocks.
        assert_eq!(read(&[&whole[..], &[0, 0]].concat()).unwrap().unread, None);
        // A last message that nobody described is skipped, and the file is whole all the same.
        let mut odd = whole.clone();
        data(&mut odd, 999, &[1, 2, 3]);
        assert_eq!(read(&odd).unwrap().unread, None);
        let cut = read(&whole[..whole.len() - 1]).unwrap().unread.expect("the last message is not whole");
        assert!(!cut.damaged && cut.bytes > 0 && cut.of == whole.len() - 1, "{cut:?}");
        assert_eq!(read(&whole[..whole.len() - 1]).unwrap().into_flight_log().unread, Some(cut), "it goes on to the flight");
    }

    #[test]
    fn refuses_unknown_incompat_flags_and_bad_magic() {
        let mut b = synthetic(0.0);
        b[16 + 3 + 8] = 0b10; // incompat_flags[0], bit 1
        assert_eq!(read(&b).unwrap_err().kind, "unsupported");
        assert!(!is_ulog(b"time,alt\n0,1\n"));
    }

    #[test]
    fn two_ulogs_compare_through_the_engine_report() {
        use crate::compare::{compare_paths, CompareOptions};
        let dir = std::env::temp_dir().join(format!("pilot-ulog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.ulg"), dir.join("b.ulg"));
        std::fs::write(&a, synthetic(0.0)).unwrap();
        std::fs::write(&b, synthetic(0.5)).unwrap();
        let r = compare_paths(&a, &b, None, &CompareOptions { tolerance: 1e-6, limits: vec![] });
        assert_eq!(r.exit, quarter_engine::ExitCode::Different);
        assert_eq!(r.report.changed.len(), 1);
        assert_eq!(r.report.changed[0]["signal"], "vehicle_attitude.roll");
        let roll = r.signals.iter().find(|s| s.signal == "vehicle_attitude.roll").unwrap();
        assert!((roll.max_abs_diff - 0.5).abs() < 1e-6);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_change_of_a_setting_is_kept_with_what_it_was_before() {
        // 6.5 at the start, then 8, back to 6.5, then 7. All of them are exact in a float.
        let mut v = header(0);
        param(&mut v, "MC_ROLL_P", 6.5);
        for x in [8.0, 6.5, 7.0] {
            param(&mut v, "MC_ROLL_P", x);
        }
        let u = read(&v).unwrap();
        assert_eq!(u.changed.iter().map(|c| (c.from, c.to)).collect::<Vec<_>>(), [(6.5, 8.0), (8.0, 6.5), (6.5, 7.0)]);
        assert_eq!(u.params["MC_ROLL_P"], 6.5, "what it took off with");
    }

    /// A setting that stands in the log only since somebody set it in flight: 0.11 is not what the vehicle took off with.
    #[test]
    fn a_setting_first_seen_in_flight_has_no_value_at_the_start() {
        let mut v = synthetic(0.0);
        param(&mut v, "MC_ROLLRATE_P", 0.11);
        let log = read(&v).unwrap().into_flight_log();
        assert_eq!(log.params_unread, ["MC_ROLLRATE_P"]);
        let l = crate::params::Loaded::of_log("f.ulg".into(), &log);
        for at in [None, Some(crate::params::At::Start), Some(crate::params::At::End)] {
            assert!(crate::params::export(&l, at, crate::params::Form::ArduPilot).unwrap_err().contains("MC_ROLLRATE_P"));
        }
    }

    #[test]
    fn one_wrong_time_does_not_silence_the_rest_of_a_signal() {
        // Ten samples, 1.0 s to 1.9 s. The fifth has a damaged time, far ahead. The five after it are good.
        let mut v = header(0);
        msg(&mut v, b'F', b"baro:uint64_t timestamp;float alt;");
        subscribe(&mut v, 0, 1, "baro");
        for i in 0..10u64 {
            let t_us = if i == 4 { 1u64 << 42 } else { 1_000_000 + i * 100_000 };
            let mut d = t_us.to_le_bytes().to_vec();
            d.extend_from_slice(&(i as f32).to_le_bytes());
            data(&mut v, 1, &d);
        }
        let alt = &read(&v).unwrap().signals["baro.alt"];
        assert_eq!(alt.v, [0., 1., 2., 3., 5., 6., 7., 8., 9.], "times {:?}", alt.t);
        assert!((alt.t[8] - 1.9).abs() < 1e-9 && alt.t.windows(2).all(|w| w[1] > w[0]), "{:?}", alt.t);
    }

    #[test]
    fn damage_after_good_data_keeps_the_good_data() {
        // A whole flight, then bytes that look like a definition and are none (a card that failed at the end).
        let mut b = synthetic(0.0);
        msg(&mut b, b'F', &[0xFF, 0xFE, 0xFD]);
        let u = read(&b).expect("the flight before the damage is still there");
        assert_eq!(u.signals["vehicle_attitude.roll"].len(), 10);
        // And it is told: a size of two bytes, a letter for the kind, and the three that are no text.
        assert_eq!(u.unread, Some(Unread { bytes: 6, of: b.len(), damaged: true }));
        // Everything behind the damage counts, also when it was good.
        let whole = b.len();
        msg(&mut b, b'I', b"not looked at any more");
        assert_eq!(read(&b).unwrap().unread, Some(Unread { bytes: b.len() - whole + 6, of: b.len(), damaged: true }));
        // Damage before any data is still a refusal: there is nothing to keep.
        let mut b = header(0);
        msg(&mut b, b'F', &[0xFF, 0xFE, 0xFD]);
        assert_eq!(read(&b).unwrap_err().kind, "bad_format");
    }

    /// A damaged size in the middle: the reader stood inside a message and passed over the rest as kinds that it does not know,
    /// and the log counted as whole.
    #[test]
    fn damage_in_the_middle_is_not_passed_over_in_silence() {
        let mut b = synthetic(0.0);
        let good = b.len();
        b.extend([2, 0, 0x07, 1, 1]);
        b.extend(&synthetic(0.0)[16..]);
        let u = read(&b).unwrap();
        assert_eq!(u.signals["vehicle_attitude.roll"].len(), 10);
        assert_eq!(u.unread, Some(Unread { bytes: b.len() - good, of: b.len(), damaged: true }));
        // A kind that a later version may add is a letter, and it is passed over. So are zeros up to the end.
        let mut b = synthetic(0.0);
        msg(&mut b, b'Z', &[1, 2, 3]);
        b.extend([0; 300]);
        assert_eq!(read(&b).unwrap().unread, None);
    }

    /// Reads `bytes` on another thread and gives it ten seconds. A reader that loops fails here and does not hang the job.
    fn read_in_time(bytes: Vec<u8>) -> Result<Result<ULog, ReadError>, &'static str> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read(&bytes));
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| "the reader did not return in 10 seconds")
    }

    fn hostile(formats: &[&str], sub: &str, payload: &[u8]) -> Vec<u8> {
        let mut b = header(0);
        for f in formats {
            msg(&mut b, b'F', f.as_bytes());
        }
        subscribe(&mut b, 0, 1, sub);
        data(&mut b, 1, payload);
        b
    }

    /// Audit A27: a format of size 0 inside a huge array made the decoder count to 2^64.
    #[test]
    fn a_zero_size_type_in_a_huge_array_is_refused_and_not_looped_on() {
        let b = hostile(&["z:", "t:uint64_t timestamp;z[18446744073709551615] e;"], "t", &[0u8; 8]);
        let r = read_in_time(b).expect("the reader hung");
        assert_eq!(r.unwrap_err().kind, "bad_format");
    }

    /// Audit A27, second way: types of five fields each, 14 deep, were walked 5^14 times for each size.
    #[test]
    fn nested_types_that_blow_up_are_refused_quickly() {
        let mut f: Vec<String> = vec!["a0:uint8_t x;".to_string()];
        for k in 1..=14 {
            let p = k - 1;
            f.push(format!("a{k}:a{p} v;a{p} w;a{p} x;a{p} y;a{p} z;"));
        }
        f.push("t:uint64_t timestamp;a14 e;".to_string());
        let refs: Vec<&str> = f.iter().map(String::as_str).collect();
        let b = hostile(&refs, "t", &[0u8; 8]);
        let r = read_in_time(b).expect("the reader hung");
        assert_eq!(r.unwrap_err().kind, "bad_format");
    }

    /// A huge array in a type that still fits a message made tens of thousands of signals out of each message.
    #[test]
    fn a_type_with_too_many_signals_is_refused() {
        let b = hostile(&["t:uint64_t timestamp;uint8_t[60000] e;"], "t", &[0u8; 8]);
        let e = read_in_time(b).expect("the reader hung").unwrap_err();
        assert!(e.kind == "bad_format" && e.message.contains("signals"), "{e:?}");
    }

    /// A type that is refused costs the log that type and nothing else, and the log says which one and why.
    #[test]
    fn a_bad_type_is_skipped_and_a_good_one_is_still_read() {
        let mut b = header(0);
        msg(&mut b, b'F', b"z:");
        msg(&mut b, b'F', b"bad:uint64_t timestamp;z[5] e;");
        msg(&mut b, b'F', b"good:uint64_t timestamp;float x;");
        subscribe(&mut b, 0, 1, "bad");
        subscribe(&mut b, 0, 2, "good");
        for i in 0..5u64 {
            data(&mut b, 1, &(i * 1000).to_le_bytes());
            data(&mut b, 2, &[&(i * 1000).to_le_bytes()[..], &(i as f32).to_le_bytes()[..]].concat());
        }
        let u = read_in_time(b).expect("the reader hung").unwrap();
        assert_eq!(u.signals["good.x"].len(), 5);
        assert_eq!(u.skipped.len(), 1, "{:?}", u.skipped);
        assert!(u.skipped[0].0 == "bad" && u.skipped[0].1.contains("size 0"), "{:?}", u.skipped);
        assert_eq!(u.into_flight_log().skipped.len(), 1);
    }

    /// Hunt of 23 December: a nested field's name of any length was put in front of every signal of it.
    #[test]
    fn a_field_with_a_very_long_name_is_refused() {
        let mut v = header(0);
        msg(&mut v, b'F', b"i:uint8_t[100] x;");
        msg(&mut v, b'F', format!("o:uint64_t timestamp;i {};", "n".repeat(600)).as_bytes());
        subscribe(&mut v, 0, 1, "o");
        let mut d = 1_000_000u64.to_le_bytes().to_vec();
        d.extend([0u8; 100]);
        data(&mut v, 1, &d);
        assert!(read(&v).is_err());
        // The file of the hunt: a name of 60,000 letters, 4,000 signals under it, and 256 instances. About 61 GB.
        let mut v = header(0);
        msg(&mut v, b'F', b"i:uint8_t[4000] x;");
        msg(&mut v, b'F', format!("o:uint64_t timestamp;i {};", "n".repeat(60_000)).as_bytes());
        for m in 0..=255u8 {
            subscribe(&mut v, m, u16::from(m), "o");
            let mut d = 1_000_000u64.to_le_bytes().to_vec();
            d.extend([0u8; 4000]);
            data(&mut v, u16::from(m), &d);
        }
        let e = read(&v).unwrap_err();
        assert!(e.message.contains("longer than 255"), "{e:?}");
    }

    /// Hunt of 23 December: each instance of a topic made a full new set of signals, with no limit for the whole log.
    #[test]
    fn a_log_keeps_no_more_than_its_limit_of_signals() {
        let mut v = header(0);
        msg(&mut v, b'F', b"i:uint8_t[4000] x;");
        msg(&mut v, b'F', b"o:uint64_t timestamp;i n;");
        for m in 0..20u8 {
            subscribe(&mut v, m, u16::from(m), "o");
            let mut d = 1_000_000u64.to_le_bytes().to_vec();
            d.extend([0u8; 4000]);
            data(&mut v, u16::from(m), &d);
        }
        let u = read(&v).unwrap();
        assert!(u.signals.len() <= 65_536, "{}", u.signals.len());
        assert!(u.skipped.iter().any(|s| s.0 == "o"), "{:?}", u.skipped);
    }
}
