//! How Pilot's window looks: the flight in a line of facts, its modes and curves, and beside them what to look at.

use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, Context, Div, FontWeight, Render, Role, SharedString, Stateful, Window, canvas, div, fill, font, point, prelude::*, px, relative, size, uniform_list};
use pilot::examples;
use pilot::flight::{Flight, Grade, clock, compared, short};
use quarter_kit::FollowsFocus;
use quarter_kit::chart::{Chart, INKS};
use quarter_kit::{Kind, appear, busy, button, c, control, icon, icon_button, key_text, scrollbar, small_title};
use quarter_shell::theme::Theme;

use crate::state::{Pilot, Row, Side};

/// The tabs of the side panel, in one strip, and the width of each. The panel is 320 wide with 24 on each side, and the strip
/// has 3 around it: the widths are 266 of the 272 there are, each as wide as its word needs in the note type.
pub(crate) const SIDE_TABS: [&str; 8] = ["Finds", "Event", "Param", "Step", "Shake", "GPS", "Track", "Sensors"];
pub(crate) const SIDE_TAB_WIDTHS: [f32; 8] = [31., 33., 36., 27., 36., 25., 32., 46.];

/// The most events the list draws.
const EVENTS_SHOWN: usize = 2000;

/// The colours of the modes: calm ones, since most modes are nothing to worry about.
fn mode_ink(name: &str) -> &'static str {
    use quarter_kit::palette::SERIES;
    match name {
        "Return" | "RTL" | "SmartRTL" | "Descend" | "Termination" | "Auto RTL" => SERIES[1],
        "Mission" | "Auto" | "Offboard" | "Guided" => SERIES[3],
        "Boost" | "Takeoff" | "Land" | "VTOL takeoff" | "Precision land" => SERIES[4],
        "Drogue" | "Main" | "Position" | "Loiter" | "PosHold" | "Hold" | "Orbit" => SERIES[2],
        _ => SERIES[0],
    }
}

fn grade(t: &Theme, g: Grade) -> (&'static str, &'static str, &'static str) {
    match g {
        Grade::Bad => ("circle-x", t.removed_edge, t.removed_bg),
        Grade::Watch => ("alert", t.changed_edge, t.changed_bg),
        Grade::Note => ("info", t.action, quarter_kit::tokens::colour(t, "fill")),
    }
}

impl Pilot {
    fn tip(&self, text: &str, id: &str, cx: &Context<Self>) -> String {
        match key_text(&self.key_of(id, cx)) {
            k if k.is_empty() => text.into(),
            k => format!("{text}   {k}"),
        }
    }

    /// The start of the bar on every page: the mark, the name of what is open and the menus, as in every app, and the way back.
    fn head(&self, title: impl Into<SharedString>, dirty: bool, back: &'static str, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        div().flex().flex_none().min_w_0().items_center().gap_1()
            .child(quarter_kit::titlebar::lead(t, "pilot", title, self.menu.clone()))
            .when(dirty, |d| d.child(div().size(px(7.)).rounded_full().bg(c(t.action))))
            // Start is on the rail. Only a flight opened from a folder has a way back of its own, to that folder.
            .when(back != "Start page", |d| d.child(control(icon_button(t, "home", "arrow-left", back, false, cx.listener(|s, _, _, cx| s.back(cx))), cx)))
    }

    /// The way back: to the day that a flight was opened from, else to the start page.
    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        if self.day.is_some() && self.open.is_some() {
            if !self.may_leave_note_then(cx, |s, cx| s.back(cx)) {
                return;
            }
            self.page_changes();
            (self.open, self.other) = (None, None);
            return self.show_channel(cx);
        }
        self.go_home(cx);
    }

    fn bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme.clone();
        quarter_kit::menu::keep(&self.menu, &t, quarter_kit::menu::menus(crate::state::COMMANDS.iter().filter(|(id, _, _)| crate::state::report_offered(id, self.home, self.open.is_some(), self.day.is_some())).map(|(id, title, _)| (*id, *title, self.key_of(id, cx)))), cx);
        // Settings is at the foot of the rail, on every screen: once.
        let end = div();
        if let Some(d) = self.rocket.as_ref().filter(|_| !self.home) {
            return div().flex().flex_1().min_w_0().items_center().gap_1()
                .child(self.head(d.rocket.name.clone(), d.dirty, "Start page", cx))
                .child(div().flex_1())
                .children(self.rocket_tools(d, cx).into_iter().map(|x| control(div().child(x), cx)))
                .child(end)
                .child(div().w(px(6.)))
                .into_any_element();
        }
        if let Some(d) = self.plane.as_ref().filter(|_| !self.home) {
            return div().flex().flex_1().min_w_0().items_center().gap_1()
                .child(self.head(d.plane.name.clone(), d.dirty, "Start page", cx))
                .child(div().flex_1())
                .children(self.plane_tools(d, cx).into_iter().map(|x| control(div().child(x), cx)))
                .child(end)
                .child(div().w(px(6.)))
                .into_any_element();
        }
        // A list, a book and a part need only their name and the way back.
        let plain = self.check.as_ref().map(|d| d.title.clone()).or_else(|| self.book.as_ref().map(|d| d.title.clone())).or_else(|| self.part.as_ref().map(|d| d.0.clone()));
        if let Some(title) = plain.filter(|_| !self.home) {
            return div().flex().flex_1().min_w_0().items_center().gap_1()
                .child(self.head(title, false, "Start page", cx))
                .child(div().flex_1())
                .child(end)
                .child(div().w(px(6.)))
                .into_any_element();
        }
        if let Some(d) = self.day.as_ref().filter(|_| !self.home && self.open.is_none()) {
            return div().flex().flex_1().min_w_0().items_center().gap_1()
                .child(self.head(d.title(), false, "Start page", cx))
                .child(div().flex_1())
                .when(self.slow, |d| d.child(busy(&t, "pilot", self.ticket, cx)))
                .child(control(icon_button(&t, "file.day", "folder-open", self.tip("Check a different folder", "file.day", cx), false, cx.listener(|s, _, w, cx| s.command("file.day", w, cx))), cx))
                .child(end)
                .child(div().w(px(6.)))
                .into_any_element();
        }
        let Some(o) = self.open.as_ref().filter(|_| !self.home) else {
            return div().flex().flex_1().items_center().pr(px(6.)).child(quarter_kit::titlebar::lead(&t, "pilot", "Pilot", self.menu.clone())).child(div().flex_1()).child(end).into_any_element();
        };
        div().flex().flex_1().min_w_0().items_center().gap_1()
            .child(self.head(o.title.clone(), false, if self.day.is_some() { "Back to the folder results" } else { "Start page" }, cx))
            .when_some(self.day.as_ref(), |d, k| d.child(div().flex_none().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("from {}", k.title()))))
            .when_some(self.other.as_ref().map(|(x, _)| self.fresh.chip(&x.title)), |d, words| {
                d.child(div().flex().flex_none().items_center().gap_1p5().h(px(26.)).pl_2p5().pr_1().rounded_full().bg(crate::fill(&t)).text_color(c(t.ink)).text_size(px(quarter_kit::scale::LABEL)).child(words).child(control(icon_button(&t, "forget", "x", "Stop comparing", false, cx.listener(|s, _, _, cx| s.forget_other(cx))), cx)))
            })
            .child(div().flex_1())
            .when(self.slow, |d| d.child(busy(&t, "pilot", self.ticket, cx)))
            .when_some(self.before.clone().filter(|_| self.other.is_none()), |d, f| {
                let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                d.child(control(button(&t, "before", format!("Compare with {name}"), Some("columns-2"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.hold_against(f.clone(), cx))), cx))
            })
            .when(self.before.is_none() && self.other.is_none(), |d| d.child(control(button(&t, "compare", "Compare flight…", Some("columns-2"), Kind::Quiet, cx.listener(|s, _, _, cx| s.ask_open(true, cx))), cx)))
            .child(control(button(&t, "replay", "Replay in 3D", Some("box"), Kind::Quiet, cx.listener(|s, _, _, cx| s.replay_3d(cx))), cx))
            .child(control(button(&t, "report", "Save report…", Some("file-text"), Kind::Quiet, cx.listener(|s, _, _, cx| s.report(cx))), cx))
            .child(control(icon_button(&t, "view.fit", "maximize", self.tip("Show whole flight", "view.fit", cx), false, cx.listener(|s, _, w, cx| s.command("view.fit", w, cx))), cx))
            .child(end)
            .child(div().w(px(6.)))
            .into_any_element()
    }

    fn facts(&self, f: &Flight) -> Div {
        let t = &self.theme;
        let other = |name: &str| self.against().and_then(|(x, _)| x.flight.facts.iter().find(|f| f.name == name)).map(|f| f.value.clone());
        let was = if self.against().is_some_and(|(x, _)| pilot::launch::is_simulation(&x.flight.log)) { "simulated" } else { "other flight" };
        // One soft card, the facts in equal columns: four across, fewer when the facts are few.
        if f.facts.is_empty() {
            return div();
        }
        let cols = f.facts.len().clamp(1, 4);
        let cells: Vec<Div> = f.facts.iter().map(|x| {
            div().flex().flex_col().flex_1().min_w_0()
                .child(div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(x.name))
                .child(div().font_weight(FontWeight::MEDIUM).child(x.value.clone()))
                .children(other(x.name).filter(|o| *o != x.value).map(|o| div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(format!("{was} {o}"))))
        }).collect();
        let mut rows: Vec<Div> = vec![];
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            let mut row: Vec<Div> = cells.by_ref().take(cols).collect();
            while row.len() < cols {
                row.push(div().flex_1().min_w_0());
            }
            rows.push(div().flex().items_start().gap(px(quarter_kit::scale::S5)).children(row));
        }
        div().flex().flex_none().flex_col().gap(px(quarter_kit::scale::S3)).mx(px(quarter_kit::scale::S3)).mt(px(quarter_kit::scale::S2)).p(px(quarter_kit::scale::S4)).rounded(px(quarter_kit::tokens::tokens().radius_card)).bg(crate::fill(t)).children(rows)
    }

    /// Where a person's notes stand on the axis of the curves.
    pub(crate) fn note_marks(&self) -> Vec<f64> {
        self.notes.iter().map(|n| n.t).collect()
    }

    /// The box for a note at the cursor, and the notes of this flight. A note goes to its moment on the curves.
    fn note_list(&self, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let hover = c(t.surface_hover);
        div().flex().flex_none().flex_col().gap_1()
            .child(div().h(px(32.)).px_3().flex().flex_none().items_center().gap_1p5().rounded_full().bg(crate::fill(t)).child(icon("message-square", 13., c(t.ink_3))).child(self.note.clone()))
            .children(self.notes.iter().enumerate().map(|(i, n)| {
                let at = n.t;
                quarter_kit::reach(t, div().id(("note", i))).role(Role::Button).aria_label(SharedString::from(n.text.clone())).flex().flex_none().items_center().gap_2().px_3().py_1().rounded(px(14.)).cursor_pointer().hover(move |h| h.bg(hover))
                    .child(div().flex_1().min_w_0().text_size(px(quarter_kit::scale::LABEL)).line_height(relative(1.4)).child(n.text.clone()))
                    .child(div().flex_none().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(clock(at)))
                    .on_click(cx.listener(move |s, _, _, cx| s.go_to(Some(at), &[], cx)))
            }))
    }

    /// The modes above the curves, on the same axis, with a mark where the vehicle complained.
    fn modes(&self, f: &Flight, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme.clone();
        let (a, b) = self.chart.read(cx).range();
        let (left, right) = Chart::EDGES;
        let spans: Vec<(f64, f64, SharedString, &'static str)> = f.modes.iter().map(|m| (m.from, m.to, m.name.clone().into(), mode_ink(&m.name))).collect();
        let mut marks: Vec<(f64, &'static str)> = f.looks.iter().filter_map(|l| Some((l.at?, grade(&t, l.grade).1))).collect();
        marks.extend(self.note_marks().into_iter().map(|at| (at, t.action)));
        canvas(|_, _, _| (), move |r, (), w, cx| {
            let wide = f64::from(f32::from(r.size.width) - left - right);
            let x = |v: f64| r.left() + px(left + (((v - a) / (b - a)).clamp(0., 1.) * wide) as f32);
            for (from, to, name, ink) in &spans {
                let (x0, x1) = (x(*from), x(*to));
                if x1 - x0 < px(1.) {
                    continue;
                }
                w.paint_quad(fill(gpui::Bounds::from_corners(point(x0, r.top() + px(6.)), point(x1 - px(1.), r.top() + px(26.))), c(ink).opacity(0.16)).corner_radii(px(4.)));
                // The band carries the mode's colour; its name is in the theme's ink, readable on a dark band as on a light one.
                let run = gpui::TextRun { len: name.len(), font: font(t.font_ui), color: c(t.ink_2), background_color: None, underline: None, strikethrough: None };
                let l = w.text_system().shape_line(name.clone(), px(11.), &[run], None);
                if l.width + px(8.) < x1 - x0 {
                    l.paint(point(x0 + px(5.), r.top() + px(8.)), px(16.), gpui::TextAlign::Left, None, w, cx).ok();
                }
            }
            for (at, ink) in &marks {
                if *at >= a && *at <= b {
                    w.paint_quad(fill(gpui::Bounds::new(point(x(*at) - px(3.), r.top() + px(29.)), size(px(6.), px(6.))), c(ink)).corner_radii(px(3.)));
                }
            }
        })
        .w_full()
        .h(px(38.))
        .flex_none()
    }

    fn left(&self, f: &Flight, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        quarter_kit::dock::region(t).flex().flex_col().flex_none().w(px(246.)).min_h_0()
            .child(div().px_4().pt_4().pb_2().text_size(px(quarter_kit::scale::HEAD)).font_weight(FontWeight::SEMIBOLD).child("Views"))
            .child(div().id("views").flex().flex_col().flex_none().max_h(px(300.)).overflow_y_scroll().follows_focus().px_1p5().children(f.views.iter().map(|v| {
                let (on, name) = (self.view == Some(v.name), v.name);
                quarter_kit::reach(t, div().id(name)).role(Role::Button).aria_label(name).aria_selected(on).flex().items_center().gap_2().h(px(32.)).px_3().rounded_full().cursor_pointer().when(on, |d| d.bg(crate::fill(t)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.hover(|h| h.bg(c(t.surface_hover))))
                    .child(icon("chart-line", 14., c(if on { t.ink } else { t.ink_3 })))
                    .child(name)
                    .on_click(cx.listener(move |s, _, _, cx| s.show_view(name, cx)))
            })))
            .child(div().px_3().pt_3().pb_1p5().child(small_title(t, format!("All signals ({})", f.log.signals.len()))))
            .child(div().mx_3().mb_2().h(px(32.)).px_3().flex().flex_none().items_center().gap_1p5().rounded_full().bg(crate::fill(t)).child(icon("search", 13., c(t.ink_3))).child(self.find.clone()))
            .child(div().mx_3().mb_2().h(px(32.)).px_3().flex().flex_none().items_center().gap_1p5().rounded_full().bg(crate::fill(&t)).child(icon("plus", 13., c(t.ink_3))).child(self.formula.clone()))
            .child(
                div().relative().flex().flex_1().min_h_0().px_1p5().pb_1()
                    .child(uniform_list("signals", self.rows.len(), cx.processor(|s, range: Range<usize>, _, cx| range.filter_map(|i| Some(s.row(i, s.rows.get(i)?, cx))).collect())).track_scroll(&self.scroll).flex_1().min_h_0())
                    .child(scrollbar(t, &self.bar, self.scroll.0.borrow().base_handle.clone())),
            )
    }

    fn row(&self, i: usize, r: &Row, cx: &Context<Self>) -> Stateful<Div> {
        let t = &self.theme;
        let base = quarter_kit::reach(t, div().id(("row", i))).flex().items_center().gap_1p5().h(px(28.)).px_2p5().rounded_full().cursor_pointer().hover(|h| h.bg(c(t.surface_hover)));
        match r {
            Row::Topic(name, n) => {
                let (open, name) = (self.unfolded.contains(name), name.clone());
                base.role(Role::TreeItem).aria_label(SharedString::from(name.clone()))
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., c(t.ink_3)))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(div().flex_none().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(n.to_string()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.unfolded.remove(&name) {
                            s.unfolded.insert(name.clone());
                        }
                        s.list(cx);
                        cx.notify();
                    }))
            }
            Row::Signal { whole, field } => {
                let at = self.picked.iter().position(|p| p.signal == *whole);
                let whole = whole.clone();
                base.pl(px(20.)).role(Role::CheckBox).aria_label(SharedString::from(whole.clone())).aria_selected(at.is_some())
                    .child(div().flex_none().size(px(9.)).rounded_sm().when_some(at, |d, n| d.bg(c(INKS[n % INKS.len()]))))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(quarter_kit::scale::LABEL)).text_color(c(if at.is_some() { t.ink } else { t.ink_2 })).child(field.clone()))
                    .on_click(cx.listener(move |s, _, _, cx| s.toggle(&whole, cx)))
            }
        }
    }

    fn right(&self, f: &Flight, cx: &Context<Self>) -> AnyElement {
        let t = &self.theme;
        // Without parameters on one side nothing is compared, and nothing is counted as different.
        let (differ, counted) = match (&self.held, self.against()) {
            // What differs from a file that is not there any more says nothing.
            (Some(_), _) if self.fresh.held.why.is_some() => (Some(vec![]), false),
            (Some(h), _) if !f.log.params.is_empty() => (Some(h.differ.clone()), true),
            (None, Some((x, _))) => match compared(&x.flight.log, &f.log) {
                Some(d) => (Some(d), true),
                None => (Some(vec![]), false),
            },
            (Some(_), _) => (Some(vec![]), false),
            (None, None) => (None, false),
        };
        let body = match self.side {
            Side::Looks => self.looks(f, cx).into_any_element(),
            Side::Events => self.events(f, cx).into_any_element(),
            Side::Settings => self.settings_list(f, differ.as_deref(), cx).into_any_element(),
            Side::Steps => self.steps_list(cx).into_any_element(),
            Side::Vibes => self.vibes_list(cx).into_any_element(),
            Side::Gps => self.gps_list(cx).into_any_element(),
            Side::Track => self.track_list(cx).into_any_element(),
            Side::Sensors => self.sensors_list(cx).into_any_element(),
        };
        // A report that takes long says so under the tab, with Stop.
        let body = match self.saving.as_ref().and_then(|j| j.line(t, "pilot", "stop-saving", cx, cx.listener(|s, _, _, cx| s.stop_saving(cx)))) {
            Some(line) => div().flex().flex_col().flex_1().min_h_0().child(body).child(line.px_3().pb_2()).into_any_element(),
            None => body,
        };
        let (title, at) = match self.side {
            Side::Looks if self.fresh.log.why.is_some() => ("Findings".to_string(), 0),
            Side::Looks => (format!("Findings ({})", f.looks.len()), 0),
            Side::Events => (format!("Events ({})", f.events.len()), 1),
            Side::Settings => (match &differ { Some(d) if counted => format!("Parameters ({} differ)", d.len()), _ => format!("Parameters ({})", f.log.params.len()) }, 2),
            Side::Steps => ("Step response".to_string(), 3),
            Side::Vibes => ("Vibration".to_string(), 4),
            Side::Gps => ("GPS quality".to_string(), 5),
            Side::Track => ("Attitude tracking".to_string(), 6),
            Side::Sensors => ("Sensor health".to_string(), 7),
        };
        let me = cx.entity().downgrade();
        let track = quarter_kit::pieces::text_segments_sized(t, "side-track", &SIDE_TABS, &SIDE_TAB_WIDTHS, quarter_kit::scale::NOTE, at, self.at[0].min(7.), move |i, _, cx| {
            _ = me.update(cx, |s, cx| {
                s.side = [Side::Looks, Side::Events, Side::Settings, Side::Steps, Side::Vibes, Side::Gps, Side::Track, Side::Sensors][i];
                if s.side == Side::Steps && s.steps.is_none() {
                    s.load_steps(cx);
                }
                if s.side == Side::Vibes && s.vibes.is_none() {
                    s.load_vibes(cx);
                }
                if s.side == Side::Gps && s.gps.is_none() {
                    s.load_gps(cx);
                }
                if s.side == Side::Track && s.track.is_none() {
                    s.load_track(cx);
                }
                if s.side == Side::Sensors && s.sensors.is_none() {
                    s.load_sensors(cx);
                }
                cx.notify();
            })
        });
        quarter_kit::pieces::side_panel(t, "side", title, track, body)
    }

    /// The numbers of a launch beside those of the simulation or the flight that it is held against.
    fn beside(&self, f: &Flight) -> Option<Div> {
        use pilot::launch::{ascent, beside, is_simulation};
        let t = &self.theme;
        let (x, _) = self.against()?;
        // Of a table that may be no rocket flight there is no apogee to compare.
        if f.unclear || x.flight.unclear {
            return None;
        }
        let rows = beside(&ascent(&f.log)?, &ascent(&x.flight.log)?);
        let cell = |s: String| div().flex_none().w(px(66.)).flex().justify_end().font_family(t.font_mono).text_size(px(quarter_kit::scale::LABEL)).child(s);
        let n = |v: Option<f64>| v.map_or("?".into(), |v| if v.abs() >= 100. { format!("{v:.0}") } else { format!("{v:.1}") });
        Some(div().flex().flex_col().flex_none().p_2p5().rounded(px(14.))
            .child(div().flex().pb_1().text_color(c(t.ink_3)).child(div().flex_1().child(small_title(t, "Comparison"))).child(cell("flight".into())).child(cell(if is_simulation(&x.flight.log) { "simul." } else { "other" }.into())).child(cell("diff.".into())))
            .children(rows.into_iter().map(|r| {
                div().flex().items_center().min_h(px(22.)).child(div().flex_1().min_w_0().text_size(px(quarter_kit::scale::LABEL)).child(format!("{}, {}", r.name, r.unit))).child(cell(n(r.flown))).child(cell(n(r.other))).child(cell(r.off().map_or(String::new(), |o| format!("{o:+.0} %"))))
            }))
            .children(x.flight.log.messages.iter().filter(|m| m.level == 5).map(|m| div().pt_1().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).line_height(relative(1.4)).child(m.text.clone()))))
    }

    /// Above a flight whose file, or the one it is compared with, is not the one that was read.
    fn old_lines(&self) -> Vec<Div> {
        let t = &self.theme;
        self.fresh.says(self.other.is_some()).into_iter().map(|w| {
            div().flex().flex_none().items_center().gap_2().mx(px(quarter_kit::scale::S3)).mt(px(quarter_kit::scale::S2)).p_3().rounded(px(14.)).bg(c(t.changed_bg)).text_color(c(t.changed_ink))
                .debug_selector(|| "file-moved".into())
                .child(icon("alert", 18., c(t.changed_ink))).child(div().flex_1().min_w_0().child(w))
        }).collect()
    }

    fn looks(&self, f: &Flight, cx: &Context<Self>) -> quarter_kit::follow::Follow {
        let t = &self.theme;
        let rocket = f.log.stack == pilot::altimeter::STACK;
        // The findings and the numbers beside another flight are of a file that is not there any more. The notes stay.
        let old = self.fresh.log.why.is_some();
        div().id("looks-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px(px(24.)).py_2().gap_1()
            .when(rocket, |d| d.child(div().flex().flex_none().items_start().gap_2().p_2p5().rounded(px(14.)).bg(crate::fill(&t)).child(div().pt(px(1.)).child(icon("info", 16., c(t.ink_2)))).child(div().flex_1().min_w_0().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(pilot::launch::CAUTION))))
            .children(self.beside(f).filter(|_| !old))
            .when(self.open.as_ref().is_some_and(|o| o.path.is_some()), |d| d.child(self.note_list(cx)))
            .children(self.way_to_limits(cx))
            .when(old, |d| d.child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child("Not checked. The findings come back when the log is read again.")))
            .when_some(f.no_warnings().filter(|_| !old), |d, (text, open)| {
                let (ink, bg, sign) = if open { (t.changed_ink, t.changed_bg, "alert") } else { (t.ink_2, quarter_kit::tokens::colour(t, "fill"), "info") };
                d.child(div().flex().items_center().gap_2().p_3().rounded(px(14.)).bg(c(bg)).text_color(c(ink)).child(icon(sign, 18., c(ink))).child(div().flex_1().min_w_0().child(text)))
            })
            .children(f.looks.iter().enumerate().filter(|_| !old).map(|(i, l)| {
                let (name, ink, bg) = grade(t, l.grade);
                let (at, signals) = (l.at, l.signals.clone());
                let hover = c(t.surface_hover);
                quarter_kit::reach(t, div().id(("look", i))).role(Role::Button).aria_label(SharedString::from(l.title.clone())).flex().flex_none().items_start().gap(px(quarter_kit::scale::S3)).p(px(12.)).mx(px(-12.)).rounded(px(14.)).cursor_pointer().hover(move |h| h.bg(hover))
                    .child(div().flex().flex_none().items_center().justify_center().size(px(36.)).rounded_full().bg(c(bg)).child(icon(name, 18., c(ink))))
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().gap_0p5()
                            .child(div().font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(l.title.clone()))
                            .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(l.detail.clone()))
                            .when_some(l.at, |d, at| d.child(div().pt_0p5().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child(format!("at {}", clock(at))))),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.go_to(at, &signals, cx)))
            }))
            .when(!old && f.not_checked.iter().any(|n| n != pilot::launch::CAUTION), |d| d.child(div().pt_2().px_1().child(small_title(t, "Not checked"))).children(f.not_checked.iter().filter(|n| *n != pilot::launch::CAUTION).map(|n| div().px_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(n.clone()))))
    }

    /// The way from one log to its limits, which are written for a folder of logs. None for a flight that came from such a folder.
    fn way_to_limits(&self, cx: &Context<Self>) -> Option<Div> {
        let t = &self.theme;
        let log = self.open.as_ref().filter(|_| self.day.is_none())?.path.as_deref().filter(|p| pilot::day::is_log(p))?;
        let folder = log.parent().filter(|p| !p.as_os_str().is_empty())?.to_path_buf();
        Some(div().flex().flex_col().flex_none().gap_1().py_2()
            .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child("To check a limit, such as Altitude max <= 120 m, open the folder of this log and write it there. Pilot reads every log in that folder."))
            .child(div().debug_selector(|| "way-to-limits".into()).child(button(t, "way-to-limits", "Check folder of this log", Some("folder-open"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.open_day(folder.clone(), cx))))))
    }

    /// The vehicle's messages as the kit's timeline: a head for the mode that the vehicle was in, then each message as a dot in
    /// the colour of its weight, a title, and the time in the flight at the right. The head stands where the day head stands in
    /// other apps; a log has no date for a message, only a time in the flight. A message goes to its time on the chart.
    fn events(&self, f: &Flight, cx: &Context<Self>) -> quarter_kit::follow::Follow {
        use quarter_kit::pieces::{Event, timeline};
        let t = &self.theme;
        let me = cx.entity().downgrade();
        let mode_of = |at: f64| f.modes.iter().find(|m| at >= m.from && at < m.to).map(|m| format!("{} from {}", m.name, clock(m.from))).unwrap_or_else(|| "Outside a mode".into());
        let mut days: Vec<(String, Vec<Event>)> = vec![];
        for (i, e) in f.events.iter().enumerate().take(EVENTS_SHOWN) {
            let head = if f.modes.is_empty() { "The flight".to_string() } else { mode_of(e.t) };
            let (ink, weight) = match e.level { 0..=3 => (t.removed_edge, "Error"), 4 => (t.changed_edge, "Warning"), 5 => (t.action, ""), _ => (t.ink_3, "") };
            let (at, me) = (e.t, me.clone());
            let mut x = Event::new(e.text.clone(), weight, clock(at));
            x.ink = Some(ink);
            x.id = Some(SharedString::from(format!("event {i}")));
            x.pick = Some(std::rc::Rc::new(move |_, cx| _ = me.update(cx, |s, cx| s.go_to(Some(at), &[], cx))));
            match days.last_mut() {
                Some((h, list)) if *h == head => list.push(x),
                _ => days.push((head, vec![x])),
            }
        }
        let many = f.events.len();
        div().id("events-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px(px(24.)).py_1p5()
            .when(f.events.is_empty(), |d| d.child(div().p_2().text_color(c(t.ink_3)).child("No vehicle messages in this log.")))
            .when(many > EVENTS_SHOWN, |d| d.child(div().flex_none().debug_selector(|| "events-cut".into()).py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("Only the first {EVENTS_SHOWN} of {many} messages are listed."))))
            .child(timeline(t, days))
            .when(many > EVENTS_SHOWN, |d| d.child(div().p_2().text_color(c(t.ink_3)).child(format!("And {} later messages that are not listed here.", many - EVENTS_SHOWN))))
    }

    fn settings_list(&self, f: &Flight, differ: Option<&[(String, Option<f64>, Option<f64>)]>, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let find = self.find_setting.read(cx).text().to_lowercase();
        let value = |v: Option<f64>| v.map(short).unwrap_or_else(|| "none".into());
        let rows: Vec<(String, Option<String>, String)> = match differ {
            Some(d) => d.iter().map(|(n, a, b)| (n.clone(), Some(value(*a)), value(*b))).collect(),
            None => f.log.params.iter().map(|(n, v)| (n.clone(), None, short(*v))).collect(),
        };
        let found: Vec<_> = rows.into_iter().filter(|r| r.0.to_lowercase().contains(&find)).collect();
        let more = found.len().saturating_sub(400);
        div().flex().flex_col().flex_1().min_h_0()
            .child(div().flex().flex_none().items_center().flex_wrap().gap_1().px_2().pt_2().map(|d| match &self.held {
                Some(h) => d.child(div().flex_1().min_w_0().truncate().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).child(if self.fresh.held.why.is_some() { format!("Not compared with {} now", h.name) } else { format!("Different from {}", h.name) })).child(icon_button(t, "held-x", "x", "Show all parameters", false, cx.listener(|s, _, _, cx| {
                    s.held = None;
                    cx.notify();
                }))),
                None => d.child(button(t, "held", "Compare with parameter file…", Some("columns-2"), Kind::Quiet, cx.listener(|s, _, _, cx| s.settings_against(cx)))).map(|d| if f.log.changed.is_empty() {
                    d.child(button(t, "held-out", "Export…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.write_settings(None, cx))))
                } else {
                    // Parameters changed during the log: which of the two sets is written is chosen here.
                    d.child(button(t, "held-out", "Export values at start of log…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.write_settings(Some(pilot::params::At::Start), cx))))
                        .child(button(t, "held-out-end", "Export values at end of log…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.write_settings(Some(pilot::params::At::End), cx))))
                }),
            }))
            .when(self.held.is_none(), |d| d.child(div().px_3().pt_1().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).child("Compares with .param, .params and .parm files.")))
            .child(div().m_2().h(px(32.)).px_3().flex().flex_none().items_center().gap_1p5().rounded_full().bg(crate::fill(t)).child(icon("search", 13., c(t.ink_3))).child(self.find_setting.clone()))
            .child(
                div().id("settings-list").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_3().pb_2()
                    .when(found.is_empty(), |d| d.child(div().text_color(c(t.ink_3)).child(self.no_difference(f, &find))))
                    .children(found.into_iter().take(400).map(|(n, was, v)| {
                        div().flex().flex_none().items_center().gap_2().h(px(24.))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(quarter_kit::scale::LABEL)).child(n))
                            .children(was.map(|w| div().flex().flex_none().items_center().gap_1p5().child(div().font_family(t.font_mono).text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.removed_ink)).child(w)).child(icon("arrow-right", 11., c(t.ink_3)))))
                            .child(div().flex_none().font_family(t.font_mono).text_size(px(quarter_kit::scale::LABEL)).text_color(c(if differ.is_some() { t.added_ink } else { t.ink })).child(v))
                    }))
                    .when(more > 0, |d| d.child(div().pt_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("And {more} more. Use the search to find one.")))),
            )
    }

    /// Why the list of the parameters is empty.
    fn no_difference(&self, f: &Flight, find: &str) -> SharedString {
        if f.log.params.is_empty() {
            return "This log has no parameters, so nothing was compared.".into();
        }
        if let Some(why) = self.fresh.held.why.as_ref().filter(|_| self.held.is_some()) {
            return format!("Not compared: {why}").into();
        }
        if self.held.is_none() && self.against().is_some_and(|(x, _)| x.flight.log.params.is_empty()) {
            "The other log has no parameters, so nothing was compared.".into()
        } else if !find.is_empty() {
            "No parameter matches the search.".into()
        } else if self.held.is_some() {
            "The file has the same parameters as this flight.".into()
        } else {
            "Both flights have the same parameters.".into()
        }
    }

    /// What the dashed curves are, when another flight lies over this one.
    pub(crate) fn dashed_words(&self) -> Option<&'static str> {
        let (other, _) = self.against()?;
        // Without a takeoff in both, nothing was aligned: each keeps the clock of its own log.
        // A log that begins in flight does not show its takeoff either.
        let up = |f: &Flight| !f.air.is_empty() && f.seen().0;
        let aligned = self.open.as_ref().is_some_and(|o| up(&o.flight)) && up(&other.flight);
        Some(if aligned { "Dashed: the other flight, aligned at takeoff" } else { "Dashed: the other flight, on its own clock (no takeoff found)" })
    }

    /// What a tab says that needs a file of limits beside the log, when the flight is an example and no file: what is missing,
    /// and the way on.
    pub(crate) fn no_file(&self, name: &str, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        div().flex().flex_col().gap_2()
            .child(div().px_3().py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(crate::checks::no_file(name)))
            .child(div().px_3().debug_selector(|| "no-file-open".into()).child(button(t, "no-file-open", "Open file…", Some("file"), Kind::Quiet, cx.listener(|s, _, w, cx| s.command("file.open", w, cx)))))
    }

    /// The names of the curves, in their colours.
    fn legend(&self, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        div().flex().flex_none().flex_wrap().items_center().gap_x_4().gap_y_1().px_4().pt_2()
            .children(self.picked.iter().enumerate().map(|(i, p)| div().flex().items_center().gap_1p5().text_size(px(quarter_kit::scale::LABEL)).child(div().w(px(14.)).h(px(3.)).rounded_full().bg(c(INKS[i % INKS.len()]))).child(p.name.clone())))
            .when_some(self.dashed_words(), |d, w| d.child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(w)))
            .children(self.numbers_between(cx))
            .children((!self.picked.is_empty() && self.chart.read(cx).axis.as_ref() == "time").then(|| button(t, "save-curves", "Save curves as CSV…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.save_curves(cx)))))
            .children((self.picked.len() == 2 && self.chart.read(cx).axis.as_ref() == "time").then(|| button(t, "plot-xy", "Plot one against the other", Some("chart-line"), Kind::Quiet, cx.listener(|s, _, _, cx| s.plot_xy(cx)))))
            .children((!self.picked.is_empty() && self.chart.read(cx).axis.as_ref() == "time").then(|| button(t, "spectrum-of", "Spectrum of these curves", Some("chart-line"), Kind::Quiet, cx.listener(|s, _, _, cx| s.spectrum_of_picked(cx)))))
    }

    /// Between the cursors A and B: the numbers of each curve, a line each. Without two cursors, how to get them.
    fn numbers_between(&self, cx: &Context<Self>) -> Vec<Div> {
        let t = &self.theme;
        let line = |s: String| div().w_full().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_2)).child(s);
        let chart = self.chart.read(cx);
        let Some(o) = self.open.as_ref().filter(|_| chart.axis.as_ref() == "time" && !self.picked.is_empty()) else { return vec![] };
        let &[a, b] = chart.cursors.as_slice() else { return vec![line("Click for cursor A, then Shift-click for cursor B, to read the numbers between them.".into())] };
        let (from, to) = (a.min(b), a.max(b));
        std::iter::once(line(format!("From A to B, {:.2} s:", to - from)))
            .chain(self.picked.iter().filter_map(|p| {
                let n = pilot::curves::numbers(o.flight.log.signals.get(&p.signal)?, from, to)?;
                Some(line(format!("{}: min {}, max {}, mean {}, RMS {}, {} samples", p.name, short(n.min), short(n.max), short(n.mean), short(n.rms), n.samples)))
            }))
            .collect()
    }

    /// One signal to the right against a different one upwards. With one unit, both have the same scale, so that a track keeps
    /// its shape.
    fn xy_panel(&self) -> Div {
        let t = &self.theme;
        let note = |s: String| div().flex_none().px_4().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(s);
        let flights: Vec<(gpui::Hsla, Rc<Vec<(f64, f64)>>)> = self.xy.iter().enumerate().map(|(i, (_, p))| (c(INKS[i % INKS.len()]), p.clone())).collect();
        let ends = flights.iter().flat_map(|f| f.1.iter()).fold(None, |m: Option<(f64, f64, f64, f64)>, &(x, y)| {
            Some(m.map_or((x, x, y, y), |m| (m.0.min(x), m.1.max(x), m.2.min(y), m.3.max(y))))
        });
        let (x_name, y_name) = &self.xy_names;
        let Some((left, right, low, high)) = ends else { return div().flex().flex_col().flex_1().child(note("Not checked: the two signals have no samples at the same times".into())) };
        let same_scale = self.picked.first().map(|p| p.unit) == self.picked.get(1).map(|p| p.unit) && self.picked.first().is_some_and(|p| !p.unit.is_empty());
        let words = format!("To the right: {x_name}, {} to {}. Upwards: {y_name}, {} to {}.", short(left), short(right), short(low), short(high));
        let plot = canvas(|_, _, _| (), move |r, (), w, _| {
            let (wide, tall) = (f64::from(f32::from(r.size.width)) - 12., f64::from(f32::from(r.size.height)) - 12.);
            let (mut across, mut up) = (wide / (right - left).max(1e-9), tall / (high - low).max(1e-9));
            if same_scale {
                (across, up) = (across.min(up), across.min(up));
            }
            for (ink, points) in &flights {
                for (x, y) in points.iter() {
                    let at = point(r.left() + px(6. + ((x - left) * across) as f32), r.bottom() - px(6. + ((y - low) * up) as f32));
                    w.paint_quad(fill(gpui::Bounds::new(at, size(px(2.), px(2.))), *ink));
                }
            }
        })
        .w_full()
        .flex_1()
        .min_h_0();
        div().flex().flex_col().flex_1().min_h_0().pb_2().child(note(words)).child(plot)
    }

    /// The noise maps: frequency up, time or throttle to the right, brighter is louder.
    fn noise_panel(&self) -> Div {
        let t = &self.theme;
        let note = |s: String| div().flex_none().px_4().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(s);
        let picture = |noise: Rc<pilot::spectrogram::Noise>, throttle: bool| {
            canvas(|_, _, _| (), move |r, (), w, _| {
                let Some(map) = (if throttle { noise.by_throttle.as_ref() } else { Some(&noise.by_time) }) else { return };
                let rows = pilot::spectrogram::ROWS;
                let (wide, high) = (f32::from(r.size.width) / map.cols as f32, f32::from(r.size.height) / rows as f32);
                for (i, v) in map.db.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                    let level = ((v - noise.low_db) / (noise.high_db - noise.low_db)).clamp(0., 1.);
                    let at = point(r.left() + px((i / rows) as f32 * wide), r.bottom() - px((i % rows + 1) as f32 * high));
                    w.paint_quad(fill(gpui::Bounds::new(at, size(px(wide + 0.5), px(high + 0.5))), quarter_kit::palette::heat(level)));
                }
            })
            .w_full()
            .flex_1()
            .min_h_0()
        };
        let old = self.fresh.log.why.is_some();
        let flights = self.noise.iter().filter(|_| !old).map(|(title, found)| {
            let column = div().flex().flex_col().flex_1().min_w_0().min_h_0();
            match found {
                Err(why) => column.child(note(format!("{title}: Not checked: {why}"))),
                Ok(n) => {
                    let time = format!("{title}, {}: {} to {}, 0 Hz at the bottom to {:.0} Hz at the top", n.signal, clock(n.by_time.from), clock(n.by_time.to), n.top_hz);
                    let column = column.child(note(time)).child(note(n.notch.clone())).child(picture(n.clone(), false));
                    match n.by_throttle {
                        Some(_) => column.child(note("Over throttle, 0 % at the left to 100 % at the right".into())).child(picture(n.clone(), true)),
                        None => column.child(note("Over throttle: Not checked: the log has no throttle".into())),
                    }
                }
            }
        });
        let scale = self.noise.iter().find_map(|(_, n)| n.as_ref().ok()).map(|n| format!("Dark blue is {:.0} dB or less, red is {:.0} dB. A line that rises with the throttle is from the motors.", n.low_db, n.high_db));
        div().flex().flex_col().flex_1().min_h_0().pb_2()
            .child(div().flex().flex_1().min_h_0().gap_2().px_2().children(flights))
            .children(scale.map(note))
    }

    /// The numbers of the rate loop above its curves, for this flight and the one it is compared with.
    fn response_card(&self) -> Div {
        let t = &self.theme;
        let note = |s: String| div().text_size(px(quarter_kit::scale::NOTE)).text_color(c(t.ink_3)).line_height(relative(1.4)).child(s);
        // Numbers of a file that is not there any more say nothing.
        let old = self.fresh.log.why.is_some();
        let step = self.view.is_some_and(pilot::rateloop::is_step);
        let flights = self.response.iter().enumerate().filter(|_| !old).map(|(i, (title, lines))| {
            div().flex().flex_col().flex_1().min_w_0().gap_0p5()
                .child(div().flex().items_center().gap_1p5().child(div().flex_none().w(px(14.)).h(px(3.)).rounded_full().bg(c(INKS[i % INKS.len()])))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(if i == 0 { title.clone() } else { format!("{title} (dashed)") })))
                .children(lines.iter().cloned().map(|l| div().text_size(px(quarter_kit::scale::LABEL)).line_height(relative(1.4)).child(l)))
        });
        div().flex().flex_none().flex_col().gap_2().mx(px(quarter_kit::scale::S3)).mt(px(quarter_kit::scale::S2)).p(px(quarter_kit::scale::S4)).rounded(px(quarter_kit::tokens::tokens().radius_card)).bg(crate::fill(t))
            .child(div().flex().items_start().gap(px(quarter_kit::scale::S5)).children(flights))
            .child(note(if step { "The response to a step of 1 in the setpoint, estimated from all of the flight in the span." } else { "Top to bottom: gain, phase, coherence." }.into()))
            .children((!step).then(|| note(pilot::rateloop::METHOD.into())))
    }

    /// The one rail at the left of every screen of Pilot, as in every app: Start, Examples, what Pilot makes, what is open,
    /// and Settings at the foot.
    fn rail(&self, window: &Window, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let tool = |id: &'static str, name: &'static str, words: &'static str, on: bool, go: fn(&mut Pilot, &mut Window, &mut Context<Pilot>)| {
            quarter_kit::pieces::rail_item(t, id, name, words, on, cx.listener(move |s, _, w, cx| go(s, w, cx))).into_any_element()
        };
        let home = self.home;
        let tools = vec![
            // The one that is lit is in front already: a press there does not put the first design over the open one.
            tool("rail-plane", "plane", "Design aircraft", !home && self.plane.is_some(), |s, _, cx| if s.home || s.plane.is_none() { s.first_plane(cx) }),
            tool("rail-rocket", "rocket", "Design rocket", !home && self.rocket.is_some(), |s, _, cx| if s.home || s.rocket.is_none() { s.first_rocket(cx) }),
            tool("rail-book", "book-open", "Vehicle logbook", !home && self.book.is_some(), |s, _, cx| s.ask_book(cx)),
        ];
        // What is open, when it is not one of the tools above.
        let open = if self.open.is_some() { Some(("chart-line", SharedString::from("Flight"))) } else if self.day.is_some() { Some(("folder-open", "Folder of logs".into())) } else if self.check.is_some() { Some(("list-todo", "Checklist".into())) } else if self.part.is_some() { Some(("file", "Part".into())) } else { None };
        let (me, gear) = (cx.entity().downgrade(), cx.entity().downgrade());
        quarter_kit::pieces::app_rail(t, window, home, tools, open, move |_, _, cx| _ = me.update(cx, |s, cx| if !s.home { s.go_home(cx) }), move |_, cx| _ = gear.update(cx, |s, cx| s.settings("look", cx)))
    }

    fn first_page(&self, window: &Window, cx: &Context<Self>) -> Div {
        use crate::cards::{card, columns, grid};
        use quarter_kit::pieces::{examples_page, examples_shown, group_title, recent_by_day, welcome_with};
        let t = &self.theme;
        let cols = columns(window);
        let opener = cx.entity().downgrade();
        // The same start as every app: Start, one line, the main button in blue and Open in grey, Recent below.
        let below = recent_by_day(t, &self.recent, crate::state::kind_of, move |f, _, cx| _ = opener.update(cx, |s, cx| s.read(f, cx)));
        let start = div().flex().flex_col().flex_1().min_w_0().min_h_0()
            .child(welcome_with(t, "Drop a folder of flight logs here to check them, or try an example. Pilot does not clear anything to fly.", [
                button(t, "day", "Check folder of logs…", Some("folder-open"), Kind::Primary, cx.listener(|s, _, _, cx| s.ask_day(cx))).into_any_element(),
                button(t, "open", "Open file…", Some("file"), Kind::Quiet, cx.listener(|s, _, _, cx| s.ask_open(false, cx))).into_any_element(),
                button(t, "try", "Try an example", Some("chart-line"), Kind::Quiet, cx.listener(|s, _, _, cx| s.try_test_day(crate::state::examples_place(), cx))).into_any_element(),
            ], below))
            .when(self.slow, |d| d.child(div().p_4().child(busy(t, "pilot", self.ticket, cx))));
        let flights = card(t, "test-day", examples::DAY.0, examples::DAY.1, "folder-open").on_click(cx.listener(|s, _, _, cx| s.try_test_day(crate::state::examples_place(), cx)));
        let morning = card(t, "morning", examples::MORNING.0, examples::MORNING.1, "folder-open").on_click(cx.listener(|s, _, _, cx| s.try_morning(crate::state::examples_place(), cx)));
        let loops = card(t, "rate-loops", examples::LOOPS.0, examples::LOOPS.1, "chart-line").on_click(cx.listener(|s, _, _, cx| s.try_loops(crate::state::examples_place(), cx)));
        let raw = card(t, "raw-log", examples::RAW.0, examples::RAW.1, "chart-line").on_click(cx.listener(|s, _, _, cx| s.try_raw(crate::state::examples_place(), cx)));
        let flights = [flights, morning, loops, raw].into_iter().chain(self.samples().iter().map(|x| card(t, x.id, x.title, x.about, if x.wrong { "alert" } else { "chart-line" }).on_click(cx.listener(move |s, _, _, cx| s.open_sample(x, cx))))).collect();
        let design = vec![
            card(t, "first-plane", examples::PLANE.0, examples::PLANE.1, "plane").on_click(cx.listener(|s, _, _, cx| s.first_plane(cx))),
            card(t, "first-rocket", examples::ROCKET.0, examples::ROCKET.1, "rocket").on_click(cx.listener(|s, _, _, cx| s.first_rocket(cx))),
        ];
        let lists = pilot::check::ABOUT.iter().enumerate().map(|(i, (title, about))| card(t, SharedString::from(format!("list {i}")), *title, *about, "list-todo").on_click(cx.listener(move |s, _, _, cx| s.first_check(i, cx)))).collect();
        let main = if examples_shown(window) {
            examples_page(t, "Logs, an aircraft and a rocket to open. Nothing leaves this computer.", div()
                .child(group_title(t, "Flights"))
                .child(grid(cols, flights))
                .child(group_title(t, "Design"))
                .child(grid(cols, design))
                .child(group_title(t, "Checklists"))
                .child(grid(cols, lists)))
            .into_any_element()
        } else {
            start.into_any_element()
        };
        div().flex().flex_1().min_h_0().w_full().bg(c(t.bg)).child(main)
    }
}

impl Render for Pilot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.clone();
        // The pills of the segmented switches glide to the place that is chosen.
        let goals = [
            match self.side { Side::Looks => 0, Side::Events => 1, Side::Settings => 2, Side::Steps => 3, Side::Vibes => 4, Side::Gps => 5, Side::Track => 6, Side::Sensors => 7 },
            self.plane.as_ref().map_or(0, |d| d.tab as usize),
            self.rocket.as_ref().map_or(0, |d| d.tab as usize),
            self.plane.as_ref().map_or(0, |d| d.show as usize),
            self.day.as_ref().and_then(|k| k.day.as_ref()).map_or(0, |d| usize::from(d.whole)),
            self.day.as_ref().map_or(0, |k| k.list as usize),
        ];
        for (g, to) in self.glide.iter_mut().zip(goals) {
            g.go(to as f32, cx);
        }
        self.at = self.glide.map(|g| g.now(window));
        let bar = self.bar(cx);
        // A message floats up from the bottom. What went well goes by itself after a few seconds, an error stays until it is closed.
        let notice = self.notice.clone().map(|(text, good)| {
            let me = cx.entity().downgrade();
            quarter_kit::pieces::toast(&t, SharedString::from(format!("toast {text}")), if good { "check" } else { "alert" }, text, None, Some(Box::new(move |_, cx| {
                _ = me.update(cx, |s, cx| {
                    s.notice = None;
                    s.unasked();
                    cx.notify();
                })
            })))
        });
        let body = match self.open.as_ref().filter(|_| !self.home) {
            None if self.plane.is_some() && !self.home => self.plane.as_ref().map(|d| self.plane_page(d, cx).into_any_element()).unwrap_or_else(|| div().into_any_element()),
            None if self.rocket.is_some() && !self.home => self.rocket.as_ref().map(|d| self.rocket_page(d, cx).into_any_element()).unwrap_or_else(|| div().into_any_element()),
            None if self.book.is_some() && !self.home => self.book.as_ref().map(|d| self.book_page(d, cx).into_any_element()).unwrap_or_else(|| div().into_any_element()),
            None if self.day.is_some() && !self.home => self.day.as_ref().map(|d| self.day_page(d, window.viewport_size().width >= px(1200.), cx).into_any_element()).unwrap_or_else(|| div().into_any_element()),
            None if self.part.is_some() && !self.home => quarter_kit::dock::page(&t).flex_1().min_h_0().child(quarter_kit::dock::region(&t).flex().flex_1().min_h_0().children(self.part.as_ref().map(|p| div().flex_1().min_w_0().h_full().child(p.1.clone())))).into_any_element(),
            None if self.check.is_some() && !self.home => self.check.as_ref().map(|d| self.check_page(d, cx).into_any_element()).unwrap_or_else(|| div().into_any_element()),
            None => self.first_page(window, cx).into_any_element(),
            Some(o) => {
                let f = &*o.flight;
                quarter_kit::dock::page(&t).gap(px(quarter_kit::scale::GAP)).flex_1().min_h_0()
                    .child(self.left(f, cx))
                    .child(quarter_kit::dock::region(&t).flex().flex_col().flex_1().min_w_0().min_h_0().children(self.old_lines()).map(|d| {
                        let curves = div().flex_1().min_h_0().px_1().pb_1().child(self.chart.clone());
                        match self.view {
                            Some(crate::state::XY) => d.child(self.xy_panel()),
                            Some(v) if pilot::spectrogram::is_view(v) => d.child(self.noise_panel()),
                            Some(v) if pilot::rateloop::is_view(v) => d.child(self.response_card()).child(curves),
                            _ => d.child(self.facts(f)).child(self.legend(cx)).when(!f.modes.is_empty() || !self.notes.is_empty(), |d| d.child(self.modes(f, cx))).child(curves),
                        }
                    }))
                    .child(self.right(f, cx))
                    .into_any_element()
            }
        };
        let page = if self.home { "start" } else if self.open.is_some() { "flight" } else if self.plane.is_some() { "plane" } else if self.rocket.is_some() { "rocket" } else if self.book.is_some() { "book" } else if self.day.is_some() { "day" } else if self.part.is_some() { "part" } else if self.check.is_some() { "check" } else { "start" };
        let body = appear(div().flex().flex_1().min_w_0().min_h_0().child(body), SharedString::from(format!("page {page}")));
        let inside = div().size_full().flex().flex_col().child(quarter_kit::title_bar(&t, window, bar)).child(div().relative().flex().flex_1().min_h_0().bg(c(t.bg)).child(self.rail(window, cx)).child(body).children(notice)).child(quarter_kit::status::status_bar(&t, std::iter::empty(), std::iter::empty()));
        quarter_kit::frame(
            &t,
            window,
            div().id("pilot").role(Role::Application).aria_label("Pilot").key_context("Pilot").track_focus(&self.focus).on_key_down(cx.listener(|s, e, w, cx| s.key(e, w, cx))).on_drop(cx.listener(|s, p: &gpui::ExternalPaths, _, cx| s.drop_in(p.paths(), cx))).size_full().text_color(c(t.ink)).font_family(t.font_ui).text_size(px(quarter_kit::scale::BODY)).child(inside),
        )
    }
}


#[cfg(test)]
mod layout_tests {
    /// The shell is the same as in every app: the kit's start with the heading Start, the kit's rail beside every page
    /// with Settings once at its foot, and never Settings in the title bar.
    #[test]
    fn the_start_settings_and_rail_are_the_same_as_in_every_app() {
        let view = include_str!("view.rs").split("#[cfg(test)]").next().unwrap();
        assert!(view.contains("welcome_with("), "the kit's start page");
        assert!(view.contains("pieces::app_rail("), "the kit's rail");
        assert!(view.contains(".child(self.rail(window, cx)).child(body)"), "the rail beside every page");
        assert!(!view.contains("bar_buttons("), "Settings is not in the title bar");
    }

    /// One window from the kit, as in Kernel and Statics: the build at the bottom left in the kit's status bar, regions
    /// split by lines and not cards, every text a size of the one scale.
    #[test]
    fn the_window_is_one_layout_from_the_kit() {
        let sources: [(&str, &str); 12] = [
        ("book.rs", include_str!("book.rs")),
        ("cards.rs", include_str!("cards.rs")),
        ("check.rs", include_str!("check.rs")),
        ("day.rs", include_str!("day.rs")),
        ("earlier.rs", include_str!("earlier.rs")),
        ("flights.rs", include_str!("flights.rs")),
        ("kept.rs", include_str!("kept.rs")),
        ("main.rs", include_str!("main.rs")),
        ("plane.rs", include_str!("plane.rs")),
        ("rocket.rs", include_str!("rocket.rs")),
        ("state.rs", include_str!("state.rs")),
        ("view.rs", include_str!("view.rs")),
        ];
        let view = include_str!("view.rs").split("#[cfg(test)]").next().unwrap();
        assert!(view.contains("quarter_kit::status::status_bar("), "Pilot: the status bar, with the version");
        for (name, src) in sources {
            let src = src.split("#[cfg(test)]").next().unwrap();
            assert_eq!(quarter_kit::scale::off_scale(src), Vec::<String>::new(), "Pilot {name}");
            assert!(!src.contains("card(t)") && !src.contains("card(&t)"), "Pilot {name}: a card");
            assert!(!src.contains("In development"), "Pilot {name}: the version is said, not a word for it");
        }
    }
}
