//! `pilot rocket A.ork --against B.ork` with parts of one name (two centering rings, several bulkheads): they are paired by
//! what they are and where they stand, never by name alone. A file against itself has no change; one part changed, removed,
//! added or swapped is reported as that part only.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The first rocket with its centering rings replaced by rings that are all named "Ring": (mass in grams, offset in metres).
fn rocket(rings: &[(f64, f64)]) -> Vec<u8> {
    let first = pilot::rocket::ork::FIRST;
    let (a, b) = (first.find("<centeringring>").unwrap(), first.rfind("</centeringring>").unwrap() + "</centeringring>".len());
    let blocks: String = rings.iter().map(|(g, off)| format!("<centeringring><name>Ring</name><axialoffset method=\"bottom\">{off}</axialoffset><position type=\"bottom\">{off}</position><material type=\"bulk\" density=\"630.0\">Birch plywood</material><length>0.003</length><outerradius>auto</outerradius><innerradius>auto</innerradius><overridemass>{}</overridemass></centeringring>", g / 1e3)).collect();
    format!("{}{blocks}{}", &first[..a], &first[b..]).into_bytes()
}

fn ring_rows(a: &[u8], b: &[u8]) -> Vec<String> {
    pilot::rocket::changes(a, b).unwrap().iter().filter(|c| c.0 == "Ring").map(pilot::rocket::change_line).collect()
}

fn put(name: &str, bytes: &[u8]) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-parts-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(name), bytes).unwrap();
    d.join(name)
}

fn against(a: &Path, b: &Path) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("rocket").arg(a).arg("--against").arg(b).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

const THREE: [(f64, f64); 3] = [(10., -0.06), (20., -0.04), (30., -0.02)];

#[test]
fn a_rocket_with_parts_of_one_name_has_no_change_against_itself() {
    for rings in [&THREE[..2], &THREE[..]] {
        let f = put("a.ork", &rocket(rings));
        let (code, out) = against(&f, &f);
        assert_eq!(code, Some(0), "{} rings: {out}", rings.len());
        assert!(out.contains("No difference found"), "{out}");
    }
}

#[test]
fn one_changed_part_of_three_is_that_part_only() {
    let (a, b) = (rocket(&THREE), rocket(&[(10., -0.06), (21., -0.04), (30., -0.02)]));
    assert_eq!(ring_rows(&a, &b), ["Ring, mass: 20.0 g -> 21.0 g"]);
    let (code, out) = against(&put("a.ork", &a), &put("b.ork", &b));
    assert_eq!(code, Some(1), "{out}");
}

#[test]
fn one_removed_from_the_middle_is_that_part_only() {
    let (a, b) = (rocket(&THREE), rocket(&[THREE[0], THREE[2]]));
    assert_eq!(ring_rows(&a, &b), ["removed: Ring, centering ring: 20.0 g"]);
    // The other way round it was added.
    assert_eq!(ring_rows(&b, &a), ["added: Ring, centering ring: 20.0 g"]);
}

#[test]
fn one_added_at_the_end_or_in_the_middle_is_that_part_only() {
    let two = rocket(&[THREE[0], THREE[2]]);
    assert_eq!(ring_rows(&two, &rocket(&[THREE[0], THREE[2], (40., -0.01)])), ["added: Ring, centering ring: 40.0 g"]);
    assert_eq!(ring_rows(&two, &rocket(&[THREE[0], (25., -0.03), THREE[2]])), ["added: Ring, centering ring: 25.0 g"]);
}

/// Two of the three trade masses: both are said, each with its own numbers, and the third is not.
#[test]
fn two_swapped_parts_are_both_said_and_the_third_is_not() {
    let (a, b) = (rocket(&THREE), rocket(&[(20., -0.06), (10., -0.04), (30., -0.02)]));
    let mut rows = ring_rows(&a, &b);
    rows.sort();
    assert_eq!(rows, ["Ring, mass: 10.0 g -> 20.0 g", "Ring, mass: 20.0 g -> 10.0 g"]);
}

/// One removed and one changed at once, with the same name and nothing else to tell them apart by: it is said that it cannot
/// be told which, and no part is named as changed.
#[test]
fn what_cannot_be_paired_is_said_and_not_guessed() {
    let (a, b) = (rocket(&THREE), rocket(&[(11., -0.06), THREE[2]]));
    let rows = ring_rows(&a, &b);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].contains("cannot be told") && rows[0].contains("2 before -> 1 after"), "{rows:?}");
}

/// A log with no limits file beside it: exit 2, and the words say which file to write and give a line for it.
#[test]
fn a_check_with_no_limits_file_says_which_file_to_write_and_gives_a_line() {
    let log = put("run.csv", b"time,x\n0,1\n1,2\n2,3\n");
    for (command, file, line) in [
        ("step", "step.txt", "Loop: Roll"),
        ("vibe", "vibe.txt", "Sensor: Accel"),
        ("gps", "gps.txt", "Receiver: GPS"),
        ("ending", "ending.txt", "Ends within <= 2 m"),
        ("failsafe", "failsafe.txt", "Rule: Link loss"),
        ("track", "track.txt", "Axis: Roll"),
        ("rate", "rate.txt", "Axis: Roll"),
        ("config", "config.txt", "Must not change:"),
        ("sensors", "sensors.txt", "Clipping events <= 0"),
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg(command).arg(&log).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{command}: {err}");
        assert!(err.contains(&format!("Write {}", log.parent().unwrap().join(file).display())) && err.contains("for example:") && err.contains(line), "{command}: {err}");
    }
}

/// Copying the lines that the message suggests, exactly as they are, into the file that it names gives a run with a result: never
/// exit 2 for the file.
#[test]
fn the_suggested_lines_are_enough_to_run_with() {
    let log = put("run.csv", b"time,x\n0,1\n1,2\n2,3\n");
    for command in ["step", "vibe", "gps", "ending", "failsafe", "track", "rate", "config", "sensors"] {
        let ask = |l: &Path| Command::new(env!("CARGO_BIN_EXE_pilot")).arg(command).arg(l).output().unwrap();
        let o = ask(&log);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        let file = err.split("Write ").nth(1).and_then(|r| r.split(" (or").next()).unwrap_or_else(|| panic!("{command}: {err}")).to_string();
        let lines: Vec<&str> = err.split("for example:\n").nth(1).unwrap().lines().take_while(|l| l.starts_with("  ")).map(|l| &l[2..]).collect();
        std::fs::write(&file, lines.join("\n") + "\n").unwrap();
        let o = ask(&log);
        assert_ne!(o.status.code(), Some(2), "{command}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}
