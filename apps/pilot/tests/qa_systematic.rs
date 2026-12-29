//! Systematic faults, found by reading all six apps for the mistakes that Voltage had. Each test is red while the fault is open.

use pilot::day::{day, limits, Answer};

fn run(name: &str, log: &str, text: &str) -> (i32, Vec<Answer>) {
    let dir = std::env::temp_dir().join(format!("pilot-qasys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.csv"), log).unwrap();
    let d = day(&dir, limits(text).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    (d.exit(), d.verdicts.iter().map(|v| v.answer.clone()).collect())
}

fn rows(n: usize, f: impl Fn(usize) -> String) -> String {
    (0..n).fold("time,alt_m,speed\n".to_string(), |s, i| s + &f(i))
}

// (b) The log was cut inside its last number: 125 m was written, 12 was kept, and a log that is whole without its last line
// end looks whole. The limit is 100 m.
#[test]
fn a_log_cut_inside_its_last_number_is_no_pass() {
    let whole = rows(30, |i| format!("{i},1,{}\n", if i == 29 { 125 } else { 50 })).replacen("alt_m,speed", "speed,alt_m", 1);
    let (code, _) = run("whole", &whole, "over the whole log\nalt_m max <= 100 m");
    assert_eq!(code, 3);
    let cut = rows(30, |i| if i == 29 { format!("{i},1,12") } else { format!("{i},1,50\n") }).replacen("alt_m,speed", "speed,alt_m", 1);
    let (code, answers) = run("cut", &cut, "over the whole log\nalt_m max <= 100 m");
    assert_ne!(code, 0, "{answers:?}");
}

