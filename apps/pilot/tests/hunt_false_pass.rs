//! Wrong answers that said PASS, found by reading. Every log is MADE BY THIS TEST. Each input gave a PASS before, and the
//! same input without its fault still passes.

mod round9_common;
use round9_common::*;

/// Rows of a table: a heading and one line for each.
fn rows(head: &str, lines: impl Iterator<Item = String>) -> String {
    lines.fold(format!("{head}\n"), |s, l| s + &l + "\n")
}

/// Two rows at 1 s: 0.5 rad and 9 rad. The reader keeps the first, and the limit of 2 rad was "never beyond".
#[test]
fn two_numbers_at_one_time_do_not_pass() {
    let clean = rows("time,elbow (rad)", (0..=20).map(|i| format!("{},0.5", f64::from(i) / 10.)));
    let two = clean.replace("\n1,0.5\n", "\n1,0.5\n1,9\n");
    assert_ne!(clean, two);
    let args = ["l.csv", "--joint", "elbow", "--pos", "elbow", "--pos-max", "2 rad"];
    let (code, words, j) = run(&["joints"], &[("l.csv", &two)], &args);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "elbow position max")["result"], "Not checked");
    assert!(words.contains("two different numbers at 1 s"), "{words}");
    let (code, words, _) = run(&["joints"], &[("l.csv", &clean)], &args);
    assert_eq!(code, Some(0), "{words}");
    // The estimate that jumps from 100 m to 200 m and back in that one row.
    let clean = rows("time,alt (m)", (0..=20).map(|i| format!("{i},100")));
    let two = clean.replace("\n5,100\n", "\n5,100\n5,200\n");
    let args = ["l.csv", "--jump", "alt | 0.5 m"];
    let (code, words, _) = run(&["estimator"], &[("l.csv", &two)], &args);
    assert_eq!(code, Some(5), "{words}");
    let (code, words, _) = run(&["estimator"], &[("l.csv", &clean)], &args);
    assert_eq!(code, Some(0), "{words}");
}

/// The encoder is lost at 1.6 s and the log goes on to 2 s: its last cells are blank.
#[test]
fn a_joint_whose_sensor_stops_before_the_log_does_not_pass() {
    let log = |last: i32| rows("time,elbow (rad)", (0..=20).map(|i| format!("{},{}", f64::from(i) / 10., if i <= last { "0.5" } else { "" })));
    let args = ["l.csv", "--joint", "elbow", "--pos", "elbow", "--pos-max", "2 rad"];
    let (code, words, _) = run(&["joints"], &[("l.csv", &log(16))], &args);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 1.6 s only") && words.contains("from 0 to 2 s"), "{words}");
    // A limit that was beaten stays FAIL, and one blank at the end is no hole.
    let (code, words, _) = run(&["joints"], &[("l.csv", &log(16))], &["l.csv", "--joint", "elbow", "--pos", "elbow", "--pos-max", "0.4 rad"]);
    assert_eq!(code, Some(3), "{words}");
    let (code, words, _) = run(&["joints"], &[("l.csv", &log(19))], &args);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn an_arm_is_not_held_against_its_own_command_or_past_its_last_answer() {
    // The answer is the command up to 8 s, and blank from 8.1 s to 10 s, where the command goes on.
    let log = rows("time,cmd (rad),pos (rad)", (0..=100).map(|i| { let t = f64::from(i) / 10.; format!("{t},{t},{}", if i <= 80 { t.to_string() } else { String::new() }) }));
    let ask = |answer: &str, more: &[&str]| run(&["arm"], &[("a.csv", &log)], &[&["a.csv", "--joint", "elbow", "--command", "cmd", "--answer", answer, "--worst-max", "0.1 rad"][..], more].concat());
    let (code, words, _) = ask("cmd", &[]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("the same signal") && !words.contains("PASS"), "{words}");
    let (code, words, _) = ask("pos", &[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 8 s only"), "{words}");
    // The part that has an answer, asked for by its end.
    let (code, words, _) = ask("pos", &["--to", "8 s"]);
    assert_eq!(code, Some(0), "{words}");
}

/// The plan is the diagonal from (0,0) to (10,10). The robot drove from (0,10) to (10,0): it begins 7.07 m off. With x named
/// for both, every point lay on the plan.
#[test]
fn a_path_needs_two_signals() {
    let log = rows("time,x (m),y (m)", (0..=10).map(|i| format!("{i},{i},{}", 10 - i)));
    let plan = "x (m),y (m)\n0,0\n10,10\n";
    let ask = |y: &str| run(&["path"], &[("l.csv", &log), ("p.csv", plan)], &["l.csv", "--x", "x", "--y", y, "--path", "p.csv", "--cross-max", "0.1 m", "--end-max", "0.2 m"]);
    let (code, words, _) = ask("x");
    assert_eq!(code, Some(2), "{words}");
    assert!(!words.contains("PASS"), "{words}");
    let (code, words, _) = ask("y");
    assert_eq!(code, Some(3), "{words}");
}

#[test]
fn a_motor_current_that_stops_early_or_one_signal_named_for_two_does_not_pass() {
    // 10 A, and 30 A from 3 s to 7 s: 2233.3333 A2s above 20 A, as worked out in round9_motor_current.rs. Then no current for 4 s.
    let log = |blank: usize| rows("time,current (A),n (rpm)", (0..15 + blank).map(|i| format!("{i},{},0", if i >= 15 { "" } else if (3..=7).contains(&i) { "30" } else { "10" })));
    let args = ["t.csv", "--current", "current", "--continuous", "20 A", "--i2t", "2300 A2s"];
    let (code, words, _) = run(&["motor-current"], &[("t.csv", &log(4))], &args);
    assert_eq!(code, Some(5), "{words}");
    let (code, words, _) = run(&["motor-current"], &[("t.csv", &log(0))], &args);
    assert_eq!(code, Some(0), "{words}");
    // A stall from 2.0 s to 2.9 s, 0.9 s long. The command named as the speed is never low while it is high.
    let stall = rows("time,current (A),command (%),speed (rpm)", (0..=60).map(|i| { let s = (20..=29).contains(&i); format!("{},{},{},{}", f64::from(i) / 10., if s { 25 } else { 8 }, if i >= 5 { 50 } else { 0 }, if s || i < 5 { 0 } else { 3000 }) }));
    let ask = |speed: &str, low: &str| run(&["motor-current"], &[("s.csv", &stall)], &["s.csv", "--current", "current", "--continuous", "30 A", "--i2t", "100 A2s", "--speed", speed, "--command", "command", "--stall-current", "15 A", "--command-min", "20 %", "--speed-low", low, "--stall-time", "0.5 s"]);
    let (code, words, _) = ask("command", "10 %");
    assert_eq!(code, Some(2), "{words}");
    assert!(!words.contains("PASS"), "{words}");
    let (code, words, _) = ask("speed", "500 rpm");
    assert_eq!(code, Some(3), "{words}");
}

#[test]
fn a_battery_phase_needs_the_whole_of_what_its_mean_is_taken_over() {
    // 10 A for 10 min is 1666.6667 mAh of the 4000 that can be used.
    let ask = |log: &str, span: &str| run(&["battery"], &[("m.txt", &format!("Phase: cruise | 10 min | log f.csv | current (A){span}\n")), ("f.csv", log)], &["m.txt", "--capacity", "5000 mAh", "--reserve", "20 %"]);
    // The sensor stops at 60 s and the log goes on to 76 s: that is no mean of the whole log.
    let stops = rows("time,current (A)", (0..=76).map(|i| format!("{i},{}", if i <= 60 { "10" } else { "" })));
    let (code, words, _) = ask(&stops, "");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 60 s only"), "{words}");
    let (code, words, j) = ask(&stops, " | 0 s to 60 s");
    assert_eq!(code, Some(0), "{words}");
    close(&j["needed"], 1666.6666667, 1e-6);
    // No sample from 56 s to 63 s, and a span that begins at 60 s, inside that hole: 3 s of it are a guess.
    let hole = rows("time,current (A)", (0..=100).filter(|i| !(57..63).contains(i)).map(|i| format!("{i},10")));
    let (code, words, _) = ask(&hole, " | 60 s to 100 s");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("gap of 7 s from 56 s"), "{words}");
    let (code, words, _) = ask(&hole, " | 64 s to 100 s");
    assert_eq!(code, Some(0), "{words}");
}

/// 0.01 and -0.01 deg/s in turn: mean 0, standard deviation 0.01. The sensor stops at 79 s, and the log at 99 s.
#[test]
fn a_still_log_is_still_only_as_long_as_the_sensor_was_read() {
    let log = rows("time,gyro (deg/s)", (0..100).map(|i| format!("{i},{}", if i >= 80 { "" } else if i % 2 == 0 { "0.01" } else { "-0.01" })));
    let ask = |more: &[&str]| run(&["noise"], &[("n.csv", &log)], &[&["n.csv", "--signal", "gyro", "--motion-max", "0.5 deg/s", "--reference", "0 deg/s", "--noise-max", "0.1 deg/s"][..], more].concat());
    let (code, words, _) = ask(&[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 79 s only"), "{words}");
    let (code, words, _) = ask(&["--to", "79 s"]);
    assert_eq!(code, Some(0), "{words}");
}

/// 0.01 and 5 deg/s, both at 90 s: that is a doubt about the whole log, and none about the part up to 80 s.
#[test]
fn two_numbers_outside_the_part_that_is_judged_change_nothing() {
    let clean = rows("time,gyro (deg/s)", (0..100).map(|i| format!("{i},{}", if i % 2 == 0 { "0.01" } else { "-0.01" })));
    let two = clean.replace("\n90,0.01\n", "\n90,0.01\n90,5\n");
    assert_ne!(clean, two);
    let ask = |more: &[&str]| run(&["noise"], &[("n.csv", &two)], &[&["n.csv", "--signal", "gyro", "--motion-max", "0.5 deg/s", "--reference", "0 deg/s", "--noise-max", "0.1 deg/s"][..], more].concat());
    let (code, words, _) = ask(&[]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 90 s"), "{words}");
    let (code, words, _) = ask(&["--to", "79 s"]);
    assert_eq!(code, Some(0), "{words}");
}

/// The fin of round9_flutter.rs flutters at 220.80582 m/s at sea level. The way up is 100 m/s at most, the fall is 250 m/s.
#[test]
fn a_fall_faster_than_the_flutter_speed_is_not_skipped() {
    let sim = |fall: &str| format!("time,vertical velocity (m/s),altitude (m)\n0,0,0\n1,100,50\n2,50,120\n3,0,140\n4,-100,100\n5,{fall},0\n");
    let args = ["--shear-modulus", "2.6 GPa", "--root-chord", "150 mm", "--tip-chord", "75 mm", "--span", "100 mm", "--thickness", "3 mm", "--factor", "1.5", "--sim", "f.csv", "--speed", "vertical velocity", "--altitude", "altitude"];
    let (code, words, j) = run(&["flutter"], &[("f.csv", &sim("-250"))], &args);
    assert_eq!(code, Some(3), "{words}");
    close(&j["flutter_speed_m_s"], 220.80582, 1e-4);
    close(&j["worst_speed_m_s"], 250., 1e-9);
    let (code, words, _) = run(&["flutter"], &[("f.csv", &sim("-120"))], &args);
    assert_eq!(code, Some(0), "{words}");
    // The speed and the height stop at 5 s, and the simulation goes on to 9 s.
    let stops = sim("-120").replace("(m)\n", "(m),mass (kg)\n").replace(",0\n1,", ",0,2\n1,").replace(",50\n", ",50,2\n").replace(",120\n", ",120,2\n").replace(",140\n", ",140,2\n").replace(",100\n", ",100,2\n").replace("-120,0\n", "-120,0,2\n") + "6,,,2\n7,,,2\n8,,,2\n9,,,2\n";
    let (code, words, _) = run(&["flutter"], &[("f.csv", &stops)], &args);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 5 s only"), "{words}");
}

/// A run held against itself is 0 off. Two numbers at one time: the second real one, 9 m, is far beyond the tolerance.
#[test]
fn a_run_is_not_held_against_itself() {
    let real = "time,x (m)\n0,0\n1,1\n2,2\n3,3\n";
    let sim = "time,x (m)\n0,0\n1,1.25\n2,2\n3,3\n";
    let ask = |a: &str, b: &str| run(&["simcheck"], &[("sim.csv", a), ("real.csv", b)], &["sim.csv", "real.csv", "--signal", "x:0.5 m", "--align", "start"]);
    let (code, words, _) = ask(real, real);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("the same log") && !words.contains("PASS"), "{words}");
    let (code, words, _) = run(&["simcheck"], &[("real.csv", real)], &["real.csv", "real.csv", "--signal", "x:0.5 m", "--align", "start"]);
    assert_eq!(code, Some(2), "{words}");
    let (code, words, _) = ask(sim, "time,x (m)\n0,0\n1,1\n1,9\n2,2\n3,3\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 1 s"), "{words}");
    let (code, words, _) = ask(sim, real);
    assert_eq!(code, Some(0), "{words}");
}

/// 30 m/s and 500 m from 0 s to 12 s, one sample a second: held 12 s.
#[test]
fn a_test_point_is_not_flown_by_a_number_that_may_be_wrong() {
    let plan = "Tolerance: speed 2 m/s | altitude 30 m\nPoint: A | speed 30 m/s | altitude 500 m\nEnd: 1\n";
    let record = "Flight: f | log l.csv | speed IAS | altitude alt | hold 12 s\nEnd: 1\n";
    let log = rows("time,IAS (m/s),alt (m)", (0..=12).map(|i| format!("{i},30,500")));
    let ask = |log: &str| run(&["testpoints"], &[("p.txt", plan), ("r.txt", record), ("l.csv", log)], &["p.txt", "--record", "r.txt"]);
    let (code, words, _) = ask(&log);
    assert_eq!(code, Some(0), "{words}");
    // No line end: the last 500 can be the first three digits of 5000. Without it the point was held for 11 s.
    let (code, words, _) = ask(log.trim_end());
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("for 11 s at most"), "{words}");
    // 500 m and 900 m, both at 6 s: 5 s before it and 5 s after it are sure.
    let (code, words, _) = ask(&log.replace("\n6,30,500\n", "\n6,30,500\n6,30,900\n"));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("for 5 s at most"), "{words}");
    // One sample more, and the 12 s do not need the last one.
    let (code, words, _) = ask(&(log.clone() + "13,30,500"));
    assert_eq!(code, Some(0), "{words}");
}

/// Motor 200 g at 100 mm, Battery 300 g at 200 mm and a payload at 400 mm. With 100 g of payload it is 600 g and the CG is at
/// 120 000 / 600 = 200 mm; with 1000 g it is 1500 g, over the 800 g. A file cut after two of the three zeros said PASS.
#[test]
fn an_aircraft_file_that_is_cut_inside_a_mass_is_refused() {
    let plane = |end: &str| format!("name = \"Test plane\"\n[[surface]]\nname = \"Wing\"\nsort = \"wing\"\nat = [100, 0, 0]\nstations = [ {{ y = 0, chord = 200 }}, {{ y = 500, chord = 200 }} ]\n[[item]]\nname = \"Motor\"\nmass = 200\nat = [100, 0, 0]\n[[item]]\nname = \"Battery\"\nmass = 300\nat = [200, 0, 0]\n[[item]]\nname = \"Payload\"\nat = [400, 0, 0]\n{end}");
    let sheet = "Forward limit: 160 mm\nAft limit: 250 mm\nMax mass: 800 g\nIn the items: Wing\nCase: Empty\n";
    let ask = |end: &str| run(&["balance"], &[("t.plane", &plane(end)), ("balance.txt", sheet)], &["t.plane"]);
    let (code, words, _) = ask("mass = 1000\n");
    assert_eq!(code, Some(3), "{words}");
    let (code, words, _) = ask("mass = 100");
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("may be cut") && !words.contains("PASS"), "{words}");
    let (code, words, _) = ask("mass = 100\n");
    assert_eq!(code, Some(0), "{words}");
    // The example aircraft is 2460 g. With 300 g more it is over 2.5 kg, and with the 30 g of a cut file it was not.
    let design = |end: &str| format!("{}\n[[item]]\nname = \"Load\"\nat = [300, 0, 0]\n{end}", pilot::plane::doc::FIRST);
    let ask = |end: &str| run(&["require"], &[("r.txt", "Require: mass <= 2.5 kg\nEnd: 1\n"), ("a.plane", &design(end))], &["r.txt", "a.plane"]);
    assert_eq!(ask("mass = 300\n").0, Some(3));
    assert_eq!(ask("mass = 30").0, Some(2));
    let (_, words, j) = ask("mass = 30\n");
    assert_eq!(check(&j, "a.plane: mass <= 2.5 kg")["result"], "PASS", "{words}");
}

/// The gain is -2, 4, -4 and -20 dB: up through 0 dB at a third of the first step (phase -73.333, margin 106.667 deg) and down
/// in the middle of the second (phase -115, margin 65 deg). Where it came down before 10 Hz is not in the sweep.
#[test]
fn a_sweep_that_begins_under_0_db_has_not_seen_every_crossing() {
    let rest = "10,-2,-60\n20,4,-100\n40,-4,-130\n80,-20,-175\n";
    let ask = |rows: &str| run(&["margins"], &[("s.csv", rows)], &["s.csv", "--open-loop", "--pm-min", "45", "--max-step", "0.5"]);
    let (code, words, _) = ask(rest);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("already under 0 dB"), "{words}");
    // From 3 dB at 5 Hz: the first crossing is at phase -56, a margin of 124 deg, and 65 is still the worst.
    let (code, words, j) = ask(&format!("5,3,-50\n{rest}"));
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Phase margin")["value"], 65., 1e-9);
}

/// p' = u - p, 20 samples a second for 6 s, with a doublet of 1 from 1 s to 3 s: each step p goes to p e + u (1 - e), with
/// e = exp(-0.05). So A is -1 and B is 1, or a gain of 1 and a time constant of 1 s.
#[test]
fn a_model_is_not_made_from_a_part_of_the_log_or_from_two_numbers_at_one_time() {
    let log = |last: i32, two: bool| {
        let (mut s, mut p) = (String::from("time,p,u\n"), 0.0_f64);
        let e = (-0.05_f64).exp();
        for i in 0..=120 {
            let t = f64::from(i) * 0.05;
            let u = match i { 20..=39 => 1., 40..=59 => -1., _ => 0. };
            s += &if i <= last { format!("{t},{p},{u}\n") } else { format!("{t},,{u}\n") };
            if two && i == 80 {
                s += &format!("{t},25,{u}\n");
            }
            p = p * e + u * (1. - e);
        }
        s
    };
    for names in [["--states", "p", "--inputs", "u"], ["--output", "p", "--input", "u"]] {
        let ask = |log: &str, more: &[&str]| run(&["identify"], &[("l.csv", log)], &[&["l.csv", "--fit-min", "90 %"][..], &names, more].concat());
        let (code, words, _) = ask(&log(120, false), &[]);
        assert_eq!(code, Some(0), "{words}");
        // p is blank from 4.55 s on.
        let (code, words, _) = ask(&log(90, false), &[]);
        assert_eq!(code, Some(5), "{words}");
        assert!(words.contains("what happened in the rest is not known"), "{words}");
        // The part that is known, asked for by name.
        let (code, words, _) = ask(&log(90, false), &["--to", "4.5 s"]);
        assert_eq!(code, Some(0), "{words}");
        let (code, words, _) = ask(&log(120, true), &[]);
        assert_eq!(code, Some(5), "{words}");
        assert!(words.contains("two different numbers at 4 s"), "{words}");
    }
}

/// 100 m and 200 m, both at 2 s: "was it ever above 120 m" was answered with no, and the mean of 100 m with no doubt.
#[test]
fn a_question_about_two_numbers_at_one_time_is_not_answered_with_no() {
    let clean = "time,alt\n0,100\n1,100\n2,100\n3,100\n";
    let two = "time,alt\n0,100\n1,100\n2,100\n2,200\n3,100\n";
    for (log, code, answer) in [(clean, 0, "no"), (two, 5, "not checked")] {
        let (is, words, j) = run(&["find"], &[("logs/a.csv", log)], &["logs", "--where", "alt > 120"]);
        assert_eq!(is, Some(code), "{words}");
        assert_eq!(j["flights"][0]["answer"], answer, "{words}");
        let (is, words, _) = run(&["derive"], &[("a.csv", log)], &["a.csv", "--let", "h = alt"]);
        assert_eq!(is, Some(code), "{words}");
    }
}

/// A takeoff that says only how high, 50 m above the sea, before places with heights above the home: the frames said PASS.
#[test]
fn a_takeoff_without_a_place_has_a_frame_of_altitude_too() {
    let file = |frame: i32| format!("QGC WPL 110\n0 1 0 16 0 0 0 0 10 20 100 1\n1 0 {frame} 22 0 0 0 0 0 0 50 1\n2 0 3 16 0 0 0 0 10.001 20 60 1\n3 0 3 21 0 0 0 0 10.001 20 0 1\n");
    let ask = |frame: i32| run(&["mission"], &[("m.waypoints", file(frame).as_str())], &["check", "m.waypoints"]);
    // Mixed frames alone are no FAIL since 24 December 2026. The home is at 100 m, so a takeoff to 50 m above the sea is still no PASS.
    let (code, words, j) = ask(0);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Altitude frames")["result"], "Not checked", "{words}");
    assert!(words.contains("item(s) 1 are above sea level in the file, and not higher than the home at 100 m"), "{words}");
    assert_eq!(ask(3).0, Some(0));
}
