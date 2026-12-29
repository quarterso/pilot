//! A kind of message that cannot be read is skipped, and the rest of the log is kept. Whatever was to be held against a
//! signal of it is Not checked, with that reason, and never passes.

use pilot::day::{day, limits, Answer};
use pilot::day_out;
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};

/// vehicle_attitude fits a message but would make 60,000 signals of it, so it is skipped. vehicle_air_data is fine.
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

#[test]
fn a_limit_on_a_signal_of_a_skipped_type_is_not_checked_and_the_page_says_which_type_and_why() {
    let dir = std::env::temp_dir().join(format!("pilot-skipped-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1.ulg"), log()).unwrap();
    let d = day(&dir, limits("Roll highest <= 30 deg").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(d.files[0].refused.is_none(), "the rest of the log is kept: {:?}", d.files[0].refused);
    let a = &d.verdicts[0].answer;
    assert!(matches!(a, Answer::NotChecked(w) if w.contains("vehicle_attitude") && w.contains("signals")), "{a:?}");
    let page = day_out::words(&d);
    assert!(page.contains("vehicle_attitude") && page.contains("not read"), "{page}");
    assert!(d.exit() == 5);
}

/// With a part of the log unread, nothing can pass: what held may have depended on it. What crossed stays crossed.
#[test]
fn nothing_passes_on_a_log_with_a_skipped_type_but_a_crossed_limit_still_fails() {
    let dir = std::env::temp_dir().join(format!("pilot-skipped2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1.ulg"), log()).unwrap();
    let d = day(&dir, limits("over the whole log\nvehicle_air_data.baro_alt_meter highest <= 1000 no unit\nvehicle_air_data.baro_alt_meter highest <= 100 no unit").unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let a: Vec<&Answer> = d.verdicts.iter().map(|v| &v.answer).collect();
    assert!(matches!(a[0], Answer::NotChecked(w) if w.contains("a part of the log could not be read: vehicle_attitude")), "{a:?}");
    assert_eq!(*a[1], Answer::Crossed, "{a:?}");
    assert_eq!(d.exit(), 3);
}
