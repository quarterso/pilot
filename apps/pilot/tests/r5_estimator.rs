//! Row 97, the state estimate beside a reference. The log is MADE BY THIS TEST: 60 s, the estimate at 50 and the reference at
//! 10 samples a second, both along the same straight lines, so that every difference is the one that is put in.

mod round9_common;
use round9_common::*;

/// Roll in degrees against a reference in radians that is 0.5 degrees lower, a heading that goes through north and is 2 degrees
/// higher than its reference, and a position 0.3 m off. `change` gets the time and: roll, yaw, x, ratio.
fn log(change: impl Fn(f64, &mut [f64; 4])) -> String {
    let mut s = String::from("time,roll (deg),yaw (deg),x (m),ratio,ref_roll (rad),ref_yaw (deg),ref_x (m)\n");
    for i in 0..=3000 {
        let t = f64::from(i) / 50.;
        let (roll, yaw, x) = (0.2 * t, (340. + t).rem_euclid(360.), 2. * t);
        let mut e = [roll + 0.5, (yaw + 2.).rem_euclid(360.), x + 0.3, 0.4];
        change(t, &mut e);
        s += &format!("{t:.2},{:.6},{:.6},{:.6},{:.3}", e[0], e[1], e[2], e[3]);
        s += &if i % 5 == 0 { format!(",{:.9},{yaw:.6},{x:.6}\n", roll.to_radians()) } else { ",,,\n".to_string() };
    }
    s
}

const ASK: [&str; 11] = ["f.csv", "--compare", "roll | ref_roll | rms 0.6 deg | max 1 deg", "--compare", "yaw | ref_yaw | rms 2.5 deg | max 3 deg", "--compare", "x | ref_x | rms 40 cm | max 0.5 m", "--ratio", "ratio | 1", "--jump", "x | 0.2 m"];

#[test]
fn row_97_the_filter_is_compared_with_a_reference_its_ratios_and_its_jumps() {
    let good = log(|_, _| ());
    let (code, words, j) = run(&["estimator"], &[("f.csv", &good)], &ASK);
    assert_eq!(code, Some(0), "{words}");
    close(&check(&j, "roll (deg) and ref_roll (rad): RMS difference")["value"], 0.5, 1e-4);
    close(&check(&j, "yaw (deg) and ref_yaw (deg): largest difference")["value"], 2., 1e-4);
    // 0.3 m is 30 cm in the unit of the limit.
    close(&check(&j, "x (m) and ref_x (m): RMS difference")["value"], 30., 1e-3);
    // A drift of the roll, one moment that is far off, a measurement that was thrown away, and a reset of 0.25 m at 30 s.
    for (text, name) in [
        (log(|t, e| e[0] += 0.004 * t), "roll (deg) and ref_roll (rad): RMS difference"),
        (log(|t, e| if (20. ..20.1).contains(&t) { e[1] += 1.5 }), "yaw (deg) and ref_yaw (deg): largest difference"),
        (log(|t, e| if (40. ..41.).contains(&t) { e[3] = 1.2 }), "ratio"),
        (log(|t, e| if t >= 30. { e[2] -= 0.25 }), "x (m): jump"),
    ] {
        let (code, words, j) = run(&["estimator"], &[("f.csv", &text)], &ASK);
        assert_eq!(code, Some(3), "{name}: {words}");
        assert_eq!(check(&j, name)["result"], "FAIL", "{words}");
        assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), 1, "{name}: {words}");
    }
    let (_, _, j) = run(&["estimator"], &[("f.csv", &log(|t, e| if t >= 30. { e[2] -= 0.25 }))], &ASK);
    assert!(check(&j, "x (m): jump")["detail"].as_str().unwrap().contains("0.25 m at 30 s"), "{j}");
}

#[test]
fn a_reference_with_a_hole_or_without_a_unit_gives_no_pass() {
    let good = log(|_, _| ());
    // No reference from 20 to 25 s.
    let hole: String = good.lines().map(|l| {
        let t: f64 = l.split(',').next().unwrap().parse().unwrap_or(-1.);
        if t > 20. && t < 25. { format!("{},,,\n", l.split(',').take(5).collect::<Vec<_>>().join(",")) } else { format!("{l}\n") }
    }).collect();
    let (code, words, j) = run(&["estimator"], &[("f.csv", &hole)], &ASK);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(check(&j, "x (m) and ref_x (m): RMS difference")["result"], "Not checked");
    // The part before the hole can be judged.
    assert_eq!(run(&["estimator"], &[("f.csv", &hole)], &[&ASK[..], &["--from", "1 s", "--to", "19 s"]].concat()).0, Some(0));
    assert_eq!(run(&["estimator"], &[("f.csv", good.trim_end())], &ASK).0, Some(5), "a last line that may be cut");
    let bare = good.replacen("ref_x (m)", "ref_x", 1);
    assert_eq!(run(&["estimator"], &[("f.csv", &bare)], &ASK).0, Some(2), "a unit that is not known is not guessed");
    for bad in [&["f.csv"][..], &["f.csv", "--compare", "x | ref_x | rms 1 m"], &["f.csv", "--compare", "x | x | rms 1 m | max 1 m"], &["f.csv", "--compare", "x | ref_yaw | rms 1 m | max 1 m"], &["f.csv", "--compare", "x | ref_x | rms 1 deg | max 1 m"], &["f.csv", "--ratio", "ratio | 0"], &["f.csv", "--jump", "none | 1 m"], &["f.csv", "--ratio", "ratio | 1", "--from", "50 s", "--to", "70 s"]] {
        assert_eq!(run(&["estimator"], &[("f.csv", &good)], bad).0, Some(2), "{bad:?}");
    }
}
