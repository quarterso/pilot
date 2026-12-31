//! A rocket built part by part, with a thrust curve from a file. The numbers are worked out by hand here.

use pilot::rocket::motor::{self, Motor};
use pilot::rocket::ork::{self, BLANK, File};
use pilot::rocket::shape::Part;

fn blank() -> File {
    ork::open(BLANK.as_bytes()).unwrap()
}

fn part(f: &File, kind: &str) -> Part {
    f.rocket().parts.into_iter().find(|p| p.kind == kind).unwrap_or_else(|| panic!("no {kind}"))
}

fn text(f: &File) -> String {
    String::from_utf8(f.write().unwrap()).unwrap()
}

#[test]
fn a_tube_and_fins_weigh_and_push_as_worked_out_by_hand() {
    let mut f = blank();
    f.add("fins", None).unwrap();
    // Cardboard tube, 680 kg/m3: pi * (0.0208^2 - 0.0199^2) * 0.3 m * 680 = 23.4757 g.
    assert!((part(&f, "body tube").mass - 0.023_475_7).abs() < 1e-6, "{}", part(&f, "body tube").mass);
    // Three plywood fins: (65 + 35)/2 * 42 = 2100 mm2, 2 mm thick, 630 kg/m3: 3 * 2.646 g = 7.938 g.
    let fins = part(&f, "fins");
    assert!((fins.mass - 0.007_938).abs() < 1e-9 && (fins.at - 0.355).abs() < 1e-9, "{fins:?}");
    // Barrowman at no speed. Ogive nose of 120 mm: CNa = 2 at 0.466 of its length, 55.92 mm.
    // Fins: s/d = 42/41.6, mid-chord line sqrt(42^2 + 20^2) = 46.519 mm, so
    // CNa = (1 + 20.8/62.8) * 4*3*(s/d)^2 / (1 + sqrt(1 + (2*46.519/100)^2)) = 6.8825,
    // at 355 + 35/3 * 135/100 + (100 - 65*35/100)/6 = 383.625 mm.
    // Together: (2 * 55.92 + 6.8825 * 383.625) / 8.8825 = 309.84 mm, CNa 8.8825.
    let (x, n) = f.rocket().cp(0.).unwrap();
    assert!((x - 0.309_84).abs() < 5e-4 && (n - 8.8825).abs() < 2e-3, "{x} {n}");
}

#[test]
fn parts_are_added_moved_and_removed_and_all_else_stays() {
    // What Pilot does not know stays through every change.
    let odd = ork::FIRST.replacen("<rocket>", "<rocket><designer>somebody</designer><!-- mine -->", 1);
    let mut f = ork::open(odd.as_bytes()).unwrap();
    let (before, parts) = (text(&f), f.rocket().parts.len());
    for kind in ["body tube", "weight", "parachute", "launch lug", "fins"] {
        let node = f.add(kind, None).unwrap();
        assert!(f.rocket().parts.iter().any(|p| p.node == node && p.kind == kind), "{kind}: {node:?}");
        f.remove(&node).unwrap();
        assert_eq!(text(&f), before, "{kind}");
    }
    assert_eq!(f.rocket().parts.len(), parts);
    assert!(f.add("nose cone", None).is_err() && f.add("motor tube", None).is_err() && f.add("wing", None).is_err());

    let mut f = blank();
    let node = f.add("weight", None).unwrap();
    assert!(f.move_to(&node, 0.2));
    let w = part(&f, "weight");
    // It weighs 20 g and is 30 mm long, so its middle is at 215 mm.
    assert!((w.at - 0.2).abs() < 1e-9 && (w.cg - 0.215).abs() < 1e-9 && w.mass == 0.02, "{w:?}");
    // Fins are held from the back: that stays so, and a longer tube takes them along.
    let fins = f.add("fins", None).unwrap();
    assert!(f.move_to(&fins, 0.3));
    let tube = part(&f, "body tube");
    assert!(f.set(&tube.node, "length", "0.4"));
    assert!((part(&f, "fins").at - 0.4).abs() < 1e-9, "{}", part(&f, "fins").at);
    assert!(!f.move_to(&tube.node, 0.5), "a tube of the body follows the one before it");
}

#[test]
fn the_body_keeps_one_part_and_a_new_tube_goes_behind_the_picked_one() {
    let mut f = blank();
    let second = f.add("body tube", None).unwrap();
    let first = part(&f, "body tube").node;
    assert_ne!(first, second);
    let between = f.add("body tube", Some(&first)).unwrap();
    let order: Vec<_> = f.rocket().parts.into_iter().filter(|p| p.kind == "body tube").map(|p| (p.node, p.at)).collect();
    assert_eq!(order[1].0, between);
    assert!((order[1].1 - 0.42).abs() < 1e-9 && (order[2].1 - 0.62).abs() < 1e-9, "{order:?}");
    while let Some(p) = f.rocket().parts.into_iter().find(|p| p.kind == "body tube") {
        f.remove(&p.node).unwrap();
    }
    let nose = part(&f, "nose cone").node;
    assert!(f.remove(&nose).is_err(), "the last part stays");
    assert!(f.add("fins", None).is_err(), "fins need a tube");
    f.add("body tube", None).unwrap();
    f.remove(&nose).unwrap();
    f.add("nose cone", None).unwrap();
    assert_eq!(f.rocket().parts[0].kind, "nose cone");
    // A wider nose takes its shoulder along, and the step to the tube is said.
    let nose = part(&f, "nose cone").node;
    f.set(&nose, "aftradius", "0.03");
    assert_eq!(f.get(&nose, "aftshoulderradius").as_deref(), Some("0.0291"));
    let checks = pilot::rocket::flown(&f.write().unwrap()).unwrap().4;
    assert!(checks.iter().any(|c| c.title == "Step in the body behind Nose"), "{checks:?}");
}

const RSE: &str = r#"<engine-database><engine-list>
<engine mfg="Test" code="T5" dia="18" len="70" initWt="20" propWt="10" delays="3,5,P">
<data><eng-data t="0." f="0." m="10."/><eng-data t="0.1" f="10." m="9."/><eng-data t="0.5" f="10." m="1."/><eng-data t="0.6" f="0." m="0."/></data>
</engine></engine-list></engine-database>"#;

#[test]
fn a_rocksim_file_is_read_and_a_cut_one_is_not_used() {
    let m: Motor = motor::usable(RSE).unwrap().0.remove(0);
    // 0.1*10/2 + 0.4*10 + 0.1*10/2 = 5 Ns over 0.6 s.
    assert!((m.impulse() - 5.).abs() < 1e-9 && (m.average() - 5. / 0.6).abs() < 1e-9 && m.peak() == 10.);
    assert_eq!((m.name.as_str(), m.maker.as_str(), m.diameter, m.length, m.propellant, m.total), ("T5", "Test", 0.018, 0.07, 0.01, 0.02));
    assert_eq!(m.delays, [3., 5.]);
    // The same curve as a RASP file gives the same motor.
    let eng = "T5 18 70 3-5 0.01 0.02 Test\n0 0\n0.1 10\n0.5 10\n0.6 0\n";
    assert_eq!(motor::usable(eng).unwrap().0[0], m);
    assert!(motor::usable(&RSE.replace(r#"t="0.6" f="0.""#, r#"t="0.6" f="4.""#)).unwrap_err().contains("may be cut"));
    assert!(motor::usable(&RSE[..RSE.len() - 30]).is_err());
    assert!(motor::usable(&RSE.replace(r#"propWt="10""#, r#"propWt="30""#)).is_err());
    assert!(motor::usable("T5 18 70 3 0.01 0.02 Test\n0.1 10\n0.6 0").unwrap_err().contains("last row"));
}

#[test]
fn a_motor_from_a_file_is_written_into_a_built_rocket() {
    let mut f = blank();
    for kind in ["fins", "motor tube", "parachute"] {
        f.add(kind, None).unwrap();
    }
    let m = motor::usable(RSE).unwrap().0.remove(0);
    f.choose(&m, Some(3.));
    let again = ork::open(&f.write().unwrap()).unwrap();
    let c = again.flown().motor.unwrap();
    assert_eq!((c.motor.as_str(), c.maker.as_str(), c.delay), ("T5", "Test", Some(3.)));
    let (rocket, motors, i, launch) = pilot::rocket::ready_with(&again, std::slice::from_ref(&m));
    assert!(motors[i] == m && launch.delay == Some(3.) && rocket.not_this().is_empty(), "{:?}", rocket.left_out);
    // Liftoff: the parts and the 20 g of the motor.
    let trip = pilot::rocket::fly::fly(&rocket, &motors[i], &launch);
    assert!((trip.liftoff - rocket.mass() - 0.02).abs() < 1e-12 && trip.top > 0.);
}
