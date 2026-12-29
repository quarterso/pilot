//! A command that does not exist, or lacks its file, must not end as if all were well: scripts and agents read the exit code.

use std::process::Command;

#[test]
fn a_command_that_is_not_there_ends_with_2_and_says_what_there_is() {
    for words in [&["day", "flights-of-monday"][..], &["flights"], &["flight"], &["plane"], &["compere", "a.ulg", "b.ulg"]] {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(words).output().unwrap();
        let said = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{words:?}");
        assert!(o.stdout.is_empty() && said.contains("pilot flights"), "{words:?}: {said}");
    }
    for words in [&[][..], &["--help"]] {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(words).output().unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("pilot flights"), "{words:?}");
    }
}

/// What is wrong stands first, and only that command below it: the whole help pushed the line out of the terminal.
#[test]
fn a_wrong_word_is_answered_with_its_command_only() {
    for (words, says, usage) in [
        (&["compare", "a.ulg", "b.ulg", "--jsno"][..], "unknown flag --jsno", "usage: pilot compare "),
        (&["compare", "a.ulg"], "want two logs, A and B", "usage: pilot compare "),
        (&["report", "a.ulg", "b.ulg"], "b.ulg is not supported: OUT must end with .html or .md", "usage: pilot report "),
        (&["rate"], "pilot rate: a file or an option is missing.", "usage: pilot rate "),
        (&["compere", "a.ulg"], "There is no command \"compere\".", "usage: pilot COMMAND ..."),
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(words).output().unwrap();
        let said = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.code() == Some(2) && o.stdout.is_empty(), "{words:?}: {said}");
        assert_eq!(said.lines().next(), Some(says), "{words:?}: {said}");
        assert!(said.contains(usage) && said.lines().filter(|l| l.starts_with("usage: pilot ")).all(|l| l.starts_with(usage)), "{words:?}: {said}");
        assert!(said.lines().count() < 40, "{words:?}: {said}");
    }
}

/// A report that is there already may have been handed in: `pilot report` does not write over it.
#[test]
fn a_report_that_is_there_is_not_written_over() {
    let dir = std::env::temp_dir().join(format!("pilot-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (log, out) = (dir.join("a.ulg"), dir.join("report.html"));
    std::fs::write(&log, pilot::sample::flight(6.5, 18., false)).unwrap();
    std::fs::write(&out, "handed in").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(["report", log.to_str().unwrap(), out.to_str().unwrap()]).output().unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "handed in", "the report was written over");
    assert_eq!(o.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}
