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
fn both_centers_move_as_barrowman_and_the_lever_say() {
    let (code, words, j) = go(&design(), &["--set", "Fins | height | 50 mm"]);
    assert_eq!(code, Some(0), "{words}");
    let (now, after) = (&j["now"], &j["after"]);
    close(&part(now, "Nose")["push"], 2., 1e-6);
    close(&part(now, "Nose")["push_at_m"], 0.055454, 1e-5);
    close(&part(now, "Fins")["push"], 6.967424, 1e-4);
    close(&part(now, "Fins")["push_at_m"], 0.543625, 1e-6);
    close(&now["cp_m"], 0.434748, 1e-5);
    close(&after["cp_m"], 0.456573, 1e-5);
    // The fins weigh 630 kg/m3 x 2 mm x 3 x 50 mm x height: 7.938 g and 9.45 g. The centre of gravity moves with them.
    let (a, b) = (part(now, "Fins"), part(after, "Fins"));
    close(&a["mass_kg"], 0.007938, 1e-6);
    close(&b["mass_kg"], 0.00945, 1e-6);
    let (m, g) = (f(&now["mass_kg"]), f(&now["cg_full_m"]));
    let moved = (m * g - f(&a["mass_kg"]) * f(&a["cg_m"]) + f(&b["mass_kg"]) * f(&b["cg_m"])) / (m + 0.001512);
    close(&after["cg_full_m"], moved, 1e-6);
    close(&after["calibers_full"], (f(&after["cp_m"]) - moved) / 0.0416, 1e-4);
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

#[test]
fn the_limits_hold_and_what_is_not_this_rocket_is_not_checked() {
    let d = design();
    assert_eq!(go(&d, &["--min-stability", "0.5", "--max-stability", "5"]).0, Some(0));
    assert_eq!(go(&d, &["--min-stability", "9"]).0, Some(3));
    let (code, words, _) = go(&d.replace("<clusterconfiguration>single<", "<clusterconfiguration>4-ring<"), &["--min-stability", "0.5"]);
    assert_eq!(code, Some(5), "{words}");
    for bad in ["Fins | height | 50", "Fins | color | 5 mm", "Wings | height | 5 mm", "Fins | height", "Fins | height | 0 mm", "Nose | height | 5 mm"] {
        assert_eq!(go(&d, &["--set", bad]).0, Some(2), "{bad}");
    }
}
