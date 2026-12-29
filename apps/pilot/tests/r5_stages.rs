//! Row 79, stages and clusters. The top stage is the example rocket. The booster is made by this test: a tube of 100 mm, a motor
//! tube and three fins like those of the example. By hand: tube pi (0.0208^2 - 0.0199^2) 0.1 x 680 = 7.8252 g, motor tube
//! pi (0.0125^2 - 0.0121^2) 0.07 x 680 = 1.4715 g, fins 3 x 0.05 x 0.042 x 0.002 x 630 = 7.938 g: 17.2347 g, and a D12 of 44 g.

mod round9_common;
use round9_common::*;
use serde_json::Value;

const FIRST: &str = include_str!("../samples/first-rocket.ork");

fn booster(separation: &str, delay: &str, cluster: &str) -> String {
    let fins = &FIRST[FIRST.find("<trapezoidfinset>").unwrap()..FIRST.find("</trapezoidfinset>").unwrap() + "</trapezoidfinset>".len()];
    format!("<stage><name>Booster</name><separationevent>{separation}</separationevent><separationaltitude>200.0</separationaltitude><separationdelay>0.0</separationdelay><subcomponents><bodytube><name>Booster tube</name><finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.1</length><thickness>0.0009</thickness><radius>0.0208</radius><subcomponents>{fins}<innertube><name>Booster motor tube</name><axialoffset method=\"bottom\">0.003</axialoffset><position type=\"bottom\">0.003</position><material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.07</length><outerradius>0.0125</outerradius><thickness>0.0004</thickness><clusterconfiguration>{cluster}</clusterconfiguration><motormount><ignitionevent>automatic</ignitionevent><ignitiondelay>0.0</ignitiondelay><overhang>0.003</overhang><motor configid=\"c6-5\"><type>single</type><manufacturer>Estes</manufacturer><designation>D12</designation><diameter>0.024</diameter><length>0.07</length><delay>{delay}</delay></motor></motormount></innertube></subcomponents></bodytube></subcomponents></stage>")
}

fn two(separation: &str, delay: &str, cluster: &str) -> String {
    let at = FIRST.rfind("</stage>").unwrap() + "</stage>".len();
    format!("{}{}{}", &FIRST[..at], booster(separation, delay, cluster), &FIRST[at..])
}

fn ask(design: &str, thrust: &str, stable: &str) -> (Option<i32>, String, Value) {
    run(&["stages"], &[("r.ork", design)], &["r.ork", "--min-thrust", thrust, "--min-stability", stable])
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}


#[test]
fn a_stage_that_does_not_work_fails_and_what_is_not_read_is_no_pass() {
    // Limits that are not kept.
    assert_eq!(check(&ask(FIRST, "50", "0.5").2, "Thrust at liftoff")["result"], "FAIL");
    assert_eq!(check(&ask(FIRST, "1", "50").2, "Rocket: stability")["result"], "FAIL");
    // It is let go while it burns, or never.
    for event in ["ignition", "never"] {
        let (code, words, j) = ask(&two(event, "0.0", "single"), "1", "-10");
        assert_eq!(code, Some(3), "{event}: {words}");
        assert_eq!(check(&j, "Booster: separation")["result"], "FAIL");
    }
    // Without an ejection charge nothing ignites the top stage, and with a delay of 60 s it ignites on the way down.
    for delay in ["none", "60.0"] {
        let (code, words, j) = ask(&two("burnout", delay, "single"), "1", "-10");
        assert_eq!(code, Some(3), "{delay}: {words}");
        assert_eq!(check(&j, "Rocket: ignition")["result"], "FAIL");
    }
    // The top stage ignites when the booster has burnt out, and the booster is let go 3 s later.
    let late = two("burnout", "0.0", "single").replacen("<separationdelay>0.0<", "<separationdelay>3.0<", 1);
    let (code, words, j) = ask(&late, "1", "-10");
    assert_ne!(code, Some(0), "{words}");
    assert_eq!(check(&j, "Booster: separation")["result"], "Not checked", "{words}");
    assert!(words.contains("burns for 3 s into the stage"), "{words}");
    // Side boosters are not read.
    let side = FIRST.replacen("<innertube>", "<podset><name>Pod</name></podset><innertube>", 1);
    let (code, words, _) = ask(&side, "1", "0.5");
    assert_eq!(code, Some(5), "{words}");
    for design in [two("apogee", "0.0", "single"), two("burnout", "0.0", "12-ring"), FIRST.replace("D12", "Q99"), FIRST.replace("active=\"true\"", "active=\"false\""), "no rocket".to_string()] {
        assert_eq!(ask(&design, "1", "0.5").0, Some(2));
    }
    assert_eq!(run(&["stages"], &[("r.ork", FIRST)], &["r.ork", "--min-stability", "1"]).0, Some(2));
}
