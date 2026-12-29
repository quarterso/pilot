//! The rate tracking check: the error of a turn rate against its setpoint in deg/s, with no turning at 360, held against written
//! limits, and never a PASS where the number cannot be told with confidence. Every answer was worked out by hand first.
//! No real log in this tree has a rate signal, so the PX4 case is a made ULog with the topic and field names of PX4's own
//! message pages (vehicle_angular_velocity.xyz, vehicle_rates_setpoint.roll, both rad/s), opened 2026-12-21. Row 91 stays
//! Partly until a real flight is passed here.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::rate::{self, measure};
use pilot::ulog::write::{data, header, msg, subscribe};
use quarter_report::{Answer, book, page};

/// A CSV at 5 samples a second, `t = i / 5`, for i in 0..=`last`, without the rows that `skip` names: time, gyro, want.
fn csv(last: usize, skip: impl Fn(usize) -> bool, f: impl Fn(usize) -> (f64, f64)) -> String {
    let mut s = String::from("time,gyro,want\n");
    for i in (0..=last).filter(|i| !skip(*i)) {
        let (a, b) = f(i);
        s += &format!("{},{a},{b}\n", i as f64 / 5.);
    }
    s
}

fn log(text: &str) -> FlightLog {
    pilot::log::read_bytes(text.as_bytes(), None).unwrap()
}

const AX: &str = "Axis: Roll | measured = gyro, deg/s | setpoint = want, deg/s\n";

type Row = (String, Answer, Option<f64>, Option<f64>);

fn check(file: &str, l: &FlightLog) -> Vec<Row> {
    let spec = rate::read(file).unwrap();
    let done = rate::run(&spec, l);
    rate::verdicts(&spec, &done).into_iter().map(|v| (v.what.clone(), v.answer.clone(), v.value, v.margin().map(|m| m.amount))).collect()
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

fn not_checked(v: &Row, why: &str) {
    match &v.1 {
        Answer::NotChecked(w) => assert!(w.contains(why), "{w:?} does not say {why:?}"),
        other => panic!("{other:?} is not Not checked ({why})"),
    }
}

// Case A. The setpoint is 0 and the rate is 0, but 8 deg/s at i = 20. The worst error is 8.
//   Limit 8: on the limit, PASS, margin 0. Limit 7: 1 beyond, FAIL, -1. Limit 9: PASS, +1.
#[test]
fn the_worst_error_is_the_one_bad_sample() {
    let l = log(&csv(50, |_| false, |i| (if i == 20 { 8. } else { 0. }, 0.)));
    for (limit, word, margin) in [(8, "PASS", 0.), (7, "FAIL", -1.), (9, "PASS", 1.)] {
        let v = check(&format!("{AX}Span: whole record\nWorst error <= {limit} deg/s\n"), &l);
        near(v[0].2, 8.);
        near(v[0].3, margin);
        assert_eq!(v[0].1.word(), word, "limit {limit}: {v:?}");
    }
}

// Case B. A rate does not turn at 360: 350 deg/s against -350 deg/s is 700, where an angle would say 20. Limit 699: FAIL, -1.
//   Limit 700: PASS. RMS of a constant error of 700 is 700.
#[test]
fn a_rate_is_not_turned_into_minus_180_to_180() {
    let l = log(&csv(50, |_| false, |_| (350., -350.)));
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 699 deg/s\nWorst error <= 700 deg/s\nRMS error <= 700 deg/s\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word(), v[2].1.word()), ("FAIL", "PASS", "PASS"), "{v:?}");
    near(v[0].2, 700.);
    near(v[0].3, -1.);
    near(v[2].2, 700.);
}

// Case C. The sign counts: -6 against 0 is 6. RMS: 25 of 50 samples at 2 and 25 at 0: sqrt(25 * 4 / 50) = sqrt 2. Time beyond
//   1 deg/s: the 25 samples at error 2 each open an interval of 0.2 s, the last of them ends at the sample after: 24 intervals
//   inside the run of 2s and one from the last 2 to the first 0 (its start is beyond the band): 25 * 0.2 = 5 s.
#[test]
fn rms_time_beyond_and_sign() {
    let l = log(&csv(49, |_| false, |i| (if i < 25 { 2. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Span: whole record\nRMS error <= 1.5 deg/s\nRMS error <= 1.4 deg/s\nTime beyond 1 deg/s <= 5 s\nTime beyond 1 deg/s <= 4.9 s\n"), &l);
    assert_eq!((v[0].1.word(), v[1].1.word(), v[2].1.word(), v[3].1.word()), ("PASS", "FAIL", "PASS", "FAIL"), "{v:?}");
    near(v[0].2, 2f64.sqrt());
    near(v[2].2, 5.);
    let l = log(&csv(50, |_| false, |i| (if i == 20 { -6. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Span: whole record\nWorst error <= 5 deg/s\n"), &l);
    assert_eq!(v[0].1.word(), "FAIL");
    near(v[0].2, 6.);
}

// Case D. Units. A rate of 1 rad/s against 0.5 rad/s: the error 0.5 rad/s is 0.5 * 180 / pi = 28.6478897565 deg/s (closed form).
//   Limit 30 deg/s: PASS, margin 30 - 28.6478897565. A limit written in rad/s is converted: 0.6 rad/s is 34.3774677 deg/s.
//   Different units for the rate and its setpoint are turned each into deg/s: 90 deg/s against 1 rad/s (57.29577951) is 32.70422.
#[test]
fn rad_per_second_is_converted() {
    let want = 0.5 * 180. / std::f64::consts::PI;
    let l = log(&csv(50, |_| false, |_| (1., 0.5)));
    let v = check("Axis: R | measured = gyro, rad/s | setpoint = want, rad/s\nSpan: whole record\nWorst error <= 30 deg/s\nWorst error <= 0.6 rad/s\n", &l);
    near(v[0].2, want);
    near(v[0].3, 30. - want);
    assert_eq!((v[0].1.word(), v[1].1.word()), ("PASS", "PASS"));
    near(v[1].3, 0.6 * 180. / std::f64::consts::PI - want);
    let l = log(&csv(50, |_| false, |_| (90., 1.)));
    let v = check("Axis: R | measured = gyro, deg/s | setpoint = want, rad/s\nSpan: whole record\nWorst error <= 33 deg/s\n", &l);
    near(v[0].2, 90. - 180. / std::f64::consts::PI);
    assert_eq!(v[0].1.word(), "PASS");
}

// Case E. A unit that is not a rate, or none at all, is Not checked with the reason, never PASS and never taken as deg/s.
#[test]
fn a_unit_that_is_not_a_rate_is_not_checked() {
    let l = log(&csv(50, |_| false, |_| (1., 0.)));
    let v = check("Axis: R | measured = gyro, m/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 30 deg/s\n", &l);
    not_checked(&v[0], "not a rate");
    let v = check("Axis: R | measured = gyro | setpoint = want\nSpan: whole record\nWorst error <= 30 deg/s\n", &l);
    not_checked(&v[0], "unit");
    let v = check("Axis: R | measured = gone, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 30 deg/s\n", &l);
    not_checked(&v[0], "no signal named \"gone\"");
    for bad in ["Worst error <= 30", "Worst error <= 30 m", "Worst error <= 0 deg/s", "Time beyond <= 1 s", "Time beyond 5 <= 1 s"] {
        assert!(rate::read(&format!("{AX}{bad}\n")).is_err(), "{bad}");
    }
}

// Case F. Gaps and short runs are Not checked, never zero error. The rate is sampled at 5 per second:
//   rows 20 to 40 missing (a 4.2 s hole), the setpoint missing in the middle (same hole), the setpoint that stops at 6 s
//   (i = 30) while the rate goes on to 10 s, a setpoint that starts at 2 s, and a Span with 2 samples.
#[test]
fn a_gap_or_a_missing_setpoint_is_never_zero_error() {
    let ok = |_| (1., 0.);
    let file = format!("{AX}Span: whole record\nWorst error <= 30 deg/s\n");
    let rate_gap = log(&csv(50, |i| (21..40).contains(&i), ok));
    not_checked(&check(&file, &rate_gap)[0], "gap");
    // The setpoint column is a second signal: build it with its own hole in a second file of the same times.
    let mut t = String::from("time,gyro,want\n");
    for i in 0..=50usize {
        let w = if (21..40).contains(&i) { "".to_string() } else { "0".to_string() };
        t += &format!("{},1,{w}\n", i as f64 / 5.);
    }
    // An empty cell in a table is no sample of the setpoint: what the reader makes of it is what is held here. A table that the
    // reader refuses is as good.
    match pilot::log::read_bytes(t.as_bytes(), None) {
        Ok(l) => {
            let v = check(&file, &l);
            assert!(!matches!(v[0].1, Answer::Held), "a setpoint with a hole in it must not PASS: {v:?}");
        }
        Err(e) => assert!(!e.to_string().is_empty(), "a refusal must give a reason"),
    }
    // A setpoint that stops at 6 s.
    let sp = Series { t: (0..=30).map(|i| i as f64 / 5.).collect(), v: vec![0.; 31] };
    let m: Vec<f64> = (0..=50).map(|i| i as f64 / 5.).collect();
    let e = measure((&m, &vec![1.; 51]), &sp, None, 1., 1.).unwrap_err();
    assert!(e.contains("setpoint covers 0 s to 6 s"), "{e}");
    // A setpoint that starts late.
    let late = Series { t: (10..=50).map(|i| i as f64 / 5.).collect(), v: vec![0.; 41] };
    assert!(measure((&m, &vec![1.; 51]), &late, None, 1., 1.).unwrap_err().contains("setpoint covers 2 s"));
    // A hole inside the setpoint: 0 to 2 s and 8 to 10 s only, so that every sample is covered by interpolation.
    let mut st: Vec<f64> = (0..=10).map(|i| i as f64 / 5.).collect();
    st.extend((40..=50).map(|i| i as f64 / 5.));
    let hole = Series { v: vec![0.; st.len()], t: st };
    let e = measure((&m, &vec![1.; 51]), &hole, None, 1., 1.).unwrap_err();
    assert!(e.contains("setpoint has a gap of 6 s from 2 s"), "{e}");
    // A short Span.
    let l = log(&csv(50, |_| false, ok));
    not_checked(&check(&format!("{AX}Span: 1 s to 1.3 s\nWorst error <= 30 deg/s\n"), &l)[0], "only 2 samples");
    // A rate that stops before the Span ends.
    let l = log(&csv(25, |_| false, ok));
    not_checked(&check(&format!("{AX}Span: 1 s to 9 s\nWorst error <= 30 deg/s\n"), &l)[0], "ends at 5 s");
}

// Case G. Without a Span a worst error beyond its limit is Not checked, as in Track, and an RMS inside its limit too.
#[test]
fn no_span_is_not_checked_like_track() {
    let l = log(&csv(50, |_| false, |i| (if i == 20 { 8. } else { 0. }, 0.)));
    let v = check(&format!("{AX}Worst error <= 7 deg/s\nRMS error <= 7 deg/s\nWorst error <= 9 deg/s\n"), &l);
    not_checked(&v[0], "no Span");
    not_checked(&v[1], "no Span");
    assert_eq!(v[2].1.word(), "PASS");
}

// Case H. Hostile signals: not a number, times that do not rise, empty. No panic; Not checked with a reason.
#[test]
fn damaged_signals_are_refused_not_panicked_on() {
    let sp = Series { t: vec![0., 1., 2., 3.], v: vec![0.; 4] };
    assert!(measure((&[0., 1., 2., 3.], &[1., f64::NAN, 1., 1.]), &sp, None, 1., 1.).unwrap_err().contains("not a number"));
    assert!(measure((&[0., 1., 2., 3.], &[1., 1., f64::INFINITY, 1.]), &sp, None, 1., 1.).unwrap_err().contains("not a number"));
    assert!(measure((&[0., 1., 1., 3.], &[1.; 4]), &sp, None, 1., 1.).unwrap_err().contains("do not rise"));
    assert!(measure((&[0., 1.], &[1.]), &sp, None, 1., 1.).unwrap_err().contains("damaged"));
    assert!(measure((&[], &[]), &sp, None, 1., 1.).unwrap_err().contains("only 0"));
    let empty = Series::default();
    assert!(measure((&[0., 1., 2., 3.], &[1.; 4]), &empty, None, 1., 1.).is_err());
    let nan_sp = Series { t: vec![0., 1., 2., 3.], v: vec![0., f64::NAN, 0., 0.] };
    assert!(measure((&[0., 1., 2., 3.], &[1.; 4]), &nan_sp, None, 1., 1.).is_err());
}

// Case I. A made PX4 log with PX4's own names. The rate xyz[0] is 0.2 rad/s with 0.5 rad/s at one sample, the setpoint roll is 0:
//   the worst error is 0.5 rad/s = 28.6478897565 deg/s. Limit 30: PASS, margin 1.3521. Limit 28: FAIL, -0.6479.
fn px4_log() -> Vec<u8> {
    let mut v = header(1_000);
    msg(&mut v, b'F', b"vehicle_angular_velocity:uint64_t timestamp;float[3] xyz;");
    msg(&mut v, b'F', b"vehicle_rates_setpoint:uint64_t timestamp;float roll;float pitch;float yaw;");
    subscribe(&mut v, 0, 1, "vehicle_angular_velocity");
    subscribe(&mut v, 0, 2, "vehicle_rates_setpoint");
    for i in 0..=100u64 {
        let t_us = 1_000_000 + i * 10_000;
        let mut g = t_us.to_le_bytes().to_vec();
        for k in 0..3 {
            let x: f32 = if k == 0 { if i == 50 { 0.5 } else { 0.2 } } else { 0. };
            g.extend_from_slice(&x.to_le_bytes());
        }
        data(&mut v, 1, &g);
        let mut s = t_us.to_le_bytes().to_vec();
        for _ in 0..3 {
            s.extend_from_slice(&0f32.to_le_bytes());
        }
        data(&mut v, 2, &s);
    }
    v
}

#[test]
fn a_px4_log_with_the_names_of_px4() {
    let bytes = px4_log();
    let flight = Flight::new(pilot::log::read_bytes(&bytes, None).unwrap());
    let file = |lim: f64| format!("Axis: Roll | measured = vehicle_angular_velocity.xyz[0], rad/s | setpoint = vehicle_rates_setpoint.roll, rad/s\nAxis: Pitch | measured = vehicle_angular_velocity.xyz[1], rad/s | setpoint = vehicle_rates_setpoint.pitch, rad/s\nSpan: whole record\nWorst error <= {lim} deg/s\n");
    let want = 0.5 * 180. / std::f64::consts::PI;
    let (_, _, r) = rate::make(&flight.log, &bytes, "x.ulg", &file(30.), "rate.txt", "").unwrap();
    assert_eq!(r.verdicts[0].answer.word(), "PASS");
    assert!((r.verdicts[0].value.unwrap() - want).abs() < 1e-6, "{:?}", r.verdicts[0]);
    assert!((r.verdicts[0].margin().unwrap().amount - (30. - want)).abs() < 1e-6);
    assert_eq!(r.verdicts[1].value, Some(0.));
    let (_, _, r) = rate::make(&flight.log, &bytes, "x.ulg", &file(28.), "rate.txt", "").unwrap();
    assert_eq!((r.verdicts[0].answer.word(), r.verdicts[1].answer.word()), ("FAIL", "PASS"));
    assert!((r.verdicts[0].margin().unwrap().amount - (28. - want)).abs() < 1e-6);
    assert_eq!(r.exit_code(), 3);
}

// Case J. The page, the table, the json, the sheet and the exit code are the same answers; the sign-off is Track's.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let text = csv(50, |_| false, |i| (if i == 20 { 8. } else { 0. }, 0.));
    let l = log(&text);
    let file = "Axis: Roll | measured = gyro, deg/s | setpoint = want, deg/s\nAxis: Yaw | measured = gone, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 5 deg/s\nTested by: Ana Ruiz | 2026-12-21\n";
    let (spec, done, r) = rate::make(&l, text.as_bytes(), "run.csv", file, "rate.txt", "").unwrap();
    let t = rate::table(&r.verdicts);
    assert_eq!(t.rows.len(), 2);
    let w = pilot::plane::balance::words(&r, &t);
    assert!(w.contains("FAIL") && w.contains("Not checked") && w.contains("no signal named \"gone\""), "{w}");
    let j = rate::json(&spec, &done, &r);
    assert_eq!((j["checks"][0]["result"].clone(), j["checks"][0]["value"].as_f64(), j["exit"].clone()), ("FAIL".into(), Some(8.), 3.into()));
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Approved by") && html.contains("Worst error") && html.contains("deg/s"));
    assert!(book::book(&r).is_ok());
    let ok = "Axis: A | measured = gyro, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 9 deg/s\n";
    assert_eq!(rate::make(&l, text.as_bytes(), "run.csv", ok, "rate.txt", "").unwrap().2.exit_code(), 0);
    let open = "Axis: A | measured = gone, deg/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 9 deg/s\n";
    assert_eq!(rate::make(&l, text.as_bytes(), "run.csv", open, "rate.txt", "").unwrap().2.exit_code(), 5);
    // The template reads, and its names are the ones the pages gave.
    rate::read(rate::FIRST).unwrap();
}

// A unit written in the file that disagrees with the unit the log records is never taken over the log's: Not checked.
// A matching one, in another spelling, is fine. Hand worked: 1 rad/s is 57.2958 deg/s, so a wrong choice reads PASS or FAIL.
#[test]
fn a_written_unit_that_disagrees_with_the_log_is_not_checked() {
    let mut l = log(&csv(50, |_| false, |_| (1., 0.)));
    l.units.insert("gyro".into(), "deg/s".into());
    l.units.insert("want".into(), "deg/s".into());
    let v = check("Axis: R | measured = gyro, rad/s | setpoint = want, deg/s\nSpan: whole record\nWorst error <= 100 deg/s\n", &l);
    not_checked(&v[0], "different units");
    let v = check("Axis: R | measured = gyro, degrees/s | setpoint = want, dps\nSpan: whole record\nWorst error <= 30 deg/s\n", &l);
    near(v[0].2, 1.);
    assert_eq!(v[0].1.word(), "PASS");
}

// Review of 24 December: 250 samples a second and nothing for 0.9 s. An excursion in those 225 samples was not mentioned.
#[test]
fn a_dropout_under_a_second_is_not_passed() {
    let t: Vec<f64> = (0..=2500).map(|i| f64::from(i) / 250.).filter(|t| !(*t > 4. && *t < 4.9)).collect();
    let even: Vec<f64> = (0..=2500).map(|i| f64::from(i) / 250.).collect();
    let zeros = |t: &[f64]| vec![0.; t.len()];
    let sp = Series { v: zeros(&even), t: even.clone() };
    let call = |t: &[f64], sp: &Series| measure((t, &zeros(t)), sp, None, 1., 1.);
    assert!(call(&t, &sp).unwrap_err().contains("gap of 0.9 s"), "{:?}", call(&t, &sp));
    assert!(call(&even, &Series { v: zeros(&t), t: t.clone() }).unwrap_err().contains("setpoint has a gap of 0.9 s"));
    assert!(call(&even, &sp).is_ok());
}

#[test]
fn one_signal_as_the_rate_and_its_setpoint_never_passes() {
    let l = log(&csv(50, |_| false, |i| (i as f64, 0.)));
    let v = check("Axis: Roll | measured = gyro, deg/s | setpoint = gyro, deg/s\nSpan: whole record\nWorst error <= 1 deg/s\n", &l);
    not_checked(&v[0], "always 0");
}
