//! Rows 51 and 56, part 107 of 14 CFR. The limits are those of the rule (law.cornell.edu/cfr/text/14/part-107, read on
//! 2026-12-24): 400 ft, 87 kt, 3 statute miles, 500 ft and 2000 ft of clouds, 0.55 lb, 24 calendar months. All missions are MADE
//! BY THIS TEST. By hand: 120 m = 393.7 ft, 130 m = 426.5 ft, 44.7 m/s = 86.9 kt, 45 m/s = 87.5 kt, 0.55 lb = 249.5 g.

mod round9_common;
use round9_common::*;
use serde_json::Value;

const DAY: &str = "Certificate: yes\nTraining: 2024-12-10\nRegistered: yes\nRemote ID: yes\nMass: 1.2 kg\nHazardous material: no\nProperty for hire: no\nAircraft per person: 1\nLight: day\nLine of sight: yes\nObserver: no\nHeight: 120 m\nSpeed: 44.7 m/s\nVisibility: 3 sm\nClouds: 900 ft | -\nAirspace: G\nFrom: ground\nPeople: taking part\nMoving vehicles: none\nPilot in command: A. Pilot\nCan direct: yes\nLost control: return at 30 m, then land\nCrew fit: yes\nHours since alcohol: none\nUnder influence: no\nDrugs on board: no\nDrops: none\nCareless: no\nOther aircraft: way given\nAirport: none\nNotices read: 2026-12-24 | the FAA page of notices\nRestriction: none\nInspected: 2026-12-24\nSafe condition: yes\nSite assessed: yes\nCrew briefed: yes\nLinks work: yes\nPower enough: yes\nLoad secured: yes\n";

/// A mission with some lines replaced or added, and the count at its end.
fn mission(change: &[(&str, &str)]) -> String {
    let mut lines: Vec<String> = DAY.lines().map(String::from).collect();
    for (key, line) in change {
        lines.retain(|l| key.is_empty() || !l.starts_with(&format!("{key}:")));
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    format!("{}\nEnd: {}\n", lines.join("\n"), lines.len())
}

fn ask(change: &[(&str, &str)]) -> (Option<i32>, String, Value) {
    run(&["part107"], &[("m.txt", mission(change).as_str())], &["m.txt", "--date", "2026-12-24"])
}

/// The names of the checks that did not pass.
fn open(j: &Value) -> Vec<String> {
    j["open"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

#[test]
fn row_56_a_mission_is_held_to_each_rule_of_part_107() {
    let (code, words, j) = ask(&[]);
    assert_eq!(code, Some(0), "{words}");
    assert!(open(&j).is_empty());
    // One line changed at a time: exactly the rule that it breaks is named.
    for (key, line, rule) in [
        ("Certificate", "Certificate: no", "107.12 Certificate"),
        ("Training", "Training: 2024-11-30", "107.65 Recent knowledge"),
        ("Registered", "Registered: no", "107.13 Registration"),
        ("Remote ID", "Remote ID: no", "89.105 Remote ID"),
        ("Mass", "Mass: 55 lb", "107.3 Mass"),
        ("Hazardous material", "Hazardous material: yes", "107.36 Hazardous material"),
        ("Aircraft per person", "Aircraft per person: 2", "107.35 One aircraft at a time"),
        ("Line of sight", "Line of sight: no", "107.31 Line of sight"),
        ("Height", "Height: 130 m\nClouds: none", "107.51(b) Altitude"),
        ("Speed", "Speed: 45 m/s", "107.51(a) Speed"),
        ("Visibility", "Visibility: 2.9 sm", "107.51(c) Visibility"),
        ("Clouds", "Clouds: 850 ft | 1900 ft", "107.51(d) Clouds"),
        ("Airspace", "Airspace: D", "107.41 Airspace"),
        ("Airspace", "Airspace: restricted", "107.45 Prohibited or restricted area"),
        ("From", "From: moving vehicle", "107.25 From a moving vehicle"),
        ("Safe condition", "Safe condition: no", "107.15 Condition for safe operation"),
        ("Inspected", "Inspected: 2026-12-23", "107.15 Condition for safe operation"),
        ("Crew fit", "Crew fit: no", "107.17 Medical condition"),
        ("Pilot in command", "Pilot in command: none", "107.19 Remote pilot in command"),
        ("Can direct", "Can direct: no", "107.19 Remote pilot in command"),
        ("Lost control", "Lost control: none", "107.19 Remote pilot in command"),
        ("Drops", "Drops: hazard", "107.23 Hazardous operation"),
        ("Careless", "Careless: yes", "107.23 Hazardous operation"),
        ("Hours since alcohol", "Hours since alcohol: 8", "107.27 Alcohol or drugs"),
        ("Under influence", "Under influence: yes", "107.27 Alcohol or drugs"),
        ("Drugs on board", "Drugs on board: yes", "107.27 Alcohol or drugs"),
        ("Other aircraft", "Other aircraft: not sure", "107.37 Other aircraft"),
        ("Airport", "Airport: interferes", "107.43 Near airports"),
        ("Restriction", "Restriction: FDC 4/1234", "107.47 Temporary restrictions"),
        ("Site assessed", "Site assessed: no", "107.49(a) Site"),
        ("Crew briefed", "Crew briefed: no", "107.49(b) Crew"),
        ("Links work", "Links work: no", "107.49(c) Links"),
        ("Power enough", "Power enough: no", "107.49(d) Power"),
        ("Load secured", "Load secured: no", "107.49(e) Load"),
        ("Moving vehicles", "Moving vehicles: sustained\nSite: open\nOn notice: no\nCategory: 1\nExposed rotating parts: no\nAssembly: none", "107.145 Over moving vehicles"),
    ] {
        let (code, words, j) = if line.contains('\n') {
            // Category 1 is for 0.55 lb, so the mass goes down with it.
            let more: Vec<(&str, &str)> = std::iter::once((key, "")).chain([("Mass", "Mass: 240 g")]).chain(line.split('\n').map(|l| ("", l))).collect();
            let more: Vec<(&str, &str)> = more.into_iter().map(|(k, l)| if k.is_empty() { (l.split(':').next().unwrap(), l) } else { (k, l) }).collect();
            ask(&more)
        } else {
            ask(&[(key, line)])
        };
        assert_eq!(code, Some(3), "{line}: {words}");
        assert_eq!(open(&j), [rule], "{line}: {words}");
        assert_eq!(check(&j, rule)["result"], "FAIL");
    }
    // A line that is missing is never a pass.
    for key in ["Certificate", "Training", "Light", "Airspace", "People", "Clouds", "Height", "Observer", "Moving vehicles", "From", "Inspected", "Safe condition", "Crew fit", "Pilot in command", "Can direct", "Lost control", "Drops", "Careless", "Hours since alcohol", "Under influence", "Drugs on board", "Other aircraft", "Airport", "Notices read", "Restriction", "Site assessed", "Crew briefed", "Links work", "Power enough", "Load secured"] {
        let (code, words, j) = ask(&[(key, "")]);
        assert_eq!(code, Some(5), "{key}: {words}");
        assert!(!open(&j).is_empty());
    }
}

#[test]
fn a_restriction_is_held_to_the_notices_of_the_day() {
    // Notices of the day before say nothing about this day.
    let (code, words, j) = ask(&[("Notices read", "Notices read: 2026-12-23 | the FAA page")]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(open(&j), ["107.47 Temporary restrictions"]);
    // One that is in force: only with a permission that counts on the day.
    let there = ("Restriction", "Restriction: FDC 4/1234");
    for (to, code) in [("2026-12-24", 0), ("2026-12-23", 3)] {
        let line = format!("Restriction permission: P-1 | 2026-12-01 | {to}");
        assert_eq!(ask(&[there, ("Restriction permission", line.as_str())]).0, Some(code), "{to}");
    }
    // A permission for that one says nothing of another that came into force on the day: the notices have to be of the day.
    for notices in ["", "Notices read: 2026-12-23 | the FAA page"] {
        let (code, words, j) = ask(&[there, ("Restriction permission", "Restriction permission: P-1 | 2026-12-01 | 2026-12-24"), ("Notices read", notices)]);
        assert_eq!(code, Some(5), "{words}");
        assert_eq!(open(&j), ["107.47 Temporary restrictions"]);
    }
    // A waiver exists for 107.37 and not for 107.43 or 107.47.
    assert_eq!(ask(&[("Waiver", "Waiver: 107.43 | W-6 | 2026-01-01 | 2026-12-31")]).0, Some(2));
    assert_eq!(ask(&[("Hours since alcohol", "Hours since alcohol: 8.5")]).0, Some(0));
    for bad in [("Hours since alcohol", "Hours since alcohol: long"), ("Notices read", "Notices read: today | FAA"), ("Drops", "Drops: maybe"), ("Hours since alcohol", "Hours since alcohol: -1")] {
        assert_eq!(ask(&[bad]).0, Some(2), "{bad:?}");
    }
}

#[test]
fn what_makes_a_mission_allowed_is_counted() {
    // Beside a structure of 60 m: up to 400 ft above it.
    assert_eq!(ask(&[("Height", "Height: 130 m"), ("Structure", "Structure: 60 m | 50 m"), ("Clouds", "Clouds: none")]).0, Some(0));
    assert_eq!(ask(&[("Height", "Height: 130 m"), ("Structure", "Structure: 60 m | 130 m"), ("Clouds", "Clouds: none")]).0, Some(3));
    // The rule asks for 500 ft below and 2000 ft to the side: one of them alone is no pass, and both are.
    for (clouds, code) in [("850 ft | 2000 ft", 5), ("900 ft | 1900 ft", 5), ("900 ft | 2000 ft", 0), ("850 ft | -", 5)] {
        let line = format!("Clouds: {clouds}");
        assert_eq!(ask(&[("Clouds", line.as_str())]).0, Some(code), "{clouds}");
    }
    assert_eq!(ask(&[("Clouds", "Clouds: 850 ft | 2000 ft"), ("Waiver", "Waiver: 107.51 | W-5 | 2026-01-01 | 2026-12-31")]).0, Some(0));
    // Night: the light, and a waiver for a flight without it.
    let dark = ("Light", "Light: night");
    assert_eq!(ask(&[dark, ("Anti-collision light", "Anti-collision light: yes")]).0, Some(0));
    assert_eq!(ask(&[dark]).0, Some(5));
    let no = ("Anti-collision light", "Anti-collision light: no");
    assert_eq!(ask(&[dark, no]).0, Some(3));
    let (code, words, _) = ask(&[dark, no, ("Waiver", "Waiver: 107.29 | W-1 | 2026-01-01 | 2026-12-31")]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("Waiver W-1") && words.contains("conditions were not read"), "{words}");
    // A waiver that has ended, and one of a rule that has none.
    assert_eq!(ask(&[dark, no, ("Waiver", "Waiver: 107.29 | W-1 | 2026-01-01 | 2026-12-23")]).0, Some(3));
    assert_eq!(ask(&[("Waiver", "Waiver: 107.36 | W-2 | 2026-01-01 | 2026-12-31")]).0, Some(2));
    // Beyond line of sight with a waiver, but not with the goods of others for hire.
    let far = [("Line of sight", "Line of sight: no"), ("Waiver", "Waiver: 107.31 | W-3 | 2026-01-01 | 2026-12-31")];
    assert_eq!(ask(&far).0, Some(0));
    assert_eq!(ask(&[far[0], far[1], ("Property for hire", "Property for hire: yes")]).0, Some(3));
    assert_eq!(ask(&[far[0], far[1], ("Property for hire", "")]).0, Some(5));
    assert_eq!(ask(&[("Airspace", "Airspace: D"), ("Permission", "Permission: ATC-9 | 2026-12-24 | 2026-12-24")]).0, Some(0));
    // Over others: a category is needed.
    let (code, words, j) = ask(&[("People", "People: others")]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(open(&j), ["107.39 Category"]);
    for bad in [("Light", "Light: dusk"), ("Mass", "Mass: 1.2"), ("Height", "Height: -5 m"), ("Training", "Training: 12/10/2024"), ("Speed", "Speed: nan m/s")] {
        assert_eq!(ask(&[bad]).0, Some(2), "{bad:?}");
    }
}

#[test]
fn over_moving_vehicles_the_category_stays_with_a_waiver_for_people() {
    let base = [("People", "People: others"), ("Category", "Category: 2"), ("Exposed rotating parts", "Exposed rotating parts: no"), ("Declaration", "Declaration: none"), ("Label", "Label: yes"), ("Defects", "Defects: no"), ("Assembly", "Assembly: none"), ("Waiver", "Waiver: 107.39 | W-4 | 2026-01-01 | 2026-12-31")];
    let with = |line| ask(&[&base[..], &[("Moving vehicles", line)]].concat());
    assert_eq!(with("Moving vehicles: none").0, Some(0));
    let (code, words, _) = with("Moving vehicles: passing");
    assert_eq!(code, Some(3), "{words}");
    // Category 4: its manual has to allow flight over vehicles as well.
    let four = [("Moving vehicles", "Moving vehicles: passing"), ("Category", "Category: 4"), ("Airworthiness certificate", "Airworthiness certificate: C-7"), ("Manual allows", "Manual allows: yes"), ("Maintenance", "Maintenance: yes"), ("Assembly", "Assembly: none")];
    assert_eq!(ask(&four).0, Some(5));
    for (line, code) in [("Manual allows vehicles: yes", 0), ("Manual allows vehicles: no", 3)] {
        assert_eq!(ask(&[&four[..], &[("Manual allows vehicles", line)]].concat()).0, Some(code), "{line}");
    }
}

fn over(text: &str) -> (Option<i32>, String, Value) {
    let lines = text.lines().count();
    run(&["overpeople"], &[("a.txt", format!("{text}End: {lines}\n").as_str())], &["a.txt"])
}

#[test]
fn row_51_an_aircraft_is_held_to_its_category_for_flight_over_people() {
    let one = "Category: 1\nMass: 249 g\nExposed rotating parts: no\nAssembly: none\n";
    let two = "Category: 2\nMass: 900 g\nExposed rotating parts: no\nDeclaration: DOC-1\nLabel: yes\nDefects: no\nAssembly: sustained\nRemote ID: yes\n";
    let three = "Category: 3\nExposed rotating parts: no\nDeclaration: DOC-1\nLabel: yes\nDefects: no\nAssembly: none\nSite: open\nOn notice: no\nSustained: no\n";
    let four = "Category: 4\nAirworthiness certificate: C-7\nManual allows: yes\nMaintenance: yes\nAssembly: passing\n";
    for text in [one, two, three, four] {
        let (code, words, _) = over(text);
        assert_eq!(code, Some(0), "{text}{words}");
    }
    for (text, from, to, rule) in [
        (one, "249 g", "250 g", "107.110(a)(1) Mass"),
        (one, "parts: no", "parts: yes", "107.110(a)(2) Rotating parts"),
        (two, "DOC-1", "none", "107.115(a)(2) Declaration of compliance"),
        (two, "Label: yes", "Label: no", "107.115(a)(3) Label"),
        (two, "Defects: no", "Defects: yes", "107.120(a)(3) Defects"),
        (two, "ID: yes", "ID: no", "107.115(b) Assemblies"),
        (three, "Assembly: none", "Assembly: passing", "107.125(b) Assemblies"),
        (three, "Sustained: no", "Sustained: yes", "107.125(c) Where and how long"),
        (four, "C-7", "none", "107.140(b)(1) Airworthiness certificate"),
        (four, "allows: yes", "allows: no", "107.140(b)(2) Flight manual"),
    ] {
        let (code, words, j) = over(&text.replace(from, to));
        assert_eq!(code, Some(3), "{to}: {words}");
        assert_eq!(check(&j, rule)["result"], "FAIL", "{words}");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), 1, "{words}");
        // The same line left out.
        let without: String = text.lines().filter(|l| !l.contains(from)).map(|l| format!("{l}\n")).collect();
        assert_eq!(over(&without).0, Some(5), "{from}");
    }
    // Sustained flight at a closed site where everyone knows.
    assert_eq!(over(&three.replace("Sustained: no", "Sustained: yes").replace("open", "closed").replace("notice: no", "notice: yes")).0, Some(0));
    // 0.5 x 0.249 x 10^2 = 12.45 J = 9.183 foot-pounds.
    let (code, words, _) = over(&format!("{one}Impact speed: 10 m/s\n"));
    assert!(code == Some(0) && words.contains("12.45 J = 9.1826 foot-pounds"), "{words}");
    assert_eq!(over("Category: 5\n").0, Some(2));
}
