//! `pilot bulletin FILE.txt --out PAGE.html` (row 137): a technical report or a service bulletin, from a plain text file to a page
//! that can be handed in, with every table and figure numbered and every number that comes from a file held to that file.

use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day};
use serde_json::json;

pub const HELP: &str = "pilot bulletin FILE.txt --out PAGE.html|PAGE.md [--json]
  FILE.txt begins with lines `Key: value`, then a blank line, then the text.
  Every document: `Kind: report` or `Kind: bulletin`    `Number: TR-12`    `Title: ...`    `Revision: A | 2026-12-24 | what changed` (one for each revision, the last one is the one in force)    `Author: name`    `Approved: name | 2026-12-24` (without it the page is marked DRAFT)    `Source: report.json` (each file that the text rests on, beside FILE.txt)
  A bulletin also: `Applies to: hex 2, serial 0040 to 0052`    `Urgency: before next flight | within 25 h | optional`
  The text: `# Heading`, paragraphs, `- point`, tables as `| a | b |` with the first row as the heading and `Table: caption` in the line above, `Figure: picture.png | caption`, and `{report.json: checks.0.value}` for a number out of a JSON source: it is read from the file when the page is made, so that it cannot be typed wrongly.
  A report needs the headings Summary, Method, Results and Conclusion; a bulletin needs Reason, Action and Effect on weight and balance. FAIL: a heading that is missing, empty or with only TBD under it. Not checked: no approval, one by nobody (-), one older than the revision, or one on a day still to come.
  The page has the SHA-256 of every source. Nothing is written when a check FAILS, a source is missing, or the page is there already.
  exit 0 PASS, 3 FAIL, 5 written as a draft, 2 bad input";

const REPORT: [&str; 4] = ["Summary", "Method", "Results", "Conclusion"];
const BULLETIN: [&str; 3] = ["Reason", "Action", "Effect on weight and balance"];
const URGENCY: [&str; 2] = ["before next flight", "optional"];

enum Block {
    Head(String),
    Text(String),
    Points(Vec<String>),
    Table(String, Vec<Vec<String>>),
    Figure(String, String),
}

struct Source {
    name: String,
    hash: String,
    bytes: Vec<u8>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Puts the numbers of the sources where the text names them.
fn fill(text: &str, sources: &[Source], n: usize) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        let j = rest[i..].find('}').ok_or_else(|| format!("line {n}: a {{ has no }}"))? + i;
        let inside = &rest[i + 1..j];
        let (file, path) = inside.split_once(':').ok_or_else(|| format!("line {n}: \"{{{inside}}}\": write {{file.json: checks.0.value}}"))?;
        let s = sources.iter().find(|s| s.name == file.trim()).ok_or_else(|| format!("line {n}: {} is not one of the Source lines", file.trim()))?;
        let whole: serde_json::Value = serde_json::from_slice(&s.bytes).map_err(|e| format!("line {n}: {} is not JSON: {e}", s.name))?;
        let found = path.trim().split('.').try_fold(&whole, |v, k| match k.parse::<usize>() { Ok(i) if v.is_array() => v.get(i), _ => v.get(k) });
        out += &match found {
            Some(serde_json::Value::Number(x)) => x.as_f64().map_or_else(|| x.to_string(), calc::num),
            Some(serde_json::Value::String(x)) => x.clone(),
            Some(serde_json::Value::Bool(x)) => x.to_string(),
            _ => return Err(format!("line {n}: {} has no value at {}", s.name, path.trim())),
        };
        rest = &rest[j + 1..];
    }
    Ok(out + rest)
}

fn picture(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { Some("image/png") } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("image/jpeg") } else { None }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let v = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        (0..4).map(move |i| if i <= c.len() { char::from(A[(v >> (18 - 6 * i) & 63) as usize]) } else { '=' })
    }).collect()
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let file = a.file("bulletin needs a text file")?;
    let out = a.one("--out")?.ok_or("--out PAGE.html is needed")?;
    let markdown = match Path::new(out).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("html") => false,
        Some("md") => true,
        _ => return Err("--out ends with .html or .md".into()),
    };
    let text = quarter_report::read_text(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let dir = Path::new(file).parent().unwrap_or(Path::new(""));
    let at = |n: usize, e: &str| format!("{file}: line {n}: {e}");
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let gap = lines.iter().position(|l| l.trim().is_empty()).ok_or_else(|| format!("{file}: a blank line has to stand between the keys and the text"))?;
    let mut keys: Vec<(usize, String, String)> = vec![];
    for (i, l) in lines[..gap].iter().enumerate() {
        let (k, v) = l.split_once(':').ok_or_else(|| at(i + 1, "write Key: value"))?;
        let k = k.trim().to_lowercase();
        if !["kind", "number", "title", "revision", "author", "approved", "source", "applies to", "urgency"].contains(&k.as_str()) {
            return Err(at(i + 1, &format!("\"{k}\" is not known")));
        }
        if v.trim().is_empty() {
            return Err(at(i + 1, &format!("{k} is empty")));
        }
        if !["revision", "source", "author"].contains(&k.as_str()) && keys.iter().any(|x| x.1 == k) {
            return Err(at(i + 1, &format!("{k} is written twice")));
        }
        keys.push((i + 1, k, v.trim().to_string()));
    }
    let get = |k: &str| keys.iter().find(|x| x.1 == k).map(|x| x.2.clone());
    let need = |k: &str| get(k).ok_or_else(|| format!("{file}: the line {k} is missing"));
    let bulletin = match need("kind")?.as_str() {
        "report" => false,
        "bulletin" => true,
        x => return Err(format!("{file}: \"{x}\" is not report or bulletin")),
    };
    let (number, title, _) = (need("number")?, need("title")?, need("author")?);
    let authors = keys.iter().filter(|x| x.1 == "author").map(|x| x.2.clone()).collect::<Vec<_>>().join(", ");
    let mut checks = vec![];
    let mut revisions: Vec<[String; 3]> = vec![];
    for (n, _, v) in keys.iter().filter(|x| x.1 == "revision") {
        let f: Vec<&str> = v.split('|').map(str::trim).collect();
        let [name, date, what] = f.as_slice() else { return Err(at(*n, "write Revision: A | 2026-12-24 | what changed")) };
        let on = day(date, *n).map_err(|e| format!("{file}: {e}"))?.to_string();
        if revisions.iter().any(|r| r[0] == *name) || revisions.last().is_some_and(|r| r[1] > on) {
            return Err(at(*n, "the revisions stand in their order, each with its own name"));
        }
        revisions.push([name.to_string(), on, what.to_string()]);
    }
    let now = revisions.last().cloned().ok_or_else(|| format!("{file}: the line revision is missing"))?;
    // An approval is one of the revision in force: one that is older was given to a different text.
    let approved = match get("approved") {
        None => None,
        Some(v) => {
            let (who, on) = v.split_once('|').ok_or_else(|| format!("{file}: write Approved: name | 2026-12-24"))?;
            Some((who.trim().to_string(), day(on.trim(), 0).map_err(|e| format!("{file}: approved: {e}"))?.to_string()))
        }
    };
    // Days are written YYYY-MM-DD, so their words are in the order of the days.
    let today = chrono::Local::now().date_naive().to_string();
    let valid = approved.as_ref().is_some_and(|x| x.1 >= now[1] && x.1 <= today && records::named(&x.0));
    checks.push(match &approved {
        Some((who, on)) if valid => Check::new("Approval", Res::Pass, format!("{who}, {on}")),
        Some((who, _)) if !records::named(who) => Check::new("Approval", Res::Not, "the Approved line names no person: the page is a draft"),
        Some((_, on)) if *on > today => Check::new("Approval", Res::Not, format!("the approval is dated {on}, a day that is still to come: the page is a draft")),
        Some((_, on)) => Check::new("Approval", Res::Not, format!("the approval of {on} is older than revision {} of {}", now[0], now[1])),
        None => Check::new("Approval", Res::Not, "not approved: the page is a draft"),
    });
    if bulletin {
        let (who, urgency) = (need("applies to")?, need("urgency")?);
        let within = urgency.strip_prefix("within ").is_some_and(|t| crate::field::qty(t, &[crate::field::Dim::Time], "urgency").is_ok());
        if !within && !URGENCY.contains(&urgency.as_str()) {
            return Err(format!("{file}: \"{urgency}\" is not before next flight, within 25 h or optional"));
        }
        checks.push(Check::new("Applies to", Res::Pass, format!("{who}; {urgency}")));
    } else if get("applies to").is_some() || get("urgency").is_some() {
        return Err(format!("{file}: applies to and urgency belong to a bulletin"));
    }
    let mut sources: Vec<Source> = vec![];
    for (n, _, name) in keys.iter().filter(|x| x.1 == "source") {
        let bytes = quarter_report::read_file(quarter_engine::reach::beside(dir, name), crate::LARGEST_FILE).map_err(|e| at(*n, &format!("{name}: {e}")))?;
        sources.push(Source { name: name.clone(), hash: quarter_report::sha256(&bytes), bytes });
    }

    let mut blocks: Vec<Block> = vec![];
    let mut caption: Option<String> = None;
    // Whether the line before belongs to the same paragraph, list or table.
    let mut joined = false;
    for (i, raw) in lines.iter().enumerate().skip(gap) {
        let n = i + 1;
        let l = raw.trim();
        if l.is_empty() {
            joined = false;
            continue;
        }
        if let Some(c) = l.strip_prefix("Table:") {
            caption = Some(fill(c.trim(), &sources, n).map_err(|e| format!("{file}: {e}"))?);
            joined = false;
            continue;
        }
        let said = |t: &str| fill(t, &sources, n).map_err(|e| format!("{file}: {e}"));
        if let Some(h) = l.strip_prefix("# ") {
            blocks.push(Block::Head(said(h.trim())?));
            joined = false;
        } else if let Some(f) = l.strip_prefix("Figure:") {
            let (name, c) = f.split_once('|').ok_or_else(|| at(n, "write Figure: picture.png | caption"))?;
            blocks.push(Block::Figure(name.trim().into(), said(c.trim())?));
            joined = false;
        } else if l.starts_with('|') {
            let row: Vec<String> = l.trim_matches('|').split('|').map(|c| said(c.trim())).collect::<Result<_, _>>()?;
            match blocks.last_mut() {
                Some(Block::Table(_, rows)) if joined => {
                    if rows[0].len() != row.len() {
                        return Err(at(n, &format!("this row has {} cells, and the heading has {}", row.len(), rows[0].len())));
                    }
                    rows.push(row);
                }
                _ => blocks.push(Block::Table(caption.take().ok_or_else(|| at(n, "a table needs the line Table: caption above it"))?, vec![row])),
            }
            joined = true;
        } else if let Some(p) = l.strip_prefix("- ") {
            let p = said(p)?;
            match blocks.last_mut() {
                Some(Block::Points(v)) if joined => v.push(p),
                _ => blocks.push(Block::Points(vec![p])),
            }
            joined = true;
        } else {
            let t = said(l)?;
            match blocks.last_mut() {
                Some(Block::Text(p)) if joined => *p += &format!(" {t}"),
                _ => blocks.push(Block::Text(t)),
            }
            joined = true;
        }
    }
    if caption.is_some() {
        return Err(format!("{file}: a Table line has no table below it"));
    }
    for want in if bulletin { &BULLETIN[..] } else { &REPORT[..] } {
        let i = blocks.iter().position(|b| matches!(b, Block::Head(h) if h.eq_ignore_ascii_case(want)));
        checks.push(match i {
            None => Check::new(want, Res::Fail, "this heading is missing"),
            Some(i) if blocks.get(i + 1).is_none_or(|b| matches!(b, Block::Head(_))) => Check::new(want, Res::Fail, "nothing stands under this heading"),
            Some(i) if blocks[i + 1..].iter().take_while(|b| !matches!(b, Block::Head(_))).all(|b| matches!(b, Block::Text(t) if !records::said(t))) => Check::new(want, Res::Fail, "only a word such as TBD stands under this heading"),
            Some(_) => Check::new(want, Res::Pass, "written"),
        });
    }
    if let Some(c) = checks.iter().find(|c| c.res == Res::Fail) {
        let why = format!("not written: {}: {}", c.name, c.text);
        return Ok(calc::show(&format!("{number}: {title}"), &[why], &checks, json!({"number": number}), a.has("--json")));
    }

    // The page, in one of two ways of writing it.
    let word = if bulletin { "Service bulletin" } else { "Technical report" };
    let mut facts: Vec<(String, String)> = vec![("Number".into(), number.clone()), ("Revision".into(), format!("{} of {}", now[0], now[1])), ("Author".into(), authors)];
    for k in ["applies to", "urgency"] {
        facts.extend(get(k).map(|v| (format!("{}{}", k[..1].to_uppercase(), &k[1..]), v)));
    }
    facts.push(("Approved".into(), if let (true, Some((who, on))) = (valid, &approved) { format!("{who}, {on}") } else { "DRAFT, NOT APPROVED".into() }));
    let mut s = String::new();
    let row = |cells: &[String], tag: &str| format!("<tr>{}</tr>", cells.iter().map(|c| format!("<{tag}>{}</{tag}>", esc(c))).collect::<String>());
    let md = |cells: &[String]| format!("| {} |\n", cells.iter().map(|c| c.replace('|', "\\|")).collect::<Vec<_>>().join(" | "));
    let table = |s: &mut String, rows: &[Vec<String>]| {
        if markdown {
            *s += &md(&rows[0]);
            *s += &format!("|{}\n", " --- |".repeat(rows[0].len()));
            rows[1..].iter().for_each(|r| *s += &md(r));
            *s += "\n";
        } else {
            *s += &format!("<table>{}{}</table>\n", row(&rows[0], "th"), rows[1..].iter().map(|r| row(r, "td")).collect::<String>());
        }
    };
    let head = |s: &mut String, level: usize, t: &str| *s += &if markdown { format!("{} {t}\n\n", "#".repeat(level)) } else { format!("<h{level}>{}</h{level}>\n", esc(t)) };
    let plain = |s: &mut String, t: &str| *s += &if markdown { format!("{t}\n\n") } else { format!("<p>{}</p>\n", esc(t)) };
    if !markdown {
        s += &format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{} {}</title><style>body{{font:14px/1.55 system-ui,sans-serif;max-width:780px;margin:48px auto;padding:0 28px;color:#1a1a1a}}table{{border-collapse:collapse;margin:8px 0 20px}}th,td{{text-align:left;padding:6px 14px 6px 0;border-bottom:1px solid #ccc;vertical-align:top;overflow-wrap:anywhere}}img{{max-width:100%}}@media print{{body{{margin:0}}figure,tr{{break-inside:avoid}}}}</style></head><body>\n", esc(&number), esc(&title));
    }
    head(&mut s, 1, &title);
    plain(&mut s, &if valid { word.to_string() } else { format!("{word}. DRAFT, NOT APPROVED") });
    let mut top = vec![vec!["Item".to_string(), "Value".to_string()]];
    top.extend(facts.into_iter().map(|(k, v)| vec![k, v]));
    table(&mut s, &top);
    let (mut tables, mut figures) = (0, 0);
    for b in &blocks {
        match b {
            Block::Head(h) => head(&mut s, 2, h),
            Block::Text(t) => plain(&mut s, t),
            Block::Points(v) => s += &if markdown { v.iter().map(|p| format!("- {p}\n")).collect::<String>() + "\n" } else { format!("<ul>{}</ul>\n", v.iter().map(|p| format!("<li>{}</li>", esc(p))).collect::<String>()) },
            Block::Table(c, rows) => {
                tables += 1;
                plain(&mut s, &format!("Table {tables}. {c}"));
                table(&mut s, rows);
            }
            Block::Figure(name, c) => {
                figures += 1;
                let bytes = quarter_report::read_file(quarter_engine::reach::beside(dir, name), crate::LARGEST_FILE).map_err(|e| format!("{file}: {name}: {e}"))?;
                let kind = picture(&bytes).ok_or_else(|| format!("{file}: {name} is not a PNG or JPEG picture"))?;
                s += &if markdown { format!("![Figure {figures}. {c}]({name})\n\nFigure {figures}. {c}\n\n") } else { format!("<figure><img alt=\"{}\" src=\"data:{kind};base64,{}\"><figcaption>Figure {figures}. {}</figcaption></figure>\n", esc(c), base64(&bytes), esc(c)) };
            }
        }
    }
    head(&mut s, 2, "Revisions");
    let mut list = vec![["Revision", "Day", "What changed"].map(String::from).to_vec()];
    list.extend(revisions.iter().map(|r| r.to_vec()));
    table(&mut s, &list);
    if !sources.is_empty() {
        head(&mut s, 2, "Sources");
        let mut list = vec![["File", "SHA-256"].map(String::from).to_vec()];
        list.extend(sources.iter().map(|x| vec![x.name.clone(), x.hash.clone()]));
        table(&mut s, &list);
    }
    plain(&mut s, "Signature: ____________________  Date: ________");
    if !markdown {
        s += "</body></html>\n";
    }
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    let notes = [format!("Written: {out}, revision {} of {}, {tables} table(s), {figures} figure(s), {} source(s)", now[0], now[1], sources.len())];
    Ok(calc::show(&format!("{number}: {title}"), &notes, &checks, json!({"number": number, "revision": now[0], "tables": tables, "figures": figures}), a.has("--json")))
}
