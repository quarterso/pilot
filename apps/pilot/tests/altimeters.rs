//! One made-up flight, written the way five makers write it, and read back. The columns and units are the ones that
//! their files have; the numbers are from here, so it is known what has to come out. No file of a real flight is in here.

use pilot::altimeter::{HEIGHT, PUSH};
use pilot::flight::{Flight, Grade};
use pilot::launch::{ascent, beside, simulated, Ascent};
use pilot::log::{read_bytes, FlightLog};

const G: f64 = 9.80665;
const FT: f64 = 0.3048;

#[derive(Clone, Copy)]
struct Row {
    t: f64,
    h: f64,
    v: f64,
    a: f64,
}

struct Truth {
    rows: Vec<Row>,
    burnout: f64,
    top: f64,
    top_at: f64,
    fastest: f64,
    main: f64,
    landing: f64,
}

/// Two seconds of 100 m/s², then drag and gravity, 20 m/s under the drogue, and 6 m/s under the main from 200 m.
fn truth() -> Truth {
    let step = 0.001;
    let (mut t, mut h, mut v) = (-2.0, 0.0, 0.0);
    let mut x = Truth { rows: vec![], burnout: 2., top: 0., top_at: 0., fastest: 0., main: 0., landing: 0. };
    let mut n = 0u64;
    while t < 400. && (x.landing == 0. || t < x.landing + 10.) {
        let a = if t < 0. || x.landing > 0. {
            0.
        } else if t < x.burnout {
            100. - 0.0005 * v * v
        } else if x.top_at == 0. {
            -G - 0.0005 * v * v
        } else {
            // The parachute pulls towards its own speed.
            let want = if h > 200. { -20. } else { -6. };
            (want - v) * 3.
        };
        if n % 50 == 0 {
            // The barometer is a little restless, always in the same way.
            let shake = ((n / 50 * 7919) % 13) as f64 / 13. - 0.5;
            x.rows.push(Row { t, h: h + shake * 0.6, v, a });
        }
        v += a * step;
        h += v * step;
        if h > x.top {
            (x.top, x.fastest) = (h, x.fastest.max(v));
        } else if x.top_at == 0. && t > x.burnout {
            x.top_at = t;
        }
        if x.main == 0. && x.top_at > 0. && h < 200. {
            x.main = t;
        }
        if x.landing == 0. && x.top_at > 0. && h <= 0. {
            (x.landing, h, v) = (t, 0., 0.);
        }
        t += step;
        n += 1;
    }
    x
}

fn altos(x: &Truth) -> String {
    let mut s = String::from("#version,serial,flight,call,time,state,state_name,acceleration,pressure,altitude,height,speed,temperature,drogue_voltage,main_voltage,battery_voltage,connected,locked,nsat,latitude,longitude,altitude,sat01,sat02\n");
    for r in &x.rows {
        let (n, name) = match r.t {
            t if t < 0. => (2, "pad"),
            t if t < x.burnout => (3, "boost"),
            t if t < x.top_at => (5, "coast"),
            t if t < x.main => (6, "drogue"),
            t if t < x.landing => (7, "main"),
            _ => (8, "landed"),
        };
        s += &format!("6, 1, 2,NOCALL,{:8.2}, {n},{name:>8},{:8.2},90000.00,{:8.2},{:8.2},{:8.2}, 23.8, 3.98, 4.01, 3.98, 1, 1, 12, 0.0, 0.0,2147483647.0, 0, 30\n", r.t, r.a, r.h + 500., r.h, r.v);
    }
    s
}

fn raven(x: &Truth) -> String {
    let mut s = String::from("Year,Month,Day,Time,Flight_Time_(s),Sync,Temperature_(F),Baro_Press_(atm),Baro_Altitude_ASL_(feet),Baro_Altitude_AGL_(feet),Batt_Volts,Velocity_Up,Inertial_Altitude,Main_FER_Hex,Liftoff,Apogee,Burnout_Coast,Apo_fired,Main_fired,LT_AGL1,LT_AGL1\n");
    for r in &x.rows {
        let on = |t: f64| u8::from(r.t >= t);
        s += &format!("2026,6,17,09:25:12.187,{:.2},187,80.1,0.9,{:.1},{:.1},8.126,{:.1},{:.1},8c9,{},{},{},{},{},0,1\n", r.t, r.h / FT + 3000., r.h / FT, r.v / FT, r.h / FT, on(0.1), on(x.top_at), on(x.burnout), on(x.top_at + 0.5), on(x.main));
    }
    s
}

fn eggtimer(x: &Truth) -> String {
    let mut s = String::from("T,Alt,Veloc,FAlt,FVeloc,LDA,LowV,Apogee,N-O,Drogue,Main\n");
    for r in x.rows.iter().filter(|r| r.t >= -1.) {
        let on = |t: f64| u8::from(r.t >= t);
        s += &format!("{:.0},{:.0},{:.0},{:.0},{:.0},1,{},{},{},{},{}\n", (r.t + 1.) * 1000., r.h / FT, r.v / FT, r.h / FT, r.v / FT, on(x.top_at - 1.), on(x.top_at), on(x.top_at), on(x.top_at + 0.5), on(x.main));
    }
    s
}

fn strato(x: &Truth) -> String {
    let mut s = format!("PerfectFlite SLCF\nFirmware: 1.0\nApogee: {:.0}' AGL\nMain Setting: 656' AGL\nDrogue At: {:.2} Seconds\nMain At: {:.2} Seconds\nComments: \nA flight that was made up, for a test\n\nData: (Time, Altitude, Velocity, Temperature (C), Voltage)\n", x.top / FT, x.top_at, x.main);
    for r in x.rows.iter().filter(|r| r.t >= 0.) {
        s += &format!("{:.2}, {:.0}, {:.0}, 23.55, 9.50\n", r.t, r.h / FT, r.v / FT);
    }
    s
}

fn plain(x: &Truth, head: &str) -> String {
    x.rows.iter().fold(format!("{head}\n"), |s, r| s + &format!("{:.2},{:.2}\n", r.t + 2., r.h + 1234.))
}

fn read(text: &str) -> (FlightLog, Ascent) {
    let f = Flight::new(read_bytes(text.as_bytes(), None).unwrap());
    let a = ascent(&f.log).expect("a flight");
    (f.log, a)
}

fn near(what: &str, is: f64, want: f64, by: f64) {
    assert!((is - want).abs() <= by, "{what}: {is}, and it should be {want} ± {by}");
}

#[test]
fn five_makers_and_a_table_tell_the_same_flight() {
    let x = truth();
    for (who, text) in [("AltOS", altos(&x)), ("Blue Raven", raven(&x)), ("Eggtimer", eggtimer(&x)), ("StratoLogger", strato(&x)), ("a table", plain(&x, "time,altitude_m")), ("a table with units", plain(&x, "Time (s),Altitude (m)"))] {
        let (log, a) = read(&text);
        println!("{who}: {:?}", a);
        let rate = |n: &str| a.downs.iter().find(|d| d.name == n).map_or(0., |d| d.rate);
        near(&format!("{who}, top"), a.top, x.top, 1.);
        near(&format!("{who}, time to the top"), a.top_at - a.launch, x.top_at, 0.5);
        near(&format!("{who}, speed"), a.fastest.unwrap().0, x.fastest, 8.);
        near(&format!("{who}, burnout"), a.burnout.unwrap() - a.launch, x.burnout, 0.35);
        near(&format!("{who}, drogue"), rate("drogue"), 20., 0.5);
        near(&format!("{who}, main"), rate("main"), 6., 0.4);
        near(&format!("{who}, landing"), a.landing.unwrap() - a.launch, x.landing, 1.);
        near(&format!("{who}, landing speed"), a.landing_speed.unwrap(), 6., 0.4);
        if who == "AltOS" {
            near("acceleration", a.hardest.unwrap().0, 100., 0.1);
            assert!(log.signals.contains_key(PUSH) && log.info["firmware"].starts_with("AltOS"));
        } else {
            assert!(a.hardest.is_none(), "{who} has no accelerometer in this file");
        }
        // What the computer said is there, or the curve told it.
        assert_eq!((a.main.is_some(), a.found), if who.starts_with("a table") { (false, true) } else { (true, false) }, "{who}");
    }
}

#[test]
fn the_flight_is_told_with_a_warning() {
    let f = Flight::new(read_bytes(altos(&truth()).as_bytes(), None).unwrap());
    assert!(f.not_checked[0].starts_with("Do not use this for safety decisions"));
    assert_eq!(f.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Pad", "Boost", "Coast", "Drogue", "Main", "Landed"]);
    assert_eq!(f.views.iter().map(|v| v.name).collect::<Vec<_>>(), ["Altitude", "Speed", "Acceleration", "Battery"]);
    assert!(f.knows_air() && f.air.len() == 1);
    assert!(!f.looks.iter().any(|l| l.grade == Grade::Bad), "{:?}", f.looks);
}

#[test]
fn what_went_wrong_is_said() {
    let mut x = truth();
    // The main fired, and nothing changed: it falls on at 20 m/s.
    let from = x.rows.iter().position(|r| r.t >= x.main).unwrap();
    let (h0, t0) = (x.rows[from].h, x.rows[from].t);
    x.rows.iter_mut().skip(from).for_each(|r| r.h = (h0 - 20. * (r.t - t0)).max(0.));
    x.landing = t0 + h0 / 20.;
    let f = Flight::new(read_bytes(altos(&x).as_bytes(), None).unwrap());
    let t: Vec<&str> = f.looks.iter().filter(|l| l.grade == Grade::Bad).map(|l| l.title.as_str()).collect();
    assert!(t.contains(&"No slower descent after the main output fired") && t.iter().any(|t| t.starts_with("Landing speed")), "{t:?}");
    // A log that stops in the air.
    let mut x = truth();
    x.rows.retain(|r| r.t < x.main);
    let f = Flight::new(read_bytes(raven(&x).as_bytes(), None).unwrap());
    assert!(f.looks.iter().any(|l| l.title.starts_with("The log ends 2")), "{:?}", f.looks);
    assert!(ascent(&f.log).unwrap().landing.is_none());
}

#[test]
fn a_rocket_of_openrocket_is_held_against_the_flight() {
    let sim = simulated(include_bytes!("../samples/first-rocket.ork")).unwrap();
    let a = ascent(&sim).unwrap();
    let (_, _, _, trip, _) = pilot::rocket::flown(include_bytes!("../samples/first-rocket.ork")).unwrap();
    // The sums over the curve have to find what the simulation knows of itself.
    assert!(a.launch_seen && a.launch < 0.1);
    near("top", a.top, trip.top, 0.5);
    near("time to the top", a.top_at - a.launch, trip.top_at, 0.4);
    // An altimeter sees the speed upwards. The simulation's own highest has the part sideways in it too.
    near("speed", a.fastest.unwrap().0, trip.points.iter().map(|p| p.up).fold(0., f64::max), 0.05);
    near("landing speed", a.landing_speed.unwrap(), trip.landing, 0.3);
    let (_, flown) = read(&altos(&truth()));
    let rows = beside(&flown, &a);
    let top = rows.iter().find(|r| r.name == "Apogee").unwrap();
    near("off", top.off().unwrap(), (flown.top - a.top) / a.top * 100., 1e-9);
    // The log has two parachutes and the simulation one, so each is named.
    assert!(rows.iter().any(|r| r.name == "Descent rate, main" && r.flown.is_some() && r.other.is_none()));
    assert!(beside(&a, &a).iter().any(|r| r.name == "Descent rate") && beside(&a, &a).iter().all(|r| r.off().is_none_or(|o| o == 0.)));
}

/// AltOS keeps only the last moment before it notices the launch, so a short log of it begins in the middle of the push.
#[test]
fn a_log_that_begins_in_the_push_says_so() {
    let mut x = truth();
    x.rows.retain(|r| r.t > 0.3);
    // A push that is close to 1 g must not be taken for a rocket that stands.
    x.rows.iter_mut().take(6).for_each(|r| r.a = 9.6);
    let f = Flight::new(read_bytes(altos(&x).as_bytes(), None).unwrap());
    let a = ascent(&f.log).unwrap();
    assert!(!a.launch_seen && f.looks.iter().any(|l| l.title == "The log starts after the launch"));
    near("acceleration", a.hardest.unwrap().0, x.rows.iter().map(|r| r.a).fold(0., f64::max), 0.01);
    let rows = beside(&a, &a);
    assert!(rows.iter().all(|r| r.name != "Time to apogee") && rows.iter().any(|r| r.name == "Apogee"));
}

#[test]
fn damaged_files_do_no_harm() {
    let x = truth();
    for text in [altos(&x), raven(&x), eggtimer(&x), strato(&x), plain(&x, "Time (s),Altitude (m)")] {
        let b = text.as_bytes();
        for i in 0..30 {
            let _ = read_bytes(&b[..b.len() * i / 30], None).map(Flight::new);
            let mut c = b[..b.len() / 8].to_vec();
            let at = (i * 7919) % c.len();
            c[at] = b",\n-9x\"#("[i % 8];
            let _ = read_bytes(&c, None).map(Flight::new);
        }
        // The flight twice in one file, as some exports have it: only the first is read.
        let twice = format!("{text}{}", text.lines().skip_while(|l| !l.starts_with(|c: char| c.is_ascii_digit() || c == '-')).collect::<Vec<_>>().join("\n"));
        assert_eq!(read(&twice).1.top, read(&text).1.top);
    }
    assert!(read_bytes(b"Time (s),Altitude (m)\n0,0\n", None).is_err());
}

#[test]
fn an_aircraft_stays_an_aircraft() {
    let climb: String = (0..600).fold("time,alt_m\n".into(), |s, i| s + &format!("{},{}\n", i, (i as f64 * 3.).min(900.)));
    assert!(!Flight::new(read_bytes(climb.as_bytes(), None).unwrap()).log.signals.contains_key(HEIGHT));
}

/// The program itself on one file.
fn launch(file: &std::path::Path) -> (Option<i32>, serde_json::Value, String) {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_pilot")).arg("launch").arg(file).arg("--json").output().unwrap();
    (o.status.code(), serde_json::from_slice(&o.stdout).unwrap_or_default(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn own_folder(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pilot-altimeters-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The tables of four makers of altimeters and of OpenRocket, from the file to the answer of the program. The format of a
/// fifth maker was looked for and not found, so row 89 (five makers) is not done. Each has its own units, and all tell the same height and landing speed. A file without
/// its height column is refused, and one that is cut does not tell a landing.
#[test]
fn the_tables_of_four_makers_and_of_openrocket_are_read_by_the_program() {
    let x = truth();
    // OpenRocket's own export: a comment line with names and units, time in seconds.
    let open_rocket = |x: &Truth| x.rows.iter().filter(|r| r.t >= 0.).fold(String::from("# Time (s),Altitude (m),Vertical velocity (m/s)\n"), |s, r| s + &format!("{:.2},{:.2},{:.2}\n", r.t, r.h, r.v));
    let d = own_folder("89");
    for (who, text) in [("AltOS (Altus Metrum)", altos(&x)), ("Blue Raven (Featherweight)", raven(&x)), ("Eggtimer", eggtimer(&x)), ("PerfectFlite", strato(&x)), ("OpenRocket, a simulation", open_rocket(&x))] {
        let f = d.join("flight.csv");
        std::fs::write(&f, &text).unwrap();
        assert_eq!(read(&text).0.info["firmware"], who);
        let (code, j, err) = launch(&f);
        assert_eq!(code, Some(0), "{who}: {err}");
        let n = |k: &str| j["launch"][k].as_f64().unwrap_or_else(|| panic!("{who} has no {k}: {j}"));
        near(&format!("{who}, height"), n("height_m"), x.top, 1.);
        near(&format!("{who}, speed"), n("fastest_m_s"), x.fastest, 8.);
        near(&format!("{who}, landing speed"), n("landing_m_s"), 6., 0.4);
        // The file stops in the air: no landing is made up.
        let half: String = text.lines().take(text.lines().count() / 2).map(|l| format!("{l}\n")).collect();
        std::fs::write(&f, &half).unwrap();
        let (_, j, err) = launch(&f);
        assert!(j["launch"]["landing_m_s"].is_null(), "{who}: {j} {err}");
    }
    let f = d.join("none.csv");
    std::fs::write(&f, "Time (s),Voltage (V)\n0,3.7\n1,3.7\n").unwrap();
    assert_eq!(launch(&f).0, Some(2));
    let _ = std::fs::remove_dir_all(&d);
}

/// A simulated flight is shown with the same facts, views and modes as a flown one, and says that it is a simulation.
#[test]
fn row_103_a_simulated_flight_has_the_same_view_as_a_real_one() {
    let sim = Flight::new(simulated(include_bytes!("../samples/first-rocket.ork")).unwrap());
    let real = Flight::new(read_bytes(altos(&truth()).as_bytes(), None).unwrap());
    let views = |f: &Flight| f.views.iter().map(|v| v.name).collect::<Vec<_>>();
    for v in ["Altitude", "Speed", "Acceleration"] {
        assert!(views(&sim).contains(&v) && views(&real).contains(&v), "{v}: {:?} {:?}", views(&sim), views(&real));
    }
    let facts = |f: &Flight| f.facts.iter().map(|x| x.name.to_string()).collect::<Vec<_>>();
    for name in ["Apogee", "Max speed"] {
        assert!(facts(&sim).iter().any(|n| n == name) && facts(&real).iter().any(|n| n == name), "{name}: {:?} {:?}", facts(&sim), facts(&real));
    }
    assert!(pilot::launch::is_simulation(&sim.log) && !pilot::launch::is_simulation(&real.log));
    assert!(!sim.modes.is_empty() && sim.modes.iter().any(|m| m.name == "Coast") && real.modes.iter().any(|m| m.name == "Coast"), "{:?}", sim.modes);
    // The program opens the design file as it opens the log of a flight.
    let d = own_folder("103");
    let (design, log) = (d.join("r.ork"), d.join("f.csv"));
    std::fs::write(&design, include_bytes!("../samples/first-rocket.ork")).unwrap();
    std::fs::write(&log, altos(&truth())).unwrap();
    let keys = |j: &serde_json::Value| j["launch"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let ((a, sim, _), (b, real, _)) = (launch(&design), launch(&log));
    assert_eq!((a, b), (Some(0), Some(0)), "{sim} {real}");
    assert_eq!(keys(&sim), keys(&real));
    assert!(sim["launch"]["height_m"].as_f64().unwrap() > 50.);
    let _ = std::fs::remove_dir_all(&d);
}

/// `flights` on one table, with these limits over the whole log: how it ends, and its words.
fn judged(name: &str, text: &str, limits: &str) -> (Option<i32>, String) {
    let d = own_folder(name);
    std::fs::write(d.join("a.csv"), text).unwrap();
    std::fs::write(d.join("limits.txt"), format!("over the whole log\n{limits}")).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_pilot")).arg("flights").arg(&d).output().unwrap();
    let _ = std::fs::remove_dir_all(&d);
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

/// The files of known makers, with one line that cannot be used in the middle of them. A limit that held is Not checked, and
/// one that was crossed by the lines that could be read stays a FAIL. The same line twice changes nothing.
#[test]
fn a_line_that_an_altimeter_wrote_badly_leaves_no_pass() {
    let x = truth();
    let (over, under) = (format!("height max <= {:.0} m\n", x.top + 700.), format!("height max <= {:.0} m\n", x.top / 2.));
    for (who, text) in [("altos", altos(&x)), ("raven", raven(&x)), ("eggtimer", eggtimer(&x)), ("strato", strato(&x))] {
        let mut lines: Vec<&str> = text.lines().collect();
        let mid = lines.len() - 60;
        assert_eq!(judged(who, &text, &over).0, Some(0), "{who}");
        lines.insert(mid + 1, lines[mid]);
        assert_eq!(judged(who, &(lines.join("\n") + "\n"), &over).0, Some(0), "{who}: a line that stands there twice");
        // Cut in its middle, as when the power went and came back.
        let half = &lines[mid][..lines[mid].len() / 2];
        lines[mid + 1] = half;
        let broken = lines.join("\n") + "\n";
        let (code, words) = judged(who, &broken, &over);
        assert!(code == Some(5) && !words.contains("[PASS]"), "{who}, {half:?}: {code:?}\n{words}");
        let (code, words) = judged(who, &broken, &under);
        assert!(code == Some(3) && words.contains("[FAIL]"), "{who}, {half:?}: {code:?}\n{words}");
    }
}
