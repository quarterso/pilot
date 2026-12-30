//! Rows 82 and 78, on the command line.
//!   82  `pilot rocket A.ork --against B.ork`   two versions of a rocket file side by side
//!   78  `pilot motor FILE.eng`                 a thrust curve read: burn time, total impulse, average and peak thrust

use std::path::{Path, PathBuf};
use std::process::Command;

use pilot::rocket::ork::{FIRST, open};

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-rows-rocket-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(d: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let f = d.join(name);
    std::fs::write(&f, bytes).unwrap();
    f
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn pilot(args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(args).output().unwrap();
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

// ---------------------------------------------------------------- row 82

/// The first rocket with the mass of its fins set to `grams` in the file (the design's own mass, not a calculated one).
fn rocket(grams: Option<f64>) -> Vec<u8> {
    let mut f = open(FIRST.as_bytes()).unwrap();
    if let Some(g) = grams {
        let fins = f.rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap();
        assert!(f.set(&fins.node, "overridemass", &format!("{}", g / 1e3)));
    }
    f.write().unwrap()
}

fn fins_name() -> String {
    open(FIRST.as_bytes()).unwrap().rocket().parts.into_iter().find(|p| p.kind == "fins").unwrap().name
}

/// The fins weigh 10 g in version 1 and 20 g in version 2, and nothing else is touched: one change of the part, and the
/// liftoff mass of the flight goes up by those 10 g.
#[test]
fn row_82_two_versions_of_a_rocket_are_told_apart_with_what_changed_and_what_it_does() {
    let d = dir();
    let (a, b) = (put(&d, "v1.ork", &rocket(Some(10.))), put(&d, "v2.ork", &rocket(Some(20.))));
    let (code, out, err) = pilot(&["rocket", s(&a), "--against", s(&b)]);
    assert_eq!(code, Some(1), "different rockets end 1: {out}{err}");
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let part = format!("{}, mass: 10.0 g -> 20.0 g", fins_name());
    assert!(lines.contains(&part.as_str()), "{part:?} is not in {out}");
    let liftoff = lines.iter().find_map(|l| l.strip_prefix("Flight, Liftoff mass: ").or_else(|| l.strip_prefix("Flight, Mass without motor: "))).unwrap_or_else(|| panic!("{out}"));
    let grams: Vec<f64> = liftoff.split(" -> ").map(|x| x.trim_end_matches(" g").parse().unwrap()).collect();
    assert!((grams[1] - grams[0] - 10.).abs() <= 1.0, "{liftoff}");
    assert!(lines[0].contains("v1.ork") && lines[0].contains("v2.ork"), "{out}");
    // The other way round it is the other way round.
    let (code, back, _) = pilot(&["rocket", s(&b), "--against", s(&a)]);
    assert_eq!(code, Some(1));
    assert!(back.contains(&format!("{}, mass: 20.0 g -> 10.0 g", fins_name())), "{back}");
}

/// The words for two files with nothing between them. A copy without motor files has no flight to compare, and says so.
fn no_difference() -> &'static str {
    if pilot::rocket::motor::known().is_empty() {
        "No difference found in the parts (mass, length, place) or in the stability.\nThe flight is not worked out: there is no thrust data for a motor. No flight was compared."
    } else {
        "No difference found in the parts (mass, length, place) or in the flight."
    }
}

#[test]
fn row_82_the_same_rocket_written_twice_shows_no_difference_and_ends_0() {
    let d = dir();
    let (a, b) = (put(&d, "a.ork", &rocket(None)), put(&d, "b.ork", FIRST.as_bytes()));
    let (code, out, err) = pilot(&["rocket", s(&a), "--against", s(&b)]);
    assert_eq!((code, out.trim()), (Some(0), no_difference()), "{err}");
}

#[test]
fn row_82_what_is_no_rocket_is_refused_and_says_which_file() {
    let d = dir();
    let ok = put(&d, "ok.ork", &rocket(None));
    for (name, bytes) in [("empty.ork", &b""[..]), ("junk.ork", &[0xff, 0xfe, 0x00][..]), ("words.ork", &b"not a rocket"[..]), ("cut.ork", &FIRST.as_bytes()[..FIRST.len() / 2])] {
        let f = put(&d, name, bytes);
        for args in [[s(&ok), s(&f)], [s(&f), s(&ok)]] {
            let (code, out, err) = pilot(&["rocket", args[0], "--against", args[1]]);
            assert_eq!(code, Some(2), "{name}: {out}{err}");
            assert!(err.contains(name), "{name}: {err}");
            assert!(!out.contains("No difference"), "{name}: {out}");
        }
    }
    let (code, _, err) = pilot(&["rocket", s(&ok), "--against", s(&d.join("nowhere.ork"))]);
    assert_eq!(code, Some(2));
    assert!(err.contains("nowhere.ork"), "{err}");
    // --against with no file is no comparison.
    assert_eq!(pilot(&["rocket", s(&ok), "--against"]).0, Some(2));
}

// ---------------------------------------------------------------- row 78

/// Rises to 50 N in 0.2 s, holds to 1.0 s, falls to 0 at 1.2 s. By trapezoids: 0.2 * 50 / 2 + 0.8 * 50 + 0.2 * 50 / 2 =
/// 5 + 40 + 5 = 50 Ns, between 40 and 80: class F. Average 50 / 1.2 = 41.7 N. Peak 50 N.
const F50: &str = "; a test motor\nF50 29 124 6-10 0.03 0.1 Acme Rocketry\n 0.0 0\n 0.2 50\n 1.0 50\n 1.2 0\n";
/// 0 to 100 N in 1 s and back in 1 s: 50 + 50 = 100 Ns, between 80 and 160: class G. Average 50 N, burn 2 s. No delay.
const G100: &str = "G100 29 124 - 0.05 0.12 Acme\n 0 0\n 1 100\n 2 0\n";

#[test]
fn row_78_a_thrust_curve_is_read_and_its_burn_impulse_and_thrust_are_told() {
    let d = dir();
    let f = put(&d, "f50.eng", F50.as_bytes());
    let (code, out, err) = pilot(&["motor", s(&f)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    assert_eq!(
        lines,
        ["F50, Acme Rocketry", "size: 29 mm by 124 mm", "delays: 6, 10 s", "burn time: 1.2 s", "total impulse: 50.0 Ns, class F", "average thrust: 41.7 N", "peak thrust: 50.0 N", "propellant: 30 g of 100 g"],
        "{out}"
    );
}

#[test]
fn row_78_a_file_with_two_motors_tells_both() {
    let d = dir();
    let f = put(&d, "two.eng", format!("{F50}{G100}").as_bytes());
    let (code, out, err) = pilot(&["motor", s(&f)]);
    assert_eq!(code, Some(0), "{out}{err}");
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 16, "{out}");
    assert_eq!(&lines[8..], ["G100, Acme", "size: 29 mm by 124 mm", "delays: none", "burn time: 2.0 s", "total impulse: 100.0 Ns, class G", "average thrust: 50.0 N", "peak thrust: 100.0 N", "propellant: 50 g of 120 g"], "{out}");
}

#[test]
fn row_78_a_curve_that_cannot_be_trusted_is_refused_with_its_line_and_prints_no_number() {
    let d = dir();
    let head = "X1 18 70 3 0.01 0.02 Me\n";
    let cases: Vec<(&str, String, &str)> = vec![
        ("empty.eng", String::new(), "there is no motor in it"),
        ("nohead.eng", "0.1 10\n".into(), "line 1"),
        ("backwards.eng", format!("{head}0.5 1\n0.4 1\n"), "line 3"),
        ("nan.eng", format!("{head}0.1 nan\n0.5 0\n"), "line 2"),
        ("negative.eng", format!("{head}0.1 -4\n0.5 0\n"), "line 2"),
        ("prose.eng", "this is a motor\n".into(), "line 1"),
        ("zero.eng", format!("{head}0 0\n1 0\n"), "no thrust"),
        ("huge.eng", format!("{head}0 0\n1e200 1e200\n2e200 0\n"), "impulse"),
    ];
    for (name, text, why) in cases {
        let f = put(&d, name, text.as_bytes());
        let (code, out, err) = pilot(&["motor", s(&f)]);
        assert_eq!(code, Some(2), "{name}: {out}{err}");
        assert!(err.contains(why) && err.contains(name), "{name}: {err}");
        assert!(!out.contains("Ns"), "{name}: a number was printed for a curve that was refused: {out}");
    }
    let f = put(&d, "junk.eng", &[0xff, 0xfe, 0x00]);
    assert_eq!(pilot(&["motor", s(&f)]).0, Some(2));
    assert_eq!(pilot(&["motor", s(&d.join("nowhere.eng"))]).0, Some(2));
}
