//! `pilot part107 MISSION.txt` (row 56): what 14 CFR part 107 asks of one mission, and what is still missing for it.
//! `pilot overpeople AIRCRAFT.txt` (row 51): whether an aircraft and the way it is flown meet a category for flight over people.
//! The rules were read at https://www.law.cornell.edu/cfr/text/14/part-107 on 2026-12-24: 107.3, .12, .13, .15, .17, .19, .23,
//! .25, .27, .29, .31, .33, .35, .36, .37, .39, .41, .43, .45, .47, .49, .51, .65, .110, .115, .120, .125, .130, .140, .145, .205, and 89.105, 89.115, 91.17.
//! 107.47 points to 91.137 to 91.145 and 99.7: which of them are in force on a day only the notices of that day tell, so the
//! person says when they were read and what they had for the place.

use chrono::{Datelike, Months, NaiveDate};

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use crate::records::{self, day, yes_no, Line};
use serde_json::json;

pub const HELP: &str = "pilot part107 MISSION.txt --date 2026-12-24 [--json]
  what 14 CFR part 107 asks of one mission in the United States. MISSION.txt, one line each, every one of them your own statement:
  Certificate: yes|no (a remote pilot certificate, or direct supervision by a holder who can take over at once)    Training: 2026-03-01 (the last knowledge test or recurrent training)
  Registered: yes|no    Remote ID: yes|no    Mass: 1.2 kg (at takeoff, with everything on board)    Hazardous material: yes|no    Property for hire: yes|no    Aircraft per person: 1
  Light: day|twilight|night    Anti-collision light: yes|no (seen for 3 statute miles)    Line of sight: yes|no (the whole flight, without help but glasses)    Observer: yes|no
  Height: 100 m (highest, above ground)    Structure: 60 m | 50 m (only when you fly above 400 ft beside one: its height, and the farthest you are from it)    Speed: 15 m/s (highest, over ground)
  Visibility: 5 sm    Clouds: none, or Clouds: 2000 ft | 1 km (the lowest base above ground, and the distance to the side to the nearest cloud, or - when every cloud is above you)
  Airspace: G|E|E surface|D|C|B|prohibited|restricted    From: ground|moving vehicle, empty area|moving vehicle|aircraft    People: none|taking part|covered|others    Moving vehicles: none|passing|sustained
  Observer talks to pilot: yes|no (only with an observer). With People: others, or with moving vehicles, also the lines of `pilot overpeople`.
  Pilot in command: NAME (who is responsible, 107.19)    Can direct: yes|no (that person can direct the aircraft at all times)    Lost control: TEXT (what keeps people and property safe when control is lost)|none
  Crew fit: yes|no (nobody has a condition that makes the flight unsafe)    Hours since alcohol: 12 (the least of anyone in the crew, or none when nobody drank)    Under influence: yes|no (of alcohol, 0.04 or more, or a drug that affects safety)    Drugs on board: yes|no
  Drops: none|safe|hazard (an object let go, and whether it can hurt someone or damage property)    Careless: yes|no (is there anything in the plan that puts others in danger without need)
  Other aircraft: way given|not sure (you see them in time, keep well clear of all of them and give way)    Airport: none|clear|interferes (an airport, heliport or seaplane base near the flight, and whether the flight disturbs its traffic)
  Notices read: 2026-12-24 | SOURCE (the day on which you read the notices, NOTAM, for the place and time)    Restriction: none, or Restriction: REFERENCE (a temporary restriction for the place and time)    Restriction permission: REFERENCE | 2026-01-01 | 2026-12-31
  Inspected: 2026-12-24 (the day of the check before this flight)    Safe condition: yes|no    Site assessed: yes|no (weather, airspace, people and property on the ground, other hazards)    Crew briefed: yes|no (conditions, emergencies, roles, hazards)
  Links work: yes|no    Power enough: yes|no (for the whole planned time)    Load secured: yes|no (or no load, then yes)
  Permission: REFERENCE | 2026-01-01 | 2026-12-31 (from air traffic control, or from the agency of the area)    Waiver: 107.31 | REFERENCE | 2026-01-01 | 2026-12-31    and last End: N
  Each rule: PASS as stated, FAIL with what is needed (a waiver, a permission, or that no waiver exists), Not checked when a line is missing. The conditions in a waiver or permission are not read. This is a reading aid and not legal advice; Pilot reads no notices itself: a restriction that you did not find is not found here either. State and local law is not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub const OVER_HELP: &str = "pilot overpeople AIRCRAFT.txt [--json]
  whether an aircraft and the way it is flown meet a category of subpart D of 14 CFR part 107 for flight over people. AIRCRAFT.txt, one line each:
  Category: 1|2|3|4    Mass: 240 g (at takeoff, with everything on board)    Exposed rotating parts: yes|no (that would lacerate skin)    Declaration: REFERENCE (an FAA-accepted declaration of compliance that lists the aircraft, categories 2 and 3; none when there is none)
  Label: yes|no (the label of the category on the aircraft)    Defects: yes|no (known safety defects, or a change that the declaration does not cover)    Assembly: none|passing|sustained (flight over an open-air assembly)    Remote ID: yes|no (standard, or a broadcast module)
  Site: open|closed (closed or restricted access)    On notice: yes|no (everyone at the site knows that an aircraft may fly over them)    Sustained: yes|no (sustained flight over people)
  Airworthiness certificate: REFERENCE|none and Manual allows: yes|no and Maintenance: yes|no (category 4)    Manual allows vehicles: yes|no (category 4 over moving vehicles, for `pilot part107`)    Impact speed: 12 m/s (optional: the kinetic energy at that speed is shown beside the 11 and 25 foot-pounds of categories 2 and 3)    and last End: N
  The energy is shown and not judged: the rule limits the injury, and the declaration of compliance shows it.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const OVER_KEYS: [&str; 16] = ["category", "mass", "exposed rotating parts", "declaration", "label", "defects", "assembly", "remote id", "site", "on notice", "sustained", "airworthiness certificate", "manual allows", "manual allows vehicles", "maintenance", "impact speed"];
const MISSION_KEYS: [&str; 43] = ["certificate", "training", "registered", "hazardous material", "property for hire", "aircraft per person", "light", "anti-collision light", "line of sight", "observer", "observer talks to pilot", "height", "structure", "speed", "visibility", "clouds", "airspace", "from", "people", "moving vehicles", "permission", "waiver",
    "pilot in command", "can direct", "lost control", "crew fit", "hours since alcohol", "under influence", "drugs on board", "drops", "careless", "other aircraft", "airport", "notices read", "restriction", "restriction permission", "inspected", "safe condition", "site assessed", "crew briefed", "links work", "power enough", "load secured"];

const FOOT: f64 = 0.3048;
/// Statute mile, pound and foot-pound in metres, kilograms and joules.
const MILE: f64 = 1609.344;
const POUND: f64 = 0.45359237;
const FOOT_POUND: f64 = 1.3558179483314004;

struct Facts {
    lines: Vec<Line>,
}

impl Facts {
    fn load(file: &str, keys: &[&str]) -> Result<Facts, String> {
        let lines = records::load(file, keys)?;
        for (i, l) in lines.iter().enumerate() {
            if !["waiver", "permission"].contains(&l.key.as_str()) && lines[..i].iter().any(|p| p.key == l.key) {
                return Err(format!("{file}: line {}: {} is written twice", l.n, l.key));
            }
            if l.f.iter().any(String::is_empty) {
                return Err(format!("{file}: line {}: {} has an empty value", l.n, l.key));
            }
        }
        Ok(Facts { lines })
    }

    fn line(&self, key: &str) -> Option<&Line> {
        self.lines.iter().find(|l| l.key == key)
    }

    fn one(&self, key: &str) -> Result<Option<(&str, usize)>, String> {
        match self.line(key) {
            None => Ok(None),
            Some(l) => match l.f.as_slice() {
                [v] => Ok(Some((v.as_str(), l.n))),
                _ => Err(format!("line {}: {key} has one value", l.n)),
            },
        }
    }

    fn flag(&self, key: &str) -> Result<Option<bool>, String> {
        self.one(key)?.map(|(v, n)| yes_no(v, n)).transpose()
    }

    fn pick(&self, key: &str, of: &[&'static str]) -> Result<Option<&'static str>, String> {
        self.one(key)?.map(|(v, n)| of.iter().copied().find(|o| o.eq_ignore_ascii_case(v)).ok_or_else(|| format!("line {n}: {key} is one of: {}", of.join(", ")))).transpose()
    }

    /// A number with its unit, in the base unit, not below 0.
    fn amount(&self, key: &str, read: fn(&str) -> Result<f64, String>) -> Result<Option<f64>, String> {
        self.one(key)?.map(|(v, n)| at_least_0(read(v), n)).transpose()
    }

    /// A reference, or None when the line says none.
    fn reference(&self, key: &str) -> Result<Option<Option<String>>, String> {
        Ok(self.one(key)?.map(|(v, _)| (!v.eq_ignore_ascii_case("none")).then(|| v.to_string())))
    }
}

fn at_least_0(v: Result<f64, String>, n: usize) -> Result<f64, String> {
    let v = v.map_err(|e| format!("line {n}: {e}"))?;
    if v >= 0. { Ok(v) } else { Err(format!("line {n}: the value is below 0")) }
}

/// A mass in kilograms.
fn mass(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s)?;
    let per = match u.as_str() {
        "kg" => 1.,
        "g" => 1e-3,
        "lb" | "lbs" => POUND,
        "oz" => POUND / 16.,
        _ => return Err(format!("\"{}\" needs kg, g, lb or oz", s.trim())),
    };
    Ok(v * per)
}

/// The checks of one file. Each has the paragraph in its name.
#[derive(Default)]
struct Rules {
    checks: Vec<Check>,
}

impl Rules {
    fn say(&mut self, name: &str, ok: Option<bool>, good: &str, bad: &str, missing: &str) {
        self.checks.push(match ok {
            Some(true) => Check::new(name, Res::Pass, good),
            Some(false) => Check::new(name, Res::Fail, bad),
            None => Check::new(name, Res::Not, format!("not given. Enter {missing}")),
        });
    }
}

/// Subpart D: the category that is named, with everything that it asks.
fn category(f: &Facts, r: &mut Rules) -> Result<(), String> {
    let Some(cat) = f.pick("category", &["1", "2", "3", "4"])? else {
        r.say("107.39 Category", None, "", "", "Category: 1, 2, 3 or 4");
        return Ok(());
    };
    let mass = f.amount("mass", mass)?;
    let rotating = f.flag("exposed rotating parts")?;
    let assembly = f.pick("assembly", &["none", "passing", "sustained"])?;
    let id = f.flag("remote id")?;
    if cat == "1" {
        let text = mass.map_or(String::new(), |m| format!("{} lb at takeoff, limit 0.55 lb", num(m / POUND)));
        r.say("107.110(a)(1) Mass", mass.map(|m| !field::over(m, 0.55 * POUND)), &text, &text, "Mass:");
        r.say("107.110(a)(2) Rotating parts", rotating.map(|x| !x), "none that would lacerate skin", "exposed rotating parts: fit guards that prevent a cut, or use a different aircraft", "Exposed rotating parts:");
    }
    if cat == "2" || cat == "3" {
        let (use_by, build_by) = if cat == "2" { ("107.115(a)", "107.120") } else { ("107.125(a)", "107.130") };
        let declared = f.reference("declaration")?;
        let text = declared.clone().flatten().map_or(String::new(), |d| format!("listed on {d}, as stated"));
        r.say(&format!("{use_by}(2) Declaration of compliance"), declared.map(|d| d.is_some()), &text, "the aircraft has to be listed on an FAA-accepted declaration of compliance for this category", "Declaration:");
        r.say(&format!("{use_by}(3) Label"), f.flag("label")?, "the aircraft has the label of the category", "the aircraft needs the label of the category", "Label:");
        r.say(&format!("{build_by}(a)(2) Rotating parts"), rotating.map(|x| !x), "none that would lacerate skin", "exposed rotating parts are not allowed in this category", "Exposed rotating parts:");
        r.say(&format!("{build_by}(a)(3) Defects"), f.flag("defects")?.map(|x| !x), "no known safety defects, and no change that the declaration does not cover", "known safety defects, or a change that the declaration does not cover", "Defects:");
    }
    if cat == "3" {
        r.say("107.125(b) Assemblies", assembly.map(|a| a == "none"), "no flight over an open-air assembly", "category 3 does not allow flight over an open-air assembly", "Assembly:");
        let (site, notice, sustained) = (f.pick("site", &["open", "closed"])?, f.flag("on notice")?, f.flag("sustained")?);
        let inside = match (site, notice) {
            (Some("closed"), Some(true)) => Some(true),
            (Some("open"), _) | (_, Some(false)) => Some(false),
            _ => None,
        };
        let ok = match (inside, sustained.map(|s| !s)) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        };
        r.say("107.125(c) Where and how long", ok, "a closed site with everyone on notice, or no sustained flight over people", "it needs a closed or restricted site with everyone on notice, or no sustained flight over people", "Site:, On notice: and Sustained:");
    } else {
        // 107.110(b), 107.115(b) and 107.140(a)(2) say the same.
        let ok = match (assembly, id) {
            (Some("none" | "passing"), _) => Some(true),
            (Some(_), i) => i,
            (None, _) => None,
        };
        r.say(match cat { "1" => "107.110(b) Assemblies", "2" => "107.115(b) Assemblies", _ => "107.140(a)(2) Assemblies" }, ok, "no sustained flight over an open-air assembly, or with remote ID", "sustained flight over an open-air assembly needs remote ID (89.110 or 89.115(a))", "Assembly: and Remote ID:");
    }
    if cat == "4" {
        let paper = f.reference("airworthiness certificate")?;
        let text = paper.clone().flatten().map_or(String::new(), |d| format!("{d}, as stated"));
        r.say("107.140(b)(1) Airworthiness certificate", paper.map(|d| d.is_some()), &text, "the aircraft needs an airworthiness certificate under part 21", "Airworthiness certificate:");
        r.say("107.140(b)(2) Flight manual", f.flag("manual allows")?, "its operating limitations do not prohibit flight over people", "its operating limitations prohibit flight over people", "Manual allows:");
        r.say("107.140(b)(3) Maintenance", f.flag("maintenance")?, "maintained and inspected as the rule asks, as stated", "maintenance and inspections have to be done as 107.140(c) asks", "Maintenance:");
    }
    Ok(())
}

fn energy(f: &Facts) -> Result<Option<String>, String> {
    let Some((m, v)) = f.amount("mass", mass)?.zip(f.amount("impact speed", calc::speed)?) else { return Ok(None) };
    let e = 0.5 * m * v * v;
    Ok(Some(format!("Kinetic energy at {} m/s: {} J = {} foot-pounds. Categories 2 and 3 name injury like that from 11 and 25 foot-pounds of a rigid object. Shown and not judged", num(v), num(e), num(e / FOOT_POUND))))
}

pub fn over(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("overpeople needs a file of facts")?;
    let f = Facts::load(file, &OVER_KEYS)?;
    let mut r = Rules::default();
    category(&f, &mut r).map_err(|e| format!("{file}: {e}"))?;
    let mut notes: Vec<String> = energy(&f).map_err(|e| format!("{file}: {e}"))?.into_iter().collect();
    notes.push("The rule: 14 CFR part 107, subpart D. Only what is stated in the file is checked".into());
    Ok(calc::show("Flight over people", &notes, &r.checks, json!({}), a.has("--json")))
}

/// A waiver or a permission: its section (empty for a permission), its reference, and its first and last day.
struct Paper {
    section: String,
    name: String,
    from: NaiveDate,
    to: NaiveDate,
}

/// The rules that 107.205 lets the FAA waive.
const WAIVABLE: [&str; 10] = ["107.25", "107.29", "107.31", "107.33", "107.35", "107.37", "107.39", "107.41", "107.51", "107.145"];

fn papers(f: &Facts, date: NaiveDate) -> Result<Vec<Paper>, String> {
    let mut out = vec![];
    for l in &f.lines {
        let at = match l.key.as_str() {
            "waiver" => 1,
            "permission" => 0,
            _ => continue,
        };
        l.want(3 + at, if at == 1 { "Waiver: 107.31 | REFERENCE | 2026-01-01 | 2026-12-31" } else { "Permission: REFERENCE | 2026-01-01 | 2026-12-31" })?;
        let section = if at == 1 { l.f[0].clone() } else { String::new() };
        if at == 1 && !WAIVABLE.contains(&section.as_str()) {
            return Err(format!("line {}: {section} is not in the list of 107.205, so there is no waiver of it. The list: {}", l.n, WAIVABLE.join(", ")));
        }
        let (from, to) = (day(&l.f[1 + at], l.n)?, day(&l.f[2 + at], l.n)?);
        if from > to {
            return Err(format!("line {}: it ends before it begins", l.n));
        }
        if (from..=to).contains(&date) {
            out.push(Paper { section, name: l.f[at].clone(), from, to });
        }
    }
    Ok(out)
}

/// Turns the failed rules of a section into PASS when a waiver of it is there, or says that one is needed.
fn waive(checks: &mut [Check], papers: &[Paper], section: &str, hire: Option<bool>) {
    for c in checks.iter_mut().filter(|c| c.res == Res::Fail) {
        match papers.iter().find(|p| p.section == section) {
            // 107.205(a) and (c): no waiver of these two for the carriage of property of others for hire.
            Some(_) if ["107.25", "107.31"].contains(&section) && hire != Some(false) => {
                if hire.is_none() {
                    c.res = Res::Not;
                }
                c.text += ". A waiver of this rule is not issued for carrying the property of others for hire (Property for hire:)";
            }
            Some(p) => {
                c.res = Res::Pass;
                c.text += &format!(". Waiver {} from {} to {}: its conditions were not read", p.name, p.from, p.to);
            }
            None => c.text += &format!(". Without a change of the plan a waiver of {section} is needed"),
        }
    }
}

pub fn part107(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--date"], &["--json"])?;
    let file = a.file("part107 needs a file of facts")?;
    let date = day(a.one("--date")?.ok_or("--date is needed: the day of the flight")?, 0)?;
    let f = Facts::load(file, &[&MISSION_KEYS[..], &OVER_KEYS[..]].concat())?;
    let checks = judge(&f, date).map_err(|e| format!("{file}: {e}"))?;
    let needs: Vec<String> = checks.iter().filter(|c| c.res != Res::Pass).map(|c| c.name.clone()).collect();
    let notes = [
        format!("{date}. Checked as stated in {file}, against 14 CFR part 107 as read on 2026-12-24. A reading aid and not legal advice"),
        "Pilot read no notices itself: 107.47 is as good as your own reading of them. Not checked here: state and local law".to_string(),
    ];
    Ok(calc::show("What part 107 asks of this mission", &notes, &checks, json!({"date": date.to_string(), "open": needs}), a.has("--json")))
}

fn judge(f: &Facts, date: NaiveDate) -> Result<Vec<Check>, String> {
    let papers = papers(f, date)?;
    let hire = f.flag("property for hire")?;
    let mut all: Vec<Check> = vec![];
    // The rules of one section, with its waiver.
    let mut put = |section: &str, r: Rules| {
        let mut c = r.checks;
        if WAIVABLE.contains(&section) {
            waive(&mut c, &papers, section, hire);
        }
        all.extend(c);
    };

    let mut r = Rules::default();
    let mass = f.amount("mass", mass)?;
    let text = mass.map_or(String::new(), |m| format!("{} lb at takeoff, and part 107 is for less than 55 lb", num(m / POUND)));
    r.say("107.3 Mass", mass.map(|m| field::under(m, 55. * POUND)), &text, &text, "Mass:");
    r.say("107.12 Certificate", f.flag("certificate")?, "a remote pilot certificate, or direct supervision by a holder", "a remote pilot certificate with a small UAS rating is needed", "Certificate:");
    let trained = f.one("training")?.map(|(v, n)| day(v, n)).transpose()?;
    let last = trained.and_then(good_until);
    let ok = trained.zip(last).map(|(t, l)| t <= date && date <= l);
    let text = trained.zip(last).map_or(String::new(), |(t, l)| format!("test or training on {t}, which counts until {l} (24 calendar months)"));
    r.say("107.65 Recent knowledge", ok, &text, &text, "Training: with its day");
    r.say("107.13 Registration", f.flag("registered")?, "registered", "the aircraft has to be registered", "Registered:");
    r.say("89.105 Remote ID", f.flag("remote id")?, "remote identification, as stated", "remote identification is needed (89.110 or 89.115)", "Remote ID:");
    r.say("107.36 Hazardous material", f.flag("hazardous material")?.map(|x| !x), "none on board", "a small unmanned aircraft may not carry hazardous material, and there is no waiver", "Hazardous material:");
    put("", r);
    let mut r = Rules::default();
    before_flight(f, date, &mut r)?;
    put("", r);
    let mut r = Rules::default();
    let way = f.pick("other aircraft", &["way given", "not sure"])?;
    r.say("107.37 Other aircraft", way.map(|w| w == "way given"), "way is given to all aircraft, well clear of them, as stated", "the aircraft has to give way to all others and stay well clear of them", "Other aircraft:");
    // 107.205 lists 107.37(a) only: no waiver allows a flight so close that it is a collision hazard.
    put("107.37", r);

    let mut r = Rules::default();
    let from = f.pick("from", &["ground", "moving vehicle, empty area", "moving vehicle", "aircraft"])?;
    let ok = match (from, hire) {
        (None, _) => None,
        (Some("ground"), _) => Some(true),
        (Some("moving vehicle, empty area"), h) => h.map(|h| !h),
        _ => Some(false),
    };
    r.say("107.25 From a moving vehicle", ok, "from the ground, or from a vehicle over a sparsely populated area", "not allowed from an aircraft, nor from a moving vehicle but over a sparsely populated area without property for hire", "From: and Property for hire:");
    put("107.25", r);

    let light = f.pick("light", &["day", "twilight", "night"])?;
    let mut r = Rules::default();
    if light == Some("night") {
        // Tests and training before this day did not cover the night. 107.205 does not list this paragraph.
        let from = NaiveDate::from_ymd_opt(2021, 4, 6);
        r.say("107.29(a)(1) Night training", trained.zip(from).map(|(t, d)| t > d), "test or training after 2021-04-06", "a test or training after 2021-04-06 is needed, and there is no waiver", "Training: with its day");
    }
    put("", r);
    let mut r = Rules::default();
    let ok = match light {
        Some("day") => Some(true),
        Some(_) => f.flag("anti-collision light")?,
        None => None,
    };
    r.say("107.29 Light", ok, "by day, or with an anti-collision light seen for 3 statute miles", "at night and in twilight an anti-collision light seen for 3 statute miles is needed", "Light: and Anti-collision light:");
    put("107.29", r);

    let mut r = Rules::default();
    r.say("107.31 Line of sight", f.flag("line of sight")?, "seen for the whole flight", "the aircraft has to be seen for the whole flight, by the pilot or an observer", "Line of sight:");
    put("107.31", r);
    let mut r = Rules::default();
    match f.flag("observer")? {
        Some(true) => r.say("107.33 Observer", f.flag("observer talks to pilot")?, "observer and pilot can talk at all times", "observer and pilot have to be able to talk at all times", "Observer talks to pilot:"),
        Some(false) => r.say("107.33 Observer", Some(true), "no observer is used", "", ""),
        None => r.say("107.33 Observer", None, "", "", "Observer:"),
    }
    put("107.33", r);
    let mut r = Rules::default();
    let craft = f.one("aircraft per person")?.map(|(v, n)| calc::number(v).filter(|x| *x >= 1. && x.fract() == 0.).ok_or_else(|| format!("line {n}: a whole number of aircraft, 1 or more"))).transpose()?;
    r.say("107.35 One aircraft at a time", craft.map(|x| x == 1.), "one aircraft for each person", "one person may fly or observe one aircraft at a time", "Aircraft per person:");
    put("107.35", r);

    let people = f.pick("people", &["none", "taking part", "covered", "others"])?;
    let vehicles = f.pick("moving vehicles", &["none", "passing", "sustained"])?;
    let mut r = Rules::default();
    r.say("107.39 Over people", people.map(|_| true), if people == Some("others") { "over others, so a category of subpart D has to be met: see below" } else { "over no one, or only over people who take part or are covered" }, "", "People:");
    if people == Some("others") {
        category(f, &mut r)?;
    }
    put("107.39", r);
    let mut r = Rules::default();
    match vehicles {
        None => r.say("107.145 Over moving vehicles", None, "", "", "Moving vehicles:"),
        Some("none") => r.say("107.145 Over moving vehicles", Some(true), "none", "", ""),
        Some(how) => {
            let closed = f.pick("site", &["open", "closed"])?.map(|s| s == "closed").zip(f.flag("on notice")?).map(|(s, n)| s && n);
            // Categories 1 to 3 need a closed site with notice, or no sustained flight. Category 4 has its own papers.
            if f.pick("category", &["1", "2", "3", "4"])? == Some("4") {
                r.say("107.145(c) Over moving vehicles", f.flag("manual allows vehicles")?, "its operating limitations do not prohibit flight over people in moving vehicles", "its operating limitations prohibit flight over people in moving vehicles", "Manual allows vehicles:");
            } else {
                let ok = if how == "passing" { Some(true) } else { closed };
                r.say("107.145 Over moving vehicles", ok, "no sustained flight over them, or a closed site with everyone on notice", "it needs a closed site with everyone on notice, or no sustained flight over moving vehicles", "Site: and On notice:");
            }
            // 107.145(a) asks for the category too, and a waiver of 107.39 does not take that away.
            if people != Some("others") || papers.iter().any(|p| p.section == "107.39") {
                category(f, &mut r)?;
            }
        }
    }
    put("107.145", r);

    let class = f.pick("airspace", &["G", "E", "E surface", "D", "C", "B", "prohibited", "restricted"])?;
    let permission = papers.iter().find(|p| p.section.is_empty());
    let allowed = permission.map_or(String::new(), |p| format!("permission {} from {} to {}: its height and conditions were not read", p.name, p.from, p.to));
    let area = matches!(class, Some("prohibited" | "restricted"));
    let mut r = Rules::default();
    if area {
        r.say("107.45 Prohibited or restricted area", Some(permission.is_some()), &allowed, "permission of the using or controlling agency is needed for the day, and there is no waiver", "");
        put("", r);
    } else {
        let free = matches!(class, Some("G" | "E"));
        r.say("107.41 Airspace", class.map(|_| free || permission.is_some()), if free { "no authorization is needed in this airspace" } else { &allowed }, "authorization from air traffic control is needed for the day", "Airspace:");
        put("107.41", r);
    }

    let mut r = Rules::default();
    let speed = f.amount("speed", calc::speed)?;
    let kt = 1852. / 3600.;
    let text = speed.map_or(String::new(), |v| format!("{} kt over ground, limit 87 kt", num(v / kt)));
    r.say("107.51(a) Speed", speed.map(|v| !field::over(v, 87. * kt)), &text, &text, "Speed:");
    let height = f.amount("height", calc::length)?;
    let beside = match f.line("structure") {
        Some(l) => {
            l.want(2, "Structure: 60 m | 50 m")?;
            Some((at_least_0(calc::length(&l.f[0]), l.n)?, at_least_0(calc::length(&l.f[1]), l.n)?))
        }
        None => None,
    };
    let limit = beside.filter(|b| !field::over(b.1, 400. * FOOT)).map_or(400. * FOOT, |b| b.0 + 400. * FOOT);
    let text = height.map_or(String::new(), |h| format!("{} ft above ground, limit {} ft{}", num(h / FOOT), num(limit / FOOT), if beside.is_some_and(|b| field::over(b.1, 400. * FOOT)) { " (the structure is more than 400 ft away)" } else { "" }));
    r.say("107.51(b) Altitude", height.map(|h| !field::over(h, limit)), &text, &text, "Height:");
    let sight = f.amount("visibility", calc::length)?;
    let text = sight.map_or(String::new(), |v| format!("{} statute miles, at least 3 are needed", num(v / MILE)));
    r.say("107.51(c) Visibility", sight.map(|v| !field::under(v, 3. * MILE)), &text, &text, "Visibility:");
    let (mut ok, mut text, mut unclear) = (None, String::new(), false);
    if let Some(l) = f.line("clouds") {
        if l.f.len() == 1 && l.f[0].eq_ignore_ascii_case("none") {
            (ok, text) = (Some(true), "no clouds".to_string());
        } else {
            l.want(2, "Clouds: 2000 ft | 1 km, or Clouds: none")?;
            let base = at_least_0(calc::length(&l.f[0]), l.n)?;
            let aside = if l.f[1] == "-" { None } else { Some(at_least_0(calc::length(&l.f[1]), l.n)?) };
            if let Some(h) = height {
                let below = !field::under(base - h, 500. * FOOT);
                let far = aside.map(|d| !field::under(d, 2000. * FOOT));
                // The paragraph joins the two distances with "and". With one of them alone a person has to read it.
                (ok, unclear) = match (below, far) {
                    (true, None | Some(true)) => (Some(true), false),
                    (false, Some(false)) => (Some(false), false),
                    (false, None) => (None, false),
                    (true, Some(false)) | (false, Some(true)) => (Some(false), true),
                };
                text = format!("{} ft below the base{}. Needed: 500 ft below the cloud and 2000 ft to its side", num((base - h) / FOOT), aside.map_or(String::new(), |d| format!(", {} ft to the side", num(d / FOOT))));
            }
        }
    }
    if unclear && !papers.iter().any(|p| p.section == "107.51") {
        r.checks.push(Check::new("107.51(d) Clouds", Res::Not, format!("{text}. Only one of the two is met")));
    } else {
        r.say("107.51(d) Clouds", ok, &text, &text, "Clouds: with the base and the distance to the side, and Height:");
    }
    put("107.51", r);
    Ok(all)
}

/// 107.15 to .49 without a waiver: the crew, the aircraft and the place, on the day of the flight.
fn before_flight(f: &Facts, date: NaiveDate, r: &mut Rules) -> Result<(), String> {
    // Both have to be yes. One no is enough to fail, and one that is missing is never a pass.
    let both = |a: Option<bool>, b: Option<bool>| match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    };
    let day_of = |key: &str| -> Result<Option<NaiveDate>, String> { f.one(key)?.map(|(v, n)| day(v, n)).transpose() };
    let inspected = day_of("inspected")?;
    let ok = both(inspected.map(|d| d == date), f.flag("safe condition")?);
    let text = inspected.map_or(String::new(), |d| format!("checked on {d}, "));
    r.say("107.15 Condition for safe operation", ok, &format!("{text}in a condition for safe operation"), &format!("{text}and the rule asks for a check before each flight, on {date}, that finds the aircraft safe"), "Inspected: with the day of the flight, and Safe condition:");
    r.say("107.17 Medical condition", f.flag("crew fit")?, "the crew has no condition that makes the flight unsafe, as stated", "a person with such a condition may not take part", "Crew fit:");
    let who = f.reference("pilot in command")?;
    let plan = f.reference("lost control")?;
    let ok = both(both(who.as_ref().map(Option::is_some), f.flag("can direct")?), plan.as_ref().map(Option::is_some));
    let text = format!("{} is responsible. When control is lost: {}", who.clone().flatten().unwrap_or_default(), plan.clone().flatten().unwrap_or_default());
    r.say("107.19 Remote pilot in command", ok, &text, "one person has to be named, has to be able to direct the aircraft, and has to make sure that it does not become an undue hazard when control is lost", "Pilot in command:, Can direct: and Lost control:");
    let drops = f.pick("drops", &["none", "safe", "hazard"])?;
    let ok = both(drops.map(|d| d != "hazard"), f.flag("careless")?.map(|x| !x));
    r.say("107.23 Hazardous operation", ok, "nothing in the plan endangers others, and nothing is dropped that is a hazard, as stated", "the plan endangers others, or drops an object that is a hazard, and there is no waiver", "Drops: and Careless:");
    let hours = f.one("hours since alcohol")?.map(|(v, n)| if v.eq_ignore_ascii_case("none") { Ok(None) } else { calc::number(v).filter(|h| *h >= 0.).map(Some).ok_or_else(|| format!("line {n}: Hours since alcohol: a number of hours, or none")) }).transpose()?;
    // 91.17(a)(1): not within 8 hours, so 8 hours exactly are still inside.
    let sober = hours.map(|h: Option<f64>| h.is_none_or(|h| h > 8.));
    let ok = both(both(sober, f.flag("under influence")?.map(|x| !x)), f.flag("drugs on board")?.map(|x| !x));
    let text = match hours { Some(Some(h)) => format!("{} hours since alcohol, more than 8 are needed", num(h)), Some(None) => "no alcohol".to_string(), None => String::new() };
    r.say("107.27 Alcohol or drugs", ok, &format!("{text}. The crew is not under the influence, and no drugs are on board, as stated"), &format!("{text}. 91.17 and 91.19: more than 8 hours, not under the influence, less than 0.04, and no drugs on board"), "Hours since alcohol:, Under influence: and Drugs on board:");
    let airport = f.pick("airport", &["none", "clear", "interferes"])?;
    r.say("107.43 Near airports", airport.map(|a| a != "interferes"), "no traffic of an airport, heliport or seaplane base is disturbed, as stated", "the flight may not disturb the traffic of an airport, heliport or seaplane base, and there is no waiver", "Airport:");

    let read = match f.line("notices read") {
        Some(l) => {
            l.want(2, "Notices read: 2026-12-24 | SOURCE")?;
            Some((day(&l.f[0], l.n)?, l.f[1].clone()))
        }
        None => None,
    };
    let found = f.reference("restriction")?;
    let leave = match f.line("restriction permission") {
        Some(l) => {
            l.want(3, "Restriction permission: REFERENCE | 2026-01-01 | 2026-12-31")?;
            let (from, to) = (day(&l.f[1], l.n)?, day(&l.f[2], l.n)?);
            if from > to {
                return Err(format!("line {}: it ends before it begins", l.n));
            }
            (from..=to).contains(&date).then(|| l.f[0].clone())
        }
        None => None,
    };
    let name = "107.47 Temporary restrictions";
    match (&read, &found) {
        (_, Some(Some(x))) => match &leave {
            // The permission is for this one only. What else came into force on the day only the notices of the day tell.
            Some(_) if !read.as_ref().is_some_and(|d| d.0 == date) => r.checks.push(Check::new(name, Res::Not, format!("there is a permission for {x}, and the notices were not read on {date}, so whether there is another restriction is not known. Enter Notices read:"))),
            Some(p) => r.say(name, Some(true), &format!("{x}, with permission {p}: its conditions were not read"), "", ""),
            None => r.say(name, Some(false), "", &format!("{x} is in force there. Do not fly without permission for the day (Restriction permission:)"), ""),
        },
        // Notices change by the hour: what was read on a different day says nothing about this one.
        (Some((d, _)), Some(None)) if *d != date => r.checks.push(Check::new(name, Res::Not, format!("the notices were read on {d}. Read them again on {date}, just before the flight"))),
        (Some((d, source)), Some(None)) => r.say(name, Some(true), &format!("none in the notices of {source}, read on {d}, as stated"), "", ""),
        _ => r.say(name, None, "", "", "Notices read: and Restriction:"),
    }

    for (name, key, good, bad) in [
        ("107.49(a) Site", "site assessed", "weather, airspace, people and property on the ground, and other hazards were looked at", "the weather, the airspace, people and property on the ground and other hazards have to be looked at before the flight"),
        ("107.49(b) Crew", "crew briefed", "everyone knows the conditions, the emergency procedures, the roles and the hazards", "everyone who takes part has to be told the conditions, the emergency procedures, the roles and the hazards"),
        ("107.49(c) Links", "links work", "all control links work", "all links between the ground station and the aircraft have to work"),
        ("107.49(d) Power", "power enough", "enough for the planned time", "there has to be enough power for the planned time"),
        ("107.49(e) Load", "load secured", "what is attached or carried is secure and does not harm the control of the aircraft", "what is attached or carried has to be secure and may not harm the control of the aircraft"),
    ] {
        let colon = format!("{}{}:", key[..1].to_uppercase(), &key[1..]);
        r.say(name, f.flag(key)?, good, bad, &colon);
    }
    Ok(())
}

/// The last day on which a test or training still counts: the end of the 24th month after its month.
fn good_until(t: NaiveDate) -> Option<NaiveDate> {
    t.with_day(1)?.checked_add_months(Months::new(25))?.pred_opt()
}
