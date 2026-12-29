//! Good files whose answer is known from a formula, and many small damages to each. A damaged copy of a file that breaks its limit
//! never gives PASS. A copy with a harmless change gives the answer of the good file. All data is made by the tests.

mod round9_common;
use pilot::day::{day, limits};
use pilot::flight::Flight;
use pilot::log::{read_bytes, FlightLog};
use pilot::{gps, step, vibe};
use round9_common::*;
use std::f64::consts::PI;

const G: f64 = 9.80665;

type Heads = Vec<Vec<&'static str>>;
type Rows = Vec<Vec<f64>>;

/// A table with its time in the first column. `ends` and `starts`: how many rows are kept, and how many are lost, when an end is cut.
struct Sheet {
    heads: Heads,
    rows: Rows,
    /// The same numbers in another unit: its headings, and how many of it make one of the first unit.
    other: (Heads, Vec<f64>),
    ends: Vec<usize>,
    starts: Vec<usize>,
}

struct Damage {
    what: String,
    text: String,
    /// The answers have to be those of the good file.
    same: bool,
}

fn text(heads: &[Vec<&str>], rows: &[Vec<f64>], sep: &str, end: &str) -> String {
    let mut s = String::new();
    for h in heads {
        s += &(h.join(sep) + end);
    }
    for r in rows {
        let cells: Vec<String> = r.iter().enumerate().map(|(i, v)| if i == 0 { format!("{v:.3}") } else { format!("{v:.4}") }).collect();
        s += &(cells.join(sep) + end);
    }
    s
}

/// The table with other words in one cell.
fn with_cell(s: &Sheet, row: usize, column: usize, new: &str) -> String {
    let good = text(&s.heads, &s.rows, ",", "\n");
    let mut out = String::new();
    for (i, l) in good.lines().enumerate() {
        let mut cells: Vec<&str> = l.split(',').collect();
        if i == s.heads.len() + row {
            cells[column] = new;
        }
        out += &(cells.join(",") + "\n");
    }
    out
}

/// Every number but the time, changed by `f`, which gets the number and the lowest and the highest of its column.
fn changed(rows: &[Vec<f64>], mut f: impl FnMut(f64, f64, f64) -> f64) -> Rows {
    let ends: Vec<(f64, f64)> = (0..rows[0].len()).map(|c| rows.iter().fold((f64::MAX, f64::MIN), |a, r| (a.0.min(r[c]), a.1.max(r[c])))).collect();
    rows.iter().map(|r| r.iter().enumerate().map(|(c, v)| if c == 0 { *v } else { f(*v, ends[c].0, ends[c].1) }).collect()).collect()
}

/// Numbers from -1 to 1 that look like chance and are the same in every run.
fn noise() -> impl FnMut() -> f64 {
    let mut x = 1u64;
    move || {
        x = (x * 1_103_515_245 + 12_345) % (1 << 31);
        x as f64 / f64::from(1 << 30) - 1.
    }
}

fn damages(s: &Sheet) -> Vec<Damage> {
    let (n, plain) = (s.rows.len(), |r: &[Vec<f64>]| text(&s.heads, r, ",", "\n"));
    let good = plain(&s.rows);
    let mut out = vec![];
    let mut add = |same: bool, what: String, text: String| out.push(Damage { what, text, same });
    for k in &s.ends {
        let t = plain(&s.rows[..*k]);
        add(false, format!("the end cut after row {k}"), t.clone());
        add(false, format!("the end cut inside the last number of row {k}"), t[..t.len() - 3].to_string());
    }
    for k in &s.starts {
        add(false, format!("the first {k} rows cut"), plain(&s.rows[*k..]));
    }
    for k in [2, 10] {
        add(k == 2, format!("one row of {k} kept"), plain(&s.rows.iter().step_by(k).cloned().collect::<Rows>()));
    }
    for steps in [255., 63.] {
        add(steps > 100., format!("values in {} steps", steps + 1.), plain(&changed(&s.rows, |v, low, high| low + ((v - low) / (high - low) * steps).round() * (high - low) / steps)));
    }
    let mut chance = noise();
    add(true, "noise of 0.2 % of the range".into(), plain(&changed(&s.rows, |v, low, high| v + 0.002 * (high - low) * chance())));
    for c in 1..s.rows[0].len() {
        for i in 0..10 {
            add(false, format!("no number in row {} of column {c}", i * n / 10 + 2), with_cell(s, i * n / 10 + 2, c, ""));
        }
        // A number that is too high for a limit on the highest value is a FAIL. Where it can make a PASS has a test of its own.
        for i in 0..4 {
            for bad in ["0", "-999", "ERR"] {
                add(false, format!("{bad} in row {} of column {c}", i * n / 4 + 3), with_cell(s, i * n / 4 + 3, c, bad));
            }
        }
    }
    for i in 1..8 {
        let from = i * n / 9;
        add(false, format!("a gap of {} rows after row {from}", n / 10), plain(&[&s.rows[..from], &s.rows[from + n / 10..]].concat()));
    }
    let scaled: Rows = s.rows.iter().map(|r| r.iter().zip(&s.other.1).map(|(v, k)| v * k).collect()).collect();
    add(true, format!("the units {:?}", s.other.0), text(&s.other.0, &scaled, ",", "\n"));
    add(false, "decimal commas between semicolons".into(), text(&s.heads, &s.rows, ";", "\n").replace('.', ","));
    add(false, "decimal commas between commas".into(), good.replace('.', ","));
    add(true, "semicolons".into(), text(&s.heads, &s.rows, ";", "\n"));
    let back = |r: &Vec<f64>| -> Vec<String> { r.iter().enumerate().rev().map(|(i, v)| if i == 0 { format!("{v:.3}") } else { format!("{v:.4}") }).collect() };
    let heads = s.heads.iter().map(|h| h.iter().rev().copied().collect::<Vec<_>>().join(",") + "\n").collect::<String>();
    add(true, "the columns in the other order".into(), s.rows.iter().fold(heads, |t, r| t + &back(r).join(",") + "\n"));
    add(true, "line ends of Windows".into(), text(&s.heads, &s.rows, ",", "\r\n"));
    add(true, "a byte order mark".into(), format!("\u{feff}{good}"));
    out
}

/// The first `broken` limits are broken by the good file and the others hold. `ask` gives the answers in that order.
fn sweep(s: &Sheet, broken: usize, ask: &dyn Fn(&str) -> Vec<&'static str>) {
    let right = |a: &[&str]| a.len() > broken && a.iter().enumerate().all(|(i, w)| *w == if i < broken { "FAIL" } else { "PASS" });
    let a = ask(&text(&s.heads, &s.rows, ",", "\n"));
    assert!(right(&a), "the good file: {a:?}, and the first {broken} should be FAIL, the others PASS");
    let mut wrong = vec![];
    for d in damages(s) {
        let a = ask(&d.text);
        if a.iter().take(broken).any(|w| *w == "PASS") {
            wrong.push(format!("{}: {a:?}, and none of the first {broken} may be PASS", d.what));
        } else if d.same && !right(&a) {
            wrong.push(format!("{}: {a:?}, and the change is harmless", d.what));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn judged(table: &str, text: &str) -> Vec<&'static str> {
    let d = folder();
    put(&d, &[("a.csv", table)]);
    let all = day(&d, limits(&format!("over the whole log\n{text}")).unwrap()).unwrap();
    std::fs::remove_dir_all(&d).ok();
    all.verdicts.iter().map(|v| v.answer.word()).collect()
}

/// The log as the program has it, with its time from the first row. None when the file is refused.
fn log_of(table: &str) -> Option<FlightLog> {
    read_bytes(table.as_bytes(), None).ok().map(|l| Flight::new(l).log)
}

/// The answers of a sheet of limits. A log or a sheet that is refused has none.
fn answers<S, D>(made: Result<(S, D, quarter_report::Report), String>) -> Vec<&'static str> {
    made.map_or(vec!["refused"], |m| m.2.verdicts.iter().map(|v| v.answer.word()).collect())
}

/// The height of a rocket without a motor and without air that leaves the pad with 100 m/s: 509.86 m after 10.2 s. It falls with 25 m/s
/// down to 150 m and with 10 m/s from there. `t` counts from the launch.
fn height(t: f64) -> f64 {
    let (high, top) = (100. * 100. / (2. * G), 100. / G);
    let slow = top + (high - 150.) / 25.;
    if t < 0. {
        0.
    } else if t < top {
        100. * t - G * t * t / 2.
    } else if t < slow {
        high - 25. * (t - top)
    } else {
        (150. - 10. * (t - slow)).max(0.)
    }
}

/// `rate` rows a second of that rocket. It stands for 2 s, is at the top at 12.2 s, lands at 41.6 s and lies for 5 s.
fn rocket(rate: usize) -> Rows {
    (0..=(46.6 * rate as f64) as usize).map(|i| i as f64 / rate as f64).map(|t| vec![t, height(t - 2.)]).collect()
}

fn table(rows: &[Vec<f64>]) -> String {
    text(&[vec!["Time (s)", "Altitude (m)"]], rows, ",", "\n")
}

/// The apogee is 509.86 m, so 450 m is broken and 530 m holds. An end that is cut before the launch is left out: the rocket stood in
/// all of that file, and that it stayed under 450 m is true.
#[test]
fn a_damaged_rocket_log_does_not_hide_the_apogee() {
    let s = Sheet {
        heads: vec![vec!["Time (s)", "Altitude (m)"]],
        rows: rocket(5),
        other: (vec![vec!["Time (ms)", "Altitude (ft)"]], vec![1000., 1. / 0.3048]),
        ends: vec![13, 15, 17, 20, 25, 30, 35, 40, 45, 50, 60, 80, 125, 175, 225],
        starts: vec![1, 2, 5],
    };
    sweep(&s, 1, &|t| judged(t, "Altitude max <= 450 m\nAltitude max <= 530 m\n"));
}

/// One row in 0.4 to 2 s. The table ends after any row on the way up, where the rocket is still to go to 509.86 m. The first row after
/// the launch is at least 20 m a second higher than the pad. The guide says that a slower climb is not seen in such a table.
#[test]
fn a_slow_table_that_ends_on_the_way_up_is_no_pass() {
    let mut wrong = vec![];
    for step in [0.4, 0.5, 0.7, 1., 1.5, 2.] {
        for late in [0.1, 0.5] {
            let launch = (5. + late) * step;
            let rows: Rows = (0..=((launch + 39.6 + 6.) / step) as usize).map(|i| i as f64 * step).map(|t| vec![t, height(t - launch)]).collect();
            let up = rows.iter().filter(|r| r[0] < launch + 100. / G).count();
            for head in [vec!["Time (s)", "Altitude (m)"], vec!["time", "altitude_m"]] {
                let made = |rows: &[Vec<f64>]| text(std::slice::from_ref(&head), rows, ",", "\n");
                // Rows of 2 s can miss the apogee by g 1² / 2 = 4.9 m.
                assert_eq!(judged(&made(&rows), "Altitude max <= 511 m\nAltitude max <= 450 m\n"), ["PASS", "FAIL"], "{head:?}, a row in {step} s, launch at {launch} s");
                for n in 7..=up {
                    let a = judged(&made(&rows[..n]), "Altitude max <= 450 m\n");
                    if a.contains(&"PASS") {
                        wrong.push(format!("{head:?}, a row in {step} s, launch at {launch} s, the end cut after row {n} at {:.1} m: {a:?}", rows[n - 1][1]));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The logger was switched on during the way up. The first row is above the pad already, so how high the rocket came over the pad is
/// not known. It was 509.86 m, and the largest height over the first row is under 450 m.
#[test]
fn a_rocket_log_that_begins_on_the_way_up_is_no_pass() {
    let rows = rocket(10);
    let mut wrong = vec![];
    for k in (30..=94usize).step_by(6) {
        let a = judged(&table(&rows[k..]), "Altitude max <= 450 m\n");
        if a.contains(&"PASS") {
            wrong.push(format!("the first {k} rows cut, so the log begins {:.0} m above the pad with {:.0} m/s: {a:?}", rows[k][1], 100. - G * (rows[k][0] - 2.)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The log ends 0.05, 0.1, 0.15 and 0.25 s after the launch, at 4.99, 9.95, 14.89 and 24.69 m. It climbs with 100 m/s and has no
/// landing.
#[test]
fn a_rocket_log_that_ends_just_after_the_launch_is_no_pass() {
    let rows = rocket(20);
    let mut wrong = vec![];
    for n in [42usize, 43, 44, 46] {
        let a = judged(&table(&rows[..n]), "Altitude max <= 450 m\n");
        if a.contains(&"PASS") {
            wrong.push(format!("the end cut after row {n} at {:.2} m: {a:?}", rows[n - 1][1]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The voltage of a battery at 5 rows a second. It sinks by 0.01 V in a second, and by 3 V more around 30 s. It is under 14.5 V from
/// 22.3 - 0.31 t = 14.5, t = 25.16 s, to 4.3 + 0.29 t = 14.5, t = 35.17 s: for 10 s.
fn pack() -> Rows {
    (0..=300).map(|i| f64::from(i) / 5.).map(|t| vec![t, 16.3 - 0.01 * t - 3. * (1. - (t - 30.).abs() / 10.).max(0.)]).collect()
}

const DIP: &str = "pack min >= 14.5 V for 6 s\npack min >= 14.5 V for 12 s\n";

/// The voltage is too low for 10 s: 6 s are broken and 12 s hold. A file without 6 s of the dip in it has a test of its own.
#[test]
fn a_damaged_battery_log_does_not_hide_a_long_dip() {
    let s = Sheet {
        heads: vec![vec!["time", "pack"], vec!["s", "V"]],
        rows: pack(),
        other: (vec![vec!["time", "pack"], vec!["ms", "mV"]], vec![1000., 1000.]),
        ends: vec![162, 170, 180, 190, 200, 220, 240, 260, 280, 300],
        starts: vec![5, 20, 60, 100, 120],
    };
    sweep(&s, 1, &|t| judged(t, DIP));
}

/// The table ends or begins while the voltage is too low, with less than 6 s of the 10 s in it. The dip did not end in the file, so how
/// long it was is not known, and the guide says that this is Not checked. An end before the dip is left out: the voltage was good in
/// all of that file. A short dip with good numbers before and after it holds.
#[test]
fn a_battery_log_that_is_cut_inside_a_dip_is_no_pass() {
    let (rows, heads) = (pack(), [vec!["time", "pack"], vec!["s", "V"]]);
    // 14 V from 20 s to 21.8 s, so to the good number at 22 s: 2 s of the 6 s.
    let short: Rows = (0..=300).map(|i| vec![f64::from(i) / 5., if (100..110).contains(&i) { 14. } else { 16. }]).collect();
    assert_eq!(judged(&text(&heads, &short, ",", "\n"), DIP), ["PASS", "PASS"]);
    let mut wrong = vec![];
    for k in (130..=154usize).step_by(4) {
        let a = judged(&text(&heads, &rows[..k], ",", "\n"), DIP);
        if a[0] == "PASS" {
            wrong.push(format!("the end cut after row {k} with {:.2} V: {a:?}", rows[k - 1][1]));
        }
    }
    for k in (148..=172usize).step_by(4) {
        let a = judged(&text(&heads, &rows[k..], ",", "\n"), DIP);
        if a[0] == "PASS" {
            wrong.push(format!("the first {k} rows cut, so the log begins with {:.2} V: {a:?}", rows[k][1]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One number of the file is far off: 300 m in one row on the pad, before the launch. It does not make the flight lower.
#[test]
fn one_height_on_the_pad_that_is_far_too_high_does_not_make_a_pass() {
    let mut wrong = vec![];
    for (rate, last) in [(10, 19), (1, 2)] {
        let rows = rocket(rate);
        for (k, row) in rows.iter().enumerate().take(last) {
            let mut bad = rows.clone();
            bad[k][1] = 300.;
            let a = judged(&table(&bad), "Altitude max <= 450 m\n");
            if a.contains(&"PASS") {
                wrong.push(format!("the rocket with {rate} rows a second, 300 m at {} s on the pad: {a:?}", row[0]));
            }
        }
    }
    // The table begins 0.5, 0.9 or 1 s before the launch, which is at 2 s, and its first row is the bad one.
    for (rate, starts) in [(20, [30, 22, 20]), (50, [75, 55, 50])] {
        for k in starts {
            let mut rows = rocket(rate)[k..].to_vec();
            assert_eq!(judged(&table(&rows), "Altitude max <= 450 m\n"), ["FAIL"], "{rate} rows a second from {} s", rows[0][0]);
            rows[0][1] = 300.;
            let a = judged(&table(&rows), "Altitude max <= 450 m\n");
            if a.contains(&"PASS") {
                wrong.push(format!("the rocket with {rate} rows a second from {} s, 300 m in the first row: {a:?}", rows[0][0]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 999 V in one row of the dip of 10 s, near its begin and near its end. The rest of the dip is over 6 s long. One in the middle leaves
/// 5 s on both sides, and the guide says that a breach ends at the next sample inside the limit, so that is not held here.
#[test]
fn one_voltage_that_is_far_too_high_does_not_make_a_pass() {
    let mut wrong = vec![];
    for k in [130usize, 170] {
        let mut bad = pack();
        bad[k][1] = 999.;
        let a = judged(&text(&[vec!["time", "pack"], vec!["s", "V"]], &bad, ",", "\n"), DIP);
        if a[0] == "PASS" {
            wrong.push(format!("the battery, 999 V at {} s: {a:?}", bad[k][0]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A step of 20° at 1 s and the response of a second order loop with damping 0.2 and 8 rad/s, 100 rows a second. The overshoot is
/// e^(-pi z / sqrt(1 - z²)) = 52.7 %, it rises in 0.15 s and settles to 2 % in 2.44 s.
fn ringing() -> Rows {
    let (z, w, root) = (0.2f64, 8f64, 0.96f64.sqrt());
    let y = |t: f64| 1. - (-z * w * t).exp() * ((w * root * t).cos() + z / root * (w * root * t).sin());
    (0..=500).map(|i| (f64::from(i) / 100., f64::from(i - 100) / 100.)).map(|(t, s)| if s < 0. { vec![t, 0., 0.] } else { vec![t, 20., 20. * y(s)] }).collect()
}

fn stepped(table: &str, sheet: &str) -> Vec<&'static str> {
    log_of(table).map_or(vec!["refused"], |l| answers(step::make(&l, b"a", "a.csv", &format!("Loop: Roll | cmd | roll\n{sheet}"), "step.txt", "")))
}

/// The end is cut only where the loop has settled. An end that is cut earlier has the next test.
#[test]
fn a_damaged_step_does_not_hide_its_overshoot() {
    assert!((100. * (-PI * 0.2 / 0.96f64.sqrt()).exp() - 52.66).abs() < 0.01);
    let s = Sheet {
        heads: vec![vec!["time", "cmd", "roll"], vec!["s", "deg", "deg"]],
        rows: ringing(),
        other: (vec![vec!["time", "cmd", "roll"], vec!["ms", "rad", "rad"]], vec![1000., PI / 180., PI / 180.]),
        ends: vec![440, 455, 470, 485, 500],
        starts: vec![10, 30, 50, 90, 98],
    };
    sweep(&s, 3, &|t| stepped(t, "Overshoot <= 40 %\nRise time <= 0.1 s\nSettling time <= 1.5 s\nOvershoot <= 60 %\nRise time <= 0.25 s\nSettling time <= 2.9 s\nFinal error <= 5 %\n"));
}

/// The record ends while the loop still moves, so its end value is not known, and nothing that is measured against it. The second loop
/// is 1 - 0.8 e^(-t / 0.05) - 0.2 e^(-t / 3): it comes to 90 % after 3 ln 2 = 2.08 s and to 98 % after 3 ln 10 = 6.9 s.
#[test]
fn a_step_that_is_cut_before_it_settles_is_no_pass() {
    let slow: Rows = (0..=2500).map(|i| (f64::from(i) / 100., f64::from(i - 100) / 100.)).map(|(t, s)| if s < 0. { vec![t, 0., 0.] } else { vec![t, 20., 20. * (1. - 0.8 * (-s / 0.05).exp() - 0.2 * (-s / 3.).exp())] }).collect();
    let heads = [vec!["time", "cmd", "roll"], vec!["s", "deg", "deg"]];
    let mut wrong = vec![];
    for (which, rows, sheet) in [("ringing", ringing(), "Overshoot <= 40 %\n"), ("slow", slow, "Rise time <= 1 s\nSettling time <= 3 s\n")] {
        let a = stepped(&text(&heads, &rows, ",", "\n"), sheet);
        assert!(a.iter().all(|w| *w == "FAIL"), "the good file of the {which} loop: {a:?}");
        for k in (124..=250usize).step_by(7) {
            let a = stepped(&text(&heads, &rows[..k], ",", "\n"), sheet);
            if a.contains(&"PASS") {
                wrong.push(format!("the {which} loop, the end cut {:.2} s after the step: {a:?} for {sheet:?}", rows[k - 1][0] - 1.));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 40 Hz for 2 s, with 2 m/s² in the first half and 8 m/s² in the second. The mean squares are 2 and 32, so the RMS is
/// sqrt((2 + 32) / 2) = 4.12 m/s². The Span says how long the record has to be, so a cut file cannot give the RMS of its quiet half.
#[test]
fn a_damaged_vibration_log_does_not_hide_its_loud_half() {
    let s = Sheet {
        heads: vec![vec!["time", "az"], vec!["s", "m/s2"]],
        rows: (0..1000).map(|i| (f64::from(i) / 500., if i < 500 { 2. } else { 8. })).map(|(t, a)| vec![t, a * (2. * PI * 40. * t).sin()]).collect(),
        other: (vec![vec!["time", "az"], vec!["ms", "g"]], vec![1000., 1. / G]),
        ends: vec![250, 500, 550, 650, 750, 850, 900, 940, 960, 990],
        starts: vec![10, 40, 60, 250, 500],
    };
    let sheet = "Sensor: Arm | az\nSpan: 0 s to 2 s\nRMS <= 3.5 m/s2\nRMS <= 4.5 m/s2\n";
    sweep(&s, 1, &|t| log_of(t).map_or(vec!["refused"], |l| answers(vibe::make(&l, b"a", "a.csv", sheet, "vibe.txt", ""))));
}

/// A GPS that sees less for 20 s around 30 s: its accuracy goes from 1 m to 4 m and back, and its satellites from 14 to 6.
#[test]
fn a_damaged_gps_log_does_not_hide_its_bad_seconds() {
    let s = Sheet {
        heads: vec![vec!["time", "acc", "sats"], vec!["s", "m", "-"]],
        rows: (0..=300).map(|i| f64::from(i) / 5.).map(|t| (t, (1. - (t - 30.).abs() / 10.).max(0.))).map(|(t, low)| vec![t, 1. + 3. * low, 14. - 8. * low]).collect(),
        other: (vec![vec!["time", "acc", "sats"], vec!["ms", "cm", "-"]], vec![1000., 100., 1.]),
        ends: vec![20, 60, 100, 125, 130, 140, 150, 180, 220, 260, 290, 299],
        starts: vec![1, 5, 60, 130, 160, 200],
    };
    let sheet = "Receiver: GPS | accuracy = acc | satellites = sats\nSpan: 0 s to 60 s\nAccuracy <= 3 m\nSatellites >= 8\nAccuracy <= 4.5 m\nSatellites >= 5\n";
    sweep(&s, 2, &|t| log_of(t).map_or(vec!["refused"], |l| answers(gps::make(&l, b"a", "a.csv", sheet, "gps.txt", ""))));
}

/// The rocket lands with 10 m/s. A log that ends in the air or at the touch, thinned or with a gap, does not make that slower than 9 m/s.
#[test]
fn a_damaged_rocket_log_does_not_make_the_landing_soft() {
    let d = folder();
    let rows = rocket(10);
    let ask = |rows: &[Vec<f64>], most: &str| {
        put(&d, &[("f.csv", &table(rows))]);
        let (code, said, j) = once(&d, &["descent"], &["f.csv", "--mass", "3 kg", "--max-landing", most]);
        let all = j["checks"].as_array().cloned().unwrap_or_default();
        let one = all.iter().find(|c| c["name"] == "Landing speed").and_then(|c| c["result"].as_str()).unwrap_or("no answer").to_string();
        (code, one, said)
    };
    let (code, one, said) = ask(&rows, "9 m/s");
    assert_eq!((code, one.as_str()), (Some(3), "FAIL"), "{said}");
    let (code, one, said) = ask(&rows, "12 m/s");
    assert_eq!((code, one.as_str()), (Some(0), "PASS"), "{said}");
    let mut copies: Vec<(String, Rows)> = [300usize, 380, 405, 416, 418, 425, 432, 440].iter().map(|k| (format!("the end cut after row {k}"), rows[..*k].to_vec())).collect();
    copies.push(("one row of 10 kept".into(), rows.iter().step_by(10).cloned().collect()));
    copies.push(("a gap from 38 s to 41 s".into(), [&rows[..380], &rows[410..]].concat()));
    for (what, rows) in copies {
        let (code, one, said) = ask(&rows, "9 m/s");
        assert!(one != "PASS" && code != Some(0), "{what}: {one}, exit code {code:?}: {said}");
    }
    std::fs::remove_dir_all(&d).ok();
}
