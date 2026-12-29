//! Rows 24, 26, 29, 37, 43, 45, 71, 106, 164 (and 95). All files are MADE BY THIS TEST. Expected numbers are worked by hand
//! or with python3 (swing tests, parallel axes, places on the sphere of 6371008.8 m).

mod round9_common;
use round9_common::*;

#[test]
fn a_formula_is_worked_out_and_a_gap_is_said() {
    // 3-4-5 and 6-8-10: mean 7.5. -a^2 is -(a^2): -9 and -36.
    let log = "time,a,b\n0,3,4\n1,6,8\n";
    let (code, words, j) = run(&["derive"], &[("f.csv", log)], &["f.csv", "--let", "r = sqrt(a^2 + b^2)", "--let", "n = -a^2"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["signals"][0]["mean"], 7.5, 1e-12);
    close(&j["signals"][1]["min"], -36., 1e-12);
    close(&j["signals"][1]["max"], -9., 1e-12);
    // Eight seconds are missing between the third and the fourth sample.
    let gap = "time,a\n0,1\n1,1\n2,1\n10,1\n11,1\n";
    assert_eq!(run(&["derive"], &[("f.csv", gap)], &["f.csv", "--let", "r = a"]).0, Some(5));
    // Division by nothing is a blank, not a number.
    assert_eq!(run(&["derive"], &[("f.csv", log)], &["f.csv", "--let", "r = a / (a - a)"]).0, Some(5));
    for bad in ["r = sqrt(a", "r = c + 1", "r = r + 1", "a + 1", "r = a b", "r = eval(a)"] {
        assert_eq!(run(&["derive"], &[("f.csv", log)], &["f.csv", "--let", bad]).0, Some(2), "{bad}");
    }
}

#[test]
fn flights_in_which_something_happened_are_found() {
    let hot = "time,alt\n0,100\n1,130\n2,130\n3,90\n";
    let low = "time,alt\n0,1\n1,2\n2,3\n3,2\n";
    let both = [("logs/hot.csv", hot), ("logs/low.csv", low)];
    let (code, words, j) = run(&["find"], &both, &["logs", "--where", "alt > 120"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["flights"][0]["answer"], "FOUND");
    close(&j["flights"][0]["first_s"], 1., 0.);
    close(&j["flights"][0]["longest_s"], 1., 0.);
    assert_eq!(j["flights"][1]["answer"], "no");
    // It held for one second, not for two.
    let (_, _, j) = run(&["find"], &both, &["logs", "--where", "alt > 120", "--for", "2 s"]);
    assert_eq!(j["flights"][0]["answer"], "no");
    let other = [("logs/hot.csv", hot), ("logs/other.csv", "time,speed\n0,1\n1,1\n")];
    let (code, _, j) = run(&["find"], &other, &["logs", "--where", "alt > 120"]);
    assert_eq!(code, Some(5));
    assert_eq!(j["flights"][1]["answer"], "not checked");
    assert_eq!(run(&["find"], &both, &["logs", "--where", "alt"]).0, Some(2));
    // The height stops at 1 s and the log goes on: what came after is not known, so it is not a "no".
    let stops = "time,alt,v\n0,1,0\n1,1,0\n2,,0\n3,,0\n4,,0\n5,,0\n6,,0\n";
    let (code, words, j) = run(&["find"], &[("logs/a.csv", stops)], &["logs", "--where", "alt > 120"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["flights"][0]["answer"], "not checked");
    let (code, words, j) = run(&["derive"], &[("f.csv", stops)], &["f.csv", "--let", "h = alt"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(j["signals"][0]["blank"], 1);
}

#[test]
fn raw_messages_are_listed_and_opened() {
    use pilot::tlog::write::packet;
    let t0 = 1_765_000_000_000_000u64;
    let mut b = vec![];
    packet(&mut b, t0, false, 1, 1, 0, &[0, 0, 0, 0, 2, 3, 81, 4, 3]);
    for k in 1..3u64 {
        let body = [&1000u32.to_le_bytes()[..], &0.5f32.to_le_bytes(), &[0; 20]].concat();
        packet(&mut b, t0 + k * 100_000, false, 1, 1, 30, &body);
    }
    let d = folder();
    std::fs::write(d.join("a.tlog"), &b).unwrap();
    let (code, words, j) = once(&d, &["mavlink"], &["a.tlog"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["rows"][1]["name"], "ATTITUDE");
    assert_eq!(j["rows"][1]["count"], 2);
    close(&j["rows"][1]["rate_hz"], 10., 1e-3);
    let (_, _, j) = once(&d, &["mavlink"], &["a.tlog", "--id", "30", "--show", "1"]);
    assert_eq!(j["picked"], 2);
    assert_eq!(j["rows"].as_array().unwrap().len(), 1);
    assert_eq!(j["rows"][0]["length"], 28);
    close(&j["rows"][0]["fields"]["roll"], 0.5, 0.);
    assert_eq!(j["rows"][0]["fields"]["time_boot_ms"], 1000);
    std::fs::write(d.join("cut.tlog"), &b[..b.len() - 5]).unwrap();
    assert_eq!(once(&d, &["mavlink"], &["cut.tlog"]).0, Some(5));
}

#[test]
fn a_doublet_has_its_steps_at_the_samples() {
    let d = folder();
    let args = ["doublet", "--axis", "roll", "--amplitude", "5 deg", "--max-amplitude", "10 deg", "--half", "0.5 s", "--lead", "2 s", "--tail", "3 s", "--rate", "50 Hz", "--out", "u.csv"];
    let (code, words, j) = once(&d, &["inputs"], &args);
    assert_eq!(code, Some(0), "{words}");
    // (2 + 1 + 3) s at 50 Hz and the first sample.
    assert_eq!(j["rows"], 301);
    let text = std::fs::read_to_string(d.join("u.csv")).unwrap();
    let value = |i: usize| text.lines().nth(2 + i).unwrap().split(',').nth(1).unwrap().parse::<f64>().unwrap();
    assert_eq!([value(99), value(100), value(124), value(125), value(149), value(150)], [0., 5., 5., -5., -5., 0.]);
    // Above the person's own limit: nothing is written.
    let mut over = args;
    over[4] = "11 deg";
    over[16] = "v.csv";
    assert_eq!(once(&d, &["inputs"], &over).0, Some(2));
    assert!(!d.join("v.csv").exists());
    // 0.2 to 4 Hz in 5.3 s is 22.26 half periods: it stops at the 22nd zero, 5.2674 s after the 2 s lead.
    let sweep = ["sweep", "--axis", "roll", "--amplitude", "5 deg", "--max-amplitude", "10 deg", "--from", "0.2 Hz", "--to", "4 Hz", "--duration", "5.3 s", "--lead", "2 s", "--tail", "3 s", "--rate", "50 Hz", "--out", "w.csv"];
    let (code, words, j) = once(&d, &["inputs"], &sweep);
    assert_eq!(code, Some(0), "{words}");
    close(&j["length_s"], 10.267_405, 1e-5);
}

#[test]
fn swing_tests_and_ballast() {
    let (code, words, j) = run(&["inertia"], &[], &["bifilar", "--mass", "2 kg", "--wires", "40 cm", "--length", "1 m", "--time", "24.6 s", "--swings", "10"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["inertia_kg_m2"], 0.12025998353784007, 1e-12);
    let (_, _, j) = run(&["inertia"], &[], &["pendulum", "--mass", "1500 g", "--arm", "30 cm", "--time", "24 s", "--swings", "20"]);
    close(&j["inertia_kg_m2"], 0.025966664461713335, 1e-12);
    // 2 kg at x 0.10 and 0.5 kg at (0.30, 0, 0.05): centre (0.14, 0, 0.01).
    let t = "Base: 2 kg | 0.10 0 0 | 0.02 0.03 0.04 0 0 0\nBallast: w | 500 g | 0.30 0 0.05\nCase: a | w\nLimit: x | 0.10 | 0.14\nLimit: mass | 2.5 kg\nEnd: 5\n";
    let (code, words, j) = run(&["inertia"], &[("f.txt", t)], &["ballast", "f.txt"]);
    assert_eq!(code, Some(5), "z moved and has no limit: {words}");
    for (k, want) in [0.021, 0.047, 0.056, 0., -0.004, 0.].into_iter().enumerate() {
        close(&j["cases"][0]["inertia_kg_m2"][k], want, 1e-12);
    }
    let both = t.replace("End: 5", "Limit: z | 0 | 0.02\nEnd: 6");
    assert_eq!(run(&["inertia"], &[("f.txt", &both)], &["ballast", "f.txt"]).0, Some(0));
    assert_eq!(run(&["inertia"], &[("f.txt", &both.replace("0.14", "0.13"))], &["ballast", "f.txt"]).0, Some(3));
    assert_eq!(run(&["inertia"], &[("f.txt", &both.replace("2.5 kg", "2.4 kg"))], &["ballast", "f.txt"]).0, Some(3));
    let no_mass = both.replace("Limit: mass | 2.5 kg\n", "").replace("End: 6", "End: 5");
    assert_eq!(run(&["inertia"], &[("f.txt", &no_mass)], &["ballast", "f.txt"]).0, Some(5));
}

#[test]
fn scan_patterns_are_written_where_they_should_be() {
    let d = folder();
    let grid = ["grid", "--corner", "51.0,-1.0", "--heading", "0", "--length", "100 m", "--width", "40 m", "--spacing", "20 m", "--altitude", "40 m", "--max-altitude", "60 m", "--out", "g.waypoints"];
    let (code, words, j) = once(&d, &["survey"], &grid);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["waypoints"], 6);
    let text = std::fs::read_to_string(d.join("g.waypoints")).unwrap();
    let at = |i: usize, k: usize| text.lines().nth(2 + i).unwrap().split('\t').nth(k).unwrap().parse::<f64>().unwrap();
    // North up the first line, east across, south down the second.
    assert_eq!([at(0, 7), at(1, 7), at(2, 7), at(3, 7)], [0., 0., 90., 180.]);
    // North 100 m, then 20 m east.
    assert!((at(1, 8) - 51.000_899_32).abs() < 1e-7 && (at(1, 9) + 1.).abs() < 1e-7);
    assert!((at(2, 8) - 51.000_899_32).abs() < 1e-7 && (at(2, 9) + 0.999_714_19).abs() < 1e-7);
    // Rings of 8 round 20 m + 10 m: the legs come to 30 cos(22.5 deg) - 20 = 7.716 m.
    let ring = |least: &str, out: &str| once(&d, &["survey"], &["structure", "--center", "51.0,-1.0", "--structure-radius", "20 m", "--standoff", "10 m", "--min-standoff", least, "--points", "8", "--from-height", "10 m", "--to-height", "20 m", "--step", "5 m", "--max-altitude", "60 m", "--out", out]);
    let (code, words, j) = ring("7.7 m", "s.waypoints");
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["waypoints"], 27);
    assert_eq!(ring("8 m", "t.waypoints").0, Some(3));
    assert!(!d.join("t.waypoints").exists());
    // A path with a corner: 3 lines of 3 points.
    std::fs::write(d.join("p.txt"), "Point: 51.0 | -1.0\nPoint: 51.001 | -1.0\nPoint: 51.001 | -0.998\nEnd: 3\n").unwrap();
    let (code, words, j) = once(&d, &["survey"], &["corridor", "--path", "p.txt", "--width", "40 m", "--spacing", "20 m", "--altitude", "40 m", "--max-altitude", "60 m", "--out", "c.waypoints"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["waypoints"], 9);
}

#[test]
fn a_simulation_is_held_against_the_real_run() {
    let real = "time,x (m)\n0,0\n1,1\n2,2\n3,3\n";
    let sim = "time,x (m)\n100,0\n101,1.25\n102,2\n103,3\n";
    let files = [("sim.csv", sim), ("real.csv", real)];
    let ask = |tol: &str| run(&["simcheck"], &files, &["sim.csv", "real.csv", "--signal", tol, "--align", "start"]);
    let (code, words, j) = ask("x:0.5 m");
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "x")["value"], 0.25, 1e-12);
    assert_eq!(ask("x:0.2 m").0, Some(3));
    // 50 cm is 0.5 m, not 50 m.
    let (code, words, j) = ask("x:20 cm");
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "x")["value"], 25., 1e-9);
    assert_eq!(ask("x:1 s").0, Some(2));
    // Files that name no unit: it has to be said, and the tolerance does not say it.
    let bare = [("sim.csv", "time,x\n0,0\n1,1.25\n"), ("real.csv", "time,x\n0,0\n1,1\n")];
    let plain = |more: &[&str]| run(&["simcheck"], &bare, &[&["sim.csv", "real.csv", "--signal", "x:50 cm", "--align", "start"], more].concat()).0;
    assert_eq!(plain(&[]), Some(2));
    assert_eq!(plain(&["--unit", "x:m"]), Some(0));
    // The real run stops before the simulation does.
    let early = [("sim.csv", sim), ("real.csv", "time,x (m)\n0,0\n1,1\n")];
    assert_eq!(run(&["simcheck"], &early, &["sim.csv", "real.csv", "--signal", "x:0.5 m", "--align", "start"]).0, Some(5));
    // The simulation stops early.
    let short = [("sim.csv", "time,x (m)\n100,0\n101,1\n102,2\n"), ("real.csv", real)];
    assert_eq!(run(&["simcheck"], &short, &["sim.csv", "real.csv", "--signal", "x:0.5 m", "--align", "start"]).0, Some(5));
}

#[test]
fn go_needs_every_station_and_fresh_weather() {
    let limits = "Wind <= 15 kt\nAge <= 60 min\n";
    let values = "Wind: 10 kt\nTime: 2026-12-23T09:40Z\n";
    let poll = "Station: Pilot\nStation: Range\nAnswer: Pilot | go | A | 2026-12-23T09:50Z | -\nAnswer: Range | go | B | 2026-12-23T09:50Z | -\nEnd: 4\n";
    let ask = |poll: &str, limits: &str, values: &str| run(&["gonogo"], &[("p.txt", poll), ("l.txt", limits), ("v.txt", values)], &["p.txt", "--weather", "l.txt", "--values", "v.txt", "--now", "2026-12-23T10:00Z", "--max-poll-age", "30 min"]).0;
    assert_eq!(ask(poll, limits, values), Some(0));
    assert_eq!(ask(&poll.replace("Range | go", "Range | no-go"), limits, values), Some(3));
    assert_eq!(ask(&poll.replace("Answer: Range | go | B | 2026-12-23T09:50Z | -\n", "").replace("End: 4", "End: 3"), limits, values), Some(5));
    assert_eq!(ask(&poll.replace("B | 2026-12-23T09:50Z", "B | 2026-12-23T10:05Z"), limits, values), Some(5), "after now");
    assert_eq!(ask(&poll.replace("B | 2026-12-23T09:50Z", "B | 2026-12-23T09:00Z"), limits, values), Some(5), "too old");
    assert_eq!(ask(poll, "Wind <= 15 kt\n", values), Some(5), "no age limit");
    assert_eq!(ask(poll, "Age <= 60 min\n", values), Some(5), "no weather limit");
    assert_eq!(ask(poll, limits, &values.replace("09:40Z", "10:10Z")), Some(5), "weather of the future");
    assert_eq!(ask(poll, limits, &values.replace("10 kt", "16 kt")), Some(3));
}

#[test]
fn a_site_assessment_needs_all_three_and_is_dated() {
    let t = "Place: 51.0,-1.0 | 300 m\nAirspace: class G | stay low | ok | A | 2026-12-20\nPeople: two walkers | spotter | ok | A | 2026-12-20\nGround: power line east | keep west | ok | A | 2026-12-20\nEnd: 4\n";
    let ask = |t: &str, date: &str, place: &str| run(&["site"], &[("f.txt", t)], &["f.txt", "--date", date, "--place", place, "--max-age-days", "30"]).0;
    assert_eq!(ask(t, "2026-12-23", "51.001,-1.0"), Some(0));
    assert_eq!(ask(t, "2026-12-19", "51.001,-1.0"), Some(5), "written after the day");
    assert_eq!(ask(t, "2027-02-01", "51.001,-1.0"), Some(5), "old");
    assert_eq!(ask(t, "2026-12-23", "51.01,-1.0"), Some(3), "1.1 km away");
    assert_eq!(ask(&t.replace("| keep west | ok", "| keep west | not-ok"), "2026-12-23", "51.0,-1.0"), Some(3));
    assert_eq!(ask(&t.replace("Ground: power line east | keep west | ok | A | 2026-12-20\n", "").replace("End: 4", "End: 3"), "2026-12-23", "51.0,-1.0"), Some(5));
}
