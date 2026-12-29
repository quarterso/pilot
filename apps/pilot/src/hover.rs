//! `pilot hover TABLE.csv --mass 1.2 kg --rotors 4 --capacity 5000 mAh --reserve 20 % --other-load 5 W --min-time 8 min` (row 65):
//! does the motor, propeller and battery of a multirotor hover, with what thrust margin, and for how long.
//!
//! The table is the stand test of ONE motor with its propeller (CSV, a heading line, every cell a number): thrust (N, gf, kgf, lbf),
//! and the power (W, kW) or the current (A, mA) that it drew, and optionally the throttle (%). The unit of each column is in its
//! heading, never guessed. Rows may come in any order; two with the same thrust are refused. Its values are valid for the supply
//! voltage of the test, and for still air: a battery's voltage falls while it is used, and ground effect, wind and a motor
//! that heats up are not modelled; the table is the only model.
//! Weight = --mass times 9.80665 m/s2. Each of --rotors motors carries weight / rotors. The hover point is found by straight
//! interpolation between the two table rows around that thrust: never outside the table (below the lowest row, or between rows
//! where the power falls as the thrust rises, the answer is Not checked). The thrust margin is the largest thrust of the table
//! times the rotors, over the weight; it FAILS below --min-thrust-ratio, and below 1 the aircraft cannot lift off at all. The hover
//! time is what can be used of the battery (--capacity less --reserve, typed: always asked) over what the rotors draw at the hover
//! point plus --other-load (typed: always asked, 0 W when there is none). A change between current and power, or between
//! charge and energy, needs --voltage (one nominal voltage that is typed; said in the output). A table of fewer than 5 rows is
//! too thin for the hover checks and Not checked. --max-throttle needs a throttle column.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use serde_json::json;

pub const HELP: &str = "pilot hover TABLE.csv --mass 1.2 kg --rotors 4 --capacity 5000 mAh --reserve 20 % --other-load 5 W [--voltage 22.2 V] [--min-thrust-ratio 2] [--min-time 8 min] [--max-throttle 70 %] [--json]
  motor and propeller of a multirotor in hover: TABLE.csv is the stand test of one motor with its propeller (a heading with units: thrust, power or current, and throttle if you want --max-throttle). The hover point is found by interpolation inside the table only; the thrust margin is the largest thrust of all rotors over the weight; the hover time is the battery less the reserve you type over the draw at the hover point and --other-load. Still air, the voltage of the stand test, no ground effect. At least one limit is needed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const G: f64 = 9.80665;

struct Row {
    thrust: f64,
    draw: f64,
    throttle: Option<f64>,
    line: usize,
}

fn mass(s: &str) -> Result<f64, String> {
    let (v, u) = calc::quantity(s).map_err(|e| format!("--mass: {e}"))?;
    let per = match u.as_str() {
        "kg" => 1.,
        "g" => 1e-3,
        "lb" | "lbs" => 0.453_592_37,
        "oz" => 0.028_349_523_125,
        "" => return Err(format!("--mass: \"{}\" has no unit. Write kg, g, lb or oz", s.trim())),
        _ => return Err(format!("--mass: the unit \"{u}\" of \"{}\" is not a mass. Write kg, g, lb or oz", s.trim())),
    };
    if !(v * per > 0.) {
        return Err("--mass must be above 0".into());
    }
    Ok(v * per)
}

fn column(head: &[String], key: &str) -> Result<Option<(usize, String)>, String> {
    let hits: Vec<usize> = head.iter().enumerate().filter(|(_, h)| field::strip_unit(h).0.to_lowercase().starts_with(key)).map(|(i, _)| i).collect();
    match hits.as_slice() {
        [] => Ok(None),
        [i] => field::strip_unit(&head[*i]).1.filter(|u| !u.is_empty()).map(|u| Some((*i, u))).ok_or_else(|| format!("the unit of \"{}\" is not stated: write it in the heading, such as \"{key} (N)\"", head[*i])),
        _ => Err(format!("more than one column fits \"{key}\": {}", hits.iter().map(|i| head[*i].as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn read(text: &str, file: &str) -> Result<(Vec<Row>, Dim), String> {
    let t = calc::table(text).map_err(|e| format!("{file}: {e}"))?;
    let head = t.head.clone().ok_or_else(|| format!("{file}: the table needs a heading line with the units, such as: thrust (N),power (W)"))?;
    if t.cut {
        return Err(format!("{file}: the last line has no line end, so the table may be cut. Write the whole last line and a line end"));
    }
    let (ti, tu) = column(&head, "thrust").map_err(|e| format!("{file}: {e}"))?.ok_or_else(|| format!("{file}: no column of thrust. The columns are: {}", head.join(", ")))?;
    let pow = column(&head, "power").map_err(|e| format!("{file}: {e}"))?;
    let cur = column(&head, "current").map_err(|e| format!("{file}: {e}"))?;
    let thr = column(&head, "throttle").map_err(|e| format!("{file}: {e}"))?;
    let (di, du, dd) = match (pow, cur) {
        (Some(p), None) => (p.0, p.1, Dim::Power),
        (None, Some(c)) => (c.0, c.1, Dim::Current),
        (None, None) => return Err(format!("{file}: no column of power (W) or current (A). The columns are: {}", head.join(", "))),
        _ => return Err(format!("{file}: the table has both a power and a current column: keep the one that you mean")),
    };
    let kind = |u: &str, want: Dim, what: &str| -> Result<f64, String> {
        match field::unit(u) {
            Some((d, per)) if d == want => Ok(per),
            _ => Err(format!("{file}: the unit \"{u}\" of the {what} is not {}", want.word())),
        }
    };
    let (tper, dper) = (kind(&tu, Dim::Force, "thrust")?, kind(&du, dd, if dd == Dim::Power { "power" } else { "current" })?);
    let thper = thr.as_ref().map(|(_, u)| kind(u, Dim::Ratio, "throttle")).transpose()?;
    let mut rows: Vec<Row> = vec![];
    for (r, line) in t.rows.iter().zip(&t.at) {
        let (th, dr) = (r[ti] * tper, r[di] * dper);
        if th < 0. || dr < 0. {
            return Err(format!("{file}: line {line}: a thrust, power or current below 0 (a draw written with a minus sign must be turned round)"));
        }
        if !(th > 0.) {
            return Err(format!("{file}: line {line}: the thrust is 0: write only rows where the motor lifts"));
        }
        let tr = match (&thr, thper) {
            (Some((i, _)), Some(p)) => {
                let v = r[*i] * p;
                if !(0. ..=1.).contains(&v) {
                    return Err(format!("{file}: line {line}: the throttle is outside 0 % to 100 %"));
                }
                Some(v)
            }
            _ => None,
        };
        rows.push(Row { thrust: th, draw: dr, throttle: tr, line: *line });
    }
    rows.sort_by(|a, b| a.thrust.total_cmp(&b.thrust));
    if let Some(w) = rows.windows(2).find(|w| w[0].thrust == w[1].thrust) {
        return Err(format!("{file}: lines {} and {} have the same thrust: which one is meant?", w[0].line, w[1].line));
    }
    if rows.len() < 2 {
        return Err(format!("{file}: only {} row: at least 2 are needed", rows.len()));
    }
    Ok((rows, dd))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mass", "--rotors", "--capacity", "--reserve", "--other-load", "--voltage", "--min-thrust-ratio", "--min-time", "--max-throttle"], &["--json"])?;
    let file = a.file("hover needs a table of a motor and propeller")?.to_string();
    let m = mass(a.one("--mass")?.ok_or("give the mass of the aircraft: --mass 1.2 kg")?)?;
    let rotors = a.whole("--rotors", 1.)?.ok_or("give the number of motors that lift: --rotors 4")?;
    let cap = field::positive(a.q("--capacity", &[Dim::Charge, Dim::Energy])?.ok_or("give the capacity of the battery: --capacity 5000 mAh (or Wh)")?, "--capacity")?;
    let reserve_text = a.one("--reserve")?.ok_or("give the reserve to keep: --reserve 20 % (or an amount in the unit of the capacity). It is always typed by you")?;
    let reserve = field::qty(reserve_text, &[Dim::Ratio, Dim::Charge, Dim::Energy], "--reserve")?;
    let reserve_si = if reserve.dim == Some(Dim::Ratio) {
        if reserve.si < 0. || reserve.si >= 1. {
            return Err("--reserve as a percent is from 0 % up to, not including, 100 %".into());
        }
        cap.si * reserve.si
    } else if reserve.dim == cap.dim && reserve.si >= 0. && reserve.si < cap.si {
        reserve.si
    } else {
        return Err(format!("--reserve is {}, and the capacity is {}: write the reserve in the same kind of unit, below the capacity, or as a percent", reserve.unit, cap.unit));
    };
    let other = a.q("--other-load", &[Dim::Power, Dim::Current])?.ok_or("give what the aircraft draws besides its rotors: --other-load 5 W (write 0 W when there is none). It is never assumed")?;
    if other.si < 0. {
        return Err("--other-load cannot be below 0".into());
    }
    let volt = a.q("--voltage", &[Dim::Voltage])?.map(|q| field::positive(q, "--voltage")).transpose()?;
    let ratio_min = a.one("--min-thrust-ratio")?.map(|s| calc::number(s).filter(|v| *v > 0.).ok_or("--min-thrust-ratio is a number above 0, such as 2")).transpose()?;
    let time_min = a.q("--min-time", &[Dim::Time])?.map(|q| field::positive(q, "--min-time")).transpose()?;
    let thr_max = a.q("--max-throttle", &[Dim::Ratio])?;
    if ratio_min.is_none() && time_min.is_none() && thr_max.is_none() {
        return Err("give at least one limit: --min-thrust-ratio 2, --min-time 8 min or --max-throttle 70 %".into());
    }
    let text = quarter_report::read_text(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let (rows, dd) = read(&text, &file)?;
    if thr_max.is_some() && rows.iter().any(|r| r.throttle.is_none()) {
        return Err(format!("{file}: --max-throttle needs a throttle column in the table, such as \"throttle (%)\""));
    }
    let weight = m * G;
    let each = weight / rotors as f64;
    let top = rows[rows.len() - 1].thrust;
    let ratio = rotors as f64 * top / weight;
    let mut notes = vec![
        format!("{file}: {} rows, thrust {} N to {} N for one motor with its propeller; {} N of weight ({} kg times 9.80665) over {rotors} rotor(s) is {} N each", rows.len(), num(rows[0].thrust), num(top), num(weight), num(m), num(each)),
        "the table is taken as it stands: the voltage of the stand test, still air; the battery's voltage falls while it is used, and ground effect, wind and heating are not modelled".to_string(),
    ];
    let mut checks = vec![];
    let mut extra = json!({"file": file, "weight_n": weight, "thrust_each_n": each, "largest_thrust_n": top, "thrust_ratio": ratio, "rotors": rotors});
    // The thrust margin.
    let ratio_text = format!("the {rotors} rotor(s) lift {} N at most, {} times the weight of {} N", num(rotors as f64 * top), num(ratio), num(weight));
    match ratio_min {
        Some(r) => checks.push(field::make("Thrust margin", field::under(ratio, r), &[], format!("{ratio_text}; at least {} times is wanted, margin {}", num(r), num(ratio - r)), Some((ratio, r, ratio - r, "x")))),
        None => checks.push(field::make("Thrust margin", ratio < 1., &[], format!("{ratio_text} (figure only: no limit was typed)"), None)),
    }
    // The hover point, by interpolation inside the table.
    let thin = rows.len() < 5;
    let mut doubts: Vec<String> = vec![];
    let mut at: Option<(usize, usize, f64)> = None;
    if thin {
        doubts.push(format!("the table has only {} rows: at least 5 are needed to interpolate", rows.len()));
    } else if each > top {
        doubts.push(format!("the hover thrust of {} N each is above the largest thrust of the table, {} N: the aircraft cannot hover", num(each), num(top)));
    } else if each < rows[0].thrust {
        doubts.push(format!("the hover thrust of {} N each is below the lowest row of the table, {} N: the table does not reach down to the hover point and nothing is extrapolated", num(each), num(rows[0].thrust)));
    } else {
        let hi = rows.iter().position(|r| r.thrust >= each).unwrap_or(rows.len() - 1);
        let lo = if hi == 0 { 0 } else { hi - 1 };
        let t = if hi == lo { 0. } else { (each - rows[lo].thrust) / (rows[hi].thrust - rows[lo].thrust) };
        if rows[hi].draw < rows[lo].draw {
            doubts.push(format!("between the lines {} and {} the draw falls where the thrust rises: the table is not clean there, and nothing is interpolated", rows[lo].line, rows[hi].line));
        } else {
            at = Some((lo, hi, t));
        }
    }
    let kind = if dd == Dim::Power { ("power", "W") } else { ("current", "A") };
    let mut hover_draw = None;
    if let Some((lo, hi, t)) = at {
        let d = rows[lo].draw + (rows[hi].draw - rows[lo].draw) * t;
        hover_draw = Some(d);
        notes.push(format!("hover point: between the table lines {} and {}, {} of one motor is {} {} ({} {} for all rotors)", rows[lo].line, rows[hi].line, kind.0, num(d), kind.1, num(rotors as f64 * d), kind.1));
        extra["hover_draw_each"] = json!(d);
    }
    // Throttle.
    if let Some(limit) = &thr_max {
        let name = "Hover throttle";
        match at {
            None => checks.push(Check::new(name, Res::Not, doubts.join("; "))),
            Some((lo, hi, t)) => {
                let (a0, a1) = (rows[lo].throttle.unwrap_or(0.), rows[hi].throttle.unwrap_or(0.));
                let v = a0 + (a1 - a0) * t;
                extra["hover_throttle_percent"] = json!(v * 100.);
                checks.push(field::make(name, field::over(v, limit.si), &[], format!("the hover throttle is {} %, at most {} allowed, margin {} %", num(v * 100.), num(limit.si * 100.), num((limit.si - v) * 100.)), Some((v * 100., limit.si * 100., (limit.si - v) * 100., "%"))));
            }
        }
    }
    // Hover time.
    let want_charge = cap.dim == Some(Dim::Charge);
    let available = cap.si - reserve_si;
    let mut used_voltage = false;
    let time = match hover_draw {
        None => Err(doubts.join("; ")),
        Some(d) => {
            let mut need_v = |v_for: &str| -> Result<f64, String> {
                used_voltage = true;
                volt.as_ref().map(|q| q.si).ok_or_else(|| format!("{v_for}: give one nominal voltage, --voltage 22.2 V, to change between current and power, or between charge and energy"))
            };
            // The total draw in the kind of the table (W or A), then in the kind of the capacity.
            let other_in_table_kind: Result<f64, String> = if other.dim == Some(dd) {
                Ok(other.si)
            } else if dd == Dim::Power {
                need_v("the other load is a current and the table has power").map(|v| other.si * v)
            } else {
                need_v("the other load is a power and the table has current").map(|v| other.si / v)
            };
            let total = rotors as f64 * d + other_in_table_kind?;
            let seconds = match (dd, want_charge) {
                (Dim::Power, false) | (Dim::Current, true) => available / total,
                (Dim::Power, true) => available / (total / need_v("the table has power and the capacity is a charge")?),
                _ => available / (total * need_v("the table has current and the capacity is an energy")?),
            };
            Ok((seconds, total))
        }
    };
    match time {
        Err(why) => {
            if time_min.is_some() {
                checks.push(Check::new("Hover time", Res::Not, why));
            }
        }
        Ok((seconds, total)) => {
            extra["hover_time_s"] = json!(seconds);
            extra["total_draw"] = json!(total);
            let said = format!("the battery holds {}, less the reserve {}: {} to use; the hover draws {} {} in all; it lasts {} s ({} min)", cap.show(cap.si), cap.show(reserve_si), cap.show(available), num(total), kind.1, num(seconds), num(seconds / 60.));
            match &time_min {
                Some(l) => checks.push(field::make("Hover time", field::under(seconds, l.si), &[], format!("{said}; at least {} is wanted, margin {} s", l.show(l.si), num(seconds - l.si)), Some((seconds, l.si, seconds - l.si, "s")))),
                None => notes.push(format!("{said} (figure only: no time limit was typed)")),
            }
        }
    }
    match (&volt, used_voltage) {
        (Some(v), true) => notes.push(format!("a nominal voltage of {} was used to change between current and power or charge and energy: a real battery's voltage falls while it is used, so this is a rough change of unit", v.show(v.si))),
        (Some(v), false) => notes.push(format!("--voltage {} was not needed and was not used", v.show(v.si))),
        _ => {}
    }
    Ok(calc::show("Hover of a multirotor", &notes, &checks, extra, a.has("--json")))
}
