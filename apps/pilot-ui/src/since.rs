//! The second tab under a flight of the day: what is different since the last good flight. `pilot::since` has worked it out;
//! this only draws it, with the rows, sizes and colours of the page around it.

use gpui::{Div, FontWeight, SharedString, div, prelude::*, px};
use pilot::since::{Change, LimitRow, MOST, Since};
use quarter_kit::FollowsFocus;
use quarter_kit::{c, small_title};
use quarter_shell::theme::Theme;

const SMALL: f32 = quarter_kit::scale::LABEL;

fn line(t: &Theme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(SMALL)).text_color(c(t.ink_2)).child(text.into())
}

fn quiet(t: &Theme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(text.into())
}

/// One setting: its name, and both values.
fn change(t: &Theme, c_: &Change, ink: bool) -> Div {
    let cell = |w: f32| div().flex_none().w(px(w)).pr_3().truncate();
    div().flex().flex_none().items_center().min_h(px(24.)).text_size(px(SMALL))
        .text_color(c(if ink { t.ink } else { t.ink_2 }))
        .child(div().flex_1().min_w_0().pr_3().truncate().child(c_.name.clone()))
        .child(cell(130.).font_family(t.font_mono).child(c_.was_text()))
        .child(cell(130.).font_family(t.font_mono).child(c_.now_text()))
}

fn group(t: &Theme, title: &str, rows: &[Change], ink: bool, note: Option<&str>) -> Div {
    let shown = rows.iter().take(MOST).map(|r| change(t, r, ink));
    div().flex().flex_col().flex_none().gap_1().child(small_title(t, title.to_string()))
        .children(note.map(|n| quiet(t, n.to_string())))
        .children(shown)
        .when(rows.len() > MOST, |d| d.child(quiet(t, format!("And {} more. The report and the workbook list all of them.", rows.len() - MOST))))
}

fn limits(t: &Theme, title: &str, rows: &[&LimitRow]) -> Div {
    let cell = |w: f32| div().flex_none().w(px(w)).pr_3().truncate();
    let answer = |w: &str| match w {
        "PASS" => t.added_ink,
        "FAIL" => t.removed_ink,
        _ => t.changed_ink,
    };
    let of = |value: &str, word: &str| cell(150.).child(div().flex().gap_2().child(div().font_family(t.font_mono).child(value.to_string())).child(div().text_color(c(answer(word))).font_weight(FontWeight::MEDIUM).child(word.to_string())));
    let head = div().flex().flex_none().items_center().h(px(22.))
        .child(div().flex_1().min_w_0().child(small_title(t, title.to_string())))
        .child(cell(150.).child(small_title(t, "Good flight".to_string())))
        .child(cell(150.).child(small_title(t, "This flight".to_string())));
    div().flex().flex_col().flex_none().gap_1().child(head).children(rows.iter().map(|r| {
        div().flex().flex_none().items_center().min_h(px(24.)).text_size(px(SMALL))
            .child(div().flex_1().min_w_0().pr_3().truncate().child(r.limit.clone()))
            .child(of(&r.was, &r.was_answer))
            .child(of(&r.now, &r.now_answer))
    }))
}

/// The whole tab: the sentence, the limits that did not pass on both flights, the flights between, the logbook, firmware and hardware, the settings that
/// differ and then those that the vehicle writes itself, what changed during a flight, the limits that both passed, and what could
/// not be compared. `more` is what the page offers when there is no good flight: a look into an earlier folder.
pub fn page(t: &Theme, s: &Since, more: Option<Div>) -> quarter_kit::follow::Follow {
    let mut d = div().id("since").debug_selector(|| "since".into()).flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_4().py_2().gap_3()
        .child(div().text_size(px(SMALL)).font_weight(FontWeight::SEMIBOLD).child(s.sentence.clone()))
        .children(s.from.clone().map(|f| line(t, f)))
        .children(more)
        .children((!s.ordered_by.is_empty()).then(|| quiet(t, s.ordered_by.clone())));
    // What did not pass comes first. The limits that both flights passed stand at the end, so that they do not hide the rest.
    let (same, telling): (Vec<_>, Vec<_>) = s.limits.iter().partition(|r| r.was_answer == "PASS" && r.now_answer == "PASS");
    d = d.children((!telling.is_empty()).then(|| limits(t, "Limit", &telling)));
    if !s.between.is_empty() {
        d = d.child(div().flex().flex_col().flex_none().gap_1().child(small_title(t, "Flights between the two that did not pass everything".to_string())).children(s.between.iter().map(|l| line(t, l.clone()))));
    }
    if !s.work.is_empty() {
        d = d.child(div().flex().flex_col().flex_none().gap_1().child(small_title(t, "Logbook of the vehicle".to_string())).children(s.work.iter().map(|(day, what)| {
            div().flex().text_size(px(SMALL)).child(div().flex_none().w(px(110.)).font_family(t.font_mono).child(day.clone())).child(div().flex_1().min_w_0().child(what.clone()))
        })).children(s.work_note.clone().map(|n| quiet(t, n))));
    } else if let Some(n) = &s.work_note {
        d = d.child(quiet(t, n.clone()));
    }
    let pairs: Vec<(&str, &(String, String))> = [("Firmware", &s.firmware), ("Hardware", &s.hardware)].into_iter().filter_map(|(n, p)| p.as_ref().map(|p| (n, p))).collect();
    if !pairs.is_empty() {
        d = d.child(div().flex().flex_col().flex_none().gap_1().child(small_title(t, "Firmware and hardware, was and now".to_string())).children(pairs.into_iter().map(|(n, (was, now))| {
            div().flex().text_size(px(SMALL)).child(div().flex_none().w(px(90.)).child(n)).child(div().flex_none().w(px(230.)).pr_3().child(was.clone())).child(div().child(now.clone()))
        })));
    }
    if !s.settings.is_empty() {
        d = d.child(group(t, "Settings that differ", &s.settings, true, s.firmware_note.as_deref()));
    }
    if let Some(same) = &s.same {
        d = d.child(line(t, same.clone()));
    }
    if !s.calibrated.is_empty() {
        d = d.child(group(t, &format!("Sensor calibration that differs: {}", s.calibrated.len()), &s.calibrated, false, None));
    }
    if !s.only_in_one.is_empty() {
        d = d.child(group(t, &format!("Only in one log: {}", s.only_in_one.len()), &s.only_in_one, false, s.only_note.as_deref()));
    }
    if !s.counted.is_empty() {
        let note = s.counted.iter().any(|c| pilot::since::px4_writes(&c.name)).then_some("PX4 writes these itself.");
        d = d.child(group(t, "Written by the vehicle itself", &s.counted, false, note));
    }
    if let Some(n) = &s.counter {
        d = d.child(line(t, n.clone()));
    }
    if let Some(w) = &s.incomplete {
        d = d.child(div().text_size(px(SMALL)).text_color(c(t.changed_ink)).child(w.clone()));
    }
    if !s.changed_in_flight.is_empty() {
        d = d.child(div().flex().flex_col().flex_none().gap_1().child(small_title(t, "Settings that changed during a flight".to_string())).children(s.changed_in_flight.iter().map(|m| {
            quiet(t, format!("{}: {} {} to {} at {} s", m.flight, m.name, pilot::params::shown(m.from), pilot::params::shown(m.to), pilot::params::shown((m.at * 1e3).round() / 1e3)))
        })));
    }
    d = d.children((!same.is_empty()).then(|| limits(t, "Limits that both flights passed", &same)));
    let left_out = if s.not_compared.is_empty() { vec!["Nothing was set aside.".to_string()] } else { s.not_compared.clone() };
    d.child(div().flex().flex_col().flex_none().gap_1().child(small_title(t, "What could not be compared".to_string())).children(left_out.into_iter().map(|l| div().text_size(px(SMALL)).text_color(c(t.ink_2)).child(l))))
        .child(quiet(t, pilot::since::LAST_LINE.to_string()))
}
