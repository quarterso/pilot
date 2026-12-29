//! What a test engineer found on the pages of a day: a result that sounded better than it was, a moment that did not
//! belong to its value, and a flight that went on while the plane stood on the grass.

use std::path::PathBuf;

use pilot::day::{Answer, Day, day, limits, written};
use pilot::flight::Flight;
use pilot::log::{FlightLog, Series};
use pilot::{day_out, sample};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn held(files: &[(&str, Vec<u8>)], text: &str) -> Day {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = Folder(std::env::temp_dir().join(format!("pilot-page-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    std::fs::create_dir_all(&f.0).unwrap();
    files.iter().for_each(|(n, b)| std::fs::write(f.0.join(n), b).unwrap());
    day(&f.0, limits(text).unwrap()).unwrap()
}

/// What the window does with every key: the lines that can be read are checked, and the others are named.
fn typed(d: &mut Day, text: &str) {
    let w = written(text);
    d.hold((w.limits, w.whole));
    d.unread = w.bad.iter().map(|b| b.0).collect();
}

#[test]
fn a_limit_that_was_not_read_is_never_a_pass() {
    let mut d = held(&[("1.ulg", sample::flight(6.5, 18., false))], "Altitude max <= 20 m");
    assert_eq!((day_out::headline(&d).as_str(), d.exit()), ("1 check passed", 0));
    typed(&mut d, "Altitude max <= 20 m\nRoll -15..15 deg\n\nRoll tays <= 3 deg");
    assert_eq!((day_out::headline(&d).as_str(), d.exit()), ("Not everything was checked: 2 of 2 checks passed, 1 limit not read (line 4)", 5));
    typed(&mut d, "Altitude max <= 2 m\nRoll tays <= 3 deg\nRoll <= 4\nRoll -15..15 deg");
    let h = day_out::headline(&d);
    assert!(h.starts_with("1 of 2 checks failed, 2 limits not read (lines 2 and 3). Failed: 1.ulg Altitude max"), "{h}");
    // None of them could be read: that is not "no limits".
    typed(&mut d, "Altitude max <= 20");
    assert_eq!((day_out::headline(&d).as_str(), d.exit()), ("Nothing checked. 1 limit not read (line 1).", 5));
    assert!(day_out::report(&d, "").not_read[0].contains("Line 1 of the limits"));
    typed(&mut d, "");
    assert_eq!((day_out::headline(&d).as_str(), d.exit()), ("", 0));
}

#[test]
fn a_flight_without_checks_has_no_green_mark() {
    let read = |b: &[u8]| Flight::new(pilot::log::read_bytes(b, None).unwrap());
    let good = read(&sample::flight(6.5, 18., false));
    assert_eq!(good.no_warnings(), Some(("No warnings from the checks on this page.".into(), false)));
    assert_eq!(read(&sample::flight(6.5, 18., true)).no_warnings(), None);
    let mut l = FlightLog { stack: "PX4", ..FlightLog::default() };
    l.signals.insert("sensor_combined.accelerometer_m_s2[0]".into(), Series { t: (0..300).map(|i| f64::from(i) / 10.).collect(), v: vec![0.1; 300] });
    let f = Flight::new(l);
    let (text, open) = f.no_warnings().unwrap();
    assert!(open && f.open_checks() >= 6 && text == format!("No warnings from the checks that ran. {} not checked, see below.", f.open_checks()), "{text} {:?}", f.not_checked);
    // The page that is sent says the same.
    assert!(pilot::report::markdown("x", &f, None).contains(&text) && pilot::report::html("x", &f, None).contains(&text));
}

#[test]
fn the_moment_belongs_to_the_value() {
    let d = held(&[("2.ulg", sample::flight(6.5, 18., true))], "Roll -15..15 deg\nRoll mean >= 5 deg\nAltitude max >= 80 m");
    let (v, c) = (&d.verdicts[0], &d.files[0].channels[0]);
    let (value, at) = (v.value.unwrap(), v.at.unwrap());
    assert_eq!((c.name.as_str(), c.series.at(at)), ("Roll", Some(value)));
    assert!(v.crossings.len() > 1 && (v.crossings[0].from - at).abs() > 0.5, "the first one is not the worst here: {:?} {at}", v.crossings[0]);
    let below = day_out::below(&d, v);
    assert!(below.starts_with("Out of limits ") && below.contains(" times, first at ") && below.ends_with(&format!(" s. Worst at {at:.1} s.")), "{below}");
    // The line in the curve stands at that moment too, and not at the first time that it was out.
    let one = held(&[("2.ulg", sample::flight(6.5, 18., true))], "Roll -15..15 deg");
    assert_eq!(day_out::first(&one), Some((0, 0, Some(at))));
    // A mean is of the whole time and has no moment. A height that was never reached was not out of limits for a while.
    assert_eq!(day_out::below(&d, &d.verdicts[1]), "");
    assert!(day_out::below(&d, &d.verdicts[2]).starts_with("At ") && !day_out::words(&d).contains("Out of limits ."), "{}", day_out::words(&d));
    // The numbers say over what time they are, and it follows the switch.
    assert_eq!(day_out::facts(&d, 0, 0)[0], ("Period".into(), "From takeoff to landing".into()));
    let mut d = d;
    typed(&mut d, "over the whole log\nRoll -15..15 deg");
    assert_eq!(day_out::facts(&d, 0, 0)[0].1, "Over the whole log");
}

#[test]
fn the_worst_is_first_in_the_list_and_in_the_headline() {
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("2.ulg", sample::flight(6.5, 18., true)), ("3.ulg", vec![])], "Roll -20..20 deg\nAltitude max <= 2 m\nCell voltage 2 >= 3 V");
    let all = day_out::verdicts(&d);
    let first = &all[day_out::order(&d)[0]];
    let h = day_out::headline(&d);
    assert!(all[0].place[1] == "Roll" && first.place[1] == "Altitude", "{:?}", first);
    assert!(h.contains(&format!("Worst: {} Altitude max: {}", first.place[0], first.found)), "{h}");
    let shown = day_out::first(&d).unwrap();
    assert_eq!((d.files[shown.0].name.as_str(), d.files[shown.0].channels[shown.1].name.as_str()), (first.place[0].as_str(), "Altitude"));
    // The page, the terminal and the window have one order.
    let r = day_out::report(&d, "");
    let order: Vec<_> = day_out::order(&d).into_iter().map(|i| all[i].place.clone()).collect();
    assert_eq!(r.sorted().into_iter().map(|v| v.place.clone()).collect::<Vec<_>>(), order);
    let far: Vec<f64> = day_out::order(&d).into_iter().filter(|i| all[*i].answer == Answer::Crossed).map(|i| all[i].beyond()).collect();
    assert!(far.len() > 2 && far.windows(2).all(|w| w[0] >= w[1]), "{far:?}");
    // What was not read is said at the top, with its reason, and nothing is "not compared" here.
    assert!(h.contains("not checked, 1 not read. Worst") && !h.contains("compared"), "{h}");
    assert_eq!(day_out::unread_files(&d).as_deref(), Some("Not read: 3.ulg. It is empty."));
}

#[test]
fn an_altitude_says_above_what() {
    let t: String = (0..60).map(|i| format!("{i},{},{}\n", 512.5, f64::from(i) / 10.)).collect();
    let d = held(&[("1.ulg", sample::flight(6.5, 18., false)), ("a.csv", format!("time,altitude,alt_m\n{t}").into_bytes())], "over the whole log\nAltitude max <= 120 m");
    let name = |i: usize, own: bool| day_out::full_name(d.files[i].channels.iter().find(|c| c.name.eq_ignore_ascii_case("altitude") && (c.from == c.name) == own).unwrap());
    // A table does not show a takeoff, and its own column keeps its own name.
    assert_eq!((name(0, false), name(1, false), name(1, true)), ("Altitude above takeoff".into(), "Altitude above log start".into(), "altitude".into()));
}

/// A plane that lands at 100 s at 85 m, rolls out until 103 s, and taxis. Its autopilot calls it flying until 125 s.
fn plane(speed: fn(f64) -> f64, height: fn(f64) -> f64, change: impl Fn(&mut FlightLog)) -> Flight {
    let t: Vec<f64> = (0..750).map(|i| f64::from(i) / 5.).collect();
    let s = |f: &dyn Fn(f64) -> f64| Series { v: t.iter().map(|t| f(*t)).collect(), t: t.clone() };
    let mut l = FlightLog { stack: "ArduPilot", ..FlightLog::default() };
    l.info.insert("firmware".into(), "ArduPlane V4.4.4".into());
    for (n, x) in [("GPS.Spd", s(&speed)), ("GPS.Alt", s(&height)), ("GPS.Status", s(&|_| 3.)), ("STAT.isFlying", s(&|t| f64::from(u8::from((10. ..125.).contains(&t))))), ("BARO.Alt", s(&height))] {
        l.signals.insert(n.into(), x);
    }
    change(&mut l);
    Flight::new(l)
}

#[test]
fn a_flight_ends_where_the_plane_is_down() {
    let roll = |t: f64| if t < 100. { 14. } else { (14. - (t - 100.) * 4.).max(2.5) };
    let land = |t: f64| if t < 100. { 85. + (100. - t) * 0.8 } else { 85. + (t * 3.).sin() * 0.4 };
    let end = |f: &Flight| (f.air.last().unwrap().to, f.rolled.len());
    let f = plane(roll, land, |_| ());
    // Under 5 m/s from 102.25 s on, and that is the next sample of the GPS.
    assert!((f.air[0].from - 10.).abs() < 1e-9 && (end(&f).0 - 102.4).abs() < 1e-9 && (f.rolled[0].1 - 125.).abs() < 1e-9, "{:?} {:?}", f.air, f.rolled);
    let told = (125., 0);
    // Slow over the ground against the wind, and still high: that is a flight until it has come down.
    let f = plane(|t| if t < 60. { 14. } else { 3. }, |t| if t < 100. { 185. } else { (185. - (t - 100.) * 10.).max(85.) }, |_| ());
    assert!(end(&f).0 > 109., "{:?}", f.air);
    // Without a fix, with holes in the GPS, as a VTOL, or when it was down for a moment only, the autopilot is believed.
    assert_eq!(end(&plane(roll, land, |l| l.signals.get_mut("GPS.Status").unwrap().v.iter_mut().for_each(|v| *v = 1.))), told);
    assert_eq!(end(&plane(roll, land, |l| { l.params.insert("Q_ENABLE".into(), 1.); })), told);
    assert_eq!(end(&plane(|t| if t < 121. { 14. } else { 1. }, land, |_| ())), told);
    let f = plane(roll, land, |l| for n in ["GPS.Spd", "GPS.Alt", "GPS.Status"] { let s = l.signals.get_mut(n).unwrap(); let keep: Vec<bool> = s.t.iter().map(|t| !(110. ..113.).contains(t)).collect(); let mut k = keep.iter(); s.t.retain(|_| *k.next().unwrap()); let mut k = keep.iter(); s.v.retain(|_| *k.next().unwrap()); });
    assert!((end(&f).0 - 113.).abs() < 1e-9, "{:?}", f.air);
    // A log that stops while it is called flying shows no landing.
    let f = plane(roll, land, |l| l.signals.get_mut("STAT.isFlying").unwrap().v.iter_mut().skip(50).for_each(|v| *v = 1.));
    assert!(end(&f).1 == 0 && end(&f).0 > 149., "{:?}", f.air);
}

/// The words that `docs/words.md` never uses, in every text of the program and of its window.
#[test]
fn no_old_word_is_left_in_a_text() {
    const NEVER: [&str; 28] = ["own word", "nobody", "metre", "calibre", "centre", "begin with one", "its balance", "the balance", "take it away", "worked out", "stands out", "stood out", "stood still", "leaned", "shaking", "believe", "was not sure", "left aside", "left out", "held against", "hold it against", "is safe", "safe to", "this is no ", "it is no ", "crossed", "another one", "in the air"];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files: Vec<PathBuf> = ["pilot/src", "pilot/src/plane", "pilot/src/rocket", "pilot-ui/src"].iter().flat_map(|d| std::fs::read_dir(root.join(d)).unwrap()).map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
    files.sort();
    assert!(files.len() > 30, "{}", files.len());
    let mut found = vec![];
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let text = text.split("#[cfg(test)]").next().unwrap();
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
            // Every second piece between quotation marks is a text.
            for t in line.replace("\\\"", "'").split('"').skip(1).step_by(2).map(str::to_lowercase) {
                // "metres" and "nobody" are read in the files of other people, "crossed" is a name in the code, and the keys of JSON stay.
                if ["metres", "nobody", "stable_calibres"].contains(&t.as_str()) || t.starts_with("{crossed} failed") { continue }
                found.extend(NEVER.iter().filter(|w| t.contains(**w)).map(|w| format!("{}:{}: \"{w}\" in \"{t}\"", f.file_name().unwrap().to_string_lossy(), n + 1)));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}
