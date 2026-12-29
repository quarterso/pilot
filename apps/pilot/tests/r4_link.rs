//! Row 48, the control link before a flight. The log is MADE BY THIS TEST: 150 s at 10 samples a second, two sticks that go from
//! 1000 to 2000 and back, a signal strength from 80 down to 50, and a flag for a lost link.

mod round9_common;
use round9_common::*;

fn log(change: impl Fn(usize, &mut [f64; 4])) -> String {
    let mut s = String::from("time,ch1,ch2,rssi,input_rc.rc_lost\n");
    for i in 0..1501 {
        let t = i as f64 / 10.;
        let mut v = [1500. + 500. * (t / 5.).sin(), 1500. + 500. * (t / 7.).cos(), 80. - 0.2 * t, 0.];
        change(i, &mut v);
        s += &format!("{t:.1},{:.1},{:.1},{:.2},{}\n", v[0], v[1], v[2], v[3]);
    }
    s
}

const ASK: [&str; 15] = ["f.csv", "--channel", "ch1", "--channel", "ch2", "--travel", "900", "--max-gap", "0.5 s", "--last-minutes", "2", "--strength", "rssi", "--least", "40"];

fn ask(text: &str, args: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["link"], &[("f.csv", text)], args)
}

#[test]
fn row_48_the_control_link_is_confirmed_by_a_ground_test() {
    let good = log(|_, _| ());
    let (code, words, j) = ask(&good, &ASK);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "rssi")["value"], 50., 0.01);
    // A stick that hardly moves, a weak moment, and a link that was lost for a second.
    for (text, name) in [
        (log(|_, v| v[1] = 1500. + (v[1] - 1500.) / 2.), "ch2"),
        (log(|i, v| if i == 700 { v[2] = 39. }), "rssi"),
        (log(|i, v| v[3] = f64::from(u8::from((600..610).contains(&i)))), "Link"),
        (log(|_, v| v[3] = 1.), "Link"),
    ] {
        let (code, words, j) = ask(&text, &ASK);
        assert_eq!(code, Some(3), "{name}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL", "{words}");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), 1, "{words}");
    }
    // One second without any stick.
    let hole: String = good.lines().map(|l| { let t: f64 = l.split(',').next().unwrap().parse().unwrap_or(-1.); let c: Vec<&str> = l.split(',').collect(); if t > 50. && t < 51. { format!("{},,{},{},{}\n", c[0], c[2], c[3], c[4]) } else { format!("{l}\n") } }).collect();
    let (code, words, j) = ask(&hole, &ASK);
    assert_eq!(code, Some(3), "{words}");
    assert!(check(&j, "ch1")["detail"].as_str().unwrap().contains("longest silence 1 s from 50 s"), "{words}");
    // Too short a test.
    let short: String = good.lines().take(1000).map(|l| format!("{l}\n")).collect();
    assert_eq!(check(&ask(&short, &ASK).2, "Length of the test")["result"], "FAIL");
}

#[test]
fn a_log_that_says_nothing_of_the_link_is_not_checked() {
    let good = log(|_, _| ());
    // Without the flag and without a strength.
    let bare: String = good.lines().map(|l| format!("{}\n", l.rsplit_once(',').unwrap().0)).collect();
    let (code, words, j) = ask(&bare, &ASK[..11]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Link")["result"], "Not checked");
    // With the strength alone the answer does not speak of a lost link.
    let (code, words, j) = ask(&bare, &ASK);
    assert_eq!(code, Some(0), "{words}");
    assert!(check(&j, "Link")["detail"].as_str().unwrap().contains("no signal for a lost link"), "{words}");
    assert_eq!(ask(good.trim_end(), &ASK).0, Some(5), "a last line that may be cut");
    for bad in [&ASK[..13], &ASK[..5], &["f.csv", "--travel", "900", "--max-gap", "0.5 s", "--last-minutes", "2"], &["f.csv", "--channel", "ch9", "--travel", "900", "--max-gap", "0.5 s", "--last-minutes", "2"], &["f.csv", "--channel", "ch1", "--travel", "900", "--max-gap", "0.5", "--last-minutes", "2"]] {
        assert_eq!(ask(&good, bad).0, Some(2), "{bad:?}");
    }
}
