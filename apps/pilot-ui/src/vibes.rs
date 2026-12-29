//! The Vibes tab of a flight: the vibration (RMS and peak, per axis) of the accelerometers written in vibe.txt beside the log, each held against its limits.
//! PASS, FAIL with its margin, or Not checked with the reason. The page to sign is the same one that `pilot vibe` writes.

use std::path::PathBuf;

use gpui::{Context, Div, FontWeight, div, prelude::*, px, relative};
use pilot::vibe as engine;
use quarter_kit::FollowsFocus;
use quarter_kit::work::{Signal, run};
use quarter_kit::{Kind, button, c, icon};
use quarter_report::{Answer, Verdict};

use crate::book::CLOSED;
use crate::checks::{Check, Found, STOPPED, Source, hold};
use crate::state::Pilot;

/// The check of this tab, made as the command and the saved report make it: a log that is cut or read only in part leaves
/// no PASS on the tab.
pub(crate) const CHECK: Check = |text, log, title| {
    engine::read(text)?;
    engine::make(log, &[], title, text, "", "").map(|made| made.2)
};

pub enum Vibes {
    /// The flight has no file on disk, so nothing stands beside it.
    NoFile,
    /// There is no vibe file beside the log yet.
    Missing(PathBuf),
    /// The file is there and cannot be used: the words say why.
    Refused(String),
    /// The check runs, in a job.
    Reading,
    /// `sum` is of the file as it was checked: a report of another one is not saved.
    Checked { file: String, sum: String, result: String, headline: String, rows: Vec<Verdict> },
}

impl Pilot {
    /// Reads the file beside the open log again and holds the axes against it.
    pub fn load_vibes(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        let Some(path) = o.path.clone() else {
            self.vibes = Some(Vibes::NoFile);
            return cx.notify();
        };
        let (flight, title, file) = (o.flight.clone(), o.title.clone(), engine::file_for(&path));
        if let Err(why) = self.begin_tab(1, &path) {
            self.vibes = Some(Vibes::Refused(why));
            return cx.notify();
        }
        self.vibes = Some(Vibes::Reading);
        run(self, |s| &mut s.checks[1], "Checking the vibration", cx, move |_| {
            hold(&flight, file, &title, CHECK)
        }, |s, found, _| {
            s.vibes = Some(match found {
                Found::Missing(file) => Vibes::Missing(file),
                Found::Closed(why) => {
                    s.fresh.tabs[1].again = true;
                    Vibes::Refused(why)
                }
                Found::Refused(why) => Vibes::Refused(why),
                Found::Checked { file, sum, result, headline, rows } => Vibes::Checked { file, sum, result, headline, rows },
            });
        });
    }

    pub(crate) fn stop_vibes(&mut self, cx: &mut Context<Self>) {
        if self.checks[1].take().is_some() {
            self.vibes = Some(Vibes::Refused(STOPPED.into()));
            cx.notify();
        }
    }

    /// Writes a first vibe file beside the log. One that is there is never written over.
    fn first_vibes(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        match std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, engine::FIRST.as_bytes())) {
            Ok(()) => {
                self.say(format!("Wrote {}. Put the names of your accelerometer signals into its Sensor line and the time of the flight into Span.", file.display()), true, cx);
                self.load_vibes(cx);
            }
            Err(e) => self.say(format!("Not written: {e}."), false, cx),
        }
    }

    /// The page to sign, with the names of the file in it.
    pub fn save_vibes_report(&mut self, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_ref() else { return };
        let Some(path) = o.path.clone() else { return };
        let title = path.file_stem().map_or_else(|| o.title.clone(), |n| n.to_string_lossy().into_owned());
        let checked = match &self.vibes { Some(Vibes::Checked { sum, .. }) => Some(sum.clone()), _ => None };
        self.write_to(format!("{title}.vibe.html"), cx, move |s, _| {
            let o = s.open.as_ref().filter(|o| o.path.as_ref() == Some(&path)).ok_or(CLOSED)?;
            let from = Source { flight: o.flight.clone(), sum: o.sum.clone(), file: engine::file_for(&path), log: path, checked };
            Ok(Box::new(move |signal: &Signal| from.page(signal, |log, bytes, name, text, file| engine::make(log, bytes, name, text, file, "").map(|m| m.2))))
        });
    }

    pub fn vibes_list(&self, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let note = |s: String| div().px_3().py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(s);
        let body = match &self.vibes {
            None | Some(Vibes::NoFile) => self.no_file("vibe.txt", cx),
            Some(Vibes::Missing(file)) => {
                let file = file.clone();
                div().flex().flex_col().gap_2().child(note("Checks how hard the airframe shakes: the RMS and the peak of each accelerometer axis, with gravity taken off. Write the sensor, the time of the flight (Span) and the limits in vibe.txt beside this log.".into()))
                    .child(div().px_3().child(button(t, "vibes-first", "Write vibe.txt here", Some("file-plus"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.first_vibes(file.clone(), cx)))))
            }
            // Nothing for a moment, then what is done, and Stop when it takes long.
            Some(Vibes::Reading) => div().px_3().py_2().children(self.checks[1].as_ref().and_then(|j| j.line(t, "pilot", "vibes-stop", cx, cx.listener(|s, _, _, cx| s.stop_vibes(cx))))),
            Some(Vibes::Refused(why)) => div().flex().flex_col().gap_2()
                .child(div().px_3().py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(why.clone()))
                .child(div().px_3().child(button(t, "vibes-again", "Check again", Some("refresh-cw"), Kind::Quiet, cx.listener(|s, _, _, cx| s.load_vibes(cx))))),
            Some(Vibes::Checked { file, result, headline, rows, .. }) => {
                let list = rows.iter().enumerate().map(|(i, v)| {
                    let (glyph, ink) = match &v.answer { Answer::Held => ("circle-check", t.added_ink), Answer::Crossed => ("circle-x", t.removed_ink), Answer::NotChecked(_) => ("alert", t.changed_ink) };
                    let line = match &v.answer {
                        Answer::NotChecked(why) => format!("Not checked: {why}"),
                        _ => format!("{}, limit {}, margin {}", v.found, v.range(), v.margin_text()),
                    };
                    div().flex().flex_none().items_start().gap_2().py_1p5()
                        .child(div().flex_none().pt(px(2.)).child(icon(glyph, 16., c(ink))))
                        .child(div().flex().flex_col().flex_1().min_w_0().gap_0p5()
                            .child(div().flex().items_center().gap_2().child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(format!("{}: {}", v.place.join(" "), v.what))).child(div().flex_none().text_color(c(ink)).font_weight(FontWeight::SEMIBOLD).child(v.answer.word())))
                            .child(div().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(line)))
                        .id(("vibe", i))
                });
                div().flex().flex_col().flex_1().min_h_0()
                    .child(div().px_3().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("From {file}")))
                    .child(div().px_3().pt_1().font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(headline.clone()))
                    .child(div().px_3().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(result.clone()))
                    .child(div().flex().flex_none().flex_wrap().gap_1().px_2().py_1()
                        .child(button(t, "vibes-again", "Check again", Some("refresh-cw"), Kind::Quiet, cx.listener(|s, _, _, cx| s.load_vibes(cx))))
                        .child(button(t, "vibes-save", "Save report…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.save_vibes_report(cx)))))
                    .child(div().id("vibes-rows").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_3().pb_2().children(list))
            }
        };
        div().flex().flex_col().flex_1().min_h_0().child(body)
    }
}
