//! Row 101, a planned mission in simulation. The mission is made up. By hand: 0.001 degrees of latitude are 111.195 m on a
//! sphere of 6371008.8 m. Up 30 m at 3 m/s: 10 s. 222.390 m north at 10 m/s: 22.239 s. A hold of 5 s. Home from 30 m up to 40 m:
//! 3.333 s, 222.390 m back: 22.239 s, 40 m down at 2 m/s: 20 s. Together 82.811 s.

mod round9_common;
use round9_common::*;

fn mission(items: &[&str]) -> String {
    let mut s = String::from("QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t51.0\t-1.0\t80\t1\n");
    items.iter().enumerate().for_each(|(i, x)| s += &format!("{}\t0\t{}\t1\n", i + 1, x.replace(' ', "\t")));
    s
}

const UP: &str = "3 22 0 0 0 0 51.0 -1.0 30";
const NORTH: &str = "3 16 5 0 0 0 51.002 -1.0 30";
const HOME: &str = "3 20 0 0 0 0 0 0 0";
const ASK: [&str; 8] = ["m.waypoints", "--speed", "10 m/s", "--climb", "3 m/s", "--sink", "2 m/s", "--return-height"];

fn fly(m: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["mission", "fly"], &[("m.waypoints", m)], &[&ASK[..], &["40 m"], more].concat())
}

#[test]
fn row_101_a_planned_mission_is_flown_in_simulation() {
    let m = mission(&[UP, NORTH, HOME]);
    let (code, words, j) = fly(&m, &["--max-time", "83 s", "--max-distance", "223 m", "--max-height", "40 m", "--battery", "10 Wh", "--power", "300 W", "--reserve", "30 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["seconds"], 82.811, 0.002);
    close(&j["farthest_m"], 222.390, 0.01);
    close(&j["highest_m"], 40., 1e-9);
    // 300 W for 82.811 s are 6.9009 Wh, and 7 may be used.
    close(&check(&j, "Battery")["value"], 6.9009, 0.001);
    for (more, name) in [(["--max-time", "82 s"], "Flight time"), (["--max-distance", "222 m"], "Distance from the home"), (["--max-height", "39 m"], "Height above the home")] {
        let (code, words, j) = fly(&m, &more);
        assert_eq!(code, Some(3), "{words}");
        assert_eq!(check(&j, name)["result"], "FAIL");
    }
    // 3 m/s from the north: 7 m/s there and 13 m/s back. From the west: sqrt(100 - 9) = 9.5394 m/s both ways.
    let still = 82.811 - 2. * 22.239;
    let (_, _, j) = fly(&m, &["--wind", "3 m/s from 360"]);
    close(&j["seconds"], still + 222.390 / 7. + 222.390 / 13., 0.003);
    let (_, _, j) = fly(&m, &["--wind", "3 m/s from 270"]);
    close(&j["seconds"], still + 2. * 222.390 / 91f64.sqrt(), 0.003);
    let (code, words, _) = fly(&m, &["--wind", "11 m/s from 270"]);
    assert!(code == Some(3) && words.contains("cannot stay over one spot"), "{words}");
    // A change of the climb (kind 2) and of the descent (kind 3) leaves the speed as it is: home from 30 m up to 40 m at 5 m/s
    // takes 2 s and not 3.333, and 40 m down at 4 m/s 10 s and not 20.
    let (code, words, j) = fly(&mission(&[UP, NORTH, "3 178 2 5 0 0 0 0 0", "3 178 3 4 0 0 0 0 0", HOME]), &[]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["seconds"], 82.811 - 1.333 - 10., 0.003);
    // A jump back twice: the leg to the south and the leg to the north are flown three times.
    let (_, words, j) = fly(&mission(&[UP, NORTH, "3 16 0 0 0 0 51.0 -1.0 30", "3 177 2 2 0 0 0 0 0", HOME]), &[]);
    close(&j["way_m"], 6. * 222.390, 0.05);
    assert_eq!(check(&j, "Mission")["result"], "PASS", "{words}");
}

#[test]
fn the_simulated_flight_opens_as_a_log_and_its_fence_is_held() {
    let d = folder();
    put(&d, &[("m.waypoints", &mission(&[UP, NORTH, HOME]))]);
    let ask = |file: &str, more: &[&str]| once(&d, &["mission", "fly"], &[&[file][..], &ASK[1..], &["40 m"], more].concat());
    assert_eq!(ask("m.waypoints", &["--out", "sim.csv"]).0, Some(0));
    // The track of the table is a track for a map, and its highest point is the one of the simulation.
    let (code, words, _) = once(&d, &["kml"], &["sim.csv", "sim.kml", "--altitude", "relative"]);
    assert!(d.join("sim.kml").exists(), "{code:?} {words}");
    let log = pilot::log::read_path(&d.join("sim.csv"), None).unwrap();
    let (_, alt) = pilot::field::find(&log, "alt").unwrap();
    assert!((alt.v.iter().copied().fold(0., f64::max) - 40.).abs() < 1e-9 && alt.v[alt.v.len() - 1] == 0.);
    let (_, lat) = pilot::field::find(&log, "lat").unwrap();
    assert!((lat.v.iter().copied().fold(0., f64::max) - 51.002).abs() < 1e-7);
    // A fence that ends 0.0015 degrees north of the home is left; one that has room is kept.
    for (north, code) in [("51.003", 0), ("51.0015", 3)] {
        let plan = format!("f{code}.plan");
        let area = format!("50.999,-1.001 50.999,-0.999 {north},-0.999 {north},-1.001");
        let text = serde_json::json!({"fileType": "Plan", "version": 1, "groundStation": "test", "mission": {"plannedHomePosition": [51.0, -1.0, 80.0], "items": [
            {"type": "SimpleItem", "command": 22, "frame": 3, "autoContinue": true, "doJumpId": 1, "params": [0, 0, 0, null, 51.0, -1.0, 30]},
            {"type": "SimpleItem", "command": 16, "frame": 0, "autoContinue": true, "doJumpId": 2, "params": [0, 0, 0, null, 51.002, -1.0, 110]},
            {"type": "SimpleItem", "command": 20, "frame": 2, "autoContinue": true, "doJumpId": 3, "params": [0, 0, 0, 0, 0, 0, 0]}]},
            "geoFence": {"version": 2, "circles": [], "polygons": [{"inclusion": true, "version": 1, "polygon": area.split(' ').map(|p| p.split(',').map(|x| x.parse::<f64>().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>()}]}, "rallyPoints": {"points": [], "version": 2}});
        std::fs::write(d.join(&plan), text.to_string()).unwrap();
        let (is, words, j) = ask(&plan, &[]);
        assert_eq!(is, Some(code), "{words}");
        // 110 m above the sea are 30 m above a home at 80 m.
        close(&j["highest_m"], 40., 1e-9);
        assert_eq!(check(&j, "Geofence 1")["result"], if code == 0 { "PASS" } else { "FAIL" });
    }
}

/// A keep-out area of 0.7 m across the way, at 10 m/s: the rows of the simulation are 2 m apart, and it is still found.
#[test]
fn a_small_area_between_two_rows_is_entered() {
    let d = folder();
    for (east, result) in [(0., "FAIL"), (0.001, "PASS")] {
        // 100.5 to 101.2 m north of the home: between the rows at 100 and 102 m.
        let (a, b) = (51. + 100.5 / 111_195.08, 51. + 101.2 / 111_195.08);
        let (w, e) = (-1.0001 + east, -0.9999 + east);
        let plan = serde_json::json!({"fileType": "Plan", "version": 1, "groundStation": "test", "mission": {"plannedHomePosition": [51.0, -1.0, 80.0], "items": [
            {"type": "SimpleItem", "command": 22, "frame": 3, "autoContinue": true, "doJumpId": 1, "params": [0, 0, 0, null, 51.0, -1.0, 30]},
            {"type": "SimpleItem", "command": 16, "frame": 3, "autoContinue": true, "doJumpId": 2, "params": [0, 0, 0, null, 51.002, -1.0, 30]},
            {"type": "SimpleItem", "command": 21, "frame": 3, "autoContinue": true, "doJumpId": 3, "params": [0, 0, 0, 0, 51.002, -1.0, 0]}]},
            "geoFence": {"version": 2, "circles": [], "polygons": [{"inclusion": false, "version": 1, "polygon": [[a, w], [a, e], [b, e], [b, w]]}]}, "rallyPoints": {"points": [], "version": 2}});
        std::fs::write(d.join("k.plan"), plan.to_string()).unwrap();
        let (_, words, j) = once(&d, &["mission", "fly"], &["k.plan", "--speed", "10 m/s", "--climb", "3 m/s", "--sink", "2 m/s"]);
        assert_eq!(check(&j, "Geofence 1")["result"], result, "{words}");
    }
}

#[test]
fn a_mission_that_does_not_end_or_is_not_all_flown_gives_no_pass() {
    for (items, why) in [
        (vec![UP, NORTH], "ends in the air"),
        (vec![UP, "3 17 0 0 0 0 51.002 -1.0 30", HOME], "without an end"),
        (vec![UP, NORTH, "3 177 2 -1 0 0 0 0 0", HOME], "does not end"),
        (vec![NORTH, HOME], "before any takeoff"),
    ] {
        let (code, words, j) = fly(&mission(&items), &["--max-time", "1 h"]);
        assert!(code == Some(3) && words.contains(why), "{why}: {words}");
        assert_ne!(check(&j, "Flight time")["result"], "PASS", "{why}");
    }
    let (code, words, _) = fly(&mission(&[UP, "3 18 2 0 20 0 51.002 -1.0 30", HOME]), &["--max-time", "1 h"]);
    assert!(code == Some(5) && words.contains("18 was not flown"), "{words}");
    // A VTOL is no mission without a takeoff: flown as a plain one, and said.
    let (code, words, _) = fly(&mission(&["3 84 0 0 0 0 51.0 -1.0 30", NORTH, "3 85 0 0 0 0 51.0 -1.0 0"]), &["--max-time", "1 h"]);
    assert!(code == Some(5) && words.contains("VTOL takeoff") && words.contains("VTOL landing"), "{words}");
    // 11 m/s of wind carry it away while it goes straight up, also when every leg is downwind.
    let (code, words, _) = fly(&mission(&[UP, NORTH, "3 21 0 0 0 0 51.002 -1.0 0"]), &["--wind", "11 m/s from 180"]);
    assert!(code == Some(3) && words.contains("cannot stay over one spot"), "{words}");
    let m = mission(&[UP, NORTH, HOME]);
    for more in [&["--wind", "3 m/s"][..], &["--reserve", "20 %"], &["--alt-max", "100 m"], &["--polygon", "1,1 2,2 1,2"], &["--max-time", "10"], &["--home", "here"]] {
        assert_eq!(fly(&m, more).0, Some(2), "{more:?}");
    }
    assert_eq!(run(&["mission", "check"], &[("m.waypoints", &m)], &["m.waypoints", "--speed", "3 m/s"]).0, Some(2));
}

/// The home is at 80 m, so 110 m above sea level are 30 m above it. With a home of 0 m in the file nobody knows its height.
#[test]
fn heights_above_the_sea_need_the_height_of_the_home() {
    let sea = "0 16 0 0 0 0 51.002 -1.0 110";
    let m = mission(&[UP, sea, HOME]);
    let (code, words, _) = fly(&m, &[]);
    assert!(code == Some(0) && words.contains("item 2: 110 m above sea level is 30 m above the home"), "{words}");
    let unknown = |m: &str| m.replace("\t80\t1\n", "\t0\t1\n");
    let (code, words, j) = fly(&unknown(&m), &["--max-time", "1 h"]);
    assert!(code == Some(5) && words.contains("does not state the height of its home"), "{words}");
    assert_eq!(check(&j, "Flight time")["result"], "Not checked", "{words}");
    // A home on the shore, typed, and a mission with heights above the home only.
    let (code, words, _) = fly(&unknown(&m), &["--home", "51.0,-1.0,0"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(fly(&unknown(&mission(&[UP, NORTH, HOME])), &[]).0, Some(0));
}

/// A plan with an empty altitude (null) was flown at 0 m, and what stands behind a landing was left out: both were a PASS.
#[test]
fn what_is_not_in_the_file_or_not_flown_is_no_pass() {
    let plan = |alt: serde_json::Value, more: Vec<serde_json::Value>, home: [f64; 3]| {
        let item = |id: i64, c: i64, p: serde_json::Value| serde_json::json!({"type": "SimpleItem", "command": c, "frame": 3, "autoContinue": true, "doJumpId": id, "params": p});
        let mut items = vec![item(1, 22, serde_json::json!([0, 0, 0, null, 51.0, -1.0, 30])), item(2, 16, serde_json::json!([0, 0, 0, null, 51.002, -1.0, alt])), item(3, 21, serde_json::json!([0, 0, 0, 0, 51.002, -1.0, 0]))];
        items.extend(more);
        serde_json::json!({"fileType": "Plan", "version": 1, "groundStation": "test", "mission": {"plannedHomePosition": home, "items": items}}).to_string()
    };
    let home = [51.0, -1.0, 80.0];
    let ask = |text: String| run(&["mission", "fly"], &[("k.plan", text.as_str())], &["k.plan", "--speed", "10 m/s", "--climb", "3 m/s", "--sink", "2 m/s"]);
    let (code, words, _) = ask(plan(serde_json::json!(30), vec![], home));
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = ask(plan(serde_json::Value::Null, vec![], home));
    assert!(code == Some(5) && words.contains("item 2: it has no altitude"), "{words}");
    // Flown at the 30 m of the takeoff, and not along the ground.
    close(&j["highest_m"], 30., 1e-9);
    let (code, words, _) = ask(plan(serde_json::json!(0), vec![], home));
    assert!(code == Some(5) && words.contains("along the ground"), "{words}");
    let again = serde_json::json!({"type": "SimpleItem", "command": 22, "frame": 3, "autoContinue": true, "doJumpId": 4, "params": [0, 0, 0, null, 51.002, -1.0, 30]});
    let (code, words, _) = ask(plan(serde_json::json!(30), vec![again], home));
    assert!(code == Some(5) && words.contains("item(s) 4 come after the landing at item 3"), "{words}");
    // A home of 0, 0 is none: the flight would begin in the Gulf of Guinea.
    let (code, words, _) = ask(plan(serde_json::json!(30), vec![], [0.; 3]));
    assert!(code == Some(2) && words.contains("no home position"), "{words}");
    // Half the way around the earth: refused before it fills the memory.
    let (code, words, _) = fly(&mission(&[UP, "3 16 0 0 0 0 -51.0 179.0 30", HOME]), &[]);
    assert!(code == Some(3) && words.contains("more than a day"), "{words}");
}
