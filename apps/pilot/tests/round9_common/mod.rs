//! What the tests of round 9 share: a folder for each call, the program run in it, words and --json that must end the same way.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

pub fn folder() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("pilot-round9-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    // Windows gives the number of a program that ended to a new one soon, and its files may still lie here.
    if d.exists() {
        std::fs::remove_dir_all(&d).unwrap();
    }
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn put(d: &Path, files: &[(&str, &str)]) {
    for (n, c) in files {
        if let Some(p) = Path::new(n).parent() {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        std::fs::write(d.join(n), c).unwrap();
    }
}

pub fn ask(d: &Path, cmd: &[&str], args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pilot")).args(cmd).args(args).current_dir(d).output().unwrap()
}

/// Words and --json of one command, in one folder that holds `files`. (Words, then JSON: for a command that only reads.)
pub fn run(cmd: &[&str], files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String, Value) {
    let d = folder();
    put(&d, files);
    let (w, j) = (ask(&d, cmd, args), ask(&d, cmd, &[args, &["--json"]].concat()));
    assert_eq!(w.status.code(), j.status.code(), "words and json end differently");
    (w.status.code(), String::from_utf8_lossy(&w.stdout).into_owned() + &String::from_utf8_lossy(&w.stderr), serde_json::from_slice(&j.stdout).unwrap_or(Value::Null))
}

/// One run only, with its --json: for a command that writes a file.
pub fn once(d: &Path, cmd: &[&str], args: &[&str]) -> (Option<i32>, String, Value) {
    let o = ask(d, cmd, &[args, &["--json"]].concat());
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr), serde_json::from_slice(&o.stdout).unwrap_or(Value::Null))
}

pub fn close(a: &Value, b: f64, tol: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("{a} is no number"));
    assert!((a - b).abs() <= tol, "{a} is not {b} (within {tol})");
}

pub fn check<'a>(j: &'a Value, name: &str) -> &'a Value {
    j["checks"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no check {name} in {j}"))
}

/// Every one of these must end with 2 and say a reason, and never a verdict. Each case: what is wrong, the text of the file
/// `fname`, and the arguments.
pub fn refused(cmd: &[&str], fname: &str, cases: Vec<(&str, String, Vec<&str>)>) {
    assert!(cases.len() >= 12, "at least 12 kinds of bad input");
    for (what, text, args) in cases {
        let (code, words, _) = run(cmd, &[(fname, text.as_str())], &args);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("PASS") && !words.contains("FAIL"), "{what}: a verdict with bad input: {words}");
        assert!(words.trim().len() > 10, "{what}: no reason given");
    }
}
