//! Rows 8, 26, 29 and 128, each as a whole job. The PX4 flights are the example flights of Pilot, the rest is MADE BY THIS TEST.

mod round9_common;
use pilot::sample::{flight, flight_as, Who};
use round9_common::*;

#[test]
fn row_8_the_sensors_of_a_px4_log_are_checked_together() {
    let d = folder();
    std::fs::write(d.join("good.ulg"), flight(6.5, 18., false)).unwrap();
    std::fs::write(d.join("bad.ulg"), flight(6.5, 18., true)).unwrap();
    // The example reads -15.1 to -8 m/s2 while it flies, and -43 to 1.4 after its propeller fails (sample.rs, by hand). Its GPS has 14 satellites.
    let ask = |log: &str, sats: &str| once(&d, &["datacheck"], &[log, "--signal", "sensor_combined.accelerometer_m_s2[2]", "--min", "-16", "--max", "-6", "--max-gap", "1 s", "--max-flat", "1 s", "--signal", "vehicle_gps_position.satellites_used", "--min", sats, "--max-gap", "1 s"]);
    let (code, words, j) = ask("good.ulg", "10");
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["checks"].as_array().unwrap().len(), 2);
    let (code, words, j) = ask("bad.ulg", "10");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(check(&j, "sensor_combined.accelerometer_m_s2[2]")["result"], "FAIL");
    assert_eq!(check(&j, "vehicle_gps_position.satellites_used")["result"], "PASS");
    assert_eq!(ask("good.ulg", "15").0, Some(3));
    // The same log without its end.
    let whole = std::fs::read(d.join("good.ulg")).unwrap();
    std::fs::write(d.join("cut.ulg"), &whole[..whole.len() - 7]).unwrap();
    assert_eq!(ask("cut.ulg", "10").0, Some(5));
}

#[test]
fn signals_of_your_own_are_kept_in_a_table_that_pilot_opens_again() {
    let d = folder();
    put(&d, &[("f.csv", "time,vn,ve,mode sel\n0,3,4,1\n1,6,8,2\n2,9,12,3\n")]);
    let (code, words, _) = once(&d, &["derive"], &["f.csv", "--let", "speed = hypot(vn, ve)", "--let", "kmh = 3.6 * speed", "--let", "twice = 2 * {mode sel}", "--out", "own.csv"]);
    assert_eq!(code, Some(0), "{words}");
    // 5, 10 and 15 m/s are 18, 36 and 54 km/h.
    let text = std::fs::read_to_string(d.join("own.csv")).unwrap();
    assert_eq!(text.lines().next(), Some("time_s,speed,kmh,twice"));
    let rows: Vec<Vec<f64>> = text.lines().skip(1).map(|l| l.split(',').map(|c| c.parse().unwrap()).collect()).collect();
    for (row, want) in rows.iter().zip([[0., 5., 18., 2.], [1., 10., 36., 4.], [2., 15., 54., 6.]]) {
        assert!(row.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9), "{row:?}");
    }
    assert_eq!(rows.len(), 3);
    let (code, words, j) = once(&d, &["derive"], &["own.csv", "--let", "back = kmh / 3.6 - speed"]);
    assert_eq!(code, Some(0), "{words}");
    close(&j["signals"][0]["max"], 0., 1e-9);
    // Never over a file that is there.
    assert_eq!(once(&d, &["derive"], &["f.csv", "--let", "a = vn", "--out", "own.csv"]).0, Some(2));
}

/// The columns of a table, without its heading; a blank is None.
fn columns(text: &str) -> Vec<Vec<Option<f64>>> {
    let rows: Vec<Vec<Option<f64>>> = text.lines().skip(1).map(|l| l.split(',').map(|c| c.parse().ok()).collect()).collect();
    (0..rows[0].len()).map(|k| rows.iter().map(|r| r[k]).collect()).collect()
}

#[test]
fn row_26_a_script_works_out_signals_of_a_flight_log() {
    let d = folder();
    std::fs::write(d.join("f.ulg"), flight(6.5, 18., false)).unwrap();
    let text = "# climb and height from the speed alone\nvz = vehicle_local_position.vz\nup = integral(-vz)\nsmooth = lowpass(vz, 0.5)\nsteady = mean(vz, 1)\nrate = deriv(vz)\nclimbs = if(smooth < -0.5, 1, 0)\nEnd: 6\n";
    put(&d, &[("own.txt", text)]);
    let (code, words, j) = once(&d, &["derive"], &["f.ulg", "--script", "own.txt", "--out", "own.csv"]);
    assert!(matches!(code, Some(0 | 5)), "{words}");
    assert_eq!(j["signals"].as_array().unwrap().len(), 6);
    let c = columns(&std::fs::read_to_string(d.join("own.csv")).unwrap());
    // The same worked out here, from the times and the speed in the table.
    let have: Vec<usize> = (0..c[0].len()).filter(|i| c[1][*i].is_some()).collect();
    assert!(have.len() > 1500, "{}", have.len());
    let (t, v): (Vec<f64>, Vec<f64>) = have.iter().map(|i| (c[0][*i].unwrap(), c[1][*i].unwrap())).unzip();
    let (mut sum, mut slow) = (0., v[0]);
    for (k, &i) in have.iter().enumerate() {
        if k > 0 {
            let dt = t[k] - t[k - 1];
            sum -= (v[k] + v[k - 1]) / 2. * dt;
            slow += (1. - (-dt / 0.5_f64).exp()) * (v[k] - slow);
        }
        assert!((c[2][i].unwrap() - sum).abs() < 1e-6 && (c[3][i].unwrap() - slow).abs() < 1e-9, "at {} s", t[k]);
        let last: Vec<f64> = (0..=k).filter(|m| t[k] - t[*m] <= 1. + 1e-9).map(|m| v[m]).collect();
        assert!((c[4][i].unwrap() - last.iter().sum::<f64>() / last.len() as f64).abs() < 1e-9);
        assert_eq!(c[6][i], Some(if slow < -0.5 { 1. } else { 0. }));
    }
    // The flight climbs to 18 m; the made speed has a small error that adds up.
    let top = c[2].iter().flatten().copied().fold(0., f64::max);
    assert!((16. ..22.).contains(&top), "{top}");
    // A script that was cut, one with a wrong line, and no formula at all.
    for bad in ["vz = 1\nEnd: 2\n", "vz = vehicle_local_position.vz\n", "vz\nEnd: 1\n", "End: 0\n", "a = lowpass(vehicle_local_position.vz, 0)\nEnd: 1\n", "a = if(1, 2, 3)\nEnd: 1\n", "a = mean(vehicle_local_position.vz, vehicle_local_position.z)\nEnd: 1\n"] {
        put(&d, &[("bad.txt", bad)]);
        assert_eq!(once(&d, &["derive"], &["f.ulg", "--script", "bad.txt"]).0, Some(2), "{bad}");
    }
}

#[test]
fn along_the_time_nothing_is_worked_out_across_a_gap_or_a_full_turn() {
    let d = folder();
    // x = t^2 at uneven times: its slope is 2 t, and the integral of 2 t is t^2 again. The yaw turns 20 degrees each second.
    let t = [0., 1., 3., 4., 6., 7.];
    let rows: String = t.iter().map(|t: &f64| format!("{t},{},{},{}\n", t * t, 2. * t, (330. + 20. * t) % 360.)).collect();
    put(&d, &[("f.csv", &format!("time,x,y,yaw [deg]\n{rows}"))]);
    let (code, words, _) = once(&d, &["derive"], &["f.csv", "--max-gap", "2 s", "--let", "a = deriv(x)", "--let", "b = integral(y)", "--let", "h = {yaw [deg]}", "--let", "c = deriv(h)", "--let", "e = if(x > 8, x / 0, 1)", "--out", "a.csv"]);
    assert_eq!(code, Some(5), "x / 0 is blank: {words}");
    let c = columns(&std::fs::read_to_string(d.join("a.csv")).unwrap());
    for (i, t) in t.iter().enumerate() {
        if i > 0 && i < 5 {
            assert!((c[1][i].unwrap() - 2. * t).abs() < 1e-9, "{:?}", c[1]);
        }
        assert!((c[2][i].unwrap() - t * t).abs() < 1e-9, "{:?}", c[2]);
        assert!((c[4][i].unwrap() - 20.).abs() < 1e-9, "no false rate where the yaw passes north: {:?}", c[4]);
        assert_eq!(c[5][i], if i < 2 { Some(1.) } else { None });
    }
    // A yaw rate that jumps is no heading that passes north.
    put(&d, &[("r.csv", "time,yaw_rate\n0,-5\n1,5\n2,-5\n")]);
    assert_eq!(once(&d, &["derive"], &["r.csv", "--let", "a = integral(yaw_rate)", "--out", "r2.csv"]).0, Some(0));
    assert_eq!(columns(&std::fs::read_to_string(d.join("r2.csv")).unwrap())[1], [Some(0.), Some(0.), Some(0.)]);
    // A step of 2 s is a gap now: the integral ends before it, and the slope is taken on each side alone.
    let (code, words, _) = once(&d, &["derive"], &["f.csv", "--max-gap", "1 s", "--let", "b = integral(y)", "--let", "a = deriv(x)", "--out", "b.csv"]);
    assert_eq!(code, Some(5), "{words}");
    let c = columns(&std::fs::read_to_string(d.join("b.csv")).unwrap());
    assert_eq!(c[1], [Some(0.), Some(1.), None, None, None, None]);
    assert!((c[2][2].unwrap() - 7.).abs() < 1e-9 && (c[2][1].unwrap() - 1.).abs() < 1e-9, "{:?}", c[2]);
}

#[test]
fn row_29_every_raw_message_can_be_inspected_also_one_that_is_not_known() {
    use pilot::tlog::write::packet;
    let t0 = 1_765_000_000_000_000u64;
    let mut b = vec![];
    packet(&mut b, t0, true, 1, 1, 0, &[0, 0, 0, 0, 2, 3, 81, 4, 3]);
    let mut gps = vec![0u8; 30];
    gps[8..12].copy_from_slice(&473_977_420i32.to_le_bytes());
    (gps[28], gps[29]) = (3, 14);
    packet(&mut b, t0 + 1_000_000, true, 1, 1, 24, &gps);
    // Message 200 of component 7 is not in the list of names: its bytes are shown.
    packet(&mut b, t0 + 2_000_000, true, 1, 7, 200, &[1, 2, 255]);
    let mut words = vec![4u8];
    words.extend(b"Low battery");
    packet(&mut b, t0 + 3_000_000, true, 1, 1, 253, &words);
    let d = folder();
    std::fs::write(d.join("a.tlog"), &b).unwrap();
    let ask = |more: &[&str]| once(&d, &["mavlink"], &[&["a.tlog"], more].concat());
    let (code, said, j) = ask(&[]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!((j["packets"].as_u64(), j["rows"].as_array().unwrap().len()), (Some(4), 4));
    let (_, _, j) = ask(&["--id", "24"]);
    assert_eq!(j["rows"][0]["fields"]["lat"], 473_977_420);
    assert_eq!((j["rows"][0]["fields"]["fix_type"].as_u64(), j["rows"][0]["fields"]["satellites_visible"].as_u64()), (Some(3), Some(14)));
    close(&j["rows"][0]["t_s"], 1., 1e-6);
    let (_, _, j) = ask(&["--id", "200", "--comp", "7"]);
    assert_eq!((j["rows"][0]["payload"].as_str(), j["rows"][0]["name"].as_str()), (Some("01 02 ff"), Some("")));
    let (_, _, j) = ask(&["--id", "253", "--from", "2.5 s"]);
    assert_eq!(j["rows"][0]["fields"]["text"], "Low battery");
    assert_eq!(ask(&["--id", "253", "--from", "3.5 s"]).2["picked"], 0);
}

#[test]
fn row_128_the_firmware_and_settings_of_each_flight_come_from_its_log() {
    let d = folder();
    // 1.15.0 and 1.15.1, each a release (255).
    let log = |p: f32, release: u32| flight_as(p, 18., false, &Who { release: Some(release), ..Who::default() });
    std::fs::write(d.join("1.ulg"), log(6.5, 0x010F_00FF)).unwrap();
    std::fs::write(d.join("2.ulg"), log(7., 0x010F_01FF)).unwrap();
    let record = |n: &str, payload: &str| once(&d, &["flightconfig"], &["record", &format!("{n}.ulg"), "--out", &format!("{n}.json"), "--vehicle", "quad", "--date", "2026-12-24", "--payload", payload, "--propeller", "10x4.5"]);
    let (code, words, j) = record("1", "none");
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["firmware"], "PX4 1.15.0 (type 255)");
    assert_eq!((j["settings"]["MC_ROLL_P"].as_f64(), j["settings_from"].as_str()), (Some(6.5), Some("the log")));
    assert_eq!(j["log_sha256"].as_str().map(str::len), Some(64));
    assert_eq!(record("2", "camera 200 g").0, Some(0));
    let (code, words, j) = once(&d, &["flightconfig"], &["compare", "1.json", "2.json"]);
    assert_eq!(code, Some(1), "{words}");
    assert_eq!(j["different"], serde_json::json!(["firmware: PX4 1.15.0 (type 255) then PX4 1.15.1 (type 255)", "payload: none then camera 200 g", "MC_PITCH_P: 6.5 then 7", "MC_ROLL_P: 6.5 then 7"]));
    // The log names its firmware, so a typed one is refused.
    assert_eq!(once(&d, &["flightconfig"], &["record", "1.ulg", "--out", "3.json", "--vehicle", "quad", "--date", "2026-12-24", "--payload", "none", "--propeller", "p", "--firmware", "1.14"]).0, Some(2));
}
