//! From one flying day to the next, in the window: the limits of an earlier folder on offer, a look into its logs for the last
//! good flight, and the logs of a day dropped together. `pilot::earlier` does the work.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Context, Div, SharedString, div, prelude::*, px, relative};
use pilot::day::{self, LIMITS};
use pilot::earlier::{self, Back, MOST, Place};
use pilot::vehicle_limits;
use quarter_kit::{FollowsFocus, Kind, busy_mark, button, c};

use crate::day::Flights;
use crate::state::{Pilot, examples_place};

/// What a folder knows of the days before it.
#[derive(Default)]
pub struct Before {
    /// The earlier folders, the nearest first. Empty while they are looked for.
    pub places: Vec<Place>,
    /// Show others was clicked.
    pub more: bool,
    /// The days that were read, checked against the limits as they stand. Thrown away when those or the logs change.
    pub looked: Vec<Back>,
    /// The folders that were tried since then, also those that could not be read.
    pub tried: Vec<PathBuf>,
    /// The folder that is read now, which log of it, and of how many.
    pub now: String,
    pub far: Arc<(AtomicUsize, AtomicUsize)>,
    /// The folder was dropped on the window, or its logs were: how many it has is said.
    pub dropped: bool,
    /// The limits that the vehicle's settings give, as a list to read, and the places of those that are included so far.
    pub vehicle: Option<(vehicle_limits::Start, Vec<usize>)>,
}

impl Flights {
    /// The earlier folders whose limits are offered: only while there is no limits.txt and nothing is in the box.
    pub(crate) fn offered(&self, cx: &gpui::App) -> Vec<&Place> {
        if self.on_disk() || !self.limits.read(cx).text().trim().is_empty() {
            return vec![];
        }
        self.before.places.iter().filter(|p| p.limits > 0).take(MOST).collect()
    }

    /// Whether the vehicle's own settings can be put into the box: it is empty, there is no limits.txt, every log is read, and
    /// one of them has settings.
    pub(crate) fn may_start_from_vehicle(&self, cx: &gpui::App) -> bool {
        !self.on_disk() && !self.reading() && self.limits.read(cx).text().trim().is_empty() && self.day.as_ref().is_some_and(|d| d.files.iter().any(|f| !f.params.is_empty()))
    }

    /// The next earlier folder with logs that was not looked in yet.
    pub(crate) fn next_back(&self) -> Option<&Place> {
        self.before.places.iter().filter(|p| p.logs > 0).take(MOST).find(|p| !self.before.tried.contains(&p.folder))
    }
}

impl Pilot {
    /// Looks for the folders of earlier days, away from the window. `run` is the page that they are for.
    pub(crate) fn find_places(&mut self, folder: &Path, run: usize, cx: &mut Context<Self>) {
        let (dir, recent, own) = (folder.to_path_buf(), self.recent.clone(), examples_place());
        let found = cx.background_spawn(async move { earlier::places(&dir, &recent, &own) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |s, cx| {
                if let Some(k) = s.day.as_mut().filter(|k| k.run == run) {
                    k.before.places = found;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts the limits of an earlier folder into the box, as if they were typed. Nothing is written, there or here.
    pub(crate) fn use_limits(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let Some(k) = &self.day else { return };
        let Some((text, said)) = k.offered(cx).into_iter().find(|p| p.folder == folder).map(|p| (p.taken(), format!("Added {} from {}. Not saved yet: Save writes {LIMITS} into this folder.", p.limits_text(), p.whence()))) else { return };
        k.limits.clone().update(cx, |a, cx| a.set(&text, cx));
        self.limits_changed(cx);
        self.say(said, true, cx);
    }

    /// What the vehicle's own settings give. None when the box is not empty, and with a message when they give no limit.
    fn vehicle_start(&mut self, cx: &mut Context<Self>) -> Option<vehicle_limits::Start> {
        let k = self.day.as_ref().filter(|k| k.may_start_from_vehicle(cx))?;
        let files: Vec<&day::File> = k.day.as_ref()?.files.iter().collect();
        let start = vehicle_limits::starting(&files);
        if start.limits.is_empty() {
            // The settings that are there and give nothing come first. The whole list is too long for one message.
            let why = start.missing();
            self.say(format!("The vehicle's settings give no limit. {}", why[..why.len().min(3)].join(" ")), false, cx);
            return None;
        }
        Some(start)
    }

    /// Opens the list of the limits that the vehicle's settings give. None of them is included yet.
    pub(crate) fn offer_vehicle(&mut self, cx: &mut Context<Self>) {
        let Some(start) = self.vehicle_start(cx) else { return };
        if let Some(k) = &mut self.day {
            k.before.vehicle = Some((start, vec![]));
        }
        cx.notify();
    }

    /// Includes one limit of the list, or leaves it out again.
    pub(crate) fn include(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some((_, chosen)) = self.day.as_mut().and_then(|k| k.before.vehicle.as_mut()) else { return };
        match chosen.iter().position(|c| *c == n) {
            Some(i) => _ = chosen.remove(i),
            None => chosen.push(n),
        }
        cx.notify();
    }

    /// Puts the included limits of the list into the empty box, as if they were typed. The text names those that were not included.
    pub(crate) fn take_included(&mut self, cx: &mut Context<Self>) {
        let Some(k) = self.day.as_ref().filter(|k| k.may_start_from_vehicle(cx)) else { return };
        let Some((start, chosen)) = k.before.vehicle.clone().filter(|v| !v.1.is_empty()) else { return };
        self.put_vehicle(start.only(&chosen), cx);
    }

    /// Puts all the limits that the vehicle's own settings give into the empty box, as if they were typed. Nothing is written.
    pub(crate) fn start_from_vehicle(&mut self, cx: &mut Context<Self>) {
        let Some(start) = self.vehicle_start(cx) else { return };
        self.put_vehicle(start, cx);
    }

    fn put_vehicle(&mut self, start: vehicle_limits::Start, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        k.before.vehicle = None;
        let text = start.text("the logs of this folder");
        k.limits.clone().update(cx, |a, cx| a.set(&text, cx));
        self.limits_changed(cx);
        self.say(format!("Added what the vehicle itself is set to. Read every line: the box also says what is not filled. Not saved yet: Save writes {LIMITS} into this folder."), true, cx);
    }

    /// Above the empty box of the limits: the button, and after it the list to choose from. None when there is nothing to begin from.
    pub(crate) fn vehicle_strip(&self, k: &Flights, cx: &Context<Self>) -> Option<Div> {
        if !k.may_start_from_vehicle(cx) {
            return None;
        }
        let t = &self.theme;
        let strip = div().debug_selector(|| "vehicle-strip".into()).flex().flex_none().mx_2().mb_2();
        let Some((start, chosen)) = &k.before.vehicle else {
            return Some(strip.child(button(t, "start-from-vehicle", "Start from the vehicle's settings", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.offer_vehicle(cx)))));
        };
        let rows = start.limits.iter().enumerate().map(|(n, l)| {
            let on = chosen.contains(&n);
            div().flex().flex_none().items_start().gap_2()
                .child(div().flex_1().min_w_0().child(div().child(l.line.clone())).child(div().text_color(c(t.ink_2)).child(l.from.clone())))
                .child(button(t, ("include-limit", n), if on { "Remove" } else { "Include" }, on.then_some("check"), Kind::Quiet, cx.listener(move |s, _, _, cx| s.include(n, cx))))
        });
        Some(strip.flex_col().gap_2().p_3().rounded(px(10.)).bg(c(t.surface_hover)).text_size(px(quarter_kit::scale::LABEL)).line_height(relative(1.45))
            .child(div().debug_selector(|| "vehicle-list".into()).child("The vehicle is set to these limits. Include those that count for your test."))
            .child(div().id("vehicle limits").flex().flex_col().flex_none().gap_2().max_h(px(280.)).overflow_y_scroll().follows_focus()
                .children(rows)
                .children(start.missing().into_iter().map(|m| div().flex_none().text_color(c(t.ink_2)).child(m))))
            .child(div().flex().flex_wrap().gap_2()
                .when(!chosen.is_empty(), |d| d.child(button(t, "take-included", SharedString::from(format!("Add {} included", chosen.len())), None, Kind::Quiet, cx.listener(|s, _, _, cx| s.take_included(cx)))))
                .child(button(t, "take-all-vehicle", SharedString::from(format!("Add all {}", start.limits.len())), None, Kind::Quiet, cx.listener(|s, _, _, cx| s.start_from_vehicle(cx))))))
    }

    fn show_others(&mut self, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.day {
            k.before.more = true;
        }
        cx.notify();
    }

    /// The strip above the empty box of the limits. None when there is nothing to take over.
    pub(crate) fn limits_strip(&self, k: &Flights, cx: &Context<Self>) -> Option<Div> {
        let t = &self.theme;
        let all = k.offered(cx);
        let first = *all.first()?;
        let take = |n: usize, p: &Place, words: &'static str| {
            let folder = p.folder.clone();
            button(t, ("use-limits", n), words, None, Kind::Quiet, cx.listener(move |s, _, _, cx| s.use_limits(&folder, cx)))
        };
        let strip = div().debug_selector(|| "limits-strip".into()).flex().flex_col().flex_none().gap_2().mx_2().mb_2().p_3().rounded(px(10.)).bg(c(t.surface_hover)).text_size(px(quarter_kit::scale::LABEL))
            .child(div().line_height(relative(1.45)).child(format!("No limits in this folder. {} has {}.", pilot::day_out::upper(&first.whence()), first.limits_text())));
        Some(if k.before.more {
            strip.children(all.iter().enumerate().map(|(n, p)| {
                let p: &Place = p;
                div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().truncate().child(p.says()))
                    .child(div().flex_none().text_color(c(t.ink_2)).child(p.limits_text()))
                    .child(take(n, p, "Use"))
            }))
        } else {
            strip.child(div().flex().gap_2().child(take(0, first, "Use these limits"))
                .when(all.len() > 1, |d| d.child(button(t, "other-limits", "Show others", None, Kind::Quiet, cx.listener(|s, _, _, cx| s.show_others(cx))))))
        })
    }

    /// Reads the next earlier folder and checks its logs against the limits of today, to find a good flight for the comparison.
    pub(crate) fn look_back(&mut self, cx: &mut Context<Self>) {
        let Some(k) = &mut self.day else { return };
        if let Some(n) = k.written.bad.first().map(|b| b.0) {
            return self.say(format!("Line {n} of the limits cannot be read. Correct or delete it first, so that the earlier flights are checked against every limit."), false, cx);
        }
        if k.reading() {
            return self.say("Logs are still being read. Wait until all are read, then look in the earlier folder.", false, cx);
        }
        let Some((folder, name)) = k.next_back().map(|p| (p.folder.clone(), p.name.clone())) else { return };
        let (limits, whole) = (k.written.limits.clone(), k.written.whole);
        let far: Arc<(AtomicUsize, AtomicUsize)> = Arc::default();
        (k.before.now, k.before.far) = (name.clone(), far.clone());
        let tried = folder.clone();
        // A changed limit or log lets this job go, so an answer that comes is of the limits as they stand.
        quarter_kit::work::run(self, |s| &mut s.looking, format!("Reading {name}"), cx, move |signal| {
            let each = |n: usize, of: usize| {
                far.0.store(n + 1, Ordering::Relaxed);
                far.1.store(of, Ordering::Relaxed);
            };
            earlier::read(&folder, &name, &limits, whole, &each, &|| signal.stopped())
        }, move |s, out, cx| {
            let Some(k) = &mut s.day else { return };
            match out {
                Ok(Some(b)) => {
                    k.before.tried.push(tried);
                    k.before.looked.push(b);
                    s.refresh_since();
                }
                // It was stopped: the page stays as it was.
                Ok(None) => {}
                Err(e) => {
                    k.before.tried.push(tried);
                    s.say(format!("{e}."), false, cx);
                }
            }
        });
    }

    /// Lets go of what earlier folders gave. The comparison is of today alone again.
    pub(crate) fn forget_back(&mut self) {
        self.looking = None;
        if let Some(k) = &mut self.day {
            k.before.looked.clear();
            k.before.tried.clear();
        }
    }

    /// Under a flight with no good one before it: which log is read, or the next folder to look in.
    pub(crate) fn back_offer(&self, k: &Flights, cx: &Context<Self>) -> Option<Div> {
        let t = &self.theme;
        if k.since.as_ref().is_none_or(|s| s.good.is_some() || s.itself_good) || k.written.limits.all.is_empty() {
            return None;
        }
        let row = div().flex().flex_none().items_center().gap_2().text_size(px(quarter_kit::scale::LABEL)).text_color(c(t.ink_2));
        if let Some(job) = &self.looking {
            let (n, of) = (k.before.far.0.load(Ordering::Relaxed), k.before.far.1.load(Ordering::Relaxed));
            let words = if of == 0 { format!("Reading {}…", k.before.now) } else { format!("Reading {}, log {n} of {of}", k.before.now) };
            return Some(row.debug_selector(|| "looking-back".into()).min_h(px(quarter_kit::scale::FORM_ROW)).child(busy_mark("pilot", 15., c(t.action), cx)).child(div().min_w_0().child(words))
                .when(job.may_stop(), |d| d.child(button(t, "stop-looking", "Stop", None, Kind::Quiet, cx.listener(|s, _, _, cx| {
                    s.looking = None;
                    cx.notify();
                })))));
        }
        Some(match k.next_back() {
            Some(p) => row.debug_selector(|| "look-back".into()).child(button(t, "look-back", SharedString::from(format!("Look in {} ({})", p.name, p.logs_text())), None, Kind::Quiet, cx.listener(|s, _, _, cx| s.look_back(cx)))),
            None if k.before.tried.is_empty() => row.child("Pilot found no earlier folder with logs, neither beside this one nor among the folders opened lately."),
            None => row.child("Pilot knows no other earlier folder to look in."),
        })
    }

    /// What was dropped on the window: a file, a folder, or the logs of one folder together.
    pub(crate) fn drop_in(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if let [one] = paths {
            return if one.is_dir() && Self::is_day(one) { self.open_dropped(one.clone(), cx) } else { self.read(one.clone(), cx) };
        }
        let logs: Vec<&PathBuf> = paths.iter().filter(|p| day::is_log(p) && !p.is_dir()).collect();
        if logs.is_empty() || paths.iter().any(|p| p.is_dir()) {
            return if paths.is_empty() { } else { self.say("Drop one file or one folder at a time. Only flight logs can be dropped together.", false, cx) };
        }
        // One log with the notes or the limits that lie beside it.
        if let [one] = logs.as_slice() {
            return self.read(one.to_path_buf(), cx);
        }
        let folders: BTreeSet<&Path> = logs.iter().filter_map(|p| p.parent()).collect();
        match folders.first() {
            Some(folder) if folders.len() == 1 => self.open_dropped(folder.to_path_buf(), cx),
            _ => self.say(format!("These logs are in {} folders. Put them in one folder, then drop that folder.", folders.len()), false, cx),
        }
    }

    /// Opens the folder, and says how many logs it has once that is known.
    fn open_dropped(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let again = folder.clone();
        if !self.may_go_then(cx, move |s, cx| s.open_dropped(again, cx)) { return }
        self.open_day(folder.clone(), cx);
        if let Some(k) = self.day.as_mut().filter(|k| k.folder == folder) {
            k.before.dropped = true;
        }
    }

    /// The example of a new flying day in one press, with the day before it.
    pub fn try_morning(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        let again = place.clone();
        if !self.may_go_then(cx, move |s, cx| s.try_morning(again, cx)) { return }
        match pilot::examples::morning_again(&place) {
            Ok(f) => {
                self.open_day(f.clone(), cx);
                if self.day.is_some() && self.notice.is_none() {
                    self.say(format!("Example data, not real flights. The files are in {}.", f.display()), true, cx);
                }
            }
            Err(e) => self.say(format!("{e}."), false, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use pilot::{day_out, examples};

    use super::*;
    use crate::day::Tab;

    fn place(name: &str) -> PathBuf {
        let place = std::env::temp_dir().join(format!("pilot-earlier-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        // As the engine names it: a temporary folder of a Mac is reached through a link.
        std::fs::canonicalize(&place).unwrap()
    }

    fn window(cx: &mut TestAppContext) -> (Entity<Pilot>, &mut VisualTestContext) {
        cx.update(|cx| quarter_kit::settings::init("Pilot", &[], cx));
        let (s, cx) = cx.add_window_view(|window, cx| Pilot::new(None, window, cx));
        // What was opened on this computer before is no part of a test.
        s.update(cx, |s, _| s.recent.clear());
        (s, cx)
    }

    /// The second of two days: the folder before it, its own, and the window with it open.
    fn morning<'a>(cx: &'a mut TestAppContext, place: &Path) -> (PathBuf, PathBuf, Entity<Pilot>, &'a mut VisualTestContext) {
        let now = examples::morning_again(place).unwrap();
        let (s, cx) = window(cx);
        s.update(cx, |s, cx| s.open_day(now.clone(), cx));
        cx.run_until_parked();
        (now.parent().unwrap().join(examples::DAYS[0]), now, s, cx)
    }

    fn head(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> (String, usize) {
        s.read_with(cx, |s, _| {
            let d = s.day.as_ref().unwrap().day.as_ref().unwrap();
            (day_out::headline(d), d.files.len())
        })
    }

    fn since(s: &Entity<Pilot>, cx: &mut VisualTestContext) -> pilot::since::Since {
        s.read_with(cx, |s, _| s.day.as_ref().unwrap().since.clone().expect("a flight is picked"))
    }

    #[gpui::test]
    fn the_limits_of_the_last_day_are_offered_and_count_only_after_a_click(cx: &mut TestAppContext) {
        let place = place("offer");
        let (before, now, s, cx) = morning(cx, &place);
        let theirs = std::fs::read(before.join(LIMITS)).unwrap();
        assert!(cx.debug_bounds("limits-strip").is_some(), "the strip is drawn");
        s.read_with(cx, |s, cx| {
            let k = s.day.as_ref().unwrap();
            assert_eq!(k.offered(cx).iter().map(|p| (p.name.as_str(), p.limits)).collect::<Vec<_>>(), [("2026-12-17", 8)]);
            assert!(k.limits.read(cx).text().is_empty() && !k.dirty(cx), "nothing is taken over by itself");
            assert!(k.day.as_ref().unwrap().verdicts.is_empty(), "and nothing is called checked");
        });
        s.update(cx, |s, cx| s.use_limits(&before, cx));
        cx.run_until_parked();
        assert_eq!(head(&s, cx).0, "1 of 8 checks failed. Failed: example-flight-3.ulg Altitude max: 24 m, limit ≤ 20 m");
        assert!(s.read_with(cx, |s, cx| { let k = s.day.as_ref().unwrap(); k.dirty(cx) && k.limits.read(cx).text().starts_with("# From 2026-12-17/limits.txt\n") }));
        assert!(cx.debug_bounds("limits-strip").is_none(), "the offer is gone with the empty box");
        assert!(!now.join(LIMITS).exists(), "written only by Save");
        s.update(cx, |s, cx| s.save_limits(cx));
        assert!(std::fs::read_to_string(now.join(LIMITS)).unwrap().starts_with("# From 2026-12-17/limits.txt\n"));
        assert_eq!(std::fs::read(before.join(LIMITS)).unwrap(), theirs, "the file of that day is as it was");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The person sees which folder and which day the limits are of, before and after the click.
    #[gpui::test]
    fn the_limits_of_an_earlier_folder_say_where_they_are_from(cx: &mut TestAppContext) {
        let place = place("whence");
        let (before, _, s, cx) = morning(cx, &place);
        s.read_with(cx, |s, cx| assert_eq!(s.day.as_ref().unwrap().offered(cx)[0].whence(), "the folder 2026-12-17"));
        s.update(cx, |s, cx| s.use_limits(&before, cx));
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.1 && n.0.starts_with("Added 8 limits from the folder 2026-12-17. Not saved yet"))));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The settings in the log of the second example day: 4 m/s, 3.5 V a cell, 6 satellites and 3 m.
    #[gpui::test]
    fn the_settings_of_the_vehicle_fill_the_empty_box_after_a_click(cx: &mut TestAppContext) {
        let place = place("vehicle");
        let (_, now, s, cx) = morning(cx, &place);
        assert!(cx.debug_bounds("vehicle-strip").is_some(), "the button is drawn");
        s.read_with(cx, |s, cx| assert!(s.day.as_ref().unwrap().limits.read(cx).text().is_empty(), "nothing is filled by itself"));
        s.update(cx, |s, cx| s.start_from_vehicle(cx));
        cx.run_until_parked();
        let lines: Vec<String> = s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect());
        assert_eq!(lines, ["Climb rate max <= 4 m/s", "Cell voltage min >= 3.5 V", "Satellites min >= 6", "GPS horizontal accuracy max <= 3 m"]);
        assert!(cx.debug_bounds("vehicle-strip").is_none(), "the offer is gone with the empty box");
        assert!(!now.join(LIMITS).exists(), "written only by Save");
        // What a person typed is never replaced.
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 50 m\n", cx));
            s.start_from_vehicle(cx);
        });
        s.read_with(cx, |s, cx| assert_eq!(s.day.as_ref().unwrap().limits.read(cx).text().trim(), "Altitude max <= 50 m"));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The list shows four limits and puts none of them into the box. Of two included ones, one is removed again. The box gets the
    /// other one, and names the three that were not included.
    #[gpui::test]
    fn only_the_included_settings_of_the_vehicle_are_added(cx: &mut TestAppContext) {
        let place = place("vehicle-list");
        let (_, now, s, cx) = morning(cx, &place);
        assert!(cx.debug_bounds("vehicle-list").is_none(), "the list opens after a click");
        s.update(cx, |s, cx| s.offer_vehicle(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("vehicle-list").is_some(), "the list is drawn");
        let text = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, cx| s.day.as_ref().unwrap().limits.read(cx).text().to_string());
        s.update(cx, |s, cx| s.take_included(cx));
        assert!(text(&s, cx).is_empty(), "nothing is included by itself");
        s.read_with(cx, |s, _| {
            let (start, _) = s.day.as_ref().unwrap().before.vehicle.as_ref().unwrap();
            assert_eq!(start.limits.len(), 4);
            assert!(start.limits[2].line == "Satellites min >= 6" && start.limits[2].from.starts_with("EKF2_REQ_NSATS = 6"), "{:?}", start.limits);
        });
        s.update(cx, |s, cx| {
            s.include(0, cx);
            s.include(2, cx);
            s.include(0, cx);
            s.take_included(cx);
        });
        cx.run_until_parked();
        let box_has = text(&s, cx);
        assert_eq!(box_has.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect::<Vec<_>>(), ["Satellites min >= 6"]);
        assert_eq!(box_has.matches("and not included").count(), 3, "{box_has}");
        assert!(cx.debug_bounds("vehicle-list").is_none() && !now.join(LIMITS).exists(), "written only by Save");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The failed flight has no good one before it today. The folder before has one, and today's result stays as it was.
    #[gpui::test]
    fn the_last_good_flight_is_found_in_the_folder_before(cx: &mut TestAppContext) {
        let place = place("back");
        let (before, _, s, cx) = morning(cx, &place);
        s.update(cx, |s, cx| {
            s.use_limits(&before, cx);
            s.set_tab(Tab::Since, cx);
        });
        cx.run_until_parked();
        assert!(since(&s, cx).good.is_none());
        assert!(cx.debug_bounds("look-back").is_some(), "the next folder is offered");
        let was = head(&s, cx);
        // Stopped: the page is as it was, and the folder is offered again.
        s.update(cx, |s, cx| {
            s.look_back(cx);
            assert!(s.looking.is_some());
            s.looking = None;
        });
        cx.run_until_parked();
        assert!(since(&s, cx).good.is_none() && s.read_with(cx, |s, _| s.day.as_ref().unwrap().next_back().is_some()));
        s.update(cx, |s, cx| s.look_back(cx));
        cx.run_until_parked();
        let found = since(&s, cx);
        assert_eq!(found.good_flight.as_deref(), Some("2026-12-17/example-flight-2.ulg"), "{found:#?}");
        assert!(found.from.is_some() && found.settings.iter().any(|c| c.name == "MC_ROLL_P"));
        assert_eq!(head(&s, cx), was, "the counts and the result are of today alone");
        assert!(cx.debug_bounds("look-back").is_none());
        // Another limit: that flight was not checked against it, so the comparison is gone.
        s.update(cx, |s, cx| {
            s.day.as_ref().unwrap().limits.clone().update(cx, |a, cx| a.set("Altitude max <= 19 m", cx));
            s.limits_changed(cx);
        });
        cx.run_until_parked();
        assert!(since(&s, cx).good.is_none() && s.read_with(cx, |s, _| s.day.as_ref().unwrap().before.looked.is_empty()));
        let _ = std::fs::remove_dir_all(&place);
    }

    #[gpui::test]
    fn the_logs_of_one_folder_open_it_and_those_of_two_open_nothing(cx: &mut TestAppContext) {
        let place = place("drop");
        let folder = examples::test_day(&place).unwrap();
        let logs: Vec<PathBuf> = (1..=3).map(|n| folder.join(format!("example-flight-{n}.ulg"))).collect();
        let far = place.join("other");
        std::fs::create_dir_all(&far).unwrap();
        std::fs::copy(&logs[0], far.join("4.ulg")).unwrap();
        let (s, cx) = window(cx);
        let said = |s: &Entity<Pilot>, cx: &mut VisualTestContext| s.read_with(cx, |s, _| s.notice.clone().map(|n| n.0).unwrap_or_default());
        s.update(cx, |s, cx| s.drop_in(&[logs[0].clone(), far.join("4.ulg")], cx));
        cx.run_until_parked();
        assert!(s.read_with(cx, |s, _| s.home && s.day.is_none() && s.open.is_none()));
        assert_eq!(said(&s, cx), "These logs are in 2 folders. Put them in one folder, then drop that folder.");
        s.update(cx, |s, cx| {
            s.notice = None;
            s.drop_in(&logs[..2], cx);
        });
        cx.run_until_parked();
        assert_eq!(head(&s, cx).1, 3, "the whole folder is opened, not two logs of it");
        assert_eq!(said(&s, cx), format!("Opened {} with its 3 logs.", folder.file_name().unwrap().to_string_lossy()));
        // One log opens as a flight, as before.
        s.update(cx, |s, cx| s.drop_in(&logs[..1], cx));
        cx.run_until_parked();
        assert_eq!(s.read_with(cx, |s, _| s.open.as_ref().map(|o| o.title.clone())).as_deref(), Some("example-flight-1.ulg"));
        let _ = std::fs::remove_dir_all(&place);
    }

    #[gpui::test]
    fn the_example_of_a_new_day_opens_in_one_press(cx: &mut TestAppContext) {
        let place = place("press");
        let (s, cx) = window(cx);
        s.update(cx, |s, cx| s.try_morning(place.join("examples"), cx));
        assert!(s.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.1 && n.0.starts_with("Example data, not real flights."))));
        cx.run_until_parked();
        assert!(cx.debug_bounds("limits-strip").is_some());
        let _ = std::fs::remove_dir_all(&place);
    }
}
