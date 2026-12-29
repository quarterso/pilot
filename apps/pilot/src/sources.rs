//! `pilot sources keep SRC KEEP` and `pilot sources check KEEP SRC` (row 132): the source files of a flight or a design, hashed and kept,
//! and a check, later, of what changed.
//!
//! `keep SRC KEEP`: every file under the folder SRC (all levels, in the order of their paths) is read, its SHA-256 and size are written
//! into `KEEP/manifest.txt`, and a copy of it is put under `KEEP/copy/` with the same path; each copy is read back and must hash the
//! same. KEEP must not be there yet and must not be inside SRC (nor SRC inside KEEP): nothing is written over anything. A link, or a file
//! that is not a plain file, is refused: the folder is not followed through a link. `--skip NAME` (as many times as you like) leaves
//! out the files and folders of that name at every level, such as `--skip .git`; the manifest says what was skipped, and a check skips the
//! same. The manifest is
//! ```text
//! # Pilot manifest of source files. Hash (SHA-256), size in bytes and path (with / ) of each file.
//! Skip: .git
//! File: ba7816bf... | 3 | src/a.c
//! End: 1
//! ```
//! and the `End` line counts the files: a manifest that was cut has none, or fewer, and is refused.
//! `check KEEP SRC`: the files of SRC are read and held against the manifest. Each is the same, CHANGED (its hash differs: both are
//! said), MISSING (in the manifest, not in the folder; a folder where the file was is MISSING too) or NEW (in the folder, not in the
//! manifest). The kept copy is held against the manifest too: a copy that is gone or no longer matches is said, because then the
//! manifest has nothing to restore from. Exit 0 when nothing differs, 1 when something does, 5 when a file could not be read, 2 for bad input.
//! The hash tells that a file differs, not why, and a file that was changed and changed back is the same.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::calc::{self, num, Check, Res};
use crate::field::Args;
use serde_json::json;

pub const HELP: &str = "pilot sources keep SRC KEEP [--skip NAME]... [--json]
  reads every file under the folder SRC, writes KEEP/manifest.txt with the SHA-256 and size of each, and a copy of each under KEEP/copy/ (read back and hashed again). KEEP must not be there yet. Links are refused; --skip NAME skips files and folders of that name.
usage: pilot sources check KEEP SRC [--json]
  holds the files of SRC against KEEP/manifest.txt: which file changed (both hashes), is missing or is new, and whether the kept copy still matches. The manifest ends with a line `End: N` that counts the files; one that lacks it may be cut and is refused.
  exit 0 nothing differs, 1 something differs, 5 a file could not be read, 2 bad input";

const BIG: u64 = 512 * 1024 * 1024;

struct Entry {
    hash: String,
    size: u64,
}

fn walk(root: &Path, rel: &str, skip: &[String], out: &mut Vec<String>) -> Result<(), String> {
    let dir = if rel.is_empty() { root.to_path_buf() } else { root.join(rel) };
    let mut names: Vec<std::fs::DirEntry> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.collect::<Result<_, _>>().map_err(|e| format!("{}: {e}", dir.display()))?;
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let name = e.file_name().into_string().map_err(|_| format!("{}: a name that is not text (not UTF-8): it cannot be written in a manifest", dir.display()))?;
        if skip.iter().any(|s| *s == name) {
            continue;
        }
        if name.contains('\n') || name.contains('\r') {
            return Err(format!("{}: a name with a line break in it: it cannot be written in a manifest", dir.display()));
        }
        let at = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        let ft = e.file_type().map_err(|x| format!("{at}: {x}"))?;
        if ft.is_symlink() {
            return Err(format!("{at} is a link: links are not followed, and nothing is kept. Take it out, or --skip {name}"));
        } else if ft.is_dir() {
            walk(root, &at, skip, out)?;
        } else if ft.is_file() {
            out.push(at);
        } else {
            return Err(format!("{at} is not a plain file or a folder: nothing is kept. Take it out, or --skip {name}"));
        }
    }
    Ok(())
}

fn hash_of(path: &Path) -> Result<Entry, String> {
    let len = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if len > BIG {
        return Err(format!("{}: {} bytes: a file over 512 MB is not read by this command", path.display(), len));
    }
    let bytes = quarter_report::read_file(path, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Entry { hash: quarter_report::sha256(&bytes), size: bytes.len() as u64 })
}

fn skips(a: &Args) -> Result<Vec<String>, String> {
    let v: Vec<String> = a.all("--skip").into_iter().map(str::to_string).collect();
    if v.iter().any(|s| s.is_empty() || s.contains('/') || s.contains('|') || s.contains('\n')) {
        return Err("--skip is a name of a file or folder, without a slash".into());
    }
    Ok(v)
}

fn keep(a: &Args) -> Result<i32, String> {
    let [_, src, kept] = a.pos.as_slice() else { return Err("keep needs two folders: pilot sources keep SRC KEEP".into()) };
    let (src_p, keep_p) = (Path::new(src), Path::new(kept));
    if !src_p.is_dir() {
        return Err(format!("{src} is not a folder"));
    }
    if keep_p.exists() {
        return Err(format!("{kept} is there already: nothing is written over it. Take another name"));
    }
    let src_c = quarter_report::place::real(src_p).map_err(|e| format!("{src}: {e}"))?;
    // KEEP is not there yet: its parent says where it would be.
    let parent = keep_p.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let keep_c = quarter_report::place::real(parent).map_err(|e| format!("{kept}: the folder for it is not there ({e})"))?.join(keep_p.file_name().ok_or_else(|| format!("{kept} is not a name for a folder"))?);
    if quarter_report::place::lies_in(&keep_c, &src_c) || quarter_report::place::lies_in(&src_c, &keep_c) {
        return Err(format!("{kept} and {src} lie one inside the other: the copy would be kept inside what it keeps. Take another place"));
    }
    let skip = skips(a)?;
    let mut files = vec![];
    walk(&src_c, "", &skip, &mut files)?;
    if files.is_empty() {
        return Err(format!("{src} has no file to keep"));
    }
    let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
    for f in &files {
        entries.insert(f.clone(), hash_of(&src_c.join(f))?);
    }
    std::fs::create_dir(&keep_c).map_err(|e| format!("{kept}: {e}"))?;
    let copy = keep_c.join("copy");
    for (f, e) in &entries {
        let to: PathBuf = copy.join(f);
        std::fs::create_dir_all(to.parent().unwrap_or(&copy)).map_err(|x| format!("{}: {x}", to.display()))?;
        std::fs::copy(src_c.join(f), &to).map_err(|x| format!("{}: {x}", to.display()))?;
        let back = hash_of(&to)?;
        if back.hash != e.hash {
            return Err(format!("{}: the copy does not hash like the source (a file that changed while it was copied?): the keep in {kept} is not complete and must not be used", to.display()));
        }
    }
    let mut m = String::from("# Pilot manifest of source files. Hash (SHA-256), size in bytes and path (with /) of each file.\n");
    for s in &skip {
        m += &format!("Skip: {s}\n");
    }
    for (f, e) in &entries {
        m += &format!("File: {} | {} | {f}\n", e.hash, e.size);
    }
    m += &format!("End: {}\n", entries.len());
    let mpath = keep_c.join("manifest.txt");
    std::fs::write(&mpath, &m).map_err(|e| format!("{}: {e}", mpath.display()))?;
    let total: u64 = entries.values().map(|e| e.size).sum();
    let mut notes = vec![format!("{} file(s), {total} bytes, from {src} into {kept} (manifest.txt, and the copy under copy/)", entries.len())];
    if !skip.is_empty() {
        notes.push(format!("skipped, by name: {}", skip.join(", ")));
    }
    for (f, e) in &entries {
        notes.push(format!("{}  {:>10}  {f}", e.hash, e.size));
    }
    let checks = vec![Check::new("Sources kept", Res::Pass, format!("{} file(s) hashed, copied and the copies read back", entries.len()))];
    let extra = json!({"folder": src, "keep": kept, "files": entries.iter().map(|(f, e)| json!({"path": f, "sha256": e.hash, "size": e.size})).collect::<Vec<_>>(), "bytes": total, "skipped": skip});
    Ok(calc::show("Source files kept", &notes, &checks, extra, a.has("--json")))
}

fn read_manifest(path: &Path) -> Result<(BTreeMap<String, Entry>, Vec<String>), String> {
    let text = quarter_report::read_text(path, crate::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let (mut files, mut skip, mut end): (BTreeMap<String, Entry>, Vec<String>, Option<usize>) = (BTreeMap::new(), vec![], None);
    for (i, raw) in text.lines().enumerate() {
        let at = format!("{}: line {}", path.display(), i + 1);
        let line = raw.trim_end();
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if end.is_some() {
            return Err(format!("{at}: something follows the End line"));
        }
        if let Some(r) = line.strip_prefix("Skip: ") {
            skip.push(r.to_string());
        } else if let Some(r) = line.strip_prefix("End: ") {
            end = Some(r.trim().parse::<usize>().map_err(|_| format!("{at}: End says how many files there are, such as End: 3"))?);
        } else if let Some(r) = line.strip_prefix("File: ") {
            let f: Vec<&str> = r.splitn(3, " | ").collect();
            if f.len() != 3 {
                return Err(format!("{at}: a file line is: File: HASH | SIZE | PATH"));
            }
            if f[0].len() != 64 || !f[0].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                return Err(format!("{at}: \"{}\" is not a SHA-256 (64 letters a to f and digits)", f[0]));
            }
            let size = f[1].parse::<u64>().map_err(|_| format!("{at}: the size \"{}\" is not a whole number of bytes", f[1]))?;
            let p = f[2];
            if p.is_empty() || p.starts_with('/') || p.contains('\\') || p.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
                return Err(format!("{at}: the path \"{p}\" is not a path inside the folder"));
            }
            if files.insert(p.to_string(), Entry { hash: f[0].to_string(), size }).is_some() {
                return Err(format!("{at}: the path \"{p}\" is written twice"));
            }
        } else {
            return Err(format!("{at}: cannot read \"{line}\". A line is Skip:, File: or End:"));
        }
    }
    let Some(n) = end else { return Err(format!("{}: it has no End line, so it may be cut. The last line must be End: and the number of files", path.display())) };
    if n != files.len() {
        return Err(format!("{}: the End line says {n} files, and the manifest has {}: it was cut, or a line was lost", path.display(), files.len()));
    }
    if files.is_empty() {
        return Err(format!("{}: it has no file", path.display()));
    }
    Ok((files, skip))
}

fn check(a: &Args) -> Result<i32, String> {
    let [_, kept, src] = a.pos.as_slice() else { return Err("check needs the keep and the folder: pilot sources check KEEP SRC".into()) };
    if !Path::new(src).is_dir() {
        return Err(format!("{src} is not a folder"));
    }
    let (manifest, skip) = read_manifest(&Path::new(kept).join("manifest.txt"))?;
    let mut now = vec![];
    walk(Path::new(src), "", &skip, &mut now)?;
    let (mut same, mut changed, mut missing, mut new, mut damaged, mut unread) = (0usize, vec![], vec![], vec![], vec![], vec![]);
    for (p, e) in &manifest {
        let path = Path::new(src).join(p);
        if !now.contains(p) {
            missing.push(p.clone());
        } else {
            match hash_of(&path) {
                Ok(h) if h.hash == e.hash => same += 1,
                Ok(h) => changed.push((p.clone(), e.hash.clone(), e.size, h.hash, h.size)),
                Err(x) => unread.push(x),
            }
        }
        match hash_of(&Path::new(kept).join("copy").join(p)) {
            Ok(h) if h.hash == e.hash => {}
            Ok(_) => damaged.push((p.clone(), "no longer matches the manifest")),
            Err(_) => damaged.push((p.clone(), "is gone or cannot be read")),
        }
    }
    for p in &now {
        if !manifest.contains_key(p) {
            new.push(p.clone());
        }
    }
    let differs = !changed.is_empty() || !missing.is_empty() || !new.is_empty() || !damaged.is_empty();
    let code = if differs { 1 } else if !unread.is_empty() { 5 } else { 0 };
    let result = match code {
        0 => "same",
        1 => "different",
        _ => "Not checked",
    };
    let mut lines = vec![format!("{src} against {kept}: {} file(s) in the manifest, {} in the folder; {same} the same", manifest.len(), now.len())];
    for (p, was, ws, is, is_s) in &changed {
        lines.push(format!("CHANGED  {p}: was {was} ({ws} bytes), is {is} ({is_s} bytes)"));
    }
    for p in &missing {
        lines.push(format!("MISSING  {p}"));
    }
    for p in &new {
        lines.push(format!("NEW      {p}"));
    }
    for (p, why) in &damaged {
        lines.push(format!("COPY     {p}: the kept copy {why}"));
    }
    for u in &unread {
        lines.push(format!("NOT READ {u}"));
    }
    if a.has("--json") {
        println!(
            "{:#}",
            json!({"title": "Source files checked", "result": result, "exit": code, "same": same, "files_in_manifest": manifest.len(), "files_in_folder": now.len(),
            "changed": changed.iter().map(|c| json!({"path": c.0, "was": c.1, "was_size": c.2, "now": c.3, "now_size": c.4})).collect::<Vec<_>>(),
            "missing": missing, "new": new, "copy_damaged": damaged.iter().map(|d| json!({"path": d.0, "why": d.1})).collect::<Vec<_>>(), "not_read": unread, "skipped": skip})
        );
    } else {
        println!("Source files checked: {}", if code == 0 { "nothing differs".to_string() } else { format!("{} changed, {} missing, {} new, {} kept copies not matching{}", changed.len(), missing.len(), new.len(), damaged.len(), if unread.is_empty() { String::new() } else { format!(", {} not read", num(unread.len() as f64)) }) });
        for l in &lines {
            println!("  {l}");
        }
        if !skip.is_empty() {
            println!("  skipped, by name, as when it was kept: {}", skip.join(", "));
        }
    }
    Ok(code)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--skip"], &["--json"])?;
    match a.pos.first().map(String::as_str) {
        Some("keep") => keep(&a),
        Some("check") => {
            if !a.all("--skip").is_empty() {
                return Err("--skip is for keep: a check skips what the manifest says was skipped".into());
            }
            check(&a)
        }
        _ => Err("say what to do: pilot sources keep SRC KEEP, or pilot sources check KEEP SRC".into()),
    }
}
