//! `pilot obj FILE.ork --out FOLDER` (row 85): each part of a rocket as an OBJ file in millimeters, for a slicer.

use std::path::Path;

use crate::field::Args;
use crate::rocket::shape::Form;
use crate::rocket::{ork, solid};
use quarter_solid::make::tube;
use quarter_solid::{Model, Shape};
use serde_json::json;

pub const HELP: &str = "pilot obj FILE.ork --out FOLDER [--json]
  writes one OBJ file in millimeters for each solid part of an OpenRocket design: nose cones, transitions and their shoulders, tubes, fins (all of a set in one file), rings, bulkheads, launch lugs. Parachutes, streamers, shock cords, mass items and the motor are not written. Holes, slots, fin tabs and screw threads are not in these shapes. FOLDER must not be there yet.
  exit 0 written and every part is closed, 5 written but a part is not closed or something of the design is missing from the shapes, 2 bad input";

type Mesh = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// Six times the volume of a closed mesh: above 0 when its faces look outwards.
fn six_volumes(m: &Mesh) -> f64 {
    m.1.iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| m.0[i as usize].map(f64::from));
            a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum()
}

/// One more shell, turned so that its faces look outwards.
fn join(to: &mut Mesh, mut shell: Mesh) {
    if six_volumes(&shell) < 0. {
        shell.1.iter_mut().for_each(|f| f.swap(1, 2));
    }
    let at = to.0.len() as u32;
    to.0.extend(shell.0);
    to.1.extend(shell.1.into_iter().map(|f| f.map(|i| i + at)));
}

fn slug(name: &str, kind: &str) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect::<String>().split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    let s: String = clean(name).chars().take(40).collect();
    if s.is_empty() { clean(kind) } else { s }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--out"], &["--json"])?;
    let file = a.file("obj needs an OpenRocket file")?.to_string();
    let out = a.one("--out")?.ok_or("--out FOLDER is needed: the folder to make for the OBJ files")?;
    let bytes = quarter_report::read_file(&file, crate::LARGEST_FILE).map_err(|e| format!("{file}: {e}"))?;
    let design = ork::open(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let rocket = design.rocket();
    let (_, motors, chosen, _) = crate::rocket::ready(&design);
    let size = |node: &[usize], name: &str| -> Option<f64> { design.get(node, name)?.split_whitespace().last()?.parse::<f64>().ok().filter(|v| v.is_finite()) };
    let (model, of) = solid::model(&rocket, &motors[chosen], |p, name| design.get(&p.node, name)?.split_whitespace().last()?.parse().ok());
    let mut missing: Vec<String> = rocket.left_out.clone();
    let mut skipped = vec![];
    let mut files = vec![];
    for (k, body) in model.bodies.iter().enumerate() {
        // The body without a part is the motor.
        let Some(part) = of.get(k).copied().flatten().and_then(|i| rocket.parts.get(i)) else { continue };
        if ["parachute", "streamer", "shock cord", "weight"].contains(&part.kind) {
            skipped.push(format!("{} ({})", part.name, part.kind));
            continue;
        }
        let mut shell: Mesh = (vec![], vec![]);
        for f in body.faces.clone() {
            let at = shell.0.len() as u32;
            shell.0.extend(model.corners(f));
            shell.1.push([at, at + 1, at + 2]);
        }
        let mut mesh: Mesh = (vec![], vec![]);
        join(&mut mesh, shell);
        // A shoulder goes into the tube beside it. It starts a little inside the part, so that a slicer joins the two.
        if part.kind != "fins" {
            for (word, front) in [("fore", true), ("aft", false)] {
                let long = size(&part.node, &format!("{word}shoulderlength")).unwrap_or(0.);
                if !(long > 0.) {
                    continue;
                }
                let radius = size(&part.node, &format!("{word}shoulderradius")).unwrap_or(0.);
                if !(radius > 0.) {
                    missing.push(format!("{}: its {word} shoulder has no radius in the file, so it is not in the shape", part.name));
                    continue;
                }
                let wall = size(&part.node, &format!("{word}shoulderthickness")).unwrap_or(0.);
                let mm = |x: f64| (x * 1e3) as f32;
                let (from, to) = if front { (mm(part.at - long), mm(part.at) + 0.2) } else { (mm(part.at + part.length) - 0.2, mm(part.at + part.length + long)) };
                let inner = if wall > 0. && wall < radius { mm(radius - wall) } else { 0. };
                join(&mut mesh, tube(from, to, mm(radius), inner, 72));
                // The two are one piece only where the ring of the shoulder overlaps the wall at that end of the part.
                if let Form::Cone { front: a, back: b, .. } = &part.form {
                    let end = if front { *a } else { *b };
                    let hollow = size(&part.node, "thickness").map(|t| t.max(0.15e-3)).filter(|t| *t < a.max(*b) * 0.9);
                    let low = hollow.map_or(0., |t| end - t).max(if wall > 0. && wall < radius { radius - wall } else { 0. });
                    if !(radius.min(end) - low > 1e-5) {
                        missing.push(format!("{}: its {word} shoulder does not touch its wall, so it is a separate piece in the file", part.name));
                    }
                }
            }
        }
        if size(&part.node, "tabheight").is_some_and(|h| h > 0.) {
            missing.push(format!("{}: its fin tabs are not in the shape", part.name));
        }
        let mut one = Model::default();
        one.push(part.name.clone(), None, &mesh.0, &mesh.1);
        one.weld();
        if one.faces.is_empty() {
            missing.push(format!("{}: it has no size, so no shape was made", part.name));
            continue;
        }
        let welded: Mesh = (one.points.clone(), one.faces.clone());
        let volume = six_volumes(&welded) / 6.;
        let shape = Shape::new(one);
        let name = format!("{:02}-{}.obj", files.len() + 1, slug(&part.name, part.kind));
        let mut text = format!("# {} ({}), millimeters\no {}\n", part.name.replace(['\n', '\r'], " "), part.kind, slug(&part.name, part.kind));
        for p in &welded.0 {
            text += &format!("v {} {} {}\n", p[0], p[1], p[2]);
        }
        for f in &welded.1 {
            text += &format!("f {} {} {}\n", f[0] + 1, f[1] + 1, f[2] + 1);
        }
        let sides: Vec<f64> = (0..3).map(|j| f64::from(shape.high[j] - shape.low[j])).collect();
        files.push((name, text, json!({"part": part.name, "kind": part.kind, "triangles": welded.1.len(), "size_mm": sides, "volume_mm3": volume, "closed": shape.loose == 0})));
    }
    if files.is_empty() {
        return Err(format!("{file}: it has no part that can be written as a shape"));
    }
    let folder = Path::new(out);
    std::fs::create_dir(folder).map_err(|e| format!("{out} was not made, so nothing was written: {e}"))?;
    let mut rows = vec![];
    let mut open = false;
    for (name, text, mut row) in files {
        std::fs::File::create_new(folder.join(&name)).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())).map_err(|e| format!("{name} was not written: {e}"))?;
        open |= row["closed"] != true;
        row["file"] = name.into();
        rows.push(row);
    }
    let code = if open || !missing.is_empty() { 5 } else { 0 };
    if a.has("--json") {
        println!("{:#}", json!({"parts": rows, "not_written": skipped, "missing": missing, "exit": code}));
    } else {
        for r in &rows {
            println!("{}: {}, {} triangles{}", r["file"].as_str().unwrap_or(""), r["part"].as_str().unwrap_or(""), r["triangles"], if r["closed"] == true { "" } else { ", NOT CLOSED: repair it before printing" });
        }
        if !skipped.is_empty() {
            println!("Not written (not printed parts): {}", skipped.join(", "));
        }
        for m in &missing {
            println!("Missing from the shapes: {m}");
        }
        println!("Holes, slots and threads are not in these shapes. Check each part in the slicer.");
    }
    Ok(code)
}
