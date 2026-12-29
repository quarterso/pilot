//! `pilot flightconfig record|compare` (row 128): the firmware, settings, payload and propeller of each flight, kept in a record.

use std::collections::BTreeMap;
use std::path::Path;

use crate::calc;
use crate::field::{self, Args};
use crate::params::{self, shown};
use crate::usable;
use serde_json::{json, Value};

pub const HELP: &str = "pilot flightconfig record LOG --out RECORD.json --vehicle NAME --date 2026-12-22 --payload TEXT --propeller TEXT [--firmware TEXT] [--params FILE.param] [--json]
usage: pilot flightconfig compare A.json B.json [--json]
  record: keeps the configuration of one flight: the firmware and every setting the log holds, what was changed during it, the payload and propeller you type (write none for none), and the SHA-256 of the log. A log without its firmware or settings needs --firmware and --params. Never over a file that is there. compare: what differs between two records.
  exit 0 recorded or the same, 1 different, 5 recorded or compared with doubts, or the same but with settings changed in a flight, 2 bad input";

const KIND: &str = "pilot-flight-config-1";

/// The firmware of a flight controller's own log, when it names it. A telemetry log only names the kind of craft.
pub(crate) fn firmware(log: &crate::log::FlightLog, bytes: &[u8]) -> Option<String> {
    if log.stack == "ArduPilot" && !crate::tlog::is_tlog(bytes) {
        log.info.get("firmware").cloned()
    } else if log.stack == "PX4" {
        let number = log.info.get("ver_sw_release").and_then(|v| v.parse::<f64>().ok()).map(|v| v as u32).filter(|v| *v > 0).map(|v| format!("PX4 {}.{}.{} (type {})", v >> 24, v >> 16 & 255, v >> 8 & 255, v & 255));
        match (number, log.info.get("ver_sw")) {
            (Some(n), Some(h)) => Some(format!("{n}, commit {h}")),
            (n, h) => n.or_else(|| h.map(|h| format!("PX4, commit {h}"))),
        }
    } else {
        None
    }
}

fn record(a: &Args, file: &str) -> Result<i32, String> {
    let need = |k: &str| -> Result<String, String> {
        a.one(k)?.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| format!("{k} is needed"))
    };
    let (vehicle, payload, propeller) = (need("--vehicle")?, need("--payload")?, need("--propeller")?);
    let date = crate::records::day(&need("--date")?, 0)?;
    let out = need("--out")?;
    let bytes = quarter_report::read_file(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let log = field::open(file, None)?;
    let said = firmware(&log, &bytes);
    let firmware = match (said, a.one("--firmware")?.map(str::trim).filter(|s| !s.is_empty())) {
        (Some(_), Some(_)) => return Err("the log names its firmware, so --firmware is not taken".into()),
        (Some(s), None) => s,
        (None, Some(t)) => format!("{t} (typed)"),
        (None, None) => return Err("the log does not name its firmware. Write it with --firmware".into()),
    };
    let mut doubts = usable::doubts(&log);
    // A telemetry log has only the settings that happened to be sent over the link.
    let telemetry = crate::tlog::is_tlog(&bytes);
    if telemetry && a.one("--params")?.is_none() {
        doubts.push("a telemetry log holds only the settings that were sent over the link: give the whole set with --params".to_string());
    }
    if !log.params_unread.is_empty() && a.one("--params")?.is_none() {
        doubts.push(format!("the value of {} parameter(s) at the start of the log cannot be determined: {}", log.params_unread.len(), log.params_unread.join(", ")));
    }
    let (settings, from) = match a.one("--params")? {
        Some(p) => {
            if !log.params.is_empty() && !telemetry {
                return Err("the log holds its settings, so --params is not taken".into());
            }
            let l = params::load(Path::new(p))?;
            doubts.extend(l.doubts());
            // What did come over the link has to agree with the set that is given.
            for (n, v) in &log.params {
                // A file has fewer digits than the link; a whole number has to be the same.
                let same = |g: f64| g as f32 == *v as f32 || !log.whole.contains(n) && (g - v).abs() <= 1e-5 * v.abs().max(g.abs());
                match l.params.get(n) {
                    Some(g) if same(*g) => {}
                    Some(g) => doubts.push(format!("{n}: the telemetry log says {}, {} says {}", shown(*v), l.name, shown(*g))),
                    None => doubts.push(format!("{n}: the telemetry log says {}, {} does not have it", shown(*v), l.name)),
                }
            }
            (l.params, l.name)
        }
        None => (log.params.clone(), "the log".to_string()),
    };
    if settings.is_empty() {
        return Err("there are no settings: the log holds none. Give them with --params".into());
    }
    if let Some((n, _)) = settings.iter().find(|(_, v)| !v.is_finite()) {
        return Err(format!("the setting {n} is not a number"));
    }
    let changed: Vec<Value> = log.changed.iter().map(|c| json!({"name": c.name, "from": c.from, "to": c.to, "at_s": c.t})).collect();
    let o = json!({
        "kind": KIND, "vehicle": vehicle, "date": date.to_string(), "log": Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()), "log_sha256": quarter_report::sha256(&bytes),
        "firmware": firmware, "payload": payload, "propeller": propeller, "settings_from": from, "settings": settings, "changed_in_flight": changed, "doubts": doubts,
    });
    std::fs::File::create_new(&out).and_then(|mut f| std::io::Write::write_all(&mut f, format!("{o:#}\n").as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    if a.has("--json") {
        println!("{o:#}");
    } else {
        println!("Recorded in {out}: {vehicle}, {date}, {firmware}, {} settings, payload {payload}, propeller {propeller}", settings.len());
        for d in &doubts {
            println!("In doubt: {d}");
        }
    }
    Ok(if doubts.is_empty() { 0 } else { 5 })
}

struct Record {
    texts: BTreeMap<&'static str, String>,
    settings: BTreeMap<String, f64>,
    changed: Value,
    doubts: Vec<String>,
}

fn read(file: &str) -> Result<Record, String> {
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: it is not a whole record: {e}"))?;
    if v["kind"] != KIND {
        return Err(format!("{file}: it is not a record of pilot flightconfig"));
    }
    let bad = || format!("{file}: the record is damaged");
    let mut texts = BTreeMap::new();
    for k in ["vehicle", "date", "firmware", "payload", "propeller"] {
        texts.insert(k, v[k].as_str().ok_or_else(bad)?.to_string());
    }
    let mut settings = BTreeMap::new();
    for (n, x) in v["settings"].as_object().ok_or_else(bad)? {
        settings.insert(n.clone(), x.as_f64().ok_or_else(bad)?);
    }
    if settings.is_empty() || !v["changed_in_flight"].is_array() {
        return Err(bad());
    }
    let doubts = v["doubts"].as_array().ok_or_else(bad)?.iter().filter_map(|d| d.as_str().map(|d| format!("{file}: {d}"))).collect();
    Ok(Record { texts, settings, changed: v["changed_in_flight"].clone(), doubts })
}

fn compare(a: &Args, one: &str, two: &str) -> Result<i32, String> {
    let (x, y) = (read(one)?, read(two)?);
    let mut different = vec![];
    for k in ["vehicle", "firmware", "payload", "propeller"] {
        if x.texts.get(k) != y.texts.get(k) {
            different.push(format!("{k}: {} then {}", x.texts[k], y.texts[k]));
        }
    }
    let names: std::collections::BTreeSet<&String> = x.settings.keys().chain(y.settings.keys()).collect();
    for n in names {
        let (p, q) = (x.settings.get(n), y.settings.get(n));
        if p != q {
            let word = |v: Option<&f64>| v.map_or("not there".to_string(), |v| shown(*v));
            different.push(format!("{n}: {} then {}", word(p), word(q)));
        }
    }
    // What each flight ended with: a setting changed on the way is a difference too.
    let ended = |r: &Record| {
        let mut m = r.settings.clone();
        for c in r.changed.as_array().into_iter().flatten() {
            if let (Some(n), Some(v)) = (c["name"].as_str(), c["to"].as_f64()) {
                m.insert(n.to_string(), v);
            }
        }
        m
    };
    let (e, f) = (ended(&x), ended(&y));
    for n in e.keys().chain(f.keys()).collect::<std::collections::BTreeSet<_>>() {
        if e.get(n) != f.get(n) && x.settings.get(n) == y.settings.get(n) {
            let word = |v: Option<&f64>| v.map_or("not there".to_string(), |v| shown(*v));
            different.push(format!("{n} at the end: {} then {}", word(e.get(n)), word(f.get(n))));
        }
    }
    let mut notes = vec![];
    for (file, r) in [(one, &x), (two, &y)] {
        for c in r.changed.as_array().into_iter().flatten() {
            notes.push(format!("{file}: {} was changed in flight, from {} to {}", c["name"].as_str().unwrap_or("?"), c["from"].as_f64().map_or("?".to_string(), calc::num), c["to"].as_f64().map_or("?".to_string(), calc::num)));
        }
    }
    let doubts = [x.doubts, y.doubts].concat();
    let code = if !different.is_empty() { 1 } else if !doubts.is_empty() || !notes.is_empty() { 5 } else { 0 };
    if a.has("--json") {
        println!("{:#}", json!({"different": different, "changed_in_flight": notes, "doubts": doubts, "exit": code}));
    } else {
        if different.is_empty() && notes.is_empty() {
            println!("No difference in vehicle, firmware, payload, propeller or settings at the start of the flights");
        }
        for d in different.iter().chain(&notes) {
            println!("{d}");
        }
        for d in &doubts {
            println!("In doubt: {d}");
        }
    }
    Ok(code)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out", "--vehicle", "--date", "--payload", "--propeller", "--firmware", "--params"], &["--json"])?;
    match a.pos.as_slice() {
        [w, log] if w == "record" => record(&a, log),
        [w, one, two] if w == "compare" && a.opts.is_empty() => compare(&a, one, two),
        _ => Err("write flightconfig record LOG ... or flightconfig compare A.json B.json".into()),
    }
}
