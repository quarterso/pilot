//! Row 84, a design for RASAero II. The rocket is the example one, with one skin and a parachute that opens at the top. The
//! sizes in inches are worked out here from the millimeters of its file (x 39.37). The order of the elements is the one of
//! OpenRocket's own export and of the files that RASAero II wrote (in its tests, opened 2026-12-24). No RASAero opened the file.

mod round9_common;
use round9_common::*;
use xmltree::{Element, XMLNode};

const FIRST: &str = include_str!("../samples/first-rocket.ork");

fn plain() -> String {
    FIRST.replace("<finish>smooth</finish>", "<finish>normal</finish>").replace("<deployevent>ejection</deployevent>", "<deployevent>apogee</deployevent>").replace("<name>Launch lug</name>", "<name>Launch lug</name><instancecount>2</instancecount>")
}

fn number(e: &Element, path: &str) -> f64 {
    path.split('/').fold(e, |e, n| e.get_child(n).unwrap_or_else(|| panic!("no {n} in {path}"))).get_text().unwrap().trim().parse().unwrap()
}

fn names(e: &Element) -> Vec<&str> {
    e.children.iter().filter_map(XMLNode::as_element).map(|c| c.name.as_str()).collect()
}

#[test]
fn row_84_a_design_is_written_for_rasaero_with_its_sizes_in_inches() {
    let d = folder();
    put(&d, &[("r.ork", &plain())]);
    let (code, words, _) = once(&d, &["rasaero"], &["r.ork", "--out", "r.CDX1"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("has not opened a file of Pilot"), "{words}");
    let text = std::fs::read(d.join("r.CDX1")).unwrap();
    assert!(text.starts_with(b"<RASAeroDocument>"), "no XML declaration, as in the export of OpenRocket");
    let doc = Element::parse(&text[..]).unwrap();
    assert_eq!(names(&doc), ["FileVersion", "RocketDesign", "LaunchSite", "Recovery", "MachAlt", "SimulationList"]);
    let r = doc.get_child("RocketDesign").unwrap();
    let nose = r.get_child("NoseCone").unwrap();
    assert_eq!(names(nose), ["PartType", "Length", "Diameter", "Shape", "BluntRadius", "Location", "Color"]);
    assert_eq!(nose.get_child("Shape").unwrap().get_text().unwrap(), "Tangent Ogive");
    let near = |path: &str, mm: f64| assert!((number(r, path) - mm / 1000. * 39.37).abs() < 1e-4, "{path}: {}", number(r, path));
    near("NoseCone/Length", 120.);
    near("NoseCone/Diameter", 41.6);
    // The payload bay begins where the nose ends.
    near("BodyTube/Location", 120.);
    near("BodyTube/Length", 120.);
    let fin = r.children.iter().filter_map(XMLNode::as_element).find_map(|t| t.get_child("Fin")).unwrap();
    assert_eq!(names(fin), ["Count", "Chord", "Span", "SweepDistance", "TipChord", "Thickness", "LERadius", "Location", "AirfoilSection", "FX1", "FX3"]);
    // The fins end at the back of the tube, so their front is one root chord from there.
    for (name, mm) in [("Chord", 65.), ("Span", 42.), ("SweepDistance", 35.), ("TipChord", 35.), ("Thickness", 2.), ("Location", 65.)] {
        assert!((number(fin, name) - mm / 1000. * 39.37).abs() < 1e-4, "{name}");
    }
    assert_eq!(number(fin, "Count"), 3.);
    assert_eq!(fin.get_child("AirfoilSection").unwrap().get_text().unwrap(), "Rounded");
    assert_eq!(doc.get_child("Recovery").unwrap().get_child("EventType1").unwrap().get_text().unwrap(), "Apogee");
    // Nothing is written over.
    assert_eq!(once(&d, &["rasaero"], &["r.ork", "--out", "r.CDX1"]).0, Some(2));
    assert_eq!(std::fs::read(d.join("r.CDX1")).unwrap(), text);
}

/// The body tube of the example, and what stands behind it.
fn behind(more: &str) -> String {
    let s = plain();
    let at = s.rfind("</bodytube>").unwrap() + "</bodytube>".len();
    format!("{}{more}{}", &s[..at], &s[at..])
}

/// In Complex.Two-Stage.CDX1, which RASAero II wrote, a transition from 3 to 2.5 in has: Length, Diameter 2.5, Location,
/// RearDiameter 2.5, Color; and a boat tail from 3.25 to 2.75 in: Length, Diameter 3.25, RearDiameter 2.75, Location, Color.
#[test]
fn a_transition_and_a_boat_tail_are_as_in_a_file_of_rasaero() {
    let cone = |from: f64, to: f64| format!("<transition><name>Cone {to}</name><finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.02</length><thickness>0.001</thickness><shape>conical</shape><foreradius>{from}</foreradius><aftradius>{to}</aftradius></transition>");
    let tube = "<bodytube><name>Thin</name><finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.05</length><thickness>0.0009</thickness><radius>0.015</radius></bodytube>";
    let d = folder();
    put(&d, &[("r.ork", &behind(&format!("{}{tube}{}", cone(0.0208, 0.015), cone(0.015, 0.01))))]);
    let (code, words, _) = once(&d, &["rasaero"], &["r.ork", "--out", "r.CDX1"]);
    assert_eq!(code, Some(0), "{words}");
    let doc = Element::parse(&std::fs::read(d.join("r.CDX1")).unwrap()[..]).unwrap();
    let r = doc.get_child("RocketDesign").unwrap();
    let (step, tail) = (r.get_child("Transition").unwrap(), r.get_child("BoatTail").unwrap());
    assert_eq!(names(step), ["PartType", "Length", "Diameter", "Location", "RearDiameter", "Color"]);
    assert_eq!(names(tail), ["PartType", "Length", "Diameter", "RearDiameter", "Location", "Color"]);
    for (e, name, mm) in [(step, "Diameter", 30.), (step, "RearDiameter", 30.), (tail, "Diameter", 30.), (tail, "RearDiameter", 20.), (tail, "Length", 20.)] {
        assert!((number(e, name) - mm / 1000. * 39.37).abs() < 1e-4, "{name}");
    }
}

#[test]
fn what_rasaero_cannot_hold_is_refused_or_said() {
    let ask = |design: &str| {
        let d = folder();
        put(&d, &[("r.ork", design)]);
        let (code, words, _) = once(&d, &["rasaero"], &["r.ork", "--out", "r.CDX1"]);
        (code, words, d.join("r.CDX1").exists())
    };
    // Two skins, and a parachute that the motor throws out: written, and said.
    let (code, words, there) = ask(FIRST);
    assert!(code == Some(5) && there && words.contains("different surfaces"), "{words}");
    // What the format changes is said: one lug, elliptical fins, a cant, fins with a skin of their own.
    let fins = &plain()[plain().find("<trapezoidfinset>").unwrap()..plain().find("</trapezoidfinset>").unwrap() + "</trapezoidfinset>".len()];
    let round = "<ellipticalfinset><name>Fins</name><fincount>3</fincount><axialoffset method=\"bottom\">0.0</axialoffset><finish>normal</finish><thickness>0.002</thickness><crosssection>rounded</crosssection><cant>0.0</cant><rootchord>0.065</rootchord><height>0.042</height></ellipticalfinset>";
    for (design, why) in [
        (plain().replace("<instancecount>2</instancecount>", ""), "counts with two"),
        (plain().replace(fins, round), "elliptical fins"),
        (plain().replace("<cant>0.0</cant>", "<cant>2.0</cant>"), "no cant"),
        (plain().replace(fins, &fins.replace("normal", "polished")), "different surfaces"),
    ] {
        let (code, words, there) = ask(&design);
        assert!(code == Some(5) && there && words.contains(why), "{why}: {code:?} {words}");
    }
    let stage = &FIRST[FIRST.find("<stage>").unwrap()..FIRST.rfind("</stage>").unwrap() + "</stage>".len()];
    for (design, why) in [
        (plain().replace("<fincount>3<", "<fincount>2<"), "3 to 8"),
        (plain().replace("<shape>ogive</shape>", "<shape>parabolic</shape>"), "parabolic"),
        (plain().replace("<shapeparameter>1.0<", "<shapeparameter>0.5<"), "tangent ogive only"),
        (plain().replacen("<radius>0.0208</radius>", "<radius>0.0250</radius>", 1), "step in width"),
        (FIRST.replace(stage, &format!("{stage}{stage}")), "more than one stage"),
        (plain().replacen("<trapezoidfinset>", "<tubefinset></tubefinset><trapezoidfinset>", 1), "Tube fins"),
    ] {
        let (code, words, there) = ask(&design);
        assert!(code == Some(2) && !there && words.contains(why), "{why}: {code:?} {words}");
    }
    let d = folder();
    put(&d, &[("r.ork", FIRST)]);
    assert_eq!(once(&d, &["rasaero"], &["r.ork", "--out", "r.txt"]).0, Some(2));
}
