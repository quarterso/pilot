//! `pilot rocketcode LAUNCH.txt` (row 53): a high power rocket launch compared with the safety code of the NAR or of Tripoli.
//!
//! What was opened on 2026-12-24, both as copies on other sites, since nar.org and tripoli.org did not answer a program: the
//! High Power Rocket Safety Code of the NAR, revision of August 2012, and the Tripoli Safety Code 1.04 of March 2025. The
//! numbers are theirs and the words are ours. A newer edition can have other numbers, so the person states which one is in
//! force, and with any other than these two nothing here is a PASS.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use crate::records::{self, Line};
use serde_json::json;

pub const HELP: &str = "pilot rocketcode LAUNCH.txt [--json]
  LAUNCH.txt, one record a line:
  `Code: nar | August 2012` or `Code: tripoli | 1.04` (the edition that is in force at your launch: look it up. Pilot has these two; with any other nothing is a PASS)
  `Rocket: name`    `Liftoff mass: 2.2 kg`    `Total impulse: 640 Ns` (all motors)    `Average thrust: 320 N` (of the motors ignited at launch)    `Motors: 1`    `Stages: 1`    `Sparks: yes|no` (metal in the propellant, such as titanium sponge)
  `Launch angle: 5 deg` (from vertical)    `Wind: 8 mph`    `Expected altitude: 3000 ft`    `Nearest person: 300 ft`    `Cleared diameter: 75 ft`    `Launch system: electrical | interlock | countdown 5 s`
  NAR also: `Smallest site side: 2000 ft`    `Altitude limit of the site: 3000 ft`    `Site boundary: 1500 ft` (from the pad)    `Building or road: 1500 ft`    `Speed off the launcher: 18 m/s | needed 15 m/s`
  Tripoli also: `Uninvolved people or property: 2000 ft`    `Landing speed: 6 m/s`    `Cloud cover: 20 %`    `Thunderstorm: none` (or how far it is, such as 30 km)    `Approved low thrust: name of the RSO` (for less than 5 times the weight)
  `Stated: ITEM | who says so` for: certified motor, inside certification, light materials, blast deflector, recovery system, fire resistant wadding, no dangerous payload, clear of aircraft and clouds, airspace allowed; NAR also: misfire wait of 60 s; Tripoli also: inspected, stable, igniter fitted at the pad, and above 2560 Ns electronic recovery    and last `End: N`
  The rules for gliders under radio control, drag races, research motors and more than 40960 Ns are not in here. The range safety officer decides, and so do the law and the rules of the site.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const FT: f64 = 0.3048;
const MPH: f64 = 0.44704;

/// Up to this impulse in Ns: the cleared diameter (NAR), and the distance of people for one motor and for a complex rocket, in feet.
const NAR: [(f64, f64, f64, f64); 8] = [(320., 50., 100., 200.), (640., 50., 100., 200.), (1280., 50., 100., 200.), (2560., 75., 200., 300.), (5120., 100., 300., 500.), (10240., 125., 500., 1000.), (20480., 125., 1000., 1500.), (40960., 125., 1500., 2000.)];
/// The same of Tripoli, whose table of cleared areas has the radius: 25, 37.5, 50 and 62.5 feet.
const TRIPOLI: [(f64, f64, f64, f64); 6] = [(1280., 50., 100., 200.), (2560., 75., 200., 300.), (5120., 100., 300., 500.), (10240., 125., 500., 1000.), (20480., 125., 1000., 1500.), (40960., 125., 1500., 2000.)];

const KEYS: [&str; 25] = [
    "code", "rocket", "liftoff mass", "total impulse", "average thrust", "motors", "stages", "sparks", "launch angle", "wind", "expected altitude", "nearest person", "cleared diameter", "launch system", "smallest site side", "altitude limit of the site", "site boundary", "building or road", "speed off the launcher", "uninvolved people or property", "landing speed", "cloud cover", "thunderstorm", "approved low thrust", "stated",
];

const BOTH: [&str; 9] = ["certified motor", "inside certification", "light materials", "blast deflector", "recovery system", "fire resistant wadding", "no dangerous payload", "clear of aircraft and clouds", "airspace allowed"];

struct Sheet<'a> {
    file: &'a str,
    lines: &'a [Line],
}

impl Sheet<'_> {
    fn get(&self, key: &str) -> Result<Option<&Line>, String> {
        let mut it = self.lines.iter().filter(|l| l.key == key);
        let first = it.next();
        match it.next() {
            Some(l) => Err(format!("{}: line {}: \"{key}\" is written twice", self.file, l.n)),
            None => Ok(first),
        }
    }

    /// The one field of a line, read by `how`.
    fn value(&self, key: &str, how: impl Fn(&str) -> Result<f64, String>) -> Result<Option<f64>, String> {
        let Some(l) = self.get(key)? else { return Ok(None) };
        l.want(1, &format!("{key}: value")).and_then(|()| how(&l.f[0])).and_then(|v| if v >= 0. { Ok(v) } else { Err("it cannot be below 0".into()) }).map(Some).map_err(|e| format!("{}: line {}: {key}: {e}", self.file, l.n))
    }
}

fn with(units: &'static [(&'static str, f64)]) -> impl Fn(&str) -> Result<f64, String> {
    move |t| {
        let (v, u) = calc::quantity(t)?;
        units.iter().find(|x| x.0 == u).map(|x| v * x.1).ok_or_else(|| format!("\"{t}\": write it in {}", units.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))
    }
}

fn count(t: &str) -> Result<f64, String> {
    calc::number(t).filter(|v| v.fract() == 0. && *v >= 1.).ok_or_else(|| format!("\"{t}\" is not a whole number of 1 or more"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("rocketcode needs the facts of a launch")?;
    let lines = records::load(file, &KEYS)?;
    let s = Sheet { file, lines: &lines };
    let code = s.get("code")?.ok_or_else(|| format!("{file}: the line Code: nar | August 2012 is missing"))?;
    code.want(2, "Code: nar | August 2012, or Code: tripoli | 1.04").map_err(|e| format!("{file}: {e}"))?;
    let nar = match code.f[0].to_lowercase().as_str() {
        "nar" => true,
        "tripoli" => false,
        x => return Err(format!("{file}: line {}: \"{x}\" is not nar or tripoli", code.n)),
    };
    let mine = if nar { "August 2012" } else { "1.04" };
    // With a different edition in force a limit of this one that is kept says nothing.
    let doubts: Vec<String> = if code.f[1].eq_ignore_ascii_case(mine) { vec![] } else { vec![format!("the edition in force is \"{}\", and Pilot has the numbers of {mine}", code.f[1])] };
    let mass = s.value("liftoff mass", with(&[("kg", 1.), ("g", 1e-3), ("lb", 0.453_592_37), ("oz", 0.028_349_523_125)]))?;
    let impulse = s.value("total impulse", with(&[("ns", 1.), ("n·s", 1.), ("n*s", 1.), ("n-s", 1.)]))?;
    let thrust = s.value("average thrust", with(&[("n", 1.), ("lbf", 4.448_221_615_260_5)]))?;
    let (motors, stages) = (s.value("motors", count)?, s.value("stages", count)?);
    let sparks = match s.get("sparks")? {
        None => None,
        Some(l) => Some(records::yes_no(&l.f[0], l.n).map_err(|e| format!("{file}: {e}"))?),
    };
    let (angle, wind) = (s.value("launch angle", |t| calc::plain(t, "deg"))?, s.value("wind", calc::speed)?);
    let length = |k: &str| s.value(k, calc::length);
    let (altitude, person, cleared) = (length("expected altitude")?, length("nearest person")?, length("cleared diameter")?);
    if mass == Some(0.) || impulse == Some(0.) || thrust == Some(0.) {
        return Err(format!("{file}: the mass, the impulse and the thrust are above 0"));
    }
    let mut checks: Vec<Check> = vec![];
    let ft = |m: f64| format!("{} ft ({} m)", num(m / FT), num(m));
    // A value against a limit; without the value there is no answer.
    let least = |name: &str, v: Option<f64>, limit: f64, show: &dyn Fn(f64) -> String| match v {
        None => Check::new(name, Res::Not, "not given"),
        Some(v) => field::make(name, field::under(v, limit), &doubts, format!("{}, at least {} is needed", show(v), show(limit)), Some((v, limit, v - limit, ""))),
    };
    let most = |name: &str, v: Option<f64>, limit: f64, show: &dyn Fn(f64) -> String| match v {
        None => Check::new(name, Res::Not, "not given"),
        Some(v) => field::make(name, field::over(v, limit), &doubts, format!("{}, at most {} is allowed", show(v), show(limit)), Some((v, limit, limit - v, ""))),
    };
    let mph = |v: f64| format!("{} mph", num(v / MPH));

    checks.push(most("Total impulse", impulse, 40960., &|v| format!("{} Ns", num(v))));
    let ratio = mass.zip(thrust).map(|(m, t)| t / (m * 9.80665));
    let times = |v: f64| format!("{} times the weight", num(v));
    if nar {
        checks.push(least("Thrust", ratio, 3., &times));
    } else {
        let approved = s.get("approved low thrust")?;
        if let Some(l) = approved {
            l.want(1, "Approved low thrust: name of the RSO").map_err(|e| format!("{file}: {e}"))?;
        }
        checks.push(match (ratio, approved) {
            (Some(r), Some(l)) if field::under(r, 5.) && !field::under(r, 3.) => field::make("Thrust", false, &doubts, format!("{}, less than 5, approved by {}", times(r), l.f.join(", ")), None),
            (Some(r), None) if field::under(r, 5.) && !field::under(r, 3.) => Check::new("Thrust", Res::Not, format!("{}: less than 5 needs the approval of the range safety officer. Enter Approved low thrust: name", times(r))),
            (r, _) => least("Thrust", r, 3., &times),
        });
    }
    checks.push(most("Launch angle", angle, 20., &|v| format!("{} deg from vertical", num(v))));
    checks.push(most("Wind", wind, 20. * MPH, &mph));

    let complex = motors.zip(stages).map(|(m, n)| m > 1. || n > 1.);
    let table: &[(f64, f64, f64, f64)] = if nar { &NAR } else { &TRIPOLI };
    let row = impulse.and_then(|i| table.iter().find(|r| !field::over(i, r.0)));
    let needed = row.zip(complex).map(|(r, c)| (if c { r.3 } else { r.2 }) * FT);
    match needed {
        Some(d) => checks.push(least("Nearest person", person, d, &ft)),
        None => checks.push(Check::new("Nearest person", Res::Not, "the total impulse (up to 40960 Ns), the number of motors and the number of stages are needed for it")),
    }
    match row.zip(sparks) {
        Some((r, sparks)) => checks.push(least("Cleared area", cleared, r.1 * FT * (if sparks { 1.5 } else { 1. }), &ft)),
        None => checks.push(Check::new("Cleared area", Res::Not, "the total impulse (up to 40960 Ns) and the line Sparks are needed for it")),
    }
    checks.push(match s.get("launch system")? {
        None => Check::new("Launch system", Res::Not, "not given"),
        Some(l) => {
            l.want(3, "Launch system: electrical | interlock | countdown 5 s").map_err(|e| format!("{file}: {e}"))?;
            let time = l.f[2].strip_prefix("countdown").ok_or_else(|| format!("{file}: line {}: write countdown 5 s", l.n))?;
            let time = field::qty(time, &[field::Dim::Time], "countdown").map_err(|e| format!("{file}: line {}: {e}", l.n))?.si;
            let bad = l.f[0] != "electrical" || l.f[1] != "interlock" || field::under(time, 5.);
            field::make("Launch system", bad, &doubts, format!("{}, {}, countdown {} s: electrical, with an interlock, and 5 s or more are needed", l.f[0], l.f[1], num(time)), None)
        }
    });
    let mut stated: Vec<&str> = BOTH.to_vec();
    if nar {
        stated.push("misfire wait of 60 s");
        let side = length("smallest site side")?;
        let limit = length("altitude limit of the site")?;
        // The small site is for a small rocket only, and all three have to be known for it.
        let small = matches!((impulse, mass, altitude), (Some(i), Some(m), Some(h)) if i < 160. && m < 1.5 && h < 610.);
        checks.push(match (small, limit) {
            (true, _) => least("Site", side, 1000. * FT, &ft),
            (false, Some(h)) => least("Site", side, (h / 2.).max(1500. * FT), &ft),
            (false, None) => Check::new("Site", Res::Not, "the altitude limit of the site is needed for it"),
        });
        checks.push(match (altitude, limit) {
            (Some(h), Some(l)) => most("Altitude", Some(h), l, &ft),
            _ => Check::new("Altitude", Res::Not, "the expected altitude and the altitude limit of the site are needed"),
        });
        checks.push(match needed {
            Some(d) => least("Site boundary", length("site boundary")?, d, &ft),
            None => Check::new("Site boundary", Res::Not, "the distance of people is not known"),
        });
        checks.push(least("Building or road", length("building or road")?, 1500. * FT, &ft));
        // Above 5 mph the launcher has to be long enough.
        let off = match s.get("speed off the launcher")? {
            None => None,
            Some(l) => {
                l.want(2, "Speed off the launcher: 18 m/s | needed 15 m/s").map_err(|e| format!("{file}: {e}"))?;
                let at = |e: String| format!("{file}: line {}: {e}", l.n);
                Some((calc::speed(&l.f[0]).map_err(at)?, calc::speed(l.f[1].strip_prefix("needed").ok_or_else(|| at("write needed 15 m/s".into()))?).map_err(at)?))
            }
        };
        match (wind, off) {
            (Some(w), None) if !field::over(w, 5. * MPH) => {}
            (_, Some((v, need))) => checks.push(least("Launcher length", Some(v), need, &|v| format!("{} m/s", num(v)))),
            _ => checks.push(Check::new("Launcher length", Res::Not, "above 5 mph of wind the rocket has to be fast enough when it leaves the launcher. Enter Speed off the launcher")),
        }
    } else {
        stated.extend(["inspected", "stable", "igniter fitted at the pad"]);
        if impulse.is_none_or(|i| field::over(i, 2560.)) {
            stated.push("electronic recovery");
        }
        checks.push(match altitude {
            Some(h) => least("Uninvolved people or property", length("uninvolved people or property")?, (h / 4.).max(1500. * FT), &ft),
            None => Check::new("Uninvolved people or property", Res::Not, "the expected altitude is needed for it"),
        });
        checks.push(most("Landing speed", s.value("landing speed", calc::speed)?, 35. * FT, &|v| format!("{} ft/s", num(v / FT))));
        let cover = s.value("cloud cover", |t| t.strip_suffix('%').and_then(calc::number).filter(|v| *v <= 100.).ok_or_else(|| "write it in percent, such as 20 %".to_string()))?;
        checks.push(most("Cloud cover", cover, 50., &field::pct));
        checks.push(match s.get("thunderstorm")? {
            None => Check::new("Thunderstorm", Res::Not, "not given. Enter none, or how far it is"),
            Some(l) if l.f.len() == 1 && l.f[0].eq_ignore_ascii_case("none") => field::make("Thunderstorm", false, &doubts, "none, as stated".into(), None),
            Some(_) => {
                let far = length("thunderstorm")?;
                least("Thunderstorm", far, 10. * 1609.344, &|v| format!("{} miles", num(v / 1609.344)))
            }
        });
    }
    for l in lines.iter().filter(|l| l.key == "stated") {
        l.want(2, "Stated: certified motor | who says so").map_err(|e| format!("{file}: {e}"))?;
        if !stated.contains(&l.f[0].to_lowercase().as_str()) && l.f[0].to_lowercase() != "electronic recovery" {
            return Err(format!("{file}: line {}: \"{}\" is not one of: {}", l.n, l.f[0], stated.join(", ")));
        }
    }
    for item in &stated {
        let who = lines.iter().find(|l| l.key == "stated" && l.f[0].eq_ignore_ascii_case(item)).map(|l| l.f[1].clone());
        checks.push(match who {
            None => Check::new(item, Res::Not, "not stated"),
            Some(w) => field::make(item, false, &doubts, format!("stated by {w}"), None),
        });
    }
    let title = if nar { "Launch and the NAR High Power Rocket Safety Code" } else { "Launch and the Tripoli Safety Code" };
    // A fact that the chosen code has no number for is not passed over in silence.
    let others: &[&str] = if nar { &["uninvolved people or property", "landing speed", "cloud cover", "thunderstorm", "approved low thrust"] } else { &["smallest site side", "altitude limit of the site", "site boundary", "building or road", "speed off the launcher"] };
    let unused: Vec<&str> = others.iter().copied().filter(|k| lines.iter().any(|l| l.key == *k)).collect();
    let mut notes = vec![format!("Edition: {mine}. The range safety officer decides, and the law and the rules of the site come first")];
    if !unused.is_empty() {
        notes.push(format!("Not compared, because this code has no line for it here: {}", unused.join(", ")));
    }
    Ok(calc::show(title, &notes, &checks, json!({"code": if nar { "nar" } else { "tripoli" }, "edition": mine, "thrust_to_weight": ratio, "distance_m": needed}), a.has("--json")))
}
