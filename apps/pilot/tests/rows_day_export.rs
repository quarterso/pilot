//! Row 21 on the command line: `pilot flights FOLDER --to day.csv --to day.xlsx` writes a day's numbers, and the files are
//! read back here and held against numbers worked out by hand. The workbook is unzipped and its cells are read, so a file that
//! only starts with "PK" does not pass.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rows-day-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// 11 samples a second apart, `from` and `step` metres apart, whole numbers.
fn heights(from: i32, step: i32) -> String {
    (0..=10).fold("time,alt_m\n".to_string(), |a, t| a + &format!("{t},{}\n", from + step * t))
}

/// Flight a climbs from 0 m to 20 m: lowest 0, highest 20, mean 10 (a straight line: the mean of the ends).
/// Flight b falls from 100 m to 50 m: lowest 50, highest 100, mean 75.
fn day() -> PathBuf {
    let d = dir();
    std::fs::write(d.join("a.csv"), heights(0, 2)).unwrap();
    std::fs::write(d.join("b.csv"), heights(100, -5)).unwrap();
    std::fs::write(d.join("limits.txt"), "over the whole log\nalt_m stays <= 1000 m\n").unwrap();
    d
}

/// The table as the CSV has it: the head, and the rows as lists of cells (no cell of this test has a comma in it).
fn csv(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    // A cell with a comma or a quote in it stands in quotes, and a quote in it is written twice.
    let split = |l: &str| {
        let (mut cells, mut cell, mut quoted) = (vec![], String::new(), false);
        let mut chars = l.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' if quoted && chars.peek() == Some(&'"') => { cell.push('"'); chars.next(); }
                '"' => quoted = !quoted,
                ',' if !quoted => cells.push(std::mem::take(&mut cell)),
                c => cell.push(c),
            }
        }
        cells.push(cell);
        cells
    };
    let mut lines = text.lines().map(split);
    let head = lines.next().unwrap();
    (head, lines.collect())
}

fn near(a: &str, want: f64) {
    let v: f64 = a.parse().unwrap_or_else(|_| panic!("{a:?} is no number"));
    assert!((v - want).abs() < 1e-9, "{v} is not {want}");
}

#[test]
fn row_21_a_days_numbers_go_to_a_csv_that_reads_back_as_the_numbers_of_each_flight() {
    let d = day();
    let out = d.join("day.csv");
    let (code, said, err) = pilot(&["flights", s(&d), "--to", s(&out)]);
    assert_eq!(code, Some(0), "{said}{err}");
    let (head, rows) = csv(&std::fs::read_to_string(&out).unwrap());
    assert_eq!(rows.len(), 2, "one row for each flight: {rows:?}");
    assert!(rows.iter().all(|r| r.len() == head.len()), "every row is as wide as the head");
    assert_eq!((head[0].as_str(), rows[0][0].as_str(), rows[1][0].as_str()), ("Flight", "a.csv", "b.csv"));
    let at = |w: &str| head.iter().position(|h| h.starts_with(&format!("alt_m {w}"))).unwrap_or_else(|| panic!("{w}: {head:?}"));
    for (row, (lo, hi, mean)) in [(0, (0., 20., 10.)), (1, (50., 100., 75.))] {
        near(&rows[row][at("min")], lo);
        near(&rows[row][at("max")], hi);
        near(&rows[row][at("mean")], mean);
    }
}

/// The cells of one sheet of a workbook, by their place ("B2"): numbers as the text of the number, words as they are.
fn cells(xml: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<c r=\"") {
        rest = &rest[i + 6..];
        let at = rest[..rest.find('"').unwrap()].to_string();
        let end = rest.find("</c>").unwrap();
        let body = &rest[..end];
        let text = if let Some(v) = body.find("<v>") { body[v + 3..body.find("</v>").unwrap()].to_string() } else { let t = body.find("<t").unwrap(); let t = body[t..].find('>').unwrap() + t + 1; body[t..body.find("</t>").unwrap()].to_string() };
        out.insert(at, text);
        rest = &rest[end..];
    }
    out
}

#[test]
fn row_21_the_same_numbers_go_to_a_workbook_whose_cells_read_back() {
    let d = day();
    let out = d.join("day.xlsx");
    let (code, said, err) = pilot(&["flights", s(&d), "--to", s(&out)]);
    assert_eq!(code, Some(0), "{said}{err}");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(&out).unwrap())).unwrap();
    let mut read = |name: &str| {
        let mut t = String::new();
        z.by_name(name).unwrap_or_else(|_| panic!("{name} is not in the workbook")).read_to_string(&mut t).unwrap();
        t
    };
    let book = read("xl/workbook.xml");
    let at = book.find("<sheet name=\"Flight statistics\" sheetId=\"").expect("a sheet of the flight statistics") + "<sheet name=\"Flight statistics\" sheetId=\"".len();
    let n: usize = book[at..book[at..].find('"').unwrap() + at].parse().unwrap();
    let c = cells(&read(&format!("xl/worksheets/sheet{n}.xml")));
    // Row 1 is the head; rows 2 and 3 are the flights, in the order of their names.
    assert_eq!((c["A1"].as_str(), c["A2"].as_str(), c["A3"].as_str()), ("Flight", "a.csv", "b.csv"));
    let head: Vec<(&String, &String)> = c.iter().filter(|(k, _)| k.ends_with('1') && k.len() == 2).collect();
    let col = |w: &str| head.iter().find(|(_, v)| v.starts_with(&format!("alt_m {w}"))).map(|(k, _)| k[..1].to_string()).unwrap_or_else(|| panic!("{w}: {head:?}"));
    for (row, (lo, hi, mean)) in [(2, (0., 20., 10.)), (3, (50., 100., 75.))] {
        for (w, want) in [("min", lo), ("max", hi), ("mean", mean)] {
            near(&c[&format!("{}{row}", col(w))], want);
        }
    }
}

#[test]
fn row_21_a_log_that_cannot_be_read_is_a_row_that_says_so_and_never_a_row_of_zeros() {
    let d = day();
    std::fs::write(d.join("broken.csv"), "hello\nworld\n").unwrap();
    std::fs::write(d.join("empty.csv"), "").unwrap();
    std::fs::write(d.join("=SUM(1).csv"), heights(0, 2)).unwrap();
    let out = d.join("day.csv");
    let (code, said, err) = pilot(&["flights", s(&d), "--to", s(&out)]);
    assert!(matches!(code, Some(3) | Some(5)), "a day with a log that was not read is never a clean 0: {code:?} {said}{err}");
    let (head, rows) = csv(&std::fs::read_to_string(&out).unwrap());
    assert_eq!(rows.len(), 5, "{rows:?}");
    let row = |name: &str| rows.iter().find(|r| r[0] == name).unwrap_or_else(|| panic!("{name}: {rows:?}"));
    for bad in ["broken.csv", "empty.csv"] {
        let r = row(bad);
        assert!(r.last().unwrap().starts_with("Not read"), "{bad}: {r:?}");
        assert!(r[1..r.len() - 1].iter().all(|c| c.is_empty()), "{bad}: no number was made up: {r:?}");
    }
    // A name that a spreadsheet would run as a formula is written with a mark before it.
    assert_eq!(row("'=SUM(1).csv").len(), head.len());
    let min = head.iter().position(|h| h.starts_with("alt_m max")).unwrap();
    near(&row("a.csv")[min], 20.);
}

#[test]
fn row_21_an_export_that_cannot_be_made_whole_does_not_overwrite_or_pretend() {
    let d = day();
    let out = d.join("day.csv");
    assert_eq!(pilot(&["flights", s(&d), "--to", s(&out)]).0, Some(0));
    let first = std::fs::read(&out).unwrap();
    // A second run does not write over the first: it may have been handed in.
    let (code, _, err) = pilot(&["flights", s(&d), "--to", s(&out)]);
    assert_eq!(code, Some(2));
    assert!(err.contains("day.csv"), "{err}");
    assert_eq!(std::fs::read(&out).unwrap(), first);
    // An ending that is no table.
    let txt = d.join("day.txt");
    let (code, _, err) = pilot(&["flights", s(&d), "--to", s(&txt)]);
    assert_eq!(code, Some(2));
    assert!(err.contains(".csv") && err.contains(".xlsx"), "{err}");
    assert!(!txt.exists());
    // A folder with no log in it, and one that is not there, give no table.
    let empty = dir();
    let none = empty.join("none.csv");
    let (code, _, _) = pilot(&["flights", s(&empty), "--to", s(&none)]);
    assert!(matches!(code, Some(2) | Some(5)), "{code:?}");
    if none.exists() {
        assert_eq!(std::fs::read_to_string(&none).unwrap().lines().count(), 1, "only the head, no flight");
    }
    let (code, _, _) = pilot(&["flights", s(&empty.join("nowhere")), "--to", s(&empty.join("x.csv"))]);
    assert_eq!(code, Some(2));
}
