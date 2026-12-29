//! `pilot mission check|convert|compare` (row 109): a mission file of a ground station, read, checked, written again and compared.
//!
//! Two formats, found by what is in the file. QGroundControl `.plan` (JSON): `mission.items` of SimpleItem (command, frame, and 7
//! `params`: four numbers (or null), then latitude, longitude and altitude), `mission.plannedHomePosition`; a ComplexItem (a survey,
//! a corridor) is kept as it is; `check` reads the items that the ground station wrote into it (TransectStyleComplexItem, Items), and
//! names one that has none. The plain text waypoint file, `QGC WPL 110`: that first line, then one line for each
//! item with 12 fields: index, current, frame, command, four numbers, latitude, longitude, altitude, autocontinue. Index 0 of a
//! waypoint file with command 16 and frame 0 is the home position.
//! Commands that Pilot knows: 16 waypoint, 17, 18 and 19 loiter, 20 return, 21 land, 22 takeoff, 31 loiter to altitude, 82 spline
//! waypoint, 84 and 85 VTOL takeoff and land, 115 condition yaw, 177 jump, 178 change speed, 183 servo, 206 camera trigger distance. Any other is kept, said, and
//! not judged; one that has a position (not 0, 0) makes the checks that look at places Not checked. A position of exactly latitude 0
//! and longitude 0 means "here, no position" and is not in a distance or a fence. The coordinates of the examples are made up.
//! Altitude frames: 0 above sea level, 3 above the home, 10 above the terrain; any other number is not judged.
//! `check FILE`: takeoff and landing present (a return, command 20, at the end is Not checked: whether it lands is set in the vehicle,
//! not in the file), a waypoint before the takeoff, jumps that lead nowhere or never end (the flow is run: a repeat of -1 that is
//! reached never ends; a landing or a return ends it), altitude frames (mixed ones need the height of the home to be compared, and are
//! Not checked without it, and when an altitude above sea level is not over the home; mixed frames alone are no FAIL, and each
//! altitude above sea level is told with its height above the home, the five lowest ones when there are more), and, with typed limits: --alt-frame
//! relative|amsl|terrain with --alt-min and --alt-max (a land item is not held to the minimum), --leg-min (not for the leg into a takeoff or a landing) and --leg-max (the distance
//! across the ground between points that follow each other in the file, haversine on a sphere of 6371008.8 m; jumps are not followed),
//! and --fence "LAT,LON LAT,LON ..." (an inclusion polygon of 3 or more corners, on a flat map around its first corner; a point on
//! its edge is inside; the lines between points, by each jump and back to the home by a return must stay inside too). A file whose last line has no line end may be cut.
//! `convert IN OUT`: the format of OUT is by its ending: .plan, or .waypoints, .wpl or .txt. Nothing is written over a file that is there.
//! What is written is read again and compared with what was read, and nothing is written when an item would be lost or changed. A
//! .plan to a waypoint file turns the ids of jumps into line numbers; a complex item cannot be put into a waypoint file and refuses it, and so does a
//! plan with a geofence or rally points.
//! A waypoint file into a .plan writes the cruise and hover speed (15 and 5 m/s), the vehicle and firmware type (generic) that a
//! .plan needs and the waypoint file does not have: these are said, not known.
//! `compare A B`: home, the geofence and rally points of a plan, number of items, and for each item its command, frame, numbers, place and autocontinue (places and numbers within
//! 0.000000001); a jump is compared by the item that it leads to. A complex item can be compared with another complex item of a .plan only.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::{json, Value};

mod fly;

pub use fly::HELP as FLY_HELP;

pub const HELP: &str = "pilot mission check FILE [--alt-frame relative|amsl|terrain --alt-min 10 m --alt-max 120 m] [--leg-min 1 m] [--leg-max 500 m] [--fence \"LAT,LON LAT,LON LAT,LON ...\"] [--json]
  check: takeoff and landing, jumps that lead nowhere or never end, altitude frames, and the limits and fence that you type. The items inside a survey or a corridor are read too. An altitude above sea level is held to a limit above the home, and the other way round, when the mission states the height of its home.
usage: pilot mission convert IN OUT [--json]
  OUT ends in .plan, .waypoints, .wpl or .txt; nothing is written over a file that is there. The mission is written again in the other format, or the same, and read back to see that no item was lost. A .plan with a geofence or rally points is not written as a waypoint file, which cannot hold them.
usage: pilot mission compare A B [--json]
  compare: item by item, for a QGroundControl .plan (JSON) or a QGC WPL 110 waypoint file. Unknown commands are kept and said. Coordinates of the examples are made up.
usage: pilot mission fence IN OUT.plan --polygon \"LAT,LON LAT,LON LAT,LON ...\" [--keep-out \"LAT,LON LAT,LON LAT,LON ...\"]... [--rally \"LAT,LON 30 m\"]... [--json]
  fence: writes the mission of IN (a .plan or a waypoint file) as a new .plan with a geofence (the area to stay in, and areas to keep out of) and rally points (height above the home). First it checks that the home, every place, the lines between them in the order of the file and by each jump, the way back of a return, and every rally point are inside the area and outside each area to keep out of. When one is not, nothing is written. The curve of a spline waypoint and the circle of a loiter are not calculated: a mission with one is Not checked. A plan that has a geofence or rally points already is not changed. Check the fence and the fence settings in the vehicle before flight: this writes the file only.
  exit 0 PASS (or the same), 1 different, 3 FAIL, 5 Not checked, 2 bad input";

const KNOWN: [i64; 16] = [16, 17, 18, 19, 20, 21, 22, 31, 82, 84, 85, 115, 177, 178, 183, 206];
const WITH_PLACE: [i64; 10] = [16, 17, 18, 19, 21, 22, 31, 82, 84, 85];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fmt {
    Plan,
    Wpl,
}

#[derive(Clone, Debug)]
struct Item {
    command: i64,
    frame: i64,
    p: [Option<f64>; 4],
    lat: f64,
    lon: f64,
    alt: f64,
    auto: bool,
    /// The plan leaves the altitude of this place empty (null). `alt` is 0 then, and says nothing.
    no_alt: bool,
    /// The id that a jump names: doJumpId of a .plan, or the line number of a waypoint file.
    id: Option<i64>,
    raw: Option<Value>,
}

impl Item {
    fn complex(&self) -> bool {
        self.raw.is_some()
    }
    fn has_place(&self) -> bool {
        !self.complex() && (self.lat != 0. || self.lon != 0.)
    }
    fn is_nav_place(&self) -> bool {
        WITH_PLACE.contains(&self.command) && self.has_place()
    }
}

struct Mission {
    fmt: Fmt,
    items: Vec<Item>,
    home: Option<[f64; 3]>,
    doc: Option<Value>,
    cut: bool,
}

fn int(v: f64, what: &str, at: &str) -> Result<i64, String> {
    if v.fract() != 0. || v.abs() > 1e9 {
        return Err(format!("{at}: {what} \"{}\" is not a whole number", num(v)));
    }
    Ok(v as i64)
}

/// One SimpleItem of a plan. `at` names it in what is said of it.
fn simple_item(it: &Value, at: &str) -> Result<Item, String> {
    let n = |k: &str| it[k].as_f64().ok_or_else(|| format!("{at}: no number \"{k}\""));
    let params = it["params"].as_array().filter(|p| p.len() == 7).ok_or_else(|| format!("{at}: \"params\" must be a list of 7"))?;
    let mut q = [None; 4];
    for (k, v) in params[..4].iter().enumerate() {
        q[k] = match v {
            Value::Null => None,
            v => Some(v.as_f64().ok_or_else(|| format!("{at}: param {} is not a number", k + 1))?),
        };
    }
    let place = |k: usize| match &params[k] {
        Value::Null => Ok(0.),
        v => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{at}: param {} is not a number", k + 1)),
    };
    let (lat, lon, alt) = (place(4)?, place(5)?, place(6)?);
    if lat.abs() > 90. || lon.abs() > 180. {
        return Err(format!("{at}: the place {}, {} is not on the Earth", num(lat), num(lon)));
    }
    let command = int(n("command")?, "command", at)?;
    Ok(Item {
        command,
        frame: int(n("frame")?, "frame", at)?,
        p: q,
        lat,
        lon,
        alt,
        auto: it["autoContinue"].as_bool().unwrap_or(true),
        no_alt: WITH_PLACE.contains(&command) && params[6].is_null(),
        id: it["doJumpId"].as_i64(),
        raw: None,
    })
}

/// The items that the ground station wrote into a survey or a corridor. None: the item has none, or one of them cannot be read.
fn inner(raw: &Value) -> Option<Vec<Item>> {
    let list = raw["TransectStyleComplexItem"]["Items"].as_array().filter(|l| !l.is_empty())?;
    list.iter().map(|it| if it["type"] == "SimpleItem" { simple_item(it, "").ok() } else { None }).collect()
}

/// What the plan calls a complex item: "survey", "CorridorScan", "fwLandingPattern".
fn kind(raw: &Value) -> &str {
    raw["complexItemType"].as_str().unwrap_or("complex item")
}

/// The mission as it is flown, with the items of a survey in its place.
struct Flown {
    m: Mission,
    /// The name of each item: "4", or "4.2" for the second one inside item 4.
    names: Vec<String>,
    /// What was read inside of which item, in words.
    told: Vec<String>,
    /// The complex items that could not be read: "4 (StructureScan)".
    unread: Vec<String>,
}

fn flown(m: &Mission) -> Flown {
    let (mut items, mut names, mut told, mut unread) = (vec![], vec![], vec![], vec![]);
    for (k, it) in m.items.iter().enumerate() {
        let at = (k + 1).to_string();
        if let Some(raw) = &it.raw {
            if let Some(list) = inner(raw) {
                told.push(format!("item {at} is a complex item ({}): the {} items inside it were read, and are named {at}.1 to {at}.{}", kind(raw), list.len(), list.len()));
                for (j, one) in list.into_iter().enumerate() {
                    items.push(one);
                    names.push(format!("{at}.{}", j + 1));
                }
                continue;
            }
            unread.push(format!("{at} ({})", kind(raw)));
        }
        items.push(it.clone());
        names.push(at);
    }
    Flown { m: Mission { fmt: m.fmt, items, home: m.home, doc: None, cut: m.cut }, names, told, unread }
}

/// The first eight of a list, and how many more there are.
fn some(names: &[String]) -> String {
    let more = if names.len() > 8 { format!(" and {} more", names.len() - 8) } else { String::new() };
    format!("{}{more}", names.iter().take(8).cloned().collect::<Vec<_>>().join(", "))
}

fn read_plan(text: &str, file: &str) -> Result<Mission, String> {
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("{file}: not valid JSON ({e}). A file that was cut off is refused"))?;
    if doc["fileType"] != "Plan" {
        return Err(format!("{file}: it is JSON, but its fileType is not \"Plan\": not a QGroundControl plan"));
    }
    let list = doc["mission"]["items"].as_array().ok_or_else(|| format!("{file}: no mission.items list"))?;
    let mut items = vec![];
    for (i, it) in list.iter().enumerate() {
        let at = format!("{file}: item {}", i + 1);
        match it["type"].as_str() {
            Some("SimpleItem") => items.push(simple_item(it, &at)?),
            Some("ComplexItem") => items.push(Item { command: -1, frame: -1, p: [None; 4], lat: 0., lon: 0., alt: 0., auto: true, no_alt: false, id: it["doJumpId"].as_i64(), raw: Some(it.clone()) }),
            _ => return Err(format!("{at}: its type is not SimpleItem or ComplexItem")),
        }
    }
    let home = match doc["mission"]["plannedHomePosition"].as_array() {
        Some(h) if h.len() == 3 && h.iter().all(|x| x.as_f64().is_some()) => Some([h[0].as_f64().unwrap_or(0.), h[1].as_f64().unwrap_or(0.), h[2].as_f64().unwrap_or(0.)]),
        Some(_) => return Err(format!("{file}: plannedHomePosition must be 3 numbers")),
        None => None,
    };
    Ok(Mission { fmt: Fmt::Plan, items, home, doc: Some(doc), cut: false })
}

fn read_wpl(text: &str, file: &str) -> Result<Mission, String> {
    let cut = !text.ends_with('\n');
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("QGC WPL 110") {
        return Err(format!("{file}: the first line must be \"QGC WPL 110\""));
    }
    let mut items = vec![];
    let mut home = None;
    for (n, raw) in lines.enumerate() {
        let at = format!("{file}: line {}", n + 2);
        if raw.trim().is_empty() {
            return Err(format!("{at}: a blank line"));
        }
        let f: Vec<&str> = raw.split_whitespace().collect();
        if f.len() != 12 {
            return Err(format!("{at}: {} fields, and 12 are wanted (a decimal comma, or a cut line?)", f.len()));
        }
        let x = |k: usize, what: &str| calc::number(f[k]).ok_or_else(|| format!("{at}: {what} \"{}\" is not a number", f[k]));
        let index = int(x(0, "index")?, "index", &at)?;
        if index != n as i64 {
            return Err(format!("{at}: the index is {index}, and it should be {n} (the lines count up from 0)"));
        }
        let mut q = [None; 4];
        for k in 0..4 {
            q[k] = if f[4 + k].eq_ignore_ascii_case("nan") { None } else { Some(x(4 + k, "a number")?) };
        }
        let (command, frame) = (int(x(3, "command")?, "command", &at)?, int(x(2, "frame")?, "frame", &at)?);
        let (lat, lon, alt) = (x(8, "latitude")?, x(9, "longitude")?, x(10, "altitude")?);
        if lat.abs() > 90. || lon.abs() > 180. {
            return Err(format!("{at}: the place {}, {} is not on the Earth", num(lat), num(lon)));
        }
        let auto = match x(11, "autocontinue")? {
            v if v == 0. => false,
            v if v == 1. => true,
            _ => return Err(format!("{at}: autocontinue is 0 or 1")),
        };
        if !matches!(x(1, "current")?, v if v == 0. || v == 1.) {
            return Err(format!("{at}: current is 0 or 1"));
        }
        if n == 0 && command == 16 && frame == 0 {
            home = Some([lat, lon, alt]);
            continue;
        }
        items.push(Item { command, frame, p: q, lat, lon, alt, auto, no_alt: false, id: Some(n as i64), raw: None });
    }
    if items.is_empty() && home.is_none() {
        return Err(format!("{file}: no item"));
    }
    Ok(Mission { fmt: Fmt::Wpl, items, home, doc: None, cut })
}

fn read(file: &str) -> Result<Mission, String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = text.trim_start_matches('\u{feff}');
    if t.trim().is_empty() {
        return Err(format!("{file}: the file is empty"));
    }
    if t.trim_start().starts_with('{') { read_plan(t, file) } else { read_wpl(t, file) }
}

/// What a plan has beside its items and a waypoint file cannot hold: the geofence and the rally points, when they are not empty.
fn beside(m: &Mission) -> Vec<(&'static str, &Value)> {
    let Some(doc) = &m.doc else { return vec![] };
    let (f, r) = (&doc["geoFence"], &doc["rallyPoints"]);
    [("geofence polygons", &f["polygons"]), ("geofence circles", &f["circles"]), ("geofence breach return point", &f["breachReturn"]), ("rally points", &r["points"])].into_iter().filter(|(_, v)| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty)).collect()
}

/// Whether two values of a plan are the same, with numbers compared as the numbers of the items are.
fn like(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| same(x, y)),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| like(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| like(v, w))),
        _ => a == b,
    }
}

/// The items as the lines of a waypoint file, with the ids of jumps turned into line numbers.
fn wpl_text(m: &Mission) -> Result<(String, Vec<String>), String> {
    let lost: Vec<&str> = beside(m).iter().map(|x| x.0).collect();
    if !lost.is_empty() {
        return Err(format!("the plan has {}: a waypoint file cannot hold that, and nothing is written", lost.join(" and ")));
    }
    // ArduPilot's ground stations take the first line for the home whatever it is, so the takeoff would be lost.
    if m.home.is_none() && m.fmt == Fmt::Plan {
        return Err("the plan has no home position, and the first line of a waypoint file is the home: its first item would be taken for it, and nothing is written".into());
    }
    let mut told = vec![];
    let base = if m.home.is_some() { 1 } else { 0 };
    let line_of = |id: i64| m.items.iter().position(|i| i.id == Some(id)).map(|k| (k + base) as i64);
    let mut out = String::from("QGC WPL 110\n");
    let mut n = 0;
    if let Some(h) = m.home {
        out += &format!("0\t1\t0\t16\t0\t0\t0\t0\t{}\t{}\t{}\t1\n", h[0], h[1], h[2]);
        n = 1;
    }
    for (k, it) in m.items.iter().enumerate() {
        if it.complex() {
            return Err(format!("item {} is a complex item (a survey, a corridor): a waypoint file cannot hold it, and nothing is written", k + 1));
        }
        if it.no_alt {
            return Err(format!("item {} has no altitude in the plan (null): a waypoint file would send the vehicle to 0 m, and nothing is written", k + 1));
        }
        let mut p = it.p;
        if it.command == 177 && m.fmt == Fmt::Plan {
            match p[0].and_then(|v| line_of(v as i64)) {
                Some(l) => p[0] = Some(l as f64),
                None => told.push(format!("item {} jumps to an id that no item has: written as it is", k + 1)),
            }
        }
        let cell = |v: Option<f64>| v.map_or("nan".to_string(), |v| format!("{v}"));
        out += &format!("{n}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", if n == 0 { 1 } else { 0 }, it.frame, it.command, cell(p[0]), cell(p[1]), cell(p[2]), cell(p[3]), it.lat, it.lon, it.alt, u8::from(it.auto));
        n += 1;
    }
    if m.items.iter().any(|i| i.p.iter().any(|v| v.is_none())) {
        told.push("a number that is empty (null) in the plan is written as nan".to_string());
    }
    Ok((out, told))
}

fn plan_text(m: &Mission) -> (String, Vec<String>) {
    if let (Some(doc), Fmt::Plan) = (&m.doc, m.fmt) {
        return (serde_json::to_string_pretty(doc).unwrap_or_default() + "\n", vec![]);
    }
    let base = if m.home.is_some() { 1 } else { 0 };
    let items: Vec<Value> = m
        .items
        .iter()
        .enumerate()
        .map(|(k, it)| {
            let id = (k + base) as i64;
            let q = |v: Option<f64>| v.map_or(Value::Null, |v| json!(v));
            json!({"type": "SimpleItem", "command": it.command, "frame": it.frame, "autoContinue": it.auto, "doJumpId": id, "params": [q(it.p[0]), q(it.p[1]), q(it.p[2]), q(it.p[3]), it.lat, it.lon, it.alt]})
        })
        .collect();
    let mut mission = json!({"items": items, "version": 2, "cruiseSpeed": 15, "hoverSpeed": 5, "firmwareType": 0, "vehicleType": 0});
    if let Some(h) = m.home {
        mission["plannedHomePosition"] = json!(h);
    }
    let doc = json!({"fileType": "Plan", "version": 1, "groundStation": "Pilot", "mission": mission, "geoFence": {"circles": [], "polygons": [], "version": 2}, "rallyPoints": {"points": [], "version": 2}});
    (serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n", vec!["cruise speed 15 m/s and hover speed 5 m/s, a generic vehicle and a generic firmware were written because a .plan needs them and a waypoint file does not have them: set them in the ground station".to_string(), "a jump keeps its target by the line number of the waypoint file, which is also written as the id of each item".to_string()])
}

fn same(x: f64, y: f64) -> bool {
    (x - y).abs() <= 1e-9
}

fn opt_same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => same(x, y),
        _ => false,
    }
}

/// How two missions differ, in words. Empty: the same.
fn differences(a: &Mission, b: &Mission) -> Vec<String> {
    let mut d = vec![];
    match (a.home, b.home) {
        (Some(x), Some(y)) => {
            if !(same(x[0], y[0]) && same(x[1], y[1]) && same(x[2], y[2])) {
                d.push(format!("home: {}, {}, {} against {}, {}, {}", num(x[0]), num(x[1]), num(x[2]), num(y[0]), num(y[1]), num(y[2])));
            }
        }
        (None, None) => {}
        (Some(_), None) => d.push("home: only the first has one".to_string()),
        (None, Some(_)) => d.push("home: only the second has one".to_string()),
    }
    let (p, q) = (beside(a), beside(b));
    for name in ["geofence polygons", "geofence circles", "geofence breach return point", "rally points"] {
        let held = |l: &[(&str, &Value)]| l.iter().find(|x| x.0 == name).map(|x| x.1.clone());
        match (held(&p), held(&q)) {
            (None, None) => {}
            (Some(x), Some(y)) if like(&x, &y) => {}
            (Some(_), Some(_)) => d.push(format!("{name}: not the same in both")),
            (Some(_), None) => d.push(format!("{name}: only in the first")),
            (None, Some(_)) => d.push(format!("{name}: only in the second")),
        }
    }
    if a.items.len() != b.items.len() {
        d.push(format!("items: {} against {}", a.items.len(), b.items.len()));
    }
    let target = |m: &Mission, it: &Item| -> Option<usize> { it.p[0].and_then(|v| m.items.iter().position(|o| o.id == Some(v as i64))) };
    for (k, (x, y)) in a.items.iter().zip(&b.items).enumerate() {
        let at = format!("item {}", k + 1);
        if x.complex() || y.complex() {
            match (&x.raw, &y.raw) {
                (Some(p), Some(q)) if p == q => {}
                (Some(_), Some(_)) => d.push(format!("{at}: a complex item that differs")),
                _ => d.push(format!("{at}: a complex item against a simple one")),
            }
            continue;
        }
        if x.command != y.command {
            d.push(format!("{at}: command {} against {}", x.command, y.command));
            continue;
        }
        if x.frame != y.frame {
            d.push(format!("{at}: frame {} against {}", x.frame, y.frame));
        }
        let skip0 = x.command == 177;
        for k2 in 0..4 {
            if skip0 && k2 == 0 {
                if target(a, x) != target(b, y) {
                    d.push(format!("{at}: the jump leads to item {:?} against {:?}", target(a, x).map(|v| v + 1), target(b, y).map(|v| v + 1)));
                }
            } else if !opt_same(x.p[k2], y.p[k2]) {
                d.push(format!("{at}: number {} is {:?} against {:?}", k2 + 1, x.p[k2], y.p[k2]));
            }
        }
        if !(same(x.lat, y.lat) && same(x.lon, y.lon) && same(x.alt, y.alt)) {
            d.push(format!("{at}: place {}, {}, {} against {}, {}, {}", num(x.lat), num(x.lon), num(x.alt), num(y.lat), num(y.lon), num(y.alt)));
        }
        if x.no_alt != y.no_alt {
            d.push(format!("{at}: only the {} has an altitude", if x.no_alt { "second" } else { "first" }));
        }
        if x.auto != y.auto {
            d.push(format!("{at}: autocontinue {} against {}", x.auto, y.auto));
        }
    }
    d
}

fn ground(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6_371_008.8;
    let (p, q) = (a.0.to_radians(), b.0.to_radians());
    let (dp, dl) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dp / 2.).sin().powi(2) + p.cos() * q.cos() * (dl / 2.).sin().powi(2);
    2. * r * h.sqrt().min(1.).asin()
}

fn side(o: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn on_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> bool {
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-12);
    side(a, b, p).abs() / len < 1e-6 && p.0 >= a.0.min(b.0) - 1e-6 && p.0 <= a.0.max(b.0) + 1e-6 && p.1 >= a.1.min(b.1) - 1e-6 && p.1 <= a.1.max(b.1) + 1e-6
}

pub(crate) fn inside(poly: &[(f64, f64)], p: (f64, f64)) -> bool {
    let n = poly.len();
    if (0..n).any(|i| on_segment(p, poly[i], poly[(i + 1) % n])) {
        return true;
    }
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

fn crosses(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let (s1, s2, s3, s4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    ((s1 > 1e-9 && s2 < -1e-9) || (s1 < -1e-9 && s2 > 1e-9)) && ((s3 > 1e-9 && s4 < -1e-9) || (s3 < -1e-9 && s4 > 1e-9))
}

/// Whether the flow of the mission ends: Err with where it goes on for ever.
fn flows(m: &Mission, names: &[String]) -> Result<usize, String> {
    let n = m.items.len();
    let mut left: Vec<Option<i64>> = m.items.iter().map(|i| if i.command == 177 { i.p[1].map(|v| v as i64) } else { None }).collect();
    let (mut k, mut steps) = (0usize, 0usize);
    while k < n {
        steps += 1;
        if steps > 100_000 {
            return Err(format!("the flow goes round for ever at item {}", names[k]));
        }
        let it = &m.items[k];
        match it.command {
            21 | 85 | 20 => return Ok(steps),
            177 => {
                let Some(t) = it.p[0].and_then(|v| m.items.iter().position(|o| o.id == Some(v as i64))) else {
                    k += 1;
                    continue;
                };
                match left[k] {
                    Some(-1) => {
                        k = t;
                        continue;
                    }
                    Some(c) if c > 0 => {
                        left[k] = Some(c - 1);
                        k = t;
                        continue;
                    }
                    _ => {}
                }
                k += 1;
            }
            _ => k += 1,
        }
    }
    Ok(steps)
}

fn frame_word(f: i64) -> &'static str {
    match f {
        0 => "above sea level",
        3 => "above the home",
        10 => "above the terrain",
        _ => "not known",
    }
}

/// How many altitudes above sea level are told one by one.
const TOLD: usize = 5;

/// The items with an altitude above sea level, each with its height above a home at `home` m, for a person to see a height that
/// was meant above the home. Such a slip is lower than the rest, so of many the lowest are told. A landing goes down to the ground
/// whatever its altitude says, so it is left out. None when there is no such item.
fn above_home(items: &[Item], names: &[String], home: f64) -> Option<String> {
    let mut at: Vec<(usize, f64)> = items.iter().enumerate().filter(|(_, i)| i.frame == 0 && !i.complex() && !i.no_alt && !matches!(i.command, 21 | 85) && (i.is_nav_place() || WITH_PLACE.contains(&i.command) && i.alt != 0.)).map(|(k, i)| (k, i.alt)).collect();
    let more = at.len().saturating_sub(TOLD);
    at.sort_by(|a, b| a.1.total_cmp(&b.1));
    at.truncate(TOLD);
    at.sort_by_key(|x| x.0);
    let each: Vec<String> = at.iter().map(|(k, alt)| format!("item {}: {} m above sea level is {} m {} the home", names[*k], num(*alt), num((alt - home).abs()), if *alt < home { "below" } else { "above" })).collect();
    let rest = if more > 0 { format!("; and {more} more, none of them lower") } else { String::new() };
    (!each.is_empty()).then(|| format!("{}{rest}", each.join("; ")))
}

fn check(a: &Args) -> Result<i32, String> {
    let file = a.pos.get(1).ok_or("check needs a mission file")?.to_string();
    if a.pos.len() > 2 {
        return Err(format!("want one file, and there are {}", a.pos.len() - 1));
    }
    let whole = read(&file)?;
    // What is judged is the mission as it is flown: a survey is the items inside it.
    let Flown { m, names, told, unread } = flown(&whole);
    let m_len = Dim::Length;
    let tl = [m_len];
    let (alt_min, alt_max) = (a.q("--alt-min", &tl)?, a.q("--alt-max", &tl)?);
    let (leg_min, leg_max) = (a.q("--leg-min", &tl)?, a.q("--leg-max", &tl)?);
    let frame = match a.one("--alt-frame")? {
        None => None,
        Some("relative") => Some(3),
        Some("amsl") => Some(0),
        Some("terrain") => Some(10),
        Some(o) => return Err(format!("--alt-frame {o} is not relative, amsl or terrain")),
    };
    if (alt_min.is_some() || alt_max.is_some()) && frame.is_none() {
        return Err("--alt-min and --alt-max need --alt-frame relative|amsl|terrain: a height means nothing without what it is above".into());
    }
    if frame.is_some() && alt_min.is_none() && alt_max.is_none() {
        return Err("--alt-frame needs --alt-min or --alt-max".into());
    }
    let fence: Option<Vec<(f64, f64)>> = match a.one("--fence")? {
        None => None,
        Some(s) => Some(corners(s, "--fence")?),
    };
    let mut notes = vec![format!("{file}: a {} with {} item(s){}", if m.fmt == Fmt::Plan { "QGroundControl plan" } else { "waypoint file" }, whole.items.len(), match m.home { Some(h) => format!(", home {}, {}, {} m", num(h[0]), num(h[1]), num(h[2])), None => ", no home".to_string() })];
    notes.extend(told);
    let mut doubts: Vec<String> = vec![];
    if m.cut {
        doubts.push("the file ends with no line end, so its last line may be cut".to_string());
    }
    if m.fmt == Fmt::Wpl && m.home.is_none() {
        doubts.push("the first line is no home position (command 16 in frame 0): a ground station that takes the first line for the home would not fly item 1".to_string());
    }
    if !unread.is_empty() {
        doubts.push(format!("item(s) {} are complex items without a list of readable items inside: their points are not judged", unread.join(", ")));
    }
    let unknown: Vec<usize> = (0..m.items.len()).filter(|k| !m.items[*k].complex() && !KNOWN.contains(&m.items[*k].command)).collect();
    let mut commands: Vec<i64> = unknown.iter().map(|k| m.items[*k].command).collect();
    commands.sort_unstable();
    commands.dedup();
    for c in commands {
        let of: Vec<usize> = unknown.iter().copied().filter(|k| m.items[*k].command == c).collect();
        let all: Vec<String> = of.iter().map(|k| names[*k].clone()).collect();
        notes.push(format!("item{} {}: command {c} is not known to Pilot: kept, and not judged", if all.len() == 1 { "" } else { "s" }, some(&all)));
        let placed: Vec<String> = of.iter().filter(|k| m.items[**k].has_place()).map(|k| names[*k].clone()).collect();
        if !placed.is_empty() {
            doubts.push(format!("item {} (command {c}) has a place and is not known: the checks of places cannot cover it", some(&placed)));
        }
    }
    let no_place: Vec<usize> = (0..m.items.len()).filter(|k| WITH_PLACE.contains(&m.items[*k].command) && !m.items[*k].complex() && !m.items[*k].has_place()).collect();
    if !no_place.is_empty() {
        notes.push(format!("item(s) {} have no place (latitude 0 and longitude 0 mean here): they are not in a distance or a fence. Their altitude is still held to the altitude limits", no_place.iter().map(|k| names[*k].clone()).collect::<Vec<_>>().join(", ")));
    }
    let mut checks = vec![];
    // A ground station that does not know the height of the home writes 0.
    let home_height = m.home.map(|h| h[2]).filter(|h| *h != 0.);
    // Takeoff and landing.
    {
        let cmds: Vec<i64> = m.items.iter().map(|i| i.command).collect();
        let take = cmds.iter().position(|c| *c == 22 || *c == 84);
        let land = cmds.iter().rposition(|c| *c == 21 || *c == 85);
        let ret = cmds.iter().rposition(|c| *c == 20);
        // Spline waypoints and loiters are flown to as well.
        let first_wp = cmds.iter().position(|c| [16, 17, 18, 19, 31, 82].contains(c));
        let mut d = doubts.clone();
        let mut bad = vec![];
        // A landing pattern that cannot be read may be the landing, so its absence is not seen.
        let hidden = !unread.is_empty();
        if take.is_none() && hidden {
            d.push("no takeoff (command 22 or 84) was found in what was read".to_string());
        } else if take.is_none() {
            bad.push("there is no takeoff (command 22 or 84)".to_string());
        }
        if let (Some(t), Some(w)) = (take, first_wp) {
            if w < t {
                bad.push(format!("waypoint {} comes before the takeoff, item {}", names[w], names[t]));
            }
        }
        match (land, take) {
            (None, _) if ret.is_some() && bad.is_empty() => d.push("the mission ends with a return (command 20) and has no landing item: whether it lands is set in the vehicle, and the file does not say".to_string()),
            (None, _) if hidden => d.push("no landing (command 21 or 85) was found in what was read".to_string()),
            (None, _) => bad.push("there is no landing (command 21 or 85) and no return".to_string()),
            (Some(l), Some(t)) if l < t => bad.push(format!("the landing, item {}, comes before the takeoff, item {}", names[l], names[t])),
            _ => {}
        }
        if let Some(l) = land {
            let after: Vec<String> = m.items.iter().enumerate().skip(l + 1).filter(|(_, i)| i.is_nav_place()).map(|(k, _)| names[k].clone()).collect();
            if !after.is_empty() {
                d.push(format!("item(s) {} have a place and come after the last landing: whether the vehicle flies on to them is not in the file", after.join(", ")));
            }
        }
        let text = if bad.is_empty() { format!("takeoff at item {}, landing at item {}", take.map_or("none", |k| names[k].as_str()), land.map_or("none", |k| names[k].as_str())) } else { bad.join("; ") };
        checks.push(field::make("Takeoff and landing", !bad.is_empty(), &d, text, None));
    }
    // Jumps.
    {
        let jumps: Vec<usize> = (0..m.items.len()).filter(|k| m.items[*k].command == 177).collect();
        let mut bad = vec![];
        for k in &jumps {
            let it = &m.items[*k];
            match it.p[0].and_then(|v| if v.fract() == 0. { Some(v as i64) } else { None }).and_then(|v| m.items.iter().position(|o| o.id == Some(v))) {
                None => bad.push(format!("the jump at item {} leads nowhere (no item has the id {})", names[*k], it.p[0].map_or("nan".to_string(), num))),
                Some(t) if t == *k => bad.push(format!("the jump at item {} leads to itself", names[*k])),
                Some(_) => {}
            }
            match it.p[1] {
                Some(c) if c.fract() == 0. && c >= -1. => {}
                _ => bad.push(format!("the jump at item {} has a repeat count that is not a whole number from -1 up", names[*k])),
            }
        }
        if bad.is_empty() {
            if let Err(e) = flows(&m, &names) {
                bad.push(format!("{e}: a jump with a repeat of -1 never ends"));
            }
        }
        let text = if jumps.is_empty() { "no jump".to_string() } else if bad.is_empty() { format!("{} jump(s); each leads to an item and the flow ends", jumps.len()) } else { bad.join("; ") };
        checks.push(field::make("Jumps", !bad.is_empty(), &doubts, text, None));
    }
    // Frames.
    {
        // A takeoff with no place still climbs to its altitude, and that altitude has a frame too.
        let used: Vec<(usize, i64)> = m.items.iter().enumerate().filter(|(_, i)| i.is_nav_place() || !i.complex() && WITH_PLACE.contains(&i.command) && i.alt != 0.).map(|(k, i)| (k, i.frame)).collect();
        let mut fr: Vec<i64> = used.iter().map(|u| u.1).collect();
        fr.sort_unstable();
        fr.dedup();
        let of = |f: i64| some(&used.iter().filter(|u| u.1 == f).map(|u| names[u.0].clone()).collect::<Vec<_>>());
        let text = if fr.len() > 1 { format!("the items use {} frames of altitude: {}", fr.len(), fr.iter().map(|f| format!("{f} ({}) at item(s) {}", frame_word(*f), of(*f))).collect::<Vec<_>>().join("; ")) } else { format!("every item with an altitude is in frame {}", fr.first().map_or("none".to_string(), |f| format!("{f} ({})", frame_word(*f)))) };
        let mut d = doubts.clone();
        if fr.iter().any(|f| frame_word(*f) == "not known") {
            d.push("a frame of altitude that Pilot does not know is used".to_string());
        }
        if fr.is_empty() {
            d.push("no item has a place or an altitude".to_string());
        }
        // A mission may mix them. Then its altitudes can be compared only through the height of the home.
        let text = match home_height {
            Some(h) if fr == [0, 3] => format!("{text}. The home is at {} m above sea level, so they can be compared", num(h)),
            _ => text,
        };
        let text = match home_height.filter(|_| fr.len() > 1).and_then(|h| above_home(&m.items, &names, h)) {
            Some(each) => format!("{text}. Look at each height: {each}"),
            None => text,
        };
        if fr.contains(&10) && fr.len() > 1 {
            d.push("the plan does not say how high the terrain is, so altitudes above it cannot be compared with the others".to_string());
        } else if fr.contains(&0) && fr.contains(&3) && home_height.is_none() {
            d.push("the mission does not state the height of its home (none, or 0 m), so these altitudes cannot be compared".to_string());
        }
        // The usual slip in a mixed mission: 50 m that were meant above the home, written as 50 m above sea level.
        if let Some(h) = home_height.filter(|_| fr.contains(&0) && fr.len() > 1) {
            let low: Vec<String> = used.iter().filter(|(k, f)| *f == 0 && m.items[*k].alt <= h && !matches!(m.items[*k].command, 21 | 85)).map(|(k, _)| names[*k].clone()).collect();
            if !low.is_empty() {
                d.push(format!("item(s) {} are above sea level in the file, and not higher than the home at {} m: a height above the home may have been meant", some(&low), num(h)));
            }
        }
        checks.push(field::make("Altitude frames", false, &d, text, None));
    }
    // Altitude limits.
    if let Some(fr) = frame {
        let name = "Altitude limits";
        let mut d = doubts.clone();
        // An item with no place (here) still climbs or waits at its altitude, so it is held too.
        let pts: Vec<(usize, &Item)> = m.items.iter().enumerate().filter(|(_, i)| !i.complex() && WITH_PLACE.contains(&i.command))
            // A loiter with no place and altitude 0 waits where and as high as the vehicle is: no altitude to hold.
            .filter(|(_, i)| !(matches!(i.command, 17 | 18 | 19) && !i.has_place() && i.alt == 0.)).collect();
        let empty: Vec<String> = pts.iter().filter(|(_, i)| i.no_alt).map(|(k, _)| names[*k].clone()).collect();
        if !empty.is_empty() {
            d.push(format!("item(s) {} have no altitude in the file (null)", empty.join(", ")));
        }
        // Each item with its altitude in the frame of the limits. Above sea level and above the home meet at the height of the home.
        let mut mine: Vec<(usize, &Item, f64)> = vec![];
        let mut other: Vec<String> = vec![];
        for (k, it) in pts.into_iter().filter(|(_, i)| !i.no_alt) {
            match (it.frame, fr, home_height) {
                (from, to, _) if from == to => mine.push((k, it, it.alt)),
                (0, 3, Some(h)) => mine.push((k, it, it.alt - h)),
                (3, 0, Some(h)) => mine.push((k, it, it.alt + h)),
                _ => other.push(names[k].clone()),
            }
        }
        if !other.is_empty() {
            let why = if home_height.is_none() { " (the mission does not state the height of its home)" } else { "" };
            d.push(format!("item(s) {} are in another altitude frame than the one of the limits and cannot be held to them{why}", some(&other)));
        }
        let said = |k: usize, it: &Item, alt: f64| if it.frame == fr { format!("item {} is at {} m", names[k], num(alt)) } else { format!("item {} is at {} m {}, which is {} m {} with the home at {} m", names[k], num(it.alt), frame_word(it.frame), num(alt), frame_word(fr), num(home_height.unwrap_or(0.))) };
        if mine.is_empty() {
            checks.push(Check::new(name, Res::Not, std::iter::once("no item is in the frame of the limits".to_string()).chain(d).collect::<Vec<_>>().join("; ")));
        } else {
            let lo = alt_min.as_ref().map(|q| q.si);
            let hi = alt_max.as_ref().map(|q| q.si);
            let mut worst: Option<(f64, f64, String)> = None;
            let mut beaten = false;
            for (k, it, alt) in mine.iter().copied() {
                if let Some(h) = hi {
                    let margin = h - alt;
                    beaten |= field::over(alt, h);
                    if worst.as_ref().is_none_or(|w| margin < w.0) {
                        worst = Some((margin, h, format!("{}, at most {} m is allowed", said(k, it, alt), num(h))));
                    }
                }
                if let Some(l) = lo.filter(|_| it.command != 21 && it.command != 85) {
                    let margin = alt - l;
                    beaten |= field::under(alt, l);
                    if worst.as_ref().is_none_or(|w| margin < w.0) {
                        worst = Some((margin, l, format!("{}, at least {} m is wanted", said(k, it, alt), num(l))));
                    }
                }
            }
            if worst.is_none() {
                d.push("no item can be held to the limit".to_string());
            }
            let (margin, limit, words) = worst.unwrap_or((0., 0., "only land items, which are not held to a minimum".to_string()));
            checks.push(field::make(name, beaten, &d, format!("{} item(s) held to the limits; the closest to a limit: {words}", mine.len()), Some((limit - margin * if words.contains("at least") { -1. } else { 1. }, limit, margin, "m"))));
        }
    }
    // Legs.
    let mut points: Vec<(String, (f64, f64), bool)> = vec![];
    if let Some(h) = m.home.filter(|h| h[0] != 0. || h[1] != 0.) {
        points.push(("home".to_string(), (h[0], h[1]), false));
    }
    for (k, it) in m.items.iter().enumerate().filter(|(_, i)| i.is_nav_place()) {
        points.push((format!("item {}", names[k]), (it.lat, it.lon), matches!(it.command, 21 | 22 | 84 | 85)));
    }
    if leg_min.is_some() || leg_max.is_some() {
        let name = "Leg lengths";
        if points.len() < 2 {
            checks.push(Check::new(name, Res::Not, "fewer than 2 points have a place"));
        } else {
            // The climb of a takeoff and the way down to a landing may be 0 m over the ground: they are not held to the shortest leg.
            let legs: Vec<(String, f64, bool)> = points.windows(2).map(|w| (format!("{} to {}", w[0].0, w[1].0), ground(w[0].1, w[1].1), w[1].2)).collect();
            let long = legs.iter().fold(&legs[0], |b, l| if l.1 > b.1 { l } else { b });
            let short = legs.iter().filter(|l| !l.2).min_by(|a, b| a.1.total_cmp(&b.1));
            let mut beaten = false;
            let mut said = format!("{} leg(s) in the order of the file (jumps are not followed); the longest is {} m ({}), the shortest between flight points {}", legs.len(), num(long.1), long.0, short.map_or("is not there".to_string(), |l| format!("{} m ({})", num(l.1), l.0)));
            let mut vals = None;
            if let Some(q) = &leg_max {
                beaten |= field::over(long.1, q.si);
                said += &format!("; at most {} is allowed, margin {} m", q.show(q.si), num(q.si - long.1));
                vals = Some((long.1, q.si, q.si - long.1, "m"));
            }
            let mut open = doubts.clone();
            if let Some(q) = &leg_min {
                if let Some(l) = short {
                    beaten |= field::under(l.1, q.si);
                    said += &format!("; at least {} is wanted, margin {} m (the legs into a takeoff and a landing are not held to it)", q.show(q.si), num(l.1 - q.si));
                    if vals.is_none() {
                        vals = Some((l.1, q.si, l.1 - q.si, "m"));
                    }
                } else {
                    open.push("only legs into a takeoff or a landing: none can be held to --leg-min".to_string());
                }
            }
            checks.push(field::make(name, beaten, &open, said, vals));
        }
    }
    // Fence.
    if let Some(poly) = &fence {
        let name = "Geofence";
        if points.is_empty() {
            checks.push(Check::new(name, Res::Not, "no point has a place"));
        } else {
            let (la0, lo0) = poly[0];
            let r = 6_371_008.8;
            let flat = |p: (f64, f64)| ((p.1 - lo0).to_radians() * la0.to_radians().cos() * r, (p.0 - la0).to_radians() * r);
            let fp: Vec<(f64, f64)> = poly.iter().map(|p| flat(*p)).collect();
            let mut bad: Vec<String> = points.iter().filter(|(_, p, _)| !inside(&fp, flat(*p))).map(|(n, _, _)| format!("{n} is outside")).collect();
            for w in points.windows(2) {
                let (a, b) = (flat(w[0].1), flat(w[1].1));
                if pieces(a, b, &fp).1 {
                    bad.push(format!("the line from {} to {} crosses the fence", w[0].0, w[1].0));
                }
            }
            // A jump and the way back of a return are flown too, and the order of the file does not show them.
            let placed: Vec<(usize, Flat)> = m.items.iter().enumerate().filter(|(_, i)| i.is_nav_place()).map(|(k, i)| (k, flat((i.lat, i.lon)))).collect();
            let home = m.home.filter(|h| h[0] != 0. || h[1] != 0.).map(|h| flat((h[0], h[1])));
            let (ways, lost) = detours(&m, &names, &placed, home);
            bad.extend(ways.iter().filter(|(_, a, b)| pieces(*a, *b, &fp).1).map(|(n, _, _)| format!("the line {n} crosses the fence")));
            let text = if bad.is_empty() { format!("{} point(s) and the lines between them are inside the fence of {} corners (a flat map around the first corner; a point on an edge counts as inside)", points.len(), poly.len()) } else { bad.join("; ") };
            // A line to a spline waypoint is a curve, and a loiter flies a circle: a straight line says nothing of either.
            let mut open = doubts.clone();
            open.extend(lost);
            if home.is_none() {
                open.push("the mission has no home position, so the way from it and back to it is not known".to_string());
            }
            let curved: Vec<String> = m.items.iter().enumerate().filter(|(_, i)| !i.complex() && [17, 18, 19, 31, 82].contains(&i.command)).map(|(k, _)| names[k].clone()).collect();
            if !curved.is_empty() {
                open.push(format!("item(s) {} are spline waypoints or loiters: the curve of a spline and the circle of a loiter can leave the fence, and they were not calculated", curved.join(", ")));
            }
            checks.push(field::make(name, !bad.is_empty(), &open, text, None));
        }
    }
    notes.push("the checks read this file only; nothing here knows the vehicle, its settings or the ground".to_string());
    // An item inside a survey is named by a text such as "4.2", any other by its number.
    let number = |k: usize| names[k].parse::<i64>().map_or_else(|_| json!(names[k]), |n| json!(n));
    let complex: Vec<usize> = whole.items.iter().enumerate().filter(|(_, i)| i.complex()).map(|(k, _)| k + 1).collect();
    let extra = json!({"file": file, "items": whole.items.len(), "items_flown": m.items.len(), "complex_items_not_read": unread, "format": if m.fmt == Fmt::Plan { "plan" } else { "waypoints" }, "unknown_commands": unknown.iter().map(|k| json!({"item": number(*k), "command": m.items[*k].command})).collect::<Vec<_>>(), "complex_items": complex});
    Ok(calc::show("Mission file", &notes, &checks, extra, a.has("--json")))
}

fn convert(a: &Args) -> Result<i32, String> {
    let [_, from, to] = a.pos.as_slice() else { return Err("convert needs two files: pilot mission convert IN OUT".into()) };
    let m = read(from)?;
    if m.cut {
        return Err(format!("{from}: the file ends with no line end, so its last line may be cut: nothing is converted"));
    }
    let want = match std::path::Path::new(to).extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("plan") => Fmt::Plan,
        Some("waypoints" | "wpl" | "txt") => Fmt::Wpl,
        _ => return Err(format!("{to}: the file must end in .plan, .waypoints, .wpl or .txt, so that the format is clear")),
    };
    if std::path::Path::new(to).exists() {
        return Err(format!("{to} is there already: nothing is written over it. Take another name"));
    }
    let (text, told) = if want == Fmt::Plan { plan_text(&m) } else { wpl_text(&m)? };
    // Read what would be written and compare with what was read.
    let back = if want == Fmt::Plan { read_plan(&text, to) } else { read_wpl(&text, to) }?;
    let mut diff = differences(&m, &back);
    if m.items.len() + usize::from(m.home.is_some()) != back.items.len() + usize::from(back.home.is_some()) {
        diff.push(format!("{} item(s) went in, {} came back", m.items.len(), back.items.len()));
    }
    if !diff.is_empty() {
        return Err(format!("{to}: writing would lose or change something, so nothing is written: {}", diff.join("; ")));
    }
    std::fs::write(to, &text).map_err(|e| format!("{to}: {e}"))?;
    let unknown: Vec<String> = m.items.iter().enumerate().filter(|(_, i)| !i.complex() && !KNOWN.contains(&i.command)).map(|(k, i)| format!("item {} (command {})", k + 1, i.command)).collect();
    let mut notes = vec![format!("{from} ({} items{}) written as {to} ({}), read back: the same {} item(s), home and all", m.items.len(), if m.home.is_some() { ", with a home" } else { "" }, if want == Fmt::Plan { "plan" } else { "waypoint file" }, back.items.len())];
    notes.extend(told.clone());
    if !unknown.is_empty() {
        notes.push(format!("kept, and not known to Pilot: {}", unknown.join(", ")));
    }
    let checks = vec![Check::new("Written again", Res::Pass, format!("{} item(s) read back equal", back.items.len()))];
    Ok(calc::show("Mission written", &notes, &checks, json!({"from": from, "to": to, "items": back.items.len(), "told": told, "unknown_commands": unknown}), a.has("--json")))
}

fn compare(a: &Args) -> Result<i32, String> {
    let [_, f1, f2] = a.pos.as_slice() else { return Err("compare needs two files: pilot mission compare A B".into()) };
    let (x, y) = (read(f1)?, read(f2)?);
    for (f, m) in [(f1, &x), (f2, &y)] {
        if m.cut {
            return Err(format!("{f}: the file ends with no line end, so its last line may be cut: nothing is compared"));
        }
    }
    let d = differences(&x, &y);
    if a.has("--json") {
        println!("{:#}", json!({"title": "Missions compared", "result": if d.is_empty() { "same" } else { "different" }, "exit": i32::from(!d.is_empty()), "differences": d, "items": [x.items.len(), y.items.len()]}));
    } else {
        println!("Missions compared: {f1} ({} items) and {f2} ({} items)", x.items.len(), y.items.len());
        if d.is_empty() {
            println!("  the same");
        }
        for l in &d {
            println!("  {l}");
        }
    }
    Ok(i32::from(!d.is_empty()))
}

type Flat = (f64, f64);

/// The places at which the line from a to b meets the polygon, as parts of the line.
fn meets(a: Flat, b: Flat, poly: &[Flat]) -> Vec<f64> {
    let r = (b.0 - a.0, b.1 - a.1);
    let long = r.0 * r.0 + r.1 * r.1;
    let mut out = vec![0., 1.];
    for i in 0..poly.len() {
        let (c, d) = (poly[i], poly[(i + 1) % poly.len()]);
        let s = (d.0 - c.0, d.1 - c.1);
        let q = (c.0 - a.0, c.1 - a.1);
        let under = r.0 * s.1 - r.1 * s.0;
        if under.abs() > 1e-9 {
            let along = (q.0 * s.1 - q.1 * s.0) / under;
            let on = (q.0 * r.1 - q.1 * r.0) / under;
            if (0. ..=1.).contains(&along) && (0. ..=1.).contains(&on) {
                out.push(along);
            }
        }
        // A corner that the line runs through, or an edge that it runs along.
        if long > 0. {
            let along = (q.0 * r.0 + q.1 * r.1) / long;
            if (0. ..=1.).contains(&along) && (q.0 * r.1 - q.1 * r.0).abs() / long.sqrt() < 1e-6 {
                out.push(along);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// Whether the line from a to b has a piece inside the polygon, and whether it has a piece outside it.
fn pieces(a: Flat, b: Flat, poly: &[Flat]) -> (bool, bool) {
    let cuts = meets(a, b, poly);
    let (mut within, mut without) = (false, false);
    for w in cuts.windows(2) {
        if w[1] - w[0] < 1e-9 {
            continue;
        }
        let m = (w[0] + w[1]) / 2.;
        if inside(poly, (a.0 + (b.0 - a.0) * m, a.1 + (b.1 - a.1) * m)) {
            within = true;
        } else {
            without = true;
        }
    }
    (within, without)
}

/// The lines that the order of the file does not show: each jump to where it leads, and the straight way back of a return.
/// With them, why one of them cannot be determined.
fn detours(m: &Mission, names: &[String], placed: &[(usize, Flat)], home: Option<Flat>) -> (Vec<(String, Flat, Flat)>, Vec<String>) {
    let (mut legs, mut doubts) = (vec![], vec![]);
    for (k, it) in m.items.iter().enumerate() {
        let Some(here) = before(placed, home, k) else { continue };
        if it.command == 177 {
            let target = it.p[0].and_then(|v| m.items.iter().position(|o| o.id == Some(v as i64)));
            match target.and_then(|t| placed.iter().find(|p| p.0 >= t)) {
                Some(p) => legs.push((format!("the jump at item {} to item {}", names[k], names[p.0]), here, p.1)),
                None => doubts.push(format!("where the jump at item {} leads cannot be determined", names[k])),
            }
        }
        if let (20, Some(h)) = (it.command, home) {
            legs.push((format!("the return at item {} to the home", names[k]), here, h));
        }
    }
    (legs, doubts)
}

/// Where the vehicle is when it comes to item `k`.
fn before(placed: &[(usize, Flat)], home: Option<Flat>, k: usize) -> Option<Flat> {
    placed.iter().rev().find(|p| p.0 < k).map(|p| p.1).or(home)
}

fn corners(text: &str, flag: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut v = vec![];
    for p in text.split_whitespace() {
        let (la, lo) = p.split_once(',').ok_or_else(|| format!("{flag}: \"{p}\" is written as LAT,LON"))?;
        match (calc::number(la).filter(|x| x.abs() <= 90.), calc::number(lo).filter(|x| x.abs() <= 180.)) {
            (Some(la), Some(lo)) => v.push((la, lo)),
            _ => return Err(format!("{flag}: \"{p}\" is not a place on the Earth")),
        }
    }
    let n = v.len();
    if n < 3 {
        return Err(format!("{flag} needs 3 corners or more"));
    }
    if (0..n).any(|i| v[i] == v[(i + 1) % n]) {
        return Err(format!("{flag}: a corner is written twice in a row (the last one joins the first by itself)"));
    }
    if (0..n).any(|i| (i + 2..n).any(|j| crosses(v[i], v[(i + 1) % n], v[j], v[(j + 1) % n]))) {
        return Err(format!("{flag}: its edges cross each other: write the corners in order around the area"));
    }
    let span = v.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) - v.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    if span > 180. {
        return Err(format!("{flag}: an area across the date line is not supported"));
    }
    Ok(v)
}

fn fence(a: &Args) -> Result<i32, String> {
    let [_, from, to] = a.pos.as_slice() else { return Err("fence needs two files: pilot mission fence IN OUT.plan".into()) };
    let m = read(from)?;
    if m.cut {
        return Err(format!("{from}: the file ends with no line end, so its last line may be cut: nothing is written"));
    }
    let there: Vec<&str> = beside(&m).iter().map(|x| x.0).collect();
    if !there.is_empty() {
        return Err(format!("{from} has {} already: they are not written over", there.join(" and ")));
    }
    if !std::path::Path::new(to).extension().is_some_and(|e| e.eq_ignore_ascii_case("plan")) {
        return Err(format!("{to}: a geofence and rally points go into a .plan file"));
    }
    let area = corners(a.one("--polygon")?.ok_or("--polygon is needed: the corners of the area to stay in")?, "--polygon")?;
    let out_of: Vec<Vec<(f64, f64)>> = a.all("--keep-out").iter().map(|t| corners(t, "--keep-out")).collect::<Result<_, _>>()?;
    let mut rally = vec![];
    for text in a.all("--rally") {
        let (place, height) = text.trim().split_once(char::is_whitespace).ok_or_else(|| format!("--rally is written as \"LAT,LON 30 m\", not \"{text}\""))?;
        let (la, lo) = place.split_once(',').ok_or_else(|| format!("--rally: \"{place}\" is written as LAT,LON"))?;
        let (Some(la), Some(lo)) = (calc::number(la).filter(|x| x.abs() <= 90.), calc::number(lo).filter(|x| x.abs() <= 180.)) else { return Err(format!("--rally: \"{place}\" is not a place on the Earth")) };
        let h = field::positive(field::qty(height.trim(), &[Dim::Length], "--rally")?, "--rally")?.si;
        rally.push((la, lo, h));
    }
    let (la0, lo0) = area[0];
    let r = 6_371_008.8;
    let flat = |p: (f64, f64)| ((p.1 - lo0).to_radians() * la0.to_radians().cos() * r, (p.0 - la0).to_radians() * r);
    let keep: Vec<Flat> = area.iter().map(|p| flat(*p)).collect();
    let avoid: Vec<Vec<Flat>> = out_of.iter().map(|z| z.iter().map(|p| flat(*p)).collect()).collect();
    let mut doubts: Vec<String> = vec![];
    let home = m.home.filter(|h| h[0] != 0. || h[1] != 0.).map(|h| flat((h[0], h[1])));
    if home.is_none() {
        doubts.push("the mission has no home position".to_string());
    }
    let unread: Vec<String> = m.items.iter().enumerate().filter(|(_, i)| i.complex() || !KNOWN.contains(&i.command) && i.has_place()).map(|(k, _)| (k + 1).to_string()).collect();
    if !unread.is_empty() {
        doubts.push(format!("item(s) {} were not read (a survey, a corridor, or a command that Pilot does not know)", unread.join(", ")));
    }
    // A line to a spline waypoint is a curve, and a loiter flies a circle. Neither is calculated here.
    let curved: Vec<String> = m.items.iter().enumerate().filter(|(_, i)| !i.complex() && [17, 18, 19, 31, 82].contains(&i.command)).map(|(k, _)| (k + 1).to_string()).collect();
    if !curved.is_empty() {
        doubts.push(format!("item(s) {} are spline waypoints or loiters: the curve of a spline and the circle of a loiter can leave the area, and they were not calculated", curved.join(", ")));
    }
    let mut points: Vec<(String, Flat)> = home.map(|h| ("home".to_string(), h)).into_iter().collect();
    let placed: Vec<(usize, Flat)> = m.items.iter().enumerate().filter(|(_, i)| i.is_nav_place()).map(|(k, i)| (k, flat((i.lat, i.lon)))).collect();
    points.extend(placed.iter().map(|(k, p)| (format!("item {}", k + 1), *p)));
    let mut legs: Vec<(String, Flat, Flat)> = points.windows(2).map(|w| (format!("{} to {}", w[0].0, w[1].0), w[0].1, w[1].1)).collect();
    let names: Vec<String> = (1..=m.items.len()).map(|n| n.to_string()).collect();
    let (ways, lost) = detours(&m, &names, &placed, home);
    legs.extend(ways);
    doubts.extend(lost);
    for (k, it) in m.items.iter().enumerate() {
        let Some(here) = before(&placed, home, k) else { continue };
        if it.command == 20 {
            let away = |p: &(f64, f64, f64)| { let q = flat((p.0, p.1)); (q.0 - here.0).hypot(q.1 - here.1) };
            if let Some(p) = rally.iter().min_by(|a, b| away(a).total_cmp(&away(b))) {
                legs.push((format!("the return at item {} to the nearest rally point", k + 1), here, flat((p.0, p.1))));
            }
        }
    }
    let mut bad = vec![];
    for (name, p) in &points {
        if !inside(&keep, *p) {
            bad.push(format!("{name} is outside the area"));
        }
        for (z, zone) in avoid.iter().enumerate() {
            if inside(zone, *p) {
                bad.push(format!("{name} is in the area {} to keep out of", z + 1));
            }
        }
    }
    for (name, x, y) in &legs {
        if pieces(*x, *y, &keep).1 {
            bad.push(format!("the line {name} leaves the area"));
        }
        for (z, zone) in avoid.iter().enumerate() {
            if pieces(*x, *y, zone).0 {
                bad.push(format!("the line {name} goes through the area {} to keep out of", z + 1));
            }
        }
    }
    let mut checks = vec![];
    if points.is_empty() {
        checks.push(Check::new("Geofence", Res::Not, "no point of the mission has a place"));
    } else {
        let text = if bad.is_empty() { format!("{} point(s) and {} line(s) are inside the fence", points.len(), legs.len()) } else { bad.join("; ") };
        checks.push(field::make("Geofence", !bad.is_empty(), &doubts, text, None));
    }
    if !rally.is_empty() {
        let wrong: Vec<String> = rally.iter().enumerate().filter(|(_, p)| { let q = flat((p.0, p.1)); !inside(&keep, q) || avoid.iter().any(|z| inside(z, q)) }).map(|(i, _)| format!("rally point {} is outside the area or in one to keep out of", i + 1)).collect();
        let text = if wrong.is_empty() { format!("{} rally point(s) are inside the fence", rally.len()) } else { wrong.join("; ") };
        checks.push(field::make("Rally points", !wrong.is_empty(), &[], text, None));
    }
    let mut notes = vec![];
    if checks.iter().any(|c| c.res == Res::Fail) {
        notes.push(format!("{to} was not written"));
    } else {
        let (text, told) = plan_text(&m);
        let back = read_plan(&text, to)?;
        let lost = differences(&m, &back);
        if !lost.is_empty() {
            return Err(format!("{to}: writing would lose or change something, so nothing is written: {}", lost.join("; ")));
        }
        let mut doc: Value = serde_json::from_str(&text).map_err(|e| format!("{to}: {e}"))?;
        let polygon = |inclusion: bool, v: &[(f64, f64)]| json!({"inclusion": inclusion, "polygon": v.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(), "version": 1});
        let polygons: Vec<Value> = std::iter::once(polygon(true, &area)).chain(out_of.iter().map(|z| polygon(false, z))).collect();
        doc["geoFence"] = json!({"circles": [], "polygons": polygons, "version": 2});
        doc["rallyPoints"] = json!({"points": rally.iter().map(|p| json!([p.0, p.1, p.2])).collect::<Vec<_>>(), "version": 2});
        let text = serde_json::to_string_pretty(&doc).map_err(|e| format!("{to}: {e}"))? + "\n";
        std::fs::File::create_new(to).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{to} was not written: {e}"))?;
        notes.push(format!("{to} written with {} fence area(s) and {} rally point(s)", 1 + out_of.len(), rally.len()));
        notes.extend(told);
    }
    Ok(calc::show("Geofence and rally points", &notes, &checks, json!({"from": from, "to": to}), a.has("--json")))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--alt-frame", "--alt-min", "--alt-max", "--leg-min", "--leg-max", "--fence", "--polygon", "--keep-out", "--rally", "--speed", "--climb", "--sink", "--wind", "--home", "--return-height", "--max-time", "--max-distance", "--max-height", "--battery", "--power", "--reserve", "--out"], &["--json"])?;
    // A flag of one command is never taken and then not used by another.
    let of_fence = |k: &str| ["--polygon", "--keep-out", "--rally"].contains(&k);
    let verb = a.pos.first().map(String::as_str);
    let of_check = |k: &str| ["--alt-frame", "--alt-min", "--alt-max", "--leg-min", "--leg-max", "--fence"].contains(&k);
    let belongs = |k: &str| match verb {
        Some("fence") => of_fence(k),
        Some("fly") => !of_fence(k) && !of_check(k),
        _ => of_check(k),
    };
    if let Some((k, _)) = a.opts.iter().find(|(k, _)| !belongs(k)) {
        return Err(format!("{k} does not belong to mission {}", verb.unwrap_or("")));
    }
    match verb {
        Some("fence") => fence(&a),
        Some("check") => check(&a),
        Some("convert") => convert(&a),
        Some("compare") => compare(&a),
        Some("fly") => fly::run(&a),
        _ => Err("say what to do: pilot mission check FILE, pilot mission fly FILE, pilot mission convert IN OUT, pilot mission compare A B or pilot mission fence IN OUT.plan".into()),
    }
}
