//! Round 9, row 157: `pilot bandwidth`. The sweeps are MADE BY THIS TEST: a command of uniform white noise (a linear congruential
//! generator, s = (s * 1103515245 + 12345) mod 2^31, u = 2 s / 2^31 - 1, seed 5) at 100 Hz for 60 s, through a simulated loop with a
//! KNOWN answer. The loop is first order, tau = 0.05 s, or second order, wn = 2 pi 5 rad/s and damping 0.5, both put in step with the
//! samples by the exact zero-order hold (a series for the matrix, the same in the second script). What a sample-to-sample
//! estimate must find is the exact response of THE SAMPLED system, which python3 computed separately (the response of
//! (1 - a) / (z - a), a = exp(-0.2), and the state-space form C (zI - Ad)^-1 Bd):
//!   first order: -3 dB at 3.1862 Hz (the continuous 1 / (1 + j w tau) gives 3.1831), no peak (0 dB at the bottom),
//!     |S| = |1 - T| -15.3293 dB at 0.5 Hz, -9.6117 dB at 1 Hz, -4.6274 dB at 2 Hz. (The continuous formula says -16.19 dB at 0.5 Hz:
//!     the sampled loop has a delay, so only the sampled answer is right for sampled data.)
//!   second order: -3 dB at 6.3326 Hz (continuous 6.3598), a peak of 1.2317 dB at 3.525 Hz (continuous 1.2494 dB at 3.5355 Hz),
//!     |S| -18.6583 dB at 0.5 Hz, -12.4186 dB at 1 Hz, -5.5909 dB at 2 Hz.
//! The estimate has a spread of its own, so the tests allow 0.15 Hz, 0.3 Hz and 0.5 dB (not wider than that).
//! The table A is the first-order loop of the continuous formula T = 1 / (1 + j 2 pi f 0.05), typed as dB and degrees:
//!   0.1 Hz -0.004284 dB -1.799408 deg; 0.5 -0.105857 -8.927055; 1 -0.408776 -17.440594; 2 -1.44507 -32.141908; 3 -2.760628 -43.303807;
//!   4 -4.114744 -51.488113; 5 -5.400041 -57.518363; 8 -8.643062 -68.303016; 10 -10.362137 -72.343213.
//!   -3 dB lies between 3 Hz and 4 Hz: 3 * (4/3)^((-3 + 2.760628) / (-4.114744 + 2.760628)) = 3.1565097 Hz (a straight line in dB over log
//!   frequency; the exact value of the formula is 3.1831 Hz). |1 - T| at 1 Hz -10.465778 dB, at 2 Hz -5.481473 dB, and at 1.5 Hz,
//!   between the points 1 and 2 with T straight in log frequency, -7.276562 dB (|S| = 0.432685).

mod round9_common;
use round9_common::*;

const CMD: &[&str] = &["bandwidth"];

const TABLE: &str = "frequency (Hz),gain (dB),phase (deg)\n0.1,-0.004284,-1.799408\n0.5,-0.105857,-8.927055\n1,-0.408776,-17.440594\n2,-1.44507,-32.141908\n3,-2.760628,-43.303807\n4,-4.114744,-51.488113\n5,-5.400041,-57.518363\n8,-8.643062,-68.303016\n10,-10.362137,-72.343213\n";

fn table(extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = vec!["t.csv", "--table", "--reference", "0 dB"];
    a.extend_from_slice(extra);
    run(CMD, &[("t.csv", TABLE)], &a)
}

#[test]
fn a_typed_table_by_hand() {
    let (code, words, j) = table(&["--bandwidth-min", "3 Hz", "--rejection", "-10 dB at 1 Hz", "--rejection", "-5 dB at 2 Hz", "--rejection", "-7 dB at 1.5 Hz", "--peak-max", "1 dB"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 3.1565097, 1e-4);
    close(&check(&j, "Bandwidth")["margin"], 0.1565097, 1e-4);
    close(&check(&j, "Disturbance rejection at 1 Hz")["value"], -10.465778, 1e-4);
    close(&check(&j, "Disturbance rejection at 1 Hz")["margin"], 0.465778, 1e-4);
    close(&check(&j, "Disturbance rejection at 2 Hz")["value"], -5.481473, 1e-4);
    close(&check(&j, "Disturbance rejection at 1.5 Hz")["value"], -7.276562, 1e-4);
    close(&j["peak_db"], -0.004284, 1e-9);
    assert!(words.contains("PASS") && words.contains("0 dB of the gain is 0 dB (typed)"), "{words}");
    // Each limit just past its edge fails.
    let (code, words, j) = table(&["--bandwidth-min", "3.2 Hz"]);
    assert_eq!(code, Some(3), "{words}");
    close(&check(&j, "Bandwidth")["margin"], -0.0434903, 1e-4);
    let (code, words, _) = table(&["--rejection", "-10.5 dB at 1 Hz"]);
    assert_eq!(code, Some(3), "{words}");
    let (code, words, _) = table(&["--rejection", "-10.4 dB at 1 Hz"]);
    assert_eq!(code, Some(0), "{words}");
}

#[test]
fn exactly_at_the_limit_passes_and_a_hair_past_it_fails() {
    let t = "frequency (Hz),gain (dB),phase (deg)\n1,0,0\n2,-1,-10\n3,-2,-20\n4,-3,-30\n5,-5,-40\n6,-8,-50\n";
    let one = |extra: &[&str]| {
        let mut a = vec!["t.csv", "--table", "--reference", "0 dB"];
        a.extend_from_slice(extra);
        run(CMD, &[("t.csv", t)], &a)
    };
    // The gain is exactly -3 dB at 4 Hz: the bandwidth is 4 Hz.
    let (code, words, j) = one(&["--bandwidth-min", "4 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 4., 1e-9);
    close(&check(&j, "Bandwidth")["margin"], 0., 1e-9);
    assert_eq!(one(&["--bandwidth-min", "4.001 Hz"]).0, Some(3));
    // The peak: 0 dB at the bottom. A limit of 0 dB passes, and -0.1 dB fails.
    assert_eq!(one(&["--peak-max", "0 dB"]).0, Some(0));
    assert_eq!(one(&["--peak-max", "-0.1 dB"]).0, Some(3));
    // The reference "lowest" is the gain at the first point; a reference written twice is refused.
    let (code, words, _) = one(&["--reference", "lowest"]);
    assert_eq!(code, Some(2), "{words}");
    let (code, words, j) = run(CMD, &[("t.csv", t)], &["t.csv", "--table", "--reference", "lowest", "--bandwidth-min", "4 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["reference_db"], 0., 1e-9);
}

#[test]
fn the_same_table_in_rad_per_second_ratio_and_radians() {
    let mut s = String::from("frequency (rad/s),magnitude (ratio),phase (rad)\n");
    for line in TABLE.lines().skip(1) {
        let c: Vec<f64> = line.split(',').map(|x| x.parse().unwrap()).collect();
        s += &format!("{},{},{}\n", c[0] * 2. * std::f64::consts::PI, 10f64.powf(c[1] / 20.), c[2].to_radians());
    }
    let (code, words, j) = run(CMD, &[("t.csv", &s)], &["t.csv", "--table", "--reference", "0 dB", "--bandwidth-min", "3 Hz", "--rejection", "-10 dB at 1 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 3.1565097, 1e-4);
    close(&check(&j, "Disturbance rejection at 1 Hz")["value"], -10.465778, 1e-4);
}

fn lcg(s: &mut u64) -> f64 {
    *s = (*s * 1103515245 + 12345) % 2147483648;
    2. * (*s as f64 / 2147483648.) - 1.
}

/// The loop of order 1 or 2, n samples at 100 Hz, the answer scaled and with noise of an amplitude added.
fn simulate(order: u8, n: usize, noise: f64, scale: f64, still: bool) -> String {
    let dt = 0.01;
    let mut seed = 5u64;
    let (mut ad, mut bd) = ([[0.; 2]; 2], [0.; 2]);
    let a1 = (-dt / 0.05f64).exp();
    if order == 2 {
        let (wn, z) = (2. * std::f64::consts::PI * 5., 0.5);
        let (a, b) = ([[0., 1.], [-wn * wn, -2. * z * wn]], [0., wn * wn]);
        let (mut t, mut fact) = ([[1., 0.], [0., 1.]], 1.);
        for k in 0..30 {
            if k > 0 {
                let mut m = [[0.; 2]; 2];
                for i in 0..2 {
                    for j in 0..2 {
                        for q in 0..2 {
                            m[i][j] += t[i][q] * a[q][j] * dt;
                        }
                    }
                }
                t = m;
                fact *= k as f64;
            }
            for i in 0..2 {
                for j in 0..2 {
                    ad[i][j] += t[i][j] / fact;
                }
                bd[i] += (t[i][0] * b[0] + t[i][1] * b[1]) * dt / (fact * (k as f64 + 1.));
            }
        }
    }
    let mut x = [0., 0.];
    let mut s = String::from("time,command (deg),answer (deg)\n");
    for k in 0..n {
        let u = if still { 1. } else { lcg(&mut seed) };
        let y = x[0];
        s += &format!("{},{},{}\n", k as f64 / 100., u, y * scale + noise * lcg(&mut seed));
        x = if order == 1 { [a1 * x[0] + (1. - a1) * u, 0.] } else { [ad[0][0] * x[0] + ad[0][1] * x[1] + bd[0] * u, ad[1][0] * x[0] + ad[1][1] * x[1] + bd[1] * u] };
    }
    s
}

fn sweep(log: &str, extra: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    let mut a = vec!["s.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 20 Hz"];
    a.extend_from_slice(extra);
    run(CMD, &[("s.csv", log)], &a)
}

#[test]
fn a_first_order_loop_is_found_with_its_known_bandwidth_and_rejection() {
    let log = simulate(1, 6000, 0., 1., false);
    let (code, words, j) = sweep(&log, &["--reference", "0 dB", "--bandwidth-min", "3 Hz", "--rejection", "-14 dB at 0.5 Hz", "--rejection", "-5 dB at 1 Hz", "--peak-max", "1 dB"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 3.1862, 0.15);
    close(&check(&j, "Disturbance rejection at 0.5 Hz")["value"], -15.3293, 0.5);
    close(&check(&j, "Disturbance rejection at 1 Hz")["value"], -9.6117, 0.5);
    assert!(j["peak_db"].as_f64().unwrap().abs() < 0.3, "{words}");
    assert_eq!(j["segment"], 1024);
    assert!(j["lowest_coherence_in_band"].as_f64().unwrap() > 0.9, "{words}");
    assert!(words.contains("Hann window"), "{words}");
    // The limits on the other side fail.
    let (code, words, _) = sweep(&log, &["--reference", "0 dB", "--bandwidth-min", "3.5 Hz"]);
    assert_eq!(code, Some(3), "{words}");
    let (code, words, j) = sweep(&log, &["--reference", "0 dB", "--rejection", "-17 dB at 0.5 Hz"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(check(&j, "Disturbance rejection at 0.5 Hz")["margin"].as_f64().unwrap() < -1., "{words}");
    // The reference "lowest" gives the same answer for a loop whose gain at zero frequency is 1.
    let (code, words, j) = sweep(&log, &["--reference", "lowest", "--bandwidth-min", "3 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 3.1862, 0.15);
    // A loop with half the gain: against 0 dB typed, the gain is already 6 dB low at the bottom of the band.
    let half = simulate(1, 6000, 0., 0.5, false);
    let (code, words, _) = sweep(&half, &["--reference", "0 dB", "--bandwidth-min", "1 Hz"]);
    assert_eq!(code, Some(3), "{words}");
    // With the reference at its own lowest bin it is the same loop again.
    let (code, words, j) = sweep(&half, &["--reference", "lowest", "--bandwidth-min", "3 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 3.1862, 0.15);
}

#[test]
fn a_second_order_loop_has_its_known_peak_and_bandwidth() {
    let log = simulate(2, 6000, 0., 1., false);
    let (code, words, j) = sweep(&log, &["--reference", "0 dB", "--bandwidth-min", "5 Hz", "--peak-max", "3 dB", "--rejection", "-10 dB at 1 Hz", "--rejection", "-4 dB at 2 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["bandwidth_hz"], 6.3326, 0.3);
    close(&j["peak_db"], 1.2317, 0.3);
    close(&j["peak_hz"], 3.525, 0.5);
    close(&check(&j, "Disturbance rejection at 1 Hz")["value"], -12.4186, 0.5);
    close(&check(&j, "Disturbance rejection at 2 Hz")["value"], -5.5909, 0.5);
    let (code, words, j) = sweep(&log, &["--reference", "0 dB", "--peak-max", "0.5 dB"]);
    assert_eq!(code, Some(3), "{words}");
    assert!(check(&j, "Peak")["margin"].as_f64().unwrap() < -0.3, "{words}");
    let (code, words, _) = sweep(&log, &["--reference", "0 dB", "--bandwidth-min", "7 Hz"]);
    assert_eq!(code, Some(3), "{words}");
}

#[test]
fn a_sweep_that_does_not_reach_far_enough_or_does_not_follow_the_command_is_not_checked() {
    let log = simulate(1, 6000, 0., 1., false);
    // The band ends at 2 Hz, where the response is still within 3 dB: at least 1.5 Hz is shown, 3 Hz is not.
    let (code, words, j) = run(CMD, &[("s.csv", &log)], &["s.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 2 Hz", "--reference", "0 dB", "--bandwidth-min", "1.5 Hz"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(j["bandwidth_hz"].is_null(), "{words}");
    let (code, words, _) = run(CMD, &[("s.csv", &log)], &["s.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 2 Hz", "--reference", "0 dB", "--bandwidth-min", "3 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("below the limit"), "{words}");
    // A frequency outside the band is never extrapolated.
    let (code, words, _) = sweep(&log, &["--reference", "0 dB", "--rejection", "-10 dB at 30 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    let (code, words, j) = sweep(&log, &["--reference", "0 dB", "--rejection", "-10 dB at 0.05 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(check(&j, "Disturbance rejection at 0.05 Hz")["detail"].as_str().unwrap().contains("outside the band"), "{words}");
    // Noise on the answer: the coherence is low at the top, so a peak cannot PASS, and the highest frequencies are not used.
    let noisy = simulate(1, 6000, 0.3, 1., false);
    let (code, words, j) = sweep(&noisy, &["--reference", "0 dB", "--peak-max", "20 dB", "--rejection", "-1 dB at 15 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "Peak")["result"], "Not checked");
    assert!(check(&j, "Peak")["detail"].as_str().unwrap().contains("low coherence"), "{words}");
    assert_eq!(check(&j, "Disturbance rejection at 15 Hz")["result"], "Not checked");
    assert!(j["lowest_coherence_in_band"].as_f64().unwrap() < 0.5, "{words}");
    // With a lower coherence limit typed, the same data passes: the limit is the person's.
    let (code, words, _) = sweep(&noisy, &["--reference", "0 dB", "--peak-max", "20 dB", "--min-coherence", "0.01"]);
    assert_eq!(code, Some(0), "{words}");
    // A coherence limit that nothing reaches: everything is Not checked, with the reason.
    let (code, words, _) = sweep(&noisy, &["--reference", "0 dB", "--bandwidth-min", "1 Hz", "--peak-max", "20 dB", "--min-coherence", "0.999"]);
    assert_eq!(code, Some(5), "{words}");
    let (code, words, _) = sweep(&noisy, &["--reference", "lowest", "--min-coherence", "0.999"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("needs a good bin"), "{words}");
    // A command that never moves, a log that is too short, and samples that are not even.
    let (code, words, _) = sweep(&simulate(1, 6000, 0., 1., true), &["--reference", "0 dB"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("no energy"), "{words}");
    let (code, words, _) = sweep(&simulate(1, 150, 0., 1., false), &["--reference", "0 dB"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("segment"), "{words}");
    let mut uneven: Vec<String> = log.lines().map(String::from).collect();
    uneven.remove(3000);
    let (code, words, _) = sweep(&(uneven.join("\n") + "\n"), &["--reference", "0 dB"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("not even"), "{words}");
    // A file cut at its end, with no line end.
    let (code, words, _) = sweep(log.trim_end(), &["--reference", "0 dB", "--bandwidth-min", "3 Hz"]);
    assert_eq!(code, Some(5), "{words}");
}

fn with_cell(log: &str, row: usize, col: usize, text: &str) -> String {
    let mut lines: Vec<String> = log.lines().map(String::from).collect();
    let mut c: Vec<String> = lines[row].split(',').map(String::from).collect();
    c[col] = text.to_string();
    lines[row] = c.join(",");
    lines.join("\n") + "\n"
}

#[test]
fn bad_input_ends_with_2_and_never_a_verdict() {
    let log = simulate(1, 2000, 0., 1., false);
    let s = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 20 Hz", "--reference", "0 dB"];
        v.extend_from_slice(x);
        v
    };
    let t = |x: &[&'static str]| -> Vec<&'static str> {
        let mut v = vec!["f.csv", "--table", "--reference", "0 dB"];
        v.extend_from_slice(x);
        v
    };
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("no reference", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 20 Hz"]),
        ("a reference that is no dB", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 20 Hz", "--reference", "0.5"]),
        ("no band", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--reference", "0 dB"]),
        ("a band with no unit", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 20", "--reference", "0 dB"]),
        ("a band that ends before it begins", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "20 .. 0.2 Hz", "--reference", "0 dB"]),
        ("a band above half the rate", log.clone(), vec!["f.csv", "--command", "command", "--answer", "answer", "--band", "0.2 .. 60 Hz", "--reference", "0 dB"]),
        ("no command", log.clone(), vec!["f.csv", "--answer", "answer", "--band", "0.2 .. 20 Hz", "--reference", "0 dB"]),
        ("a command that is not there", log.clone(), vec!["f.csv", "--command", "cmd", "--answer", "answer", "--band", "0.2 .. 20 Hz", "--reference", "0 dB"]),
        ("the unit of the answer is another kind", log.replace("answer (deg)", "answer (m)"), s(&[])),
        ("no unit on the answer", log.replace("answer (deg)", "answer"), s(&[])),
        ("a segment that is not a power of two", log.clone(), s(&["--segment", "1000"])),
        ("a coherence limit of 0", log.clone(), s(&["--min-coherence", "0"])),
        ("a coherence limit above 1", log.clone(), s(&["--min-coherence", "1.5"])),
        ("a bandwidth limit in volts", log.clone(), s(&["--bandwidth-min", "3 V"])),
        ("a peak limit in Hz", log.clone(), s(&["--peak-max", "3 Hz"])),
        ("a rejection with no frequency", log.clone(), s(&["--rejection", "-20 dB"])),
        ("a rejection written twice for one frequency", log.clone(), s(&["--rejection", "-20 dB at 1 Hz", "--rejection", "-10 dB at 1 Hz"])),
        ("a table flag with a sweep flag", TABLE.to_string(), t(&["--band", "0.2 .. 20 Hz"])),
        ("a flag twice", log.clone(), s(&["--reference", "0 dB"])),
        ("an unknown flag", log.clone(), s(&["--wrong"])),
        ("an empty file", String::new(), s(&[])),
        ("a number that is nan", with_cell(&log, 10, 1, "nan"), s(&[])),
        ("a blank cell", with_cell(&log, 10, 2, ""), s(&[])),
        ("a word in a number cell", with_cell(&log, 10, 1, "high"), s(&[])),
        ("times that go back", with_cell(&log, 10, 0, "0.02"), s(&[])),
        ("the table has no heading", TABLE.lines().skip(1).collect::<Vec<_>>().join("\n") + "\n", t(&[])),
        ("a table with no unit for the gain", TABLE.replace("gain (dB)", "gain"), t(&[])),
        ("a table with another unit for the frequency", TABLE.replace("(Hz)", "(m)"), t(&[])),
        ("a table with a gain in volts", TABLE.replace("(dB)", "(V)"), t(&[])),
        ("a table with a phase in grads", TABLE.replace("(deg)", "(grad)"), t(&[])),
        ("a table of 4 rows", TABLE.lines().take(5).collect::<Vec<_>>().join("\n") + "\n", t(&[])),
        ("frequencies that do not rise", TABLE.replace("\n2,", "\n0.4,"), t(&[])),
        ("a frequency of zero", TABLE.replace("\n0.1,", "\n0,"), t(&[])),
        ("a decimal comma", TABLE.replace("0.5,-0.105857", "0,5,-0.105857"), t(&[])),
        ("a word in a number cell", TABLE.replace("-8.927055", "low"), t(&[])),
        ("a table cut at its end", TABLE.trim_end().to_string(), t(&[])),
        ("a table with two columns", "frequency (Hz),gain (dB)\n1,0\n2,0\n3,0\n4,0\n5,0\n".to_string(), t(&[])),
    ];
    refused(CMD, "f.csv", cases);
}

#[test]
fn points_more_than_an_octave_apart_are_not_joined() {
    // The gain falls 3 dB between 1 Hz and 5 Hz, a ratio of 5: the bandwidth is not located, and nothing between those points is read.
    let t = "frequency (Hz),gain (dB),phase (deg)\n0.1,0,-2\n0.5,-0.1,-9\n1,-0.4,-17\n5,-5.4,-57\n10,-10.4,-72\n20,-16,-80\n";
    let one = |extra: &[&str]| {
        let mut a = vec!["t.csv", "--table", "--reference", "0 dB"];
        a.extend_from_slice(extra);
        run(CMD, &[("t.csv", t)], &a)
    };
    let (code, words, j) = one(&["--bandwidth-min", "3 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(j["bandwidth_hz"].is_null(), "{words}");
    assert!(words.contains("more than an octave apart"), "{words}");
    let (code, words, _) = one(&["--rejection", "-5 dB at 3 Hz"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("more than an octave apart"), "{words}");
    // A frequency on one of the points is read as it stands.
    let (_, words, j) = one(&["--rejection", "-5 dB at 1 Hz"]);
    assert_eq!(check(&j, "Disturbance rejection at 1 Hz")["result"], "PASS", "{words}");
    // Exactly one octave is joined: 1 Hz and 2 Hz of the table in the first test (1.5 Hz).
    assert_eq!(table(&["--rejection", "-7 dB at 1.5 Hz"]).0, Some(0));
}

/// An answer that is the command itself, or an exact copy or multiple of it, is not a measured loop: it would pass every limit.
#[test]
fn an_answer_that_is_the_command_never_passes() {
    let log = simulate(1, 6000, 0., 1., false);
    let limits = ["--band", "0.2 .. 20 Hz", "--reference", "0 dB", "--bandwidth-min", "3 Hz", "--peak-max", "1 dB"];
    let (code, words, _) = run(CMD, &[("s.csv", &log)], &[&["s.csv", "--command", "command", "--answer", "command"][..], &limits[..]].concat());
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("the same signal"), "{words}");
    for scale in [1., 0.9] {
        let copy: String = log.lines().enumerate().map(|(i, l)| {
            if i == 0 { return format!("{l}\n"); }
            let c: Vec<&str> = l.split(',').collect();
            format!("{},{},{}\n", c[0], c[1], c[1].parse::<f64>().unwrap() * scale)
        }).collect();
        let (code, words, j) = run(CMD, &[("s.csv", &copy)], &[&["s.csv", "--command", "command", "--answer", "answer"][..], &limits[..]].concat());
        assert_eq!(code, Some(5), "{words}");
        assert_eq!(check(&j, "Bandwidth")["result"], "Not checked");
        assert!(words.contains("copy of the command"), "{words}");
    }
}
