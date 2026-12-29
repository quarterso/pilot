//! Rows 118, 119 and 120: failsafe, flight mode and logging settings in words, against a list. The description files are MADE BY
//! THIS TEST in the shape that ArduPilot (param_metadata/xmlemit.py, Copter-4.5) and PX4 (px4params/jsonout.py, v1.14.0) write; the names of
//! the values are those of ArduCopter/Parameters.cpp, Copter-4.5 (opened 2026-12-24).

mod round9_common;
use round9_common::*;

const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<paramfile><vehicles><parameters name="ArduCopter">
<param humanName="Throttle Failsafe Enable" name="ArduCopter:FS_THR_ENABLE" documentation="x"><values><value code="0">Disabled</value><value code="1">Always RTL</value><value code="3">Always Land</value></values></param>
<param humanName="Failsafe options" name="ArduCopter:FS_OPTIONS" documentation="x"><field name="Bitmask">0:Continue if in Auto on RC failsafe,4:Continue in pilot modes, if any,5:Release Gripper</field></param>
<param humanName="Flight Mode 1" name="ArduCopter:FLTMODE1" documentation="x"><values><value code="0">Stabilize</value><value code="5">Loiter</value><value code="6">RTL</value></values></param>
<param humanName="Flight Mode 2" name="ArduCopter:FLTMODE2" documentation="x"><values><value code="0">Stabilize</value><value code="5">Loiter</value><value code="6">RTL</value></values></param>
<param humanName="RTL speed" name="ArduCopter:RTL_SPEED" documentation="x"></param>
<param humanName="Log bitmask" name="ArduCopter:LOG_BITMASK" documentation="x"><field name="Bitmask">0:Fast Attitude,1:Medium Attitude,2:GPS,7:IMU,18:Fast IMU</field></param>
</parameters></vehicles><libraries>
<parameters name="BATT_"><param humanName="Low battery voltage" name="BATT_LOW_VOLT" documentation="x"><field name="Units">V</field></param></parameters>
<parameters name="LOG"><param humanName="Logging while disarmed" name="LOG_DISARMED" documentation="x"><values><value code="0">Disabled</value><value code="1">Enabled</value></values></param></parameters>
</libraries></paramfile>
"#;

fn go(cmd: &str, src: &str, want: &str) -> (Option<i32>, String, serde_json::Value) {
    run(&[cmd], &[("m.xml", XML), ("v.param", src), ("w.txt", want)], &["v.param", "--meta", "m.xml", "--want", "w.txt"])
}

const SAFE: &str = "FS_THR_ENABLE,1\nFS_OPTIONS,33\nBATT_LOW_VOLT,14.2\nRTL_SPEED,0\n";
const ALL: &str = "Want: FS_THR_ENABLE | always rtl\nWant: FS_OPTIONS | +Release Gripper\nWant: FS_OPTIONS | -Continue in pilot modes, if any\nWant: BATT_LOW_VOLT | >= 14.0 V\nEnd: 4\n";

#[test]
fn failsafes_are_said_in_words_and_held_to_the_list() {
    let (code, words, j) = go("failsafes", SAFE, ALL);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("FS_THR_ENABLE = 1 Always RTL"), "{words}");
    // 33 is bit 5 and bit 0.
    assert!(words.contains("Continue if in Auto on RC failsafe + Release Gripper"), "{words}");
    assert_eq!(j["settings"].as_array().unwrap().len(), 3, "RTL_SPEED is no failsafe");
    for (from, to, name) in [("ENABLE,1", "ENABLE,3", "FS_THR_ENABLE: always rtl"), ("OPTIONS,33", "OPTIONS,1", "FS_OPTIONS: +Release Gripper"), ("OPTIONS,33", "OPTIONS,49", "FS_OPTIONS: -Continue in pilot modes, if any"), ("VOLT,14.2", "VOLT,13.9", "BATT_LOW_VOLT: >= 14.0 V")] {
        let (code, words, j) = go("failsafes", &SAFE.replace(from, to), ALL);
        assert_eq!(code, Some(3), "{words}");
        assert_eq!(check(&j, name)["result"], "FAIL", "{words}");
    }
}

#[test]
fn a_failsafe_that_nobody_decided_on_is_not_a_pass() {
    let one = "Want: FS_THR_ENABLE | Always RTL\nEnd: 1\n";
    let (code, words, j) = go("failsafes", SAFE, one);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "No decision")["detail"].as_str().unwrap().starts_with("BATT_LOW_VOLT, FS_OPTIONS"), "{words}");
    let left = "Want: FS_THR_ENABLE | Always RTL\nLeave: FS_OPTIONS | no gripper\nLeave: BATT_LOW_VOLT | set by the pack\nEnd: 3\n";
    assert_eq!(go("failsafes", SAFE, left).0, Some(0));
    // A value that the makers do not name, a setting that SRC lacks, and a file that may be cut.
    assert_eq!(go("failsafes", &SAFE.replace("ENABLE,1", "ENABLE,9"), left).0, Some(3));
    assert_eq!(go("failsafes", "FS_THR_ENABLE,1\n", "Want: FS_THR_ENABLE | Always RTL\nWant: BATT_LOW_VOLT | >= 14\nEnd: 2\n").0, Some(5));
    assert_eq!(go("failsafes", "FS_THR_ENABLE,1", one).0, Some(5));
    for bad in ["Want: FS_THR_ENABLE | RTL\nEnd: 1\n", "Want: FLTMODE1 | Loiter\nEnd: 1\n", "Want: BATT_LOW_VOLT | 14\nEnd: 1\n", "Want: BATT_LOW_VOLT | >= 14 A\nEnd: 1\n", "Want: FS_THR_ENABLE | Always RTL\nWant: FS_THR_ENABLE | Always Land\nEnd: 2\n", "Want: FS_THR_ENABLE | Always RTL\nEnd: 2\n"] {
        assert_eq!(go("failsafes", SAFE, bad).0, Some(2), "{bad}");
    }
}

#[test]
fn each_switch_position_has_the_mode_that_is_wanted() {
    let src = "FLTMODE1,5\nFLTMODE2,6\nFS_THR_ENABLE,1\n";
    let want = "Want: FLTMODE1 | Loiter\nWant: FLTMODE2 | RTL\nEnd: 2\n";
    let (code, words, j) = go("modes", src, want);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["settings"][1]["meaning"], "RTL");
    let (code, words, j) = go("modes", &src.replace("FLTMODE2,6", "FLTMODE2,0"), want);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "FLTMODE2: RTL")["detail"], "it is 0 (Stabilize)");
    assert_eq!(go("modes", src, "Want: FLTMODE1 | Loiter\nEnd: 1\n").0, Some(5));
    // Mode 7 is not in the description.
    assert_eq!(go("modes", &src.replace("FLTMODE2,6", "FLTMODE2,7"), "Want: FLTMODE1 | Loiter\nLeave: FLTMODE2 | not used\nEnd: 2\n").0, Some(5));
}

#[test]
fn a_px4_mask_and_mode_are_read_from_its_json() {
    let json = r#"{"parameters": [{"name": "COM_FLTMODE1", "values": [{"description": "Position", "value": 2}, {"description": "Hold", "value": 4}]}, {"name": "SDLOG_PROFILE", "bitmask": [{"description": "Default set", "index": 0}, {"description": "High rate", "index": 4}]}]}"#;
    let row = |name: &str, v: u32| format!("1\t1\t{name}\t{v}\t6\n");
    let d = folder();
    put(&d, &[("m.json", json), ("v.params", &(row("COM_FLTMODE1", 2) + &row("SDLOG_PROFILE", 1))), ("m.txt", "Want: COM_FLTMODE1 | Position\nEnd: 1\n"), ("l.txt", "Want: SDLOG_PROFILE | +High rate\nEnd: 1\n")]);
    let (code, words, _) = once(&d, &["modes"], &["v.params", "--meta", "m.json", "--want", "m.txt"]);
    assert_eq!(code, Some(0), "{words}");
    // Bit 0 stays and bit 4 comes: 1 + 16.
    let (code, words, j) = once(&d, &["logset"], &["v.params", "--meta", "m.json", "--want", "l.txt", "--out", "new.params"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["change"]["SDLOG_PROFILE"], 17., 0.);
    assert!(std::fs::read_to_string(d.join("new.params")).unwrap().ends_with("1\t1\tSDLOG_PROFILE\t17\t6\n"));
}

#[test]
fn the_logging_file_has_only_what_must_change_and_makes_it_right() {
    // GPS and IMU are on: 4 + 128 = 132. Fast IMU is bit 18: 132 + 262144 = 262276, and without GPS 262272.
    let d = folder();
    put(&d, &[("m.xml", XML), ("v.param", "LOG_BITMASK,132\nLOG_DISARMED,1\n"), ("w.txt", "Want: LOG_BITMASK | +Fast IMU\nWant: LOG_BITMASK | -GPS\nWant: LOG_DISARMED | Enabled\nEnd: 3\n"), ("cut.param", "LOG_DISARMED,1\nLOG_BITMASK,132")]);
    let ask = |src: &str, out: &str| once(&d, &["logset"], &[src, "--meta", "m.xml", "--want", "w.txt", "--out", out]);
    let (code, words, j) = ask("v.param", "new.param");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "LOG_DISARMED: Enabled")["result"], "PASS");
    assert_eq!(std::fs::read_to_string(d.join("new.param")).unwrap(), "LOG_BITMASK,262272\n");
    // With that file loaded, everything is as wanted and nothing more is written.
    put(&d, &[("after.param", "LOG_BITMASK,262272\nLOG_DISARMED,1\n")]);
    assert_eq!(ask("after.param", "more.param").0, Some(0));
    assert!(!d.join("more.param").exists());
    // From a file that may be cut nothing goes into an aircraft, and nothing is written over.
    assert_eq!(ask("cut.param", "cut-out.param").0, Some(2));
    assert!(!d.join("cut-out.param").exists());
    assert_eq!(ask("v.param", "new.param").0, Some(2));
}

#[test]
fn the_other_failsafes_are_not_passed_over() {
    let one = "Want: FS_THR_ENABLE | Always RTL\nEnd: 1\n";
    for name in ["AFS_ENABLE", "FD_ACT_EN", "CBRK_FLIGHTTERM", "RC_FAILS_THR", "VT_FW_QC_P", "CRASH_DETECT"] {
        let (code, words, j) = go("failsafes", &format!("FS_THR_ENABLE,1\n{name},0\n"), one);
        assert_eq!(code, Some(5), "{words}");
        assert!(check(&j, "No decision")["detail"].as_str().unwrap().starts_with(name), "{words}");
    }
}

#[test]
fn a_mask_that_is_written_in_both_ways_has_each_name_once() {
    let field = "<field name=\"Bitmask\">0:Fast Attitude,1:Medium Attitude,2:GPS,7:IMU,18:Fast IMU</field>";
    let both = XML.replace(field, &format!("{field}<bitmask><bit code=\"2\">GPS</bit><bit code=\"18\">Fast IMU</bit></bitmask>"));
    assert_ne!(both, XML);
    let (code, words, _) = run(&["logset"], &[("m.xml", both.as_str()), ("v.param", "LOG_BITMASK,4\n"), ("w.txt", "Want: LOG_BITMASK | +GPS\nEnd: 1\n")], &["v.param", "--meta", "m.xml", "--want", "w.txt"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn a_logging_value_that_is_not_documented_is_not_written() {
    let more = "<param humanName=\"Free\" name=\"LOG_FILE_MB_FREE\" documentation=\"x\"><field name=\"Range\">10 1000</field></param><param humanName=\"Logging while disarmed\"";
    let xml = XML.replace("<param humanName=\"Logging while disarmed\"", more).replace("18:Fast IMU", "18:Fast IMU,24:Far,31:Last");
    let d = folder();
    put(&d, &[("m.xml", xml.as_str()), ("v.param", "LOG_BITMASK,1\nLOG_DISARMED,1\nLOG_FILE_MB_FREE,200\n")]);
    let ask = |want: &str, out: &str| {
        put(&d, &[("w.txt", format!("Want: {want}\nEnd: 1\n").as_str())]);
        once(&d, &["logset"], &["v.param", "--meta", "m.xml", "--want", "w.txt", "--out", out])
    };
    assert_eq!(ask("LOG_FILE_MB_FREE | = 500", "good.param").0, Some(3));
    assert_eq!(std::fs::read_to_string(d.join("good.param")).unwrap(), "LOG_FILE_MB_FREE,500\n");
    // Past the range, not in the list, a bit without a name, bits 24 and 0 together (more than a single float holds), and bit 31.
    for want in ["LOG_FILE_MB_FREE | = 5000", "LOG_DISARMED | = 7", "LOG_BITMASK | = 8", "LOG_BITMASK | +Far", "LOG_BITMASK | +Last"] {
        let (code, words, _) = ask(want, "bad.param");
        assert_eq!(code, Some(2), "{want}: {words}");
        assert!(words.contains("nothing was written") && !d.join("bad.param").exists(), "{want}: {words}");
    }
}

/// The description of RTL_ALT_X and of Q_THING is MADE BY THIS TEST: a failsafe that is not known by its name.
#[test]
fn row_118_every_failsafe_setting_is_reviewed_also_one_known_only_by_its_description() {
    let more = "<param humanName=\"Height after a fail-safe\" name=\"ArduCopter:RTL_ALT_X\" documentation=\"x\"><field name=\"Units\">cm</field></param><param humanName=\"Thing\" name=\"ArduCopter:Q_THING\" documentation=\"What a Fail safe does here\"><values><value code=\"0\">Nothing</value><value code=\"1\">Land</value></values></param>\n<param humanName=\"Log bitmask\"";
    let xml = XML.replace("<param humanName=\"Log bitmask\"", more);
    let ask = |src: &str, want: &str| run(&["failsafes"], &[("m.xml", xml.as_str()), ("v.param", src), ("w.txt", want)], &["v.param", "--meta", "m.xml", "--want", "w.txt"]);
    let src = "FS_THR_ENABLE,1\nQ_THING,1\nRTL_ALT_X,3000\nRTL_SPEED,0\n";
    let (code, words, j) = ask(src, "Want: FS_THR_ENABLE | Always RTL\nEnd: 1\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "No decision")["detail"].as_str().unwrap().starts_with("Q_THING, RTL_ALT_X."), "{words}");
    let all = "Want: FS_THR_ENABLE | Always RTL\nWant: Q_THING | Land\nWant: RTL_ALT_X | >= 2000 cm\nEnd: 3\n";
    let (code, words, _) = ask(src, all);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = ask(&src.replace("RTL_ALT_X,3000", "RTL_ALT_X,1500"), all);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "RTL_ALT_X: >= 2000 cm")["result"], "FAIL");
    // A setting that the file does not describe could be a failsafe. A person says why it is not.
    let odd = format!("{src}ODD_ONE,1\n");
    let (code, words, j) = ask(&odd, all);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Settings without a description")["detail"].as_str().unwrap().contains("ODD_ONE"), "{words}");
    assert_eq!(ask(&odd, &all.replace("End: 3", "Leave: ODD_ONE | the color of a lamp\nEnd: 4")).0, Some(0));
}

#[test]
fn row_119_the_mode_switch_and_every_other_switch_are_reviewed() {
    let more = "<param humanName=\"Mode channel\" name=\"ArduCopter:FLTMODE_CH\" documentation=\"x\"></param></parameters></vehicles><libraries><parameters name=\"RC\"><param humanName=\"RC7 function\" name=\"RC7_OPTION\" documentation=\"x\"><values><value code=\"0\">Do Nothing</value><value code=\"4\">RTL</value></values></param><param humanName=\"RC8 function\" name=\"RC8_OPTION\" documentation=\"x\"><values><value code=\"0\">Do Nothing</value><value code=\"4\">RTL</value></values></param></parameters>";
    let xml = XML.replace("</parameters></vehicles><libraries>", more);
    assert_ne!(xml, XML);
    let ask = |src: &str, want: &str| run(&["modes"], &[("m.xml", xml.as_str()), ("v.param", src), ("w.txt", want)], &["v.param", "--meta", "m.xml", "--want", "w.txt"]);
    let src = "FLTMODE1,5\nFLTMODE2,6\nFLTMODE_CH,5\nRC7_OPTION,4\nRC8_OPTION,0\n";
    let want = "Want: FLTMODE1 | Loiter\nWant: FLTMODE2 | RTL\nWant: FLTMODE_CH | = 5\nWant: RC7_OPTION | RTL\nEnd: 4\n";
    let (code, words, _) = ask(src, want);
    assert_eq!(code, Some(0), "{words}");
    // The switch without a function is shown and needs no line.
    assert!(words.contains("RC8_OPTION = 0 Do Nothing"), "{words}");
    let (code, words, j) = ask(&src.replace("RC7_OPTION,4", "RC7_OPTION,0"), want);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "RC7_OPTION: RTL")["detail"], "it is 0 (Do Nothing)");
    // A second switch that brings it home, and no word about it.
    let (code, words, j) = ask(&src.replace("RC8_OPTION,0", "RC8_OPTION,4"), want);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "No decision")["detail"].as_str().unwrap().starts_with("RC8_OPTION."), "{words}");
    // The mode switch and the other switch on one channel.
    let (code, words, j) = ask(&src.replace("FLTMODE_CH,5", "FLTMODE_CH,7"), &want.replace("= 5", "= 7"));
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Switches")["detail"].as_str().unwrap().starts_with("channel 7 is used by FLTMODE_CH and RC7_OPTION"), "{words}");
}

#[test]
fn a_px4_switch_is_reviewed_too() {
    let sw = |n: &str| format!(r#"{{"name": "{n}", "values": [{{"description": "Unassigned", "value": 0}}, {{"description": "Channel 5", "value": 5}}, {{"description": "Channel 6", "value": 6}}]}}"#);
    let json = format!(r#"{{"parameters": [{}, {}, {}]}}"#, sw("RC_MAP_FLTMODE"), sw("RC_MAP_RETURN_SW"), sw("RC_MAP_KILL_SW"));
    let row = |name: &str, v: u32| format!("1\t1\t{name}\t{v}\t6\n");
    let ask = |back: u32| run(&["modes"], &[("m.json", json.as_str()), ("v.params", &(row("RC_MAP_FLTMODE", 5) + &row("RC_MAP_RETURN_SW", back) + &row("RC_MAP_KILL_SW", 0))), ("w.txt", "Want: RC_MAP_FLTMODE | Channel 5\nWant: RC_MAP_RETURN_SW | Channel 6\nEnd: 2\n")], &["v.params", "--meta", "m.json", "--want", "w.txt"]).0;
    assert_eq!((ask(6), ask(5), ask(0)), (Some(0), Some(3), Some(3)));
}
