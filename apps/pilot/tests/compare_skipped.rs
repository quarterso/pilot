//! `pilot compare A B --limit` on a new log with a kind of message that was skipped: a limit that held is Not checked,
//! exit 5, as on the day page. What crossed still fails. And a day with such a log never ends with 0.

use pilot::compare::{CompareOptions, Limit, compare_paths};
use pilot::day::{day, limits};
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};

fn log() -> Vec<u8> {
    let mut v = header(0);
    msg(&mut v, b'F', b"vehicle_attitude:uint64_t timestamp;float roll;uint8_t[60000] pad;");
    msg(&mut v, b'F', b"vehicle_air_data:uint64_t timestamp;float baro_alt_meter;");
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "MAV_TYPE", 2.);
    subscribe(&mut v, 0, 0, "vehicle_attitude");
    subscribe(&mut v, 0, 1, "vehicle_air_data");
    for i in 0..100u64 {
        let t = (i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&t[..], &0f32.to_le_bytes()[..], &vec![0u8; 60_000][..]].concat());
        data(&mut v, 1, &[&t[..], &(300f32 + i as f32 * 0.01).to_le_bytes()[..]].concat());
    }
    v
}

fn file(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pilot-cmp-skipped-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("1.ulg");
    std::fs::write(&f, log()).unwrap();
    f
}

fn limit(max: f64) -> CompareOptions {
    CompareOptions { tolerance: 0., limits: vec![Limit { signal: "vehicle_air_data.baro_alt_meter".into(), min: None, max: Some(max) }] }
}

#[test]
fn a_limit_that_held_on_a_log_with_a_skipped_type_is_not_checked() {
    let f = file("held");
    let r = compare_paths(&f, &f, None, &limit(1000.));
    std::fs::remove_dir_all(f.parent().unwrap()).ok();
    let words = r.words();
    assert!(!words.contains("[passed]"), "{words}");
    assert!(words.contains("[not checked]") && words.contains("vehicle_attitude"), "{words}");
    assert_eq!(r.exit.code(), 5, "{}", r.verdict());
}

#[test]
fn a_limit_that_crossed_on_such_a_log_still_fails() {
    let f = file("crossed");
    let r = compare_paths(&f, &f, None, &limit(100.));
    std::fs::remove_dir_all(f.parent().unwrap()).ok();
    assert!(r.words().contains("[failed]"));
    assert_eq!(r.exit.code(), 3);
}

#[test]
fn a_day_with_a_skipped_type_and_no_limits_does_not_end_with_0() {
    let f = file("day");
    let d = day(f.parent().unwrap(), limits("").unwrap()).unwrap();
    std::fs::remove_dir_all(f.parent().unwrap()).ok();
    assert_eq!(d.exit(), 5);
}
