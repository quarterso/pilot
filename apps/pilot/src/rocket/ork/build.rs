//! Building a rocket part by part: a part is added, taken out or moved in the file. Everything else in the file stays.

use std::io::Cursor;

use xmltree::{Element, XMLNode};

use super::File;
use crate::rocket::shape::{Form, Part};

/// The parts that can be added, in the words that [`Part::kind`] uses.
pub const KINDS: [&str; 7] = ["nose cone", "body tube", "fins", "motor tube", "parachute", "weight", "launch lug"];

/// A rocket to start from: a nose and one tube. No motor, no fins, no parachute.
pub const BLANK: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<openrocket version="1.9" creator="Pilot">
  <rocket>
    <name>New rocket</name>
    <motorconfiguration configid="pilot-1" default="true"><stage number="0" active="true"/></motorconfiguration>
    <referencetype>maximum</referencetype>
    <subcomponents>
      <stage>
        <name>Rocket</name>
        <subcomponents>
          <nosecone><name>Nose</name><finish>smooth</finish><material type="bulk" density="1250.0">PLA, printed</material><length>0.12</length><thickness>0.0016</thickness><shape>ogive</shape><shapeparameter>1.0</shapeparameter><aftradius>0.0208</aftradius><aftshoulderradius>0.0199</aftshoulderradius><aftshoulderlength>0.025</aftshoulderlength><aftshoulderthickness>0.0016</aftshoulderthickness><aftshouldercapped>false</aftshouldercapped></nosecone>
          <bodytube><name>Body</name><finish>normal</finish><material type="bulk" density="680.0">Cardboard</material><length>0.3</length><thickness>0.0009</thickness><radius>0.0208</radius><subcomponents/></bodytube>
        </subcomponents>
      </stage>
    </subcomponents>
  </rocket>
</openrocket>
"#;

fn parsed(xml: &str) -> Element {
    Element::parse(Cursor::new(xml.as_bytes())).expect("written here")
}

/// The place of the first child of this name, which is made at the end when there is none.
fn child(e: &mut Element, name: &str) -> usize {
    match e.children.iter().position(|c| c.as_element().is_some_and(|c| c.name == name)) {
        Some(i) => i,
        None => {
            e.children.push(XMLNode::Element(Element::new(name)));
            e.children.len() - 1
        }
    }
}

fn outside(p: &Part) -> bool {
    matches!(p.form, Form::Cone { .. } | Form::Tube { .. })
}

impl File {
    /// Adds a part with sizes to start from, and says where it is. A part that goes inside or on a tube goes into the
    /// tube that `near` is or is in, else into the last one. A new tube goes behind the part that `near` is or is in,
    /// else at the back. A nose goes to the front.
    pub fn add(&mut self, kind: &str, near: Option<&[usize]>) -> Result<Vec<usize>, String> {
        let parts = self.rocket().parts;
        // The nose and the tubes stand in a stage: four steps from the rocket.
        let top: Vec<&Part> = parts.iter().filter(|p| p.node.len() == 4 && outside(p)).collect();
        let of_near = near.filter(|n| n.len() >= 4).map(|n| &n[..4]);
        let tube = top.iter().copied().filter(|p| p.kind == "body tube").find(|p| of_near == Some(&p.node[..])).or_else(|| top.iter().copied().rfind(|p| p.kind == "body tube"));
        let radius = tube.map(|p| p.form.radius(0., p.length)).or_else(|| top.last().map(|p| p.form.radius(1., p.length))).filter(|r| *r > 0.).unwrap_or(0.0208);
        let inner = (radius - tube.and_then(|p| self.get(&p.node, "thickness")).and_then(|t| t.parse().ok()).unwrap_or(0.0009)).max(0.001);
        let (xml, stage) = match kind {
            "nose cone" => {
                if parts.iter().any(|p| p.kind == "nose cone") {
                    return Err("The rocket has a nose already.".into());
                }
                let (length, shoulder) = (radius * 6., (radius - 0.0009).max(0.001));
                (format!(r#"<nosecone><name>Nose</name><finish>smooth</finish><material type="bulk" density="1250.0">PLA, printed</material><length>{length:.4}</length><thickness>0.0016</thickness><shape>ogive</shape><shapeparameter>1.0</shapeparameter><aftradius>{radius}</aftradius><aftshoulderradius>{shoulder:.5}</aftshoulderradius><aftshoulderlength>0.025</aftshoulderlength><aftshoulderthickness>0.0016</aftshoulderthickness><aftshouldercapped>false</aftshouldercapped></nosecone>"#), true)
            }
            "body tube" => (format!(r#"<bodytube><name>Body tube</name><finish>normal</finish><material type="bulk" density="680.0">Cardboard</material><length>0.2</length><thickness>0.0009</thickness><radius>{radius}</radius><subcomponents/></bodytube>"#), true),
            "fins" => (r#"<trapezoidfinset><name>Fins</name><fincount>3</fincount><axialoffset method="bottom">0.0</axialoffset><position type="bottom">0.0</position><finish>normal</finish><material type="bulk" density="630.0">Birch plywood</material><thickness>0.002</thickness><crosssection>rounded</crosssection><rootchord>0.065</rootchord><tipchord>0.035</tipchord><sweeplength>0.035</sweeplength><height>0.042</height></trapezoidfinset>"#.to_string(), false),
            "motor tube" => {
                if self.rocket().mount.is_some() {
                    return Err("The rocket has a motor tube already.".into());
                }
                let r = inner.min(0.0125);
                (format!(r#"<innertube><name>Motor tube</name><axialoffset method="bottom">0.003</axialoffset><position type="bottom">0.003</position><material type="bulk" density="680.0">Cardboard</material><length>0.07</length><outerradius>{r}</outerradius><thickness>0.0004</thickness><clusterconfiguration>single</clusterconfiguration><motormount><ignitionevent>automatic</ignitionevent><ignitiondelay>0.0</ignitiondelay><overhang>0.003</overhang></motormount></innertube>"#), false)
            }
            "parachute" => (r#"<parachute><name>Parachute</name><axialoffset method="top">0.03</axialoffset><position type="top">0.03</position><packedlength>0.06</packedlength><cd>auto</cd><material type="surface" density="0.04">Nylon</material><deployevent>ejection</deployevent><deploydelay>0.0</deploydelay><diameter>0.3</diameter><linecount>8</linecount><linelength>0.3</linelength><linematerial type="line" density="0.0009">Cord</linematerial></parachute>"#.to_string(), false),
            "weight" => (r#"<masscomponent><name>Weight</name><axialoffset method="top">0.02</axialoffset><position type="top">0.02</position><packedlength>0.03</packedlength><mass>0.02</mass></masscomponent>"#.to_string(), false),
            "launch lug" => (r#"<launchlug><name>Launch lug</name><axialoffset method="middle">0.0</axialoffset><position type="middle">0.0</position><finish>normal</finish><material type="bulk" density="680.0">Cardboard</material><radius>0.0035</radius><length>0.04</length><thickness>0.0005</thickness></launchlug>"#.to_string(), false),
            other => return Err(format!("A part of type {other} cannot be added.")),
        };
        // The element that the new one goes into, by the way to it, and the place in its list.
        let (holder, at): (Vec<usize>, Option<usize>) = if stage {
            let like = top.first().map(|p| p.node.clone());
            let holder = match of_near.filter(|n| kind != "nose cone" && top.iter().any(|p| p.node == **n)).map(<[usize]>::to_vec).or(like) {
                Some(node) => node[..3].to_vec(),
                None => self.first_stage()?,
            };
            let at = match of_near.filter(|n| n.len() == 4 && n[..3] == holder[..]) {
                _ if kind == "nose cone" => top.first().map(|p| p.node[3]),
                Some(n) => Some(n[3] + 1),
                None => None,
            };
            (holder, at)
        } else {
            let Some(tube) = tube else { return Err("Add a body tube first. This part goes into one.".into()) };
            let node = tube.node.clone();
            let e = self.at(&node).ok_or("The tube was not found.")?;
            let i = child(e, "subcomponents");
            ([node, vec![i]].concat(), None)
        };
        let e = self.at(&holder).ok_or("The place for the part was not found.")?;
        let at = at.unwrap_or(e.children.len()).min(e.children.len());
        e.children.insert(at, XMLNode::Element(parsed(&xml)));
        // An automatic radius behind a new nose or tube is that of another part now.
        if stage {
            self.refresh();
        }
        self.drop_results();
        Ok([holder, vec![at]].concat())
    }

    /// The way to the list of parts of the first stage.
    fn first_stage(&mut self) -> Result<Vec<usize>, String> {
        let r = self.root.get_mut_child("rocket").expect("looked at when it was opened");
        let i = child(r, "subcomponents");
        let Some(list) = r.children[i].as_mut_element() else { return Err("The design has no stage.".into()) };
        let j = child(list, "stage");
        let Some(stage) = list.children[j].as_mut_element() else { return Err("The design has no stage.".into()) };
        Ok(vec![i, j, child(stage, "subcomponents")])
    }

    /// Takes a part out, with all that is in it. The last tube or nose stays: without one there is no rocket.
    pub fn remove(&mut self, node: &[usize]) -> Result<(), String> {
        let parts = self.rocket().parts;
        if !parts.iter().any(|p| p.node == node) {
            return Err("The part was not found.".into());
        }
        if !parts.iter().any(|p| outside(p) && !p.node.starts_with(node)) {
            return Err("The last nose or body tube cannot be removed.".into());
        }
        let Some((last, up)) = node.split_last() else { return Err("The part was not found.".into()) };
        let e = self.at(up).filter(|e| *last < e.children.len()).ok_or("The part was not found.")?;
        e.children.remove(*last);
        // So it is when a part of the body is gone. One inside a tube has nothing beside it that is automatic.
        if node.len() == 4 {
            self.refresh();
        }
        self.drop_results();
        Ok(())
    }

    /// Moves a part so that it begins `to` metres from the tip of the nose. How the file measures its place (from the
    /// front, the middle or the back) stays. A nose or a tube of a stage has no place of its own: it follows the one before.
    pub fn move_to(&mut self, node: &[usize], to: f64) -> bool {
        let Some(p) = self.rocket().parts.into_iter().find(|p| p.node == node) else { return false };
        if node.len() == 4 && outside(&p) {
            return false;
        }
        let Some(e) = self.at(node) else { return false };
        let read = |e: &Element, n: &str| e.get_child(n).and_then(|c| c.get_text()).and_then(|t| t.trim().parse::<f64>().ok());
        let off = read(e, "axialoffset").or_else(|| read(e, "position")).unwrap_or(0.) + to - p.at;
        // Without rounding noise in the file: a tenth of a micrometre.
        let text = vec![XMLNode::Text(format!("{}", (off * 1e7).round() / 1e7))];
        if e.get_child("axialoffset").is_none() && e.get_child("position").is_none() {
            let mut c = parsed(r#"<axialoffset method="top">0</axialoffset>"#);
            c.children = text.clone();
            let i = e.children.iter().position(|c| c.as_element().is_some_and(|c| c.name == "subcomponents")).unwrap_or(e.children.len());
            e.children.insert(i, XMLNode::Element(c));
        }
        for name in ["axialoffset", "position"] {
            if let Some(c) = e.get_mut_child(name) {
                c.children = text.clone();
            }
        }
        self.drop_results();
        true
    }

    /// Puts an empty motor into the first place for one, for the configuration `id`, when it has none. A design without
    /// a configuration gets one. False when there is no place for a motor.
    pub(super) fn make_motor(&mut self, id: &str) -> bool {
        fn mount<'a>(e: &'a mut Element) -> Option<&'a mut Element> {
            if e.name == "motormount" {
                return Some(e);
            }
            e.children.iter_mut().filter_map(XMLNode::as_mut_element).find_map(mount)
        }
        let id = if id.is_empty() { "pilot-1" } else { id };
        let configured = !self.configs().is_empty();
        let Some(r) = self.root.get_mut_child("rocket") else { return false };
        let Some(m) = mount(r) else { return false };
        let mut motor = parsed("<motor><type>single</type></motor>");
        motor.attributes.insert("configid".into(), id.into());
        m.children.push(XMLNode::Element(motor));
        if !configured {
            let mut c = parsed(r#"<motorconfiguration default="true"/>"#);
            c.attributes.insert("configid".into(), id.into());
            let i = r.children.iter().position(|c| c.as_element().is_some_and(|c| c.name == "subcomponents")).unwrap_or(r.children.len());
            r.children.insert(i, XMLNode::Element(c));
        }
        true
    }
}
