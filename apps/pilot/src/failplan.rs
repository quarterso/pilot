//! `pilot failsafeplan PLAN.txt SRC --meta FILE` (row 38): the plan of the failsafe tests, compared with the settings of the vehicle,
//! and the file that `pilot failsafe` checks the log with after the flight.

use crate::calc::{self, num, Check, Res};
use crate::failsafe::Trigger;
use crate::field::{self, Args, Dim};
use crate::params::shown;
use crate::records;
use crate::review::{holds, meaning, sources, unsure, wanted};
use serde_json::json;

pub const HELP: &str = "pilot failsafeplan PLAN.txt SRC --meta FILE [--out failsafe.txt] [--json]
  PLAN.txt: `Case: link loss | FS_THR_ENABLE | Always RTL | radio lost | RTL | 3 s | 30 m | turn the transmitter off`: the kind of test (link loss, return to home, low battery, geofence), the setting that causes it, the value that you expect it to have (written as in `pilot failsafes`), the trigger and the mode (written as in `pilot failsafe`), the time it may take, the height above ground at which you set it off, and how you set it off.
  `Leave: geofence | why it is not tested`    `Highest: 50 m` (your limit for these tests)    `Stop: what the pilot does when the vehicle does not react`    and last `End: N`.
  SRC: the settings of the vehicle now (.param, .params or a log). FILE: apm.pdef.xml or parameters.json of your firmware. All four kinds need a Case or a Leave line, and each setting has to have the value that the test is about. A Leave with no reason (- or TBD) and a Stop that says nothing are Not checked. --out writes the rules for `pilot failsafe`, to be put beside the log, with the order of the tests in it; only when every check passes, and never over a file that is there.
  Whether the mode that you expect is the one that the setting causes is not compared: only the flight shows it.
  Do the first test of each kind low, over free ground, and with a pilot who can take over. The decision to fly is yours.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const KINDS: [&str; 4] = ["link loss", "return to home", "low battery", "geofence"];

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--meta", "--out"], &["--json"])?;
    let [file, src_file] = a.pos.as_slice() else { return Err("failsafeplan needs a plan and the settings of the vehicle".into()) };
    let only = Args { pos: vec![src_file.clone()], opts: a.opts.clone(), flags: vec![] };
    let (src, book, meta) = sources(&only, "give the settings of the vehicle")?;
    let lines = records::load(file, &["case", "leave", "highest", "stop"])?;
    let mut highest = None;
    let mut stop = None;
    let mut kinds: Vec<&str> = vec![];
    for l in &lines {
        let (n, shape) = match l.key.as_str() {
            "case" => (8, "Case: link loss | FS_THR_ENABLE | Always RTL | radio lost | RTL | 3 s | 30 m | turn the transmitter off"),
            "leave" => (2, "Leave: geofence | why"),
            "highest" => (1, "Highest: 50 m"),
            _ => (1, "Stop: what the pilot does"),
        };
        l.want(n, shape).map_err(|e| format!("{file}: {e}"))?;
        let twice = match l.key.as_str() {
            "highest" => highest.replace(field::positive(field::qty(&l.f[0], &[Dim::Length], "Highest")?, "Highest")?).is_some(),
            "stop" => stop.replace(l.f[0].as_str()).is_some(),
            _ => {
                let kind = KINDS.iter().copied().find(|k| l.f[0].eq_ignore_ascii_case(k)).ok_or_else(|| format!("{file}: line {}: \"{}\" is not one of: {}", l.n, l.f[0], KINDS.join(", ")))?;
                let left = l.key == "leave";
                // More than one case of a kind is fine. A kind that is tested and left is not.
                let clash = lines.iter().any(|m| m.n != l.n && m.f[0].eq_ignore_ascii_case(kind) && (m.key == "leave" || left && m.key == "case"));
                kinds.push(kind);
                clash
            }
        };
        if twice {
            return Err(format!("{file}: line {}: {} is written twice, or is both tested and left", l.n, if l.f.len() > 1 { &l.f[0] } else { &l.key }));
        }
    }
    let highest = highest.ok_or_else(|| format!("{file}: write your highest height for these tests, such as Highest: 50 m"))?;
    let stop = stop.ok_or_else(|| format!("{file}: write what the pilot does when the vehicle does not react: Stop: ..."))?;

    let mut checks: Vec<Check> = KINDS.iter().filter(|k| !kinds.contains(k)).map(|k| Check::new(&format!("Test of {k}"), Res::Fail, "not planned. Enter a Case line, or a Leave line with the reason")).collect();
    let mut notes = vec![];
    let mut rules = vec![];
    let mut names = vec![];
    for l in lines.iter().filter(|l| l.key == "case") {
        let at = |e: String| format!("{file}: line {}: {e}", l.n);
        let setting = l.f[1].to_uppercase();
        let about = book.known.get(&setting).ok_or_else(|| at(format!("{meta} does not describe {setting}")))?;
        let want = wanted(&l.f[2], &setting, about).map_err(at)?;
        let within = field::positive(field::qty(&l.f[5], &[Dim::Time], "the time").map_err(at)?, "the time").map_err(at)?;
        let height = field::positive(field::qty(&l.f[6], &[Dim::Length], "the height").map_err(at)?, "the height").map_err(at)?;
        let count = rules.len() + 1;
        let title = format!("Test {count} {}", l.f[0].to_lowercase());
        let rule = format!("Rule: {title} | trigger = {} | mode = {} | within = {} s", l.f[3], l.f[4], num(within.si));
        // The reader of the check after the flight decides whether the trigger and the mode are written well.
        let spec = crate::failsafe::read(&rule).map_err(|e| at(e.trim_start_matches("line 1: ").to_string()))?;
        // With the trigger of a different test the check after the flight would look at the wrong event.
        if matches!((l.f[0].to_lowercase().as_str(), &spec.rules[0].trigger), ("link loss" | "geofence", Trigger::Battery) | ("low battery" | "geofence", Trigger::Radio | Trigger::Ground)) {
            return Err(at(format!("{} is not what a test of {} sets off", l.f[3], l.f[0])));
        }
        let found = src.params.get_key_value(&setting);
        let (res, text) = match found {
            None => (Res::Not, format!("{setting} is not among the settings of {}", src.name)),
            Some(_) if book.twice.contains(&setting) => (Res::Not, format!("{meta} describes {setting} in two ways")),
            Some((_, v)) => {
                let is = format!("{setting} is {}{}", shown(*v), match meaning(*v, about) { Some(m) if m.is_empty() => String::new(), Some(m) => format!(" ({m})"), None => " (not documented)".into() });
                match holds(*v, want) {
                    // What the makers do not document is not flown.
                    Some(true) if meaning(*v, about).is_none() => (Res::Not, format!("{is}: {meta} does not say what it does")),
                    Some(true) => (Res::Pass, is),
                    Some(false) => (Res::Fail, format!("{is}, and the test expects {}", l.f[2])),
                    None => (Res::Not, format!("{is}, which is no mask of options")),
                }
            }
        };
        names.extend(found.map(|f| f.0));
        checks.push(Check::new(&title, res, text));
        if field::over(height.si, highest.si) {
            checks.push(Check::new(&format!("{title}: height"), Res::Fail, format!("{} is above your highest of {}", height.show(height.si), highest.show(highest.si))));
        }
        notes.push(format!("{title}: at {}, {}. Expected: {} within {} s", height.show(height.si), l.f[7], l.f[4], num(within.si)));
        rules.push((format!("# {}. At {}: {}", count, height.show(height.si), l.f[7]), rule));
    }
    if rules.is_empty() {
        return Err(format!("{file}: it has no Case line"));
    }
    for l in lines.iter().filter(|l| l.key == "leave") {
        notes.push(format!("Not tested: {}, {}", l.f[0], l.f[1]));
        if !records::said(&l.f[1]) {
            checks.push(Check::new(&format!("Test of {}", l.f[0].to_lowercase()), Res::Not, "left, and the Leave line does not say why"));
        }
    }
    notes.push(format!("When the vehicle does not react: {stop}"));
    if !records::said(stop) {
        checks.push(Check::new("Stop", Res::Not, "it does not say yet what the pilot does when the vehicle does not react"));
    }
    checks.extend(unsure(&src, &names).into_iter().map(|d| Check::new("The settings", Res::Not, d)));
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        let body: String = rules.iter().map(|(how, rule)| format!("{how}\n{rule}\n")).collect();
        let text = format!("# Failsafe tests, planned with the settings of {}. Put this file beside the log and run pilot failsafe LOG\n# When the vehicle does not react: {stop}\n{body}Tested by:\nChecked by:\nApproved by:\n", src.name);
        crate::failsafe::read(&text)?;
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Plan of the failsafe tests", &notes, &checks, json!({"tests": rules.len()}), a.has("--json")))
}
