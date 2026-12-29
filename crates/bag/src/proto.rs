//! Messages of protobuf. The file holds their description as a message of protobuf itself, so that is read first.

use std::collections::HashMap;

use crate::Sink;

#[derive(Debug, Clone)]
struct Field {
    name: String,
    kind: u8,
    /// The full name of the message it holds.
    of: String,
    many: bool,
    /// Not sending it says something: it is no zero then.
    bare: bool,
}

#[derive(Debug)]
pub struct Layout {
    name: String,
    all: HashMap<String, HashMap<u32, Field>>,
}

/// The fields of a message: their number, and what they hold.
enum Wire<'a> {
    Number(u64),
    Eight([u8; 8]),
    Bytes(&'a [u8]),
    Four([u8; 4]),
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (x, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(x & 127) << (7 * i).min(63);
        if x & 128 == 0 {
            return Some(v);
        }
    }
    None
}

fn next<'a>(b: &mut &'a [u8]) -> Option<(u32, Wire<'a>)> {
    let tag = varint(b)?;
    let mut take = |n: usize| { let (a, r) = b.split_at_checked(n)?; *b = r; Some(a) };
    let w = match tag & 7 {
        0 => Wire::Number(varint(b)?),
        1 => Wire::Eight(take(8)?.try_into().ok()?),
        5 => Wire::Four(take(4)?.try_into().ok()?),
        2 => {
            let n = usize::try_from(varint(b)?).ok()?;
            let (a, r) = b.split_at_checked(n)?;
            *b = r;
            Wire::Bytes(a)
        }
        _ => return None,
    };
    Some((u32::try_from(tag >> 3).ok()?, w))
}

fn bytes<'a>(mut b: &'a [u8], want: u32) -> Vec<&'a [u8]> {
    let mut out = vec![];
    while let Some((n, w)) = next(&mut b) {
        if let (true, Wire::Bytes(x)) = (n == want, w) {
            out.push(x);
        }
    }
    out
}

fn word(b: &[u8], want: u32) -> String {
    bytes(b, want).last().map(|x| String::from_utf8_lossy(x).into_owned()).unwrap_or_default()
}

fn number(mut b: &[u8], want: u32) -> u64 {
    let mut out = 0;
    while let Some((n, w)) = next(&mut b) {
        if let (true, Wire::Number(x)) = (n == want, w) {
            out = x;
        }
    }
    out
}

/// Whether a field is there at all.
fn has(mut b: &[u8], want: u32) -> bool {
    while let Some((n, _)) = next(&mut b) {
        if n == want {
            return true;
        }
    }
    false
}

impl Layout {
    pub fn new(name: &str, set: &[u8]) -> Result<Layout, String> {
        fn message(b: &[u8], outer: &str, all: &mut HashMap<String, HashMap<u32, Field>>, plain: bool, deep: usize) {
            let full = if outer.is_empty() { word(b, 1) } else { format!("{outer}.{}", word(b, 1)) };
            let fields = bytes(b, 2).into_iter().map(|f| (number(f, 3) as u32, Field { name: word(f, 1), kind: number(f, 5) as u8, of: word(f, 6).trim_start_matches('.').into(), many: number(f, 4) == 3, bare: !plain || has(f, 9) })).collect();
            all.insert(full.clone(), fields);
            if deep < 20 {
                bytes(b, 3).into_iter().for_each(|m| message(m, &full, all, plain, deep + 1));
            }
        }
        let mut all = HashMap::new();
        for file in bytes(set, 1) {
            let package = word(file, 2);
            // Only in proto3 does a field that was not sent mean zero, and there not for one that is optional or one of
            // several.
            let plain = word(file, 12) == "proto3";
            bytes(file, 4).into_iter().for_each(|m| message(m, &package, &mut all, plain, 0));
        }
        if !all.contains_key(name) {
            return Err(format!("the file does not say how {name} is built"));
        }
        Ok(Layout { name: name.into(), all })
    }

    /// The bytes that the descriptions of the fields take.
    pub fn size(&self) -> usize {
        self.all.iter().map(|(name, fields)| name.len() + size_of::<HashMap<u32, Field>>() + fields.values().map(|f| size_of::<Field>() + f.name.len() + f.of.len()).sum::<usize>()).sum()
    }

    pub fn read(&mut self, data: &[u8], topic: &str, to: &mut Sink) -> bool {
        self.message(&self.name, data, topic, to, 0).is_some()
    }

    fn message(&self, name: &str, mut b: &[u8], path: &str, to: &mut Sink, deep: usize) -> Option<()> {
        let fields = self.all.get(name)?;
        let time = matches!(name, "google.protobuf.Timestamp" | "google.protobuf.Duration");
        if time {
            let v = number(b, 1) as i64 as f64 + number(b, 2) as i64 as f64 * 1e-9;
            let s = to.slot(path);
            to.put(s, v);
            return Some(());
        }
        let mut seen: HashMap<u32, usize> = HashMap::new();
        while !b.is_empty() {
            let (n, w) = next(&mut b)?;
            let Some(f) = fields.get(&n) else {
                to.passed = true;
                continue;
            };
            let i = seen.entry(n).or_insert(0);
            let at = |i: usize| if f.many { format!("{path}.{}[{i}]", f.name) } else { format!("{path}.{}", f.name) };
            if f.many && *i >= 32 {
                to.passed = true;
                continue;
            }
            match w {
                Wire::Bytes(x) if f.kind == 11 => {
                    if deep < 40 {
                        self.message(&f.of, x, &at(*i), to, deep + 1)?;
                    } else {
                        to.passed = true;
                    }
                    *i += 1;
                }
                // Words and raw bytes are no numbers.
                Wire::Bytes(x) if matches!(f.kind, 9 | 12) => to.passed |= !x.is_empty(),
                Wire::Bytes(mut x) => {
                    // Many numbers in one piece. Long ones are pictures and clouds.
                    if x.len() > 8 * 64 {
                        to.passed = true;
                        continue;
                    }
                    while !x.is_empty() && *i < 32 {
                        let w = match f.kind {
                            1 | 6 | 16 => { let (a, r) = x.split_at_checked(8)?; x = r; Wire::Eight(a.try_into().ok()?) }
                            2 | 7 | 15 => { let (a, r) = x.split_at_checked(4)?; x = r; Wire::Four(a.try_into().ok()?) }
                            _ => Wire::Number(varint(&mut x)?),
                        };
                        let s = to.slot(&at(*i));
                        to.put(s, value(f.kind, &w)?);
                        *i += 1;
                    }
                    to.passed |= !x.is_empty();
                }
                w => {
                    let s = to.slot(&at(*i));
                    to.put(s, value(f.kind, &w)?);
                    *i += 1;
                }
            }
        }
        // What is not written is zero: a reader that leaves it out would draw a line over the gap.
        for (_, f) in fields.iter().filter(|(n, f)| !f.many && !f.bare && !matches!(f.kind, 9..=12) && !seen.contains_key(n)) {
            let s = to.slot(&format!("{path}.{}", f.name));
            to.put(s, 0.);
        }
        Some(())
    }
}

fn value(kind: u8, w: &Wire) -> Option<f64> {
    let zigzag = |v: u64| ((v >> 1) as i64 ^ -((v & 1) as i64)) as f64;
    Some(match (kind, w) {
        (1, Wire::Eight(b)) => f64::from_le_bytes(*b),
        (6, Wire::Eight(b)) => u64::from_le_bytes(*b) as f64,
        (16, Wire::Eight(b)) => i64::from_le_bytes(*b) as f64,
        (2, Wire::Four(b)) => f64::from(f32::from_le_bytes(*b)),
        (7, Wire::Four(b)) => f64::from(u32::from_le_bytes(*b)),
        (15, Wire::Four(b)) => f64::from(i32::from_le_bytes(*b)),
        (3 | 5 | 14, Wire::Number(v)) => *v as i64 as f64,
        (17 | 18, Wire::Number(v)) => zigzag(*v),
        (4 | 8 | 13, Wire::Number(v)) => *v as f64,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(n: u32, b: &[u8]) -> Vec<u8> {
        let n = [(n << 3 | 2) as u8];
        let long = if b.len() < 128 { vec![b.len() as u8] } else { vec![b.len() as u8 | 128, (b.len() >> 7) as u8] };
        [&n[..], &long, b].concat()
    }

    #[test]
    fn a_message_is_read_by_its_own_description() {
        let field = |name: &str, n: u8, kind: u8, many: bool, of: &str| put(2, &[put(1, name.as_bytes()), vec![3 << 3, n, 4 << 3, if many { 3 } else { 1 }, 5 << 3, kind], if of.is_empty() { vec![] } else { put(6, of.as_bytes()) }].concat());
        let pose = put(4, &[put(1, b"Pose"), field("x", 1, 1, false, ""), field("n", 2, 17, false, ""), field("at", 3, 11, false, ".google.protobuf.Timestamp"), field("list", 4, 2, true, ""), field("name", 5, 9, false, "")].concat());
        // A range that a sensor did not send is no range of zero: field 9 of a description names the group it is one of.
        let maybe = put(4, &[put(1, b"Range"), put(2, &[put(1, b"metres"), vec![3 << 3, 1, 4 << 3, 1, 5 << 3, 1, 9 << 3, 0]].concat()), field("beam", 2, 1, false, "")].concat());
        let set = [put(1, &[put(2, b"demo"), pose, maybe, vec![12 << 3 | 2, 6], b"proto3".to_vec()].concat()), put(1, &[put(2, b"google.protobuf"), put(4, &[put(1, b"Timestamp"), field("seconds", 1, 3, false, ""), field("nanos", 2, 5, false, "")].concat())].concat())].concat();
        let mut l = Layout::new("demo.Pose", &set).unwrap();
        let mut to = Sink { t: 1., ..Sink::default() };
        let list: Vec<u8> = [1f32, 2.].iter().flat_map(|v| v.to_le_bytes()).collect();
        let m = [vec![9], 2.5f64.to_le_bytes().to_vec(), vec![2 << 3, 3], put(3, &[1 << 3, 7, 2 << 3, 100]), put(4, &list), put(5, b"me")].concat();
        assert!(l.read(&m, "/p", &mut to));
        let get = |to: &Sink, n: &str| to.channels.iter().find(|c| c.name == n).map(|c| c.v.clone()).unwrap_or_else(|| panic!("{n}"));
        assert_eq!((get(&to, "/p.x"), get(&to, "/p.n"), get(&to, "/p.list[1]")), (vec![2.5], vec![-2.], vec![2.]));
        assert!((get(&to, "/p.at")[0] - 7.0000001).abs() < 1e-9);
        // Nothing written is zero.
        assert!(l.read(&[], "/p", &mut to));
        assert_eq!(get(&to, "/p.x"), [2.5, 0.]);
        let mut r = Layout::new("demo.Range", &set).unwrap();
        assert!(r.read(&[], "/r", &mut to));
        assert_eq!(get(&to, "/r.beam"), [0.]);
        assert!(!to.channels.iter().any(|c| c.name == "/r.metres"));
        assert!(Layout::new("demo.Other", &set).is_err());
        for n in 0..m.len() {
            let _ = l.read(&m[..n], "/q", &mut to);
        }
    }

    /// 32 numbers of a list are channels and a 33rd is not. Nor are words that are not empty, or a field that the description does not
    /// have. Field 1 is a double, 4 a list of floats and 5 a text.
    #[test]
    fn what_is_in_no_channel_is_told() {
        let field = |name: &str, n: u8, kind: u8, many: u8| put(2, &[put(1, name.as_bytes()), vec![3 << 3, n, 4 << 3, many, 5 << 3, kind]].concat());
        let set = put(1, &[put(2, b"demo"), put(4, &[put(1, b"P"), field("x", 1, 1, 1), field("list", 4, 2, 3), field("name", 5, 9, 1)].concat())].concat());
        let mut l = Layout::new("demo.P", &set).unwrap();
        let mut passed = |m: &[u8]| {
            let mut to = Sink::default();
            assert!(l.read(m, "/p", &mut to));
            to.passed
        };
        let x = [&[9u8][..], &2.5f64.to_le_bytes()].concat();
        let list = |n: usize| put(4, &vec![0; 4 * n]);
        assert_eq!([passed(&x), passed(&put(5, b"")), passed(&list(32))], [false; 3]);
        // 129 floats are 516 bytes, over the 512 of a list that is looked into. The last is field 7 with the number 1.
        assert_eq!([passed(&put(5, b"me")), passed(&list(33)), passed(&list(129)), passed(&[7 << 3, 1])], [true; 4]);
    }
}
