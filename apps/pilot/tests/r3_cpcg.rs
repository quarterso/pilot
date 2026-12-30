//! Row 81, centre of gravity and centre of pressure as the design changes. The sample rocket by Barrowman, with python3 from the
//! numbers of its file: radius 20.8 mm, an ogive nose of 120 mm (push 2 at 55.454 mm), and three fins (root 65, tip 35, sweep 35, height 42 mm)
//! whose root begins 515 mm from the tip, at Mach 0.3: push 6.96742 at 543.625 mm. Together 434.748 mm. With fins 50 mm high the
//! push is 9.21559 and the centre 456.573 mm.

mod round9_common;
use round9_common::*;

fn design() -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/first-rocket.ork")).unwrap()
}

fn go(design: &str, more: &[&str]) -> (Option<i32>, String, serde_json::Value) {
    run(&["cpcg"], &[("r.ork", design)], &[&["r.ork"][..], more].concat())
}

fn part<'a>(j: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    j["parts"].as_array().unwrap().iter().find(|p| p["part"] == name).unwrap()
}

fn f(v: &serde_json::Value) -> f64 {
    v.as_f64().unwrap()
}


#[test]
fn ten_grams_at_a_part_do_what_the_table_says() {
    let (_, _, j) = go(&design(), &["--set", "Flight computer | mass | 32 g"]);
    let (now, after) = (&j["now"], &j["after"]);
    let told = f(&part(now, "Flight computer")["calibers_for_10_g"]);
    assert!(told > 0., "weight in front makes it more stable");
    close(&after["calibers_full"], f(&now["calibers_full"]) + told, 1e-6);
    assert!(f(&part(now, "Fins")["calibers_for_10_g"]) < 0.);
}

