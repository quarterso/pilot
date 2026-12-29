//! Review of the Pilot step, vibration and GPS checks (e8c52e2b). Each test states what the check should do and fails today.

use pilot::log::Series;
use pilot::{gps, step, vibe};
use quarter_report::Answer;

const TAU: f64 = std::f64::consts::TAU;

/// The log covers 0 to 50 s, the Span is 30 to 90 s: 40 of the 60 s are not in the log, so the RMS is not of the flight.
#[test]
fn vibe_span_longer_than_the_log_is_not_checked() {
    let t: Vec<f64> = (0..=12_500).map(|i| i as f64 / 250.).collect();
    let v: Vec<f64> = t.iter().map(|t| (TAU * 50. * t).sin()).collect();
    let m = vibe::measure(&t, &v, Some((30., 90.)), 1., 200.);
    assert!(m.is_err(), "a Span the log covers only one third of was measured: {m:?}");
}

/// A 20 s hole in a 60 s record at 1000 Hz is one long step, so the dropped-sample test (5 % of steps) never sees it.
#[test]
fn vibe_a_twenty_second_hole_is_not_checked() {
    let t: Vec<f64> = (0..=60_000).map(|i| i as f64 / 1000.).filter(|t| !(*t > 20. && *t < 40.)).collect();
    let v: Vec<f64> = t.iter().map(|t| (TAU * 50. * t).sin()).collect();
    let m = vibe::measure(&t, &v, None, 1., 200.);
    assert!(m.is_err(), "a third of the record is missing and it was measured: {m:?}");
}

/// One damaged time stamp at the end of a good record: the block index overflows and measure panics.
#[test]
fn vibe_a_damaged_time_stamp_does_not_panic() {
    let mut t: Vec<f64> = (0..2000).map(|i| i as f64 / 1000.).collect();
    t.push(1e300);
    let v: Vec<f64> = t.iter().map(|t| (TAU * 50. * t).sin()).collect();
    let m = std::panic::catch_unwind(|| vibe::measure(&t, &v, None, 1., 200.));
    assert!(m.is_ok(), "measure panicked on one damaged time stamp");
}

/// The command steps from 0 to 1, the response goes to -1: the loop is reversed, yet rise, overshoot and settling are worked out
/// against the response's own travel and would PASS.
#[test]
fn step_a_response_that_moves_against_its_command_is_not_a_pass() {
    let t: Vec<f64> = (0..=500).map(|i| i as f64 / 100.).collect();
    let cmd = Series { t: t.clone(), v: t.iter().map(|t| if *t >= 1. { 1. } else { 0. }).collect() };
    let resp = Series { t: t.clone(), v: t.iter().map(|t| if *t >= 1. { -(1. - (-(t - 1.) / 0.1).exp()) } else { 0. }).collect() };
    let m = step::measure(&cmd, &resp, None, 2.).expect("measured");
    assert!(m.rise.is_err() && m.overshoot.is_err() && m.settling.is_err(), "reversed loop got numbers that can PASS: rise {:?}, overshoot {:?}, settling {:?}", m.rise, m.overshoot, m.settling);
}

/// GPS at 5 Hz, Span 10 to 20 s. No samples from 9.2 s to 10.8 s: an outage of 1.6 s, 0.8 s of it inside the Span. The edge
/// slack of 1 s hides it and only steps inside the Span are measured, so "Gap <= 0.5 s" is a PASS.
#[test]
fn gps_an_outage_at_the_start_of_the_span_is_not_a_pass() {
    let mut s = String::from("time,sats\n");
    for i in (0..=125).filter(|i| !(47..=53).contains(i)) {
        s += &format!("{},12\n", i as f64 / 5.);
    }
    let log = pilot::log::read_bytes(s.as_bytes(), None).unwrap();
    let spec = gps::read("Receiver: GPS | satellites = sats\nSpan: 10 s to 20 s\nGap <= 0.5 s\n").unwrap();
    let v = gps::verdicts(&spec, &gps::run(&spec, &log));
    let g = v.iter().find(|v| v.what == "Longest gap").unwrap();
    assert_ne!(g.answer, Answer::Held, "a 1.6 s outage at the start of the Span passed a 0.5 s gap limit, found {:?}", g.value);
}
