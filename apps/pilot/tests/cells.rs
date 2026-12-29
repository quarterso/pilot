//! One weak cell. A flight review of 24 December 2026 got PASS at 3.60 V, the mean of six cells, while cell 4 fell to 3.383 V.

use std::path::PathBuf;

use pilot::dataflash::write::{fmt, message};
use pilot::day::{Answer, Day, day, limits};
use pilot::flight::Flight;
use pilot::ulog::write::{data, header, info_str, msg, param, subscribe};
use pilot::{day_out, log};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(name: &str, log: Vec<u8>, text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-cells-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    std::fs::write(f.0.join(name), log).unwrap();
    day(&f.0, limits(text).unwrap()).unwrap()
}

/// A PX4 log of 60 s with ten samples a second, in the air from 10 to 50 s. `cells` gives six voltages; without it the log has
/// only the pack. `volts` is the pack and `count` the number of cells that the log names.
fn px4(volts: fn(f64) -> f32, count: u8, cells: Option<fn(f64) -> [f32; 6]>) -> Vec<u8> {
    let mut v = header(0);
    let pack = if cells.is_some() { "battery_status:uint64_t timestamp;float voltage_v;float[6] voltage_cell_v;uint8_t cell_count;" } else { "battery_status:uint64_t timestamp;float voltage_v;uint8_t cell_count;" };
    for f in ["vehicle_land_detected:uint64_t timestamp;bool landed;", pack] {
        msg(&mut v, b'F', f.as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    param(&mut v, "BAT1_V_EMPTY", 3.5);
    subscribe(&mut v, 0, 0, "vehicle_land_detected");
    subscribe(&mut v, 0, 1, "battery_status");
    for i in 0..=600u64 {
        let t = i as f64 / 10.;
        let stamp = (i * 100_000).to_le_bytes();
        data(&mut v, 0, &[&stamp[..], &[u8::from(!(10. ..50.).contains(&t))]].concat());
        let mut b = stamp.to_vec();
        b.extend(volts(t).to_le_bytes());
        for x in cells.map(|c| c(t).to_vec()).unwrap_or_default() {
            b.extend(x.to_le_bytes());
        }
        b.push(count);
        data(&mut v, 1, &b);
    }
    v
}

/// Four cells and two that are not connected. Cell 4 falls to 3.4 V from 30 to 32 s, cell 2 stays at 3.8 V. The mean of the pack
/// is then (3.7 + 3.8 + 3.7 + 3.4) / 4 = 3.65 V.
fn weak(t: f64) -> [f32; 6] {
    [3.7, 3.8, 3.7, if (30. ..32.).contains(&t) { 3.4 } else { 3.7 }, 0., 0.]
}

fn pack(t: f64) -> f32 {
    weak(t).iter().sum()
}

#[track_caller]
fn open_because(d: &Day, word: &str) {
    assert!(matches!(&d.verdicts[0].answer, Answer::NotChecked(w) if w.contains(word)), "{word}: {:?}", d.verdicts);
}

#[test]
fn the_weakest_cell_is_judged_and_named() {
    let d = held("a.ulg", px4(pack, 4, Some(weak)), "Cell voltage min >= 3.5 V");
    let v = &d.verdicts[0];
    assert!(v.answer == Answer::Crossed && (v.value.unwrap() - 3.4).abs() < 1e-6 && v.at == Some(30.), "{v:?}");
    assert_eq!((d.exit(), v.crossings.len()), (3, 1));
    let words = day_out::words(&d);
    assert!(words.contains("[FAIL]") && words.contains("cell 4 (battery_status.voltage_cell_v[3])"), "{words}");
    let j = day_out::json(&d);
    assert_eq!(j["limits"][0]["cell"], "the lowest cell is cell 4 (battery_status.voltage_cell_v[3])");
    // The weak time is 2 s long.
    assert_eq!(held("a.ulg", px4(pack, 4, Some(weak)), "Cell voltage min >= 3.5 V for 3 s").verdicts[0].answer, Answer::Held);
    assert_eq!(held("a.ulg", px4(pack, 4, Some(weak)), "Cell voltage min >= 3.5 V for 1 s").verdicts[0].answer, Answer::Crossed);
    // A limit that every cell keeps passes, and says which cell came nearest to it.
    let d = held("a.ulg", px4(pack, 4, Some(weak)), "Cell voltage min >= 3.3 V");
    assert_eq!((&d.verdicts[0].answer, d.exit()), (&Answer::Held, 0));
    assert!(day_out::words(&d).contains("the lowest cell is cell 4"), "{}", day_out::words(&d));
}

#[test]
fn an_upper_limit_is_for_the_highest_cell() {
    let d = held("a.ulg", px4(pack, 4, Some(weak)), "Cell voltage max <= 3.75 V\nCell voltage 3.3..3.85 V\nCell voltage 3.5..3.75 V");
    assert!(d.verdicts[0].answer == Answer::Crossed && (d.verdicts[0].value.unwrap() - 3.8).abs() < 1e-6, "{:?}", d.verdicts[0]);
    assert!(day_out::words(&d).contains("the highest cell is cell 2 (battery_status.voltage_cell_v[1])"), "{}", day_out::words(&d));
    assert_eq!(d.verdicts[1].answer, Answer::Held);
    // Both ends are crossed: by cell 2 all the time, by cell 4 once and further.
    assert!(d.verdicts[2].answer == Answer::Crossed && (d.verdicts[2].value.unwrap() - 3.4).abs() < 1e-6 && d.verdicts[2].crossings.len() == 2, "{:?}", d.verdicts[2]);
}

#[test]
fn only_the_pack_never_passes_a_cell() {
    let d = held("a.ulg", px4(pack, 4, None), "Cell voltage min >= 3.5 V");
    open_because(&d, "The log has only the pack: one weak cell cannot be seen.");
    // The mean at the worst moment is still shown: 14.6 V for four cells.
    assert!((d.verdicts[0].value.unwrap() - 3.65).abs() < 1e-5 && d.exit() == 5, "{:?}", d.verdicts);
    open_because(&held("a.ulg", px4(pack, 4, None), "Cell voltage min >= 3.7 V for 10 s"), "The log has only the pack");
    // When even the mean is under the limit, some cell is too.
    assert_eq!(held("a.ulg", px4(pack, 4, None), "Cell voltage min >= 3.7 V").verdicts[0].answer, Answer::Crossed);
    // The pack itself has an answer as before.
    assert_eq!(held("a.ulg", px4(pack, 4, None), "Battery voltage min >= 14 V").verdicts[0].answer, Answer::Held);
    // Cells that are there and always 0 are no cells.
    open_because(&held("a.ulg", px4(pack, 4, Some(|_| [0.; 6])), "Cell voltage min >= 3.5 V"), "The log has only the pack");
}

#[test]
fn a_cell_that_is_missing_is_no_pass() {
    // Cell 3 has no voltage from 30 to 33 s: 30 samples of 0.1 s.
    let hole = |t: f64| [3.7f32, 3.7, if (30. ..33.).contains(&t) { 0. } else { 3.7 }, 3.7, 0., 0.];
    open_because(&held("a.ulg", px4(pack, 4, Some(hole)), "Cell voltage min >= 3.5 V"), "Cell 3 (battery_status.voltage_cell_v[2]) has no voltage for 3.0 s");
    // Five cells by the log's own word, and a voltage for four of them.
    open_because(&held("a.ulg", px4(pack, 5, Some(weak)), "Cell voltage min >= 3.3 V"), "The log has the voltage of only 4 of the 5 cells: one weak cell cannot be seen.");
    // What was seen beyond the limit stays a fail.
    assert_eq!(held("a.ulg", px4(pack, 5, Some(weak)), "Cell voltage min >= 3.5 V").verdicts[0].answer, Answer::Crossed);
}

/// BCL has the cells in millivolts, and 0 for one that is not there. V3 falls to 3.383 V from 30 to 34 s, in the air.
fn ardupilot(volt: f32) -> Vec<u8> {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 4, 3 + 8 + 1, "EV", "QB", "TimeUS,Id");
    fmt(&mut v, 13, 3 + 8 + 1 + 4, "BAT", "QBf", "TimeUS,Instance,Volt");
    fmt(&mut v, 14, 3 + 8 + 1 + 4 + 8, "BCL", "QBfHHHH", "TimeUS,Instance,Volt,V1,V2,V3,V4");
    for i in 0..=600u64 {
        let stamp = (1_000_000 + i * 100_000).to_le_bytes();
        if i == 100 || i == 500 {
            message(&mut v, 4, &[&stamp[..], &[if i == 100 { 28 } else { 18 }]].concat());
        }
        message(&mut v, 13, &[&stamp[..], &[0], &volt.to_le_bytes()[..]].concat());
        let low: u16 = if (300..340).contains(&i) { 3383 } else { 3700 };
        let cells: Vec<u8> = [3700u16, 3701, low, 0].iter().flat_map(|x| x.to_le_bytes()).collect();
        message(&mut v, 14, &[&stamp[..], &[0], &volt.to_le_bytes()[..], &cells[..]].concat());
    }
    v
}

#[test]
fn the_cells_of_ardupilot_are_millivolts() {
    let d = held("a.bin", ardupilot(11.1), "Cell voltage min >= 3.5 V");
    assert!(d.verdicts[0].answer == Answer::Crossed && (d.verdicts[0].value.unwrap() - 3.383).abs() < 1e-9, "{:?}", d.verdicts);
    assert!(day_out::words(&d).contains("cell 3 (BCL.V3)"), "{}", day_out::words(&d));
    assert_eq!(held("a.bin", ardupilot(11.1), "Cell voltage min >= 3.3 V").verdicts[0].answer, Answer::Held);
    // 22.2 V cannot be three cells of 3.7 V: the log does not have them all.
    open_because(&held("a.bin", ardupilot(22.2), "Cell voltage min >= 3.3 V"), "the log does not have every cell");
}

/// `cells` in millivolts at sample i of 601, ten a second, in the air from sample 100 to 500. The pack has `volt`.
fn twelve(volt: f32, cells: fn(u64) -> [u16; 12]) -> Vec<u8> {
    let mut v = vec![];
    fmt(&mut v, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut v, 4, 3 + 8 + 1, "EV", "QB", "TimeUS,Id");
    fmt(&mut v, 13, 3 + 8 + 1 + 4, "BAT", "QBf", "TimeUS,Instance,Volt");
    fmt(&mut v, 14, 3 + 8 + 1 + 4 + 24, "BCL", "QBfHHHHHHHHHHHH", "TimeUS,Instance,Volt,V1,V2,V3,V4,V5,V6,V7,V8,V9,V10,V11,V12");
    for i in 0..=600u64 {
        let stamp = (1_000_000 + i * 100_000).to_le_bytes();
        if i == 100 || i == 500 {
            message(&mut v, 4, &[&stamp[..], &[if i == 100 { 28 } else { 18 }]].concat());
        }
        message(&mut v, 13, &[&stamp[..], &[0], &volt.to_le_bytes()[..]].concat());
        let each: Vec<u8> = cells(i).iter().flat_map(|x| x.to_le_bytes()).collect();
        message(&mut v, 14, &[&stamp[..], &[0], &volt.to_le_bytes()[..], &each[..]].concat());
    }
    v
}

#[test]
fn one_cell_of_twelve_that_is_not_in_the_log_is_no_pass() {
    // 12 * 3.7 V = 44.4 V. The log does not say how many cells there are. With eleven of them it has 40.7 V, over nine tenths.
    let all = |_: u64| [3700u16; 12];
    assert_eq!(held("a.bin", twelve(44.4, all), "Cell voltage min >= 3.5 V").verdicts[0].answer, Answer::Held);
    // 44.4 V alone would be guessed as eleven cells of up to 4.25 V.
    let f = Flight::new(log::read_bytes(&twelve(44.4, all), None).unwrap());
    assert!(f.facts.iter().any(|x| x.name == "Battery" && x.value.ends_with(", 12 cells, lowest cell 3.70 V (cell 1)")), "{:?}", f.facts.iter().map(|x| &x.value).collect::<Vec<_>>());
    let eleven = |_: u64| {
        let mut c = [3700u16; 12];
        c[6] = 0;
        c
    };
    open_because(&held("a.bin", twelve(44.4, eleven), "Cell voltage min >= 3.5 V"), "the log does not have every cell");
    assert_eq!(held("a.bin", twelve(44.4, eleven), "Cell voltage min >= 3.8 V").verdicts[0].answer, Answer::Crossed);
}

/// ArduPilot adds 1 mV to each cell that it writes, so 1 mV is a cell without a voltage.
#[test]
fn one_millivolt_is_no_cell() {
    // Six cells of 3.7 V, 22.2 V, and six places that nothing is connected to.
    let six = |_: u64| [3701u16, 3701, 3701, 3701, 3701, 3701, 1, 1, 1, 1, 1, 1];
    assert_eq!(held("a.bin", twelve(22.2, six), "Cell voltage min >= 3.5 V").verdicts[0].answer, Answer::Held);
    // Cell 2 is lost from 30 to 33 s: no value of it was seen under the limit, and no pass.
    let hole = |i: u64| [3701u16, if (300..330).contains(&i) { 1 } else { 3701 }, 3701, 3701, 3701, 3701, 1, 1, 1, 1, 1, 1];
    open_because(&held("a.bin", twelve(22.2, hole), "Cell voltage min >= 3.5 V"), "Cell 2 (BCL.V2) has no voltage for 3.0 s");
}

/// The findings of a single flight: the mean never goes under 3.5 V, and cell 4 does for 5 s.
#[test]
fn the_findings_name_the_weak_cell() {
    let long = |t: f64| [3.7f32, 3.7, 3.7, if (30. ..35.).contains(&t) { 3.4 } else { 3.7 }, 0., 0.];
    let f = Flight::new(log::read_bytes(&px4(|_| 14.8, 4, Some(long)), None).unwrap());
    let low = f.looks.iter().find(|l| l.title.starts_with("Battery low")).unwrap_or_else(|| panic!("{:?}", f.looks));
    assert!(low.detail.contains("Cell 4 is down to 3.40 V. Limit: 3.50 V") && low.at == Some(30.), "{low:?}");
    assert!(f.facts.iter().any(|x| x.name == "Battery" && x.value.ends_with(", 4 cells, lowest cell 3.40 V (cell 4)")), "{:?}", f.facts.iter().map(|x| &x.value).collect::<Vec<_>>());
}
