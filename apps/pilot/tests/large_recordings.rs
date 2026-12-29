//! A recording of a robot that is larger than the memory: read from the disk a piece at a time, judged, and never passed when
//! a part of it is missing. How the pieces are read, with files that are on no disk at all, is tested in crates/bag.
//!
//! NO REAL RECORDING IS USED. The files are MADE BY THIS TEST, byte by byte, in the layout of an MCAP file. The attachment in
//! them is zeros that were never written, so the file takes no room on a disk that knows holes.

mod round9_common;
use pilot::day::{Answer, day, limits};
use round9_common::folder;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

fn text(s: &str) -> Vec<u8> {
    [&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat()
}

fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    [&[op][..], &(body.len() as u64).to_le_bytes(), &body].concat()
}

/// /pack with 16.0, 15.0 and 13.9 V at 0, 1 and 2 s, and the head of an attachment of `long` bytes.
fn front(long: u64) -> Vec<u8> {
    let channel = rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/pack"), &text("json"), &0u32.to_le_bytes()]);
    let volts = [16.0, 15.0, 13.9].iter().enumerate().flat_map(|(i, v)| {
        let t = ((1 + i as u64) * 1_000_000_000).to_le_bytes();
        rec(5, &[&1u16.to_le_bytes(), &0u32.to_le_bytes(), &t, &t, format!("{{\"voltage\": {v}}}").as_bytes()])
    }).collect::<Vec<u8>>();
    [b"\x89MCAP0\r\n".to_vec(), rec(1, &[&text(""), &text("large_recordings")]), channel, volts, vec![9], long.to_le_bytes().to_vec()].concat()
}

/// The whole file: behind the attachment the end of the messages, the count of three, the footer and the mark.
fn put(f: &Path, long: u64) {
    let front = front(long);
    let end = [rec(15, &[&0u32.to_le_bytes()]), rec(11, &[&3u64.to_le_bytes(), &[0; 34]]), rec(2, &[&[0; 20]]), b"\x89MCAP0\r\n".to_vec()].concat();
    let mut out = std::fs::File::create(f).unwrap();
    out.write_all(&front).unwrap();
    out.seek(SeekFrom::Start(front.len() as u64 + long)).unwrap();
    out.write_all(&end).unwrap();
}

/// The limit of 14 V fails with 13.9 V at 2 s, one of 13 V passes, and the hash is the one of the whole file.
fn judged(long: u64) {
    let d = folder();
    let f = d.join("run.mcap");
    put(&f, long);
    let sum = quarter_report::sha256_file(&f).unwrap();
    let r = day(&d, limits("over the whole log\npack.voltage stays >= 14 no unit\npack.voltage stays >= 13 no unit\n").unwrap()).unwrap();
    std::fs::remove_dir_all(&d).ok();
    assert_eq!((r.files[0].refused.as_deref(), r.files[0].cut.as_ref(), r.files[0].sha256.as_str()), (None, None, sum.as_str()));
    let v = &r.verdicts[0];
    assert!(v.answer == Answer::Crossed && (v.value.unwrap() - 13.9).abs() < 1e-9 && (v.at.unwrap() - 2.).abs() < 1e-6, "{v:?}");
    assert_eq!(r.verdicts[1].answer, Answer::Held);
}

#[test]
fn a_recording_with_an_attachment_is_judged() {
    judged(3 << 20);
}

/// 3 GiB. The file is read once for its hash, so this takes a while. It needs a disk that knows holes. Run it by name:
/// `cargo test -p pilot --release --test large_recordings -- --ignored a_3_gib_recording_is_judged`
#[test]
#[ignore = "reads 3 GiB; run it by name on the test computer"]
fn a_3_gib_recording_is_judged() {
    judged(3 << 30);
}

/// The copy of a recording with an attachment of `long` bytes stopped after `there` bytes, inside the attachment. The three
/// messages are there, and the end is known to be missing, so nothing can pass.
fn cut(long: u64, there: u64) {
    let d = folder();
    let f = d.join("cut.mcap");
    std::fs::write(&f, front(long)).unwrap();
    std::fs::OpenOptions::new().write(true).open(&f).unwrap().set_len(there).unwrap();
    let log = pilot::log::read_path(&f, None);
    std::fs::remove_dir_all(&d).ok();
    let log = log.unwrap();
    assert_eq!(log.signals["pack.voltage"].v, [16.0, 15.0, 13.9]);
    assert!(log.cut.as_ref().is_some_and(|c| c.signals.is_none() && c.why.contains("cut off")), "{:?}", log.cut);
}

/// 5 MiB that stop after 3 MiB. A recording is read the same way whatever its size, so this has the code of the next test on
/// every system.
#[test]
fn a_recording_that_was_cut_is_read_and_is_a_doubt() {
    cut(5 << 20, 3 << 20);
}

/// 5 GiB that stop after 3 GiB: over the limit of the other logs, and read all the same. Not on Windows: NTFS makes no hole for
/// `set_len`, so the file would take 3 GiB of the disk.
#[cfg(unix)]
#[test]
fn a_recording_over_2_gb_that_was_cut_is_read_and_is_a_doubt() {
    cut(5 << 30, 3 << 30);
}
