//! Row 23, a flight played again on a map and in 3D. The log is a table made here: 100 s, first north and then east at 2 m/s, up to 20 m.
//! 0.001 degrees of latitude are 111.195 m on a sphere of 6371008.8 m. No browser runs in this test: what is held here is every
//! frame that the script of the page looks up, and the script itself.

mod round9_common;
use round9_common::*;
use serde_json::Value;

const R: f64 = 6_371_008.8;

/// Where it is at a time: east, north and up in m.
fn truth(t: f64) -> [f64; 3] {
    [2. * (t - 50.).max(0.), 2. * t.min(50.), 20. * (t / 10.).min(1.)]
}

fn log(skip: impl Fn(f64) -> bool) -> String {
    let mut s = String::from("time,lat,lon,alt\n");
    for i in 0..=500 {
        let t = f64::from(i) / 5.;
        let p = truth(t);
        if !skip(t) {
            s += &format!("{t:.1},{:.9},{:.9},{:.3}\n", 51. + (p[1] / R).to_degrees(), -1. + (p[0] / R / 51f64.to_radians().cos()).to_degrees(), 100. + p[2]);
        }
    }
    s
}

fn frames(page: &str) -> Vec<Value> {
    let from = page.find("const D=").unwrap() + "const D=".len();
    let to = from + page[from..].find(";\nconst STEP=").unwrap();
    serde_json::from_str::<Value>(&page[from..to]).unwrap().as_array().unwrap().clone()
}

#[test]
fn row_23_a_flight_is_played_again_on_a_map_with_a_slider() {
    let d = folder();
    put(&d, &[("f.csv", &log(|_| false))]);
    let (code, words, j) = once(&d, &["replay"], &["f.csv", "--out", "f.html"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!((j["frames"].as_u64(), j["without_position"].as_u64()), (Some(1001), Some(0)));
    let page = std::fs::read_to_string(d.join("f.html")).unwrap();
    let all = frames(&page);
    assert_eq!(all.len(), 1001);
    // 100 m by 100 m on a map of 800 x 520 with 30 at each edge: 460 for 100 m, so 4.6 for one, and the middle in the middle.
    for t in [0., 20., 50., 75.5, 100.] {
        let (f, p) = (&all[(t * 10f64).round() as usize], truth(t));
        close(&f[1][0], 400. + (p[0] - 50.) * 4.6, 0.11);
        close(&f[1][1], 260. - (p[1] - 50.) * 4.6, 0.11);
        // The height chart: 20 m are 100 high above 120.
        close(&f[2], 120. - p[2] * 5., 0.11);
        close(&f[0], 30. + 7.4 * t, 0.06);
    }
    assert!(all[755][4].as_str().unwrap().contains("20 m up, 100 m north and 51 m east of the start"), "{}", all[755][4]);
    // The slider has every frame, the script moves the marker to the frame of the slider, and nothing is asked of the internet.
    for x in ["<input id=\"s\" type=\"range\" min=\"0\" max=\"1000\"", "<g id=\"m\">", "addEventListener('input',()=>show(+$('s').value))", "<button id=\"p\">Play</button>", "N up", ">20 m</text>"] {
        assert!(page.contains(x), "{x}");
    }
    assert!(!page.contains("http"), "no picture of a map service");
    // The 3D view has the same moments in m, its middle and lowest height, and moves with the same slider.
    for t in [0., 20., 75.5, 100.] {
        for (k, v) in truth(t).into_iter().enumerate() {
            close(&all[(t * 10f64).round() as usize][5][k], v, 0.06);
        }
    }
    for x in ["<canvas id=\"c\"", "const LOW=0;", "const GRID=20;", "const G=[];", "  now=i;\n  draw();", "line(D.map(d=>d[5])", "'pointermove'", "'wheel'"] {
        assert!(page.contains(x), "{x}");
    }
    assert_eq!(page.matches("<polyline class=\"track\"").count(), 1);
    let (code, words, j) = once(&d, &["replay"], &["f.csv", "--at", "75.5 s"]);
    assert_eq!(code, Some(0), "{words}");
    for (k, v) in [51., 100., 20.].into_iter().enumerate() {
        close(&j["east_north_up_m"][k], v, 0.01);
    }
    assert_eq!(once(&d, &["replay"], &["f.csv", "--out", "f.html"]).0, Some(2), "never over a file");
    // The example flight of a PX4 has no latitude: its local position is taken, and its attitude and modes are told.
    std::fs::write(d.join("a.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
    let (code, words, j) = once(&d, &["replay"], &["a.ulg", "--at", "18 s"]);
    assert!(code != Some(2) && (j["east_north_up_m"][2].as_f64().unwrap() - 18.).abs() < 0.5 && j["roll_pitch_heading_deg"].is_array(), "{words}");
}

/// A GeoJSON file with one road from the start 100 m to the north, a field, a tree, and a road 50 km away.
fn geojson(north: f64) -> String {
    let at = |e: f64, n: f64| format!("[{:.9},{:.9}]", -1. + (e / R / 51f64.to_radians().cos()).to_degrees(), 51. + ((n + north) / R).to_degrees());
    format!(
        "{{\"type\":\"FeatureCollection\",\"features\":[{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{{\"type\":\"LineString\",\"coordinates\":[{},{}]}}}},{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{{\"type\":\"Polygon\",\"coordinates\":[[{},{},{},{}]]}}}},{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{{\"type\":\"Point\",\"coordinates\":{}}}}},{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{{\"type\":\"LineString\",\"coordinates\":[{},{}]}}}}]}}",
        at(0., 0.), at(0., 100.), at(20., 20.), at(60., 20.), at(60., 60.), at(20., 20.), at(5., 5.), at(50_000., 0.), at(50_000., 100.)
    )
}

#[test]
fn the_ground_of_a_map_file_lies_under_the_track() {
    let d = folder();
    put(&d, &[("f.csv", &log(|_| false)), ("m.geojson", &geojson(0.)), ("far.geojson", &geojson(90_000.)), ("bad.geojson", "{\"type\":\"LineString\",\"coordinates\":[[500,1],[2,3]]}"), ("point.geojson", "{\"type\":\"Point\",\"coordinates\":[-1,51]}")]);
    let (code, words, j) = once(&d, &["replay"], &["f.csv", "--ground", "m.geojson", "--out", "g.html"]);
    assert_eq!((code, j["ground_lines"].as_u64()), (Some(0), Some(2)), "the far road and the tree are left out: {words}");
    let page = std::fs::read_to_string(d.join("g.html")).unwrap();
    // The road is the first half of the track: 400 - 50 x 4.6 = 170, from 260 + 230 = 490 up to 30.
    assert!(page.contains("<polyline class=\"ground\" points=\"170.0,490.0 170.0,30.0\"/>"), "{page}");
    let from = page.find("const G=").unwrap() + "const G=".len();
    let ground: Value = serde_json::from_str(&page[from..from + page[from..].find(";\n").unwrap()]).unwrap();
    let field = ground.as_array().unwrap().iter().find(|l| l.as_array().unwrap().len() == 4).unwrap();
    for (p, want) in field.as_array().unwrap().iter().zip([[20., 20.], [60., 20.], [60., 60.], [20., 20.]]) {
        close(&p[0], want[0], 0.06);
        close(&p[1], want[1], 0.06);
    }
    // A map of a different place, one that is damaged, and one without a line.
    for bad in ["far.geojson", "bad.geojson", "point.geojson", "f.csv", "none.geojson"] {
        assert_eq!(once(&d, &["replay"], &["f.csv", "--ground", bad, "--out", "n.html"]).0, Some(2), "{bad}");
    }
    assert!(!d.join("n.html").exists());
}

#[test]
fn a_gap_in_the_position_is_a_gap_on_the_map() {
    let d = folder();
    put(&d, &[("f.csv", &log(|t| t > 30. && t < 40.)), ("no.csv", "time,volt\n0,1\n1,2\n2,3\n")]);
    let (code, words, _) = once(&d, &["replay"], &["f.csv", "--out", "f.html"]);
    assert_eq!(code, Some(5), "{words}");
    let page = std::fs::read_to_string(d.join("f.html")).unwrap();
    let all = frames(&page);
    assert!(all[350][1].is_null() && all[350][2].is_null() && all[350][4].as_str().unwrap().contains("no position"), "{}", all[350]);
    assert!(!all[300][1].is_null() && !all[400][1].is_null());
    assert_eq!(page.matches("<polyline class=\"track\"").count(), 2, "nothing is drawn across the gap");
    assert_eq!(once(&d, &["replay"], &["f.csv", "--at", "35 s"]).0, Some(5));
    for bad in [&["no.csv", "--out", "n.html"][..], &["f.csv", "--at", "200 s"], &["f.csv"], &["f.csv", "--out", "f.txt"]] {
        assert_eq!(once(&d, &["replay"], bad).0, Some(2), "{bad:?}");
    }
    assert!(!d.join("n.html").exists());
}

/// 51.5 degrees stands at 20 s beside the real place, and only the first of the two was read.
#[test]
fn two_places_at_one_time_are_said() {
    let d = folder();
    let whole = log(|_| false);
    let row = whole.lines().find(|l| l.starts_with("20.0,")).unwrap();
    let other = format!("20.0,51.5,{}", row.splitn(3, ',').nth(2).unwrap());
    put(&d, &[("f.csv", &whole.replace(row, &format!("{row}\n{other}")))]);
    let (code, words, _) = once(&d, &["replay"], &["f.csv", "--at", "50 s"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 20 s"), "{words}");
}
