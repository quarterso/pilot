//! Row 53, a launch against the safety codes of the NAR (August 2012) and Tripoli (1.04, March 2025). The rocket is made up.
//! By hand: 320 N / (5 kg x 9.80665) = 6.526; 2000 Ns is a K: 200 ft for one motor, 300 ft for a complex rocket.

mod round9_common;
use round9_common::*;

const FACTS: &str = "Rocket: Test
Liftoff mass: 5 kg
Total impulse: 2000 Ns
Average thrust: 320 N
Motors: 1
Stages: 1
Sparks: no
Launch angle: 5 deg
Wind: 8 mph
Expected altitude: 3000 ft
Nearest person: 250 ft
Cleared diameter: 75 ft
Launch system: electrical | interlock | countdown 5 s
Stated: certified motor | Kim
Stated: inside certification | Kim
Stated: light materials | Kim
Stated: blast deflector | Kim
Stated: recovery system | Kim
Stated: fire resistant wadding | Kim
Stated: no dangerous payload | Kim
Stated: clear of aircraft and clouds | Lee
Stated: airspace allowed | Lee
";
const NAR: &str = "Code: nar | August 2012
Smallest site side: 2000 ft
Altitude limit of the site: 4000 ft
Site boundary: 1000 ft
Building or road: 1500 ft
Speed off the launcher: 18 m/s | needed 15 m/s
Stated: misfire wait of 60 s | Lee
";
const TRIPOLI: &str = "Code: tripoli | 1.04
Uninvolved people or property: 1500 ft
Landing speed: 20 ft/s
Cloud cover: 20 %
Thunderstorm: none
Stated: inspected | Lee
Stated: stable | Lee
Stated: igniter fitted at the pad | Kim
";

fn ask(own: &str, from: &str, to: &str) -> (Option<i32>, String, serde_json::Value) {
    let all = format!("{own}{FACTS}");
    assert!(from.is_empty() || all.contains(from), "{from}");
    let s = if from.is_empty() { all } else { all.replacen(from, to, 1) };
    run(&["rocketcode"], &[("l.txt", &format!("{s}End: {}\n", s.lines().count()))], &["l.txt"])
}

#[test]
fn row_53_a_launch_is_held_to_the_codes_of_nar_and_tripoli() {
    for own in [NAR, TRIPOLI] {
        let (code, words, j) = ask(own, "", "");
        assert_eq!(code, Some(0), "{words}");
        close(&j["thrust_to_weight"], 6.526, 0.001);
        close(&j["distance_m"], 200. * 0.3048, 1e-9);
    }
    // One thing beyond its limit: that check alone FAILS.
    let both = [
        ("Total impulse: 2000 Ns", "Total impulse: 2561 Ns", "Nearest person", 2),
        ("Average thrust: 320 N", "Average thrust: 147 N", "Thrust", 1),
        ("Launch angle: 5 deg", "Launch angle: 20.1 deg", "Launch angle", 1),
        ("Wind: 8 mph", "Wind: 20.1 mph", "Wind", 1),
        ("Motors: 1", "Motors: 3", "Nearest person", 1),
        ("Stages: 1", "Stages: 2", "Nearest person", 1),
        ("Nearest person: 250 ft", "Nearest person: 199 ft", "Nearest person", 1),
        ("Sparks: no", "Sparks: yes", "Cleared area", 1),
        ("Cleared diameter: 75 ft", "Cleared diameter: 74 ft", "Cleared area", 1),
        ("countdown 5 s", "countdown 4 s", "Launch system", 1),
        ("| interlock |", "| none |", "Launch system", 1),
    ];
    let nar = [("Smallest site side: 2000 ft", "Smallest site side: 1999 ft", "Site", 1), ("Expected altitude: 3000 ft", "Expected altitude: 4001 ft", "Altitude", 1), ("Site boundary: 1000 ft", "Site boundary: 199 ft", "Site boundary", 1), ("Building or road: 1500 ft", "Building or road: 1499 ft", "Building or road", 1), ("launcher: 18 m/s", "launcher: 14 m/s", "Launcher length", 1)];
    let tripoli = [("Expected altitude: 3000 ft", "Expected altitude: 6004 ft", "Uninvolved people or property", 1), ("Landing speed: 20 ft/s", "Landing speed: 36 ft/s", "Landing speed", 1), ("Cloud cover: 20 %", "Cloud cover: 51 %", "Cloud cover", 1), ("Thunderstorm: none", "Thunderstorm: 9 miles", "Thunderstorm", 1)];
    for (own, more) in [(NAR, &nar[..]), (TRIPOLI, &tripoli[..])] {
        for (from, to, name, n) in both.iter().chain(more) {
            let (code, words, j) = ask(own, from, to);
            assert_eq!(code, Some(3), "{to}: {words}");
            assert_eq!(check(&j, name)["result"], "FAIL", "{to}: {words}");
            assert_eq!(j["checks"].as_array().unwrap().iter().filter(|c| c["result"] == "FAIL").count(), *n, "{to}: {words}");
        }
    }
}

#[test]
fn a_launch_with_something_unknown_is_not_checked() {
    // A newer edition: the limits that are kept say nothing.
    let (code, words, j) = ask(NAR, "August 2012", "2027");
    assert_eq!(code, Some(5), "{words}");
    assert!(j["checks"].as_array().unwrap().iter().all(|c| c["result"] != "PASS"), "{words}");
    // 4 times the weight is for the range safety officer of Tripoli to decide, and enough for the NAR.
    let four = "Average thrust: 196.2 N";
    assert_eq!(ask(TRIPOLI, "Average thrust: 320 N", four).0, Some(5));
    assert_eq!(ask(TRIPOLI, "Average thrust: 320 N", &format!("{four}\nApproved low thrust: Lee")).0, Some(0));
    assert_eq!(ask(NAR, "Average thrust: 320 N", four).0, Some(0));
    // Above 2560 Ns Tripoli wants electronics for the recovery.
    let (_, words, j) = ask(TRIPOLI, "Total impulse: 2000 Ns", "Total impulse: 3000 Ns");
    assert_eq!(check(&j, "electronic recovery")["result"], "Not checked", "{words}");
    for line in FACTS.lines().chain(NAR.lines()).filter(|l| !l.starts_with("Code") && !l.starts_with("Rocket")) {
        let (code, words, _) = ask(NAR, &format!("{line}\n"), "");
        assert_eq!(code, Some(5), "{line}: {words}");
    }
    for (from, to) in [("Code: nar", "Code: fai"), ("Wind: 8 mph", "Wind: 8"), ("5 kg", "5 m"), ("Sparks: no", "Sparks: maybe"), ("Motors: 1", "Motors: 1.5"), ("Wind: 8 mph", "Wind: -8 mph"), ("Stated: light materials", "Stated: nice color"), ("Motors: 1", "Motors: 1\nMotors: 1"), ("Average thrust: 320 N", "Average thrust: 0 N")] {
        assert_eq!(ask(NAR, from, to).0, Some(2), "{to}");
    }
}

/// `Approved low thrust:` with nobody's name was an approval, and a line of the other code was dropped without a word.
#[test]
fn an_approval_without_a_name_is_none_and_a_line_that_is_not_used_is_said() {
    // 200 N / (5 kg x 9.80665) = 4.08 times the weight.
    let low = TRIPOLI.to_string() + "Approved low thrust: ";
    let (code, words, _) = ask(&format!("{low}Lee\n"), "Average thrust: 320 N", "Average thrust: 200 N");
    assert!(code == Some(0) && words.contains("approved by Lee"), "{words}");
    let (code, words, _) = ask(&format!("{low}\n"), "Average thrust: 320 N", "Average thrust: 200 N");
    assert!(code == Some(2) && !words.contains("PASS"), "{words}");
    let (code, words, _) = ask(&format!("{NAR}Thunderstorm: 3 km\n"), "", "");
    assert!(code == Some(0) && words.contains("Not compared") && words.contains("thunderstorm"), "{words}");
}
