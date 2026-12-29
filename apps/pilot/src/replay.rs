//! `pilot replay LOG --out PAGE.html` (row 23): a flight played again on a map and in 3D, in a page that opens in any browser: the
//! track from above to scale, the same in 3D that you can turn, the height below, and one slider for the time.
//!
//! The ground comes from a GeoJSON file that the person gives (roads, buildings, fields): pictures of the ground come from
//! services on the internet, and the page asks nothing of it. Every place of the marker is worked out here; the script of the
//! page looks up the frame that the slider is at, and turns the 3D view.

use crate::altimeter::UP;
use crate::calc::num;
use crate::day::Day;
use crate::field::{self, Args, Dim};
use crate::flight::{clock, Flight};
use crate::geotag;
use crate::launch;
use crate::sensors::attitude;
use crate::usable;
use quarter_report::Answer;
use serde_json::{json, Value};

pub const HELP: &str = "pilot replay LOG --out PAGE.html [--ground MAP.geojson] [--json]
usage: pilot replay LOG --at 34.2 s [--json]
  writes a page with the track of the flight seen from above, north up and to scale, its height below, and a slider: drag it, use the arrow keys, or press Play, and the aircraft stands where it was, with its height, speed, attitude and mode. Below it is the same flight in 3D: drag it to turn it, and use the wheel to come closer. The aircraft there has its roll, pitch and heading, and a line down to the lowest height of the flight. The page works without the internet and holds the positions of the flight: think before you share it.
  The position comes from the GPS (a 3D fix, where the log tells the fix), or from the local position of a PX4. A position, a height or a speed that the log marks as not valid is left out, and what is valid is shown: a PX4 log without a valid position still has its height, attitude and mode, and the page and the answer say for how many moments something is missing. Heights are above the first position. Where the log has no position the line is broken and the aircraft is not shown; nothing is drawn across a gap.
  --ground: lines of the ground under the track, from a GeoJSON file (longitude and latitude, WGS 84) such as an export of OpenStreetMap: roads, buildings, borders of fields. They are drawn flat, at the lowest height of the flight, since the file has no heights. It needs a log with a GPS position. A map that is somewhere else is refused.
  --at: the same for one moment, in words.
  exit 0 done, 5 done, and a part of the flight has no position, no height or a speed that is not valid, or the log may be cut, 2 bad input";

/// The most frames of a page: at 10 a second that is five minutes, and longer flights have fewer a second.
const MOST: usize = 3000;
const WIDE: f64 = 800.;
const HIGH: f64 = 520.;
const EDGE: f64 = 30.;
/// The height chart.
const LOW: f64 = 140.;

#[derive(Clone)]
struct Frame {
    t: f64,
    /// East and north of the first position, in m.
    at: Option<[f64; 2]>,
    /// Above it, in m.
    up: Option<f64>,
    speed: Option<f64>,
    /// There is no speed because the log marks the one it has as not valid.
    unsure: bool,
    /// Roll, pitch and yaw in degrees.
    lean: Option<[f64; 3]>,
    mode: String,
}

/// Metres east and north of the first position, on a sphere.
fn flat(zero: (f64, f64, f64), lat: f64, lon: f64) -> [f64; 2] {
    const R: f64 = 6_371_008.8;
    [((lon - zero.1 + 540.).rem_euclid(360.) - 180.).to_radians() * R * zero.0.to_radians().cos(), (lat - zero.0).to_radians() * R]
}

/// The lines and the edges of the areas in a GeoJSON file, as east and north from `zero`.
fn ground(file: &str, zero: (f64, f64, f64)) -> Result<Vec<Vec<[f64; 2]>>, String> {
    /// More points than this make the page slow.
    const MOST_POINTS: usize = 200_000;
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let j: Value = serde_json::from_str(&text).map_err(|e| format!("{file} is no GeoJSON: {e}"))?;
    let mut shapes: Vec<&Value> = vec![&j];
    let mut out: Vec<Vec<[f64; 2]>> = vec![];
    let mut points = 0;
    while let Some(s) = shapes.pop() {
        let parts = |k: &str| s[k].as_array().into_iter().flatten();
        // One line, or the list of lines of a shape.
        let rows: Vec<&Value> = match s["type"].as_str() {
            Some("FeatureCollection") => {
                shapes.extend(parts("features"));
                continue;
            }
            Some("GeometryCollection") => {
                shapes.extend(parts("geometries"));
                continue;
            }
            Some("Feature") => {
                if !s["geometry"].is_null() {
                    shapes.push(&s["geometry"]);
                }
                continue;
            }
            Some("LineString") => vec![&s["coordinates"]],
            Some("MultiLineString" | "Polygon") => parts("coordinates").collect(),
            Some("MultiPolygon") => parts("coordinates").filter_map(Value::as_array).flatten().collect(),
            // A point is no line.
            Some("Point" | "MultiPoint") => continue,
            _ => return Err(format!("{file}: it is not GeoJSON with lines or areas")),
        };
        for r in rows {
            let r = r.as_array().ok_or_else(|| format!("{file}: a line has no coordinates"))?;
            points += r.len();
            if points > MOST_POINTS {
                return Err(format!("{file}: it has more than {MOST_POINTS} points. Cut out the place of the flight"));
            }
            let line = r
                .iter()
                .map(|p| match (p[0].as_f64(), p[1].as_f64()) {
                    (Some(lon), Some(lat)) if lon.abs() <= 180. && lat.abs() <= 90. => Ok(flat(zero, lat, lon)),
                    _ => Err(format!("{file}: {p} is no longitude and latitude")),
                })
                .collect::<Result<Vec<[f64; 2]>, String>>()?;
            if line.len() > 1 {
                out.push(line);
            }
        }
    }
    if out.is_empty() { Err(format!("{file}: it has no line and no area")) } else { Ok(out) }
}

/// Where the vehicle was at a time: from the GPS, else from the local position of a PX4.
enum Place {
    Gps(geotag::Track),
    Local,
}

/// East and north, and up. One can be there without the other: without a GPS a PX4 still knows its height.
fn local(f: &Flight, t: f64) -> (Option<[f64; 2]>, Option<f64>) {
    // What the autopilot marks as not valid is not there.
    let v = |n: &str, flag: &str| usable::at_trusted(&f.log, &format!("vehicle_local_position.{n}"), &format!("vehicle_local_position.{flag}"), |v| v != 0., t);
    (v("y", "xy_valid").zip(v("x", "xy_valid")).map(|(east, north)| [east, north]), v("z", "z_valid").map(|z| -z))
}

struct Replay {
    frames: Vec<Frame>,
    /// Lines of the ground: east and north in m.
    ground: Vec<Vec<[f64; 2]>>,
    /// How many frames have no position, how many no height, and how many a speed that is not valid.
    blank: usize,
    no_height: usize,
    unsure: usize,
    from: &'static str,
}

fn frame(f: &Flight, place: &Place, zero: Option<(f64, f64, f64)>, t: f64) -> Frame {
    let (at, up) = match (place, zero) {
        (Place::Gps(g), Some(zero)) => g.at(t).ok().map(|p| (flat(zero, p.0, p.1), p.2.unwrap_or(zero.2) - zero.2)).unzip(),
        (Place::Gps(_), None) => (None, None),
        (Place::Local, _) => local(f, t),
    };
    // A speed without a fix, or one that the autopilot marks as not valid, is none.
    let fixed = |n: &str, fix: &str| usable::at_trusted(&f.log, n, fix, |v| v >= 2., t);
    let own = |n: &str| usable::at_trusted(&f.log, n, "vehicle_local_position.v_xy_valid", |v| v != 0., t);
    let speed = fixed("GPS.Spd", "GPS.Status").or_else(|| own("vehicle_local_position.vx").zip(own("vehicle_local_position.vy")).map(|(x, y)| x.hypot(y))).or_else(|| fixed("vehicle_gps_position.vel_m_s", "vehicle_gps_position.fix_type"));
    let unsure = speed.is_none() && ["vehicle_local_position.vx", "GPS.Spd"].iter().any(|n| f.log.signals.contains_key(*n) && usable::mark(n).is_some_and(|(flag, good)| !usable::trusted(&f.log, &flag, t, good)));
    let lean = attitude(&f.log).and_then(|a| a(t)).map(|m| [m[2][1].atan2(m[2][2]).to_degrees(), (-m[2][0]).clamp(-1., 1.).asin().to_degrees(), m[1][0].atan2(m[0][0]).to_degrees().rem_euclid(360.)]);
    let mode = f.modes.iter().find(|m| t >= m.from && t < m.to).or(f.modes.last().filter(|m| t >= m.from)).map_or(String::new(), |m| m.name.clone());
    Frame { t, at, up, speed, unsure, lean, mode }
}

/// The start of the count of a GPS track: its first position that can be used.
fn first(place: &Place) -> Option<(f64, f64, f64)> {
    match place {
        Place::Gps(g) => g.lat.t.iter().find_map(|t| g.at(*t).ok()).map(|p| (p.0, p.1, p.2.unwrap_or(0.))),
        Place::Local => None,
    }
}

fn place_of(f: &Flight) -> Result<(Place, &'static str), String> {
    // Only differences of the altitude are used, so it does not matter what a table counts from.
    let own = f.log.signals.get("vehicle_local_position.x").is_some_and(|s| s.t.len() > 1);
    match geotag::track(&f.log, Some("sea")).map(Place::Gps) {
        // A receiver that never had a fix, indoors, does not stand before the autopilot's own position.
        Ok(g) if !own || first(&g).is_some() => Ok((g, "GPS")),
        Err(e) if !own => Err(e),
        _ => Ok((Place::Local, "local position")),
    }
}

fn replay(f: &Flight, map: Option<&str>) -> Result<Replay, String> {
    let (place, from) = place_of(f)?;
    let zero = first(&place);
    let end = f.end();
    let step = (end / (MOST - 1) as f64).max(0.1);
    let n = (end / step + 1e-9).floor() as usize + 1;
    let frames: Vec<Frame> = (0..n).map(|i| frame(f, &place, zero, i as f64 * step)).collect();
    let count = |is: fn(&Frame) -> bool| frames.iter().filter(|x| is(x)).count();
    let (blank, no_height, unsure) = (count(|x| x.at.is_none()), count(|x| x.up.is_none()), count(|x| x.unsure));
    if frames.len() - blank.min(no_height) < 2 {
        return Err("the log has no two places and no two heights in its position that can be used, so there is nothing to show".into());
    }
    let ground = match (map, zero) {
        (None, _) => vec![],
        (Some(_), None) => return Err("--ground needs a log with a GPS position: this one has only a local position".into()),
        (Some(m), Some(z)) => near(m, ground(m, z)?, &frames)?,
    };
    Ok(Replay { frames, ground, blank, no_height, unsure, from })
}

/// The lines that come near the track: within its own size, or 100 m, around it. None at all means that the map is of another place.
fn near(file: &str, all: Vec<Vec<[f64; 2]>>, frames: &[Frame]) -> Result<Vec<Vec<[f64; 2]>>, String> {
    let side = |k: usize| frames.iter().filter_map(|x| x.at).fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p[k]), m.1.max(p[k])));
    let (e, n) = (side(0), side(1));
    let room = (e.1 - e.0).max(n.1 - n.0).max(100.);
    let meets = |l: &Vec<[f64; 2]>, k: usize, s: (f64, f64)| l.iter().any(|p| p[k] >= s.0 - room) && l.iter().any(|p| p[k] <= s.1 + room);
    let some: Vec<Vec<[f64; 2]>> = all.into_iter().filter(|l| meets(l, 0, e) && meets(l, 1, n)).collect();
    if some.is_empty() { Err(format!("{file}: nothing in it is near the flight, so it is the map of a different place")) } else { Ok(some) }
}

fn words(x: &Frame) -> String {
    let mut s = clock(x.t);
    let up = x.up.map(|h| format!(", {h:.0} m up"));
    s += &x.at.map_or_else(|| format!(", no position{}", up.clone().unwrap_or_default()), |p| format!("{}, {:.0} m {} and {:.0} m {} of the start", up.clone().unwrap_or(", height not known".into()), p[1].abs(), if p[1] >= 0. { "north" } else { "south" }, p[0].abs(), if p[0] >= 0. { "east" } else { "west" }));
    s += &x.speed.map_or(if x.unsure { ", speed not valid".to_string() } else { String::new() }, |v| format!(", {v:.1} m/s"));
    s += &x.lean.map_or(String::new(), |l| format!(", roll {:.0}, pitch {:.0}, heading {:.0} deg", l[0] + 0., l[1] + 0., l[2]));
    if !x.mode.is_empty() {
        s += &format!(", {}", x.mode);
    }
    s
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Lines through the points that follow each other: a hole ends one.
fn lines(points: &[Option<(f64, f64)>], class: &str) -> String {
    points.split(Option::is_none).filter(|r| r.len() > 1).map(|r| format!("<polyline class=\"{class}\" points=\"{}\"/>", r.iter().flatten().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect::<Vec<_>>().join(" "))).collect()
}

/// 1, 2 or 5 times a power of ten, at most `most`.
fn round_length(most: f64) -> f64 {
    let base = 10f64.powf(most.log10().floor());
    [5., 2., 1.].into_iter().map(|k| k * base).find(|v| *v <= most).unwrap_or(base)
}

/// A time in which the flight was out of a limit, to be drawn on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Seconds from the start of the log.
    pub from: f64,
    pub to: f64,
    /// The line of the limit, as it was written.
    pub what: String,
}

/// What the limits of a day found of one of its flights, for the page of that flight: the times out of limits, and in
/// sentences what else has to be known. With no day, or no limit, the sentence says that nothing was held against it. No
/// sentence here says that a flight was within its limits.
pub fn marks_of(day: Option<(&Day, usize)>) -> (Vec<Mark>, Vec<String>) {
    const NONE: &str = "No limits were checked on this flight, so nothing on this page says that it was within limits.";
    let Some((d, file)) = day else { return (vec![], vec![NONE.into()]) };
    let (mut marks, mut said) = (vec![], vec![]);
    let (mut open, mut held) = (0, 0);
    for v in &d.verdicts {
        // Without a flight the answer is about the whole folder: a limit that fits nothing, or a trend. An open one counts.
        if v.file.is_some_and(|f| f != file) {
            continue;
        }
        match &v.answer {
            Answer::NotChecked(_) => open += 1,
            Answer::Crossed if v.file.is_some() => {
                let what = d.limits.all[v.limit].text.clone();
                if v.crossings.is_empty() {
                    said.push(format!("Out of limits, with no single time: {what}"));
                }
                marks.extend(v.crossings.iter().map(|c| Mark { from: c.from, to: c.to, what: what.clone() }));
            }
            Answer::Held if v.file.is_some() => held += 1,
            // A trend that failed is in no one flight, and has to be said all the same.
            Answer::Crossed => said.extend(d.limits.all.get(v.limit).map(|l| format!("A limit over all flights of the folder failed: {}", l.text))),
            _ => {}
        }
    }
    marks.sort_by(|a, b| a.from.total_cmp(&b.from));
    if open > 0 {
        said.push(format!("{open} check(s) were not checked, so they are not passed. The report says why."));
    }
    if !d.unread.is_empty() {
        said.push(format!("{} line(s) of the limits could not be read, so nothing was checked against them.", d.unread.len()));
    }
    if d.limits.all.is_empty() {
        said.push(NONE.into());
    } else if marks.is_empty() && held > 0 {
        said.push("No time out of limits was found in the checks that ran. The report has each answer.".into());
    }
    (marks, said)
}

/// The page of a flight that is open in the window, with its times out of limits marked.
pub fn html(f: &Flight, title: &str, marks: &[Mark], notes: &[String]) -> Result<String, String> {
    let r = replay(f, None)?;
    let mut said = vec![];
    if f.log.messages.iter().any(|m| m.text.starts_with("Example data")) {
        said.push("Example data, made up. Not a real flight.".to_string());
    }
    said.extend_from_slice(notes);
    said.extend(doubts(f).into_iter().map(|d| format!("In doubt: {d}")));
    Ok(page(title, &r, marks, &said))
}

/// What is in doubt about what the page shows.
fn doubts(f: &Flight) -> Vec<String> {
    // Of a table it shows the place, and the parts of a rocket's flight. A blank in a different column, such as a voltage, is not shown.
    let read: Vec<String> = f.log.signals.keys().filter(|k| k.contains('.') || geotag::of_place(k, true)).cloned().chain(launch::read_by_ascent(&f.log)).chain([UP.to_string()]).collect();
    let mut doubts = usable::doubts_on(&f.log, &read);
    doubts.extend(geotag::two_places(&f.log, true));
    doubts
}

fn page(title: &str, r: &Replay, marks: &[Mark], said: &[String]) -> String {
    // The least and the most, and 0 for what the log does not have.
    let side = |of: fn(&Frame) -> Option<f64>| r.frames.iter().filter_map(of).fold(None, |m: Option<(f64, f64)>, v| Some(m.map_or((v, v), |m| (m.0.min(v), m.1.max(v))))).unwrap_or((0., 0.));
    let (e, n, u) = (side(|x| x.at.map(|p| p[0])), side(|x| x.at.map(|p| p[1])), side(|x| x.up));
    // One scale for both directions, so that a circle is a circle. A flight on one spot gets 10 m around it.
    let scale = ((WIDE - 2. * EDGE) / (e.1 - e.0).max(10.)).min((HIGH - 2. * EDGE) / (n.1 - n.0).max(10.));
    let map = |p: [f64; 2]| (WIDE / 2. + (p[0] - (e.0 + e.1) / 2.) * scale, HIGH / 2. - (p[1] - (n.0 + n.1) / 2.) * scale);
    let end = r.frames[r.frames.len() - 1].t.max(1e-9);
    let tall = (u.1 - u.0).max(1.);
    let chart = |t: f64, h: f64| (EDGE + t / end * (WIDE - 2. * EDGE), LOW - 20. - (h - u.0) / tall * (LOW - 40.));
    let track: Vec<Option<(f64, f64)>> = r.frames.iter().map(|x| x.at.map(map)).collect();
    let height: Vec<Option<(f64, f64)>> = r.frames.iter().map(|x| x.up.map(|h| chart(x.t, h))).collect();
    let bar = round_length((WIDE / 4.) / scale);
    let tenth = |v: f64| (v * 10.).round() / 10.;
    let step = r.frames[1].t - r.frames[0].t;
    // A frame on each side too, so that a time shorter than a step is still drawn as a line.
    let inside = |t: f64, m: &Mark| t + 1e-9 >= m.from - step && t <= m.to + step + 1e-9;
    let out: Vec<bool> = r.frames.iter().map(|x| marks.iter().any(|m| inside(x.t, m))).collect();
    let only = |all: &[Option<(f64, f64)>]| -> Vec<Option<(f64, f64)>> { all.iter().zip(&out).map(|(p, o)| p.filter(|_| *o)).collect() };
    let (over_track, over_height) = (only(&track), only(&height));
    // One button for each time out of limits: it moves the slider there.
    let listed: String = marks.iter().map(|m| {
        let at = r.frames.iter().position(|x| x.t + 1e-9 >= m.from).unwrap_or(r.frames.len() - 1);
        format!("<p><button data-i=\"{at}\">{} to {}</button> Out of limits: {}</p>", clock(m.from), clock(m.to), esc(&m.what))
    }).collect();
    let listed = said.iter().map(|s| format!("<p>{}</p>", esc(s))).collect::<String>() + &listed;
    let below: Vec<Vec<Option<(f64, f64)>>> = r.ground.iter().map(|l| l.iter().map(|p| Some(map(*p))).collect()).collect();
    let below: String = below.iter().map(|l| lines(l, "ground")).collect();
    // The same for the 3D view, in m.
    let floor = Value::from(r.ground.iter().map(|l| Value::from(l.iter().map(|p| json!([tenth(p[0]), tenth(p[1])])).collect::<Vec<Value>>())).collect::<Vec<Value>>()).to_string();
    let middle = json!([(e.0 + e.1) / 2., (n.0 + n.1) / 2., (u.0 + u.1) / 2.]);
    let zoom = ((WIDE - 2. * EDGE) / (e.1 - e.0).hypot(n.1 - n.0).max(10.)).min((HIGH - 2. * EDGE) / (u.1 - u.0).max(10.));
    // For each frame: its place on the map and on the chart, the heading, what is said, and for the 3D view its place in m, roll and pitch.
    let data: Vec<Value> = r.frames.iter().zip(&track).zip(&height).zip(&out).map(|(((x, m), h), o)| json!([tenth(chart(x.t, 0.).0), m.map(|p| [tenth(p.0), tenth(p.1)]), h.map(|p| tenth(p.1)), x.lean.map(|l| tenth(l[2])), words(x), x.at.zip(x.up).map(|(p, h)| [p[0], p[1], h].map(tenth)), x.lean.map(|l| [tenth(l[0]), tenth(l[1])]), o])).collect();
    // A name from the log cannot end the script.
    let data = Value::Array(data).to_string().replace('<', "\\u003c");
    let start = track.iter().flatten().next().map_or(format!("<text x=\"{EDGE}\" y=\"20\">The log has no position that can be used</text>"), |s| format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\" fill=\"#0b8a72\"/><text x=\"{:.1}\" y=\"{:.1}\">start</text>", s.0, s.1, s.0 + 8., s.1));
    let range = if r.no_height < r.frames.len() { format!("height: {} to {} m above the start", num((u.0 * 10.).round() / 10.), num((u.1 * 10.).round() / 10.)) } else { "The log has no height that can be used".into() };
    let holes: String = [(r.blank, "have no position: the line is broken there"), (r.no_height, "have no height"), (r.unsure, "have a speed that the log marks as not valid: it is not used")].iter().filter(|h| h.0 > 0).map(|h| format!("{} of {} moments {}. ", h.0, r.frames.len(), h.1)).collect();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{t}</title><style>body{{font:14px/1.5 system-ui,sans-serif;max-width:{WIDE}px;margin:32px auto;padding:0 20px;color:#1a1a1a}}h1{{font-size:20px}}svg{{display:block;width:100%;height:auto;background:#f6f7f8;border-radius:12px;margin:8px 0}}polyline{{fill:none;stroke:#2b7ff5;stroke-width:2}}polyline.ground{{stroke:#b9bec4;stroke-width:1}}polyline.over{{stroke:#c4121a;stroke-width:4}}canvas{{display:block;width:100%;height:auto;background:#f6f7f8;border-radius:12px;margin:8px 0;touch-action:none;cursor:grab}}.bar{{stroke:#1a1a1a;stroke-width:2}}svg text{{font:12px system-ui,sans-serif;fill:#5c5c5c}}#s{{width:100%}}#w{{min-height:3em;font-variant-numeric:tabular-nums}}button{{font:inherit;padding:4px 16px}}</style></head><body>\n<h1>{t}</h1>\n<svg viewBox=\"0 0 {WIDE} {HIGH}\" role=\"img\" aria-label=\"Track from above, north up\">{below}{lines}{start}<line class=\"bar\" x1=\"{EDGE}\" y1=\"{by}\" x2=\"{bx:.1}\" y2=\"{by}\"/><text x=\"{EDGE}\" y=\"{bt}\">{bar} m</text><text x=\"{nx}\" y=\"20\">N up</text><g id=\"m\"><path d=\"M0,-11 L7,8 L0,4 L-7,8 Z\" fill=\"#d0522a\"/></g></svg>\n<canvas id=\"c\" width=\"{WIDE}\" height=\"{HIGH}\" role=\"img\" aria-label=\"The flight in 3D. Drag to turn it\"></canvas>\n<svg viewBox=\"0 0 {WIDE} {LOW}\" role=\"img\" aria-label=\"Height above the start\">{height}<text x=\"4\" y=\"14\">{range}</text><line id=\"l\" class=\"bar\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"{LOW}\"/><circle id=\"h\" r=\"4\" fill=\"#d0522a\"/></svg>\n<input id=\"s\" type=\"range\" min=\"0\" max=\"{last}\" value=\"0\" aria-label=\"Time\">\n<p id=\"w\"></p><p><button id=\"p\">Play</button></p>\n{listed}\n<p>From the {from} of the log. {holes}The arrow is the heading, and is not turned where the log has none. This page shows what was recorded.</p>\n<script>\nconst D={data};\nconst STEP={step};\nconst G={floor};\nconst C={middle};\nconst LOW={lowest};\nconst ZOOM={zoom};\nconst GRID={bar};\n{SCRIPT}</script></body></html>\n",
        lowest = u.0, t = esc(title), lines = lines(&track, "track") + &lines(&over_track, "over"), by = HIGH - 16., bx = EDGE + bar * scale, bt = HIGH - 24., nx = WIDE - 50.,
        height = lines(&height, "height") + &lines(&over_height, "over"), last = r.frames.len() - 1, from = r.from,
    )
}

/// Looks up the frame of the slider, and moves the slider on while it plays.
const SCRIPT: &str = "const $=i=>document.getElementById(i);
function show(i){
  const d=D[i];
  $('m').style.display=d[1]?'':'none';
  if(d[1])$('m').setAttribute('transform','translate('+d[1][0]+','+d[1][1]+') rotate('+(d[3]||0)+')');
  $('l').setAttribute('x1',d[0]);$('l').setAttribute('x2',d[0]);
  $('h').style.display=d[2]===null?'none':'';
  if(d[2]!==null){$('h').setAttribute('cx',d[0]);$('h').setAttribute('cy',d[2]);}
  $('w').textContent=d[4];
  now=i;
  draw();
}
// The 3D view: turned by A about the vertical and seen from B above the horizon. With A = 0 and B = 90 degrees it is the map.
let now=0,A=0.6,B=0.5,Z=ZOOM;
const c=$('c'),g=c.getContext('2d');
function place(p){
  const e=p[0]-C[0],n=p[1]-C[1],u=p[2]-C[2];
  return [c.width/2+Z*(e*Math.cos(A)+n*Math.sin(A)),c.height/2-Z*((n*Math.cos(A)-e*Math.sin(A))*Math.sin(B)+u*Math.cos(B))];
}
function line(ps,color,wide){
  g.strokeStyle=color;g.lineWidth=wide;g.beginPath();
  let on=false;
  for(const p of ps){
    if(!p){on=false;continue;}
    const q=place(p);
    if(on)g.lineTo(q[0],q[1]);else g.moveTo(q[0],q[1]);
    on=true;
  }
  g.stroke();
}
// Where the nose and the right wing point, east, north and up, from roll, pitch and heading in degrees.
function axes(r,p,h){
  const k=Math.PI/180,[a,b]=[Math.sin,Math.cos];
  r*=k;p*=k;h*=k;
  return [[b(p)*a(h),b(p)*b(h),a(p)],[a(r)*a(p)*a(h)+b(r)*b(h),a(r)*a(p)*b(h)-b(r)*a(h),-a(r)*b(p)]];
}
function draw(){
  g.clearRect(0,0,c.width,c.height);
  const side=GRID*4;
  for(let i=-4;i<=4;i++){
    const x=C[0]+i*GRID,y=C[1]+i*GRID;
    line([[x,C[1]-side,LOW],[x,C[1]+side,LOW]],'#e1e4e8',1);
    line([[C[0]-side,y,LOW],[C[0]+side,y,LOW]],'#e1e4e8',1);
  }
  for(const l of G)line(l.map(p=>[p[0],p[1],LOW]),'#b9bec4',1);
  line(D.map(d=>d[5]),'#2b7ff5',2);
  line(D.map(d=>d[7]?d[5]:null),'#c4121a',4);
  const d=D[now];
  if(!d[5])return;
  const p=d[5],s=16/Z,to=(v,m)=>[p[0]+v[0]*m,p[1]+v[1]*m,p[2]+v[2]*m];
  line([p,[p[0],p[1],LOW]],'#8a9097',1);
  if(d[6]&&d[3]!==null){
    const [nose,wing]=axes(d[6][0],d[6][1],d[3]);
    line([to(nose,-s),to(nose,s*1.4)],'#d0522a',4);
    line([to(wing,-s),to(wing,s)],'#d0522a',3);
  }else{
    const q=place(p);
    g.fillStyle='#d0522a';g.beginPath();g.arc(q[0],q[1],5,0,7);g.fill();
  }
}
let held=null;
c.addEventListener('pointerdown',e=>{held=[e.clientX,e.clientY];c.setPointerCapture(e.pointerId);});
c.addEventListener('pointermove',e=>{
  if(!held)return;
  A+=(e.clientX-held[0])*0.01;
  B=Math.min(Math.PI/2,Math.max(0,B+(e.clientY-held[1])*0.01));
  held=[e.clientX,e.clientY];
  draw();
});
c.addEventListener('pointerup',()=>{held=null;});
c.addEventListener('wheel',e=>{e.preventDefault();Z=Math.min(ZOOM*50,Math.max(ZOOM/5,Z*Math.exp(-e.deltaY*0.001)));draw();},{passive:false});
let timer=null;
function stop(){clearInterval(timer);timer=null;$('p').textContent='Play';}
$('s').addEventListener('input',()=>show(+$('s').value));
$('p').addEventListener('click',()=>{
  if(timer)return stop();
  if(+$('s').value>=D.length-1)$('s').value=0;
  $('p').textContent='Pause';
  timer=setInterval(()=>{const i=+$('s').value+1;if(i>=D.length)return stop();$('s').value=i;show(i);},STEP*1000);
});
document.querySelectorAll('[data-i]').forEach(b=>b.addEventListener('click',()=>{stop();$('s').value=b.dataset.i;show(+b.dataset.i);}));
show(0);
";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out", "--at", "--ground"], &["--json"])?;
    let file = a.file("replay needs a log")?;
    let f = Flight::new(field::open(file, None)?);
    let doubts = doubts(&f);
    if let Some(at) = a.q("--at", &[Dim::Time])? {
        if a.one("--out")?.is_some() || a.one("--ground")?.is_some() {
            return Err("--at does not belong together with --out or --ground".into());
        }
        if at.si < 0. || at.si > f.end() {
            return Err(format!("{} s is not in the log, which has 0 to {} s", num(at.si), num(f.end())));
        }
        let (place, _) = place_of(&f).map_err(|e| format!("{file}: {e}"))?;
        let x = frame(&f, &place, first(&place), at.si);
        let code = if x.at.is_some() && x.up.is_some() && !x.unsure && doubts.is_empty() { 0 } else { 5 };
        if a.has("--json") {
            println!("{:#}", json!({"at_s": x.t, "east_north_up_m": x.at.zip(x.up).map(|(p, h)| [p[0], p[1], h]), "east_north_m": x.at, "height_m": x.up, "speed_m_s": x.speed, "roll_pitch_heading_deg": x.lean, "mode": x.mode, "doubts": doubts, "exit": code}));
        } else {
            println!("{}", words(&x));
            doubts.iter().for_each(|d| println!("In doubt: {d}"));
        }
        return Ok(code);
    }
    let out = a.one("--out")?.ok_or("--out PAGE.html is needed, or --at 34.2 s for one moment")?;
    if !std::path::Path::new(out).extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) {
        return Err("--out ends with .html".into());
    }
    let r = replay(&f, a.one("--ground")?).map_err(|e| format!("{file}: {e}"))?;
    let title = std::path::Path::new(file).file_name().map_or(file.to_string(), |n| n.to_string_lossy().into_owned());
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, page(&title, &r, &[], &[]).as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    let code = if r.blank + r.no_height + r.unsure == 0 && doubts.is_empty() { 0 } else { 5 };
    if a.has("--json") {
        println!("{:#}", json!({"file": out, "frames": r.frames.len(), "ground_lines": r.ground.len(), "without_position": r.blank, "without_height": r.no_height, "speed_not_valid": r.unsure, "from": r.from, "doubts": doubts, "exit": code}));
    } else {
        let left: String = [(r.blank, "without a position"), (r.no_height, "without a height"), (r.unsure, "with a speed that is not valid, not used")].iter().filter(|h| h.0 > 0).map(|h| format!(", {} of them {}", h.0, h.1)).collect();
        println!("Written: {out}, {} moments from the {}{left}. It holds the positions of the flight", r.frames.len(), r.from);
        doubts.iter().for_each(|d| println!("In doubt: {d}"));
    }
    Ok(code)
}
