//! `pilot compare` of two recordings whose signals are the same, and that differ in what is in no signal: a list of more than 32
//! values, a text, a number after the first 20,000, or the first of two numbers at one moment. And `pilot derive` names the topics
//! that were not read.
//!
//! NO REAL RECORDING IS USED. The files are MADE BY THIS TEST, byte by byte, in the layout of an MCAP file.

mod round9_common;
use pilot::compare::{CompareOptions, FlightCompare, Limit, compare_paths};
use round9_common::{ask, folder, once};

fn text(s: &str) -> Vec<u8> {
    [&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat()
}

fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    [&[op][..], &(body.len() as u64).to_le_bytes(), &body].concat()
}

/// A topic: its name, how its messages are written, their description, and the message of each second.
struct Topic<'a>(&'a str, &'a str, &'a str, Vec<Vec<u8>>);

/// `by` is the name of the program that wrote the file: with a different one the files differ, and their messages do not.
fn mcap(by: &str, topics: &[Topic]) -> Vec<u8> {
    let mut v = [b"\x89MCAP0\r\n".to_vec(), rec(1, &[&text(""), &text(by)])].concat();
    for (i, Topic(name, how, about, messages)) in topics.iter().enumerate() {
        let id = (i as u16 + 1).to_le_bytes();
        let none = 0u16.to_le_bytes();
        if !about.is_empty() {
            v.extend(rec(3, &[&id, &text(&format!("demo_msgs/msg/K{i}")), &text("ros2msg"), &text(about)]));
        }
        v.extend(rec(4, &[&id, if about.is_empty() { &none } else { &id }, &text(name), &text(how), &0u32.to_le_bytes()]));
        for (k, m) in messages.iter().enumerate() {
            let t = ((1 + k as u64) * 1_000_000_000).to_le_bytes();
            v.extend(rec(5, &[&id, &0u32.to_le_bytes(), &t, &t, m]));
        }
    }
    v.extend(rec(15, &[&0u32.to_le_bytes()]));
    v.extend(rec(2, &[&[0; 20]]));
    v.extend(b"\x89MCAP0\r\n");
    v
}

/// Three messages of a laser: `top` metres, and 360 ranges of 1 m, but `at_200` in the last message at place 200.
fn scan(top: f32, at_200: f32) -> Topic<'static> {
    let one = |last: bool| {
        let ranges = (0..360).flat_map(|i| if last && i == 200 { at_200 } else { 1f32 }.to_le_bytes()).collect::<Vec<u8>>();
        [&[0u8, 1, 0, 0][..], &top.to_le_bytes(), &360u32.to_le_bytes(), &ranges].concat()
    };
    Topic("/scan", "cdr", "float32 top\nfloat32[] ranges\n", vec![one(false), one(false), one(true)])
}

/// Three messages in JSON.
fn json(name: &'static str, last: &str) -> Topic<'static> {
    let first = br#"{"v": 1, "mode": "auto"}"#.to_vec();
    Topic(name, "json", "", vec![first.clone(), first, last.as_bytes().to_vec()])
}

fn compared(a: &[u8], b: &[u8], limits: &[&str]) -> FlightCompare {
    let d = folder();
    let (x, y) = (d.join("a.mcap"), d.join("b.mcap"));
    std::fs::write(&x, a).unwrap();
    std::fs::write(&y, b).unwrap();
    let r = compare_paths(&x, &y, None, &CompareOptions { tolerance: 0., limits: limits.iter().map(|l| Limit::parse(l).unwrap()).collect() });
    std::fs::remove_dir_all(&d).ok();
    r
}

const OPEN: &str = "not checked: no difference was seen in what was compared";

#[test]
fn one_range_of_a_laser_scan_is_not_the_same() {
    let old = mcap("one", &[scan(9., 1.), json("/nav", r#"{"v": 1, "mode": "auto"}"#)]);
    let r = compared(&old, &mcap("one", &[scan(9., 5.), json("/nav", r#"{"v": 1, "mode": "auto"}"#)]), &["scan.top:0:10"]);
    let said = r.verdict();
    assert_eq!(r.exit.code(), 5, "{said}");
    // The text of /nav is not compared either. Its bytes are the same, so only the scan is named.
    assert!(said.starts_with(OPEN) && said.contains("compared only in part: /scan. ") && !said.contains("/nav") && !r.all_compared(), "{said}");
    // The limit is about a signal that was read.
    assert!(r.words().contains("[passed] scan.top"), "{}", r.words());
    // The same messages in a different file are the same, and so is one file with itself.
    for by in ["one", "two"] {
        let r = compared(&old, &mcap(by, &[scan(9., 1.), json("/nav", r#"{"v": 1, "mode": "auto"}"#)]), &[]);
        assert_eq!((r.exit.code(), r.verdict().as_str()), (0, "same"));
    }
    // A number that differs is a difference, and a limit that fails is a FAIL.
    let far = mcap("one", &[scan(8., 5.), json("/nav", r#"{"v": 1, "mode": "auto"}"#)]);
    assert_eq!((compared(&old, &far, &[]).exit.code(), compared(&old, &far, &["scan.top:0:5"]).exit.code()), (1, 3));
}

#[test]
fn a_text_that_differs_is_not_the_same() {
    let r = compared(&mcap("one", &[json("/nav", r#"{"v": 1, "mode": "auto"}"#)]), &mcap("one", &[json("/nav", r#"{"v": 1, "mode": "land"}"#)]), &[]);
    let said = r.verdict();
    assert!(r.exit.code() == 5 && said.starts_with(OPEN) && said.contains("compared only in part: /nav. "), "{said}");
}

/// 625 lists of 32 numbers are the 20,000 signals that Pilot reads. The number of /late comes after them.
#[test]
fn a_number_after_the_first_20_000_is_not_the_same() {
    let lists: String = (0..625).map(|i| format!("float64[32] a{i}\n")).collect();
    let file = |by: &str, late: f64| mcap(by, &[Topic("/wide", "cdr", &lists, vec![[&[0u8, 1, 0, 0][..], &[0; 160_000]].concat()]), Topic("/late", "cdr", "float64 x\n", vec![[&[0u8, 1, 0, 0][..], &late.to_le_bytes()].concat()])]);
    let r = compared(&file("one", 1.), &file("one", 2.), &[]);
    let said = r.verdict();
    assert!(r.exit.code() == 5 && said.starts_with(OPEN) && said.contains("compared only in part: /late. "), "{said}");
    let r = compared(&file("one", 1.), &file("two", 1.), &[]);
    assert_eq!((r.exit.code(), r.verdict().as_str()), (0, "same"));
}

/// Two channels of the name /nav write at the same three moments, so the signal nav.v holds the numbers of the second one only.
#[test]
fn a_number_that_another_of_its_moment_replaces_is_not_the_same() {
    let nav = |v: u8| Topic("/nav", "json", "", vec![format!("{{\"v\": {v}}}").into_bytes(); 3]);
    let old = mcap("one", &[nav(1), nav(7)]);
    let r = compared(&old, &mcap("one", &[nav(2), nav(7)]), &[]);
    let said = r.verdict();
    assert!(r.exit.code() == 5 && said.starts_with(OPEN) && said.contains("compared only in part: /nav. "), "{said}");
    let r = compared(&old, &mcap("two", &[nav(1), nav(7)]), &[]);
    assert_eq!((r.exit.code(), r.verdict().as_str()), (0, "same"));
}

/// The signal is there at each time, so the answer is whole and the code is 0. The topic is named all the same.
#[test]
fn derive_names_a_topic_that_was_not_read() {
    let nav = || json("/nav", r#"{"v": 1, "mode": "auto"}"#);
    for (topics, said) in [(vec![nav()], false), (vec![nav(), Topic("/camera", "flatbuffer", "", vec![vec![1, 2, 3]])], true)] {
        let d = folder();
        std::fs::write(d.join("a.mcap"), mcap("one", &topics)).unwrap();
        let o = ask(&d, &["derive"], &["a.mcap", "--let", "twice = 2 * nav.v"]);
        let words = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), words.contains("Topics not read: /camera (")), (Some(0), said), "{words}");
        let (code, _, j) = once(&d, &["derive"], &["a.mcap", "--let", "twice = 2 * nav.v"]);
        assert_eq!((code, j["not_read"].is_string(), j["signals"][0]["max"].as_f64()), (Some(0), said, Some(2.)), "{j}");
        std::fs::remove_dir_all(&d).ok();
    }
}
