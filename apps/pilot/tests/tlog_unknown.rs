//! MAVLink's own "unknown" values in a telemetry log: a battery voltage of 65535 (no battery monitor) and 255 satellites are
//! not numbers. A limit held against them has no data, so it is Not checked and never PASS.

use std::path::PathBuf;
use std::process::Command;

use pilot::day::{day, limits};
use pilot::tlog::write::packet;
use quarter_report::Answer;

const T0: u64 = 1_765_000_000_000_000;

/// 60 s at one packet of each kind a second. `volts(i)` is the raw millivolts of SYS_STATUS; the satellites are 255.
fn tlog(volts: fn(u64) -> u16) -> Vec<u8> {
    let mut v = vec![];
    for i in 0..60u64 {
        let t = T0 + i * 1_000_000;
        packet(&mut v, t, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 128 | 1, 4, 3]].concat());
        let mut sys = vec![0u8; 31];
        sys[14..16].copy_from_slice(&volts(i).to_le_bytes());
        sys[16..18].copy_from_slice(&(-1i16).to_le_bytes());
        packet(&mut v, t + 1, true, 1, 1, 1, &sys);
        let mut gps = vec![0u8; 30];
        gps[20..22].copy_from_slice(&65535u16.to_le_bytes());
        (gps[28], gps[29]) = (3, 255);
        packet(&mut v, t + 2, true, 1, 1, 24, &gps);
    }
    v
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn folder(name: &str, bytes: &[u8]) -> Folder {
    let f = Folder(std::env::temp_dir().join(format!("pilot-unknown-{}-{name}", std::process::id())));
    std::fs::create_dir_all(&f.0).unwrap();
    std::fs::write(f.0.join("flight.tlog"), bytes).unwrap();
    f
}

#[test]
fn an_unknown_voltage_and_255_satellites_are_no_data() {
    let bytes = tlog(|_| 65535);
    let log = pilot::tlog::read(&bytes).unwrap();
    assert!(log.signals["BAT.Volt"].v.iter().all(|v| v.is_nan()), "{:?}", &log.signals["BAT.Volt"].v[..3]);
    assert!(log.signals["GPS.NSats"].v.iter().all(|v| v.is_nan()), "{:?}", &log.signals["GPS.NSats"].v[..3]);
    let f = folder("none", &bytes);
    let d = day(&f.0, limits("over the whole log\nBattery voltage min >= 14 V\nSatellites min >= 10\n").unwrap()).unwrap();
    assert_eq!(d.verdicts.len(), 2);
    for v in &d.verdicts {
        assert!(matches!(v.answer, Answer::NotChecked(_)) && v.value.is_none(), "{:?} {:?}", v.answer, v.value);
    }
}

#[test]
fn a_voltage_that_becomes_known_is_shown_without_the_unknown_ones() {
    let bytes = tlog(|i| if i < 5 || i >= 55 { 65535 } else { 16_200 });
    let log = pilot::tlog::read(&bytes).unwrap();
    assert_eq!(log.signals["BAT.Volt"].v.iter().filter(|v| v.is_finite()).count(), 50);
    let f = folder("some", &bytes);
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("flight").arg(f.0.join("flight.tlog")).output().unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(out.contains("16.2 V to 16.2 V") && !out.contains("NaN") && !out.contains("65.5"), "{out}");
    // Samples that are unknown cannot make a PASS: what the battery had then is not known.
    let d = day(&f.0, limits("over the whole log\nBattery voltage min >= 14 V\n").unwrap()).unwrap();
    assert!(matches!(d.verdicts[0].answer, Answer::NotChecked(_)), "{:?}", d.verdicts[0].answer);
}
