//! One page about a flight, to send or to print: what it was, its height and battery as curves, what to look at, what
//! nobody could check, and what the vehicle said. A web page that needs nothing else, or Markdown.

use crate::flight::{clock, settings, short, Flight, Grade};
use crate::log::Series;

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn word(g: Grade) -> &'static str {
    match g { Grade::Bad => "Problem", Grade::Watch => "Warning", Grade::Note => "Note" }
}

/// A curve as a drawing: at most one point for each of its 720 steps, with the least and the most of each step, so no
/// short peak is lost. `ok`: which samples the log itself trusts, empty when it says nothing of them. The line is broken at the others,
/// and `note` stands behind the least and the most.
fn curve(name: &str, unit: &str, s: &Series, air: &[crate::flight::Span], ok: &[bool], note: &str) -> String {
    const W: f64 = 720.;
    const H: f64 = 130.;
    // A blank does not end a line: a table can have one in every other row.
    let mut runs: Vec<Vec<(f64, f64)>> = vec![vec![]];
    for (i, p) in s.t.iter().copied().zip(s.v.iter().copied()).enumerate() {
        if ok.get(i) == Some(&false) {
            if runs.last().is_some_and(|r| !r.is_empty()) {
                runs.push(vec![]);
            }
        } else if p.0.is_finite() && p.1.is_finite() {
            runs.last_mut().expect("one at least").push(p);
        }
    }
    let good: Vec<(f64, f64)> = runs.concat();
    let (Some(a), Some(z)) = (good.first().map(|p| p.0), good.last().map(|p| p.0)) else { return String::new() };
    let (low, high) = good.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.1), h.max(p.1)));
    if !(z > a) {
        return String::new();
    }
    let room = if high > low { high - low } else { 1. };
    let x = |t: f64| (t - a) / (z - a) * W;
    let y = |v: f64| H - 8. - (v - low) / room * (H - 16.);
    let mut lines = String::new();
    for good in runs.iter().filter(|r| !r.is_empty()) {
        let mut line = String::new();
        let mut k = 0;
        while k < good.len() {
            let col = x(good[k].0).floor();
            let mut e = k;
            let (mut l, mut h) = (good[k], good[k]);
            while e < good.len() && x(good[e].0).floor() == col {
                if good[e].1 < l.1 { l = good[e] }
                if good[e].1 > h.1 { h = good[e] }
                e += 1;
            }
            let (p, q) = if l.0 <= h.0 { (l, h) } else { (h, l) };
            line += &format!("{:.1},{:.1} ", x(p.0), y(p.1));
            if q != p {
                line += &format!("{:.1},{:.1} ", x(q.0), y(q.1));
            }
            k = e;
        }
        // One sample alone between two that are left out is a short dash.
        if let [p] = good.as_slice() {
            line += &format!("{:.1},{:.1} ", x(p.0) + 1., y(p.1));
        }
        lines += &format!("<polyline points=\"{}\" fill=\"none\" stroke=\"#2B7FF5\" stroke-width=\"1.6\" stroke-linejoin=\"round\"/>", line.trim_end());
    }
    let sky: String = air.iter().map(|s| format!("<rect x=\"{:.1}\" y=\"0\" width=\"{:.1}\" height=\"{H}\" fill=\"#2B7FF5\" opacity=\"0.07\"/>", x(s.from).clamp(0., W), (x(s.to).clamp(0., W) - x(s.from).clamp(0., W)).max(0.))).collect();
    format!("<figure><figcaption>{} <span>{} to {} {}{note}</span></figcaption><svg viewBox=\"0 0 {W} {H}\" role=\"img\" aria-label=\"{}\">{sky}{lines}</svg></figure>", safe(name), short(round(low)), short(round(high)), safe(unit), safe(name))
}

fn round(v: f64) -> f64 {
    let k = if v.abs() >= 100. { 1. } else if v.abs() >= 1. { 10. } else { 1000. };
    (v * k).round() / k
}

/// Why the settings of two flights cannot be held against each other, when they cannot.
fn unheld(a: &Flight, b: &Flight) -> Option<&'static str> {
    (a.log.params.is_empty() || b.log.params.is_empty()).then_some("Not compared: at least one of the two logs has no parameters.")
}

/// The settings that were changed while a flight was on: the parameter, which flight, from and to.
fn turned<'a>(name: &'a str, a: &'a Flight, b: &'a Flight) -> Vec<(&'a str, &'a str, f64, f64)> {
    [(name, a), ("this flight", b)].into_iter().flat_map(|(w, f)| f.log.changed.iter().map(move |c| (c.name.as_str(), w, c.from, c.to))).collect()
}

/// Who signs under the page. The lines are left blank: Pilot fills in no name, date or result for anybody.
const SIGN: [&str; 3] = ["Prepared by", "Reviewed by", "Result and decision"];

const SAME_AT_START: &str = "No differences at the start of the flights, but settings were changed in flight.";

/// The first of a list, and how many more there are.
fn cut(all: Vec<String>, most: usize) -> Vec<String> {
    let more = all.len().saturating_sub(most);
    all.into_iter().take(most).chain((more > 0).then(|| format!("And {more} more. Pilot shows all of them."))).collect()
}

/// What the vehicle said, in the order of time. When it said too much for a page, the worst of it stays.
fn said(f: &Flight, most: usize) -> (Vec<&crate::flight::Event>, usize) {
    let mut v: Vec<_> = f.events.iter().filter(|e| e.level <= 5).collect();
    let more = v.len().saturating_sub(most);
    v.sort_by_key(|e| e.level);
    v.truncate(most);
    v.sort_by(|a, b| a.t.total_cmp(&b.t));
    (v, more)
}

pub fn markdown(title: &str, f: &Flight, before: Option<(&str, &Flight)>) -> String {
    let mut o = format!("# {title}\n\n");
    f.facts.iter().for_each(|x| o += &format!("- **{}:** {}\n", x.name, x.value));
    o += "\n## Problems, warnings and notes\n";
    if let Some((none, _)) = f.no_warnings() {
        o += &format!("- {none}\n");
    }
    f.looks.iter().for_each(|l| o += &format!("- **{}: {}**{} {}\n", word(l.grade), l.title, l.at.map_or(String::new(), |t| format!(" (at {})", clock(t))), l.detail));
    if !f.not_checked.is_empty() {
        o += "\n## Not checked\n";
        f.not_checked.iter().for_each(|n| o += &format!("- {n}\n"));
    }
    if !f.modes.is_empty() {
        o += "\n## Modes\n";
        cut(f.modes.iter().map(|m| format!("{}: {}, for {}", clock(m.from), m.name, clock(m.to - m.from))).collect(), 40).iter().for_each(|l| o += &format!("- {l}\n"));
    }
    if let Some((name, b)) = before {
        let d = settings(&b.log, &f.log);
        o += &format!("\n## Parameters that differ from {name}\n");
        let n = |v: Option<f64>| v.map_or("not set".to_string(), short);
        let t = turned(name, b, f);
        match unheld(b, f) {
            Some(why) => o += &format!("- {why}\n"),
            None if d.is_empty() && t.is_empty() => o += "- No differences.\n",
            None if d.is_empty() => o += &format!("- {SAME_AT_START}\n"),
            None => cut(d.iter().map(|(k, a, b)| format!("`{k}`: {} to {}", n(*a), n(*b))).collect(), 200).iter().for_each(|l| o += &format!("- {l}\n")),
        }
        cut(t.iter().map(|(k, w, a, b)| format!("`{k}` was changed in flight ({w}): {} to {}", short(*a), short(*b))).collect(), 200).iter().for_each(|l| o += &format!("- {l}\n"));
    }
    let (said, more) = said(f, 60);
    if !said.is_empty() {
        o += "\n## Vehicle messages\n";
        said.iter().for_each(|e| o += &format!("- {}: {}\n", clock(e.t), e.text));
        if more > 0 {
            o += &format!("- And {more} more, none more severe than these.\n");
        }
    }
    o += "\n## Sign-off\n\n";
    SIGN.iter().for_each(|s| o += &format!("{s}: ______________________   Signature: ______________________   Date: ____________\n\n"));
    o + "Generated by Pilot from the log. This page shows what the log recorded. The decision to fly is yours.\n"
}

pub fn html(title: &str, f: &Flight, before: Option<(&str, &Flight)>) -> String {
    let facts: String = f.facts.iter().map(|x| format!("<div><dt>{}</dt><dd>{}</dd></div>", safe(x.name), safe(&x.value))).collect();
    let curves: String = f.views.iter().filter(|v| ["Altitude", "Battery", "Speed", "Position"].contains(&v.name)).take(3).filter_map(|v| {
        let (signal, name, unit) = v.curves.first()?;
        let s = f.log.signals.get(signal)?;
        // The curve has the samples that the numbers above it have.
        let (ok, lost) = crate::usable::mark(signal).map_or((vec![], false), |(flag, good)| { let (ok, lost, _) = f.trusted(&s.t, &flag, good); (ok, lost) });
        Some(curve(&format!("{}: {name}", v.name), unit, s, &f.air, &ok, crate::flight::part(lost)))
    }).collect();
    let looks: String = f.looks.iter().map(|l| format!("<li class=\"{}\"><b>{}: {}</b>{}<p>{}</p></li>", match l.grade { Grade::Bad => "bad", Grade::Watch => "watch", Grade::Note => "note" }, word(l.grade), safe(&l.title), l.at.map_or(String::new(), |t| format!(" <span>at {}</span>", clock(t))), safe(&l.detail))).collect();
    let list = |v: Vec<String>| format!("<ul>{}</ul>", v.iter().map(|s| format!("<li>{s}</li>")).collect::<String>());
    let mut more = String::new();
    if !f.not_checked.is_empty() {
        more += &format!("<h2>Not checked</h2>{}", list(f.not_checked.iter().map(|n| safe(n)).collect()));
    }
    if let Some((name, b)) = before {
        let d = settings(&b.log, &f.log);
        let n = |v: Option<f64>| v.map_or("not set".to_string(), short);
        more += &format!("<h2>Parameters that differ from {}</h2>{}", safe(name), match unheld(b, f) {
            Some(why) => format!("<p>{why}</p>"),
            None if d.is_empty() && turned(name, b, f).is_empty() => "<p>No differences.</p>".into(),
            None if d.is_empty() => format!("<p>{SAME_AT_START}</p>"),
            None => list(cut(d.iter().map(|(k, a, b)| format!("<code>{}</code> {} to {}", safe(k), n(*a), n(*b))).collect(), 200)),
        });
        let t = turned(name, b, f);
        if !t.is_empty() {
            more += &list(cut(t.iter().map(|(k, w, a, b)| format!("<code>{}</code> was changed in flight ({}): {} to {}", safe(k), safe(w), short(*a), short(*b))).collect(), 200));
        }
    }
    let (said, least) = said(f, 60);
    let said: Vec<String> = said.iter().map(|e| format!("<span>{}</span> {}", clock(e.t), safe(&e.text))).chain((least > 0).then(|| format!("And {least} more, none more severe than these."))).collect();
    if !said.is_empty() {
        more += &format!("<h2>Vehicle messages</h2>{}", list(said));
    }
    let sign: String = SIGN.iter().map(|s| format!("<tr><th>{s}</th><td></td><td></td><td></td></tr>")).collect();
    let sign = format!("<h2>Sign-off</h2><table class=\"sign\"><tr><th></th><th>Name</th><th>Signature</th><th>Date</th></tr>{sign}</table>");
    format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{t}</title><style>\nbody{{font:15px/1.5 system-ui,sans-serif;color:#1f1d18;background:#fff;max-width:760px;margin:40px auto;padding:0 20px}}h1{{font-size:26px;margin:0 0 16px}}h2{{font-size:17px;margin:28px 0 8px}}dl{{display:flex;flex-wrap:wrap;gap:10px 28px;margin:0;padding:14px 16px;border:1px solid #e3ddcf;border-radius:10px}}dt{{font-size:12px;color:#7a7364}}dd{{margin:0;font-weight:600}}figure{{margin:22px 0 0}}figcaption{{font-weight:600}}figcaption span,li span,p.end{{color:#7a7364;font-weight:400}}svg{{width:100%;height:auto;border:1px solid #e3ddcf;border-radius:8px;margin-top:6px}}ul{{padding-left:18px}}ul.looks{{list-style:none;padding:0}}ul.looks li{{border-left:4px solid #2B7FF5;padding:4px 12px;margin:8px 0}}ul.looks li.bad{{border-color:#cf2e48}}ul.looks li.watch{{border-color:#c58a00}}ul.looks p{{margin:2px 0 0}}code{{font-family:ui-monospace,monospace}}table.sign{{width:100%;border-collapse:collapse;break-inside:avoid}}table.sign th,table.sign td{{border:1px solid #e3ddcf;padding:8px;text-align:left;font-weight:400;height:24px}}@media print{{body{{margin:0}}li,figure{{break-inside:avoid}}}}\n</style></head><body><h1>{t}</h1><dl>{facts}</dl>{curves}<h2>Problems, warnings and notes</h2>{l}{more}{sign}<p class=\"end\">Generated by Pilot from the log. This page shows what the log recorded. The decision to fly is yours.</p></body></html>\n", t = safe(title), l = f.no_warnings().map_or_else(|| format!("<ul class=\"looks\">{looks}</ul>"), |(none, _)| format!("<p>{none}</p>")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::read_bytes;
    use crate::sample;

    #[test]
    fn a_flight_fits_on_a_page() {
        let f = |wrong| Flight::new(read_bytes(&sample::flight(6.5, 18., wrong), None).unwrap());
        let (a, b) = (f(false), f(true));
        let m = markdown("Flight <12>", &b, Some(("the one before", &a)));
        assert!(m.starts_with("# Flight <12>\n") && m.contains("## Problems, warnings and notes") && m.contains("## Parameters that differ from the one before"), "{m}");
        assert!(b.looks.iter().all(|l| m.contains(&l.title)));
        let h = html("Flight <12>", &b, None);
        assert!(h.contains("Flight &lt;12&gt;") && h.contains("<polyline") && !h.contains("NaN") && !h.contains("<12>"));
        assert!(h.len() < 200_000, "{}", h.len());
        assert!(h.contains("The decision to fly is yours."));
    }

    #[test]
    fn a_page_says_what_it_leaves_out() {
        use crate::log::{FlightLog, Message};
        let log = |n: usize| FlightLog { signals: [("a.b".to_string(), Series { t: vec![0., 9.], v: vec![1., 2.] })].into(), params: (0..n).map(|i| (format!("P_{i:03}"), i as f64)).collect(), messages: (0..80).map(|i| Message { t: f64::from(i) / 10., level: if i == 79 { 2 } else { 5 }, text: format!("line {i}.") }).collect(), ..FlightLog::default() };
        let (none, few, many) = (Flight::new(log(0)), Flight::new(log(1)), Flight::new(log(250)));
        for text in [markdown("x", &none, Some(("y", &none))), html("x", &many, Some(("y", &none)))] {
            assert!(text.contains("Not compared: at least one") && !text.contains("No differences"));
        }
        for text in [markdown("x", &many, Some(("y", &few))), html("x", &many, Some(("y", &few)))] {
            assert!(text.contains("And 49 more. Pilot shows all of them."), "{text}");
            assert!(text.contains("line 79.") && text.contains("And 20 more, none more severe") && !text.contains("line 75."));
        }
    }

    #[test]
    fn a_setting_changed_in_flight_is_a_difference() {
        use crate::log::{FlightLog, Setting};
        let log = |changed| FlightLog { signals: [("a.b".to_string(), Series { t: vec![0., 9.], v: vec![1., 2.] })].into(), params: [("P".to_string(), 1.)].into(), changed, ..FlightLog::default() };
        let (a, b) = (Flight::new(log(vec![])), Flight::new(log(vec![Setting { t: 1., name: "P".into(), from: 1., to: 2. }])));
        for text in [markdown("x", &b, Some(("y", &a))), html("x", &a, Some(("y", &b)))] {
            assert!(text.contains("was changed in flight") && !text.contains("No differences."), "{text}");
        }
    }

    #[test]
    fn a_page_has_blank_lines_to_sign() {
        let f = Flight::new(read_bytes(&sample::flight(6.5, 18., false), None).unwrap());
        let (m, h) = (markdown("x", &f, None), html("x", &f, None));
        assert!(m.contains("## Sign-off") && m.contains("Prepared by: ____") && m.contains("Reviewed by: ____") && m.contains("Result and decision: ____"), "{m}");
        assert!(h.contains("<h2>Sign-off</h2>") && h.contains("<th>Reviewed by</th><td></td><td></td><td></td>"), "{h}");
    }

    #[test]
    fn a_short_peak_is_not_lost() {
        let mut s = Series { t: (0..100_000).map(f64::from).collect(), v: vec![1.; 100_000] };
        s.v[51_234] = 9.;
        s.v[10] = f64::NAN;
        let c = curve("x", "m", &s, &[], &[], "");
        assert!(c.contains("1 to 9 m") && c.contains(",8.0 "), "{}", &c[..300]);
        assert!(curve("x", "m", &Series::default(), &[], &[], "").is_empty());
    }
}
