//! The GPS quality check: the worst satellites, fix type, HDOP, accuracy and gap in a span, against written limits, and never a
//! PASS where the number cannot be told with confidence. Every answer below was worked out by hand first.

use pilot::gps::{self, measure};
use pilot::log::FlightLog;
use quarter_report::{Answer, book, page};

/// A CSV at 5 samples a second, `t = i / 5`, for i in 0..=`last`, without the rows that `skip` names: time, sats, hdop, acc, fix.
fn csv(last: usize, skip: impl Fn(usize) -> bool, f: impl Fn(usize) -> (f64, f64, f64, f64)) -> String {
    let mut s = String::from("time,sats,hdop,acc,fix\n");
    for i in (0..=last).filter(|i| !skip(*i)) {
        let (a, b, c, d) = f(i);
        s += &format!("{},{a},{b},{c},{d}\n", i as f64 / 5.);
    }
    s
}

fn log(text: &str) -> FlightLog {
    pilot::log::read_bytes(text.as_bytes(), None).unwrap()
}

/// 10 s, 51 samples: 12 satellites, HDOP 0.8, accuracy 1 m, fix 3.
fn steady() -> String {
    csv(50, |_| false, |_| (12., 0.8, 1., 3.))
}

const RX: &str = "Receiver: GPS | satellites = sats | hdop = hdop | accuracy = acc | fix = fix\n";

/// (check, answer, value, margin) for every verdict of a file held against a log.
fn check(file: &str, text: &str) -> Vec<(String, Answer, Option<f64>, Option<f64>)> {
    let spec = gps::read(file).unwrap();
    let done = gps::run(&spec, &log(text));
    gps::verdicts(&spec, &done).into_iter().map(|v| (v.what.clone(), v.answer.clone(), v.value, v.margin().map(|m| m.amount))).collect()
}

fn one<'a>(v: &'a [(String, Answer, Option<f64>, Option<f64>)], what: &str) -> &'a (String, Answer, Option<f64>, Option<f64>) {
    v.iter().find(|x| x.0.contains(what)).unwrap_or_else(|| panic!("no {what} in {v:?}"))
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

// Case A. Satellites: 12 all through, one sample (i = 20, t = 4 s) at 7. The fewest is 7.
//   Limit 8: 7 is 1 beyond, FAIL, margin -1. Limit 7: on the limit, PASS, margin 0. Limit 6: PASS, margin +1.
#[test]
fn the_fewest_satellites_is_the_one_bad_sample() {
    let t = csv(50, |_| false, |i| (if i == 20 { 7. } else { 12. }, 0.8, 1., 3.));
    for (limit, word, margin) in [(8, "FAIL", -1.), (7, "PASS", 0.), (6, "PASS", 1.)] {
        let v = check(&*format!("{RX}Span: whole record\nSatellites >= {limit}\n"), &t);
        let x = one(&v, "Satellites");
        assert_eq!(x.1.word(), word, "limit {limit}: {v:?}");
        near(x.2, 7.);
        near(x.3, margin);
    }
}

// Case B. HDOP is 0.8 but 1.9 at i = 30 and 31 (6.0 s and 6.2 s). The worst is 1.9.
//   Limit 2: PASS, margin 0.1. Limit 1.5: FAIL, margin -0.4. Averaging would pass both: it is not averaged.
#[test]
fn the_worst_hdop_is_not_averaged() {
    let t = csv(50, |_| false, |i| (12., if i == 30 || i == 31 { 1.9 } else { 0.8 }, 1., 3.));
    let v = check(&*format!("{RX}Span: whole record\nHDOP <= 2\nHDOP <= 1.5\n"), &t);
    let (a, b) = (&v[0], &v[1]);
    assert_eq!((a.1.word(), b.1.word()), ("PASS", "FAIL"), "{v:?}");
    near(a.2, 1.9);
    near(a.3, 0.1);
    near(b.3, -0.4);
}

// Case C. Accuracy is 1 m, and 1.2 m at i = 10 (2 s). A limit in cm or mm is a limit in metres: 150 cm is 1.5 m (PASS, +0.3),
//   1000 mm is 1 m (FAIL, -0.2), 1.2 m itself is held (margin 0).
#[test]
fn accuracy_limits_in_cm_and_mm_are_metres() {
    let t = csv(50, |_| false, |i| (12., 0.8, if i == 10 { 1.2 } else { 1. }, 3.));
    let v = check(&*format!("{RX}Span: whole record\nAccuracy <= 150 cm\nAccuracy <= 1000 mm\nHorizontal accuracy <= 1.2 m\n"), &t);
    assert_eq!((v[0].1.word(), v[1].1.word(), v[2].1.word()), ("PASS", "FAIL", "PASS"), "{v:?}");
    near(v[0].3, 0.3);
    near(v[1].3, -0.2);
    near(v[2].3, 0.);
}

// Case D. The first two seconds have fix type 2 (i = 0..9, t = 0 to 1.8 s), the rest 3. The same log, three ways:
//   Span 2 s to 10 s: the lowest is 3, PASS. Span whole record: the lowest is 2, FAIL margin -1. No Span written: Not checked,
//   because the 2 may be the ground. And a PASS with no Span is still a PASS: 12 satellites over the whole record hold 8.
#[test]
fn a_fix_that_comes_late_fails_in_a_span_that_holds_it_and_is_open_with_no_span() {
    let t = csv(50, |_| false, |i| (12., 0.8, 1., if i < 10 { 2. } else { 3. }));
    let v = check(&*format!("{RX}Span: 2 s to 10 s\nFix >= 3\n"), &t);
    assert_eq!(one(&v, "Fix").1.word(), "PASS");
    near(one(&v, "Fix").2, 3.);
    let v = check(&*format!("{RX}Span: whole record\nFix >= 3\n"), &t);
    assert_eq!(one(&v, "Fix").1.word(), "FAIL");
    near(one(&v, "Fix").3, -1.);
    let v = check(&*format!("{RX}Fix >= 3\nSatellites >= 8\n"), &t);
    assert_eq!(one(&v, "Fix").1.word(), "Not checked");
    assert!(one(&v, "Fix").1.why().contains("no Span is written"), "{v:?}");
    near(one(&v, "Fix").2, 2.);
    assert_eq!(one(&v, "Satellites").1.word(), "PASS", "inside its limit over the whole record is inside it in the flight");
}

// Case E. Samples i = 20 to 29 are not logged: the step from t = 3.8 s to 6.0 s is 2.2 s. Every other step is 0.2 s.
//   Gap <= 1 s: FAIL, margin -1.2. Gap <= 2.5 s: PASS, margin +0.3. With the dropped rows the span still reaches both ends.
#[test]
fn the_longest_gap_is_found() {
    let t = csv(50, |i| (20..30).contains(&i), |_| (12., 0.8, 1., 3.));
    let v = check(&*format!("{RX}Span: whole record\nGap <= 1 s\nGap <= 2500 ms\n"), &t);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("FAIL", "PASS"), "{v:?}");
    near(v[0].2, 2.2);
    near(v[0].3, -1.2);
    near(v[1].3, 0.3);
}

// Case F. A signal that stops at 6 s (i = 30) does not cover a Span to 10 s, and one that starts at 5 s (i = 25) does not
//   cover a Span from 0: Not checked with the time written, never a PASS from the part that is there.
#[test]
fn a_signal_that_does_not_reach_the_span_is_not_checked() {
    let short = csv(30, |_| false, |_| (12., 0.8, 1., 3.));
    let v = check(&*format!("{RX}Span: 2 s to 10 s\nSatellites >= 8\n"), &short);
    assert_eq!(one(&v, "Satellites").1.word(), "Not checked");
    assert!(one(&v, "Satellites").1.why().contains("ends at 6 s, but the Span ends at 10 s"), "{v:?}");
    assert_eq!(one(&v, "Satellites").2, None);
    let late = csv(50, |i| i < 25, |_| (12., 0.8, 1., 3.));
    let v = check(&*format!("{RX}Span: 0 s to 10 s\nSatellites >= 8\n"), &late);
    assert!(one(&v, "Satellites").1.why().contains("begins at 5 s, but the Span begins at 0 s"), "{v:?}");
    // Within a few of its own steps is covered: the span 0.1 s to 9.9 s of a signal that has 0 and 10.
    let v = check(&*format!("{RX}Span: 0.1 s to 9.9 s\nSatellites >= 8\n"), &steady());
    assert_eq!(one(&v, "Satellites").1.word(), "PASS");
}

// Case G. A signal the log does not have, a limit the receiver has no signal for, and a span of two samples.
#[test]
fn what_is_missing_is_not_checked_with_its_reason() {
    let v = check("Receiver: GPS | satellites = sats | fix = gone\nSpan: whole record\nSatellites >= 8\nFix >= 3\nHDOP <= 2\nAccuracy <= 2 m\n", &steady());
    assert_eq!(one(&v, "Satellites").1.word(), "PASS");
    assert!(one(&v, "Fix").1.why().contains("no signal named \"gone\""), "{v:?}");
    assert!(one(&v, "HDOP").1.why().contains("names no hdop signal"), "{v:?}");
    assert!(one(&v, "Accuracy").1.why().contains("names no accuracy signal"), "{v:?}");
    // 3.0 s and 3.2 s are the only samples between 3.0 and 3.3.
    let v = check(&*format!("{RX}Span: 3 s to 3.3 s\nSatellites >= 8\n"), &steady());
    assert!(one(&v, "Satellites").1.why().contains("only 2 samples"), "{v:?}");
    // The gap is read from the first signal the receiver has: when that is missing, so is the gap.
    let v = check("Receiver: GPS | satellites = gone | fix = fix\nSpan: whole record\nGap <= 1 s\n", &steady());
    assert!(one(&v, "gap").1.why().contains("no signal named \"gone\""), "{v:?}");
}

// Case H. measure() by hand: values 4, 9, 6 at 0, 1, 2 s: min 4, max 9, gap 1. A scale of 0.01 (cm to m) gives 0.04 and 0.09.
//   Damaged signals are refused: not a number, times that do not rise, times and values that differ in number.
#[test]
fn measure_by_hand_and_its_refusals() {
    let s = measure(&[0., 1., 2.], &[4., 9., 6.], None, 1.).unwrap();
    assert_eq!((s.min, s.max, s.gap, s.samples), (4., 9., 1., 3));
    let s = measure(&[0., 1., 2.], &[4., 9., 6.], None, 0.01).unwrap();
    assert_eq!((s.min, s.max), (0.04, 0.09));
    assert!(measure(&[0., 1., 2.], &[4., f64::NAN, 6.], None, 1.).unwrap_err().contains("not a number"));
    assert!(measure(&[0., 1., 1., 2.], &[4., 9., 6., 7.], None, 1.).unwrap_err().contains("do not rise"));
    assert!(measure(&[0., 1., 2.], &[4., 9.], None, 1.).unwrap_err().contains("differ in number"));
    assert!(measure(&[0., 1.], &[4., 9.], None, 1.).unwrap_err().contains("only 2 samples"));
    assert!(measure(&[], &[], None, 1.).unwrap_err().contains("only 0 samples"));
}

// Case I. The unit of a log: an accuracy in mm is read as metres (3000 mm is 3 m); a unit that is not a length is refused.
#[test]
fn the_unit_the_log_gives_is_used() {
    let spec = gps::read(&*format!("{RX}Span: whole record\nAccuracy <= 2 m\n")).unwrap();
    let mut l = log(&csv(50, |_| false, |_| (12., 0.8, 3000., 3.)));
    l.units.insert("acc".into(), "mm".into());
    let v = gps::verdicts(&spec, &gps::run(&spec, &l));
    near(v[0].value, 3.);
    assert_eq!(v[0].answer.word(), "FAIL");
    l.units.insert("acc".into(), "m/s".into());
    let v = gps::verdicts(&spec, &gps::run(&spec, &l));
    assert_eq!(v[0].answer.word(), "Not checked");
    assert!(v[0].answer.why().contains("not a length"), "{:?}", v[0]);
}

// Case J. Files that cannot be used are refused with the line, never partly read.
#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    for (text, want) in [
        ("Satellites >= 8\n", "no receiver"),
        (&*format!("{RX}"), "no limit"),
        (&*format!("{RX}Satellites <= 8\n"), "line 2"),
        (&*format!("{RX}HDOP >= 1.5\n"), "written with <="),
        (&*format!("{RX}Accuracy <= 2 ft\n"), "not a length"),
        (&*format!("{RX}Accuracy <= 0 m\n"), "more than 0"),
        (&*format!("{RX}Gap <= 1 m\n"), "not a time"),
        (&*format!("{RX}Fix >= 3 sats\n"), "does not belong"),
        (&*format!("{RX}Span: 9 s to 3 s\nFix >= 3\n"), "ends before it begins"),
        (&*format!("{RX}Span: whole record\nSpan: whole record\nFix >= 3\n"), "written twice"),
        (&*format!("{RX}{RX}Fix >= 3\n"), "written twice"),
        ("Receiver: GPS | colour = x\nFix >= 3\n", "not a kind of signal"),
        ("Receiver: GPS | fix = a | fix = b\nFix >= 3\n", "written twice"),
        ("Receiver: GPS\nFix >= 3\n", "a Receiver is written as"),
        (&*format!("{RX}wobble is fine\n"), "line 2: cannot read"),
    ] {
        let e = gps::read(text).unwrap_err();
        assert!(e.contains(want), "{text:?} gave {e:?}, wanted {want:?}");
    }
    let s = gps::read("# gps\nReceiver: GPS | sats = a | EPH = b # PX4\nSpan: 30..90 s\nSatellites >= 10 sats\nFix type >= 3\nLongest gap <= 500 ms\nHorizontal accuracy <= 2 m\nTested by: Ana Ruiz | 2026-12-20\n").unwrap();
    assert_eq!((s.span, s.limits.len(), s.receivers[0].name.as_str()), (Some((30., 90.)), 4, "GPS"));
    assert_eq!(s.limits[2].bound, 0.5);
    assert_eq!(s.names[0], ("Ana Ruiz".to_string(), "2026-12-20".to_string()));
}

// Case K. The real PX4 logs of Kernel's drone. Each worst value is worked out here from the signal itself, and a limit set
//   exactly at it is held (PASS, margin 0) while one a step beyond it is FAIL. Not a number is taken from the engine.
#[test]
fn real_logs_give_the_worst_value_of_their_own_signal() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kernel/sample-quad/made/flight-011.ulg", "kernel/sample-quad/made/flight-012.ulg"] {
        let bytes = std::fs::read(root.join(f)).unwrap();
        let l = pilot::log::read_bytes(&bytes, None).unwrap();
        let (sn, en) = ("vehicle_gps_position.satellites_used", "vehicle_gps_position.eph");
        let (sats, eph) = (&l.signals[sn], &l.signals[en]);
        assert!(sats.v.len() > 3 && eph.v.len() > 3, "{f}: the log has too little GPS");
        // The engine compares to a billionth, so the limits are written to a billionth.
        let r9 = |x: f64| (x * 1e9).round() / 1e9;
        let fewest = r9(sats.v.iter().copied().fold(f64::INFINITY, f64::min));
        let worst = r9(eph.v.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        assert!(worst > 0., "{f}: the accuracy figure is 0 all through, and half of it is no limit");
        let file = |a: f64, b: f64| format!("Receiver: GPS | satellites = {sn} | accuracy = {en}\nSpan: whole record\nSatellites >= {a}\nAccuracy <= {b} m\n");
        let (_, _, r) = gps::make(&l, &bytes, "x.ulg", &file(fewest, worst), "gps.txt", "").unwrap();
        assert_eq!(r.verdicts.iter().map(|v| v.answer.word()).collect::<Vec<_>>(), ["PASS", "PASS"], "{f}: exactly on the limit is held");
        assert!(r.verdicts.iter().all(|v| v.margin().is_some_and(|m| m.amount.abs() < 1e-6)), "{f}");
        let (_, _, r) = gps::make(&l, &bytes, "x.ulg", &file(fewest + 1., worst * 0.5), "gps.txt", "").unwrap();
        assert_eq!(r.verdicts[0].answer.word(), "FAIL", "{f}");
        assert_eq!(r.verdicts[1].answer.word(), "FAIL", "{f}");
    }
}

// Case L. The page, the table, the json and the sheet are the same answers; the exit code tells FAIL from Not checked.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let text = csv(50, |_| false, |i| (if i == 20 { 7. } else { 12. }, 0.8, 1., 3.));
    let l = log(&text);
    let file = "Receiver: GPS | satellites = sats | fix = gone\nSpan: whole record\nSatellites >= 8\nFix >= 3\nTested by: Ana Ruiz | 2026-12-20\n";
    let (spec, done, r) = gps::make(&l, text.as_bytes(), "run.csv", file, "gps.txt", "").unwrap();
    let t = gps::table(&r.verdicts);
    assert_eq!(t.rows.len(), 2);
    let w = pilot::plane::balance::words(&r, &t);
    assert!(w.contains("FAIL") && w.contains("Not checked") && w.contains("no signal named \"gone\""), "{w}");
    let j = gps::json(&spec, &done, &r);
    assert_eq!(j["checks"][0]["result"], "FAIL");
    assert_eq!(j["checks"][0]["value"], 7.);
    assert!(j["signals"][1]["not_checked"].as_str().unwrap().contains("gone"));
    assert_eq!(j["exit"], 3, "a FAIL ends 3 before a Not checked 5");
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Approved by") && html.contains("Satellites, fewest"));
    assert!(book::book(&r).is_ok());
    let (.., ok) = gps::make(&l, text.as_bytes(), "run.csv", "Receiver: A | sats = sats\nSpan: whole record\nSatellites >= 5\n", "gps.txt", "").unwrap();
    assert_eq!(ok.exit_code(), 0);
    let (.., open) = gps::make(&l, text.as_bytes(), "run.csv", "Receiver: A | sats = gone\nSpan: whole record\nSatellites >= 5\n", "gps.txt", "").unwrap();
    assert_eq!(open.exit_code(), 5);
}

// Case M. The example folder reads and gives the answers its TRY-THIS promises: the GPS receiver fails HDOP (1.8 against
//   1.5) and the gap (0.8 s against 0.5 s). Satellites (fewest 9), accuracy (1.2) and fix type are inside their limits, but 3
//   samples at 5 a second are missing, so they are Not checked (changed 2026-12-24: a gap under 1 s was passed over). The spare
//   receiver is not checked in all five.
#[test]
fn the_example_gives_what_the_try_this_says() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/gps");
    let bytes = std::fs::read(d.join("quad-field.csv")).unwrap();
    let text = std::fs::read_to_string(d.join("quad-field.gps.txt")).unwrap();
    let l = pilot::log::read_bytes(&bytes, None).unwrap();
    let (_, _, r) = gps::make(&l, &bytes, "quad-field.csv", &text, "quad-field.gps.txt", "").unwrap();
    let got: Vec<String> = r.verdicts.iter().map(|v| format!("{} {} {} {}", v.place.join(" "), v.what, v.answer.word(), v.found)).collect();
    println!("{}", got.join("\n"));
    let n = |w: &str| r.verdicts.iter().filter(|v| v.answer.word() == w).count();
    assert_eq!((n("PASS"), n("FAIL"), n("Not checked")), (0, 2, 8), "{got:#?}");
    let find = |what: &str| r.verdicts.iter().find(|v| v.place[0] == "GPS" && v.what.contains(what)).unwrap();
    assert_eq!(find("Satellites").value, Some(9.));
    assert_eq!(find("HDOP").value, Some(1.8));
    assert_eq!(find("Accuracy").value, Some(1.2));
    assert_eq!(find("Longest").value, Some(0.8));
    assert_eq!(find("Fix").answer.word(), "Not checked");
}

// Case N. 1 sample a second, 12 satellites all through, but no rows from 31 s to 89 s: nothing is known for 60 of the 120 s of
//   the Span, which may be the dropout itself. So no limit on a value can be PASS. A limit that the rows do cross stays FAIL.
//   One lost sample (a step of 2 s, not over 3 usual steps) is no hole.
//   At 10 a second, 0.9 s without a sample are 8 lost ones: a hole. Two lost ones are none.
#[test]
fn a_hole_in_the_middle_of_the_span_is_not_a_pass() {
    let fast = |lost: std::ops::Range<usize>| (0..=200usize).filter(|i| !lost.contains(i)).fold(String::from("time,sats,hdop,acc,fix\n"), |s, i| s + &format!("{},12,0.8,1,3\n", i as f64 / 10.));
    let word = |t: &str| one(&check(&*format!("{RX}Span: 0 s to 20 s\nSatellites >= 10\n"), t), "Satellites").1.word();
    assert_eq!((word(&fast(101..109)), word(&fast(101..103))), ("Not checked", "PASS"));
    let rows = |skip: fn(usize) -> bool| {
        let mut s = String::from("time,sats,hdop,acc,fix\n");
        for i in (0..=120usize).filter(|i| !skip(*i)) {
            s += &format!("{i},12,0.8,1,3\n");
        }
        s
    };
    let holed = rows(|i| i > 30 && i < 90);
    for span in ["Span: 0 s to 120 s\n", "Span: whole record\n", ""] {
        let v = check(&*format!("{RX}{span}Satellites >= 10\nHDOP <= 1.5\nAccuracy <= 2 m\nFix >= 3\n"), &holed);
        for x in &v {
            assert_eq!(x.1.word(), "Not checked", "{span:?}: {v:?}");
            assert!(x.1.why().contains("a gap of 60 s"), "{span:?}: {v:?}");
        }
        near(one(&v, "Satellites").2, 12.);
    }
    let v = check(&*format!("{RX}Span: 0 s to 120 s\nSatellites >= 13\nGap <= 100 s\n"), &holed);
    assert_eq!((one(&v, "Satellites").1.word(), one(&v, "gap").1.word()), ("FAIL", "PASS"), "{v:?}");
    let v = check(&*format!("{RX}Span: 0 s to 120 s\nSatellites >= 10\n"), &rows(|i| i == 60));
    assert_eq!(one(&v, "Satellites").1.word(), "PASS", "{v:?}");
}
