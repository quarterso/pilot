//! This simulation beside OpenRocket's own, for every file under ORK_DIR that has results in it. Run by hand:
//! `ORK_DIR=... cargo test -p pilot --test openrocket -- --ignored --nocapture`

use pilot::rocket::{fly, ork, shape::Air};

#[test]
#[ignore = "needs OpenRocket's example files"]
fn beside_openrocket() {
    let mut files: Vec<_> = std::fs::read_dir(std::env::var("ORK_DIR").expect("ORK_DIR")).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "ork")).collect();
    files.sort();
    for f in files {
        let file = match ork::open(&std::fs::read(&f).unwrap()) {
            Ok(f) => f,
            Err(e) => {
                println!("{}: {e}", f.display());
                continue;
            }
        };
        let r = file.rocket();
        println!("\n{} {:?}", f.file_name().unwrap().to_string_lossy(), r.left_out);
        for t in file.theirs().iter().take(3) {
            let mut m = t.motor.clone();
            m.length = r.mount.map_or(0.07, |(a, b, _)| (b - a).min(0.07));
            let (mass, cg) = fly::loaded(&r, &m, 0.);
            let trip = fly::fly(&r, &m, &t.launch);
            let air = Air::at(0., t.launch.ground, 0.);
            let b = ork::beside(t, &trip);
            println!("  {:<10} mass {:.4}/{:.4} cg {:.4}/{:.4} cp {:.4}/{:.4} cd {:.3}/{:.3} top {:.0}/{:.0} ({:+.1} %) fastest {:+.1} % rod {:+.1} % landing {:+.1} %", t.motor.name, mass, t.mass, cg, t.cg, r.cp(t.speed / air.sound).map_or(f64::NAN, |c| c.0), t.cp, r.cd(t.speed, &air), t.cd, trip.top, t.top, b[0] * 100., b[1] * 100., b[2] * 100., b[3] * 100.);
        }
    }
}
