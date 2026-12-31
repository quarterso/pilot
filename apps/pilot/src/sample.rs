//! Two made-up flights of a small quad, as PX4 would log them: a normal one, and one where a propeller fails and the
//! battery sags. For the first page, for tests, and for Kernel's sample drone.

use crate::ulog::write::{data, header, info_str, info_u32, message, msg, param, subscribe};

pub struct Sample {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub wrong: bool,
}

pub const SAMPLES: &[Sample] = &[
    Sample { id: "normal", title: "Normal flight", about: "Climb to 18 m, fly a square, land. No warnings.", wrong: false },
    Sample { id: "propeller", title: "Flight with a failsafe", about: "Motor 3 at its limit, low battery, return to launch.", wrong: true },
];

const START: u64 = 5_000_000;

/// Who flew, and when: what the example day needs to tell its story. With none of it the log says nothing of the aircraft, the
/// time or the version.
#[derive(Default, Clone, Copy)]
pub struct Who<'a> {
    /// Written into the log as the id of the aircraft.
    pub aircraft: Option<&'a str>,
    /// The UTC time, in microseconds since 1970, at which the log began, as the GPS says it.
    pub utc_us: Option<u64>,
    /// The version of the software, as PX4 packs it: major, minor, patch and the release mark.
    pub release: Option<u32>,
    /// Which build of that version flew.
    pub build: Option<&'a str>,
    /// Another value for MPC_Z_VEL_MAX_UP.
    pub climb_max: Option<f32>,
}

/// The log of a flight. `roll_p` is the setting it was flown with, `high` how high it went in metres.
pub fn flight(roll_p: f32, high: f32, wrong: bool) -> Vec<u8> {
    flight_as(roll_p, high, wrong, &Who::default())
}

pub fn flight_as(roll_p: f32, high: f32, wrong: bool, who: &Who) -> Vec<u8> {
    let mut v = header(START);
    let gps = if who.utc_us.is_some() { "uint64_t timestamp;float eph;uint8_t satellites_used;uint8_t fix_type;uint64_t time_utc_usec;" } else { "uint64_t timestamp;float eph;uint8_t satellites_used;" };
    let topics: &[(&str, &str)] = &[
        ("vehicle_land_detected", "uint64_t timestamp;bool landed;"),
        ("vehicle_status", "uint64_t timestamp;uint8_t nav_state;bool failsafe;"),
        ("vehicle_local_position", "uint64_t timestamp;float x;float y;float z;float vx;float vy;float vz;"),
        ("vehicle_attitude", "uint64_t timestamp;float[4] q;"),
        ("vehicle_attitude_setpoint", "uint64_t timestamp;float[4] q_d;"),
        ("battery_status", "uint64_t timestamp;float voltage_v;float current_a;uint8_t cell_count;"),
        ("actuator_motors", "uint64_t timestamp;float[4] control;"),
        ("sensor_combined", "uint64_t timestamp;float[3] accelerometer_m_s2;"),
        ("vehicle_imu_status", "uint64_t timestamp;uint32_t[3] accel_clipping;"),
        ("vehicle_gps_position", gps),
        ("estimator_status", "uint64_t timestamp;float mag_test_ratio;float pos_test_ratio;float vel_test_ratio;float hgt_test_ratio;"),
    ];
    for (n, f) in topics {
        msg(&mut v, b'F', format!("{n}:{f}").as_bytes());
    }
    info_str(&mut v, "sys_name", "PX4");
    // The file says itself what it is, wherever it goes.
    info_str(&mut v, "ver_hw", "Simulated quad, example data");
    if let Some(a) = who.aircraft {
        info_str(&mut v, "sys_uuid", a);
    }
    if let Some(r) = who.release {
        info_u32(&mut v, "ver_sw_release", r);
    }
    if let Some(b) = who.build {
        info_str(&mut v, "ver_sw", b);
    }
    for (n, x) in [("BAT1_N_CELLS", 4.), ("BAT1_V_EMPTY", 3.5), ("EKF2_REQ_EPH", 3.), ("EKF2_REQ_NSATS", 6.), ("MAV_TYPE", 2.), ("MC_PITCH_P", roll_p), ("MC_ROLL_P", roll_p), ("MC_YAW_P", 2.8), ("MPC_Z_VEL_MAX_UP", who.climb_max.unwrap_or(3.))] {
        param(&mut v, n, x);
    }
    for (i, (n, _)) in topics.iter().enumerate() {
        subscribe(&mut v, 0, i as u16 + 1, n);
    }
    let id = |name: &str| topics.iter().position(|t| t.0 == name).map_or(0, |i| i as u16 + 1);
    let row = |v: &mut Vec<u8>, name: &str, t: f32, f: &[f32], small: &[u8]| {
        let mut b = (START + (f64::from(t) * 1e6) as u64).to_le_bytes().to_vec();
        b.extend(f.iter().flat_map(|x| x.to_le_bytes()));
        b.extend(small);
        data(v, id(name), &b);
    };
    // Up in 10 s from second 5, a square of 12 m, and down from 72 to 85.
    let up = |t: f32| -> f32 {
        let s = |x: f32| { let x = x.clamp(0., 1.); x * x * (3. - 2. * x) };
        high * (s((t - 5.) / 10.) - s((t - 72.) / 13.))
    };
    let corner = [(0., 0.), (12., 0.), (12., 12.), (0., 12.), (0., 0.)];
    let place = |t: f32| -> (f32, f32) {
        let k = ((t - 20.) / 11.).clamp(0., 3.999);
        let (i, f) = (k as usize, (k.fract() * 1.35).min(1.));
        let f = f * f * (3. - 2. * f);
        let (a, b) = (corner[i], corner[i + 1]);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    };
    let noise = |t: f32, k: f32| ((t * 12.9898 * k).sin() * 43758.547).fract() - 0.5;
    let fail = 55.;
    let mut clipped = 0u32;
    for (t, text, level) in [(0.1, "Example data generated by Pilot. Not a real flight.", 6), (0.6, "[commander] Ready for takeoff", 6), (5., "[commander] Takeoff detected", 6), (86., "[commander] Landing detected", 6)] {
        if !(wrong && t > 80.) {
            message(&mut v, START + (t * 1e6) as u64, level, text);
        }
    }
    if wrong {
        message(&mut v, START + 61_000_000, 4, "[commander] Low battery level");
        message(&mut v, START + 64_000_000, 2, "[commander] Critical battery level, returning to launch");
        message(&mut v, START + 80_000_000, 6, "[commander] Landing detected");
    }
    let land = if wrong { 80. } else { 86. };
    for i in 0..1800 {
        let t = i as f32 * 0.05;
        let bad = wrong && t > fail;
        let d = 0.05;
        let (z0, z1) = (up(t), up(t + d));
        let (a, b, c) = (place(t), place(t + d), place(t - d));
        let (vx, vy) = ((b.0 - a.0) / d, (b.1 - a.1) / d);
        let (ax, ay) = ((b.0 - 2. * a.0 + c.0) / d / d, (b.1 - 2. * a.1 + c.1) / d / d);
        row(&mut v, "vehicle_local_position", t, &[a.0 + noise(t, 1.) * 0.05, a.1 + noise(t, 2.) * 0.05, -z0 + noise(t, 3.) * 0.04, vx, vy, -(z1 - z0) / d + noise(t, 15.) * 0.06], &[]);
        let (roll, pitch) = ((ay / 9.81).clamp(-0.5, 0.5), (-ax / 9.81).clamp(-0.5, 0.5));
        let shake = if bad { 0.34 * (t * 7.).sin() } else { 0. };
        let quat = |r: f32, p: f32| { let (sr, cr, sp, cp) = ((r / 2.).sin(), (r / 2.).cos(), (p / 2.).sin(), (p / 2.).cos()); [cr * cp, sr * cp, cr * sp, -sr * sp] };
        row(&mut v, "vehicle_attitude", t, &quat(roll + shake + noise(t, 4.) * 0.02, pitch + noise(t, 5.) * 0.02), &[]);
        row(&mut v, "vehicle_attitude_setpoint", t, &quat(roll, pitch), &[]);
        let flying = (5. ..land).contains(&t);
        let push = if flying { 0.48 + (z1 - z0) / d * 0.04 + t * 0.0006 } else { 0. };
        let m = |k: f32, extra: f32| if flying { (push + extra + noise(t, k) * 0.03).clamp(0., 1.) } else { 0. };
        row(&mut v, "actuator_motors", t, &[m(6., -roll * 0.2), m(7., roll * 0.2), if bad { (0.93 + noise(t, 8.) * 0.2).min(1.) } else { m(8., 0.01) }, m(9., 0.)], &[]);
        let rough = if bad { 14. } else if flying { 2.2 } else { 0.1 };
        row(&mut v, "sensor_combined", t, &[noise(t, 10.) * rough, noise(t, 11.) * rough, -9.81 + noise(t, 12.) * rough * 1.6], &[]);
        if i % 10 == 0 {
            let amps = if flying { 4. * push * 19. + if bad { 14. } else { 0. } } else { 0.8 };
            // After the propeller fails the battery sags fast, and under its empty voltage of 3.5 V a cell from about
            // 59.5 s: before the vehicle's own "Low battery level" at 61 s and its failsafe at 64 s.
            let rest = 16.6 - t * 0.011 - if bad { ((t - fail) * 0.18).min(1.) } else { 0. };
            row(&mut v, "battery_status", t, &[rest - amps * 0.022, amps], &[4]);
            clipped += if bad && i % 30 == 0 { 3 } else { 0 };
            row(&mut v, "vehicle_imu_status", t, &[], &[clipped.to_le_bytes(), [0; 4], [0; 4]].concat());
            let mut small = vec![14u8];
            if let Some(u) = who.utc_us {
                small.push(3);
                small.extend((u + (f64::from(t) * 1e6) as u64).to_le_bytes());
            }
            row(&mut v, "vehicle_gps_position", t, &[0.8 + noise(t, 13.) * 0.2], &small);
            row(&mut v, "estimator_status", t, &[0.12 + noise(t, 14.) * 0.1, 0.08, 0.09, 0.15], &[]);
            let mode = match t { t if t < 5. => 4, t if t < 16. => 17, t if wrong && t > 64. => 5, t if t < 68. => 3, t if t < 72. => 5, _ => 18 };
            row(&mut v, "vehicle_status", t, &[], &[mode, u8::from(wrong && (64. ..land).contains(&t))]);
            row(&mut v, "vehicle_land_detected", t, &[], &[u8::from(!flying)]);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Flight, Grade};

    fn read(wrong: bool) -> Flight {
        Flight::new(crate::log::read_bytes(&flight(6.5, 18., wrong), None).unwrap())
    }

    #[test]
    fn the_normal_flight_has_nothing_to_look_at() {
        let f = read(false);
        assert!(f.looks.is_empty(), "{:#?}", f.looks);
        assert!(f.not_checked.is_empty(), "{:#?}", f.not_checked);
        assert_eq!(f.views.len(), 11, "{:?}", f.views.iter().map(|v| v.name).collect::<Vec<_>>());
    }

    #[test]
    fn the_other_one_says_which_motor_and_why_it_came_home() {
        let f = read(true);
        let t: Vec<&str> = f.looks.iter().map(|l| l.title.as_str()).collect();
        assert!(f.looks[0].grade == Grade::Bad && t[0] == "Failsafe at 1 min 04 s", "{t:#?}");
        for part in ["Battery low", "Motor 3 at its limit", "Attitude tracking: roll off its setpoint", "The accelerometers recorded"] {
            assert!(t.iter().any(|t| t.starts_with(part)), "{part}: {t:#?}");
        }
        assert!(!t.iter().any(|t| t.contains("Motor 1") || t.contains("Motor 2")), "{t:#?}");
    }

    /// The low battery comes before the failsafe it causes, as the vehicle's own messages say: "Low battery level" at
    /// 61 s, then "Critical battery level, returning to launch" at 64 s. Found on the Windows hand test of 17 December:
    /// the page said "Battery low" at 1:14, ten seconds after the failsafe at 1:04, because the made-up voltage only
    /// went under the empty voltage during the descent.
    #[test]
    fn the_battery_is_low_before_the_failsafe_it_causes() {
        let f = read(true);
        let at = |start: &str| f.looks.iter().find(|l| l.title.starts_with(start)).and_then(|l| l.at).unwrap_or_else(|| panic!("{start}: {:#?}", f.looks));
        let (low, failsafe) = (at("Battery low"), at("Failsafe"));
        assert!((63.5..64.5).contains(&failsafe), "the failsafe is where the vehicle reported it: {failsafe}");
        assert!(low <= 61., "the battery is under its limit when the vehicle says Low battery level, at 61 s: {low}");
        assert!(low > 55., "and not before the propeller fails, at 55 s: {low}");
    }
}
