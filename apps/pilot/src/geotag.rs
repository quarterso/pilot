//! `pilot geotag LOG PHOTOS` (row 27): the position of the aircraft written into copies of the photos of its camera. The time of
//! a photo is that of the camera's own clock, and a photo whose moment in the log is known ties the two clocks together.
//! The format: EXIF 2.3 inside a JPEG, that is a TIFF block with a list of tags (IFD0) that points to a list for the GPS.

use std::path::Path;

use chrono::NaiveDateTime;

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::log::{FlightLog, Series};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot geotag LOG PHOTOS --mark \"IMG_0001.jpg = 34.2 s\" [--mark ...] --out FOLDER [--marks-within 1 s] [--altitude sea|none] [--time COLUMN] [--json]
  writes a copy of every JPEG of the folder PHOTOS into the new folder FOLDER, with latitude, longitude and altitude above sea level from the log. The photos themselves are never changed. --mark: a photo and the second of the log at which it was taken, such as the one of the first trigger; with more marks they have to agree within --marks-within (default 1 s). The time of a photo is DateTimeOriginal of its EXIF data, with its part of a second when the camera writes one.
  A position is read on a straight line between two GPS samples with a 3D fix. A photo is Not checked, and gets no copy, when it has no time, has a position already, or was taken outside the log, in a gap or without a fix. A table with an altitude needs --altitude: sea (above mean sea level) or none.
  exit 0 every photo has its position, 5 some have none or the log is in doubt, 2 bad input";

fn u16at(b: &[u8], i: usize, le: bool) -> Option<u16> {
    let x = [*b.get(i)?, *b.get(i.checked_add(1)?)?];
    Some(if le { u16::from_le_bytes(x) } else { u16::from_be_bytes(x) })
}

fn u32at(b: &[u8], i: usize, le: bool) -> Option<u32> {
    let x = [*b.get(i)?, *b.get(i.checked_add(1)?)?, *b.get(i.checked_add(2)?)?, *b.get(i.checked_add(3)?)?];
    Some(if le { u32::from_le_bytes(x) } else { u32::from_be_bytes(x) })
}

fn p16(v: u16, le: bool) -> [u8; 2] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}

fn p32(v: u32, le: bool) -> [u8; 4] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}

/// Where the EXIF segment of a JPEG begins (its marker) and ends.
fn segment(j: &[u8]) -> Result<(usize, usize), String> {
    if !j.starts_with(&[0xFF, 0xD8]) {
        return Err("it is not a JPEG".into());
    }
    let mut i = 2;
    while i + 4 <= j.len() {
        if j[i] != 0xFF {
            return Err("the JPEG is damaged".into());
        }
        match j[i + 1] {
            0xFF => {
                i += 1;
                continue;
            }
            // The picture itself begins, or the file ends.
            0xDA | 0xD9 => break,
            _ => {}
        }
        let n = usize::from(u16::from_be_bytes([j[i + 2], j[i + 3]]));
        let end = i + 2 + n;
        if n < 2 || end > j.len() {
            return Err("the JPEG is damaged or cut".into());
        }
        if j[i + 1] == 0xE1 && j[i + 4..end].starts_with(b"Exif\0\0") {
            return Ok((i, end));
        }
        i = end;
    }
    Err("it has no EXIF data, so its time is not known".into())
}

/// The entries of a list of tags, 12 bytes each, and where the next list is.
fn entries(t: &[u8], at: usize, le: bool) -> Option<(Vec<[u8; 12]>, u32)> {
    let n = usize::from(u16at(t, at, le)?);
    let from = at.checked_add(2)?;
    let rows = (0..n).map(|k| t.get(from + 12 * k..from + 12 * k + 12)?.try_into().ok()).collect::<Option<Vec<[u8; 12]>>>()?;
    Some((rows, u32at(t, from + 12 * n, le)?))
}

fn tag(e: &[u8; 12], le: bool) -> u16 {
    u16at(e, 0, le).unwrap_or(0)
}

/// The text of an entry.
fn text(t: &[u8], e: &[u8; 12], le: bool) -> Option<String> {
    let n = u32at(e, 4, le)? as usize;
    if u16at(e, 2, le)? != 2 || n > 1000 {
        return None;
    }
    let raw = if n <= 4 { e.get(8..8 + n)? } else { let at = u32at(e, 8, le)? as usize; t.get(at..at.checked_add(n)?)? };
    Some(String::from_utf8_lossy(raw).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
}

struct Photo {
    name: String,
    bytes: Vec<u8>,
    /// Its EXIF segment.
    seg: (usize, usize),
    le: bool,
    when: NaiveDateTime,
    /// The part of a second, when the camera writes it.
    part: Option<f64>,
}

fn open(name: &str, bytes: Vec<u8>) -> Result<Photo, String> {
    let seg = segment(&bytes)?;
    let bad = || "its EXIF data is damaged".to_string();
    let t = &bytes[seg.0 + 10..seg.1];
    let le = match t.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Err(bad()),
    };
    if u16at(t, 2, le) != Some(42) {
        return Err(bad());
    }
    let (first, _) = entries(t, u32at(t, 4, le).ok_or_else(bad)? as usize, le).ok_or_else(bad)?;
    if let Some(g) = first.iter().find(|e| tag(e, le) == 0x8825) {
        let (gps, _) = entries(t, u32at(g, 8, le).ok_or_else(bad)? as usize, le).ok_or_else(bad)?;
        // Some cameras write a list with nothing but its version.
        if gps.iter().any(|e| [2, 4].contains(&tag(e, le))) {
            return Err("it has a position already".into());
        }
    }
    let none = || "its EXIF data has no time (DateTimeOriginal)".to_string();
    let more = first.iter().find(|e| tag(e, le) == 0x8769).ok_or_else(none)?;
    let (exif, _) = entries(t, u32at(more, 8, le).ok_or_else(bad)? as usize, le).ok_or_else(bad)?;
    let get = |k: u16| exif.iter().find(|e| tag(e, le) == k).and_then(|e| text(t, e, le));
    let when = NaiveDateTime::parse_from_str(&get(0x9003).ok_or_else(none)?, "%Y:%m:%d %H:%M:%S").map_err(|_| none())?;
    let part = get(0x9291).filter(|s| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit())).and_then(|s| format!("0.{s}").parse::<f64>().ok());
    Ok(Photo { name: name.into(), seg, le, when, part, bytes })
}

impl Photo {
    /// Seconds on the camera's clock after another moment on it.
    fn after(&self, zero: NaiveDateTime) -> f64 {
        (self.when - zero).num_seconds() as f64 + self.part.unwrap_or(0.)
    }

    /// The photo with a position. Every byte that was there stays: the list of tags is written once more behind the old
    /// data, with the pointer to the new list in it.
    fn with(&self, lat: f64, lon: f64, alt: Option<f64>) -> Result<Vec<u8>, String> {
        let le = self.le;
        let bad = || "its EXIF data is damaged".to_string();
        let mut t = self.bytes[self.seg.0 + 10..self.seg.1].to_vec();
        let (mut first, next) = entries(&t, u32at(&t, 4, le).ok_or_else(bad)? as usize, le).ok_or_else(bad)?;
        first.retain(|e| tag(e, le) != 0x8825);
        if t.len() % 2 == 1 {
            t.push(0);
        }
        let at = t.len();
        let gps_at = at + 2 + 12 * (first.len() + 1) + 4;
        let entry = |tag: u16, kind: u16, n: u32, value: [u8; 4]| -> [u8; 12] {
            let mut e = [0; 12];
            e[..2].copy_from_slice(&p16(tag, le));
            e[2..4].copy_from_slice(&p16(kind, le));
            e[4..8].copy_from_slice(&p32(n, le));
            e[8..].copy_from_slice(&value);
            e
        };
        let pointer = entry(0x8825, 4, 1, p32(gps_at as u32, le));
        let place = first.iter().position(|e| tag(e, le) > 0x8825).unwrap_or(first.len());
        first.insert(place, pointer);
        t[4..8].copy_from_slice(&p32(at as u32, le));
        t.extend(p16(first.len() as u16, le));
        first.iter().for_each(|e| t.extend(e));
        t.extend(p32(next, le));

        let count = if alt.is_some() { 8 } else { 6 };
        let data_at = gps_at + 2 + 12 * count + 4;
        let mut data: Vec<u8> = vec![];
        let mut put = |v: &[u32]| -> [u8; 4] {
            let here = (data_at + data.len()) as u32;
            v.iter().for_each(|x| data.extend(p32(*x, le)));
            p32(here, le)
        };
        // Degrees, minutes and seconds, the seconds in ten thousandths: 3 mm.
        let angle = |x: f64| -> [u32; 6] {
            let all = (x.abs() * 3600. * 1e4).round() as u64;
            [(all / 36_000_000) as u32, 1, (all / 600_000 % 60) as u32, 1, (all % 600_000) as u32, 10_000]
        };
        let mut list = vec![
            entry(0, 1, 4, [2, 3, 0, 0]),
            entry(1, 2, 2, [if lat < 0. { b'S' } else { b'N' }, 0, 0, 0]),
            entry(2, 5, 3, put(&angle(lat))),
            entry(3, 2, 2, [if lon < 0. { b'W' } else { b'E' }, 0, 0, 0]),
            entry(4, 5, 3, put(&angle(lon))),
        ];
        if let Some(h) = alt {
            list.push(entry(5, 1, 1, [u8::from(h < 0.), 0, 0, 0]));
            list.push(entry(6, 5, 1, put(&[(h.abs() * 100.).round() as u32, 100])));
        }
        let datum = (data_at + data.len()) as u32;
        data.extend(b"WGS-84\0\0");
        list.push(entry(18, 2, 7, p32(datum, le)));
        t.extend(p16(list.len() as u16, le));
        list.iter().for_each(|e| t.extend(e));
        t.extend([0; 4]);
        t.extend(&data);

        let n = u16::try_from(t.len() + 8).map_err(|_| "its EXIF data has no room for a position".to_string())?;
        let mut out = self.bytes[..self.seg.0].to_vec();
        out.extend([0xFF, 0xE1]);
        out.extend(n.to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(&t);
        out.extend(&self.bytes[self.seg.1..]);
        Ok(out)
    }
}

/// The signals of the position: latitude and longitude in degrees, altitude above sea level in metres, and the kind of fix.
pub(crate) struct Track {
    pub lat: Series,
    pub lon: Series,
    pub alt: Option<Series>,
    pub fix: Option<Series>,
}

pub(crate) fn track(log: &FlightLog, altitude: Option<&str>) -> Result<Track, String> {
    let scaled = |s: &Series, by: f64| Series { t: s.t.clone(), v: s.v.iter().map(|v| v * by).collect() };
    let any = |names: &[&str]| names.iter().find_map(|n| log.signals.iter().find(|(k, s)| k.eq_ignore_ascii_case(n) && !s.v.is_empty())).map(|(_, s)| s.clone());
    // PX4: degrees and metres in newer logs, 1e-7 degree and millimetres in older ones.
    for topic in ["vehicle_gps_position", "sensor_gps"] {
        let g = |f: &str| log.signals.get(&format!("{topic}.{f}")).filter(|s| !s.v.is_empty());
        let fix = g("fix_type").cloned();
        if let Some((a, b)) = g("latitude_deg").zip(g("longitude_deg")) {
            return Ok(Track { lat: a.clone(), lon: b.clone(), alt: g("altitude_msl_m").cloned(), fix });
        }
        if let Some((a, b)) = g("lat").zip(g("lon")) {
            return Ok(Track { lat: scaled(a, 1e-7), lon: scaled(b, 1e-7), alt: g("alt").map(|s| scaled(s, 1e-3)), fix });
        }
    }
    let lat = any(&["GPS.Lat", "lat", "latitude", "gps_lat"]).ok_or("the log has no latitude (GPS.Lat, vehicle_gps_position, or a column lat)")?;
    let lon = any(&["GPS.Lng", "lon", "lng", "longitude", "gps_lon"]).ok_or("the log has no longitude (GPS.Lng, vehicle_gps_position, or a column lon)")?;
    let alt = any(&["GPS.Alt", "alt", "altitude", "gps_alt"]);
    if log.stack.is_empty() && alt.is_some() && altitude.is_none() {
        return Err("the table has an altitude, and what it counts from is not known. Say --altitude sea (above mean sea level) or --altitude none".into());
    }
    Ok(Track { lat, lon, alt, fix: any(&["GPS.Status", "fix", "fix_type", "gps_fix"]) })
}

impl Track {
    pub fn at(&self, t: f64) -> Result<(f64, f64, Option<f64>), String> {
        let gap = usable::step_allowed(&self.lat);
        if let Some(f) = &self.fix {
            // A column that is blank around the moment says nothing about it.
            if usable::at(f, t, usable::step_allowed(f), None).is_none() {
                return Err(format!("the log does not say whether the GPS had a fix at {} s", num(t)));
            }
            // The fix on both sides of the moment has to be a 3D one.
            let i = f.t.partition_point(|x| *x < t);
            let near = [f.v.get(i), if f.t.get(i) == Some(&t) { f.v.get(i) } else { i.checked_sub(1).and_then(|k| f.v.get(k)) }];
            if near.iter().any(|v| !v.is_some_and(|v| *v >= 3.)) {
                return Err(format!("the GPS had no 3D fix at {} s", num(t)));
            }
        }
        let get = |s: &Series, half: Option<f64>| usable::at(s, t, gap, half);
        let (Some(lat), Some(lon)) = (get(&self.lat, None), get(&self.lon, Some(180.))) else {
            return Err(format!("the log has no position at {} s", num(t)));
        };
        if lat == 0. && lon == 0. || lat.abs() > 90. || lon.abs() > 180. {
            return Err(format!("the position at {} s is not one on the earth", num(t)));
        }
        let alt = match &self.alt {
            Some(a) => Some(get(a, None).filter(|h| h.abs() < 1e5).ok_or_else(|| format!("the log has no altitude at {} s", num(t)))?),
            None => None,
        };
        Ok((lat, lon, alt))
    }
}

/// Whether a signal is one that `track` reads the place or the fix from.
pub(crate) fn of_place(name: &str, altitude: bool) -> bool {
    let (topic, field) = name.rsplit_once('.').unwrap_or(("", name));
    let level = ["lat", "latitude", "gps_lat", "latitude_deg", "lng", "lon", "longitude", "gps_lon", "longitude_deg"];
    let height = ["alt", "altitude", "gps_alt", "altitude_msl_m"];
    let is = |all: &[&str], x: &str| all.iter().any(|n| n.eq_ignore_ascii_case(x));
    let fix = ["fix", "fix_type", "gps_fix"];
    name.eq_ignore_ascii_case("GPS.Status") || is(&["", "GPS", "vehicle_gps_position", "sensor_gps"], topic) && (is(&level, field) || is(&fix, field) || altitude && is(&height, field))
}

/// Where the log has two places, or two kinds of fix, at one time: only the first was read, and it can be the wrong one.
pub(crate) fn two_places(log: &FlightLog, altitude: bool) -> Vec<String> {
    log.twice.keys().filter(|k| of_place(k, altitude)).filter_map(|k| usable::doubled(log, k)).collect()
}

/// Metres between two places on a sphere of 6371008.8 m.
fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p, q) = (a.0.to_radians(), b.0.to_radians());
    let h = ((q - p) / 2.).sin().powi(2) + p.cos() * q.cos() * ((b.1 - a.1).to_radians() / 2.).sin().powi(2);
    2. * 6_371_008.8 * h.sqrt().min(1.).asin()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mark", "--out", "--marks-within", "--altitude", "--time"], &["--json"])?;
    let [file, folder] = a.pos.as_slice() else { return Err("geotag needs a log and a folder of photos".into()) };
    let out = a.one("--out")?.ok_or("--out FOLDER is needed: a new folder for the copies")?;
    let altitude = a.one("--altitude")?;
    if altitude.is_some_and(|m| !["sea", "none"].contains(&m)) {
        return Err("--altitude is sea or none".into());
    }
    let within = a.q("--marks-within", &[Dim::Time])?.map_or(1., |q| q.si);
    if !(within >= 0.) {
        return Err("--marks-within cannot be below 0".into());
    }
    let log = field::open(file, a.one("--time")?)?;
    let mut track = track(&log, altitude).map_err(|e| format!("{file}: {e}"))?;
    if altitude == Some("none") {
        track.alt = None;
    }
    for s in [Some(&track.lat), Some(&track.lon), track.alt.as_ref(), track.fix.as_ref()].into_iter().flatten() {
        if s.t.len() != s.v.len() || s.t.windows(2).any(|w| w[1] <= w[0]) {
            return Err(format!("{file}: the times of the position do not rise"));
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(folder).map_err(|e| format!("{folder}: {e}"))?.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    names.sort();
    let mut photos = vec![];
    let mut left: Vec<(String, String)> = vec![];
    let mut others = 0;
    for n in names {
        if ![".jpg", ".jpeg"].iter().any(|e| n.to_lowercase().ends_with(e)) {
            others += 1;
            continue;
        }
        let bytes = quarter_report::read_file(Path::new(folder).join(&n), crate::LARGEST_FILE).map_err(|e| format!("{n}: {e}"))?;
        match open(&n, bytes) {
            Ok(p) => photos.push(p),
            Err(why) => left.push((n, why)),
        }
    }
    if photos.is_empty() && left.is_empty() {
        return Err(format!("{folder}: there is no JPEG in it"));
    }
    let marks = a.all("--mark");
    if marks.is_empty() {
        return Err("--mark is needed: a photo and its second in the log, such as --mark \"IMG_0001.jpg = 34.2 s\"".into());
    }
    // Seconds of the log less seconds of the camera, for each mark.
    let zero = photos.first().map(|p| p.when);
    let mut shifts = vec![];
    for m in &marks {
        let (name, at) = m.rsplit_once('=').ok_or_else(|| format!("--mark \"{m}\": write PHOTO = 34.2 s"))?;
        let at = field::qty(at, &[Dim::Time], "--mark")?.si;
        let p = photos.iter().find(|p| p.name == name.trim()).ok_or_else(|| match left.iter().find(|l| l.0 == name.trim()) {
            Some(l) => format!("--mark {}: {}", l.0, l.1),
            None => format!("--mark: there is no photo {} in {folder}", name.trim()),
        })?;
        shifts.push(at - zero.map_or(0., |z| p.after(z)));
    }
    let (low, high) = shifts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), s| (l.min(*s), h.max(*s)));
    if field::over(high - low, within) {
        return Err(format!("the marks do not agree: they differ by {} s, and --marks-within allows {} s. Nothing was written", num(high - low), num(within)));
    }
    let shift = shifts.iter().sum::<f64>() / shifts.len() as f64;

    let mut done = vec![];
    // How far the aircraft flew in the second in which a photo without a part of a second was taken.
    let mut loose: Option<f64> = None;
    for p in &photos {
        let t = shift + zero.map_or(0., |z| p.after(z));
        match track.at(t).and_then(|x| Ok((x, p.with(x.0, x.1, x.2)?))) {
            Ok((x, bytes)) => {
                if p.part.is_none() {
                    let far = [track.at(t - 1.), track.at(t + 1.)].iter().flatten().map(|y| apart((x.0, x.1), (y.0, y.1))).fold(0., f64::max);
                    loose = Some(loose.map_or(far, |l: f64| l.max(far)));
                }
                done.push((p.name.clone(), t, x, bytes));
            }
            Err(why) => left.push((p.name.clone(), why)),
        }
    }
    if done.is_empty() {
        return Err(format!("no photo has a position, so nothing was written: {}", left.iter().map(|l| format!("{}: {}", l.0, l.1)).collect::<Vec<_>>().join("; ")));
    }
    // A folder that is there may hold photos of somebody.
    std::fs::create_dir(out).map_err(|e| format!("{out} was not made: {e}"))?;
    for (name, _, _, bytes) in &done {
        let to = Path::new(out).join(name);
        std::fs::File::create_new(&to).and_then(|mut o| std::io::Write::write_all(&mut o, bytes)).map_err(|e| format!("{} was not written: {e}", to.display()))?;
    }
    let mut checks = vec![Check::new("Photos with a position", Res::Pass, format!("{} of {}, written to {out}", done.len(), done.len() + left.len()))];
    checks.extend(left.iter().map(|(n, why)| Check::new(n, Res::Not, format!("no copy was written: {why}"))));
    let read: Vec<&String> = log.signals.keys().filter(|k| of_place(k, track.alt.is_some())).collect();
    checks.extend(usable::doubts_on(&log, &read).into_iter().map(|d| Check::new("Log", Res::Not, d)));
    checks.extend(two_places(&log, track.alt.is_some()).into_iter().map(|d| Check::new("Log", Res::Not, d)));
    if track.fix.is_none() {
        checks.push(Check::new("GPS fix", Res::Not, "the log does not say whether the GPS had a fix"));
    }
    let mut notes = vec![format!("Clocks tied by {} mark(s), which agree within {} s", marks.len(), num(high - low))];
    if let Some(far) = loose {
        notes.push(format!("The camera gives the time of some photos in whole seconds: their position can be off by up to {} m along the track", num(far)));
    }
    if track.alt.is_none() {
        notes.push("No altitude is written".into());
    }
    if others > 0 {
        notes.push(format!("{others} file(s) that are not JPEG were not used"));
    }
    let rows: Vec<_> = done.iter().map(|(n, t, x, _)| json!({"photo": n, "at_s": t, "lat_deg": x.0, "lon_deg": x.1, "altitude_m": x.2})).collect();
    Ok(calc::show("Positions of the photos", &notes, &checks, json!({"photos": rows}), a.has("--json")))
}
