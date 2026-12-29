//! The sensor check: the compass at full throttle, clipping and innovation ratios against written limits. An extrapolated number
//! is always called one and never passes. Every answer below was worked out by hand first. No log of a real drone is in the
//! tree: the PX4 log is the one that Pilot made up for Kernel's sample.

use pilot::flight::Flight;
use pilot::log::{FlightLog, Series, read_bytes};
use pilot::sensors::{self, Basis, compass};
use quarter_report::{Verdict, book, page};

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// 101 pairs of throttle, even from `lo` to `hi`, and the field at each.
fn line(lo: f64, hi: f64, field: impl Fn(usize, f64) -> f64) -> Vec<(f64, f64)> {
    (0..=100).map(|i| lo + (hi - lo) * i as f64 / 100.).enumerate().map(|(i, t)| (t, field(i, t))).collect()
}

// Case A. The field rises by 10 % over 0 to 50 % throttle, from 400 to 440. On a straight line that is 20 % at full throttle. The
//   number is extrapolated, and says from where. The fifth lowest and the fifth highest of the 101 throttles are 2 and 48 %.
#[test]
fn ten_percent_at_half_throttle_is_twenty_at_full_and_extrapolated() {
    let c = compass(&line(0., 0.5, |_, t| 400. + 80. * t)).unwrap();
    near(c.extrapolated, 20.);
    near(c.fit, 1.);
    assert_eq!((c.measured, c.from, c.to), (None, 0.02, 0.48));
    assert_eq!(c.against(30.), (c.extrapolated, Basis::Extrapolated));
    assert_eq!(c.words(20., Basis::Extrapolated), "20.0 % extrapolated from 2 to 48 % throttle");
    // A field that falls is a change as well: from 400 to 360 at half throttle.
    near(compass(&line(0., 0.5, |_, t| 400. - 80. * t)).unwrap().extrapolated, 20.);
    // From 20 to 80 %, as 416 to 464: still 20 % of the 400 there are with no throttle, and not the 11.5 % that were flown.
    near(compass(&line(0.2, 0.8, |_, t| 400. + 80. * t)).unwrap().extrapolated, 20.);
}

// Case B. Full throttle was flown: 0 to 100 %, field 400 + 80 t, after `off` samples on the ground with the motors off (400).
//   The change is measured from motors off to full (the six from 95 %, about 478): about 19.5 %. Fewer than five motors-off
//   samples are no baseline. Pairs alone say nothing of the ground, so their samples at no throttle are no baseline either. A
//   flight that began at 10 % has no motors-off samples, and says so instead of measuring from where it began.
fn on_the_ground(off: usize) -> Vec<sensors::Sample> {
    let still = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let ground = (0..off).map(|i| sensors::Sample { t: i as f64, throttle: 0., field: [400., 0., 0.], ground: true, turn: Some(still) });
    let air = line(0., 1., |_, t| 400. + 80. * t).into_iter().enumerate().map(|(i, (t, b))| sensors::Sample { t: 100. + i as f64, throttle: t, field: [b, 0., 0.], ground: false, turn: Some(still) });
    ground.chain(air).collect()
}

#[test]
fn a_flight_with_full_throttle_is_measured() {
    let c = sensors::compass_of(&on_the_ground(20)).unwrap();
    assert!((c.measured.unwrap() - 19.5).abs() < 0.3 && c.attitude && c.ground == 20, "{c:?}");
    assert_eq!(c.extrapolated, c.measured.unwrap());
    assert_eq!((c.against(30.).1, c.against(10.).1, c.against(18.).1), (Basis::Measured, Basis::Measured, Basis::Measured));
    // The guard: four motors-off samples are no baseline, and nothing is measured, so nothing can PASS. Five are.
    let e = sensors::compass_of(&on_the_ground(4)).unwrap_err();
    assert!(e.contains("only 4 motors-off samples on the ground"), "{e}");
    assert!(sensors::compass_of(&on_the_ground(5)).is_ok_and(|c| c.measured.is_some()));
    let e = compass(&line(0., 1., |_, t| 400. + 80. * t)).unwrap_err();
    assert!(e.contains("are airborne") && e.contains("no baseline"), "{e}");
    let e = compass(&line(0.1, 1., |_, t| 400. + 80. * t)).unwrap_err();
    assert!(e.contains("no motors-off samples in this log; fly a compassmot run"), "{e}");
    // Four samples at full throttle are not enough to have flown it.
    let mut p = line(0., 0.6, |_, t| 400. + 80. * t);
    p.extend([(1., 480.); 4]);
    assert_eq!(compass(&p).unwrap().measured, None);
}

// Case C. Too narrow: 40 to 79 % is 39 points of the throttle, less the four outer samples of each side. A hover from 45 to 55 %
//   too. A field that turns about by 100 with every sample while the throttle moves it by 40 has no line. Nor have too few points.
#[test]
fn what_cannot_be_carried_on_is_refused_with_its_reason() {
    for (lo, hi) in [(0.4, 0.79), (0.45, 0.55)] {
        let e = compass(&line(lo, hi, |_, t| 400. + 80. * t)).unwrap_err();
        assert!(e.contains("too narrow") && e.contains("% throttle was flown"), "{e}");
    }
    assert!(compass(&line(0.7, 1., |_, t| 400. + 80. * t)).unwrap_err().contains("no motors-off samples"));
    let e = compass(&line(0., 0.5, |i, t| 400. + 80. * t + if i % 2 == 0 { 50. } else { -50. })).unwrap_err();
    assert!(e.contains("does not follow the throttle"), "{e}");
    assert!(compass(&line(0., 0.6, |_, _| 0.)).unwrap_err().contains("not above 0"));
    assert!(compass(&line(0., 1., |_, t| t)[..49]).unwrap_err().contains("only 49 samples"));
    assert!(compass(&[]).is_err());
}

/// 0 to 60 s, ten samples a second.
fn series(f: impl Fn(f64) -> f64) -> Series {
    let t: Vec<f64> = (0..=600).map(|i| f64::from(i) / 10.).collect();
    Series { v: t.iter().map(|t| f(*t)).collect(), t }
}

/// A copter whose throttle goes up from 0 to `top` and down again every 20 s. The field is 400 + `rise` at full throttle. It
/// flies level and to the north, and its log says so: without the attitude no compass number can PASS.
fn copter(top: f64, rise: f64) -> FlightLog {
    let th = move |t: f64| top * (1. - ((t % 20.) / 10. - 1.).abs());
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
    for (n, s) in [("CTUN.ThO", series(th)), ("MAG.MagX", series(move |t| 0.6 * (400. + rise * th(t)))), ("MAG.MagY", series(|_| 0.)), ("MAG.MagZ", series(move |t| 0.8 * (400. + rise * th(t)))), ("ATT.Roll", series(|_| 0.)), ("ATT.Pitch", series(|_| 0.)), ("ATT.Yaw", series(|_| 0.))] {
        l.signals.insert(n.into(), s);
    }
    l
}

fn check(l: &FlightLog, file: &str) -> Vec<Verdict> {
    let spec = sensors::read(file).unwrap();
    sensors::verdicts(&spec, &sensors::run(&spec, l))
}

fn words(v: &[Verdict]) -> Vec<&str> {
    v.iter().map(|v| v.answer.word()).collect()
}

// Case D. The field at full throttle is 20 % more. With 80 % flown: against 30 it is Not checked and not a PASS, against 10 it is a
//   FAIL, and both are called extrapolated. With full throttle flown, 30 is Not checked (a normal log, close-pilot-4) and 10 a
//   FAIL. Without a Span nothing is said.
#[test]
fn an_extrapolated_number_can_fail_and_never_pass() {
    let file = "Span: whole record\nCompass change at full throttle <= 30 %\nCompass change <= 10 %\n";
    let v = check(&copter(0.8, 80.), file);
    assert_eq!(words(&v), ["Not checked", "FAIL"]);
    assert!(v.iter().all(|v| v.what.ends_with("(extrapolated)") && v.found.starts_with("20.0 % extrapolated from ") && (v.value.unwrap() - 20.).abs() < 1e-6), "{v:?}");
    assert!(v[0].answer.why().contains("extrapolated") && v[0].margin().is_none());
    near(v[1].margin().unwrap().amount, -10.);
    let v = check(&copter(1., 80.), file);
    assert_eq!(words(&v), ["Not checked", "FAIL"]);
    assert!(v[0].answer.why().contains("cannot rule out hidden interference"), "{v:?}");
    assert!(v.iter().all(|v| !v.what.contains("extrapolated") && v.found.contains("measured from 2 to 99 % throttle")), "{v:?}");
    assert_eq!(words(&check(&copter(1., 80.), "Compass change <= 30 %\n")), ["Not checked"]);
    let v = check(&copter(0.3, 80.), file);
    assert!(words(&v) == ["Not checked"; 2] && v[0].value.is_none() && v[0].answer.why().contains("too narrow"), "{v:?}");
}

// Case E. The scale of the throttle. In percent, when the log says so, it is the same flight. A plane that does not say it, and a
//   throttle up to 800, are Not checked: 1 % must not be read as full throttle. PX4's thrust points down.
#[test]
fn the_scale_of_the_throttle_is_known_or_nothing_is_said() {
    let file = "Span: whole record\nCompass change <= 10 %\n";
    let scaled = |k: f64| {
        let mut l = copter(0.8, 80.);
        l.signals.get_mut("CTUN.ThO").unwrap().v.iter_mut().for_each(|v| *v *= k);
        l
    };
    let mut l = scaled(100.);
    assert!(check(&l, file)[0].answer.why().contains("how much of full throttle"));
    l.units.insert("CTUN.ThO".into(), "%".into());
    near(check(&l, file)[0].value.unwrap(), 20.);
    let mut l = scaled(1.25);
    l.info.insert("firmware".into(), "ArduPlane V4.5.7".into());
    assert_eq!(words(&check(&l, file)), ["Not checked"]);
    let mut l = scaled(-1.);
    l.stack = "PX4";
    let s = l.signals.remove("CTUN.ThO").unwrap();
    l.signals.insert("vehicle_thrust_setpoint.xyz[2]".into(), s);
    for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
        let s = l.signals.remove(&format!("MAG.Mag{a}")).unwrap();
        l.signals.insert(format!("vehicle_magnetometer.magnetometer_ga[{i}]"), s);
    }
    near(check(&l, file)[0].value.unwrap(), 20.);
}

// Case F. A counter at 7 when the flight begins, 9 from 20 s on, then it starts anew and has 3 from 40 s on: 2 + 3 = 5 clips. In the
//   span 10 to 30 s there are 2. One after the span is none of it. A counter with a hole or an end in the span is Not checked.
#[test]
fn clips_are_counted_inside_the_span() {
    let mut l = FlightLog::default();
    l.signals.insert("VIBE.Clip".into(), series(|t| if t < 20. { 7. } else if t < 40. { 9. } else { 3. }));
    let v = check(&l, "Span: whole record\nClipping events <= 0\nClipping events <= 5\n");
    assert_eq!((words(&v), v[0].value, v[0].found.as_str()), (vec!["FAIL", "PASS"], Some(5.), "5, from 20 s to 40 s"));
    let v = check(&l, "Span: 10 s to 30 s\nClipping <= 1 events\n");
    assert_eq!((v[0].value, v[0].found.as_str()), (Some(2.), "2, at 20 s"));
    assert_eq!(words(&check(&l, "Clipping <= 0\n")), ["Not checked"], "with no Span it may be the landing");
    for keep in [(|t: f64| !(25. ..28.).contains(&t)) as fn(f64) -> bool, |t: f64| t < 28., |t: f64| t > 12.] {
        let s = series(|_| 0.);
        let (t, v) = s.t.into_iter().zip(s.v).filter(|x| keep(x.0)).unzip();
        l.signals.insert("VIBE.Clip".into(), Series { t, v });
        l.signals.insert("other.x".into(), series(|_| 1.));
        let v = check(&l, "Span: 10 s to 30 s\nClipping <= 0\n");
        assert!(words(&v) == ["Not checked"] && v[0].answer.why().contains("has nothing from"), "{v:?}");
    }
}

// Case G. The ratio is 0.5 but 1.4 from 20.0 to 20.7 s, eight samples: 0.8 s over 1. With "for 1 s" that is a PASS with 0.2 s to go,
//   with "for 0.5 s" a FAIL by 0.3 s. Without a time the worst value counts: 0.4 beyond 1. A ratio of 0 all through was not used.
#[test]
fn an_innovation_ratio_may_be_over_its_limit_for_so_long() {
    let mut l = FlightLog::default();
    l.signals.insert("XKF4_1.SM".into(), series(|t| if (20. ..20.75).contains(&t) { 1.4 } else { 0.5 }));
    let v = check(&l, "Span: whole record\nInnovation ratio <= 1 for 1 s\nInnovation ratio <= 1 for 500 ms\nInnovation ratio <= 1\nInnovation ratio <= 1.4\n");
    assert_eq!(words(&v), ["PASS", "FAIL", "FAIL", "PASS"]);
    for (v, (value, margin)) in v.iter().zip([(0.8, 0.2), (0.8, -0.3), (1.4, -0.4), (1.4, 0.)]) {
        near(v.value.unwrap(), value);
        near(v.margin().unwrap().amount, margin);
    }
    assert!(v[0].place[0] == "XKF4_1" && v[0].what.contains("of the compass over 1") && v[0].found.contains("1.4 at 20 s"), "{v:?}");
    l.signals.insert("XKF4_1.SM".into(), series(|_| 0.));
    assert!(check(&l, "Span: whole record\nInnovation ratio <= 1\n")[0].answer.why().contains("0 all through"));
    l.signals.insert("XKF4_1.SM".into(), series(|t| if t == 30. { f64::NAN } else { 0.5 }));
    assert_eq!(words(&check(&l, "Span: whole record\nInnovation ratio <= 1\n")), ["Not checked"]);
}

// Case H. Every compass has its line. One can be left out, and the page says so; when all are, the limit is open and not gone.
#[test]
fn a_sensor_that_is_left_out_is_named() {
    let mut l = copter(1., 80.);
    for a in ["X", "Y", "Z"] {
        let s = copter(1., 200.).signals.remove(&format!("MAG.Mag{a}")).unwrap();
        l.signals.insert(format!("MAG_1.Mag{a}"), s);
    }
    let file = "Span: whole record\nCompass change <= 30 %\n";
    let v = check(&l, file);
    assert_eq!((words(&v), v[1].place[0].as_str()), (vec!["Not checked", "FAIL"], "MAG_1"));
    let out = format!("{file}Leave out: mag_1\n");
    assert_eq!(words(&check(&l, &out)), ["Not checked"]);
    let (.., r) = sensors::make(&l, b"x", "a.bin", &out, "sensors.txt", "").unwrap();
    assert!(page::page(&r).contains("Skipped by Leave out, not judged"));
    let v = check(&l, &format!("{file}Leave out: MAG, MAG_1\n"));
    assert!(words(&v) == ["Not checked"] && v[0].answer.why().contains("Leave out"));
    assert!(check(&FlightLog::default(), "Compass change <= 30 %\nClipping <= 0\nInnovation ratio <= 1\n").iter().all(|v| v.answer.why().contains("in this log")));
}

#[test]
fn a_file_that_cannot_be_read_is_refused_with_its_line() {
    for (text, want) in [
        ("", "no limit"),
        ("Span: whole record\n", "no limit"),
        ("Compass change <= 30\n", "line 1"),
        ("Compass change <= 0 %\n", "more than 0"),
        ("Compass change <= inf %\n", "in %"),
        ("Clipping events >= 0\n", "written with <="),
        ("Clipping events <= 1.5\n", "whole number"),
        ("Innovation ratio <= NaN\n", "plain number"),
        ("Innovation ratio <= 1 for 3 m\n", "not a time"),
        ("Clipping <= 0\nSpan: 9 s to 3 s\n", "line 2: the span ends before"),
        ("Span: whole record\nSpan: 1 s to 2 s\n", "written twice"),
        ("Leave out: MAG,,\n", "line 1"),
        ("\u{212a}ompass \u{130}\n", "cannot read"),
    ] {
        let e = sensors::read(text).unwrap_err();
        assert!(e.contains(want), "{text:?} gave {e:?}, wanted {want:?}");
    }
    let s = sensors::read(sensors::FIRST).unwrap();
    assert_eq!((s.limits.len(), s.span, s.limits[2].allowed), (3, Some((30., 90.)), Some(1.)));
}


// Case J. The example, as its own words say. The two compasses were worked out from the same table, motors off to full throttle: 21.25 % and
//   40.85 %. The findings of the same flight see the first compass the same way. Its heading leans on the compass, so the first
//   is Not checked, not a PASS (close-pilot-4).
#[test]
fn the_example_gives_what_its_file_says() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/sensors");
    let bytes = std::fs::read(d.join("quad-climb.csv")).unwrap();
    let text = std::fs::read_to_string(d.join("quad-climb.sensors.txt")).unwrap();
    let f = Flight::new(read_bytes(&bytes, None).unwrap());
    let (spec, done, r) = sensors::make(&f.log, &bytes, "quad-climb.csv", &text, "quad-climb.sensors.txt", "").unwrap();
    println!("{}", pilot::plane::balance::words(&r, &sensors::table(&r.verdicts)));
    assert_eq!(words(&r.verdicts), ["Not checked", "FAIL", "FAIL", "PASS", "PASS"], "{:?}", r.verdicts);
    assert!((r.verdicts[0].value.unwrap() - 21.25).abs() < 0.1 && (r.verdicts[1].value.unwrap() - 40.85).abs() < 0.1, "{:?}", r.verdicts);
    assert_eq!((r.verdicts[2].value, r.exit_code()), (Some(2.), 3));
    let html = page::page(&r);
    for w in ["Tested by", "Checked by", "Approved by", "Ana Ruiz", "known compass problem", "extrapolated"] {
        assert!(html.contains(w), "{w}");
    }
    assert!(book::book(&r).is_ok());
    let j = sensors::json(&spec, &done, &r);
    assert_eq!((j["exit"].as_i64(), j["sensors"][0]["throttle"].as_str(), j["checks"][1]["result"].as_str()), (Some(3), Some("CTUN.ThO"), Some("FAIL")));
}

// The finding on a flight that was never at full throttle: 45 % and 15 up and down, a field of 400 (1 + 0.8 throttle). From 30 to
//   60 % is too narrow to say anything, and it says that. From 10 to 60 % it is 80 %, a problem, and extrapolated.
#[test]
fn the_finding_is_at_full_throttle_or_open() {
    let fly = |mid: f64, amp: f64| {
        let th = move |t: f64| mid + amp * (t * 0.7).sin();
        let mut l = copter(1., 0.);
        l.signals.insert("CTUN.ThO".into(), series(th));
        for (a, k) in [("X", 1.), ("Y", 0.), ("Z", 0.)] {
            l.signals.insert(format!("MAG.Mag{a}"), series(move |t| k * 400. * (1. + 0.8 * th(t))));
        }
        Flight::new(l)
    };
    let f = fly(0.45, 0.15);
    assert!(!f.looks.iter().any(|l| l.title.starts_with("The compass")) && f.not_checked.iter().any(|n| n.starts_with("Compass against throttle: only 30 to 60 %")), "{:?} {:?}", f.looks, f.not_checked);
    let f = fly(0.35, 0.25);
    assert!(f.looks.iter().any(|l| l.title == "The compass field changes 80 % at full throttle, extrapolated"), "{:?} {:?}", f.looks, f.not_checked);
}
