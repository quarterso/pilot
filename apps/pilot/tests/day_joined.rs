//! Limits that join conditions, and limits with a formula in place of a signal, in the limits.txt of a folder.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, limits, written};
use pilot::joined::{read, Line};
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};
use pilot::day_out;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(name: &str, log: &[u8], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-day-joined-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    std::fs::write(f.0.join(name), log).unwrap();
    day(&f.0, limits(text).unwrap()).unwrap()
}

type Column<'a> = (&'a str, &'a dyn Fn(f64) -> Option<f64>);

/// A table with ten rows a second from 0 to `to`. A column without a number at a time has a blank there.
fn table(to: u32, columns: &[Column]) -> String {
    let mut s = std::iter::once("time").chain(columns.iter().map(|c| c.0)).collect::<Vec<_>>().join(",") + "\n";
    for i in 0..=to * 10 {
        let t = f64::from(i) / 10.;
        s += &format!("{t:.1}");
        for c in columns {
            s += &(c.1)(t).map_or(",".to_string(), |v| format!(",{v:.4}"));
        }
        s += "\n";
    }
    s
}

fn on(table: &str, text: &str) -> Day {
    held("a.csv", table.as_bytes(), text)
}

/// The value and the answer of the only limit.
fn one(table: &str, text: &str) -> (Option<f64>, Answer) {
    let d = on(table, text);
    assert_eq!(d.verdicts.len(), 1, "{:?}", d.verdicts);
    (d.verdicts[0].value, d.verdicts[0].answer.clone())
}

fn open_because(a: &Answer, word: &str) {
    assert!(matches!(a, Answer::NotChecked(w) if w.contains(word)), "{word}: {a:?}");
}

fn near(v: Option<f64>, want: f64, by: f64) {
    assert!(v.is_some_and(|v| (v - want).abs() <= by), "{v:?} is not {want}");
}

/// 81 °C from 20 s to `end`, and 20 °C else.
fn hot(end: f64) -> impl Fn(f64) -> Option<f64> {
    move |t| Some(if t >= 20. && t <= end { 81. } else { 20. })
}

/// The times are worked out by hand: a run of samples 0.1 s apart lasts from its first one to the next one that is cool.
#[test]
fn a_breach_counts_when_all_of_it_lasts_longer_than_allowed() {
    let line = "Never: temp_degc > 80 °C and current_a > 1.2 A for 10 s";
    let strong = |_: f64| Some(2.0f64);
    // Both for 9.1 s, for 11.1 s, and the current only from 25 s on: 6.1 s of the 11.1 s.
    let (v, a) = one(&table(40, &[("temp_degc", &hot(29.)), ("current_a", &strong)]), line);
    assert_eq!(a, Answer::Held);
    near(v, 9.1, 0.01);
    let d = on(&table(40, &[("temp_degc", &hot(31.)), ("current_a", &strong)]), line);
    assert!(d.verdicts[0].answer == Answer::Crossed && d.verdicts[0].crossings.len() == 1 && d.verdicts[0].at == Some(20.), "{:?}", d.verdicts);
    near(d.verdicts[0].value, 11.1, 0.01);
    assert_eq!(d.exit(), 3);
    let (v, a) = one(&table(40, &[("temp_degc", &hot(31.)), ("current_a", &|t| Some(if t >= 25. { 2. } else { 1. }))]), line);
    assert_eq!(a, Answer::Held);
    near(v, 6.1, 0.01);
    // Just over: 10.1 s. Just under: 9.9 s.
    assert_eq!(one(&table(40, &[("temp_degc", &hot(30.)), ("current_a", &strong)]), line).1, Answer::Crossed);
    assert_eq!(one(&table(40, &[("temp_degc", &hot(29.8)), ("current_a", &strong)]), line).1, Answer::Held);
}

/// 50 A from 15 to 25 s, and 5 A else.
fn pull(t: f64) -> Option<f64> {
    Some(if (15. ..=25.).contains(&t) { 50. } else { 5. })
}

/// A cell that is written once a second and falls from 4 V to 3 V in 40 s: at 20 s it has 3.5 V.
fn cell(t: f64) -> Option<f64> {
    (t.fract() == 0.).then_some(4. - t / 40.)
}

const WEAK: &str = "Never: current_a > 40 A while cell_volt_v < 3.5 V";

#[test]
fn two_rates_are_laid_over_each_other() {
    // By hand: under 3.5 V from 20 s on, and 50 A until 25 s. That is 5 s.
    let t = table(40, &[("current_a", &pull), ("cell_volt_v", &cell)]);
    let d = on(&t, WEAK);
    assert_eq!(d.verdicts[0].answer, Answer::Crossed, "{:?}", d.verdicts);
    near(d.verdicts[0].value, 5., 0.15);
    near(d.verdicts[0].at, 20., 0.15);
    // A good cell, and a breach that is shorter than the time allowed.
    let good = table(40, &[("current_a", &pull), ("cell_volt_v", &|t| cell(t).map(|v| v + 0.4))]);
    assert_eq!(one(&good, WEAK), (Some(0.), Answer::Held));
    assert_eq!(one(&t, &format!("{WEAK} for 6 s")).1, Answer::Held);
    assert_eq!(one(&t, &format!("{WEAK} for 4 s")).1, Answer::Crossed);
    // The same said in words, and with brackets.
    assert_eq!(one(&t, "Never: current_a over 40 A while cell_volt_v is under 3.5 V").1, Answer::Crossed);
    assert_eq!(one(&t, "Never: (current_a > 40 A or current_a < 1 A) and (cell_volt_v < 3.5 V)").1, Answer::Crossed);
}

#[test]
fn a_hole_is_not_checked_only_where_it_can_hide_a_breach() {
    let holed = |t: f64| cell(t).filter(|_| t <= 18. || t >= 30.);
    let (_, a) = one(&table(40, &[("current_a", &pull), ("cell_volt_v", &holed)]), WEAK);
    open_because(&a, "cell_volt_v has a gap of 12.0 s starting at 18.0 s");
    // Never over 40 A: whatever the cell did, that was no breach.
    assert_eq!(one(&table(40, &[("current_a", &|_| Some(5.)), ("cell_volt_v", &holed)]), WEAK).1, Answer::Held);
    // A breach beside the hole stays one.
    let late = |t: f64| Some(if (15. ..=35.).contains(&t) { 50. } else { 5. });
    assert_eq!(one(&table(40, &[("current_a", &late), ("cell_volt_v", &holed)]), WEAK).1, Answer::Crossed);
    // One number is missing in a full column.
    let blank = |t: f64| if t == 20. { None } else { Some(3.9) };
    open_because(&one(&table(40, &[("current_a", &pull), ("cell_volt_v", &blank)]), WEAK).1, "cell_volt_v has no valid value");
    // A file that may be cut proves nothing about its end.
    let t = table(40, &[("current_a", &|_| Some(5.)), ("cell_volt_v", &cell)]);
    open_because(&one(t.trim_end(), WEAK).1, "no line end");
}

#[test]
fn a_formula_has_its_value_and_its_unit() {
    // By hand: 50 A at 15 s, where the cell has 4 - 15/40 = 3.625 V, are 181.25 W, the most of all.
    let t = table(40, &[("current_a", &pull), ("cell_volt_v", &cell)]);
    for (most, answer) in [("181.4 W", Answer::Held), ("181 W", Answer::Crossed), ("0.1814 kW", Answer::Held)] {
        let (v, a) = one(&t, &format!("current_a * cell_volt_v <= {most}"));
        near(v, 181.25, 1e-6);
        assert_eq!(a, answer, "{most}");
    }
    open_because(&one(&t, "current_a * cell_volt_v <= 181.25 W").1, "Too close to the limit to call at 15.0 s");
    // Never and its opposite are one limit.
    assert_eq!(one(&t, "Never: current_a * cell_volt_v > 181 W"), one(&t, "current_a * cell_volt_v <= 181 W"));
    // Amperes against volts, watts against a bare number, and a signal without a unit.
    open_because(&one(&t, "Never: current_a > cell_volt_v").1, "in A");
    open_because(&one(&t, "current_a * cell_volt_v <= 150").1, "without a unit");
    let bare = table(40, &[("load", &|_| Some(0.5)), ("other", &|_| Some(0.25))]);
    open_because(&one(&bare, "load + other <= 1").1, "no unit");
    assert_eq!(one(&bare, "load + other <= 1 no unit"), (Some(0.75), Answer::Held));
    assert_eq!(one(&bare, "load + other <= 0.7 no unit").1, Answer::Crossed);
    open_because(&one(&bare, "load + othr <= 1 no unit").1, "The log has no signal \"othr\"");
}

/// 10 A for 360 s are 1 Ah: 3600 A·s.
#[test]
fn what_looks_along_the_time() {
    let t = table(360, &[("current_a", &|_| Some(10.))]);
    let (v, a) = one(&t, "integral(current_a) <= 1001 mAh");
    assert_eq!(a, Answer::Held);
    near(v, 3600., 1e-6);
    assert_eq!(one(&t, "integral(current_a) <= 999 mAh").1, Answer::Crossed);
    // A ramp of 0.5 °C a second, in steps of 0.05 °C that are written to 0.01 °C: each slope is off by 0.1 °C/s at most.
    let ramp = table(60, &[("temp_degc", &|t| Some(20. + t / 2.))]);
    assert_eq!(one(&ramp, "deriv(temp_degc) <= 0.7 °C/s").1, Answer::Held);
    assert_eq!(one(&ramp, "deriv(temp_degc) <= 0.3 °C/s").1, Answer::Crossed);
}

#[test]
fn a_limit_with_while_is_about_that_time_only() {
    let t = table(40, &[("current_a", &pull), ("cell_volt_v", &cell)]);
    // After 25 s, under 3.375 V, there are 5 A.
    assert_eq!(one(&t, "current_a <= 20 A while cell_volt_v < 3.3 V").1, Answer::Held);
    assert_eq!(one(&t, "current_a <= 20 A while cell_volt_v < 3.6 V").1, Answer::Crossed);
    open_because(&one(&t, "current_a <= 20 A while cell_volt_v < 1 V").1, "never applied");
}

#[test]
fn a_line_is_read_or_refused_with_what_to_write() {
    for ordinary in ["Roll stays -30..30 deg", "Battery voltage >= 14 V [PWR-1]", "a*.ulg: Altitude max <= 120 m in Mission", "vehicle_attitude.q[0] <= 1 no unit", "Roll <= 30"] {
        assert_eq!(read(ordinary), Ok(Line::Ordinary), "{ordinary}");
    }
    for (bad, why) in [
        ("Never: Battery current > 40", "has no unit"),
        ("Never: (Roll > 3 deg", "bracket"),
        ("Never: Roll > 3 deg while Pitch > 3 deg while Altitude > 3 m", "once"),
        ("Never: 3 V > 2 V", "numbers only"),
        ("Never: Roll > 3 degs", "\"degs\" is not recognized"),
        ("Never: Roll > 3 deg and", "ends too soon"),
        ("Never: Roll > 3 deg and or Pitch > 3 deg", "missing"),
        ("Never: Roll", "comparison"),
        ("Never: -3 deg < Roll < 3 deg", "Write two of them"),
        ("Never: Battery current > 14,5 A", "comma"),
        ("Battery current over 40 A while Cell voltage under 3.5 V", "Never:"),
    ] {
        let w = written(bad);
        assert!(w.bad.len() == 1 && w.bad[0].1.contains(why), "{bad}: {w:?}");
    }
    let w = written("Never: Battery current > 40 A while cell voltage 2 < 3.5 V for 2 s in Mission [PWR-7]");
    assert!(w.bad.is_empty() && w.limits.all[0].requirement.as_deref() == Some("PWR-7") && w.limits.all[0].most == Some(2.), "{w:?}");
    assert_eq!(pilot::day::mode_and_time(&w.limits.all[0]), (Some("Mission".to_string()), Some(2.)));
    let Ok(Line::Rule(r, _)) = read(&w.limits.all[0].text) else { panic!("no rule") };
    assert_eq!(r.names, ["Battery current", "cell voltage 2"]);
}

/// A column that was held by its name before there were formulas still is.
#[test]
fn a_column_with_the_name_of_a_formula_is_that_column() {
    let t = table(40, &[("temp - motor", &|_| Some(3.))]);
    let d = on(&t, "temp - motor <= 5 no unit");
    let v = &d.verdicts[0];
    assert!(v.answer == Answer::Held && v.value == Some(3.) && !d.files[0].channels[v.channel.unwrap()].made, "{v:?}");
    let t = table(40, &[("a", &|_| Some(7.)), ("b", &|_| Some(3.))]);
    assert_eq!(one(&t, "a - b <= 5 no unit"), (Some(4.), Answer::Held));
}

/// 60 s with ten samples a second, in the air from 10 to 50 s, with two batteries of 4 cells: 30 A at 15 V, and 40 A at `second`.
fn two_packs(second: f32) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;float current_a;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "BAT1_N_CELLS", 4.);
    param(&mut v, "BAT2_N_CELLS", 4.);
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "battery_status");
    subscribe(&mut v, 1, 2, "battery_status");
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        for (id, volts, amps) in [(1, 15f32, 30f32), (2, second, 40.)] {
            data(&mut v, id, &[&stamp[..], &volts.to_le_bytes()[..], &amps.to_le_bytes()[..]].concat());
        }
    }
    v
}

#[test]
fn every_battery_has_its_own_answer() {
    let d = held("a.ulg", &two_packs(15.), "Battery voltage * Battery current <= 500 W\nBattery current + Battery current 2 <= 71 A\nNever: Battery current > 50 A while Cell voltage < 3.5 V\nNever: Battery current 2 > 20 A while Cell voltage 2 < 3.5 V");
    let got: Vec<(usize, &Answer)> = d.verdicts.iter().map(|v| (v.limit, &v.answer)).collect();
    // 450 W and 600 W, then 70 A for both together, then never over 50 A, whatever the cells had.
    assert_eq!(got[..5], [(0, &Answer::Held), (0, &Answer::Crossed), (1, &Answer::Held), (2, &Answer::Held), (2, &Answer::Held)]);
    near(d.verdicts[1].value, 600., 1e-3);
    near(d.verdicts[2].value, 70., 1e-3);
    assert_eq!(day_out::channel(&d, &d.verdicts[1]).unwrap().name, "Battery voltage * Battery current (battery 2)");
    // Over 20 A it was, and one weak cell of a pack at 3.75 V for each would not be seen.
    open_because(got[5].1, "only the pack");
}

/// Battery 2 gives 40 A at 13 V. The voltage without a number was that of battery 1, 15 V, and the line passed.
#[test]
fn a_name_without_a_number_beside_a_numbered_one_is_not_guessed() {
    let log = two_packs(13.);
    let answer = |line: &str| {
        let d = held("a.ulg", &log, line);
        assert_eq!(d.verdicts.len(), 1, "{line}: {:?}", d.verdicts);
        d.verdicts[0].answer.clone()
    };
    for (line, name) in [
        ("Never: Battery current 2 > 35 A while Battery voltage < 14 V", "Battery voltage"),
        ("Never: Battery current > 20 A while Battery voltage 2 < 14 V", "Battery current"),
        ("Battery voltage * Battery current 2 <= 700 W", "Battery voltage"),
    ] {
        open_because(&answer(line), &format!("The log has 2 batteries, and \"{name}\" does not say which one. Write a number behind each name, such as {name} 1 or {name} 2."));
    }
    // With the numbers that it asks for: 40 A at 13 V, and 30 A at 15 V.
    assert_eq!(answer("Never: Battery current 2 > 35 A while Battery voltage 2 < 14 V"), Answer::Crossed);
    assert_eq!(answer("Never: Battery current 1 > 20 A while Battery voltage 1 < 14 V"), Answer::Held);
    assert_eq!((answer("Battery voltage 1 >= 14 V"), answer("Battery voltage 2 >= 14 V")), (Answer::Held, Answer::Crossed));
    // Two of one kind: the one without a number is the first. 30 A and 40 A are 70 A.
    assert_eq!((answer("Battery current + Battery current 2 <= 71 A"), answer("Battery current + Battery current 2 <= 69 A")), (Answer::Held, Answer::Crossed));
}

/// 60 s with ten samples a second, in the air from 10 to 50 s. Three cells have 4.20 V and one has 4.30 V. The autopilot climbs to
/// `top` from 10 to 20 s and comes down from 40 to 50 s. It sets its height `reset` metres lower at 25 s, and its distance sensor
/// climbs to `sensor`.
fn high_cell(top: f64, reset: f64, sensor: Option<f64>) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;float[6] voltage_cell_v;uint8_t cell_count;", "vehicle_local_position:uint64_t timestamp;float x;float y;float z;float vx;float vy;float vz;uint8_t z_reset_counter;float delta_z;float dist_bottom;bool dist_bottom_valid;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    for (id, name) in [(0, "vehicle_land_detected"), (1, "battery_status"), (2, "vehicle_local_position")] {
        subscribe(&mut v, 0, id, name);
    }
    let floats = |x: &[f64]| x.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect::<Vec<u8>>();
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        let part = ((t - 10.) / 10.).clamp(0., 1.) * ((50. - t) / 10.).clamp(0., 1.);
        let (after, moves) = (reset != 0. && t >= 25., t / 1e3);
        let up = part * top + moves - if after { reset } else { 0. };
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        data(&mut v, 1, &[&stamp[..], &floats(&[16.9, 4.2, 4.2, 4.2, 4.3, 0., 0.])[..], &[4u8]].concat());
        data(&mut v, 2, &[&stamp[..], &floats(&[0., 0., -up, 1. + moves, 2., -1. - moves])[..], &[u8::from(after)], &floats(&[if after { reset } else { 0. }, sensor.map_or(0., |s| part * s)])[..], &[u8::from(sensor.is_some())]].concat());
    }
    v
}

/// The other readings of a height were held against the lowest cell only.
#[test]
fn the_highest_cell_goes_with_every_reading_of_the_height() {
    let answer = |log: &[u8], line: &str| {
        let d = held("a.ulg", log, line);
        assert_eq!(d.verdicts.len(), 1, "{line}: {:?}", d.verdicts);
        (d.verdicts[0].value, d.verdicts[0].answer.clone())
    };
    let line = "Never: Cell voltage > 4.25 V while Altitude > 10 m";
    // 5 m by the autopilot, and 15 m by the distance sensor.
    let log = high_cell(5., 0., Some(15.));
    open_because(&answer(&log, line).1, "With the distance sensor in place of Altitude the result would be FAIL");
    // No cell has 4.35 V, and without the sensor nothing speaks against the 5 m.
    assert_eq!(answer(&log, "Never: Cell voltage > 4.35 V while Altitude > 10 m").1, Answer::Held);
    assert_eq!(answer(&high_cell(5., 0., None), line).1, Answer::Held);
    // 15 m, and 14 m after the reset: over 10 m from 16.7 s to 42.7 s with it, and to 43.4 s without it. It fails both ways.
    let (v, a) = answer(&high_cell(15., 1., None), line);
    assert_eq!(a, Answer::Crossed);
    near(v, 26., 0.25);
}

/// Battery 1 has cells of 4.20 V and 4.30 V, and battery 2 of 3.20 V and 3.60 V, all the time.
#[test]
fn the_highest_cell_of_one_pack_goes_with_the_lowest_of_another() {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;float[2] voltage_cell_v;uint8_t cell_count;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "battery_status");
    subscribe(&mut v, 1, 2, "battery_status");
    for i in 0..=600u64 {
        let stamp = (i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(100..500).contains(&i))]].concat());
        for (id, volts) in [(1, [8.5f32, 4.2, 4.3]), (2, [6.8, 3.2, 3.6])] {
            data(&mut v, id, &[&stamp[..], &volts.map(f32::to_le_bytes).concat()[..], &[2u8]].concat());
        }
    }
    let answer = |line: &str| {
        let d = held("a.ulg", &v, line);
        assert_eq!(d.verdicts.len(), 1, "{line}: {:?}", d.verdicts);
        d.verdicts[0].answer.clone()
    };
    assert_eq!(answer("Never: Cell voltage 1 > 4.25 V while Cell voltage 2 < 3.3 V"), Answer::Crossed);
    assert_eq!(answer("Never: Cell voltage 1 < 4.25 V while Cell voltage 2 > 3.5 V"), Answer::Crossed);
    assert_eq!(answer("Never: Cell voltage 1 > 4.25 V while Cell voltage 2 < 3.1 V"), Answer::Held);
}

/// A rocket on a pad 100 m up, in metres: 1 s of push with 100 m/s², then a coast to 660.20 m, then 20 m/s down to the pad. The
/// highest sample is at 13.2 s: 100 + 50 + 100 * 10.2 - 4.9 * 10.2² = 660.204.
fn rocket(t: f64) -> f64 {
    match t {
        t if t < 2. => 100.,
        t if t <= 3. => 100. + 50. * (t - 2.).powi(2),
        t if t <= 13.2 => 150. + 100. * (t - 3.) - 4.9 * (t - 3.).powi(2),
        t => (660.204 - 20. * (t - 13.2)).max(100.),
    }
}

/// A table that goes up like a rocket gets the names of an altimeter. "alt_ft" was a signal that the log does not have.
#[test]
fn a_column_of_a_rocket_is_found_by_its_own_name() {
    // 660.204 m are 2166.02 ft.
    let feet = table(50, &[("alt_ft", &|t| Some(rocket(t) / 0.3048))]);
    let d = on(&feet, "alt_ft max <= 2170 ft\nalt_ft max <= 2160 ft\nalt_ft * 1 <= 2170 ft\nalt_ft * 1 <= 2160 ft\nalt_ft max <= 2170 no unit");
    assert!(["alt_ft", "height, m"].iter().all(|n| d.files[0].signals.iter().any(|s| s == n)), "it was taken for a rocket: {:?}", d.files[0].signals);
    let got: Vec<&Answer> = d.verdicts.iter().map(|v| &v.answer).collect();
    assert_eq!(got[..4], [&Answer::Held, &Answer::Crossed, &Answer::Held, &Answer::Crossed]);
    open_because(got[4], "The log has this signal in m");
    d.verdicts[..4].iter().for_each(|v| near(v.value, 660.204, 0.001));
    // Without a unit it is the number of the file. The speed upwards has a new name too: 100 m/s at the end of the push.
    let climb = |t: f64| Some(if !(2. ..41.2).contains(&t) { 0. } else if t <= 3. { 100. * (t - 2.) } else if t <= 13.2 { 100. - 9.8 * (t - 3.) } else { -20. });
    let bare = table(50, &[("alt", &|t| Some(rocket(t))), ("climb_m_s", &climb)]);
    let d = on(&bare, "alt max <= 661 no unit\nalt max <= 660 no unit\nclimb_m_s max <= 101 m/s\nclimb_m_s max <= 99 m/s\nalt max <= 661 m");
    let got: Vec<&Answer> = d.verdicts.iter().map(|v| &v.answer).collect();
    assert_eq!(got[..4], [&Answer::Held, &Answer::Crossed, &Answer::Held, &Answer::Crossed], "{:?}", d.files[0].signals);
    open_because(got[4], "The log gives no unit for this signal");
    near(d.verdicts[0].value, 660.204, 0.001);
    near(d.verdicts[2].value, 100., 0.001);
}

#[test]
fn the_page_the_words_and_the_json_say_it() {
    let t = table(40, &[("current_a", &pull), ("cell_volt_v", &cell)]);
    let mut d = on(&t, &format!("{WEAK}\ncurrent_a * cell_volt_v <= 190 W"));
    let words = day_out::words(&d);
    assert!(words.contains("Never current_a > 40 A while cell_volt_v < 3.5 V longest breach") && words.contains("Out of limits from 20.1 s"), "{words}");
    let j = day_out::json(&d);
    assert_eq!((j["limits"][0]["what"].as_str(), j["limits"][0]["unit"].as_str(), j["limits"][1]["unit"].as_str()), (Some("longest breach"), Some("s"), Some("W")));
    let html = quarter_report::page::page(&day_out::report(&d, ""));
    assert!(html.contains("longest breach") && html.contains("Limits checked"), "{html}");
    // The curves that Pilot made go with their limits.
    assert_eq!(d.files[0].channels.iter().filter(|c| c.made).count(), 2);
    d.hold(limits("current_a <= 60 A").unwrap());
    assert!(d.files[0].channels.iter().all(|c| !c.made) && d.numbers[0].len() == d.files[0].channels.len() && d.verdicts[0].answer == Answer::Held);
}

/// 1 A and 2 A in turn, and 100 A where `strong` says so.
fn amps(strong: impl Fn(f64) -> bool) -> impl Fn(f64) -> Option<f64> {
    move |t| Some(if strong(t) { 100. } else { 1. + (t * 10.).round() % 2. })
}

/// 3.0 V and 3.1 V in turn, and a blank where `blank` says so.
fn volts(blank: impl Fn(f64) -> bool) -> impl Fn(f64) -> Option<f64> {
    move |t| (!blank(t)).then(|| 3. + ((t * 10.).round() % 2.) / 10.)
}

const COLD: &str = "Never: current_a > 40 A while voltage_v < 3.5 V";

/// Found by a review of this code: blanks before the first number were read as a signal that begins a little late, and passed.
#[test]
fn a_blank_head_or_tail_is_not_checked_when_the_rest_is_so() {
    let run = |strong: fn(f64) -> bool, blank: fn(f64) -> bool, line: &str| one(&table(20, &[("current_a", &amps(strong)), ("voltage_v", &volts(blank))]), line).1;
    open_because(&run(|t| t < 4., |t| t < 4., COLD), "voltage_v has a gap of 4.0 s starting at 0.0 s");
    open_because(&run(|t| t < 4., |t| t < 4., "current_a <= 40 A while voltage_v < 3.5 V"), "voltage_v has a gap of 4.0 s");
    open_because(&run(|t| t > 16., |t| t > 16., COLD), "voltage_v has a gap of 4.0 s starting at 16.0 s");
    // Less than a second at the end, and still more than five samples.
    open_because(&run(|t| t > 19.25, |t| t > 19.25, COLD), "voltage_v has a gap of 0.8 s starting at 19.2 s");
    // Without a strong current nothing depends on the voltage. And some samples late is how every log begins.
    assert_eq!(run(|_| false, |t| t < 4., COLD), Answer::Held);
    assert_eq!(run(|t| t < 0.35, |t| t < 0.35, COLD), Answer::Held);
    // A signal alone may begin up to five seconds late, as in an ordinary limit.
    assert_eq!(run(|_| false, |t| t < 4., "Never: voltage_v * 1 > 3.5 V"), Answer::Held);
    // What was seen stays seen.
    assert_eq!(run(|t| t < 6., |t| t < 4., COLD), Answer::Crossed);
}

/// A cell with NaN in it is a sample that nobody can read, and no late start.
#[test]
fn a_head_of_nan_is_lost() {
    let t = table(20, &[("current_a", &amps(|t| t < 4.)), ("voltage_v", &|t| if t < 4. { Some(-1.) } else { volts(|_| false)(t) })]).replace(",-1.0000\n", ",nan\n");
    assert_eq!(t.matches("nan").count(), 40);
    open_because(&one(&t, COLD).1, "voltage_v has no valid value at 0.0 s");
    open_because(&one(&t, "Never: voltage_v * 1 > 3.5 V").1, "voltage_v has no valid value at 0.0 s");
}

/// 60 s, in the air from 10 to 50 s, with 30 A. The autopilot trusts its ground speed from 5 s on.
fn found_late() -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", "battery_status:uint64_t timestamp;float voltage_v;float current_a;", "vehicle_local_position:uint64_t timestamp;float vx;float vy;bool v_xy_valid;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    for (id, name) in [(0, "vehicle_land_detected"), (1, "battery_status"), (2, "vehicle_local_position")] {
        subscribe(&mut v, 0, id, name);
    }
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        data(&mut v, 1, &[&stamp[..], &15f32.to_le_bytes()[..], &30f32.to_le_bytes()[..]].concat());
        data(&mut v, 2, &[&stamp[..], &(5. + (i % 7) as f32 / 100.).to_le_bytes()[..], &0f32.to_le_bytes()[..], &[u8::from(t >= 5.)]].concat());
    }
    v
}

/// What the vehicle did not trust yet, on the ground, is no loss for a limit on one signal, and so it is none here.
#[test]
fn a_speed_that_is_trusted_late_is_ignored_on_the_ground() {
    let answer = |line: &str| held("a.ulg", &found_late(), &format!("over the whole log\n{line}")).verdicts[0].answer.clone();
    assert_eq!(answer("Ground speed max <= 20 m/s"), Answer::Held);
    assert_eq!(answer("Ground speed * 1 <= 20 m/s"), Answer::Held);
    assert_eq!(answer("Ground speed * 1 <= 4 m/s"), Answer::Crossed);
    // But with 30 A in those seconds, the speed is what the answer depends on.
    open_because(&answer("Never: Ground speed < 1 m/s while Battery current > 20 A"), "Ground speed has a gap of 5.0 s starting at 0.0 s");
}

/// The power is not known while the current is missing, although the voltage, with one sample a second, has none missing.
#[test]
fn nothing_is_worked_out_along_the_time_across_a_hole() {
    let line = "lowpass(current_a * cell_volt_v, 1 s) <= 100 W";
    let run = |hole: bool| one(&table(16, &[("current_a", &move |t| amps(|_| false)(t).filter(|_| !(hole && t > 10.05 && t < 14.45))), ("cell_volt_v", &|t| (t.fract() == 0.).then_some(3.7 + t / 100.))]), line).1;
    open_because(&run(true), "current_a has a gap of 4.5 s starting at 10.0 s");
    assert_eq!(run(false), Answer::Held);
    // One sample is missing: the sum has no value from there on, and the reason is that sample.
    let t = table(16, &[("current_a", &|t| if t == 12. { None } else { Some(10.) })]);
    open_because(&one(&t, "integral(current_a) <= 1 Ah").1, "current_a has no valid value at 12.0 s");
    assert_eq!(one(&t, "integral(current_a) <= 0.01 Ah").1, Answer::Crossed);
}

/// One sample a second: `top` at 11 s, and `low` else.
fn spike(top: f64, low: f64) -> impl Fn(f64) -> Option<f64> {
    move |t| (t.fract() == 0.).then_some(if t == 11. { top } else { low + t % 2. })
}

/// Found by a review of this code: the straight line to the next sample made a breach shorter as soon as a faster signal was in the
/// same limit.
#[test]
fn a_faster_signal_makes_no_breach_shorter() {
    let fast = |t: f64| Some(3.2 + ((t * 10.).round() % 3.) / 10.);
    let t = table(20, &[("current_a", &spike(50., 10.)), ("voltage_v", &fast)]);
    for (allowed, answer) in [("0.8 s", Answer::Crossed), ("1 s", Answer::Held), ("1.5 s", Answer::Held)] {
        for line in ["Never: current_a > 40 A", "Never: current_a > 40 A while voltage_v < 20 V", "current_a <= 40 A while voltage_v < 20 V"] {
            assert_eq!(one(&t, &format!("{line} for {allowed}")).1, answer, "{line} for {allowed}");
        }
    }
    let d = on(&t, "Never: current_a > 40 A while voltage_v < 20 V for 0.8 s");
    assert_eq!(d.verdicts[0].at, Some(11.));
    near(d.verdicts[0].value, 1., 1e-6);
    // Up and down on a straight line this is over 5 A for 2 s. In a limit on the signal alone it is 1 s, from sample to sample.
    let high = table(20, &[("current_a", &spike(1000., 1.)), ("voltage_v", &fast)]);
    for line in ["Never: current_a > 5 A for 1.5 s", "Never: current_a > 5 A while voltage_v < 20 V for 1.5 s"] {
        assert_eq!(one(&high, line).1, Answer::Held, "{line}");
    }
    // The other half is only so when the current is low again: no breach, with or without some seconds allowed.
    let after = table(20, &[("current_a", &spike(50., 10.)), ("voltage_v", &|t| Some(if (11.4..11.95).contains(&t) { 3. } else { 4. }))]);
    for end in ["", " for 0.4 s"] {
        assert_eq!(one(&after, &format!("{COLD}{end}")).1, Answer::Held, "{end}");
    }
    // A product of a slow and a fast signal: nobody knows whether it was high for 0.2 s or for a whole second.
    open_because(&one(&t, "Never: current_a * voltage_v > 158 W for 0.8 s").1, "samples at different times");
    assert_eq!(one(&t, "Never: current_a * voltage_v > 158 W for 1.5 s").1, Answer::Held);
    assert_eq!(one(&t, "Never: current_a * voltage_v > 158 W").1, Answer::Crossed);
}

/// Found by a review of this code: a radian was a plain number, so 5, meant in degrees, passed at 29 degrees.
#[test]
fn a_bare_number_beside_radians_is_not_checked() {
    let roll = |t: f64| 0.6 + ((t * 10.).round() % 2.) / 100.;
    let t = table(20, &[("roll_rad", &|t| Some(roll(t))), ("roll_cmd_rad", &|t| Some(roll(t) - 0.5))]);
    let answer = |line: &str| one(&t, &format!("over the whole log\n{line}")).1;
    for line in ["Never: abs(roll_rad - roll_cmd_rad) > 5", "abs(roll_rad - roll_cmd_rad) <= 5", "Never: roll_rad * 1 > 30", "Never: roll_rad - roll_cmd_rad > 5 no unit", "Never: max(roll_rad, 5) > 6 rad", "Never: roll_rad > 0.1 rad and roll_rad + 1 > 30 rad"] {
        open_because(&answer(line), "Write rad behind the number");
    }
    for (line, want) in [
        ("Never: abs(roll_rad - roll_cmd_rad) > 0.4 rad", Answer::Crossed),
        ("abs(roll_rad - roll_cmd_rad) <= 0.6 rad", Answer::Held),
        ("Never: deg(abs(roll_rad - roll_cmd_rad)) > 5 deg", Answer::Crossed),
        ("deg(abs(roll_rad - roll_cmd_rad)) <= 30 deg", Answer::Held),
        // 0 is 0 in every unit, and pi is a number of radians.
        ("Never: roll_rad - roll_cmd_rad < 0", Answer::Held),
        ("abs(roll_rad - roll_cmd_rad) <= pi", Answer::Held),
        ("sin(roll_rad) <= 0.7", Answer::Held),
    ] {
        assert_eq!(answer(line), want, "{line}");
    }
}

/// The speed is above 1 m/s from 5 to 15 s. The gap is 100 m then, and `ground` else. It is not called a height: a height that goes up
/// by 80 m at once is taken for that of a rocket and gets the name "height, m".
fn climb(ground: f64) -> String {
    let up = |t: f64| (5. ..=15.).contains(&t);
    table(20, &[("gap_m", &|t| Some(if up(t) { 100. } else { ground } + (t * 10.).round() % 2.)), ("speed_mps", &|t| Some(if up(t) { 5. } else { 0. } + ((t * 10.).round() % 2.) / 10.))])
}

#[test]
fn max_and_min_may_stand_where_every_sample_is_checked() {
    let answer = |ground: f64, line: &str| one(&climb(ground), &format!("over the whole log\n{line}")).1;
    for (line, high, low) in [
        // 130 m only at a speed of 0.
        ("gap_m max <= 120 m while speed_mps > 1 m/s", Answer::Held, Answer::Held),
        ("gap_m max <= 90 m while speed_mps > 1 m/s", Answer::Crossed, Answer::Crossed),
        ("Never: gap_m max > 120 m", Answer::Crossed, Answer::Held),
        ("Never: gap_m highest over 120 m", Answer::Crossed, Answer::Held),
        ("Never: gap_m min < 50 m while speed_mps < 1 m/s", Answer::Held, Answer::Crossed),
        ("gap_m max <= 120 m and speed_mps max <= 6 m/s", Answer::Crossed, Answer::Held),
    ] {
        assert_eq!((answer(130., line), answer(20., line)), (high, low), "{line}");
        // The same without the word.
        let bare = line.replace(" max", "").replace(" min", "").replace(" highest", "");
        assert_eq!(answer(130., line), answer(130., &bare), "{line}");
    }
    assert!(matches!(read("Altitude max <= 120 m while Ground speed > 1 m/s"), Ok(Line::Rule(..))));
    assert!(matches!(read("Never: Altitude max > 120 m"), Ok(Line::Signal(l)) if l.of == "Altitude" && l.most == Some(120.)));
    // Where the word would ask for something else than every sample, it is refused with what to do.
    for bad in ["Never: Altitude max < 10 m", "Never: Altitude > 10 m while Roll max > 3 deg", "Never: Battery voltage mean < 14 V", "Altitude max <= 120 m or Roll max <= 3 deg", "Never: Altitude max > 120 m and Roll max > 3 deg", "Altitude min <= 10 m while Roll > 3 deg"] {
        let w = written(bad);
        assert!(w.bad.len() == 1 && w.bad[0].1.contains("Leave the word out"), "{bad}: {w:?}");
    }
}

/// Found by a review of this code: `Never: Climb rate < 0` was read, and then no flight was checked for want of a unit.
#[test]
fn a_zero_needs_no_unit() {
    let climbs = |low: f64| table(20, &[("climb_mps", &move |t| Some(if t == 8. { low } else { 1. + ((t * 10.).round() % 3.) / 10. }))]);
    let all = |line: &str| format!("over the whole log\n{line}");
    for line in ["Never: climb_mps < 0", "Never: 0 > climb_mps", "Never: climb_mps < 0 m/s"] {
        let d = on(&climbs(-0.5), &all(line));
        let v = &day_out::verdicts(&d)[0];
        assert_eq!((d.verdicts[0].answer.clone(), d.verdicts[0].value, v.unit.as_str()), (Answer::Crossed, Some(-0.5), "m/s"), "{line}");
        assert!(v.found.ends_with("m/s"), "{line}: {}", v.found);
        assert_eq!(day_out::lines(&d, 0, d.verdicts[0].channel.unwrap()), [0.], "{line}");
        assert_eq!(one(&climbs(0.5), &all(line)), (Some(0.5), Answer::Held), "{line}");
    }
    // Another number still needs its unit, and "no unit" still says that the signal has none.
    assert!(written("Never: climb_mps < 1").bad[0].1.contains("has no unit"));
    open_because(&one(&climbs(0.5), &all("Never: climb_mps < 0 no unit")).1, "in m/s");
}

/// A formula of two signals was read as one signal that begins a little late, and passed without the one that was missing.
#[test]
fn two_signals_of_which_one_begins_late_are_not_checked() {
    let run = |blank: fn(f64) -> bool, line: &str| one(&table(20, &[("current_a", &amps(|_| false)), ("voltage_v", &volts(blank)), ("floor_volt_v", &|_| Some(2.5))]), line).1;
    for line in ["current_a * voltage_v <= 1000 W", "Never: voltage_v < floor_volt_v", "min(voltage_v, floor_volt_v) >= 1 V", "lowpass(current_a * voltage_v, 1 s) <= 1000 W", "if(current_a > 0.5 A, voltage_v, 3 V) >= 1 V"] {
        open_because(&run(|t| t < 4., line), "voltage_v has a gap of 4.0 s starting at 0.0 s");
        open_because(&run(|t| t > 16., line), "voltage_v has a gap of 4.0 s starting at 16.0 s");
        // Some samples late is how every log begins.
        assert_eq!(run(|t| t < 0.35, line), Answer::Held, "{line}");
    }
    // A signal and a number are still one signal, as in an ordinary limit.
    assert_eq!(run(|t| t < 4., "voltage_v * 2 <= 100 V"), Answer::Held);
}

/// 60 s of a PX4 log, in the air from 10 to 50 s, 10 m to 12 m above the origin of its estimate, which is 500 m above the sea. The
/// GPS has 1 m more.
fn two_altitudes(known: bool) -> Vec<u8> {
    let mut v = header(0);
    for f in ["vehicle_local_position:uint64_t timestamp;float z;float ref_alt;bool z_valid;bool z_global;", "vehicle_global_position:uint64_t timestamp;float alt;", "vehicle_land_detected:uint64_t timestamp;bool landed;"] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    subscribe(&mut v, 0, 0, "vehicle_local_position");
    subscribe(&mut v, 0, 1, "vehicle_global_position");
    subscribe(&mut v, 0, 2, "vehicle_land_detected");
    for i in 0..=600u64 {
        let stamp = (i * 100_000).to_le_bytes();
        let up = 10. + (i % 9) as f32 / 4.;
        data(&mut v, 0, &[&stamp[..], &(-up).to_le_bytes()[..], &500f32.to_le_bytes()[..], &[1, u8::from(known)]].concat());
        data(&mut v, 1, &[&stamp[..], &(501. + up).to_le_bytes()[..]].concat());
        data(&mut v, 2, &[&stamp[..], &[u8::from(!(100..500).contains(&i))]].concat());
    }
    v
}

/// The altitude above the sea less the height above the origin is about 501 m, whatever the vehicle does: a limit of 600 m on it was
/// a PASS that said nothing.
#[test]
fn altitudes_from_different_places_are_joined_only_when_the_limit_converts_them() {
    let on = |known: bool, line: &str| { let d = held("a.ulg", &two_altitudes(known), &format!("over the whole log\n{line}")); (d.verdicts[0].value, d.verdicts[0].answer.clone()) };
    for line in [
        "abs(vehicle_global_position.alt + vehicle_local_position.z) <= 600 no unit",
        "vehicle_global_position.alt + vehicle_local_position.z <= 600 no unit",
        "Never: vehicle_global_position.alt < 1 no unit - vehicle_local_position.z",
    ] {
        open_because(&on(true, line).1, "vehicle_global_position.alt is measured above sea level");
    }
    // By hand: 500 + 12 = 512 m at the highest, and the GPS is 1 m above it at every sample.
    let (v, a) = on(true, "vehicle_local_position.ref_alt - vehicle_local_position.z <= 512.5 no unit");
    near(v, 512., 1e-3);
    assert_eq!(a, Answer::Held);
    assert_eq!(on(true, "vehicle_local_position.ref_alt - vehicle_local_position.z <= 511 no unit").1, Answer::Crossed);
    let apart = "abs(vehicle_global_position.alt - (vehicle_local_position.ref_alt - vehicle_local_position.z))";
    let (v, a) = on(true, &format!("{apart} <= 1.5 no unit"));
    near(v, 1., 1e-3);
    assert_eq!(a, Answer::Held);
    assert_eq!(on(true, &format!("{apart} <= 0.5 no unit")).1, Answer::Crossed);
    // A reference that the autopilot does not trust converts nothing.
    assert!(matches!(on(false, &format!("{apart} <= 1.5 no unit")).1, Answer::NotChecked(_)));
    // Two altitudes with a number each are two limits, and stay as they were.
    assert_eq!(on(true, "Never: vehicle_global_position.alt > 400 no unit and vehicle_local_position.z < -20 no unit").1, Answer::Held);
}

/// The names of a table can say it too, and so can the condition behind "while".
#[test]
fn the_columns_of_a_table_have_their_places() {
    let one = |t: &str, line: &str| one(t, &format!("over the whole log\n{line}"));
    let t = table(20, &[("alt_msl_m", &|t| Some(500. + t % 3.)), ("height_agl_m", &|t| Some(10. + t % 2.)), ("target_agl_m", &|t| Some(11. + t % 2.)), ("current_a", &|t| Some(5. + t % 2.))]);
    open_because(&one(&t, "alt_msl_m - height_agl_m <= 600 m").1, "alt_msl_m is measured above sea level, and height_agl_m above the ground");
    open_because(&one(&t, "current_a <= 20 A while alt_msl_m > height_agl_m").1, "does not convert");
    assert_eq!(one(&t, "abs(height_agl_m - target_agl_m) <= 2 m").1, Answer::Held);
}
