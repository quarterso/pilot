//! The step response of a control loop: rise time, overshoot, settling time and final error against written limits, and never a
//! PASS where the number cannot be worked out with confidence. Every answer below was worked out by hand first.

use pilot::log::Series;
use pilot::step::{self, Metric, measure};
use quarter_report::{Answer, book, page};

/// A signal sampled `rate` times a second from 0 to `end` seconds, `t = i / rate` so that 1.0 s is exactly 1.0.
fn sig(rate: f64, end: f64, f: impl Fn(f64) -> f64) -> Series {
    let n = (end * rate).round() as usize;
    let t: Vec<f64> = (0..=n).map(|i| i as f64 / rate).collect();
    let v = t.iter().map(|t| f(*t)).collect();
    Series { t, v }
}

/// The command: 0, and 1 from 1.0 s on.
fn up(t: f64) -> f64 {
    if t >= 1. { 1. } else { 0. }
}

fn near(a: &Result<f64, String>, b: f64, tol: f64) {
    match a {
        Ok(a) => assert!((a - b).abs() <= tol, "{a} is not {b} (tolerance {tol})"),
        Err(e) => panic!("not worked out: {e}"),
    }
}

fn why(a: &Result<f64, String>) -> String {
    match a {
        Ok(v) => panic!("worked out as {v}, and should not have been"),
        Err(e) => e.clone(),
    }
}

fn csv(cmd: &Series, y: &Series) -> String {
    let mut s = String::from("time,cmd,y\n");
    for i in 0..cmd.t.len() {
        s += &format!("{},{},{}\n", cmd.t[i], cmd.v[i], y.v[i]);
    }
    s
}

/// The verdicts of a step file held against a log made of `cmd` and `y`.
fn check(file: &str, cmd: &Series, y: &Series) -> Vec<(String, Answer, Option<f64>)> {
    let text = csv(cmd, y);
    let log = pilot::log::read_bytes(text.as_bytes(), None).unwrap();
    let spec = step::read(file).unwrap();
    let done = step::run(&spec, &log);
    step::verdicts(&spec, &done).into_iter().map(|v| (v.what, v.answer, v.value)).collect()
}

fn word(v: &[(String, Answer, Option<f64>)], what: &str) -> &'static str {
    v.iter().find(|x| x.0.starts_with(what)).unwrap_or_else(|| panic!("no {what} in {v:?}")).1.word()
}

// ---------------------------------------------------------------------------------------------------------------------------
// Case A. The command steps 0 to 1 at 1.0 s. The response stays 0, then rises in a straight line to 1 at 2.0 s, and holds 1.
//   The start is 0 and the end is 1, so r = y. r = 0.1 at 1.1 s and r = 0.9 at 1.9 s: rise time 0.8 s.
//   No peak beyond 1: overshoot 0 %.
//   Settling at 2 %: the last time r is below 0.98 is 1.98 s: 0.98 s after the step.
//   Final error: the end value is 1 and the command is 1: 0 %.
fn a_ramp(t: f64) -> f64 {
    (t - 1.).clamp(0., 1.)
}

/// "name, unit", as the first line of a new file shows it, for a table whose columns are bare names.
#[test]
fn a_unit_behind_a_comma_is_no_part_of_the_name() {
    let (cmd, y) = (sig(100., 4., |t| if t < 1. { 0. } else { 1. }), sig(100., 4., a_ramp));
    let v = check("Loop: Speed | cmd, rpm | y, rpm\nRise time <= 1 s\n", &cmd, &y);
    assert_eq!(word(&v, "Rise"), "PASS", "{v:?}");
    let v = check("Loop: Speed | cmd, rpm | y, rad/s\nRise time <= 1 s\n", &cmd, &y);
    assert!(matches!(&v[0].1, Answer::NotChecked(w) if w.contains("both in one unit")), "{v:?}");
    let v = check("Loop: Speed | gone, rpm | y, rpm\nRise time <= 1 s\n", &cmd, &y);
    assert!(matches!(&v[0].1, Answer::NotChecked(w) if w.contains("no signal named \"gone\"")), "{v:?}");
}

#[test]
fn a_straight_rise_is_worked_out_by_hand() {
    let m = measure(&sig(100., 6., up), &sig(100., 6., a_ramp), None, 2.).unwrap();
    near(&m.rise, 0.8, 1e-6);
    near(&m.overshoot, 0., 1e-9);
    near(&m.settling, 0.98, 1e-6);
    near(&m.error, 0., 1e-9);
    assert_eq!((m.at, m.from, m.to, m.start, m.end), (1., 0., 1., 0., 1.));
}

// Case B. As A, but the response goes up to 1.2 at 1.5 s (slope 2.4 per second), then down to 1.0 at 2.0 s, and holds 1.
//   r = 0.1 at 1 + 0.1 / 2.4 = 1.041667 s and r = 0.9 at 1 + 0.9 / 2.4 = 1.375 s: rise time 0.8 / 2.4 = 0.333333 s.
//   The peak is 1.2: overshoot 20 %.
//   On the way down r falls 0.4 per second from 1.2 at 1.5 s: r = 1.02 at 1.5 + 0.18 / 0.4 = 1.95 s: settling 0.95 s.
fn b_over(t: f64) -> f64 {
    if t < 1. { 0. } else if t < 1.5 { 2.4 * (t - 1.) } else if t < 2. { 1.2 - 0.4 * (t - 1.5) } else { 1. }
}

#[test]
fn an_overshoot_is_worked_out_by_hand() {
    let m = measure(&sig(100., 6., up), &sig(100., 6., b_over), None, 2.).unwrap();
    near(&m.rise, 1. / 3., 1e-6);
    near(&m.overshoot, 20., 1e-6);
    near(&m.settling, 0.95, 1e-6);
    near(&m.error, 0., 1e-9);
}

// Case C. A first-order lag, time constant 0.2 s: y = 1 - exp(-(t - 1) / 0.2). Rise 10 to 90 %: 0.2 * ln 9 = 0.43944 s.
//   No overshoot. Settling to 2 %: 0.2 * ln 50 = 0.78240 s. The record is 4 s, so the end is 1 - exp(-12): error 0.0006 %.
#[test]
fn a_first_order_lag_gives_its_textbook_numbers() {
    let y = sig(1000., 4., |t| if t < 1. { 0. } else { 1. - (-(t - 1.) / 0.2).exp() });
    let m = measure(&sig(1000., 4., up), &y, None, 2.).unwrap();
    near(&m.rise, 0.2 * 9f64.ln(), 1e-3);
    near(&m.overshoot, 0., 0.01);
    near(&m.settling, 0.2 * 50f64.ln(), 1e-3);
    near(&m.error, 0., 0.01);
}

// Case D. A loop whose response ends at 0.95 of the command: y = 0.95 * (1 - exp(-(t - 1) / 0.1)).
//   The end is 0.95, the command 1: final error 5 %. The way is 0.95, so the rise is 0.1 * ln 9 = 0.21972 s all the same.
#[test]
fn a_loop_that_ends_short_has_a_final_error_and_the_same_rise() {
    let y = sig(1000., 4., |t| if t < 1. { 0. } else { 0.95 * (1. - (-(t - 1.) / 0.1).exp()) });
    let m = measure(&sig(1000., 4., up), &y, None, 2.).unwrap();
    near(&m.error, 5., 1e-3);
    near(&m.rise, 0.1 * 9f64.ln(), 1e-3);
    let v = check("Loop: L | cmd | y\nFinal error <= 2 %\nRise time <= 0.3 s\n", &sig(1000., 4., up), &y);
    assert_eq!(word(&v, "Final error"), "FAIL");
    assert_eq!(word(&v, "Rise time"), "PASS");
}

// Case E. A lag of 2 s time constant, and a record of 2 s after the step: at the end the response is still at 63 %, and moving.
//   Its end value is not known, so nothing of it is worked out, and nothing is PASS.
#[test]
fn a_response_that_is_still_moving_is_not_checked() {
    let y = sig(100., 3., |t| if t < 1. { 0. } else { 1. - (-(t - 1.) / 2.).exp() });
    let e = measure(&sig(100., 3., up), &y, None, 2.).unwrap_err();
    assert!(e.contains("still moving"), "{e}");
    let v = check("Loop: L | cmd | y\nRise time <= 5 s\nOvershoot <= 50 %\nSettling time <= 9 s\nFinal error <= 99 %\n", &sig(100., 3., up), &y);
    assert!(v.iter().all(|x| matches!(x.1, Answer::NotChecked(_))), "{v:?}");
}

// Case E2. Records that look settled and are not. Of 20, the first loop has 90 % in no time and the rest with a time constant of 20 s:
//   it comes to 98 % after 20 ln 5 = 32.2 s, and the record has 5 s. The second swings, z = 0.4 and w = 8 rad/s, and ends at a crest
//   0.96 s after the step. The last fifth of either stands still, and it does not agree with the fifth before.
#[test]
fn a_slow_drift_and_a_crest_at_the_end_are_not_an_end_value() {
    let command = |t: f64| 20. * up(t);
    let drift = |t: f64| if t < 1. { 0. } else { 20. * (1. - 0.9 * (-(t - 1.) / 0.1).exp() - 0.1 * (-(t - 1.) / 20.).exp()) };
    let (z, w) = (0.4f64, 8f64);
    let root = (1. - z * z).sqrt();
    let swing = |t: f64| if t < 1. { 0. } else { 20. * (1. - (-z * w * (t - 1.)).exp() * ((w * root * (t - 1.)).cos() + z / root * (w * root * (t - 1.)).sin())) };
    for (what, end, y) in [("drift", 6., sig(100., 6., drift)), ("crest", 1.96, sig(100., 1.96, swing))] {
        let v = check("Loop: L | cmd | y\nRise time <= 0.3 s\nSettling time <= 0.9 s\n", &sig(100., end, command), &y);
        assert!(v.iter().all(|x| matches!(&x.1, Answer::NotChecked(w) if w.contains("still moving"))), "{what}: {v:?}");
    }
}

// Case E3. A lag of 0.1 s to 20, with 0.4 at 2 Hz on it all the time, before the step too. That is 3 x 0.28 = 0.85 of noise: under a
//   twentieth of the way, and over the band of 0.4. So rise and overshoot are worked out, and only the settling time is not.
#[test]
fn a_small_swing_that_was_there_before_the_step_is_no_response_that_still_moves() {
    let lag = |t: f64| if t < 1. { 0. } else { 20. * (1. - (-(t - 1.) / 0.1).exp()) };
    let y = |t: f64| lag(t) + 0.4 * (4. * std::f64::consts::PI * t + 0.7).sin();
    let v = check("Loop: L | cmd | y\nRise time <= 0.3 s\nOvershoot <= 10 %\nSettling time <= 9 s\nRise time <= 0.1 s\n", &sig(100., 6., |t| 20. * up(t)), &sig(100., 6., y));
    assert_eq!(v.iter().map(|x| x.1.word()).collect::<Vec<_>>(), ["PASS", "PASS", "Not checked", "FAIL"], "{v:?}");
}

// Case F. The command is a pulse: 0, 1 from 1.0 s, 0 again from 3.0 s. The response is a lag of 0.1 s following it.
//   With no word on which step, there are two of the same size: Not checked, and the message says which times.
//   "Step at: 1 s" is the rising step: rise 0.1 * ln 9. "Step at: 3 s" is the falling one, 1 to 0: the same numbers.
fn pulse(t: f64) -> f64 {
    if (1. ..3.).contains(&t) { 1. } else { 0. }
}

fn follow(rate: f64, end: f64) -> Series {
    let (mut y, dt, mut v) = (0f64, 1. / rate, vec![]);
    for i in 0..=(end * rate).round() as usize {
        let t = i as f64 / rate;
        // Exact for a command that holds over the step: the lag moves 1 - exp(-dt / 0.1) of the way to the command.
        y += (pulse(t) - y) * (1. - (-dt / 0.1).exp());
        v.push(y);
    }
    Series { t: (0..=(end * rate).round() as usize).map(|i| i as f64 / rate).collect(), v }
}

#[test]
fn two_steps_need_the_one_to_be_named_and_then_each_is_worked_out() {
    let (c, y) = (sig(1000., 6., pulse), follow(1000., 6.));
    let e = measure(&c, &y, None, 2.).unwrap_err();
    assert!(e.contains("more than once") && e.contains("1.000 s") && e.contains("3.000 s"), "{e}");
    for at in [1., 3.] {
        let m = measure(&c, &y, Some(at), 2.).unwrap();
        // The loop steps its command at the sample, so its first reaction is one sample late: a millisecond.
        near(&m.rise, 0.1 * 9f64.ln(), 2e-3);
        near(&m.overshoot, 0., 0.01);
        near(&m.error, 0., 0.01);
    }
    let m = measure(&c, &y, Some(3.), 2.).unwrap();
    assert_eq!((m.from, m.to), (1., 0.));
    assert!(m.start > 0.999 && m.end < 0.001, "{} {}", m.start, m.end);
}

// Case G. A command of 10 to 20 and a response of 10 to 20 in the same shape as case A: every number is the same as A's, in
//   units of the way: rise 0.8 s, settling 0.98 s, overshoot 0 %, final error 0 %. And 20 to 10 is the same again, downwards.
#[test]
fn an_offset_and_a_step_down_change_no_number() {
    for (a, b) in [(10., 20.), (20., 10.), (-5., 5.)] {
        let c = sig(100., 6., move |t| if t >= 1. { b } else { a });
        let y = sig(100., 6., move |t| a + (b - a) * a_ramp(t));
        let m = measure(&c, &y, None, 2.).unwrap();
        near(&m.rise, 0.8, 1e-6);
        near(&m.settling, 0.98, 1e-6);
        near(&m.overshoot, 0., 1e-6);
        near(&m.error, 0., 1e-6);
    }
}

// Case H. Noise. The response is case A with a square wave of plus and minus 0.08 on it (sigma 0.08, 3 sigma 0.24): that is
//   far more than a twentieth of the way, so the 10 % and 90 % points are not found, nor the peak, nor the band. The final
//   error is the mean of the end: it is still worked out. With plus and minus 0.004 (3 sigma 0.012) all four are worked out.
fn noisy(h: f64) -> Series {
    let mut y = sig(100., 6., a_ramp);
    for (i, v) in y.v.iter_mut().enumerate() {
        *v += if i % 2 == 0 { h } else { -h };
    }
    y
}

#[test]
fn noise_as_large_as_the_step_is_not_checked_and_small_noise_is_measured() {
    let e = measure(&sig(100., 6., up), &noisy(0.08), None, 2.).unwrap();
    assert!(why(&e.rise).contains("noise"), "{:?}", e.rise);
    assert!(why(&e.overshoot).contains("noise"));
    assert!(why(&e.settling).contains("noise"));
    near(&e.error, 0., 0.2);
    let m = measure(&sig(100., 6., up), &noisy(0.004), None, 2.).unwrap();
    near(&m.rise, 0.8, 0.02);
    near(&m.overshoot, 0.4, 0.5);
    assert!(m.settling.is_ok(), "{:?}", m.settling);
}

// Case I. Things that are not a step: a response that never moves, a command that never changes, a command that climbs in ten
//   small parts, a response that dips and comes back (a disturbance, 5 times beyond where it ends or more), a record where the
//   step is at the very start so that nothing is known of where the response began.
#[test]
fn what_is_not_a_step_is_not_checked_with_its_reason() {
    let c = sig(100., 6., up);
    assert!(measure(&c, &sig(100., 6., |_| 3.), None, 2.).unwrap_err().contains("did not move"));
    assert!(measure(&sig(100., 6., |_| 1.), &sig(100., 6., a_ramp), None, 2.).unwrap_err().contains("never changes"));
    let stairs = sig(100., 6., |t| ((t - 1.).clamp(0., 1.) * 10.).ceil() / 10.);
    assert!(measure(&stairs, &sig(100., 6., a_ramp), None, 2.).unwrap_err().contains("small parts"));
    let dip = sig(100., 6., |t| if (1. ..2.).contains(&t) { -1. } else { 0.01 * (t > 2.) as u8 as f64 });
    assert!(measure(&c, &dip, None, 2.).unwrap_err().contains("disturbance"));
    let early = sig(100., 6., |t| if t >= 0.02 { 1. } else { 0. });
    assert!(measure(&early, &sig(100., 6., a_ramp), None, 2.).unwrap_err().contains("before the step"));
    assert!(measure(&c, &sig(100., 1.15, a_ramp), None, 2.).unwrap_err().contains("it needs 20"), "a short record");
    assert!(measure(&c, &sig(100., 6., a_ramp), Some(4.), 2.).unwrap_err().contains("does not change at 4"));
}

// Case J. A limit that equals the value is held, and one beside it is not, in each way of writing it. Case A's rise is 0.8 s.
#[test]
fn a_value_on_its_limit_holds_and_a_hair_beyond_does_not() {
    let (c, y) = (sig(100., 6., up), sig(100., 6., a_ramp));
    let on = |line: &str| word(&check(&format!("Loop: L | cmd | y\n{line}\n"), &c, &y), "Rise");
    assert_eq!(on("Rise time <= 0.8 s"), "PASS");
    assert_eq!(on("Rise time <= 800 ms"), "PASS");
    assert_eq!(on("Rise time: <= 0.8 s"), "PASS");
    assert_eq!(on("Rise time >= 0.8 s"), "PASS");
    assert_eq!(on("Rise time <= 0.79 s"), "FAIL");
    assert_eq!(on("Rise time >= 0.81 s"), "FAIL");
    assert_eq!(on("Rise time 0.5..0.8 s"), "PASS");
    assert_eq!(on("Rise time 0.5..0.79 s"), "FAIL");
    assert_eq!(on("Rise time 500..900 ms"), "PASS");
}

// Case K. The margin and the words. Rise 0.8 s against 0.5 s: 0.3 s beyond, FAIL. Against 1 s: 0.2 s inside, PASS.
#[test]
fn the_margin_is_how_far_inside_the_limit() {
    let text = "Loop: L | cmd | y\nRise time <= 0.5 s\nOvershoot <= 10 %\nSettling time <= 2 s\n";
    let (c, y) = (sig(100., 6., up), sig(100., 6., a_ramp));
    let log = pilot::log::read_bytes(csv(&c, &y).as_bytes(), None).unwrap();
    let (spec, done, r) = step::make(&log, b"log", "run.csv", text, "step.txt", "Acme").unwrap();
    let vs = step::verdicts(&spec, &done);
    let m: Vec<String> = vs.iter().map(|v| v.margin_text()).collect();
    assert!(m[0].contains('-') && m[0].contains("300"), "{m:?}");
    assert!(!m[1].contains('-') && !m[2].contains('-'), "{m:?}");
    assert_eq!(r.exit_code(), 3, "a limit was crossed");
    assert!(r.headline().contains("1 of 3"), "{}", r.headline());
    let html = page::page(&r);
    assert!(html.contains("FAIL") && html.contains("PASS") && html.contains("Tested by") && html.contains("Approved by"));
    assert!(book::book(&r).unwrap().starts_with(b"PK"), "an Excel file");
}

// Case L. The exit codes of the shared report: all held 0, a limit crossed 3, something not checked 5.
#[test]
fn the_exit_code_tells_pass_fail_and_not_checked() {
    let (c, y) = (sig(100., 6., up), sig(100., 6., a_ramp));
    let log = pilot::log::read_bytes(csv(&c, &y).as_bytes(), None).unwrap();
    let code = |t: &str| step::make(&log, b"x", "run.csv", t, "step.txt", "").unwrap().2.exit_code();
    assert_eq!(code("Loop: L | cmd | y\nRise time <= 1 s\nOvershoot <= 1 %\n"), 0);
    assert_eq!(code("Loop: L | cmd | y\nRise time <= 0.1 s\n"), 3);
    assert_eq!(code("Loop: L | cmd | nothing\nRise time <= 1 s\n"), 5);
    // A loop that fails and a loop that is not found: the failure comes first.
    assert_eq!(code("Loop: L | cmd | y\nLoop: M | cmd | nothing\nRise time <= 0.1 s\n"), 3);
}

// Case M. A signal that is not in the log is Not checked, with its name, and case does not matter when only one fits.
#[test]
fn a_signal_that_is_missing_is_named_and_case_is_not_told_apart() {
    let (c, y) = (sig(100., 6., up), sig(100., 6., a_ramp));
    let v = check("Loop: L | cmd | speed\nRise time <= 1 s\n", &c, &y);
    match &v[0].1 {
        Answer::NotChecked(w) => assert!(w.contains("no signal named \"speed\""), "{w}"),
        a => panic!("{a:?}"),
    }
    let v = check("Loop: L | CMD | Y\nRise time <= 1 s\n", &c, &y);
    assert_eq!(word(&v, "Rise"), "PASS");
}

// Case N. The words of the file. Each refusal names its line, so that no limit is lost.
#[test]
fn a_line_that_cannot_be_read_refuses_the_whole_file_with_its_number() {
    let bad = |t: &str, part: &str| {
        let e = step::read(t).unwrap_err();
        assert!(e.contains(part), "{e:?} lacks {part:?}");
    };
    bad("Loop: L | a | b\nRise time <= 0.3\n", "line 2: \"0.3\" needs a unit");
    bad("Loop: L | a | b\nRise time <= 0.3 %\n", "line 2");
    bad("Loop: L | a | b\nOvershoot <= 10 s\n", "line 2");
    bad("Loop: L | a | b\nOvershoot <= 10\n", "needs a unit: %");
    bad("Loop: L | a | b\nRise time 0.3 s\n", "needs <= or >=");
    bad("Loop: L | a | b\nRise time 0.5..0.1 s\n", "least is more than the most");
    bad("Loop: L | a | b\nBounce <= 3 s\n", "line 2: cannot read");
    bad("Loop: L | a\nRise time <= 1 s\n", "line 1: a Loop is written as");
    bad("Loop: L | a | b\nLoop: l | c | d\nRise time <= 1 s\n", "line 2: the loop \"l\" is written twice");
    bad("Loop: L | a | b\nSettling band: 0 %\nRise time <= 1 s\n", "line 2: the settling band");
    bad("Loop: L | a | b\nSettling band: 2 %\nSettling band: 3 %\nRise time <= 1 s\n", "line 3");
    bad("Loop: L | a | b\n", "no limit");
    bad("Rise time <= 1 s\n", "no loop");
    bad("Command: a\nRise time <= 1 s\n", "go together");
}

#[test]
fn the_file_is_read_as_people_write_it() {
    let s = step::read("# Roll loop, board 3\nCommand: sp  # the setpoint\nResponse: roll\nStep at: 12500 ms\nSettling band: 5 %\nRise time: <= 0.3 s\nsteady-state error <= 2 %\nOvershoot 0..10 %\nTested by: Ana Ruiz | 2026-12-20\nChecked by:\n").unwrap();
    assert_eq!((s.loops[0].name.as_str(), s.loops[0].command.as_str(), s.loops[0].response.as_str()), ("Step", "sp", "roll"));
    assert_eq!((s.at, s.band, s.limits.len()), (Some(12.5), 5., 3));
    assert_eq!((s.limits[1].metric, s.limits[1].most), (Metric::Error, Some(2.)));
    assert_eq!((s.limits[2].least, s.limits[2].most), (Some(0.), Some(10.)));
    assert_eq!(s.names[0], ("Ana Ruiz".to_string(), "2026-12-20".to_string()));
    // The names are written into the lines that are there and the rest stays, even the comments.
    let mut n = s.names.clone();
    n[1] = ("Ben Lee".into(), String::new());
    let t = step::with_names("# top\nLoop: L | a | b\nRise time <= 1 s\nTested by:\n", &n);
    assert!(t.starts_with("# top\nLoop: L | a | b\nRise time <= 1 s\nTested by: Ana Ruiz | 2026-12-20\n") && t.contains("Checked by: Ben Lee\n") && t.contains("Approved by: \n"), "{t}");
    assert!(step::read(&t).is_ok());
    // What a new file starts with can be read, and says what to fill in.
    assert!(step::read(step::FIRST).is_ok());
}

// Case O. Files that are already in the repository, and that are no step response: they must not get a PASS.
//   The made flights of Kernel's drone have a smooth roll setpoint (a square at corners, softened), not one clean step. The load step
//   of Voltage's board is a current that steps and a rail that dips and comes back: a disturbance, not a response to a command.
#[test]
fn real_files_that_are_no_step_get_no_pass() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in ["kernel/sample-quad/made/flight-011.ulg", "kernel/sample-quad/made/flight-012.ulg"] {
        let bytes = std::fs::read(root.join(f)).unwrap();
        let flight = pilot::flight::Flight::new(pilot::log::read_bytes(&bytes, None).unwrap());
        let (r, p) = ("vehicle_attitude_setpoint.roll, °", "vehicle_attitude.roll, °");
        assert!(flight.log.signals.contains_key(r) && flight.log.signals.contains_key(p), "{f}: {:?}", flight.log.signals.keys().collect::<Vec<_>>());
        let spec = step::read(&format!("Loop: Roll | {r} | {p}\nRise time <= 5 s\nOvershoot <= 100 %\nSettling time <= 20 s\nFinal error <= 100 %\n")).unwrap();
        let done = step::run(&spec, &flight.log);
        for v in step::verdicts(&spec, &done) {
            assert!(v.answer != Answer::Held, "{f}: {} was PASS on a flight that has no step: {:?}", v.what, v.value);
            assert!(!v.answer.why().is_empty() || v.answer == Answer::Crossed, "{f}: {} has no reason", v.what);
        }
    }
    let bytes = std::fs::read(root.join("voltage/examples/load-step/capture.csv")).unwrap();
    let log = pilot::log::read_bytes(&bytes, None).unwrap();
    let names: Vec<&String> = log.signals.keys().collect();
    let (i, v) = (names.iter().find(|n| n.contains("I(3V3)")), names.iter().find(|n| n.starts_with("3V3") && !n.contains("I(")));
    let (i, v) = (i.unwrap_or_else(|| panic!("{names:?}")), v.unwrap_or_else(|| panic!("{names:?}")));
    let spec = step::read(&format!("Loop: Rail | {i} | {v}\nFinal error <= 100 %\nOvershoot <= 100 %\n")).unwrap();
    let done = step::run(&spec, &log);
    for x in step::verdicts(&spec, &done) {
        assert!(matches!(x.answer, Answer::NotChecked(_)), "{}: {:?}", x.what, x.answer);
    }
}

// Case P. The command of the window and of the terminal reach the same words: the table has a row for each loop and limit, and a
//   result that tells what was not checked.
#[test]
fn the_table_has_a_row_for_each_loop_and_limit() {
    let (c, y) = (sig(100., 6., up), sig(100., 6., b_over));
    let log = pilot::log::read_bytes(csv(&c, &y).as_bytes(), None).unwrap();
    let (spec, done, r) = step::make(&log, b"x", "run.csv", "Loop: A | cmd | y\nLoop: B | cmd | gone\nOvershoot <= 25 %\nRise time <= 0.5 s\n", "step.txt", "").unwrap();
    let t = step::table(&r.verdicts);
    assert_eq!(t.rows.len(), spec.loops.len() * spec.limits.len());
    let words = pilot::plane::balance::words(&r, &t);
    assert!(words.contains("PASS") && words.contains("Not checked") && words.contains("no signal named \"gone\""), "{words}");
    let j = step::json(&spec, &done, &r);
    assert_eq!(j["loops"][0]["overshoot_percent"]["value"], 20.0);
    assert!(j["loops"][1]["not_checked"].as_str().unwrap().contains("gone"));
}

// Case A again, with 60 % of overshoot from 2.0 s to 2.4 s. The log has nothing from 1.95 s to 2.45 s, so the rest of it shows a
//   clean rise and no overshoot at all.
#[test]
fn an_overshoot_in_a_gap_of_the_response_is_not_passed() {
    let mut y = sig(100., 6., |t| if (2. ..2.4).contains(&t) { 1.6 } else { a_ramp(t) });
    near(&measure(&sig(100., 6., up), &y, None, 2.).unwrap().overshoot, 60., 1e-6);
    let keep: Vec<bool> = y.t.iter().map(|t| !(*t > 1.95 && *t < 2.45)).collect();
    let (mut a, mut b) = (keep.iter(), keep.iter());
    y.t.retain(|_| *a.next().unwrap());
    y.v.retain(|_| *b.next().unwrap());
    let e = measure(&sig(100., 6., up), &y, None, 2.).unwrap_err();
    assert!(e.contains("no samples from 1.950 s to 2.450 s"), "{e}");
}
