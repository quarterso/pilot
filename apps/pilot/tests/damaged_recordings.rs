//! Recordings that are damaged inside: the numbers that are left are within the limit, and nothing passes on them. A limit that
//! what is left does not keep is still a FAIL, and the same recording without the damage passes.
//!
//! NO REAL RECORDING IS USED. All files are MADE BY THIS TEST, byte by byte, in the layout of the formats. No tool of ROS,
//! ArduPilot or MAVLink opened them. The .db3 and .bag files are in round3_recordings.rs.

mod round9_common;
use pilot::day::{Answer, day, limits};
use round9_common::folder;
use std::process::Command;

/// The answer of a day on one log for one limit, over the whole log.
fn in_a_day(name: &str, bytes: &[u8], limit: &str) -> Answer {
    let d = folder();
    std::fs::write(d.join(name), bytes).unwrap();
    day(&d, limits(&format!("over the whole log\n{limit}\n")).unwrap()).unwrap().verdicts[0].answer.clone()
}

/// `pilot track` on one log: the exit code and the words.
fn tracked(name: &str, bytes: &[u8], text: &str) -> (Option<i32>, String) {
    let d = folder();
    std::fs::write(d.join(name), bytes).unwrap();
    std::fs::write(d.join("track.txt"), text).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("track").arg(d.join(name)).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[track_caller]
fn open_because(answer: &Answer, word: &str) {
    assert!(matches!(answer, Answer::NotChecked(why) if why.contains(word)), "{word}: {answer:?}");
}

// ---------- MCAP

fn text(s: &str) -> Vec<u8> {
    [&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat()
}

fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    [&[op][..], &(body.len() as u64).to_le_bytes(), &body].concat()
}

/// CRC-32, bit by bit.
fn crc32(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ u32::from(*x), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// Message i of /nav is 0.1 i s after the first, with an angle and what it should be.
fn message(i: u64, data: f64) -> Vec<u8> {
    let t = (1_000_000_000 + i * 100_000_000).to_le_bytes();
    rec(5, &[&1u16.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, format!("{{\"data\": {data}, \"want\": 0.5}}").as_bytes()])
}

/// A chunk of these records, not packed. `crc` is None for the right one.
fn chunk(inside: &[u8], crc: Option<u32>) -> Vec<u8> {
    let long = (inside.len() as u64).to_le_bytes();
    rec(6, &[&[0; 16], &long, &crc.unwrap_or(crc32(inside)).to_le_bytes(), &text(""), &long, inside])
}

/// The records of three chunks of ten messages. The data are 50 and more, up to 52, and `last` in the last message.
fn three(last: f64) -> [Vec<u8>; 3] {
    let channel = rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/nav"), &text("json"), &0u32.to_le_bytes()]);
    let ten = |k: u64| (k * 10..k * 10 + 10).flat_map(|i| message(i, if i == 29 { last } else { 50. + (i % 3) as f64 })).collect::<Vec<u8>>();
    [[channel, ten(0)].concat(), ten(1), ten(2)]
}

fn mcap(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mark = b"\x89MCAP0\r\n";
    let head = [mark.to_vec(), rec(1, &[&text(""), &text("damaged_recordings")]), chunks.concat()].concat();
    let end = rec(15, &[&crc32(&head).to_le_bytes()]);
    [head, end, rec(2, &[&[0; 20]]), mark.to_vec()].concat()
}

const NAV: &str = "nav.data stays <= 100 no unit";

/// The length of the second message of the middle chunk is damaged. Nine messages are gone, and one of them can have been 150.
#[test]
fn a_damaged_record_inside_a_chunk_is_a_doubt() {
    // No checksum was written, as many recorders do it.
    let of = |last: f64, damage: bool| {
        let mut three = three(last);
        if damage {
            let second = message(10, 51.).len();
            three[1][second + 4] = 1;
        }
        mcap(&three.map(|c| chunk(&c, Some(0))))
    };
    assert_eq!(in_a_day("a.mcap", &of(50., false), NAV), Answer::Held);
    assert!(matches!(in_a_day("a.mcap", &of(50., true), NAV), Answer::NotChecked(_)));
    let log = pilot::log::read_bytes(&of(50., true), None).unwrap();
    assert_eq!(log.signals["nav.data"].v.len(), 21, "the last chunk is read all the same");
    assert!(log.holes && log.cut.is_some_and(|c| c.signals.is_none() && c.why.contains("a record in a part of it is damaged")));
    assert_eq!(in_a_day("a.mcap", &of(150., true), NAV), Answer::Crossed);
}

#[test]
fn a_chunk_with_a_wrong_crc_is_a_doubt() {
    let of = |last: f64, crcs: [Option<u32>; 3]| {
        let three = three(last);
        mcap(&(0..3).map(|k| chunk(&three[k], crcs[k])).collect::<Vec<_>>())
    };
    // The right ones, and 0, which says that none was written.
    assert_eq!(in_a_day("a.mcap", &of(50., [None; 3]), NAV), Answer::Held);
    assert_eq!(in_a_day("a.mcap", &of(50., [Some(0); 3]), NAV), Answer::Held);
    for bad in 0..3 {
        let mut crcs = [None; 3];
        crcs[bad] = Some(7);
        let answer = in_a_day("a.mcap", &of(50., crcs), NAV);
        assert!(matches!(answer, Answer::NotChecked(_)), "chunk {bad}: {answer:?}");
    }
    // A FAIL in a chunk that is whole stays one.
    assert_eq!(in_a_day("a.mcap", &of(150., [None, Some(7), None]), NAV), Answer::Crossed);
    // With no message left, the refusal says why.
    let d = folder();
    std::fs::write(d.join("a.mcap"), of(50., [Some(7); 3])).unwrap();
    let d = day(&d, limits(NAV).unwrap()).unwrap();
    assert!(d.files[0].refused.as_deref().is_some_and(|w| w.contains("no measurements") && w.contains("checksum")), "{:?}", d.files[0].refused);
}

/// One digit of a number is damaged and every record has its length. Only the checksum of all messages knows it.
#[test]
fn a_file_with_a_wrong_checksum_of_all_its_messages_is_a_doubt() {
    let good = mcap(&three(50.).map(|c| chunk(&c, Some(0))));
    let mut bad = good.clone();
    let at = bad.windows(10).position(|w| w == b"\"data\": 52").unwrap();
    bad[at + 9] = b'1';
    assert_eq!(in_a_day("a.mcap", &good, NAV), Answer::Held);
    open_because(&in_a_day("a.mcap", &bad, NAV), "checksum");
}

#[test]
fn a_file_cut_in_its_last_chunk_is_a_doubt() {
    let whole = mcap(&three(50.).map(|c| chunk(&c, None)));
    assert_eq!(in_a_day("a.mcap", &whole, NAV), Answer::Held);
    open_because(&in_a_day("a.mcap", &whole[..whole.len() - 200], NAV), "cut off");
}

/// The Span of the check ends before the last message. What is lost at the end of the log changes nothing in it. A message that
/// is lost inside the log does: when it was is not known.
#[test]
fn a_span_that_ends_before_the_log_does_has_the_damage_in_it() {
    let text = "Axis: Roll | measured = nav.data, deg | setpoint = nav.want, deg\nSpan: 1 s to 1.5 s\nWorst error <= 60 deg\n";
    let part = |c: [Vec<u8>; 3], crc| mcap(&c.map(|c| chunk(&c, crc)));
    let (code, words) = tracked("a.mcap", &part(three(50.), None), text);
    assert_eq!(code, Some(0), "{words}");
    let whole = part(three(50.), None);
    let (code, words) = tracked("a.mcap", &whole[..whole.len() - 90], text);
    assert_eq!(code, Some(0), "the last chunk is gone: {words}");
    // The kind of a record is 0: message 5 is not there any more.
    let mut c = three(50.);
    let five = c[0].len() - 5 * message(5, 52.).len();
    c[0][five] = 0;
    let (code, words) = tracked("a.mcap", &part(c.clone(), Some(0)), text);
    assert!(code == Some(5) && words.contains("damaged"), "{words}");
    let (code, words) = tracked("a.mcap", &part(c, Some(0)), &text.replace("60", "40"));
    assert_eq!(code, Some(3), "{words}");
}

/// A message that is no JSON was left out with no word. A different topic of the same file is not touched by it.
#[test]
fn a_message_that_cannot_be_read_is_a_doubt_for_its_topic_only() {
    let of = |broken: bool| {
        let mut c = three(50.);
        let other = rec(4, &[&2u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/wind"), &text("json"), &0u32.to_le_bytes()]);
        c[0].extend(other);
        for i in 0..30u64 {
            let t = (1_000_000_000 + i * 100_000_000).to_le_bytes();
            c[2].extend(rec(5, &[&2u16.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, b"{\"data\": 3}"]));
        }
        if broken {
            let at = c[1].iter().position(|b| *b == b'{').unwrap();
            c[1][at] = b'!';
        }
        mcap(&c.map(|c| chunk(&c, None)))
    };
    let wind = "wind.data stays <= 100 no unit";
    assert_eq!((in_a_day("a.mcap", &of(false), NAV), in_a_day("a.mcap", &of(false), wind)), (Answer::Held, Answer::Held));
    open_because(&in_a_day("a.mcap", &of(true), NAV), "/nav");
    assert_eq!(in_a_day("a.mcap", &of(true), wind), Answer::Held);
}

/// A second channel has the name /nav, and its one message is of a kind that is not read. It can have been 150, so a limit on
/// /nav does not pass. One that /nav does not keep is a FAIL, and /wind was read in full.
#[test]
fn a_topic_of_which_only_one_channel_is_read_is_not_passed() {
    let channel = |id: u16, topic: &str, how: &str| rec(4, &[&id.to_le_bytes(), &0u16.to_le_bytes(), &text(topic), &text(how), &0u32.to_le_bytes()]);
    let of = |last: f64, second: bool| {
        let mut c = three(last);
        c[0].extend(channel(2, "/wind", "json"));
        for i in 0..30u64 {
            let t = (1_000_000_000 + i * 100_000_000).to_le_bytes();
            c[2].extend(rec(5, &[&2u16.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, b"{\"data\": 3}"]));
        }
        if second {
            let t = 2_000_000_000u64.to_le_bytes();
            c[0].extend(channel(3, "/nav", "flatbuffer"));
            c[1].extend(rec(5, &[&3u16.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, b"??"]));
        }
        mcap(&c.map(|c| chunk(&c, None)))
    };
    let wind = "wind.data stays <= 100 no unit";
    assert_eq!((in_a_day("a.mcap", &of(50., false), NAV), in_a_day("a.mcap", &of(50., false), wind)), (Answer::Held, Answer::Held));
    open_because(&in_a_day("a.mcap", &of(50., true), NAV), "a part of the messages of /nav (messages of the kind flatbuffer are not read yet) could be read");
    assert_eq!(in_a_day("a.mcap", &of(150., true), NAV), Answer::Crossed);
    assert_eq!(in_a_day("a.mcap", &of(50., true), wind), Answer::Held);
    // The search of a folder: the same for its question, and the topic is named beside the "no".
    let d = folder();
    std::fs::write(d.join("a.mcap"), of(50., true)).unwrap();
    let ask = |question: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("find").arg(&d).args(["--where", question]).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let (code, words) = ask("nav.data > 100");
    assert!(code == Some(5) && words.contains("not checked"), "{words}");
    let (code, words) = ask("wind.data > 100");
    assert!(code == Some(0) && words.contains("Topics not read: /nav (only a part was read"), "{words}");
}

/// The report to sign says "Lost link: none". A topic that was not read could hold one, so the report names it. The vehicle is
/// in the air from message 10 to message 90.
#[test]
fn the_monthly_report_to_sign_names_the_topics_that_were_not_read() {
    let channel = |id: u16, topic: &str, how: &str| rec(4, &[&id.to_le_bytes(), &0u16.to_le_bytes(), &text(topic), &text(how), &0u32.to_le_bytes()]);
    let one = |id: u16, i: u64, data: &[u8]| {
        let t = (1_000_000_000 + i * 100_000_000).to_le_bytes();
        rec(5, &[&id.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, data])
    };
    let mut inside = [channel(1, "/vehicle_land_detected", "json"), channel(2, "/cam", "flatbuffer"), one(2, 0, b"??")].concat();
    for i in 0..100 {
        inside.extend(one(1, i, format!("{{\"landed\": {}}}", u8::from(!(10..90).contains(&i))).as_bytes()));
    }
    let d = folder();
    std::fs::create_dir(d.join("logs")).unwrap();
    std::fs::write(d.join("logs/2026-12-10.mcap"), mcap(&[chunk(&inside, None)])).unwrap();
    std::fs::write(d.join("n.txt"), "Authorization: 2026-WSA-1 | Example University\nAircraft: quad | FA-TEST\nPlace: test field\nPilot: Ana | 6.5 h\nLost link: none\nMalfunction: none\nDeviation: none\nCoordination: none\nAccident: none\nEnd: 9\n").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["monthly", "logs", "n.txt", "--month", "2026-12", "--today", "2027-01-04", "--out", "r.txt"]).current_dir(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let report = std::fs::read_to_string(d.join("r.txt")).unwrap();
    assert!(report.contains("Not read from the logs\n  2026-12-10.mcap: Topics not read: /cam ("), "{report}");
}

/// The end of the file is cut away, and before it one message cannot be read. A part that ends before the end of the log
/// has that hole in it all the same: it was passed as if only the end were missing.
#[test]
fn a_cut_file_with_a_message_that_cannot_be_read_is_not_passed_for_an_early_part() {
    let text = "Axis: Roll | measured = nav.data, deg | setpoint = nav.want, deg\nSpan: 1 s to 1.5 s\nWorst error <= 60 deg\n";
    let mut c = three(50.);
    let good = mcap(&c.clone().map(|c| chunk(&c, Some(0))));
    let (code, words) = tracked("a.mcap", &good[..good.len() - 90], text);
    assert_eq!(code, Some(0), "only the last chunk is gone: {words}");
    // Message 5, at 0.5 s, is no JSON.
    let at = c[0].iter().enumerate().filter(|(_, b)| **b == b'{').nth(5).unwrap().0;
    c[0][at] = b'!';
    let bad = mcap(&c.map(|c| chunk(&c, Some(0))));
    let (code, words) = tracked("a.mcap", &bad[..bad.len() - 90], text);
    assert_eq!(code, Some(5), "{words}");
}

// ---------- ArduPilot and MAVLink

/// 100 numbers of a message TEST, 0.1 s apart, 50 and more, up to 52.
fn bin() -> Vec<u8> {
    use pilot::dataflash::write::{fmt, message};
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 10, 3 + 8 + 4, "TEST", "Qf", "TimeUS,Val");
    for i in 0..100u64 {
        message(&mut v, 10, &[&(1_000_000 + i * 100_000).to_le_bytes()[..], &(50f32 + (i % 3) as f32).to_le_bytes()].concat());
    }
    v
}

/// The head of message 50 is damaged. It was left out, with a note, and the limit was passed.
#[test]
fn a_bin_log_that_is_damaged_inside_is_not_passed() {
    let limit = "TEST.Val stays <= 100 no unit";
    let good = bin();
    assert_eq!(in_a_day("a.bin", &good, limit), Answer::Held);
    // A logger that fills its last block leaves zeros behind the last message.
    assert_eq!(in_a_day("a.bin", &[&good[..], &[0; 300]].concat(), limit), Answer::Held);
    let mut bad = good;
    let at = 2 * 89 + 50 * 15;
    assert_eq!(bad[at..at + 3], [0xA3, 0x95, 10]);
    bad[at] = 0;
    open_because(&in_a_day("a.bin", &bad, limit), "damaged inside");
    assert_eq!(in_a_day("a.bin", &bad, "TEST.Val stays <= 51 no unit"), Answer::Crossed);
}

/// 60 rolls, 0.1 s apart, up to 20 degrees. In the bytes of one a bit is wrong, and it was read as the number that it then is.
#[test]
fn a_tlog_with_a_packet_whose_checksum_is_wrong_is_not_passed() {
    use pilot::tlog::write::packet;
    let mut v = vec![];
    let mut thirty = 0;
    for i in 0..60u64 {
        let t = 1_765_000_000_000_000 + i * 100_000;
        packet(&mut v, t, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
        if i == 30 {
            thirty = v.len();
        }
        let roll = (20f32 * (i as f32 / 5.).sin()).to_radians();
        packet(&mut v, t + 1, true, 1, 1, 30, &[&7u32.to_le_bytes()[..], &roll.to_le_bytes(), &0.1f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
    }
    let limit = "Roll stays <= 45 deg";
    assert_eq!(in_a_day("a.tlog", &v, limit), Answer::Held);
    // Behind the time (8 bytes), the head (10) and the time of the vehicle (4): the first byte of the roll.
    v[thirty + 22] ^= 1;
    open_because(&in_a_day("a.tlog", &v, limit), "damaged inside");
    assert_eq!(in_a_day("a.tlog", &v, "Roll stays <= 15 deg"), Answer::Crossed);
}
