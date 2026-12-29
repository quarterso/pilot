//! Row 29, raw MAVLink messages by the definition of the vehicle. The definitions and the logs are MADE BY THIS TEST. No vehicle was
//! there. BATTERY_STATUS (147) has the fields of MAVLink's common.xml, and 154 is its CRC_EXTRA in the headers that MAVLink's own
//! generator writes. ROTOR_STATE (12918) is a message that no MAVLink file has; its CRC_EXTRA, 81, was worked out by python3 with
//! the standard library, with the checksum bit by bit and the fields put in order by hand. The places of the bytes are by hand.

mod round9_common;
use round9_common::*;

const T0: u64 = 1_765_000_000_000_000;

/// One MAVLink packet behind its time, with the checksum of the message whose CRC_EXTRA is `extra`. MAVLink 2 leaves out the zeros at
/// the end. The polynomial is 0x1021 with its bits turned around.
fn packet(out: &mut Vec<u8>, t: u64, v2: bool, comp: u8, id: u32, body: &[u8], extra: u8) {
    out.extend(t.to_be_bytes());
    let begin = out.len();
    if v2 {
        let long = body.iter().rposition(|b| *b != 0).map_or(1, |i| i + 1);
        out.extend([0xFD, long as u8, 0, 0, 7, 1, comp, id as u8, (id >> 8) as u8, (id >> 16) as u8]);
        out.extend(&body[..long]);
    } else {
        out.extend([0xFE, body.len() as u8, 7, 1, comp, id as u8]);
        out.extend(body);
    }
    let mut crc = 0xFFFF_u16;
    for b in out[begin + 1..].iter().copied().chain([extra]) {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { crc >> 1 ^ 0x8408 } else { crc >> 1 };
        }
    }
    out.extend(crc.to_le_bytes());
}

const VEHICLE: &str = r#"<?xml version="1.0"?>
<mavlink>
  <!-- The file of one vehicle. -->
  <include>common.xml</include>
  <dialect>9</dialect>
  <enums>
    <enum name="ROTOR_ARM"><entry value="0" name="ROTOR_ARM_FRONT"/><entry name="ROTOR_ARM_REAR"><description>The next number.</description></entry></enum>
    <enum name="ROTOR_FAULT" bitmask="true"><entry value="1" name="ROTOR_FAULT_HOT"/><entry value="0x02" name="ROTOR_FAULT_SLOW"/><entry value="2**2" name="ROTOR_FAULT_BLOCKED"/></enum>
    <enum name="MAV_BATTERY_TYPE"><entry value="77" name="MAV_BATTERY_TYPE_OF_OURS"/></enum>
  </enums>
  <messages>
    <message id="12918" name="ROTOR_STATE">
      <description>One rotor.</description>
      <field type="uint8_t" name="arm" enum="ROTOR_ARM">Which arm.</field>
      <field type="int8_t[4]" name="pitch" units="deg">Of each blade.</field>
      <field type="double" name="turns" units="rad">Since the start.</field>
      <field type="uint16_t" name="faults" enum="ROTOR_FAULT" display="bitmask">Now.</field>
      <field type="int64_t" name="ticks">Counted.</field>
      <field type="char[8]" name="label">Its name.</field>
      <field type="float" name="load" units="N" invalid="NaN">On the axis.</field>
    </message>
  </messages>
</mavlink>
"#;

/// It includes the vehicle's file again, as a mistake would: that ends.
const COMMON: &str = r#"<mavlink>
  <include>minimal.xml</include>
  <include>vehicle.xml</include>
  <enums><enum name="MAV_BATTERY_TYPE"><entry value="0" name="MAV_BATTERY_TYPE_UNKNOWN"/><entry value="1" name="MAV_BATTERY_TYPE_LIPO"/></enum></enums>
  <messages>
    <message id="147" name="BATTERY_STATUS">
      <field type="uint8_t" name="id" instance="true">Battery ID</field>
      <field type="uint8_t" name="battery_function">Function</field>
      <field type="uint8_t" name="type" enum="MAV_BATTERY_TYPE">Chemistry</field>
      <field type="int16_t" name="temperature" units="cdegC" invalid="INT16_MAX">Temperature</field>
      <field type="uint16_t[10]" name="voltages" units="mV" invalid="[UINT16_MAX]">Cells 1 to 10</field>
      <field type="int16_t" name="current_battery" units="cA" invalid="-1">Current</field>
      <field type="int32_t" name="current_consumed" units="mAh" invalid="-1">Charge</field>
      <field type="int32_t" name="energy_consumed" units="hJ" invalid="-1">Energy</field>
      <field type="int8_t" name="battery_remaining" units="%" invalid="-1">Remaining</field>
      <extensions/>
      <field type="int32_t" name="time_remaining" units="s" invalid="0">Time</field>
      <field type="uint8_t" name="charge_state">State</field>
      <field type="uint16_t[4]" name="voltages_ext" units="mV" invalid="[0]">Cells 11 to 14</field>
    </message>
  </messages>
</mavlink>
"#;

const MINIMAL: &str = r#"<mavlink><enums><enum name="MAV_TYPE"><entry value="2" name="MAV_TYPE_QUADROTOR"/></enum></enums><messages><message id="0" name="HEARTBEAT">
<field type="uint8_t" name="type" enum="MAV_TYPE"/><field type="uint8_t" name="autopilot"/><field type="uint8_t" name="base_mode"/><field type="uint32_t" name="custom_mode"/><field type="uint8_t" name="system_status"/><field type="uint8_t_mavlink_version" name="mavlink_version"/>
</message></messages></mavlink>"#;

/// 1200 mAh and 25.31 °C, two cells and eight that are not there, -1 for a current that nobody knows, LiPo, 55 % and, behind the
/// extensions, 600 s and cell 11 at 4100 mV.
fn battery() -> Vec<u8> {
    let cells: Vec<u8> = [4100u16, 4090].into_iter().chain([65_535; 8]).flat_map(u16::to_le_bytes).collect();
    [&1200i32.to_le_bytes()[..], &(-1i32).to_le_bytes(), &2531i16.to_le_bytes(), &cells, &(-1i16).to_le_bytes(), &[3, 0, 1, 55], &600i32.to_le_bytes(), &[0], &4100u16.to_le_bytes(), &[0; 6]].concat()
}

/// The largest fields first: 8, 8, 4, 2 and then the single bytes in the order of the file.
fn rotor(load: f32) -> Vec<u8> {
    [&12.5f64.to_le_bytes()[..], &(-5_000_000_000i64).to_le_bytes(), &load.to_le_bytes(), &13u16.to_le_bytes(), &[1], &[253, 0, 2, 127], b"left\0\0\0\0"].concat()
}

fn log() -> Vec<u8> {
    let mut v = vec![];
    packet(&mut v, T0, true, 1, 0, &[0, 0, 0, 0, 2, 3, 81, 4, 3], 50);
    packet(&mut v, T0 + 1_000_000, true, 1, 147, &battery(), 154);
    packet(&mut v, T0 + 2_000_000, true, 1, 12_918, &rotor(1.5), 81);
    // MAVLink 1 sends the same message of the battery without its extensions.
    packet(&mut v, T0 + 3_000_000, false, 1, 147, &battery()[..36], 154);
    // A message that no file describes.
    packet(&mut v, T0 + 4_000_000, true, 7, 200, &[1, 2, 255], 99);
    v
}

fn site(log: &[u8]) -> std::path::PathBuf {
    let d = folder();
    put(&d, &[("xml/vehicle.xml", VEHICLE), ("xml/common.xml", COMMON), ("xml/minimal.xml", MINIMAL)]);
    std::fs::write(d.join("a.tlog"), log).unwrap();
    d
}

#[test]
fn row_29_every_message_is_decoded_by_the_definition_of_the_vehicle() {
    let d = site(&log());
    let ask = |more: &[&str]| once(&d, &["mavlink"], &[&["a.tlog", "--definition", "xml/vehicle.xml"][..], more].concat());
    let (code, said, j) = ask(&[]);
    assert_eq!(code, Some(0), "{said}");
    let names: Vec<&str> = j["rows"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["HEARTBEAT", "BATTERY_STATUS", "ROTOR_STATE", ""]);
    assert_eq!(j["definition"], serde_json::json!(["vehicle.xml", "common.xml", "minimal.xml"]));

    // Names, values, units, a list, a value that says "not known", and an enum that two files add to.
    let (code, said, j) = ask(&["--id", "147"]);
    assert_eq!((code, j["picked"].as_u64()), (Some(0), Some(2)), "{said}");
    let (two, one) = (&j["rows"][0], &j["rows"][1]);
    let f = &two["fields"];
    assert_eq!((f["current_consumed"].as_i64(), f["temperature"].as_i64(), f["battery_remaining"].as_i64(), f["id"].as_i64()), (Some(1200), Some(2531), Some(55), Some(3)), "{two}");
    assert_eq!(f["voltages"], serde_json::json!([4100, 4090, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535]));
    assert_eq!((two["units"]["voltages"].as_str(), two["units"]["temperature"].as_str()), (Some("mV"), Some("cdegC")));
    assert_eq!((two["meaning"]["type"].as_str(), two["meaning"]["current_battery"].as_str()), (Some("MAV_BATTERY_TYPE_LIPO"), Some("not known")));
    // The extensions stand behind everything else, and are not sorted by size.
    assert_eq!((f["time_remaining"].as_i64(), &f["voltages_ext"]), (Some(600), &serde_json::json!([4100, 0, 0, 0])));
    // MAVLink 1 did not send them, and a 0 would be a number that nobody sent.
    assert_eq!((one["fields"]["current_consumed"].as_i64(), one["fields"].get("time_remaining")), (Some(1200), None), "{one}");

    // An id over 255, a double, a negative number of 64 bits, negative bytes in a list, a text, and a mask: 13 is 8 + 4 + 1.
    let (code, said, j) = ask(&["--id", "12918"]);
    assert_eq!(code, Some(0), "{said}");
    let f = &j["rows"][0]["fields"];
    assert_eq!((f["turns"].as_f64(), f["ticks"].as_i64(), f["load"].as_f64(), f["label"].as_str()), (Some(12.5), Some(-5_000_000_000), Some(1.5), Some("left")), "{f}");
    assert_eq!(f["pitch"], serde_json::json!([-3, 0, 2, 127]));
    let m = &j["rows"][0]["meaning"];
    assert_eq!((m["arm"].as_str(), m["faults"].as_str()), (Some("ROTOR_ARM_REAR"), Some("ROTOR_FAULT_HOT | ROTOR_FAULT_BLOCKED | 0x8 without a name")));

    // In words, each field on its own line with its unit.
    let o = ask_words(&d, &["a.tlog", "--definition", "xml/vehicle.xml", "--id", "12918"]);
    for x in ["ROTOR_STATE (12918) from system 1 component 1", "\n  turns = 12.5 rad", "\n  arm = 1 (ROTOR_ARM_REAR)", "\n  pitch = [-3,0,2,127] deg"] {
        assert!(o.contains(x), "{x}: {o}");
    }
}

/// An older definition does not have the newest extension. The checksum fits, since it does not cover extensions.
#[test]
fn bytes_that_the_definition_does_not_have_are_named() {
    let d = site(&log());
    let newest = "<field type=\"uint16_t[4]\" name=\"voltages_ext\" units=\"mV\" invalid=\"[0]\">Cells 11 to 14</field>";
    assert!(COMMON.contains(newest));
    put(&d, &[("old/vehicle.xml", VEHICLE), ("old/common.xml", &COMMON.replace(newest, "")), ("old/minimal.xml", MINIMAL)]);
    // 36 bytes, 4 of time_remaining and 1 of charge_state are in the old definition. Of voltages_ext only cell 11 was sent, 4100 mV in
    // 2 bytes, since MAVLink 2 leaves out the zeros at the end: 43 bytes.
    let words = ask_words(&d, &["a.tlog", "--definition", "old/vehicle.xml", "--id", "147"]);
    assert!(words.contains(" 43 bytes\n") && words.contains("\n  time_remaining = 600 s\n"), "{words}");
    // The packet of MAVLink 1 has none.
    assert_eq!(words.matches("\n  2 more bytes are not in the definition and not decoded").count(), 1, "{words}");
    let words = ask_words(&d, &["a.tlog", "--definition", "xml/vehicle.xml", "--id", "147"]);
    assert!(words.contains("voltages_ext = [4100,0,0,0] mV") && !words.contains("not in the definition"), "{words}");
}

fn ask_words(d: &std::path::Path, args: &[&str]) -> String {
    let o = ask(d, &["mavlink"], args);
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

/// What the definition does not have stays a number and hex, and that is said with and without a definition.
#[test]
fn a_message_without_a_definition_is_said_to_be_one() {
    let d = site(&log());
    let (code, _, j) = once(&d, &["mavlink"], &["a.tlog", "--definition", "xml/vehicle.xml", "--id", "200"]);
    assert_eq!((code, j["rows"][0]["payload"].as_str(), j["rows"][0]["name"].as_str()), (Some(0), Some("01 02 ff"), Some("")));
    assert_eq!((&j["without_definition"], &j["rows"][0]["fields"]), (&serde_json::json!([200]), &serde_json::json!({})));
    let words = ask_words(&d, &["a.tlog", "--definition", "xml/vehicle.xml"]);
    assert!(words.contains("shown as number and hex: message 200. The files of --definition do not have it"), "{words}");
    let words = ask_words(&d, &["a.tlog"]);
    assert!(words.contains("shown as number and hex: message 147, 200, 12918. Give the definition file of your vehicle"), "{words}");
}

/// A definition of a different version gives wrong numbers without any sign of it, unless the checksum is looked at.
#[test]
fn a_packet_that_does_not_fit_the_definition_is_not_decoded() {
    let d = site(&log());
    put(&d, &[("other/vehicle.xml", &VEHICLE.replace("int64_t", "int32_t")), ("other/common.xml", COMMON), ("other/minimal.xml", MINIMAL)]);
    let (code, words, j) = once(&d, &["mavlink"], &["a.tlog", "--definition", "other/vehicle.xml", "--id", "12918"]);
    assert_eq!((code, j["not_decoded"].as_u64()), (Some(5), Some(1)), "{words}");
    assert_eq!(j["rows"][0]["fields"], serde_json::json!({}));
    assert!(j["rows"][0]["not_decoded"].as_str().unwrap().contains("checksum"), "{words}");
    // The battery of the same log is decoded all the same.
    assert_eq!(once(&d, &["mavlink"], &["a.tlog", "--definition", "other/vehicle.xml", "--id", "147"]).0, Some(0));
    // MAVLink 1 leaves nothing out, so a shorter message has values that are missing. They do not become zeros.
    let mut short = vec![];
    packet(&mut short, T0, false, 1, 147, &battery()[..30], 154);
    std::fs::write(d.join("short.tlog"), &short).unwrap();
    let (code, words, j) = once(&d, &["mavlink"], &["short.tlog", "--definition", "xml/vehicle.xml", "--id", "147"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(j["rows"][0]["not_decoded"].as_str().unwrap().contains("30 bytes"), "{words}");
    // One bit of one packet is wrong.
    let mut bad = log();
    let at = bad.windows(4).position(|w| w == b"left").unwrap();
    bad[at] ^= 1;
    std::fs::write(d.join("a.tlog"), &bad).unwrap();
    assert_eq!(once(&d, &["mavlink"], &["a.tlog", "--definition", "xml/vehicle.xml", "--id", "12918"]).0, Some(5));
}

/// A float that is NaN and stands for "not known" is no 0.
#[test]
fn a_float_that_is_not_known_is_said() {
    let mut v = vec![];
    packet(&mut v, T0, true, 1, 12_918, &rotor(f32::NAN), 81);
    let d = site(&v);
    let words = ask_words(&d, &["a.tlog", "--definition", "xml/vehicle.xml", "--id", "12918"]);
    assert!(words.contains("load = NaN N (not known)"), "{words}");
}

#[test]
fn a_definition_that_is_not_whole_is_refused_with_its_reason() {
    let field = |f: &str| format!("<mavlink><messages><message id=\"5\" name=\"X\">{f}</message></messages></mavlink>");
    for (text, why) in [
        ("<mavlink><include>gone.xml</include></mavlink>".to_string(), "it includes gone.xml, and that file is not beside it"),
        ("<mavlink><include>/etc/passwd</include></mavlink>".into(), "not the name of a file beside it"),
        ("<mavlink></mavlink>".into(), "it describes no message"),
        ("<mavlink><messages>".into(), "not whole XML"),
        ("<parameters></parameters>".into(), "it is not a MAVLink definition"),
        (field("<field type=\"uint24_t\" name=\"a\"/>"), "is not a type of MAVLink"),
        (field("<field type=\"uint8_t[0]\" name=\"a\"/>"), "no usable length"),
        (field("<field type=\"uint8_t\" name=\"a\"/><field type=\"float\" name=\"a\"/>"), "a name of its own"),
        (field("<field type=\"double[40]\" name=\"a\"/>"), "320 bytes"),
        (field("").replace("id=\"5\"", "id=\"99999999\""), "not a number from 0 to 16777215"),
        (field("").replace("</messages>", "<message id=\"5\" name=\"Y\"/></messages>"), "described twice"),
    ] {
        let d = site(&log());
        std::fs::write(d.join("bad.xml"), &text).unwrap();
        let (code, words, _) = once(&d, &["mavlink"], &["a.tlog", "--definition", "bad.xml"]);
        assert!(code == Some(2) && words.contains(why), "{why}: {code:?} {words}");
    }
}
