//! What a person did here and could lose: the steps that can be taken back, and the one question that is asked before
//! something typed goes.

use gpui::{Context, Entity};
use pilot::signoff::Names;
use quarter_kit::input::Input;

use crate::state::Pilot;

/// The steps of one page, back and forth.
pub struct History<T> {
    back: Vec<T>,
    again: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History { back: vec![], again: vec![] }
    }
}

impl<T> History<T> {
    /// Keeps how it was before a change. What was taken back before that is no step any more.
    pub fn push(&mut self, was: T) {
        self.back.push(was);
        if self.back.len() > 300 {
            self.back.remove(0);
        }
        self.again.clear();
    }

    /// Goes one step back, or forth, and keeps how it is now for the other way.
    pub fn go(&mut self, forth: bool, now: impl FnOnce() -> T) -> Option<T> {
        let (from, to) = if forth { (&mut self.again, &mut self.back) } else { (&mut self.back, &mut self.again) };
        let to_be = from.pop()?;
        to.push(now());
        Some(to_be)
    }
}

/// What can be lost on a page, and the sentence that asks. Each says what there is to do, and only what works there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    Limits,
    /// What was typed as the next step of a day.
    Step,
    LimitsAndStep,
    /// Who signs a day or a balance sheet, typed and in no file.
    Names,
    LimitsAndNames,
    StepAndNames,
    LimitsStepAndNames,
    Aircraft,
    AircraftAndNames,
    Rocket,
    /// They are in no file of a rocket, so nothing can save them.
    Conditions,
    RocketAndConditions,
    Checklist,
    Record,
    ChecklistAndRecord,
    Entry,
    /// A note that stands in its box beside a flight and is not kept yet.
    Note,
}

impl Loss {
    pub const ALL: [Loss; 17] = [Loss::Limits, Loss::Step, Loss::LimitsAndStep, Loss::Names, Loss::LimitsAndNames, Loss::StepAndNames, Loss::LimitsStepAndNames, Loss::Aircraft, Loss::AircraftAndNames, Loss::Rocket, Loss::Conditions, Loss::RocketAndConditions, Loss::Checklist, Loss::Record, Loss::ChecklistAndRecord, Loss::Entry, Loss::Note];

    /// Two things that go together are asked about together: one answer must not drop what was not named.
    pub fn of(first: Option<Loss>, second: Option<Loss>) -> Option<Loss> {
        match (first, second) {
            (Some(Loss::Limits), Some(Loss::Step)) => Some(Loss::LimitsAndStep),
            (Some(Loss::Limits), Some(Loss::Names)) => Some(Loss::LimitsAndNames),
            (Some(Loss::Step), Some(Loss::Names)) => Some(Loss::StepAndNames),
            (Some(Loss::LimitsAndStep), Some(Loss::Names)) => Some(Loss::LimitsStepAndNames),
            (Some(Loss::Aircraft), Some(Loss::Names)) => Some(Loss::AircraftAndNames),
            (Some(Loss::Rocket), Some(Loss::Conditions)) => Some(Loss::RocketAndConditions),
            (Some(Loss::Checklist), Some(Loss::Record)) => Some(Loss::ChecklistAndRecord),
            (a, b) => a.or(b),
        }
    }

    /// What the question names: "Save this aircraft?".
    pub fn what(self) -> &'static str {
        match self {
            Loss::Limits => "the limits",
            Loss::Step => "the next step",
            Loss::LimitsAndStep => "the limits and the next step",
            Loss::Names => "the signer names",
            Loss::LimitsAndNames => "the limits and the signer names",
            Loss::StepAndNames => "the next step and the signer names",
            Loss::LimitsStepAndNames => "the limits, the next step and the signer names",
            Loss::Aircraft => "this aircraft",
            Loss::AircraftAndNames => "this aircraft and the signer names",
            Loss::Rocket => "this rocket",
            Loss::Conditions => "the launch conditions",
            Loss::RocketAndConditions => "this rocket and its launch conditions",
            Loss::Checklist => "this checklist",
            Loss::Record => "this record",
            Loss::ChecklistAndRecord => "this checklist and its record",
            Loss::Entry => "the logbook entry",
            Loss::Note => "the note",
        }
    }
}

/// The name from a save dialog with its ending. The dialog asked only about the name as it was typed: when the ending
/// makes it the name of a file that is there, that file is not written over without a question.
pub fn with_end(path: std::path::PathBuf, ext: &str) -> Result<std::path::PathBuf, String> {
    let to = quarter_kit::save::with_extension(path.clone(), ext);
    if to != path && to.exists() {
        return Err(format!("{} already exists. Choose a different name.", to.display()));
    }
    Ok(to)
}

/// The names of a page from its signer boxes and from the file as it is now: see [`pilot::signoff::merged`]. A box that
/// nobody changed here is given the name of the file, so that the window shows what the page says.
pub fn signers(boxes: &[Entity<Input>; 3], shown: &mut [String; 3], file: &Names, cx: &mut Context<Pilot>) -> Names {
    let typed = std::array::from_fn(|i| boxes[i].read(cx).text().trim().to_string());
    let names = pilot::signoff::merged(file, shown, &typed);
    for (i, b) in boxes.iter().enumerate() {
        if typed[i] == shown[i] && typed[i] != names[i].0 {
            b.update(cx, |b, cx| b.set(&names[i].0, cx));
            shown[i] = names[i].0.clone();
        }
    }
    names
}

/// What a way out of a page does when something on it would be lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Nothing to lose, or Don't save was the answer: go.
    Go,
    /// Put the question: Save, Don't save, Cancel.
    Ask,
    /// The question is on the screen already. Nothing leaves until it is answered: a second click, or a key pressed
    /// twice, is no answer.
    Wait,
}

/// `let_go` is true only while the answer Don't save is being carried out. `asking` is true while the question stands.
pub fn way(loss: Option<Loss>, let_go: bool, asking: bool) -> Way {
    match loss {
        None => Way::Go,
        Some(_) if let_go => Way::Go,
        Some(_) if asking => Way::Wait,
        Some(_) => Way::Ask,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_back_and_forth() {
        let mut h = History::default();
        let mut now = 0;
        for next in [1, 2, 3] {
            h.push(now);
            now = next;
        }
        let mut go = |forth, now: &mut i32| { if let Some(x) = h.go(forth, || *now) { *now = x } *now };
        assert_eq!([go(false, &mut now), go(false, &mut now), go(true, &mut now), go(true, &mut now), go(true, &mut now)], [2, 1, 2, 3, 3]);
        // A new change after going back ends what was ahead.
        assert_eq!(go(false, &mut now), 2);
        h.push(now);
        now = 9;
        assert_eq!((h.go(true, || now), h.go(false, || now)), (None, Some(2)));
    }

    #[test]
    fn a_question_is_never_answered_by_asking_again() {
        for l in Loss::ALL {
            assert_eq!(way(None, false, false), Way::Go, "nothing to lose");
            assert_eq!(way(Some(l), false, false), Way::Ask);
            // Asked, and the same way tried again before an answer, however soon or late: it waits.
            assert_eq!(way(Some(l), false, true), Way::Wait, "{l:?}");
            // Only Don't save lets it through.
            assert_eq!(way(Some(l), true, true), Way::Go);
        }
    }

    #[test]
    fn an_ending_never_leads_onto_a_file_that_is_there() {
        let dir = std::env::temp_dir().join(format!("pilot-end-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("motors.ork"), "mine").unwrap();
        // The kit now gives such a name a number (audit H8, kit part), so Pilot's own refusal is the second guard. Either way
        // the file that is there is never the one written.
        match with_end(dir.join("motors"), "ork") {
            Ok(to) => assert!(to != dir.join("motors.ork") && !to.exists(), "typed without its ending: {}", to.display()),
            Err(e) => assert!(e.contains("already exists"), "{e}"),
        }
        assert_eq!(with_end(dir.join("motors.ork"), "ork").unwrap(), dir.join("motors.ork"), "the dialog asked about this one itself");
        assert_eq!(with_end(dir.join("other"), "ork").unwrap(), dir.join("other.ork"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_losses_are_named_together() {
        assert_eq!(Loss::of(Some(Loss::Limits), Some(Loss::Step)), Some(Loss::LimitsAndStep));
        assert_eq!(Loss::of(Some(Loss::Rocket), Some(Loss::Conditions)), Some(Loss::RocketAndConditions));
        for first in [Loss::Limits, Loss::Step, Loss::LimitsAndStep, Loss::Aircraft] {
            let both = Loss::of(Some(first), Some(Loss::Names)).unwrap();
            assert!(both != first && both.what().ends_with("the signer names"), "{first:?}");
        }
        assert_eq!(Loss::of(Some(Loss::Checklist), Some(Loss::Record)), Some(Loss::ChecklistAndRecord));
        assert_eq!([Loss::of(None, Some(Loss::Record)), Loss::of(Some(Loss::Rocket), None), Loss::of(None, None)], [Some(Loss::Record), Some(Loss::Rocket), None]);
        assert!(Loss::RocketAndConditions.what().contains("launch conditions") && Loss::ChecklistAndRecord.what().contains("record"));
    }

    /// Every function that puts another page in front asks first, whichever button, key, dialog or tile it comes from.
    #[test]
    fn every_way_out_asks() {
        let files = [include_str!("state.rs"), include_str!("day.rs"), include_str!("plane.rs"), include_str!("rocket.rs"), include_str!("check.rs"), include_str!("book.rs"), include_str!("earlier.rs")].map(|f| f.split("#[cfg(test)]").next().unwrap_or_default()).join("\n");
        for f in ["pub fn read(", "pub fn open_day(", "pub fn open_book(", "pub fn first_check(", "pub fn first_plane(", "pub fn first_rocket(", "pub fn open_sample(", "pub fn try_test_day(", "pub fn try_morning(", "pub fn try_loops(", "pub fn try_raw(", "fn open_dropped(", "fn go_home("] {
            assert_eq!(files.matches(f).count(), 1, "{f}");
            let body = files.split(f).nth(1).unwrap_or_else(|| panic!("{f} is not there"));
            // The guard is the first line, or the second after a `let again = ...` that it needs.
            let first: String = body.split("{\n").nth(1).unwrap().lines().take(2).collect();
            assert!(first.contains("!self.may_go_then(cx"), "{f} begins with {first}");
        }
        // The button with the name of the page is such a way too, and it is the same one everywhere.
        let view = include_str!("view.rs");
        assert!(!view.contains("s.home = true") && !view.contains("(s.home"), "the start page is reached by go_home only");
    }
}
