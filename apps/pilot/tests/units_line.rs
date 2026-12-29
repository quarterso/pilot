//! A table with its units in a line of their own under the names, as many loggers write it, in each command that reads tables.

mod round9_common;
use round9_common::*;

/// 3 s at 1000 Hz. acc_z swings between -0.1 g and 0.1 g, so its RMS is 0.1 g = 0.980665 m/s2.
fn shake() -> String {
    (0..=3000).fold("# hover on the bench\ntime,acc_x,acc_z\ns,g,g\n".to_string(), |s, i| {
        let v = if i % 2 == 0 { 0.1 } else { -0.1 };
        s + &format!("{:.3},{:.2},{v:.2}\n", f64::from(i) / 1000., v / 2.)
    })
}

fn vibe(table: &str, sheet: &str) -> (Option<i32>, String) {
    let (code, words, _) = run(&["vibe"], &[("a.csv", table), ("vibe.txt", sheet)], &["a.csv"]);
    (code, words)
}

#[test]
fn vibe_takes_the_unit_from_the_line_under_the_names() {
    let sheet = |signal: &str, most: &str| format!("Sensor: Plate | {signal}\nSpan: whole record\nRMS <= {most} m/s2\n");
    let (code, words) = vibe(&shake(), &sheet("acc_z", "1"));
    assert_eq!(code, Some(0), "{words}");
    // Read as m/s2, the 0.1 would pass this one.
    let (code, words) = vibe(&shake(), &sheet("acc_z", "0.9"));
    assert_eq!(code, Some(3), "{words}");
    // A unit in the check file that is not the one of the table: no answer.
    let (code, words) = vibe(&shake(), &sheet("acc_z, m/s2", "1"));
    assert_eq!(code, Some(5), "{words}");
    // A name that does not exist is answered with those that do.
    let (code, words) = vibe(&shake(), &sheet("acc_q", "1"));
    assert!(code == Some(5) && words.contains("no signal named \"acc_q\"") && words.contains("acc_x, acc_z"), "{words}");
    // The unit in brackets behind the name need not be written.
    let (code, words) = vibe(&shake().replace("time,acc_x,acc_z\ns,g,g\n", "time,acc_x (g),acc_z (g)\n"), &sheet("acc_z", "0.9"));
    assert_eq!(code, Some(3), "{words}");
}

/// 10 s at 5 Hz: an accuracy of 1400 and 1500 mm.
fn fixes(heading: &str) -> String {
    (0..=50).fold(heading.to_string(), |s, i| s + &format!("{:.1},{},6\n", f64::from(i) / 5., 1400 + 100 * (i % 2)))
}

#[test]
fn gps_and_datacheck_read_the_same_line() {
    let gps = |heading: &str, signal: &str, most: &str| {
        let sheet = format!("Receiver: GPS | accuracy = {signal} | fix = fix_type\nSpan: whole record\nAccuracy <= {most} m\nFix >= 6\n");
        let (code, words, _) = run(&["gps"], &[("a.csv", &fixes(heading)), ("gps.txt", &sheet)], &["a.csv"]);
        (code, words)
    };
    let line = "time,eph,fix_type\ns,mm,-\n";
    for (heading, signal, most, code) in [
        (line, "eph", "2", 0),
        (line, "eph", "1.45", 3),
        (line, "eph, mm", "2", 0),
        (line, "eph, m", "2000", 5),
        ("time,eph (mm),fix_type\n", "eph", "1.45", 3),
        ("time,eph,fix_type\n", "eph, mm", "1.45", 3),
    ] {
        let (is, words) = gps(heading, signal, most);
        assert_eq!(is, Some(code), "{heading:?} {signal} {most}: {words}");
    }
    for (most, code) in [("2 m", 0), ("1.45 m", 3)] {
        let (is, words, _) = run(&["datacheck"], &[("a.csv", &fixes(line))], &["a.csv", "--signal", "eph", "--max", most]);
        assert_eq!(is, Some(code), "{most}: {words}");
    }
}

#[test]
fn flights_takes_micrometres() {
    // shift goes from 2.0 to 3.0 um and back, in hundredths. A value may be off by 0.005 um, so 3.004 um is too close to call.
    let table = (0..=100).fold("time,shift\ns,um\n".to_string(), |s, i| s + &format!("{:.1},{:.2}\n", f64::from(i) / 10., 3. - f64::from((i - 50i32).abs()) / 50.));
    for (limit, code) in [("shift max <= 3.5 um", 0), ("shift max <= 2.5 µm", 3), ("shift max <= 0.0025 mm", 3), ("shift max <= 3.004 um", 5)] {
        let limits = format!("{limit}\nover the whole log\n");
        let (is, words, _) = run(&["flights"], &[("d/a.csv", &table), ("d/limits.txt", &limits)], &["d"]);
        assert_eq!(is, Some(code), "{limit}: {words}");
    }
}

#[test]
fn a_unit_that_contradicts_the_name_is_refused() {
    for (text, part) in [("time_ms,a\ns,m\n0,1\n1,2\n", "time_ms"), ("time,a (g)\ns,m/s2\n0,1\n1,2\n", "a (g)"), ("time,b_deg\ns,rad\n0,1\n1,2\n", "b_deg"), ("time,alt_m\ns,km\n0,1\n1,2\n", "alt_m")] {
        let e = pilot::log::read_bytes(text.as_bytes(), None).unwrap_err();
        assert!(e.kind == "no_unit" && e.message.contains(part), "{e}");
    }
    // The end of a name that is no unit of the same kind says nothing: "temp_m" is a temperature that was measured.
    assert_eq!(pilot::log::read_bytes("time,temp_m,alt_m\ns,\u{b0}C,m\n0,1,1\n1,2,2\n".as_bytes(), None).unwrap().units["temp_m"], "\u{b0}C");
    // Milliseconds in the line are milliseconds, and a row of words that has no unit of time is still an error.
    let log = pilot::log::read_bytes(b"time,a\nms,m\n0,1\n500,2\n", None).unwrap();
    assert_eq!((log.signals["a"].t.clone(), log.units["a"].as_str()), (vec![0., 0.5], "m"));
    assert!(pilot::log::read_bytes(b"time,a\nx,m\n0,1\n1,2\n", None).is_err());
}
