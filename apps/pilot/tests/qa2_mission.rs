//! Second hostile review of `pilot mission`, 24 December 2026. Every mission is MADE BY THIS TEST, at made-up places.

mod round9_common;
use round9_common::*;
use serde_json::{json, Value};

const CMD: &[&str] = &["mission"];

fn plan(home: bool, altitude: Value) -> String {
    let item = |id: i64, command: i64, lat: f64, alt: Value| json!({"type": "SimpleItem", "command": command, "frame": 3, "autoContinue": true, "doJumpId": id, "params": [0, 0, 0, 0, lat, 20.0, alt]});
    let mut mission = json!({"items": [item(1, 22, 10.0, json!(30.0)), item(2, 16, 10.001, altitude), item(3, 21, 10.0, json!(0.0))], "version": 2});
    if home {
        mission["plannedHomePosition"] = json!([10.0, 20.0, 100.0]);
    }
    json!({"fileType": "Plan", "version": 1, "groundStation": "made up", "mission": mission, "geoFence": {"circles": [], "polygons": [], "version": 2}, "rallyPoints": {"points": [], "version": 2}}).to_string()
}

fn wpl(items: &[(i64, &str, f64, f64, f64)]) -> String {
    let mut s = String::from("QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t10.001\t20.001\t0\t1\n");
    for (i, (command, two, lat, lon, alt)) in items.iter().enumerate() {
        s += &format!("{}\t0\t3\t{command}\t{two}\t0\t0\t{lat}\t{lon}\t{alt}\t1\n", i + 1);
    }
    s
}

/// A waypoint with an empty altitude was written as 0 m above the home, and read back "the same".
#[test]
fn an_empty_altitude_is_not_written_or_judged_as_0_m() {
    let d = folder();
    put(&d, &[("m.plan", &plan(true, Value::Null)), ("ok.plan", &plan(true, json!(50.0)))]);
    let (code, words, _) = once(&d, CMD, &["convert", "m.plan", "m.waypoints"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("item 2 has no altitude") && !d.join("m.waypoints").exists(), "{words}");
    assert_eq!(once(&d, CMD, &["convert", "ok.plan", "ok.waypoints"]).0, Some(0));
    let limit = ["--alt-frame", "relative", "--alt-max", "120 m"];
    let (code, words, j) = once(&d, CMD, &[&["check", "m.plan"][..], &limit].concat());
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Altitude limits")["result"], "Not checked");
    assert_eq!(once(&d, CMD, &[&["check", "ok.plan"][..], &limit].concat()).0, Some(0));
}

/// Without a home the takeoff stood on line 0, which ArduPilot's ground stations take for the home.
#[test]
fn a_plan_without_a_home_does_not_lose_its_takeoff_in_a_waypoint_file() {
    let d = folder();
    put(&d, &[("m.plan", &plan(false, json!(50.0)))]);
    let (code, words, _) = once(&d, CMD, &["convert", "m.plan", "m.waypoints"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("no home position") && !d.join("m.waypoints").exists(), "{words}");
    // A waypoint file of that kind is Not checked.
    put(&d, &[("h.waypoints", "QGC WPL 110\n0\t1\t3\t22\t0\t0\t0\t0\t10\t20\t30\t1\n1\t0\t3\t21\t0\t0\t0\t0\t10\t20\t0\t1\n")]);
    let (code, words, _) = once(&d, CMD, &["check", "h.waypoints"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("no home position"), "{words}");
}

/// The area is a U that is open at the top: x (longitude) from 20 to 20.010, y (latitude) from 10 to 10.010, and the notch is
/// from 20.004 to 20.006, down to 10.004. The items go round the notch in the order of the file.
const U: &str = "10,20 10,20.010 10.010,20.010 10.010,20.006 10.004,20.006 10.004,20.004 10.010,20.004 10.010,20";

#[test]
fn a_jump_and_a_return_across_a_notch_of_the_fence_fail() {
    let round = [(22, "0\t0", 10.001, 20.001, 30.), (16, "0\t0", 10.008, 20.002, 50.), (16, "0\t0", 10.001, 20.005, 50.), (16, "0\t0", 10.008, 20.008, 50.)];
    let ask = |more: &[(i64, &str, f64, f64, f64)]| {
        let all: Vec<_> = round.iter().chain(more).copied().collect();
        run(CMD, &[("m.waypoints", &wpl(&all))], &["check", "m.waypoints", "--fence", U])
    };
    // Back round the notch and down: inside.
    let back = [(16, "0\t0", 10.001, 20.005, 50.), (21, "0\t0", 10.001, 20.001, 0.)];
    let (code, words, _) = ask(&back);
    assert_eq!(code, Some(0), "{words}");
    // The jump leads from item 4 straight to item 2, over the notch.
    let jump = [(177, "2\t1", 0., 0., 0.), back[0], back[1]];
    let (code, words, j) = ask(&jump);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "Geofence")["result"], "FAIL");
    assert!(words.contains("the jump at item 5 to item 2 crosses the fence"), "{words}");
    // The return from item 4 (10.008, 20.008) to the home (10.001, 20.001) is at 10.005 where it meets 20.005, in the notch.
    let (code, words, _) = ask(&[(20, "0\t0", 0., 0., 0.)]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("the return at item 5 to the home crosses the fence"), "{words}");
}

/// A line that leaves the area through two of its corners crosses no edge, so it passed.
#[test]
fn a_line_through_two_corners_is_outside_between_them() {
    // Along latitude 10.010, from the corner at 20.004 to the one at 20.006: over the open top of the notch.
    let m = wpl(&[(22, "0\t0", 10.001, 20.001, 30.), (16, "0\t0", 10.010, 20.004, 50.), (16, "0\t0", 10.010, 20.006, 50.), (16, "0\t0", 10.002, 20.008, 50.), (21, "0\t0", 10.002, 20.001, 0.)]);
    let (code, words, _) = run(CMD, &[("m.waypoints", &m)], &["check", "m.waypoints", "--fence", U]);
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("the line from item 2 to item 3 crosses the fence"), "{words}");
    // A fence whose edges cross each other is no area.
    assert_eq!(run(CMD, &[("m.waypoints", &m)], &["check", "m.waypoints", "--fence", "10,20 10.01,20.01 10,20.01 10.01,20"]).0, Some(2));
}

#[test]
fn a_loiter_before_the_takeoff_and_a_waypoint_after_the_landing_do_not_pass() {
    let (up, down) = ((22, "0\t0", 10.001, 20.001, 30.), (21, "0\t0", 10.001, 20.001, 0.));
    let ask = |items: &[(i64, &str, f64, f64, f64)]| run(CMD, &[("m.waypoints", &wpl(items))], &["check", "m.waypoints"]);
    assert_eq!(ask(&[up, (82, "0\t0", 10.002, 20.001, 50.), down]).0, Some(0));
    for command in [17, 18, 19, 31, 82] {
        let (code, words, _) = ask(&[(command, "0\t0", 10.002, 20.001, 50.), up, down]);
        assert_eq!(code, Some(3), "{command}: {words}");
        assert!(words.contains("comes before the takeoff"), "{words}");
    }
    let (code, words, j) = ask(&[up, down, (16, "0\t0", 10.002, 20.001, 50.)]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Takeoff and landing")["result"], "Not checked");
}
