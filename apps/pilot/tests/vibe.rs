//! The vibration check: RMS and peak of an accelerometer, per axis, against written limits, and never a PASS where the number
//! cannot be worked out with confidence. Every answer below was worked out by hand first.

use pilot::log::FlightLog;
use pilot::vibe::{self, measure};
use quarter_report::{Answer, book, page};

const TAU: f64 = std::f64::consts::TAU;

/// A CSV of `end` seconds at `rate` samples a second, `t = i / rate`: columns time, ax, ay, az.
fn csv(rate: f64, end: f64, keep: impl Fn(usize) -> bool, f: impl Fn(f64, usize) -> f64) -> String {
    let n = (end * rate).round() as usize;
    let mut s = String::from("time,ax,ay,az\n");
    for i in (0..=n).filter(|i| keep(*i)) {
        let t = i as f64 / rate;
        s += &format!("{t},{},{},{}\n", f(t, 0), f(t, 1), f(t, 2));
    }
    s
}

/// The columns ax, ay and az are in m/s2, as the log says.
fn log(text: &str) -> FlightLog {
    let mut l = pilot::log::read_bytes(text.as_bytes(), None).unwrap();
    for n in ["ax", "ay", "az"] {
        l.units.insert(n.into(), "m/s2".into());
    }
    l
}

/// A 50 Hz sine of amplitude 2 on every axis, 1000 samples a second, 3 s: three whole blocks.
fn sine() -> String {
    csv(1000., 3., |_| true, |t, _| 2. * (TAU * 50. * t).sin())
}

/// (axis, what, answer, value) for every verdict of a file held against a log.
fn check(file: &str, text: &str) -> Vec<(String, String, Answer, Option<f64>)> {
    let spec = vibe::read(file).unwrap();
    let done = vibe::run(&spec, &log(text));
    vibe::verdicts(&spec, &done).into_iter().map(|v| (v.place[1].clone(), v.what, v.answer, v.value)).collect()
}

fn words(v: &[(String, String, Answer, Option<f64>)], axis: &str, what: &str) -> &'static str {
    v.iter().find(|x| x.0 == axis && x.1.contains(what)).unwrap_or_else(|| panic!("no {axis} {what} in {v:?}")).2.word()
}

const AX: &str = "Sensor: Accel | ax | ay | az\nSpan: whole record\n";

// Case A. A sine of amplitude 2 has a mean square of 2*2/2 = 2, so RMS = sqrt(2) = 1.41421356, and its largest value is 2.
//   Three whole blocks of 1000 samples, each over 50 whole cycles, so each block mean is 0.
#[test]
fn a_sine_gives_its_rms_and_peak_by_hand() {
    let l = log(&sine());
    let t = &l.signals["ax"];
    let m = measure(&t.t, &t.v, None, 1., 200.).unwrap();
    assert!((m.rms - 2f64.sqrt()).abs() < 1e-6, "{m:?}");
    assert!((m.peak - 2.).abs() < 1e-6, "{m:?}");
    assert_eq!((m.blocks, m.samples), (3, 3000));
    assert!((m.rate - 1000.).abs() < 1e-6);
    let v = check(&format!("{AX}RMS <= 1.5 m/s2\nPeak <= 1.5 m/s2\n"), &sine());
    assert_eq!(words(&v, "ay", "RMS"), "PASS", "1.414 is inside 1.5");
    assert_eq!(words(&v, "ay", "peak"), "FAIL", "2 is beyond 1.5");
}

// Case B. Gravity is not vibration: 9.81 added to the same sine changes nothing.
#[test]
fn gravity_and_a_slow_drift_are_taken_off() {
    let steady = csv(1000., 3., |_| true, |t, _| 9.81 + 2. * (TAU * 50. * t).sin());
    let l = log(&steady);
    let t = &l.signals["az"];
    let m = measure(&t.t, &t.v, None, 1., 200.).unwrap();
    assert!((m.rms - 2f64.sqrt()).abs() < 1e-6 && (m.peak - 2.).abs() < 1e-6, "{m:?}");
}

// Case C. A square wave of plus and minus 1 (10 samples each way) has RMS 1 and peak 1. Exactly on a limit of 1 it holds;
//   a billionth less, it does not.
#[test]
fn a_value_on_its_limit_holds_and_a_hair_beyond_does_not() {
    let sq = csv(1000., 3., |_| true, |t, _| if ((t * 1000.).round() as u64 / 10) % 2 == 0 { 1. } else { -1. });
    let v = check(&format!("{AX}RMS <= 1 m/s2\nPeak <= 1 m/s2\n"), &sq);
    assert_eq!((words(&v, "ax", "RMS"), words(&v, "ax", "peak")), ("PASS", "PASS"), "{v:?}");
    let v = check(&format!("{AX}RMS <= 0.999999999 m/s2\n"), &sq);
    assert_eq!(words(&v, "ax", "RMS"), "FAIL");
}

// Case D. Limits in g: a square of plus and minus 0.5 g is RMS 0.5 * 9.80665 = 4.903325 m/s2.
#[test]
fn limits_in_g_are_turned_into_metres_a_second_squared() {
    let sq = csv(1000., 3., |_| true, |t, _| 4.903325 * if ((t * 1000.).round() as u64 / 10) % 2 == 0 { 1. } else { -1. });
    let v = check(&format!("{AX}RMS <= 0.51 g\n"), &sq);
    assert_eq!(words(&v, "ax", "RMS"), "PASS", "0.5 g against 0.51 g");
    let v = check(&format!("{AX}RMS <= 0.49 g\n"), &sq);
    assert_eq!(words(&v, "ax", "RMS"), "FAIL", "0.5 g against 0.49 g");
    let spec = vibe::read(&format!("{AX}RMS <= 1 g\n")).unwrap();
    assert!((spec.limits[0].most - 9.80665).abs() < 1e-12);
}

// Case E. A quiet ground time lowers the RMS. 0 for 3 s, then the sine of amplitude 2 for 3 s. In the span 3 s to 6 s the RMS is
//   sqrt(2). Over the whole record it is sqrt((3000 * 0 + 3000 * 2) / 6000) = 1.
#[test]
fn the_span_is_what_is_measured_and_no_span_cannot_pass_an_rms() {
    let t = csv(1000., 6., |_| true, |t, _| if t >= 3. { 2. * (TAU * 50. * t).sin() } else { 0. });
    let v = check("Sensor: A | ax\nSpan: 3 s to 6 s\nRMS <= 1.5 m/s2\n", &t);
    assert_eq!(words(&v, "ax", "RMS"), "PASS");
    assert!((v[0].3.unwrap() - 2f64.sqrt()).abs() < 1e-6, "{v:?}");
    let v = check("Sensor: A | ax\nSpan: whole record\nRMS <= 1.5 m/s2\n", &t);
    assert!((v[0].3.unwrap() - 1.).abs() < 1e-6, "{v:?}");
    // No Span: within the limit proves nothing, so Not checked, and its value is still shown. Beyond the limit is a FAIL.
    let v = check("Sensor: A | ax\nRMS <= 1.5 m/s2\nRMS <= 0.5 m/s2\nPeak <= 2.5 m/s2\n", &t);
    assert!(matches!(&v[0].2, Answer::NotChecked(w) if w.contains("Span")), "{v:?}");
    assert_eq!(v[1].2, Answer::Crossed);
    assert_eq!(v[2].2, Answer::Held, "a peak is not lowered by quiet time");
}

// Case F. A log written at 100 samples a second does not show the motors: Not checked with the rate, however small the numbers.
#[test]
fn a_log_that_is_too_slow_is_not_checked() {
    let slow = csv(100., 6., |_| true, |t, _| 2. * (TAU * 7. * t).sin());
    let v = check(&format!("{AX}RMS <= 50 m/s2\n"), &slow);
    assert!(matches!(&v[0].2, Answer::NotChecked(w) if w.contains("100 samples a second") && w.contains("200")), "{v:?}");
    let v = check(&format!("{AX}Least rate: 50 Hz\nRMS <= 50 m/s2\n"), &slow);
    assert_eq!(v[0].2, Answer::Held, "a written least rate is kept to");
}

// Case G. A log that drops samples (four in a row out of every twenty: 1 step in 16 is five times the usual) is Not checked.
#[test]
fn a_log_that_drops_samples_is_not_checked() {
    let holes = csv(1000., 6., |i| !(8..12).contains(&(i % 20)), |t, _| 2. * (TAU * 50. * t).sin());
    let v = check(&format!("{AX}RMS <= 50 m/s2\n"), &holes);
    assert!(matches!(&v[0].2, Answer::NotChecked(w) if w.contains("drops samples")), "{v:?}");
}

// Case H. A last piece of a block is left out: 2.5 s gives two blocks, and a span with less than a block gives none.
#[test]
fn only_whole_blocks_are_used() {
    let l = log(&csv(1000., 2.5, |_| true, |t, _| 2. * (TAU * 50. * t).sin()));
    let s = &l.signals["ax"];
    assert_eq!(measure(&s.t, &s.v, None, 1., 200.).unwrap().blocks, 2);
    let e = measure(&s.t, &s.v, Some((0., 0.5)), 1., 200.).unwrap_err();
    assert!(e.contains("no whole block"), "{e}");
    assert!(measure(&s.t, &s.v, Some((0., 0.01)), 1., 200.).unwrap_err().contains("only 11 samples"));
}

// Case I. What is damaged or missing is named.
#[test]
fn a_missing_signal_a_wrong_unit_and_bad_numbers_are_not_checked() {
    let v = check("Sensor: A | ax | gone\nSpan: whole record\nPeak <= 5 m/s2\n", &sine());
    assert_eq!((words(&v, "ax", "peak"), words(&v, "gone", "peak")), ("PASS", "Not checked"));
    assert!(v[1].2.why().contains("no signal named \"gone\""), "{v:?}");
    let mut l = log(&sine());
    l.units.insert("ax".into(), "deg/s".into());
    let spec = vibe::read("Sensor: A | ax | ay\nSpan: whole record\nPeak <= 5 m/s2\n").unwrap();
    let done = vibe::run(&spec, &l);
    let v = vibe::verdicts(&spec, &done);
    assert!(v[0].answer.why().contains("deg/s") && v[1].answer == Answer::Held, "{v:?}");
    l.units.insert("ax".into(), "m/s/s".into());
    assert!(vibe::run(&spec, &l)[0].found.is_ok(), "m/s/s is an acceleration");
    let (t, mut x): (Vec<f64>, Vec<f64>) = (0..2000).map(|i| (i as f64 / 1000., 1.)).unzip();
    x[500] = f64::NAN;
    assert!(measure(&t, &x, None, 1., 200.).unwrap_err().contains("not a number"));
    assert!(measure(&t, &x[..10], None, 1., 200.).unwrap_err().contains("damaged"));
}

// Case I2. No unit anywhere: 0.5 may be 0.5 g (4.9 m/s2) or 0.5 m/s2, so it is asked for. Written after a comma it is read.
#[test]
fn an_acceleration_with_no_unit_is_not_checked() {
    let mut l = log(&csv(1000., 3., |_| true, |t, _| if ((t * 1000.).round() as u64 / 10) % 2 == 0 { 0.5 } else { -0.5 }));
    l.units.clear();
    let of = |sensor: &str| {
        let spec = vibe::read(&format!("Sensor: A | {sensor}\nSpan: whole record\nRMS <= 3 m/s2\n")).unwrap();
        vibe::verdicts(&spec, &vibe::run(&spec, &l)).remove(0)
    };
    assert!(of("az").answer.why().contains("Write it after a comma"), "{:?}", of("az").answer);
    assert_eq!((of("az, g").answer.word(), of("az, m/s2").answer.word()), ("FAIL", "PASS"));
    assert!((of("az, g").value.unwrap() - 4.903325).abs() < 1e-6);
}

// Case J. A line that cannot be read refuses the whole file, with its number.
#[test]
fn a_line_that_cannot_be_read_refuses_the_whole_file_with_its_number() {
    for (text, want) in [
        ("Sensor: A | ax\nRMS >= 3 m/s2\n", "line 2"),
        ("Sensor: A | ax\nRMS <= 3\n", "needs a unit"),
        ("Sensor: A | ax\nRMS <= 3 s\n", "not an acceleration"),
        ("Sensor: A | ax\nSpan: 9 s to 3 s\nRMS <= 3 m/s2\n", "ends before"),
        ("Sensor: A | ax\nSpan: 1 s to 3 s\nSpan: 2 s to 4 s\nRMS <= 3 m/s2\n", "written twice"),
        ("Sensor: A | ax\nSensor: a | ay\nRMS <= 3 m/s2\n", "written twice"),
        ("Sensor: A\nRMS <= 3 m/s2\n", "Sensor is written as"),
        ("RMS <= 3 m/s2\n", "no sensor"),
        ("Sensor: A | ax\n", "no limit"),
        ("Sensor: A | ax\nRMS <= 0 m/s2\n", "more than 0"),
        ("Sensor: A | ax\nBlock: 0.01 s\nRMS <= 3 m/s2\n", "0.1 s to 60 s"),
        ("Sensor: A | ax\nLeast rate: fast\nRMS <= 3 m/s2\n", "not a number"),
        ("Sensor: A | ax\nwobble is fine\nRMS <= 3 m/s2\n", "line 2: cannot read"),
    ] {
        let e = vibe::read(text).unwrap_err();
        assert!(e.contains(want), "{text:?} gave {e:?}, wanted {want:?}");
    }
    let s = vibe::read("# vibe\nSensor: Accel | ax | ay | az # three axes\nSpan: 30..90 s\nBlock: 500 ms\nLeast rate: 400 Hz\nVibration RMS <= 3 m/s²\nPeak < 15 m/s^2\nTested by: Ana Ruiz | 2026-12-20\n").unwrap();
    assert_eq!((s.span, s.block, s.least_rate, s.limits.len(), s.sensors[0].axes.len()), (Some((30., 90.)), 0.5, 400., 2, 3));
    assert_eq!(s.names[0], ("Ana Ruiz".to_string(), "2026-12-20".to_string()));
}

// Case K. Real files: the made flights of Kernel's drone have no span written, so no RMS is PASS, and a limit of a billionth of
//   a metre a second squared is never held.
#[test]
fn real_files_get_no_pass_without_a_span_and_none_for_an_absurd_limit() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kernel/sample-quad/made/flight-011.ulg", "kernel/sample-quad/made/flight-012.ulg"] {
        let bytes = std::fs::read(root.join(f)).unwrap();
        let flight = pilot::flight::Flight::new(pilot::log::read_bytes(&bytes, None).unwrap());
        let axes: Vec<&String> = flight.log.signals.keys().filter(|k| k.to_lowercase().contains("accel")).collect();
        assert!(!axes.is_empty(), "{f}: {:?}", flight.log.signals.keys().collect::<Vec<_>>());
        let spec = vibe::read(&format!("Sensor: Accel | {}\nRMS <= 1000 m/s2\nPeak <= 0.000000001 m/s2\n", axes.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join(" | "))).unwrap();
        let done = vibe::run(&spec, &flight.log);
        for v in vibe::verdicts(&spec, &done) {
            assert!(v.answer != Answer::Held, "{f}: {} {} was PASS: {:?}", v.place.join(" "), v.what, v.value);
            assert!(v.answer == Answer::Crossed || !v.answer.why().is_empty(), "{f}: no reason");
        }
    }
}

// Case L. The page, the table, the json and the sheet are the same answers; the exit code tells FAIL from Not checked.
#[test]
fn the_page_the_words_and_the_exit_code_agree() {
    let text = sine();
    let l = log(&text);
    let file = "Sensor: Accel | ax | ay | gone\nSpan: whole record\nRMS <= 1.5 m/s2\nPeak <= 1.5 m/s2\nTested by: Ana Ruiz | 2026-12-20\n";
    let (spec, done, r) = vibe::make(&l, text.as_bytes(), "run.csv", file, "vibe.txt", "").unwrap();
    let t = vibe::table(&r.verdicts);
    assert_eq!(t.rows.len(), 3 * 2);
    let w = pilot::plane::balance::words(&r, &t);
    assert!(w.contains("PASS") && w.contains("FAIL") && w.contains("Not checked") && w.contains("no signal named \"gone\""), "{w}");
    let j = vibe::json(&spec, &done, &r);
    assert!((j["axes"][0]["rms_m_s2"].as_f64().unwrap() - 2f64.sqrt()).abs() < 1e-6);
    assert!(j["axes"][2]["not_checked"].as_str().unwrap().contains("gone"));
    assert_eq!(j["exit"], 3, "a FAIL ends 3 before a Not checked 5");
    let html = page::page(&r);
    assert!(html.contains("Ana Ruiz") && html.contains("Approved by") && html.contains("Vibration peak"));
    assert!(book::book(&r).is_ok());
    let (.., ok) = vibe::make(&l, text.as_bytes(), "run.csv", "Sensor: A | ax\nSpan: whole record\nPeak <= 5 m/s2\n", "vibe.txt", "").unwrap();
    assert_eq!(ok.exit_code(), 0);
}

// Case M. The example folder reads and gives the answers its TRY-THIS promises.
#[test]
fn the_example_gives_what_the_try_this_says() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/vibration");
    let bytes = std::fs::read(d.join("quad-hover.csv")).unwrap();
    let text = std::fs::read_to_string(d.join("quad-hover.vibe.txt")).unwrap();
    let l = pilot::log::read_bytes(&bytes, None).unwrap();
    let (_, _, r) = vibe::make(&l, &bytes, "quad-hover.csv", &text, "quad-hover.vibe.txt", "").unwrap();
    let got: Vec<String> = r.verdicts.iter().map(|v| format!("{} {} {} {}", v.place.join(" "), v.what, v.answer.word(), v.found)).collect();
    println!("{}", got.join("\n"));
    let n = |w: &str| r.verdicts.iter().filter(|v| v.answer.word() == w).count();
    assert_eq!((n("PASS"), n("FAIL"), n("Not checked")), (EXAMPLE_PASS, EXAMPLE_FAIL, EXAMPLE_OPEN), "{got:#?}");
}
const EXAMPLE_PASS: usize = 5;
const EXAMPLE_FAIL: usize = 1;
const EXAMPLE_OPEN: usize = 2;

// Case N. A quiet record at 400 samples a second with one value of 40 m/s2. A block that is too short for the RMS is still looked
//   at for the Peak: the largest value in the Span is 40 wherever it stands, so a limit of 15 is FAIL.
//   (a) 10.5 s, the value at 10.3 s, in the last part of a block. (b) 10 s, the value is the very last sample, alone in its block.
//   (c) 5 s, every eighth row of the fourth second is missing (12.5 %) and the value is in that second.
#[test]
fn a_peak_in_a_part_block_or_a_thinned_block_is_still_the_peak() {
    let one_spike = |end: f64, at: usize, keep: fn(usize) -> bool| csv(400., end, keep, move |t, _| if (t * 400.).round() as usize == at { 40. } else { 0. });
    let cases = [
        ("part block", one_spike(10.5, 4120, |_| true), 10),
        ("lone last sample", one_spike(10., 4000, |_| true), 10),
        ("thinned block", one_spike(5., 1401, |i| !(1200..1600).contains(&i) || i % 8 != 0), 4),
    ];
    for (what, text, blocks) in cases {
        let v = check(&format!("{AX}Peak <= 15 m/s2\nRMS <= 3 m/s2\n"), &text);
        assert_eq!(words(&v, "ax", "peak"), "FAIL", "{what}: {v:?}");
        assert!((v[0].3.unwrap() - 40.).abs() < 1e-9, "{what}: {v:?}");
        // The RMS stays that of the whole blocks, which are quiet.
        let l = log(&text);
        let s = &l.signals["ax"];
        let m = measure(&s.t, &s.v, None, 1., 200.).unwrap();
        assert_eq!((m.blocks, m.rms, m.peak), (blocks, 0., 40.), "{what}: {m:?}");
    }
}

// Case O. 10 s at 400 Hz: quiet for 5 s, then 10 m/s2 of vibration with every eighth row missing. Those blocks are not whole,
//   so the RMS of the whole blocks is that of the quiet half. It must not PASS: the RMS of every sample is about 6.8.
#[test]
fn loud_blocks_with_rows_missing_do_not_pass_the_rms() {
    let text = csv(400., 10., |i| i < 2000 || i % 8 != 0, |t, _| {
        let i = (t * 400.).round() as usize;
        if i < 2000 { 0. } else if i % 2 == 0 { 10. } else { -10. }
    });
    let v = check(&format!("{AX}RMS <= 3 m/s2\nPeak <= 15 m/s2\n"), &text);
    assert_eq!(words(&v, "ax", "RMS"), "Not checked", "{v:?}");
    assert_eq!(words(&v, "ax", "peak"), "PASS", "{v:?}");
}

// Case P. As O, but the loud 5 s keep only every second row. By time they are half the record: the RMS is 7.07, over 6.
//   Counted by rows it would be 5.77 and PASS.
#[test]
fn loud_blocks_that_lost_half_their_rows_count_by_their_time() {
    let text = csv(400., 10., |i| i < 2000 || i % 2 == 0, |t, _| {
        let i = (t * 400.).round() as usize;
        if i < 2000 { 0. } else if i % 4 == 0 { 10. } else { -10. }
    });
    let v = check(&format!("{AX}RMS <= 6 m/s2\n"), &text);
    assert_eq!(words(&v, "ax", "RMS"), "Not checked", "{v:?}");
}

// Case Q. As P, but the rows are lost inside the blocks: from 5 s on, the loud second half of each second keeps every second
//   row. Loud time is 2.5 s of 10, so the RMS is 5, over 4.5. Counted by rows in each block it would be 4.08 or less.
#[test]
fn rows_lost_inside_a_block_count_by_their_time() {
    let text = csv(400., 10., |i| !(i >= 2000 && i % 400 >= 200) || i % 2 == 0, |t, _| {
        let i = (t * 400.).round() as usize;
        if !(i >= 2000 && i % 400 >= 200) { 0. } else if i % 4 == 0 { 10. } else { -10. }
    });
    let v = check(&format!("{AX}RMS <= 4.5 m/s2\n"), &text);
    assert_eq!(words(&v, "ax", "RMS"), "Not checked", "{v:?}");
}

// Case R. Quiet for 9 s, then 1 s of 10 m/s2 with its first 0.45 s missing. The last second is loud as far as it is known, so
//   by blocks the RMS is 3.16, over 3. Counted by rows alone it would be 2.4 and PASS.
#[test]
fn a_hole_in_a_loud_block_does_not_make_it_shorter() {
    let text = csv(400., 10., |i| !(3600..3780).contains(&i), |t, _| {
        let i = (t * 400.).round() as usize;
        if i < 3600 { 0. } else if i % 2 == 0 { 10. } else { -10. }
    });
    let v = check(&format!("{AX}RMS <= 3 m/s2\n"), &text);
    assert_eq!(words(&v, "ax", "RMS"), "Not checked", "{v:?}");
}

// Case S. An accelerometer that stopped says 9.81 all the time. Its RMS and peak are 0, inside every limit.
#[test]
fn a_sensor_that_stands_still_is_not_passed() {
    let text = csv(1000., 3., |_| true, |t, axis| if axis == 2 { 9.81 } else { 2. * (TAU * 50. * t).sin() });
    let v = check(&format!("{AX}RMS <= 3 m/s2\nPeak <= 15 m/s2\n"), &text);
    assert_eq!((words(&v, "ax", "RMS"), words(&v, "az", "RMS"), words(&v, "az", "peak")), ("PASS", "Not checked", "Not checked"), "{v:?}");
}
