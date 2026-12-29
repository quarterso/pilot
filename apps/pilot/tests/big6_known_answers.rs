//! Rockets, control loops, vibration and units of tables, against numbers that are worked out here from a formula of a textbook or
//! by the shape of the curve. All data is made by the tests.

mod round9_common;
use pilot::day::{day, limits, Answer, Day};
use pilot::flight::Flight;
use pilot::launch::ascent;
use pilot::log::read_bytes;
use pilot::{step, track, vibe};
use round9_common::*;
use std::f64::consts::PI;

const G: f64 = 9.80665;
const FOOT: f64 = 0.3048;

/// The answers to these limits on one table: PASS, FAIL or Not checked.
fn judged(table: &str, text: &str) -> Day {
    let d = folder();
    put(&d, &[("a.csv", table)]);
    let all = day(&d, limits(text).unwrap()).unwrap();
    std::fs::remove_dir_all(&d).ok();
    all
}

fn words(d: &Day) -> Vec<&'static str> {
    d.verdicts.iter().map(|v| v.answer.word()).collect()
}

fn near(what: &str, is: f64, want: f64, by: f64) {
    assert!((is - want).abs() <= by, "{what}: {is} is not {want} (within {by})");
}

/// A rocket without a motor and without air: it stands for `wait` seconds, leaves the pad at `v0`, falls at `drogue` m/s from the top
/// down to `open` metres, then at `main` m/s, and lies for `rest` seconds. 20 rows a second: time, height, speed upwards.
fn flight(wait: f64, v0: f64, drogue: f64, open: f64, main: f64, rest: f64) -> Vec<(f64, f64, f64)> {
    let high = v0 * v0 / (2. * G);
    let top = wait + v0 / G;
    let slow = top + (high - open) / drogue;
    let down = slow + open / main;
    (0..=((down + rest) * 20.) as usize).map(|i| {
        let t = i as f64 / 20.;
        if t < wait {
            (t, 0., 0.)
        } else if t < top {
            (t, v0 * (t - wait) - G * (t - wait) * (t - wait) / 2., v0 - G * (t - wait))
        } else if t < slow {
            (t, high - drogue * (t - top), -drogue)
        } else if t < down {
            (t, open - main * (t - slow), -main)
        } else {
            (t, 0., 0.)
        }
    }).collect()
}

fn lines(rows: &[(f64, f64, f64)], head: &str, end: &str, cells: &dyn Fn(f64, f64) -> String) -> String {
    rows.iter().fold(format!("{head}{end}"), |s, r| s + &cells(r.0, r.1) + end)
}

/// A body thrown up at v is at its top after v / g, at v² / 2g. 80 m/s: 326.31 m after 8.158 s. The two rates of descent are the
/// slopes that the table was made with. The unit, the order of the columns, the line ends, a pad above the sea and a longer wait
/// change nothing.
#[test]
fn a_thrown_rocket_has_the_apogee_of_the_formula_in_every_layout() {
    let (short, long) = (flight(2., 80., 15., 100., 5., 5.), flight(30., 80., 15., 100., 5., 60.));
    let tables = [
        ("plain", lines(&short, "time,altitude_m", "\n", &|t, h| format!("{t:.2},{h:.3}"))),
        ("feet", lines(&short, "Time (s),Altitude (ft)", "\n", &|t, h| format!("{t:.2},{:.3}", h / FOOT))),
        ("milliseconds, line ends of Windows", lines(&short, "Time (ms),Altitude (m)", "\r\n", &|t, h| format!("{:.0},{h:.3}", t * 1000.))),
        ("the time last, semicolons", lines(&short, "Altitude (m);Temperature (C);Time (s)", "\n", &|t, h| format!("{h:.3};20.5;{t:.2}"))),
        ("a pad 1200 m above the sea", lines(&short, "time,altitude_m", "\n", &|t, h| format!("{t:.2},{:.3}", h + 1200.))),
        ("a longer record", lines(&long, "time,altitude_m", "\n", &|t, h| format!("{t:.2},{h:.3}"))),
    ];
    for (how, table) in &tables {
        let a = ascent(&Flight::new(read_bytes(table.as_bytes(), None).unwrap()).log).expect("a flight");
        let rate = |name: &str| a.downs.iter().find(|d| d.name == name).map_or(f64::NAN, |d| d.rate);
        // Rows are 0.05 s apart, and single jumps are smoothed away over five of them.
        near(&format!("{how}, top"), a.top, 80. * 80. / (2. * G), 0.15);
        near(&format!("{how}, time to the top"), a.top_at - a.launch, 80. / G, 0.15);
        near(&format!("{how}, drogue"), rate("drogue"), 15., 0.05);
        near(&format!("{how}, main"), rate("main"), 5., 0.05);
        near(&format!("{how}, landing"), a.landing_speed.unwrap(), 5., 0.05);
    }
    // With decimal commas nothing is read, and nothing is guessed.
    let commas = tables[3].1.replace('.', ",");
    assert!(read_bytes(commas.as_bytes(), None).is_err());
}

/// The same flight in feet, from a pad at 1500 m. By hand: 5 m/s are 16.404 ft/s, 15 m/s are 49.213 ft/s and 100 m are 328.08 ft. The
/// air at 1500 m has 1.0581 kg/m³ (U.S. Standard Atmosphere, 1976, main table), so 3 kg at 5 m/s need Cd A = 2 m g / (density v²).
#[test]
fn the_way_down_in_feet_from_a_high_pad() {
    let d = folder();
    put(&d, &[("f.csv", &lines(&flight(2., 80., 15., 100., 5., 5.), "Time (s),Altitude (ft)", "\n", &|t, h| format!("{t:.2},{:.3}", h / FOOT)))]);
    let ask = |limits: [&str; 3]| once(&d, &["descent"], &["f.csv", "--mass", "3 kg", "--ground", "1500 m", "--max-landing", limits[0], "--main-above", limits[1], "--max-at-main", limits[2]]);
    let good = ["16.5 ft/s", "320 ft", "49.5 ft/s"];
    let (code, said, j) = ask(good);
    assert_eq!(code, Some(0), "{said}");
    let landing = j["parts"].as_array().unwrap().iter().find(|p| p["part"] == "landing").unwrap();
    close(&landing["drag_area_m2"], 2. * 3. * G / (1.0581 * 25.), 0.02);
    for (i, bad, name) in [(0, "16.3 ft/s", "Landing speed"), (1, "336 ft", "Main open"), (2, "48.9 ft/s", "Speed when the main opens")] {
        let mut one = good;
        one[i] = bad;
        let (code, said, j) = ask(one);
        assert_eq!((code, check(&j, name)["result"].as_str()), (Some(3), Some("FAIL")), "{name}: {said}");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "PASS").count(), 2, "{name}: {said}");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// 100 m/s: the apogee is 509.86 m, after 10.2 s.
fn high() -> Vec<(f64, f64, f64)> {
    flight(2., 100., 25., 150., 10., 5.)
}

fn table(rows: &[(f64, f64, f64)]) -> String {
    lines(rows, "time,altitude_m", "\n", &|t, h| format!("{t:.2},{h:.3}"))
}

/// Every table here is the good one with one thing wrong, and what is left of it is inside 511 m.
#[test]
fn a_damaged_or_divided_rocket_log_is_never_a_pass() {
    const TWO: &str = "Altitude max <= 511 m\nAltitude max <= 509 m\n";
    let rows = high();
    let good = table(&rows);
    assert_eq!(words(&judged(&good, TWO)), ["PASS", "FAIL"]);
    let row = |t: &str, new: &str| {
        let from = good.find(&format!("\n{t},")).unwrap() + 1;
        let to = from + good[from..].find('\n').unwrap();
        format!("{}{new}{}", &good[..from], &good[to..])
    };
    let some = |keep: &dyn Fn(f64) -> bool| table(&rows.iter().copied().filter(|r| keep(r.0)).collect::<Vec<_>>());
    let bad = [
        ("a blank", row("12.00", "12.00,")),
        ("a word", row("12.00", "12.00,ERR")),
        ("no time", row("12.00", ",509.000")),
        ("a time that goes back", row("20.00", "3.00,300.000")),
        ("a hole at the top", some(&|t| !(11. ..=14.).contains(&t))),
        ("decimal commas", good.replace(',', ";").replace('.', ",")),
        ("cut inside a number", good[..good.find("\n30.00,").unwrap() + 8].to_string()),
        ("the second file of two", some(&|t| t >= 20.)),
    ];
    for (what, text) in bad {
        let d = judged(&text, TWO);
        assert!(!words(&d).contains(&"PASS") && d.exit() != 0, "{what}: {:?}", d.verdicts);
    }
    // The first file of two, up to the drogue, has the apogee in it: over 509 m it stays a FAIL.
    assert_eq!(words(&judged(&some(&|t| t < 20.), "Altitude max <= 509 m\n")), ["FAIL"]);
}

/// The memory was full 3 s after the launch: the last row is at 100 x 3 - g 3² / 2 = 255.9 m, on the way up. The flight went on to
/// 509.9 m, so nobody can say from this file that it stayed under 400 m. A file that ends at 30 s, under the parachute, has the apogee.
#[test]
fn a_rocket_log_that_stops_on_the_way_up_is_no_pass() {
    const LIMIT: &str = "Altitude max <= 400 m\n";
    let rows = high();
    assert_eq!(words(&judged(&table(&rows), LIMIT)), ["FAIL"]);
    let until = |end: f64| table(&rows.iter().copied().filter(|r| r.0 < end).collect::<Vec<_>>());
    let d = judged(&until(5.01), LIMIT);
    assert_eq!(words(&d), ["Not checked"], "{:?}", d.verdicts);
    // The column has the same answer under its own name.
    let d = judged(&until(30.), "Altitude max <= 511 m\nAltitude max <= 400 m\naltitude_m max <= 511 m\naltitude_m max <= 400 m\n");
    assert_eq!(words(&d), ["PASS", "FAIL", "PASS", "FAIL"], "{:?}", d.verdicts);
}

fn ends_in_flight(d: &Day) -> bool {
    !d.verdicts.is_empty() && d.verdicts.iter().all(|v| matches!(&v.answer, Answer::NotChecked(why) if why.starts_with("The log ends in flight")))
}

/// 1 s of push at 100 m/s², and a log that ends in it or soon after it. At 3.5 s it is at 50 + 100 / 2 - g / 8 = 98.8 m with 95 m/s,
/// and its top would be 50 + 100² / 2g = 559.9 m. It is fastest near its end, so it does not look like a rocket yet.
#[test]
fn a_log_that_stops_in_the_push_is_no_pass() {
    let height = |t: f64| if t < 2. { 0. } else if t < 3. { 50. * (t - 2.) * (t - 2.) } else { 50. + 100. * (t - 3.) - G * (t - 3.) * (t - 3.) / 2. };
    for head in ["Time (s),Altitude (m)", "time_s,altitude_m"] {
        for last in [50, 60, 70] {
            let text = (0..=last).fold(format!("{head}\n"), |s, i| s + &format!("{:.2},{:.3}\n", f64::from(i) / 20., height(f64::from(i) / 20.)));
            let d = judged(&text, "over the whole log\nAltitude max <= 400 m\n");
            assert!(ends_in_flight(&d), "{head}, {last} rows: {:?}", d.verdicts);
        }
    }
}

/// One row a second, as a GPS tracker writes it. The last row is 6 s after the launch, at 100 x 6 - g 6² / 2 = 423.5 m, and the flight
/// went on to 509.9 m. The whole flight counts, also when it lands 3 m above the pad.
#[test]
fn a_slow_table_that_stops_on_the_way_up_is_no_pass() {
    let rows: Vec<_> = high().into_iter().step_by(20).collect();
    for head in ["Time (s),Altitude (m)", "time,altitude_m"] {
        let judge = |rows: &[(f64, f64, f64)], limits: &str| judged(&lines(rows, head, "\n", &|t, h| format!("{t:.0},{h:.2}")), &format!("over the whole log\n{limits}"));
        for last in [3, 4, 8] {
            let d = judge(&rows[..=last], "Altitude max <= 450 m\n");
            assert!(ends_in_flight(&d), "{head}, until {last} s: {:?}", d.verdicts);
        }
        assert_eq!(words(&judge(&rows[..=8], "Altitude max <= 400 m\n")), ["FAIL"], "{head}");
        let hill: Vec<_> = rows.iter().map(|r| (r.0, if r.0 > 40. { 3. } else { r.1 }, r.2)).collect();
        for whole in [&rows, &hill] {
            let d = judge(whole, "Altitude max <= 511 m\nAltitude max <= 450 m\n");
            assert_eq!(words(&d), ["PASS", "FAIL"], "{head}: {:?}", d.verdicts);
        }
    }
}

/// The first flight tops at 70² / 2g = 249.8 m and lies on the ground from 25.8 s. The second leaves at 60 s with 100 m/s, and the log
/// ends 1.5 s later on its way up to 509.9 m.
#[test]
fn a_second_flight_that_goes_up_at_the_end_is_no_pass() {
    let mut rows: Vec<_> = flight(2., 70., 15., 100., 15., 40.).into_iter().filter(|r| r.0 < 59.99).collect();
    rows.extend((0..=30).map(|i| f64::from(i) / 20.).map(|t| (60. + t, 100. * t - G * t * t / 2., 100. - G * t)));
    let d = judged(&table(&rows), "Altitude max <= 400 m\n");
    assert!(ends_in_flight(&d), "{:?}", d.verdicts);
}

/// The flight of 100 m/s with its speed beside the height, in a unit that is `size` m/s large. The largest speed is the first one.
fn beside(unit: &str, size: f64) -> Vec<&'static str> {
    under(&format!("Speed ({unit})"), size)
}

fn under(name: &str, size: f64) -> Vec<&'static str> {
    let text = high().iter().fold(format!("Time (s),Altitude (m),{name}\n"), |s, r| s + &format!("{:.2},{:.3},{:.4}\n", r.0, r.1, r.2 / size));
    words(&judged(&text, "over the whole log\nAltitude max <= 511 m\nAltitude max <= 509 m\nspeed up max <= 100.5 m/s\nspeed up max <= 99.5 m/s\n"))
}

/// The sizes are made of the international foot and the statute mile (1609.344 m).
#[test]
fn a_speed_beside_the_height_has_one_answer_in_four_units() {
    for (unit, size) in [("m/s", 1.), ("km/h", 1000. / 3600.), ("ft/s", FOOT), ("mph", 1609.344 / 3600.)] {
        assert_eq!(beside(unit, size), ["PASS", "FAIL", "PASS", "FAIL"], "{unit}");
    }
}

/// Knots are 1852 m in an hour. Pilot knows them in every other table, so this file is as good as the one in km/h.
#[test]
fn a_speed_in_knots_beside_the_height_is_read() {
    for unit in ["kn", "knots"] {
        assert_eq!(beside(unit, 1852. / 3600.), ["PASS", "FAIL", "PASS", "FAIL"], "{unit}");
    }
}

/// "speed_ms" is how many write m/s, and "ms" is a millisecond. It is 100 of whatever it is, and never 0.1 m/s.
/// The height beside it is as good as before.
#[test]
fn a_speed_in_a_unit_of_time_is_no_pass() {
    for name in ["Speed (ms)", "speed_ms"] {
        assert_eq!(under(name, 1.), ["PASS", "FAIL", "Not checked", "Not checked"], "{name}");
    }
}

/// A slow climb of 5 m a minute to 35 m and back. It is over 30 m from 6 to 8 min, for 2 min.
#[test]
fn minutes_are_not_read_as_seconds() {
    let made = |unit: &str, size: f64| (0..=280).fold(format!("Time ({unit}),Altitude (m)\n"), |s, i| {
        let min = f64::from(i) / 20.;
        s + &format!("{:.6},{:.2}\n", min * size, 35. - 5. * (min - 7.).abs())
    });
    let limit = "over the whole log\nAltitude max <= 30 m for 10 s\nAltitude max <= 30 m for 150 s\n";
    assert_eq!(words(&judged(&made("s", 60.), limit)), ["FAIL", "PASS"]);
    for (unit, size) in [("min", 1.), ("m", 1.), ("h", 1. / 60.)] {
        let d = judged(&made(unit, size), limit);
        assert!(!words(&d).is_empty() && !words(&d).contains(&"PASS"), "{unit}, 2 min over the limit, and 10 s are allowed: {:?}", d.verdicts);
    }
}

/// 45 m/s reach 103.2 m, which are 338.7 ft. The table is in feet and does not say so. Taken for metres it would be over 300 m.
#[test]
fn a_height_without_a_unit_is_no_pass() {
    for head in ["Time (s),Altitude", "time,altitude", "time,alt", "time,height"] {
        let text = lines(&flight(2., 45., 10., 50., 5., 5.), head, "\n", &|t, h| format!("{t:.2},{:.2}", h / FOOT));
        let d = judged(&text, "over the whole log\nAltitude max >= 300 m\n");
        assert_eq!(words(&d), ["Not checked"], "{head}: {:?}", d.verdicts);
    }
}

/// The same flight lands at 5 m/s, which are 16.4 ft/s. Taken for metres it would be over 6 m/s.
#[test]
fn a_landing_without_a_unit_is_no_fail() {
    for (head, code, result) in [("Time (s),Altitude (ft)", 0, "PASS"), ("Time (s),Altitude", 5, "Not checked"), ("time,altitude", 5, "Not checked")] {
        let text = lines(&flight(2., 45., 10., 50., 5., 5.), head, "\n", &|t, h| format!("{t:.2},{:.2}", h / FOOT));
        let (is, said, j) = run(&["descent"], &[("f.csv", &text)], &["f.csv", "--mass", "3 kg", "--max-landing", "6 m/s"]);
        assert_eq!((is, check(&j, "Landing speed")["result"].as_str()), (Some(code), Some(result)), "{head}: {said}");
    }
}

/// The step of a second order loop (K. Ogata, Modern Control Engineering, transient response): with the damping z and the natural
/// frequency w, wd = w sqrt(1 - z²), the response is 1 - e^(-z w t) (cos wd t + z / sqrt(1 - z²) sin wd t). Its overshoot is
/// e^(-pi z / sqrt(1 - z²)): 16.3 % for z = 0.5. Its error stays within e^(-z w t) / sqrt(1 - z²) and touches that in every half
/// wave, so it settles to 2 % between T - pi / wd and T, where that is 2 % at T.
#[test]
fn a_second_order_step_has_the_overshoot_of_the_textbook() {
    let w = 8.;
    for z in [0.2, 0.5, 0.7f64] {
        let root = (1. - z * z).sqrt();
        let response = |t: f64| if t < 1. { 0. } else { 1. - (-z * w * (t - 1.)).exp() * ((w * root * (t - 1.)).cos() + z / root * (w * root * (t - 1.)).sin()) };
        let known = 100. * (-PI * z / root).exp();
        let settled = (50. / root).ln() / (z * w);
        // A longer record, and degrees in place of radians.
        for (end, size) in [(11, 1.), (15, 180. / PI)] {
            let text = (0..=end * 200).fold("time,cmd,y\n".to_string(), |s, i| {
                let t = f64::from(i) / 200.;
                s + &format!("{t},{},{:.8}\n", if t < 1. { 0. } else { size }, size * response(t))
            });
            let sheet = format!("Loop: Roll | cmd | y\nOvershoot <= {:.3} %\nOvershoot <= {:.3} %\nSettling time <= {:.3} s\nSettling time <= {:.3} s\n", known + 0.05, known - 0.05, settled + 0.01, settled - PI / (w * root) - 0.01);
            let spec = step::read(&sheet).unwrap();
            let all = step::verdicts(&spec, &step::run(&spec, &read_bytes(text.as_bytes(), None).unwrap()));
            assert_eq!(all.iter().map(|v| v.answer.word()).collect::<Vec<_>>(), ["PASS", "FAIL", "PASS", "FAIL"], "damping {z}, {end} s: {all:?}");
            near("overshoot", all[0].value.unwrap(), known, 0.02);
        }
    }
}

/// The roll follows a setpoint of 20° sin wt, 2 s long, 0.1 s late. sin a - sin b = 2 cos((a + b) / 2) sin((a - b) / 2), so the error is
/// a sine of E = 2 x 20 sin(w 0.1 / 2) = 6.257°. Its RMS over whole waves is E / sqrt(2), and it is beyond 5° for the part
/// (2 / pi) acos(5 / E) of the time.
#[test]
fn a_late_attitude_has_the_error_of_two_sines() {
    let w = PI;
    let most = 40. * (w * 0.1 / 2.).sin();
    let beyond = 10. * 2. / PI * (5. / most).acos();
    let sheet = "Axis: Roll | measured = roll | setpoint = want\nSpan: whole record\nWorst error <= 6.26 deg\nWorst error <= 6.25 deg\nRMS error <= 4.43 deg\nRMS error <= 4.42 deg\nTime beyond 5 deg <= 4.3 s\nTime beyond 5 deg <= 3.9 s\n";
    let spec = track::read(sheet).unwrap();
    for (unit, size) in [("deg", 1.), ("rad", PI / 180.)] {
        let text = (0..1000).fold(format!("want,time,roll\n{unit},s,{unit}\n"), |s, i| {
            let t = f64::from(i) / 100.;
            s + &format!("{:.9},{t},{:.9}\n", size * 20. * (w * t).sin(), size * 20. * (w * (t - 0.1)).sin())
        });
        let all = track::verdicts(&spec, &track::run(&spec, &read_bytes(text.as_bytes(), None).unwrap()));
        assert_eq!(all.iter().map(|v| v.answer.word()).collect::<Vec<_>>(), ["PASS", "FAIL", "PASS", "FAIL", "PASS", "FAIL"], "{unit}: {all:?}");
        near("worst", all[0].value.unwrap(), most, 1e-3);
        near("RMS", all[2].value.unwrap(), most / 2f64.sqrt(), 1e-3);
        // Ten stretches, each to one row of 0.01 s.
        near("time", all[4].value.unwrap(), beyond, 0.15);
    }
}

/// Two sines of 3 m/s² at 40 Hz and 4 m/s² at 90 Hz. The mean squares of sines of different frequencies add up (Parseval), so the
/// RMS is sqrt((9 + 16) / 2) = 3.5355 m/s².
#[test]
fn two_vibrations_add_up_by_their_squares() {
    let shake = |t: f64| 3. * (2. * PI * 40. * t).sin() + 4. * (2. * PI * 90. * t).sin();
    let made = |head: &str, end: &str, seconds: i32, cells: &dyn Fn(f64, f64) -> String| (0..=seconds * 1000).fold(format!("{head}{end}"), |s, i| {
        let t = f64::from(i) / 1000.;
        s + &cells(t, shake(t)) + end
    });
    let spec = vibe::read("Sensor: Plate | az\nSpan: whole record\nRMS <= 3.54 m/s2\nRMS <= 3.53 m/s2\n").unwrap();
    let ask = |text: &str| read_bytes(text.as_bytes(), None).ok().map(|log| vibe::verdicts(&spec, &vibe::run(&spec, &log)));
    let good = made("time,az\ns,m/s2", "\n", 3, &|t, a| format!("{t:.3},{a:.6}"));
    for (how, text) in [
        ("plain", good.clone()),
        ("a longer record", made("time,az\ns,m/s2", "\n", 6, &|t, a| format!("{t:.3},{a:.6}"))),
        ("g, the time last, line ends of Windows", made("az;on;time\r\ng;-;s", "\r\n", 3, &|t, a| format!("{:.7};1;{t:.3}", a / G))),
    ] {
        let all = ask(&text).unwrap();
        assert_eq!(all.iter().map(|v| v.answer.word()).collect::<Vec<_>>(), ["PASS", "FAIL"], "{how}: {all:?}");
        near(how, all[0].value.unwrap(), 12.5f64.sqrt(), 1e-4);
    }
    let from = good.find("\n1.234,").unwrap() + 1;
    let to = from + good[from..].find('\n').unwrap();
    let row = |new: &str| format!("{}{new}{}", &good[..from], &good[to..]);
    for (what, text) in [("no unit", good.replacen("s,m/s2\n", "", 1)), ("a blank", row("1.234,")), ("a word", row("1.234,ERR")), ("a time that goes back", row("0.234,1.0")), ("decimal commas", good.replace(',', ";").replace('.', ","))] {
        // A file that is refused has no answer at all.
        assert!(ask(&text).is_none_or(|all| all.iter().all(|v| v.answer.word() == "Not checked")), "{what}");
    }
}

/// Ohm's law: a battery of 25.2 V with 0.02 ohm inside has 25.2 - 0.02 I volts. The load goes from 0 to 60 A and back in a minute. So
/// over 40 A the lowest is 24.0 V, under 30 A it stays over 24.6 V, and the most power is 60 A x 24 V = 1440 W.
#[test]
fn a_voltage_under_load_follows_ohms_law() {
    let load = |i: i32| 60. - f64::from((i - 300).abs()) / 5.;
    let volts = |i: i32| 25.2 - 0.02 * load(i);
    let limit = "over the whole log\npack >= 23.9 V while load > 40 A\npack >= 24.1 V while load > 40 A\npack >= 24.5 V while load < 30 A\npack >= 24.7 V while load < 30 A\nload * pack <= 1445 W\nload * pack <= 1435 W\n";
    let good: Vec<String> = (0..=600).map(|i| format!("{:.1},{:.1},{:.3}\n", f64::from(i) / 10., load(i), volts(i))).collect();
    let small = (0..=600).fold("pack,time,load\r\nmV,s,mA\r\n".to_string(), |s, i| s + &format!("{:.0},{:.1},{:.0}\r\n", volts(i) * 1000., f64::from(i) / 10., load(i) * 1000.));
    let whole = |rows: &[String]| format!("time,load,pack\ns,A,V\n{}", rows.concat());
    for (unit, text) in [("A and V", whole(&good)), ("mA and mV", small)] {
        let d = judged(&text, limit);
        assert_eq!(words(&d), ["PASS", "FAIL", "PASS", "FAIL", "PASS", "FAIL"], "{unit}: {:?}", d.verdicts);
        near(unit, d.verdicts[4].value.unwrap(), 1440., 1e-6);
    }
    // At the highest load the voltage is missing, or 4 s of the record are.
    let mut blank = good.clone();
    assert_eq!(blank[300], "30.0,60.0,24.000\n");
    blank[300] = "30.0,60.0,\n".into();
    let hole = [&good[..280], &good[320..]].concat();
    for (what, rows) in [("a blank", blank), ("a hole", hole)] {
        let d = judged(&whole(&rows), "over the whole log\npack >= 23.9 V while load > 40 A\nload * pack <= 1445 W\n");
        assert_eq!(words(&d), ["Not checked", "Not checked"], "{what}: {:?}", d.verdicts);
    }
}

/// A tank that goes from 290 to 300 kPa. 1 kPa is 10 hPa, 10 mbar and 1000 Pa. Pilot does not know kPa: the numbers of such a column
/// are never taken for Pa, where 300 would be far inside 250000.
#[test]
fn a_pressure_in_kilopascals_is_never_taken_for_pascals() {
    let made = |unit: &str, size: f64| (0..=100).fold(format!("time,tank\ns,{unit}\n"), |s, i| s + &format!("{:.1},{:.1}\n", f64::from(i) / 10., (290. + f64::from(i) / 10.) * size));
    let limit = "over the whole log\ntank max <= 301000 Pa\ntank max <= 299000 Pa\ntank max <= 3010 hPa\ntank max <= 2990 mbar\n";
    for (unit, size) in [("Pa", 1000.), ("hPa", 10.), ("mbar", 10.)] {
        assert_eq!(words(&judged(&made(unit, size), limit)), ["PASS", "FAIL", "PASS", "FAIL"], "{unit}");
    }
    let table = made("kPa", 1.);
    assert!(!words(&judged(&table, "over the whole log\ntank max <= 250000 Pa\ntank max <= 299000 Pa\n")).contains(&"PASS"));
    // The raw numbers can be held against a raw limit.
    assert_eq!(words(&judged(&table, "over the whole log\ntank max <= 301 no unit\ntank max <= 299 no unit\n")), ["PASS", "FAIL"]);
}
