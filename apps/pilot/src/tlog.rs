//! MAVLink telemetry logs (`.tlog`), as ground stations write them: each packet behind 8 bytes of the time it was
//! received, in microseconds since 1970, big-endian. MAVLink 1 packets begin with 0xFE, MAVLink 2 with 0xFD.
//!
//! The messages that Pilot needs are turned into the names of ArduPilot's own log, in the same units, so that every
//! view, finding and limit works as for a `.bin`: ATT (degrees), GPS, BAT, CTUN.Alt (height above home), VIBE, RCOU,
//! MODE and the parameters. The mode of a PX4 has the name and the numbers of its own log, vehicle_status.nav_state. Only the vehicle is read, not the ground station. The checksum of
//! each message that is read here is checked. A packet with a wrong one, or that does not fit the stream, is skipped and counted.

use std::collections::BTreeMap;

use crate::log::{FlightLog, Message, ReadError, Series, Unread};

/// Time of 2005 to 2100 in microseconds, then a start byte.
pub fn is_tlog(b: &[u8]) -> bool {
    starts(b, 0)
}

fn starts(b: &[u8], at: usize) -> bool {
    let Some(head) = b.get(at..at + 9) else { return false };
    let ts = u64::from_be_bytes(head[..8].try_into().expect("eight"));
    (1_100_000_000_000_000..4_100_000_000_000_000).contains(&ts) && matches!(head[8], 0xFE | 0xFD)
}

/// One packet: when it came, who sent it, which message, and what is in it (padded with the zeros MAVLink 2 leaves out).
pub(crate) struct Packet {
    pub(crate) t: f64,
    pub(crate) sys: u8,
    pub(crate) comp: u8,
    pub(crate) id: u32,
    /// MAVLink 2, which may write more fields behind those of the message.
    pub(crate) v2: bool,
    /// The sequence number of the sender.
    pub(crate) seq: u8,
    /// Where its start byte is in the file.
    pub(crate) at: usize,
    pub(crate) body: Vec<u8>,
}

/// The packets, the bytes that were skipped, and the bytes at the end that are no whole packet.
pub(crate) fn packets(b: &[u8]) -> (Vec<Packet>, usize, usize) {
    let (mut out, mut torn, mut at) = (vec![], 0usize, 0usize);
    while at + 9 <= b.len() {
        if !starts(b, at) {
            at += 1;
            torn += 1;
            continue;
        }
        let ts = u64::from_be_bytes(b[at..at + 8].try_into().expect("eight"));
        let p = at + 8;
        let head = match b[p] { 0xFE => 6, _ => 10 };
        let Some(h) = b.get(p..p + head) else { break };
        let len = usize::from(h[1]);
        let (sys, comp, id, sig) = if b[p] == 0xFE {
            (h[3], h[4], u32::from(h[5]), 0)
        } else {
            (h[5], h[6], u32::from(h[7]) | u32::from(h[8]) << 8 | u32::from(h[9]) << 16, if h[2] & 1 != 0 { 13 } else { 0 })
        };
        let total = head + len + 2 + sig;
        if p + total > b.len() {
            break;
        }
        // The next packet must begin right behind this one: else this was no packet.
        if p + total < b.len() && !starts(b, p + total) && b.len() - (p + total) >= 9 {
            at += 1;
            torn += 1;
            continue;
        }
        let seq = if b[p] == 0xFE { h[2] } else { h[4] };
        out.push(Packet { t: ts as f64 / 1e6, sys, comp, id, v2: b[p] == 0xFD, seq, at: p, body: b[p + head..p + head + len].to_vec() });
        at = p + total;
    }
    (out, torn, b.len() - at.min(b.len()))
}

fn f32le(b: &[u8], i: usize) -> f64 {
    f64::from(f32::from_le_bytes(b[i..i + 4].try_into().expect("four")))
}
fn u16le(b: &[u8], i: usize) -> f64 {
    f64::from(u16::from_le_bytes([b[i], b[i + 1]]))
}
fn i16le(b: &[u8], i: usize) -> f64 {
    f64::from(i16::from_le_bytes([b[i], b[i + 1]]))
}
fn i32le(b: &[u8], i: usize) -> f64 {
    f64::from(i32::from_le_bytes(b[i..i + 4].try_into().expect("four")))
}
fn u32le(b: &[u8], i: usize) -> f64 {
    f64::from(u32::from_le_bytes(b[i..i + 4].try_into().expect("four")))
}
fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// The value of a PARAM_VALUE message. None when it cannot be determined.
///
/// PX4 copies the bytes of an INT32 into the field `param_value`, so read as a float a 4 is 5.6e-45. ArduPilot sends the
/// number itself as a float, whatever its type. Opened 2026-12-24: PX4 v1.14.0 mavlink_parameters.cpp (memcpy, and
/// MAVLINK_TYPE_INT32_T), ArduPilot Copter-4.5 GCS_Param.cpp (cast_to_float), and MAV_PARAM_TYPE in MAVLink's common.xml.
/// Of any other autopilot it is not known which of the two it does, so there only a REAL32 is read.
fn param(b: &[u8], autopilot: u8) -> Option<f64> {
    let raw = [b[0], b[1], b[2], b[3]];
    match (autopilot, b[24]) {
        (ARDUPILOT, _) | (_, 9) => Some(f64::from(f32::from_le_bytes(raw))),
        (PX4, 1) => Some(f64::from(raw[0])),
        (PX4, 2) => Some(f64::from(raw[0] as i8)),
        (PX4, 3) => Some(f64::from(u16::from_le_bytes([raw[0], raw[1]]))),
        (PX4, 4) => Some(f64::from(i16::from_le_bytes([raw[0], raw[1]]))),
        (PX4, 5) => Some(f64::from(u32::from_le_bytes(raw))),
        (PX4, 6) => Some(f64::from(i32::from_le_bytes(raw))),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

/// PX4's custom_mode as the nav_state of its own log, so that the modes have the same names (px4_custom_mode.h, v1.14.0, opened
/// 2026-12-24): the main mode is byte 2, the sub mode byte 3. PX4 sends Descend as Land and Termination as Manual, so these
/// two cannot be told from a telemetry log. A mode that is not listed keeps its number.
fn px4_state(custom: u32) -> f64 {
    let (main, sub) = ((custom >> 16) & 0xFF, custom >> 24);
    f64::from(match (main, sub) {
        (1, _) => 0,
        (2, _) => 1,
        (3, 0) => 2,
        (3, 1) => 21,
        // Position slow, since v1.15.0 (px4_custom_mode.h, opened 2026-12-24).
        (3, 2) => 6,
        (4, 2) => 17,
        (4, 3) => 4,
        (4, 4) => 3,
        (4, 5) => 5,
        (4, 6) => 18,
        (4, 8) => 19,
        (4, 9) => 20,
        (4, 10) => 22,
        (5, _) => 10,
        (6, _) => 14,
        (7, _) => 15,
        _ => custom,
    })
}

/// Whether a log is a telemetry log. It has only the settings that were sent over the link while it was recorded.
pub fn telemetry(log: &FlightLog) -> bool {
    log.info.get("firmware").is_some_and(|f| f.ends_with(TELEMETRY))
}

const TELEMETRY: &str = "from MAVLink telemetry";

/// Whether a log is telemetry of a PX4 and not its own log: it has fewer modes, and no marks of dropouts.
pub fn px4_telemetry(log: &FlightLog) -> bool {
    log.stack == "PX4" && telemetry(log)
}

/// MAV_AUTOPILOT in MAVLink's minimal.xml (opened 2026-12-24).
const ARDUPILOT: u8 = 3;
const PX4: u8 = 12;

/// The length of each message that is read, without MAVLink 2's trimming and without its extension fields, which stand behind
/// (common.xml, opened 2026-12-24: GPS_RAW_INT has 22 more bytes, SYS_STATUS 12, SERVO_OUTPUT_RAW 16).
pub(crate) fn size(id: u32) -> Option<usize> {
    Some(match id {
        0 => 9,
        1 => 31,
        22 => 25,
        24 => 30,
        30 => 28,
        33 => 28,
        36 => 21,
        241 => 32,
        253 => 51,
        _ => return None,
    })
}

pub fn read(b: &[u8]) -> Result<FlightLog, ReadError> {
    if !is_tlog(b) {
        return Err(ReadError::new("bad_format", "not a MAVLink telemetry log"));
    }
    let (mut all, mut torn, rest) = packets(b);
    // A packet whose checksum does not fit was damaged after it was received: a ground station writes down none like that.
    all.retain(|p| {
        let good = crate::live::sound(&b[p.at..]) != Some(false);
        if !good {
            // The time, the head, what is in it and the checksum.
            let head = if p.v2 { 10 } else { 6 };
            torn += 8 + head + p.body.len() + 2;
        }
        good
    });
    // The vehicle: the first that sends a heartbeat as an autopilot (8 is "no autopilot", as a ground station).
    // A camera or a companion computer can say so too, so component 1, the autopilot, goes first.
    let flies = |p: &&Packet| p.id == 0 && p.body.len() > 5 && p.body[5] != 8;
    let vehicle = all.iter().filter(flies).find(|p| p.comp == 1).or_else(|| all.iter().find(flies)).map(|p| (p.sys, p.comp, p.body.get(5).copied().unwrap_or(0), p.body.get(4).copied().unwrap_or(0)));
    let Some((sys, comp, autopilot, kind)) = vehicle else {
        return Err(ReadError::new("bad_format", "the telemetry log has no heartbeat of a vehicle"));
    };
    let mut log = FlightLog { stack: match autopilot { ARDUPILOT => "ArduPilot", PX4 => "PX4", _ => "MAVLink" }, ..FlightLog::default() };
    // The names of ArduPilot's own programs are for ArduPilot only: they decide how its mode numbers are read.
    let craft = match kind {
        _ if autopilot == PX4 => "PX4",
        _ if autopilot != ARDUPILOT => "a vehicle",
        1 => "ArduPlane",
        2 | 3 | 4 | 13 | 14 | 15 => "ArduCopter",
        10 => "Rover",
        12 => "ArduSub",
        _ => "a vehicle",
    };
    log.info.insert("firmware".into(), format!("{craft}, {TELEMETRY}"));
    let mut back = crate::log::Back::default();
    let mut put = |log: &mut FlightLog, name: &str, t: f64, v: f64| {
        let s: &mut Series = log.signals.entry(name.to_string()).or_default();
        match s.t.last() {
            Some(&l) if t <= l => back.dropped(name, t, l),
            _ => {
                s.t.push(t);
                s.v.push(v);
            }
        }
    };
    let mut current: BTreeMap<String, f64> = BTreeMap::new();
    let mut skipped = 0usize;
    let mut lost: std::collections::BTreeSet<String> = Default::default();
    // Only the autopilot's own: a gimbal or a companion computer sends an attitude, a battery and settings of its own under the
    // same numbers. Texts are read from all.
    for p in all.iter().filter(|p| p.sys == sys && (p.comp == comp || p.id == 253)) {
        let Some(n) = size(p.id) else { continue };
        if !p.v2 && p.body.len() > n + 8 {
            skipped += 1;
            continue;
        }
        let mut b = p.body.clone();
        b.resize(n, 0);
        let t = p.t;
        match p.id {
            0 => {
                let mode = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if autopilot == PX4 {
                    put(&mut log, "vehicle_status.nav_state", t, px4_state(mode));
                } else {
                    put(&mut log, "MODE.ModeNum", t, f64::from(mode));
                }
                put(&mut log, "ARM.ArmState", t, f64::from(b[6] >> 7));
            }
            1 => {
                // MAVLink's "unknown": 65535 mV, -1 for the current.
                put(&mut log, "BAT.Volt", t, if u16le(&b, 14) == 65535. { f64::NAN } else { u16le(&b, 14) / 1000. });
                let amps = i16le(&b, 16);
                put(&mut log, "BAT.Curr", t, if amps < 0. { f64::NAN } else { amps / 100. });
            }
            22 => {
                let name = text(&b[8..24]);
                // PX4 sends "_HASH_CHECK", a checksum over all settings, in the same message. It is no setting.
                if name.is_empty() || name.starts_with('_') {
                    continue;
                }
                // param_count: how many the vehicle has. A ground station with a list of its own asks for none of them again.
                log.params_of = log.params_of.max(Some(usize::from(u16::from_le_bytes([b[4], b[5]]))));
                if let Some(v) = param(&b, autopilot) {
                    if (1..=10).contains(&b[24]) {
                        log.param_types.insert(name.clone(), b[24]);
                    }
                    if (1..=8).contains(&b[24]) {
                        log.whole.insert(name.clone());
                    }
                    match current.insert(name.clone(), v) {
                        Some(old) if old != v => log.changed.push(crate::log::Setting { t, name: name.clone(), from: old, to: v }),
                        _ => {}
                    }
                    log.params.entry(name).or_insert(v);
                } else {
                    lost.insert(name);
                }
            }
            24 => {
                put(&mut log, "GPS.Status", t, f64::from(b[28]));
                put(&mut log, "GPS.NSats", t, if b[29] == 255 { f64::NAN } else { f64::from(b[29]) });
                put(&mut log, "GPS.HDop", t, if u16le(&b, 20) == 65535. { f64::NAN } else { u16le(&b, 20) / 100. });
                put(&mut log, "GPS.Spd", t, if u16le(&b, 24) == 65535. { f64::NAN } else { u16le(&b, 24) / 100. });
                put(&mut log, "GPS.Alt", t, i32le(&b, 16) / 1000.);
                put(&mut log, "GPS.Lat", t, i32le(&b, 8) * 1e-7);
                put(&mut log, "GPS.Lng", t, i32le(&b, 12) * 1e-7);
            }
            30 => {
                put(&mut log, "ATT.Roll", t, f32le(&b, 4).to_degrees());
                put(&mut log, "ATT.Pitch", t, f32le(&b, 8).to_degrees());
                put(&mut log, "ATT.Yaw", t, f32le(&b, 12).to_degrees());
            }
            33 => {
                put(&mut log, "CTUN.Alt", t, i32le(&b, 16) / 1000.);
                put(&mut log, "POS.Alt", t, i32le(&b, 12) / 1000.);
            }
            36 => {
                // PX4 sends one message for each output driver, told apart by its port. ArduPilot has further outputs in port 1.
                let topic = if b[20] == 0 { "RCOU".to_string() } else { format!("RCOU_{}", b[20]) };
                for k in 0..8 {
                    put(&mut log, &format!("{topic}.C{}", k + 1), t, u16le(&b, 4 + 2 * k));
                }
            }
            241 => {
                for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                    put(&mut log, &format!("VIBE.Vibe{axis}"), t, f32le(&b, 8 + 4 * k));
                    put(&mut log, &format!("VIBE.Clip{k}"), t, u32le(&b, 20 + 4 * k));
                }
            }
            253 => {
                let words = text(&b[1..51]);
                if !words.is_empty() {
                    log.messages.push(Message { t, level: b[0].min(7), text: words });
                }
            }
            _ => {}
        }
    }
    let units = [("ATT.Roll", "deg"), ("ATT.Pitch", "deg"), ("ATT.Yaw", "deg"), ("GPS.Spd", "m/s"), ("GPS.Alt", "m"), ("CTUN.Alt", "m"), ("POS.Alt", "m"), ("BAT.Volt", "V"), ("BAT.Curr", "A")];
    for (n, u) in units {
        if log.signals.contains_key(n) {
            log.units.insert(n.into(), u.into());
        }
    }
    log.torn = torn;
    log.owner = Some((sys, comp));
    if !lost.is_empty() {
        let some: Vec<&str> = lost.iter().take(5).map(String::as_str).collect();
        let t = all.first().map_or(0., |p| p.t);
        log.messages.insert(0, Message { t, level: 4, text: format!("The value of {} parameter(s) in this telemetry log cannot be determined: {}{}", lost.len(), some.join(", "), if lost.len() > 5 { " and more" } else { "" }) });
        log.params_unread = lost.into_iter().collect();
    }
    if skipped > 0 {
        log.skipped.push(("MAVLink packets".into(), format!("{skipped} packets were longer than their message and were not read")));
    }
    if rest > 0 {
        log.unread = Some(Unread { bytes: rest, of: b.len(), damaged: false });
        log.cut = Some(crate::log::Cut::message(None, &log));
    }
    if torn > 0 {
        log.holes = true;
        log.cut = Some(crate::log::Cut::damaged(torn));
    }
    back.mark(&mut log);
    if log.signals.is_empty() {
        return Err(ReadError::new("bad_format", "the telemetry log has no messages that Pilot reads"));
    }
    Ok(log)
}

/// A tiny writer, for tests.
pub mod write {
    /// One packet behind its time. `v2` writes MAVLink 2 and trims the zeros at the end, as MAVLink 2 does. The checksum is the
    /// right one for the messages that Pilot reads, and zero for any other.
    pub fn packet(out: &mut Vec<u8>, t_us: u64, v2: bool, sys: u8, comp: u8, id: u32, body: &[u8]) {
        out.extend(t_us.to_be_bytes());
        let begin = out.len();
        if v2 {
            let mut body = body.to_vec();
            while body.len() > 1 && body.last() == Some(&0) {
                body.pop();
            }
            out.extend([0xFD, body.len() as u8, 0, 0, 0, sys, comp, id as u8, (id >> 8) as u8, (id >> 16) as u8]);
            out.extend(&body);
        } else {
            out.extend([0xFE, body.len() as u8, 0, sys, comp, id as u8]);
            out.extend(body);
        }
        let crc = crate::live::extra(id).map_or(0, |e| crate::dialect::crc(crate::dialect::crc(0xFFFF, &out[begin + 1..]), &[e]));
        out.extend(crc.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::write::packet;
    use super::*;

    const T0: u64 = 1_765_000_000_000_000;

    fn sample(v2: bool) -> Vec<u8> {
        let mut v = vec![];
        // A ground station's heartbeat first: it is not the vehicle.
        packet(&mut v, T0, v2, 255, 190, 0, &[0, 0, 0, 0, 6, 8, 0, 0, 3]);
        let mut name = b"BATT_CAPACITY".to_vec();
        name.resize(16, 0);
        packet(&mut v, T0 + 1, v2, 1, 1, 22, &[&5200f32.to_le_bytes()[..], &[1, 0, 0, 0], &name, &[9]].concat());
        for i in 0..50u64 {
            let t = T0 + 10_000 + i * 100_000;
            let mode = if i < 25 { 0u32 } else { 5 };
            packet(&mut v, t, v2, 1, 1, 0, &[&mode.to_le_bytes()[..], &[2, 3, 128 | 1, 4, 3]].concat());
            let roll = (i as f32 * 0.01).to_radians() * 100.;
            packet(&mut v, t + 1, v2, 1, 1, 30, &[&0u32.to_le_bytes()[..], &roll.to_le_bytes(), &0.1f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
            let mut gps = vec![0u8; 30];
            gps[16..20].copy_from_slice(&(100_000i32 + i as i32 * 10).to_le_bytes());
            gps[24..26].copy_from_slice(&550u16.to_le_bytes());
            (gps[28], gps[29]) = (3, 12);
            packet(&mut v, t + 2, v2, 1, 1, 24, &gps);
            let mut sys = vec![0u8; 31];
            sys[14..16].copy_from_slice(&16_200u16.to_le_bytes());
            sys[16..18].copy_from_slice(&1250i16.to_le_bytes());
            packet(&mut v, t + 3, v2, 1, 1, 1, &sys);
            let mut pos = vec![0u8; 28];
            pos[16..20].copy_from_slice(&((i as i32) * 200).to_le_bytes());
            packet(&mut v, t + 4, v2, 1, 1, 33, &pos);
        }
        let mut words = vec![4u8];
        words.extend(b"PreArm: Compass not calibrated");
        words.resize(51, 0);
        packet(&mut v, T0 + 3_000_000, v2, 1, 1, 253, &words);
        v
    }

    #[test]
    fn a_telemetry_log_of_both_versions_is_read() {
        for v2 in [false, true] {
            let b = sample(v2);
            assert!(is_tlog(&b));
            let l = read(&b).unwrap();
            assert_eq!(l.stack, "ArduPilot", "v2 {v2}");
            assert_eq!(l.signals["ATT.Roll"].len(), 50);
            assert!((l.signals["ATT.Roll"].v[10] - 10.).abs() < 1e-3, "degrees: {}", l.signals["ATT.Roll"].v[10]);
            assert!((l.signals["BAT.Volt"].v[0] - 16.2).abs() < 1e-9 && (l.signals["BAT.Curr"].v[0] - 12.5).abs() < 1e-9);
            assert_eq!((l.signals["GPS.NSats"].v[0], l.signals["GPS.Status"].v[0], l.signals["GPS.Spd"].v[0]), (12., 3., 5.5));
            assert!((l.signals["CTUN.Alt"].v[49] - 9.8).abs() < 1e-9);
            assert_eq!((l.signals["MODE.ModeNum"].v[0], l.signals["MODE.ModeNum"].v[30]), (0., 5.));
            assert_eq!(l.params["BATT_CAPACITY"], 5200.);
            assert!(l.messages.iter().any(|m| m.text.starts_with("PreArm") && m.level == 4));
            assert_eq!((l.torn, l.unread), (0, None));
            assert!(l.info["firmware"].contains("ArduCopter"));
        }
    }

    /// A PARAM_VALUE as it is on the wire: the four bytes of the value, count, index, name, type.
    fn setting(out: &mut Vec<u8>, t: u64, comp: u8, name: &str, raw: [u8; 4], ty: u8) {
        let mut id = name.as_bytes().to_vec();
        id.resize(16, 0);
        packet(out, t, true, 1, comp, 22, &[&raw[..], &[1, 0, 0, 0], &id, &[ty]].concat());
    }

    fn from(autopilot: u8, sets: &[(&str, [u8; 4], u8)]) -> FlightLog {
        let mut v = vec![];
        packet(&mut v, T0, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, autopilot, 128 | 1, 4, 3]].concat());
        for (i, (n, raw, ty)) in sets.iter().enumerate() {
            setting(&mut v, T0 + 10 + i as u64, 1, n, *raw, *ty);
        }
        read(&v).unwrap()
    }

    /// PX4 puts the bytes of an INT32 into the float field. Read as a float, 4 was 5.6e-45, and -1 (a NaN) was lost.
    #[test]
    fn whole_numbers_of_px4_are_read_by_their_type() {
        let l = from(12, &[
            ("BAT1_N_CELLS", 4i32.to_le_bytes(), 6),
            ("SYS_AUTOSTART", 4001i32.to_le_bytes(), 6),
            ("PWM_MAIN_MAX1", (-1i32).to_le_bytes(), 6),
            ("MC_ROLLRATE_P", 0.15f32.to_le_bytes(), 9),
            ("_HASH_CHECK", 0xDEAD_BEEFu32.to_le_bytes(), 5),
        ]);
        assert_eq!((l.params["BAT1_N_CELLS"], l.params["SYS_AUTOSTART"], l.params["PWM_MAIN_MAX1"]), (4., 4001., -1.));
        assert_eq!(l.params["MC_ROLLRATE_P"], f64::from(0.15f32));
        assert!(l.whole.contains("BAT1_N_CELLS") && !l.whole.contains("MC_ROLLRATE_P"));
        assert_eq!((l.param_types["BAT1_N_CELLS"], l.param_types["MC_ROLLRATE_P"]), (6, 9));
        assert!(l.params_unread.is_empty() && l.params.len() == 4, "the checksum is no setting: {:?}", l.params);
    }

    /// A PX4 quad in Mission, then in Return. It was "ArduCopter" in "Mode 67371008".
    #[test]
    fn a_px4_is_named_px4_with_its_own_modes_and_ports() {
        let mut v = vec![];
        for i in 0..20u64 {
            let t = T0 + i * 1_000_000;
            // Main mode 4 (auto), sub mode 4 (mission) or 5 (return).
            let mode: u32 = if i < 10 { 0x0404_0000 } else { 0x0504_0000 };
            packet(&mut v, t, true, 1, 1, 0, &[&mode.to_le_bytes()[..], &[2, 12, 128 | 1, 4, 3]].concat());
            for port in 0..2u8 {
                let mut out = vec![0u8; 21];
                out[4..6].copy_from_slice(&(1500 + 400 * u16::from(port)).to_le_bytes());
                out[20] = port;
                packet(&mut v, t + 1 + u64::from(port), true, 1, 1, 36, &out);
            }
        }
        let f = crate::flight::Flight::new(read(&v).unwrap());
        assert!(f.facts.iter().any(|x| x.name == "Software" && x.value.starts_with("PX4")), "{:?}", f.facts);
        assert_eq!(f.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Mission", "Return"]);
        assert!(f.log.signals["RCOU.C1"].v.iter().all(|v| *v == 1500.) && f.log.signals["RCOU_1.C1"].v.iter().all(|v| *v == 1900.));
        assert!(px4_telemetry(&f.log));
        assert_eq!((px4_state(0x0003_0000), px4_state(0x0103_0000), px4_state(0x0009_0000)), (2., 21., f64::from(0x0009_0000)));
        assert_eq!(px4_state(33_751_040), 6., "main mode 3, sub mode 2: Position slow");
    }

    /// ArduPilot sends the number itself as a float, also for an INT8.
    #[test]
    fn whole_numbers_of_ardupilot_are_the_float_itself() {
        let l = from(3, &[("BATT_MONITOR", 4f32.to_le_bytes(), 2)]);
        assert_eq!((l.params["BATT_MONITOR"], l.param_types["BATT_MONITOR"]), (4., 2));
    }

    /// Of an unknown autopilot nobody knows how a whole number is packed: it is named and has no value.
    #[test]
    fn a_whole_number_of_an_unknown_autopilot_is_not_guessed() {
        let l = from(0, &[("CELLS", 4i32.to_le_bytes(), 6), ("GAIN", 0.5f32.to_le_bytes(), 9)]);
        assert_eq!((l.params.get("CELLS"), l.params["GAIN"]), (None, 0.5));
        assert_eq!(l.params_unread, ["CELLS"]);
        assert!(l.messages[0].text.contains("CELLS"), "{:?}", l.messages);
    }

    /// GPS_RAW_INT with its MAVLink 2 fields has 52 bytes: h_acc at 34 (behind alt_ellipsoid) and yaw at 50. It was skipped,
    /// so there was no GPS track at all.
    #[test]
    fn a_message_with_the_fields_of_mavlink_2_is_read() {
        let mut v = vec![];
        packet(&mut v, T0, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
        let mut gps = vec![0u8; 52];
        gps[8..12].copy_from_slice(&473_977_420i32.to_le_bytes());
        (gps[28], gps[29]) = (3, 14);
        gps[34..38].copy_from_slice(&800u32.to_le_bytes());
        gps[50..52].copy_from_slice(&9000u16.to_le_bytes());
        packet(&mut v, T0 + 1, true, 1, 1, 24, &gps);
        let l = read(&v).unwrap();
        assert!((l.signals["GPS.Lat"].v[0] - 47.397742).abs() < 1e-9 && l.signals["GPS.NSats"].v == [14.] && l.signals["GPS.Status"].v == [3.]);
        assert!(l.skipped.is_empty(), "{:?}", l.skipped);
    }

    #[test]
    fn the_settings_of_a_second_component_are_not_mixed_in() {
        let mut v = vec![];
        packet(&mut v, T0, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 12, 129, 4, 3]].concat());
        setting(&mut v, T0 + 1, 1, "GAIN", 0.5f32.to_le_bytes(), 9);
        setting(&mut v, T0 + 2, 42, "GAIN", 9f32.to_le_bytes(), 9);
        let l = read(&v).unwrap();
        assert_eq!((l.params["GAIN"], l.changed.len(), l.owner), (0.5, 0, Some((1, 1))));
    }

    /// A companion computer (component 191) that sends an attitude of its own, and a camera whose heartbeat came first.
    #[test]
    fn the_attitude_of_a_second_component_is_not_mixed_in() {
        let mut v = vec![];
        packet(&mut v, T0, true, 1, 100, 0, &[0, 0, 0, 0, 30, 0, 0, 4, 3]);
        packet(&mut v, T0 + 1, true, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
        for i in 0..5u64 {
            for (comp, roll) in [(1u8, 0.1f32), (191, 1.)] {
                packet(&mut v, T0 + 10 + i * 100_000 + u64::from(comp), true, 1, comp, 30, &[&0u32.to_le_bytes()[..], &roll.to_le_bytes(), &0f32.to_le_bytes(), &0f32.to_le_bytes(), &[0; 12]].concat());
            }
        }
        let l = read(&v).unwrap();
        assert_eq!((l.stack, l.owner), ("ArduPilot", Some((1, 1))));
        let roll = &l.signals["ATT.Roll"].v;
        assert!(roll.len() == 5 && roll.iter().all(|r| (r - 5.7296).abs() < 1e-3), "{roll:?}");
    }

    /// One bit of a roll is damaged. The packet has its length and its place, so it was read as a roll that never was.
    #[test]
    fn a_packet_with_a_wrong_checksum_is_not_read() {
        for v2 in [false, true] {
            let mut b = sample(v2);
            let good = read(&b).unwrap();
            assert!(good.cut.is_none() && !good.holes && good.torn == 0);
            let (all, ..) = packets(&b);
            let (at, head) = all.iter().find(|p| p.id == 30).map(|p| (p.at, if p.v2 { 10 } else { 6 })).unwrap();
            // The body has the time (4 bytes) and then the roll.
            b[at + head + 6] ^= 0x40;
            let l = read(&b).unwrap();
            assert_eq!((l.signals["ATT.Roll"].len(), l.signals["GPS.Spd"].len()), (49, 50), "v2 {v2}");
            assert!(l.torn > 0 && l.holes && l.cut.as_ref().is_some_and(|c| c.signals.is_none() && c.why.contains("damaged inside")), "{:?}", l.cut);
        }
    }

    #[test]
    fn a_damaged_packet_is_skipped_and_counted() {
        let mut b = sample(true);
        let cut = b.len() / 2;
        b.splice(cut..cut, [0xAA, 0xBB, 0xCC]);
        let l = read(&b).unwrap();
        assert!(l.torn > 0 && l.signals["ATT.Roll"].len() >= 45, "{} {}", l.torn, l.signals["ATT.Roll"].len());
        // Cut short at the end: what is whole is kept, and the rest is named.
        let whole = sample(false);
        let l = read(&whole[..whole.len() - 5]).unwrap();
        assert!(l.unread.is_some());
        for n in 0..whole.len().min(400) {
            let _ = read(&whole[..n]);
        }
        assert!(read(b"not a tlog at all").is_err());
    }
}
