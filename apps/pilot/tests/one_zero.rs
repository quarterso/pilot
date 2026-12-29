//! The same event has the same second in every command, and each says where it counts from.

mod round9_common;
use pilot::ulog::write::{data, header, info_str, msg, subscribe};
use round9_common::*;

/// A PX4 whose logger begins 55 s after it was switched on, and runs for 30 s. The pack drops to 13 V in second 20 of the log.
fn px4() -> Vec<u8> {
    let mut v = header(0);
    msg(&mut v, b'F', b"vehicle_land_detected:uint64_t timestamp;bool landed;");
    msg(&mut v, b'F', b"battery_status:uint64_t timestamp;float voltage_v;");
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "battery_status");
    for i in 0..=300u64 {
        let stamp = (55_000_000 + i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(50..250).contains(&i))]].concat());
        data(&mut v, 1, &[&stamp[..], &(if (200..210).contains(&i) { 13f32 } else { 15. + (i % 7) as f32 / 100. }).to_le_bytes()[..]].concat());
    }
    v
}

#[test]
fn flights_and_find_name_the_same_second() {
    let d = folder();
    put(&d, &[("logs/limits.txt", "Battery voltage min >= 14 V\n")]);
    std::fs::write(d.join("logs/a.ulg"), px4()).unwrap();
    let (code, words, j) = once(&d, &["flights"], &["logs"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["limits"][0]["at_s"], 20., 1e-6);
    assert!(j["times"].as_str().unwrap().contains("from the start of each log"));
    let (code, words, j) = once(&d, &["find"], &["logs", "--where", "battery_status.voltage_v < 14"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["flights"][0]["first_s"], 20., 1e-6);
    for (cmd, args) in [("flights", vec!["logs"]), ("find", vec!["logs", "--where", "battery_status.voltage_v < 14"])] {
        let out = String::from_utf8_lossy(&ask(&d, &[cmd], &args).stdout).into_owned();
        assert_eq!(out.matches("Times are in seconds from the start of").count(), 1, "{cmd}: {out}");
    }
}

#[test]
fn a_table_that_begins_later_says_how_to_get_back() {
    // From 180 s to 190 s, with the peak at 185 s.
    let table = (0..=100).fold("time,strain\n".to_string(), |s, i| s + &format!("{:.1},{}\n", 180. + f64::from(i) / 10., if i == 50 { 9. } else { f64::from(i % 5) }));
    let (code, words, j) = run(&["flights"], &[("d/a.csv", &table), ("d/limits.txt", "strain max <= 5 no unit\n")], &["d"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["limits"][0]["at_s"], 5., 1e-6);
    assert!(words.contains("at 180 s in the file. Add 180 s"), "{words}");
    let (_, words, j) = run(&["find"], &[("d/a.csv", &table)], &["d", "--where", "strain > 5"]);
    close(&j["flights"][0]["first_s"], 5., 1e-6);
    assert!(words.contains("For a table, that is its first row"), "{words}");
}
