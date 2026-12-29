//! Wrong answers that said PASS in the checks of one flight and of a folder of flights, found by reading. Every log is MADE BY
//! THIS TEST. Each input gave a PASS before, and the same input without its fault still passes.

mod round9_common;
use round9_common::*;

/// Rows of a table: a heading and one line for each.
fn rows(head: &str, lines: impl Iterator<Item = String>) -> String {
    lines.fold(format!("{head}\n"), |s, l| s + &l + "\n")
}

/// The code and the words of a check whose sheet lies beside the log.
fn sheet(cmd: &str, log: &str, text: &str) -> (Option<i32>, String) {
    let (code, words, _) = run(&[cmd], &[("l.csv", log), (&format!("{cmd}.txt"), text)], &["l.csv"]);
    (code, words)
}

/// 10 samples a second for 10 s. The command steps from 0 to 1 at 2 s; the response is a ramp from 2 s to 3 s and holds 1. It
/// has samples up to `last`. No overshoot, 0 %.
fn step_log(last: i32) -> String {
    rows("time,sp,pos", (0..=100).map(|i| {
        let t = f64::from(i) / 10.;
        format!("{t},{},{}", i32::from(i >= 20), if i <= last { (t - 2.).clamp(0., 1.).to_string() } else { String::new() })
    }))
}

#[test]
fn a_command_is_no_response_to_itself() {
    let (code, words) = sheet("step", &step_log(100), "Loop: Roll | sp | sp\nOvershoot <= 5 %\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("named as the command and as the response"), "{words}");
    let (code, words) = sheet("step", &step_log(100), "Loop: Roll | sp | pos\nOvershoot <= 5 %\n");
    assert_eq!(code, Some(0), "{words}");
}

/// The response has samples to 4.5 s, and the command holds 1 to the end of the log at 10 s.
#[test]
fn a_response_that_stops_while_the_command_holds_does_not_pass() {
    let (code, words) = sheet("step", &step_log(45), "Loop: Roll | sp | pos\nOvershoot <= 5 %\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("stops at 4.500 s"), "{words}");
    // One second less than the command is no matter.
    let (code, words) = sheet("step", &step_log(95), "Loop: Roll | sp | pos\nOvershoot <= 5 %\n");
    assert_eq!(code, Some(0), "{words}");
}

/// At 4 s the log has 1 and 1.6. Only the first is read, and the overshoot of 60 % was "0 %".
#[test]
fn a_step_with_two_numbers_at_one_time_does_not_pass() {
    let two = step_log(100).replace("\n4,1,1\n", "\n4,1,1\n4,1,1.6\n");
    assert_ne!(two, step_log(100));
    let (code, words) = sheet("step", &two, "Loop: Roll | sp | pos\nOvershoot <= 5 %\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 4 s"), "{words}");
}

/// The response has two numbers at 0.5 s, long before the step at 2 s: its start is taken from 1.5 s on. At 1.8 s it matters.
#[test]
fn two_numbers_far_before_a_step_do_not_touch_it() {
    let text = "Loop: Roll | sp | pos\nOvershoot <= 5 %\n";
    let two = |at: &str| step_log(100).replace(&format!("\n{at},0,0\n"), &format!("\n{at},0,0\n{at},0,0.4\n"));
    assert!(two("0.5") != step_log(100) && two("1.8") != step_log(100));
    let (code, words) = sheet("step", &two("0.5"), text);
    assert_eq!(code, Some(0), "{words}");
    let (code, words) = sheet("step", &two("1.8"), text);
    assert_eq!(code, Some(5), "{words}");
}

/// The only column stops at 100 s of 300 s. The rows go on, so the log does too.
#[test]
fn the_only_signal_of_a_table_that_stops_does_not_pass() {
    let log = |head: &str, value: &str, last: i32| rows(head, (0..=300).map(|i| format!("{i},{}", if i <= last { value } else { "" })));
    let gps = "Receiver: GPS | satellites = sats\nSpan: whole record\nSatellites >= 10\n";
    let (code, words) = sheet("gps", &log("time,sats", "12", 100), gps);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(sheet("gps", &log("time,sats", "12", 300), gps).0, Some(0));
    let ratio = "Span: whole record\nInnovation ratio <= 1\n";
    let (code, words) = sheet("sensors", &log("time,XKF4.SM", "0.5", 100), ratio);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(sheet("sensors", &log("time,XKF4.SM", "0.5", 300), ratio).0, Some(0));
}

/// 0.1 rad/s is 5.73 deg/s. Read as 0.1 deg/s it held a limit of 1 deg/s.
#[test]
fn a_rate_whose_heading_says_another_unit_does_not_pass() {
    let log = rows("time,gyro (rad/s),want", (0..=50).map(|i| format!("{},0.1,0", f64::from(i) / 5.)));
    let text = |unit: &str, most: &str| format!("Axis: Roll | measured = gyro (rad/s), {unit} | setpoint = want, deg/s\nSpan: whole record\nWorst error <= {most} deg/s\n");
    let (code, words) = sheet("rate", &log, &text("deg/s", "1"));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("different units"), "{words}");
    assert_eq!(sheet("rate", &log, &text("rad/s", "6")).0, Some(0));
    assert_eq!(sheet("rate", &log, &text("rad/s", "5")).0, Some(3));
}

/// The receiver is lost at 100 s and the log goes on to 300 s.
#[test]
fn a_receiver_that_stops_before_the_log_does_not_pass() {
    let log = |last: i32| rows("time,sats,alt", (0..=300).map(|i| format!("{i},{},50", if i <= last { "12" } else { "" })));
    let text = "Receiver: GPS | satellites = sats\nSpan: whole record\nSatellites >= 10\nLongest gap <= 5 s\n";
    let (code, words) = sheet("gps", &log(100), text);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 100 s only") && !words.contains("PASS"), "{words}");
    // Too few satellites were seen, and stay a FAIL.
    assert_eq!(sheet("gps", &log(100), &text.replace(">= 10", ">= 13")).0, Some(3));
    // The part that was asked for is there, and so is the whole record.
    let (code, words) = sheet("gps", &log(100), &text.replace("whole record", "10 s to 90 s"));
    assert_eq!(code, Some(0), "{words}");
    let (code, words) = sheet("gps", &log(300), text);
    assert_eq!(code, Some(0), "{words}");
}

/// 12 and 4 satellites at 50 s. A Span that does not have that time in it is not touched by it.
#[test]
fn two_numbers_of_satellites_at_one_time_do_not_pass() {
    let clean = rows("time,sats", (0..=100).map(|i| format!("{i},12")));
    let two = clean.replace("\n50,12\n", "\n50,12\n50,4\n");
    let text = |span: &str| format!("Receiver: GPS | satellites = sats\nSpan: {span}\nSatellites >= 10\n");
    let (code, words) = sheet("gps", &two, &text("whole record"));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 50 s"), "{words}");
    assert_eq!(sheet("gps", &two, &text("60 s to 90 s")).0, Some(0));
    assert_eq!(sheet("gps", &clean, &text("whole record")).0, Some(0));
}

/// The gyro and the angle stop at 10 s of 30 s, 5 samples a second.
#[test]
fn a_rate_and_an_angle_that_stop_before_the_log_do_not_pass() {
    let log = |last: i32| rows("time,got,want", (0..=150).map(|i| format!("{},{},0", f64::from(i) / 5., if i <= last { "0.5" } else { "" })));
    for (cmd, unit) in [("rate", "deg/s"), ("track", "deg")] {
        let text = format!("Axis: Roll | measured = got, {unit} | setpoint = want, {unit}\nSpan: whole record\nWorst error <= 1 {unit}\n");
        let (code, words) = sheet(cmd, &log(50), &text);
        assert_eq!(code, Some(5), "{cmd}: {words}");
        assert!(words.contains("from 0 to 10 s only"), "{cmd}: {words}");
        let (code, words) = sheet(cmd, &log(150), &text);
        assert_eq!(code, Some(0), "{cmd}: {words}");
    }
}

/// 1000 samples a second, a sine of 50 Hz and 2 m/s2. The accelerometer stops at 3 s of 6 s.
#[test]
fn a_vibration_that_stops_before_the_log_does_not_pass() {
    let log = |last: i32| rows("time,ax,n", (0..=6000).map(|i| {
        let t = f64::from(i) / 1000.;
        format!("{t},{},{i}", if i <= last { (2. * (std::f64::consts::TAU * 50. * t).sin()).to_string() } else { String::new() })
    }));
    let text = "Sensor: A | ax, m/s2\nSpan: whole record\nPeak <= 5 m/s2\n";
    let (code, words) = sheet("vibe", &log(3000), text);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("from 0 to 3 s only"), "{words}");
    let (code, words) = sheet("vibe", &log(6000), text);
    assert_eq!(code, Some(0), "{words}");
}

/// The innovation ratio is 0.5 all along, and 3 in a second row at 5 s.
#[test]
fn a_ratio_with_two_numbers_at_one_time_does_not_pass() {
    let clean = rows("time,XKF4.SM", (0..=100).map(|i| format!("{},0.5", f64::from(i) / 10.)));
    let two = clean.replace("\n5,0.5\n", "\n5,0.5\n5,3\n");
    assert_ne!(clean, two);
    let text = "Span: whole record\nInnovation ratio <= 1\n";
    let (code, words) = sheet("sensors", &two, text);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("two different numbers at 5 s"), "{words}");
    let (code, words) = sheet("sensors", &clean, text);
    assert_eq!(code, Some(0), "{words}");
}

/// "Accuracy <= 350 mm" cut to "350 m", and "Satellites >= 12" cut to ">= 1", each at the end of the file.
#[test]
fn a_last_limit_that_may_be_cut_does_not_pass() {
    let log = rows("time,sats,acc", (0..=100).map(|i| format!("{i},8,1.2")));
    let head = "Receiver: GPS | satellites = sats | accuracy = acc\nSpan: whole record\n";
    for limit in ["Accuracy <= 350 m", "Accuracy <= 350", "Satellites >= 1", "Longest gap <= 500"] {
        let (code, words) = sheet("gps", &log, &format!("{head}{limit}"));
        assert_eq!(code, Some(5), "{limit}: {words}");
        assert!(words.contains("no line end stands after the last line"), "{limit}: {words}");
        let (code, words) = sheet("gps", &log, &format!("{head}{limit}\n"));
        assert_eq!(code, Some(0), "{limit}: {words}");
    }
    // Only that limit is open. One that was crossed stays crossed, and one that no cut makes looser stays PASS.
    let (code, words) = sheet("gps", &log, &format!("{head}Satellites >= 6\nAccuracy <= 350 m"));
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("PASS"), "{words}");
    assert_eq!(sheet("gps", &log, &format!("{head}Satellites >= 9")).0, Some(3));
    assert_eq!(sheet("gps", &log, &format!("{head}Longest gap <= 5 s")).0, Some(0));
}

#[test]
fn only_a_cut_that_loosens_a_limit_is_minded() {
    let half = |t: &str| pilot::log::half_written(t, &["within", "gap"]).map(|x| x.1);
    for t in ["Ends within <= 350 m", "Ends within <= 350 ", "Longest gap <= 500", "a\nSatellites >= 1"] {
        assert_eq!(half(t), Some(false), "{t}");
    }
    assert_eq!(half("Span: 30 s to 90"), Some(true));
    for t in ["", "Ends within <= 350 m\n", "Ends within <= 350 m\r\n", "Ends within <= 350 mm", "Damaged bytes <= 5", "HDOP <= 1.5", "Longest gap <= 1 s", "Ends within <= 2 m of the ground", "# 5 m", "Approved by: Ana Ruiz | 2026-12-24"] {
        assert_eq!(half(t), None, "{t}");
    }
}

/// b.csv is a.csv byte for byte, and only b.csv has a limit: 20 m against 10 m. The headline said that nothing failed, with
/// exit code 3 beside it.
#[test]
fn a_limit_for_the_copy_of_a_log_is_in_the_headline() {
    use pilot::day::{day, limits};
    let table = rows("time,alt_m", (0..=60).map(|i| format!("{i},{}", i % 21)));
    let d = folder();
    put(&d, &[("a.csv", &table), ("b.csv", &table)]);
    let of = |text: &str| day(&d, limits(text).unwrap()).unwrap();
    let copy = of("over the whole log\nb.csv: alt_m stays <= 10 m\n");
    assert_eq!(copy.exit(), 3);
    assert!(pilot::day_out::headline(&copy).contains("failed"), "{}", pilot::day_out::headline(&copy));
    // A limit for both is counted once: the headline is the one of a folder with a.csv alone.
    let alone = folder();
    put(&alone, &[("a.csv", &table)]);
    let one = day(&alone, limits("over the whole log\nalt_m stays <= 10 m\n").unwrap()).unwrap();
    assert_eq!(pilot::day_out::headline(&of("over the whole log\nalt_m stays <= 10 m\n")), pilot::day_out::headline(&one));
}

/// 100 m at every second, and at 5 s also 200 m in the new flight. The first of the two was kept, and "alt_m: inside any to 150"
/// was passed.
#[test]
fn a_compare_with_two_numbers_at_one_time_is_no_same_and_no_pass() {
    let whole = rows("time,alt_m", (0..=10).map(|i| format!("{i},100")));
    let double = whole.replace("5,100\n", "5,100\n5,200\n");
    assert_ne!(whole, double);
    let of = |a: &str, b: &str, args: &[&str]| {
        let (code, words, j) = run(&["compare"], &[("a.csv", a), ("b.csv", b)], &[&["a.csv", "b.csv"][..], args].concat());
        (code, words, j["verdict"].as_str().unwrap_or_default().to_string())
    };
    let limit = ["--limit", "alt_m::150"];
    let (code, words, _) = of(&whole, &double, &limit);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("[not checked] alt_m") && !words.contains("[passed]"), "{words}");
    for (a, b) in [(&whole, &double), (&double, &whole)] {
        let (code, words, verdict) = of(a, b, &[]);
        assert_eq!(code, Some(5), "{words}");
        assert!(verdict.starts_with("not checked"), "{verdict}");
    }
    // A limit that the kept number crosses stays crossed, and whole logs stay the same.
    assert_eq!(of(&whole, &double, &["--limit", "alt_m::50"]).0, Some(3));
    let (code, words, verdict) = of(&whole, &whole, &limit);
    assert_eq!((code, verdict.as_str()), (Some(0), "same"), "{words}");
    assert!(words.contains("[passed] alt_m"), "{words}");
}

/// A_ONE goes from 1 to 2 at 3 s, and the first byte of that message is damaged. The answer was "No setting changed".
#[test]
fn a_change_of_a_setting_in_damaged_bytes_is_not_called_none() {
    use pilot::dataflash::write::{fmt, message};
    let mut log = vec![];
    fmt(&mut log, 128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    fmt(&mut log, 11, 3 + 8 + 16 + 4, "PARM", "QNf", "TimeUS,Name,Value");
    let mut third = 0;
    for (i, (name, value)) in [("A_ONE", 1f32), ("A_ONE", 1.), ("A_ONE", 2.), ("B_TWO", 2.), ("B_TWO", 2.)].into_iter().enumerate() {
        if i == 2 {
            third = log.len();
        }
        let mut body = ((i as u64 + 1) * 1_000_000).to_le_bytes().to_vec();
        let mut n = name.as_bytes().to_vec();
        n.resize(16, 0);
        body.extend(n);
        body.extend(value.to_le_bytes());
        message(&mut log, 11, &body);
    }
    let of = |bytes: &[u8]| {
        let d = folder();
        std::fs::write(d.join("l.bin"), bytes).unwrap();
        let o = ask(&d, &["params"], &["l.bin"]);
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let (code, words) = of(&log);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("A_ONE: 1 -> 2 at"), "{words}");
    log[third] = 0;
    let (code, words) = of(&log);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("damaged") && !words.contains("No setting changed"), "{words}");
}

/// The file was cut behind the line of its second motor. That motor was left out, and the file read as whole, with exit code 0.
#[test]
fn a_motor_without_a_curve_is_not_left_out_in_silence() {
    let first = "G100 29 124 - 0.05 0.12 Acme\n 0 0\n 1 100\n 2 0\n";
    let second = "F50 29 124 6-10 0.03 0.1 Acme\n";
    let of = |text: &str| {
        let d = folder();
        put(&d, &[("m.eng", text)]);
        let o = ask(&d, &["motor"], &["m.eng"]);
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    };
    let (code, words) = of(&format!("{first}{second}"));
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("F50") && words.contains("no thrust curve"), "{words}");
    let (code, words) = of(&format!("{first}{second} 0.2 50\n 1.2 0\n"));
    assert_eq!(code, Some(0), "{words}");
}
