//! Row 28, a video on the clock of the log. The table is MADE BY THIS TEST: height = 2 t for t from 0 to 20 s.

mod round9_common;
use round9_common::*;

fn log() -> String {
    let mut s = String::from("time,alt (m)\n");
    for i in 0..=20 {
        s += &format!("{i},{}\n", 2 * i);
    }
    s
}

#[test]
fn one_mark_gives_the_offset_and_two_give_the_drift() {
    let log = log();
    let d = folder();
    put(&d, &[("f.csv", log.as_str())]);
    // Video 0:05 is log 10 s, so video second k is log 5 + k and the height 10 + 2 k.
    let (code, words, j) = once(&d, &["sync"], &["f.csv", "--mark", "0:05 = 10 s", "--signal", "alt", "--video-length", "4 s", "--out", "v.srt"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["offset_s"], 5., 1e-9);
    let srt = std::fs::read_to_string(d.join("v.srt")).unwrap();
    assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,000\nlog 5 s\nalt 10 m\n\n"), "{srt}");
    assert!(srt.contains("4\n00:00:03,000 --> 00:00:04,000\nlog 8 s\nalt 16 m\n"), "{srt}");
    // A file that is there is not written over.
    assert_eq!(once(&d, &["sync"], &["f.csv", "--mark", "0:05 = 10 s", "--video-length", "4 s", "--out", "v.srt"]).0, Some(2));
    // Two marks 10 s apart in the video and 10.05 s in the log: 1.005, offset 10 - 2.01 = 7.99, and 7 s is 15.025 s.
    let (code, words, j) = run(&["sync"], &[("f.csv", log.as_str())], &["f.csv", "--mark", "2 s = 10 s", "--mark", "12 s = 20.05 s", "--at", "0:07"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["rate"], 1.005, 1e-9);
    close(&j["offset_s"], 7.99, 1e-9);
    close(&j["at"][0]["log_s"], 15.025, 1e-9);
}

#[test]
fn what_is_outside_the_log_or_in_doubt_is_said() {
    let log = log();
    let go = |more: &[&str]| run(&["sync"], &[("f.csv", log.as_str())], &[&["f.csv"][..], more].concat()).0;
    assert_eq!(go(&["--mark", "0 s = 10 s", "--at", "11 s"]), Some(5));
    assert_eq!(go(&["--mark", "0 s = 0 s", "--mark", "10 s = 15 s"]), Some(5));
    assert_eq!(go(&["--mark", "0 s = 0 s", "--mark", "0 s = 5 s"]), Some(2));
    assert_eq!(go(&["--mark", "5 = 10 s"]), Some(2));
    assert_eq!(go(&["--mark", "0:75 = 10 s"]), Some(2));
    assert_eq!(go(&["--mark", "0 s = 10 s", "--out", "x.srt"]), Some(2));
    assert_eq!(go(&["--mark", "0 s = 10 s", "--signal", "alt"]), Some(2));
    assert_eq!(go(&["--mark", "0 s = 10 s", "--every", "2 s"]), Some(2));
    let d = folder();
    put(&d, &[("f.csv", log.as_str())]);
    let (code, words, _) = once(&d, &["sync"], &["f.csv", "--mark", "0 s = 18 s", "--signal", "alt", "--video-length", "5 s", "--out", "v.srt"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(std::fs::read_to_string(d.join("v.srt")).unwrap().contains("outside the log"));
}
