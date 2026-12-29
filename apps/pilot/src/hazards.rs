//! `pilot hazards HAZARDS.txt` (row 52): a hazard analysis with its risk acceptance.

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day, Line};
use serde_json::json;

pub const HELP: &str = "pilot hazards HAZARDS.txt [--json]
  HAZARDS.txt: `Limit: 8` (the highest score you accept after the controls), one `Hazard: ID | what can happen | 4x3 | the control | 4x1` (severity x likelihood, each 1 to 5, before and after; control - when there is none, and then the two scores are the same), `Accepted: ID | who | 2026-12-01 | 4x1` for the person who takes the risk that is left, with the score after that they accepted (another score now, no name such as `-`, or a day that is still to come: not accepted), and last `End: N`. A score above the limit FAILS; a hazard that nobody has accepted is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

fn score(s: &str, at: usize) -> Result<(u32, u32), String> {
    let p = |x: &str| x.trim().parse::<u32>().ok().filter(|v| (1..=5).contains(v));
    s.split_once('x').and_then(|(a, b)| p(a).zip(p(b))).ok_or_else(|| format!("line {at}: \"{s}\" is not severity x likelihood, each 1 to 5, such as 4x3"))
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &[], &["--json"])?;
    let file = a.file("hazards needs a file")?.to_string();
    let lines = records::load(&file, &["limit", "hazard", "accepted"])?;
    let limits: Vec<&Line> = lines.iter().filter(|l| l.key == "limit").collect();
    let limit = match limits.as_slice() {
        [l] => l.f.join("|").parse::<u32>().ok().filter(|v| (1..=25).contains(v)).ok_or_else(|| format!("line {}: the limit is a score from 1 to 25", l.n))?,
        _ => return Err("write one Limit line, such as Limit: 8".into()),
    };
    let hazards: Vec<&Line> = lines.iter().filter(|l| l.key == "hazard").collect();
    if hazards.is_empty() {
        return Err("there is no Hazard line".into());
    }
    for l in lines.iter().filter(|l| l.key == "accepted") {
        l.want(4, "Accepted: ID | who | 2026-12-01 | 4x1")?;
        if !hazards.iter().any(|h| h.f.first() == l.f.first()) {
            return Err(format!("line {}: there is no hazard {}", l.n, l.f[0]));
        }
    }
    let today = chrono::Local::now().date_naive();
    let mut checks = vec![];
    let mut rows = vec![];
    for (i, h) in hazards.iter().enumerate() {
        h.want(5, "Hazard: ID | what can happen | 4x3 | the control | 4x1")?;
        let id = h.f[0].as_str();
        if hazards[..i].iter().any(|q| q.f[0] == id) {
            return Err(format!("line {}: the hazard {id} is written twice", h.n));
        }
        let (before, after) = (score(&h.f[2], h.n)?, score(&h.f[4], h.n)?);
        let (b, r) = (before.0 * before.1, after.0 * after.1);
        if after.0 > before.0 || after.1 > before.1 {
            return Err(format!("line {}: {id} is worse after its control than before", h.n));
        }
        if h.f[3] == "-" && before != after {
            return Err(format!("line {}: {id} has no control, so its score cannot go down", h.n));
        }
        let (mut accepted, mut why) = (None, "no one has accepted the risk that is left at this score".to_string());
        for l in lines.iter().filter(|l| l.key == "accepted" && l.f[0] == id) {
            let on = day(&l.f[2], l.n)?;
            if score(&l.f[3], l.n)? != after {
                continue;
            }
            // A risk is accepted by a person, on a day that has come.
            if !records::named(&l.f[1]) {
                why = format!("line {} says that the risk is accepted, and \"{}\" names no person", l.n, l.f[1]);
            } else if on > today {
                why = format!("line {} says that {} accepts the risk on {on}, and that day is still to come", l.n, l.f[1]);
            } else {
                accepted = Some(format!("{} on {on}", l.f[1]));
            }
        }
        let res = if r > limit { Res::Fail } else if accepted.is_none() { Res::Not } else { Res::Pass };
        let who = accepted.as_ref().map_or(why, |w| format!("accepted by {w}"));
        let text = format!("{}. Score {b} before, {r} after ({}), limit {limit}; {who}", h.f[1], h.f[3]);
        checks.push(Check::new(id, res, text).numbers(f64::from(r), f64::from(limit), f64::from(limit) - f64::from(r), "score"));
        rows.push(json!({"id": id, "before": b, "after": r, "control": h.f[3], "accepted": accepted}));
    }
    Ok(calc::show("Hazard analysis and risk acceptance", &[], &checks, json!({"hazards": rows}), a.has("--json")))
}
