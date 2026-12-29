//! Files of settings that go into an aircraft, on the command line: what may not be written, and what is left alone.

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::tlog::write::packet;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-check2-params-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The exit code, and everything that was said.
fn pilot(d: &Path, args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).current_dir(d).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// A PX4 that has 900 settings, of which each of `sent` went over the link once.
fn tlog(sent: &[(&str, f32)]) -> Vec<u8> {
    let t0 = 1_765_000_000_000_000u64;
    let mut v = vec![];
    packet(&mut v, t0, true, 1, 1, 0, &[0, 0, 0, 0, 2, 12, 129, 4, 3]);
    for (i, (name, value)) in sent.iter().enumerate() {
        let mut id = name.as_bytes().to_vec();
        id.resize(16, 0);
        packet(&mut v, t0 + 1_000_000 * (i as u64 + 1), true, 1, 1, 22, &[&value.to_le_bytes()[..], &900u16.to_le_bytes(), &[0, 0], &id, &[9]].concat());
    }
    v
}

/// The gain was 0.15 and was set to 0.11 in flight. The log has only the answer, 0.11, and 2 of 900 settings.
#[test]
fn a_telemetry_log_is_no_set_of_parameters() {
    let d = dir();
    std::fs::write(d.join("f.tlog"), tlog(&[("MC_ROLLRATE_P", 0.11), ("MC_PITCHRATE_P", 0.15)])).unwrap();
    for out in ["o.param", "o.params"] {
        for more in [&[][..], &["--values", "start"], &["--values", "end"]] {
            let (code, said) = pilot(&d, &[&["params", "f.tlog", "--write", out][..], more].concat());
            assert_eq!(code, Some(2), "{said}");
            assert!(said.contains("2 of 900") && !d.join(out).exists(), "{said}");
        }
        let (code, said) = pilot(&d, &["restore", "f.tlog", "--to", out]);
        assert_eq!(code, Some(5), "{said}");
        assert!(!said.contains("PASS") && !d.join(out).exists(), "{said}");
    }
    let (code, said) = pilot(&d, &["params", "f.tlog"]);
    assert_eq!(code, Some(5), "{said}");
    assert!(said.contains("Not checked") && !said.contains("No setting changed"), "{said}");
}

/// Between the two files the compass was changed and the airspeed sensor was calibrated. The old numbers belong to neither.
#[test]
fn a_new_sensor_and_a_new_zero_are_not_taken_back() {
    let d = dir();
    let set = |id: u32, zero: f64, gain: f64| format!("ARSPD_OFFSET,{zero}\nATC_RAT_RLL_P,{gain}\nCOMPASS_DEV_ID,{id}\nCOMPASS_PRIO1_ID,{id}\nSENS_DPRES_OFF,{zero}\n");
    std::fs::write(d.join("before.param"), set(97_539, 12.5, 0.135)).unwrap();
    std::fs::write(d.join("after.param"), set(131_874, 30.25, 0.25)).unwrap();
    let (code, said) = pilot(&d, &["restore", "before.param", "after.param", "--to", "back.param"]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(std::fs::read_to_string(d.join("back.param")).unwrap(), "ATC_RAT_RLL_P,0.135\n");
    for name in ["ARSPD_OFFSET", "COMPASS_DEV_ID", "COMPASS_PRIO1_ID", "SENS_DPRES_OFF"] {
        assert!(said.lines().any(|l| l.contains(name) && l.contains("left alone")), "{name}: {said}");
    }
}

/// A .param file has no column for the vehicle or the component: two of them would be mixed, or the wrong one written.
#[test]
fn the_settings_of_two_components_or_vehicles_are_not_mixed() {
    let d = dir();
    let put = |name: &str, text: &str| std::fs::write(d.join(name), text).unwrap();
    put("two.params", "1\t1\tA_ONE\t4\t6\n1\t2\tB_TWO\t4\t6\n");
    put("v2.params", "2\t1\tMC_ROLL_P\t6.5\t9\n");
    put("v1.params", "1\t1\tMC_ROLL_P\t7\t9\n");
    put("id1.param", "MAV_SYS_ID,1\nMC_ROLL_P,7\n");
    put("v2b.params", "2\t1\tMC_ROLL_P\t7\t9\n");
    for out in ["o.param", "o.params"] {
        let (code, said) = pilot(&d, &["params", "two.params", "--write", out]);
        assert_eq!(code, Some(2), "{said}");
        assert!(said.contains("different components") && !d.join(out).exists(), "{said}");
        for after in ["v1.params", "id1.param"] {
            let (code, said) = pilot(&d, &["restore", "v2.params", after, "--to", out]);
            assert_eq!(code, Some(2), "{said}");
            assert!(said.contains("vehicle 2") && said.contains("vehicle 1") && !d.join(out).exists(), "{said}");
        }
    }
    // One vehicle in both files is written, for that vehicle.
    let (code, said) = pilot(&d, &["restore", "v2.params", "v2b.params", "--to", "back.params"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(std::fs::read_to_string(d.join("back.params")).unwrap().ends_with("2\t1\tMC_ROLL_P\t6.5\t9\n"));
}
