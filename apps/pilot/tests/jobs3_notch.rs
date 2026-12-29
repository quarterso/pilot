//! Row 96, a notch filter from a spectrum. The table is MADE BY THIS TEST: 1000 samples a second, a sine of amplitude 2 at
//! 125 Hz (128 turns in 1024 samples) and one of amplitude 1 at 250 Hz. With a Hann window such a sine shows as 2 at its
//! own point and 1 at each point beside it, 1000/1024 Hz apart. It falls to 2/sqrt(2) at sqrt(2)-1 of the way from the
//! side point, so the width is (4 - 2 sqrt(2)) 1000/1024 = 1.14411 Hz (python3): that is the window, not the vibration.
//! The signal "wide" has sines of 1.6, 2 and 1.6 at 126, 128 and 130 turns. It shows as 0.8, 1.6, 1.8, 2, 1.8, 1.6, 0.8
//! at the points 125 to 131, so its width at 2/sqrt(2) is 4.35983 Hz around 125 Hz (python3).

mod round9_common;
use round9_common::*;

#[test]
fn the_strongest_peak_has_its_center_and_width() {
    let mut log = String::from("time,gyro,still,wide\n");
    for i in 0..4096 {
        let x = f64::from(i) / 1024. * std::f64::consts::TAU;
        let tone = 0.3 + 2. * (128. * x).sin() + (256. * x).sin();
        log += &format!("{},{tone},1.5,{}\n", f64::from(i) / 1000., tone + 1.6 * ((126. * x).sin() + (130. * x).sin()));
    }
    let args = ["f.csv", "--signal", "gyro", "--low", "40 Hz", "--high", "400 Hz"];
    let (code, words, j) = run(&["notch"], &[("f.csv", log.as_str())], &args);
    assert_eq!(code, Some(5), "{words}");
    let n = &j["signals"][0];
    close(&n["center_hz"], 125., 0.01);
    assert!(n["width_hz"].is_null() && n["q"].is_null(), "{words}");
    close(&n["other_peaks"][0]["hz"], 250., 0.01);
    let (code, words, j) = run(&["notch"], &[("f.csv", log.as_str())], &["f.csv", "--signal", "wide", "--low", "40 Hz", "--high", "400 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["signals"][0]["center_hz"], 125., 0.01);
    close(&j["signals"][0]["width_hz"], 4.35983, 0.01);
    // A signal that does not change, a band past half the rate, and a band that the peak is beside: no number.
    for more in [["f.csv", "--signal", "still", "--low", "40", "--high", "400"], ["f.csv", "--signal", "gyro", "--low", "40", "--high", "600"], ["f.csv", "--signal", "gyro", "--low", "126", "--high", "200"]] {
        let (code, words, j) = run(&["notch"], &[("f.csv", log.as_str())], &more);
        assert_eq!(code, Some(5), "{words}");
        assert!(j["signals"][0]["center_hz"].is_null(), "{words}");
    }
    assert_eq!(run(&["notch"], &[("f.csv", log.as_str())], &["f.csv", "--signal", "gyro", "--low", "40 m", "--high", "400"]).0, Some(2));
}

/// Phase of the notch at 20 Hz, with the width above: atan(20 x 4.35983 / (125^2 - 20^2)) = 0.32814 degrees (by hand).
#[test]
fn row_96_a_notch_is_picked_with_what_it_costs_the_loop() {
    let mut log = String::from("time,gyro\n");
    for i in 0..4096 {
        let x = f64::from(i) / 1024. * std::f64::consts::TAU;
        log += &format!("{},{}\n", f64::from(i) / 1000., 0.3 + 2. * (128. * x).sin() + 1.6 * ((126. * x).sin() + (130. * x).sin()));
    }
    let ask = |at: &str| run(&["notch"], &[("f.csv", log.as_str())], &["f.csv", "--signal", "gyro", "--low", "40 Hz", "--high", "400 Hz", "--loop", at]);
    let (code, words, j) = ask("20 Hz");
    assert_eq!(code, Some(0), "{words}");
    close(&j["signals"][0]["center_hz"], 125., 0.01);
    close(&j["signals"][0]["q"], 125. / 4.35983, 0.1);
    close(&j["signals"][0]["phase_lost_at_loop_deg"], 0.32814, 0.001);
    // A loop at 130 Hz is above the notch.
    let (code, words, j) = ask("130 Hz");
    assert_eq!(code, Some(5), "{words}");
    assert!(j["signals"][0]["phase_lost_at_loop_deg"].is_null());
    assert_eq!(ask("0 Hz").0, Some(2));
}
