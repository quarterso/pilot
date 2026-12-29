//! Every command answers `--help` with one example that it can take, and does nothing else then.

mod round9_common;
use round9_common::*;

/// The exit code, and what stands on the two outputs.
fn said(args: &[&str]) -> (Option<i32>, String, String) {
    let o = ask(&folder(), &[], args);
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn every_command_has_a_help_with_one_example() {
    let usage = said(&["--help"]).1;
    let mut commands: Vec<&str> = usage.lines().filter_map(|l| l.strip_prefix("usage: pilot ")).filter_map(|l| l.split(' ').next()).collect();
    commands.sort_unstable();
    commands.dedup();
    assert!(commands.len() > 100, "{commands:?}");
    for c in commands {
        let (code, out, err) = said(&[c, "--help"]);
        assert_eq!(code, Some(0), "{c}: {err}");
        assert!(err.is_empty(), "{c}: {err}");
        let (text, example) = out.split_once("\nExample:\n").unwrap_or_else(|| panic!("no example for {c}: {out}"));
        assert_eq!(example.trim().lines().count(), 1, "{c}: {example}");
        assert!(example.trim().starts_with(&format!("pilot {c} ")), "{c}: {example}");
        assert!(text.contains(&format!("pilot {c} ")), "{c}: {text}");
        // Its options are those that the help names.
        for option in example.split_whitespace().filter(|w| w.starts_with("--")) {
            assert!(text.contains(option), "{c}: {option} is not in {text}");
        }
        assert_eq!(said(&["help", c]).1, out, "{c}");
    }
}

#[test]
fn help_after_other_words_writes_nothing() {
    let d = folder();
    put(&d, &[("a.csv", "time,alt\n0,1\n1,2\n")]);
    let o = ask(&d, &["derive"], &["a.csv", "--let", "h = alt * 2", "--out", "b.csv", "--help"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!d.join("b.csv").exists());
}

/// A word that is no command must not look like one.
#[test]
fn a_command_that_is_not_there_has_no_help() {
    for words in [&["compere", "--help"][..], &["help", "compere"]] {
        let (code, out, err) = said(words);
        assert_eq!(code, Some(2), "{words:?}");
        assert!(out.is_empty() && err.contains("pilot flights"), "{words:?}: {err}");
    }
}
