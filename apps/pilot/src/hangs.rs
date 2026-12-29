//! A small bad log or table never hangs Pilot. Each input here gets ten seconds, and an answer: a log, or a refusal.

use std::io::Write;
use std::time::Duration;

use crate::dataflash::write as df;
use crate::log::read_bytes;
use crate::ulog::write as ul;

/// One input at a time: the tests of this file run beside each other, and ten seconds are for one input and not for all of them at once.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `f` on a thread of its own and waits ten seconds for it. A hang, or a crash of the thread, fails the test.
fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name(what.into()).spawn(move || drop(tx.send(f()))).expect("a thread");
    rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|e| panic!("{what}: no answer in 10 seconds ({e:?})"))
}

fn zip_of(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, b) in entries {
        z.start_file(*name, o).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

const ROCKET: &str = "<openrocket version=\"1.9\"><rocket><name>R</name><subcomponents/></rocket></openrocket>";

#[test]
fn a_px4_log_cut_anywhere_is_answered() {
    let whole = crate::sample::flight(6.5, 18., false);
    within("cut ulg", move || {
        let step = (whole.len() / 300).max(1);
        for n in (0..whole.len()).step_by(step) {
            let _ = read_bytes(&whole[..n], None);
        }
    });
}

#[test]
fn a_px4_log_with_a_lying_size_or_format_is_answered() {
    let base = crate::sample::flight(6.5, 18., false);
    within("ulg lies", move || {
        // A message that says it is the largest it can be, and then ends.
        let mut v = base.clone();
        v.extend([0xFF, 0xFF, b'D', 1, 2, 3]);
        let _ = read_bytes(&v, None);
        // Formats that hold each other, and a chain of them.
        let mut v = ul::header(1_000);
        ul::msg(&mut v, b'F', b"a:b x;uint64_t timestamp;");
        ul::msg(&mut v, b'F', b"b:a y;");
        ul::subscribe(&mut v, 0, 1, "a");
        ul::data(&mut v, 1, &[0; 64]);
        let _ = read_bytes(&v, None);
        let mut v = ul::header(1_000);
        for i in 0..3000 {
            ul::msg(&mut v, b'F', format!("t{i}:t{} x;uint64_t timestamp;", i + 1).as_bytes());
        }
        ul::subscribe(&mut v, 0, 1, "t0");
        ul::data(&mut v, 1, &[0; 64]);
        let _ = read_bytes(&v, None);
        // An array of four thousand million.
        let mut v = ul::header(1_000);
        ul::msg(&mut v, b'F', b"big:uint64_t timestamp;float[4294967295] q;");
        ul::subscribe(&mut v, 0, 1, "big");
        ul::data(&mut v, 1, &[0; 64]);
        let _ = read_bytes(&v, None);
    });
}

/// The header of an ArduPilot log: the message that describes messages, and one of ours.
fn bin(len_of_att: u8, len_of_fmt: u8) -> Vec<u8> {
    let mut v = vec![];
    df::fmt(&mut v, 128, len_of_fmt, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    df::fmt(&mut v, 10, len_of_att, "ATT", "Qccc", "TimeUS,Roll,Pitch,Yaw");
    v
}

#[test]
fn an_ardupilot_log_that_lies_about_a_length_is_answered() {
    within("bin lies", || {
        for att in [0u8, 1, 2, 3, 4, 11, 255] {
            for fmt in [0u8, 3, 89, 255] {
                let mut v = bin(att, fmt);
                for i in 0..2000u64 {
                    let mut b = (1_000_000 * i).to_le_bytes().to_vec();
                    b.extend([0u8; 6]);
                    df::message(&mut v, 10, &b);
                }
                let _ = read_bytes(&v, None);
                // And cut anywhere.
                for n in (0..v.len().min(600)).step_by(3) {
                    let _ = read_bytes(&v[..n], None);
                }
            }
        }
    });
}

#[test]
fn a_table_with_a_million_columns_or_one_huge_line_is_answered() {
    // The tables are made before the clock starts: making a million names is the test's work, not Pilot's. Each one then
    // gets its own ten seconds, as every input here does.
    let head: Vec<String> = (0..1_000_000).map(|i| format!("c{i}")).collect();
    let row: Vec<String> = (0..1_000_000).map(|i| i.to_string()).collect();
    let inputs = [
        ("million columns", format!("time,{}\n0,{}\n1,{}\n", head.join(","), row.join(","), row.join(","))),
        // The same with every name the same.
        ("200 000 columns of one name", format!("time,{}\n0,{}\n", vec!["x"; 200_000].join(","), vec!["1"; 200_000].join(","))),
        ("one huge number", format!("time,alt\n0,1\n{}\n", "9".repeat(30_000_000))),
        ("one huge word", format!("{}\n0\n", "ab".repeat(15_000_000))),
        // Quotes that open and never close, over a long line.
        ("quotes that never close", format!("time,alt\n0,{}\n", "\"1,".repeat(3_000_000))),
    ];
    drop((head, row));
    for (what, text) in inputs {
        within(what, move || drop(read_bytes(text.as_bytes(), None)));
    }
}

#[test]
fn an_openrocket_zip_that_is_cut_or_a_bomb_is_answered() {
    let whole = zip_of(&[("rocket.ork", ROCKET.as_bytes().to_vec()), ("decal.png", vec![7; 5000])]);
    within("cut zip", move || {
        for n in 0..whole.len() {
            let _ = crate::rocket::ork::open(&whole[..n]);
        }
    });
    // The files are made before the clock starts: only Pilot's answer is timed, so a busy machine that is slow to
    // compress seventy megabytes does not fail the test.
    // Seventy megabytes of nothing, more than is read, that a few hundred kilobytes hold.
    let bomb = zip_of(&[("rocket.ork", vec![b' '; 70_000_000])]);
    assert!(bomb.len() < 1_000_000);
    let other = zip_of(&[("rocket.ork", ROCKET.as_bytes().to_vec()), ("a.bin", vec![0; 40_000_000]), ("b.bin", vec![0; 40_000_000])]);
    let many: Vec<(String, Vec<u8>)> = (0..30_000).map(|i| (format!("f{i}"), vec![1])).collect();
    let many: Vec<(&str, Vec<u8>)> = std::iter::once(("rocket.ork", ROCKET.as_bytes().to_vec())).chain(many.iter().map(|(n, b)| (n.as_str(), b.clone()))).collect();
    let many = zip_of(&many);
    within("zip bomb", move || {
        assert!(crate::rocket::ork::open(&bomb).is_err());
        let _ = crate::rocket::ork::open(&other);
        let _ = crate::rocket::ork::open(&many);
    });
}

#[test]
fn an_openrocket_file_nested_very_deep_or_very_wide_is_answered() {
    within("deep xml", || {
        for depth in [1_000, 100_000, 1_000_000] {
            let text = format!("<openrocket><rocket>{}{}</rocket></openrocket>", "<a>".repeat(depth), "</a>".repeat(depth));
            let _ = crate::rocket::ork::open(text.as_bytes());
        }
    });
    within("wide xml", || {
        let text = format!("<openrocket><rocket><name>R</name><subcomponents>{}</subcomponents></rocket></openrocket>", "<stage/>".repeat(300_000));
        if let Ok(f) = crate::rocket::ork::open(text.as_bytes()) {
            let _ = f.rocket();
            let _ = f.choices();
            let _ = f.theirs();
            let _ = f.write();
        }
    });
}
