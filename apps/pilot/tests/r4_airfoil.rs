//! Row 59, choosing an airfoil. The numbers are those that NeuralFoil 0.3.3 gives in Python (plane/section.rs, 2026-12-13): naca2412
//! at 8 degrees and Re 500000 has CL 1.0663, CD 0.014735 and moment -0.03874, that is L/D 72.4. The polars that the choice reads
//! are within 3 % of the network (the test there).

mod round9_common;
use round9_common::*;

#[test]
fn row_59_airfoils_are_compared_at_the_lift_of_a_design_and_the_best_that_fits_is_named() {
    let d = folder();
    let ask = |more: &[&str]| once(&d, &["airfoil"], &[&["naca2412", "naca0012", "naca4415", "--re", "500000", "--cl", "1.0663"][..], more].concat());
    let (code, words, j) = ask(&["--polars", "p.csv"]);
    assert_eq!(code, Some(0), "{words}");
    let of = |j: &serde_json::Value, name: &str| j["airfoils"].as_array().unwrap().iter().find(|a| a["airfoil"] == name).unwrap().clone();
    let a = of(&j, "naca2412");
    close(&a["angle_deg"], 8., 0.1);
    close(&a["cd"], 0.014735, 0.05 * 0.014735);
    close(&a["l_over_d"], 72.37, 0.06 * 72.37);
    close(&a["cm"], -0.03874, 0.002);
    close(&a["thickness_percent"], 12., 0.1);
    // The first of the list has the highest lift to drag, and it is the choice.
    let glides: Vec<f64> = j["airfoils"].as_array().unwrap().iter().map(|a| a["l_over_d"].as_f64().unwrap()).collect();
    assert!(glides.windows(2).all(|w| w[0] >= w[1]), "{glides:?}");
    assert_eq!(j["choice"], j["airfoils"][0]["airfoil"]);
    // The polar: 53 rows for each airfoil, and the row at 8 degrees is that of NeuralFoil.
    let table = std::fs::read_to_string(d.join("p.csv")).unwrap();
    assert_eq!(table.lines().count(), 1 + 3 * 53);
    let row: Vec<f64> = table.lines().find(|l| l.starts_with("naca2412,500000,8,")).unwrap().split(',').skip(1).map(|c| c.parse().unwrap()).collect();
    assert!((row[2] - 1.066314).abs() < 0.004 && (row[3] - 0.014735).abs() < 0.0002 && (row[4] + 0.038742).abs() < 0.001, "{row:?}");
    assert_eq!(ask(&["--polars", "p.csv"]).0, Some(2), "never over a file");

    // Needs: 14 % of thickness leaves naca4415 only, and more moment than any has leaves the symmetrical one.
    let (code, words, j) = ask(&["--thickness-min", "14 %"]);
    assert_eq!((code, j["choice"].as_str()), (Some(0), Some("naca4415")), "{words}");
    assert!(check(&j, "naca2412")["detail"].as_str().unwrap().contains(" is below 14"), "{words}");
    let (_, words, j) = ask(&["--cm-min", "-0.02"]);
    assert_eq!(j["choice"], "naca0012", "{words}");
    // Nothing fits.
    assert_eq!(ask(&["--ld-min", "500"]).0, Some(3));
}

#[test]
fn what_cannot_be_an_airfoil_is_refused() {
    let d = folder();
    let ask = |args: &[&str]| once(&d, &["airfoil"], args).0;
    for bad in [&["naca2412", "--re", "500000"][..], &["naca2412", "--cl", "0.5"], &["naca2412", "--re", "5000", "--cl", "0.5"], &["naca24", "--re", "500000", "--cl", "0.5"], &["../x", "--re", "500000", "--cl", "0.5"], &["naca2412", "NACA2412", "--re", "500000", "--cl", "0.5"], &["--re", "500000", "--cl", "0.5"], &["naca2412", "--re", "500000", "--cl", "nan"]] {
        assert_eq!(ask(bad), Some(2), "{bad:?}");
    }
    // A lift that no section reaches.
    assert_ne!(ask(&["naca0012", "--re", "200000", "--cl", "1.9"]), Some(0));
}
