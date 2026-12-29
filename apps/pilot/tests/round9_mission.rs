//! Round 9, row 109: `pilot mission`. Every mission is MADE BY THIS TEST, at made-up coordinates (latitude 10, longitude 20, in the
//! sea). Mission M1 is a waypoint file: home 10, 20 (100 m above the sea); 1 takeoff 30 m (frame 3, above the home) at the home;
//! 2 waypoint 10.001, 20 at 50 m; 3 waypoint 10.001, 20.002 at 60 m; 4 waypoint 10, 20.002 at 50 m; 5 land at 10, 20.
//! Legs worked a second way (python3, haversine on 6371008.8 m): home to 1: 0 m; 1 to 2: 111.19508023 m; 2 to 3: 219.01088018 m;
//! 3 to 4: 111.19508023 m; 4 to 5: 219.01155422 m. Longest 219.01155422 m, shortest 0 m.

mod round9_common;
use round9_common::*;
use serde_json::{json, Value};

const CMD: &[&str] = &["mission"];

fn item(n: usize, frame: i32, cmd: i32, p: [&str; 4], lat: &str, lon: &str, alt: &str) -> String {
    format!("{n}\t0\t{frame}\t{cmd}\t{}\t{}\t{}\t{}\t{lat}\t{lon}\t{alt}\t1", p[0], p[1], p[2], p[3])
}

const Z: [&str; 4] = ["0", "0", "0", "0"];
const HOME: &str = "0\t1\t0\t16\t0\t0\t0\t0\t10\t20\t100\t1";

fn wpl(lines: &[String]) -> String {
    format!("QGC WPL 110\n{}\n{}\n", HOME, lines.join("\n"))
}

fn m1_lines() -> Vec<String> {
    vec![item(1, 3, 22, Z, "10", "20", "30"), item(2, 3, 16, Z, "10.001", "20", "50"), item(3, 3, 16, Z, "10.001", "20.002", "60"), item(4, 3, 16, Z, "10", "20.002", "50"), item(5, 3, 21, Z, "10", "20", "0")]
}

fn m1() -> String {
    wpl(&m1_lines())
}

fn check_file(file: &str, extra: &[&str]) -> (Option<i32>, String, Value) {
    let mut a = vec!["check", "m.waypoints"];
    a.extend_from_slice(extra);
    run(CMD, &[("m.waypoints", file)], &a)
}

fn result<'a>(j: &'a Value, name: &str) -> &'a str {
    check(j, name)["result"].as_str().unwrap()
}

#[test]
fn a_good_mission_by_hand_with_each_limit_at_its_edge() {
    let (code, words, j) = check_file(&m1(), &["--alt-frame", "relative", "--alt-min", "20 m", "--alt-max", "65 m", "--leg-max", "220 m", "--fence", "9.9995,19.9995 9.9995,20.0025 10.0015,20.0025 10.0015,19.9995"]);
    assert_eq!(code, Some(0), "{words}");
    for n in ["Takeoff and landing", "Jumps", "Altitude frames", "Altitude limits", "Leg lengths", "Geofence"] {
        assert_eq!(result(&j, n), "PASS", "{n}: {words}");
    }
    // The closest to a limit is the 60 m of item 3 against 65 m (5 m to spare); the land item is not held to the minimum.
    close(&check(&j, "Altitude limits")["margin"], 5., 1e-9);
    close(&check(&j, "Leg lengths")["margin"], 220. - 219.01155422, 1e-6);
    assert!(words.contains("QGC") || words.contains("waypoint file"), "{words}");
    // Exactly on the limit passes, a hair past it fails.
    let alt = |max: &str| check_file(&m1(), &["--alt-frame", "relative", "--alt-max", max]);
    let (code, words, j) = alt("60 m");
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Altitude limits")["margin"], 0., 1e-9);
    assert_eq!(alt("59.99 m").0, Some(3));
    let min = |v: &str| check_file(&m1(), &["--alt-frame", "relative", "--alt-min", v]).0;
    assert_eq!(min("30 m"), Some(0));
    assert_eq!(min("30.01 m"), Some(3));
    // Feet are feet.
    assert_eq!(check_file(&m1(), &["--alt-frame", "relative", "--alt-max", "196.9 ft"]).0, Some(0));
    assert_eq!(check_file(&m1(), &["--alt-frame", "relative", "--alt-max", "196.8 ft"]).0, Some(3));
    let leg = |v: &str| check_file(&m1(), &["--leg-max", v]).0;
    assert_eq!(leg("219.0115542211 m"), Some(0));
    assert_eq!(leg("219.0 m"), Some(3));
    // The climb above the home and a landing under the last point are 0 m over the ground by their nature: they are not held to the shortest leg.
    let (code, words, j) = check_file(&m1(), &["--leg-min", "50 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Leg lengths")["value"], 111.195, 0.01);
    assert_eq!(check_file(&m1(), &["--leg-min", "112 m"]).0, Some(3));
    let mut over = m1_lines();
    over[4] = item(5, 3, 21, Z, "10", "20.002", "0");
    assert_eq!(check_file(&wpl(&over), &["--leg-min", "50 m"]).0, Some(0));
    // Two flight points at one place are a fault of the plan.
    let mut twice = m1_lines();
    twice[2] = item(3, 3, 16, Z, "10.001", "20", "60");
    let (code, words, j) = check_file(&wpl(&twice), &["--leg-min", "50 m"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Leg lengths")["value"], 0., 1e-9);
    assert!(words.contains("item 2 to item 3"), "{words}");
    // Only a takeoff and a landing: no leg to hold to a minimum.
    assert_eq!(check_file(&wpl(&[item(1, 3, 22, Z, "10", "20", "30"), item(2, 3, 21, Z, "10", "20", "0")]), &["--leg-min", "50 m"]).0, Some(5));
}

#[test]
fn a_fence_with_a_point_on_its_edge_a_point_outside_and_a_line_that_leaves() {
    // The top edge is at latitude 10.001: items 2 and 3 are on it, the right edge at 20.002 holds items 3 and 4.
    let on_edge = "9.999,19.999 10.001,19.999 10.001,20.002 9.999,20.002";
    let (code, words, _) = check_file(&m1(), &["--fence", on_edge]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, _) = check_file(&m1(), &["--fence", "9.999,19.999 10.00099,19.999 10.00099,20.002 9.999,20.002"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("item 2 is outside") && words.contains("item 3 is outside"), "{words}");
    // A notch from the top, with its point below the line from item 2 to item 3: both ends inside, the line crosses.
    let notch = "9.999,19.999 10.002,19.999 10.002,20.0008 10.0005,20.001 10.002,20.0012 10.002,20.003 9.999,20.003";
    let (code, words, _) = check_file(&m1(), &["--fence", notch]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("the line from item 2 to item 3 crosses the fence"), "{words}");
    // Not a fence: two corners, a pair that is not a pair.
    for bad in ["10,20 10,21", "10,20 10;21 11,21", "10,20 10,21 91,21"] {
        assert_eq!(check_file(&m1(), &["--fence", bad]).0, Some(2), "{bad}");
    }
}

#[test]
fn a_spline_or_a_loiter_inside_a_fence_is_not_checked() {
    let fence = "9.999,19.999 10.002,19.999 10.002,20.003 9.999,20.003";
    for command in [17, 18, 19, 31, 82] {
        let mut lines = m1_lines();
        lines[2] = item(3, 3, command, Z, "10.001", "20.002", "60");
        let (code, words, j) = check_file(&wpl(&lines), &["--fence", fence]);
        assert_eq!((code, result(&j, "Geofence")), (Some(5), "Not checked"), "{command}: {words}");
    }
}

#[test]
fn takeoff_landing_and_the_order_of_the_items() {
    let no_takeoff = vec![item(1, 3, 16, Z, "10.001", "20", "50"), item(2, 3, 16, Z, "10.001", "20.002", "60"), item(3, 3, 16, Z, "10", "20.002", "50"), item(4, 3, 21, Z, "10", "20", "0")];
    let (code, words, j) = check_file(&wpl(&no_takeoff), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(result(&j, "Takeoff and landing"), "FAIL");
    assert!(words.contains("no takeoff"), "{words}");
    // No landing and no return.
    let mut l = m1_lines();
    l.pop();
    let (code, words, _) = check_file(&wpl(&l), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("no landing"), "{words}");
    // A return at the end: whether it lands is not in the file.
    l.push(item(5, 3, 20, Z, "0", "0", "0"));
    let (code, words, j) = check_file(&wpl(&l), &[]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(result(&j, "Takeoff and landing"), "Not checked");
    assert!(words.contains("whether it lands is set in the vehicle"), "{words}");
    // A waypoint before the takeoff.
    let l = vec![item(1, 3, 16, Z, "10.001", "20", "50"), item(2, 3, 22, Z, "10", "20", "30"), item(3, 3, 21, Z, "10", "20", "0")];
    let (code, words, _) = check_file(&wpl(&l), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("comes before the takeoff"), "{words}");
}

#[test]
fn jumps_that_lead_nowhere_or_never_end() {
    let with_jump = |p1: &str, p2: &str| {
        let mut l = m1_lines();
        l.insert(4, item(5, 3, 177, [p1, p2, "0", "0"], "0", "0", "0"));
        l[5] = l[5].replacen("5\t0\t3\t21", "6\t0\t3\t21", 1);
        wpl(&l)
    };
    // To the waypoint on line 2, three times: the flow ends.
    let (code, words, j) = check_file(&with_jump("2", "3"), &[]);
    assert_eq!(code, Some(0), "{words}");
    assert!(check(&j, "Jumps")["detail"].as_str().unwrap().contains("1 jump(s)"), "{words}");
    // To a line that is not there.
    let (code, words, _) = check_file(&with_jump("9", "3"), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("leads nowhere"), "{words}");
    // For ever.
    let (code, words, _) = check_file(&with_jump("2", "-1"), &[]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("never ends"), "{words}");
    // To itself, and a repeat that is not a number.
    assert_eq!(check_file(&with_jump("5", "3"), &[]).0, Some(3));
    assert_eq!(check_file(&with_jump("2", "1.5"), &[]).0, Some(3));
    assert_eq!(check_file(&with_jump("2", "-2"), &[]).0, Some(3));
    // A jump for ever that lies after the landing is never reached: it ends.
    let mut l = m1_lines();
    l.push(item(6, 3, 177, ["2", "-1", "0", "0"], "0", "0", "0"));
    assert_eq!(check_file(&wpl(&l), &[]).0, Some(0));
}

#[test]
fn mixed_frames_unknown_commands_and_a_file_that_may_be_cut() {
    let mixed = m1().replace("3\t0\t3\t16\t0\t0\t0\t0\t10.001\t20.002", "3\t0\t0\t16\t0\t0\t0\t0\t10.001\t20.002");
    // Item 3 is at 60 m above the sea and the home at 100 m: 40 m under the home. Until 24 December 2026 this was a FAIL for the
    // two frames alone.
    let (code, words, j) = check_file(&mixed, &[]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(result(&j, "Altitude frames"), "Not checked");
    assert!(words.contains("item(s) 3 are above sea level in the file, and not higher than the home at 100 m"), "{words}");
    // 160 m above the sea are 60 m above the home. The height of the home is in the file, so the two frames can be compared.
    let (code, words, j) = check_file(&mixed.replace("20.002\t60\t", "20.002\t160\t"), &[]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(result(&j, "Altitude frames"), "PASS");
    assert!(words.contains("2 frames of altitude") && words.contains("above sea level") && words.contains("above the home"), "{words}");
    // A frame that Pilot does not know cannot PASS.
    let odd = m1().replace("\t3\t", "\t6\t");
    let (code, words, j) = check_file(&odd, &["--alt-frame", "relative", "--alt-max", "100 m"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(result(&j, "Altitude frames"), "Not checked");
    assert_eq!(result(&j, "Altitude limits"), "Not checked");
    // An unknown command with no place is kept and said; with a place the checks of places cannot PASS.
    let mut l = m1_lines();
    l.insert(4, item(5, 2, 2000, ["1", "2", "3", "4"], "0", "0", "0"));
    l[5] = l[5].replacen("5\t0\t3\t21", "6\t0\t3\t21", 1);
    let (code, words, j) = check_file(&wpl(&l), &[]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["unknown_commands"][0]["command"], 2000);
    assert!(words.contains("command 2000 is not known to Pilot: kept, and not judged"), "{words}");
    let mut l2 = l.clone();
    l2[4] = item(5, 3, 2000, ["1", "2", "3", "4"], "10.0005", "20", "40");
    let (code, words, _) = check_file(&wpl(&l2), &[]);
    assert_eq!(code, Some(5), "{words}");
    // The file has no line end at its end: the last line may be cut.
    let (code, words, _) = check_file(m1().trim_end(), &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("may be cut"), "{words}");
}

fn plan(items: Vec<Value>, home: Option<[f64; 3]>) -> String {
    let mut mission = json!({"items": items, "version": 2, "cruiseSpeed": 15, "hoverSpeed": 5, "firmwareType": 12, "vehicleType": 2});
    if let Some(h) = home {
        mission["plannedHomePosition"] = json!(h);
    }
    serde_json::to_string_pretty(&json!({"fileType": "Plan", "version": 1, "groundStation": "made up", "mission": mission, "geoFence": {"circles": [], "polygons": [], "version": 2}, "rallyPoints": {"points": [], "version": 2}})).unwrap()
}

fn simple(id: i64, frame: i64, cmd: i64, p: [Value; 4], lat: f64, lon: f64, alt: f64) -> Value {
    json!({"type": "SimpleItem", "command": cmd, "frame": frame, "autoContinue": true, "doJumpId": id, "params": [p[0], p[1], p[2], p[3], lat, lon, alt]})
}

fn z() -> [Value; 4] {
    [json!(0.0), json!(0.0), json!(0.0), json!(0.0)]
}

fn p1() -> String {
    plan(vec![simple(1, 3, 22, z(), 10., 20., 30.), simple(2, 3, 16, z(), 10.001, 20., 50.), simple(3, 3, 16, z(), 10.001, 20.002, 60.), simple(4, 3, 16, z(), 10., 20.002, 50.), simple(5, 3, 21, z(), 10., 20., 0.)], Some([10., 20., 100.]))
}

#[test]
fn a_qgroundcontrol_plan_is_read_like_the_waypoint_file() {
    let (code, words, j) = run(CMD, &[("m.plan", &p1())], &["check", "m.plan", "--alt-frame", "relative", "--alt-max", "60 m", "--leg-max", "219.0115542211 m"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Altitude limits")["margin"], 0., 1e-9);
    assert_eq!(j["format"], "plan");
    // A survey (a complex item) is kept and not read: the checks of places cannot PASS.
    let mut doc: Value = serde_json::from_str(&p1()).unwrap();
    doc["mission"]["items"].as_array_mut().unwrap().insert(2, json!({"type": "ComplexItem", "complexItemType": "survey", "version": 5, "doJumpId": 9}));
    let (code, words, j) = run(CMD, &[("m.plan", &serde_json::to_string(&doc).unwrap())], &["check", "m.plan"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["complex_items"][0], 3);
    // A jump in a plan names the doJumpId of the target.
    let jump = |target: i64| plan(vec![simple(1, 3, 22, z(), 10., 20., 30.), simple(2, 3, 16, z(), 10.001, 20., 50.), simple(3, 3, 177, [json!(target), json!(2.0), json!(0.0), json!(0.0)], 0., 0., 0.), simple(4, 3, 21, z(), 10., 20., 0.)], Some([10., 20., 100.]));
    assert_eq!(run(CMD, &[("m.plan", &jump(2))], &["check", "m.plan"]).0, Some(0));
    let (code, words, _) = run(CMD, &[("m.plan", &jump(7))], &["check", "m.plan"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("leads nowhere"), "{words}");
}

#[test]
fn convert_writes_the_mission_again_in_either_format_and_reads_it_back() {
    // Plan to waypoint file: the text is M1.
    let d = folder();
    put(&d, &[("m.plan", &p1())]);
    let (code, words, j) = once(&d, CMD, &["convert", "m.plan", "m.waypoints"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(std::fs::read_to_string(d.join("m.waypoints")).unwrap(), m1());
    assert_eq!(j["items"], 5);
    // The other way, and back: the waypoint file that comes out is the one that went in.
    let (code, words, _) = once(&d, CMD, &["convert", "m.waypoints", "again.plan"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("a generic vehicle"), "{words}");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(d.join("again.plan")).unwrap()).unwrap();
    assert_eq!(doc["fileType"], "Plan");
    assert_eq!(doc["mission"]["items"].as_array().unwrap().len(), 5);
    assert_eq!(doc["mission"]["plannedHomePosition"], json!([10.0, 20.0, 100.0]));
    assert_eq!(doc["mission"]["items"][2]["params"], json!([0.0, 0.0, 0.0, 0.0, 10.001, 20.002, 60.0]));
    let (code, words, _) = once(&d, CMD, &["convert", "again.plan", "back.wpl"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(std::fs::read_to_string(d.join("back.wpl")).unwrap(), m1());
    let (code, words, _) = once(&d, CMD, &["compare", "m.plan", "back.wpl"]);
    assert_eq!(code, Some(0), "{words}");
    // The same format again: a plan keeps what it has, a complex item too.
    let mut doc: Value = serde_json::from_str(&p1()).unwrap();
    doc["mission"]["items"].as_array_mut().unwrap().insert(1, json!({"type": "ComplexItem", "complexItemType": "survey", "version": 5, "doJumpId": 9, "TransectStyleComplexItem": {"Items": [{"command": 16}]}}));
    put(&d, &[("c.plan", &serde_json::to_string_pretty(&doc).unwrap())]);
    let (code, words, _) = once(&d, CMD, &["convert", "c.plan", "c2.plan"]);
    assert_eq!(code, Some(0), "{words}");
    let out: Value = serde_json::from_str(&std::fs::read_to_string(d.join("c2.plan")).unwrap()).unwrap();
    assert_eq!(out, doc);
    // A complex item does not go into a waypoint file: nothing is written.
    let (code, words, _) = once(&d, CMD, &["convert", "c.plan", "c.waypoints"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(!d.join("c.waypoints").exists(), "a file was written");
    // Never over a file that is there; an ending that says no format.
    assert_eq!(once(&d, CMD, &["convert", "m.plan", "m.waypoints"]).0, Some(2));
    assert_eq!(once(&d, CMD, &["convert", "m.plan", "m.csv"]).0, Some(2));
}

#[test]
fn nothing_is_lost_not_an_unknown_command_not_an_empty_number_and_jumps_follow_their_items() {
    // A plan with an unknown command, a number that is null, and a jump to the id 20 (the second item).
    let p = plan(
        vec![
            simple(10, 3, 22, z(), 10., 20., 30.),
            simple(20, 3, 16, [json!(0.0), json!(2.0), json!(null), json!(0.0)], 10.001, 20., 50.),
            simple(30, 2, 2000, [json!(1.0), json!(2.0), json!(3.0), json!(4.0)], 0., 0., 0.),
            simple(40, 3, 177, [json!(20), json!(2.0), json!(0.0), json!(0.0)], 0., 0., 0.),
            simple(50, 3, 21, z(), 10., 20., 0.),
        ],
        Some([10., 20., 100.]),
    );
    let d = folder();
    put(&d, &[("a.plan", &p)]);
    let (code, words, j) = once(&d, CMD, &["convert", "a.plan", "a.waypoints"]);
    assert_eq!(code, Some(0), "{words}");
    let text = std::fs::read_to_string(d.join("a.waypoints")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[4], "3\t0\t2\t2000\t1\t2\t3\t4\t0\t0\t0\t1", "{text}");
    assert_eq!(lines[3], "2\t0\t3\t16\t0\t2\tnan\t0\t10.001\t20\t50\t1", "{text}");
    assert_eq!(lines[5], "4\t0\t3\t177\t2\t2\t0\t0\t0\t0\t0\t1", "the jump leads to line 2 now: {text}");
    assert_eq!(j["unknown_commands"][0], "item 3 (command 2000)");
    assert!(words.contains("kept, and not known to Pilot: item 3 (command 2000)") && words.contains("nan"), "{words}");
    // It compares as the same mission, though the ids of the jump are other numbers.
    let (code, words, _) = once(&d, CMD, &["compare", "a.plan", "a.waypoints"]);
    assert_eq!(code, Some(0), "{words}");
    // A waypoint file written again from a waypoint file is the same text.
    assert_eq!(once(&d, CMD, &["convert", "a.waypoints", "c.wpl"]).0, Some(0));
    assert_eq!(std::fs::read_to_string(d.join("c.wpl")).unwrap(), text);
    // And back: the null is there again.
    assert_eq!(once(&d, CMD, &["convert", "a.waypoints", "b.plan"]).0, Some(0));
    let b: Value = serde_json::from_str(&std::fs::read_to_string(d.join("b.plan")).unwrap()).unwrap();
    assert_eq!(b["mission"]["items"][1]["params"][2], Value::Null);
}

#[test]
fn compare_names_what_differs() {
    let d = folder();
    let other = m1().replace("10.001\t20.002\t60", "10.001\t20.002\t65").replace("5\t0\t3\t21", "5\t0\t3\t20");
    let mut more = m1_lines();
    more.push(item(6, 3, 16, Z, "10", "20", "5"));
    put(&d, &[("a.waypoints", &m1()), ("b.waypoints", &other), ("c.waypoints", &wpl(&more)), ("same.waypoints", &m1())]);
    let (code, words, j) = once(&d, CMD, &["compare", "a.waypoints", "same.waypoints"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["result"], "same");
    let (code, words, j) = once(&d, CMD, &["compare", "a.waypoints", "b.waypoints"]);
    assert_eq!(code, Some(1), "{words}");
    let diff: Vec<String> = j["differences"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    assert!(diff.iter().any(|x| x.starts_with("item 3: place 10.001, 20.002, 60 against 10.001, 20.002, 65")), "{diff:?}");
    assert!(diff.iter().any(|x| x.starts_with("item 5: command 21 against 20")), "{diff:?}");
    let (code, words, _) = once(&d, CMD, &["compare", "a.waypoints", "c.waypoints"]);
    assert_eq!(code, Some(1), "{words}");
    assert!(words.contains("items: 5 against 6"), "{words}");
    // A change of a tiny size, below 0.000000001, is no difference.
    put(&d, &[("t.waypoints", &m1().replace("10.001\t20\t50", "10.0010000000001\t20\t50"))]);
    assert_eq!(once(&d, CMD, &["compare", "a.waypoints", "t.waypoints"]).0, Some(0));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let good = m1();
    let six = {
        let mut d: Value = serde_json::from_str(&p1()).unwrap();
        d["mission"]["items"][0]["params"].as_array_mut().unwrap().pop();
        serde_json::to_string(&d).unwrap()
    };
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("an empty file", String::new(), vec!["check", "m.waypoints"]),
        ("a first line that is no header", good.replace("QGC WPL 110", "QGC WPL 120"), vec!["check", "m.waypoints"]),
        ("a line with 11 fields", good.replacen("\t1\n", "\n", 1).replacen("0\t1\t0\t16", "0\t1\t0\t16", 1), vec!["check", "m.waypoints"]),
        ("an index that is not the line number", good.replace("\n3\t0\t3\t16", "\n7\t0\t3\t16"), vec!["check", "m.waypoints"]),
        ("a decimal comma", good.replace("10.001\t20\t50", "10,001\t20\t50"), vec!["check", "m.waypoints"]),
        ("a word in a number cell", good.replace("\t30\t1", "\thigh\t1"), vec!["check", "m.waypoints"]),
        ("a latitude of 91", good.replace("10.001\t20\t50", "91\t20\t50"), vec!["check", "m.waypoints"]),
        ("an autocontinue of 2", good.replacen("50\t1", "50\t2", 1), vec!["check", "m.waypoints"]),
        ("a blank line", good.replacen("\n3\t0", "\n\n3\t0", 1), vec!["check", "m.waypoints"]),
        ("a command that is not whole", good.replace("\t21\t", "\t21.5\t"), vec!["check", "m.waypoints"]),
        ("json that is not a plan", "{\"fileType\": \"Other\"}".to_string(), vec!["check", "m.waypoints"]),
        ("a plan that is cut off", p1()[..p1().len() / 2].to_string(), vec!["check", "m.waypoints"]),
        ("a plan with no items", "{\"fileType\": \"Plan\", \"mission\": {}}".to_string(), vec!["check", "m.waypoints"]),
        ("a plan item of no type", p1().replace("SimpleItem", "Odd"), vec!["check", "m.waypoints"]),
        ("a plan item with 6 params", six, vec!["check", "m.waypoints"]),
        ("no file", good.clone(), vec!["check"]),
        ("two files", good.clone(), vec!["check", "m.waypoints", "m.waypoints"]),
        ("no sub-command", good.clone(), vec!["m.waypoints"]),
        ("an unknown sub-command", good.clone(), vec!["inspect", "m.waypoints"]),
        ("a minimum with no frame", good.clone(), vec!["check", "m.waypoints", "--alt-min", "10 m"]),
        ("a frame with no limit", good.clone(), vec!["check", "m.waypoints", "--alt-frame", "relative"]),
        ("a frame that is not one", good.clone(), vec!["check", "m.waypoints", "--alt-frame", "high", "--alt-min", "1 m"]),
        ("a limit with no unit", good.clone(), vec!["check", "m.waypoints", "--leg-max", "100"]),
        ("a limit in seconds", good.clone(), vec!["check", "m.waypoints", "--leg-max", "100 s"]),
        ("an unknown flag", good.clone(), vec!["check", "m.waypoints", "--wrong"]),
        ("convert with one file", good.clone(), vec!["convert", "m.waypoints"]),
        ("compare with one file", good.clone(), vec!["compare", "m.waypoints"]),
        ("a file that is not there", good.clone(), vec!["check", "gone.waypoints"]),
    ];
    refused(CMD, "m.waypoints", cases);
    // A file with no line end is refused for a conversion and a comparison, where nothing can be said of a cut line.
    let cut = m1().trim_end().to_string();
    let (code, words, _) = run(CMD, &[("m.waypoints", &cut)], &["convert", "m.waypoints", "o.plan"]);
    assert_eq!(code, Some(2), "{words}");
    let (code, words, _) = run(CMD, &[("m.waypoints", &cut), ("n.waypoints", &m1())], &["compare", "m.waypoints", "n.waypoints"]);
    assert_eq!(code, Some(2), "{words}");
}
