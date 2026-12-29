//! `pilot share REPORT... --out PACK.zip` (row 144): reports in one file that somebody else can open without Pilot, and can hold
//! to what was sent. `pilot share serve PACK.zip` shows a pack to others in the same network, from this computer. Nothing is
//! uploaded to a service.

use std::io::{Cursor, Read, Write};
use std::path::Path;

use crate::calc::{self, Check, Res};
use crate::field::Args;
use serde_json::json;

pub const HELP: &str = "pilot share REPORT [REPORT2 ...] --out PACK.zip --title TEXT [--hide TEXT]... [--json]
usage: pilot share check PACK.zip [--json]
usage: pilot share serve PACK.zip [--lan] [--port 8080]
  makes one zip of reports (.html, .htm, .md, .txt, .csv, .json, .kml, .pdf, .xlsx, .png, .jpg) with a page index.html that opens in any browser and lists each file with its SHA-256. Pilot sends nothing anywhere: you decide who gets the file.
  --hide: a text that must not leave, such as a serial number, a name or the first digits of your home position. When a file has it, nothing is written, and the file is named. A .pdf, a .xlsx and a picture cannot be searched for it: with --hide they are refused. Flight logs are refused in any case, since they hold positions and serial numbers: share the report of one.
  check: whether every file of a pack is the one that was put in. It finds damage and later changes to a file. It does not prove who made the pack.
  serve: others open the pack in a browser, with the address that is printed. Without --lan only this computer can; with it, whoever has the address and is in the same network can read it, over a line that is not encrypted, until you press Ctrl+C. The address has a key that nobody guesses. A pack that does not pass its check is not shown. Nobody can change anything.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const TEXTS: [&str; 7] = ["html", "htm", "md", "txt", "csv", "json", "kml"];
const OTHERS: [&str; 5] = ["pdf", "xlsx", "png", "jpg", "jpeg"];
const INDEX: &str = "index.html";
const LIST: &str = "manifest.json";
const KIND: &str = "pilot-share-1";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A name as a link has it: everything but plain letters, digits and - _ . as %XX.
fn link(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn size(n: usize) -> String {
    if n < 10_000 { format!("{n} bytes") } else { format!("{} kB", n / 1000) }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out", "--title", "--hide", "--port"], &["--json", "--lan"])?;
    if a.pos.first().is_some_and(|p| p == "serve") {
        let [_, pack] = a.pos.as_slice() else { return Err("share serve needs one pack".into()) };
        if a.has("--json") || a.opts.iter().any(|o| o.0 != "--port") {
            return Err("share serve takes a pack, --lan and --port, and nothing else".into());
        }
        let port = match a.one("--port")? {
            Some(p) => p.parse::<u16>().map_err(|_| "--port is a number from 0 to 65535".to_string())?,
            None => 0,
        };
        return serve(pack, a.has("--lan"), port);
    }
    if a.has("--lan") || a.one("--port")?.is_some() {
        return Err("--lan and --port belong to: pilot share serve PACK.zip".into());
    }
    if a.pos.first().is_some_and(|p| p == "check") {
        let [_, pack] = a.pos.as_slice() else { return Err("share check needs one pack".into()) };
        if !a.opts.is_empty() {
            return Err("share check takes a pack and nothing else".into());
        }
        return check(pack, a.has("--json"));
    }
    if a.pos.is_empty() {
        return Err("share needs the reports to put into the pack".into());
    }
    let out = a.one("--out")?.ok_or("--out PACK.zip is needed")?;
    if !Path::new(out).extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Err("--out ends with .zip".into());
    }
    let title = a.one("--title")?.map(str::trim).filter(|t| !t.is_empty()).ok_or("--title is needed: what these reports are about")?;
    let hide: Vec<&str> = a.all("--hide");
    if hide.iter().any(|h| h.trim().len() < 3) {
        return Err("--hide needs three letters or more".into());
    }
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for p in &a.pos {
        let name = Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| format!("{p} is not a file"))?;
        let end = Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let text = TEXTS.contains(&end.as_str());
        if !text && !OTHERS.contains(&end.as_str()) {
            return Err(format!("{name}: only reports go into a pack (.{}). A flight log holds positions and serial numbers", [&TEXTS[..], &OTHERS[..]].concat().join(", .")));
        }
        if [INDEX, LIST].contains(&name.to_lowercase().as_str()) || files.iter().any(|f| f.0.eq_ignore_ascii_case(&name)) {
            return Err(format!("{name}: this name is in the pack already. Rename the file"));
        }
        let bytes = quarter_report::read_file(p, crate::LARGEST_FILE).map_err(|e| format!("{p}: {e}"))?;
        if bytes.is_empty() {
            return Err(format!("{p}: it is empty"));
        }
        if !hide.is_empty() {
            if !text {
                return Err(format!("{name}: a .{end} cannot be searched for what --hide names, so it is not put into the pack"));
            }
            let said = std::str::from_utf8(&bytes).map_err(|_| format!("{name}: it is not plain text, so it cannot be searched for what --hide names"))?.to_lowercase();
            // A page writes some letters in its own way, so the text is looked for in both.
            let bare = said.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
            if let Some(h) = hide.iter().map(|h| h.trim().to_lowercase()).find(|h| said.contains(h.as_str()) || bare.contains(h.as_str())) {
                return Err(format!("{name} has \"{h}\" in it: nothing was written. Make the report again without it"));
            }
        }
        // A table with a position in it may be a log under a different name.
        if text && crate::log::read_opened(Path::new(p), &bytes, None).is_ok_and(|l| l.signals.keys().any(|k| ["lat", "latitude", "gps.lat"].contains(&crate::field::strip_unit(k).0.to_lowercase().as_str()))) {
            return Err(format!("{name} is a log with positions in it, and no report"));
        }
        files.push((name, bytes));
    }
    let hidden = title.to_lowercase();
    if let Some(h) = hide.iter().find(|h| hidden.contains(&h.trim().to_lowercase()) || files.iter().any(|f| f.0.to_lowercase().contains(&h.trim().to_lowercase()))) {
        return Err(format!("the title or the name of a file has \"{h}\" in it: nothing was written"));
    }
    let today = quarter_report::today();
    let rows: Vec<serde_json::Value> = files.iter().map(|(n, b)| json!({"file": n, "bytes": b.len(), "sha256": quarter_report::sha256(b)})).collect();
    let body: String = files.iter().map(|(n, b)| format!("<tr><td><a href=\"{}\">{}</a></td><td>{}</td><td class=\"h\">{}</td></tr>\n", link(n), esc(n), size(b.len()), quarter_report::sha256(b))).collect();
    let index = format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{t}</title><style>body{{font:14px/1.55 system-ui,sans-serif;max-width:880px;margin:48px auto;padding:0 28px;color:#1a1a1a}}td,th{{text-align:left;padding:8px 14px 8px 0;vertical-align:top}}.h{{font:11px/1.5 ui-monospace,monospace;overflow-wrap:anywhere}}</style></head><body><h1>{t}</h1><p>{today}. {n} file(s). Unpack the zip first, then open them from this page.</p><table><tr><th>File</th><th>Size</th><th>SHA-256</th></tr>\n{body}</table><p>Made with Pilot {v}. The numbers show whether a file was changed later. They do not show who made it.</p></body></html>\n", t = esc(title), n = files.len(), v = env!("CARGO_PKG_VERSION"));
    // The first page is what people read, so a change to it has to be found too.
    let list = json!({"kind": KIND, "title": title, "date": today, "index_sha256": quarter_report::sha256(index.as_bytes()), "files": rows});
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    let listed = format!("{list:#}\n");
    for (name, bytes) in [(INDEX, index.as_bytes()), (LIST, listed.as_bytes())].into_iter().chain(files.iter().map(|f| (f.0.as_str(), f.1.as_slice()))) {
        z.start_file(name, o).map_err(|e| format!("{name}: {e}"))?;
        z.write_all(bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    let pack = z.finish().map_err(|e| e.to_string())?.into_inner();
    std::fs::File::create_new(out).and_then(|mut f| f.write_all(&pack)).map_err(|e| format!("{out} was not written: {e}"))?;
    let checks: Vec<Check> = files.iter().map(|f| Check::new(&f.0, Res::Pass, format!("in the pack, {}", size(f.1.len())))).collect();
    let notes = [format!("Written: {out}. Nothing was sent. Look at each file before you do. `pilot share serve {out} --lan` shows it to others in your network"), if hide.is_empty() { "Not searched for anything that must not leave: name it with --hide".to_string() } else { format!("None of the files has: {}", hide.join(", ")) }];
    Ok(calc::show("Reports to share", &notes, &checks, list, a.has("--json")))
}

/// A pack: its list, its files, and the check of each.
struct Pack {
    list: serde_json::Value,
    files: Vec<(String, Result<Vec<u8>, String>)>,
    checks: Vec<Check>,
}

fn check(pack: &str, json_out: bool) -> Result<i32, String> {
    let p = inspect(pack)?;
    let notes = [format!("{}, {}. This does not prove who made the pack", p.list["title"].as_str().unwrap_or("no title"), p.list["date"].as_str().unwrap_or("no day"))];
    let n = p.list["files"].as_array().map_or(0, Vec::len);
    Ok(calc::show("Pack of reports", &notes, &p.checks, json!({"files": n}), json_out))
}

fn inspect(pack: &str) -> Result<Pack, String> {
    let bytes = quarter_report::read_file(pack, crate::LARGEST_FILE).map_err(|e| format!("{pack}: {e}"))?;
    let mut z = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|e| format!("{pack}: the zip is damaged: {e}"))?;
    let mut room = crate::LARGEST_FILE;
    let mut found: Vec<(String, Result<Vec<u8>, String>)> = vec![];
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| format!("{pack}: the zip is damaged: {e}"))?;
        let name = f.name().to_string();
        let mut b = vec![];
        // A file that does not come out whole is damaged; the others can still be judged.
        let read = f.take(room + 1).read_to_end(&mut b);
        room = room.checked_sub(b.len() as u64).ok_or_else(|| format!("{pack}: it is too large"))?;
        found.push((name, read.map(|_| b).map_err(|e| e.to_string())));
    }
    let list = found.iter().find(|f| f.0 == LIST).and_then(|f| f.1.as_ref().ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()).filter(|v| v["kind"] == KIND).ok_or_else(|| format!("{pack}: it has no list of its files. It is not a pack of Pilot, or it is damaged"))?;
    let rows = list["files"].as_array().cloned().unwrap_or_default();
    let mut checks = vec![];
    for r in &rows {
        let (Some(name), Some(hash)) = (r["file"].as_str(), r["sha256"].as_str()) else { return Err(format!("{pack}: its list is damaged")) };
        checks.push(match found.iter().find(|f| f.0 == name) {
            None => Check::new(name, Res::Fail, "it is in the list and not in the pack"),
            Some((_, Err(e))) => Check::new(name, Res::Fail, format!("it is damaged: {e}")),
            Some((_, Ok(b))) if quarter_report::sha256(b) == hash => Check::new(name, Res::Pass, "the file that was put in"),
            Some(_) => Check::new(name, Res::Fail, "it is not the file that was put in"),
        });
    }
    checks.push(match (found.iter().find(|f| f.0 == INDEX), list["index_sha256"].as_str()) {
        (Some((_, Ok(b))), Some(hash)) if quarter_report::sha256(b) == hash => Check::new(INDEX, Res::Pass, "the first page that was put in"),
        (_, None) => Check::new(INDEX, Res::Not, "the list has no number for the first page"),
        _ => Check::new(INDEX, Res::Fail, "the first page is missing or was changed"),
    });
    for (name, _) in found.iter().filter(|f| f.0 != INDEX && f.0 != LIST && !rows.iter().any(|r| r["file"] == f.0.as_str())) {
        checks.push(Check::new(name, Res::Fail, "it is not in the list: somebody added it"));
    }
    if rows.is_empty() {
        checks.push(Check::new("Files", Res::Not, "the list is empty"));
    }
    Ok(Pack { list, files: found, checks })
}

/// What a browser is told about a file, by the end of its name.
fn kind(name: &str) -> &'static str {
    match Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("md" | "txt" | "csv") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// A word that nobody guesses, out of the chance that the system gives each program.
fn key() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2u64)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// The address of this computer for others in its network. Nothing is sent: a connection of this kind only picks the way.
fn own_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    // One that only this computer can open is no address for others.
    s.local_addr().ok().map(|a| a.ip()).filter(|a| !a.is_loopback() && !a.is_unspecified())
}

/// One question of a browser. Only files that are in the pack are given, by the name that they have there.
fn answer(mut s: &std::net::TcpStream, key: &str, files: &[(String, Vec<u8>)]) -> std::io::Result<()> {
    use std::time::Duration;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(60)))?;
    let (mut head, mut part) = (Vec::<u8>::new(), [0u8; 1024]);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut part)?;
        if n == 0 || head.len() > 16_384 {
            return Ok(());
        }
        head.extend_from_slice(&part[..n]);
    }
    let first = String::from_utf8_lossy(&head).lines().next().unwrap_or("").to_string();
    let mut words = first.split(' ');
    let (how, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let asked = path.strip_prefix(&format!("/{key}/"));
    let none: &[u8] = b"There is nothing here. The address needs its key and a / at its end.";
    let (status, sort, body): (&str, &str, &[u8]) = match asked {
        _ if how != "GET" => ("405 Method Not Allowed", "text/plain; charset=utf-8", b"This pack is only for reading."),
        Some(name) => match files.iter().find(|f| link(&f.0) == name || (name.is_empty() && f.0 == INDEX)) {
            Some(f) => ("200 OK", kind(&f.0), f.1.as_slice()),
            None => ("404 Not Found", "text/plain; charset=utf-8", none),
        },
        None => ("404 Not Found", "text/plain; charset=utf-8", none),
    };
    // A report may have its own script (a replay has), and it can reach nothing outside of itself.
    let rules = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src 'self' data:; font-src data:";
    write!(s, "HTTP/1.1 {status}\r\nContent-Type: {sort}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {rules}\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(body)?;
    s.flush()
}

fn serve(pack: &str, lan: bool, port: u16) -> Result<i32, String> {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;
    /// Questions that are answered at one time.
    const MOST: usize = 16;
    let p = inspect(pack)?;
    if let Some(c) = p.checks.iter().find(|c| c.res != Res::Pass) {
        return Err(format!("{pack} is not shown to others: {}: {}", c.name, c.text));
    }
    let files: Vec<(String, Vec<u8>)> = p.files.into_iter().filter_map(|(n, b)| Some((n, b.ok()?))).collect();
    let l = std::net::TcpListener::bind((if lan { "0.0.0.0" } else { "127.0.0.1" }, port)).map_err(|e| format!("port {port}: {e}"))?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    let host = if lan { own_address().ok_or("this computer has no address in a network")?.to_string() } else { "127.0.0.1".to_string() };
    let key = key();
    println!("Open http://{host}:{port}/{key}/\n{} It ends with Ctrl+C.", if lan { "Whoever has this address and is in the same network can read these reports, over a line that is not encrypted, and cannot change anything." } else { "Only this computer can open it. With --lan, others in the same network can." });
    let _ = std::io::stdout().flush();
    let (files, busy) = (Arc::new(files), Arc::new(AtomicUsize::new(0)));
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        if busy.fetch_add(1, SeqCst) >= MOST {
            busy.fetch_sub(1, SeqCst);
            continue;
        }
        let (busy, key, files) = (busy.clone(), key.clone(), files.clone());
        std::thread::spawn(move || {
            // One question that goes wrong ends alone, and gives its place back.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(&s, &key, &files)));
            busy.fetch_sub(1, SeqCst);
        });
    }
    Ok(0)
}
