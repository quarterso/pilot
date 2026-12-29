//! Three wrong answers that people who tried Pilot found: the first motor of a rocket file was flown and not the one of its default
//! configuration (P3), numbers that the autopilot marks as not valid stood in the facts of a flight (P4), and an aircraft with a
//! percent where its file wants a part of 1 climbed at 870 m/s and that was "fine" (P6).

mod round9_common;
use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use round9_common::*;
use serde_json::Value;

const ROCKET: &str = include_str!("../samples/first-rocket.ork");
const DEFAULT: &str = "<motorconfiguration configid=\"c6-5\" default=\"true\">";
const OWN: &str = "<motor configid=\"c6-5\">";

fn motor(id: &str, name: &str, delay: &str) -> String {
    format!("<motor configid=\"{id}\"><type>single</type><manufacturer>Estes</manufacturer><designation>{name}</designation><diameter>0.018</diameter><length>0.07</length><delay>{delay}</delay></motor>")
}

/// The first rocket with two more configurations. The motors of both stand before its own D12, which is the default.
fn three() -> String {
    assert!(ROCKET.matches(DEFAULT).count() == 1 && ROCKET.matches(OWN).count() == 1);
    let more = "<motorconfiguration configid=\"small\"><name>School field</name><stage number=\"0\" active=\"true\"/></motorconfiguration><motorconfiguration configid=\"b\"><stage number=\"0\" active=\"true\"/></motorconfiguration>";
    ROCKET.replace(DEFAULT, &format!("{more}{DEFAULT}")).replace(OWN, &format!("{}{}{OWN}", motor("small", "C6", "3.0"), motor("b", "B6", "4.0")))
}

/// The same rocket with the C6 of `three` as its only motor.
fn small() -> String {
    ROCKET.replace("<designation>D12<", "<designation>C6<").replace("<delay>5.0<", "<delay>3.0<")
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}

// ---------- P3, the motor of a rocket file

/// Nothing to work out by hand: with the D12 in it, it is the rocket of the sample, so each command gives the answer it gives for
/// the sample. The C6 that stands first in the file has 8.8 Ns and the D12 16.8, so it flies far lower.
#[test]
fn p3_the_default_configuration_is_flown_and_not_the_first_motor() {
    let d = folder();
    put(&d, &[("one.ork", ROCKET), ("three.ork", &three()), ("small.ork", &small())]);
    let (code, words, one) = once(&d, &["rocket"], &["one.ork"]);
    assert_eq!((code, text(&one["motor"])), (Some(0), "D12"), "{words}");
    let height = |f: &str| number(&once(&d, &["rocket"], &[f]).2["height_m"]);
    assert!(height("small.ork") < 0.7 * height("one.ork"));
    let (code, words, j) = once(&d, &["rocket"], &["three.ork"]);
    assert_eq!((code, text(&j["motor"])), (Some(0), "D12"), "{words}");
    assert_eq!((&j["height_m"], &j["on_the_pad_kg"], &j["checks"]), (&one["height_m"], &one["on_the_pad_kg"], &one["checks"]));
    // It is named, and so are the others and the way to one of them.
    assert_eq!((text(&j["configuration"]["id"]), j["configuration"]["default"].as_bool()), ("c6-5", Some(true)), "{j:#}");
    assert_eq!(j["other_configurations"].as_array().map(|v| v.iter().map(|c| text(&c["id"])).collect::<Vec<_>>()), Some(vec!["small", "b"]));
    let said = String::from_utf8(ask(&d, &["rocket"], &["three.ork"]).stdout).unwrap();
    assert!(said.contains("c6-5") && said.contains("the default of the file") && said.contains("2 others") && said.contains("small (School field)") && said.contains("--config"), "{said}");
    // The table of the flight, the balance, the search for a better design, and the same rocket beside itself.
    assert!(ask(&d, &["rocket"], &["three.ork", "--csv"]).stdout == ask(&d, &["rocket"], &["one.ork", "--csv"]).stdout, "another flight");
    let (a, b) = (once(&d, &["cpcg"], &["one.ork"]).2, once(&d, &["cpcg"], &["three.ork"]).2);
    assert_eq!(a["now"], b["now"], "the motor weighs something");
    let vary = ["--for", "altitude", "--vary", "Fins | height | 40 mm | 44 mm", "--min-stability", "0.5", "--min-rod-speed", "5 m/s", "--max-landing", "9 m/s"];
    let best = |f: &str| number(&once(&d, &["optimise"], &[&[f][..], &vary].concat()).2["altitude_m"]);
    assert_eq!(best("one.ork"), best("three.ork"));
    let o = ask(&d, &["rocket"], &["one.ork", "--against", "three.ork"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
}

/// The flight is the simulation of the D12 with two seconds on the pad before it. Against the design it is off by nothing, and
/// against the C6, with about half the impulse, by far more than 5 %.
#[test]
fn p3_a_flight_is_held_against_the_default_motor() {
    let d = folder();
    put(&d, &[("one.ork", ROCKET), ("three.ork", &three())]);
    let table = String::from_utf8(ask(&d, &["rocket"], &["one.ork", "--csv"]).stdout).unwrap();
    let mut log = String::from("time_s,altitude_m\n");
    (0..40).for_each(|i| log += &format!("{:.2},0\n", 0.05 * f64::from(i)));
    for row in table.lines().skip(1) {
        let v: Vec<f64> = row.split(',').map(|x| x.parse().unwrap()).collect();
        log += &format!("{:.2},{:.3}\n", v[0] + 2., v[1]);
    }
    put(&d, &[("f.csv", &log)]);
    let (code, words, j) = once(&d, &["launch"], &["f.csv", "--against", "three.ork", "--within", "Apogee: 5 %"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Apogee")["off_percent"], 0., 1.);
    let said = String::from_utf8(ask(&d, &["launch"], &["f.csv", "--against", "three.ork"]).stdout).unwrap();
    assert!(said.contains("with the motor D12") && said.contains("2 others") && said.contains("--config"), "{said}");
    // Whoever flew the C6 names it.
    let (code, words, j) = once(&d, &["launch"], &["f.csv", "--against", "three.ork", "--config", "small", "--within", "Apogee: 5 %"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(number(&check(&j, "Apogee")["off_percent"]) > 40., "{words}");
    for bad in [&["f.csv", "--against", "three.ork", "--config", "none"][..], &["f.csv", "--config", "small"], &["f.csv", "--against", "f.csv", "--config", "small"]] {
        assert_eq!(once(&d, &["launch"], bad).0, Some(2), "{bad:?}");
    }
}

#[test]
fn p3_another_configuration_is_flown_when_it_is_named() {
    let d = folder();
    put(&d, &[("three.ork", &three()), ("small.ork", &small())]);
    let (code, words, want) = once(&d, &["rocket"], &["small.ork"]);
    assert_eq!(text(&want["motor"]), "C6", "{words}");
    for name in ["small", "School field"] {
        let (c, words, j) = once(&d, &["rocket"], &["three.ork", "--config", name]);
        assert_eq!((c, text(&j["motor"]), text(&j["configuration"]["id"])), (code, "C6", "small"), "{words}");
        assert_eq!((&j["height_m"], &j["landing_m_s"]), (&want["height_m"], &want["landing_m_s"]));
    }
    assert_eq!(once(&d, &["cpcg"], &["three.ork", "--config", "small"]).2["now"], once(&d, &["cpcg"], &["small.ork"]).2["now"]);
    // A name that is not there is no default: it is refused with the names that are.
    for cmd in ["rocket", "cpcg"] {
        let (code, words, _) = once(&d, &[cmd], &["three.ork", "--config", "large"]);
        assert!(code == Some(2) && words.contains("small") && words.contains("c6-5"), "{words}");
        assert_eq!(once(&d, &[cmd], &["three.ork", "--config"]).0, Some(2));
        assert_eq!(once(&d, &[cmd], &["three.ork", "--config", "b", "--config", "small"]).0, Some(2));
    }
}

/// Files that people have. An older file, or one written by a different program, may mark no default or name no configuration at
/// all, and in OpenRocket the default can be the one without a motor.
#[test]
fn p3_files_without_a_plain_default_are_still_flown() {
    let d = folder();
    let bare = ROCKET.replace(&format!("{DEFAULT}<stage number=\"0\" active=\"true\"/></motorconfiguration>"), "");
    assert!(!bare.contains("motorconfiguration"));
    let empty = three().replace(DEFAULT, "<motorconfiguration configid=\"none\" default=\"true\"><stage number=\"0\" active=\"true\"/></motorconfiguration><motorconfiguration configid=\"c6-5\">");
    put(&d, &[("one.ork", ROCKET), ("bare.ork", &bare), ("unmarked.ork", &three().replace(" default=\"true\"", "")), ("empty.ork", &empty), ("small.ork", &small())]);
    let (one, c6) = (once(&d, &["rocket"], &["one.ork"]), once(&d, &["rocket"], &["small.ork"]));
    let bare = once(&d, &["rocket"], &["bare.ork"]);
    assert_eq!((bare.0, &bare.2["height_m"]), (Some(0), &one.2["height_m"]), "{}", bare.1);
    // One configuration: no word about others.
    let said = String::from_utf8(ask(&d, &["rocket"], &["one.ork"]).stdout).unwrap();
    assert!(!said.contains("--config") && !said.contains("onfiguration"), "{said}");
    for (file, why) in [("unmarked.ork", "marks no default"), ("empty.ork", "the default of the file has none")] {
        let (code, words, j) = once(&d, &["rocket"], &[file]);
        assert_eq!((code, &j["height_m"]), (c6.0, &c6.2["height_m"]), "{words}");
        let said = String::from_utf8(ask(&d, &["rocket"], &[file]).stdout).unwrap();
        assert!(said.contains(why), "{said}");
    }
}

/// The motor tube a second time, `up` metres further from the back, with these motors in it.
fn tube(up: &str, motors: &str) -> String {
    let (a, b) = (ROCKET.find("<innertube>").unwrap(), ROCKET.find("</innertube>").unwrap() + "</innertube>".len());
    let own = &ROCKET[a..b];
    let (m, n) = (own.find(OWN).unwrap(), own.find("</motor>").unwrap() + "</motor>".len());
    format!("{}{motors}{}", &own[..m], &own[n..]).replace("Motor tube", "Second tube").replace(">0.003</axialoffset>", &format!(">{up}</axialoffset>")).replace(">0.003</position>", &format!(">{up}</position>"))
}

/// One configuration with motors in two tubes: one of the two was flown, and nothing said so. And where the second tube is for a
/// different configuration, the motor stands in its own tube, however the file orders the two: 197 mm between them.
#[test]
fn p3_a_motor_stands_in_its_own_tube_and_two_are_not_one() {
    let d = folder();
    let end = ROCKET.find("</innertube>").unwrap() + "</innertube>".len();
    let behind = |t: &str| format!("{}{t}{}", &ROCKET[..end], &ROCKET[end..]);
    let start = ROCKET.find("<innertube>").unwrap();
    let front = |t: &str| format!("{}{t}{}", &ROCKET[..start], &ROCKET[start..]);
    let other = tube("-0.194", &motor("small", "C6", "3.0"));
    put(&d, &[("two.ork", &behind(&tube("-0.194", &motor("c6-5", "D12", "5.0")))), ("front.ork", &front(&other)), ("behind.ork", &behind(&other))]);
    let (code, words, _) = once(&d, &["rocket"], &["two.ork"]);
    assert!(code == Some(1) && words.contains("several motors"), "{words}");
    let (a, b) = (once(&d, &["cpcg"], &["front.ork"]), once(&d, &["cpcg"], &["behind.ork"]));
    assert_eq!((a.0, b.0), (Some(0), Some(0)), "{} {}", a.1, b.1);
    close(&a.2["now"]["cg_full_m"], number(&b.2["now"]["cg_full_m"]), 1e-9);
}

// ---------- P4, numbers that the autopilot marks as not valid

/// One sample a second from 0 to 20 s.
fn each(f: impl Fn(usize) -> f64) -> Series {
    Series { t: (0..=20).map(|i| i as f64).collect(), v: (0..=20).map(f).collect() }
}

/// A PX4 in the air from 2 to 18 s that goes north at 5 m/s. At 10 and 11 s its estimate runs away: 82.3 m/s, and 40 m to the side.
/// `flags`: the autopilot marks these two samples as not valid. `all`: it marks every one.
fn px4(flags: bool, all: bool) -> Flight {
    let bad = |i: usize| i == 10 || i == 11;
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    let mut put = |n: &str, s: Series| drop(l.signals.insert(n.into(), s));
    put("vehicle_land_detected.landed", each(|i| f64::from(u8::from(!(2..18).contains(&i)))));
    put("vehicle_local_position.vx", each(|i| if bad(i) { 82.3 } else { 5. }));
    put("vehicle_local_position.vy", each(|_| 0.));
    put("vehicle_local_position.x", each(|i| 5. * i as f64));
    put("vehicle_local_position.y", each(|i| if bad(i) { 40. } else { 0. }));
    put("vehicle_local_position.z", each(|i| if bad(i) { -90. } else { -10. * f64::from(u8::from((2..18).contains(&i))) }));
    if flags {
        for n in ["v_xy_valid", "xy_valid", "z_valid"] {
            put(&format!("vehicle_local_position.{n}"), each(|i| f64::from(u8::from(!all && !bad(i)))));
        }
    }
    Flight::new(l)
}

fn fact<'a>(f: &'a Flight, name: &str) -> Option<&'a str> {
    f.facts.iter().find(|x| x.name == name).map(|x| x.value.as_str())
}

/// By hand: the steps that begin in the air are those from 2 to 18 s, 17 of 5 m. Three of them (from 9, 10 and 11 s) touch a sample that is
/// not valid, so 14 x 5 = 70 m. With them it is 75 + 2 x sqrt(5^2 + 40^2) = 156 m. The highest valid sample is 10 m.
#[test]
fn p4_what_the_autopilot_marks_as_not_valid_is_no_speed_and_no_distance() {
    let f = px4(true, false);
    for (name, want) in [("Max ground speed", "5.0 m/s"), ("Distance", "70 m"), ("Max altitude", "10.0 m")] {
        let got = fact(&f, name).unwrap_or_else(|| panic!("no {name}"));
        assert!(got.starts_with(want) && got.contains("not valid"), "{name}: {got}");
    }
    // Without the flags nobody knows better, and an older log keeps its numbers as they were.
    let f = px4(false, false);
    assert_eq!((fact(&f, "Max ground speed"), fact(&f, "Distance"), fact(&f, "Max altitude")), (Some("82.3 m/s"), Some("156 m"), Some("90.0 m")));
    // None is valid: there is no number, and that is said.
    let f = px4(true, true);
    for name in ["Max ground speed", "Distance", "Max altitude"] {
        assert_eq!(fact(&f, name), None, "{name}");
        assert!(f.not_checked.iter().any(|n| n.starts_with(name)), "{name}: {:?}", f.not_checked);
    }
}

/// 60 m/s at a moment without a fix, and 12 m/s at most with one. A quiet 0 of a receiver that never had a fix is no speed either.
#[test]
fn p4_a_gps_without_a_fix_has_no_speed() {
    let of = |status: &dyn Fn(usize) -> f64| {
        let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
        l.info.insert("firmware".into(), "ArduCopter V4.5.7".into());
        l.signals.insert("GPS.Spd".into(), each(|i| if i == 5 { 60. } else { i.min(12) as f64 }));
        l.signals.insert("GPS.Status".into(), each(status));
        Flight::new(l)
    };
    let f = of(&|i| if i == 5 { 1. } else { 3. });
    assert!(fact(&f, "Max ground speed").is_some_and(|v| v.starts_with("12.0 m/s")), "{:?}", f.facts);
    assert_eq!(fact(&of(&|_| 3.), "Max ground speed"), Some("60.0 m/s"));
    let f = of(&|_| 1.);
    assert!(fact(&f, "Max ground speed").is_none() && f.not_checked.iter().any(|n| n.starts_with("Max ground speed")), "{:?} {:?}", f.facts, f.not_checked);
}

/// The same in the page and in the words of `pilot replay`: at 10 s the log has no valid speed and no valid place, at 5 s it has both.
#[test]
fn p4_a_replay_shows_no_speed_and_no_place_that_is_not_valid() {
    use pilot::ulog::write::{data, header, info_str, msg, subscribe};
    let log = |flags: bool| {
        let mut v = header(0);
        msg(&mut v, b'F', format!("vehicle_local_position:uint64_t timestamp;float x;float y;float z;float vx;float vy;{}", if flags { "bool xy_valid;bool z_valid;bool v_xy_valid;" } else { "" }).as_bytes());
        info_str(&mut v, "sys_name", "PX4");
        subscribe(&mut v, 0, 0, "vehicle_local_position");
        for i in 0..=200u64 {
            let (t, bad) = (i as f32 / 10., (95..=115).contains(&i));
            let row: Vec<u8> = [5. * t, if bad { 40. } else { 0. }, -10., if bad { 82.3 } else { 5. }, 0.].iter().flat_map(|x: &f32| x.to_le_bytes()).collect();
            let marks = if flags { vec![u8::from(!bad); 3] } else { vec![] };
            data(&mut v, 0, &[&(i * 100_000).to_le_bytes()[..], &row, &marks].concat());
        }
        v
    };
    let d = folder();
    std::fs::write(d.join("f.ulg"), log(true)).unwrap();
    std::fs::write(d.join("old.ulg"), log(false)).unwrap();
    let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--at", "10 s"]);
    assert!(code == Some(5) && j["speed_m_s"].is_null() && j["east_north_up_m"].is_null(), "{words}");
    let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--at", "5 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["speed_m_s"], 5., 1e-5);
    close(&j["east_north_up_m"][1], 25., 1e-4);
    // A log without the flags is shown as before.
    let (code, words, j) = once(&d, &["replay"], &["old.ulg", "--at", "10 s"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["speed_m_s"], 82.3, 1e-4);
}

// ---------- P6, an aircraft file with a percent or a thousandth in it

const PLANE: &str = pilot::plane::doc::FIRST;

/// The example aircraft (89 Wh, 0.8 usable, 0.5 efficiency, 420 W) with one line of [power] changed.
fn craft(changes: &[(&str, &str)]) -> String {
    changes.iter().fold(PLANE.to_string(), |t, (a, b)| {
        assert_eq!(t.matches(&format!("\n{a}\n")).count(), 1, "{a}");
        t.replace(&format!("\n{a}\n"), &format!("\n{b}\n"))
    })
}

const REQS: &str = "Require: range >= 10 km\nRequire: climb rate >= 2 m/s\nEnd: 2\n";
const PLAN: [&str; 12] = ["performance", "a.plane", "--stall-margin", "1.3", "--hold", "60 s", "--climb-height", "50 m", "--takeoff-margin", "1.2", "--highest-speed", "20 m/s"];

/// 80 for 80 % gives a hundred times the range, and 50 for 50 % a hundred times the push.
#[test]
fn p6_a_percent_where_the_file_wants_a_part_of_1_is_refused_by_name() {
    for (from, to, name) in [("usable = 0.8", "usable = 80", "usable"), ("efficiency = 0.5", "efficiency = 50", "efficiency"), ("usable = 0.8", "usable = -0.8", "usable"), ("efficiency = 0.5", "efficiency = nan", "efficiency"), ("battery = 89", "battery = -89", "battery"), ("most = 420", "most = inf", "most")] {
        let d = folder();
        put(&d, &[("a.plane", &craft(&[(from, to)])), ("r.txt", REQS)]);
        for (cmd, args) in [("plane", &["a.plane"][..]), ("require", &["r.txt", "a.plane"][..]), ("linear", &["a.plane"][..]), ("testplan", &PLAN[..])] {
            let (code, words, _) = once(&d, &[cmd], args);
            assert!(code == Some(2) && words.contains(name) && words.contains("[power]"), "{cmd}, {to}: {code:?} {words}");
            assert!(!words.contains("fine") && !words.contains("PASS"), "{cmd}, {to}: {words}");
        }
    }
}

/// 89 Wh typed in mWh are 89,000 / 2.5 kg = 35,600 Wh for each kg of the aircraft, and the best batteries hold under 500. 420 W
/// typed in mW push with 210,000 W: over 24.5 N that is a climb of 8,600 m/s, at some 10 m/s of airspeed.
#[test]
fn p6_a_range_and_a_climb_that_cannot_be_are_not_given_and_not_fine() {
    for (from, to, need, name, key) in [("battery = 89", "battery = 89000", "Require: range >= 10 km\nEnd: 1\n", "battery", "range_m"), ("battery = 89", "battery = 89000", "Require: flight time >= 1 h\nEnd: 1\n", "battery", "time_s"), ("most = 420", "most = 420000", "Require: climb rate >= 2 m/s\nEnd: 1\n", "most", "climb_m_s")] {
        let d = folder();
        put(&d, &[("a.plane", &craft(&[(from, to)])), ("r.txt", need)]);
        let (_, words, j) = once(&d, &["plane"], &["a.plane"]);
        assert!(j["cruise"][key].is_null() && j["speeds"][0][key].is_null(), "{key}: {words}");
        assert!(j["not_checked"].as_array().unwrap().iter().any(|n| text(n).contains(name) && text(n).contains("[power]")), "{words}");
        let checks = j["checks"].as_array().unwrap();
        assert!(!checks.iter().any(|c| c["grade"] == "fine" && text(&c["title"]).starts_with("Climb rate")) || name != "most", "{words}");
        let (code, words, _) = once(&d, &["require"], &["r.txt", "a.plane"]);
        assert_eq!(code, Some(5), "{words}");
        let (code, words, _) = once(&d, &["testplan"], &PLAN);
        assert_eq!(code, Some(5), "{to}: {words}");
    }
}

/// Good files: everything usable (1 is 100 %), a glider with nothing in [power], a file without [power], and a model with far more
/// power than it needs. With 1 for 0.8 the range is 1 / 0.8 = 1.25 times as long.
#[test]
fn p6_good_aircraft_are_still_worked_out() {
    let d = folder();
    let from = PLANE.find("[power]").unwrap();
    let without = format!("{}{}", &PLANE[..from], &PLANE[from + PLANE[from..].find("[body]").unwrap()..]);
    put(&d, &[
        ("a.plane", PLANE),
        ("full.plane", &craft(&[("usable = 0.8", "usable = 1")])),
        ("glider.plane", &craft(&[("battery = 89", "battery = 0"), ("usable = 0.8", "usable = 0"), ("efficiency = 0.5", "efficiency = 0"), ("most = 420", "most = 0"), ("systems = 8", "systems = 0")])),
        ("without.plane", &without),
        ("strong.plane", &craft(&[("most = 420", "most = 1500")])),
        ("r.txt", REQS),
    ]);
    let range = |f: &str| {
        let (code, words, j) = once(&d, &["plane"], &[f]);
        assert_eq!(code, Some(0), "{f}: {words}");
        number(&j["furthest"]["range_m"])
    };
    assert!((range("full.plane") / range("a.plane") - 1.25).abs() < 1e-9);
    for f in ["glider.plane", "without.plane", "strong.plane"] {
        range(f);
    }
    assert_eq!(once(&d, &["require"], &["r.txt", "a.plane"]).0, Some(0));
}

// ---------- What a second reader found in these repairs

type Row<'a> = &'a dyn Fn(f64) -> Vec<u8>;

fn floats(x: &[f32]) -> Vec<u8> {
    x.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A PX4 log of 20 s with ten rows a second of each topic: its name, its fields, and the bytes of the row at a time.
fn ulg(topics: &[(&str, &str, Row)]) -> Vec<u8> {
    use pilot::ulog::write::{data, header, info_str, msg, subscribe};
    let mut v = header(0);
    for (name, fields, _) in topics {
        msg(&mut v, b'F', format!("{name}:uint64_t timestamp;{fields}").as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    topics.iter().enumerate().for_each(|(i, t)| subscribe(&mut v, 0, i as u16, t.0));
    for i in 0..=200u64 {
        for (id, t) in topics.iter().enumerate() {
            let row = (t.2)(i as f64 / 10.);
            data(&mut v, id as u16, &[&(i * 100_000).to_le_bytes()[..], &row].concat());
        }
    }
    v
}

/// Ten samples, one a second. The estimate is 5 m/s, and 82.3 m/s in the samples at 4 and 5 s, which are marked as not valid. The
/// curve has a line from 0 to 3 s and one from 6 to 9 s, and goes from 5 to 5 m/s. In the flight of `px4` the valid heights are 0 and 10 m.
#[test]
fn ph1_the_curves_of_a_report_leave_out_what_is_not_valid() {
    let table = |marks: bool, bad: &dyn Fn(usize) -> bool| {
        let mut t = format!("time_s,vehicle_local_position.vx,vehicle_local_position.vy{}\n", if marks { ",vehicle_local_position.v_xy_valid" } else { "" });
        for i in 0..10 {
            t += &format!("{i},{},0{}\n", if i == 4 || i == 5 { "82.3" } else { "5" }, if !marks { "" } else if bad(i) { ",0" } else { ",1" });
        }
        t
    };
    let page = |t: String| {
        let d = folder();
        put(&d, &[("f.csv", &t)]);
        let o = ask(&d, &["report"], &["f.csv", "r.html"]);
        std::fs::read_to_string(d.join("r.html")).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
    };
    let h = page(table(true, &|i| i == 4 || i == 5));
    assert!(!h.contains("82.3") && h.contains("5 to 5 m/s, without the samples marked as not valid"), "{h}");
    assert_eq!(h.matches("<polyline").count(), 2, "the line is broken where they are");
    // Without the marks nobody knows better, and with none of them valid there is no curve.
    let h = page(table(false, &|_| false));
    assert!(h.contains("5 to 82.3 m/s") && !h.contains("marked as not valid") && h.matches("<polyline").count() == 1, "{h}");
    let h = page(table(true, &|_| true));
    assert!(!h.contains("82.3") && !h.contains("<polyline"), "{h}");
    let h = pilot::report::html("x", &px4(true, false), None);
    assert!(h.contains("to 10 m, without the samples") && !h.contains("to 90 m") && !h.contains("82.3"), "{h}");
}


/// PH4 and PH7. The motor of a configuration that is not flown changes nothing in what was compared, and the first line says so.
#[test]
fn ph4_ph7_two_versions_are_compared_in_one_configuration_that_is_named() {
    let d = folder();
    put(&d, &[("one.ork", ROCKET), ("three.ork", &three()), ("other.ork", &three().replace("<designation>B6<", "<designation>A8<"))]);
    let o = ask(&d, &["rocket"], &["three.ork", "--against", "other.ork"]);
    let said = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0), "{said}");
    assert!(said.lines().next().is_some_and(|l| l.starts_with("No difference found") && l.contains("of the configuration that was compared")), "{said}");
    assert!(said.contains("Only c6-5") && !said.contains("the first of these"), "{said}");
    // With one configuration in each file everything was compared.
    let said = String::from_utf8(ask(&d, &["rocket"], &["one.ork", "--against", "one.ork"]).stdout).unwrap();
    assert_eq!(said.trim_end(), "No difference found in the parts (mass, length, place) or in the flight.");
}

/// The name, the fields and the rows of a topic, as `ulg` takes them.
type Topic = (&'static str, &'static str, Box<dyn Fn(f64) -> Vec<u8>>);

/// A PX4 that climbs at 1 m/s with its nose to the east. `place` and `height`: when its position and its height are valid.
fn climbing(place: fn(f64) -> bool, height: fn(f64) -> bool) -> Vec<Topic> {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    vec![
        ("vehicle_local_position", "float x;float y;float z;float vx;float vy;bool xy_valid;bool z_valid;bool v_xy_valid;", Box::new(move |t: f64| [floats(&[3., 4., -t as f32, 5., 0.]), vec![u8::from(place(t)), u8::from(height(t)), u8::from(place(t))]].concat())),
        ("vehicle_attitude", "float[4] q;", Box::new(move |_: f64| floats(&[half, 0., 0., half]))),
    ]
}

fn replayed(topics: &[Topic]) -> std::path::PathBuf {
    let d = folder();
    let rows: Vec<(&str, &str, Row)> = topics.iter().map(|t| (t.0, t.1, &*t.2 as Row)).collect();
    std::fs::write(d.join("f.ulg"), ulg(&rows)).unwrap();
    d
}

/// What the script of the page looks up at a time, of ten frames a second.
fn shown(page: &str, t: usize) -> Value {
    let from = page.find("const D=").unwrap() + "const D=".len();
    let to = from + page[from..].find(";\nconst STEP=").unwrap();
    serde_json::from_str::<Value>(&page[from..to]).unwrap()[t * 10].clone()
}

/// By hand: 20 s with ten frames a second are 201. The heights go from 0 to 20 m, so 5 m stand at 120 - 100 x 5 / 20 = 95 of the chart,
/// and 11 m at 65. The middle of the 3D view is 10 m up. A quaternion of (0.707, 0, 0, 0.707) is a heading of 90 degrees.
#[test]
fn ph3_a_replay_shows_the_height_and_the_attitude_of_a_log_without_a_position() {
    let d = replayed(&climbing(|_| false, |_| true));
    let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--out", "p.html"]);
    assert_eq!((code, j["frames"].as_u64(), j["without_position"].as_u64(), j["without_height"].as_u64()), (Some(5), Some(201), Some(201), Some(0)), "{words}");
    let page = std::fs::read_to_string(d.join("p.html")).unwrap();
    let f = shown(&page, 5);
    assert!(f[1].is_null() && f[5].is_null(), "{f}");
    close(&f[2], 95., 0.11);
    close(&f[3], 90., 0.11);
    assert!(text(&f[4]).contains("no position, 5 m up") && text(&f[4]).contains("heading 90 deg"), "{f}");
    assert!(page.contains("201 of 201 moments have no position") && page.contains("const C=[0.0,0.0,10.0];") && page.contains("height: 0 to 20 m") && !page.contains("NaN"), "{page}");
    assert_eq!((page.matches("<polyline class=\"track\"").count(), page.matches("<polyline class=\"height\"").count()), (0, 1));
    let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--at", "5 s"]);
    assert!(code == Some(5) && j["east_north_up_m"].is_null() && j["speed_m_s"].is_null(), "{words}");
    close(&j["height_m"], 5., 1e-4);
    close(&j["roll_pitch_heading_deg"][2], 90., 1e-3);
    // Both are said to a person too: what is there and what was left out.
    let said = String::from_utf8(ask(&d, &["replay"], &["f.ulg", "--at", "5 s"]).stdout).unwrap();
    assert!(said.contains("no position, 5 m up") && said.contains("speed not valid"), "{said}");
}

#[test]
fn ph3_what_is_not_valid_is_left_out_alone() {
    // The position is lost from 10 to 12 s: the height goes on.
    let d = replayed(&climbing(|t| !(10. ..=12.).contains(&t), |_| true));
    let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--out", "p.html"]);
    assert!(code == Some(5) && j["without_height"] == 0 && j["without_position"].as_u64().is_some_and(|n| n > 0), "{words}");
    let page = std::fs::read_to_string(d.join("p.html")).unwrap();
    let (at, lost) = (shown(&page, 5), shown(&page, 11));
    assert!(at[1].is_array() && at[5].is_array() && lost[1].is_null() && lost[5].is_null(), "{at} {lost}");
    close(&lost[2], 65., 0.11);
    // The height is lost: the place on the map stays.
    let d = replayed(&climbing(|_| true, |t| !(10. ..=12.).contains(&t)));
    assert_eq!(once(&d, &["replay"], &["f.ulg", "--out", "p.html"]).0, Some(5));
    let lost = shown(&std::fs::read_to_string(d.join("p.html")).unwrap(), 11);
    assert!(lost[1].is_array() && lost[2].is_null() && text(&lost[4]).contains("height not known"), "{lost}");
    // Nothing of either: there is nothing to show.
    let d = replayed(&climbing(|_| false, |_| false));
    assert_eq!(once(&d, &["replay"], &["f.ulg", "--out", "p.html"]).0, Some(2));
    // All of it is valid, and indoors a receiver without a fix does not hide that.
    let mut topics = climbing(|_| true, |_| true);
    let whole = replayed(&topics);
    topics.push(("vehicle_gps_position", "double latitude_deg;double longitude_deg;double altitude_msl_m;uint8_t fix_type;", Box::new(|_: f64| vec![0; 25])));
    for d in [whole, replayed(&topics)] {
        let (code, words, j) = once(&d, &["replay"], &["f.ulg", "--out", "p.html"]);
        assert_eq!((code, text(&j["from"]), j["without_position"].as_u64()), (Some(0), "local position", Some(0)), "{words}");
    }
}

/// A PX4 in the air from 2 to 18 s, one sample a second: the speed of its estimate and that of its GPS with this kind of fix.
fn measured(own: fn(usize) -> f64, gps: fn(usize) -> f64, fix: f64) -> Flight {
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    let mut put = |n: &str, s: Series| drop(l.signals.insert(n.into(), s));
    put("vehicle_land_detected.landed", each(|i| f64::from(u8::from(!(2..18).contains(&i)))));
    put("vehicle_local_position.vx", each(own));
    put("vehicle_local_position.vy", each(|_| 0.));
    put("vehicle_gps_position.vel_m_s", each(gps));
    put("vehicle_gps_position.fix_type", each(|_| fix));
    Flight::new(l)
}

/// Far: more than 1.5 times and more than 5 m/s apart. 30 and 5 are, 12 and 9 are not (1.33 times), and 7 and 3 are not (4 m/s).
#[test]
fn ph5_a_largest_speed_far_from_that_of_the_gps_is_said_beside_the_number() {
    let once_30: fn(usize) -> f64 = |i| if i == 10 { 30. } else { 5. };
    let long_30: fn(usize) -> f64 = |i| if (8..=12).contains(&i) { 30. } else { 5. };
    let five: fn(usize) -> f64 = |_| 5.;
    for (own, gps, number, other) in [(once_30, five, "30.0 m/s", "5.0 m/s of the GPS"), (five, long_30, "5.0 m/s", "30.0 m/s of the GPS")] {
        let f = measured(own, gps, 3.);
        let got = fact(&f, "Max ground speed").unwrap_or("");
        assert!(got.starts_with(number) && got.contains(other), "{got}");
        for page in [pilot::report::html("x", &f, None), pilot::report::markdown("x", &f, None)] {
            assert!(page.contains(other), "{page}");
        }
    }
    // Near enough, a GPS without a fix, and one that jumps for a single sample.
    let good: [(fn(usize) -> f64, fn(usize) -> f64, f64, &str); 4] = [(|_| 12., |_| 9., 3., "12.0 m/s"), (|_| 7., |_| 3., 3., "7.0 m/s"), (once_30, five, 1., "30.0 m/s"), (five, once_30, 3., "5.0 m/s")];
    for (own, gps, fix, number) in good {
        assert_eq!(fact(&measured(own, gps, fix), "Max ground speed"), Some(number));
    }
}

/// The estimate goes up to 40 m/s from 8 to 12 s and the GPS stays at 5: 8 times and 35 m/s apart. A limit of 50 held, and nobody knows
/// the largest speed. A limit of 30 is crossed by the estimate, and the GPS never turns a FAIL. With 36 m/s on the GPS (1.11 times) it is held.
#[test]
fn ph5_a_limit_on_such_a_speed_is_not_checked() {
    use pilot::day::{day, limits, Answer};
    let burst: fn(f64) -> f64 = |t| if (8. ..=12.).contains(&t) { 40. } else { 5. };
    let near: fn(f64) -> f64 = |t| if (8. ..=12.).contains(&t) { 36. } else { 5. };
    let answers = |gps: fn(f64) -> f64, text: &str| {
        let d = folder();
        let log = ulg(&[
            ("vehicle_land_detected", "bool landed;", &|t| vec![u8::from(!(2. ..18.).contains(&t))]),
            ("vehicle_local_position", "float z;float vx;float vy;", &|t| floats(&[-5. - t.sin() as f32 / 1e3, (burst(t) + t.sin() / 1e3) as f32, 0.])),
            ("vehicle_gps_position", "float s_variance_m_s;float vel_m_s;uint8_t satellites_used;uint8_t fix_type;", &|t| [floats(&[0.3, gps(t) as f32]), vec![14, 3]].concat()),
        ]);
        std::fs::write(d.join("1.ulg"), log).unwrap();
        day(&d, limits(text).unwrap()).unwrap().verdicts.iter().map(|v| v.answer.clone()).collect::<Vec<_>>()
    };
    let held = "Ground speed <= 50 m/s\nGround speed max <= 50 m/s\nGround speed < 50 m/s";
    let a = answers(|_| 5., held);
    assert!(a.len() == 3 && a.iter().all(|a| matches!(a, Answer::NotChecked(w) if w.contains("by the autopilot") && w.contains("by the GPS"))), "{a:?}");
    assert_eq!(answers(|_| 5., "Ground speed <= 30 m/s"), [Answer::Crossed]);
    assert_eq!(answers(near, held), [Answer::Held, Answer::Held, Answer::Held]);
}

/// The flight of `px4` with other heights: 10 m from 2 s on. The sample at 1 s, right before the takeoff, is at 50 m and not valid. The
/// ground is then the 0 m at 0 s, and the top 10 m above it. When the sample at 0 s is not valid either, nobody knows the ground.
#[test]
fn ph6_the_ground_is_no_sample_that_is_not_valid() {
    let of = |valid: fn(usize) -> bool| {
        let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
        let mut put = |n: &str, s: Series| drop(l.signals.insert(n.into(), s));
        put("vehicle_land_detected.landed", each(|i| f64::from(u8::from(!(2..18).contains(&i)))));
        put("vehicle_local_position.z", each(|i| match i { 0 => 0., 1 => -50., _ => -10. }));
        put("vehicle_local_position.z_valid", each(|i| f64::from(u8::from(valid(i)))));
        Flight::new(l)
    };
    assert_eq!(fact(&of(|i| i != 1), "Max altitude"), Some("10.0 m"));
    let f = of(|i| i > 1);
    assert!(fact(&f, "Max altitude").is_none() && f.not_checked.iter().any(|n| n.starts_with("Max altitude") && n.contains("before the takeoff")), "{:?} {:?}", f.facts, f.not_checked);
}

/// 800 W push with 400 W: over 24.5 N that is 16.3 m/s, less what level flight takes. The climb is then as fast as the aircraft near
/// 15 m/s, and one speed of the plan can lie where it would be faster. The plan names it and does not leave it out without a word.
#[test]
fn p6_a_climb_that_is_left_out_of_a_test_plan_is_named() {
    let d = folder();
    put(&d, &[("a.plane", &craft(&[("most = 420", "most = 800")]))]);
    let said = String::from_utf8(ask(&d, &["testplan"], &PLAN).stdout).unwrap();
    for n in ["climb-1", "climb-2", "climb-3"] {
        assert!(said.contains(n), "{n}: {said}");
    }
}
