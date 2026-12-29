//! What an altitude or a position is measured from, for the limits that join signals ([`crate::joined`]).
//!
//! An altitude above the sea and one above home are both in meters, so the units let them pass. Their difference is the height of the
//! field, and a limit on it says nothing about the flight. So two of them are added, subtracted or compared only when they are measured
//! from the same place and counted in the same direction, or when the limit itself converts them with a signal of the log:
//! `vehicle_local_position.ref_alt - vehicle_local_position.z` is above sea level.
//!
//! What a signal is measured from comes from the documentation of PX4's messages and of ArduPilot's log messages, and in a table from
//! the words of its name. A name that has a height in it and says no more is `Unsaid`: two of those are compared as before, and one of
//! them beside a height that is known is not.

use crate::day::{self, Channel};
use crate::expr::{Cond, Node};

#[derive(Debug, Clone, PartialEq)]
enum Zero {
    Sea,
    Ellipsoid,
    /// By the pressure of a standard day.
    Pressure,
    Home,
    Takeoff,
    /// Where the position estimate of the autopilot has its zero.
    Origin,
    /// Where the barometer was set to 0.
    Baro,
    Ground,
    /// A zero of its own that the log does not place: that of this topic.
    Own(String),
    Unsaid,
}

impl Zero {
    fn words(&self) -> String {
        match self {
            Zero::Sea => "above sea level".into(),
            Zero::Ellipsoid => "above the ellipsoid of the GPS".into(),
            Zero::Pressure => "by the pressure of a standard day".into(),
            Zero::Home => "above home".into(),
            Zero::Takeoff => "above takeoff".into(),
            Zero::Origin => "from the origin of the position estimate".into(),
            Zero::Baro => "from where the barometer was set to 0".into(),
            Zero::Ground => "above the ground".into(),
            Zero::Own(t) => format!("from the zero of {t}, which the log does not place"),
            Zero::Unsaid => "from a place that the log does not name".into(),
        }
    }
}

/// What a value of a limit is measured from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    zero: Zero,
    /// Counted down, or with a minus in front of it.
    down: bool,
    /// It is itself the altitude of this zero: `ref_alt` is that of the origin.
    level: Option<Zero>,
    /// The signal that it comes from.
    of: usize,
}

/// What the signal `k` of a limit is measured from. None for one that is no height and no position.
pub(crate) fn of(k: usize, c: &Channel) -> Option<Frame> {
    if !matches!(c.unit.as_deref(), None | Some("m")) {
        return None;
    }
    let frame = |zero, down, level| Some(Frame { zero, down, level, of: k });
    if c.from != c.name {
        return if day::kind(&c.name) == "Altitude" { frame(Zero::Takeoff, false, None) } else { None };
    }
    let name = c.name.split_once(", ").map_or(c.name.as_str(), |(n, _)| n);
    let (topic, leaf) = name.split_once('.').unwrap_or(("", name));
    // The second of its kind: "sensor_gps_1", "XKF1_1".
    let topic = topic.rsplit_once('_').filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map_or(topic, |(t, _)| t);
    let place = matches!(leaf, "x" | "y" | "z") || matches!(leaf, "position[0]" | "position[1]" | "position[2]");
    match (topic, leaf) {
        ("vehicle_local_position" | "vehicle_local_position_setpoint" | "trajectory_setpoint" | "estimator_local_position", _) => match leaf {
            "x" | "y" | "position[0]" | "position[1]" | "height" => return frame(Zero::Origin, false, None),
            "z" | "position[2]" => return frame(Zero::Origin, true, None),
            "ref_alt" => return frame(Zero::Sea, false, Some(Zero::Origin)),
            "dist_bottom" => return frame(Zero::Ground, false, None),
            _ => {}
        },
        ("home_position", "alt") => return frame(Zero::Sea, false, Some(Zero::Home)),
        ("home_position", "x" | "y") => return frame(Zero::Origin, false, None),
        ("home_position", "z") => return frame(Zero::Origin, true, None),
        ("vehicle_global_position" | "estimator_global_position" | "vehicle_gps_position" | "sensor_gps", "alt" | "altitude_msl_m" | "terrain_alt") => return frame(Zero::Sea, false, None),
        ("vehicle_global_position" | "estimator_global_position" | "vehicle_gps_position" | "sensor_gps", "alt_ellipsoid" | "altitude_ellipsoid_m") => return frame(Zero::Ellipsoid, false, None),
        ("position_setpoint_triplet", "previous.alt" | "current.alt" | "next.alt") => return frame(Zero::Sea, false, None),
        ("vehicle_air_data", "baro_alt_meter") => return frame(Zero::Pressure, false, None),
        ("distance_sensor", "current_distance") | ("RFND" | "RNGF", "Dist" | "Dist1" | "Dist2") | ("CTUN", "SAlt" | "DSAlt") => return frame(Zero::Ground, false, None),
        ("GPS" | "GPS2" | "GPSB" | "GPS_used" | "POS" | "ORGN", "Alt") => return frame(Zero::Sea, false, None),
        ("POS", "RelHomeAlt") => return frame(Zero::Home, false, None),
        ("POS", "RelOriginAlt") => return frame(Zero::Origin, false, None),
        ("XKF1" | "NKF1", "PN" | "PE") => return frame(Zero::Origin, false, None),
        ("XKF1" | "NKF1", "PD") => return frame(Zero::Origin, true, None),
        ("BARO", "Alt") | ("CTUN", "BAlt") => return frame(Zero::Baro, false, None),
        // Above home in some vehicles, and above the origin of the estimate in others.
        ("CTUN", "Alt" | "DAlt") => return frame(Zero::Own("CTUN".into()), false, None),
        (t, _) if place && (t.contains("odometry") || t.ends_with("_groundtruth")) => return frame(Zero::Own(t.into()), false, None),
        _ => {}
    }
    // Positions of ROS: "odom.pose.pose.position.z". Their frame is a word in the header, which is no signal.
    for mark in [".position.", ".translation."] {
        if let Some((t, "x" | "y" | "z")) = name.rsplit_once(mark) {
            return frame(Zero::Own(t.into()), false, None);
        }
    }
    named(leaf).and_then(|zero| frame(zero, false, None))
}

/// What the words in the name of a height say that it is measured from: "alt_msl_m", "Height AGL (ft)", "RelAlt".
fn named(name: &str) -> Option<Zero> {
    let mut text = String::new();
    let all: Vec<char> = name.chars().collect();
    for (i, c) in all.iter().enumerate() {
        // "RelAlt" is two words, and so is "MSLAlt". "DAlt" stays one.
        let small = i > 0 && all[i - 1].is_lowercase();
        let run = i > 1 && all[i - 2..i].iter().all(|c| c.is_uppercase()) && all.get(i + 1).is_some_and(|c| c.is_lowercase());
        if c.is_uppercase() && (small || run) {
            text.push(' ');
        }
        text.push(if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
    }
    let words: Vec<&str> = text.split_whitespace().filter(|w| *w != "the").collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    let pair = |a: &[&str], b: &[&str]| words.windows(2).any(|w| a.contains(&w[0]) && b.contains(&w[1]));
    let sea = has(&["amsl", "msl", "asl", "sea"]);
    // "ground_alt" is the altitude of the ground itself, from a place that it does not say.
    let ground = has(&["agl"]) || pair(&["above", "over", "from"], &["ground", "terrain"]);
    let height = has(&["alt", "altitude", "height", "hgt", "elevation", "amsl", "msl", "agl", "hae"]) || has(&["above"]) && (sea || ground);
    if !height || has(&["rate", "speed", "vel", "velocity", "acc", "accel", "err", "error", "diff", "delta", "accuracy", "variance", "var", "std", "sigma", "noise", "valid", "ratio", "innov", "innovation", "time", "timestamp"]) {
        return None;
    }
    Some(if sea {
        Zero::Sea
    } else if ground {
        Zero::Ground
    } else if has(&["ellipsoid", "ellipsoidal", "hae", "wgs84"]) {
        Zero::Ellipsoid
    } else if has(&["home"]) {
        Zero::Home
    } else if has(&["takeoff", "pad"]) || pair(&["take"], &["off"]) {
        Zero::Takeoff
    } else {
        Zero::Unsaid
    })
}

/// Whether every comparison of a condition is between values that are measured from the same place, or why not.
pub(crate) fn check(c: &Cond, signals: &[Option<Frame>], names: &[String]) -> Result<(), String> {
    let r = Reader { signals, names };
    match c {
        Cond::Cmp { left, right, .. } => r.same(r.of(left)?, r.of(right)?).map(|_| ()),
        Cond::All(a) | Cond::Any(a) => a.iter().try_for_each(|c| check(c, signals, names)),
        Cond::Not(a) => check(a, signals, names),
    }
}

struct Reader<'a> {
    signals: &'a [Option<Frame>],
    names: &'a [String],
}

/// A plain number of a formula.
fn number(n: &Node) -> Option<f64> {
    match n {
        Node::Num(x) | Node::Qty(x, _) => Some(*x),
        Node::Neg(a) => number(a).map(|x| -x),
        _ => None,
    }
}

fn minus(f: Option<Frame>) -> Option<Frame> {
    f.map(|f| Frame { down: !f.down, ..f })
}

impl Reader<'_> {
    /// A formula: None for a distance, a difference or a number, which can stand beside every altitude.
    fn of(&self, n: &Node) -> Result<Option<Frame>, String> {
        Ok(match n {
            Node::Num(_) | Node::Qty(..) => None,
            Node::Sig(k) => self.signals.get(*k).cloned().flatten(),
            Node::Neg(a) => minus(self.of(a)?),
            Node::Bin(op, a, b) => {
                let (x, y) = (self.of(a)?, self.of(b)?);
                match op {
                    '+' => self.sum(x, y)?,
                    '-' => self.sum(x, minus(y))?,
                    '*' | '/' => match (x, y) {
                        (Some(x), Some(y)) if x.zero == y.zero => None,
                        (Some(x), Some(y)) => return Err(self.apart(&x, &y)),
                        // Twice a height, or a height in a different unit.
                        (Some(x), None) => if number(b).is_some_and(|n| n < 0.) { minus(Some(x)) } else { Some(x) },
                        (None, Some(y)) if *op == '*' => if number(a).is_some_and(|n| n < 0.) { minus(Some(y)) } else { Some(y) },
                        _ => None,
                    },
                    _ => None,
                }
            }
            Node::If(_, v) => {
                self.same(self.of(&v[0])?, self.of(&v[1])?)?;
                self.same(self.of(&v[2])?, self.of(&v[3])?)?
            }
            Node::Call(f, v) => {
                let x = self.of(&v[0])?;
                match *f {
                    // How far from its zero, whatever the direction.
                    "abs" => x.map(|x| Frame { down: false, ..x }),
                    "lowpass" | "mean" => x,
                    "min" | "max" => self.same(x, self.of(&v[1])?)?,
                    "hypot" | "atan2" => match (x, self.of(&v[1])?) {
                        (Some(x), Some(y)) if x.zero != y.zero => return Err(self.apart(&x, &y)),
                        _ => None,
                    },
                    _ => None,
                }
            }
        })
    }

    fn sum(&self, a: Option<Frame>, b: Option<Frame>) -> Result<Option<Frame>, String> {
        let (Some(a), Some(b)) = (a.clone(), b.clone()) else { return Ok(a.or(b)) };
        if a.zero == b.zero {
            return Ok(match (&a.level, &b.level) {
                _ if a.down == b.down => Some(a),
                // The altitude above the sea less that of the origin is above the origin.
                (None, Some(z)) => Some(Frame { zero: z.clone(), ..a }),
                (Some(z), None) => Some(Frame { zero: z.clone(), ..b }),
                _ => None,
            });
        }
        // The altitude of the origin and the height above it.
        if a.down == b.down && (a.level.as_ref() == Some(&b.zero) || b.level.as_ref() == Some(&a.zero)) {
            let (level, height) = if a.level.is_some() { (a, b) } else { (b, a) };
            return Ok(Some(Frame { zero: level.zero, level: None, ..height }));
        }
        Err(self.apart(&a, &b))
    }

    /// Two values that are compared, or of which one is picked.
    fn same(&self, a: Option<Frame>, b: Option<Frame>) -> Result<Option<Frame>, String> {
        let (Some(a), Some(b)) = (a.clone(), b.clone()) else { return Ok(a.or(b)) };
        if a.zero != b.zero {
            return Err(self.apart(&a, &b));
        }
        if a.down != b.down {
            let name = |f: &Frame| self.names.get(f.of).map_or("A signal", String::as_str);
            let (up, down) = if a.down { (&b, &a) } else { (&a, &b) };
            return Err(format!("{} counts up here and {} counts down. Write a minus in front of one of them.", name(up), name(down)));
        }
        Ok(Some(if a.level.is_some() { b } else { a }))
    }

    fn apart(&self, a: &Frame, b: &Frame) -> String {
        let name = |f: &Frame| self.names.get(f.of).map_or("a signal", String::as_str);
        let px4 = |f: &Frame| name(f).starts_with("vehicle_local_position");
        let way = match (&a.zero, &b.zero) {
            (Zero::Sea, Zero::Origin) if px4(b) => " vehicle_local_position.ref_alt - vehicle_local_position.z is above sea level.",
            (Zero::Origin, Zero::Sea) if px4(a) => " vehicle_local_position.ref_alt - vehicle_local_position.z is above sea level.",
            _ => "",
        };
        format!("{} is measured {}, and {} {}. Pilot does not convert between them. Use two signals that are measured from the same place.{way}", name(a), a.zero.words(), name(b), b.zero.words())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a limit says about signals of these names, that have no unit in their log.
    fn says(text: &str) -> Result<(), String> {
        let mut names = vec![];
        let (c, _) = crate::expr::condition(text, &mut names, None).unwrap();
        let all: Vec<Option<Frame>> = names.iter().enumerate().map(|(k, n)| of(k, &Channel { name: n.clone(), from: n.clone(), ..Channel::default() })).collect();
        check(&c, &all, &names)
    }

    #[test]
    fn altitudes_from_different_places_are_not_joined() {
        for (text, words) in [
            ("GPS.Alt - POS.RelHomeAlt < 5", ["above sea level", "above home"]),
            ("GPS.Alt > BARO.Alt", ["above sea level", "barometer was set to 0"]),
            ("abs(vehicle_gps_position.alt + vehicle_local_position.z) < 5", ["above sea level", "ref_alt - vehicle_local_position.z is above sea level"]),
            ("max(XKF1_1.PD, RFND.Dist) < 5", ["origin of the position estimate", "above the ground"]),
            ("vehicle_visual_odometry.position[2] - vehicle_local_position.z < 1", ["the zero of vehicle_visual_odometry", "origin"]),
            ("alt_msl_m - height_agl_m < 100", ["above sea level", "above the ground"]),
            ("alt_above_sea_level - height_above_ground < 100", ["above sea level", "above the ground"]),
            ("HeightAboveTheGround < AltitudeAboveSeaLevel", ["above sea level", "above the ground"]),
            ("above_sea_level_m - above_ground_level_m < 100", ["above sea level", "above the ground"]),
            ("MSLAlt - AGLAlt < 100", ["above sea level", "above the ground"]),
            ("height_above_take_off - alt_above_home < 5", ["above takeoff", "above home"]),
            // The altitude of the ground is no height above it.
            ("height_above_ground - ground_alt < 5", ["above the ground", "a place that the log does not name"]),
            ("alt_msl_m > height_m", ["above sea level", "a place that the log does not name"]),
            ("vehicle_local_position.z < vehicle_local_position.height", ["counts up", "counts down"]),
            ("vehicle_gps_position.altitude_ellipsoid_m - vehicle_gps_position.altitude_msl_m < 1", ["ellipsoid", "sea level"]),
            ("deriv(GPS.Alt - POS.RelHomeAlt) < 5", ["above sea level", "above home"]),
            ("hypot(vehicle_local_position.x, vehicle_visual_odometry.position[1]) < 5", ["origin", "the zero of"]),
            ("odom.pose.pose.position.z - tag.pose.position.z < 1", ["the zero of odom.pose.pose", "the zero of tag.pose"]),
        ] {
            let e = says(text).expect_err(text);
            assert!(words.iter().all(|w| e.contains(w)), "{text}: {e}");
        }
    }

    #[test]
    fn altitudes_from_one_place_and_those_that_the_limit_converts_are_joined() {
        for text in [
            "abs(vehicle_local_position_setpoint.z - vehicle_local_position.z) < 1",
            "vehicle_local_position.z * -1 < vehicle_local_position.height + 1",
            "-vehicle_local_position.z > hypot(vehicle_local_position.x, vehicle_local_position.y)",
            "vehicle_local_position.ref_alt - vehicle_local_position.z < vehicle_gps_position.alt + 5",
            "vehicle_gps_position.alt - vehicle_local_position.ref_alt < vehicle_local_position.height + 5",
            "GPS.Alt - GPS2.Alt < 5",
            "CTUN.DAlt - CTUN.Alt < 5",
            // A height above home and a difference of two altitudes above the sea.
            "POS.RelHomeAlt > GPS.Alt - GPS2.Alt",
            "alt_m - height_m < 5",
            "alt_above_sea_level - MSLAlt < 5",
            "height_above_terrain - AGLAlt < 5",
            "ground_alt - alt_m < 5",
            // No heights, or no two of them in one comparison.
            "GPS.Alt / BAT.Volt < 5",
            "alt_msl_m > climb_rate + alt_error_m",
            "deriv(GPS.Alt) - deriv(POS.RelHomeAlt) < 5",
            "GPS.Alt > 300 and POS.RelHomeAlt < 20",
        ] {
            assert_eq!(says(text), Ok(()), "{text}");
        }
    }
}
