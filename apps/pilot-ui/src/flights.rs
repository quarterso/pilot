//! The list of the flights of a day: one row for each, the worst first, with the filters above it. `pilot::day_rows` has worked
//! the rows out; this draws them, and moves through them with the keyboard.

use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Role, SharedString, Window, div, prelude::*, px, relative};
use pilot::day_out;
use pilot::day_rows::{Row, Show, State};
use quarter_kit::{c, icon, small_title};

use crate::day::{Flights, List, MOST};
use crate::state::Pilot;

/// The columns of a wide window behind the name of the flight: Start, Flight time, Result, Not checked.
const WIDE: [f32; 4] = [160., 100., 120., 90.];
/// So many limits that belong to no flight stand above the list. The others are under Checks.
const LOOSE: usize = 8;

impl Flights {
    /// The rows that the filter lets through, as many as the window shows.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &Row> {
        let show = self.show;
        self.rows.iter().filter(move |r| show.has(r)).take(MOST)
    }
}

impl Pilot {
    /// Whether the arrows and Enter are for the list of flights: it is in front, and no box has the keyboard.
    fn flights_in_front(&self) -> bool {
        !self.home && self.open.is_none() && self.day.as_ref().is_some_and(|k| k.list == List::Flights && k.day.is_some())
    }

    pub(crate) fn set_list(&mut self, list: List, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            k.list = list;
        }
        cx.notify();
    }

    pub(crate) fn set_show(&mut self, show: Show, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            k.show = show;
            k.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    /// Picks a flight, with the curve and the moment of the worst in it. One that was not read has no curve.
    pub(crate) fn pick_flight(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        let Some(go) = k.rows.iter().find(|r| r.file == file).map(|r| r.go) else { return };
        match go {
            Some((channel, at)) => self.pick_channel(file, channel, at, cx),
            None => {
                (k.row, k.picked, k.chosen) = (Some(file), None, true);
                self.refresh_since();
                cx.notify();
            }
        }
    }

    /// One row down or up from the flight `from`, or from the picked one.
    pub(crate) fn step_flight(&mut self, from: Option<usize>, down: bool, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let files: Vec<usize> = k.shown().map(|r| r.file).collect();
        let Some(last) = files.len().checked_sub(1) else { return };
        let to = match from.or(k.row).and_then(|f| files.iter().position(|x| *x == f)) {
            None => 0,
            Some(n) if down => (n + 1).min(last),
            Some(n) => n.saturating_sub(1),
        };
        k.scroll.scroll_to_item(to);
        self.pick_flight(files[to], cx);
    }

    /// Up, Down and Enter in the list of flights. True when the key was one of them. `on` is the row that has the keyboard.
    pub(crate) fn flight_key(&mut self, on: Option<usize>, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.flights_in_front() || e.keystroke.modifiers.modified() {
            return false;
        }
        match e.keystroke.key.as_str() {
            key @ ("up" | "down") => {
                // The keyboard goes with the picked row, so that Enter opens what is marked and not the row that Tab was on.
                window.focus(&self.focus, cx);
                self.step_flight(on, key == "down", cx);
            }
            // A row that has the keyboard answers Enter by itself, as every control does.
            "enter" if on.is_none() => self.open_from_day(cx),
            _ => return false,
        }
        true
    }

    /// Flights or Checks.
    pub(crate) fn list_switch(&self, k: &Flights, cx: &Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity().downgrade();
        quarter_kit::pieces::text_segments(&self.theme, "list", &["Flights", "Checks"], k.list as usize, self.at[5], 84., move |i, _, cx| _ = me.update(cx, |s, cx| s.set_list(if i == 0 { List::Flights } else { List::Checks }, cx)))
    }

    /// What stands above the rows and does not scroll: the filters with their numbers, limits that belong to no flight, and the
    /// names of the columns.
    pub(crate) fn flights_head(&self, k: &Flights, roomy: bool, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let cell = |w: f32| div().flex_none().w(px(w)).pr_3().truncate();
        let chips = Show::EACH.map(|show| {
            let n = k.rows.iter().filter(|r| show.has(r)).count();
            let id = SharedString::from(format!("show {}", show.name()));
            quarter_kit::pieces::chip(t, id, format!("{} {n}", show.name()), k.show == show)
                .debug_selector(move || format!("show {}", show.name()))
                .text_size(px(quarter_kit::scale::LABEL))
                .on_click(cx.listener(move |s, _, _, cx| s.set_show(show, cx)))
        });
        let names: Vec<(&'static str, f32)> = if roomy { ["Start", "Flight time", "Result", "Not checked"].into_iter().zip(WIDE).collect() } else { vec![("Result", WIDE[2])] };
        let loose = k.day.as_ref().map(pilot::day_rows::loose).unwrap_or_default();
        let more = loose.len().saturating_sub(LOOSE);
        let nothing = k.day.as_ref().filter(|_| k.written.bad.is_empty()).and_then(|d| match d.limits.all.is_empty() {
            true => Some("No limits yet, so no flight can pass or fail. Write one in the box at the left, such as Altitude max <= 120 m. What Pilot finds without limits is below."),
            // Trends without a rule are shown and have no answer.
            false => (d.verdicts.is_empty() && !k.reading()).then_some("No line in the box at the left has a limit, so no flight can pass or fail. Write one, such as Altitude max <= 120 m, or give a trend a rule, such as rises <= 0.5 m/s² per flight."),
        });
        div().flex().flex_col().flex_none()
            .children(nothing.map(|n| div().debug_selector(|| "nothing-to-pass".into()).px_4().pb_2().text_color(c(t.ink_2)).line_height(relative(1.45)).child(n)))
            .child(div().flex().flex_wrap().gap_1().px_4().pb_2().children(chips))
            .children(loose.into_iter().take(LOOSE).map(|l| div().px_4().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(l)))
            .when(more > 0, |d| d.child(div().debug_selector(|| "more-loose".into()).px_4().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).child(format!("And {more} more. Checks lists all of them."))))
            .child(div().flex().flex_none().items_center().h(px(28.)).px_4().child(div().flex_1().min_w_0().child(small_title(t, "Flight"))).children(names.into_iter().map(|(n, w)| cell(w).child(small_title(t, n)))))
    }

    /// The rows. The mark is green only for a flight that passed everything and has no problem.
    pub(crate) fn flight_rows(&self, k: &Flights, roomy: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = &self.theme;
        let cell = |w: f32| div().flex_none().w(px(w)).pr_3().truncate();
        let mut out: Vec<AnyElement> = k.shown().map(|r| {
            let (file, on) = (r.file, k.row == Some(r.file));
            let (ink, sign) = match r.state { State::Failed => (t.removed_ink, "x"), State::Problem | State::Open => (t.changed_ink, "alert"), State::Passed => (t.added_ink, "check") };
            let mut below = day_out::upper(&r.line);
            if !below.ends_with('.') {
                below.push('.');
            }
            if !roomy {
                let facts = [r.start.as_str(), r.air.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
                below = format!("{below} {facts}.");
            }
            let result = div().flex().flex_none().w(px(WIDE[2])).items_center().gap_2().child(icon(sign, 15., c(ink))).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c(ink)).child(r.word));
            quarter_kit::reach(t, div().id(SharedString::from(format!("flight {file}"))))
                .debug_selector(move || format!("flight {file}"))
                .role(Role::ListItem)
                .aria_label(SharedString::from(format!("{}. {}", r.name, r.says())))
                .aria_selected(on)
                .flex().flex_col().flex_none().items_start().justify_center().min_h(px(32.)).px_4().py_1().cursor_pointer()
                .when(on, |d| d.bg(crate::fill(t)))
                .when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover))))
                .child(div().flex().items_center().w_full().min_h(px(24.))
                    .child(div().flex_1().min_w_0().pr_3().truncate().child(day_out::both_ends(&r.name)))
                    .when(roomy, |d| d.child(cell(WIDE[0]).text_color(c(t.ink_2)).child(r.start.clone())).child(cell(WIDE[1]).text_color(c(t.ink_2)).child(r.air.clone())))
                    .child(result)
                    .when(roomy, |d| d.child(cell(WIDE[3]).text_color(c(t.ink_2)).child(r.open_text()))))
                .child(div().w_full().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(below))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| if s.flight_key(Some(file), e, w, cx) { cx.stop_propagation() }))
                .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                    s.pick_flight(file, cx);
                    if e.is_keyboard() || e.click_count() == 2 {
                        s.open_from_day(cx);
                    } else {
                        // From here the arrows go on, also when a box had the keyboard before.
                        w.focus(&s.focus, cx);
                    }
                }))
                .into_any_element()
        }).collect();
        if out.is_empty() && !k.reading() {
            out.push(div().px_4().py_2().text_color(c(t.ink_2)).child(k.show.none()).into_any_element());
        }
        let all = k.rows.iter().filter(|r| k.show.has(r)).count();
        if all > MOST {
            out.push(div().px_4().py_2().text_color(c(t.ink_2)).child(format!("And {} more. The report and the workbook have all of them.", all - MOST)).into_any_element());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;

    fn place(name: &str) -> PathBuf {
        let place = std::env::temp_dir().join(format!("pilot-flights-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        place
    }

    fn opened<'a>(cx: &'a mut TestAppContext, folder: PathBuf) -> (Entity<Pilot>, &'a mut VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        s.update(cx, |s, cx| s.open_day(folder, cx));
        cx.run_until_parked();
        (s, cx)
    }

    /// The flight whose row is marked, by its name.
    fn marked(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> String {
        s.read_with(cx, |s, _| {
            let k = s.day.as_ref().unwrap();
            k.day.as_ref().unwrap().files[k.row.unwrap()].name.clone()
        })
    }

    #[gpui::test]
    fn flights_are_in_front_and_each_filter_counts_its_rows(cx: &mut TestAppContext) {
        let place = place("filters");
        let folder = pilot::examples::test_day(&place).unwrap();
        let (s, cx) = opened(cx, folder);
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().list), List::Flights);
        assert_eq!(marked(&s, cx), "example-flight-3.ulg", "the failed flight is the first, and its curve is shown");
        for (show, n) in [(Show::All, 3usize), (Show::Failed, 1), (Show::Problems, 0), (Show::NotChecked, 0), (Show::Passed, 2)] {
            s.update(cx, |s, cx| s.set_show(show, cx));
            cx.run_until_parked();
            assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().shown().count()), n, "{show:?}");
        }
        // Only the passed flights are listed now. The switch still leads to the checks and back.
        assert!(cx.debug_bounds("flight 0").is_some() && cx.debug_bounds("flight 2").is_none());
        s.update(cx, |s, cx| s.set_list(List::Checks, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("flight 0").is_none());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Down, Up and Enter, and the way back.
    #[gpui::test]
    fn the_arrows_move_through_the_flights_and_enter_opens_one_at_its_worst_moment(cx: &mut TestAppContext) {
        let place = place("keys");
        let folder = pilot::examples::test_day(&place).unwrap();
        let (s, cx) = opened(cx, folder);
        cx.simulate_keystrokes("down");
        assert_eq!(marked(&s, cx), "example-flight-1.ulg");
        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("down");
        assert_eq!(marked(&s, cx), "example-flight-2.ulg", "the last row is the end");
        cx.simulate_keystrokes("up");
        cx.simulate_keystrokes("up");
        assert_eq!(marked(&s, cx), "example-flight-3.ulg");
        let worst = s.read_with(cx, |s, _| s.day.as_ref().unwrap().rows[0].go.unwrap().1.expect("the failed check has a moment"));
        assert_eq!(s.read_with(cx, |s, cx| s.chart.read(cx).cursors.first().copied()), Some(worst), "the curve goes along");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, cx| (s.open.as_ref().map(|o| o.title.clone()), s.chart.read(cx).cursors.first().copied())), (Some("example-flight-3.ulg".to_string()), Some(worst)));
        s.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.open.is_none()));
        assert_eq!(marked(&s, cx), "example-flight-3.ulg", "back at the same row");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// A log that cannot be read has a row. The arrows go through it, and Enter says why it does not open.
    #[gpui::test]
    fn a_log_that_was_not_read_is_a_row_that_says_why(cx: &mut TestAppContext) {
        let place = place("refused");
        std::fs::write(place.join("1.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(place.join("2.ulg"), "").unwrap();
        std::fs::write(place.join("limits.txt"), "Altitude max <= 30 m\n").unwrap();
        let (s, cx) = opened(cx, place.clone());
        // Not read stands before PASS, and the curve is that of the flight that has one.
        assert_eq!(s.read_with(cx, |s, _| s.day.as_ref().unwrap().rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>()), ["2.ulg", "1.ulg"]);
        assert_eq!(marked(&s, cx), "1.ulg");
        cx.simulate_keystrokes("up");
        assert_eq!(marked(&s, cx), "2.ulg");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.open.is_none() && s.notice.as_ref().is_some_and(|n| n.0 == "2.ulg cannot be opened: it is empty.")));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Eight limits for logs that are not here stand above the list, and the number of the others is said.
    #[gpui::test]
    fn limits_that_belong_to_no_flight_are_counted_when_they_are_too_many(cx: &mut TestAppContext) {
        let place = place("loose");
        std::fs::write(place.join("1.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        let of = |n: usize| (0..n).map(|i| format!("9{i}.ulg: Altitude max <= 20 m\n")).collect::<String>();
        std::fs::write(place.join("limits.txt"), of(LOOSE)).unwrap();
        let (s, cx) = opened(cx, place.clone());
        assert!(cx.debug_bounds("more-loose").is_none());
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set(&of(LOOSE + 2), cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("more-loose").is_some());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// A trend without a rule has no answer. The header had a green mark for it, and nothing said that a limit is missing.
    #[gpui::test]
    fn a_trend_without_a_rule_is_no_pass(cx: &mut TestAppContext) {
        let place = place("trend");
        std::fs::write(place.join("1.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(place.join("limits.txt"), "Trend: Altitude max\n").unwrap();
        let (s, cx) = opened(cx, place.clone());
        let said = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| {
            let k = s.day.as_ref().unwrap();
            let d = k.day.as_ref().unwrap();
            (d.limits.all.len(), d.verdicts.len(), k.mark(d))
        });
        assert_eq!(said(&s, cx), (1, 0, ""));
        assert!(cx.debug_bounds("nothing-to-pass").is_some());
        // One limit that the flight keeps, and the mark is there.
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Trend: Altitude max\nAltitude max <= 30 m\n", cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        assert_eq!(said(&s, cx), (2, 1, "check"));
        assert!(cx.debug_bounds("nothing-to-pass").is_none());
        let _ = std::fs::remove_dir_all(&place);
    }

    /// Every limit passes, and the flight had a failsafe. A click marks its row, a double click opens it.
    #[gpui::test]
    fn a_failsafe_that_no_limit_covers_is_listed_as_a_problem(cx: &mut TestAppContext) {
        let place = place("problem");
        std::fs::write(place.join("1.ulg"), pilot::sample::flight(6.5, 18., false)).unwrap();
        std::fs::write(place.join("2.ulg"), pilot::sample::flight(6.5, 18., true)).unwrap();
        std::fs::write(place.join("limits.txt"), "Altitude max <= 30 m\n").unwrap();
        let (s, cx) = opened(cx, place.clone());
        assert_eq!(marked(&s, cx), "2.ulg");
        let states: Vec<State> = s.read_with(cx, |s, _| s.day.as_ref().unwrap().rows.iter().map(|r| r.state).collect());
        assert_eq!(states, [State::Problem, State::Passed]);
        let at = cx.debug_bounds("flight 0").expect("the row of 1.ulg is drawn");
        cx.simulate_click(at.center(), gpui::Modifiers::none());
        assert_eq!(marked(&s, cx), "1.ulg");
        let _ = std::fs::remove_dir_all(&place);
    }
}
