//! Round 4, row 167: `pilot robot`. ISO 9283 was NOT opened; the formulas are as I recall them (stated in the command).
//! The points are MADE BY THIS TEST. Command (0,0,0) mm, five measured x values 0.1 0.2 0.3 0.4 0.5 (y and z 0):
//!   mean x = 0.3, so AP = 0.3 mm.   l_j = |x - 0.3| = 0.2 0.1 0 0.1 0.2, lbar = 0.12.
//!   deviations from lbar: 0.08 -0.02 -0.12 -0.02 0.08, squares sum 0.028, S = sqrt(0.028 / 4) = 0.083666, RP = 0.12 + 3 * 0.083666 = 0.370998.
//!   Six times those five (30 repeats): lbar 0.12, sum of squares 0.168, S = sqrt(0.168 / 29) = 0.076112, RP = 0.348337, AP 0.3.

use std::process::Command;

fn run(args: &[&str], file: &str) -> (Option<i32>, String, serde_json::Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round4-robot-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("p.csv"), file).unwrap();
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("robot").arg("p.csv").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(serde_json::Value::Null))
}

fn five(times: usize) -> String {
    let mut s = String::from("cx,cy,cz,x,y,z\n");
    for _ in 0..times {
        for x in ["0.1", "0.2", "0.3", "0.4", "0.5"] {
            s += &format!("0,0,0,{x},0,0\n");
        }
    }
    s
}

fn by<'a>(j: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &serde_json::Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() < 1e-5, "{a} is not {b}");
}

#[test]
fn accuracy_and_repeatability_of_five_repeats_by_hand() {
    let (code, words, j) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "0.3 mm", "--rp-max", "0.38 mm"], &five(1));
    assert_eq!(code, Some(0), "{words}");
    close(&j["poses"][0]["ap"], 0.3);
    close(&j["poses"][0]["rp"], 0.370998);
    // AP exactly at its limit holds (0.3 is not exact in a computer).
    assert_eq!(by(&j, "Accuracy AP")["result"], "PASS");
    close(&by(&j, "Accuracy AP")["margin"], 0.);
    close(&by(&j, "Repeatability RP")["margin"], 0.38 - 0.370998);
    let (code, words, j) = run(&["--unit", "mm", "--min-repeats", "5", "--rp-max", "0.37 mm"], &five(1));
    assert_eq!(code, Some(3), "{words}");
    close(&by(&j, "Repeatability RP")["margin"], 0.37 - 0.370998);
    assert!(words.contains("FAIL") && words.contains("beyond"), "{words}");
    let (code, _, _) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "0.29 mm"], &five(1));
    assert_eq!(code, Some(3));
}

#[test]
fn thirty_repeats_are_judged_and_fewer_never_pass() {
    let (code, words, j) = run(&["--unit", "mm", "--ap-max", "0.31 mm", "--rp-max", "0.35 mm"], &five(6));
    assert_eq!(code, Some(0), "{words}");
    close(&j["poses"][0]["rp"], 0.348337);
    close(&by(&j, "Repeatability RP")["margin"], 0.35 - 0.348337);
    assert!(words.contains("at least 30 repeats") && words.contains("NOT opened"), "{words}");
    // Five repeats under the same limits: the numbers are fine but the study is too small.
    let (code, words, j) = run(&["--unit", "mm", "--ap-max", "0.31 mm", "--rp-max", "0.38 mm"], &five(1));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(by(&j, "Accuracy AP")["result"], "Not checked");
    assert!(words.contains("fewer than the 30"), "{words}");
    // A limit that is broken is still broken with few repeats.
    let (code, _, _) = run(&["--unit", "mm", "--ap-max", "0.2 mm"], &five(1));
    assert_eq!(code, Some(3));
    // 29 repeats are not 30.
    let mut f = five(6);
    f.truncate(f.rfind("0,0,0,0.5").unwrap());
    let (code, words, _) = run(&["--unit", "mm", "--ap-max", "0.31 mm"], &f);
    assert_eq!(code, Some(5), "{words}");
}

#[test]
fn each_pose_is_judged_on_its_own_and_units_are_converted() {
    // Pose 2 is commanded at x = 10 and the measured x are 10.1 to 10.5 (AP 0.3, RP the same), pose 3 is 10.3 off.
    let mut f = String::from("pose,cx,cy,cz,x,y,z\n");
    for (pose, c, off) in [(1, 0., 0.), (2, 10., 0.), (3, 20., 0.4)] {
        for x in [0.1, 0.2, 0.3, 0.4, 0.5] {
            f += &format!("{pose},{c},0,0,{},0,0\n", c + off + x);
        }
    }
    let (code, words, j) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "0.5 mm"], &f);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(by(&j, "Accuracy AP of pose 1")["result"], "PASS");
    assert_eq!(by(&j, "Accuracy AP of pose 2")["result"], "PASS");
    assert_eq!(by(&j, "Accuracy AP of pose 3")["result"], "FAIL");
    close(&by(&j, "Accuracy AP of pose 3")["value"], 0.7);
    assert!(!words.contains("only 1 pose"), "{words}");
    // One pose says that one pose is not the work space.
    let (_, words, _) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "0.5 mm"], &five(1));
    assert!(words.contains("only 1 pose"), "{words}");
    // In metres with a limit in millimetres: 0.3 mm is 0.0003 m.
    let m = "cx (m),cy (m),cz (m),x (m),y (m),z (m)\n0,0,0,0.0001,0,0\n0,0,0,0.0002,0,0\n0,0,0,0.0003,0,0\n0,0,0,0.0004,0,0\n0,0,0,0.0005,0,0\n";
    let (code, words, j) = run(&["--unit", "m", "--min-repeats", "5", "--ap-max", "0.3 mm"], m);
    assert_eq!(code, Some(0), "{words}");
    close(&by(&j, "Accuracy AP")["value"], 0.0003);
}

#[test]
fn three_directions_and_a_cut_file() {
    // The same spread along a diagonal: distances are in 3D. Points (t, t, t) for t = 0.1 .. 0.5 have AP = 0.3 * sqrt 3.
    let mut f = String::from("cx,cy,cz,x,y,z\n");
    for t in ["0.1", "0.2", "0.3", "0.4", "0.5"] {
        f += &format!("0,0,0,{t},{t},{t}\n");
    }
    let (_, _, j) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "1 mm"], &f);
    close(&j["poses"][0]["ap"], 0.3 * 3f64.sqrt());
    // A file with no line end at its end: the last row is not used, and a good result is not a PASS.
    let cut = five(6);
    let cut = cut.trim_end_matches('\n');
    let (code, words, _) = run(&["--unit", "mm", "--min-repeats", "5", "--ap-max", "0.5 mm", "--rp-max", "0.5 mm"], cut);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("may be cut"), "{words}");
}

#[test]
fn input_that_cannot_be_read_ends_2() {
    let bad = |args: &[&str], file: &str, said: &str| {
        let (code, words, _) = run(args, file);
        assert_eq!(code, Some(2), "{file}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
    };
    let ok = ["--unit", "mm", "--ap-max", "0.5 mm"];
    bad(&["--ap-max", "0.5 mm"], &five(1), "--unit");
    bad(&["--unit", "mm"], &five(1), "give a limit");
    bad(&["--unit", "mm", "--ap-max", "0.5"], &five(1), "no unit");
    bad(&["--unit", "cubits", "--ap-max", "0.5 mm"], &five(1), "not known");
    bad(&["--unit", "mm", "--ap-max", "0.5 mm", "--min-repeats", "3"], &five(1), "5 or more");
    bad(&ok, "0,0,0,0.1,0,0\n0,0,0,0.2,0,0\n", "needs a heading");
    bad(&ok, "cx,cy,cz,x,y\n0,0,0,0.1,0\n", "no column z");
    bad(&ok, "cx,cy,cz,x,y,z\n", "no rows");
    bad(&ok, "cx,cy,cz,x,y,z\n0,0,0,0.1,0,0\n0,0,0,NaN,0,0\n", "not a number");
    bad(&ok, "cx,cy,cz,x,y,z\n0,0,0,0.1,0,0\n0,0,0,,0,0\n", "blank");
    // A decimal comma.
    bad(&ok, "cx,cy,cz,x,y,z\n0,0,0,0,1,0,0\n", "cells");
    // The command moves inside one pose: that is two poses.
    bad(&ok, "cx,cy,cz,x,y,z\n0,0,0,0.1,0,0\n1,0,0,1.1,0,0\n", "commanded position changes");
}

/// The heading's own unit is believed; thirty readings of one and the same place are no measure of the spread; 0.00003 m is not shown as 0.
#[test]
fn the_heading_s_unit_a_stuck_reading_and_small_numbers() {
    let rows = |x: &dyn Fn(usize) -> f64| (0..30).map(|i| format!("0,0,0,{},0,0\n", x(i))).collect::<String>();
    let vary = rows(&|i| if i % 2 == 0 { 0.00002 } else { 0.00004 });
    let m = format!("cx (m),cy (m),cz (m),x (m),y (m),z (m)\n{vary}");
    let (code, o, _) = run(&["--unit", "mm", "--ap-max", "0.5 mm"], &m);
    assert!(code == Some(2) && o.contains("--unit says mm"), "{o}");
    let (code, o, _) = run(&["--unit", "m", "--ap-max", "0.5 mm"], &m);
    assert!(code == Some(0) && o.contains("0.00003 m against at most 0.0005 m"), "{o}");
    let stuck = format!("cx,cy,cz,x,y,z\n{}", rows(&|_| 0.1));
    let (code, o, _) = run(&["--unit", "mm", "--rp-max", "0.1 mm"], &stuck);
    assert!(code == Some(5) && o.contains("exactly the same place"), "{o}");
}

/// The command written into the measured columns is 0 mm off, and shows nothing.
#[test]
fn a_command_is_no_measurement_of_itself() {
    let rows = |x: &str| format!("cx,cy,cz,x,y,z\n{}", format!("10,20,30,{x},20,30\n").repeat(30));
    let (code, o, _) = run(&["--unit", "mm", "--ap-max", "0.5 mm"], &rows("10"));
    assert!(code == Some(5) && o.contains("not a measurement"), "{o}");
    let (code, o, _) = run(&["--unit", "mm", "--ap-max", "0.5 mm"], &rows("10.1"));
    assert_eq!(code, Some(0), "{o}");
}
