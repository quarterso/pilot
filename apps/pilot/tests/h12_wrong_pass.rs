//! Cut and odd files, and other units, that must give no PASS.

use std::process::Command;

use pilot::dataflash::write as bin;
use pilot::ulog::write as ulg;

fn put_as(bytes: &[u8], name: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-h12-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// One flight of altitudes, ten a second from `from` seconds.
fn bin_flight(v: &mut Vec<u8>, from: u64, n: u64, alt: f32) {
    for i in 0..n {
        let mut b = ((from * 10 + i) * 100_000).to_le_bytes().to_vec();
        b.extend(alt.to_le_bytes());
        bin::message(v, 10, &b);
    }
}

fn bin_head() -> Vec<u8> {
    let mut v = vec![];
    bin::fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    bin::fmt(&mut v, 10, 3 + 8 + 4, "BARO", "Qf", "TimeUS,Alt");
    v
}

fn ulg_head() -> Vec<u8> {
    let mut v = ulg::header(0);
    ulg::msg(&mut v, b'F', b"baro:uint64_t timestamp;float alt;");
    ulg::subscribe(&mut v, 0, 1, "baro");
    v
}

fn ulg_flight(v: &mut Vec<u8>, from: u64, n: u64, alt: f32) {
    for i in 0..n {
        let mut d = ((from * 10 + i) * 100_000).to_le_bytes().to_vec();
        d.extend(alt.to_le_bytes());
        ulg::data(v, 1, &d);
    }
}

fn not_passed(bytes: &[u8], good: &[u8], name: &str, limit: &str) {
    let (code, out) = compare(&put_as(good, name), &put_as(bytes, name), &["--limit", limit]);
    assert!(code != Some(0) && code != Some(1), "{code:?}: {out}");
}

#[test]
fn a_bin_log_whose_clock_starts_again_is_no_pass() {
    let mut good = bin_head();
    bin_flight(&mut good, 1, 200, 50.);
    let mut two = good.clone();
    bin_flight(&mut two, 1, 100, 150.);
    not_passed(&two, &good, "a.bin", "BARO.Alt:0:100");
}

#[test]
fn a_ulog_whose_clock_starts_again_is_no_pass() {
    let mut good = ulg_head();
    ulg_flight(&mut good, 1, 200, 50.);
    let mut two = good.clone();
    ulg_flight(&mut two, 1, 100, 150.);
    not_passed(&two, &good, "a.ulg", "baro.alt:0:100");
}

#[test]
fn a_bin_log_whose_first_time_is_far_ahead_is_no_pass() {
    let mut good = bin_head();
    bin_flight(&mut good, 1, 200, 50.);
    let mut bad = bin_head();
    bin_flight(&mut bad, 100_000, 1, 50.);
    bin_flight(&mut bad, 1, 100, 150.);
    not_passed(&bad, &good, "a.bin", "BARO.Alt:0:100");
}

#[test]
fn two_tables_in_other_units_are_no_clean_same() {
    let (a, b) = (put_as(b"time,alt\ns,m\n0,1\n1,2\n2,3\n", "a.csv"), put_as(b"time,alt\ns,ft\n0,1\n1,2\n2,3\n", "b.csv"));
    let (code, out) = compare(&a, &b, &[]);
    assert!(code != Some(0), "1 m is not 1 ft: {out}");
}

/// The control: one sample with a wrong time is no second clock.
#[test]
fn a_ulog_with_one_sample_out_of_order_still_passes() {
    let mut v = ulg_head();
    ulg_flight(&mut v, 10, 100, 50.);
    ulg_flight(&mut v, 1, 1, 50.);
    ulg_flight(&mut v, 20, 100, 50.);
    let (code, out) = compare(&put_as(&v, "a.ulg"), &put_as(&v, "a.ulg"), &["--limit", "baro.alt:0:100"]);
    assert_eq!(code, Some(0), "{out}");
}

/// Two telemetry logs in one file, the earlier one behind the later one.
#[test]
fn a_telemetry_log_whose_clock_goes_back_is_no_pass() {
    use pilot::tlog::write::packet;
    let flight = |v: &mut Vec<u8>, t0: u64, n: u64, roll: f32| {
        for i in 0..n {
            let t = t0 + i * 100_000;
            packet(v, t, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
            packet(v, t + 1, true, 1, 1, 30, &[&0u32.to_le_bytes()[..], &roll.to_radians().to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
        }
    };
    let mut v = vec![];
    flight(&mut v, 1_765_000_000_000_000, 200, 10.);
    let held = |bytes: &[u8]| {
        let f = put_as(bytes, "flight.tlog");
        let d = pilot::day::day(f.parent().unwrap(), pilot::day::limits("Roll stays -30..30 deg\nover the whole log").unwrap()).unwrap();
        d.verdicts.iter().any(|v| v.answer == quarter_report::Answer::Held)
    };
    assert!(held(&v), "the good file passes");
    flight(&mut v, 1_764_999_000_000_000, 100, 60.);
    assert!(!held(&v), "the flight at 60 degrees was not read");
}
