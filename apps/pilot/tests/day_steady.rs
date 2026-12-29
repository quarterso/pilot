//! A survey is flown in straight lines at a constant speed. That is no sensor that has stopped.

use std::path::PathBuf;

use pilot::day::{day, limits};
use pilot::ulog::write::{data, header, info_str, msg, subscribe};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn notes(log: Vec<u8>) -> Vec<String> {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-day-steady-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    std::fs::write(f.0.join("a.ulg"), log).unwrap();
    let d = day(&f.0, limits("Ground speed max <= 20 m/s").unwrap()).unwrap();
    assert_eq!(d.exit(), 0, "{:?}", d.verdicts);
    d.files[0].notes.iter().filter(|n| n.contains("Ground speed did not change")).cloned().collect()
}

/// The way east and the speed east. 8 m/s from 30 to 70 s, a turn, 8 m/s back from 80 to 120 s, then a stop.
fn east(t: f64) -> (f64, f64) {
    match t {
        t if t < 20. => (0., 0.),
        t if t < 30. => (0.4 * (t - 20.).powi(2), 0.8 * (t - 20.)),
        t if t < 70. => (40. + 8. * (t - 30.), 8.),
        t if t < 80. => (360. + 8. * (t - 70.) - 0.8 * (t - 70.).powi(2), 8. - 1.6 * (t - 70.)),
        t if t < 120. => (360. - 8. * (t - 80.), -8.),
        t => (40., 0.01 * (t - 120.)),
    }
}

/// 140 s with ten samples a second, in the air from 10 to 130 s. The height moves all the time.
fn px4(moves: bool) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "vehicle_local_position:uint64_t timestamp;float x;float y;float z;float vx;float vy;float vz;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "vehicle_local_position");
    for i in 0..=1400u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let (y, vy) = east(t);
        let z = if (10. ..130.).contains(&t) { -30. - t.sin() } else { 0. };
        let row: Vec<u8> = [0., if moves { y } else { 0. }, z, 0., vy, -t.cos()].iter().flat_map(|x| (*x as f32).to_le_bytes()).collect();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..130.).contains(&t))]].concat());
        data(&mut v, 1, &[&stamp[..], &row].concat());
    }
    v
}

#[test]
fn a_survey_line_is_no_stopped_sensor() {
    assert_eq!(notes(px4(true)), Vec::<String>::new());
}

#[test]
fn a_speed_that_the_position_does_not_follow_is_said_once() {
    let n = notes(px4(false));
    assert!(n.len() == 1 && n[0].contains("in 2 stretches") && n[0].contains("The sensor may have stopped"), "{n:?}");
}
