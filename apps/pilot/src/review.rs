//! `pilot failsafes` (row 118), `pilot modes` (row 119) and `pilot logset` (row 120): the failsafe, flight mode and logging
//! settings of a vehicle in the words of the description file that the person brings, held against what the person wants. No
//! meaning of a value is built in: it differs between firmware versions.

use std::path::Path;

use crate::calc::{self, num, Check, Res};
use crate::field::Args;
use crate::paramhelp::{self, About, Book};
use crate::params::{self, shown, Loaded, Params};
use crate::records::{self, Line};
use serde_json::json;

pub const FAILSAFES_HELP: &str = "pilot failsafes SRC --meta FILE [--want LIST.txt] [--json]
  the failsafe settings of SRC (a .param or .params file, or a log) in words: every setting that Pilot knows by name as a failsafe (loss of the radio, of the ground station and of position, battery, fence, crash and vibration), and every one whose description in FILE speaks of a failsafe. FILE: the description of the settings for your firmware version, apm.pdef.xml (ArduPilot) or parameters.json (PX4).
  LIST.txt: what you want, a line for each: `Want: FS_THR_ENABLE | Always RTL` (a value by its documented name), `Want: BATT_LOW_VOLT | >= 14.0` (or <= or =, a number in the unit of the setting), `Want: FS_OPTIONS | +Release Gripper` (that option is on; - for off), `Leave: NAME | why it is as it is`, and last `End: N`.
  A setting that you wrote nothing for is Not checked: a failsafe without a decision is not a reviewed one. A setting of SRC that FILE does not describe is Not checked too, since it could be a failsafe: a Leave line says why it is not. Whether the vehicle really does it is seen in a test (`pilot failsafe`).
  exit 0 PASS, 3 one is not as wanted, 5 Not checked, 2 bad input";

pub const MODES_HELP: &str = "pilot modes SRC --meta FILE [--want LIST.txt] [--json]
  the flight mode of each position of the mode switch, the channel of that switch, and what every other switch does (RCn_OPTION and CHn_OPT of ArduPilot, RC_MAP_..._SW and RC_MAP_FLTM_BTN of PX4), in words. SRC, FILE and LIST.txt are as in `pilot failsafes`: `Want: FLTMODE1 | Loiter`, `Leave: FLTMODE6 | not used`. A position or a switch in use that you wrote nothing for is Not checked, and so is a channel that is used for two switches. Which way the switch points for a position is seen on the radio, not here.
  exit 0 PASS, 3 one is not as wanted, 5 Not checked, 2 bad input";

pub const LOGSET_HELP: &str = "pilot logset SRC --meta FILE --want LIST.txt [--out CHANGES.param] [--json]
  whether the logging settings of SRC record what you need, and the file that sets them. LIST.txt as in `pilot failsafes`: `Want: LOG_BITMASK | +Fast IMU` (- for off; more than one line may name a mask), `Want: LOG_DISARMED | Enabled`, `Want: SDLOG_PROFILE | +High rate`, `Want: LOG_FILE_MB_FREE | = 500`. Only settings whose names begin with LOG_, SDLOG_ or INS_LOG_. --out writes only the settings that have to change, .param for ArduPilot or .params for QGroundControl (then SRC is a .params file, which holds the types); load it into the vehicle yourself, and look at the first log. Never over a file that is there, and never from a log or a file whose values are in doubt, nor a value that FILE does not document.
  exit 0 all as wanted, 3 not yet (the file of --out sets it), 5 Not checked, 2 bad input";

fn is_failsafe(n: &str) -> bool {
    const PX4: [&str; 26] = ["NAV_RCL_ACT", "NAV_DLL_ACT", "COM_RC_LOSS_T", "COM_RCL_EXCEPT", "COM_DL_LOSS_T", "COM_DLL_EXCEPT", "COM_LOW_BAT_ACT", "COM_FAIL_ACT_T", "COM_OBL_RC_ACT", "COM_OF_LOSS_T", "COM_POSCTL_NAVL", "BAT_LOW_THR", "BAT_CRIT_THR", "BAT_EMERGEN_THR", "COM_ACT_FAIL_ACT", "COM_QC_ACT", "COM_OBC_LOSS_T", "COM_HLDL_LOSS_T", "COM_IMB_PROP_ACT", "COM_WIND_MAX", "COM_WIND_MAX_ACT", "COM_FLTT_LOW_ACT", "COM_FLT_TIME_MAX", "RC_FAILS_THR", "RC_MAP_FAILSAFE", "CBRK_FLIGHTTERM"];
    PX4.contains(&n)
        || n.starts_with("FS_")
        || n.contains("_FS_")
        // The advanced failsafe of ArduPilot, the failure detector of PX4 and its quad-chute, and the crash check.
        || n.starts_with("AFS_")
        || n.starts_with("FD_")
        || n.starts_with("VT_") && n.contains("QC_")
        || n.starts_with("CRASH_")
        || n.starts_with("GF_")
        || n.starts_with("FENCE_")
        || n == "THR_FAILSAFE"
        || n.starts_with("BATT") && (n.contains("_LOW_") || n.contains("_CRT_") || n.ends_with("_MONITOR"))
}

fn is_mode(n: &str) -> bool {
    let after = |p: &str| n.strip_prefix(p).is_some_and(|r| r == "_CH" || !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
    after("FLTMODE") || after("MODE") || after("COM_FLTMODE") || ["RC_MAP_FLTMODE", "INITIAL_MODE", "SIMPLE", "SUPER_SIMPLE"].contains(&n)
}

/// A switch or button beside the mode switch: what it does is a value of ArduPilot, and its channel is a value of PX4.
fn is_switch(n: &str) -> bool {
    let numbered = |a: &str, b: &str| n.strip_prefix(a).and_then(|r| r.strip_suffix(b)).is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));
    numbered("RC", "_OPTION") || numbered("CH", "_OPT") || n.starts_with("RC_MAP_") && (n.ends_with("_SW") || n.ends_with("_BTN"))
}

/// How a setting of SRC takes part in a review.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    No,
    /// In words only.
    Shown,
    /// A person has to say what it should be.
    Decide,
    /// The description file does not have it, so what it is cannot be determined.
    Unknown,
}

fn failsafe_role(n: &str, book: &Book) -> Role {
    match book.known.get(n) {
        _ if is_failsafe(n) => Role::Decide,
        Some(a) if a.speaks_of("failsafe") => Role::Decide,
        Some(_) if !book.twice.iter().any(|t| t == n) => Role::No,
        _ => Role::Unknown,
    }
}

fn mode_role(n: &str, _: &Book) -> Role {
    if is_mode(n) || is_switch(n) { Role::Decide } else { Role::No }
}

/// Channels that are used for more than one switch: one movement would do two things.
fn shared_channels(p: &Params) -> Vec<String> {
    let mut on: std::collections::BTreeMap<u64, Vec<String>> = std::collections::BTreeMap::new();
    for (n, v) in p {
        let v = mask(*v).unwrap_or(0);
        if v == 0 {
            continue;
        }
        // FLTMODE_CH of ArduPilot and RC_MAP_ of PX4 hold a channel. The channel of RCn_OPTION and CHn_OPT is in the name.
        let channel = if ["FLTMODE_CH", "MODE_CH", "RC_MAP_FLTMODE"].contains(&n.as_str()) || n.starts_with("RC_MAP_") && n.ends_with("_SW") {
            Some(v)
        } else if is_switch(n) && !n.starts_with("RC_MAP_") {
            n.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()
        } else {
            None
        };
        if let Some(c) = channel {
            on.entry(c).or_default().push(n.clone());
        }
    }
    on.into_iter().filter(|(_, n)| n.len() > 1).map(|(c, n)| format!("channel {c} is used by {}", n.join(" and "))).collect()
}

fn is_logging(n: &str) -> bool {
    ["LOG_", "SDLOG_", "INS_LOG_"].iter().any(|p| n.starts_with(p))
}

/// A mask as the whole number it has to be.
fn mask(v: f64) -> Option<u64> {
    (v >= 0. && v.fract() == 0. && v <= f64::from(u32::MAX)).then_some(v as u64)
}

/// What a value means, or None when the file does not name it.
pub(crate) fn meaning(v: f64, about: &About) -> Option<String> {
    if let Some((_, name)) = about.values.iter().find(|x| params::same(x.0, v)).filter(|x| !x.1.is_empty()) {
        return Some(name.clone());
    }
    if about.bits.is_empty() {
        // A plain number is its own meaning. One with a list that does not have it is not documented.
        return about.values.is_empty().then(|| about.unit.clone());
    }
    let m = mask(v)?;
    let named = about.bits.iter().filter(|b| b.0 < 32).fold(0u64, |s, b| s | 1 << b.0);
    if m & !named != 0 {
        return None;
    }
    let on: Vec<&str> = about.bits.iter().filter(|b| b.0 < 32 && m >> b.0 & 1 == 1).map(|b| b.1.as_str()).collect();
    Some(if on.is_empty() { "nothing on".into() } else { on.join(" + ") })
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Want {
    Least(f64),
    Most(f64),
    Is(f64),
    Bit(u32, bool),
}

pub(crate) fn wanted(text: &str, name: &str, about: &About) -> Result<Want, String> {
    let text = text.trim();
    for (sign, make) in [(">=", Want::Least as fn(f64) -> Want), ("<=", Want::Most as fn(f64) -> Want), ("=", Want::Is as fn(f64) -> Want)] {
        if let Some(rest) = text.strip_prefix(sign) {
            let rest = rest.trim();
            let bare = if about.unit.is_empty() { rest } else { rest.strip_suffix(about.unit.as_str()).unwrap_or(rest) };
            let unit = if about.unit.is_empty() { "a plain number".to_string() } else { format!("a number in {}", about.unit) };
            return calc::number(bare).map(make).ok_or_else(|| format!("{name}: \"{rest}\" should be {unit}"));
        }
    }
    let pick = |all: Vec<&str>, w: &str| -> Result<usize, String> {
        let fits: Vec<usize> = all.iter().enumerate().filter(|(_, n)| n.eq_ignore_ascii_case(w)).map(|x| x.0).collect();
        match fits.as_slice() {
            [i] => Ok(*i),
            _ => Err(format!("{name}: \"{w}\" is {}. The description has: {}", if fits.is_empty() { "not a documented name" } else { "the name of more than one value" }, if all.is_empty() { "no names, so write a number such as = 1".to_string() } else { all.join("; ") })),
        }
    };
    if let Some((on, rest)) = text.strip_prefix('+').map(|r| (true, r)).or_else(|| text.strip_prefix('-').map(|r| (false, r))) {
        let i = pick(about.bits.iter().map(|b| b.1.as_str()).collect(), rest.trim())?;
        return if about.bits[i].0 < 32 { Ok(Want::Bit(about.bits[i].0, on)) } else { Err(format!("{name}: its bit {} is above 31", about.bits[i].0)) };
    }
    let i = pick(about.values.iter().map(|v| v.1.as_str()).collect(), text)?;
    Ok(Want::Is(about.values[i].0))
}

/// Whether a value is as wanted. None when it cannot be said.
pub(crate) fn holds(v: f64, w: Want) -> Option<bool> {
    // A limit is typed with fewer digits than a single float has.
    let near = |x: f64| params::same(v, x) || (v - x).abs() <= 1e-6 * x.abs();
    Some(match w {
        Want::Least(x) => v >= x || near(x),
        Want::Most(x) => v <= x || near(x),
        Want::Is(x) => params::same(v, x),
        Want::Bit(b, on) => (mask(v)? >> b & 1 == 1) == on,
    })
}

struct Asked<'a> {
    line: &'a Line,
    name: String,
    want: Option<Want>,
}

fn asked<'a>(lines: &'a [Line], book: &Book, meta: &str, of_kind: &dyn Fn(&str) -> bool, kind: &str) -> Result<Vec<Asked<'a>>, String> {
    let mut out: Vec<Asked> = vec![];
    for l in lines {
        let shape = if l.key == "want" { "Want: NAME | VALUE" } else { "Leave: NAME | why" };
        l.want(2, shape)?;
        let name = l.f[0].to_uppercase();
        let bad = |e: String| format!("line {}: {e}", l.n);
        if !of_kind(&name) {
            return Err(bad(format!("{name} is not a {kind} setting")));
        }
        let want = if l.key == "leave" {
            None
        } else {
            let about = book.known.get(&name).ok_or_else(|| bad(format!("{meta} does not describe {name}")))?;
            Some(wanted(&l.f[1], &name, about).map_err(bad)?)
        };
        let bit = |w: &Option<Want>| matches!(w, Some(Want::Bit(..)));
        for o in out.iter().filter(|o| o.name == name) {
            let other_bit = match (o.want, want) {
                (Some(Want::Bit(a, _)), Some(Want::Bit(b, _))) => a != b,
                _ => false,
            };
            // A lowest and a highest value go together.
            let band = matches!((o.want, want), (Some(Want::Least(_)), Some(Want::Most(_))) | (Some(Want::Most(_)), Some(Want::Least(_))));
            if !(other_bit || band) {
                return Err(format!("line {}: {name} is already on line {}{}", l.n, o.line.n, if bit(&want) { ", for the same option or for its whole value" } else { "" }));
            }
        }
        out.push(Asked { line: l, name, want });
    }
    Ok(out)
}

/// Why the values of SRC are not surely those of the vehicle, for the settings that count.
pub(crate) fn unsure(l: &Loaded, names: &[&String]) -> Vec<String> {
    let mut v = l.doubts();
    v.extend(l.telemetry.iter().map(|t| format!("{}: {t}", l.name)));
    v.extend(l.holes.iter().map(|h| format!("{}: {h}", l.name)));
    let mut moved: Vec<&str> = l.changed.iter().filter(|c| names.iter().any(|n| **n == c.name)).map(|c| c.name.as_str()).collect();
    moved.sort_unstable();
    moved.dedup();
    if !moved.is_empty() {
        v.push(format!("{}: changed while the log ran: {}", l.name, moved.join(", ")));
    }
    v
}

/// The checks of the lines in the list against the values.
fn hold(asked: &[Asked], l: &Loaded, book: &Book) -> Vec<Check> {
    let mut out = vec![];
    for a in asked {
        let Some(w) = a.want else { continue };
        let name = format!("{}: {}", a.name, a.line.f[1]);
        let found = l.params.get(&a.name).copied().zip(book.known.get(&a.name));
        let Some((v, about)) = found else {
            out.push(Check::new(&name, Res::Not, "it is not among the settings of SRC"));
            continue;
        };
        if book.twice.contains(&a.name) {
            out.push(Check::new(&name, Res::Not, "the description file describes it in two ways: use the file of your vehicle alone"));
            continue;
        }
        let words = match meaning(v, about) {
            Some(m) if m.is_empty() => shown(v),
            Some(m) => format!("{} ({m})", shown(v)),
            None => format!("{} (not documented)", shown(v)),
        };
        out.push(match holds(v, w) {
            Some(true) => Check::new(&name, Res::Pass, format!("it is {words}")),
            Some(false) => Check::new(&name, Res::Fail, format!("it is {words}")),
            None => Check::new(&name, Res::Not, format!("it is {words}, which is no mask of options")),
        });
    }
    out
}

pub(crate) fn sources(a: &Args, what: &str) -> Result<(Loaded, Book, String), String> {
    let src = params::load(Path::new(a.file(what)?))?;
    let meta = a.one("--meta")?.ok_or("--meta FILE is needed: apm.pdef.xml or parameters.json of your firmware")?;
    Ok((src, paramhelp::read(meta)?, meta.to_string()))
}

fn review(args: &[String], role: fn(&str, &Book) -> Role, kind: &str, title: &str, outside: &str) -> Result<i32, String> {
    let a = Args::parse(args, &["--meta", "--want"], &["--json"])?;
    let (src, book, meta) = sources(&a, "give one SRC: a settings file or a log")?;
    let lines = match a.one("--want")? {
        Some(f) => records::load(f, &["want", "leave"])?,
        None => vec![],
    };
    let asked = asked(&lines, &book, &meta, &|n: &str| role(n, &book) != Role::No, kind).map_err(|e| format!("{}: {e}", a.one("--want").ok().flatten().unwrap_or("")))?;
    // A switch without a function has nothing to decide on.
    let idle = |n: &str| is_switch(n) && book.known.get(n).and_then(|b| meaning(*src.params.get(n)?, b)).is_some_and(|m| ["do nothing", "unassigned"].contains(&m.to_lowercase().as_str()));
    let role = |n: &str| match role(n, &book) {
        Role::Decide if idle(n) => Role::Shown,
        r => r,
    };
    let here: Vec<&String> = src.params.keys().filter(|n| matches!(role(n), Role::Shown | Role::Decide)).collect();
    let dark: Vec<&str> = src.params.keys().filter(|n| role(n) == Role::Unknown && !asked.iter().any(|x| x.name == **n)).map(String::as_str).collect();
    let mut notes = vec![outside.to_string()];
    let mut told = vec![];
    let (mut unsaid, mut unknown) = (vec![], vec![]);
    for name in &here {
        let v = src.params[*name];
        let about = book.known.get(*name).filter(|_| !book.twice.contains(*name));
        let means = about.and_then(|b| meaning(v, b));
        let left = asked.iter().find(|x| x.name == **name && x.want.is_none()).map(|x| x.line.f[1].as_str());
        notes.push(format!("{name} = {}{}{}{}", shown(v), match &means { Some(m) if m.is_empty() => String::new(), Some(m) => format!(" {m}"), None => " (its meaning is not in the description file)".into() }, about.filter(|b| !b.title.is_empty()).map_or(String::new(), |b| format!(" [{}]", b.title)), left.map_or(String::new(), |w| format!(". Left as it is: {w}"))));
        told.push(json!({"name": name, "value": v, "meaning": means}));
        if means.is_none() {
            unknown.push(name.as_str());
        }
        if role(name) == Role::Decide && !asked.iter().any(|x| x.name == **name) {
            unsaid.push(name.as_str());
        }
    }
    let mut checks = hold(&asked, &src, &book);
    if here.is_empty() {
        checks.push(Check::new("Settings", Res::Not, format!("{} has no {kind} setting", src.name)));
    }
    if !unknown.is_empty() {
        checks.push(Check::new("Meaning", Res::Not, format!("{meta} does not say what these values are: {}", unknown.join(", "))));
    }
    if !unsaid.is_empty() {
        checks.push(Check::new("No decision", Res::Not, format!("{}. Write a Want or a Leave line for each", unsaid.join(", "))));
    }
    if !dark.is_empty() {
        let some: Vec<&str> = dark.iter().take(20).copied().collect();
        checks.push(Check::new("Settings without a description", Res::Not, format!("{meta} does not describe {} setting(s), so whether one is a {kind} setting cannot be determined: {}{}. Use the file of your firmware version, or write a Leave line", dark.len(), some.join(", "), if dark.len() > some.len() { " and more" } else { "" })));
    }
    if kind == "flight mode" {
        checks.extend(shared_channels(&src.params).into_iter().map(|c| Check::new("Switches", Res::Not, format!("{c}: one movement would do both"))));
    }
    for d in unsure(&src, &here) {
        checks.push(Check::new("The settings", Res::Not, d));
    }
    Ok(calc::show(title, &notes, &checks, json!({"settings": told}), a.has("--json")))
}

pub fn failsafes(args: &[String]) -> Result<i32, String> {
    review(args, failsafe_role, "failsafe", "Failsafe settings", "Reviewed: the settings that Pilot knows by name as a failsafe, and those whose description speaks of a failsafe")
}

pub fn modes(args: &[String]) -> Result<i32, String> {
    review(args, mode_role, "flight mode", "Flight modes", "Reviewed: the mode switch, and every other switch and button of the radio")
}

pub fn logset(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--meta", "--want", "--out"], &["--json"])?;
    let (src, book, meta) = sources(&a, "give one SRC: a settings file or a log")?;
    let list = a.one("--want")?.ok_or("--want LIST.txt is needed: what has to be recorded")?;
    let lines = records::load(list, &["want"])?;
    let asked = asked(&lines, &book, &meta, &is_logging, "logging").map_err(|e| format!("{list}: {e}"))?;
    if asked.iter().any(|x| matches!(x.want, Some(Want::Least(_) | Want::Most(_)))) {
        return Err(format!("{list}: a logging setting is set to one value: write = and the number, not a limit"));
    }
    let mut checks = hold(&asked, &src, &book);
    let names: Vec<&String> = asked.iter().map(|x| &x.name).collect();
    let doubts = unsure(&src, &names);
    checks.extend(doubts.iter().map(|d| Check::new("The settings", Res::Not, d.clone())));
    // What the makers do not document is not put into an aircraft.
    for x in &asked {
        let (Some(Want::Is(n)), Some(about)) = (x.want, book.known.get(&x.name)) else { continue };
        let documented = match paramhelp::judge(n, about) {
            Some((ok, _)) if about.bits.is_empty() => ok,
            _ => meaning(n, about).is_some(),
        };
        if !documented {
            checks.push(Check::new(&x.name, Res::Not, format!("{meta} does not document the value {} for it", shown(n))));
        }
    }
    let mut new = Params::new();
    for x in &asked {
        let Some(old) = src.params.get(&x.name) else { continue };
        let v = new.get(&x.name).copied().unwrap_or(*old);
        let next = match x.want {
            Some(Want::Bit(b, on)) => mask(v).map(|m| {
                let m: u64 = if on { m | (1 << b) } else { m & !(1 << b) };
                m as f64
            }),
            Some(Want::Is(n)) => Some(n),
            _ => None,
        };
        if let Some(n) = next {
            new.insert(x.name.clone(), n);
        }
    }
    new.retain(|n, v| !params::same(src.params[n], *v));
    let mut notes: Vec<String> = new.iter().map(|(n, v)| format!("To change: {n} from {} to {}", shown(src.params[n]), shown(*v))).collect();
    if let Some(out) = a.one("--out")? {
        // The file goes into an aircraft: every line of the list has to be in it, from values that are sure.
        if let Some(c) = checks.iter().find(|c| c.res == Res::Not) {
            return Err(format!("nothing was written: {}: {}", c.name, c.text));
        }
        if new.is_empty() {
            notes.push(format!("Every setting is as wanted, so {out} was not written"));
        } else {
            params::unwritable(&new)?;
            let (who, assumed) = params::owner(&src.owners, &src.params)?;
            let text = match Path::new(out).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
                Some("param") => {
                    // The file has no type, and the vehicle takes the value as a single float into 32 bits at most.
                    if let Some((n, v)) = new.iter().find(|(_, v)| v.fract() == 0. && (v.abs() > f64::from(i32::MAX) || f64::from(**v as f32) != **v)) {
                        return Err(format!("nothing was written: {n} would be {}, which does not reach the vehicle whole", shown(*v)));
                    }
                    params::ardupilot(&new)
                }
                Some("params") => {
                    notes.extend(assumed);
                    params::qground(&new, &src.types, who)?
                }
                _ => return Err("--out ends with .param (ArduPilot) or .params (QGroundControl)".into()),
            };
            std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
            notes.push(format!("Written: {out}, {} setting(s). Load it into the vehicle, and look at the first log", num(new.len() as f64)));
        }
    }
    Ok(calc::show("Logging settings", &notes, &checks, json!({"change": new}), a.has("--json")))
}
