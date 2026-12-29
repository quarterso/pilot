//! `pilot urdf MODEL.urdf PARTS.txt` (row 165): mass, centre of mass and inertia of each link of a robot description, held
//! against the parts (from CAD, Statics or a swing test), and against what a real body can have.

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args};
use crate::records;
use serde_json::json;
use xmltree::Element;

pub const HELP: &str = "pilot urdf MODEL.urdf PARTS.txt [--tolerance 5 %] [--json]
  PARTS.txt: `Part: LINK | mass kg | com x y z | inertia ixx iyy izz ixy ixz iyz`, numbers in kg, m and kg m2, the inertia about the centre of mass in the axes of the link, and last `End: N`. Each link with an inertial block is held against its part (the model's inertia is turned by its rpy first): mass and each moment within the tolerance, products within the tolerance of the largest moment, the centre within 1 mm. A tensor that no body can have FAILS. A link with no part, or with no inertial block and no line `Massless: LINK`, is Not checked. Meshes are not read.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input";

/// ixx iyy izz ixy ixz iyz.
type Six = [f64; 6];

/// R I R^T with R = Rz(yaw) Ry(pitch) Rx(roll), the order of URDF.
fn turned(i: Six, rpy: [f64; 3]) -> Six {
    let (sr, cr) = rpy[0].sin_cos();
    let (sp, cp) = rpy[1].sin_cos();
    let (sy, cy) = rpy[2].sin_cos();
    let r = [[cy * cp, cy * sp * sr - sy * cr, cy * sp * cr + sy * sr], [sy * cp, sy * sp * sr + cy * cr, sy * sp * cr - cy * sr], [-sp, cp * sr, cp * cr]];
    let m = [[i[0], i[3], i[4]], [i[3], i[1], i[5]], [i[4], i[5], i[2]]];
    let at = |a: usize, b: usize| (0..3).map(|k| (0..3).map(|l| r[a][k] * m[k][l] * r[b][l]).sum::<f64>()).sum::<f64>();
    [at(0, 0), at(1, 1), at(2, 2), at(0, 1), at(0, 2), at(1, 2)]
}

/// Why no rigid body has this tensor.
fn impossible(i: Six) -> Option<&'static str> {
    let [xx, yy, zz, xy, xz, yz] = i;
    let det = xx * (yy * zz - yz * yz) - xy * (xy * zz - yz * xz) + xz * (xy * yz - yy * xz);
    if !(xx > 0. && yy > 0. && zz > 0. && xx * yy - xy * xy > 0. && det > 0.) {
        return Some("the tensor is not positive definite");
    }
    let slack = 1. + 1e-9;
    (xx > (yy + zz) * slack || yy > (xx + zz) * slack || zz > (xx + yy) * slack).then_some("one moment is larger than the other two together")
}

fn numbers<const N: usize>(s: &str, word: &str, at: usize) -> Result<[f64; N], String> {
    let v: Option<Vec<f64>> = s.strip_prefix(word).map(|r| r.split_whitespace().map(calc::number).collect()).unwrap_or(None);
    v.and_then(|v| <[f64; N]>::try_from(v).ok()).ok_or_else(|| format!("line {at}: write `{word}` and {N} numbers"))
}

fn attr(e: &Element, child: &str, name: &str, link: &str) -> Result<f64, String> {
    e.get_child(child).and_then(|c| c.attributes.get(name)).and_then(|v| calc::number(v)).ok_or_else(|| format!("link {link}: <{child} {name}> is missing or no number"))
}

fn triple(e: Option<&Element>, name: &str, link: &str) -> Result<[f64; 3], String> {
    let Some(v) = e.and_then(|o| o.attributes.get(name)) else { return Ok([0.; 3]) };
    let n: Option<Vec<f64>> = v.split_whitespace().map(calc::number).collect();
    n.and_then(|n| <[f64; 3]>::try_from(n).ok()).ok_or_else(|| format!("link {link}: {name}=\"{v}\" is not three numbers"))
}

/// Any xacro element at any depth (the reader keeps `xacro` as the prefix, not in the name), or an include.
fn unexpanded(e: &Element) -> bool {
    e.prefix.as_deref() == Some("xacro") || e.name == "include" || e.children.iter().filter_map(|c| c.as_element()).any(unexpanded)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--tolerance"], &["--json"])?;
    let [model, parts] = a.pos.as_slice() else { return Err("urdf needs the model and the parts".into()) };
    let tol = match a.one("--tolerance")? {
        None => 5.,
        Some(s) => s.trim().strip_suffix('%').and_then(|x| calc::number(x.trim())).filter(|v| *v >= 0. && *v <= 50.).ok_or("--tolerance is a percent from 0 to 50, such as 5 %")?,
    } / 100.;
    let bytes = quarter_report::read_file(model, crate::LARGEST_FILE).map_err(|e| format!("{model}: {e}"))?;
    let root = Element::parse(bytes.as_slice()).map_err(|e| format!("{model}: not readable XML: {e}"))?;
    if root.name != "robot" {
        return Err(format!("{model}: it is not a robot description (<robot>)"));
    }
    if unexpanded(&root) {
        return Err(format!("{model}: it has xacro or include parts that are not expanded. Give the expanded file"));
    }
    let mut want = vec![];
    let mut massless = vec![];
    for l in records::load(parts, &["part", "massless"])? {
        if l.key == "massless" {
            l.want(1, "Massless: LINK")?;
            massless.push(l.f[0].clone());
            continue;
        }
        l.want(4, "Part: LINK | mass | com x y z | inertia ixx iyy izz ixy ixz iyz")?;
        let mass = calc::number(&l.f[1]).filter(|m| *m > 0.).ok_or_else(|| format!("line {}: the mass is a number of kg above 0", l.n))?;
        if want.iter().any(|w: &(String, f64, [f64; 3], Six)| w.0 == l.f[0]) {
            return Err(format!("line {}: {} is written twice", l.n, l.f[0]));
        }
        want.push((l.f[0].clone(), mass, numbers::<3>(&l.f[2], "com", l.n)?, numbers::<6>(&l.f[3], "inertia", l.n)?));
    }
    let mut checks = vec![];
    let mut seen = vec![];
    for link in root.children.iter().filter_map(|c| c.as_element()).filter(|e| e.name == "link") {
        let name = link.attributes.get("name").cloned().ok_or_else(|| format!("{model}: a link has no name"))?;
        seen.push(name.clone());
        let Some(inertial) = link.get_child("inertial") else {
            if want.iter().any(|w| w.0 == name) {
                checks.push(Check::new(&name, Res::Fail, "the part has mass and the link has no inertial block"));
            } else if massless.contains(&name) {
                checks.push(Check::new(&name, Res::Pass, "no inertial block, and you wrote that it is massless"));
            } else {
                checks.push(Check::new(&name, Res::Not, "it has no inertial block. If that is meant, write Massless: and its name in the parts file"));
            }
            continue;
        };
        if massless.contains(&name) {
            checks.push(Check::new(&name, Res::Fail, "you wrote that it is massless, and it has an inertial block"));
        }
        let mass = attr(inertial, "mass", "value", &name)?;
        let mut i = [0.; 6];
        for (k, n) in ["ixx", "iyy", "izz", "ixy", "ixz", "iyz"].iter().enumerate() {
            i[k] = attr(inertial, "inertia", n, &name)?;
        }
        let origin = inertial.get_child("origin");
        let com = triple(origin, "xyz", &name)?;
        let i = turned(i, triple(origin, "rpy", &name)?);
        let mut bad = vec![];
        if !(mass > 0.) {
            bad.push("the mass is not above 0".to_string());
        }
        if let Some(w) = impossible(i) {
            bad.push(w.to_string());
        }
        let Some(w) = want.iter().find(|w| w.0 == name) else {
            let res = if bad.is_empty() { Res::Not } else { Res::Fail };
            checks.push(Check::new(&name, res, if bad.is_empty() { "there is no part to compare it with".to_string() } else { bad.join("; ") }));
            continue;
        };
        let off = |got: f64, want: f64, scale: f64| field::over((got - want).abs(), tol * scale.abs());
        if off(mass, w.1, w.1) {
            bad.push(format!("mass {} kg, the part has {}", num(mass), num(w.1)));
        }
        if com.iter().zip(w.2).any(|(g, p)| (g - p).abs() > 0.001 + 1e-12) {
            bad.push(format!("center of mass {com:?} m, the part has {:?}", w.2));
        }
        let top = w.3[..3].iter().copied().fold(0., f64::max);
        for (k, n) in ["ixx", "iyy", "izz", "ixy", "ixz", "iyz"].iter().enumerate() {
            let scale = if k < 3 { w.3[k] } else { top };
            if off(i[k], w.3[k], scale) {
                bad.push(format!("{n} {} kg m2, the part has {}", num(i[k]), num(w.3[k])));
            }
        }
        let res = if bad.is_empty() { Res::Pass } else { Res::Fail };
        checks.push(Check::new(&name, res, if bad.is_empty() { format!("mass {} kg and inertia agree with the part", num(mass)) } else { bad.join("; ") }));
    }
    for m in massless.iter().filter(|m| !seen.contains(m)) {
        checks.push(Check::new(m, Res::Fail, "the model has no link of this name"));
    }
    for w in want.iter().filter(|w| !seen.contains(&w.0)) {
        checks.push(Check::new(&w.0, Res::Fail, "the model has no link of this name"));
    }
    if checks.is_empty() {
        checks.push(Check::new("Model", Res::Not, "no link has an inertial block"));
    }
    Ok(calc::show("Robot model against its parts", &[format!("tolerance {} %", num(tol * 100.))], &checks, json!({}), a.has("--json")))
}
