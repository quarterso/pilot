//! Round 8, row 158: `pilot arm`. The log is MADE BY THIS TEST (a made-up arm).
//! 101 samples, t = 0.0 to 10.0 s in steps of 0.1 s. The command of the elbow is a path with corners on sample points:
//!   cmd(t) = 0 up to 0, then t/2 up to t = 2, then 1 up to t = 6, then 1 - (t - 6)/2 up to t = 8, then 0.
//!   elbow answer = cmd(t - 0.2), a delay of exactly 2 samples (0 before the start).
//!   wrist command = cmd(t), wrist answer = cmd(t) + 0.02 (an offset and no delay).
//! Worked a second way (python3):
//!   elbow error (answer - command): worst 0.1 (0.10000000000000009), RMS over the 101 samples 0.062140052611933505.
//!   The delay is searched from 0.5 s on (the first 0.5 s are kept back for the search): 96 samples. On them the error as it is
//!   has worst 0.1 and RMS 0.061024243816153394, and with the delay of 0.2 s taken out it is 0 and 0.
//!   elbow settled from 8.5 s: 16 samples, worst 0.
//!   Part 2 s to 6 s only: errors -0.1 at 2.0 s, -0.05 at 2.1 s, then 0: 41 samples, worst 0.1, RMS sqrt(0.0125 / 41) = 0.01746.
//!   wrist error is 0.02 at every sample: worst 0.02, RMS 0.02, delay 0.

use std::process::Command;

use serde_json::Value;

fn run(files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-arm-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("arm").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

fn cmd(x: f64) -> f64 {
    if x <= 0. {
        0.
    } else if x <= 2. {
        x / 2.
    } else if x <= 6. {
        1.
    } else if x <= 8. {
        1. - (x - 6.) / 2.
    } else {
        0.
    }
}

const HEAD: &str = "time,elbow_cmd (rad),elbow_pos (rad),wrist_cmd (rad),wrist_pos (rad)\n";

fn log() -> String {
    let mut s = HEAD.to_string();
    for i in 0..=100 {
        let t = i as f64 / 10.;
        s += &format!("{t},{},{},{},{}\n", cmd(t), cmd(t - 0.2), cmd(t), cmd(t) + 0.02);
    }
    s
}

const ELBOW: [&str; 5] = ["--joint", "elbow", "--command", "elbow_cmd", "--answer"];

fn elbow(extra: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = ["a.csv"].iter().chain(ELBOW.iter()).map(|s| s.to_string()).collect();
    v.push("elbow_pos".into());
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

fn go(file: &str, args: Vec<String>) -> (Option<i32>, String, Value) {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    run(&[("a.csv", file)], &a)
}

fn joint<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["joints"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|x| x["joint"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

#[test]
fn worst_rms_and_the_delay_told_apart_by_hand() {
    let (code, words, j) = go(&log(), elbow(&["--worst-max", "0.2 rad", "--rms-max", "0.07 rad"]));
    assert_eq!(code, Some(0), "{words}");
    let e = joint(&j, "elbow");
    close(&e["worst"], 0.1, 1e-12);
    close(&e["rms"], 0.062140052611933505, 1e-12);
    assert_eq!(e["samples"].as_u64(), Some(101));
    close(&e["delay_s"], 0.2, 1e-9);
    close(&e["as_it_is_same_samples"]["worst"], 0.1, 1e-12);
    close(&e["as_it_is_same_samples"]["rms"], 0.061024243816153394, 1e-12);
    close(&e["left_after_delay"]["worst"], 0., 1e-12);
    close(&e["left_after_delay"]["rms"], 0., 1e-12);
    assert_eq!(e["left_after_delay"]["samples"].as_u64(), Some(96));
    assert!(words.contains("the delay of the answer after the command is 0.2 s"), "{words}");
    close(&check(&j, "elbow worst error")["margin"], 0.1, 1e-12);
}

#[test]
fn exactly_at_a_limit_passes_just_past_it_fails() {
    let (code, words, j) = go(&log(), elbow(&["--worst-max", "0.1 rad"]));
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "elbow worst error")["margin"], 0., 1e-12);
    let (code, _, _) = go(&log(), elbow(&["--worst-max", "0.099 rad"]));
    assert_eq!(code, Some(3));
    // The same 0.1 rad in degrees.
    let (code, words, _) = go(&log(), elbow(&["--worst-max", "5.729577951308232 deg"]));
    assert_eq!(code, Some(0), "{words}");
    let (code, _, _) = go(&log(), elbow(&["--rms-max", "0.0622 rad"]));
    assert_eq!(code, Some(0));
    let (code, words, j) = go(&log(), elbow(&["--rms-max", "0.062 rad"]));
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "elbow RMS error")["margin"], 0.062 - 0.062140052611933505, 1e-9);
}

#[test]
fn the_delay_is_held_against_its_own_limit() {
    let (code, words, j) = go(&log(), elbow(&["--delay-max", "0.25 s"]));
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "elbow delay")["margin"], 0.05, 1e-9);
    let (code, words, _) = go(&log(), elbow(&["--delay-max", "200 ms"]));
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = go(&log(), elbow(&["--delay-max", "0.15 s"]));
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "elbow delay")["margin"], -0.05, 1e-9);
}

#[test]
fn the_settled_part_and_a_part_of_the_record() {
    let (code, words, j) = go(&log(), elbow(&["--settled-from", "8.5 s", "--settled-max", "0.001 rad"]));
    assert_eq!(code, Some(0), "{words}");
    close(&joint(&j, "elbow")["settled_worst"], 0., 1e-12);
    // The wrist is 0.02 off for ever.
    let args: Vec<String> = ["a.csv", "--joint", "wrist", "--command", "wrist_cmd", "--answer", "wrist_pos", "--settled-from", "8.5 s", "--settled-max", "0.01 rad", "--worst-max", "0.02 rad", "--rms-max", "0.02 rad"].iter().map(|s| s.to_string()).collect();
    let (code, words, j) = go(&log(), args);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "wrist settled error")["result"], "FAIL");
    assert_eq!(check(&j, "wrist worst error")["result"], "PASS");
    assert_eq!(check(&j, "wrist RMS error")["result"], "PASS");
    close(&joint(&j, "wrist")["delay_s"], 0., 1e-12);
    // Only 2 s to 6 s.
    let (code, words, j) = go(&log(), elbow(&["--from", "2 s", "--to", "6 s", "--rms-max", "0.0175 rad", "--worst-max", "0.1 rad"]));
    assert_eq!(code, Some(0), "{words}");
    close(&joint(&j, "elbow")["rms"], (0.0125f64 / 41.).sqrt(), 1e-12);
    assert_eq!(joint(&j, "elbow")["samples"].as_u64(), Some(41));
    let (code, _, _) = go(&log(), elbow(&["--from", "2 s", "--to", "6 s", "--rms-max", "0.0174 rad"]));
    assert_eq!(code, Some(3));
}

#[test]
fn things_that_cannot_be_told_are_not_checked() {
    // A command that never moves: no delay can be told, and a limit on it is Not checked.
    let mut still = HEAD.to_string();
    for i in 0..=100 {
        still += &format!("{},0.5,0.51,0,0\n", i as f64 / 10.);
    }
    let (code, words, _) = go(&still, elbow(&["--worst-max", "0.02 rad"]));
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("the delay is not told: the command did not move"), "{words}");
    let (code, words, j) = go(&still, elbow(&["--worst-max", "0.02 rad", "--delay-max", "0.1 s"]));
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "elbow delay")["result"], "Not checked");
    // The command stops at 5 s and the answer goes on: the error after it is not known.
    let mut short = HEAD.to_string();
    for i in 0..=100 {
        let t = i as f64 / 10.;
        let c = if t <= 5. { format!("{}", cmd(t)) } else { String::new() };
        short += &format!("{t},{c},{},0,0\n", cmd(t - 0.2));
    }
    let (code, words, _) = go(&short, elbow(&["--worst-max", "0.2 rad"]));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("the command covers 0 s to 5 s, but the answer is sampled at 5.1 s"), "{words}");
    // A hole in the answer from 4 s to 6 s.
    let mut hole = HEAD.to_string();
    for i in (0..=100).filter(|i| !(41..60).contains(i)) {
        let t = i as f64 / 10.;
        hole += &format!("{t},{},{},0,0\n", cmd(t), cmd(t - 0.2));
    }
    let (code, words, _) = go(&hole, elbow(&["--worst-max", "0.2 rad"]));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap"), "{words}");
    // The part judged begins inside the hole, or ends after the log does.
    for part in [["--from", "5 s"], ["--to", "5 s"], ["--to", "20 s"]] {
        let file = if part[1] == "20 s" { log() } else { hole.clone() };
        let (code, words, j) = go(&file, elbow(&[&["--worst-max", "0.2 rad", "--delay-max", "1 s"][..], &part[..]].concat()));
        assert_eq!(code, Some(5), "{part:?}: {words}");
        for name in ["elbow worst error", "elbow delay"] {
            assert_eq!(check(&j, name)["result"], "Not checked", "{part:?}: {words}");
        }
    }
    // A limit that was beaten stays FAIL with the hole.
    let (code, _, _) = go(&hole, elbow(&["--worst-max", "0.05 rad"]));
    assert_eq!(code, Some(3));
    // Two samples, and a file that ends with no line end.
    let (code, words, _) = go("time,elbow_cmd (rad),elbow_pos (rad)\n0,0,0\n0.1,0.1,0.1\n", elbow(&["--worst-max", "0.2 rad"]));
    assert_eq!(code, Some(5), "{words}");
    let l = log();
    let (code, words, _) = go(l.trim_end(), elbow(&["--worst-max", "0.2 rad"]));
    assert_eq!(code, Some(0), "the cut is in the wrist, not the elbow: {words}");
    let cutelbow = HEAD.replace("elbow_pos (rad),wrist_cmd (rad),wrist_pos (rad)", "wrist_cmd (rad),wrist_pos (rad),elbow_pos (rad)");
    let mut c = cutelbow;
    for i in 0..=100 {
        let t = i as f64 / 10.;
        c += &format!("{t},{},{},{},{}\n", cmd(t), cmd(t) + 0.02, cmd(t), cmd(t - 0.2));
    }
    let (code, words, _) = go(c.trim_end(), elbow(&["--worst-max", "0.2 rad"]));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = log();
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let nan = {
        let mut l: Vec<String> = ok.lines().map(String::from).collect();
        l[4] = "0.3,0.15,0.05,nan,0.17".into();
        l.join("\n") + "\n"
    };
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no joint", ok.clone(), v(&["a.csv", "--command", "elbow_cmd", "--answer", "elbow_pos", "--worst-max", "0.1 rad"])),
        ("no answer", ok.clone(), v(&["a.csv", "--joint", "j", "--command", "elbow_cmd", "--worst-max", "0.1 rad"])),
        ("no command", ok.clone(), v(&["a.csv", "--joint", "j", "--answer", "elbow_pos", "--worst-max", "0.1 rad"])),
        ("no limit", ok.clone(), elbow(&[])),
        ("a limit with no unit", ok.clone(), elbow(&["--worst-max", "0.1"])),
        ("a limit of the wrong kind", ok.clone(), elbow(&["--worst-max", "0.1 N"])),
        ("a limit in metres for an angle", ok.clone(), elbow(&["--worst-max", "0.1 m"])),
        ("a limit of zero", ok.clone(), elbow(&["--worst-max", "0 rad"])),
        ("a negative limit", ok.clone(), elbow(&["--worst-max", "-0.1 rad"])),
        ("settled-from alone", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--settled-from", "8 s"])),
        ("settled-max alone", ok.clone(), elbow(&["--settled-max", "0.1 rad"])),
        ("a delay search of zero", ok.clone(), elbow(&["--delay-max", "0.1 s", "--delay-search", "0 s"])),
        ("a part that ends before it begins", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--from", "5 s", "--to", "2 s"])),
        ("a signal that is not there", ok.clone(), v(&["a.csv", "--joint", "j", "--command", "knee", "--answer", "elbow_pos", "--worst-max", "0.1 rad"])),
        ("a command in rad and an answer in metres", ok.replace("elbow_pos (rad)", "elbow_pos (m)"), elbow(&["--worst-max", "0.1 rad"])),
        ("the unit in the heading and --unit differ", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--unit", "deg"])),
        ("no unit anywhere", ok.replace("elbow_pos (rad)", "elbow_pos"), elbow(&["--worst-max", "0.1 rad"])),
        ("a number that is nan", nan, v(&["a.csv", "--joint", "j", "--command", "wrist_cmd", "--answer", "wrist_pos", "--worst-max", "0.1 rad"])),
        ("a decimal comma", ok.replace("0.3,0.15", "0,3,0,15"), elbow(&["--worst-max", "0.1 rad"])),
        ("the same joint twice", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--joint", "elbow"])),
        ("the same limit twice", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--worst-max", "0.2 rad"])),
        ("an unknown flag", ok.clone(), elbow(&["--worst-max", "0.1 rad", "--wrong"])),
        ("an empty file", String::new(), elbow(&["--worst-max", "0.1 rad"])),
        ("a file that is not there", ok.clone(), v(&["gone.csv", "--joint", "j", "--command", "elbow_cmd", "--answer", "elbow_pos", "--worst-max", "0.1 rad"])),
    ];
    for (name, file, args) in cases {
        let (code, words, _) = go(&file, args);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}

// ---------- a ROS bag

fn put(f: &[(&str, &[u8])]) -> Vec<u8> {
    let b: Vec<u8> = f.iter().flat_map(|(k, v)| [&((k.len() + 1 + v.len()) as u32).to_le_bytes()[..], k.as_bytes(), b"=", v].concat()).collect();
    [&(b.len() as u32).to_le_bytes()[..], &b].concat()
}

fn rec(f: &[(&str, &[u8])], d: &[u8]) -> Vec<u8> {
    [put(f), (d.len() as u32).to_le_bytes().to_vec(), d.to_vec()].concat()
}

const JOINT_STATE: &str = "std_msgs/Header header\nstring[] name\nfloat64[] position\nfloat64[] velocity\nfloat64[] effort\n================================================================================\nMSG: std_msgs/Header\nuint32 seq\ntime stamp\nstring frame_id\n";

/// A sensor_msgs/JointState as ROS 1 writes it: the names, the positions, no speeds and no efforts.
fn state(names: &[&str], at: &[f64]) -> Vec<u8> {
    let mut b = vec![0; 16];
    b.extend((names.len() as u32).to_le_bytes());
    for n in names {
        b.extend((n.len() as u32).to_le_bytes());
        b.extend(n.as_bytes());
    }
    b.extend((at.len() as u32).to_le_bytes());
    at.iter().for_each(|v| b.extend(v.to_le_bytes()));
    b.extend([0; 8]);
    b
}

/// A ROS 1 bag of one chunk with the topics /arm/command and /joint_states, 101 messages each, 0.1 s apart. The answers of `log()`:
/// the elbow is 0.2 s late, the wrist is 0.02 off. `turned` writes every second message of /joint_states with the wrist first.
fn bag(turned: bool) -> Vec<u8> {
    let (zero, one) = (0u32.to_le_bytes(), 1u32.to_le_bytes());
    let conn = |id: &[u8; 4], topic: &[u8]| {
        let c = put(&[("topic", topic), ("type", b"sensor_msgs/JointState"), ("md5sum", b"0123456789abcdef0123456789abcdef"), ("message_definition", JOINT_STATE.as_bytes())]);
        rec(&[("op", &[7]), ("conn", id), ("topic", topic)], &c[4..])
    };
    let conns = [conn(&zero, b"/arm/command"), conn(&one, b"/joint_states")].concat();
    let mut inside = conns.clone();
    for i in 0..=100u32 {
        let t = f64::from(i) / 10.;
        let time = [(1 + i / 10).to_le_bytes(), ((i % 10) * 100_000_000).to_le_bytes()].concat();
        let (elbow, wrist) = (cmd(t - 0.2), cmd(t) + 0.02);
        inside.extend(rec(&[("op", &[2]), ("conn", &zero), ("time", &time)], &state(&["elbow", "wrist"], &[cmd(t), cmd(t)])));
        let s = if turned && i % 2 == 1 { state(&["wrist", "elbow"], &[wrist, elbow]) } else { state(&["elbow", "wrist"], &[elbow, wrist]) };
        inside.extend(rec(&[("op", &[2]), ("conn", &one), ("time", &time)], &s));
    }
    let magic = b"#ROSBAG V2.0\n".to_vec();
    let chunk = rec(&[("op", &[5]), ("compression", b"none"), ("size", &(inside.len() as u32).to_le_bytes())], &inside);
    let header = |at: u64| rec(&[("op", &[3]), ("index_pos", &at.to_le_bytes()), ("conn_count", &2u32.to_le_bytes()), ("chunk_count", &1u32.to_le_bytes())], &[b' '; 64]);
    let first = (magic.len() + header(0).len()) as u64;
    let info = rec(&[("op", &[6]), ("ver", &1u32.to_le_bytes()), ("chunk_pos", &first.to_le_bytes()), ("start_time", &[0; 8]), ("end_time", &[0; 8]), ("count", &2u32.to_le_bytes())], &[zero, 101u32.to_le_bytes(), one, 101u32.to_le_bytes()].concat());
    [magic, header(first + chunk.len() as u64), chunk, conns, info].concat()
}

fn on_bag(b: &[u8], more: &[&str]) -> (Option<i32>, String) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = std::env::temp_dir().join(format!("pilot-round8-arm-{}-{}.bag", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&f, b).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("arm").arg(&f).args(["--joint", "elbow", "--command", "arm/command.position[0]", "--answer", "joint_states.position[0]", "--unit", "rad"]).args(more).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_ros_bag_is_held_against_the_limits_as_the_table_is() {
    let whole = bag(false);
    let (code, words) = on_bag(&whole, &["--worst-max", "0.1 rad", "--rms-max", "0.063 rad", "--delay-max", "0.2 s"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("0.0621 rad against at most 0.063 rad") && words.contains("(101 samples)"), "{words}");
    let (code, words) = on_bag(&whole, &["--worst-max", "0.09 rad"]);
    assert_eq!(code, Some(3), "{words}");
    // A bag that was cut gives no PASS.
    let (code, words) = on_bag(&whole[..whole.len() * 3 / 4], &["--worst-max", "0.2 rad"]);
    assert_ne!(code, Some(0), "{words}");
}

#[test]
fn a_bag_that_changes_the_order_of_its_joints_is_read_by_their_names() {
    // The elbow is position[0] in one message and position[1] in the next: each number goes to its joint, as named in the first message.
    let (code, words) = on_bag(&bag(true), &["--worst-max", "0.1 rad", "--rms-max", "0.063 rad", "--delay-max", "0.2 s"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("joints of joint_states: [0] elbow, [1] wrist"), "{words}");
    assert!(words.contains("0.0621 rad against at most 0.063 rad") && words.contains("(101 samples)"), "{words}");
}
