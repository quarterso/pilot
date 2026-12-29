//! The message definitions of a vehicle, for `pilot mavlink --definition` (row 29): the MAVLink XML that its autopilot was built
//! from, such as ardupilotmega.xml, with the files that it includes. From it come the name of each message, and the name, the type,
//! the unit, the enum and the place of each field.
//!
//! The rules are those of the MAVLink guide (its pages on serialization and on the definition schema). They are written from memory, and
//! held to the numbers of nine messages that packets of a real vehicle confirm:
//! - The fields in front of `<extensions/>` are sent by the size of their type, the largest first, and fields of one size in the order
//!   of the file. An array counts with the size of one element. The fields behind `<extensions/>` follow in the order of the file.
//! - CRC_EXTRA is a checksum over the name of the message and the type, the name and the length of each field in front of the
//!   extensions, in the order in which they are sent. A packet whose checksum is right with it was made from the same definition.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};
use xmltree::{Element, XMLNode};

/// The most bytes that a message can have: its length is one byte.
const MOST_BYTES: usize = 255;
/// More files than any definition has.
const MOST_FILES: usize = 100;

/// The checksum of MAVLink (CRC-16/MCRF4XX), going on from `crc`. It begins with 0xFFFF.
pub(crate) fn crc(mut crc: u16, bytes: &[u8]) -> u16 {
    for b in bytes {
        let mut x = *b ^ (crc & 0xFF) as u8;
        x ^= x << 4;
        let x = u16::from(x);
        crc = (crc >> 8) ^ (x << 8) ^ (x << 3) ^ (x >> 4);
    }
    crc
}

/// The types of MAVLink: the name, the size, and the kind as `mavlink::field_of` takes it.
const TYPES: [(&str, usize, &str); 11] = [
    ("double", 8, "d"), ("uint64_t", 8, "q"), ("int64_t", 8, "Q"), ("float", 4, "f"), ("uint32_t", 4, "i"), ("int32_t", 4, "I"),
    ("uint16_t", 2, "h"), ("int16_t", 2, "H"), ("uint8_t", 1, "b"), ("int8_t", 1, "B"), ("char", 1, "t1"),
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Field {
    pub(crate) name: String,
    /// "uint16_t", how many bytes that is, and its kind.
    of: (&'static str, usize, &'static str),
    /// How many there are of it, for an array.
    many: Option<usize>,
    /// Where it begins in the message.
    at: usize,
    pub(crate) unit: String,
    listed: String,
    mask: bool,
    /// The value that says "not known".
    invalid: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub(crate) name: String,
    /// In the order of the file.
    pub(crate) fields: Vec<Field>,
    /// The bytes without the extensions, and with them.
    pub(crate) base: usize,
    pub(crate) full: usize,
    pub(crate) extra: u8,
}

#[derive(Debug, Default)]
struct Enum {
    mask: bool,
    entries: Vec<(i128, String)>,
}

#[derive(Debug, Default)]
pub(crate) struct Dialect {
    pub(crate) messages: BTreeMap<u32, Message>,
    enums: BTreeMap<String, Enum>,
    /// The names of the files that were read.
    pub(crate) files: Vec<String>,
}

/// Reads a definition file and what it includes.
pub(crate) fn read(file: &str) -> Result<Dialect, String> {
    let mut out = Dialect::default();
    load(Path::new(file), &mut vec![], &mut out)?;
    if out.messages.is_empty() {
        return Err(format!("{file}: it describes no message. It should be the MAVLink definition of your vehicle, such as ardupilotmega.xml"));
    }
    Ok(out)
}

fn elements<'a>(e: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> {
    e.children.iter().filter_map(XMLNode::as_element).filter(move |c| c.name == name)
}

fn attr(e: &Element, name: &str) -> String {
    e.attributes.get(name).map_or(String::new(), |v| v.trim().to_string())
}

fn load(path: &Path, seen: &mut Vec<PathBuf>, out: &mut Dialect) -> Result<(), String> {
    let shown = path.display();
    let real = std::fs::canonicalize(path).map_err(|e| format!("{shown}: {e}"))?;
    // Two files can include the same third one, and one file can include itself.
    if seen.contains(&real) {
        return Ok(());
    }
    if seen.len() >= MOST_FILES {
        return Err(format!("{shown}: the definition includes more than {MOST_FILES} files"));
    }
    seen.push(real);
    let bytes = quarter_report::read_file(path, 64 << 20).map_err(|e| format!("{shown}: {e}"))?;
    if crate::rocket::ork::too_deep(&bytes) {
        return Err(format!("{shown}: it is nested too deep to be a MAVLink definition"));
    }
    let root = Element::parse(std::io::Cursor::new(bytes)).map_err(|e| format!("{shown}: not whole XML: {e}"))?;
    if root.name != "mavlink" {
        return Err(format!("{shown}: it is not a MAVLink definition. Its first element is <{}> and not <mavlink>", root.name));
    }
    out.files.push(path.file_name().map_or_else(|| shown.to_string(), |n| n.to_string_lossy().into_owned()));
    for i in elements(&root, "include") {
        let name = i.get_text().map_or(String::new(), |t| t.trim().to_string());
        // A name that begins at the root of a disk, or on a different computer, is not beside this file.
        if name.is_empty() || Path::new(&name).components().any(|c| matches!(c, Component::RootDir | Component::Prefix(_))) {
            return Err(format!("{shown}: it includes \"{name}\", which is not the name of a file beside it"));
        }
        let next = path.parent().unwrap_or(Path::new("")).join(&name);
        if !next.is_file() {
            return Err(format!("{shown}: it includes {name}, and that file is not beside it. Copy it there from the same MAVLink folder"));
        }
        load(&next, seen, out)?;
    }
    for e in elements(&root, "enums").flat_map(|g| elements(g, "enum")) {
        let into = out.enums.entry(attr(e, "name")).or_default();
        into.mask |= attr(e, "bitmask") == "true";
        for x in elements(e, "entry") {
            let said = attr(x, "value");
            let v = if said.is_empty() {
                // Without a value it is the next one.
                Some(into.entries.iter().map(|x| x.0).max().map_or(0, |m| m.saturating_add(1)))
            } else {
                whole(&said)
            };
            let v = v.ok_or_else(|| format!("{shown}: the value \"{said}\" of {} is not a whole number", attr(x, "name")))?;
            into.entries.push((v, attr(x, "name")));
        }
    }
    for m in elements(&root, "messages").flat_map(|g| elements(g, "message")) {
        let (id, new) = message(m).map_err(|e| format!("{shown}: {e}"))?;
        match out.messages.get(&id) {
            Some(old) if *old != new => return Err(format!("{shown}: message {id} is described twice, as {} and as {}. Only one of them can be the one of your vehicle", old.name, new.name)),
            _ => {
                out.messages.insert(id, new);
            }
        }
    }
    Ok(())
}

/// A whole number as a definition writes it: 12, -1, 0x1F, 0b101 or 2**5.
fn whole(s: &str) -> Option<i128> {
    if let Some((a, b)) = s.split_once("**") {
        return a.trim().parse::<i128>().ok()?.checked_pow(b.trim().parse().ok()?);
    }
    if let Some(b) = s.strip_prefix("0b") {
        return i128::from_str_radix(b, 2).ok();
    }
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => i128::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn message(e: &Element) -> Result<(u32, Message), String> {
    let (name, id) = (attr(e, "name"), attr(e, "id"));
    let id = id.parse::<u32>().ok().filter(|i| *i <= 0xFF_FFFF).ok_or_else(|| format!("message {name} has the id \"{id}\", which is not a number from 0 to 16777215"))?;
    if name.is_empty() {
        return Err(format!("message {id} has no name"));
    }
    let (mut fields, mut base): (Vec<Field>, Option<usize>) = (vec![], None);
    for c in e.children.iter().filter_map(XMLNode::as_element) {
        if c.name == "extensions" {
            base = base.or(Some(fields.len()));
        }
        if c.name != "field" {
            continue;
        }
        let (own, said) = (attr(c, "name"), attr(c, "type"));
        let no = |why: &str| format!("message {name}, field \"{own}\": {why}");
        if own.is_empty() || fields.iter().any(|f| f.name == own) {
            return Err(no("a field needs a name of its own"));
        }
        let (bare, many) = match said.strip_suffix(']').and_then(|s| s.split_once('[')) {
            Some((t, n)) => (t, Some(n.trim().parse::<usize>().ok().filter(|n| (1..=MOST_BYTES).contains(n)).ok_or_else(|| no(&format!("\"{said}\" has no usable length")))?)),
            None => (said.as_str(), None),
        };
        // The version of the protocol in a heartbeat has a type of its own, and is sent as one byte.
        let bare = if bare == "uint8_t_mavlink_version" { "uint8_t" } else { bare };
        let of = *TYPES.iter().find(|t| t.0 == bare).ok_or_else(|| no(&format!("\"{said}\" is not a type of MAVLink")))?;
        fields.push(Field { name: own, of, many, at: 0, unit: attr(c, "units"), listed: attr(c, "enum"), mask: attr(c, "display") == "bitmask", invalid: attr(c, "invalid") });
    }
    let base = base.unwrap_or(fields.len());
    let mut order: Vec<usize> = (0..fields.len()).collect();
    // The sort keeps the order of the file among those of one size.
    order[..base].sort_by_key(|i| std::cmp::Reverse(fields[*i].of.1));
    let (mut at, mut base_bytes) = (0, 0);
    let mut sum = crc(0xFFFF, format!("{name} ").as_bytes());
    for (k, i) in order.into_iter().enumerate() {
        let f = &mut fields[i];
        f.at = at;
        at += f.of.1 * f.many.unwrap_or(1);
        if k < base {
            base_bytes = at;
            sum = crc(sum, format!("{} {} ", f.of.0, f.name).as_bytes());
            if let Some(n) = f.many {
                sum = crc(sum, &[n as u8]);
            }
        }
    }
    if at > MOST_BYTES {
        return Err(format!("message {name} has {at} bytes, and a MAVLink message has at most {MOST_BYTES}"));
    }
    Ok((id, Message { name, fields, base: base_bytes, full: at, extra: (sum & 0xFF) as u8 ^ (sum >> 8) as u8 }))
}

impl Field {
    /// Its value in a message, with the zeros at the end that MAVLink 2 leaves out. A list for an array, and a text for letters.
    pub(crate) fn value(&self, body: &[u8]) -> Value {
        use crate::mavlink::{bytes, field_of};
        let one = |at: usize| {
            let x = match self.of.2 {
                "f" => f64::from(f32::from_le_bytes(bytes(body, at))),
                "d" => f64::from_le_bytes(bytes(body, at)),
                _ => 0.,
            };
            // JSON has null for NaN, and nothing for a number without end.
            if x.is_infinite() { json!(if x > 0. { "infinite" } else { "-infinite" }) } else { field_of(body, at, self.of.2) }
        };
        match self.many {
            Some(n) if self.of.0 == "char" => field_of(body, self.at, &format!("t{n}")),
            Some(n) => (0..n).map(|i| one(self.at + i * self.of.1)).collect(),
            None => one(self.at),
        }
    }
}

/// The names that a definition writes for the largest numbers of a type.
fn named_number(s: &str) -> Option<i128> {
    Some(match s {
        "UINT8_MAX" => u8::MAX.into(),
        "INT8_MAX" => i8::MAX.into(),
        "UINT16_MAX" => u16::MAX.into(),
        "INT16_MAX" => i16::MAX.into(),
        "UINT32_MAX" => u32::MAX.into(),
        "INT32_MAX" => i32::MAX.into(),
        "UINT64_MAX" => u64::MAX.into(),
        "INT64_MAX" => i64::MAX.into(),
        s => return whole(s),
    })
}

impl Dialect {
    /// What the definition says of a single value: that it stands for "not known", or its name in the enum of the field.
    pub(crate) fn meaning(&self, f: &Field, v: &Value) -> Option<String> {
        if f.invalid.eq_ignore_ascii_case("nan") && v.is_null() {
            return Some("not known".into());
        }
        // A float can have a plain number for it too.
        if v.is_f64() && v.as_f64() == f.invalid.parse().ok() {
            return Some("not known".into());
        }
        let n = v.as_i64().map(i128::from).or_else(|| v.as_u64().map(i128::from))?;
        if !f.invalid.is_empty() && named_number(&f.invalid) == Some(n) {
            return Some("not known".into());
        }
        let e = self.enums.get(&f.listed)?;
        if let Some(x) = e.entries.iter().find(|x| x.0 == n) {
            return Some(x.1.clone());
        }
        if !(f.mask || e.mask) || n < 0 {
            return Some(format!("not a value of {}", f.listed));
        }
        let set: Vec<&(i128, String)> = e.entries.iter().filter(|x| x.0 > 0 && n & x.0 == x.0).collect();
        let left = set.iter().fold(n, |n, x| n & !x.0);
        let mut words: Vec<String> = set.iter().map(|x| x.1.clone()).collect();
        if left != 0 {
            words.push(format!("0x{left:X} without a name"));
        }
        Some(if words.is_empty() { "none".into() } else { words.join(" | ") })
    }

    /// The fields of a message as three lists by the name of the field: the values, the units, and what the definition says of a value.
    /// `extended`: MAVLink 1 does not send the fields behind the extensions, and they are left out then.
    pub(crate) fn decode(&self, m: &Message, body: &[u8], extended: bool) -> [Value; 3] {
        let (mut values, mut units, mut meanings) = (serde_json::Map::new(), serde_json::Map::new(), serde_json::Map::new());
        for f in m.fields.iter().filter(|f| extended || f.at < m.base) {
            let v = f.value(body);
            if !f.unit.is_empty() {
                units.insert(f.name.clone(), json!(f.unit));
            }
            if let Some(w) = self.meaning(f, &v) {
                meanings.insert(f.name.clone(), json!(w));
            }
            values.insert(f.name.clone(), v);
        }
        [values.into(), units.into(), meanings.into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nine messages that Pilot knows, as MAVLink's common.xml and minimal.xml have them: the order, the types and the names.
    const NINE: &str = r#"<?xml version="1.0"?><mavlink><messages>
<message id="0" name="HEARTBEAT"><field type="uint8_t" name="type"/><field type="uint8_t" name="autopilot"/><field type="uint8_t" name="base_mode"/><field type="uint32_t" name="custom_mode"/><field type="uint8_t" name="system_status"/><field type="uint8_t_mavlink_version" name="mavlink_version"/></message>
<message id="1" name="SYS_STATUS"><field type="uint32_t" name="onboard_control_sensors_present"/><field type="uint32_t" name="onboard_control_sensors_enabled"/><field type="uint32_t" name="onboard_control_sensors_health"/><field type="uint16_t" name="load"/><field type="uint16_t" name="voltage_battery"/><field type="int16_t" name="current_battery"/><field type="int8_t" name="battery_remaining"/><field type="uint16_t" name="drop_rate_comm"/><field type="uint16_t" name="errors_comm"/><field type="uint16_t" name="errors_count1"/><field type="uint16_t" name="errors_count2"/><field type="uint16_t" name="errors_count3"/><field type="uint16_t" name="errors_count4"/><extensions/><field type="uint32_t" name="onboard_control_sensors_present_extended"/></message>
<message id="22" name="PARAM_VALUE"><field type="char[16]" name="param_id"/><field type="float" name="param_value"/><field type="uint8_t" name="param_type"/><field type="uint16_t" name="param_count"/><field type="uint16_t" name="param_index"/></message>
<message id="24" name="GPS_RAW_INT"><field type="uint64_t" name="time_usec"/><field type="uint8_t" name="fix_type"/><field type="int32_t" name="lat"/><field type="int32_t" name="lon"/><field type="int32_t" name="alt"/><field type="uint16_t" name="eph"/><field type="uint16_t" name="epv"/><field type="uint16_t" name="vel"/><field type="uint16_t" name="cog"/><field type="uint8_t" name="satellites_visible"/><extensions/><field type="int32_t" name="alt_ellipsoid"/></message>
<message id="30" name="ATTITUDE"><field type="uint32_t" name="time_boot_ms"/><field type="float" name="roll"/><field type="float" name="pitch"/><field type="float" name="yaw"/><field type="float" name="rollspeed"/><field type="float" name="pitchspeed"/><field type="float" name="yawspeed"/></message>
<message id="33" name="GLOBAL_POSITION_INT"><field type="uint32_t" name="time_boot_ms"/><field type="int32_t" name="lat"/><field type="int32_t" name="lon"/><field type="int32_t" name="alt"/><field type="int32_t" name="relative_alt"/><field type="int16_t" name="vx"/><field type="int16_t" name="vy"/><field type="int16_t" name="vz"/><field type="uint16_t" name="hdg"/></message>
<message id="36" name="SERVO_OUTPUT_RAW"><field type="uint32_t" name="time_usec"/><field type="uint8_t" name="port"/><field type="uint16_t" name="servo1_raw"/><field type="uint16_t" name="servo2_raw"/><field type="uint16_t" name="servo3_raw"/><field type="uint16_t" name="servo4_raw"/><field type="uint16_t" name="servo5_raw"/><field type="uint16_t" name="servo6_raw"/><field type="uint16_t" name="servo7_raw"/><field type="uint16_t" name="servo8_raw"/></message>
<message id="241" name="VIBRATION"><field type="uint64_t" name="time_usec"/><field type="float" name="vibration_x"/><field type="float" name="vibration_y"/><field type="float" name="vibration_z"/><field type="uint32_t" name="clipping_0"/><field type="uint32_t" name="clipping_1"/><field type="uint32_t" name="clipping_2"/></message>
<message id="253" name="STATUSTEXT"><field type="uint8_t" name="severity"/><field type="char[50]" name="text"/></message>
</messages></mavlink>"#;

    fn of(text: &str) -> Vec<(u32, Message)> {
        let root = Element::parse(text.as_bytes()).unwrap();
        elements(&root, "messages").flat_map(|g| elements(g, "message")).map(|m| message(m).unwrap()).collect()
    }

    /// The nine numbers are held to packets of a real vehicle in tests/r5_live.rs. Here they come out of the definition alone, and so
    /// do the places of the fields that Pilot has in its own list.
    #[test]
    fn the_definition_gives_the_numbers_and_the_places_of_the_nine_known_messages() {
        let all = of(NINE);
        assert_eq!(all.len(), 9);
        for (id, m) in &all {
            assert_eq!(Some(m.extra), crate::live::extra(*id), "{}", m.name);
            assert_eq!(Some(m.base), crate::tlog::size(*id), "{}", m.name);
            let (name, places) = crate::mavlink::known(*id).unwrap();
            assert_eq!(m.name, name);
            for (field, at, _) in places {
                assert_eq!(m.fields.iter().find(|f| f.name == *field).map(|f| f.at), Some(*at), "{name}.{field}");
            }
        }
    }

    /// The check value of CRC-16/MCRF4XX in the catalogue of CRC algorithms is 0x6F91 for the text 123456789.
    #[test]
    fn the_checksum_has_its_published_check_value() {
        assert_eq!(crc(0xFFFF, b"123456789"), 0x6F91);
    }

    #[test]
    fn numbers_of_a_definition_are_read() {
        assert_eq!([whole("12"), whole("-1"), whole("0x1F"), whole("0b101"), whole("2**5"), whole("two"), named_number("UINT16_MAX")], [Some(12), Some(-1), Some(31), Some(5), Some(32), None, Some(65_535)]);
    }
}
