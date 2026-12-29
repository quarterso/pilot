//! Row 117, what a setting is and its documented range. The two description files are MADE BY THIS TEST, in the shapes of
//! apm.pdef.xml and parameters.json as Pilot knows them.

mod round9_common;
use round9_common::*;

const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<paramfile>
  <vehicles><parameters name="ArduCopter">
    <param humanName="Angle max" name="ArduCopter:ANGLE_MAX" documentation="Largest lean angle">
      <field name="Range">1000 8000</field><field name="Units">cdeg</field>
    </param>
  </parameters></vehicles>
  <libraries><parameters name="BATT_">
    <param humanName="Monitor" name="BATT_MONITOR" documentation="Kind of battery monitor">
      <values><value code="0">Disabled</value><value code="4">Analog</value></values>
    </param>
  </parameters></libraries>
</paramfile>
"#;

fn go(src: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["paramhelp"], &[("m.xml", XML), ("v.param", src)], &[&["--meta", "m.xml"][..], more].concat())
}

#[test]
fn a_value_is_held_to_the_documented_range_or_list() {
    let (code, words, _) = go("ANGLE_MAX,4500\nBATT_MONITOR,4\n", &["v.param"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = go("ANGLE_MAX,9000\nBATT_MONITOR,4\n", &["v.param"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "ANGLE_MAX")["result"], "FAIL");
    // A value that is not in the list, and a setting that the file does not have: not compared.
    assert_eq!(go("BATT_MONITOR,7\n", &["v.param"]).0, Some(5));
    assert_eq!(go("ANGLE_MAX,4500\nOTHER,1\n", &["v.param"]).0, Some(5));
    let (code, words, _) = go("ANGLE_MAX,4500\n", &["--name", "angle_max"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("Largest lean angle") && words.contains("range: 1000 to 8000"), "{words}");
    assert_eq!(go("ANGLE_MAX,4500\n", &["--name", "NOT_THERE"]).0, Some(5));
}

#[test]
fn a_px4_description_is_read_and_a_cut_one_is_refused() {
    let json = r#"{"version": 1, "parameters": [{"name": "MPC_XY_VEL_MAX", "shortDesc": "Largest speed", "units": "m/s", "min": 0.0, "max": 20.0}]}"#;
    let ask = |meta: &str, value: &str| run(&["paramhelp"], &[("m.json", meta), ("v.param", value)], &["--meta", "m.json", "v.param"]).0;
    assert_eq!(ask(json, "MPC_XY_VEL_MAX,20\n"), Some(0));
    assert_eq!(ask(json, "MPC_XY_VEL_MAX,20.5\n"), Some(3));
    assert_eq!(ask(&json[..json.len() - 5], "MPC_XY_VEL_MAX,20\n"), Some(2));
    assert_eq!(ask("<paramfile></paramfile>", "MPC_XY_VEL_MAX,20\n"), Some(2));
}
