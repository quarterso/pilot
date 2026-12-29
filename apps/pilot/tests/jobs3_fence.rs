//! Row 105, geofence and rally points. The mission and the areas are MADE BY THIS TEST and their places are made up. The
//! leg from item 2 (51.005, -0.995) to item 3 (51.008, -0.992) passes through (51.0065, -0.9935).

mod round9_common;
use round9_common::*;

const AREA: &str = "51.0,-1.0 51.0,-0.99 51.01,-0.99 51.01,-1.0";

fn mission(third: &str) -> String {
    format!("QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t51.002\t-0.998\t0\t1\n1\t0\t3\t22\t0\t0\t0\t0\t51.002\t-0.998\t30\t1\n2\t0\t3\t16\t0\t0\t0\t0\t51.005\t-0.995\t30\t1\n3\t0\t3\t16\t0\t0\t0\t0\t{third}\t-0.992\t30\t1\n4\t0\t3\t20\t0\t0\t0\t0\t0\t0\t0\t1\n")
}

fn go(third: &str, more: &[&str]) -> (Option<i32>, String, std::path::PathBuf) {
    let d = folder();
    put(&d, &[("m.waypoints", mission(third).as_str())]);
    let (code, words, _) = once(&d, &["mission", "fence"], &[&["m.waypoints", "f.plan", "--polygon", AREA][..], more].concat());
    (code, words, d)
}

#[test]
fn a_mission_inside_its_fence_gets_it_written() {
    let (code, words, d) = go("51.008", &["--rally", "51.003,-0.997 30 m"]);
    assert_eq!(code, Some(0), "{words}");
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("f.plan")).unwrap()).unwrap();
    assert_eq!(doc["geoFence"]["polygons"][0]["inclusion"], true);
    assert_eq!(doc["geoFence"]["polygons"][0]["polygon"], serde_json::json!([[51.0, -1.0], [51.0, -0.99], [51.01, -0.99], [51.01, -1.0]]));
    assert_eq!(doc["rallyPoints"]["points"], serde_json::json!([[51.003, -0.997, 30.0]]));
    assert_eq!(doc["mission"]["items"].as_array().unwrap().len(), 4);
    // The new plan has a fence: it is not changed again.
    assert_eq!(once(&d, &["mission", "fence"], &["f.plan", "g.plan", "--polygon", AREA]).0, Some(2));
}

#[test]
fn a_spline_or_a_loiter_is_not_passed_as_straight_lines() {
    for command in ["17", "18", "19", "31", "82"] {
        let d = folder();
        let curved = mission("51.008").replace("3\t0\t3\t16\t", &format!("3\t0\t3\t{command}\t"));
        put(&d, &[("m.waypoints", curved.as_str())]);
        let (code, words, _) = once(&d, &["mission", "fence"], &["m.waypoints", "f.plan", "--polygon", AREA]);
        assert_eq!(code, Some(5), "{command}: {words}");
    }
}

#[test]
fn what_leaves_the_area_fails_and_nothing_is_written() {
    for (third, more) in [("51.012", vec![]), ("51.008", vec!["--keep-out", "51.006,-0.994 51.006,-0.993 51.007,-0.993 51.007,-0.994"]), ("51.008", vec!["--rally", "51.02,-0.997 30 m"])] {
        let (code, words, d) = go(third, &more);
        assert_eq!(code, Some(3), "{words}");
        assert!(!d.join("f.plan").exists(), "{words}");
    }
    assert_eq!(go("51.008", &["--keep-out", "51.0,-1.0 51.01,-0.99 51.0,-0.99 51.01,-1.0"]).0, Some(2));
    assert_eq!(go("51.008", &["--rally", "51.003,-0.997"]).0, Some(2));
    assert_eq!(go("51.008", &["--alt-max", "100 m"]).0, Some(2));
}
