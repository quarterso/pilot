//! Scale work M3: one log over the limit is refused by its size, before any of it is read. The file is sparse.

#[test]
fn a_log_over_the_limit_is_refused_with_both_numbers() {
    let f = std::env::temp_dir().join(format!("pilot-limit-{}.ulg", std::process::id()));
    std::fs::File::create(&f).unwrap().set_len(pilot::LARGEST_FILE + 1).unwrap();
    let why = pilot::log::read_path(&f, None).map(|_| ()).unwrap_err().to_string();
    std::fs::remove_file(&f).ok();
    assert!(why.contains("it is 2049 MB") && why.contains("limit of 2048 MB"), "{why}");
}
