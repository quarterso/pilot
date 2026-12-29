//! A folder with a ground station's telemetry log: it is read and checked, not refused.

use pilot::day::{day, limits};
use pilot::tlog::write::packet;

#[test]
fn a_day_reads_a_telemetry_log() {
    let t0 = 1_765_000_000_000_000u64;
    let mut v = vec![];
    for i in 0..200u64 {
        let t = t0 + i * 100_000;
        packet(&mut v, t, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
        let roll = (10f32 * (i as f32 * 0.1).sin()).to_radians();
        packet(&mut v, t + 1, i % 2 == 0, 1, 1, 30, &[&0u32.to_le_bytes()[..], &roll.to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
    }
    let dir = std::env::temp_dir().join(format!("pilot-tlog-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("flight.tlog"), &v).unwrap();
    let d = day(&dir, limits("Roll stays -30..30 deg\nover the whole log").unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(d.refused(), 0, "{:?}", d.files[0].refused);
    assert!(d.files[0].signals.iter().any(|s| s == "ATT.Roll"));
    assert!(!d.verdicts.is_empty() && d.verdicts[0].value.is_some_and(|v| (v.abs() - 10.).abs() < 0.5), "{:?}", d.verdicts);
}
