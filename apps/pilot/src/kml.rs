//! `pilot kml LOG OUT.kml` (row 22): the track of a flight log as a KML file for Google Earth and the like.
//!
//! Reads what Pilot already reads: a MAVLink .tlog or an ArduPilot .bin (signals GPS.Lat, GPS.Lng, GPS.Alt in metres above mean
//! sea level, GPS.Status) or a table (CSV) with columns lat, lon (or lng) in degrees, and optionally alt and fix. From a PX4 ULog the topic
//! vehicle_gps_position (or sensor_gps) is read, in the units of newer and of older logs. KML writes LONGITUDE first: "lon,lat,alt". The altitude mode is written into every line and point
//! and in the description. A point is left out, and counted in the description and on screen, when it has no fix (fix type
//! below 2), no or blank position, a position of exactly 0,0 (nobody entered it), a position outside the earth, or (when the
//! altitude is used) no altitude. The track is cut into a line for each run of points that were kept, so no line is drawn
//! across a hole. A log that may be cut says so in the file, in the name of the track and in its description. An existing
//! file is never overwritten unless --overwrite is given, and never the log itself.

use std::io::Write;
use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::log::{read_path, FlightLog, Series};
use crate::usable;

pub const HELP: &str = "pilot kml LOG OUT.kml [--name NAME] [--altitude absolute|relative|none] [--overwrite] [--json]
  LOG: a PX4 .ulg, a MAVLink .tlog, an ArduPilot .bin, or a table with a time column and columns lat and lon (or lng), degrees; alt (meters)
  and fix (fix type, 2 or more is kept) are used when there. Longitude is written first, as KML wants. The altitude mode is
  written in the file: absolute (above mean sea level, the GPS's own altitude, the default for .ulg, .tlog and .bin), relative
  (relativeToGround, meters above the ground) or none (clampToGround, no altitude). A table with an alt column needs --altitude
  said, as its reference is not known. Points with no fix, no position, a position of 0,0 or no altitude are not used, and that is said.
  A log that may be cut is marked as such in the file. OUT must end in .kml and is never written over without --overwrite.
  exit 0 written, 5 written but something could not be checked (a cut or damaged log, two places at one time, or no fix column), 2 nothing written";

fn find<'a>(log: &'a FlightLog, names: &[&str]) -> Option<(&'a str, &'a Series)> {
    names.iter().find_map(|n| log.signals.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(k, s)| (k.as_str(), s)))
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\'' => o += "&apos;",
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut files, mut name, mut alt_mode, mut over, mut json) = (vec![], None, None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--overwrite" => over = true,
            "--name" => name = Some(val()?.clone()),
            "--altitude" => alt_mode = Some(val()?.to_lowercase()),
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ => files.push(a.clone()),
        }
    }
    if files.len() != 2 {
        return Err("want a log and the .kml file to write: pilot kml LOG OUT.kml".into());
    }
    let (inp, out) = (Path::new(&files[0]), Path::new(&files[1]));
    if !out.extension().is_some_and(|e| e.eq_ignore_ascii_case("kml")) {
        return Err(format!("{} must end in .kml", out.display()));
    }
    if let Some(m) = &alt_mode {
        if !["absolute", "relative", "none"].contains(&m.as_str()) {
            return Err("--altitude is absolute, relative or none".into());
        }
    }
    if out.exists() {
        if let (Ok(a), Ok(b)) = (out.canonicalize(), inp.canonicalize()) {
            if a == b {
                return Err(format!("{} is the log itself: it is never written over", out.display()));
            }
        }
        if !over {
            return Err(format!("{} is there already and was not written over. Give another name, or --overwrite to replace it", out.display()));
        }
    }
    let log = read_path(inp, None).map_err(|e| format!("{}: {}", inp.display(), e.message))?;
    // PX4 names the position by topic. Newer logs have degrees and meters, older ones whole numbers: 1e-7 degree and millimeters.
    let px = ["vehicle_gps_position", "sensor_gps"].iter().find_map(|t| {
        let g = |f: &str| log.signals.get(&format!("{t}.{f}"));
        g("latitude_deg").zip(g("longitude_deg")).map(|p| (p, g("altitude_msl_m"), 1., 1., *t)).or_else(|| g("lat").zip(g("lon")).map(|p| (p, g("alt"), 1e-7, 1e-3, *t)))
    });
    let (lat, lon, alt, fix, deg, meter) = if let Some(((la, lo), al, d, m, t)) = px {
        (la, lo, al.map(|s| ("altitude", s)), log.signals.get(&format!("{t}.fix_type")).map(|s| ("fix_type", s)), d, m)
    } else {
        let lat = find(&log, &["GPS.Lat", "lat", "latitude", "gps_lat", "gps_latitude"]).ok_or_else(|| format!("{}: no latitude: looked for GPS.Lat, PX4's vehicle_gps_position or a column lat or latitude", inp.display()))?;
        let lon = find(&log, &["GPS.Lng", "lon", "lng", "longitude", "gps_lon", "gps_lng", "gps_longitude"]).ok_or_else(|| format!("{}: no longitude: looked for GPS.Lng, PX4's vehicle_gps_position or a column lon, lng or longitude", inp.display()))?;
        (lat.1, lon.1, find(&log, &["GPS.Alt", "alt", "altitude", "gps_alt", "gps_altitude"]), find(&log, &["GPS.Status", "fix", "fix_type", "gps_fix", "gps_status"]), 1., 1.)
    };
    let table = log.stack.is_empty();
    // A blank cell is not in its series: the signals are paired by the time of each sample, over every time that any of the
    // position signals has.
    // In a table every column has the same rows, so a row whose position is blank is known by its other columns.
    let mut times: Vec<f64> = lat.t.iter().chain(lon.t.iter()).copied().collect();
    if table {
        times.extend(log.signals.values().flat_map(|s| s.t.iter().copied()));
    }
    times.sort_by(|x, y| x.total_cmp(y));
    times.dedup();
    let n = times.len();
    let get = |s: &Series, t: f64| s.t.binary_search_by(|x| x.total_cmp(&t)).ok().map(|i| s.v[i]);
    // The altitude mode, and whether altitude is used.
    let (mode, use_alt) = match (alt_mode.as_deref(), alt.is_some()) {
        (Some("none"), _) => ("clampToGround", false),
        (Some("absolute"), true) => ("absolute", true),
        (Some("relative"), true) => ("relativeToGround", true),
        (Some(m), false) => return Err(format!("--altitude {m}: the log has no altitude signal. Use --altitude none")),
        (None, false) => ("clampToGround", false),
        (None, true) if table => return Err(format!("{}: the column {} is an altitude, but whether it is above sea level or above the ground is not known. Say --altitude absolute, relative or none", inp.display(), alt.map_or("", |a| a.0))),
        (None, true) => ("absolute", true),
        _ => unreachable!(),
    };
    let mut kept: Vec<Option<(f64, f64, f64)>> = vec![];
    let mut left = std::collections::BTreeMap::<&str, usize>::new();
    for i in 0..n {
        let t = times[i];
        let (la, lo) = (get(lat, t).unwrap_or(f64::NAN) * deg, get(lon, t).unwrap_or(f64::NAN) * deg);
        let al = alt.and_then(|a| get(a.1, t)).unwrap_or(f64::NAN) * meter;
        let why = if fix.is_some_and(|f| !(get(f.1, t).unwrap_or(f64::NAN) >= 2.)) {
            Some("no fix")
        } else if !la.is_finite() || !lo.is_finite() {
            Some("no position")
        } else if la == 0. && lo == 0. {
            Some("position 0,0 (no one entered it)")
        } else if la.abs() > 90. || lo.abs() > 180. {
            Some("position outside the earth")
        } else if use_alt && !al.is_finite() {
            Some("no altitude")
        } else {
            None
        };
        match why {
            Some(w) => {
                *left.entry(w).or_default() += 1;
                kept.push(None);
            }
            None => kept.push(Some((lo, la, if use_alt { al } else { 0. }))),
        }
    }
    // Rows that are not there at all: a step in time of more than 5 usual ones ends the line.
    let mut steps: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_by(|a, b| a.total_cmp(b));
    let usual = steps.get(steps.len() / 2).copied().unwrap_or(0.);
    let mut line = vec![];
    let mut gaps = 0;
    for i in 0..n {
        if i > 0 && times[i] - times[i - 1] > 5. * usual {
            gaps += 1;
            line.push(None);
        }
        line.push(kept[i]);
    }
    let total = kept.iter().flatten().count();
    if total == 0 {
        return Err(format!("{}: none of the {n} points can be written ({})", inp.display(), left.iter().map(|(k, v)| format!("{v} with {k}")).collect::<Vec<_>>().join(", ")));
    }
    let title = name.unwrap_or_else(|| inp.file_stem().map_or("flight".into(), |s| s.to_string_lossy().into_owned()));
    let doubt = log.cut.as_ref().map(|c| c.why.clone()).or_else(|| log.unread.map(|_| "the end of the file could not be read".to_string()));
    // Only the first of two places at one time was read, and it can be the wrong one. Damaged bytes can have held places.
    let used = |s: &Series| std::ptr::eq(s, lat) || std::ptr::eq(s, lon) || use_alt && alt.is_some_and(|a| std::ptr::eq(s, a.1)) || fix.is_some_and(|x| std::ptr::eq(s, x.1));
    let mut wrong: Vec<String> = log.twice.keys().filter(|k| log.signals.get(k.as_str()).is_some_and(used)).filter_map(|k| usable::doubled(&log, k)).collect();
    if log.torn > 0 {
        wrong.push(format!("{} damaged bytes", log.torn));
    }
    let wrong = (!wrong.is_empty()).then(|| wrong.join("; "));
    let mut about = format!("Track of {} from {} of {n} points.", inp.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned()), total);
    about += &format!(" Coordinates are longitude,latitude{} in degrees{}. Altitude mode: {mode}{}.", if use_alt { ",altitude" } else { "" }, if use_alt { " and meters" } else { "" }, match mode { "absolute" => " (meters above mean sea level)", "relativeToGround" => " (meters above the ground)", _ => " (no altitude is written; the line lies on the ground)" });
    if left.is_empty() {
        about += " No point was dropped.";
    } else {
        about += &format!(" Points not used: {}. A line is drawn for each run of points that were kept, never across a hole.", left.iter().map(|(k, v)| format!("{v} with {k}")).collect::<Vec<_>>().join(", "));
    }
    if gaps > 0 {
        about += &format!(" The log has no sample for more than 5 times its usual step in {gaps} place(s); no line is drawn across them.");
    }
    if fix.is_none() {
        about += " This log has no fix signal: the points were not checked for a fix.";
    }
    if let Some(d) = &doubt {
        about += &format!(" THIS LOG MAY BE CUT: {d}. The end of the flight may be missing.");
    }
    if let Some(w) = &wrong {
        about += &format!(" A PART OF THIS TRACK MAY BE WRONG: {w}.");
    }
    let c = |p: &(f64, f64, f64)| if use_alt { format!("{:.7},{:.7},{:.2}", p.0, p.1, p.2) } else { format!("{:.7},{:.7}", p.0, p.1) };
    let mut k = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n");
    k += &format!("<name>{}</name>\n<description>{}</description>\n", esc(&title), esc(&about));
    k += &format!("<Placemark>\n<name>{}{}</name>\n<description>{}</description>\n<MultiGeometry>\n", esc(&title), if doubt.is_some() { " (log may be cut)" } else { "" }, esc(&about));
    let mut runs = 0;
    let mut i = 0;
    while i < line.len() {
        if line[i].is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < line.len() && line[j].is_some() {
            j += 1;
        }
        let pts: Vec<String> = line[i..j].iter().flatten().map(c).collect();
        if pts.len() == 1 {
            k += &format!("<Point><altitudeMode>{mode}</altitudeMode><coordinates>{}</coordinates></Point>\n", pts[0]);
        } else {
            k += &format!("<LineString><tessellate>1</tessellate><altitudeMode>{mode}</altitudeMode><coordinates>{}</coordinates></LineString>\n", pts.join(" "));
        }
        runs += 1;
        i = j;
    }
    k += "</MultiGeometry>\n</Placemark>\n</Document>\n</kml>\n";
    let mut f = if over { std::fs::File::create(out) } else { std::fs::File::create_new(out) }.map_err(|e| format!("{} was not written: {e}", out.display()))?;
    f.write_all(k.as_bytes()).map_err(|e| format!("{} was not written: {e}", out.display()))?;
    let mut notes = vec![about.clone()];
    notes.push(format!("{total} points in {runs} line(s) or point(s) written to {}", out.display()));
    let check = if let Some(d) = &doubt {
        Check::new("KML", Res::Not, format!("written, but the log may be cut ({d}); the file says so"))
    } else if let Some(w) = &wrong {
        Check::new("KML", Res::Not, format!("written, but a part of the track may be wrong ({w}); the file says so"))
    } else if fix.is_none() {
        Check::new("KML", Res::Not, "written, but the log has no fix signal, so no point was checked for a fix; the file says so")
    } else {
        Check::new("KML", Res::Pass, format!("written to {}", out.display()))
    };
    let extra = serde_json::json!({"written": out.display().to_string(), "points": total, "of": n, "runs": runs, "left_out": left, "gaps": gaps, "altitude_mode": mode, "cut": doubt, "doubt": wrong, "fix_checked": fix.is_some()});
    Ok(calc::show("Flight track to KML", &notes, &[check], extra, json))
}
