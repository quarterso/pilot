//! Rows 110 and 111, telemetry while it comes in. REAL are packets out of a recording of an ArduCopter of July 2015: the file
//! examples/flight_replay/flight.tlog of dronekit-python (opened 2026-12-24). The other packets are MADE BY THIS TEST (tlog::write),
//! with the checksum of MAVLink, and sent over UDP to the program on this computer. No vehicle and no radio were there.

mod round9_common;
use pilot::live::{frames, Watch};
use pilot::tlog::write::packet;
use round9_common::*;
use std::io::{BufRead, BufReader, Read};
use std::net::UdpSocket;
use std::process::{Command, Stdio};
use std::time::Duration;

const RULES: &str = "Rule: low battery | BAT.Volt < 14.2 | 0.3 s | land now\nRule: steep | ATT.Roll > 45 | 0 s | level the wings\nSilence: 0.5 s | link lost, watch the aircraft\nEnd: 3\n";

/// Heartbeat of the vehicle, SYS_STATUS, GPS_RAW_INT, GLOBAL_POSITION_INT, ATTITUDE, VIBRATION and STATUSTEXT, byte for byte.
const REAL: [&str; 7] = [
    "fe095a01010000000000020351030377d6",
    "fe1f330101012ffc61002f1c61002ffc6100a000f52f3500000000000000000000000000630e47",
    "fe1e3701011800000000000000003314eceabadde8582efb08000f27ffff00000000010063b4",
    "fe1c3a01012175af00000000000000000000de030000de030000f0ffffff0300786b33f3",
    "fe1c3e01011e76af0000f029583c00c0d3b8c1a4bdbf4c9fb4bac83d093b5bb21bbb046a",
    "fe20460101f17866ad020000000006ca793d2eb7603de9cb163e000000000000000000000000d400",
    "fe33c80101fd0350726541726d3a204e6565642033442046697800000000000000000000000000000000000000000000000000000000000000bed4",
];

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

/// The checksum of MAVLink, bit by bit: polynomial 0x1021 with its bits turned around, and CRC_EXTRA at the end.
fn seal(f: &mut [u8], extra: u8) {
    let end = f.len() - 2;
    let mut crc = 0xFFFF_u16;
    for b in f[1..end].iter().copied().chain([extra]) {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { crc >> 1 ^ 0x8408 } else { crc >> 1 };
        }
    }
    f[end..].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn rows_110_and_111_packets_of_a_real_vehicle_are_read_and_a_damaged_one_is_not() {
    let real: Vec<Vec<u8>> = REAL.iter().map(|h| bytes(h)).collect();
    // What the bytes say by the fields of MAVLink's common.xml: 12277 mV, 0.53 A, 588.59 m, 0.99 m above the home, and so on.
    let d = folder();
    put(&d, &[("r.txt", "Rule: volt | BAT.Volt > 12 | 0 s | x\nRule: amps | BAT.Curr < 0.5 | 0 s | x\nSilence: 5 s | x\nEnd: 3\n")]);
    let mut w = Watch::new(d.join("r.txt").to_str().unwrap()).unwrap();
    let mut said = vec![];
    for (i, p) in real.iter().enumerate() {
        assert_eq!(frames(p), [&p[..]], "its own checksum is right");
        said.extend(w.feed(i as f64 / 10., &frames(p)));
    }
    assert!(said.len() == 2 && said[0].contains("BAT.Volt is 12.277") && said[1].contains("VEHICLE PreArm: Need 3D Fix"), "{said:?}");
    let all: Vec<u8> = real.iter().enumerate().flat_map(|(i, p)| [&(1_436_056_000_000_000 + i as u64 * 100_000).to_be_bytes()[..], p].concat()).collect();
    let log = pilot::tlog::read(&all).unwrap();
    for (name, v, tol) in [("BAT.Volt", 12.277, 1e-9), ("BAT.Curr", 0.53, 1e-9), ("GPS.Alt", 588.59, 1e-9), ("GPS.NSats", 0., 0.), ("GPS.HDop", 99.99, 1e-9), ("CTUN.Alt", 0.99, 1e-9), ("ATT.Roll", 0.755_937, 1e-5), ("ATT.Yaw", -84.888_876, 1e-5), ("VIBE.VibeZ", 0.147_262, 1e-5), ("MODE.ModeNum", 0., 0.)] {
        assert!((log.signals[name].v[0] - v).abs() <= tol, "{name}: {}", log.signals[name].v[0]);
    }
    // One bit anywhere behind the first two bytes: the packet does not count.
    for p in &real {
        for i in 2..p.len() {
            // A different number of the message has no checksum that Pilot knows.
            if i != 5 {
                let mut bad = p.clone();
                bad[i] ^= 0x10;
                assert!(frames(&bad).is_empty(), "byte {i}");
            }
        }
    }
}

#[test]
fn a_link_that_never_speaks_is_called_and_a_second_vehicle_is_not_mixed_in() {
    // Nothing at all, as with a wrong port.
    let mut w = watch();
    assert!(w.tick(0.4).is_none());
    assert!(w.tick(0.6).unwrap().contains("link lost, watch the aircraft"));
    // Vehicle 2 has a flat battery. It is not the one that is watched.
    let mut w = watch();
    let mut two = datagram(9., 3.);
    let mut at = 0;
    for extra in [50, 124, 39] {
        // MAVLink 2: 10 bytes, the body and 2 of checksum. The vehicle is byte 5.
        let end = at + 12 + usize::from(two[at + 1]);
        two[at + 5] = 2;
        seal(&mut two[at..end], extra);
        at = end;
    }
    assert_eq!((at, frames(&two).len()), (two.len(), 3), "three whole packets of vehicle 2");
    let mut said = vec![];
    for i in 0..10 {
        let t = f64::from(i) / 10.;
        said.extend(w.feed(t, &frames(&datagram(15.8, 3.))));
        said.extend(w.feed(t + 0.05, &frames(&two)));
    }
    assert!(said.is_empty(), "{said:?}");
    let end: Vec<_> = w.checks(0.95).into_iter().map(|c| (c.name, c.res.word())).collect();
    assert_eq!(end, [("low battery".to_string(), "PASS"), ("steep".to_string(), "PASS"), ("Other vehicles".to_string(), "Not checked")]);
    // A limit that is broken when the watch ends, for less than its time, was not kept.
    let mut w = watch();
    let (said, end) = fly(&mut w, 20, |t| if t > 1.75 { 14. } else { 15.8 }, |_| 3., |_| true);
    assert!(said.is_empty() && end[0].1 == "Not checked", "{said:?} {end:?}");
    // A signal that begins a second after the others was not watched before.
    let mut w = watch();
    let whole = datagram(15.8, 3.);
    let beat = 12 + usize::from(whole[1]);
    assert_eq!(frames(&whole[..beat]).len(), 1);
    for i in 0..20 {
        w.feed(f64::from(i) / 10., &frames(if i < 10 { &whole[..beat] } else { &whole }));
    }
    assert!(w.checks(1.95).iter().all(|c| c.res.word() == "Not checked"));
}

/// One datagram: a heartbeat of an ArduCopter, its battery and its roll. Without the 8 bytes of time that a log has.
fn datagram(volt: f64, roll: f64) -> Vec<u8> {
    let mut all = vec![];
    let mut add = |id: u32, extra: u8, body: &[u8]| {
        let mut one = vec![];
        packet(&mut one, 0, true, 1, 1, id, body);
        seal(&mut one[8..], extra);
        all.extend(&one[8..]);
    };
    add(0, 50, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
    let mut sys = vec![0u8; 31];
    sys[14..16].copy_from_slice(&((volt * 1000.).round() as u16).to_le_bytes());
    sys[16..18].copy_from_slice(&1250i16.to_le_bytes());
    add(1, 124, &sys);
    add(30, 39, &[&0u32.to_le_bytes()[..], &(roll.to_radians() as f32).to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
    all
}

fn watch() -> Watch {
    let d = folder();
    put(&d, &[("r.txt", RULES)]);
    Watch::new(d.join("r.txt").to_str().unwrap()).unwrap()
}

/// 10 datagrams a second; what is called out, and the results at the end.
fn fly(w: &mut Watch, n: usize, volt: impl Fn(f64) -> f64, roll: impl Fn(f64) -> f64, there: impl Fn(f64) -> bool) -> (Vec<String>, Vec<(String, &'static str)>) {
    let mut said = vec![];
    for i in 0..n {
        let t = i as f64 / 10.;
        if there(t) {
            let d = datagram(volt(t), roll(t));
            assert_eq!(frames(&d).len(), 3);
            said.extend(w.feed(t, &frames(&d)));
        }
        said.extend(w.tick(t));
    }
    (said, w.checks((n - 1) as f64 / 10.).into_iter().map(|c| (c.name, c.res.word())).collect())
}

#[test]
fn row_110_a_sortie_is_watched_live_and_anomalies_are_called() {
    // The program itself, over UDP: 14 V from the second half second on, and one moment of a steep roll.
    let d = folder();
    put(&d, &[("r.txt", RULES)]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["live", "--rules", "r.txt", "--port", "0", "--for", "4 s"]).current_dir(&d).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let port: u16 = first.split("127.0.0.1:").nth(1).and_then(|r| r.split('.').next()).and_then(|p| p.parse().ok()).unwrap_or_else(|| panic!("{first}"));
    let from = UdpSocket::bind("127.0.0.1:0").unwrap();
    from.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
    for i in 0..25 {
        from.send_to(&datagram(if i < 5 { 15.8 } else { 14. }, if i == 15 { 60. } else { 3. }), ("127.0.0.1", port)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    // Nothing comes back to the sender: Pilot only listens.
    assert!(from.recv_from(&mut [0u8; 64]).is_err());
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(3), "{rest}");
    let calls: Vec<&str> = rest.lines().filter(|l| l.contains("CALL")).collect();
    assert_eq!(calls.iter().filter(|l| l.contains("low battery: BAT.Volt is 14 (< 14.2): land now")).count(), 1, "{rest}");
    assert_eq!(calls.iter().filter(|l| l.contains("steep: ATT.Roll is 60") && l.contains("level the wings")).count(), 1, "{rest}");
    // After the last packet the link is silent.
    assert!(calls.last().unwrap().contains("link lost, watch the aircraft"), "{rest}");
}

#[test]
fn a_rule_is_called_once_after_its_time_and_silence_is_called() {
    let mut w = watch();
    let (said, end) = fly(&mut w, 50, |_| 15.8, |_| 3., |_| true);
    assert_eq!((said, end), (vec![], vec![("low battery".to_string(), "PASS"), ("steep".to_string(), "PASS")]));
    // Low for 0.2 s only: no call. Low from 2 s to 3 s: one call at 2.3 s, and one word when it is over.
    let mut w = watch();
    let (said, _) = fly(&mut w, 50, |t| if (0.95..1.15).contains(&t) || (1.95..2.95).contains(&t) { 14. } else { 15.8 }, |_| 3., |_| true);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("2.3 s  CALL    low battery") && said[1].starts_with("3 s  OK      low battery"), "{said:?}");
    // No packets from 2 s to 4 s: the call comes 0.5 s after the last one, and then that they are back.
    let mut w = watch();
    let (said, end) = fly(&mut w, 50, |_| 15.8, |_| 3., |t| !(1.95..3.95).contains(&t));
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("no telemetry for") && said[1].contains("BACK"), "{said:?}");
    assert!(end.contains(&("low battery".to_string(), "Not checked")) && end.contains(&("Telemetry".to_string(), "FAIL")), "{end:?}");
    // Noise and half packets do no harm.
    let whole = datagram(15., 1.);
    for n in 0..whole.len() {
        let _ = watch().feed(0., &frames(&whole[..n]));
        let _ = watch().feed(0., &frames(&whole[n..]));
    }
}

#[test]
fn row_111_telemetry_is_recorded_and_analysed_afterwards() {
    let d = folder();
    put(&d, &[("r.txt", RULES)]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["live", "--rules", "r.txt", "--port", "0", "--for", "3 s", "--record", "f.tlog"]).current_dir(&d).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let port: u16 = first.split("127.0.0.1:").nth(1).and_then(|r| r.split('.').next()).and_then(|p| p.parse().ok()).unwrap_or_else(|| panic!("{first}"));
    let from = UdpSocket::bind("127.0.0.1:0").unwrap();
    for i in 0..20 {
        from.send_to(&datagram(16. - f64::from(i) / 100., f64::from(i)), ("127.0.0.1", port)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    child.wait().unwrap();
    assert!(rest.contains("Recorded: f.tlog"), "{rest}");
    // Every value that was sent is in the log, in its order and its unit.
    let log = pilot::log::read_path(&d.join("f.tlog"), None).unwrap();
    let (volt, roll) = (&log.signals["BAT.Volt"].v, &log.signals["ATT.Roll"].v);
    assert_eq!((volt.len(), roll.len()), (20, 20), "{rest}");
    assert!((0..20).all(|i| (volt[i] - (16. - i as f64 / 100.)).abs() < 1e-6 && (roll[i] - i as f64).abs() < 1e-4), "{volt:?} {roll:?}");
    assert!(log.unread.is_none() && log.torn == 0);
    // And the other commands read it as any log.
    let (code, words, _) = once(&d, &["flight"], &["f.tlog"]);
    assert!(code != Some(2) && words.contains("ArduCopter"), "{words}");
    let (code, words, _) = once(&d, &["datacheck"], &["f.tlog", "--signal", "BAT.Volt", "--min", "15 V", "--max", "17 V", "--max-gap", "2 s"]);
    assert!(code != Some(2), "{words}");
    // A record that is there is not written over, and without packets nothing is a PASS.
    assert_eq!(once(&d, &["live"], &["--rules", "r.txt", "--port", "0", "--for", "1 s", "--record", "f.tlog"]).0, Some(2));
    let (code, words, _) = once(&d, &["live"], &["--rules", "r.txt", "--port", "0", "--for", "0.3 s"]);
    assert_eq!(code, Some(5), "{words}");
    for rules in ["Rule: a | BAT.Volt ~ 14 | 2 s | x\nEnd: 1\n", "Rule: a | BAT.Volt < 14 | 2 | x\nEnd: 1\n", "Silence: 3 s | x\nEnd: 1\n", "Rule: a | BAT.Volt < 14 | 2 s | x\n"] {
        put(&d, &[("bad.txt", rules)]);
        assert_eq!(once(&d, &["live"], &["--rules", "bad.txt", "--for", "1 s", "--port", "0"]).0, Some(2), "{rules}");
    }
}

/// A mode that was last told long ago counted as new with every other packet, the heartbeat of a companion computer took the
/// place of that of the autopilot, and `Silence: 0 s` switched the call off without a word.
#[test]
fn an_old_mode_a_companion_and_a_silence_of_nothing() {
    let d = folder();
    put(&d, &[("m.txt", "Rule: mode | MODE.ModeNum > 90 | 0 s | look\nRule: steep | ATT.Roll > 45 | 0 s | level the wings\nSilence: 2 s | x\nEnd: 3\n"), ("z.txt", "Rule: steep | ATT.Roll > 45 | 0 s | x\nSilence: 0 s | x\nEnd: 2\n")]);
    let new = || Watch::new(d.join("m.txt").to_str().unwrap()).unwrap();
    let whole = datagram(15.8, 3.);
    let beat = 8 + usize::from(whole[1]);
    // One heartbeat, and then five seconds of all the rest.
    let mut w = new();
    for i in 0..50 {
        w.feed(f64::from(i) / 10., &frames(if i == 0 { &whole } else { &whole[beat..] }));
    }
    let end: Vec<_> = w.checks(4.9).into_iter().map(|c| (c.name, c.res.word())).collect();
    assert_eq!(end, [("mode".to_string(), "Not checked"), ("steep".to_string(), "PASS")]);
    // Component 191 of the same vehicle has a heartbeat too. The roll of the autopilot is still the one that is watched.
    let mut other = whole[..beat].to_vec();
    other[4] = 191;
    seal(&mut other, 50);
    let mut w = new();
    w.feed(0., &frames(&whole));
    w.feed(0.1, &frames(&other));
    let said = w.feed(0.2, &frames(&datagram(15.8, 60.)[beat..]));
    assert!(said.len() == 1 && said[0].contains("level the wings"), "{said:?}");
    let e = Watch::new(d.join("z.txt").to_str().unwrap()).err().unwrap();
    assert!(e.contains("line 2") && e.contains("above 0"), "{e}");
}
