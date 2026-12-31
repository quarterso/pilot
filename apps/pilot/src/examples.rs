//! What the start page offers to try: the words of each tile, and the folder with a test day that Pilot writes. A test
//! compares every number in these words with what Pilot itself finds in that file.

use std::path::{Path, PathBuf};

use crate::sample;

/// A title and one line about it.
pub type Tile = (&'static str, &'static str);

pub const DAY: Tile = ("Test day with three logs", "Two flights pass. The third climbs to 24 m, over its limit of 20 m, and has newer firmware and other settings. Example data, not real flights.");
pub const MORNING: Tile = ("Morning of a new flying day", "One flight, and no limits yet. The folder of the last flying day has 8 limits and 2 good flights. Example data, not real flights.");
pub const PLANE: Tile = ("Small survey plane", "2 m wingspan, 2.5 kg. CG, stall speed, range and stability.");
pub const ROCKET: Tile = ("Small rocket", "Made for a D12 motor, room for a flight computer. No motor file is included, so its flight is not calculated.");

pub const LOOPS: Tile = ("Rate loops, two tunes", "Bode plots, bandwidth and margins of the roll, pitch and yaw rate loops, the second tune beside the first. Example data, not real flights.");

/// The two logs of [`LOOPS`], the softer tune first. One that is there is opened again and not written over.
pub fn loops(place: &Path) -> Result<(PathBuf, PathBuf), String> {
    let folder = place.join("pilot-rate-loops");
    let failed = |e: std::io::Error| format!("Could not write the example to {}: {e}", folder.display());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let write = |name: &str, gains: [f64; 3]| {
        let file = folder.join(name);
        if !file.is_file() {
            std::fs::write(&file, crate::rateloop::example(gains)).map_err(failed)?;
        }
        Ok::<_, String>(file)
    };
    Ok((write("tune-1.ulg", [30., 26., 12.])?, write("tune-2.ulg", [45., 39., 18.])?))
}

pub const RAW: Tile = ("Raw Betaflight log", "A .bbl file of a made-up quad: rates, filter delay, gyro noise and PID settings, with no other program. Example data, not real flights.");

/// The log of [`RAW`]. One that is there is opened again.
pub fn raw_log(place: &Path) -> Result<PathBuf, String> {
    let file = place.join("pilot-betaflight").join("example.bbl");
    let failed = |e: std::io::Error| format!("Could not write the example to {}: {e}", file.display());
    if !file.is_file() {
        std::fs::create_dir_all(place.join("pilot-betaflight")).map_err(failed)?;
        std::fs::write(&file, crate::bbl::example()).map_err(failed)?;
    }
    Ok(file)
}

/// The limits of the test day, one for each kind of thing that goes wrong.
pub const LIMITS: &str = "# Test day with three logs (example data, not real flights)
from takeoff to landing
Altitude max <= 20 m
Roll -15..15 deg
Pitch -15..15 deg
Climb rate -4..4 m/s
Battery voltage >= 14 V
Clipping max <= 0
Satellites min >= 10
GPS horizontal accuracy <= 1.5 m
";

const FOLDER: &str = "pilot-test-day";

/// The test day for one press, in a place of Pilot's own that is made when it is not there. A copy with the limits as they
/// were written is opened again, so that no new copy is made with every press. One whose limits a person changed stays, and
/// a new copy is written beside it.
pub fn test_day_again(place: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(place).map_err(|e| format!("Could not write the example to {}: {e}", place.display()))?;
    let name = |n: u32| place.join(if n == 1 { FOLDER.to_string() } else { format!("{FOLDER}-{n}") });
    let whole = |f: &PathBuf| std::fs::read_to_string(f.join(crate::day::LIMITS)).is_ok_and(|t| t == LIMITS) && (1..=3).all(|n| f.join(format!("example-flight-{n}.ulg")).is_file())
        // A copy from an older version has no note for the one page.
        && crate::notes::file_for(&f.join("example-flight-3.ulg")).is_file();
    match (1..100).map(name).find(whole) {
        Some(f) => Ok(f),
        None => test_day(place),
    }
}

/// The names of the two days of [`MORNING`], in one folder.
pub const DAYS: [&str; 2] = ["2026-12-17", "2026-12-19"];

/// Two flying days for one press: the folder of the second one is opened. As with [`test_day_again`], a copy as it was written
/// is opened again, and one that a person worked in stays as it is.
pub fn morning_again(place: &Path) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("Could not write the example to {}: {e}", place.display());
    std::fs::create_dir_all(place).map_err(failed)?;
    let name = |n: u32| place.join(if n == 1 { "pilot-two-days".to_string() } else { format!("pilot-two-days-{n}") });
    let whole = |f: &PathBuf| {
        let limits = |day: &str| f.join(day).join(crate::day::LIMITS);
        std::fs::read_to_string(limits(DAYS[0])).is_ok_and(|t| t == LIMITS) && !limits(DAYS[1]).exists() && (1..=3).all(|n| f.join(day_of(n)).join(format!("example-flight-{n}.ulg")).is_file())
    };
    if let Some(f) = (1..100).map(name).find(whole) {
        return Ok(f.join(DAYS[1]));
    }
    let folder = (1..100).map(name).find(|f| !f.exists()).ok_or_else(|| format!("{} already has 99 examples. Delete the ones that you do not need", place.display()))?;
    for day in DAYS {
        std::fs::create_dir_all(folder.join(day)).map_err(failed)?;
    }
    for n in 1..=3 {
        std::fs::write(folder.join(day_of(n)).join(format!("example-flight-{n}.ulg")), flight(n)).map_err(failed)?;
    }
    let before = folder.join(DAYS[0]);
    std::fs::write(before.join("vehicle.toml"), BOOK).map_err(failed)?;
    std::fs::write(before.join(crate::day::LIMITS), LIMITS).map_err(failed)?;
    Ok(folder.join(DAYS[1]))
}

/// The day of an example flight: the first two flew on the first one.
fn day_of(n: usize) -> &'static str {
    DAYS[usize::from(n > 2)]
}

/// The next step on the one page of the test day.
const NEXT: &str = "Set the climb speed back to 3 m/s and fly flight 3 again (made up)";

const BOOK: &str = "# Example data. What was done to the vehicle, and when.\nname = \"Example quad\"\n\n[[did]]\nwhen = \"2026-12-18\"\nwhat = \"New propellers, all four\"\n";

/// The log of one of the three example flights, counted from 1. One aircraft (an id made up for the example), three flights some
/// days apart. The last one has newer firmware, its roll and pitch gains at 8 and its climb speed at 4 m/s. Example data, as the
/// hardware line in each log says.
fn flight(n: usize) -> Vec<u8> {
    let release = |minor: u32, patch: u32| (1 << 24) | (minor << 16) | (patch << 8) | 255;
    let (high, gain, day, rel, climb, build) = match n {
        1 => (18., 6.5, 14, release(14, 3), 3., "examplebuild0001"),
        2 => (18.5, 6.5, 17, release(14, 3), 3., "examplebuild0001"),
        _ => (24., 8., 19, release(15, 0), 4., "examplebuild0002"),
    };
    let began = chrono::NaiveDate::from_ymd_opt(2026, 12, day).and_then(|d| d.and_hms_opt(9, 30, 0)).map_or(0, |t| t.and_utc().timestamp() as u64 * 1_000_000);
    sample::flight_as(gain, high, false, &sample::Who { aircraft: Some("example-aircraft-id"), utc_us: Some(began), release: Some(rel), build: Some(build), climb_max: Some(climb) })
}

/// Writes the test day into a new folder in this place: three logs and their limits. A folder that is there already is never
/// written into.
pub fn test_day(place: &Path) -> Result<PathBuf, String> {
    let folder = (1..100).map(|n| place.join(if n == 1 { FOLDER.to_string() } else { format!("{FOLDER}-{n}") })).find(|f| !f.exists()).ok_or_else(|| format!("{} already has 99 examples. Delete the ones that you do not need", place.display()))?;
    let failed = |e: std::io::Error| format!("Could not write the example to {}: {e}", folder.display());
    std::fs::create_dir(&folder).map_err(failed)?;
    for n in 1..=3 {
        std::fs::write(folder.join(format!("example-flight-{n}.ulg")), flight(n)).map_err(failed)?;
    }
    std::fs::write(folder.join("vehicle.toml"), BOOK).map_err(failed)?;
    std::fs::write(folder.join(crate::day::LIMITS), LIMITS).map_err(failed)?;
    // A note at the climb of the flight that fails, for the one page. It says itself that it is made up.
    std::fs::write(crate::notes::file_for(&folder.join("example-flight-3.ulg")), "14 s | Climbed faster than planned (made-up note)\n").map_err(failed)?;
    // One name is there so that the page shows a filled line and two empty ones. Nobody has signed or decided anything.
    let names: crate::signoff::Names = [("Sam Example (made up)".into(), String::new()), Default::default(), Default::default()];
    std::fs::write(folder.join(crate::signoff::FILE), crate::signoff::with_next(&crate::signoff::write(&names), NEXT)).map_err(failed)?;
    Ok(folder)
}
