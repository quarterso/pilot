//! `pilot mavlink FILE.tlog` (row 29): the raw MAVLink messages of a telemetry log.

use std::collections::BTreeMap;

use crate::dialect::{self, Dialect, Message};
use crate::field::{self, Args, Dim};
use crate::tlog;
use serde_json::{json, Value};

pub const HELP: &str = "pilot mavlink FILE.tlog [--definition FILE.xml] [--id N] [--sys N] [--comp N] [--from 12 s] [--show 20] [--json]
  without --id: every message id of each sender, how many and how often. With --id: the messages one by one: time from the first packet, sequence number, length, the payload in hex, and its fields.
  --definition: the MAVLink definition that your vehicle was built from, such as ardupilotmega.xml, common.xml or your own. The files that it includes have to be beside it. Every message in it is then shown with its name, its fields, their units and the names of its enums, arrays and extensions too. The checksum of each packet is compared with the definition. A packet whose checksum or length does not fit is not decoded.
  Without --definition the fields are shown for HEARTBEAT (0), SYS_STATUS (1), PARAM_VALUE (22), GPS_RAW_INT (24), ATTITUDE (30), GLOBAL_POSITION_INT (33), SERVO_OUTPUT_RAW (36), VIBRATION (241) and STATUSTEXT (253), in the raw units of the message. MAVLink 2 leaves out the zeros at the end of a payload. The checksums are not checked then. A message without a definition is shown as its number and hex.
  exit 0 read, 5 bytes were skipped or cut or a packet does not fit the definition, 2 bad input";

/// (name, offset, kind). Kinds: b u8, B i8, h u16, H i16, i u32, I i32, q u64, Q i64, f f32, d f64, then tN a text of N bytes.
type Fields = &'static [(&'static str, usize, &'static str)];

/// A call, so that each list of its own length is taken as a list of any length.
fn entry(name: &'static str, fields: Fields) -> (&'static str, Fields) {
    (name, fields)
}

pub(crate) fn known(id: u32) -> Option<(&'static str, Fields)> {
    Some(match id {
        0 => entry("HEARTBEAT", &[("custom_mode", 0, "i"), ("type", 4, "b"), ("autopilot", 5, "b"), ("base_mode", 6, "b"), ("system_status", 7, "b")]),
        1 => entry("SYS_STATUS", &[("load", 12, "h"), ("voltage_battery", 14, "h"), ("current_battery", 16, "H")]),
        22 => entry("PARAM_VALUE", &[("param_value", 0, "f"), ("param_count", 4, "h"), ("param_index", 6, "h"), ("param_id", 8, "t16"), ("param_type", 24, "b")]),
        24 => entry("GPS_RAW_INT", &[("time_usec", 0, "q"), ("lat", 8, "I"), ("lon", 12, "I"), ("alt", 16, "I"), ("eph", 20, "h"), ("epv", 22, "h"), ("vel", 24, "h"), ("cog", 26, "h"), ("fix_type", 28, "b"), ("satellites_visible", 29, "b")]),
        30 => entry("ATTITUDE", &[("time_boot_ms", 0, "i"), ("roll", 4, "f"), ("pitch", 8, "f"), ("yaw", 12, "f"), ("rollspeed", 16, "f"), ("pitchspeed", 20, "f"), ("yawspeed", 24, "f")]),
        33 => entry("GLOBAL_POSITION_INT", &[("time_boot_ms", 0, "i"), ("lat", 4, "I"), ("lon", 8, "I"), ("alt", 12, "I"), ("relative_alt", 16, "I"), ("vx", 20, "H"), ("vy", 22, "H"), ("vz", 24, "H"), ("hdg", 26, "h")]),
        36 => entry("SERVO_OUTPUT_RAW", &[("time_usec", 0, "i"), ("servo1_raw", 4, "h"), ("servo2_raw", 6, "h"), ("servo3_raw", 8, "h"), ("servo4_raw", 10, "h"), ("servo5_raw", 12, "h"), ("servo6_raw", 14, "h"), ("servo7_raw", 16, "h"), ("servo8_raw", 18, "h"), ("port", 20, "b")]),
        241 => entry("VIBRATION", &[("time_usec", 0, "q"), ("vibration_x", 8, "f"), ("vibration_y", 12, "f"), ("vibration_z", 16, "f"), ("clipping_0", 20, "i"), ("clipping_1", 24, "i"), ("clipping_2", 28, "i")]),
        253 => entry("STATUSTEXT", &[("severity", 0, "b"), ("text", 1, "t50")]),
        _ => return None,
    })
}

/// The bytes of a field, with the zeros that MAVLink 2 left out.
pub(crate) fn bytes<const N: usize>(body: &[u8], at: usize) -> [u8; N] {
    std::array::from_fn(|k| body.get(at + k).copied().unwrap_or(0))
}

pub(crate) fn field_of(body: &[u8], at: usize, kind: &str) -> Value {
    match kind {
        "b" => json!(bytes::<1>(body, at)[0]),
        "B" => json!(i8::from_le_bytes(bytes(body, at))),
        "h" => json!(u16::from_le_bytes(bytes(body, at))),
        "H" => json!(i16::from_le_bytes(bytes(body, at))),
        "i" => json!(u32::from_le_bytes(bytes(body, at))),
        "I" => json!(i32::from_le_bytes(bytes(body, at))),
        "q" => json!(u64::from_le_bytes(bytes(body, at))),
        "Q" => json!(i64::from_le_bytes(bytes(body, at))),
        "d" => json!(f64::from_le_bytes(bytes(body, at))),
        "f" => json!(f32::from_le_bytes(bytes(body, at))),
        _ => {
            let n: usize = kind[1..].parse().unwrap_or(0);
            let t: Vec<u8> = (0..n).map(|k| body.get(at + k).copied().unwrap_or(0)).take_while(|c| *c != 0).collect();
            json!(String::from_utf8_lossy(&t))
        }
    }
}

/// Why a packet does not fit its message in the definition, or None when it does. A right checksum says that the vehicle used the same
/// definition of this message, extensions aside.
fn misfit(data: &[u8], p: &tlog::Packet, m: &Message) -> Option<String> {
    let head = if p.v2 { 10 } else { 6 };
    let end = p.at + head + p.body.len();
    let sum = dialect::crc(dialect::crc(0xFFFF, &data[p.at + 1..end]), &[m.extra]);
    if data[end..end + 2] != sum.to_le_bytes() {
        return Some("its checksum does not fit the definition".into());
    }
    // MAVLink 1 has no extensions and leaves nothing out.
    (!p.v2 && p.body.len() != m.base).then(|| format!("it has {} bytes, and the definition gives {}", p.body.len(), m.base))
}

/// One decoded message in words: a line about the packet, then a line for each field.
fn words(m: &Message, r: &Value) -> String {
    let mut out = format!("{} s, {} ({}) from system {} component {}, sequence {}, {} bytes", r["t_s"], m.name, r["id"], r["sys"], r["comp"], r["seq"], r["length"]);
    for f in &m.fields {
        let Some(v) = r["fields"].get(&f.name) else { continue };
        // JSON has no word for a float that is no number.
        let v = if v.is_null() { "NaN".to_string() } else { v.to_string() };
        let said = r["meaning"][&f.name].as_str().map_or(String::new(), |w| format!(" ({w})"));
        let unit = if f.unit.is_empty() { String::new() } else { format!(" {}", f.unit) };
        out += &format!("\n  {} = {v}{unit}{said}", f.name);
    }
    if let Some(n) = r["bytes_behind"].as_u64() {
        out += &format!("\n  {n} more {} not in the definition and not decoded", if n == 1 { "byte is" } else { "bytes are" });
    }
    out
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--id", "--sys", "--comp", "--from", "--show", "--definition"], &["--json"])?;
    let file = a.file("mavlink needs a telemetry log")?.to_string();
    let book: Option<Dialect> = a.one("--definition")?.map(dialect::read).transpose()?;
    let data = quarter_report::read_file(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    if !tlog::is_tlog(&data) {
        return Err(format!("{file}: not a MAVLink telemetry log"));
    }
    let (all, torn, rest) = tlog::packets(&data);
    let first = all.first().map(|p| p.t).ok_or_else(|| format!("{file}: it has no whole packet"))?;
    let id = a.whole("--id", 0.)?;
    let sys = a.whole("--sys", 0.)?;
    let comp = a.whole("--comp", 0.)?;
    let from = match a.q("--from", &[Dim::Time])? {
        Some(q) => q.si,
        None => 0.,
    };
    let show = a.whole("--show", 1.)?.unwrap_or(20);
    let picked: Vec<&tlog::Packet> = all.iter().filter(|p| sys.is_none_or(|s| s == usize::from(p.sys)) && comp.is_none_or(|c| c == usize::from(p.comp)) && id.is_none_or(|i| i == p.id as usize) && !field::under(p.t - first, from)).collect();
    let defined = |i: u32| book.as_ref().and_then(|b| b.messages.get(&i));
    let name = |i: u32| defined(i).map(|m| m.name.as_str()).or(known(i).map(|k| k.0)).unwrap_or("");
    let misfit = |p: &tlog::Packet| defined(p.id).and_then(|m| misfit(&data, p, m));
    let unfit = picked.iter().filter(|p| misfit(p).is_some()).count();
    let mut nameless: Vec<u32> = picked.iter().map(|p| p.id).filter(|i| name(*i).is_empty()).collect();
    nameless.sort_unstable();
    nameless.dedup();
    let code = if torn > 0 || rest > 0 || unfit > 0 { 5 } else { 0 };
    let mut rows = vec![];
    if id.is_some() {
        for p in picked.iter().take(show) {
            let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
            let mut row = json!({"t_s": p.t - first, "sys": p.sys, "comp": p.comp, "id": p.id, "name": name(p.id), "seq": p.seq, "length": p.body.len(), "payload": hex, "fields": {}});
            match (&book, defined(p.id), misfit(p)) {
                (Some(b), Some(m), None) => {
                    let [fields, units, meaning] = b.decode(m, &p.body, p.v2);
                    (row["fields"], row["units"], row["meaning"]) = (fields, units, meaning);
                    if p.body.len() > m.full {
                        // MAVLink 2 may have newer extensions behind those of the definition.
                        row["bytes_behind"] = json!(p.body.len() - m.full);
                    }
                }
                (_, _, Some(why)) => row["not_decoded"] = json!(why),
                _ => row["fields"] = known(p.id).map_or_else(Default::default, |k| k.1.iter().map(|f| (f.0.to_string(), field_of(&p.body, f.1, f.2))).collect::<serde_json::Map<String, Value>>()).into(),
            }
            rows.push(row);
        }
    } else {
        // How many, the first and the last time, and how many do not fit the definition.
        let mut by: BTreeMap<(u8, u8, u32), (usize, f64, f64, usize)> = BTreeMap::new();
        for p in &picked {
            let e = by.entry((p.sys, p.comp, p.id)).or_insert((0, p.t, p.t, 0));
            e.0 += 1;
            e.2 = p.t;
            e.3 += usize::from(misfit(p).is_some());
        }
        for ((s, c, i), (n, t0, t1, bad)) in by {
            let hz = (n > 1 && t1 > t0).then(|| (n - 1) as f64 / (t1 - t0));
            let mut row = json!({"sys": s, "comp": c, "id": i, "name": name(i), "count": n, "rate_hz": hz, "first_s": t0 - first, "last_s": t1 - first});
            if defined(i).is_some() {
                row["not_decoded"] = json!(bad);
            }
            rows.push(row);
        }
    }
    let mut out = json!({"file": file, "packets": all.len(), "picked": picked.len(), "skipped_bytes": torn, "bytes_cut_at_end": rest, "without_definition": nameless, "not_decoded": unfit, "rows": rows, "exit": code});
    if let Some(b) = &book {
        out["definition"] = json!(b.files);
    }
    if a.has("--json") {
        println!("{out:#}");
    } else {
        println!("{} packets, {} picked, {torn} bytes skipped, {rest} bytes cut at the end", all.len(), picked.len());
        if let Some(b) = &book {
            println!("Definition: {}, {} messages. The values are as they are sent, each with its unit", b.files.join(", "), b.messages.len());
        }
        for r in &rows {
            let m = r["id"].as_u64().and_then(|i| defined(i as u32)).filter(|_| id.is_some() && r.get("not_decoded").is_none());
            println!("{}", m.map_or_else(|| r.to_string(), |m| words(m, r)));
        }
        if id.is_some() && picked.len() > rows.len() {
            println!("{} more are not shown (--show N, --from 12 s)", picked.len() - rows.len());
        }
        if unfit > 0 {
            println!("Not decoded: {unfit} packets do not fit the definition by their checksum or length. The vehicle may use a different version of the message, or the packets are damaged");
        }
        if !nameless.is_empty() {
            let ids = nameless.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            println!("Without a definition, shown as number and hex: message {ids}. {}", if book.is_some() { "The files of --definition do not have it" } else { "Give the definition file of your vehicle with --definition FILE.xml" });
        }
    }
    Ok(code)
}
