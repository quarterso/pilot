//! `pilot archive add|list` (row 131): reports kept for later, in one folder, each with its day, vehicle, subject and SHA-256.

use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use serde_json::{json, Value};

pub const HELP: &str = "pilot archive add REPORT --folder FOLDER --date 2026-12-22 --vehicle NAME --about TEXT [--json]
usage: pilot archive list FOLDER [--vehicle NAME] [--find TEXT] [--json]
  add: copies a report of any kind into FOLDER and writes its day, vehicle, subject and SHA-256 beside it; nothing is written over. list: every kept report, oldest first; --find looks in the subject and the file name. It FAILS when a kept report is gone or is not byte for byte what was added; a file in the folder without its entry is Not checked. A report and its entry that are both removed are not noticed: keep the folder in Git or a backup.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const KIND: &str = "pilot-archive-1";
const END: &str = ".entry.json";

fn add(a: &Args, report: &str) -> Result<i32, String> {
    let need = |k: &str| -> Result<&str, String> { a.one(k)?.map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| format!("{k} is needed")) };
    let folder = Path::new(need("--folder")?);
    let (vehicle, about) = (need("--vehicle")?, need("--about")?);
    let date = crate::records::day(need("--date")?, 0)?;
    let name = Path::new(report).file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| format!("{report} is not a file"))?;
    if name.starts_with('.') || name.ends_with(END) {
        return Err(format!("{name}: a hidden file or an entry of the archive cannot be kept"));
    }
    let bytes = quarter_report::read_file(report, crate::LARGEST_FILE).map_err(|e| format!("{report}: {e}"))?;
    if bytes.is_empty() {
        return Err(format!("{report}: it is empty"));
    }
    let hash = quarter_report::sha256(&bytes);
    let stored = format!("{date}-{}-{name}", &hash[..12]);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let write = |file: &str, what: &[u8]| {
        let p = folder.join(file);
        std::fs::File::create_new(&p).and_then(|mut f| std::io::Write::write_all(&mut f, what)).map_err(|e| format!("{} was not written: {e}", p.display()))
    };
    write(&stored, &bytes)?;
    let o = json!({"kind": KIND, "file": stored, "sha256": hash, "date": date.to_string(), "vehicle": vehicle, "about": about});
    write(&format!("{stored}{END}"), format!("{o:#}\n").as_bytes())?;
    if a.has("--json") {
        println!("{o:#}");
    } else {
        println!("Kept as {stored} in {}", folder.display());
    }
    Ok(0)
}

/// A plain file, not a link.
fn plain_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}

fn list(a: &Args, folder: &str) -> Result<i32, String> {
    let dir = Path::new(folder);
    let mut names = vec![];
    for e in std::fs::read_dir(dir).map_err(|e| format!("{folder}: {e}"))? {
        let n = e.map_err(|e| format!("{folder}: {e}"))?.file_name().to_string_lossy().into_owned();
        if !n.starts_with('.') {
            names.push(n);
        }
    }
    names.sort();
    let want = a.one("--vehicle")?;
    let find = a.one("--find")?.map(str::to_lowercase);
    let mut checks = vec![];
    let mut entries: Vec<(String, String, String, String)> = vec![];
    let mut covered = vec![];
    for n in names.iter().filter(|n| n.ends_with(END)) {
        let p = dir.join(n);
        let entry = plain_file(&p).then(|| quarter_report::read_text(&p, crate::LARGEST_FILE).ok()).flatten().and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(|v| v["kind"] == KIND);
        let fields = entry.as_ref().and_then(|v| Some((v["file"].as_str()?, v["sha256"].as_str()?, v["date"].as_str()?, v["vehicle"].as_str()?, v["about"].as_str()?)));
        // The entry names the file beside it and no other, so that nothing outside the folder is read.
        let Some((file, hash, date, vehicle, about)) = fields.filter(|f| format!("{}{END}", f.0) == *n) else {
            checks.push(Check::new(n, Res::Not, "it is not a whole entry of the archive"));
            continue;
        };
        covered.push(file.to_string());
        let kept = dir.join(file);
        let same = plain_file(&kept) && quarter_report::read_file(&kept, crate::LARGEST_FILE).is_ok_and(|b| quarter_report::sha256(&b) == hash);
        let asked = want.is_none_or(|w| w.eq_ignore_ascii_case(vehicle)) && find.as_ref().is_none_or(|f| about.to_lowercase().contains(f) || file.to_lowercase().contains(f));
        if !same {
            checks.push(Check::new(file, Res::Fail, "it is gone, or is not the report that was added"));
        }
        if asked {
            entries.push((date.to_string(), vehicle.to_string(), about.to_string(), file.to_string()));
            if same {
                checks.push(Check::new(file, Res::Pass, format!("{date}, {vehicle}: {about}")));
            }
        }
    }
    for n in names.iter().filter(|n| !n.ends_with(END) && !covered.contains(n)) {
        checks.push(Check::new(n, Res::Not, "it has no entry, so it is not known what it is"));
    }
    if entries.is_empty() {
        checks.push(Check::new("Reports", Res::Not, "no kept report fits"));
    }
    entries.sort();
    let rows: Vec<Value> = entries.iter().map(|e| json!({"date": e.0, "vehicle": e.1, "about": e.2, "file": e.3})).collect();
    Ok(calc::show("Kept reports", &[], &checks, json!({"reports": rows}), a.has("--json")))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--folder", "--date", "--vehicle", "--about", "--find"], &["--json"])?;
    match a.pos.as_slice() {
        [w, report] if w == "add" => add(&a, report),
        [w, folder] if w == "list" => list(&a, folder),
        _ => Err("write archive add REPORT ... or archive list FOLDER".into()),
    }
}
