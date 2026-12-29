//! Row 85, parts to OBJ. The design is the sample rocket. Expected numbers are worked with python3 from the file: the tube
//! "Body" is 340 mm long, 20.8 mm outside and 19.9 mm inside, drawn with 72 sides, so its volume is
//! 36 sin(5 deg) (20.8^2 - 19.9^2) 340 = 39076.38 mm3. The nose is 120 mm and its shoulder 25 mm more.

mod round9_common;
use round9_common::*;

#[test]
fn each_part_is_written_closed_and_with_its_size() {
    let design = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")).unwrap();
    let d = folder();
    put(&d, &[("r.ork", design.as_str())]);
    let (code, words, j) = once(&d, &["obj"], &["r.ork", "--out", "parts"]);
    assert_eq!(code, Some(0), "{words}");
    let parts = j["parts"].as_array().unwrap();
    let of = |name: &str| parts.iter().find(|p| p["part"] == name).unwrap_or_else(|| panic!("no {name} in {j}"));
    assert!(parts.iter().all(|p| p["closed"] == true && p["part"] != "Parachute"), "{j}");
    close(&of("Nose")["size_mm"][0], 145., 0.01);
    close(&of("Nose")["size_mm"][1], 41.6, 0.01);
    close(&of("Body")["size_mm"][0], 340., 0.01);
    close(&of("Body")["volume_mm3"], 39076.38, 1.);
    // The file holds what the answer says: every edge is used once each way, and the volume is the same.
    let text = std::fs::read_to_string(d.join("parts").join(of("Body")["file"].as_str().unwrap())).unwrap();
    let mut points: Vec<[f64; 3]> = vec![];
    let mut edges = std::collections::HashMap::new();
    let mut six = 0.;
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.first() {
            Some(&"v") => points.push([w[1].parse().unwrap(), w[2].parse().unwrap(), w[3].parse().unwrap()]),
            Some(&"f") => {
                let f: Vec<usize> = w[1..].iter().map(|i| i.parse::<usize>().unwrap() - 1).collect();
                for k in 0..3 {
                    *edges.entry((f[k], f[(k + 1) % 3])).or_insert(0) += 1;
                }
                let (a, b, c) = (points[f[0]], points[f[1]], points[f[2]]);
                six += a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
            }
            _ => {}
        }
    }
    assert!(!edges.is_empty() && edges.iter().all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1)));
    assert!((six / 6. - 39076.38).abs() < 1., "{}", six / 6.);
    // A wall of 0.5 mm ends 20.3 mm from the axis, outside the shoulder of 19.9 mm: the two do not touch.
    let thin = design.replace("<thickness>0.0016</thickness>", "<thickness>0.0005</thickness>");
    put(&d, &[("thin.ork", thin.as_str())]);
    let (code, words, _) = once(&d, &["obj"], &["thin.ork", "--out", "thin"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("separate piece"), "{words}");
    // A folder that is there is not written into.
    assert_eq!(once(&d, &["obj"], &["r.ork", "--out", "parts"]).0, Some(2));
    put(&d, &[("cut.ork", &design[..design.len() / 2])]);
    assert_eq!(once(&d, &["obj"], &["cut.ork", "--out", "other"]).0, Some(2));
    assert!(!d.join("other").exists());
}
