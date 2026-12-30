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


