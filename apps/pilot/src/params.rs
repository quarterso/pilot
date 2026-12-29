//! Files with the settings of an autopilot, as QGroundControl, Mission Planner and the autopilots write them. They are
//! read, held against a flight or against each other, and written again in the form that the other program wants.

use std::collections::BTreeMap;

pub type Params = BTreeMap<String, f64>;

/// The MAVLink type of each setting, as MAV_PARAM_TYPE counts them: 1 to 8 are whole numbers (6 is INT32), 9 is REAL32,
/// 10 is REAL64 (MAVLink common.xml, opened 2026-12-24).
pub type Types = BTreeMap<String, u8>;

/// What a file of settings holds.
#[derive(Debug, Clone, Default)]
pub struct Rows {
    pub params: Params,
    /// The names that the file gives a whole-number type.
    pub whole: std::collections::BTreeSet<String>,
    /// The type of each setting, where the file says it. Only the five columns of QGroundControl do.
    pub types: Types,
    /// The vehicle and the component of the rows, where the file says them.
    pub owners: std::collections::BTreeSet<(u32, u32)>,
}

/// Whether a text is a name of a setting that every program reads: capitals, digits and underscores, 32 at most.
pub fn is_name(s: &str) -> bool {
    s.len() <= 32 && s.starts_with(|c: char| c.is_ascii_uppercase()) && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Reads "NAME,value", "NAME value" and the five columns of QGroundControl.
pub fn read(text: &str) -> Result<Params, String> {
    read_typed(text).map(|r| r.0)
}

/// The same, and the names that a QGroundControl file gives a whole-number type (1 to 8: the integers of MAVLink).
pub fn read_typed(text: &str) -> Result<(Params, std::collections::BTreeSet<String>), String> {
    read_rows(text).map(|r| (r.params, r.whole))
}

/// The same with the type of each setting and the vehicle and component it belongs to.
pub fn read_rows(text: &str) -> Result<Rows, String> {
    let mut out = Params::new();
    let mut whole = std::collections::BTreeSet::new();
    let (mut types, mut owners) = (Types::new(), std::collections::BTreeSet::new());
    for (n, line) in text.lines().enumerate() {
        let l = line.split('#').next().unwrap_or("").trim();
        if l.is_empty() {
            continue;
        }
        let w: Vec<&str> = l.split(|c: char| c == ',' || c == '=' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
        let found = match w.as_slice() {
            // Vehicle, component, name, value, type.
            [a, b, k, v, t] if a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok() && is_name(k) => {
                owners.extend(a.parse::<u32>().ok().zip(b.parse::<u32>().ok()));
                Some((k, v, t.parse::<u8>().ok()))
            }
            // Two words only: a third one is the rest of a number with a decimal comma (0,135), which would be read as 0.
            [k, v] if is_name(k) => Some((k, v, None)),
            _ => None,
        };
        match found.and_then(|(k, v, i)| v.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| (k.to_string(), v, i))) {
            Some((k, v, ty)) => {
                // A name written twice with two values: one of them would be lost, and nobody can say which was meant.
                if out.get(&k).is_some_and(|old| *old != v) {
                    return Err(format!("line {}: {k} is written twice, with two values", n + 1));
                }
                if ty.is_some_and(|t| (1..=8).contains(&t)) { whole.insert(k.clone()); } else { whole.remove(&k); }
                match ty.filter(|t| (1..=10).contains(t)) {
                    Some(t) => _ = types.insert(k.clone(), t),
                    None => _ = types.remove(&k),
                }
                out.insert(k, v);
            }
            None => return Err(format!("line {} is no setting: {}", n + 1, l.chars().take(60).collect::<String>())),
        }
    }
    if out.is_empty() {
        return Err("there is no setting in it".into());
    }
    Ok(Rows { params: out, whole, types, owners })
}

/// For Mission Planner, MAVProxy and ArduPilot: "NAME,value".
pub fn ardupilot(p: &Params) -> String {
    p.iter().map(|(k, v)| format!("{k},{}\n", number(*v))).collect()
}

/// For QGroundControl, for the vehicle and component of `owner`. QGroundControl refuses a file of a different vehicle, and
/// ignores each setting whose component or type is not the one of the vehicle (ParameterManager::readParametersFromStream,
/// v4.3.0, opened 2026-12-24). So a type is never guessed: without it nothing is written.
pub fn qground(p: &Params, types: &Types, owner: (u32, u32)) -> Result<String, String> {
    let missing: Vec<&str> = p.keys().filter(|k| !types.contains_key(*k)).map(String::as_str).collect();
    if !missing.is_empty() {
        let some = missing.iter().take(3).copied().collect::<Vec<_>>().join(", ");
        return Err(format!("the type of {} parameter(s) is not known ({some}{}), and QGroundControl ignores a parameter whose type does not match, so nothing was written. Write a .param file for Mission Planner, or start from a .params file that QGroundControl saved", missing.len(), if missing.len() > 3 { " and more" } else { "" }));
    }
    let (vehicle, component) = owner;
    let mut out = format!("# Onboard parameters for Vehicle {vehicle}\n#\n# Vehicle-Id Component-Id Name Value Type\n");
    for (k, v) in p {
        let ty = types[k];
        let range = match ty {
            1 => Some((0., 255.)),
            2 => Some((-128., 127.)),
            3 => Some((0., 65_535.)),
            4 => Some((-32_768., 32_767.)),
            5 => Some((0., 4_294_967_295.)),
            6 => Some((-2_147_483_648., 2_147_483_647.)),
            // Beyond 2^53 a double does not hold every whole number.
            7 => Some((0., 9_007_199_254_740_992.)),
            8 => Some((-9_007_199_254_740_992., 9_007_199_254_740_992.)),
            9 | 10 => None,
            _ => return Err(format!("{k} has the type {ty}, which is not a type of MAVLink, so nothing was written")),
        };
        let value = match range {
            Some((lo, hi)) if v.fract() == 0. && (lo..=hi).contains(v) => format!("{}", *v as i64),
            Some(_) => return Err(format!("{k} is {}, which does not fit its whole-number type {ty}, so nothing was written", shown(*v))),
            None => number(*v),
        };
        out += &format!("{vehicle}\t{component}\t{k}\t{value}\t{ty}\n");
    }
    Ok(out)
}

fn id(p: &Params, n: &str) -> Option<u32> {
    p.get(n).filter(|v| v.fract() == 0. && (1. ..=255.).contains(*v)).map(|v| *v as u32)
}

/// The system ID that PX4 and ArduPilot keep as a setting. ArduPilot's SYSID_THISMAV is MAV_SYSID in its newer versions
/// (ArduCopter Parameters.cpp, master, opened 2026-12-24).
fn own_id(p: &Params) -> Option<u32> {
    ["MAV_SYS_ID", "SYSID_THISMAV", "MAV_SYSID"].iter().find_map(|n| id(p, n))
}

/// The vehicles that a set of settings belongs to: as its rows say, else by its own system ID. Empty when neither says it.
pub(crate) fn vehicles(owners: &std::collections::BTreeSet<(u32, u32)>, p: &Params) -> std::collections::BTreeSet<u32> {
    if owners.is_empty() { own_id(p).into_iter().collect() } else { owners.iter().map(|o| o.0).collect() }
}

/// The vehicle and component of a set of settings, and a note when they are assumed. An error when there is more than one.
pub fn owner(owners: &std::collections::BTreeSet<(u32, u32)>, p: &Params) -> Result<((u32, u32), Option<String>), String> {
    match owners.iter().copied().collect::<Vec<_>>().as_slice() {
        [one] => Ok((*one, None)),
        // The component of an autopilot is 1.
        [] => Ok(match own_id(p) {
            Some(s) => ((s, id(p, "MAV_COMP_ID").unwrap_or(1)), None),
            None => ((1, 1), Some("the system ID of the vehicle is not known. 1 assumed. QGroundControl refuses the file for a vehicle with a different ID".into())),
        }),
        many => Err(format!("the settings belong to {} different components ({}), so nothing was written", many.len(), many.iter().map(|(v, c)| format!("vehicle {v} component {c}")).collect::<Vec<_>>().join(", "))),
    }
}

/// A setting that the other programs cannot read back whole: a name they do not take, or a value that is no number.
pub fn unwritable(p: &Params) -> Result<(), String> {
    for (k, v) in p {
        if !is_name(k) {
            return Err(format!("{k} is not a name that the other programs read (capitals, digits and _), so nothing was written"));
        }
        if !v.is_finite() {
            return Err(format!("{k} is {v}, not a number, so nothing was written"));
        }
        if !(*v as f32).is_finite() {
            return Err(format!("{k} is {}, too large for a parameter, which is a single float, so nothing was written", shown(*v)));
        }
    }
    Ok(())
}

/// As short as it can be without becoming another number: settings are single floats in the vehicle.
fn number(v: f64) -> String {
    let f = v as f32;
    if f64::from(f) == v { format!("{f}") } else { format!("{v}") }
}

/// Whether two settings are the same for a vehicle. A fraction is kept as a single float, so its last digits do not count. Two
/// whole numbers are the same only when they are equal: a device ID or a bit mask that differs by 1 is a different one. Beyond
/// the largest UINT32 no ID and no mask of 32 bits is left, so there both are floats: 1e12 is 999999995904 in a vehicle.
/// Numbers too large for a single float have no such text, and 1e300 and 2e300 stay two.
pub fn same(a: f64, b: f64) -> bool {
    a == b || a.abs().min(b.abs()) > f64::from(u32::MAX) && (a as f32).is_finite() && a as f32 == b as f32 || !(a.fract() == 0. && b.fract() == 0.) && (a - b).abs() <= a.abs().max(b.abs()) * 1.2e-7
}

/// The name, what it was, what it is.
pub fn changes(a: &Params, b: &Params) -> Vec<(String, Option<f64>, Option<f64>)> {
    let names: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    names.into_iter().filter_map(|n| {
        let (x, y) = (a.get(n).copied(), b.get(n).copied());
        match (x, y) { (Some(p), Some(q)) if same(p, q) => None, _ => Some((n.clone(), x, y)) }
    }).collect()
}

/// A value for a person: as short as it can be without becoming another number, and in powers of ten when it is very large
/// or very small.
pub fn shown(v: f64) -> String {
    let f = v as f32;
    let exact = f64::from(f) == v;
    let big = v != 0. && !(1e-9..1e15).contains(&v.abs());
    match (exact, big) {
        (true, true) => format!("{f:e}"),
        (true, false) => format!("{f}"),
        (false, true) => format!("{v:e}"),
        (false, false) => format!("{v}"),
    }
}

/// A file of settings, or a log with the settings it recorded.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub name: String,
    pub params: Params,
    pub whole: std::collections::BTreeSet<String>,
    pub types: Types,
    pub owners: std::collections::BTreeSet<(u32, u32)>,
    pub changed: Vec<crate::log::Setting>,
    pub is_log: bool,
    /// How many bytes at the end of a log could not be read, and how large it is.
    pub unread: Option<(usize, usize)>,
    /// Why a file of settings may be cut at its end.
    pub cut: Option<String>,
    /// Settings whose value the log has and that cannot be determined.
    pub lost: Vec<String>,
    /// Why a change of a setting may be missing from a log: dropouts or damaged bytes.
    pub holes: Option<String>,
    /// Why neither the first nor the last value of a telemetry log can be determined, and how many settings it lacks.
    pub telemetry: Option<String>,
    /// A telemetry log with fewer settings than the vehicle has: how many it holds, and how many there are.
    pub part: Option<(usize, usize)>,
}

/// Which values of a log are written: those at its start or those at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Start,
    End,
}

/// What a file of settings is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// .param, for ArduPilot and Mission Planner.
    ArduPilot,
    /// .params, for QGroundControl.
    QGroundControl,
}

/// The first words of a line in a written file that a person has to see.
pub const WARNING: &str = "# Warning: ";

const CHOOSE: &str = "Choose the values at the start or at the end of the log";

/// The text of a file of settings, and what has to be said with it. This is the one way out of Pilot for a whole set: the
/// file goes into an aircraft, so what cannot be written with confidence is refused with the reason. `at` is None when nobody
/// has chosen between the start and the end of the log; that is refused when the two differ.
pub fn export(l: &Loaded, at: Option<At>, form: Form) -> Result<(String, Vec<String>), String> {
    if l.params.is_empty() {
        return Err(format!("{}: it holds no settings, so there is nothing to write", l.name));
    }
    // A list that is not whole, or a gain from after it was changed, would be loaded as if it were the vehicle's own set.
    if let Some(t) = &l.telemetry {
        return Err(format!("{}: {t}. Nothing was written: this file goes into an aircraft. Save the parameters of the vehicle with the ground station, or use the log of the flight controller", l.name));
    }
    if let Some(c) = l.doubts().first() {
        return Err(format!("{c}, so nothing was written: this file goes into an aircraft"));
    }
    let ended = l.ended();
    let moved: Vec<String> = changes(&l.params, &ended).into_iter().filter_map(|(n, a, b)| Some(format!("{n} from {} to {}", shown(a?), shown(b?)))).collect();
    if at.is_none() && !moved.is_empty() {
        let more = if moved.len() > 5 { format!(" and {} more", moved.len() - 5) } else { String::new() };
        return Err(format!("{} changed during the log: {}{more}. {CHOOSE}. Nothing was written", many(moved.len(), "parameter", "parameters"), moved.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
    }
    let p = if at == Some(At::End) {
        if let Some(h) = &l.holes {
            return Err(format!("{}: {h}, so the values at the end of the log cannot be determined, and nothing was written", l.name));
        }
        ended
    } else {
        l.params.clone()
    };
    unwritable(&p).map_err(|e| format!("{}: {e}", l.name))?;
    let mut notes = vec![];
    if let (None, Some(h)) = (at, &l.holes) {
        notes.push(format!("{}: {h}. The values are those at the start of the log", l.name));
    }
    // A .param file has no column for the component, so settings of two would be mixed in it.
    let (who, assumed) = owner(&l.owners, &p).map_err(|e| format!("{}: {e}", l.name))?;
    let text = match form {
        Form::ArduPilot => ardupilot(&p),
        Form::QGroundControl => {
            notes.extend(assumed);
            qground(&p, &l.types, who).map_err(|e| format!("{}: {e}", l.name))?
        }
    };
    // Both programs pass over a line that begins with #. QGroundControl: readParametersFromStream, v4.3.0.
    let own: Vec<&str> = p.keys().map(String::as_str).filter(|n| of_one_airframe(n)).collect();
    if own.is_empty() {
        return Ok((text, notes));
    }
    let warning = format!("{} of these parameters are sensor calibrations or device IDs of this one vehicle ({}{}). Do not load this file into a different vehicle.", own.len(), own.iter().take(3).copied().collect::<Vec<_>>().join(", "), if own.len() > 3 { " and more" } else { "" });
    let text = format!("{WARNING}{warning}\n{text}");
    notes.push(warning.trim_end_matches('.').to_string());
    Ok((text, notes))
}

/// A sensor calibration or the ID of a sensor: true for one airframe only, and only until a sensor is changed. COMPASS_PRIO1_ID
/// (AP_Compass.cpp, Copter-4.5) and TC_A0_ID (PX4 v1.14.0) hold device IDs too (opened 2026-12-24).
pub(crate) fn of_one_airframe(n: &str) -> bool {
    crate::since::is_calibration(n) || n.contains("DEV_ID") || n.contains("DEVID") || n.ends_with("_ID") && ["INS_ACC", "INS_GYR", "COMPASS_PRIO", "TC_"].iter().any(|p| n.starts_with(p))
}

impl Loaded {
    /// The settings of a log that was read.
    pub fn of_log(name: String, log: &crate::log::FlightLog) -> Loaded {
        let mut holes = vec![];
        if !log.gaps.is_empty() {
            holes.push(format!("the log has {} dropout(s), so a change may be missing", log.gaps.len()));
        }
        if log.torn > 0 {
            holes.push(format!("{} bytes of the log are damaged, so a change may be missing", log.torn));
        }
        let (have, of) = (log.params.len(), log.params_of.unwrap_or(0));
        let part = (crate::tlog::telemetry(log) && have + log.params_unread.len() < of).then_some((have, of));
        let telemetry = crate::tlog::telemetry(log).then(|| format!("a telemetry log has only the parameters that were sent over the radio link{}. A change can be missing, and the first value sent can be from after a change, so the values at the start and at the end of the log cannot be determined", part.map_or(String::new(), |(n, of)| format!(" ({n} of {of})"))));
        Loaded {
            name,
            params: log.params.clone(),
            whole: log.whole.clone(),
            types: log.param_types.clone(),
            owners: log.owner.iter().map(|(v, c)| (u32::from(*v), u32::from(*c))).collect(),
            changed: log.changed.clone(),
            is_log: true,
            unread: log.unread.map(|u| (u.bytes, u.of)),
            cut: None,
            lost: log.params_unread.clone(),
            holes: (!holes.is_empty()).then(|| holes.join(", and ")),
            telemetry,
            part,
        }
    }

    /// The settings at the end of a log: those it began with, and every change after that.
    pub fn ended(&self) -> Params {
        let mut p = self.params.clone();
        self.changed.iter().for_each(|c| _ = p.insert(c.name.clone(), c.to));
        p
    }

    /// What may be missing or wrong in these settings, so that no answer can be a clean one.
    pub fn doubts(&self) -> Vec<String> {
        let mut v = vec![];
        if !self.lost.is_empty() {
            v.push(format!("{}: the value of {} parameter(s) cannot be determined ({}{})", self.name, self.lost.len(), self.lost.iter().take(5).cloned().collect::<Vec<_>>().join(", "), if self.lost.len() > 5 { " and more" } else { "" }));
        }
        if let Some((n, of)) = self.part {
            v.push(format!("{}: only {n} of the {of} parameters of the vehicle were sent over the radio link", self.name));
        }
        if let Some(c) = &self.cut {
            v.push(format!("{}: {c}", self.name));
        }
        if let Some((b, of)) = self.unread {
            v.push(format!("{}: the end of the log could not be read ({b} of {of} bytes), so it may miss settings, and a change at the end", self.name));
        }
        v
    }

    /// Which value of a setting a log gives: the one it began with. What changed while it ran is said.
    pub fn began(&self) -> Option<String> {
        if self.telemetry.is_some() {
            return Some(format!("{}: the values are the first that were sent over the radio link, which can be from after a change", self.name));
        }
        if self.changed.is_empty() {
            return None;
        }
        let mut last: BTreeMap<&str, f64> = BTreeMap::new();
        self.changed.iter().for_each(|c| _ = last.insert(c.name.as_str(), c.to));
        let all: Vec<String> = last.iter().map(|(n, v)| format!("{n} (ended as {})", shown(*v))).collect();
        Some(format!("{}: the values are those the log began with, not those at its end. Changed while it ran: {}", self.name, all.join(", ")))
    }
}

/// Whether a file of settings ends inside its last row: no line end after it, so a value (or a type) may be cut.
pub fn cut_reason(text: &str) -> Option<String> {
    if text.is_empty() || text.ends_with('\n') {
        return None;
    }
    let l = text.lines().last()?.split('#').next().unwrap_or("").trim();
    if l.is_empty() {
        return None;
    }
    let words = l.split(|c: char| c == ',' || c == '=' || c.is_whitespace()).filter(|w| !w.is_empty()).count();
    Some(if words == 5 {
        "its last row has no line end, so its type may be cut (a 10, a float, would read as 1, a whole number). The value before it is whole".into()
    } else {
        "its last row has no line end, so its value may be cut (0.25 would read as 0.2), or its name".into()
    })
}

/// A file that ends in .param or .params is a file of settings; any other is read as a log.
pub fn load(path: &std::path::Path) -> Result<Loaded, String> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "param" || ext == "params" {
        let text = quarter_report::read_text(path, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
        let r = read_rows(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok(Loaded { name, params: r.params, whole: r.whole, types: r.types, owners: r.owners, changed: vec![], is_log: false, unread: None, cut: cut_reason(&text), lost: vec![], holes: None, telemetry: None, part: None });
    }
    let bytes = quarter_report::read_file(path, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.is_empty() {
        return Err(format!("{}: it is empty", path.display()));
    }
    let mut log = crate::log::read_opened(path, &bytes, None).map_err(|e| format!("{}: {}", path.display(), e.message))?;
    // A change is told at the same second as in the window.
    crate::flight::from_start(&mut log);
    Ok(Loaded::of_log(name, &log))
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// `pilot params LOG [--json]`, `pilot params A B [--json]` and `pilot params SRC --write OUT.param|OUT.params`. The code to end with, or why not.
pub fn cli(args: &[String]) -> Result<i32, String> {
    use serde_json::json;
    let (mut files, mut as_json, mut write, mut values) = (vec![], false, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => as_json = true,
            "--write" => write = Some(std::path::PathBuf::from(it.next().ok_or("--write needs a file")?)),
            "--values" => values = Some(match it.next().map(String::as_str) {
                Some("start") => At::Start,
                Some("end") => At::End,
                _ => return Err("--values is start or end: the values at the start or at the end of the log".into()),
            }),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ => files.push(std::path::PathBuf::from(a)),
        }
    }
    if values.is_some() && write.is_none() {
        return Err("--values belongs to --write".into());
    }
    match (files.len(), write) {
        // The settings that were changed while the log ran.
        (1, None) => {
            let l = load(&files[0])?;
            if !l.is_log {
                return Err(format!("{}: a settings file is no log, so nothing changed while it ran. Give a log, or two files to compare", files[0].display()));
            }
            let silent = l.params.is_empty() && l.changed.is_empty();
            let at = |t: f64| shown((t * 1e3).round() / 1e3);
            let mut out = String::new();
            let mut note = None;
            if silent {
                note = Some("this log holds no settings, so a change cannot be seen".to_string());
                out += "Not checked: this log holds no settings, so a change cannot be seen.\n";
            } else if l.changed.is_empty() && (l.telemetry.is_some() || l.holes.is_some()) {
                out += &format!("No change of a setting was seen ({} recorded).\n", many(l.params.len(), "setting", "settings"));
            } else if l.changed.is_empty() {
                out += &format!("No setting changed while the log ran ({} recorded).\n", many(l.params.len(), "setting", "settings"));
            } else {
                out += &format!("{} changed while the log ran:\n", many(l.changed.len(), "setting", "settings"));
                for c in &l.changed {
                    out += &format!("  {}: {} -> {} at {} s\n", c.name, shown(c.from), shown(c.to), at(c.t));
                }
            }
            if let Some((b, of)) = l.unread {
                let why = format!("the end of the file could not be read ({b} of {of} bytes), so a later change may be missing");
                out += &format!("Not checked: {why}.\n");
                note.get_or_insert(why);
            }
            if let Some(h) = l.holes.as_ref().filter(|_| !silent) {
                out += &format!("Not checked: {h}.\n");
                note.get_or_insert_with(|| h.clone());
            }
            if let Some(t) = l.telemetry.as_ref().filter(|_| !silent) {
                out += &format!("Not checked: {t}.\n");
                note.get_or_insert_with(|| t.clone());
            }
            let code = if note.is_some() { 5 } else { 0 };
            if as_json {
                let c: Vec<_> = l.changed.iter().map(|c| json!({"name": c.name, "from": c.from, "to": c.to, "at_s": c.t})).collect();
                println!("{:#}", json!({"log": l.name, "recorded": l.params.len(), "changed_in_log": c, "not_checked": note, "exit": code}));
            } else {
                print!("{out}");
            }
            Ok(code)
        }
        // Two files, or logs, side by side.
        (2, None) => {
            let (mut a, mut b) = (load(&files[0])?, load(&files[1])?);
            // Two files of one name in two folders: the name alone would not say which one is meant.
            if a.name == b.name {
                (a.name, b.name) = (files[0].display().to_string(), files[1].display().to_string());
            }
            for l in [&a, &b] {
                if l.params.is_empty() {
                    let why = format!("{} holds no settings, so nothing can be compared", l.name);
                    if as_json {
                        println!("{:#}", json!({"not_checked": why, "exit": 5}));
                    } else {
                        println!("Not compared: {why}.");
                    }
                    return Ok(5);
                }
            }
            let d = crate::config::diff(&a.params, &b.params);
            let differ = !(d.changed.is_empty() && d.new.is_empty() && d.gone.is_empty());
            let doubts: Vec<String> = a.doubts().into_iter().chain(b.doubts()).collect();
            let notes: Vec<String> = a.began().into_iter().chain(b.began()).collect();
            // A file that may be cut, or a log that may miss settings, is never "the same".
            let code = if differ { 1 } else if doubts.is_empty() { 0 } else { 5 };
            if as_json {
                let pair = |n: &str, x: Option<f64>, y: Option<f64>| json!({"name": n, "a": x, "b": y});
                println!("{:#}", json!({
                    "a": a.name, "b": b.name,
                    "changed": d.changed.iter().map(|(n, x, y)| pair(n, Some(*x), Some(*y))).collect::<Vec<_>>(),
                    "only_in_a": d.gone.iter().map(|(n, x)| pair(n, Some(*x), None)).collect::<Vec<_>>(),
                    "only_in_b": d.new.iter().map(|(n, y)| pair(n, None, Some(*y))).collect::<Vec<_>>(),
                    "same": d.same, "not_checked": doubts, "notes": notes, "exit": code,
                }));
                return Ok(code);
            }
            if !differ && doubts.is_empty() {
                println!("The two files have the same settings ({}).", many(d.same, "setting", "settings"));
            } else if !differ {
                println!("No difference was seen in the settings that were read, but this is not checked:");
            } else {
                for (n, x, y) in &d.changed {
                    println!("changed: {n} {} -> {}", shown(*x), shown(*y));
                }
                for (n, x) in &d.gone {
                    println!("only in {}: {n} {}", a.name, shown(*x));
                }
                for (n, y) in &d.new {
                    println!("only in {}: {n} {}", b.name, shown(*y));
                }
                println!("{} changed, {} only in {}, {} only in {}, {} the same.", d.changed.len(), d.gone.len(), a.name, d.new.len(), b.name, d.same);
            }
            doubts.iter().for_each(|c| println!("Not checked: {c}."));
            notes.iter().for_each(|c| println!("Note: {c}."));
            Ok(code)
        }
        // The settings written as a file for another program.
        (1, Some(out)) => {
            let ext = out.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ext != "param" && ext != "params" {
                return Err(format!("{} ends with neither .param (ArduPilot, Mission Planner) nor .params (QGroundControl)", out.display()));
            }
            let l = load(&files[0])?;
            let form = if ext == "param" { Form::ArduPilot } else { Form::QGroundControl };
            // Without --values a log in which a setting changed is refused: the old gain is never the silent choice.
            let (text, notes) = export(&l, values, form).map_err(|e| e.replace(CHOOSE, "Choose with --values start or --values end"))?;
            std::fs::File::create_new(&out).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())).map_err(|e| format!("{} was not written: {e}", out.display()))?;
            let form = if form == Form::ArduPilot { "ArduPilot" } else { "QGroundControl" };
            println!("Wrote {} to {} ({form}).", many(l.params.len(), "setting", "settings"), out.display());
            match values {
                _ if l.changed.is_empty() => {}
                Some(At::Start) => l.began().into_iter().for_each(|n| println!("Note: {n}.")),
                Some(At::End) => println!("Note: {}: the values are those at the end of the log.", l.name),
                None => println!("Note: {}: settings changed while it ran and were set back, so its start and its end have the same values.", l.name),
            }
            notes.iter().for_each(|n| println!("Note: {n}."));
            Ok(0)
        }
        _ => Err("want one log, two files to compare, or one file with --write OUT.param or OUT.params".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_three_programs_are_read() {
        let p = read("#NOTE: 12/13/2026\nATC_RAT_RLL_P,0.135\nBATT_CAPACITY,5200\nARMING_CHECK 1 # all\n").unwrap();
        assert_eq!((p["ATC_RAT_RLL_P"], p["BATT_CAPACITY"], p["ARMING_CHECK"]), (0.135, 5200., 1.));
        let q = read("# Onboard parameters for Vehicle 1\n# Vehicle-Id Component-Id Name Value Type\n1\t1\tBAT1_N_CELLS\t4\t6\n1\t1\tMC_ROLLRATE_P\t0.150000005960464478\t9\n").unwrap();
        assert_eq!((q["BAT1_N_CELLS"], q.len()), (4., 2));
        assert_eq!(read(&ardupilot(&p)).unwrap(), p);
        let types = Types::from([("BAT1_N_CELLS".to_string(), 6), ("MC_ROLLRATE_P".to_string(), 9)]);
        assert!(changes(&read(&qground(&q, &types, (1, 1)).unwrap()).unwrap(), &q).is_empty());
        assert!(read("hello world\n").unwrap_err().starts_with("line 1"));
        assert!(read("# nothing\n").is_err() && read("MC_ROLL_P,abc\n").is_err());
    }

    /// QGroundControl ignores a setting whose type, vehicle or component is not the one it has. All three come back as read.
    #[test]
    fn a_file_of_qgroundcontrol_keeps_type_vehicle_and_component() {
        let text = "# Onboard parameters for Vehicle 2\n#\n# Vehicle-Id Component-Id Name Value Type\n2\t1\tBATT_MONITOR\t4\t2\n2\t1\tNEG\t-1\t6\n2\t1\tPI\t3.5\t9\n";
        let r = read_rows(text).unwrap();
        let (who, note) = owner(&r.owners, &r.params).unwrap();
        assert_eq!((who, note), ((2, 1), None));
        assert_eq!(qground(&r.params, &r.types, who).unwrap(), text);
    }

    #[test]
    fn what_qgroundcontrol_would_ignore_is_not_written() {
        let p = read("CELLS,4\n").unwrap();
        assert!(qground(&p, &Types::new(), (1, 1)).unwrap_err().contains("CELLS"), "no type known");
        let half = read("CELLS,4.5\n").unwrap();
        assert!(qground(&half, &Types::from([("CELLS".to_string(), 6)]), (1, 1)).unwrap_err().contains("does not fit"));
        let big = read("CELLS,300\n").unwrap();
        assert!(qground(&big, &Types::from([("CELLS".to_string(), 1)]), (1, 1)).unwrap_err().contains("does not fit"));
        let two = read_rows("1\t1\tA\t4\t6\n1\t2\tB\t4\t6\n").unwrap();
        assert!(owner(&two.owners, &two.params).unwrap_err().contains("different components"));
        // A log of PX4 gives its ID as a setting. Without one, 1 is assumed and said.
        let none = std::collections::BTreeSet::new();
        assert_eq!(owner(&none, &read("MAV_SYS_ID,7\n").unwrap()).unwrap(), ((7, 1), None));
        assert!(owner(&none, &p).unwrap().1.unwrap().contains("1 assumed"));
    }

    fn flown() -> Loaded {
        let mut log = crate::log::FlightLog { stack: "PX4", ..Default::default() };
        for (n, v, t) in [("MC_ROLLRATE_P", 0.15, 9), ("BAT1_N_CELLS", 4., 6), ("MAV_SYS_ID", 1., 6)] {
            log.params.insert(n.into(), v);
            log.param_types.insert(n.into(), t);
        }
        Loaded::of_log("f.ulg".into(), &log)
    }

    /// 0.15 at the start, set to 0.11 in flight because it oscillated. Which of the two is written is the choice of a person.
    #[test]
    fn a_gain_tuned_in_flight_is_not_written_without_a_choice() {
        let mut l = flown();
        assert!(export(&l, None, Form::QGroundControl).is_ok(), "nothing changed, so there is nothing to choose");
        l.changed.push(crate::log::Setting { t: 60., name: "MC_ROLLRATE_P".into(), from: 0.15, to: 0.11 });
        let why = export(&l, None, Form::QGroundControl).unwrap_err();
        assert!(why.contains("MC_ROLLRATE_P from 0.15 to 0.11") && why.contains("Nothing was written"), "{why}");
        let of = |at| read(&export(&l, Some(at), Form::QGroundControl).unwrap().0).unwrap()["MC_ROLLRATE_P"];
        assert_eq!((of(At::Start), of(At::End)), (0.15, 0.11));
        // A dropout may hide a later change, so the end of the log is not known.
        l.holes = Some("the log has 1 dropout(s), so a change may be missing".into());
        assert!(export(&l, Some(At::End), Form::QGroundControl).unwrap_err().contains("cannot be determined"));
        assert!(export(&l, Some(At::Start), Form::QGroundControl).is_ok());
        // Changed and set back: both ends of the log are the same.
        l.changed.push(crate::log::Setting { t: 70., name: "MC_ROLLRATE_P".into(), from: 0.11, to: 0.15 });
        // The dropout is still said, because nobody chose the start.
        assert!(export(&l, None, Form::QGroundControl).unwrap().1.iter().any(|n| n.contains("dropout")));
    }

    #[test]
    fn a_file_with_calibrations_says_that_it_is_for_one_vehicle() {
        let mut l = flown();
        assert!(!export(&l, None, Form::ArduPilot).unwrap().0.contains('#'));
        l.params.insert("CAL_GYRO0_ID".into(), 2_490_378.);
        l.types.insert("CAL_GYRO0_ID".into(), 6);
        for form in [Form::ArduPilot, Form::QGroundControl] {
            let (text, notes) = export(&l, None, form).unwrap();
            assert!(text.starts_with(WARNING) && text.contains("CAL_GYRO0_ID") && notes.iter().any(|n| n.contains("different vehicle")), "{text}");
            assert_eq!(read(&text).unwrap(), l.params, "the line is no setting");
        }
        l.lost = vec!["CELLS".into()];
        assert!(export(&l, None, Form::QGroundControl).unwrap_err().contains("goes into an aircraft"));
    }

    /// A ground station that has the list sends nothing for 898 of 900 settings, and the only value of a gain can be the
    /// answer to its change. Neither a part of the set nor such a value goes into an aircraft.
    #[test]
    fn no_file_is_written_from_a_telemetry_log() {
        let mut log = crate::log::FlightLog { stack: "PX4", params_of: Some(900), ..Default::default() };
        log.info.insert("firmware".into(), "PX4, from MAVLink telemetry".into());
        for (n, v, t) in [("MC_ROLLRATE_P", 0.11, 9), ("MAV_SYS_ID", 1., 6)] {
            log.params.insert(n.into(), v);
            log.param_types.insert(n.into(), t);
        }
        let l = Loaded::of_log("f.tlog".into(), &log);
        for at in [None, Some(At::Start), Some(At::End)] {
            for form in [Form::ArduPilot, Form::QGroundControl] {
                let e = export(&l, at, form).unwrap_err();
                assert!(e.contains("2 of 900") && e.contains("Nothing was written"), "{e}");
            }
        }
        assert!(l.doubts()[0].contains("only 2 of the 900"));
        // With the whole list the moment of each value is still not known.
        log.params_of = Some(2);
        let l = Loaded::of_log("f.tlog".into(), &log);
        assert!(l.doubts().is_empty() && export(&l, Some(At::Start), Form::ArduPilot).unwrap_err().contains("cannot be determined"));
    }

    #[test]
    fn a_value_that_is_infinite_in_the_vehicle_is_not_written() {
        assert!(unwritable(&read("BIG,1e39\n").unwrap()).unwrap_err().contains("too large"));
        assert!(unwritable(&read("BIG,3e38\n").unwrap()).is_ok());
    }

    #[test]
    fn large_whole_numbers_that_differ_by_one_are_different() {
        assert!(!same(10_682_635., 10_682_636.) && same(10_682_635., 10_682_635.));
        assert!(same(0.15, f64::from(0.15f32)) && !same(0.15, 0.1501));
        assert!(!same(16_777_216., 16_777_217.) && !same(4_294_967_295., 4_294_967_294.), "a single float holds neither pair apart");
        assert!(same(1e12, 999_999_995_904.) && !same(1e12, 1.1e12));
        assert!(!same(1e300, 2e300) && !same(1e300, -1e300) && same(1e300, 1e300), "both are infinite as a single float");
        // A fraction that is large is still a single float.
        assert!(same(123_456.7, f64::from(123_456.7f32)));
    }

    #[test]
    fn what_a_float_makes_of_a_number_is_no_change() {
        let a = read("A_B,0.15\nC,1\nD,2\n").unwrap();
        let b = read("A_B,0.150000006\nC,1.5\nE,3\n").unwrap();
        assert_eq!(changes(&a, &b), [("C".into(), Some(1.), Some(1.5)), ("D".into(), Some(2.), None), ("E".into(), None, Some(3.))]);
        assert_eq!(number(f64::from(0.1f32)), "0.1");
    }
}
