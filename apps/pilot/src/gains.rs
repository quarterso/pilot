//! `pilot gains keep|check` (row 166): tuned settings recorded with the log that justified them.
//! `pilot restore` (row 121): the file that puts back the settings that testing changed.

use std::collections::BTreeMap;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::params::{self, shown, Params};
use serde_json::json;

pub const HELP: &str = "pilot gains keep LOG RECORD.txt --why TEXT --date 2026-12-22 --vehicle NAME --name NAME [--name NAME]... [--json]
  writes the values that LOG ended with for the settings you name, with why they were chosen the day, the vehicle, the file name and the SHA-256 of the log; never over a file that is there
usage: pilot gains check RECORD.txt LOG [--json]
  whether LOG is byte for byte the log of the record and still holds those values
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub const RESTORE_HELP: &str = "pilot restore LOG --to OUT.param|OUT.params [--json]
usage: pilot restore BEFORE AFTER --to OUT.param|OUT.params [--json]
  writes only the settings that testing changed, with the values from before: what LOG began with against what it ended with, or a settings file (or log) from before against one from after. Sensor calibrations, device IDs and counters that the vehicle writes itself are left alone and named. Load the file with your ground station; nothing is sent to a vehicle. A telemetry log (.tlog) is Not checked: it does not have every value from before. PASS also when nothing differs (no file then). A file that may be cut writes nothing.
  exit 0 PASS, 5 Not checked, 2 bad input";

struct Settings {
    began: Params,
    ended: Params,
    types: params::Types,
    owners: std::collections::BTreeSet<(u32, u32)>,
    doubts: Vec<String>,
}

/// The settings of a log (at its start and at its end) or of a settings file (both the same).
fn settings(file: &str) -> Result<Settings, String> {
    let l = params::load(std::path::Path::new(file))?;
    let mut ended = l.params.clone();
    for c in &l.changed {
        ended.insert(c.name.clone(), c.to);
    }
    let mut doubts = l.doubts();
    doubts.extend(l.telemetry.iter().map(|t| format!("{file}: {t}")));
    if l.is_log {
        let log = crate::field::open(file, None)?;
        if let Some(c) = &log.cut {
            doubts.push(format!("{file}: the log may be cut: {}", c.why));
        }
        if !log.gaps.is_empty() {
            doubts.push(format!("{file}: the log has {} dropout(s), so a change may be missing", log.gaps.len()));
        }
        if log.torn > 0 {
            doubts.push(format!("{file}: {} damaged bytes, so a change may be missing", log.torn));
        }
    }
    if l.params.is_empty() {
        return Err(format!("{file}: it holds no settings"));
    }
    Ok(Settings { began: l.params, ended, types: l.types, owners: l.owners, doubts })
}

fn create(file: &str, text: &str) -> Result<(), String> {
    std::fs::File::create_new(file).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{file} was not written: {e}"))
}

fn hash(file: &str) -> Result<String, String> {
    quarter_report::read_file(file, crate::LARGEST_FILE).map(|b| quarter_report::sha256(&b)).map_err(|e| format!("{file}: {e}"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--why", "--name", "--date", "--vehicle"], &["--json"])?;
    match a.pos.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keep", log, record] => {
            let why = a.one("--why")?.map(str::trim).filter(|w| !w.is_empty() && !w.contains('|') && !w.contains('\n')).ok_or("--why is needed: one line, without |, on why these values were chosen")?;
            let date = crate::records::day(a.one("--date")?.ok_or("--date is needed: the day the gains were chosen")?, 0)?;
            let vehicle = a.one("--vehicle")?.map(str::trim).filter(|w| !w.is_empty() && !w.contains('|') && !w.contains('\n')).ok_or("--vehicle is needed: which vehicle these gains are for")?;
            let file_name = std::path::Path::new(log).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.contains('|')).ok_or("the log needs a file name without |")?;
            let names = a.all("--name");
            if names.is_empty() {
                return Err("name the settings: --name MC_ROLL_P".into());
            }
            let s = settings(log)?;
            if !s.doubts.is_empty() {
                return Err(format!("nothing was written: {}", s.doubts.join("; ")));
            }
            let mut text = format!("# Tuned settings and the log that justified them\nWhy: {why}\nDate: {date}\nVehicle: {vehicle}\nLog file: {file_name}\nLog: {}\n", hash(log)?);
            let mut seen = vec![];
            for n in &names {
                if seen.contains(n) {
                    return Err(format!("--name {n} is written twice"));
                }
                seen.push(*n);
                let v = s.ended.get(*n).ok_or_else(|| format!("{log} has no setting {n}, so nothing was written"))?;
                text += &format!("Setting: {n} | {v}\n");
            }
            text += &format!("End: {}\n", names.len() + 5);
            create(record, &text)?;
            let checks = vec![Check::new("Record", Res::Pass, format!("{} setting(s) written to {record} with the hash of {log}", names.len()))];
            Ok(calc::show("Tuned gains", &[], &checks, json!({"record": record}), a.has("--json")))
        }
        ["check", record, log] => {
            let lines = crate::records::load(record, &["why", "date", "vehicle", "log file", "log", "setting"])?;
            let kept = lines.iter().find(|l| l.key == "log").ok_or_else(|| format!("{record}: no Log line"))?;
            let why = lines.iter().find(|l| l.key == "why").ok_or_else(|| format!("{record}: no Why line"))?.f.join(" | ");
            let mut head = vec![format!("why: {why}")];
            for k in ["date", "vehicle", "log file"] {
                let l = lines.iter().find(|l| l.key == k).ok_or_else(|| format!("{record}: no {k} line"))?;
                head.push(format!("{k}: {}", l.f.join(" | ")));
            }
            let s = settings(log)?;
            let same = kept.f.join("") == hash(log)?;
            let mut checks = vec![Check::new("The log", if same { Res::Pass } else { Res::Fail }, if same { "it is the log of the record" } else { "this is not the log of the record: its content differs" })];
            let mut n = 0;
            for l in lines.iter().filter(|l| l.key == "setting") {
                l.want(2, "Setting: NAME | value")?;
                let want = calc::number(&l.f[1]).ok_or_else(|| format!("line {}: \"{}\" is not a number", l.n, l.f[1]))?;
                n += 1;
                checks.push(match s.ended.get(&l.f[0]) {
                    Some(v) if params::same(*v, want) => Check::new(&l.f[0], Res::Pass, shown(want)),
                    Some(v) => Check::new(&l.f[0], Res::Fail, format!("the record says {}, the log ends with {}", shown(want), shown(*v))),
                    None => Check::new(&l.f[0], Res::Fail, "the log does not hold it"),
                });
            }
            if n == 0 {
                return Err(format!("{record}: it records no setting"));
            }
            for d in &s.doubts {
                checks.push(Check::new("The log is whole", Res::Not, d.clone()));
            }
            Ok(calc::show("Tuned gains", &head, &checks, json!({"why": why}), a.has("--json")))
        }
        _ => Err("gains keep LOG RECORD.txt --why TEXT --name NAME, or gains check RECORD.txt LOG".into()),
    }
}

pub fn restore(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--to"], &["--json"])?;
    let (before, after) = match a.pos.as_slice() {
        [one] => {
            let s = settings(one)?;
            (Settings { ended: s.began.clone(), began: s.began.clone(), types: s.types.clone(), owners: s.owners.clone(), doubts: vec![] }, s)
        }
        [b, x] => (settings(b)?, settings(x)?),
        _ => return Err("restore needs one log, or the settings from before and from after".into()),
    };
    let (b, x) = (params::vehicles(&before.owners, &before.began), params::vehicles(&after.owners, &after.began));
    if a.pos.len() == 2 && !b.is_empty() && !x.is_empty() && b != x {
        let list = |v: &std::collections::BTreeSet<u32>| v.iter().map(u32::to_string).collect::<Vec<_>>().join(" and ");
        return Err(format!("the settings from before are of vehicle {} and those from after of vehicle {} (their system IDs), so nothing was written", list(&b), list(&x)));
    }
    // For one file, the values from before are those it began with. For a file of before, those it ended with.
    let old = &before.ended;
    let to = a.one("--to")?.ok_or("--to is needed: the file to write, ending in .param or .params")?;
    let ext = std::path::Path::new(to).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "param" && ext != "params" {
        return Err(format!("{to} ends in neither .param nor .params"));
    }
    let mut back: BTreeMap<String, f64> = BTreeMap::new();
    let mut notes = vec![];
    let mut checks = vec![];
    let doubts: Vec<String> = before.doubts.iter().chain(&after.doubts).cloned().collect();
    for d in &doubts {
        checks.push(Check::new("Files are whole", Res::Not, format!("{d}. Nothing was written")));
    }
    for (name, was, now) in params::changes(old, &after.ended) {
        let own = crate::since::COUNTED.contains(&name.as_str()) || name.starts_with(crate::since::COUNTED_PREFIX) || params::of_one_airframe(&name);
        match (was, now) {
            _ if own => notes.push(format!("{name}: a sensor calibration, a device ID or a counter of the vehicle, left alone")),
            (Some(w), Some(n)) => {
                notes.push(format!("{name}: {} back to {}", shown(n), shown(w)));
                back.insert(name, w);
            }
            (Some(_), None) => checks.push(Check::new(&name, Res::Not, "it was there before and is not there after, so whether it changed is not known")),
            (None, _) => checks.push(Check::new(&name, Res::Not, "there is no value from before, so it cannot be put back")),
        }
    }
    if doubts.is_empty() {
        if back.is_empty() {
            checks.push(Check::new("Restore", Res::Pass, "no setting has to be put back, so no file was written"));
        } else {
            params::unwritable(&back)?;
            let owners = before.owners.union(&after.owners).copied().collect();
            let (who, assumed) = params::owner(&owners, &after.ended)?;
            let text = if ext == "param" { params::ardupilot(&back) } else {
                let mut types = after.types.clone();
                types.extend(before.types.clone());
                notes.extend(assumed);
                params::qground(&back, &types, who)?
            };
            let read = params::read(&text)?;
            if read.len() != back.len() || back.iter().any(|(k, v)| read.get(k).map_or(true, |r| !params::same(*r, *v))) {
                return Err("nothing was written: the file would not read back the same".into());
            }
            create(to, &text)?;
            checks.push(Check::new("Restore", Res::Pass, format!("{} setting(s) written to {to} with their values from before", back.len())));
        }
    }
    let values: serde_json::Map<String, serde_json::Value> = back.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    Ok(calc::show("Restore settings", &notes, &checks, json!({"restore": values}), a.has("--json")))
}
