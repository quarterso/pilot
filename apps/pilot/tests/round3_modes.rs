//! Round 3, row 16: the flight modes of a log, each with its start, its end and who or what asked for it when the log says so,
//! and each failsafe with its time. `pilot failsafe LOG` (failsafe.txt beside it) prints both.
//! The logs are MADE BY THIS TEST. The reasons are ArduPilot's ModeReason (libraries/AP_Vehicle/ModeReason.h, opened on
//! 2026-12-22: 1 RC_COMMAND, 2 GCS_COMMAND, 3 RADIO_FAILSAFE) and PX4's vehicle_status.nav_state_user_intention
//! (msg/versioned/VehicleStatus.msg, opened on 2026-12-22).

use std::process::Command;

use pilot::dataflash::write::{fmt, message};
use pilot::failsafe;
use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};

/// A copter log of 40 s. Modes: Loiter (5) at 10 s because of the radio (1), RTL (6) at 20 s because of the radio failsafe (3),
/// Land (9) at 30 s because the ground station said so (2). ERR: radio failsafe (subsystem 5, code 1) at 19.5 s. The last record
/// is at 40 s. `rsn` is the reason written with the third mode (a number that is not known gives words that say so).
fn copter(rsn: [u8; 3], with_reason: bool) -> Vec<u8> {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 12, 3 + 8 + 64, "MSG", "QZ", "TimeUS,Message");
    if with_reason {
        fmt(&mut v, 13, 3 + 8 + 3, "MODE", "QMBB", "TimeUS,Mode,ModeNum,Rsn");
    } else {
        fmt(&mut v, 13, 3 + 8 + 2, "MODE", "QMB", "TimeUS,Mode,ModeNum");
    }
    fmt(&mut v, 20, 3 + 8 + 8, "RCOU", "QHHHH", "TimeUS,C1,C2,C3,C4");
    fmt(&mut v, 22, 3 + 8 + 2, "ERR", "QBB", "TimeUS,Subsys,ECode");
    let mut m = 1_000_000u64.to_le_bytes().to_vec();
    let mut words = b"ArduCopter V4.5.7 (2a3dc4b7)".to_vec();
    words.resize(64, 0);
    m.extend(words);
    message(&mut v, 12, &m);
    let us = |s: f64| (1_000_000 + (s * 1e6) as u64).to_le_bytes().to_vec();
    for (s, n, r) in [(10., 5u8, rsn[0]), (20., 6, rsn[1]), (30., 9, rsn[2])] {
        let mut b = us(s);
        b.extend([n, n]);
        if with_reason {
            b.push(r);
        }
        message(&mut v, 13, &b);
    }
    let mut e = us(19.5);
    e.extend([5, 1]);
    message(&mut v, 22, &e);
    let mut b = us(40.);
    [1500u16; 4].iter().for_each(|x| b.extend(x.to_le_bytes()));
    message(&mut v, 20, &b);
    v
}

fn run(log: &[u8], file: &str) -> (Option<i32>, serde_json::Value, String) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round3-modes-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("failsafe.txt"), file).unwrap();
    let f = d.join("flight.bin");
    std::fs::write(&f, log).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("failsafe").arg(&f).args(extra).output().unwrap();
    let j = ask(&["--json"]);
    let w = ask(&[]);
    let text = String::from_utf8_lossy(&w.stdout).into_owned();
    (j.status.code(), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null), text)
}

const RULE: &str = "Rule: Radio | trigger = radio lost | mode = RTL | within = 3 s\n";

#[test]
fn every_mode_has_its_start_its_end_and_who_asked_and_the_failsafe_has_its_time() {
    let (code, j, words) = run(&copter([1, 3, 2], true), RULE);
    assert_eq!(code, Some(0), "{words}");
    let modes = j["modes"].as_array().unwrap_or_else(|| panic!("{j}"));
    assert_eq!(modes.len(), 3, "{j}");
    let base = modes[0]["from"].as_f64().unwrap();
    // The first mode begins at 10 s of the file: the others are 10 and 20 s after it, the last one ends at the last record, 40 s.
    let at = |i: usize, k: &str| modes[i][k].as_f64().unwrap() - base;
    for (i, (name, from, to, by)) in [("Loiter", 0., 10., "the pilot, by radio"), ("RTL", 10., 20., "radio failsafe"), ("Land", 20., 30., "the ground station")].into_iter().enumerate() {
        assert_eq!(modes[i]["name"], name, "{j}");
        assert!((at(i, "from") - from).abs() < 1e-6 && (at(i, "to") - to).abs() < 1e-6, "{name}: {j}");
        assert_eq!(modes[i]["asked_by"], by, "{j}");
    }
    // The radio failsafe came 9.5 s after the first mode began: 0.5 s before RTL.
    let t = &j["triggers"][0];
    assert_eq!(t["what"], "Radio failsafe", "{j}");
    assert!((t["t"].as_f64().unwrap() - base - 9.5).abs() < 1e-6, "{j}");
    // The words a person reads have the same.
    assert!(words.contains("0  10  Loiter  the pilot, by radio\n") && words.contains("10  20  RTL  radio failsafe\n") && words.contains("20  30  Land  the ground station\n"), "{words}");
    assert!(words.contains("Triggers found\n  9.5  Radio failsafe  ERR.Subsys"), "{words}");
}

#[test]
fn a_reason_that_is_not_known_or_not_written_is_said_so() {
    let (_, j, w) = run(&copter([1, 99, 0], true), RULE);
    assert_eq!(j["modes"][1]["asked_by"], "reason 99 (not known here)", "{w}");
    assert_eq!(j["modes"][2]["asked_by"], "not said (unknown)", "{w}");
    // A log whose MODE message has no reason column: the mode is there, who asked is not in the log. Nothing is guessed.
    let (_, j, w) = run(&copter([0; 3], false), RULE);
    assert_eq!(j["modes"].as_array().map(Vec::len), Some(3), "{w}");
    assert!(j["modes"].as_array().unwrap().iter().all(|m| m["asked_by"] == "not in the log"), "{j}");
}

fn series(p: &[(f64, f64)]) -> Series {
    Series { t: p.iter().map(|x| x.0).collect(), v: p.iter().map(|x| x.1).collect() }
}

/// PX4: Position (2) chosen by the user from 100 s, then the vehicle goes to Return (5) at 110 s while the user's choice stays
/// Position and the failsafe flag is on; Land (18) at 120 s, which the user chose.
#[test]
fn a_px4_mode_that_the_vehicle_took_itself_says_what_the_user_had_chosen() {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("vehicle_status.nav_state".into(), series(&[(100., 2.), (110., 5.), (120., 18.), (130., 18.)]));
    l.signals.insert("vehicle_status.nav_state_user_intention".into(), series(&[(100., 2.), (110., 2.), (120., 18.), (130., 18.)]));
    l.signals.insert("vehicle_status.failsafe".into(), series(&[(100., 0.), (110., 1.), (120., 0.), (130., 0.)]));
    let s = failsafe::run(&Flight::new(l.clone()));
    let by: Vec<(&str, &str)> = s.modes.iter().map(|m| (m.name.as_str(), m.asked.as_str())).collect();
    assert_eq!(by, [("Position", "the user chose it"), ("Return", "the vehicle itself (failsafe on); the user had chosen Position"), ("Land", "the user chose it")]);
    l.signals.remove("vehicle_status.nav_state_user_intention");
    let s = failsafe::run(&Flight::new(l));
    assert!(s.modes.iter().all(|m| m.asked == "not in the log"), "{:?}", s.modes);
}
