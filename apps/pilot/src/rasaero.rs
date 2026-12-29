//! `pilot rasaero FILE.ork --out FILE.CDX1` (row 84): a rocket design written in the format of RASAero II.
//!
//! The elements, their order, units, words and limits are those that OpenRocket writes for RASAero (rasaero/export and
//! RASAeroCommonConstants.java of its source, opened 2026-12-24), held to the two files Show-off.CDX1 and Complex.Two-Stage.CDX1
//! of its tests, which RASAero II wrote. Where they differ (the diameter of a boat tail) the file of RASAero counts: inches with four decimals, feet for heights and the rod. No
//! RASAero opened a file of this program, and the answer says so each time.

use crate::calc::{self, num, Check, Res};
use crate::field::Args;
use crate::rocket::ork;
use crate::rocket::shape::{Deploy, Edge, Form, Nose, Part};
use serde_json::json;
use xmltree::{Element, XMLNode};

pub const HELP: &str = "pilot rasaero FILE.ork --out FILE.CDX1 [--json]
  writes the outside of an OpenRocket design for RASAero II: nose cone, body tubes, transitions, boat tail, fins, launch lugs, rail buttons, surface, and the parachutes, in inches. Read back after writing, and compared with the design number for number.
  Refused, because the format has no place for it: more than one stage, pods, tube fins, an ogive that is not a tangent one, a nose shape that RASAero does not have, fewer than 3 or more than 8 fins in a set, two sets of fins on one tube, a step between two parts, a curved transition.
  Not in the file, and said: the motor (choose it in RASAero from its own list), mass and center of gravity (enter them there: they are printed here), and what is inside the rocket. The launch site is the standard one: enter yours in RASAero.
  RASAero itself has not opened a file of Pilot. Compare the drawing and the center of pressure there with those here before you use its results.
  exit 0 written, 5 written, and a part of the design could not be written exactly, 2 nothing written";

/// Inches in a meter, as OpenRocket has it.
const INCH: f64 = 39.37;
const FEET: f64 = 3.28084;

fn n4(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn put(to: &mut Element, name: &str, value: impl Into<String>) {
    let mut e = Element::new(name);
    let v: String = value.into();
    if !v.is_empty() {
        e.children.push(XMLNode::Text(v));
    }
    to.children.push(XMLNode::Element(e));
}

fn shape(n: Nose) -> Result<(&'static str, Option<f64>), String> {
    let near = |a: f64, b: f64| (a - b).abs() <= 0.01;
    Ok(match n {
        Nose::Cone => ("Conical", None),
        Nose::Ogive => ("Tangent Ogive", None),
        Nose::Ellipsoid => ("Elliptical", None),
        Nose::Haack(k) if k.abs() < 1e-6 => ("Von Karman Ogive", None),
        Nose::Haack(k) if near(k, 1. / 3.) => ("LV-Haack", None),
        Nose::Power(k) if near(k, 0.5) => ("Parabolic", None),
        Nose::Power(k) => ("Power Law", Some(k)),
        Nose::Haack(k) => return Err(format!("RASAero has no Haack nose with the parameter {}", num(k))),
        Nose::Parabolic => return Err("RASAero has no parabolic nose of this kind".into()),
    })
}

/// The word of RASAero for a skin, by how rough it is in the design.
fn surface(rough: f64) -> &'static str {
    match rough {
        r if r <= 0. => "Smooth (Zero Roughness)",
        r if r <= 2e-6 => "Polished",
        r if r <= 5e-6 => "Sheet Metal",
        r if r <= 20e-6 => "Camouflage Paint",
        r if r <= 60e-6 => "Rough Camouflage Paint",
        r if r <= 150e-6 => "Galvanized Metal",
        _ => "Cast Iron (Very Rough)",
    }
}

/// What every part begins with.
fn part(kind: &str, p: &Part, wide: f64) -> Element {
    let mut e = Element::new(kind);
    put(&mut e, "PartType", kind);
    put(&mut e, "Length", n4(p.length * INCH));
    put(&mut e, "Diameter", n4(wide * 2. * INCH));
    e
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let file = a.file("rasaero needs an OpenRocket file")?;
    let out = a.one("--out")?.ok_or("--out FILE.CDX1 is needed")?;
    if !std::path::Path::new(out).extension().is_some_and(|e| e.eq_ignore_ascii_case("cdx1")) {
        return Err("--out ends with .CDX1".into());
    }
    let bytes = quarter_report::read_file(file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let design = ork::open(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let r = design.rocket();
    let no = |why: String| format!("{out} was not written: {why}");
    if let Some(l) = r.left_out.iter().find(|l| [crate::rocket::shape::STAGES, crate::rocket::shape::BESIDE, crate::rocket::shape::TUBES].contains(&l.as_str())) {
        return Err(no(l.clone()));
    }
    let size = |p: &Part, name: &str| -> Option<f64> { design.get(&p.node, name)?.split_whitespace().last()?.parse::<f64>().ok().filter(|v| v.is_finite()) };
    let mut doubts: Vec<String> = r.left_out.iter().filter(|l| l.starts_with("Freeform") || l.starts_with("Parts of type")).cloned().collect();
    let body: Vec<&Part> = r.parts.iter().filter(|p| matches!(p.form, Form::Cone { .. } | Form::Tube { .. })).collect();
    if body.first().is_none_or(|p| p.kind != "nose cone") || body.iter().skip(1).any(|p| p.kind == "nose cone") {
        return Err(no("RASAero wants one nose cone, at the front".into()));
    }
    if body.get(1).is_none_or(|p| p.kind != "body tube") {
        return Err(no("RASAero wants a body tube behind the nose cone".into()));
    }
    let ends = |p: &Part| match p.form { Form::Cone { front, back, .. } => (front, back), Form::Tube { radius } => (radius, radius), _ => (0., 0.) };
    for w in body.windows(2) {
        if (ends(w[0]).1 - ends(w[1]).0).abs() > 1e-5 {
            return Err(no(format!("there is a step in width between {} and {}", w[0].name, w[1].name)));
        }
    }
    let mut made = Element::new("RocketDesign");
    // What was written, to be found again in the file: element, field, inches.
    let mut wrote: Vec<(usize, &str, f64)> = vec![];
    for (i, p) in body.iter().enumerate() {
        if !(p.length > 0.) {
            return Err(no(format!("{} has no length", p.name)));
        }
        let (front, back) = ends(p);
        let mut e;
        match &p.form {
            Form::Cone { shape: s, .. } if i == 0 => {
                e = part("NoseCone", p, back);
                let (word, power) = shape(*s).map_err(no)?;
                // OpenRocket's ogive has a parameter: 1 is the tangent one, and that is also what it is without one.
                if let Some(k) = size(p, "shapeparameter").filter(|k| *s == Nose::Ogive && (k - 1.).abs() > 1e-6) {
                    return Err(no(format!("RASAero has the tangent ogive only (parameter 1), and this one has {}", num(k))));
                }
                put(&mut e, "Shape", word);
                put(&mut e, "BluntRadius", "0");
                put(&mut e, "Location", n4(p.at * INCH));
                put(&mut e, "Color", "Black");
                if let Some(k) = power {
                    put(&mut e, "PowerLaw", n4(k));
                }
                wrote.push((i, "Diameter", back * 2.));
            }
            Form::Cone { shape: s, .. } => {
                if *s != Nose::Cone {
                    return Err(no(format!("{}: RASAero has straight transitions only", p.name)));
                }
                if back < 1e-5 {
                    return Err(no(format!("{}: a tail that ends in a point is not possible in RASAero", p.name)));
                }
                // In the files of RASAero the diameter of a transition is the one behind, and that of a boat tail the one in
                // front; and the two have their elements in a different order.
                let tail = i + 1 == body.len();
                e = part(if tail { "BoatTail" } else { "Transition" }, p, if tail { front } else { back });
                let (place, rear) = (n4(p.at * INCH), n4(back * 2. * INCH));
                for (name, v) in if tail { [("RearDiameter", rear), ("Location", place)] } else { [("Location", place), ("RearDiameter", rear)] } {
                    put(&mut e, name, v);
                }
                put(&mut e, "Color", "Black");
                wrote.push((i, "Diameter", if tail { front } else { back } * 2.));
                wrote.push((i, "RearDiameter", back * 2.));
            }
            _ => {
                e = part("BodyTube", p, front);
                // What stands on the tube: the parts whose place in the file is inside it.
                let on: Vec<&Part> = r.parts.iter().filter(|c| c.node.len() == p.node.len() + 2 && c.node.starts_with(&p.node)).collect();
                let (lugs, buttons): (Vec<&Part>, Vec<&Part>) = (on.iter().copied().filter(|c| c.kind == "launch lug").collect(), on.iter().copied().filter(|c| c.kind == "rail button").collect());
                if lugs.len() + buttons.len() > 1 {
                    doubts.push(format!("{}: RASAero has room for one kind of launch lug or rail button on a tube, and only the first was written", p.name));
                }
                // The drag of RASAero is that of a pair.
                for l in lugs.iter().chain(&buttons).take(1).filter(|l| size(l, "instancecount").unwrap_or(1.) != 2.) {
                    doubts.push(format!("{}: RASAero counts with two launch lugs or rail buttons, and the design has {}{}", l.name, num(size(l, "instancecount").unwrap_or(1.)), if l.kind == "launch lug" { ". The length was changed to give the same in all" } else { "" }));
                }
                let lug = lugs.first().map(|l| (size(l, "radius").unwrap_or(0.) * 2., l.length * size(l, "instancecount").unwrap_or(1.).max(1.) / 2.));
                let button = if lug.is_some() { None } else { buttons.first().map(|b| (size(b, "outerdiameter").unwrap_or(0.), size(b, "height").unwrap_or(0.))) };
                put(&mut e, "LaunchLugDiameter", n4(lug.map_or(0., |l| l.0) * INCH));
                put(&mut e, "LaunchLugLength", n4(lug.map_or(0., |l| l.1) * INCH));
                put(&mut e, "RailGuideDiameter", n4(button.map_or(0., |b| b.0) * INCH));
                put(&mut e, "RailGuideHeight", n4(button.map_or(0., |b| b.1) * INCH));
                put(&mut e, "LaunchShoeArea", "0");
                put(&mut e, "Location", n4(p.at * INCH));
                put(&mut e, "Color", "Black");
                for zero in ["BoattailLength", "BoattailRearDiameter", "BoattailOffset", "Overhang"] {
                    put(&mut e, zero, "0");
                }
                let fins: Vec<&&Part> = on.iter().filter(|c| c.kind == "fins").collect();
                if fins.len() > 1 {
                    return Err(no(format!("{} has {} sets of fins, and RASAero has room for one on a tube", p.name, fins.len())));
                }
                if let Some(Form::Fins { count, root, tip, span, sweep, thickness, edge, .. }) = fins.first().map(|f| &f.form) {
                    let f = fins[0];
                    if !(3..=8).contains(count) {
                        return Err(no(format!("{} has {count} fins, and RASAero has 3 to 8 in a set", f.name)));
                    }
                    if design.get(&f.node, "fincount").is_none() && design.get(&f.node, "instancecount").is_none() {
                        doubts.push(format!("{}: the design does not give the number of fins, so 3 were taken", f.name));
                    }
                    if design.get(&f.node, "tipchord").is_none() && design.get(&f.node, "rootchord").is_some() {
                        doubts.push(format!("{}: elliptical fins were written as a trapezoid of the same area", f.name));
                    }
                    if size(f, "cant").is_some_and(|c| c != 0.) {
                        doubts.push(format!("{}: RASAero has no cant of fins, so it is not included", f.name));
                    }
                    let mut x = Element::new("Fin");
                    put(&mut x, "Count", count.to_string());
                    for (name, v) in [("Chord", *root), ("Span", *span), ("SweepDistance", *sweep), ("TipChord", *tip), ("Thickness", *thickness)] {
                        put(&mut x, name, n4(v * INCH));
                    }
                    put(&mut x, "LERadius", "0");
                    // From the back of the tube to the front of the root.
                    put(&mut x, "Location", n4((p.at + p.length - f.at) * INCH));
                    put(&mut x, "AirfoilSection", match edge { Edge::Square => "Square", Edge::Rounded => "Rounded", Edge::Airfoil => "Subsonic NACA" });
                    put(&mut x, "FX1", "0");
                    put(&mut x, "FX3", "0");
                    e.children.push(XMLNode::Element(x));
                    wrote.push((i, "Fin/Chord", *root));
                    wrote.push((i, "Fin/Span", *span));
                    wrote.push((i, "Fin/TipChord", *tip));
                    wrote.push((i, "Fin/SweepDistance", *sweep));
                }
                wrote.push((i, "Diameter", front * 2.));
            }
        }
        wrote.push((i, "Length", p.length));
        wrote.push((i, "Location", p.at));
        made.children.push(XMLNode::Element(e));
    }
    if r.parts.iter().any(|p| p.kind == "fins" && !body.iter().any(|b| b.kind == "body tube" && p.node.len() == b.node.len() + 2 && p.node.starts_with(&b.node))) {
        return Err(no("a set of fins is not on a body tube".into()));
    }
    // One skin for the whole rocket: that of the longest part.
    let skin = body.iter().max_by(|a, b| a.length.total_cmp(&b.length)).map_or(60e-6, |p| p.rough);
    if body.iter().copied().chain(r.parts.iter().filter(|p| p.kind == "fins")).any(|p| (p.rough - skin).abs() > 1e-9) {
        doubts.push(format!("the parts have different surfaces, and RASAero has one for the whole rocket: {}", surface(skin)));
    }
    put(&mut made, "Surface", surface(skin));
    put(&mut made, "CP", "0");
    put(&mut made, "ModifiedBarrowman", "False");
    put(&mut made, "Turbulence", "False");
    for zero in ["SustainerNozzle", "Booster1Nozzle", "Booster2Nozzle"] {
        put(&mut made, zero, "0");
    }
    put(&mut made, "UseBooster1", "False");
    put(&mut made, "UseBooster2", "False");
    put(&mut made, "Comments", format!("{}, written by Pilot from {}", r.name, std::path::Path::new(file).file_name().unwrap_or_default().to_string_lossy()));

    let mut site = Element::new("LaunchSite");
    for (name, v) in [("Altitude", "0"), ("Pressure", "0"), ("RodAngle", "0"), ("RodLength", "0"), ("Temperature", "59"), ("WindSpeed", "0")] {
        put(&mut site, name, v);
    }
    // One parachute at the top and one at a height.
    let (mut first, mut second) = (None, None);
    for p in &r.parts {
        let Form::Chute { diameter, cd, at } = p.form else { continue };
        if p.kind == "streamer" {
            doubts.push(format!("{}: a streamer was not written", p.name));
            continue;
        }
        let slot = match at {
            Deploy::Ejection | Deploy::Apogee => &mut first,
            Deploy::Height(_) => &mut second,
            Deploy::Never => {
                doubts.push(format!("{}: it never opens in the design, and was not written", p.name));
                continue;
            }
        };
        if slot.is_some() {
            doubts.push(format!("{}: RASAero has room for one parachute at the top and one at a height, and this one was not written", p.name));
            continue;
        }
        if at == Deploy::Ejection {
            doubts.push(format!("{}: it opens with the motor's charge, and in RASAero at the top", p.name));
        }
        *slot = Some((diameter, cd, if let Deploy::Height(h) = at { h } else { 0. }));
    }
    let mut recovery = Element::new("Recovery");
    let both = [first, second];
    let each = |to: &mut Element, name: &str, f: &dyn Fn(usize, Option<(f64, f64, f64)>) -> String| both.iter().enumerate().for_each(|(i, c)| put(to, &format!("{name}{}", i + 1), f(i, *c)));
    each(&mut recovery, "Altitude", &|_, c| n4(c.map_or(0., |c| c.2) * FEET));
    each(&mut recovery, "DeviceType", &|_, c| if c.is_some() { "Parachute".into() } else { "None".into() });
    each(&mut recovery, "Event", &|_, c| if c.is_some() { "True".into() } else { "False".into() });
    each(&mut recovery, "Size", &|_, c| n4(c.map_or(0., |c| c.0) * INCH));
    each(&mut recovery, "EventType", &|i, c| match (c, i) { (None, _) => "None".into(), (_, 0) => "Apogee".into(), _ => "Altitude".into() });
    each(&mut recovery, "CD", &|_, c| n4(c.map_or(0., |c| c.1)));

    let mut doc = Element::new("RASAeroDocument");
    put(&mut doc, "FileVersion", "2");
    doc.children.extend([made, site, recovery].map(XMLNode::Element));
    put(&mut doc, "MachAlt", "");
    put(&mut doc, "SimulationList", "");
    let mut text = vec![];
    doc.write_with_config(&mut text, xmltree::EmitterConfig::new().perform_indent(true).write_document_declaration(false)).map_err(|e| no(e.to_string()))?;
    text.push(b'\n');
    // Read again: every size of the outside is there, to a part in ten thousand of an inch.
    let again = Element::parse(std::io::Cursor::new(&text)).map_err(|e| no(format!("it cannot be read back: {e}")))?;
    let parts: Vec<&Element> = again.get_child("RocketDesign").map(|d| d.children.iter().filter_map(XMLNode::as_element).take(body.len()).collect()).unwrap_or_default();
    for (i, path, meters) in &wrote {
        let found = path.split('/').try_fold(*parts.get(*i).ok_or_else(|| no("a part is missing when it is read back".into()))?, |e, name| e.get_child(name)).and_then(|e| e.get_text()).and_then(|t| t.trim().parse::<f64>().ok());
        if !found.is_some_and(|v| (v - meters * INCH).abs() <= 0.000_051) {
            return Err(no(format!("{path} of {} is not the same when it is read back", body[*i].name)));
        }
    }
    std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, &text)).map_err(|e| format!("{out} was not written: {e}"))?;
    let mut checks = vec![Check::new("Outside", Res::Pass, format!("{} parts, {} sizes read back as they are in the design", body.len(), wrote.len()))];
    checks.extend(doubts.into_iter().map(|d| Check::new("Not exact", Res::Not, d)));
    let cp = r.cp(0.3).map(|c| c.0);
    let notes = [
        format!("Written: {out}. RASAero itself has not opened a file of Pilot: compare its drawing and center of pressure with these"),
        format!("Without the motor: {} lb, center of gravity {} in from the tip; center of pressure at Mach 0.3 {} in", num(r.mass() * 2.204_622_62), num(r.cg() * INCH), cp.map_or("not known".into(), |x| num(x * INCH))),
        "Choose the motor and enter the mass, the center of gravity and the launch site in RASAero".to_string(),
    ];
    Ok(calc::show("Design for RASAero II", &notes, &checks, json!({"file": out, "parts": body.len(), "mass_lb": r.mass() * 2.204_622_62, "cg_in": r.cg() * INCH, "cp_in": cp.map(|x| x * INCH)}), a.has("--json")))
}
