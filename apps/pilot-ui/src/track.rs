//! The Track tab of a flight: how well the angles followed their setpoints (worst error, RMS error, time beyond a band) of the axes written in track.txt beside the log, each held against its limits.
//! PASS, FAIL with its margin, or Not checked with the reason. The page to sign is the same one that `pilot track` writes.

use std::path::PathBuf;

use gpui::{Context, Div, FontWeight, div, prelude::*, px, relative};
use pilot::track as engine;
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

pub enum Track {
    /// The flight has no file on disk, so nothing stands beside it.
    NoFile,
    /// There is no track file beside the log yet.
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
    pub fn load_track(&mut self, cx: &mut Context<Self>) {
        let Some(o) = &self.open else { return };
        let Some(path) = o.path.clone() else {
            self.track = Some(Track::NoFile);
            return cx.notify();
        };
        let (flight, title, file) = (o.flight.clone(), o.title.clone(), engine::file_for(&path));
        if let Err(why) = self.begin_tab(3, &path) {
            self.track = Some(Track::Refused(why));
            return cx.notify();
        }
        self.track = Some(Track::Reading);
        run(self, |s| &mut s.checks[3], "Checking the attitude tracking", cx, move |_| {
            hold(&flight, file, &title, CHECK)
        }, |s, found, _| {
            s.track = Some(match found {
                Found::Missing(file) => Track::Missing(file),
                Found::Closed(why) => {
                    s.fresh.tabs[3].again = true;
                    Track::Refused(why)
                }
                Found::Refused(why) => Track::Refused(why),
                Found::Checked { file, sum, result, headline, rows } => Track::Checked { file, sum, result, headline, rows },
            });
        });
    }

    pub(crate) fn stop_track(&mut self, cx: &mut Context<Self>) {
        if self.checks[3].take().is_some() {
            self.track = Some(Track::Refused(STOPPED.into()));
            cx.notify();
        }
    }

    /// Writes a first track file beside the log. One that is there is never written over.
    fn first_track(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        match std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, engine::FIRST.as_bytes())) {
            Ok(()) => {
                self.say(format!("Wrote {}. Put the names of your angle and setpoint signals into its Axis lines and the time of the flight into Span.", file.display()), true, cx);
                self.load_track(cx);
            }
            Err(e) => self.say(format!("Not written: {e}."), false, cx),
        }
    }

    /// The page to sign, with the names of the file in it.
    pub fn save_track_report(&mut self, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_ref() else { return };
        let Some(path) = o.path.clone() else { return };
        let title = path.file_stem().map_or_else(|| o.title.clone(), |n| n.to_string_lossy().into_owned());
        let checked = match &self.track { Some(Track::Checked { sum, .. }) => Some(sum.clone()), _ => None };
        self.write_to(format!("{title}.track.html"), cx, move |s, _| {
            let o = s.open.as_ref().filter(|o| o.path.as_ref() == Some(&path)).ok_or(CLOSED)?;
            let from = Source { flight: o.flight.clone(), sum: o.sum.clone(), file: engine::file_for(&path), log: path, checked };
            Ok(Box::new(move |signal: &Signal| from.page(signal, |log, bytes, name, text, file| engine::make(log, bytes, name, text, file, "").map(|m| m.2))))
        });
    }

    pub fn track_list(&self, cx: &Context<Self>) -> Div {
        let t = &self.theme;
        let note = |s: String| div().px_3().py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.45)).child(s);
        let body = match &self.track {
            None | Some(Track::NoFile) => self.no_file("track.txt", cx),
            Some(Track::Missing(file)) => {
                let file = file.clone();
                div().flex().flex_col().gap_2().child(note("Checks how well an angle followed its setpoint: the worst error, the RMS error and the time beyond a band, over the flight. Write the axes, the time of the flight (Span) and the limits in track.txt beside this log.".into()))
                    .child(div().px_3().child(button(t, "track-first", "Write track.txt here", Some("file-plus"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.first_track(file.clone(), cx)))))
            }
            // Nothing for a moment, then what is done, and Stop when it takes long.
            Some(Track::Reading) => div().px_3().py_2().children(self.checks[3].as_ref().and_then(|j| j.line(t, "pilot", "track-stop", cx, cx.listener(|s, _, _, cx| s.stop_track(cx))))),
            Some(Track::Refused(why)) => div().flex().flex_col().gap_2()
                .child(div().px_3().py_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.changed_ink)).line_height(relative(1.45)).child(why.clone()))
                .child(div().px_3().child(button(t, "track-again", "Check again", Some("refresh-cw"), Kind::Quiet, cx.listener(|s, _, _, cx| s.load_track(cx))))),
            Some(Track::Checked { file, result, headline, rows, .. }) => {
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
                        .id(("track", i))
                });
                div().flex().flex_col().flex_1().min_h_0()
                    .child(div().px_3().pt_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_3)).child(format!("From {file}")))
                    .child(div().px_3().pt_1().font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(headline.clone()))
                    .child(div().px_3().pb_1().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2)).line_height(relative(1.4)).child(result.clone()))
                    .child(div().flex().flex_none().flex_wrap().gap_1().px_2().py_1()
                        .child(button(t, "track-again", "Check again", Some("refresh-cw"), Kind::Quiet, cx.listener(|s, _, _, cx| s.load_track(cx))))
                        .child(button(t, "track-save", "Save report…", Some("save"), Kind::Quiet, cx.listener(|s, _, _, cx| s.save_track_report(cx)))))
                    .child(div().id("track-rows").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().follows_focus().px_3().pb_2().children(list))
            }
        };
        div().flex().flex_col().flex_1().min_h_0().child(body)
    }
}
