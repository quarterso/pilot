//! Round 9, row 132: `pilot sources`. The folders are MADE BY THIS TEST. SHA-256 worked a second way (python3, hashlib):
//!   "abc"      ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
//!   ""         e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
//!   "hello\n"  5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03
//!   "hello\r\n" cd2eca3535741f27a8ae40c31b0c41d4057a7a7b912b33b9aed86485d1c84676
//!   "abd"      a52d159f262b2c6ddb724a61840befc36eb30c88877a4030b65cbe86298449c9
//!   3000000 bytes, byte i = i mod 251: 4d3870d4655ed773027a713ea136507d22e076248e0e9cc920a996039653b76f
//! The source folder S: a.c "abc"; sub/b.h ""; sub/deep/c.txt "hello\n"; the paths are kept in the order a.c, sub/b.h, sub/deep/c.txt.

mod round9_common;
use round9_common::*;
use std::path::Path;

const CMD: &[&str] = &["sources"];
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const HELLO: &str = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";

fn source() -> std::path::PathBuf {
    let d = folder();
    put(&d, &[("S/a.c", "abc"), ("S/sub/b.h", ""), ("S/sub/deep/c.txt", "hello\n")]);
    d
}

fn manifest(files: &[(&str, &str, usize)]) -> String {
    let mut s = String::from("# Pilot manifest of source files. Hash (SHA-256), size in bytes and path (with /) of each file.\n");
    for (h, p, n) in files {
        s += &format!("File: {h} | {n} | {p}\n");
    }
    s + &format!("End: {}\n", files.len())
}

#[test]
fn keep_writes_the_manifest_and_a_copy_that_match_by_hand() {
    let d = source();
    let (code, words, j) = once(&d, CMD, &["keep", "S", "K"]);
    assert_eq!(code, Some(0), "{words}");
    let want = manifest(&[(ABC, "a.c", 3), (EMPTY, "sub/b.h", 0), (HELLO, "sub/deep/c.txt", 6)]);
    assert_eq!(std::fs::read_to_string(d.join("K/manifest.txt")).unwrap(), want);
    assert_eq!(std::fs::read_to_string(d.join("K/copy/a.c")).unwrap(), "abc");
    assert_eq!(std::fs::read_to_string(d.join("K/copy/sub/deep/c.txt")).unwrap(), "hello\n");
    assert_eq!(j["bytes"], 9);
    assert_eq!(j["files"][2]["sha256"], HELLO);
    assert!(words.contains(ABC), "{words}");
    // A check of the same folder: nothing differs.
    let (code, words, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["result"], "same");
    assert_eq!(j["same"], 3);
    // The words say it too.
    let o = ask(&d, CMD, &["check", "K", "S"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("nothing differs"), "{}", String::from_utf8_lossy(&o.stdout));
}

#[test]
fn a_changed_a_missing_and_a_new_file_are_each_named() {
    let d = source();
    assert_eq!(once(&d, CMD, &["keep", "S", "K"]).0, Some(0));
    std::fs::write(d.join("S/a.c"), "abd").unwrap();
    std::fs::remove_file(d.join("S/sub/b.h")).unwrap();
    std::fs::write(d.join("S/new.rs"), "x").unwrap();
    let (code, words, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(1), "{words}");
    assert_eq!(j["result"], "different");
    assert_eq!(j["changed"][0]["path"], "a.c");
    assert_eq!(j["changed"][0]["was"], ABC);
    assert_eq!(j["changed"][0]["now"], "a52d159f262b2c6ddb724a61840befc36eb30c88877a4030b65cbe86298449c9");
    assert_eq!(j["missing"][0], "sub/b.h");
    assert_eq!(j["new"][0], "new.rs");
    assert_eq!(j["same"], 1);
    let o = ask(&d, CMD, &["check", "K", "S"]);
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(o.status.code(), Some(1));
    assert!(out.contains("CHANGED  a.c: was ba7816bf") && out.contains("MISSING  sub/b.h") && out.contains("NEW      new.rs"), "{out}");
    // A change back is the same again; a line break of another kind is a change.
    std::fs::write(d.join("S/a.c"), "abc").unwrap();
    std::fs::write(d.join("S/sub/b.h"), "").unwrap();
    std::fs::remove_file(d.join("S/new.rs")).unwrap();
    assert_eq!(once(&d, CMD, &["check", "K", "S"]).0, Some(0));
    std::fs::write(d.join("S/sub/deep/c.txt"), "hello\r\n").unwrap();
    let (code, _, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(1));
    assert_eq!(j["changed"][0]["now"], "cd2eca3535741f27a8ae40c31b0c41d4057a7a7b912b33b9aed86485d1c84676");
    // A file that is replaced by a folder: the file is missing, what is in the folder is new.
    std::fs::remove_file(d.join("S/a.c")).unwrap();
    std::fs::create_dir(d.join("S/a.c")).unwrap();
    std::fs::write(d.join("S/a.c/inner"), "z").unwrap();
    let (code, _, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(1));
    assert_eq!(j["missing"][0], "a.c");
    assert_eq!(j["new"][0], "a.c/inner");
}

#[test]
fn the_kept_copy_is_held_against_the_manifest_too() {
    let d = source();
    assert_eq!(once(&d, CMD, &["keep", "S", "K"]).0, Some(0));
    std::fs::write(d.join("K/copy/a.c"), "tampered").unwrap();
    std::fs::remove_file(d.join("K/copy/sub/b.h")).unwrap();
    let (code, words, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(1), "{words}");
    assert_eq!(j["changed"].as_array().unwrap().len(), 0, "the source is as it was");
    assert_eq!(j["copy_damaged"][0]["path"], "a.c");
    assert_eq!(j["copy_damaged"][0]["why"], "no longer matches the manifest");
    assert_eq!(j["copy_damaged"][1]["why"], "is gone or cannot be read");
}

#[test]
fn a_large_binary_file_and_a_skipped_name() {
    let d = folder();
    let big: Vec<u8> = (0..3_000_000usize).map(|i| (i % 251) as u8).collect();
    std::fs::create_dir_all(d.join("S/.git")).unwrap();
    std::fs::create_dir_all(d.join("S/src")).unwrap();
    std::fs::write(d.join("S/src/blob.bin"), &big).unwrap();
    std::fs::write(d.join("S/.git/HEAD"), "ref").unwrap();
    std::fs::write(d.join("S/readme"), "r").unwrap();
    let (code, words, j) = once(&d, CMD, &["keep", "S", "K", "--skip", ".git"]);
    assert_eq!(code, Some(0), "{words}");
    assert_eq!(j["files"].as_array().unwrap().len(), 2);
    assert_eq!(j["files"][1]["sha256"], "4d3870d4655ed773027a713ea136507d22e076248e0e9cc920a996039653b76f");
    assert_eq!(j["files"][1]["size"], 3_000_000);
    assert!(std::fs::read_to_string(d.join("K/manifest.txt")).unwrap().contains("Skip: .git\n"));
    assert_eq!(std::fs::read(d.join("K/copy/src/blob.bin")).unwrap(), big);
    // A check leaves out the same, so a change in .git is not new; a change in the binary file is seen.
    std::fs::write(d.join("S/.git/HEAD"), "other").unwrap();
    assert_eq!(once(&d, CMD, &["check", "K", "S"]).0, Some(0));
    let mut big2 = big.clone();
    big2[2_999_999] ^= 1;
    std::fs::write(d.join("S/src/blob.bin"), &big2).unwrap();
    let (code, _, j) = once(&d, CMD, &["check", "K", "S"]);
    assert_eq!(code, Some(1));
    assert_eq!(j["changed"][0]["path"], "src/blob.bin");
    assert_eq!(j["changed"][0]["now_size"], 3_000_000);
}

#[cfg(unix)]
#[test]
fn a_link_is_refused_and_nothing_is_kept() {
    let d = source();
    std::os::unix::fs::symlink(d.join("S/a.c"), d.join("S/link")).unwrap();
    let (code, words, _) = once(&d, CMD, &["keep", "S", "K"]);
    assert_eq!(code, Some(2), "{words}");
    assert!(words.contains("is a link"), "{words}");
    assert!(!d.join("K").exists(), "something was written");
    assert_eq!(once(&d, CMD, &["keep", "S", "K", "--skip", "link"]).0, Some(0));
}

#[test]
fn bad_input_ends_with_2_and_writes_nothing() {
    let d = source();
    std::fs::create_dir(d.join("E")).unwrap();
    std::fs::create_dir(d.join("S/inner")).unwrap();
    let two = |args: &[&str]| once(&d, CMD, args);
    for (what, args) in [
        ("no sub-command", vec!["S", "K"]),
        ("an unknown sub-command", vec!["hash", "S", "K"]),
        ("keep with one folder", vec!["keep", "S"]),
        ("keep with three", vec!["keep", "S", "K", "J"]),
        ("a source that is not a folder", vec!["keep", "S/a.c", "K"]),
        ("a source that is not there", vec!["keep", "gone", "K"]),
        ("a keep that is there already", vec!["keep", "S", "E"]),
        ("a keep inside the source", vec!["keep", "S", "S/inner/K"]),
        ("a keep whose folder is not there", vec!["keep", "S", "nowhere/K"]),
        ("an empty source", vec!["keep", "E", "K2"]),
        ("a skip with a slash", vec!["keep", "S", "K3", "--skip", "a/b"]),
        ("an unknown flag", vec!["keep", "S", "K4", "--wrong"]),
        ("a check with one folder", vec!["check", "K"]),
        ("a check of a keep that is not there", vec!["check", "gone", "S"]),
        ("a check against a folder that is not there", vec!["check", "E", "gone"]),
        ("a skip with a check", vec!["check", "E", "S", "--skip", "x"]),
    ] {
        let (code, words, _) = two(&args);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(words.trim().len() > 10, "{what}: no reason");
    }
    for k in ["K", "K2", "K3", "K4"] {
        assert!(!d.join(k).exists(), "{k} was written");
    }
}

#[test]
fn a_manifest_that_is_cut_or_wrong_is_refused() {
    let good = manifest(&[(ABC, "a.c", 3), (EMPTY, "sub/b.h", 0)]);
    let cases: Vec<(&str, String)> = vec![
        ("no End line (it may be cut)", good.replace("End: 2\n", "")),
        ("an End that counts more", good.replace("End: 2", "End: 3")),
        ("a file line lost", good.replace(&format!("File: {EMPTY} | 0 | sub/b.h\n"), "")),
        ("something after End", good.clone() + &format!("File: {HELLO} | 6 | z\n")),
        ("a hash of 63 letters", good.replacen(ABC, &ABC[..63], 1)),
        ("a hash with a capital letter", good.replacen(ABC, &ABC.to_uppercase(), 1)),
        ("a size that is no number", good.replace("| 3 |", "| three |")),
        ("a size with a decimal comma", good.replace("| 3 |", "| 3,5 |")),
        ("a path that goes out of the folder", good.replace("| a.c", "| ../a.c")),
        ("a path from the root", good.replace("| a.c", "| /a.c")),
        ("an empty path", good.replace("| a.c", "| ")),
        ("a path written twice", good.replace("sub/b.h", "a.c")),
        ("a line that is not known", good.replace("End: 2", "Hash: 1\nEnd: 2")),
        ("an empty file", String::new()),
        ("only End", "End: 0\n".to_string()),
    ];
    for (what, text) in cases {
        let d = source();
        put(&d, &[("K/manifest.txt", &text)]);
        let (code, words, _) = once(&d, CMD, &["check", "K", "S"]);
        assert_eq!(code, Some(2), "{what}: {words}");
        assert!(!words.contains("CHANGED") && !words.contains("nothing differs"), "{what}: a verdict with a bad manifest: {words}");
        assert!(Path::new(&d).join("S/a.c").exists());
    }
}
