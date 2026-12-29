//! A DataFlash log (.bin) cut inside its last message: the message is lost whole, and what it held must not pass a limit
//! or make a clean same. The same cases as the ULog ones of review_systematic_4, for the reader of ArduPilot.

use std::process::Command;

fn put_as(bytes: &[u8], name: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-cutbin-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// 100 altitudes of BARO, 50 m each but the last. With `text_last`, a text message (MSG) follows them.
fn bin(last_alt: f32, text_last: bool) -> Vec<u8> {
    use pilot::dataflash::write::*;
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 10, 3 + 8 + 4, "BARO", "Qf", "TimeUS,Alt");
    fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
    for i in 0..100u64 {
        let mut b = (i * 100_000).to_le_bytes().to_vec();
        b.extend((if i == 99 { last_alt } else { 50f32 }).to_le_bytes());
        message(&mut v, 10, &b);
    }
    if text_last {
        let mut m = 9_950_000u64.to_le_bytes().to_vec();
        let mut words = b"Disarmed".to_vec();
        words.resize(64, 0);
        m.extend(words);
        message(&mut v, 12, &m);
    }
    v
}

#[test]
fn a_dataflash_log_cut_in_its_last_message_does_not_pass_a_limit() {
    let whole = bin(50., false);
    let new = bin(150., false);
    let cut = &new[..new.len() - 3];
    let (a, b) = (put_as(&whole, "a.bin"), put_as(cut, "b.bin"));
    let (code, out) = compare(&a, &b, &["--limit", "BARO.Alt:0:100"]);
    assert_eq!(code, Some(5), "the lost message held 150 m: {out}");
    assert!(out.contains("[not checked] BARO.Alt") && out.contains("of BARO"), "{out}");
}

#[test]
fn a_dataflash_log_cut_in_its_last_message_is_no_clean_same() {
    let whole = bin(150., false);
    let cut = &whole[..whole.len() - 3];
    let (a, b) = (put_as(&whole, "a.bin"), put_as(cut, "b.bin"));
    let (code, out) = compare(&a, &b, &[]);
    assert_eq!(code, Some(5), "{out}");
}

// The same log whole: nothing is held.
#[test]
fn a_whole_dataflash_log_passes_its_limit() {
    let whole = bin(50., false);
    let (a, b) = (put_as(&whole, "a.bin"), put_as(&whole, "b.bin"));
    let (code, out) = compare(&a, &b, &["--limit", "BARO.Alt:0:100"]);
    assert_eq!(code, Some(0), "{out}");
}

// Cut inside a text message: no altitude was lost, so the limit on the altitude is judged.
#[test]
fn a_dataflash_log_cut_in_a_text_message_still_judges_the_altitude() {
    let new = bin(50., true);
    let cut = &new[..new.len() - 10];
    let (a, b) = (put_as(&bin(50., false), "a.bin"), put_as(cut, "b.bin"));
    let (code, out) = compare(&a, &b, &["--limit", "BARO.Alt:0:100"]);
    assert_eq!(code, Some(0), "the cut message holds no signal: {out}");
}

// Too little of the last message is left to tell its kind: every limit is held.
#[test]
fn a_dataflash_log_cut_before_the_kind_of_its_last_message_holds_every_limit() {
    let new = bin(150., false);
    let cut = &new[..new.len() - (3 + 8 + 4) + 2];
    let (a, b) = (put_as(&bin(50., false), "a.bin"), put_as(cut, "b.bin"));
    let (code, out) = compare(&a, &b, &["--limit", "BARO.Alt:0:100"]);
    assert_eq!(code, Some(5), "{out}");
}

// A crossing that was read stays a FAIL: the cut cannot undo it.
#[test]
fn a_crossing_before_the_cut_is_still_a_fail() {
    let mut new = bin(50., false);
    // The 50th altitude becomes 150.
    let at = 3 * 89 + 49 * 15 + 3 + 8;
    new[at..at + 4].copy_from_slice(&150f32.to_le_bytes());
    let cut = &new[..new.len() - 3];
    let (a, b) = (put_as(&bin(50., false), "a.bin"), put_as(cut, "b.bin"));
    let (code, out) = compare(&a, &b, &["--limit", "BARO.Alt:0:100"]);
    assert_eq!(code, Some(3), "{out}");
}
