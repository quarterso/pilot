//! `pilot link LOG` (row 48): the check of the control link before a flight, from a log that ran on the ground while a person moved
//! every stick and walked away with the transmitter.

use crate::calc::{self, num, Check, Res};
use crate::failsafe::{self, Kind};
use crate::field::{self, Args, Dim};
use crate::flight::Flight;
use crate::log::Series;
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot link LOG --channel NAME [--channel NAME2 ...] --travel 600 --max-gap \"0.5 s\" --last-minutes 2 [--strength NAME --least 40] [--time COLUMN] [--json]
  LOG: a log of the ground test, with the transmitter at the distance that you choose and every stick moved to both ends. --channel: the signal of each stick (RCIN.C1, input_rc.values[0]). --travel: how far each one has to move, in its own numbers. --max-gap: the longest silence of a channel. --strength and --least: the signal strength and the lowest that you allow. --last-minutes: the shortest test that counts.
  FAIL: a stick that moves too little, a silence, a weak signal, a lost link or a failsafe of the link in the log, or a test that is too short. Not checked: a log that may be cut, or one that shows neither the strength of the signal nor whether the link was lost. The test holds for its distance and place only. The decision to fly is yours.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// The signals that say whether the link was lost.
const LOST: [&str; 6] = ["input_rc.rc_lost", "vehicle_status.rc_signal_lost", "failsafe_flags.manual_control_signal_lost", "vehicle_status.data_link_lost", "failsafe_flags.gcs_connection_lost", "ERR.Subsys"];

/// The flags of a lost link that are on from their first sample: that is no change, and so no event.
pub(crate) fn on_from_start(log: &crate::log::FlightLog) -> Vec<&'static str> {
    LOST[..5].iter().copied().filter(|n| log.signals.get(*n).and_then(|s| s.v.first()).is_some_and(|v| *v >= 0.5)).collect()
}

/// The longest time without a sample, with the start and the end of the log, and where it began.
fn silence(s: &Series, first: f64, last: f64) -> (f64, f64) {
    let mut t = vec![first.min(s.t[0])];
    t.extend(s.t.iter().zip(&s.v).filter(|x| x.1.is_finite()).map(|x| *x.0));
    t.push(last.max(s.t[s.t.len() - 1]));
    t.windows(2).fold((0., first), |m: (f64, f64), w| if w[1] - w[0] > m.0 { (w[1] - w[0], w[0]) } else { m })
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--channel", "--travel", "--max-gap", "--last-minutes", "--strength", "--least", "--time"], &["--json"])?;
    let file = a.file("link needs the log of a ground test")?;
    let number = |flag: &str| -> Result<f64, String> { a.one(flag)?.and_then(calc::number).filter(|v| *v > 0.).ok_or_else(|| format!("{flag} is needed: a number above 0")) };
    let channels = a.all("--channel");
    if channels.is_empty() {
        return Err("name the signal of each stick: --channel NAME".into());
    }
    let (travel, minutes) = (number("--travel")?, number("--last-minutes")?);
    let gap = field::positive(a.q("--max-gap", &[Dim::Time])?.ok_or("--max-gap is needed: the longest silence, such as 0.5 s")?, "--max-gap")?;
    let strength = match (a.one("--strength")?, a.one("--least")?) {
        (Some(s), Some(_)) => Some((s, number("--least")?)),
        (None, None) => None,
        _ => return Err("--strength and --least belong together".into()),
    };
    let f = Flight::new(field::open(file, a.one("--time")?)?);
    let log = &f.log;
    let (first, last) = usable::extent(log).ok_or_else(|| format!("{file}: it holds no signal"))?;
    let doubts = usable::doubts(log);
    let mut checks = vec![field::make("Length of the test", field::under(last - first, minutes * 60.), &doubts, format!("{} min, at least {} are needed", num((last - first) / 60.), num(minutes)), None)];
    let mut seen: Vec<&String> = vec![];
    for name in &channels {
        let (key, s) = field::find(log, name)?;
        if seen.contains(&key) {
            return Err(format!("{key} is named twice"));
        }
        seen.push(key);
        let (low, high) = s.v.iter().filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
        if low > high {
            checks.push(Check::new(key, Res::Not, "it holds no number"));
            continue;
        }
        let quiet = silence(s, first, last);
        let (still, silent) = (field::under(high - low, travel), field::over(quiet.0, gap.si));
        let text = format!("moved from {} to {}, {} are needed; longest silence {} s from {} s, limit {}", num(low), num(high), num(travel), num(quiet.0), num(quiet.1), gap.show(gap.si));
        checks.push(field::make(key, still || silent, &doubts, text, None));
    }
    if let Some((name, least)) = strength {
        let (key, s) = field::find(log, name)?;
        let low = s.t.iter().zip(&s.v).filter(|x| x.1.is_finite()).min_by(|x, y| x.1.total_cmp(y.1));
        let quiet = silence(s, first, last);
        checks.push(match low {
            None => Check::new(key, Res::Not, "it holds no number"),
            Some((t, v)) => {
                // Where nothing was measured the signal can have been weaker.
                let usual = field::median_step(&s.t).unwrap_or(0.);
                let mut why = doubts.clone();
                if quiet.0 > (5. * usual).max(gap.si) {
                    why.push(format!("it has no value for {} s from {} s", num(quiet.0), num(quiet.1)));
                }
                field::make(key, field::under(*v, least), &why, format!("lowest {} at {} s, limit {}", num(*v), num(*t), num(least)), Some((*v, least, v - least, "")))
            }
        });
    }
    let lost: Vec<String> = failsafe::events(&f).into_iter().filter(|e| matches!(e.kind, Kind::Radio | Kind::Ground | Kind::Failsafe | Kind::Late)).map(|e| format!("{} at {} s", e.text, num(e.t))).collect();
    let on = on_from_start(log);
    checks.push(if !lost.is_empty() || !on.is_empty() {
        let mut all = lost;
        all.extend(on.iter().map(|n| format!("{n} is on from the start")));
        Check::new("Link", Res::Fail, all.join("; "))
    } else if strength.is_none() && !LOST.iter().any(|n| log.signals.contains_key(*n)) {
        Check::new("Link", Res::Not, "the log shows neither the strength of the signal nor whether the link was lost: name one with --strength")
    } else {
        // The strength alone does not say whether the receiver held its last values.
        let said = if LOST.iter().any(|n| log.signals.contains_key(*n)) { "no lost link and no failsafe of it in the log" } else { "no failsafe of it in the log, which has no signal for a lost link: only the strength speaks for it" };
        field::make("Link", false, &doubts, said.to_string(), None)
    });
    let notes = ["The test holds for its distance and place only".to_string()];
    Ok(calc::show("Control link", &notes, &checks, json!({"seconds": last - first}), a.has("--json")))
}
