//! `pilot landing` (row 107): the landing pattern of a fixed-wing aircraft, written as a waypoint file: a loiter down to the
//! approach height on a circle that runs into the final approach, then the landing. The commands (189, 31, 21) are those of
//! MAVLink as recalled; open the file in the ground station and look at it before it is flown. Flat ground is assumed.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot landing --touchdown 51.0,-1.0 --heading 270 --height 40 m --slope 6 deg --radius 75 m --turn left|right --min-radius 60 m --max-slope 8 deg --out FILE.waypoints [--json]
  heading: the true course on which the aircraft lands. height: above the touchdown point, where the final approach begins. The approach distance is height / tan(slope). --min-radius and --max-slope are your aircraft's own limits (Pilot has none of its own): a tighter circle or a steeper approach FAILS and no file is written. Writes a QGC WPL 110 file (heights above home; home is the touchdown point): land start, loiter to the approach height (its circle runs into the approach), land. Never over a file that is there. The meaning of the MAVLink commands 189, 31 and 21 and of their numbers is as recalled and not checked against a source. Terrain, obstacles, wind and the lowest height are not checked.
  exit 0 written, 3 beyond your limits, 2 bad input";

/// A point `north` and `east` metres from another, on a sphere of 6371008.8 m.
fn moved(p: (f64, f64), north: f64, east: f64) -> (f64, f64) {
    let r = 6_371_008.8_f64;
    (p.0 + (north / r).to_degrees(), p.1 + (east / (r * p.0.to_radians().cos())).to_degrees())
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--touchdown", "--heading", "--height", "--slope", "--radius", "--turn", "--min-radius", "--max-slope", "--out"], &["--json"])?;
    if !a.pos.is_empty() {
        return Err(format!("unexpected: {}", a.pos.join(" ")));
    }
    let t = a.one("--touchdown")?.and_then(|s| s.split_once(',')).and_then(|(x, y)| calc::number(x).zip(calc::number(y))).filter(|p| p.0.abs() <= 85. && p.1.abs() < 179.9).ok_or("--touchdown is needed as LAT,LON (within 85 degrees of the equator)")?;
    let heading = a.one("--heading")?.and_then(calc::number).filter(|h| (0.0..=360.0).contains(h)).ok_or("--heading is needed: degrees true, 0 to 360")?;
    let height = field::positive(a.q("--height", &[Dim::Length])?.ok_or("--height is needed, such as --height 40 m")?, "--height")?;
    let slope = a.q("--slope", &[Dim::Angle])?.ok_or("--slope is needed, such as --slope 6 deg")?.si;
    if !(slope > 0. && slope < std::f64::consts::FRAC_PI_2) {
        return Err("--slope must be above 0 and under 90 degrees".into());
    }
    let radius = field::positive(a.q("--radius", &[Dim::Length])?.ok_or("--radius is needed, such as --radius 75 m")?, "--radius")?;
    let left = match a.one("--turn")? {
        Some("left") => true,
        Some("right") => false,
        _ => return Err("--turn is left or right: which way the aircraft circles".into()),
    };
    let distance = height.si / slope.tan();
    let least = field::positive(a.q("--min-radius", &[Dim::Length])?.ok_or("--min-radius is needed: the tightest circle your aircraft flies")?, "--min-radius")?;
    let steepest = a.q("--max-slope", &[Dim::Angle])?.ok_or("--max-slope is needed: the steepest approach your aircraft flies")?.si;
    if !(steepest > 0. && steepest < std::f64::consts::FRAC_PI_2) {
        return Err("--max-slope must be above 0 and under 90 degrees".into());
    }
    let mut over = vec![];
    if field::under(radius.si, least.si) {
        over.push(Check::new("Loiter radius", Res::Fail, format!("{} is tighter than your {}. No file was written", radius.show(radius.si), least.show(least.si))));
    }
    if field::over(slope, steepest) {
        over.push(Check::new("Approach slope", Res::Fail, format!("{} deg is steeper than your {} deg. No file was written", num(slope.to_degrees()), num(steepest.to_degrees()))));
    }
    if !over.is_empty() {
        return Ok(calc::show("Fixed-wing landing pattern", &[], &over, json!({}), a.has("--json")));
    }
    let h = heading.to_radians();
    let entry = moved(t, -distance * h.cos(), -distance * h.sin());
    // The centre of the circle is beside the start of the approach, on the side of the turn.
    let side = if left { h - std::f64::consts::FRAC_PI_2 } else { h + std::f64::consts::FRAC_PI_2 };
    let centre = moved(entry, radius.si * side.cos(), radius.si * side.sin());
    if [entry, centre].iter().any(|p| !(p.0.abs() <= 85. && p.1.abs() <= 180.)) {
        return Err("the pattern leaves the map (past 85 degrees of latitude or the date line)".into());
    }
    // A negative radius circles counterclockwise, which is to the left.
    let r = if left { -radius.si } else { radius.si };
    let line = |i: usize, cur: u8, frame: u8, cmd: u16, p: [f64; 4], at: (f64, f64), alt: f64| format!("{i}\t{cur}\t{frame}\t{cmd}\t{}\t{}\t{}\t{}\t{:.8}\t{:.8}\t{alt:.2}\t1\n", p[0], p[1], p[2], p[3], at.0, at.1);
    let text = format!(
        "QGC WPL 110\n{}{}{}{}",
        line(0, 1, 0, 16, [0.; 4], t, 0.),
        line(1, 0, 3, 189, [0.; 4], centre, height.si),
        line(2, 0, 3, 31, [1., r, 0., 1.], centre, height.si),
        line(3, 0, 3, 21, [0.; 4], t, 0.),
    );
    let out = a.one("--out")?.ok_or("--out is needed: the file to write")?;
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    let checks = vec![Check::new("Landing pattern", Res::Pass, format!("written to {out}: final approach {} m from {:.7},{:.7} to the touchdown", num(distance), entry.0, entry.1))];
    let notes = vec!["Terrain, obstacles, wind and the lowest height are not checked".to_string(), "The meaning of MAVLink commands 189, 31 and 21 is as recalled, not checked against a source: look at the file in the ground station first".to_string()];
    let extra = json!({"approach_m": distance, "approach_start": [entry.0, entry.1], "loiter_center": [centre.0, centre.1], "out": out});
    Ok(calc::show("Fixed-wing landing pattern", &notes, &checks, extra, a.has("--json")))
}
