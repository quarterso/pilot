//! `pilot airspeed LEGS.csv --unit kt --tracks true --indicated 100 kt` (row 68): true airspeed and wind from GPS legs.
//!
//! The file has one row per leg: ground speed and ground track (degrees) of a leg flown at one constant indicated speed, on
//! different headings. Each ground vector is the wind plus the air vector, and the air vector always has the length of the
//! true airspeed, so the ground vectors lie on a circle: its radius is the true airspeed and its centre is the wind (toward
//! which it blows). Three legs fix the circle; with more, a least-squares circle (Kasa) is fitted and the residual (RMS of the
//! distance to the circle) is said. The wind is the wind in the reference of the tracks (true or magnetic, as you say).
//! Legs whose tracks lie within less than 90 degrees of each other are refused: the circle is then not fixed.
//! The calibration needs the air: calibrated airspeed = true airspeed x sqrt(density / 1.225), from --density or from --altitude
//! (the pressure altitude) with --temperature (density = p / (287.05287 T), p = 101325 (1 - 2.25577e-5 h)^5.25588). It holds
//! below about 200 kt and 10 000 ft, where the air is not squeezed much. Not corrected: a wind that changes, the time to fly each
//! leg to a steady speed.

use crate::calc::{self, num, Check, Res};

pub const HELP: &str = "pilot airspeed LEGS.csv --unit kt --tracks true|magnetic --indicated 100 kt [--altitude 3000 ft --temperature 12 C | --density 1.1 kg/m3] [--json]
  LEGS.csv: ground speed and ground track (degrees) of each leg, three or more legs flown at one constant indicated speed on
  different headings (tracks at least 90 degrees apart in all: a smaller spread is refused). A heading that names the columns
  the other way round, or a unit other than --unit, is refused. The same leg written twice counts once. --unit: the unit of the ground speeds
  (kt, mph, km/h, m/s). Gives the true airspeed, the wind (FROM, in the reference of the tracks) and, with more than three legs,
  the residual: the RMS distance of the ground vectors from the fitted circle, in the same unit. More than 5 % of the airspeed
  is Not checked (the wind changed or the speed did not hold). With the air (pressure altitude and
  outside temperature, or the density) it also gives the calibrated airspeed and how much the indicator is off.
  exit 0 answered, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let (mut file, mut unit, mut tracks, mut ind, mut json) = (None, None, None, None, false);
    let (mut alt, mut temp, mut rho) = (None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--unit" => unit = Some(val()?.trim().to_lowercase()),
            "--tracks" => {
                tracks = Some(match val()?.to_lowercase().as_str() {
                    "true" => "true",
                    "magnetic" => "magnetic",
                    _ => return Err("--tracks is true or magnetic".into()),
                })
            }
            "--altitude" => alt = Some(calc::length(val()?)?),
            "--temperature" => {
                let (v, u) = calc::quantity(val()?)?;
                temp = Some(match u.trim_start_matches('°').trim() {
                    "c" => v + 273.15,
                    "f" => (v - 32.) / 1.8 + 273.15,
                    "k" => v,
                    _ => return Err("--temperature needs its unit: C, F or K".into()),
                });
            }
            "--density" => rho = Some(crate::parachute::density(val()?)?),
            "--indicated" => ind = Some(val()?.clone()),
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ if file.is_some() => return Err("want one file of legs".into()),
            _ => file = Some(a.clone()),
        }
    }
    let file = file.ok_or("airspeed needs a file of legs")?;
    let unit = unit.ok_or("say the unit of the ground speeds in the file: --unit kt (or mph, km/h, m/s)")?;
    let per = calc::speed(&format!("1 {unit}")).map_err(|_| format!("--unit {unit} is not a speed unit: kt, mph, km/h, m/s or ft/s"))?;
    let tracks = tracks.ok_or("say if the tracks are true or magnetic: --tracks true|magnetic")?;
    let ind_s = ind.ok_or("say the constant indicated airspeed the legs were flown at: --indicated 100 kt")?;
    let ind = calc::speed(&ind_s)?;
    if !(ind > 0.) {
        return Err("the indicated airspeed must be above 0".into());
    }
    let rho = match (rho, alt, temp) {
        (None, None, None) => None,
        (Some(r), None, None) => Some(r),
        (None, Some(h), Some(t)) => {
            if !(-500. ..=11000.).contains(&h) || !(180. ..=340.).contains(&t) {
                return Err("the altitude is from -500 m to 11000 m and the temperature from about -90 C to 65 C".into());
            }
            Some(101325. * (1. - 2.25577e-5 * h).powf(5.25588) / (287.05287 * t))
        }
        _ => return Err("say the air one way: --altitude (pressure altitude) with --temperature, or --density".into()),
    };
    if rho.is_some_and(|r| !(r > 0. && r <= 2.)) {
        return Err("the density is above 0 and at most 2 kg/m3 (it is about 1.2 at the ground)".into());
    }
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let t = calc::table(&text).map_err(|e| format!("{file}: {e}"))?;
    if t.rows.iter().any(|r| r.len() != 2) || t.rows.is_empty() {
        return Err(format!("{file}: want 2 columns, ground speed and track in degrees, one row for each leg"));
    }
    // The columns are read by their place, so a heading that says something else is not passed over.
    if let Some([speed, track]) = t.head.as_deref() {
        let angle = |h: &str| ["track", "course", "heading", "cog", "hdg"].iter().any(|w| h.to_lowercase().contains(w));
        if angle(speed) || track.to_lowercase().contains("speed") {
            return Err(format!("{file}: the first column is the ground speed and the second the track, and the heading says \"{speed}\" and \"{track}\""));
        }
        if let Some(u) = crate::field::strip_unit(speed).1 {
            if calc::speed(&format!("1 {u}")).is_ok_and(|p| (p - per).abs() > 1e-9 * per) {
                return Err(format!("{file}: the heading \"{speed}\" says {u} and --unit says {unit}"));
            }
        }
    }
    for (r, n) in t.rows.iter().zip(&t.at) {
        if !(r[0] > 0.) || !(0. ..=360.).contains(&r[1]) {
            return Err(format!("{file}: line {n}: a ground speed above 0 and a track from 0 to 360 degrees"));
        }
    }
    let n = t.rows.len();
    if n < 3 {
        return Err(format!("{file}: {n} leg(s): at least three legs are needed"));
    }
    // A leg that was copied lies on the circle of the others and shows nothing about the wind.
    let own = (0..n).filter(|i| !t.rows[..*i].contains(&t.rows[*i])).count();
    // The smallest arc that holds every track: 360 minus the widest gap between two neighbours.
    let mut a: Vec<f64> = t.rows.iter().map(|r| r[1] % 360.).collect();
    a.sort_by(|x, y| x.total_cmp(y));
    let gap = (0..n).map(|i| if i + 1 < n { a[i + 1] - a[i] } else { a[0] + 360. - a[i] }).fold(0., f64::max);
    let span = 360. - gap;
    if span < 90. {
        return Err(format!("{file}: the legs are nearly parallel (all the tracks lie within {} degrees): the circle is not fixed. Fly legs on headings at least 90 degrees apart", num(span)));
    }
    let p: Vec<(f64, f64)> = t.rows.iter().map(|r| (r[0] * r[1].to_radians().sin(), r[0] * r[1].to_radians().cos())).collect();
    let (mx, my) = (p.iter().map(|q| q.0).sum::<f64>() / n as f64, p.iter().map(|q| q.1).sum::<f64>() / n as f64);
    let u: Vec<(f64, f64)> = p.iter().map(|q| (q.0 - mx, q.1 - my)).collect();
    let (suu, svv, suv) = (u.iter().map(|q| q.0 * q.0).sum::<f64>(), u.iter().map(|q| q.1 * q.1).sum::<f64>(), u.iter().map(|q| q.0 * q.1).sum::<f64>());
    let (ru, rv) = (u.iter().map(|q| q.0 * (q.0 * q.0 + q.1 * q.1)).sum::<f64>(), u.iter().map(|q| q.1 * (q.0 * q.0 + q.1 * q.1)).sum::<f64>());
    let c = u.iter().map(|q| q.0 * q.0 + q.1 * q.1).sum::<f64>() / n as f64;
    let det = suu * svv - suv * suv;
    if !(det > 1e-9 * (suu + svv) * (suu + svv)) {
        return Err(format!("{file}: the ground vectors lie on a line, so no circle fits (legs on the same or the opposite headings only). Fly legs on different headings"));
    }
    let (cu, cv) = ((ru * svv - rv * suv) / det / 2., (rv * suu - ru * suv) / det / 2.);
    let r = (c + cu * cu + cv * cv).sqrt();
    let resid = (u.iter().map(|q| ((q.0 - cu).hypot(q.1 - cv) - r).powi(2)).sum::<f64>() / n as f64).sqrt();
    let (wx, wy) = (mx + cu, my + cv);
    let wind = wx.hypot(wy);
    let from = (wx.atan2(wy).to_degrees() + 180.).rem_euclid(360.);
    let mut notes = vec![
        format!("{n} legs, tracks {tracks}, ground speeds in {unit}; the tracks cover {} degrees", num(span)),
        format!("indicated airspeed {} {unit} (stated constant); true airspeed / indicated = {}. {}", num(ind / per), num(r / (ind / per)), if rho.is_some() { "The indicated speed is compared with the calibrated one below" } else { "The indicator is not calibrated by this: that needs the air (--altitude and --temperature, or --density)" }),
    ];
    notes.push(if own <= 3 { "3 legs: a circle always fits three points, so there is no residual to judge by; four or more legs show how well the speed and the wind held".into() } else { format!("residual {} {unit} (RMS distance of the {n} ground vectors from the circle)", num(resid)) });
    let wind_s = if wind < 1e-9 * r { "no wind".to_string() } else { format!("wind FROM {:05.1} ({tracks}) at {} {unit}", if (from - 360.).abs() < 1e-9 { 0. } else { from }, num(wind)) };
    let check = if t.cut {
        Check::new("True airspeed", Res::Not, format!("the file ends with no line end, so its last leg was not used and may be cut. With the {n} legs that were read: true airspeed {} {unit}, {wind_s}", num(r)))
    } else if n > 3 && resid > 0.05 * r {
        Check::new("True airspeed", Res::Not, format!("the legs do not lie on a circle (residual {} {unit} is more than 5 % of the airspeed {} {unit}): the wind changed or the speed did not hold. Fitted anyway: true airspeed {} {unit}, {wind_s}", num(resid), num(r), num(r)))
    } else {
        Check::new("True airspeed", Res::Pass, format!("{} {unit}; {wind_s}", num(r)))
    };
    // What the indicator should have shown: the true airspeed brought to sea-level air.
    let mut checks = vec![check];
    let mut cal = serde_json::Value::Null;
    if let Some(rho) = rho {
        let cas = r * (rho / 1.225).sqrt();
        let shown = ind / per;
        let off = shown - cas;
        cal = serde_json::json!({"density_kg_m3": rho, "calibrated": cas, "indicated_less_calibrated": off, "factor": cas / shown});
        let say = format!("air density {} kg/m3: calibrated airspeed {} {unit} where the indicator showed {} {unit}, so it reads {} {unit} {} ({} %); calibrated = {} x indicated at this speed", num(rho), num(cas), num(shown), num(off.abs()), if off < 0. { "low" } else { "high" }, num(off / cas * 100.), num(cas / shown));
        let solid = checks[0].res == Res::Pass;
        checks.push(if !solid {
            Check::new("Calibration", Res::Not, format!("the true airspeed above is not solid, so neither is this: {say}"))
        } else if own <= 3 {
            Check::new("Calibration", Res::Not, format!("three legs cannot show whether the wind held; fly a fourth to calibrate by. As it stands: {say}"))
        } else {
            Check::new("Calibration", Res::Pass, say)
        });
    }
    let out = serde_json::json!({"file": file, "legs": n, "unit": unit, "tracks": tracks, "true_airspeed": r, "wind_speed": wind, "wind_from_deg": from, "residual": if own > 3 { serde_json::json!(resid) } else { serde_json::Value::Null }, "indicated": ind / per, "tas_over_indicated": r / (ind / per), "track_span_deg": span, "calibration": cal});
    Ok(calc::show("True airspeed and wind from GPS legs", &notes, &checks, out, json))
}
