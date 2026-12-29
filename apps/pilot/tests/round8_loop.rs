//! Round 8, row 163: `pilot loop`. The stamps are MADE BY THIS TEST (a made-up control loop of 10 ms).
//! 21 stamps in microseconds, with these 20 intervals in us: five of 10000, one of 10500, four of 10000, one of 9800, three of
//! 10000, one of 14000, five of 10000. The stamps are 0 10000 20000 30000 40000 50000 60500 70500 80500 90500 100500 110300 120300
//! 130300 140300 154300 164300 174300 184300 194300 204300.
//! Worked a second way (python3): mean interval 10215 us (97.8952520802741 Hz), standard deviation (n - 1) 899.2833403971127 us,
//! the worst size of (interval - 10000 us) is 4000 us (the interval of 14000), the shortest 9800 us, the longest 14000 us.
//! Against a deadline of 12 ms one interval is missed (the 14000); against 14 ms none (equal passes).

use std::process::Command;

use pilot::ulog::write::{data, header, msg, subscribe};
use serde_json::Value;

fn run_bytes(files: &[(&str, &[u8])], args: &[&str]) -> (Option<i32>, String, Value) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round8-loop-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    let ask = |extra: &[&str]| Command::new(env!("CARGO_BIN_EXE_pilot")).arg("loop").args(args).args(extra).current_dir(&d).output().unwrap();
    let (w, j) = (ask(&[]), ask(&["--json"]));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

fn run(file: &str, args: &[&str]) -> (Option<i32>, String, Value) {
    run_bytes(&[("l.csv", file.as_bytes())], args)
}

const INTERVALS: [u64; 20] = [10000, 10000, 10000, 10000, 10000, 10500, 10000, 10000, 10000, 10000, 9800, 10000, 10000, 10000, 14000, 10000, 10000, 10000, 10000, 10000];

fn stamps(steps: &[u64]) -> Vec<u64> {
    let mut t = vec![0];
    for s in steps {
        t.push(t[t.len() - 1] + s);
    }
    t
}

fn csv(head: &str, t: &[u64], scale: f64) -> String {
    let mut s = format!("{head}\n");
    for (i, x) in t.iter().enumerate() {
        s += &format!("{},{i}\n", *x as f64 * scale);
    }
    s
}

fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap_or_else(|| panic!("{j}")).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}: {j}"))
}

fn close(a: &Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

fn log() -> String {
    csv("time_us,n", &stamps(&INTERVALS), 1.)
}

#[test]
fn jitter_and_missed_deadlines_by_hand() {
    let (code, words, j) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "14 ms", "--jitter-max", "5 ms"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["mean_interval_s"], 0.010215, 1e-12);
    close(&j["std_s"], 0.0008992833403971127, 1e-12);
    close(&j["rate_hz"], 97.8952520802741, 1e-6);
    close(&j["worst_deviation_s"], 0.004, 1e-12);
    close(&j["shortest_s"], 0.0098, 1e-12);
    close(&j["longest_s"], 0.014, 1e-12);
    assert_eq!((j["intervals"].as_u64(), j["missed"].as_u64()), (Some(20), Some(0)));
    close(&check(&j, "Jitter")["margin"], 1., 1e-9);
    assert_eq!(j["logged_rate"], true);
    assert!(words.contains("THIS IS THE LOGGED RATE"), "{words}");
}

#[test]
fn a_missed_deadline_fails_unless_it_is_allowed_and_equal_passes() {
    let (code, words, j) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(j["missed"].as_u64(), Some(1));
    assert_eq!(j["first_missed"][0]["at"], "line 17");
    close(&j["first_missed"][0]["interval_s"], 0.014, 1e-12);
    assert!(words.contains("1 interval(s) longer than the deadline"), "{words}");
    let (code, words, _) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--missed-max", "1"]);
    assert_eq!(code, Some(0), "{words}");
    let (code, words, j) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "14 ms"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Missed deadlines")["margin"], 0., 1e-12);
    // Just under: 13.9 ms.
    let (code, _, _) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "13.9 ms"]);
    assert_eq!(code, Some(3));
}

#[test]
fn jitter_exactly_at_the_limit_passes_just_past_it_fails() {
    let (code, words, j) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "14 ms", "--jitter-max", "4 ms"]);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "Jitter")["margin"], 0., 1e-9);
    let (code, words, j) = run(&log(), &["l.csv", "--period", "10 ms", "--deadline", "14 ms", "--jitter-max", "3.9 ms"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Jitter")["margin"], -0.1, 1e-9);
}

#[test]
fn the_unit_of_the_stamps_comes_from_the_heading_or_the_line() {
    // Milliseconds in the heading, and the same loop.
    let ms = csv("time (ms),n", &stamps(&INTERVALS), 1e-3);
    let (code, words, j) = run(&ms, &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(3), "{words}");
    close(&j["mean_interval_s"], 0.010215, 1e-12);
    // Seconds, with the unit on the command line.
    let s = csv("t,n", &stamps(&INTERVALS), 1e-6);
    let (code, words, _) = run(&s, &["l.csv", "--period", "10 ms", "--deadline", "14 ms", "--stamps", "t", "--stamps-unit", "s"]);
    assert_eq!(code, Some(0), "{words}");
    // A named column that is not the first.
    let two = "n,t_us\n0,0\n1,10000\n2,20000\n3,30000\n4,40000\n5,50000\n6,60000\n7,70000\n8,80000\n9,90000\n10,100000\n";
    let (code, words, j) = run(two, &["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--stamps", "t_us"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["intervals"].as_u64(), Some(10));
}

#[test]
fn a_log_that_was_thinned_out_or_has_a_clock_that_jumps_is_not_checked() {
    // One row in four cycles.
    let thin = csv("time_us,n", &stamps(&[40000; 20]), 1.);
    let (code, words, _) = run(&thin, &["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--jitter-max", "1 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("thinned out") && words.contains("one row in 4"), "{words}");
    assert!(!words.contains("PASS"), "{words}");
    // Faster than the loop.
    let fast = csv("time_us,n", &stamps(&[2000; 20]), 1.);
    let (code, words, _) = run(&fast, &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("faster than the loop"), "{words}");
    // The clock goes back after the 10th stamp.
    let mut t = stamps(&[10000; 20]);
    t[10] = 5000;
    let (code, words, _) = run(&csv("time_us,n", &t, 1.), &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("the clock jumps at line"), "{words}");
    // A stamp that repeats.
    let mut t = stamps(&[10000; 20]);
    t[7] = t[6];
    let (code, words, _) = run(&csv("time_us,n", &t, 1.), &["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--jitter-max", "5 ms"]);
    assert_eq!(code, Some(5), "{words}");
    // A step of two seconds.
    let mut s = INTERVALS;
    s[9] = 2_000_000;
    let (code, words, _) = run(&csv("time_us,n", &stamps(&s), 1.), &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("a step of 1 s or more is taken for a jump"), "{words}");
    // The jump can be moved by the person: 3 s would pass 2 s.
    let (code, words, _) = run(&csv("time_us,n", &stamps(&s), 1.), &["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--jump", "3 s"]);
    assert_eq!(code, Some(3), "the late cycle is a missed deadline now: {words}");
    // Only 5 intervals.
    let (code, words, _) = run(&csv("time_us,n", &stamps(&[10000; 5]), 1.), &["l.csv", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("only 5 intervals"), "{words}");
    // A file with no line end: the last stamp may be cut.
    let l = log();
    let (code, words, _) = run(l.trim_end(), &["l.csv", "--period", "10 ms", "--deadline", "14 ms"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("cut"), "{words}");
}

fn ulog(steps: &[u64]) -> Vec<u8> {
    let mut v = header(1_000);
    msg(&mut v, b'F', b"ctl:uint64_t timestamp;float v;");
    subscribe(&mut v, 0, 1, "ctl");
    for t in stamps(steps) {
        let mut g = (1_000_000 + t).to_le_bytes().to_vec();
        g.extend_from_slice(&1f32.to_le_bytes());
        data(&mut v, 1, &g);
    }
    v
}

#[test]
fn a_ulog_is_read_through_the_sample_times_of_a_signal() {
    let u = ulog(&INTERVALS);
    let (code, words, j) = run_bytes(&[("f.ulg", &u)], &["f.ulg", "--signal", "ctl.v", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(j["missed"].as_u64(), Some(1));
    close(&j["mean_interval_s"], 0.010215, 1e-9);
    close(&j["std_s"], 0.0008992833403971127, 1e-9);
    // It needs the signal to be named.
    let (code, words, _) = run_bytes(&[("f.ulg", &u)], &["f.ulg", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(2), "{words}");
    let (code, _, _) = run_bytes(&[("f.ulg", &u)], &["f.ulg", "--signal", "ctl.nothing", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(2));
    let (code, _, _) = run_bytes(&[("f.ulg", &u)], &["f.ulg", "--signal", "ctl.v", "--stamps", "t", "--period", "10 ms", "--deadline", "12 ms"]);
    assert_eq!(code, Some(2));
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let ok = log();
    let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
    let nan = ok.replace("50000,5", "nan,5");
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        ("no period", ok.clone(), v(&["l.csv", "--deadline", "12 ms"])),
        ("no deadline", ok.clone(), v(&["l.csv", "--period", "10 ms"])),
        ("a period with no unit", ok.clone(), v(&["l.csv", "--period", "10", "--deadline", "12 ms"])),
        ("a period of the wrong kind", ok.clone(), v(&["l.csv", "--period", "10 m", "--deadline", "12 ms"])),
        ("a period of zero", ok.clone(), v(&["l.csv", "--period", "0 ms", "--deadline", "12 ms"])),
        ("a negative period", ok.clone(), v(&["l.csv", "--period", "-10 ms", "--deadline", "12 ms"])),
        ("a deadline shorter than the period", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "9 ms"])),
        ("a jitter limit of zero", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--jitter-max", "0 ms"])),
        ("a missed limit that is not whole", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--missed-max", "1.5"])),
        ("a negative missed limit", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--missed-max", "-1"])),
        ("a jump shorter than the deadline", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--jump", "11 ms"])),
        ("no unit for the stamps", csv("time,n", &stamps(&INTERVALS), 1.), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("the heading and the line differ", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--stamps-unit", "ms"])),
        ("a unit of time that is not known", csv("time (min),n", &stamps(&INTERVALS), 1.), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("a column that is not there", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--stamps", "clock"])),
        ("a stamp that is nan", nan, v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("a word for a stamp", ok.replace("50000,5", "soon,5"), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("a blank stamp", ok.replace("50000,5", ",5"), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("a decimal comma", ok.replace("50000,5", "50000,5,5"), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("a file with no heading", "0,0\n10000,1\n20000,2\n".to_string(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("one stamp", "time_us,n\n0,0\n".to_string(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("an empty file", String::new(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms"])),
        ("--signal for a table", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--signal", "n"])),
        ("an unknown flag", ok.clone(), v(&["l.csv", "--period", "10 ms", "--deadline", "12 ms", "--wrong"])),
        ("a file that is not there", ok.clone(), v(&["gone.csv", "--period", "10 ms", "--deadline", "12 ms"])),
    ];
    for (name, file, args) in cases {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, words, _) = run(&file, &a);
        assert_eq!(code, Some(2), "{name}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{name}: {words}");
    }
}
