//! Round 3, row 5: a ROS 1 bag and a ROS 2 .db3, from the file to the answer, as the MCAP file is in round2_logs.rs.
//!
//! NO REAL RECORDING IS USED. Both files are MADE BY THIS TEST, byte by byte, in the layout of the formats (the ROS 1 bag
//! format 2.0 of the ROS wiki, and the SQLite file format of sqlite.org, with the tables that rosbag2 writes). Real
//! SQLite reads the .db3 file. No ROS tool opened them.
//!
//! Both hold two topics: /nav (std_msgs Float64, field `data`, 30 messages 0.1 s apart, 50 m, with the last one told
//! by the test) and /other (the same kind, always 500). A limit 0 to 100 on nav.data must be answered by /nav alone: a
//! reader that took the topic read last would see 500 and fail every file.

use std::path::{Path, PathBuf};
use std::process::Command;

fn put_as(bytes: &[u8], name: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-round3rec-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn out(o: std::process::Output) -> (Option<i32>, String) {
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn flight(f: &Path) -> (Option<i32>, String) {
    out(Command::new(env!("CARGO_BIN_EXE_pilot")).arg("flight").arg(f).output().unwrap())
}

fn compare(a: &Path, b: &Path) -> (Option<i32>, String) {
    out(Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(["--limit", "nav.data:0:100"]).output().unwrap())
}

// ---------- ROS 1 bag

const MAGIC: &[u8] = b"#ROSBAG V2.0\n";

fn head(f: &[(&str, &[u8])]) -> Vec<u8> {
    let b: Vec<u8> = f.iter().flat_map(|(k, v)| { let mut one = ((k.len() + 1 + v.len()) as u32).to_le_bytes().to_vec(); one.extend(k.as_bytes()); one.push(b'='); one.extend(*v); one }).collect();
    let mut o = (b.len() as u32).to_le_bytes().to_vec();
    o.extend(b);
    o
}

fn rec(f: &[(&str, &[u8])], d: &[u8]) -> Vec<u8> {
    let mut v = head(f);
    v.extend((d.len() as u32).to_le_bytes());
    v.extend(d);
    v
}

/// A bag in two chunks. Messages 0 to 14 are in the first, 15 to 29 in the second; message i is at 1 + 0.1 i s. /nav is 50
/// m except message 0 (`first`) and message 29 (`last`); /other is 500. After the chunks come the connections and the index
/// of each chunk, where the head says (index_pos).
fn bag(first: f64, last: f64) -> Vec<u8> {
    bag_and_split(first, last).0
}

/// The bag, and where its first chunk ends: a cut there is between two parts, with no part of a record missing.
fn bag_and_split(first: f64, last: f64) -> (Vec<u8>, usize, usize) {
    let (zero, one) = (0u32.to_le_bytes(), 1u32.to_le_bytes());
    let conn = |id: &[u8; 4], topic: &[u8]| {
        let c = head(&[("topic", topic), ("type", b"std_msgs/Float64"), ("md5sum", b"0123456789abcdef0123456789abcdef"), ("message_definition", b"float64 data\n")]);
        rec(&[("op", &[7]), ("conn", id), ("topic", topic)], &c[4..])
    };
    let chunk = |range: std::ops::Range<u32>| {
        let mut inside = [conn(&zero, b"/nav"), conn(&one, b"/other")].concat();
        for i in range {
            let time = [(1 + i / 10).to_le_bytes(), ((i % 10) * 100_000_000).to_le_bytes()].concat();
            let nav = if i == 0 { first } else if i == 29 { last } else { 50. };
            inside.extend(rec(&[("op", &[2]), ("conn", &zero), ("time", &time)], &nav.to_le_bytes()));
            inside.extend(rec(&[("op", &[2]), ("conn", &one), ("time", &time)], &500f64.to_le_bytes()));
        }
        rec(&[("op", &[5]), ("compression", b"none"), ("size", &(inside.len() as u32).to_le_bytes())], &inside)
    };
    let (c1, c2) = (chunk(0..15), chunk(15..30));
    let header = |index_pos: u64| rec(&[("op", &[3]), ("index_pos", &index_pos.to_le_bytes()), ("conn_count", &2u32.to_le_bytes()), ("chunk_count", &2u32.to_le_bytes())], &[b' '; 64]);
    let index_at = (MAGIC.len() + header(0).len() + c1.len() + c2.len()) as u64;
    let info = |pos: u64, n: u32| rec(&[("op", &[6]), ("ver", &1u32.to_le_bytes()), ("chunk_pos", &pos.to_le_bytes()), ("start_time", &[0; 8]), ("end_time", &[0; 8]), ("count", &2u32.to_le_bytes())], &[zero, n.to_le_bytes(), one, n.to_le_bytes()].concat());
    let p1 = (MAGIC.len() + header(0).len()) as u64;
    let all = [MAGIC.to_vec(), header(index_at), c1.clone(), c2, conn(&zero, b"/nav"), conn(&one, b"/other"), info(p1, 15), info(p1 + c1.len() as u64, 15)].concat();
    (all, (p1 as usize) + c1.len(), index_at as usize)
}

#[test]
fn a_ros_1_bag_is_opened_and_held_against_a_limit() {
    let (ok, high_last, high_first) = (put_as(&bag(50., 50.), "ok.bag"), put_as(&bag(50., 150.), "high_last.bag"), put_as(&bag(150., 50.), "high_first.bag"));
    let (code, out) = flight(&ok);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("ROS recording, 2 topics"), "{out}");
    assert_eq!(compare(&ok, &ok).0, Some(0));
    // /other is 500 all through and has its own name: the limit on nav.data is answered by /nav, from each chunk.
    let (code, out) = compare(&ok, &high_last);
    assert_eq!(code, Some(3), "message 29 (second chunk) was 150 m: {out}");
    assert!(out.contains("nav.data"), "{out}");
    let (code, out) = compare(&ok, &high_first);
    assert_eq!(code, Some(3), "message 0 (first chunk) was 150 m: {out}");
}

/// A bag has no end mark. Its head says that it has two chunks. A copy that stops between them is not whole, and no limit
/// passes on it; a limit that was crossed in what is there stays crossed.
#[test]
fn a_ros_1_bag_cut_between_its_chunks_is_not_passed() {
    let ok = put_as(&bag(50., 50.), "ok.bag");
    let (b, at, index_at) = bag_and_split(50., 50.);
    let cut = put_as(&b[..at], "cut.bag");
    let (code, out) = compare(&ok, &cut);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("cut") || out.contains("incomplete"), "{out}");
    // 150 m in the first chunk: that is in what is there.
    let hot = bag(150., 50.);
    let (code, out) = compare(&ok, &put_as(&hot[..at], "cut2.bag"));
    assert_eq!(code, Some(3), "{out}");
    // Cut in the middle of a record of the second chunk.
    let (code, out) = compare(&ok, &put_as(&b[..at + 200], "cut3.bag"));
    assert_eq!(code, Some(5), "{out}");
    // Only the index after the chunks is gone: every message is there, as the head counts them.
    let index_less = put_as(&b[..index_at], "noindex.bag");
    let (code, out) = compare(&ok, &index_less);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(flight(&put_as(MAGIC, "empty.bag")).0, Some(2));
}

// ---------- ROS 2, SQLite

enum V<'a> {
    Null,
    Int(i64),
    Text(&'a str),
    Blob(&'a [u8]),
}

fn varint(mut n: u64) -> Vec<u8> {
    if n < 128 {
        return vec![n as u8];
    }
    let mut parts = vec![];
    while n > 0 {
        parts.push((n & 0x7f) as u8);
        n >>= 7;
    }
    parts.reverse();
    let last = parts.len() - 1;
    parts[..last].iter_mut().for_each(|p| *p |= 0x80);
    parts
}

fn record(vals: &[V]) -> Vec<u8> {
    let (mut types, mut body) = (vec![], vec![]);
    for v in vals {
        match v {
            V::Null => types.extend(varint(0)),
            V::Int(i) => { types.extend(varint(6)); body.extend(i.to_be_bytes()) }
            V::Text(s) => { types.extend(varint(13 + 2 * s.len() as u64)); body.extend(s.as_bytes()) }
            V::Blob(b) => { types.extend(varint(12 + 2 * b.len() as u64)); body.extend(*b) }
        }
    }
    assert!(types.len() < 120);
    [varint(1 + types.len() as u64), types, body].concat()
}

/// A page of 4096 bytes that holds the rows of one table (a leaf of a b-tree). `at` is 100 on the first page.
fn leaf(rows: &[(u64, Vec<u8>)], at: usize) -> Vec<u8> {
    let mut page = vec![0u8; 4096];
    let (mut end, mut ptrs) = (4096usize, vec![]);
    for (rowid, r) in rows {
        let cell = [varint(r.len() as u64), varint(*rowid), r.clone()].concat();
        end -= cell.len();
        page[end..end + cell.len()].copy_from_slice(&cell);
        ptrs.push(end as u16);
    }
    assert!(end > at + 8 + 2 * rows.len(), "the rows do not fit in a page");
    page[at] = 0x0d;
    page[at + 3..at + 5].copy_from_slice(&(rows.len() as u16).to_be_bytes());
    page[at + 5..at + 7].copy_from_slice(&(end as u16).to_be_bytes());
    for (i, p) in ptrs.iter().enumerate() {
        page[at + 8 + 2 * i..at + 10 + 2 * i].copy_from_slice(&p.to_be_bytes());
    }
    page
}

/// A .db3 as rosbag2 lays it out (the tables topics and messages), in three pages: the list of tables, the topics, the messages.
/// Message i of /nav (topic 1) is at 1 + 0.1 i s; /other (topic 2) is 500.
fn db3(first: f64, last: f64) -> Vec<u8> {
    let topics = "CREATE TABLE topics(id INTEGER PRIMARY KEY,name TEXT NOT NULL,type TEXT NOT NULL,serialization_format TEXT NOT NULL,offered_qos_profiles TEXT NOT NULL)";
    let messages = "CREATE TABLE messages(id INTEGER PRIMARY KEY,topic_id INTEGER NOT NULL,timestamp INTEGER NOT NULL, data BLOB NOT NULL)";
    let mut page1 = leaf(&[(1, record(&[V::Text("table"), V::Text("topics"), V::Text("topics"), V::Int(2), V::Text(topics)])), (2, record(&[V::Text("table"), V::Text("messages"), V::Text("messages"), V::Int(3), V::Text(messages)]))], 100);
    let h = &mut page1[..100];
    h[..16].copy_from_slice(b"SQLite format 3\0");
    h[16..18].copy_from_slice(&4096u16.to_be_bytes());
    h[18] = 1;
    h[19] = 1;
    (h[21], h[22], h[23]) = (64, 32, 32);
    h[24..28].copy_from_slice(&1u32.to_be_bytes());
    h[28..32].copy_from_slice(&3u32.to_be_bytes());
    h[40..44].copy_from_slice(&1u32.to_be_bytes());
    h[44..48].copy_from_slice(&4u32.to_be_bytes());
    h[56..60].copy_from_slice(&1u32.to_be_bytes());
    h[92..96].copy_from_slice(&1u32.to_be_bytes());
    h[96..100].copy_from_slice(&3_045_000u32.to_be_bytes());
    let page2 = leaf(&[(1, record(&[V::Null, V::Text("/nav"), V::Text("std_msgs/msg/Float64"), V::Text("cdr"), V::Text("")])), (2, record(&[V::Null, V::Text("/other"), V::Text("std_msgs/msg/Float64"), V::Text("cdr"), V::Text("")]))], 0);
    let cdr = |x: f64| [&[0u8, 1, 0, 0][..], &x.to_le_bytes()].concat();
    let mut rows = vec![];
    for i in 0..30i64 {
        let t = 1_000_000_000 + i * 100_000_000;
        let nav = if i == 0 { first } else if i == 29 { last } else { 50. };
        rows.push((2 * i as u64 + 1, record(&[V::Null, V::Int(1), V::Int(t), V::Blob(&cdr(nav))])));
        rows.push((2 * i as u64 + 2, record(&[V::Null, V::Int(2), V::Int(t), V::Blob(&cdr(500.))])));
    }
    [page1, page2, leaf(&rows, 0)].concat()
}

#[test]
fn a_ros_2_database_is_opened_and_held_against_a_limit() {
    let (ok, high_last, high_first) = (put_as(&db3(50., 50.), "ok.db3"), put_as(&db3(50., 150.), "high_last.db3"), put_as(&db3(150., 50.), "high_first.db3"));
    let (code, out) = flight(&ok);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("ROS recording, 2 topics"), "{out}");
    assert_eq!(compare(&ok, &ok).0, Some(0));
    let (code, out) = compare(&ok, &high_last);
    assert_eq!(code, Some(3), "the last message was 150 m: {out}");
    let (code, out) = compare(&ok, &high_first);
    assert_eq!(code, Some(3), "the first message was 150 m: {out}");
}

/// The messages are in the last page. A copy that lost it (or a part of it) has the topics and no numbers: nothing passes.
#[test]
fn a_ros_2_database_cut_before_its_end_is_not_passed() {
    let ok = put_as(&db3(50., 50.), "ok.db3");
    let b = db3(50., 50.);
    assert_eq!(b.len(), 3 * 4096);
    for at in [2 * 4096, 2 * 4096 + 1000, 3 * 4096 - 1] {
        let (code, out) = compare(&ok, &put_as(&b[..at], "cut.db3"));
        assert!(matches!(code, Some(2) | Some(5)), "cut at {at}: {out}");
    }
    // Cut inside the messages: the topics are there and the numbers are not. The limit cannot be checked (2, refused), and SQLite says
    // that the file is malformed.
    let (code, out) = compare(&ok, &put_as(&b[..2 * 4096 + 1000], "cut.db3"));
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("malformed") || out.contains("incomplete"), "{out}");
    assert_ne!(flight(&put_as(&b[..300], "tiny.db3")).0, Some(0));
}

// ---------- cut at every byte

/// A recording cut anywhere: refused, or what it gives is the front of what the whole file gives, and where it gives less it says
/// that it is incomplete (`cut`). It never gives less and says nothing.
fn every_cut(kind: &str, whole: &[u8]) {
    let all = pilot::log::read_bytes(whole, None).unwrap_or_else(|e| panic!("{kind}: the whole file is not read: {e}"));
    assert!(all.cut.is_none(), "{kind}: the whole file says it is cut: {:?}", all.cut.as_ref().map(|c| &c.why));
    let mut faults = vec![];
    for n in 0..whole.len() {
        let log = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pilot::log::read_bytes(&whole[..n], None))) {
            Err(_) => {
                faults.push(format!("cut at {n}: it panicked"));
                continue;
            }
            Ok(Err(_)) => continue,
            Ok(Ok(l)) => l,
        };
        let mut less = false;
        for (name, s) in &log.signals {
            let Some(w) = all.signals.get(name) else {
                faults.push(format!("cut at {n}: {name} is not in the whole file"));
                continue;
            };
            let k = s.t.len();
            // The same samples as the front of the whole file.
            if k > w.t.len() || s.t[..k] != w.t[..k] || s.v[..k] != w.v[..k] {
                faults.push(format!("cut at {n}: {name} is not the front of the whole one"));
            }
            less |= k < w.t.len();
        }
        less |= all.signals.keys().any(|k| log.signals.get(k).is_none_or(|s| s.t.is_empty()));
        if less && log.cut.is_none() {
            faults.push(format!("cut at {n} of {}: it gives less than the whole file and does not say that it is incomplete", whole.len()));
        }
    }
    assert!(faults.is_empty(), "{kind}: {} faults, the first: {:#?}", faults.len(), &faults[..faults.len().min(6)]);
}

#[test]
fn a_ros_1_bag_cut_at_any_byte_never_gives_less_in_silence() {
    every_cut("ROS 1 bag", &bag(50., 150.));
}

#[test]
fn a_ros_2_database_cut_at_any_byte_never_gives_less_in_silence() {
    every_cut("ROS 2 .db3", &db3(50., 150.));
}

// ---------- a recorder that was stopped, and damage inside

/// The answer of a day on the folder of this recording, for a limit of 100 on nav.data.
fn in_a_day(f: &Path) -> pilot::day::Answer {
    let d = pilot::day::day(f.parent().unwrap(), pilot::day::limits("over the whole log\nnav.data stays <= 100 no unit\n").unwrap()).unwrap();
    d.verdicts[0].answer.clone()
}

/// `pilot track` on the recording from 1 to 2 s, a part that ends before the last message. 50 against 500 degrees is an error of 90.
fn tracked(f: &Path, most: u32) -> (Option<i32>, String) {
    std::fs::write(f.with_file_name("track.txt"), format!("Axis: Roll | measured = nav.data, deg | setpoint = other.data, deg\nSpan: 1 s to 2 s\nWorst error <= {most} deg\n")).unwrap();
    out(Command::new(env!("CARGO_BIN_EXE_pilot")).arg("track").arg(f).output().unwrap())
}

/// Puts a file beside a recording: `ok.db3-wal` beside `ok.db3`.
fn beside(f: &Path, end: &str, bytes: &[u8]) {
    let name = format!("{}{end}", f.file_name().unwrap().to_string_lossy());
    std::fs::write(f.with_file_name(name), bytes).unwrap();
}

/// The last messages of a recorder that was stopped are in a second file. Pilot does not read it, and the limit was passed
/// on the first file alone: in a day with no word, and in the check of a single log.
#[test]
fn a_db3_with_a_wal_beside_it_is_not_passed() {
    use pilot::day::Answer;
    let ok = put_as(&db3(50., 50.), "ok.db3");
    assert_eq!((in_a_day(&ok), compare(&ok, &ok).0, tracked(&ok, 100).0), (Answer::Held, Some(0), Some(0)));
    let wal = put_as(&db3(50., 50.), "wal.db3");
    beside(&wal, "-wal", b"7\x7f\x06\x82 the pages of the last messages");
    let day = in_a_day(&wal);
    assert!(matches!(&day, Answer::NotChecked(why) if why.contains("wal.db3-wal") && why.contains("not closed")), "{day:?}");
    let (code, words) = compare(&ok, &wal);
    assert_eq!(code, Some(5), "{words}");
    let (code, words) = tracked(&wal, 100);
    assert!(code == Some(5) && words.contains("wal.db3-wal"), "{words}");
    // What was read and is over the limit is still a FAIL.
    let hot = put_as(&db3(150., 50.), "hot.db3");
    beside(&hot, "-wal", b"pages");
    assert_eq!((in_a_day(&hot), compare(&ok, &hot).0, tracked(&wal, 80).0), (Answer::Crossed, Some(3), Some(3)));
    // An empty one has no messages in it.
    let empty = put_as(&db3(50., 50.), "empty.db3");
    beside(&empty, "-wal", b"");
    assert_eq!((in_a_day(&empty), compare(&ok, &empty).0, tracked(&empty, 100).0), (Answer::Held, Some(0), Some(0)));
    // A journal that was not closed is a second file too, and one whose mark was wiped is not.
    let journal = put_as(&db3(50., 50.), "j.db3");
    beside(&journal, "-journal", &[0; 512]);
    assert_eq!(in_a_day(&journal), Answer::Held);
    beside(&journal, "-journal", &[&[0xD9, 0xD5, 0x05, 0xF9, 0x20, 0xA1, 0x63, 0xD7][..], &[0; 504]].concat());
    assert!(matches!(in_a_day(&journal), Answer::NotChecked(_)));
}

/// The messages of /other are of a kind that nobody here can decode, so damage in them cannot be seen. A limit on /nav, which was
/// read in full, still passes, and each answer names the topic that was not read. With both topics read it is not said.
#[test]
fn a_topic_that_cannot_be_decoded_is_named_beside_the_pass() {
    use pilot::day::{day, limits, Answer};
    let whole = put_as(&db3(50., 50.), "whole.db3");
    let mut b = db3(50., 50.);
    // The kind stands right behind the name in the row of the topic.
    let at = b.windows(6).position(|w| w == b"/other").unwrap() + 6;
    assert_eq!(&b[at..at + 8], b"std_msgs");
    b[at..at + 8].copy_from_slice(b"odd_msgs");
    let part = put_as(&b, "part.db3");
    for (f, said) in [(&whole, false), (&part, true)] {
        let d = day(f.parent().unwrap(), limits("over the whole log\nnav.data stays <= 100 no unit\n").unwrap()).unwrap();
        assert_eq!((d.verdicts[0].answer.clone(), d.exit()), (Answer::Held, 0));
        let (code, seen) = flight(f);
        assert_eq!(code, Some(0), "{seen}");
        let (code, compared) = compare(f, f);
        assert_eq!(code, Some(0), "{compared}");
        let html = |r: quarter_report::Report| quarter_report::page::page(&r);
        for (what, text) in [
            ("flights", pilot::day_out::words(&d)),
            ("flights --json", pilot::day_out::json(&d).to_string()),
            ("the page", html(pilot::day_out::report(&d, ""))),
            ("the one page", html(pilot::day_out::brief(&d, "", &Default::default()))),
            ("flight", seen),
            ("compare", compared),
        ] {
            assert_eq!(text.contains("Topics not read: /other ("), said, "{what}: {text}");
        }
    }
}

/// The recording of [`db3`] whose topic /other is of a kind that nobody here can decode.
fn odd(first: f64, last: f64) -> Vec<u8> {
    let mut b = db3(first, last);
    let at = b.windows(6).position(|w| w == b"/other").unwrap() + 6;
    b[at..at + 8].copy_from_slice(b"odd_msgs");
    b
}

/// All numbers that were read are the same. When a message of the topic that was not read differs, the answer is that not
/// everything was compared (5). When its messages are the same, byte for byte, it is 0, also when the files themselves differ.
#[test]
fn a_compare_is_not_the_same_when_a_topic_that_was_not_read_differs() {
    let old = put_as(&odd(50., 50.), "old.db3");
    // Bytes 60 to 63 of the head are a number for the program that made the file. No message has them.
    let mut b = odd(50., 50.);
    b[63] = 7;
    let (code, said) = compare(&old, &put_as(&b, "copy.db3"));
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("/other cannot be read, and the messages are the same in both logs, byte for byte"), "{said}");
    // 500 is 40 7F 40 and five zeros; 40 7E 40 is 484.
    let message = [&[0u8, 1, 0, 0][..], &500f64.to_le_bytes()].concat();
    let at = b.windows(12).position(|w| w == message).unwrap();
    assert_eq!(b[at + 10], 0x7F);
    b[at + 10] = 0x7E;
    let (code, said) = compare(&old, &put_as(&b, "new.db3"));
    assert_eq!(code, Some(5), "{said}");
    assert!(said.contains("not checked: no difference was seen in what was compared") && said.contains("Topics not read: /other ("), "{said}");
    // A limit that B does not keep is a FAIL all the same, and a difference in /nav is a difference.
    assert_eq!(compare(&old, &put_as(&odd(50., 150.), "hot.db3")).0, Some(3));
    let mut c = odd(50., 51.);
    c[at + 10] = 0x7E;
    assert_eq!(compare(&old, &put_as(&c, "moved.db3")).0, Some(1));
}

/// "no" and "none" say nothing about a topic that was not read, so each of these commands names it. With both topics read it is
/// not said, and no answer changes.
#[test]
fn the_search_the_month_and_the_launch_name_topics_that_were_not_read() {
    let run = |args: &[&std::ffi::OsStr]| out(Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap());
    const SAID: &str = "Topics not read: /other (";
    for (b, said) in [(db3(50., 50.), false), (odd(50., 50.), true)] {
        let f = put_as(&b, "2026-12-10.db3");
        let folder = f.parent().unwrap();
        // /nav is 50 in every message, so it was never above 100.
        let (code, text) = run(&["find".as_ref(), folder.as_ref(), "--where".as_ref(), "nav.data > 100".as_ref()]);
        assert!(code == Some(0) && text.contains("no ") && text.contains(SAID) == said, "{text}");
        let (_, text) = run(&["find".as_ref(), folder.as_ref(), "--where".as_ref(), "nav.data > 100".as_ref(), "--json".as_ref()]);
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!((j["flights"][0]["answer"].as_str(), j["flights"][0]["not_read"].is_string()), (Some("no"), said), "{j}");
        // The recording does not go up like a rocket. Its height could be in the topic that was not read.
        let (code, text) = run(&["launch".as_ref(), f.as_ref()]);
        assert!(code == Some(2) && text.contains("no rocket launch found") && text.contains(SAID) == said, "{text}");
        let notes = put_as(b"Authorization: 2026-WSA-1 | Example University\nAircraft: quad | FA-TEST\nPlace: test field\nPilot: Ana | 6.5 h\nLost link: none\nMalfunction: none\nDeviation: none\nCoordination: none\nAccident: none\nEnd: 9\n", "n.txt");
        let (_, text) = run(&["monthly".as_ref(), folder.as_ref(), notes.as_ref(), "--month".as_ref(), "2026-12".as_ref(), "--today".as_ref(), "2027-01-04".as_ref()]);
        assert!(text.contains("Lost link") && text.contains(SAID) == said, "{text}");
    }
}

/// A recorder that was killed leaves a head that names a second file (bytes 18 and 19 are 2). When that file is not there, the
/// recording opens as it did.
#[test]
fn a_killed_recorder() {
    let mut b = db3(50., 50.);
    (b[18], b[19]) = (2, 2);
    let killed = put_as(&b, "killed.db3");
    assert_eq!((in_a_day(&killed), compare(&killed, &killed).0), (pilot::day::Answer::Held, Some(0)));
    // The tables themselves can be in the second file only. The refusal names it.
    let none = put_as(&b[..4096], "none.db3");
    beside(&none, "-wal", b"pages");
    let (code, words) = flight(&none);
    assert!(code == Some(2) && words.contains("none.db3-wal"), "{words}");
}

/// The head of message 5 is damaged: the messages behind it in the first of two chunks are lost. The bag was called cut off,
/// and its second chunk was not read, so a FAIL in there was not seen.
#[test]
fn a_ros_1_bag_with_a_damaged_record_in_its_first_chunk_is_not_passed() {
    use pilot::day::Answer;
    let damaged = |last: f64| {
        let mut b = bag(50., last);
        // The first message whose time is 1.5 s: its field "time=" follows its length. That length is made too large.
        let time = [&b"time="[..], &1u32.to_le_bytes(), &500_000_000u32.to_le_bytes()].concat();
        let at = b.windows(time.len()).position(|w| w == time).unwrap();
        b[at - 3] = 0xFF;
        b
    };
    assert_eq!(in_a_day(&put_as(&bag(50., 50.), "ok.bag")), Answer::Held);
    assert!(matches!(in_a_day(&put_as(&damaged(50.), "bad.bag")), Answer::NotChecked(_)));
    let log = pilot::log::read_bytes(&damaged(50.), None).unwrap();
    // Messages 0 to 4 of the first chunk, and the 15 of the second.
    assert_eq!(log.signals["nav.data"].t.len(), 20);
    assert!(log.holes && log.cut.as_ref().is_some_and(|c| c.why.contains("incomplete") && c.why.contains("a record in a part of it is damaged")), "{:?}", log.cut);
    assert_eq!(in_a_day(&put_as(&damaged(150.), "hot.bag")), Answer::Crossed);
}
