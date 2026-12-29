//! Round 4, row 22: `pilot kml`. Every position here is MADE UP by this test (nothing is copied from a real log or place).
//!   Table: 8 rows, row i has lat 12.5 + 0.001 i, lon -45 + 0.002 i (west: a negative longitude, so a swap of lon and lat shows),
//!   alt 100 + i metres. Row 3 has fix 1 (no fix), row 5 has the position 0,0, the others fix 3. Kept: rows 0 1 2, 4, 6 7 =
//!   6 points in three runs (a line, a single point, a line); left out: 1 no fix and 1 position 0,0.
//!   First line of the file: "-45.0000000,12.5000000,100.00" (longitude first). Row 4: "-44.9920000,12.5040000,104.00".
//!   Telemetry log: 10 GPS packets, packet i has lat 12.5 + 0.001 i, lon -45 + 0.002 i, alt 100 + i m; fix 3 except packets 3, 4
//!   and 6 (fix 0): runs 0..2, 5, 7..9 = 7 points, 3 left out.

use std::path::{Path, PathBuf};
use std::process::Command;
use xmltree::{Element, XMLNode};

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round4-kml-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn kml(d: &Path, args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("kml").args(args).args(extra).current_dir(d).output().unwrap();
    // The JSON run would find the file there already: it is run with --overwrite, and only the first answer is the real one.
    let w = ask(&[]);
    let words = String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr);
    let j = if w.status.code() == Some(2) { serde_json::Value::Null } else { serde_json::from_slice(&ask(&["--json", "--overwrite"]).stdout).unwrap_or(serde_json::Value::Null) };
    (w.status.code(), words, j)
}

fn all<'a>(e: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    if e.name == name {
        out.push(e);
    }
    for c in &e.children {
        if let XMLNode::Element(x) = c {
            all(x, name, out);
        }
    }
}

/// The coordinates of each LineString or Point of the file, as lists of [lon, lat, alt?] numbers, and the altitude modes.
fn read_back(path: &Path) -> (Vec<(String, Vec<Vec<f64>>)>, Vec<String>, Element) {
    let root = Element::parse(std::fs::read(path).unwrap().as_slice()).expect("the file is well-formed XML");
    let (mut shapes, mut modes) = (vec![], vec![]);
    for kind in ["LineString", "Point"] {
        let mut v = vec![];
        all(&root, kind, &mut v);
        for e in v {
            let c = e.get_child("coordinates").unwrap().get_text().unwrap().to_string();
            shapes.push((kind.to_string(), c.split_whitespace().map(|p| p.split(',').map(|n| n.parse().unwrap()).collect()).collect()));
            modes.push(e.get_child("altitudeMode").unwrap().get_text().unwrap().to_string());
        }
    }
    (shapes, modes, root)
}

fn table() -> String {
    let mut s = String::from("time_s,lat,lon,alt,fix\n");
    for i in 0..8 {
        let (la, lo) = if i == 5 { (0., 0.) } else { (12.5 + 0.001 * i as f64, -45. + 0.002 * i as f64) };
        s += &format!("{},{},{},{},{}\n", i as f64 * 0.5, la, lo, 100 + i, if i == 3 { 1 } else { 3 });
    }
    s
}

fn tlog(cut: bool) -> Vec<u8> {
    use pilot::tlog::write::packet;
    let t0 = 1_765_000_000_000_000u64;
    let mut v = vec![];
    packet(&mut v, t0, false, 1, 1, 0, &[&0u32.to_le_bytes()[..], &[2, 3, 129, 4, 3]].concat());
    for i in 0..10i32 {
        let fix = if matches!(i, 3 | 4 | 6) { 0u8 } else { 3 };
        let mut g = vec![0u8; 30];
        if fix != 0 {
            g[8..12].copy_from_slice(&(125_000_000 + i * 10_000).to_le_bytes());
            g[12..16].copy_from_slice(&(-450_000_000 + i * 20_000).to_le_bytes());
            g[16..20].copy_from_slice(&(100_000 + i * 1000).to_le_bytes());
        }
        g[28] = fix;
        g[29] = 9;
        packet(&mut v, t0 + 10_000 + i as u64 * 100_000, false, 1, 1, 24, &g);
    }
    if cut {
        v.truncate(v.len() - 5);
    }
    v
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-7, "{a} is not {b}");
}

#[test]
fn a_table_is_written_with_longitude_first_and_the_points_without_a_fix_left_out() {
    let d = dir();
    std::fs::write(d.join("t.csv"), table()).unwrap();
    let (code, words, j) = kml(&d, &["t.csv", "t.kml", "--altitude", "absolute"]);
    assert_eq!(code, Some(0), "{words}");
    let (shapes, modes, _) = read_back(&d.join("t.kml"));
    assert_eq!(shapes.len(), 3, "{shapes:?}");
    let line = shapes.iter().find(|s| s.0 == "LineString").unwrap();
    assert_eq!(line.1.len(), 3);
    close(line.1[0][0], -45.);
    close(line.1[0][1], 12.5);
    close(line.1[0][2], 100.);
    let point = shapes.iter().find(|s| s.0 == "Point").unwrap();
    close(point.1[0][0], -44.992);
    close(point.1[0][1], 12.504);
    close(point.1[0][2], 104.);
    assert!(modes.iter().all(|m| m == "absolute"), "{modes:?}");
    // 6 kept: lines 3 + 2 and the point; none of the rows 3 and 5.
    let n: usize = shapes.iter().map(|s| s.1.len()).sum();
    assert_eq!(n, 6);
    assert!(!shapes.iter().flat_map(|s| s.1.iter()).any(|p| (p[1] - 12.503).abs() < 1e-9 || p[1] == 0.), "{shapes:?}");
    assert_eq!(j["points"], 6);
    assert_eq!(j["left_out"]["no fix"], 1);
    assert_eq!(j["left_out"]["position 0,0 (no one entered it)"], 1);
    assert!(words.contains("Points not used: 1 with no fix, 1 with position 0,0"), "{words}");
    let text = std::fs::read_to_string(d.join("t.kml")).unwrap();
    assert!(text.contains("Altitude mode: absolute") && text.contains("longitude,latitude,altitude"), "{text}");
}

#[test]
fn the_altitude_of_a_table_must_be_said_and_none_writes_no_altitude() {
    let d = dir();
    std::fs::write(d.join("t.csv"), table()).unwrap();
    let (code, words, _) = kml(&d, &["t.csv", "t.kml"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("Say --altitude") && !d.join("t.kml").exists(), "{words}");
    let (code, words, _) = kml(&d, &["t.csv", "t.kml", "--altitude", "none"]);
    assert_eq!(code, Some(0), "{words}");
    let (shapes, modes, _) = read_back(&d.join("t.kml"));
    assert!(modes.iter().all(|m| m == "clampToGround") && shapes.iter().all(|s| s.1.iter().all(|p| p.len() == 2)), "{shapes:?} {modes:?}");
    let (_, _, _) = kml(&d, &["t.csv", "r.kml", "--altitude", "relative"]);
    assert!(read_back(&d.join("r.kml")).1.iter().all(|m| m == "relativeToGround"));
}

#[test]
fn a_telemetry_log_is_read_with_its_runs_and_names_are_escaped() {
    let d = dir();
    std::fs::write(d.join("f.tlog"), tlog(false)).unwrap();
    let (code, words, j) = kml(&d, &["f.tlog", "f.kml", "--name", "A & B <\"x\"> 'y'"]);
    assert_eq!(code, Some(0), "{words}");
    let (shapes, modes, root) = read_back(&d.join("f.kml"));
    assert_eq!(shapes.iter().filter(|s| s.0 == "LineString").count(), 2);
    assert_eq!(shapes.iter().filter(|s| s.0 == "Point").count(), 1);
    assert_eq!(shapes.iter().map(|s| s.1.len()).sum::<usize>(), 7);
    let line = shapes.iter().find(|s| s.0 == "LineString").unwrap();
    close(line.1[0][0], -45.);
    close(line.1[0][1], 12.5);
    close(line.1[0][2], 100.);
    close(line.1[1][0], -44.998);
    assert!(modes.iter().all(|m| m == "absolute"));
    assert_eq!(j["left_out"]["no fix"], 3, "{j}");
    // The name was written escaped and reads back as it was typed.
    assert_eq!(root.get_child("Document").unwrap().get_child("name").unwrap().get_text().unwrap(), "A & B <\"x\"> 'y'");
    let raw = std::fs::read_to_string(d.join("f.kml")).unwrap();
    assert!(raw.contains("A &amp; B &lt;&quot;x&quot;&gt; &apos;y&apos;"), "{raw}");
}

#[test]
fn a_cut_log_is_marked_in_the_file_and_not_passed() {
    let d = dir();
    std::fs::write(d.join("c.tlog"), tlog(true)).unwrap();
    let (code, words, _) = kml(&d, &["c.tlog", "c.kml"]);
    assert_eq!(code, Some(5), "{words}");
    let raw = std::fs::read_to_string(d.join("c.kml")).unwrap();
    assert!(raw.contains("THIS LOG MAY BE CUT") && raw.contains("(log may be cut)"), "{raw}");
    assert!(words.contains("Not checked"), "{words}");
    // A table whose last line has no line end.
    let cut = table();
    let cut = cut.trim_end_matches('\n');
    std::fs::write(d.join("t.csv"), cut).unwrap();
    let (code, words, _) = kml(&d, &["t.csv", "t.kml", "--altitude", "absolute"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(std::fs::read_to_string(d.join("t.kml")).unwrap().contains("THIS LOG MAY BE CUT"));
    // The whole log is not marked.
    std::fs::write(d.join("w.tlog"), tlog(false)).unwrap();
    kml(&d, &["w.tlog", "w.kml"]);
    assert!(!std::fs::read_to_string(d.join("w.kml")).unwrap().contains("CUT"));
}

#[test]
fn an_existing_file_is_never_written_over_unasked() {
    let d = dir();
    std::fs::write(d.join("t.csv"), table()).unwrap();
    std::fs::write(d.join("keep.kml"), "mine").unwrap();
    let (code, words, _) = kml(&d, &["t.csv", "keep.kml", "--altitude", "none"]);
    assert_eq!(code, Some(2), "{words}");
    assert_eq!(std::fs::read_to_string(d.join("keep.kml")).unwrap(), "mine");
    assert!(words.contains("--overwrite"), "{words}");
    let (code, _, _) = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["kml", "t.csv", "keep.kml", "--altitude", "none", "--overwrite"]).current_dir(&d).output().map(|o| (o.status.code(), (), ())).unwrap();
    assert_eq!(code, Some(0));
    assert!(std::fs::read_to_string(d.join("keep.kml")).unwrap().starts_with("<?xml"));
    // The log itself, even when it is asked for.
    std::fs::write(d.join("same.kml"), table()).unwrap();
    let (code, words, _) = kml(&d, &["same.kml", "same.kml", "--altitude", "none", "--overwrite"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("the log itself") && std::fs::read_to_string(d.join("same.kml")).unwrap().starts_with("time_s"), "{words}");
}

#[test]
fn what_cannot_be_written_ends_2_and_writes_nothing() {
    let d = dir();
    let bad = |log: &str, text: &str, args: &[&str], said: &str| {
        std::fs::write(d.join("in.csv"), format!("{log}{text}")).unwrap();
        let mut a = vec!["in.csv", "out.kml"];
        a.extend(args);
        let (code, words, _) = kml(&d, &a);
        assert_eq!(code, Some(2), "{log}: {words}");
        assert!(words.contains(said), "{said} not in {words}");
        assert!(!d.join("out.kml").exists());
    };
    bad("time_s,x,y\n", "0,1,2\n1,2,3\n", &[], "no latitude");
    bad("time_s,lat\n", "0,1\n1,2\n", &[], "no longitude");
    // Nothing has a fix: nothing to draw.
    bad("time_s,lat,lon,fix\n", "0,1,2,0\n1,2,3,1\n", &[], "none of the 2 points");
    bad("time_s,lat,lon\n", "0,95,2\n1,2,200\n", &[], "outside the earth");
    bad("time_s,lat,lon\n", "0,1,2\n1,2,3\n", &["--altitude", "relative"], "no altitude signal");
    bad("time_s,lat,lon\n", "0,1,2\n1,2,3\n", &["--altitude", "high"], "absolute, relative or none");
    // No altitude where the others are there: the point is left out, not placed at 0 m.
    bad("time_s,lat,lon,alt\n", "0,1,2,\n1,2,3,\n", &["--altitude", "absolute"], "altitude");
    let (code, words, _) = kml(&d, &["in.csv", "out.txt"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("must end in .kml"));
    // No fix column: written, and said.
    std::fs::write(d.join("nf.csv"), "time_s,lat,lon\n0,1,2\n1,2,3\n").unwrap();
    let (code, words, _) = kml(&d, &["nf.csv", "nf.kml"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(std::fs::read_to_string(d.join("nf.kml")).unwrap().contains("no fix signal"), "{words}");
}

#[test]
fn a_blank_position_is_left_out_and_never_read_as_zero() {
    let d = dir();
    std::fs::write(d.join("b.csv"), "time_s,lat,lon\n0,1,2\n1,,5\n2,3,4\n").unwrap();
    let (code, words, j) = kml(&d, &["b.csv", "b.kml"]);
    assert_eq!(code, Some(5), "{words}");
    let (shapes, _, _) = read_back(&d.join("b.kml"));
    let pts: Vec<Vec<f64>> = shapes.into_iter().flat_map(|s| s.1).collect();
    assert_eq!(pts.len(), 2, "{pts:?}");
    assert!(pts.iter().all(|p| p[0] != 0. || p[1] != 0.));
    assert_eq!(j["left_out"]["no position"], 1, "{j}");
}

/// Rows with a time and no position, and rows that are not there at all: the line stops and starts again, and both are said.
#[test]
fn no_line_is_drawn_across_rows_without_a_position_or_a_step_in_time() {
    let d = dir();
    let row = |t: i32| format!("{t},{:.3},{:.3},3,50\n", 12.5 + 0.001 * t as f64, -45. + 0.002 * t as f64);
    let blank: String = "time,lat,lon,fix,throttle\n".to_string() + &(0..4).map(row).collect::<String>() + "4,,,,50\n" + &(5..9).map(row).collect::<String>();
    std::fs::write(d.join("blank.csv"), blank).unwrap();
    let (code, o, j) = kml(&d, &["blank.csv", "blank.kml"]);
    assert!(code == Some(0) && j["runs"] == 2 && j["points"] == 8 && j["of"] == 9, "{o} {j}");
    let step: String = "time,lat,lon,fix,throttle\n".to_string() + &(0..5).map(row).collect::<String>() + &(20..25).map(row).collect::<String>();
    std::fs::write(d.join("step.csv"), step).unwrap();
    let (code, o, j) = kml(&d, &["step.csv", "step.kml"]);
    assert!(code == Some(0) && j["runs"] == 2 && j["gaps"] == 1 && o.contains("no line is drawn across them"), "{o} {j}");
}

/// PX4 logs, made up: 10 positions, 0.2 s apart, lat -12.5 - 0.001 i, lon 45 + 0.002 i, 100 + i m, no fix at 3. Newer logs hold degrees and meters as
/// doubles; older ones hold whole numbers of 1e-7 degree and of millimeters. Both give the same track: points 0..2 and 4..9.
#[test]
fn px4_logs_of_both_kinds_give_the_same_track() {
    use pilot::ulog::write::{data, header, info_str, msg, subscribe};
    let log = |topic: &str, new: bool, n: i32| {
        let mut v = header(5_000_000);
        let f = if new { "uint64_t timestamp;double latitude_deg;double longitude_deg;double altitude_msl_m;uint8_t fix_type;" } else { "uint64_t timestamp;int32_t lat;int32_t lon;int32_t alt;uint8_t fix_type;" };
        msg(&mut v, b'F', format!("{topic}:{f}").as_bytes());
        info_str(&mut v, "sys_name", "PX4");
        subscribe(&mut v, 0, 1, topic);
        for i in 0..n {
            let mut b = (5_000_000 + 200_000 * i as u64).to_le_bytes().to_vec();
            if new {
                for x in [-12.5 - 0.001 * f64::from(i), 45. + 0.002 * f64::from(i), 100. + f64::from(i)] {
                    b.extend(x.to_le_bytes());
                }
            } else {
                for x in [-125_000_000 - 10_000 * i, 450_000_000 + 20_000 * i, 100_000 + 1000 * i] {
                    b.extend(x.to_le_bytes());
                }
            }
            b.push(if i == 3 { 0 } else { 3 });
            data(&mut v, 1, &b);
        }
        v
    };
    let d = dir();
    for (name, topic, new) in [("a", "vehicle_gps_position", true), ("b", "vehicle_gps_position", false), ("c", "sensor_gps", true)] {
        std::fs::write(d.join(format!("{name}.ulg")), log(topic, new, 10)).unwrap();
        let (code, o, j) = kml(&d, &[&format!("{name}.ulg"), &format!("{name}.kml")]);
        assert!(code == Some(0) && j["points"] == 9 && j["runs"] == 2 && j["altitude_mode"] == "absolute", "{name}: {o} {j}");
        let (shapes, _, _) = read_back(&d.join(format!("{name}.kml")));
        let lines: Vec<&Vec<Vec<f64>>> = shapes.iter().filter(|s| s.1.len() > 1).map(|s| &s.1).collect();
        assert_eq!((lines.len(), lines[0].len(), lines[1].len()), (2, 3, 6), "{name}: {shapes:?}");
        for (k, p) in lines[0].iter().zip(0..3).chain(lines[1].iter().zip(4..10)).map(|(p, i)| (i, p)) {
            let want = [45. + 0.002 * f64::from(k), -12.5 - 0.001 * f64::from(k), 100. + f64::from(k)];
            assert!(p.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{name}: point {k}: {p:?} for {want:?}");
        }
    }
    // Cut inside its last record: the file says so and it is not a clean answer.
    let whole = log("vehicle_gps_position", true, 10);
    std::fs::write(d.join("cut.ulg"), &whole[..whole.len() - 9]).unwrap();
    let (code, o, _) = kml(&d, &["cut.ulg", "cut.kml"]);
    assert!(code == Some(5) && o.contains("MAY BE CUT"), "{code:?} {o}");
}

/// Row 4 is there twice, 0.5 degrees apart, and only the first was drawn: the file was written with PASS.
#[test]
fn two_places_at_one_time_are_said_and_not_passed() {
    let d = dir();
    // The row at 2 s, and right behind it the same time with a different place or a different height.
    let whole = table();
    let row = whole.lines().find(|l| l.starts_with("2,")).unwrap();
    let with = |other: String| whole.replace(row, &format!("{row}\n{other}"));
    std::fs::write(d.join("t.csv"), with("2,13,-44.992,104,3".to_string())).unwrap();
    let (code, words, _) = kml(&d, &["t.csv", "t.kml", "--altitude", "absolute"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 2 s"), "{words}");
    assert!(std::fs::read_to_string(d.join("t.kml")).unwrap().contains("MAY BE WRONG"));
    // Two heights at one time change nothing in a file without heights.
    std::fs::write(d.join("h.csv"), with(row.replace(",104,", ",900,"))).unwrap();
    assert_eq!(kml(&d, &["h.csv", "h.kml", "--altitude", "absolute"]).0, Some(5));
    assert_eq!(kml(&d, &["h.csv", "n.kml", "--altitude", "none"]).0, Some(0));
}
