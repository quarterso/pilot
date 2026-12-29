//! Every kind of file that Pilot reads, cut at every byte (at 400 places when it is over 20 KB, and at each of the last bytes
//! too), and opened through the door of the app. A cut must never panic, never hang, and never be read as whole where it is not:
//! what a cut log gives is what the whole log gives up to the cut (all but its last sample, which may differ only when the log
//! says it may be cut), and the settings and motors of a cut file are those of the whole one, or the file says that it may be cut.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pilot::dataflash::write::{fmt, message};
use pilot::flight::Flight;
use pilot::log::{FlightLog, Series, read_bytes};
use pilot::tlog::write::packet;

/// Where to cut: every byte of a small file, 400 places of a large one, and always the last 8 bytes.
fn cuts(len: usize) -> Vec<usize> {
    let mut v: Vec<usize> = if len <= 20_000 { (0..len).collect() } else { (0..400).map(|i| i * len / 400).collect() };
    v.extend(len.saturating_sub(8)..len);
    v.sort_unstable();
    v.dedup();
    v
}

/// Runs `one` on every cut; collects what panicked, what took long, and what it said was wrong.
fn each(kind: &str, whole: &[u8], one: impl Fn(&[u8]) -> Result<(), String>) {
    let mut bad = vec![];
    for n in cuts(whole.len()) {
        let start = Instant::now();
        match catch_unwind(AssertUnwindSafe(|| one(&whole[..n]))) {
            Err(_) => bad.push(format!("{kind} cut at {n} of {}: it panicked", whole.len())),
            Ok(Err(e)) => bad.push(format!("{kind} cut at {n} of {}: {e}", whole.len())),
            Ok(Ok(())) => {}
        }
        if start.elapsed() > Duration::from_secs(10) {
            bad.push(format!("{kind} cut at {n}: it took {:?}", start.elapsed()));
        }
    }
    assert!(bad.is_empty(), "{} faults, the first of them: {:#?}", bad.len(), &bad[..bad.len().min(8)]);
}

fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// What the cut log has must be what the whole log has: each signal a front part of the whole one. Only the last sample may
/// differ, and only when the log says that its end may be cut.
fn log_front(whole: &FlightLog, cut: &FlightLog) -> Result<(), String> {
    let said = cut.cut.is_some() || cut.unread.is_some() || cut.perhaps_cut.is_some() || cut.torn > 0 || !cut.skipped.is_empty();
    for (name, s) in &cut.signals {
        // A name cut short in a header has no numbers under it: it says nothing.
        if s.t.is_empty() {
            continue;
        }
        let Some(w) = whole.signals.get(name) else { return Err(format!("{name} is in the cut log and not in the whole one")) };
        let n = s.t.len();
        if n > w.t.len() || s.v.len() != n {
            return Err(format!("{name} has {n} samples, the whole log {}", w.t.len()));
        }
        for i in 0..n {
            let ok = same(s.t[i], w.t[i]) && same(s.v[i], w.v[i]);
            if !ok && !(i + 1 == n && said) {
                return Err(format!("{name} sample {i} of {n} is {} at {} and in the whole log {} at {}, and the log does not say that it may be cut", s.v[i], s.t[i], w.v[i], w.t[i]));
            }
        }
    }
    Ok(())
}

fn logs(kind: &str, bytes: Vec<u8>, time: Option<&'static str>) {
    let whole = read_bytes(&bytes, time).unwrap_or_else(|e| panic!("{kind}: the whole file is not read: {e}"));
    assert!(!whole.signals.is_empty(), "{kind}");
    each(kind, &bytes, |b| match read_bytes(b, time) {
        // Refused is an answer. It is not a PASS.
        Err(_) => Ok(()),
        Ok(log) => {
            let r = log_front(&whole, &log);
            // What the window and the commands do with a log that was read.
            let _ = Flight::new(log);
            r
        }
    });
}

fn at(bytes: &mut Vec<u8>, id: u8, t: u64, rest: &[u8]) {
    let mut b = t.to_le_bytes().to_vec();
    b.extend(rest);
    message(bytes, id, &b);
}

#[test]
fn a_cut_px4_log_never_gives_more_than_the_whole_one() {
    logs("ULog", pilot::sample::flight(6.5, 18., true), None);
}

#[test]
fn a_cut_ardupilot_log_never_gives_more_than_the_whole_one() {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
    fmt(&mut v, 20, 3 + 8 + 8, "RCOU", "QHHHH", "TimeUS,C1,C2,C3,C4");
    fmt(&mut v, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
    let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
    words.resize(64, 0);
    at(&mut v, 12, 1_000_000, &words);
    let mut name = b"BATT_CAPACITY".to_vec();
    name.resize(16, 0);
    at(&mut v, 11, 1_000_001, &[name, 5200f32.to_le_bytes().to_vec()].concat());
    for i in 0..60u64 {
        let rcou: Vec<u8> = [1500u16 + i as u16, 1600, 1700, 1800].iter().flat_map(|x| x.to_le_bytes()).collect();
        at(&mut v, 20, 1_000_000 + i * 100_000, &rcou);
    }
    logs("DataFlash", v, None);
}

#[test]
fn a_cut_telemetry_log_never_gives_more_than_the_whole_one() {
    const T0: u64 = 1_765_000_000_000_000;
    for v2 in [false, true] {
        let mut v = vec![];
        for i in 0..40u64 {
            let t = T0 + i * 100_000;
            packet(&mut v, t, v2, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 128 | 1, 4, 3]].concat());
            packet(&mut v, t + 1, v2, 1, 1, 30, &[&0u32.to_le_bytes()[..], &(i as f32).to_radians().to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
        }
        logs(if v2 { "tlog v2" } else { "tlog v1" }, v, None);
    }
}

/// An MCAP file with one JSON topic and 30 messages.
fn mcap() -> Vec<u8> {
    fn text(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u32).to_le_bytes().to_vec();
        v.extend(s.as_bytes());
        v
    }
    fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
        let body: Vec<u8> = parts.concat();
        let mut v = vec![op];
        v.extend((body.len() as u64).to_le_bytes());
        v.extend(body);
        v
    }
    let magic = b"\x89MCAP0\r\n";
    let mut v = [magic.to_vec(), rec(1, &[&text(""), &text("cut-files")]), rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/nav"), &text("json"), &0u32.to_le_bytes()])].concat();
    for i in 0..30u64 {
        let t = 1_000_000_000 + i * 100_000_000;
        v.extend(rec(5, &[&1u16.to_le_bytes(), &0u32.to_le_bytes(), &t.to_le_bytes(), &t.to_le_bytes(), format!("{{\"alt\": {}}}", 50 + i).as_bytes()]));
    }
    v.extend(rec(15, &[&0u32.to_le_bytes()]));
    v.extend(rec(2, &[&[0; 20]]));
    v.extend(magic);
    v
}

#[test]
fn a_cut_recording_never_gives_more_than_the_whole_one() {
    logs("MCAP", mcap(), None);
}

/// The smallest table in the repository, and a small one written here with words in it.
#[test]
fn a_cut_table_never_gives_more_than_the_whole_one() {
    let sample = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/track/quad-field.csv")).unwrap();
    logs("CSV", sample, None);
    let mut quoted = String::from("\"time\",\"alt, m\",\"note\"\n");
    (0..40).for_each(|i| quoted += &format!("{i},\"{}.25\",\"a \"\"b\"\", c\"\n", 50 + i));
    logs("quoted CSV", quoted.into_bytes(), None);
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-cut-files-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// Settings of a vehicle, in the file of Mission Planner (.param) and of QGroundControl (.params). What a cut file gives is
/// settings of the whole one, and a file with no line end after its last row says that it may be cut.
#[test]
fn a_cut_file_of_settings_never_gives_a_setting_that_is_not_in_the_whole_one() {
    let mut p = pilot::params::Params::new();
    (0..30).for_each(|i| _ = p.insert(format!("PARAM_{i}"), 0.25 * f64::from(i) + 0.125));
    for (name, text) in [("a.param", pilot::params::ardupilot(&p)), ("a.params", pilot::params::qground(&p, &p.keys().map(|k| (k.clone(), 9)).collect(), (1, 1)).unwrap())] {
        let whole = pilot::params::load(&{ let f = temp(name); std::fs::write(&f, &text).unwrap(); f }).unwrap();
        assert_eq!(whole.params.len(), 30, "{name}");
        let file = temp(&format!("cut-{name}"));
        each(name, text.as_bytes(), |b| {
            std::fs::write(&file, b).map_err(|e| e.to_string())?;
            let Ok(cut) = pilot::params::load(&file) else { return Ok(()) };
            let wrong = cut.params.iter().filter(|(k, v)| whole.params.get(*k).is_none_or(|w| !same(*w, **v))).count();
            // A last row without its line end may be cut: it says so (`doubts`), and at most that one row is not the whole one's.
            match (wrong, cut.doubts().is_empty()) {
                (0, _) => Ok(()),
                (1, false) => Ok(()),
                (n, _) => Err(format!("{n} settings are not those of the whole file, and the file does not say that it may be cut")),
            }
        });
    }
}

/// A rocket file (OpenRocket's): a cut one is refused, or it is the same rocket.
#[test]
fn a_cut_rocket_file_is_refused_or_is_the_same_rocket() {
    let bytes = pilot::rocket::ork::FIRST.as_bytes();
    let whole = pilot::rocket::ork::open(bytes).unwrap().rocket();
    each(".ork", bytes, |b| match pilot::rocket::ork::open(b) {
        Err(_) => Ok(()),
        Ok(f) => {
            let r = f.rocket();
            if r.parts.len() == whole.parts.len() && r.name == whole.name && r.parts.iter().zip(&whole.parts).all(|(a, b)| a.name == b.name && same(a.mass, b.mass) && same(a.length, b.length)) {
                let _ = pilot::rocket::flown(b);
                Ok(())
            } else {
                Err(format!("it was opened as a rocket of {} parts, the whole one has {}", r.parts.len(), whole.parts.len()))
            }
        }
    });
}


/// An aircraft file and the limits files of every check: a cut one is read or refused, and nothing panics.
#[test]
fn cut_aircraft_and_limits_files_are_read_or_refused() {
    each(".plane", pilot::plane::doc::FIRST.as_bytes(), |b| {
        let _ = pilot::plane::doc::Plane::read(&String::from_utf8_lossy(b));
        Ok(())
    });
    type Reader = fn(&str);
    let readers: Vec<(&str, &str, Reader)> = vec![
        ("step.txt", pilot::step::FIRST, |t| drop(pilot::step::read(t))),
        ("vibe.txt", pilot::vibe::FIRST, |t| drop(pilot::vibe::read(t))),
        ("gps.txt", pilot::gps::FIRST, |t| drop(pilot::gps::read(t))),
        ("sensors.txt", pilot::sensors::FIRST, |t| drop(pilot::sensors::read(t))),
        ("track.txt", pilot::track::FIRST, |t| drop(pilot::track::read(t))),
        ("rate.txt", pilot::rate::FIRST, |t| drop(pilot::rate::read(t))),
        ("ending.txt", pilot::ending::FIRST, |t| drop(pilot::ending::read(t))),
        ("failsafe.txt", pilot::failsafe::FIRST, |t| drop(pilot::failsafe::read(t))),
        ("config.txt", pilot::config::FIRST, |t| drop(pilot::config::read(t))),
        ("balance.txt", pilot::plane::balance::FIRST, |t| drop(pilot::plane::balance::read(t))),
        ("limits.txt", "# Day\nover the whole log\nRoll stays -30..30 deg\nAltitude max <= 120 m\nin Mission: Speed max <= 20 m/s\nRoll -30..30 deg for 2 s\nestimator_status.mag_test_ratio stays <= 1 no unit\n", |t| drop(pilot::day::limits(t))),
    ];
    for (name, text, read) in readers {
        each(name, text.as_bytes(), |b| {
            read(&String::from_utf8_lossy(b));
            Ok(())
        });
    }
}

/// A map of the signal names that a log of each kind gives, to see that no sample file here is empty.
#[test]
fn the_samples_are_not_empty() {
    let kinds: BTreeMap<&str, usize> = [("ulog", pilot::sample::flight(6.5, 18., true).len()), ("mcap", mcap().len())].into();
    assert!(kinds.values().all(|n| *n > 100), "{kinds:?}");
    let s = Series::default();
    assert!(s.t.is_empty());
}
