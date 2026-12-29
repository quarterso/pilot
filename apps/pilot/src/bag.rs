//! Recordings of robots, MCAP files and ROS bags, as flight logs: the numbers of every topic over time, what the robot
//! wrote, and roll, pitch and yaw wherever there is a quaternion.

use std::collections::BTreeMap;

use quarter_bag::{Bag, Helpers};

use crate::log::{FlightLog, Message, ReadError, Series};

pub const HELPERS: Helpers = Helpers { unpack, json };

fn unpack(kind: &str, b: &[u8], size: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let read = |r: &mut dyn Read| { let mut v = Vec::with_capacity(size.min(64 << 20)); r.take(size as u64 + 1).read_to_end(&mut v).map(|_| v).map_err(|e| e.to_string()) };
    match kind {
        "lz4" => read(&mut lz4_flex::frame::FrameDecoder::new(b)),
        "zstd" => zstd::stream::read::Decoder::new(b).map_err(|e| e.to_string()).and_then(|mut d| read(&mut d)),
        k => Err(format!("it is packed with {k}, which is not read yet")),
    }
}

/// The bytes of a path in a message past which nothing under it is read. No shorter than the longest name that is shown.
const MOST_PATH: usize = 1_024;

fn json(b: &[u8]) -> Vec<(String, f64)> {
    fn walk(v: &serde_json::Value, path: &str, out: &mut Vec<(String, f64)>) {
        use serde_json::Value as V;
        // A name this long is not shown, so what stands under it is not built: a key of 1 MB over 20,000 numbers was
        // 20 GB. One number stands for them all, so that the reader of the bag still says that some are left out.
        if path.len() > MOST_PATH {
            out.push((path.into(), 0.));
            return;
        }
        let join = |k: &str| {
            let k: String = k.chars().take(MOST_PATH + 1).collect();
            if path.is_empty() { k } else { format!("{path}.{k}") }
        };
        match v {
            V::Number(n) => out.extend(n.as_f64().map(|n| (path.to_string(), n))),
            V::Bool(b) => out.push((path.into(), f64::from(u8::from(*b)))),
            V::Object(m) => m.iter().for_each(|(k, v)| walk(v, &join(k), out)),
            V::Array(a) if a.len() <= 32 => a.iter().enumerate().for_each(|(i, v)| walk(v, &format!("{path}[{i}]"), out)),
            _ => {}
        }
    }
    let mut out = vec![];
    match serde_json::from_slice(b) {
        Ok(v) => walk(&v, "", &mut out),
        // The reader of the bag knows by this that the message was lost.
        Err(_) => out.push((String::new(), f64::NAN)),
    }
    out
}

pub fn read(b: &[u8]) -> Result<FlightLog, ReadError> {
    quarter_bag::read(b, HELPERS).map(log).map_err(|e| ReadError::new("bad_format", e))
}

/// The same from the disk, a piece at a time: the file can be larger than the memory.
pub fn read_path(path: &std::path::Path) -> Result<FlightLog, ReadError> {
    quarter_bag::read_path(path, HELPERS).map(log).map_err(|e| ReadError::new("bad_format", e))
}

/// Roll, pitch and yaw in degrees.
fn angles(x: f64, y: f64, z: f64, w: f64) -> [f64; 3] {
    // The length is near one, not one: with it in the sums, the angles are those of the turn itself.
    let n = w * w + x * x + y * y + z * z;
    if !(n > 0.) {
        return [f64::NAN; 3];
    }
    let roll = (2. * (w * x + y * z)).atan2(n - 2. * (x * x + y * y));
    let pitch = (2. * (w * y - z * x) / n).clamp(-1., 1.).asin();
    let yaw = (2. * (w * z + x * y)).atan2(n - 2. * (y * y + z * z));
    [roll, pitch, yaw].map(f64::to_degrees)
}

pub fn log(bag: Bag) -> FlightLog {
    let mut out = FlightLog { stack: "ROS", ..FlightLog::default() };
    let mut back = 0f64;
    for c in bag.channels {
        // A recorder can write two messages in the wrong order, and a clock can be set back. Nothing is thrown away: they
        // are put in the order of their time.
        let mut all: Vec<(f64, f64)> = c.t.into_iter().zip(c.v).collect();
        let late = all.windows(2).map(|w| w[0].0 - w[1].0).fold(0., f64::max);
        if late > 0. {
            back = back.max(late);
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        // Two messages of one moment: the later one holds. The first is then in no signal, so `compare` has to know.
        let (mut t, mut v): (Vec<f64>, Vec<f64>) = (Vec::with_capacity(all.len()), Vec::with_capacity(all.len()));
        let mut lost = false;
        for (a, b) in all {
            match t.last() {
                Some(l) if a == *l => {
                    let held = v.last_mut().expect("as long as t");
                    lost |= held.to_bits() != b.to_bits();
                    *held = b;
                }
                _ => { t.push(a); v.push(b) }
            }
        }
        if lost {
            let of = bag.topics.iter().filter(|x| c.name.strip_prefix(x.name.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')));
            out.partly.extend(of.map(|x| x.name.clone()));
        }
        out.signals.insert(c.name.trim_start_matches('/').to_string(), Series { t, v });
    }
    let turned: Vec<(String, [Series; 3])> = out.signals.keys().filter_map(|k| k.strip_suffix(".w")).filter_map(|base| {
        let get = |a: &str| out.signals.get(&format!("{base}.{a}"));
        let (x, y, z, w) = (get("x")?, get("y")?, get("z")?, get("w")?);
        let n = [x.v.len(), y.v.len(), z.v.len(), w.v.len()].into_iter().min()?;
        // Only what is a turn: four numbers whose squares add up to one.
        let whole = (0..n).step_by((n / 50).max(1)).all(|i| ((x.v[i].powi(2) + y.v[i].powi(2) + z.v[i].powi(2) + w.v[i].powi(2)) - 1.).abs() < 0.02);
        if !whole || n == 0 {
            return None;
        }
        let mut s = [(); 3].map(|()| Series { t: w.t[..n].to_vec(), v: Vec::with_capacity(n) });
        for i in 0..n {
            angles(x.v[i], y.v[i], z.v[i], w.v[i]).into_iter().zip(&mut s).for_each(|(a, s)| s.v.push(a));
        }
        Some((base.to_string(), s))
    }).collect();
    for (base, s) in turned {
        for (name, s) in ["roll", "pitch", "yaw"].into_iter().zip(s) {
            out.signals.insert(format!("{base}.{name}, °"), s);
        }
    }
    // A topic with messages, none of which was read. One that was read in part is named below, with a doubt of its own.
    for t in bag.topics.iter().filter(|t| t.count > 0 && !bag.broken.contains(&t.name)) {
        if let Some(why) = t.closed.as_ref().filter(|_| !out.undecoded.iter().any(|(n, _)| *n == t.name)) {
            out.undecoded.push((t.name.clone(), why.clone()));
        }
    }
    // Of these a second channel with the same name was read: its numbers are only a part of what the topic had.
    let part = |name: &str| bag.topics.iter().any(|t| t.name == name && t.count > 0 && t.closed.is_none());
    let mut in_part: Vec<(String, String)> = vec![];
    for (name, why) in out.undecoded.iter_mut().filter(|(n, _)| part(n)) {
        in_part.push((name.clone(), why.clone()));
        *why = format!("only a part was read: {why}");
    }
    let mut info: BTreeMap<String, String> = bag.facts;
    info.insert("firmware".into(), format!("ROS recording, {} topics", bag.topics.len()));
    for t in &bag.topics {
        if let Some(why) = &t.closed {
            let what = if in_part.iter().any(|p| p.0 == t.name) { "a part of " } else { "" };
            out.messages.push(Message { t: 0., level: 5, text: format!("{what}{} was not read: {why}", t.name) });
        }
        // Where the checks of a flight find what they look for.
        let name = t.name.trim_start_matches('/');
        if t.kind.ends_with("/BatteryState") && out.signals.contains_key(&format!("{name}.voltage")) {
            // The second battery is a channel of its own: see [`crate::cells::recorded`].
            let n = info.keys().filter(|k| k.starts_with("battery signal")).count();
            info.insert(if n == 0 { "battery signal".into() } else { format!("battery signal {}", n + 1) }, format!("{name}.voltage"));
        }
    }
    if back > 0.1 {
        out.messages.push(Message { t: 0., level: 4, text: format!("The clock of the recording went back by {back:.1} s. The messages are shown in the order of their time, so two moments can lie over each other") });
    }
    out.messages.extend(bag.left.into_iter().map(|text| Message { t: 0., level: 4, text }));
    // The signals of the topics that have messages which could not be read.
    let has = |signal: &str, topic: &str| signal.strip_prefix(topic.trim_start_matches('/')).is_some_and(|rest| rest.starts_with('.'));
    out.silent = bag.broken.iter().filter(|t| !out.signals.keys().any(|k| has(k, t))).cloned().collect();
    let of = |signal: &str| bag.broken.iter().chain(in_part.iter().map(|p| &p.0)).any(|t| has(signal, t));
    let unsure: Vec<String> = out.signals.keys().filter(|k| of(k)).cloned().collect();
    if let Some(d) = bag.doubt {
        // Which topic the lost messages were of cannot be told: any signal may be missing values.
        // A cut end and a message that could not be read before it: that one is a hole.
        let holes = bag.holes || !unsure.is_empty();
        let (lost, fix) = if holes {
            ("messages may be missing in it", "Copy the recording again. If the copy is the same, the recording itself is damaged")
        } else {
            ("its last messages were not read", "Copy the recording again. If the copy is the same, stop the recorder before the power goes")
        };
        out.holes = holes;
        out.cut = Some(crate::log::Cut { signals: None, dropped: true, why: format!("the recording is incomplete ({d}), so {lost}"), fix: fix.into() });
        out.messages.push(Message { t: bag.seconds, level: 4, text: format!("The file is incomplete: {d}") });
    } else if !unsure.is_empty() {
        out.holes = true;
        let mut why = vec![];
        let mut fix = vec![];
        if !bag.broken.is_empty() {
            why.push(format!("some messages of {} are not built as the recording says, so numbers of them may be missing", bag.broken.join(", ")));
            fix.push("Copy the recording again. If the copy is the same, record this topic again");
        }
        if !in_part.is_empty() {
            let named: Vec<String> = in_part.iter().take(3).map(|(t, why)| format!("{t} ({})", why.trim_end_matches('.').chars().take(200).collect::<String>())).collect();
            let more = if in_part.len() > 3 { format!(" and {} more", in_part.len() - 3) } else { String::new() };
            why.push(format!("only a part of the messages of {}{more} could be read, so numbers of them may be missing", named.join(", ")));
            fix.push("Record such a topic with one kind of message that Pilot reads: ROS, protobuf or JSON");
        }
        out.cut = Some(crate::log::Cut { signals: Some(unsure), dropped: true, why: why.join(", and "), fix: fix.join(". ") });
    }
    out.messages.extend(bag.lines.into_iter().map(|l| Message { t: l.t, level: match l.level { 50.. => 2, 40.. => 3, 30.. => 4, 20.. => 6, _ => 7 }, text: if l.who.is_empty() { l.text } else { format!("{}: {}", l.who, l.text) } }));
    out.info = info;
    out.partly.extend(bag.partly);
    out.partly.sort();
    out.partly.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarter_bag::{Channel, Topic};

    #[test]
    fn a_recording_becomes_a_log() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let c = |n: &str, v: &[f64]| Channel { name: n.into(), t: vec![0., 1., 1., 0.5], v: v.to_vec() };
        let b = Bag { channels: vec![c("/imu.q.x", &[0.; 4]), c("/imu.q.y", &[0.; 4]), c("/imu.q.z", &[half; 4]), c("/imu.q.w", &[half; 4]), c("/b.voltage", &[16., 15., 14., 3.]), c("/n.w", &[5.; 4])], topics: vec![Topic { name: "/b".into(), kind: "sensor_msgs/msg/BatteryState".into(), count: 4, closed: None }, Topic { name: "/x".into(), kind: "y".into(), count: 1, closed: Some("it is odd".into()) }], ..Bag::default() };
        let l = log(b);
        assert_eq!(l.signals["b.voltage"], Series { t: vec![0., 0.5, 1.], v: vec![16., 3., 14.] });
        assert!((l.signals["imu.q.yaw, °"].v[0] - 90.).abs() < 1e-9 && l.signals["imu.q.roll, °"].v[0].abs() < 1e-9);
        assert!(!l.signals.contains_key("n.yaw, °"));
        assert_eq!((l.info["battery signal"].as_str(), l.messages[0].text.as_str()), ("b.voltage", "/x was not read: it is odd"));
        assert!(l.messages[1].text.starts_with("The clock of the recording went back by 0.5 s"));
        assert_eq!(l.undecoded, [("/x".to_string(), "it is odd".to_string())]);
    }

    /// A topic without a message has nothing that was not read, and one that was read in part has its own doubt.
    #[test]
    fn only_topics_that_were_passed_over_are_undecoded() {
        let t = |name: &str, count: u64, closed: Option<&str>| Topic { name: name.into(), kind: "y".into(), count, closed: closed.map(String::from) };
        let b = Bag { topics: vec![t("/a", 0, Some("odd")), t("/b", 2, Some("some")), t("/c", 2, None), t("/d", 1, Some("odd")), t("/d", 3, Some("odd"))], broken: vec!["/b".into()], ..Bag::default() };
        assert_eq!(log(b).undecoded, [("/d".to_string(), "odd".to_string())]);
    }

    /// Two channels have the name /imu, and one of them cannot be read. The numbers of the other are not all that the topic had.
    /// /gps was read in full, and nothing is in doubt there.
    #[test]
    fn a_topic_that_was_read_in_part_is_in_doubt() {
        let t = |name: &str, count: u64, closed: Option<&str>| Topic { name: name.into(), kind: "y".into(), count, closed: closed.map(String::from) };
        let c = |n: &str| Channel { name: n.into(), t: vec![0., 1.], v: vec![5., 6.] };
        let of = |unread: u64| log(Bag { channels: vec![c("/imu.x"), c("/imu2.x"), c("/gps.x")], topics: vec![t("/gps", 2, None), t("/imu", 2, None), t("/imu", unread, Some("it is odd")), t("/imu2", 2, None)], ..Bag::default() });
        let l = of(1);
        let cut = l.cut.as_ref().unwrap();
        assert_eq!(cut.signals, Some(vec!["imu.x".to_string()]));
        assert!(l.holes && cut.dropped && cut.why.contains("only a part of the messages of /imu (it is odd) could be read"), "{}", cut.why);
        assert_eq!(l.undecoded, [("/imu".to_string(), "only a part was read: it is odd".to_string())]);
        assert_eq!(l.messages[0].text, "a part of /imu was not read: it is odd");
        // The second channel is only named in the file and has no message: nothing is missing.
        let l = of(0);
        assert!(l.cut.is_none() && !l.holes && l.undecoded.is_empty());
    }

    /// Every message of /cam is damaged, so no signal of it can be in doubt. Two recordings are not the same by what is left.
    /// The numbers of /a are 5 and 6 in both.
    #[test]
    fn a_topic_of_which_no_number_was_read_leaves_a_compare_open() {
        let t = |name: &str, closed: Option<&str>| Topic { name: name.into(), kind: "y".into(), count: 2, closed: closed.map(String::from) };
        let of = |broken: bool| log(Bag { channels: vec![Channel { name: "/a.x".into(), t: vec![0., 1.], v: vec![5., 6.] }], topics: vec![t("/a", None), t("/cam", broken.then_some("odd"))], broken: broken.then(|| "/cam".to_string()).into_iter().collect(), ..Bag::default() });
        let compared = |l: &FlightLog| crate::compare::compare(l, l, &Default::default());
        assert_eq!((of(false).silent.len(), compared(&of(false)).exit.code()), (0, 0));
        let l = of(true);
        assert_eq!(l.silent, ["/cam".to_string()]);
        let c = compared(&l);
        assert_eq!(c.exit.code(), 5, "{}", c.verdict());
        assert!(c.verdict().contains("not read, so not compared: /cam (no number of it was read") && !c.all_compared(), "{}", c.verdict());
    }

    /// /a has 1 and then 2 at second 1: only the 2 is in the signal. /b has 3 twice there, so nothing of it is lost.
    #[test]
    fn a_number_that_another_of_its_moment_replaces_names_the_topic() {
        let t = |name: &str| Topic { name: name.into(), kind: "y".into(), count: 3, closed: None };
        let c = |n: &str, v: [f64; 3]| Channel { name: n.into(), t: vec![1., 1., 2.], v: v.to_vec() };
        let l = log(Bag { channels: vec![c("/a.x", [1., 2., 3.]), c("/a.y", [4., 5., 6.]), c("/b.x", [3., 3., 4.])], topics: vec![t("/a"), t("/b")], ..Bag::default() });
        assert_eq!(l.signals["a.x"], Series { t: vec![1., 2.], v: vec![2., 3.] });
        assert_eq!(l.partly, ["/a".to_string()]);
    }

    #[test]
    fn packed_parts_open() {
        use std::io::Write;
        let text = b"the same words, the same words, the same words".repeat(20);
        let mut e = lz4_flex::frame::FrameEncoder::new(vec![]);
        e.write_all(&text).unwrap();
        assert_eq!(unpack("lz4", &e.finish().unwrap(), text.len()).unwrap(), text);
        assert_eq!(unpack("zstd", &zstd::encode_all(&text[..], 1).unwrap(), text.len()).unwrap(), text);
        assert!(unpack("zstd", b"no", 5).is_err() && unpack("bz2", b"", 0).is_err());
        assert!(matches!(&json(br#"{"a": "#)[..], [(path, v)] if path.is_empty() && v.is_nan()), "a message that is no JSON");
        assert!(json(br#"{"a": "no number"}"#).is_empty());
        assert_eq!(json(br#"{"a": {"b": 1.5, "c": [1, true]}, "d": "x"}"#), [("a.b".to_string(), 1.5), ("a.c[0]".into(), 1.), ("a.c[1]".into(), 1.)]);
    }

    #[test]
    fn a_quaternion_a_little_too_long_still_gives_its_angles() {
        // Yaw about z, then pitch about y, with half angles: q = qz * qy = (w: cy cp, x: -sy sp, y: cy sp, z: sy cp).
        // Its squares add up to 1.019 here, which this reader takes as a turn; the turn is the same one.
        let (pitch, yaw) = (80f64, 30f64);
        let (p, y) = (pitch.to_radians() / 2., yaw.to_radians() / 2.);
        let k = 1.019f64.sqrt();
        let got = angles(-y.sin() * p.sin() * k, y.cos() * p.sin() * k, y.sin() * p.cos() * k, y.cos() * p.cos() * k);
        assert!(got[0].abs() < 1e-6 && (got[1] - pitch).abs() < 1e-6 && (got[2] - yaw).abs() < 1e-6, "{got:?}");
        // Four zeros are no turn at all: that is not "level, heading north".
        assert!(angles(0., 0., 0., 0.).iter().all(|a| a.is_nan()));
    }

    #[test]
    fn a_very_long_key_is_not_copied_in_front_of_every_number() {
        let inner: Vec<String> = (0..20).map(|i| format!("\"a{i}\":1")).collect();
        let out = json(format!("{{\"{}\":{{{}}},\"x\":2}}", "k".repeat(1 << 20), inner.join(",")).as_bytes());
        assert!(out.iter().map(|o| o.0.len()).sum::<usize>() < 10_000);
        assert!(out.iter().any(|o| o.0.len() > 1_024), "the long one is still there, so that it is counted as left out");
        assert!(out.iter().any(|o| o == &("x".to_string(), 2.)));
    }
}
