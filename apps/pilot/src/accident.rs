//! `pilot accident FACTS.txt` (row 139): whether an operation must be reported under 14 CFR 107.9, by which day, and the text.
//! The rule (https://www.law.cornell.edu/cfr/text/14/107.9): within 10 calendar days, for serious injury, any loss of
//! consciousness, or damage to property other than the small unmanned aircraft unless the cost of repair does not exceed
//! $500, or, for a total loss, the fair market value does not exceed $500.

use crate::calc::{self, Check, Res};
use crate::field::Args;
use crate::records::{self, day, yes_no};
use serde_json::json;

pub const HELP: &str = "pilot accident FACTS.txt --today 2026-12-22 [--sent 2026-12-23] [--out REPORT.txt] [--json]
  FACTS.txt, one line each: Date:, Time:, Phone:, Email:, Send to: (where you file it, in a manner the FAA accepts), Place:, Pilot:, Certificate:, Aircraft:, What:, `Serious injury: yes|no`, `Unconscious: yes|no`, `Property damaged: yes|no` (other than your own aircraft), and when yes: `Total loss: yes|no`, `Repair cost: 800` and, for a total loss, `Value: 600` (US dollars); last `End: N`. Says whether 14 CFR 107.9 (law.cornell.edu/cfr/text/14/107.9) asks for a report and by which day (10 calendar days), and --out writes the report to send to the FAA. PASS: no report is due, or it was sent in time. FAIL: it is late. Not checked: due and not yet sent, or a fact is missing.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--today", "--sent", "--out"], &["--json"])?;
    let file = a.file("accident needs a file of facts")?.to_string();
    let keys = ["date", "time", "phone", "email", "send to", "place", "pilot", "certificate", "aircraft", "what", "serious injury", "unconscious", "property damaged", "total loss", "repair cost", "value"];
    let lines = records::load(&file, &keys)?;
    for (i, l) in lines.iter().enumerate() {
        if lines[..i].iter().any(|p| p.key == l.key) {
            return Err(format!("line {}: {} is written twice", l.n, l.key));
        }
        if l.f.join("|").is_empty() {
            return Err(format!("line {}: {} has no value", l.n, l.key));
        }
    }
    let get = |k: &str| lines.iter().find(|l| l.key == k).map(|l| (l.f.join(" | "), l.n));
    let need = |k: &str| get(k).ok_or_else(|| format!("{file}: the line \"{k}:\" is missing"));
    let flag = |k: &str| need(k).and_then(|(v, n)| yes_no(&v, n));
    let money = |k: &str| -> Result<Option<f64>, String> {
        get(k).map(|(v, n)| calc::number(&v).filter(|x| *x >= 0.).ok_or_else(|| format!("line {n}: \"{v}\" is not an amount in US dollars"))).transpose()
    };
    let (date_text, n) = need("date")?;
    let date = day(&date_text, n)?;
    let mut head = vec![];
    for (k, word) in [("date", "Date of the operation"), ("time", "Time of the operation"), ("send to", "Send to"), ("phone", "Telephone"), ("email", "Email"), ("place", "Place"), ("pilot", "Remote pilot in command"), ("certificate", "Remote pilot certificate"), ("aircraft", "Aircraft (registration)"), ("what", "What happened")] {
        head.push(format!("{word}: {}", need(k)?.0));
    }
    let (hurt, out_cold, property) = (flag("serious injury")?, flag("unconscious")?, flag("property damaged")?);
    let mut reasons = vec![];
    if hurt {
        reasons.push("a serious injury".to_string());
    }
    if out_cold {
        reasons.push("a loss of consciousness".to_string());
    }
    let mut unknown = None;
    if property {
        let total = flag("total loss")?;
        let (what, amount) = if total { ("value", money("value")?) } else { ("repair cost", money("repair cost")?) };
        match amount {
            None => unknown = Some(format!("property was damaged and its {what} is not written, so whether it is above $500 is not known")),
            Some(x) if x > 500. => reasons.push(format!("damage to property with a {what} of ${}", calc::num(x))),
            Some(_) => {}
        }
    }
    let due = date + chrono::Days::new(10);
    let today = day(a.one("--today")?.ok_or("--today is needed: the day you are asking")?, 0)?;
    let sent = a.one("--sent")?.map(|s| day(s, 0)).transpose()?;
    if sent.is_some_and(|s| s < date) || today < date {
        return Err("the day asked or sent is before the day of the operation".into());
    }
    if sent.is_some_and(|s| s > today) {
        return Err("--sent is after --today: a report that is not sent yet is not sent".into());
    }
    let check = if reasons.is_empty() {
        match &unknown {
            Some(u) => Check::new("Report under 107.9", Res::Not, format!("{u}. If it is, the report is due by {due}")),
            None => Check::new("Report under 107.9", Res::Pass, "none of the facts written asks for a report"),
        }
    } else {
        let why = reasons.join(", ");
        match sent {
            Some(s) if s <= due => Check::new("Report under 107.9", Res::Pass, format!("due by {due} for {why}; sent on {s}")),
            Some(s) => Check::new("Report under 107.9", Res::Fail, format!("due by {due} for {why}; sent on {s}, which is late")),
            None if today > due => Check::new("Report under 107.9", Res::Fail, format!("due by {due} for {why}; not sent, and it is late. Send it now")),
            None => Check::new("Report under 107.9", Res::Not, format!("due by {due} for {why}; not yet sent")),
        }
    };
    if let Some(out) = a.one("--out")? {
        if reasons.is_empty() {
            return Err(format!("{out} was not written: the facts do not show that a report is due"));
        }
        let text = format!("Accident report under 14 CFR 107.9\n\n{}\nSerious injury: {}\nLoss of consciousness: {}\nReason for the report: {}\nDue by: {due}\n\nSignature: ____________________   Date: ________\n", head.join("\n"), if hurt { "yes" } else { "no" }, if out_cold { "yes" } else { "no" }, reasons.join(", "));
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    }
    let notes = vec!["The rule: 14 CFR 107.9, https://www.law.cornell.edu/cfr/text/14/107.9".to_string()];
    Ok(calc::show("Accident report", &notes, &[check], json!({"due": (!reasons.is_empty()).then(|| due.to_string())}), a.has("--json")))
}
