//! `pilot hazardplan PLAN.txt` (row 36): the plan of the tests that can lose an aircraft: stall, dive, spin and flutter clearance.
//! Each is flown in small steps, from enough height, with a call to stop and a way out, and after the tests that it rests on.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim, Q};
use crate::records::{self, Line};
use serde_json::{json, Value};

pub const HELP: &str = "pilot hazardplan PLAN.txt [--out PAGE.txt] [--json]
  PLAN.txt, one record a line, the tests in the order in which they are flown:
  `Aircraft: name`    `Stall speed: 10 m/s | where it comes from`    `Never exceed: 35 m/s | where it comes from`    `Flutter speed: 50 m/s | where it comes from`    `Flutter factor: 1.2` (how far the flutter speed has to be above the last step)    `Height factor: 1.5` (times the height that you expect to lose)
  `Test: S1 | stall|dive|spin|flutter | entry 150 m | floor 60 m | loss 30 m` (heights above the ground; the floor is where the recovery has to be complete)
  `Largest step: S1 | 2 m/s` (for a spin: `0.5 turns`)    `Step: S1 | 16 m/s | what is done` for each step, the mildest first (for a spin: `0.5 turns`)
  `After: SP1 | S1` (a test that has to be flown before)    `Abort: S1 | when | what is done`    `Recovery: S1 | the controls, in their order`    `Escape: S1 | the way out when the recovery does not work, such as a parachute`
  `Role: safety | NAME`    `Role: pilot | NAME`    `Done: ground vibration test | report` (needed for flutter)    and last `End: N`
  A stall comes down to the stall speed, from at least 1.2 times it, and its last step is at most 5 % above it: a plan that ends higher tests no stall. A dive goes up to the never exceed speed at most, and with a Flutter speed line its last step times your factor stays below that too (without a Flutter factor line that is Not checked). A spin needs a stall test before it. The last step of a flutter test times your factor has to be at most the flutter speed, and it has to be inside the never exceed speed.
  An abort, a recovery or an escape that says only - or TBD, and a role that names no person, are Not checked. PASS: the plan is complete and keeps your limits. Whether the test may be run is your decision: the speeds are yours, and a person who has done such tests has to approve it.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

const KINDS: [&str; 4] = ["stall", "dive", "spin", "flutter"];

struct Test {
    id: String,
    kind: String,
    entry: Q,
    floor: Q,
    loss: Q,
}

fn said(l: &Line, word: &str, k: usize) -> Result<Q, String> {
    let t = l.f[k].strip_prefix(word).ok_or_else(|| format!("line {}: write {word} and a height, such as {word} 60 m", l.n))?;
    field::qty(t, &[Dim::Length], word).map_err(|e| format!("line {}: {e}", l.n))
}

/// The size of a step: m/s for a speed, turns for a spin.
fn amount(kind: &str, t: &str, n: usize) -> Result<f64, String> {
    let v = if kind == "spin" {
        t.strip_suffix("turns").or_else(|| t.strip_suffix("turn")).and_then(calc::number).ok_or_else(|| format!("line {n}: \"{t}\": write the turns of a spin, such as 0.5 turns"))?
    } else {
        field::qty(t, &[Dim::Speed], "the step").map_err(|e| format!("line {n}: {e}"))?.si
    };
    if v > 0. { Ok(v) } else { Err(format!("line {n}: \"{t}\" must be above 0")) }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let file = a.file("hazardplan needs a plan")?;
    let lines = records::load(file, &["aircraft", "stall speed", "never exceed", "flutter speed", "flutter factor", "height factor", "test", "largest step", "step", "after", "abort", "recovery", "escape", "role", "done"])?;
    let of = |k: &str| lines.iter().filter(|l| l.key == k).collect::<Vec<&Line>>();
    let single = |k: &str| -> Result<Option<&Line>, String> {
        let v = of(k);
        if v.len() > 1 { Err(format!("{file}: line {}: {k} is written twice", v[1].n)) } else { Ok(v.first().copied()) }
    };
    let speed = |k: &str| -> Result<Option<Q>, String> {
        let Some(l) = single(k)? else { return Ok(None) };
        l.want(2, &format!("{k}: 35 m/s | where it comes from"))?;
        Ok(Some(field::positive(field::qty(&l.f[0], &[Dim::Speed], k)?, k)?))
    };
    let factor = |k: &str| -> Result<Option<f64>, String> {
        let Some(l) = single(k)? else { return Ok(None) };
        l.want(1, &format!("{k}: 1.2"))?;
        calc::number(&l.f[0]).filter(|v| *v >= 1.).map(Some).ok_or_else(|| format!("{file}: line {}: {k} is a number of 1 or more", l.n))
    };
    let (stall, never, flutter) = (speed("stall speed")?, speed("never exceed")?, speed("flutter speed")?);
    let (above, height) = (factor("flutter factor")?, factor("height factor")?);
    let mut tests: Vec<Test> = vec![];
    for l in of("test") {
        l.want(5, "Test: S1 | stall|dive|spin|flutter | entry 150 m | floor 60 m | loss 30 m")?;
        if !KINDS.contains(&l.f[1].as_str()) {
            return Err(format!("{file}: line {}: \"{}\" is not one of {}", l.n, l.f[1], KINDS.join(", ")));
        }
        if tests.iter().any(|t| t.id == l.f[0]) {
            return Err(format!("{file}: line {}: the test {} is written twice", l.n, l.f[0]));
        }
        tests.push(Test { id: l.f[0].clone(), kind: l.f[1].clone(), entry: field::positive(said(l, "entry", 2)?, "entry")?, floor: field::positive(said(l, "floor", 3)?, "floor")?, loss: field::positive(said(l, "loss", 4)?, "loss")? });
    }
    if tests.is_empty() {
        return Err(format!("{file}: it has no Test line"));
    }
    for l in &lines {
        let shape = match l.key.as_str() {
            "largest step" => (2, "Largest step: S1 | 2 m/s"),
            "step" => (3, "Step: S1 | 16 m/s | what is done"),
            "after" => (2, "After: SP1 | S1"),
            "abort" => (3, "Abort: S1 | when | what is done"),
            "recovery" => (2, "Recovery: S1 | the controls, in their order"),
            "escape" => (2, "Escape: S1 | the way out"),
            "role" => (2, "Role: safety | NAME"),
            "done" => (2, "Done: ground vibration test | report"),
            "aircraft" => (1, "Aircraft: name"),
            _ => continue,
        };
        l.want(shape.0, shape.1).map_err(|e| format!("{file}: {e}"))?;
        if ["largest step", "step", "after", "abort", "recovery", "escape"].contains(&l.key.as_str()) && !tests.iter().any(|t| t.id == l.f[0]) {
            return Err(format!("{file}: line {}: there is no test {}", l.n, l.f[0]));
        }
    }

    let mut checks = vec![];
    if single("aircraft")?.is_none() {
        checks.push(Check::new("Aircraft", Res::Fail, "not named. Enter the line Aircraft: name"));
    }
    // A role can be on more than one line, and then every person of it counts.
    let who = |r: &str| of("role").into_iter().filter(|l| l.f[0].eq_ignore_ascii_case(r)).map(|l| l.f[1].to_lowercase()).collect::<Vec<String>>();
    let (pilots, safety) = (who("pilot"), who("safety"));
    checks.push(if pilots.is_empty() || safety.is_empty() {
        Check::new("Roles", Res::Fail, "a pilot and a safety person are needed")
    } else if pilots.iter().chain(&safety).any(|p| !records::named(p)) {
        Check::new("Roles", Res::Not, "a Role line names no person")
    } else if pilots.iter().any(|p| safety.contains(p)) {
        Check::new("Roles", Res::Fail, "the pilot cannot be the safety person of these tests too")
    } else {
        Check::new("Roles", Res::Pass, "a pilot, and a different person for safety")
    });
    let mut rows: Vec<Value> = vec![];
    let mut page = String::new();
    for (i, t) in tests.iter().enumerate() {
        let name = |what: &str| format!("{} {}: {what}", t.id, t.kind);
        let mine = |k: &str| of(k).into_iter().filter(|l| l.f[0] == t.id).collect::<Vec<&Line>>();
        // Height: what is lost, times the factor, has to leave the floor.
        checks.push(match height {
            None => Check::new(&name("height"), Res::Not, "there is no Height factor line"),
            Some(k) => {
                let left = t.entry.si - k * t.loss.si;
                let text = format!("entry {}, {} times the expected loss of {} leaves {}; the floor is {}", t.entry.show(t.entry.si), num(k), t.loss.show(t.loss.si), t.entry.show(left), t.floor.show(t.floor.si));
                Check::new(&name("height"), if field::under(left, t.floor.si) { Res::Fail } else { Res::Pass }, text).numbers(t.entry.user(left), t.entry.user(t.floor.si), t.entry.user(left - t.floor.si), &t.entry.unit)
            }
        });
        // The steps, the mildest first, each no larger than what is allowed.
        let unit = if t.kind == "spin" { "turns" } else { "m/s" };
        let steps: Vec<f64> = mine("step").iter().map(|l| amount(&t.kind, &l.f[1], l.n)).collect::<Result<_, _>>().map_err(|e| format!("{file}: {e}"))?;
        let largest = mine("largest step");
        if largest.len() > 1 {
            return Err(format!("{file}: line {}: Largest step of {} is written twice", largest[1].n, t.id));
        }
        let down = t.kind == "stall";
        let way = |w: &[f64]| if down { w[0] - w[1] } else { w[1] - w[0] };
        checks.push(match largest.first() {
            _ if steps.len() < 3 => Check::new(&name("steps"), Res::Fail, format!("{} step(s): a build-up needs at least 3", steps.len())),
            None => Check::new(&name("steps"), Res::Not, "there is no Largest step line"),
            Some(l) => {
                let most = amount(&t.kind, &l.f[1], l.n).map_err(|e| format!("{file}: {e}"))?;
                let wrong: Vec<String> = steps.windows(2).filter(|w| way(w) <= 0. || field::over(way(w), most)).map(|w| format!("{} to {}", num(w[0]), num(w[1]))).collect();
                if wrong.is_empty() {
                    Check::new(&name("steps"), Res::Pass, format!("{} steps from {} to {} {unit}, none larger than {} {unit}", steps.len(), num(steps[0]), num(steps[steps.len() - 1]), num(most)))
                } else {
                    Check::new(&name("steps"), Res::Fail, format!("larger than {} {unit}, or not {}: {}", num(most), if down { "down" } else { "up" }, wrong.join("; ")))
                }
            }
        });
        // Where the build-up begins and ends.
        if let (Some(first), Some(last)) = (steps.first().copied(), steps.last().copied()) {
            let missing = |line: &str| Check::new(&name("range"), Res::Not, format!("there is no {line} line"));
            let end = |bad: bool, text: String| Check::new(&name("range"), if bad { Res::Fail } else { Res::Pass }, text);
            match t.kind.as_str() {
                "stall" => checks.push(match &stall {
                    None => missing("Stall speed"),
                    Some(s) => end(field::under(first, 1.2 * s.si) || field::under(last, s.si) || field::over(last, 1.05 * s.si), format!("from {} to {} m/s, stall speed {} m/s: it has to begin at 1.2 times that or more, and to end at it or up to 5 % above", num(first), num(last), num(s.si))),
                }),
                "dive" | "flutter" => {
                    checks.push(match &never {
                        None => missing("Never exceed"),
                        Some(s) => end(field::over(last, s.si), format!("up to {} m/s, never exceed {} m/s", num(last), num(s.si))),
                    });
                    // A dive has to stay below the flutter speed too, whatever the never exceed speed says.
                    if let (true, Some(f)) = (t.kind == "dive", &flutter) {
                        // Without a factor only a dive beyond the flutter speed itself is sure to be wrong.
                        let k = above.unwrap_or(1.);
                        let res = if field::over(last * k, f.si) { Res::Fail } else if above.is_none() { Res::Not } else { Res::Pass };
                        let why = if above.is_none() { ". There is no Flutter factor line" } else { "" };
                        checks.push(Check::new(&name("flutter speed"), res, format!("{} times the last step of {} m/s is {} m/s, and the flutter speed is {} m/s{why}", num(k), num(last), num(last * k), num(f.si))).numbers(last * k, f.si, f.si - last * k, "m/s"));
                    }
                    if t.kind == "flutter" {
                        checks.push(match (&flutter, above) {
                            (Some(f), Some(k)) => Check::new(&name("flutter speed"), if field::over(last * k, f.si) { Res::Fail } else { Res::Pass }, format!("{} times the last step of {} m/s is {} m/s, and the flutter speed is {} m/s", num(k), num(last), num(last * k), num(f.si))).numbers(last * k, f.si, f.si - last * k, "m/s"),
                            _ => Check::new(&name("flutter speed"), Res::Not, "the lines Flutter speed and Flutter factor are both needed"),
                        });
                        let gvt = of("done").iter().any(|l| l.f[0].eq_ignore_ascii_case("ground vibration test") && records::said(&l.f[1]));
                        checks.push(if gvt { Check::new(&name("ground vibration test"), Res::Pass, "done, as stated") } else { Check::new(&name("ground vibration test"), Res::Fail, "not done: the flutter speed rests on no measured frequencies") });
                    }
                }
                _ => {}
            }
        }
        // What it rests on stands before it in the plan.
        let before = mine("after");
        for l in &before {
            match tests.iter().position(|x| x.id == l.f[1]) {
                None => return Err(format!("{file}: line {}: there is no test {}", l.n, l.f[1])),
                Some(j) if j >= i => checks.push(Check::new(&name("order"), Res::Fail, format!("{} has to be flown before it, and stands behind it in the plan", l.f[1]))),
                Some(_) => {}
            }
        }
        if t.kind == "spin" {
            let stalled = tests[..i].iter().any(|x| x.kind == "stall");
            checks.push(if stalled { Check::new(&name("stall test before"), Res::Pass, "a stall test stands before it") } else { Check::new(&name("stall test before"), Res::Fail, "no stall test stands before the spin") });
        }
        for (key, what) in [("abort", "call to stop"), ("recovery", "recovery"), ("escape", "way out")] {
            let n = mine(key).len();
            let empty = mine(key).iter().filter(|l| l.f[1..].iter().any(|f| !records::said(f))).count();
            checks.push(if empty > 0 { Check::new(&name(what), Res::Not, format!("{empty} of {n} line(s) say nothing yet, such as - or TBD")) } else if n > 0 { Check::new(&name(what), Res::Pass, format!("{n} given")) } else { Check::new(&name(what), Res::Fail, format!("not given. Enter a line {}{}: {} | ...", key[..1].to_uppercase(), &key[1..], t.id)) });
        }
        rows.push(json!({"test": t.id, "kind": t.kind, "steps": steps, "unit": unit}));
        page += &format!("\n{}  {}\n  Entry {}, recovery complete at {} or higher\n", t.id, t.kind.to_uppercase(), t.entry.show(t.entry.si), t.floor.show(t.floor.si));
        before.iter().for_each(|l| page += &format!("  Only after {}\n", l.f[1]));
        mine("abort").iter().for_each(|l| page += &format!("  STOP when {}: {}\n", l.f[1], l.f[2]));
        mine("recovery").iter().for_each(|l| page += &format!("  Recovery: {}\n", l.f[1]));
        mine("escape").iter().for_each(|l| page += &format!("  If that does not work: {}\n", l.f[1]));
        mine("step").iter().enumerate().for_each(|(k, l)| page += &format!("  [ ] {}. {}: {}\n      Seen: ______________________________  Go on to the next step?  yes / no   Safety: ________\n", k + 1, l.f[1], l.f[2]));
    }
    let mut notes = vec!["One step at a time: look at the data of a step before the next one. The speeds and heights are yours. PASS says only that the plan is complete. Whether the test may be run is your decision".to_string()];
    if let Some(out) = a.one("--out")? {
        if let Some(c) = checks.iter().find(|c| c.res != Res::Pass) {
            return Err(format!("{out} was not written: {}: {}", c.name, c.text));
        }
        let head: String = of("aircraft").iter().chain(&of("role")).map(|l| format!("{}: {}\n", l.key, l.f.join(", "))).collect();
        let limits: String = ["stall speed", "never exceed", "flutter speed"].into_iter().flat_map(|k| of(k)).map(|l| format!("{}: {}\n", l.key, l.f.join(", from "))).collect();
        let s = format!("Plan of hazardous tests\n\n{head}{limits}{page}\n{}.\n\nPlanned by: ____________________  Approved by: ____________________  Date: ________\n", notes[0]);
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, s.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
        notes.push(format!("Written: {out}"));
    }
    Ok(calc::show("Plan of hazardous tests", &notes, &checks, json!({"tests": rows}), a.has("--json")))
}
