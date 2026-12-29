//! Row 27, photos with the position of the aircraft. The JPEGs and the track are MADE BY THIS TEST, from EXIF 2.3: a TIFF block
//! with IFD0, an EXIF list behind it, and values of more than 4 bytes behind that. The answer is read back by a reader of its own.
//! The track: at t seconds latitude 47 + t/10000, longitude -122.5 - t/10000, altitude 100 + t.

mod round9_common;
use round9_common::*;

struct Tiff {
    big: bool,
}

impl Tiff {
    fn w(&self, v: u16) -> [u8; 2] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }

    fn l(&self, v: u32) -> [u8; 4] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }

    fn entry(&self, tag: u16, kind: u16, n: u32, value: [u8; 4]) -> Vec<u8> {
        [&self.w(tag)[..], &self.w(kind), &self.l(n), &value].concat()
    }

    /// A photo of `when`, with a part of a second or none, and with a GPS list of one tag when `gps` names it.
    fn photo(&self, when: &str, part: Option<&str>, gps: Option<u16>) -> Vec<u8> {
        let mut t = if self.big { b"MM".to_vec() } else { b"II".to_vec() };
        t.extend(self.w(42));
        t.extend(self.l(8));
        // IFD0 at 8: the EXIF list, and the GPS list when it is asked for.
        let n = 1 + u16::from(gps.is_some());
        let exif_at = 8 + 2 + 12 * u32::from(n) + 4;
        let m = 1 + u16::from(part.is_some());
        let time_at = exif_at + 2 + 12 * u32::from(m) + 4;
        let gps_at = time_at + 20;
        t.extend(self.w(n));
        t.extend(self.entry(0x8769, 4, 1, self.l(exif_at)));
        if gps.is_some() {
            t.extend(self.entry(0x8825, 4, 1, self.l(gps_at)));
        }
        t.extend(self.l(0));
        t.extend(self.w(m));
        t.extend(self.entry(0x9003, 2, 20, self.l(time_at)));
        if let Some(p) = part {
            let mut v = [0u8; 4];
            v[..p.len()].copy_from_slice(p.as_bytes());
            t.extend(self.entry(0x9291, 2, p.len() as u32 + 1, v));
        }
        t.extend(self.l(0));
        assert_eq!(t.len(), time_at as usize);
        t.extend(when.as_bytes());
        t.push(0);
        if let Some(tag) = gps {
            assert_eq!(t.len(), gps_at as usize);
            t.extend(self.w(1));
            t.extend(self.entry(tag, 1, 4, [2, 3, 0, 0]));
            t.extend(self.l(0));
        }
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1];
        j.extend((t.len() as u16 + 8).to_be_bytes());
        j.extend(b"Exif\0\0");
        j.extend(&t);
        j.extend(PICTURE);
        j
    }
}

/// A comment, the start of the picture and its end.
const PICTURE: &[u8] = &[0xFF, 0xFE, 0, 4, b'h', b'i', 0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9];

/// Latitude, longitude and altitude of a photo, read by the tags of the GPS list.
fn position(j: &[u8]) -> (f64, f64, Option<f64>) {
    let n = usize::from(u16::from_be_bytes([j[4], j[5]]));
    assert_eq!((&j[2..4], &j[6..12], &j[4 + n..]), (&[0xFF, 0xE1][..], &b"Exif\0\0"[..], PICTURE));
    let t = &j[12..4 + n];
    let big = &t[..2] == b"MM";
    let w = |i: usize| { let x = [t[i], t[i + 1]]; if big { u16::from_be_bytes(x) } else { u16::from_le_bytes(x) } };
    let l = |i: usize| { let x = [t[i], t[i + 1], t[i + 2], t[i + 3]]; (if big { u32::from_be_bytes(x) } else { u32::from_le_bytes(x) }) as usize };
    let find = |list: usize, tag: u16| (0..usize::from(w(list))).map(|k| list + 2 + 12 * k).find(|e| w(*e) == tag);
    let gps = l(find(l(4), 0x8825).expect("a GPS list") + 8);
    // The tags of a list have to rise.
    let tags: Vec<u16> = (0..usize::from(w(gps))).map(|k| w(gps + 2 + 12 * k)).collect();
    assert!(tags.windows(2).all(|x| x[0] < x[1]), "{tags:?}");
    let part = |at: usize| l(at) as f64 / l(at + 4) as f64;
    let angle = |tag: u16| {
        let e = find(gps, tag).expect("an angle");
        assert_eq!((w(e + 2), l(e + 4)), (5, 3));
        let at = l(e + 8);
        part(at) + part(at + 8) / 60. + part(at + 16) / 3600.
    };
    let sign = |tag: u16, minus: u8| if t[find(gps, tag).expect("a side") + 8] == minus { -1. } else { 1. };
    let alt = find(gps, 6).map(|e| part(l(e + 8)) * if t[find(gps, 5).expect("above or below") + 8] == 1 { -1. } else { 1. });
    (angle(2) * sign(1, b'S'), angle(4) * sign(3, b'W'), alt)
}

fn log(fix: impl Fn(i32) -> i32) -> String {
    let mut s = String::from("time,lat,lon,alt,fix\n");
    for i in 0..11 {
        let k = f64::from(i) / 1e4;
        s += &format!("{i},{:.7},{:.7},{},{}\n", 47. + k, -122.5 - k, 100 + i, fix(i));
    }
    s
}

#[test]
fn row_27_photos_get_the_position_of_the_aircraft_at_their_moment() {
    let d = folder();
    put(&d, &[("f.csv", log(|_| 3).as_str()), ("photos/notes.txt", "x")]);
    let (intel, motorola) = (Tiff { big: false }, Tiff { big: true });
    let a = intel.photo("2026:12:24 10:00:00", Some("5"), None);
    // The second camera has whole seconds only, and a GPS list with nothing but its version.
    let b = motorola.photo("2026:12:24 10:00:03", None, Some(0));
    std::fs::write(d.join("photos/A.jpg"), &a).unwrap();
    std::fs::write(d.join("photos/B.JPG"), &b).unwrap();
    let ask = |out: &str, more: &[&str]| once(&d, &["geotag"], &[&["f.csv", "photos", "--mark", "A.jpg = 2 s", "--altitude", "sea", "--out", out], more].concat());
    let (code, words, j) = ask("tagged", &[]);
    assert_eq!(code, Some(0), "{words}");
    // B was taken 2.5 s after A, at 4.5 s.
    close(&j["photos"][1]["at_s"], 4.5, 1e-9);
    for (name, t) in [("A.jpg", 2.), ("B.JPG", 4.5)] {
        let (lat, lon, alt) = position(&std::fs::read(d.join("tagged").join(name)).unwrap());
        // 1e-7 of a degree is a centimeter.
        assert!((lat - 47. - t / 1e4).abs() < 1e-7 && (lon + 122.5 + t / 1e4).abs() < 1e-7, "{name}: {lat} {lon}");
        assert!((alt.unwrap() - 100. - t).abs() < 0.006, "{alt:?}");
    }
    // In one second it flew 11.119 m north and 7.584 m west: 13.46 m, said for the camera without parts of a second.
    assert!(words.contains("off by up to 13.4"), "{words}");
    // The photos themselves did not change, and a folder that is there is not used.
    assert_eq!((std::fs::read(d.join("photos/A.jpg")).unwrap(), std::fs::read(d.join("photos/B.JPG")).unwrap()), (a, b));
    assert_eq!(ask("tagged", &[]).0, Some(2));
    // A second mark that agrees, and one that is 3 s off.
    assert_eq!(ask("two", &["--mark", "B.JPG = 5 s"]).0, Some(0));
    assert_eq!(ask("three", &["--mark", "B.JPG = 7.5 s"]).0, Some(2));
    assert!(!d.join("three").exists());
    let (_, _, j) = once(&d, &["geotag"], &["f.csv", "photos", "--mark", "A.jpg = 2 s", "--altitude", "none", "--out", "flat"]);
    assert!(j["photos"][0]["altitude_m"].is_null());
    assert_eq!(position(&std::fs::read(d.join("flat/A.jpg")).unwrap()).2, None);
}

#[test]
fn a_photo_without_a_sure_place_gets_none() {
    let d = folder();
    let i = Tiff { big: false };
    // No 3D fix from 6 s on.
    put(&d, &[("f.csv", log(|i| if i < 6 { 3 } else { 1 }).as_str()), ("photos/plain.jpg", "")]);
    for (name, when, gps) in [("a.jpg", "2026:12:24 10:00:00", None), ("late.jpg", "2026:12:24 10:01:00", None), ("nofix.jpg", "2026:12:24 10:00:05", None), ("has.jpg", "2026:12:24 10:00:01", Some(2))] {
        std::fs::write(d.join("photos").join(name), i.photo(when, Some("0"), gps)).unwrap();
    }
    let args = ["f.csv", "photos", "--mark", "a.jpg = 2 s", "--altitude", "sea"];
    let (code, words, j) = once(&d, &["geotag"], &[&args[..], &["--out", "o"]].concat());
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["photos"].as_array().unwrap().len(), 1);
    for name in ["late.jpg", "nofix.jpg", "has.jpg", "plain.jpg"] {
        assert_eq!(check(&j, name)["result"], "Not checked", "{words}");
        assert!(!d.join("o").join(name).exists());
    }
    // The altitude of a table has to be explained, and the mark has to be a photo with a time.
    for bad in [&["f.csv", "photos", "--mark", "a.jpg = 2 s", "--out", "p"][..], &["f.csv", "photos", "--altitude", "sea", "--out", "p"], &["f.csv", "photos", "--mark", "plain.jpg = 2 s", "--altitude", "sea", "--out", "p"], &["f.csv", "photos", "--mark", "a.jpg = 2", "--altitude", "sea", "--out", "p"]] {
        assert_eq!(once(&d, &["geotag"], bad).0, Some(2), "{bad:?}");
        assert!(!d.join("p").exists());
    }
}

/// Photos at 2 s and 5 s. The fix is blank from 3 s to 8 s, or the latitude at 4 s is 47.0004 in one row and 48 in the next.
#[test]
fn a_blank_fix_or_two_places_at_one_time_is_no_pass() {
    let d = folder();
    let i = Tiff { big: false };
    let clean = log(|_| 3);
    let blank: String = clean.lines().enumerate().map(|(n, l)| if (4..=9).contains(&n) { format!("{},\n", l.strip_suffix(",3").unwrap()) } else { format!("{l}\n") }).collect();
    let two: String = clean.lines().map(|l| if l.starts_with("4,") { format!("{l}\n4,48.0000000,-122.5004000,104,3\n") } else { format!("{l}\n") }).collect();
    // A 3D fix and no fix, both at 4 s.
    let fixes: String = clean.lines().map(|l| if l.starts_with("4,") { format!("{l}\n{},1\n", l.strip_suffix(",3").unwrap()) } else { format!("{l}\n") }).collect();
    put(&d, &[("clean.csv", clean.as_str()), ("blank.csv", blank.as_str()), ("two.csv", two.as_str()), ("fixes.csv", fixes.as_str()), ("photos/notes.txt", "x")]);
    std::fs::write(d.join("photos/a.jpg"), i.photo("2026:12:24 10:00:00", Some("0"), None)).unwrap();
    std::fs::write(d.join("photos/b.jpg"), i.photo("2026:12:24 10:00:03", Some("0"), None)).unwrap();
    let ask = |file: &str, out: &str| once(&d, &["geotag"], &[file, "photos", "--mark", "a.jpg = 2 s", "--altitude", "sea", "--out", out]);
    let (code, words, _) = ask("clean.csv", "o1");
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = ask("blank.csv", "o2");
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "b.jpg")["result"], "Not checked", "{words}");
    assert!(d.join("o2/a.jpg").exists() && !d.join("o2/b.jpg").exists());
    for (file, out) in [("two.csv", "o3"), ("fixes.csv", "o4")] {
        let (code, words, _) = ask(file, out);
        assert_eq!(code, Some(5), "{words}");
        assert!(words.contains("two different numbers at 4 s"), "{words}");
    }
}
