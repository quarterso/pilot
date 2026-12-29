//! Independent re-check of qa/close-pilot. Each test tries to break one claim of the branch.

use pilot::compare::{CompareOptions, compare_as};
use pilot::flight::Flight;
use pilot::log::{Cut, FlightLog, Series};
use pilot::sensors::{Done, Kind, Limit, Seen, compass, judge};
use quarter_report::limits::Answer;
use std::process::Command;

fn put(text: &str, name: &str) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-rcp-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, text).unwrap();
    f
}

fn compare(a: &std::path::Path, b: &std::path::Path, extra: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).arg("compare").arg(a).arg(b).args(extra).output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn table(n: usize, end: &str) -> String {
    let mut s = String::from("time_s,alt_m\n");
    for i in 0..n {
        s += &format!("{},{}\n", i, i * 2);
    }
    s.truncate(s.len() - 1);
    s + end
}

// ---- compare ----

/// The real command, on real files: two different files that both end without a line end and read the same exit 5.
#[test]
fn the_command_on_two_cut_csv_files_exits_5() {
    let (a, b) = (put(&table(100, ""), "a.csv"), put(&table(100, ""), "b.csv"));
    // Different bytes in a way that reads the same: the second has Windows line ends.
    let b_crlf = put(&table(100, "").replace('\n', "\r\n"), "c.csv");
    let (code, out) = compare(&a, &b_crlf, &[]);
    assert_eq!(code, Some(5), "{out}");
    assert!(out.contains("both logs may be cut"), "{out}");
    // Byte for byte the same file twice stays a same.
    let (code, out) = compare(&a, &b, &[]);
    assert_eq!(code, Some(0), "{out}");
    // One whole, one cut: 5. Both whole, different bytes: 0.
    let whole = put(&format!("{}\n", table(100, "")), "w.csv");
    let whole2 = put(&format!("{}\r\n", table(100, "").replace('\n', "\r\n")), "w2.csv");
    assert_eq!(compare(&a, &whole, &[]).0, Some(5));
    assert_eq!(compare(&whole, &a, &[]).0, Some(5));
    assert_eq!(compare(&whole, &whole2, &[]).0, Some(0));
    // Both cut and they differ: 1, and a limit that fails in the new one stays 3.
    let other = put(&table(100, "").replace("50,100", "50,101"), "d.csv");
    let (code, out) = compare(&a, &other, &[]);
    assert_eq!(code, Some(1), "{out}");
    let (code, out) = compare(&a, &b_crlf, &["--limit", "alt_m:0:10"]);
    assert_eq!(code, Some(3), "{out}");
}

fn log(source: &str, signals: &[&str], cut: Option<Option<Vec<&str>>>, dropped: bool) -> FlightLog {
    let mut l = FlightLog { source: source.into(), ..FlightLog::default() };
    for s in signals {
        let t: Vec<f64> = (0..300).map(|i| f64::from(i) / 10.).collect();
        l.signals.insert((*s).into(), Series { v: t.clone(), t });
    }
    l.cut = cut.map(|c| Cut { signals: c.map(|v| v.into_iter().map(String::from).collect()), dropped, why: "the file ends with no line end, so its last row may be cut".into(), fix: "Export it again.".into() });
    l
}

/// A cut that can change only one signal, while the two files differ only in another: still a same of the others, and the
/// notes must not shout "cut" for a signal that was not touched. And a cut that touches a signal both have: 5.
#[test]
fn both_cut_depends_on_what_the_cut_can_touch() {
    let o = CompareOptions::default();
    let touching = |c| Some(Some(c));
    let r = compare_as(&log("a", &["alt_m", "x"], touching(vec!["x"]), false), &log("b", &["alt_m", "x"], touching(vec!["x"]), false), &o, false);
    assert_eq!(r.exit.code(), 5, "{:?}", r.cut_notes);
    // A cut that touches a signal neither log has: nothing was at risk, a clean same.
    let r = compare_as(&log("a", &["alt_m"], touching(vec!["nothing"]), false), &log("b", &["alt_m"], touching(vec!["nothing"]), false), &o, false);
    assert_eq!(r.exit.code(), 0, "{:?}", r.cut_notes);
    // Either one dropped its record: not a same either.
    let r = compare_as(&log("a", &["alt_m"], Some(None), true), &log("b", &["alt_m"], Some(None), true), &o, false);
    assert_eq!(r.exit.code(), 5, "{:?}", r.cut_notes);
    // Exit 5 always has a note that says why.
    for (x, y) in [(true, true), (true, false), (false, true)] {
        let a = log("a", &["alt_m"], x.then_some(None), false);
        let b = log("b", &["alt_m"], y.then_some(None), false);
        let r = compare_as(&a, &b, &o, false);
        assert!(r.exit.code() != 5 || !r.cut_notes.is_empty(), "{x} {y}: exit 5 with no note");
    }
}

// ---- compass ----

/// The truth of the field against throttle: a share of the field with no throttle, g(0) = 0 and g(1) = 1.
fn field(shape: &str, g: f64) -> f64 {
    match shape {
        "linear" => g,
        "square" => g * g,
        "power1.5" => g.powf(1.5),
        "sqrt" => g.sqrt(),
        "saturating" => (1. - (-3. * g).exp()) / (1. - (-3f64).exp()),
        _ => unreachable!(),
    }
}

/// Throttle values in [lo, hi]: evenly, or mostly at one hover with a few excursions.
fn throttles(lo: f64, hi: f64, hover: bool) -> Vec<f64> {
    (0..400)
        .map(|i| {
            let u = f64::from(i) / 399.;
            if hover && i % 10 != 0 { (lo + hi) / 2. + (u - 0.5) * 0.08 } else { lo + (hi - lo) * u }
        })
        .collect()
}

fn verdict(c: &pilot::sensors::Compass, limit: f64) -> Answer {
    let d = Done { kind: Kind::Compass, sensor: "MAG".into(), of: "", found: Ok(Seen::Compass(c.clone(), "CTUN.ThO".into())) };
    judge(&Limit { kind: Kind::Compass, bound: limit, allowed: None }, &d, true).answer
}

/// Sweeps flights over the throttle range they flew, the shape of the field, how bad it is and the limit, and returns each
/// time that the answer was Held while the field at full throttle really changed more than the limit.
fn false_passes(shapes: &[&str], full_flown: Option<bool>) -> Vec<String> {
    let mut bad = vec![];
    for shape in shapes {
        for lo in [0., 0.1, 0.2, 0.3, 0.4, 0.5, 0.6] {
            for hi in [0.5, 0.6, 0.7, 0.8, 0.9, 0.94, 1.0] {
                if hi - lo < 0.4 || full_flown.is_some_and(|f| f != (hi >= 0.95)) {
                    continue;
                }
                for hover in [false, true] {
                    for truth in [0.35, 0.5, 0.8, 1.5] {
                        let pts: Vec<(f64, f64)> = throttles(lo, hi, hover).into_iter().map(|t| (t, 400. * (1. + truth * field(shape, t)))).collect();
                        let Ok(c) = compass(&pts) else { continue };
                        for limit in [30., 60.] {
                            if truth * 100. > limit && verdict(&c, limit) == Answer::Held {
                                bad.push(format!("{shape} {lo}..{hi} hover={hover}: true {:.0} % against {limit} % was HELD ({:?} measured, {:.1} extrapolated)", truth * 100., c.measured, c.extrapolated));
                            }
                        }
                    }
                }
            }
        }
    }
    bad
}

/// A flight that did not reach 95 % throttle: an extrapolated number can FAIL and can never PASS, whatever the shape.
#[test]
fn an_extrapolated_compass_number_never_passes() {
    let bad = false_passes(&["linear", "square", "power1.5", "sqrt", "saturating"], Some(false));
    assert!(bad.is_empty(), "{} false passes: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}

/// A flight that reached full throttle but began high up (the lowest throttle flown is 40 or 50 %): the measured change is
/// from there, and the line is carried to 0. For a field that grows like current does (linear to convex) the worse of the
/// two stands.
#[test]
fn a_flight_that_reached_full_throttle_from_half_way_is_not_passed_too_soon_for_a_convex_field() {
    let bad = false_passes(&["linear", "square", "power1.5"], Some(true));
    assert!(bad.is_empty(), "{} false passes: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}

/// The same, for a field that grows slower than the throttle (a sagging battery, saturating iron): the number measured from the
/// lowest throttle flown, and the line carried from it, understate, and a PASS is given for a field that changes more than the
/// limit between no throttle and full. Not from an extrapolation: this is the measured basis, from a flight that reached 95 %.
#[test]
fn a_flight_that_reached_full_throttle_is_not_passed_for_a_saturating_field() {
    for shape in ["sqrt", "saturating"] {
        let bad = false_passes(&[shape], Some(true));
        println!("{shape}: {} false passes", bad.len());
    }
    let bad = false_passes(&["saturating"], Some(true));
    assert!(bad.is_empty(), "{} false passes: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}

/// What "wide" means: from the fifth lowest to the fifth highest throttle, 40 % or more of the throttle. Five stray samples at
/// either end make a flight wide that was nearly all at one throttle (and its number is then extrapolated and labelled); four
/// do not.
#[test]
fn wide_is_by_the_fifth_sample_from_each_end() {
    let flight = |strays: usize| {
        let mut pts: Vec<(f64, f64)> = (0..400).map(|i| (0.5 + 0.02 * (f64::from(i) / 399. - 0.5), 400. * (1. + 0.8 * 0.5))).collect();
        for i in 0..strays {
            pts.push((0.05 + i as f64 * 1e-4, 400. * (1. + 0.8 * 0.05)));
            pts.push((0.85 - i as f64 * 1e-4, 400. * (1. + 0.8 * 0.85)));
        }
        compass(&pts)
    };
    assert!(flight(4).is_err_and(|e| e.contains("fly a compassmot run")), "{:?}", flight(4));
    assert!(flight(5).is_ok_and(|c| c.measured.is_none()), "{:?}", flight(5));
}

fn copter() -> FlightLog {
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    l
}

fn every(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..300).map(|i| 100. + f64::from(i) * 0.1).collect();
    Series { v: t.iter().map(|t| f(*t - 100.)).collect(), t }
}

fn flight_compass(lo: f64, hi: f64, truth: f64) -> Flight {
    let mut l = copter();
    let th = move |t: f64| lo + (hi - lo) * (0.5 + 0.5 * (t * 0.7).sin());
    l.signals.insert("CTUN.ThO".into(), every(th));
    l.signals.insert("MAG.MagX".into(), every(move |t| 400. * (1. + truth * th(t))));
    l.signals.insert("MAG.MagY".into(), every(|_| 0.));
    l.signals.insert("MAG.MagZ".into(), every(|_| 0.));
    Flight::new(l)
}

/// The page of a flight: a narrow flight says to fly a compassmot run and gives no number; a wide one says that its number is
/// extrapolated, in the title.
#[test]
fn the_page_of_a_narrow_and_of_a_wide_flight() {
    // 0.3 to 0.6: narrow.
    let f = flight_compass(0.3, 0.6, 0.8);
    assert!(f.looks.iter().all(|l| !l.title.starts_with("The compass field changes")), "{:?}", f.looks.iter().map(|l| &l.title).collect::<Vec<_>>());
    assert!(f.not_checked.iter().any(|n| n.contains("fly a compassmot run")), "{:?}", f.not_checked);
    // 0.2 to 0.8, an 80 % field: wide. Said as a number, with the word extrapolated.
    let f = flight_compass(0.2, 0.8, 0.8);
    let l = f.looks.iter().find(|l| l.title.starts_with("The compass field changes")).unwrap_or_else(|| panic!("{:?} {:?}", f.looks.iter().map(|l| &l.title).collect::<Vec<_>>(), f.not_checked));
    assert!(l.title.contains("extrapolated") && l.detail.contains("extrapolated"), "{l:?}");
    // 0.2 to 0.8 with a 10 % field: under the limit, but never a clean line: the note says it proves nothing.
    let f = flight_compass(0.2, 0.8, 0.1);
    assert!(f.not_checked.iter().any(|n| n.starts_with("Compass at full throttle")), "{:?}", f.not_checked);
}

// ---- setpoint gaps ----

fn level(want: Series) -> FlightLog {
    let mut l = copter();
    let rows = |f: &dyn Fn(f64) -> f64| Series { t: (0..300).map(|i| f64::from(i) / 10.).collect(), v: (0..300).map(|i| f(f64::from(i) / 10.)).collect() };
    for a in ["Roll", "Pitch"] {
        l.signals.insert(format!("ATT.{a}"), rows(&|t| if (10. ..20.).contains(&t) { 40. } else { 0. }));
        l.signals.insert(format!("ATT.Des{a}"), want.clone());
    }
    l
}

fn said(f: &Flight) -> bool {
    f.not_checked.iter().any(|n| n.starts_with("Attitude tracking") && n.contains("setpoint"))
}

/// Gaps of a setpoint: in the middle, at the start, a few short ones that add up, and half of its samples not numbers. In
/// none of them is the missing setpoint a clean 0 error. Where the 40 degrees off is inside a gap it must be said.
#[test]
fn a_setpoint_with_gaps_is_said_wherever_the_gap_is() {
    let t: Vec<f64> = (0..300).map(|i| f64::from(i) / 10.).collect();
    let keep = |f: &dyn Fn(f64) -> bool| Series { t: t.iter().copied().filter(|t| f(*t)).collect(), v: vec![0.; t.iter().filter(|t| f(**t)).count()] };
    let mut bad = vec![];
    for (name, s) in [
        ("middle 8 to 22 s", keep(&|t| !(8. ..22.).contains(&t))),
        ("starts at 12 s", keep(&|t| t >= 12.)),
        ("ends at 12 s", keep(&|t| t < 12.)),
        ("gap of 1.5 s inside the error", keep(&|t| !(14. ..15.5).contains(&t))),
        ("gap of 3.5 s inside the error", keep(&|t| !(14. ..17.5).contains(&t))),
        ("gaps of 0.9 s, one in every 1.0 s", keep(&|t| (t * 10.).round() as i64 % 10 != 0 || t < 0.5)),
        ("half of it NaN, in blocks of 2 s", Series { t: t.clone(), v: t.iter().map(|t| if (*t as i64) % 4 < 2 { f64::NAN } else { 0. }).collect() }),
    ] {
        let f = Flight::new(level(s));
        let titles: Vec<&str> = f.looks.iter().map(|l| l.title.as_str()).collect();
        let found = titles.iter().any(|t| t.starts_with("Attitude tracking: roll off"));
        if !said(&f) && !found {
            bad.push(format!("{name}: no word about the setpoint, and the 40 degrees off is not found: {titles:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A satellite limit is called the PX4 default only on PX4, and a PX4 log with its parameter says where it is from.
#[test]
fn the_satellite_label_for_each_stack() {
    for (stack, want, not) in [("PX4", "the PX4 default", "assumed by Pilot"), ("ArduPilot", "assumed by Pilot", "PX4"), ("", "assumed by Pilot", "PX4")] {
        let mut l = FlightLog { stack, ..FlightLog::default() };
        let t: Vec<f64> = (0..300).map(|i| f64::from(i) / 10.).collect();
        let name = if stack == "PX4" { "vehicle_gps_position.satellites_used" } else { "GPS.NSats" };
        l.signals.insert(name.into(), Series { v: vec![5.; 300], t });
        let f = Flight::new(l);
        let d = f.looks.iter().find(|l| l.title.starts_with("Too few satellites")).map(|l| l.detail.clone()).unwrap_or_default();
        assert!(d.contains(want) && !d.contains(not), "{stack}: {d}");
    }
}
