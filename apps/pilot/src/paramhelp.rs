//! `pilot paramhelp` (row 117): what a setting is and which values its makers document, read from the description file of
//! the firmware that the person brings: apm.pdef.xml (ArduPilot) or parameters.json (PX4). No range is built in.

use std::collections::BTreeMap;
use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::params;
use serde_json::{json, Value};
use xmltree::{Element, XMLNode};

pub const HELP: &str = "pilot paramhelp --meta FILE [SRC] [--name NAME ...] [--json]
  FILE: the description of the settings for your firmware version: apm.pdef.xml (ArduPilot) or parameters.json (PX4). SRC: a settings file (.param, .params) or a log. With --name: what the setting is, its unit, its documented range and values, and the value in SRC. Without --name: every setting of SRC is compared with its documented range, or with its list of values when it has no range. A documented range is the advice of the firmware's makers: a value outside it is worth a look and is not always wrong. A setting that FILE does not describe, or gives no range or list for, is Not checked.
  exit 0 PASS, 3 a value is outside, 5 Not checked, 2 bad input";

#[derive(Clone, Default, PartialEq)]
pub(crate) struct About {
    pub title: String,
    text: String,
    pub unit: String,
    low: Option<f64>,
    high: Option<f64>,
    pub values: Vec<(f64, String)>,
    /// The names of the bits, for a setting that is a mask.
    pub bits: Vec<(u32, String)>,
}

impl About {
    /// Whether the title or the text has a word, however it is written: "failsafe", "fail-safe" or "Fail safe".
    pub fn speaks_of(&self, word: &str) -> bool {
        format!("{} {}", self.title, self.text).to_lowercase().replace([' ', '-', '\n', '\r', '\t'], "").contains(word)
    }
}

#[derive(Default)]
pub(crate) struct Book {
    pub known: BTreeMap<String, About>,
    /// Names that the file describes twice, not the same way.
    pub twice: Vec<String>,
}

impl Book {
    fn add(&mut self, name: &str, about: About) {
        match self.known.get(name) {
            Some(old) if *old != about => self.twice.push(name.to_string()),
            _ => {
                self.known.insert(name.to_string(), about);
            }
        }
    }
}

/// "0:Fast Attitude,1:Medium Attitude": a comma without a number and a colon after it belongs to the name before it.
fn bits(text: &str) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = vec![];
    for piece in text.split(',') {
        match (piece.split_once(':').and_then(|(n, w)| Some((n.trim().parse::<u32>().ok()?, w.trim().to_string()))), out.last_mut()) {
            (Some(b), _) => out.push(b),
            (None, Some(last)) => last.1 += &format!(",{piece}"),
            (None, None) => {}
        }
    }
    out
}

fn walk(e: &Element, book: &mut Book) {
    for c in e.children.iter().filter_map(XMLNode::as_element) {
        if c.name != "param" {
            walk(c, book);
            continue;
        }
        let attr = |k: &str| c.attributes.get(k).map_or(String::new(), |v| v.trim().to_string());
        let name = attr("name");
        // A setting of one kind of vehicle is written "ArduCopter:NAME".
        let name = name.rsplit(':').next().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let mut about = About { title: attr("humanName"), text: attr("documentation"), ..About::default() };
        for f in c.children.iter().filter_map(XMLNode::as_element) {
            let text = f.get_text().map_or(String::new(), |t| t.trim().to_string());
            if f.name == "field" {
                match f.attributes.get("name").map(String::as_str) {
                    Some("Range") => {
                        let w: Vec<Option<f64>> = text.split_whitespace().map(calc::number).collect();
                        if let [Some(a), Some(b)] = w.as_slice() {
                            if a <= b {
                                (about.low, about.high) = (Some(*a), Some(*b));
                            }
                        }
                    }
                    Some("Units") => about.unit = text,
                    Some("Bitmask") => about.bits = bits(&text),
                    _ => {}
                }
            } else if f.name == "bitmask" {
                // The same bits can stand in a field "Bitmask" too: they replace those, or each name would be there twice.
                about.bits = f.children.iter().filter_map(XMLNode::as_element).filter_map(|b| Some((b.attributes.get("code")?.trim().parse::<u32>().ok()?, b.get_text().map_or(String::new(), |t| t.trim().to_string())))).collect();
            } else if f.name == "values" {
                for v in f.children.iter().filter_map(XMLNode::as_element) {
                    if let Some(code) = v.attributes.get("code").and_then(|s| calc::number(s)) {
                        about.values.push((code, v.get_text().map_or(String::new(), |t| t.trim().to_string())));
                    }
                }
            }
        }
        book.add(name, about);
    }
}

pub(crate) fn read(file: &str) -> Result<Book, String> {
    let bytes = quarter_report::read_file(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(format!("{file}: it is too large for a description of settings"));
    }
    let mut book = Book::default();
    if bytes.iter().find(|b| !b.is_ascii_whitespace() && **b < 0x80) == Some(&b'{') {
        let doc: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{file}: not whole JSON: {e}"))?;
        let list = doc["parameters"].as_array().ok_or_else(|| format!("{file}: it has no list of parameters"))?;
        for p in list {
            let text = |k: &str| p[k].as_str().unwrap_or("").to_string();
            let Some(name) = p["name"].as_str() else { continue };
            let values = p["values"].as_array().into_iter().flatten().filter_map(|v| Some((v["value"].as_f64()?, v["description"].as_str().unwrap_or("").to_string()))).collect();
            let bits = p["bitmask"].as_array().into_iter().flatten().filter_map(|b| Some((u32::try_from(b["index"].as_u64()?).ok()?, b["description"].as_str().unwrap_or("").to_string()))).collect();
            book.add(name, About { title: text("shortDesc"), text: text("longDesc"), unit: text("units"), low: p["min"].as_f64(), high: p["max"].as_f64(), values, bits });
        }
    } else {
        if crate::rocket::ork::too_deep(&bytes) {
            return Err(format!("{file}: it is nested too deep to be a description of settings"));
        }
        let root = Element::parse(std::io::Cursor::new(bytes)).map_err(|e| format!("{file}: not whole XML: {e}"))?;
        walk(&root, &mut book);
    }
    if book.known.is_empty() {
        return Err(format!("{file}: it describes no setting. It should be apm.pdef.xml or parameters.json"));
    }
    Ok(book)
}

/// Whether a value is past a limit by more than what a 32-bit number loses.
fn past(v: f64, limit: f64, upwards: bool) -> bool {
    let by = if upwards { v - limit } else { limit - v };
    by > 1e-6 * limit.abs() + 1e-12
}

/// PASS or FAIL with why, or None when the file gives nothing to compare with.
pub(crate) fn judge(v: f64, a: &About) -> Option<(bool, String)> {
    let unit = if a.unit.is_empty() { String::new() } else { format!(" {}", a.unit) };
    let listed = a.values.iter().find(|x| (x.0 - v).abs() <= 1e-6 * v.abs().max(1.));
    if a.low.is_some() || a.high.is_some() {
        let outside = a.low.is_some_and(|l| past(v, l, false)) || a.high.is_some_and(|h| past(v, h, true));
        let show = |x: Option<f64>| x.map_or("no limit".to_string(), params::shown);
        // A value that the file lists by name is documented, also outside the range (-1 for "off").
        let ok = !outside || listed.is_some();
        return Some((ok, format!("{}{unit}, documented range {} to {}{}", params::shown(v), show(a.low), show(a.high), listed.map_or(String::new(), |x| format!(", listed as {}", x.1)))));
    }
    listed.map(|x| (true, format!("{}{unit}, listed as {}", params::shown(v), x.1)))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--meta", "--name"], &["--json"])?;
    let meta = a.one("--meta")?.ok_or("--meta FILE is needed: apm.pdef.xml or parameters.json of your firmware")?;
    let book = read(meta)?;
    let names = a.all("--name");
    let src = match a.pos.as_slice() {
        [] if !names.is_empty() => None,
        [f] => Some(params::load(Path::new(f))?),
        _ => return Err("give one SRC (a settings file or a log), or --name NAME".into()),
    };
    let mut checks = vec![];
    let mut notes = vec![];
    let mut told = vec![];
    let file_name = Path::new(meta).file_name().map_or_else(|| meta.to_string(), |n| n.to_string_lossy().into_owned());
    let asked: Vec<String> = if names.is_empty() { src.iter().flat_map(|s| s.params.keys().cloned()).collect() } else { names.iter().map(|n| n.to_uppercase()).collect() };
    let (mut fine, mut unknown) = (0, vec![]);
    for name in &asked {
        let about = book.known.get(name).filter(|_| !book.twice.contains(name));
        let value = src.as_ref().and_then(|s| s.params.get(name).copied());
        if !names.is_empty() {
            match book.known.get(name) {
                Some(k) => {
                    notes.push(format!("{name}: {}", k.title));
                    if !k.text.is_empty() {
                        notes.push(format!("  {}", k.text));
                    }
                    let show = |x: Option<f64>| x.map_or("not given".to_string(), params::shown);
                    notes.push(format!("  unit: {}, range: {} to {}", if k.unit.is_empty() { "none" } else { &k.unit }, show(k.low), show(k.high)));
                    if !k.values.is_empty() {
                        notes.push(format!("  values: {}", k.values.iter().map(|v| format!("{} = {}", params::shown(v.0), v.1)).collect::<Vec<_>>().join(", ")));
                    }
                    told.push(json!({"name": name, "title": k.title, "unit": k.unit, "low": k.low, "high": k.high, "value": value}));
                }
                None => checks.push(Check::new(name, Res::Not, format!("{file_name} does not describe it"))),
            }
            if book.twice.contains(name) {
                checks.push(Check::new(name, Res::Not, format!("{file_name} describes it in two ways: see which one is for your vehicle")));
                continue;
            }
        }
        let (Some(about), Some(value)) = (about, value) else {
            if src.is_some() && names.is_empty() {
                unknown.push(name.clone());
            } else if src.is_some() && book.known.contains_key(name) {
                checks.push(Check::new(name, Res::Not, "it is not among the settings of SRC"));
            }
            continue;
        };
        match judge(value, about) {
            Some((true, text)) => {
                fine += 1;
                if !names.is_empty() {
                    checks.push(Check::new(name, Res::Pass, text));
                }
            }
            Some((false, text)) => checks.push(Check::new(name, Res::Fail, text)),
            None if names.is_empty() => unknown.push(name.clone()),
            None => checks.push(Check::new(name, Res::Not, "the file gives no range for it, and its value is not in a list")),
        }
    }
    if names.is_empty() {
        if fine > 0 {
            checks.push(Check::new("Documented ranges", Res::Pass, format!("{fine} setting(s) are inside what {file_name} documents")));
        }
        if !unknown.is_empty() {
            let some: Vec<&str> = unknown.iter().take(20).map(String::as_str).collect();
            checks.push(Check::new("Not compared", Res::Not, format!("{} setting(s) have no usable description in {file_name}: {}{}", unknown.len(), some.join(", "), if unknown.len() > 20 { " and more" } else { "" })));
        }
    }
    if let Some(s) = &src {
        for d in s.doubts() {
            checks.push(Check::new("The settings", Res::Not, d));
        }
        if let Some(d) = s.began() {
            notes.push(d);
        }
    }
    if checks.is_empty() && told.is_empty() {
        return Err("there is nothing to tell or to compare".into());
    }
    Ok(calc::show("Settings and their documented values", &notes, &checks, json!({"settings": told}), a.has("--json")))
}
