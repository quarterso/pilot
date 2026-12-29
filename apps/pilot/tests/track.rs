//! The attitude tracking check: worst error, RMS error and time beyond a band of an angle against its setpoint, held against
//! written limits, and never a PASS where the number cannot be told with confidence. Every answer below was worked out by hand first.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::track::{self, measure};
use quarter_report::{Answer, book, page};

/// A CSV at 5 samples a second, `t = i / 5`, for i in 0..=`last`, without the rows that `skip` names: time, roll, want.
fn csv(last: usize, skip: impl Fn(usize) -> bool, f: impl Fn(usize) -> (f64, f64)) -> String {
    let mut s = String::from("time,roll,want\n");
    for i in (0..=last).filter(|i| !skip(*i)) {
        let (a, b) = f(i);
        s += &format!("{},{a},{b}\n", i as f64 / 5.);
    }
    s
}

/// The columns roll and want are in degrees, as the log says.
fn log(text: &str) -> FlightLog {
    let mut l = bare(text);
    for n in ["roll", "want"] {
        l.units.insert(n.into(), "deg".into());
    }
    l
}

/// The same with no unit anywhere.
fn bare(text: &str) -> FlightLog {
    pilot::log::read_bytes(text.as_bytes(), None).unwrap()
}

const AX: &str = "Axis: Roll | measured = roll | setpoint = want\n";

type Row = (String, Answer, Option<f64>, Option<f64>);

/// (check, answer, value, margin) for every verdict of a file held against a log.
fn check(file: &str, l: &FlightLog) -> Vec<Row> {
    let spec = track::read(file).unwrap();
    let done = track::run(&spec, l);
    track::verdicts(&spec, &done).into_iter().map(|v| (v.what.clone(), v.answer.clone(), v.value, v.margin().map(|m| m.amount))).collect()
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

// Case A. The setpoint is 0 and the roll is 0, but 8 degrees at i = 20 (4 s). The worst error is 8.
//   Limit 8: on the limit, PASS, margin 0. Limit 7: 1 beyond, FAIL, -1. Limit 9: PASS, +1.
#[test]
fn the_worst_error_is_the_one_bad_sample() {
    let l = log(&csv(50, |_| false, |i| (if i == 20 { 8. } else { 0. }, 0.)));
    for (limit, word, margin) in [(8, "PASS", 0.), (7, "FAIL", -1.), (9, "PASS", 1.)] {
        let v = check(&format!("{AX}Span: whole record\nWorst error <= {limit} deg\n"), &l);
        near(v[0].2, 8.);
        near(v[0].3, margin);
        assert_eq!(v[0].1.word(), word, "limit {limit}: {v:?}");
    }
}

// Case B. An error below the setpoint counts as much as one above it: the roll is -6 at i = 20, the setpoint 0. Worst 6.
//   Limit 5: FAIL, margin -1. A worst error taken without its sign would be 0 here and pass.
#[test]
fn an_error_below_the_setpoint_counts() {
    let l = log(&csv(50, |_| false, |i| (if i == 20 { -6. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 5 deg\n"), &l);
    assert_eq!(v[0].1.word(), "FAIL", "{v:?}");
    near(v[0].2, 6.);
    near(v[0].3, -1.);
}

// Case C. An angle turns round at 360: the roll is 359 where the setpoint is 1: the error is 2, not 358. And 179 against -179
//   is 2 as well. Limit 3: PASS, margin 1.
#[test]
fn the_error_is_turned_into_minus_180_to_180() {
    let l = log(&csv(50, |_| false, |i| if i >= 20 && i < 30 { (359., 1.) } else { (1., 1.) }));
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 3 deg\n"), &l);
    assert_eq!(v[0].1.word(), "PASS", "{v:?}");
    near(v[0].2, 2.);
    near(v[0].3, 1.);
    let l = log(&csv(50, |_| false, |_| (179., -179.)));
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 3 deg\n"), &l);
    near(v[0].2, 2.);
}

// Case D. RMS: 50 samples (i = 0 to 49), the error is 2 degrees at 25 of them and 0 at the other 25. The mean of the squares
//   is 25 * 4 / 50 = 2, the RMS is sqrt 2 = 1.41421356. Limit 1.5: PASS, margin 1.5 - sqrt 2. Limit 1.4: FAIL.
#[test]
fn the_rms_error_is_the_root_of_the_mean_square() {
    let l = log(&csv(49, |_| false, |i| (if i < 25 { 2. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Span: whole record\nRMS error <= 1.5 deg\nRMS error <= 1.4 deg\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("PASS", "FAIL"), "{v:?}");
    near(v[0].2, 2f64.sqrt());
    near(v[0].3, 1.5 - 2f64.sqrt());
    near(v[1].3, 1.4 - 2f64.sqrt());
}

// Case E. Time beyond a band: the error is 8 degrees at i = 20 to 24 (5 samples, each an interval of 0.2 s), else 0.
//   Beyond 5 deg: 1.0 s. Limit 1 s: on the limit, PASS, margin 0. Limit 0.8 s: FAIL, -0.2. Beyond 8 deg: not beyond, 0 s.
#[test]
fn the_time_beyond_a_band_is_counted_in_intervals() {
    let l = log(&csv(50, |_| false, |i| (if (20..=24).contains(&i) { 8. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Span: whole record\nTime beyond 5 deg <= 1 s\nTime beyond 5 deg <= 800 ms\nTime beyond 8 deg <= 1 s\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word(), v[2].1.word()), ("PASS", "FAIL", "PASS"), "{v:?}");
    near(v[0].2, 1.);
    near(v[0].3, 0.);
    near(v[1].3, -0.2);
    near(v[2].2, 0.);
    assert_eq!(v[0].0, "Time beyond 5°");
}

// Case F. No Span. The first 25 samples (5 s) are on the ground, error 0; then the error is 6 for 25 samples.
//   Over the whole record the worst is 6 and the RMS sqrt(25 * 36 / 50) = sqrt 18 = 4.2426. With Span 5 s to 9.8 s: RMS 6.
//   Limit 5 on the worst: no Span = Not checked, with Span = FAIL (-1). RMS limit 5: no Span, inside, Not checked (the ground
//   lowers it); RMS limit 4: no Span, beyond, FAIL; Span, limit 5: FAIL -1.
#[test]
fn no_span_is_never_a_pass_for_an_rms_and_never_a_fail_for_a_worst_value() {
    let l = log(&csv(49, |_| false, |i| (if i < 25 { 0. } else { 6. }, 0.)));
    let v = check(&format!("{AX}Worst error <= 5 deg\nRMS error <= 5 deg\nRMS error <= 4 deg\nWorst error <= 6 deg\n"), &l);
    assert_eq!(v[0].1.word(), "Not checked", "{v:?}");
    assert!(v[0].1.why().contains("no Span"), "{v:?}");
    assert_eq!(v[1].1.word(), "Not checked", "{v:?}");
    assert!(v[1].1.why().contains("ground lowers"), "{v:?}");
    assert_eq!(v[2].1.word(), "FAIL", "{v:?}");
    assert_eq!(v[3].1.word(), "PASS", "inside its limit over the whole record is inside it in the flight");
    near(v[1].2, 18f64.sqrt());
    let v = check(&format!("{AX}Span: 5 s to 9.8 s\nWorst error <= 5 deg\nRMS error <= 5 deg\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("FAIL", "FAIL"), "{v:?}");
    near(v[0].3, -1.);
    near(v[1].2, 6.);
    near(v[1].3, -1.);
}

// Case G. What cannot be told is Not checked with its reason: a missing signal, a gap, a signal that stops before the Span ends,
//   too few samples, and a unit that is not an angle.
#[test]
fn what_cannot_be_told_is_not_checked_with_its_reason() {
    let ok = csv(50, |_| false, |_| (0., 0.));
    let why = |file: &str, l: &FlightLog| {
        let v = check(file, l);
        assert!(v.iter().all(|x| matches!(x.1, Answer::NotChecked(_))), "{v:?}");
        v[0].1.why().to_string()
    };
    assert!(why(&format!("Axis: Roll | measured = roll | setpoint = gone\nSpan: whole record\nWorst error <= 5 deg\n"), &log(&ok)).contains("no signal named \"gone\""));
    // Rows 20 to 29 are not there: 2.2 s without a sample in a signal sampled every 0.2 s.
    let gap = log(&csv(50, |i| (20..30).contains(&i), |_| (0., 0.)));
    assert!(why(&format!("{AX}Span: whole record\nWorst error <= 5 deg\n"), &gap).contains("gap of 2.2 s"));
    // The angle stops at 6 s but the flight is to 10 s.
    let short = log(&csv(30, |_| false, |_| (0., 0.)));
    assert!(why(&format!("{AX}Span: 1 s to 10 s\nWorst error <= 5 deg\n"), &short).contains("ends at 6 s, but the Span ends at 10 s"));
    assert!(why(&format!("{AX}Span: 1 s to 1.2 s\nWorst error <= 5 deg\n"), &log(&ok)).contains("only 2 samples"));
    // A unit that is no angle.
    let mut l = log(&ok);
    l.units.insert("roll".into(), "m/s".into());
    l.units.insert("want".into(), "m/s".into());
    assert!(why(&format!("{AX}Span: whole record\nWorst error <= 5 deg\n"), &l).contains("not an angle"));
    // No unit anywhere: asked for, and never taken for degrees.
    assert!(why(&format!("{AX}Span: whole record\nWorst error <= 5 deg\n"), &bare(&ok)).contains("Write it after a comma"));
    // The check file and the log give different units.
    assert!(why("Axis: Roll | measured = roll, rad | setpoint = want\nSpan: whole record\nWorst error <= 5 deg\n", &log(&ok)).contains("units given for it are different"));
}

// Case H. Radians: 0.1 rad at i = 20, setpoint 0, both in rad. The worst error is 0.1 * 180 / pi = 5.7295779513 degrees.
//   A limit written in rad is turned the same way: 0.1 rad is on the limit (PASS, margin 0).
#[test]
fn radians_are_turned_into_degrees() {
    let mut l = log(&csv(50, |_| false, |i| (if i == 20 { 0.1 } else { 0. }, 0.)));
    l.units.insert("roll".into(), "rad".into());
    l.units.insert("want".into(), "rad".into());
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 0.1 rad\nWorst error <= 5 deg\n"), &l);
    near(v[0].2, 5.7295779513);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("PASS", "FAIL"), "{v:?}");
    near(v[0].3, 0.);
}

// Case H2. PX4: the roll in degrees, its setpoint roll_body in radians with no unit in the log. Roll +8, setpoint -8 degrees
//   (-0.1396 rad): the error is 16 degrees and FAILS a limit of 10. Taken as degrees it was 8.14 and PASSED.
//   And heading against yaw_body, both in radians: 1 rad apart is 57.3 degrees, and was 1.
#[test]
fn radians_of_px4_are_not_taken_for_degrees() {
    let t: Vec<f64> = (0..=50).map(|i| i as f64 / 5.).collect();
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    for (n, v) in [("vehicle_attitude.roll, °", 8.), ("vehicle_attitude_setpoint.roll_body", -8f64.to_radians()), ("vehicle_local_position.heading", 1.), ("vehicle_attitude_setpoint.yaw_body", 0.)] {
        l.signals.insert(n.into(), Series { t: t.clone(), v: vec![v; t.len()] });
    }
    let v = check("Axis: Roll | measured = vehicle_attitude.roll, ° | setpoint = vehicle_attitude_setpoint.roll_body\nAxis: Yaw | measured = vehicle_local_position.heading | setpoint = vehicle_attitude_setpoint.yaw_body\nSpan: whole record\nWorst error <= 10 deg\n", &l);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("FAIL", "FAIL"), "{v:?}");
    near(v[0].2, 16.);
    assert!((v[1].2.unwrap() - 57.29577951).abs() < 1e-6, "{v:?}");
    // A unit after the name is read when the log has none.
    let v = check("Axis: Roll | measured = roll, rad | setpoint = want, deg\nSpan: whole record\nWorst error <= 10 deg\n", &bare(&csv(50, |_| false, |_| (0.1, 0.))));
    assert!((v[0].2.unwrap() - 5.7295779513).abs() < 1e-8, "{v:?}");
}

// Case H3. ArduPilot calls the unit of a yaw "degheading". 359 against a wanted 1 is 2 degrees.
#[test]
fn the_yaw_of_an_ardupilot_log_is_judged() {
    let t: Vec<f64> = (0..=50).map(|i| i as f64 / 5.).collect();
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    for (n, v) in [("ATT.Yaw", 359.), ("ATT.DesYaw", 1.)] {
        l.signals.insert(n.into(), Series { t: t.clone(), v: vec![v; t.len()] });
        l.units.insert(n.into(), "degheading".into());
    }
    let v = check("Axis: Yaw | measured = ATT.Yaw | setpoint = ATT.DesYaw\nSpan: whole record\nWorst error <= 3 deg\nWorst error <= 1 deg\n", &l);
    near(v[0].2, 2.);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("PASS", "FAIL"), "{v:?}");
}

// Case I. The setpoint is logged more rarely than the angle and is read between its samples: the setpoint is a ramp of 1 degree
//   a second, sampled once a second from 0 s to 10 s; the angle is the ramp plus 2 degrees, sampled every 0.2 s. At 2.6 s the
//   setpoint is 2.6 (between 2 and 3) and the error is 2. Worst 2, RMS 2, whatever the sample.
#[test]
fn the_setpoint_is_read_between_its_samples() {
    let mut l = log(&csv(50, |_| false, |_| (0., 0.)));
    l.signals.insert("roll".into(), Series { t: (0..=50).map(|i| i as f64 / 5.).collect(), v: (0..=50).map(|i| i as f64 / 5. + 2.).collect() });
    l.signals.insert("want".into(), Series { t: (0..=10).map(f64::from).collect(), v: (0..=10).map(f64::from).collect() });
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 2 deg\nRMS error <= 2 deg\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("PASS", "PASS"), "{v:?}");
    near(v[0].2, 2.);
    near(v[1].2, 2.);
    // A setpoint that stops at 6 s does not cover the angle to 10 s.
    l.signals.insert("want".into(), Series { t: (0..=6).map(f64::from).collect(), v: (0..=6).map(f64::from).collect() });
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 2 deg\n"), &l);
    assert!(v[0].1.why().contains("setpoint covers 0 s to 6 s"), "{v:?}");
}

// Case J. Files that cannot be read are refused with their line, and a limit is never dropped.
#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    let bad = |text: &str, want: &str| {
        let e = track::read(text).unwrap_err();
        assert!(e.contains(want), "{e:?} does not say {want:?}");
    };
    bad("Worst error <= 5 deg\n", "no axis");
    bad(&format!("{AX}"), "no limit");
    bad(&format!("{AX}Worst error >= 5 deg\n"), "line 2");
    bad(&format!("{AX}Worst error <= 5 m\n"), "not an angle");
    bad(&format!("{AX}Worst error <= 0 deg\n"), "more than 0");
    bad(&format!("{AX}Time beyond <= 1 s\n"), "line 2");
    bad(&format!("{AX}Time beyond 5 deg <= 1 m\n"), "not a time");
    bad(&format!("{AX}{AX}Worst error <= 5 deg\n"), "written twice");
    bad("Axis: Roll | measured = roll\nWorst error <= 5 deg\n", "an Axis is written as");
    bad(&format!("{AX}Span: 9 s to 3 s\nWorst error <= 5 deg\n"), "ends before it begins");
    bad(&format!("{AX}Worst error <= 5 deg\nOvershoot <= 3 deg\n"), "cannot read");
    let s = track::read("# track\nAxis: Roll | angle = a | wanted = b # PX4\nSpan: 30..90 s\nMax error <= 0.5 rad\nRMS <= 3°\nTime beyond 5° <= 500 ms\nTested by: Ana Ruiz | 2026-12-21\n").unwrap();
    assert_eq!((s.span, s.limits.len(), s.axes[0].measured.as_str()), (Some((30., 90.)), 3, "a"));
    assert!((s.limits[0].bound - 0.5f64.to_degrees()).abs() < 1e-12 && s.limits[1].bound == 3. && s.limits[2].bound == 0.5);
    assert_eq!(s.names[0], ("Ana Ruiz".to_string(), "2026-12-21".to_string()));
}

// Case K. measure() by hand: setpoint 10 all through, angle 10 except 13 at the third of 5 samples (1 s apart): errors 0, 0, 3, 0, 0.
#[test]
fn measure_by_hand() {
    let t = [0., 1., 2., 3., 4.];
    let sp = Series { t: vec![0., 4.], v: vec![10., 10.] };
    let s = measure((&t, &[10., 10., 13., 10., 10.]), &sp, None, 1.).unwrap();
    assert_eq!((s.worst(), s.beyond(1.)), (3., 1.));
    assert!((s.rms() - (9f64 / 5.).sqrt()).abs() < 1e-9);
    assert!(measure((&t, &[10., 10.]), &sp, None, 1.).is_err());
    assert!(measure((&t, &[10., f64::NAN, 10., 10., 10.]), &sp, None, 1.).unwrap_err().contains("not a number"));
    assert!(measure((&[0., 1., 1., 2., 3.], &[1.; 5]), &sp, None, 1.).unwrap_err().contains("do not rise"));
}

// Case L. The real PX4 logs of Kernel's drone. The worst roll and pitch error is worked out here from the two signals, a limit set
//   exactly at it is held (PASS, margin 0) and one a little under it is FAIL. Not a number is taken from the engine.
#[test]
fn real_logs_give_the_worst_error_of_their_own_signals() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kernel/sample-quad/made/flight-011.ulg", "kernel/sample-quad/made/flight-012.ulg"] {
        let bytes = std::fs::read(root.join(f)).unwrap();
        let flight = Flight::new(pilot::log::read_bytes(&bytes, None).unwrap());
        for axis in ["roll", "pitch"] {
            let (m, s) = (format!("vehicle_attitude.{axis}, °"), format!("vehicle_attitude_setpoint.{axis}, °"));
            let (a, b) = (&flight.log.signals[&m], &flight.log.signals[&s]);
            assert!(a.v.len() > 10 && b.v.len() > 10, "{f}: too little of {axis}");
            let worst = a.t.iter().zip(&a.v).filter_map(|(t, v)| b.at(*t).map(|w| ((v - w + 180.).rem_euclid(360.) - 180.).abs())).fold(0., f64::max);
            let worst = (worst * 1e9).round() / 1e9;
            assert!(worst > 0., "{f}: {axis} follows its setpoint exactly, which is no test of an error");
            let file = |lim: f64| format!("Axis: A | measured = {m} | setpoint = {s}\nSpan: whole record\nWorst error <= {lim} deg\n");
            let (_, _, r) = track::make(&flight.log, &bytes, "x.ulg", &file(worst), "track.txt", "").unwrap();
            assert_eq!(r.verdicts[0].answer.word(), "PASS", "{f} {axis}: exactly on the limit is held: {:?}", r.verdicts[0]);
            assert!(r.verdicts[0].margin().is_some_and(|x| x.amount.abs() < 1e-6), "{f} {axis}");
            let (_, _, r) = track::make(&flight.log, &bytes, "x.ulg", &file(worst * 0.5), "track.txt", "").unwrap();
            assert_eq!(r.verdicts[0].answer.word(), "FAIL", "{f} {axis}");
        }
    }
}

// Case M. The page, the table, the json and the sheet are the same answers; the exit code tells FAIL from Not checked.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let text = csv(50, |_| false, |i| (if i == 20 { 8. } else { 0. }, 0.));
    let l = log(&text);
    let file = "Axis: Roll | measured = roll | setpoint = want\nAxis: Yaw | measured = gone | setpoint = want\nSpan: whole record\nWorst error <= 5 deg\nTested by: Ana Ruiz | 2026-12-21\n";
    let (spec, done, r) = track::make(&l, text.as_bytes(), "run.csv", file, "track.txt", "").unwrap();
    let t = track::table(&r.verdicts);
    assert_eq!(t.rows.len(), 2);
    let w = pilot::plane::balance::words(&r, &t);
    assert!(w.contains("FAIL") && w.contains("Not checked") && w.contains("no signal named \"gone\""), "{w}");
    let j = track::json(&spec, &done, &r);
    assert_eq!(j["checks"][0]["result"], "FAIL");
    assert_eq!(j["checks"][0]["value"], 8.);
    assert!(j["axes"][1]["not_checked"].as_str().unwrap().contains("gone"));
    assert_eq!(j["exit"], 3, "a FAIL ends 3 before a Not checked 5");
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Approved by") && html.contains("Worst error"));
    assert!(book::book(&r).is_ok());
    let (.., ok) = track::make(&l, text.as_bytes(), "run.csv", "Axis: A | measured = roll | setpoint = want\nSpan: whole record\nWorst error <= 9 deg\n", "track.txt", "").unwrap();
    assert_eq!(ok.exit_code(), 0);
    let (.., open) = track::make(&l, text.as_bytes(), "run.csv", "Axis: A | measured = gone | setpoint = want\nSpan: whole record\nWorst error <= 9 deg\n", "track.txt", "").unwrap();
    assert_eq!(open.exit_code(), 5);
}

// Case N. The example folder reads and gives the answers its TRY-THIS promises (see examples/track/quad-field.track.txt): Roll worst 7 (PASS against 10), RMS 1.577 (FAIL against 1), 1.4 s beyond 5 degrees (FAIL against 1 s); Pitch holds all three (worst 2, RMS 0.532, 0 s); Yaw has no signals, all three Not checked.
#[test]
fn the_example_gives_what_the_try_this_says() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/track");
    let bytes = std::fs::read(d.join("quad-field.csv")).unwrap();
    let text = std::fs::read_to_string(d.join("quad-field.track.txt")).unwrap();
    let l = pilot::log::read_bytes(&bytes, None).unwrap();
    let (_, _, r) = track::make(&l, &bytes, "quad-field.csv", &text, "quad-field.track.txt", "").unwrap();
    let got: Vec<String> = r.verdicts.iter().map(|v| format!("{} {} {} {}", v.place.join(" "), v.what, v.answer.word(), v.found)).collect();
    println!("{}", got.join("\n"));
    let n = |w: &str| r.verdicts.iter().filter(|v| v.answer.word() == w).count();
    assert_eq!((n("PASS"), n("FAIL"), n("Not checked")), (4, 2, 3), "{got:#?}");
    let find = |axis: &str, what: &str| r.verdicts.iter().find(|v| v.place[0] == axis && v.what.contains(what)).unwrap();
    assert_eq!(find("Roll", "Worst").value, Some(7.));
    assert_eq!(find("Roll", "Time beyond").value, Some(1.4));
    assert_eq!(find("Roll", "RMS").answer.word(), "FAIL");
    assert_eq!(find("Pitch", "Worst").value, Some(2.));
    assert_eq!(find("Pitch", "RMS").answer.word(), "PASS");
    assert_eq!(find("Yaw", "Worst").answer.word(), "Not checked");
}

// Review. 5 Hz, Span 10 to 20 s, no samples from 9.2 s to 10.8 s: an outage of 1.6 s, 0.8 s of it inside the Span. The 1 s
// slack at the ends of the Span must not hide it: every limit is Not checked, none PASS.
#[test]
fn an_outage_at_the_start_of_the_span_is_not_checked() {
    let l = log(&csv(125, |i| (47..=53).contains(&i), |_| (0., 0.)));
    let rows = check(&format!("{AX}Span: 10 s to 20 s\nWorst error <= 10 deg\nRMS error <= 3 deg\nTime beyond 5 deg <= 1 s\n"), &l);
    assert_eq!(rows.len(), 3);
    for r in &rows {
        assert!(matches!(r.1, Answer::NotChecked(_)), "{r:?}");
    }
}

// Review of 24 December: 250 samples a second and nothing for 0.9 s. An excursion in those 225 samples was not mentioned.
#[test]
fn a_dropout_under_a_second_is_not_passed() {
    let t: Vec<f64> = (0..=2500).map(|i| f64::from(i) / 250.).filter(|t| !(*t > 4. && *t < 4.9)).collect();
    let even: Vec<f64> = (0..=2500).map(|i| f64::from(i) / 250.).collect();
    let zeros = |t: &[f64]| vec![0.; t.len()];
    let sp = Series { v: zeros(&even), t: even.clone() };
    let call = |t: &[f64], sp: &Series| measure((t, &zeros(t)), sp, None, 1.);
    assert!(call(&t, &sp).unwrap_err().contains("gap of 0.9 s"), "{:?}", call(&t, &sp));
    assert!(call(&even, &Series { v: zeros(&t), t: t.clone() }).unwrap_err().contains("setpoint has a gap of 0.9 s"));
    assert!(call(&even, &sp).is_ok());
}

#[test]
fn one_signal_as_the_angle_and_its_setpoint_never_passes() {
    let l = log(&csv(50, |_| false, |i| (i as f64, 0.)));
    let v = check("Axis: Roll | measured = roll | setpoint = roll\nSpan: whole record\nWorst error <= 1 deg\n", &l);
    match &v[0].1 {
        Answer::NotChecked(why) => assert!(why.contains("always 0"), "{why}"),
        other => panic!("{other:?} is not Not checked"),
    }
}
