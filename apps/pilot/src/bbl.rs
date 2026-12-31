//! The raw log of Betaflight (.bbl, .bfl), as its flight controller writes it: lines of text that say which fields there
//! are and how each is packed, then frames. A frame I has whole values, a frame P what changed against what was expected.
//! The names of the signals are those of the tables of blackbox_decode. Written from the format as Betaflight's firmware
//! and Blackbox Explorer use it (data version 2), and not yet compared with a file of a real flight.
//!
//! A frame counts only when another frame begins right behind it. Where that does not hold, everything up to the next
//! whole frame is left out, counted and said: the checks then treat the log as having dropouts.

use std::collections::BTreeMap;

use crate::log::{FlightLog, Gap, Message, ReadError, Series};

const PRODUCT: &[u8] = b"H Product:Blackbox flight data recorder";
const MARKERS: &[u8] = b"IPSGHE";

/// How the fields of one kind of frame are packed, and what is expected of each.
#[derive(Default, Clone)]
struct Kind {
    names: Vec<String>,
    signed: Vec<bool>,
    predictor: Vec<u8>,
    encoding: Vec<u8>,
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

/// The lowest `bits` bits of a number, with its sign.
fn extend(v: u32, bits: u32) -> i64 {
    i64::from(((v << (32 - bits)) as i32) >> (32 - bits))
}

impl Cursor<'_> {
    fn byte(&mut self) -> Option<u32> {
        let v = self.b.get(self.at)?;
        self.at += 1;
        Some(u32::from(*v))
    }

    /// A number in bytes of 7 bits, the lowest first. The top bit says that another byte follows.
    fn unsigned(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.byte()?;
            v |= (b & 0x7f) << (7 * i);
            if b < 128 {
                return Some(v);
            }
        }
        None
    }

    /// The same with the sign in the lowest bit.
    fn signed(&mut self) -> Option<i64> {
        let v = self.unsigned()?;
        Some(i64::from((v >> 1) as i32 ^ -((v & 1) as i32)))
    }

    /// Whole bytes, the lowest first, with the sign of the top one.
    fn little(&mut self, n: u32) -> Option<i64> {
        let mut v = 0u32;
        for i in 0..n {
            v |= self.byte()? << (8 * i);
        }
        Some(extend(v, 8 * n))
    }

    /// Three values behind one byte that says their size.
    fn tag2_3s32(&mut self) -> Option<[i64; 3]> {
        let mut lead = self.byte()?;
        Some(match lead >> 6 {
            0 => [extend(lead >> 4, 2), extend(lead >> 2, 2), extend(lead, 2)],
            1 => {
                let next = self.byte()?;
                [extend(lead, 4), extend(next >> 4, 4), extend(next, 4)]
            }
            2 => {
                let (b, c) = (self.byte()?, self.byte()?);
                [extend(lead, 6), extend(b, 6), extend(c, 6)]
            }
            _ => {
                let mut v = [0; 3];
                for x in &mut v {
                    *x = self.little((lead & 3) + 1)?;
                    lead >>= 2;
                }
                v
            }
        })
    }

    /// Four values behind one byte, packed in halves of bytes, the high half first.
    fn tag8_4s16(&mut self) -> Option<[i64; 4]> {
        let mut selector = self.byte()?;
        // A half of a byte that was read and not yet used.
        let mut half: Option<u32> = None;
        let mut v = [0; 4];
        for x in &mut v {
            let size = [0, 1, 2, 4][(selector & 3) as usize];
            selector >>= 2;
            let mut n = 0u32;
            for _ in 0..size {
                let nibble = match half.take() {
                    Some(h) => h,
                    None => {
                        let b = self.byte()?;
                        half = Some(b & 15);
                        b >> 4
                    }
                };
                n = (n << 4) | nibble;
            }
            *x = if size == 0 { 0 } else { extend(n, 4 * size) };
        }
        Some(v)
    }

    /// The values of a frame as they are packed, before what was expected of them is added.
    fn frame(&mut self, encoding: &[u8]) -> Option<Vec<i64>> {
        let n = encoding.len();
        let mut out = Vec::with_capacity(n + 8);
        while out.len() < n {
            let i = out.len();
            match encoding[i] {
                0 => out.push(self.signed()?),
                1 => out.push(i64::from(self.unsigned()?)),
                3 => out.push(-extend(self.unsigned()?, 14)),
                6 => {
                    let group = encoding[i..].iter().take(8).take_while(|e| **e == 6).count();
                    if group == 1 {
                        out.push(self.signed()?);
                    } else {
                        let there = self.byte()?;
                        for k in 0..group {
                            out.push(if there & (1 << k) != 0 { self.signed()? } else { 0 });
                        }
                    }
                }
                7 => out.extend(self.tag2_3s32()?),
                8 => out.extend(self.tag8_4s16()?),
                9 => out.push(0),
                _ => return None,
            }
        }
        out.truncate(n);
        Some(out)
    }
}

struct Settings {
    main_i: Kind,
    main_p: Kind,
    /// The slow, GPS and home frames: read past, so that the next one is found.
    other: BTreeMap<u8, Kind>,
    every_i: i64,
    p_num: i64,
    p_den: i64,
    min_throttle: i64,
    motor_low: i64,
    vbat_ref: i64,
    params: BTreeMap<String, f64>,
    firmware: String,
}

fn settings(c: &mut Cursor) -> Result<Settings, String> {
    let mut lines = BTreeMap::new();
    while c.b[c.at..].starts_with(b"H ") {
        let end = c.b[c.at..].iter().position(|b| *b == b'\n').ok_or("the file ends inside its first lines")?;
        let line = String::from_utf8_lossy(&c.b[c.at + 2..c.at + end]);
        if let Some((k, v)) = line.trim_end().split_once(':') {
            lines.insert(k.to_string(), v.to_string());
        }
        c.at += end + 1;
    }
    let list = |k: &str| -> Vec<String> { lines.get(k).map_or_else(Vec::new, |v| v.split(',').map(|s| s.trim().to_string()).collect()) };
    let numbers = |k: &str| -> Vec<u8> { list(k).iter().map(|s| s.parse().unwrap_or(255)).collect() };
    let one = |k: &str, or: i64| lines.get(k).and_then(|v| v.split(',').next()).and_then(|v| v.trim().parse().ok()).unwrap_or(or);
    let kind = |names: &str, packed: &str| Kind {
        names: list(&format!("Field {names} name")),
        signed: list(&format!("Field {names} signed")).iter().map(|s| s == "1").collect(),
        predictor: numbers(&format!("Field {packed} predictor")),
        encoding: numbers(&format!("Field {packed} encoding")),
    };
    let main_i = kind("I", "I");
    // A frame P has the names and signs of a frame I.
    let main_p = kind("I", "P");
    let n = main_i.names.len();
    let whole = |k: &Kind| k.predictor.len() == n && k.encoding.len() == n && k.signed.len() == n;
    if n == 0 || !whole(&main_i) || !whole(&main_p) {
        return Err("its first lines do not say what its frames hold".into());
    }
    if one("Data version", 2) != 2 {
        return Err("it has a data version other than 2".into());
    }
    if let Some(e) = main_i.encoding.iter().chain(&main_p.encoding).find(|e| ![0, 1, 3, 6, 7, 8, 9].contains(*e)) {
        return Err(format!("it packs a field in way number {e}, which Pilot does not read"));
    }
    let other = [(b'S', "S"), (b'G', "G"), (b'H', "H")].into_iter().map(|(m, k)| (m, kind(k, k))).filter(|(_, k)| !k.encoding.is_empty()).collect();
    let (p_num, p_den) = match lines.get("P interval").and_then(|v| v.split_once('/')) {
        Some((a, b)) => (a.trim().parse::<i64>().unwrap_or(1), b.trim().parse::<i64>().unwrap_or(1)),
        None => (1, one("P interval", 1)),
    };
    let mut params = BTreeMap::new();
    for (k, v) in &lines {
        if k.starts_with("Field ") {
            continue;
        }
        let parts: Vec<&str> = v.split(',').collect();
        if ["rollPID", "pitchPID", "yawPID"].contains(&k.as_str()) {
            for (name, x) in ["P", "I", "D"].iter().zip(&parts) {
                if let Ok(x) = x.trim().parse::<f64>() {
                    params.insert(format!("{k}_{name}"), x);
                }
            }
        } else if parts.len() == 1 {
            if let Some(x) = parts[0].trim().parse::<f64>().ok().filter(|x| x.is_finite()) {
                params.insert(k.replace(' ', "_"), x);
            }
        }
    }
    Ok(Settings {
        main_i,
        main_p,
        other,
        every_i: one("I interval", 32).max(1),
        p_num: i64::max(p_num, 1),
        p_den: i64::max(p_den, 1),
        min_throttle: one("minthrottle", 1000),
        motor_low: one("motorOutput", 0),
        vbat_ref: one("vbatref", 0),
        params,
        firmware: lines.get("Firmware revision").cloned().unwrap_or_default(),
    })
}

/// One flight of the file.
struct Flown {
    set: Settings,
    /// The values of the main fields, frame by frame.
    rows: Vec<Vec<i64>>,
    /// The time in µs after which frames were left out, once for each stretch.
    lost: Vec<i64>,
}

fn flight(bytes: &[u8]) -> Result<Flown, String> {
    let mut c = Cursor { b: bytes, at: 0 };
    let set = settings(&mut c)?;
    let place = |name: &str| set.main_i.names.iter().position(|n| n == name);
    let time = place("time").ok_or("it has no time field")?;
    let turn = place("loopIteration").ok_or("it has no loopIteration field")?;
    let motor = place("motor[0]");
    let (mut rows, mut lost): (Vec<Vec<i64>>, Vec<i64>) = (vec![], vec![]);
    // The last two frames that the next one is expected from: none after a loss, until a whole frame.
    let mut history: Option<(Vec<i64>, Vec<i64>)> = None;
    // The turn and the time of the last frame that was taken.
    let mut last: Option<(i64, i64)> = None;
    let mut losing = false;
    while c.at < bytes.len() {
        let start = c.at;
        let marker = bytes[start];
        c.at += 1;
        let next_is_a_frame = |c: &Cursor| c.b.get(c.at).is_none_or(|b| MARKERS.contains(b));
        let good = match marker {
            b'I' | b'P' => {
                let kind = if marker == b'I' { &set.main_i } else { &set.main_p };
                match c.frame(&kind.encoding) {
                    Some(raw) if next_is_a_frame(&c) => {
                        // The turns of the loop that are not logged by the rate of logging.
                        let skipped = last.map_or(0, |(i, _)| (1..=set.every_i + set.p_den).take_while(|k| ((i + k) % set.every_i + set.p_num - 1) % set.p_den >= set.p_num).count() as i64);
                        let mut now = vec![0i64; raw.len()];
                        for (k, v) in raw.iter().enumerate() {
                            let (a, b) = history.as_ref().map_or((0, 0), |(a, b)| (a[k], b[k]));
                            let expected = match kind.predictor[k] {
                                1 => a,
                                2 => 2 * a - b,
                                3 => (a + b) / 2,
                                4 => set.min_throttle,
                                5 => motor.map_or(0, |m| now[m]),
                                6 => a + 1 + skipped,
                                8 => 1500,
                                9 => set.vbat_ref,
                                11 => set.motor_low,
                                _ => 0,
                            };
                            let sum = v.wrapping_add(expected);
                            now[k] = if set.main_i.signed[k] { i64::from(sum as i32) } else { i64::from(sum as u32) };
                        }
                        if marker == b'P' && history.is_none() {
                            // Nothing to add its changes to.
                            true
                        } else if last.is_some_and(|(i, t)| now[turn] <= i || now[time] <= t || now[time] - t > 10_000_000) {
                            false
                        } else {
                            history = Some(match history.take() {
                                Some((a, _)) if marker == b'P' => (now.clone(), a),
                                _ => (now.clone(), now.clone()),
                            });
                            last = Some((now[turn], now[time]));
                            losing = false;
                            rows.push(now);
                            true
                        }
                    }
                    _ => false,
                }
            }
            b'S' | b'G' | b'H' => set.other.get(&marker).is_some_and(|k| c.frame(&k.encoding).is_some()) && next_is_a_frame(&c),
            b'E' => match c.byte() {
                Some(0 | 15) => c.unsigned().is_some(),
                Some(30) => c.unsigned().is_some() && c.unsigned().is_some(),
                Some(13) => match c.byte() {
                    Some(f) if f > 127 => c.little(4).is_some(),
                    Some(_) => c.signed().is_some(),
                    None => false,
                },
                // Logging was stopped and goes on: the turn and the time where it does.
                Some(14) => match (c.unsigned(), c.unsigned()) {
                    (Some(i), Some(t)) => {
                        history = None;
                        last = Some((i64::from(i) - 1, i64::from(t) - 1));
                        true
                    }
                    _ => false,
                },
                Some(255) => break,
                _ => false,
            },
            _ => false,
        };
        if !good {
            if !losing {
                lost.push(last.map_or(0, |(_, t)| t));
                losing = true;
            }
            history = None;
            c.at = start + 1;
            while c.at < bytes.len() && bytes[c.at] != b'I' {
                c.at += 1;
            }
        }
    }
    if rows.is_empty() {
        return Err("no frame of it could be read".into());
    }
    Ok(Flown { set, rows, lost })
}

/// Reads the longest flight of a file.
pub fn read(bytes: &[u8]) -> Result<FlightLog, ReadError> {
    let begins: Vec<usize> = (0..bytes.len()).filter(|i| bytes[*i..].starts_with(PRODUCT)).collect();
    let parts: Vec<Result<Flown, String>> = begins.iter().enumerate().map(|(i, a)| flight(&bytes[*a..begins.get(i + 1).copied().unwrap_or(bytes.len())])).collect();
    let flights = parts.len();
    let mut why = String::from("it holds no flight");
    let mut best: Option<Flown> = None;
    for p in parts {
        match p {
            Ok(f) if best.as_ref().is_none_or(|b| f.rows.len() > b.rows.len()) => best = Some(f),
            Ok(_) => {}
            Err(e) => why = e,
        }
    }
    let Some(Flown { set, rows, lost }) = best else {
        return Err(ReadError::new("unsupported", format!("it is a raw Betaflight log, which Pilot could not read: {why}. Make a table of it with the program blackbox_decode, then open that .csv file")));
    };
    let time = set.main_i.names.iter().position(|n| n == "time").unwrap_or(0);
    let t: Vec<f64> = rows.iter().map(|r| r[time] as f64 * 1e-6).collect();
    let volts = if set.vbat_ref > 1000 { 0.01 } else { 0.1 };
    let mut signals = BTreeMap::new();
    for (k, name) in set.main_i.names.iter().enumerate() {
        if name == "time" || name == "loopIteration" {
            continue;
        }
        let (name, per) = match name.as_str() {
            "vbatLatest" => ("vbatLatest (V)".to_string(), volts),
            "amperageLatest" => ("amperageLatest (A)".to_string(), 0.01),
            _ => (name.clone(), 1.),
        };
        signals.insert(name, Series { t: t.clone(), v: rows.iter().map(|r| r[k] as f64 * per).collect() });
    }
    let first = t.first().copied().unwrap_or(0.);
    let mut messages = vec![];
    if !set.firmware.is_empty() {
        messages.push(Message { t: first, level: 6, text: format!("Firmware: {}", set.firmware) });
    }
    if flights > 1 {
        messages.push(Message { t: first, level: 5, text: format!("The file holds {flights} flights. The longest is shown.") });
    }
    let gaps: Vec<Gap> = lost.iter().map(|us| Gap { t: (*us as f64 * 1e-6).max(first), seconds: None, count: 1 }).collect();
    for g in &gaps {
        messages.push(Message { t: g.t, level: 4, text: "Frames that could not be read are not shown from here.".into() });
    }
    Ok(FlightLog { signals, params: set.params, messages, gaps, ..FlightLog::default() })
}

/// A short raw log of a made-up quad: 40 s with the rates, the setpoints, the gyro before and after its filter and the
/// motors. The log says itself that it is made up.
pub fn example() -> Vec<u8> {
    let mut v = PRODUCT.to_vec();
    v.extend_from_slice(b" by Nicholas Sherlock\n");
    let mut names = vec!["loopIteration".to_string(), "time".to_string()];
    for (name, n) in [("setpoint", 4), ("gyroUnfilt", 3), ("gyroADC", 3), ("motor", 4)] {
        names.extend((0..n).map(|i| format!("{name}[{i}]")));
    }
    let n = names.len();
    let all = |first: &str, second: &str, rest: &str| [first.to_string(), second.to_string()].into_iter().chain(std::iter::repeat_n(rest.to_string(), n - 2)).collect::<Vec<_>>().join(",");
    for line in [
        "Data version:2".to_string(),
        "Firmware revision:Example data, not a real flight".to_string(),
        "I interval:32".to_string(),
        "P interval:1".to_string(),
        "rollPID:45,80,40".to_string(),
        "pitchPID:47,84,46".to_string(),
        "yawPID:45,80,0".to_string(),
        format!("Field I name:{}", names.join(",")),
        format!("Field I signed:{}", all("0", "0", "1")),
        format!("Field I predictor:{}", all("0", "0", "0")),
        format!("Field I encoding:{}", all("1", "1", "0")),
        format!("Field P predictor:{}", all("6", "2", "1")),
        format!("Field P encoding:{}", all("9", "0", "0")),
    ] {
        v.extend_from_slice(format!("H {line}\n").as_bytes());
    }
    let unsigned = |v: &mut Vec<u8>, mut x: u32| {
        while x > 127 {
            v.push((x as u8 & 0x7f) | 0x80);
            x >>= 7;
        }
        v.push(x as u8);
    };
    let signed = |v: &mut Vec<u8>, x: i64| unsigned(v, ((x as i32) << 1 ^ (x as i32) >> 31) as u32);
    let axes: Vec<(Vec<f64>, Vec<f64>)> = [30., 26., 12.].iter().enumerate().map(|(i, k)| crate::rateloop::simulate(*k, 40., 21 + i as u64)).collect();
    let mut before: Vec<i64> = vec![];
    let mut older = 0i64;
    let (mut turn, mut filtered) = (0., [0.; 3]);
    for i in 0..axes[0].0.len() {
        let gas = 0.45 + 0.25 * (i as f64 / 250. * 0.35).sin();
        turn += 2. * std::f64::consts::PI * (20. + 130. * gas) / 250.;
        let shake = 12. * gas * f64::sin(turn);
        let mut now: Vec<i64> = vec![i as i64, 1_000_000 + 4000 * i as i64];
        now.extend(axes.iter().map(|a| (a.0[i] * 200.).round() as i64));
        now.push((gas * 1000.).round() as i64);
        let raw: Vec<f64> = axes.iter().map(|a| a.1[i] * 200. + shake).collect();
        now.extend(raw.iter().map(|x| x.round() as i64));
        for (f, x) in filtered.iter_mut().zip(&raw) {
            *f += 0.5 * (x - *f);
        }
        now.extend(filtered.iter().map(|x: &f64| x.round() as i64));
        now.extend((0..4).map(|m| 200 + (gas * 1600.).round() as i64 + m));
        if i % 32 == 0 {
            v.push(b'I');
            unsigned(&mut v, now[0] as u32);
            unsigned(&mut v, now[1] as u32);
            now[2..].iter().for_each(|x| signed(&mut v, *x));
            older = now[1];
        } else {
            v.push(b'P');
            signed(&mut v, now[1] - (2 * before[1] - older));
            now.iter().zip(&before).skip(2).for_each(|(x, was)| signed(&mut v, x - was));
            older = before[1];
        }
        before = now;
    }
    v.extend_from_slice(b"E\xffEnd of log\0");
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packings_are_read() {
        let mut c = Cursor { b: &[0x00, 0x01, 0x02, 0xac, 0x02], at: 0 };
        assert_eq!((c.signed(), c.signed(), c.signed(), c.unsigned()), (Some(0), Some(-1), Some(1), Some(300)));
        // Two bits each: 1, -1, -2. Then four bits: -1, 7, -8.
        let mut c = Cursor { b: &[0b00_01_11_10, 0x4f, 0x78], at: 0 };
        assert_eq!((c.tag2_3s32(), c.tag2_3s32()), (Some([1, -1, -2]), Some([-1, 7, -8])));
        // Nothing, four bits (3), eight bits (-2) and sixteen bits (0x1234), one half behind the other.
        let mut c = Cursor { b: &[0b11_10_01_00, 0x3f, 0xe1, 0x23, 0x40], at: 0 };
        assert_eq!(c.tag8_4s16(), Some([0, 3, -2, 0x1234]));
        let mut c = Cursor { b: &[0b101, 0x02, 0x01], at: 0 };
        assert_eq!(c.frame(&[6, 6, 6]), Some(vec![1, 0, -1]));
    }

    #[test]
    fn the_example_is_read_back_whole_and_a_damaged_stretch_is_left_out() {
        let bytes = example();
        let log = crate::log::read_bytes(&bytes, None).unwrap();
        let g = &log.signals["gyroADC[0]"];
        assert_eq!((g.v.len(), log.gaps.len(), log.params["rollPID_D"]), (10_000, 0, 40.));
        assert!((g.t[1] - g.t[0] - 0.004).abs() < 1e-9);
        assert_eq!(log.signals["motor[3]"].v[0] - log.signals["motor[0]"].v[0], 3.);
        let mut broken = bytes.clone();
        let middle = broken.len() / 2;
        broken[middle..middle + 40].fill(0xee);
        let log = read(&broken).unwrap();
        assert_eq!(log.gaps.len(), 1);
        let left = log.signals["gyroADC[0]"].v.len();
        assert!(left > 9900 && left < 10_000, "{left}");
        assert!(read(b"H Product:Blackbox flight data recorder by Nicholas Sherlock\n").unwrap_err().message.contains("raw Betaflight log"));
    }
}
