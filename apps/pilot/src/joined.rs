//! A limit that joins conditions, or that has a formula in place of a signal, in the same limits.txt:
//!
//! ```text
//! Never: Battery current > 40 A while Cell voltage < 3.5 V for 2 s
//! Battery voltage * Battery current <= 900 W
//! Battery current <= 20 A while Altitude < 2 m
//! ```
//!
//! What stands behind "Never:" must not be so. Any other line must hold at every moment, and with "while" only as long as what
//! stands behind it is so. "for 2 s" allows a breach that is no longer than that, as in every other limit.
//!
//! **How signals are laid over each other.** Signals of one log have different rates. The limit is looked at whenever one of its
//! signals has a sample. The others are read there on a straight line between their two samples around it, a signal of whole
//! numbers without a unit (a state, a count) and one that is only written when it changes at its last sample. That is done only
//! across a gap that is usual for that signal, the same one as for a limit on the signal alone. In a longer gap the signal is
//! not known.
//!
//! **What is not known** does not end the check by itself: with 5 A of current, "over 40 A and cold" is not so, whatever the
//! temperature was. It is worked out with three values, true, false and not known, as Kleene does (S. C. Kleene, Introduction to
//! Metamathematics, 1952, § 64). A time that is not known and long enough to hide a breach makes the limit Not checked.
//!
//! **From where.** Altitudes and positions that are measured from different places are not joined: see [`crate::frames`].
//!
//! **How long a breach lasts** is counted as in every other limit: from the first sample of a signal outside to its next one inside.
//! On the straight line it would be shorter as soon as a faster signal is in the same limit. See [`Work::stands`].
//!
//! **How near is too near.** Every value carries how far it may be off by the way the log has it (half a step of its last digit),
//! and the formula carries that on, always to the larger side. Two values that are nearer to each other than that are not
//! compared: nobody can say which is larger.

use quarter_report::limits::{requirement_of, Answer, Limit};

use crate::day::{self, Channel, File, Judged, ALL, MAX, MIN};
use crate::expr::{self, Cond, Node};
use crate::flight::Span;
use crate::frames;
use crate::log::Series;

/// What is measured of joined conditions: how long the longest breach is.
pub const BREACH: &str = "longest breach";

/// How a line of the limits is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// One signal and its limit, as it was before there were formulas.
    Ordinary,
    /// The same, said with "Never:". It is held as every limit on one signal is.
    Signal(Limit),
    Rule(Rule, Limit),
}

/// What a line with joined conditions or with a formula asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The signals, as they are written. [`Node::Sig`] is the place here.
    pub names: Vec<String>,
    /// It is a breach when this is so.
    breach: Cond,
    /// Behind "while" in a line without "Never:": the limit is only about the times when this is so. With its words.
    only: Option<(Cond, String)>,
    /// The formula alone, when the line is one formula and one number: its value is shown, not how long the breach was.
    value: Option<Node>,
}

impl Rule {
    /// Whether it is one formula held against one number.
    pub fn is_value(&self) -> bool {
        self.value.is_some()
    }
}

/// A unit in a formula: those of every limit, and those of a product or a quotient of them.
pub fn unit(u: &str) -> Option<(f64, &'static str)> {
    day::typed(u).or(match u.trim() {
        "W" => Some((1., "W")),
        "mW" => Some((1e-3, "W")),
        "kW" => Some((1e3, "W")),
        "Wh" => Some((3600., "J")),
        "J" => Some((1., "J")),
        "Ah" => Some((3600., "A·s")),
        "mAh" => Some((3.6, "A·s")),
        "A·s" | "As" => Some((1., "A·s")),
        "Ohm" | "ohm" | "Ω" => Some((1., "Ω")),
        "mOhm" | "mohm" | "mΩ" => Some((1e-3, "Ω")),
        "V/s" => Some((1., "V/s")),
        "A/s" => Some((1., "A/s")),
        "°C/s" | "degC/s" => Some((1., "°C/s")),
        _ => None,
    })
}

// ---- Reading a line ----

/// The line without the requirement at its end, and that. Only behind a space: "x[1]" ends with a place in a list.
fn bare(line: &str) -> (&str, Result<Option<String>, String>) {
    let line = line.trim();
    let open = line.rfind('[').filter(|i| line.ends_with(']') && line[..*i].ends_with(char::is_whitespace));
    match open.map(|_| requirement_of(line)) {
        Some(Ok((rest, id))) => (rest, Ok(id)),
        Some(Err(e)) => (line, Err(e)),
        None => (line, Ok(None)),
    }
}

/// What stands behind "Never" or "Never:".
fn never(line: &str) -> Option<&str> {
    let rest = line.get(5..).filter(|_| line[..5].eq_ignore_ascii_case("never"))?;
    let after = rest.trim_start();
    match after.strip_prefix(':') {
        Some(r) => Some(r.trim()),
        None => rest.starts_with(char::is_whitespace).then_some(after),
    }
}

/// What stands in front of a limit: the name of a log, then the limit itself, and whether it says what must never be.
fn head(rest: &str) -> (Option<String>, &str, bool) {
    match never(rest) {
        Some(r) => (None, r, true),
        None => match rest.split_once(':').filter(|(f, r)| !f.is_empty() && !f.contains(['<', '>', '≤', '≥', '{', '(']) && !r.trim().is_empty()) {
            Some((f, r)) => (Some(f.trim().to_string()), never(r.trim()).unwrap_or(r.trim()), never(r.trim()).is_some()),
            None => (None, rest, false),
        },
    }
}

/// Whether a limit on one signal is `Never: Climb rate < 0`, with a 0 that has no unit behind it. 0 is 0 in every unit, so it is
/// held in the unit of the signal. "0 no unit" is not that: it says that the signal has none.
pub fn bare_zero(l: &Limit) -> bool {
    fn zero(n: &Node) -> bool {
        match n { Node::Num(x) => *x == 0., Node::Neg(a) => zero(a), _ => false }
    }
    if !l.unit.is_empty() || [l.least, l.most].into_iter().flatten().any(|x| x != 0.) {
        return false;
    }
    let (_, _, rest) = day::extras(bare(&l.text).0);
    let (_, rest, forbids) = head(rest);
    forbids && matches!(expr::condition(rest, &mut vec![], Some(true)), Ok((Cond::Cmp { left, right, .. }, None)) if zero(&left) || zero(&right))
}

/// The signs of comparison outside of {}: where each begins, and whether it is `<` or `>` alone.
fn signs(line: &str) -> Vec<(usize, bool)> {
    let (mut out, mut inside) = (vec![], false);
    for (i, c) in line.char_indices() {
        match c {
            '{' => inside = true,
            '}' => inside = false,
            '<' | '>' if !inside => out.push((i, !line[i + 1..].starts_with('='))),
            '≤' | '≥' if !inside => out.push((i, false)),
            _ => {}
        }
    }
    out
}

/// Whether this can only be a formula: it calls a function, or it has a sign between spaces. "temp-motor" is a name.
fn formula(text: &str) -> bool {
    text.starts_with(['(', '{']) || [" + ", " - ", " * ", " / "].iter().any(|s| text.contains(s)) || calls(text)
}

fn calls(text: &str) -> bool {
    const CALLS: [&str; 20] = ["abs(", "sqrt(", "sin(", "cos(", "tan(", "asin(", "acos(", "atan(", "atan2(", "min(", "max(", "hypot(", "deg(", "rad(", "ln(", "deriv(", "integral(", "lowpass(", "mean(", "if("];
    let call = |c: &str| text.match_indices(c).any(|(i, _)| !text[..i].ends_with(|p: char| p.is_alphanumeric() || matches!(p, '_' | '.' | ' ')) || text[..i].trim_end().ends_with(['+', '-', '*', '/', '(', ',', '^']));
    CALLS.iter().any(|c| call(c))
}

/// The part in front of the sign without its last word, when that is one like "max", and which one it is.
fn asked(left: &str, over: bool) -> Option<(&str, &'static str)> {
    let words: [(&str, &'static str); 8] = [("max", MAX), ("maximum", MAX), ("highest", MAX), ("min", MIN), ("minimum", MIN), ("lowest", MIN), ("within", ALL), ("stays", ALL)];
    let (rest, last) = left.rsplit_once(char::is_whitespace)?;
    let what = words.iter().find(|w| last.eq_ignore_ascii_case(w.0))?.1;
    // "max <=" is every sample. "max >=" is not, and a formula has no such limit.
    (what == ALL || (what == MAX) == over).then_some((rest.trim_end(), what))
}

/// Reads one line. An error is for a line that can be nothing but a rule.
pub fn read(line: &str) -> Result<Line, String> {
    let (body, requirement) = bare(line);
    let (_, allow, rest) = day::extras(body);
    let (file, rest, forbids) = head(rest);
    let small = rest.to_lowercase();
    let signs = signs(rest);
    let worded = [" over ", " above ", " under ", " below "].iter().any(|w| small.contains(w));
    let joined = small.contains(" while ");
    let (mut text, mut what) = (rest.to_string(), ALL);
    // It can also be the name of a column, "Cell 1 - Cell 2 (V)", when nothing but a sign between spaces speaks for a formula.
    let mut name_too = false;
    if !forbids {
        match signs.as_slice() {
            [] if joined && worded => return Err("say whether this must be so or must not be so. Write \"Never:\" in front when it must not, such as Never: Battery current over 40 A while Cell voltage under 3.5 V".into()),
            [] => return Ok(Line::Ordinary),
            [(at, false)] if !joined => {
                let (left, right) = (rest[..*at].trim_end(), rest[*at..].trim_start_matches(['<', '>', '=', '≤', '≥']).trim_start());
                let word = asked(left, rest[*at..].starts_with(['<', '≤']));
                let name = word.map_or(left, |w| w.0);
                let number = right.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
                if !formula(name) && (number || right.is_empty()) {
                    return Ok(Line::Ordinary);
                }
                name_too = number && !name.contains('{') && !name.starts_with('(') && formula(name) && !calls(name);
                if let Some((name, w)) = word {
                    (text, what) = (format!("{name} {}", &rest[*at..]), w);
                }
            }
            _ => {}
        }
    }
    let requirement = requirement?;
    let mut names = vec![];
    let (first, second) = match expr::condition(&text, &mut names, Some(forbids)) {
        Err(_) if name_too => return Ok(Line::Ordinary),
        read => read?,
    };
    if names.is_empty() {
        return Err("write a channel or a signal. This compares numbers only".into());
    }
    if let Some(n) = names.iter().find(|n| n.contains('*')) {
        return Err(format!("\"{n}\" fits several signals. A formula takes one signal by its name"));
    }
    for c in std::iter::once(&first).chain(&second) {
        bare_number(c, &names)?;
    }
    let made = |of: String, what, least, most, unit: &str| Limit { text: line.trim().into(), file: file.clone(), of, what, least, most, unit: unit.into(), requirement: requirement.clone() };
    // One formula and one number: its value says more than the length of a breach.
    let alone = if second.is_none() { one_number(&first, forbids, false) } else { None };
    if let Some((node, said, most, limit, unit)) = alone {
        let l = made(said, what, Some(limit).filter(|_| !most), Some(limit).filter(|_| most), unit);
        if let Node::Sig(k) = node {
            return Ok(Line::Signal(Limit { of: names[k].clone(), ..l }));
        }
        let value = Some(node);
        let breach = if forbids { first } else { Cond::Not(Box::new(first)) };
        return Ok(Line::Rule(Rule { names, breach, only: None, value }, l));
    }
    let l = made(if forbids { format!("Never {text}") } else { text.clone() }, BREACH, None, Some(allow.unwrap_or(0.)), "s");
    let says = || small.find(" while ").and_then(|i| text.get(i + 7..)).unwrap_or("").trim().to_string();
    let (breach, only) = match (forbids, second) {
        (true, None) => (first, None),
        (true, Some(b)) => (Cond::All(vec![first, b]), None),
        (false, None) => (Cond::Not(Box::new(first)), None),
        (false, Some(b)) => (Cond::All(vec![Cond::Not(Box::new(first)), b.clone()]), Some((b, says()))),
    };
    Ok(Line::Rule(Rule { names, breach, only, value: None }, l))
}

/// The rule of a limit that was read, when it has one.
pub fn rule(l: &Limit) -> Option<Rule> {
    if crate::trends::is(&l.text) {
        return None;
    }
    match read(&l.text) { Ok(Line::Rule(r, _)) => Some(r), _ => None }
}

/// A comparison of a formula with a number whose breach is "beyond the number": the formula, its words, whether the number is the
/// most, the number and its unit. `Never: x > 5` and `x <= 5` are that. `x < 5` is not: 5 itself would be a breach. With `strict`
/// it is the other way round.
fn one_number(c: &Cond, forbids: bool, strict: bool) -> Option<(Node, String, bool, f64, &'static str)> {
    let Cond::Cmp { op, equal, left, right, said } = c else { return None };
    if (*equal == forbids) != strict {
        return None;
    }
    let number = |n: &Node| match n {
        Node::Num(x) => Some((*x, "")),
        Node::Qty(x, u) => Some((*x, *u)),
        Node::Neg(a) => match **a { Node::Num(x) => Some((-x, "")), Node::Qty(x, u) => Some((-x, u)), _ => None },
        _ => None,
    };
    let (node, words, op, (x, u)) = match (number(left), number(right)) {
        (None, Some(n)) => (left, &said[0], *op, n),
        (Some(n), None) => (right, &said[1], if *op == '<' { '>' } else { '<' }, n),
        _ => return None,
    };
    Some((node.clone(), words.clone(), (op == '<') != forbids, x, u))
}

/// A signal that is only counted, or that its maker documents without a unit, needs none behind its number.
pub(crate) fn counted(name: &str) -> bool {
    name.contains("actuator_motors") && name.contains(".control") || day::plain_name(day::kind(name)).is_some_and(|n| matches!(n, "Clipping" | "Satellites"))
}

/// Refuses a number without a unit right beside a signal: "Roll > 30" can be degrees or radians.
fn bare_number(c: &Cond, names: &[String]) -> Result<(), String> {
    fn alone(n: &Node) -> Option<usize> {
        match n {
            Node::Sig(k) => Some(*k),
            Node::Neg(a) => alone(a),
            Node::Call("abs", a) => a.first().and_then(alone),
            _ => None,
        }
    }
    fn plain(n: &Node) -> bool {
        match n { Node::Num(x) => *x != 0., Node::Neg(a) => plain(a), _ => false }
    }
    match c {
        Cond::Cmp { left, right, said, .. } => {
            let bad = match (alone(left), alone(right)) {
                (Some(k), _) if plain(right) => Some((k, &said[1])),
                (_, Some(k)) if plain(left) => Some((k, &said[0])),
                _ => None,
            };
            match bad.filter(|(k, _)| !counted(&names[*k])) {
                Some((k, n)) => Err(format!("\"{n}\" has no unit. Write the unit of {} behind it, or \"no unit\" for a signal without one", names[k])),
                None => Ok(()),
            }
        }
        Cond::All(a) | Cond::Any(a) => a.iter().try_for_each(|c| bare_number(c, names)),
        Cond::Not(a) => bare_number(a, names),
    }
}

// ---- Units ----

/// The units that every other is made of. An angle in degrees and one in radians are kept apart, and so is a frequency from a
/// rate of turn: 1 Hz is 2 pi rad/s.
const BASES: [&str; 11] = ["m", "s", "V", "A", "°", "rad", "°C", "Pa", "rpm", "%", "Hz"];
type Powers = [i8; 11];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Dim {
    of: Powers,
    /// A signal without a unit is in it.
    raw: bool,
    /// Somebody wrote "no unit".
    said: bool,
    /// Made of bare numbers only, and whether it is 0: 0 is 0 in every unit.
    bare: bool,
    zero: bool,
}

const NONE: Dim = Dim { of: [0; 11], raw: false, said: false, bare: false, zero: false };

/// The powers of a plain unit: m/s² is m once and s minus two times.
fn powers(u: &str) -> Option<Powers> {
    let of = |p: &[(&str, i8)]| {
        let mut d = [0; 11];
        for (u, n) in p {
            d[BASES.iter().position(|b| b == u)?] = *n;
        }
        Some(d)
    };
    match u {
        "" => Some([0; 11]),
        "°/s" => of(&[("°", 1), ("s", -1)]),
        "rad/s" => of(&[("rad", 1), ("s", -1)]),
        "m/s" => of(&[("m", 1), ("s", -1)]),
        "m/s²" => of(&[("m", 1), ("s", -2)]),
        "W" => of(&[("V", 1), ("A", 1)]),
        "J" => of(&[("V", 1), ("A", 1), ("s", 1)]),
        "A·s" => of(&[("A", 1), ("s", 1)]),
        "Ω" => of(&[("V", 1), ("A", -1)]),
        "V/s" => of(&[("V", 1), ("s", -1)]),
        "A/s" => of(&[("A", 1), ("s", -1)]),
        "°C/s" => of(&[("°C", 1), ("s", -1)]),
        u => of(&[(u, 1)]),
    }
}

/// In words, for a reason: "in m/s", "without a unit".
fn words(d: &Dim) -> String {
    const NAMED: [&str; 11] = ["°/s", "rad/s", "m/s", "m/s²", "W", "J", "A·s", "Ω", "V/s", "A/s", "°C/s"];
    if d.of == [0; 11] {
        return "without a unit".into();
    }
    if let Some(u) = NAMED.iter().find(|u| powers(u) == Some(d.of)) {
        return format!("in {u}");
    }
    let all: Vec<String> = BASES.iter().zip(d.of).filter(|(_, n)| *n != 0).map(|(b, n)| if n == 1 { b.to_string() } else { format!("{b}^{n}") }).collect();
    format!("in {}", all.join("·"))
}

/// Two values that are added or compared have to be of one kind. An angle in radians is also a plain number: a radius times a rate of
/// turn is a speed. But a number that somebody wrote beside an angle can be meant in degrees, so that one needs its unit.
fn alike(a: &Dim, b: &Dim) -> Result<Dim, String> {
    let flat = |d: &Dim| { let mut d = d.of; d[5] = 0; d };
    let one = Dim { of: if a.bare { b.of } else { a.of }, raw: a.raw || b.raw, said: a.said || b.said, bare: a.bare && b.bare, zero: a.zero && b.zero };
    let written = |d: &Dim| d.of == [0; 11] && (d.bare || d.said);
    if a.bare && a.zero || b.bare && b.zero || a.of == b.of {
        return Ok(one);
    }
    if flat(a) == flat(b) {
        return match (written(a), written(b)) {
            (false, false) => Ok(one),
            (is_a, _) => Err(format!("A value {} is added to or compared with a number without a unit. Write rad behind the number, or put deg( ) around the value and write deg behind the number.", words(if is_a { b } else { a }))),
        };
    }
    if a.bare || b.bare {
        return Err(format!("A number without a unit is added to or compared with a value {}. Write its unit behind it.", words(if a.bare { b } else { a })));
    }
    Err(format!("A value {} is added to or compared with one {}.", words(a), words(b)))
}

/// The unit of a formula, or why it has none.
fn dim(n: &Node, signals: &[Dim]) -> Result<Dim, String> {
    let sum = |a: &Dim, b: &Dim, k: i8| -> Result<Powers, String> {
        let mut d = a.of;
        for (x, y) in d.iter_mut().zip(b.of) {
            *x = y.checked_mul(k).and_then(|y| x.checked_add(y)).ok_or("The unit of the formula is not possible.")?;
        }
        Ok(d)
    };
    let mixed = |a: &Dim, b: &Dim, of: Powers| Dim { of, raw: a.raw || b.raw, said: a.said || b.said, bare: a.bare && b.bare, zero: false };
    Ok(match n {
        // pi is a number of radians, and nobody means it in degrees.
        Node::Num(x) => Dim { bare: *x != std::f64::consts::PI, zero: *x == 0., ..NONE },
        Node::Qty(_, u) => Dim { of: powers(u).ok_or_else(|| format!("The unit {u} cannot stand in a formula."))?, said: u.is_empty(), ..NONE },
        Node::Sig(k) => signals[*k],
        Node::Neg(a) => dim(a, signals)?,
        Node::Bin(op, a, b) => {
            let (a, d) = (dim(a, signals)?, (&**b, dim(b, signals)?));
            match op {
                '+' | '-' => alike(&a, &d.1)?,
                '*' => mixed(&a, &d.1, sum(&a, &d.1, 1)?),
                '/' => mixed(&a, &d.1, sum(&a, &d.1, -1)?),
                _ => {
                    if d.1.of != [0; 11] {
                        return Err("The power behind ^ is a plain number.".into());
                    }
                    let mut of = a.of;
                    if of != [0; 11] {
                        let k = match d.0 { Node::Num(k) => *k, Node::Neg(m) => match **m { Node::Num(k) => -k, _ => f64::NAN }, _ => f64::NAN };
                        for x in &mut of {
                            let y = f64::from(*x) * k;
                            if !(y.fract() == 0. && y.abs() < 100.) {
                                return Err(format!("A value {} has no such power.", words(&a)));
                            }
                            *x = y as i8;
                        }
                    }
                    mixed(&a, &d.1, of)
                }
            }
        }
        Node::If(_, v) => {
            compared(&dim(&v[0], signals)?, &dim(&v[1], signals)?)?;
            alike(&dim(&v[2], signals)?, &dim(&v[3], signals)?)?
        }
        Node::Call(f, v) => {
            let a = dim(&v[0], signals)?;
            let angle = |u: usize| a.of.iter().enumerate().all(|(i, n)| *n == 0 || i == u && *n == 1);
            let made = |i: usize| { let mut of = [0; 11]; of[i] = 1; Dim { of, bare: false, zero: false, ..a } };
            match *f {
                "abs" | "lowpass" | "mean" => Dim { zero: false, ..a },
                "min" | "max" | "hypot" => alike(&a, &dim(&v[1], signals)?)?,
                "atan2" => { alike(&a, &dim(&v[1], signals)?)?; made(5) }
                "sqrt" => {
                    if a.of.iter().any(|n| n % 2 != 0) {
                        return Err(format!("A value {} has no square root with a unit.", words(&a)));
                    }
                    Dim { of: a.of.map(|n| n / 2), zero: false, ..a }
                }
                "sin" | "cos" | "tan" => {
                    if !angle(5) {
                        return Err(format!("{f} takes an angle in radians, and this one is {}. Write {f}(rad( )) around degrees.", words(&a)));
                    }
                    Dim { of: [0; 11], bare: a.bare, zero: false, ..a }
                }
                "asin" | "acos" | "atan" | "ln" if a.of != [0; 11] => return Err(format!("{f} takes a plain number, and this value is {}.", words(&a))),
                "ln" => Dim { zero: false, ..a },
                "asin" | "acos" | "atan" => made(5),
                "deg" if angle(5) => made(4),
                "rad" if angle(4) => made(5),
                "deg" | "rad" => return Err(format!("{f} takes an angle, and this value is {}.", words(&a))),
                "deriv" => Dim { of: sum(&a, &Dim { of: powers("s").unwrap_or_default(), ..NONE }, -1)?, bare: false, zero: false, ..a },
                _ => Dim { of: sum(&a, &Dim { of: powers("s").unwrap_or_default(), ..NONE }, 1)?, bare: false, zero: false, ..a },
            }
        }
    })
}

/// Whether two values can be held against each other. A signal without a unit only when somebody says that there is none.
fn compared(a: &Dim, b: &Dim) -> Result<(), String> {
    let d = alike(a, b)?;
    if d.raw && !d.said && !(a.bare && a.zero || b.bare && b.zero) {
        return Err("The log gives no unit for a signal in this limit. Write \"no unit\" after the number to check the raw value.".into());
    }
    Ok(())
}

fn units(c: &Cond, signals: &[Dim]) -> Result<(), String> {
    match c {
        Cond::Cmp { left, right, .. } => compared(&dim(left, signals)?, &dim(right, signals)?),
        Cond::All(a) | Cond::Any(a) => a.iter().try_for_each(|c| units(c, signals)),
        Cond::Not(a) => units(a, signals),
    }
}

/// Whether the altitudes and positions that a condition joins are measured from the same place: see [`crate::frames`].
fn same_place(c: &Cond, channels: &[&Channel], names: &[String]) -> Result<(), String> {
    let all: Vec<Option<frames::Frame>> = channels.iter().enumerate().map(|(k, c)| frames::of(k, c)).collect();
    frames::check(c, &all, names)
}

// ---- Values at one time ----

/// Why something is not known at a time. The number is the place of the signal.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Why {
    /// A signal begins a little later than the flight, or ends a little earlier. That is how logs are. Its place, from when and how
    /// long, when that is longer than its usual gap: see [`both`].
    Edge(Option<(usize, f64, f64)>),
    Close,
    NoValue,
    Hidden,
    Stuck(usize),
    Lost(usize),
    /// From when and how long.
    Gap(usize, f64, f64),
}

/// A signal alone may begin a little late. One that is joined with a signal that is there at that time is missing: nobody knows what
/// their difference was. `there`: whether the other side is known and has a signal in it.
fn late(w: Why, there: bool) -> Why {
    match w { Why::Edge(Some((k, from, long))) if there => Why::Gap(k, from, long), w => w }
}

fn worse(a: Why, b: Why) -> Why {
    let rank = |w: &Why| match w { Why::Edge(None) => 0, Why::Edge(Some(_)) => 1, Why::Close => 2, Why::NoValue => 3, Why::Hidden => 4, Why::Stuck(_) => 5, Why::Lost(_) => 6, Why::Gap(..) => 7 };
    if rank(&b) > rank(&a) { b } else { a }
}

/// A value and how far it may be off.
type Value = Result<(f64, f64), Why>;

/// One signal as a limit reads it.
#[derive(Debug, Clone, Default)]
struct Input {
    /// Its place in the names of the rule.
    of: usize,
    t: Vec<f64>,
    v: Vec<f64>,
    /// How far each value may be off, or one number for all of them.
    off: Vec<f64>,
    /// The same numbers counted on past a full turn, for a heading.
    turned: Option<Vec<f64>>,
    /// The times of each sensor, the longest step that is read across, and how late it may begin.
    clocks: Vec<(Vec<f64>, f64, f64)>,
    /// Times of samples that are no number, or that the vehicle does not trust.
    lost: Vec<f64>,
    still: Vec<(f64, f64)>,
    /// Between two samples the last one stands.
    keep: bool,
    /// Half a turn, for a heading.
    half: Option<f64>,
    hidden: bool,
}

impl Input {
    fn new(of: usize, c: &Channel, s: &Series, spans: &[Span]) -> Input {
        let mut i = Input { of, off: vec![c.doubt], ..Input::default() };
        let mut lost: Vec<f64> = c.empty.iter().chain(&c.missing).copied().collect();
        // What the vehicle itself marked before its first good sample, on the ground, is no loss. In the air it is in `empty`.
        let first = if c.clocks.is_empty() { 0 } else { s.v.iter().position(|v| v.is_finite()).unwrap_or(0) };
        for (k, (t, v)) in s.t.iter().zip(&s.v).enumerate() {
            if v.is_finite() {
                i.t.push(*t);
                i.v.push(*v);
            } else if k >= first {
                lost.push(*t);
            }
        }
        lost.sort_by(f64::total_cmp);
        i.lost = lost;
        i.clocks = if c.clocks.is_empty() { vec![clock(&c.from, i.t.clone())] } else { c.clocks.iter().map(|t| clock(&c.from, t.clone())).collect() };
        i.still = c.still.iter().filter(|a| day::shared((a.0, a.1), spans) >= 10.).map(|a| (a.0, a.1)).collect();
        let u = c.unit.as_deref().unwrap_or("");
        i.keep = crate::gps::on_change(&c.from) || u.is_empty() && i.v.iter().all(|v| v.fract() == 0.);
        let small = c.name.to_lowercase();
        let rate = matches!(u, "°/s" | "rad/s") || u.is_empty() && (small.contains("rate") || small.contains("speed"));
        let per = match u { "°" => Some(std::f64::consts::PI / 180.), "rad" => Some(1.), _ => None };
        i.half = crate::usable::half_turn(&c.name, &Series { t: vec![], v: i.v.clone() }, per).filter(|_| !rate);
        i.turned = i.half.map(|h| {
            let mut add = 0.;
            let mut out = Vec::with_capacity(i.v.len());
            for (k, v) in i.v.iter().enumerate() {
                if k > 0 {
                    let step = v - i.v[k - 1];
                    add -= if step.abs() > h { 2. * h * step.signum() } else { 0. };
                }
                out.push(v + add);
            }
            out
        });
        i
    }

    /// Its value at a time of the span `p`. `along`: a heading counted on past a full turn, for what looks along the time. `keep`: the
    /// last sample stands until the next one.
    fn at(&self, t: f64, p: &Span, whole: bool, along: bool, keep: bool) -> Value {
        if self.hidden {
            return Err(Why::Hidden);
        }
        if self.still.iter().any(|a| t >= a.0 && t <= a.1) {
            return Err(Why::Stuck(self.of));
        }
        // A little late or a little early, and whether that is more than a usual gap.
        let edge_of = |gap: f64, from: f64, long: f64| Why::Edge((long > gap * (1. + 1e-9)).then_some((self.of, from, long)));
        let mut bad: Option<Why> = None;
        for (c, gap, edge) in &self.clocks {
            let i = c.partition_point(|x| *x <= t);
            let why = match (i.checked_sub(1).map(|i| c[i]), c.get(i)) {
                (Some(a), _) if a == t => None,
                (Some(a), Some(b)) => (b - a > gap * (1. + 1e-9)).then_some(Why::Gap(self.of, a, b - a)),
                (None, Some(b)) => {
                    let late = b - p.from;
                    let may = if whole && *b <= p.to { edge.max(5.) } else { *edge };
                    Some(if late <= may { edge_of(*gap, p.from, late) } else { Why::Gap(self.of, p.from, late.min(p.to - p.from)) })
                }
                (Some(a), None) => Some(if p.to - a <= *edge { edge_of(*gap, a, p.to - a) } else { Why::Gap(self.of, a, p.to - a) }),
                (None, None) => Some(Why::Gap(self.of, p.from, p.to - p.from)),
            };
            if let Some(w) = why {
                bad = Some(bad.map_or(w, |b| worse(b, w)));
            }
        }
        let i = self.t.partition_point(|x| *x <= t);
        let (last, next) = (i.checked_sub(1), self.t.get(i).copied());
        // A sample that is no number, here or between the two around this time: what it would have said is not known. A signal that
        // begins or ends with such samples is not one that is a little late: there was something, and nobody can read it.
        let lost = match last {
            Some(k) if self.t[k] == t => self.lost.binary_search_by(|x| x.total_cmp(&t)).is_ok(),
            Some(k) => self.lost.get(self.lost.partition_point(|x| *x < self.t[k])).is_some_and(|x| *x <= next.unwrap_or(p.to)),
            None => self.lost.get(self.lost.partition_point(|x| *x < p.from)).is_some_and(|x| *x <= t),
        };
        if lost {
            bad = Some(bad.map_or(Why::Lost(self.of), |b| worse(b, Why::Lost(self.of))));
        }
        if let Some(w) = bad {
            return Err(w);
        }
        let Some(k) = last else {
            // Its sensors were there, and the vehicle did not trust them yet.
            let gap = self.clocks.iter().map(|c| c.1).fold(0., f64::max);
            return Err(next.map_or(Why::Lost(self.of), |n| edge_of(gap, p.from, n.min(p.to) - p.from)));
        };
        let off = |k: usize| self.off.get(k).or(self.off.first()).copied().unwrap_or(0.);
        let v = self.turned.as_ref().filter(|_| along).unwrap_or(&self.v);
        if self.t[k] == t {
            return Ok((v[k], off(k)));
        }
        let Some(next) = next else { return Err(Why::Lost(self.of)) };
        let wraps = !along && self.half.is_some_and(|h| (v[i] - v[k]).abs() > h);
        if self.keep || keep || wraps {
            return Ok((v[k], off(k)));
        }
        Ok((v[k] + (v[i] - v[k]) * (t - self.t[k]) / (next - self.t[k]), off(k).max(off(i))))
    }
}

/// The times of a sensor, with the longest step that is read across and how late it may begin: those of a limit on one signal.
fn clock(name: &str, t: Vec<f64>) -> (Vec<f64>, f64, f64) {
    let (gap, edge) = (day::judged(name, &t), day::step_of(&t).map_or(1., |m| (2. * m).max(1.)));
    (t, gap, edge)
}

/// The times at which a limit is looked at, and the span that each is in.
struct Grid<'a> {
    t: Vec<f64>,
    of: Vec<usize>,
    spans: &'a [Span],
    whole: bool,
}

impl<'a> Grid<'a> {
    /// Every sample of every signal, and one time in each gap, so that a gap is looked at although nobody has a sample in it.
    fn new<'i>(inputs: impl IntoIterator<Item = &'i Input> + Clone, spans: &'a [Span], whole: bool) -> Grid<'a> {
        let mut g = Grid { t: vec![], of: vec![], spans, whole };
        for (n, p) in spans.iter().enumerate() {
            let mut t: Vec<f64> = vec![];
            for i in inputs.clone() {
                t.extend(&i.t[i.t.partition_point(|t| *t < p.from)..i.t.partition_point(|t| *t <= p.to)]);
                t.extend(i.lost.iter().filter(|t| **t >= p.from && **t <= p.to));
                for (c, gap, edge) in &i.clocks {
                    let begins = |from: f64, to: f64| (from + (to - from) * 1e-6).max(p.from);
                    t.extend(c.windows(2).filter(|w| w[1] - w[0] > gap * (1. + 1e-9) && w[0] < p.to && w[1] > p.from).map(|w| begins(w[0], w[1])));
                    match (c.first(), c.last()) {
                        (Some(a), Some(b)) => {
                            t.extend((a - p.from > gap.min(*edge)).then_some(p.from));
                            t.extend((p.to - b > gap.min(*edge)).then(|| begins(*b, p.to)));
                        }
                        _ => t.push(p.from),
                    }
                }
            }
            if t.is_empty() {
                t.push(p.from);
            }
            t.sort_by(f64::total_cmp);
            t.dedup();
            g.of.extend(t.iter().map(|_| n));
            g.t.append(&mut t);
        }
        g
    }

    /// Where a state ends that began at `i` and is no longer so at `end`: at the next time in the same span.
    fn until(&self, i: usize, end: usize) -> Option<f64> {
        self.t.get(end).copied().filter(|_| self.of[end] == self.of[i])
    }
}

/// Everything that a formula is worked out from.
struct Work<'a> {
    inputs: &'a [Input],
    grid: &'a Grid<'a>,
    along: bool,
    /// The signals whose last sample stands until the next one, instead of the straight line to it.
    keep: &'a [usize],
}

impl Work<'_> {
    fn values(&self, n: &Node) -> Vec<Value> {
        let g = self.grid;
        let has = |n: &Node| !crate::formulas::used(n).is_empty();
        let two = |a: &Node, b: &Node, f: &dyn Fn((f64, f64), (f64, f64)) -> Value| -> Vec<Value> {
            let (in_a, in_b) = (has(a), has(b));
            self.values(a).into_iter().zip(self.values(b)).map(|(a, b)| match (a, b) {
                (Ok(a), Ok(b)) => f(a, b),
                (Err(a), Err(b)) => Err(worse(a, b)),
                (Err(w), _) => Err(late(w, in_b)),
                (_, Err(w)) => Err(late(w, in_a)),
            }).collect()
        };
        match n {
            Node::Num(x) | Node::Qty(x, _) => vec![Ok((*x, 0.)); g.t.len()],
            Node::Sig(k) => g.t.iter().zip(&g.of).map(|(t, p)| self.inputs[*k].at(*t, &g.spans[*p], g.whole, self.along, self.keep.contains(k))).collect(),
            Node::Neg(a) => self.values(a).into_iter().map(|v| v.map(|(v, e)| (-v, e))).collect(),
            Node::Bin(op, a, b) => two(a, b, &|(a, ea), (b, eb)| known(match op {
                '+' => (a + b, ea + eb),
                '-' => (a - b, ea + eb),
                '*' => (a * b, a.abs() * eb + b.abs() * ea + ea * eb),
                // The largest quotient that both can make, when 0 is not within the doubt of the lower one.
                '/' if b.abs() > eb => (a / b, (a.abs() + ea) / (b.abs() - eb) - a.abs() / b.abs()),
                '/' => (f64::NAN, 0.),
                // 1 / x has no end when 0 is within the doubt of x.
                _ if b < 0. && a.abs() <= ea => (f64::NAN, 0.),
                _ => (a.powf(b), [a - ea, a + ea].into_iter().flat_map(|x| [x.powf(b - eb), x.powf(b + eb)]).map(|x| (x - a.powf(b)).abs()).filter(|d| d.is_finite()).fold(0., f64::max)),
            })),
            Node::If(op, v) => {
                let (yes, no) = (self.values(&v[2]), self.values(&v[3]));
                let holds = two(&v[0], &v[1], &|a, b| match compare(a, b, op.starts_with('<'), op.ends_with('=')) {
                    Some(true) => Ok((1., 0.)),
                    Some(false) => Ok((0., 0.)),
                    None => Err(Why::Close),
                });
                let (asked, picked) = (has(&v[0]) || has(&v[1]), has(&v[2]) || has(&v[3]));
                holds.into_iter().zip(yes.into_iter().zip(no)).map(|(h, (yes, no))| match h {
                    Ok((h, _)) => (if h == 1. { yes } else { no }).map_err(|w| late(w, asked)),
                    Err(w) => Err(late(w, picked && (yes.is_ok() || no.is_ok()))),
                }).collect()
            }
            Node::Call(f, v) if matches!(*f, "deriv" | "integral" | "lowpass" | "mean") => {
                let mut used = crate::formulas::used(&v[0]);
                used.sort_unstable();
                used.dedup();
                let (i, hole) = self.over_time(f, v, &used);
                let keep = used.iter().any(|k| self.keep.contains(k));
                g.t.iter().zip(&g.of).map(|(t, p)| {
                    let p = &g.spans[*p];
                    // Where one of its signals is not known, it is not known either, and for the same reason.
                    let gone: Vec<Why> = used.iter().filter_map(|k| self.inputs[*k].at(*t, p, g.whole, true, false).err()).collect();
                    if let Some(w) = gone.iter().copied().reduce(worse) {
                        return Err(late(w, gone.len() < used.len()));
                    }
                    if i.t.is_empty() {
                        return Err(hole);
                    }
                    i.at(*t, p, g.whole, false, keep).map_err(|w| if matches!(w, Why::Lost(_) | Why::Gap(..)) { hole } else { w })
                }).collect()
            }
            Node::Call(f, v) if v.len() == 2 => two(&v[0], &v[1], &|(a, ea), (b, eb)| known((expr::call(f, a, b), match *f {
                "min" | "max" => ea.max(eb),
                "hypot" => ea.hypot(eb),
                // The angle that a circle around the point can turn it by, half a turn when the center is within it.
                _ => { let (r, d) = (a.hypot(b), ea.hypot(eb)); if d == 0. { 0. } else if d >= r { std::f64::consts::PI } else { (d / r).asin() } }
            }))),
            Node::Call(f, v) => self.values(&v[0]).into_iter().map(|x| x.and_then(|(a, e)| known((expr::call(f, a, f64::NAN), match *f {
                // None of these changes faster than what it is of.
                "abs" | "sin" | "cos" | "atan" => e,
                "ln" if e > 0. && a <= e => f64::INFINITY,
                _ => ends(a, e, |a| expr::call(f, a, f64::NAN)),
            })))).collect(),
        }
    }

    /// deriv, integral, lowpass and mean: worked out over the whole log at the samples of what they are of, and then read as any
    /// other signal is. `used`: the signals in it. With it why there is no value where all of those are known.
    fn over_time(&self, f: &str, args: &[Node], used: &[usize]) -> (Input, Why) {
        let of = used.first().copied().unwrap_or(0);
        let ends = used.iter().filter_map(|k| { let t = &self.inputs[*k].t; Some((*t.first()?, *t.last()?)) });
        let Some((from, to)) = ends.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return (Input::default(), Why::NoValue) };
        let spans = [Span { from, to, name: String::new() }];
        // A gap in one of the signals has a time of its own here, without a value. So nothing is worked out across it, although
        // another signal has samples in it.
        let inner = Grid::new(used.iter().map(|k| &self.inputs[*k]), &spans, self.grid.whole);
        let x = Work { inputs: self.inputs, grid: &inner, along: true, keep: &[] }.values(&args[0]);
        let (v, e): (Vec<f64>, Vec<f64>) = x.iter().map(|x| x.unwrap_or((f64::NAN, 0.))).unzip();
        let gap = used.iter().flat_map(|k| &self.inputs[*k].clocks).map(|c| c.1).fold(0., f64::max);
        let span = match args.get(1) { Some(Node::Num(s) | Node::Qty(s, _)) => *s, _ => 0. };
        let t = &inner.t;
        let made = expr::over_time(f, &v, span, t, gap);
        // How far off: the slope between two samples that are off to different sides, the sum of all that was added, and for a mean
        // or a filter no more than the worst that went into it.
        let most = e.iter().copied().fold(0., f64::max);
        let mut sum = 0.;
        let off: Vec<f64> = (0..t.len()).map(|i| {
            let step = |i: usize| t[i] - t[i - 1];
            match f {
                "deriv" => {
                    let before = (i > 0 && v[i - 1].is_finite()).then(|| (e[i] + e[i - 1]) / step(i));
                    let after = (i + 1 < t.len() && v[i + 1].is_finite()).then(|| (e[i] + e[i + 1]) / step(i + 1));
                    before.unwrap_or(0.).max(after.unwrap_or(0.))
                }
                "integral" => {
                    sum += if i > 0 { (e[i] + e[i - 1]) / 2. * step(i) } else { 0. };
                    sum
                }
                _ => most,
            }
        }).collect();
        let mut out = Input { of, ..Input::default() };
        for i in 0..t.len() {
            if made[i].is_finite() {
                out.t.push(t[i]);
                out.v.push(made[i]);
                out.off.push(off[i]);
            } else if !matches!(x[i], Err(Why::Edge(_))) {
                out.lost.push(t[i]);
            }
        }
        // Its gaps are those of what it is of, and where a run of samples was too short to say anything.
        let edge = used.iter().flat_map(|k| &self.inputs[*k].clocks).map(|c| c.2).fold(1., f64::max);
        out.clocks = vec![(out.t.clone(), gap, edge)];
        // A sum has no value after the first hole.
        let hole = x.iter().skip_while(|x| x.is_err()).filter_map(|x| x.err()).find(|w| f == "integral" && !matches!(w, Why::Edge(_)));
        (out, hole.unwrap_or(Why::NoValue))
    }

    fn truths(&self, c: &Cond) -> Vec<Truth> {
        join(c, false, &mut |c, not| self.said(c, not))
    }

    /// What one comparison says at each time, or its opposite with `not`.
    fn said(&self, c: &Cond, not: bool) -> Vec<Truth> {
        let Cond::Cmp { op, equal, left, right, .. } = c else { return vec![] };
        let has = |n: &Node| !crate::formulas::used(n).is_empty();
        let (in_left, in_right) = (has(left), has(right));
        self.values(left).into_iter().zip(self.values(right)).map(|(a, b)| match (a, b) {
            (Ok(a), Ok(b)) => compare(a, b, *op == '<', *equal).map_or(Truth::Open(Why::Close), |t| if t != not { Truth::True } else { Truth::False }),
            (Err(a), Err(b)) => Truth::Open(worse(a, b)),
            (Err(w), _) => Truth::Open(late(w, in_right)),
            (_, Err(w)) => Truth::Open(late(w, in_left)),
        }).collect()
    }

    /// The same as `line`, for how long it lasts. A limit on one signal is crossed from its first sample outside to its next one
    /// inside. On the straight line between them it comes back earlier, and that must not make a breach shorter only because another
    /// signal has samples there. So a comparison of signals with the same times stands from one of their samples to the next. One of
    /// signals with different times is only made longer: when it was so at a sample of one of them, until that one has a new sample
    /// or the others end it. With it a signal that has the times of all of them, when there is one.
    fn stands(&self, c: &Cond, not: bool, line: &[Truth]) -> (Vec<Truth>, Option<usize>) {
        let Cond::Cmp { left, right, .. } = c else { return (line.to_vec(), None) };
        let mut used = [crate::formulas::used(left), crate::formulas::used(right)].concat();
        used.sort_unstable();
        used.dedup();
        let mut groups: Vec<Vec<usize>> = vec![];
        for k in used {
            match groups.iter_mut().find(|g| self.inputs[g[0]].t == self.inputs[k].t) {
                Some(g) => g.push(k),
                None => groups.push(vec![k]),
            }
        }
        let one = groups.len() == 1;
        let yes = |t: Truth| matches!(t, Truth::True | Truth::Open(Why::Close));
        let mut out = line.to_vec();
        for group in &groups {
            let kept = Work { inputs: self.inputs, grid: self.grid, along: self.along, keep: group }.said(c, not);
            let own = &self.inputs[group[0]].t;
            // The place of its last sample in this span.
            let mut last: Option<usize> = None;
            for i in 0..out.len() {
                if i > 0 && self.grid.of[i] != self.grid.of[i - 1] {
                    last = None;
                }
                if own.binary_search_by(|x| x.total_cmp(&self.grid.t[i])).is_ok() {
                    last = Some(i);
                }
                let Some(k) = last else { continue };
                if matches!(line[i], Truth::Open(w) if w != Why::Close) {
                    continue;
                }
                if one {
                    out[i] = kept[i];
                } else if out[i] != Truth::True && yes(line[k]) && yes(kept[i]) {
                    out[i] = if line[k] == Truth::True { kept[i] } else { line[k] };
                }
            }
            // One good sample of this signal does not end a breach. It has to be counted here, among its own samples: with a
            // second signal on other times, that one sample stands at two times of the grid, and would pass for two good ones.
            let places: Vec<usize> = (0..out.len()).filter(|i| own.binary_search_by(|x| x.total_cmp(&self.grid.t[*i])).is_ok()).collect();
            for w in places.windows(3) {
                let (a, b, c) = (w[0], w[1], w[2]);
                if self.grid.of[a] == self.grid.of[c] && line[a] == Truth::True && line[b] == Truth::False && line[c] == Truth::True {
                    out[b..c].iter_mut().filter(|t| **t == Truth::False).for_each(|t| *t = Truth::True);
                }
            }
        }
        (out, groups.first().filter(|_| one).map(|g| g[0]))
    }
}

/// A whole condition from what `leaf` says of each comparison in it, or its opposite with `not`. The opposite of "a and b" is "not a, or
/// not b", so that every "and" that is left is one of the breach itself.
fn join(c: &Cond, not: bool, leaf: &mut dyn FnMut(&Cond, bool) -> Vec<Truth>) -> Vec<Truth> {
    let (parts, and) = match c {
        Cond::Cmp { .. } => return leaf(c, not),
        Cond::Not(a) => return join(a, !not, leaf),
        Cond::All(a) => (a, !not),
        Cond::Any(a) => (a, not),
    };
    let mut out: Option<Vec<Truth>> = None;
    for p in parts {
        let part = join(p, not, &mut *leaf);
        out = Some(match out {
            None => part,
            Some(all) => all.into_iter().zip(part).map(|(a, b)| both(a, b, and)).collect(),
        });
    }
    out.unwrap_or_default()
}

/// Two parts with "and" or with "or" between them. "and" is decided by one that is false, "or" by one that is true. Else what is not
/// known stays not known.
///
/// A signal alone may begin a little late. But when the other half of an "and" is so in that time, this is the time that counts, and
/// what the late one would have said decides it: 100 A while nobody knows the voltage. Then the missing piece is a gap.
fn both(a: Truth, b: Truth, and: bool) -> Truth {
    let decides = if and { Truth::False } else { Truth::True };
    match (a, b) {
        (x, y) if x == decides || y == decides => decides,
        (Truth::Open(x), Truth::Open(y)) => Truth::Open(worse(x, y)),
        (Truth::Open(Why::Edge(Some((k, from, long)))), _) | (_, Truth::Open(Why::Edge(Some((k, from, long))))) if and => Truth::Open(Why::Gap(k, from, long)),
        (Truth::Open(x), _) | (_, Truth::Open(x)) => Truth::Open(x),
        (x, _) => x,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Truth {
    True,
    False,
    Open(Why),
}

/// A result that is a number. A doubt that is none is as large as it can be.
fn known((v, e): (f64, f64)) -> Value {
    if v.is_finite() { Ok((v, if e.is_nan() { f64::INFINITY } else { e })) } else { Err(Why::NoValue) }
}

/// How far a function that only rises or only falls is off at both ends of the doubt. An end where it has no value does not count.
fn ends(a: f64, e: f64, f: impl Fn(f64) -> f64) -> f64 {
    if e == 0. {
        return 0.;
    }
    let mid = f(a);
    [a - e, a + e].into_iter().map(|x| (f(x) - mid).abs()).filter(|d| d.is_finite()).fold(0., f64::max)
}

/// Whether the first is under (or over) the second. None when they are nearer to each other than either may be off.
fn compare((a, ea): (f64, f64), (b, eb): (f64, f64), under: bool, equal: bool) -> Option<bool> {
    // The dust of a sum in a computer, as quarter_report::limits::hold has it.
    let d = if (a - b).abs() <= 1e-12 * a.abs().max(b.abs()) { 0. } else { a - b };
    if d.abs() < ea + eb {
        return None;
    }
    Some(if d == 0. { equal } else { (d < 0.) == under })
}

// ---- The answer ----

/// One time of a breach: the places of its first and last sample, and when it ends.
#[derive(Debug, Clone, Copy)]
struct Run {
    first: usize,
    last: usize,
    to: f64,
}

/// The stretches in which `is` holds, one after the other in one span. `end`: when a stretch ends that goes on to the end.
fn runs(g: &Grid, truth: &[Truth], is: impl Fn(&Truth) -> bool, end: impl Fn(usize) -> f64, breach: bool) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    let mut open = false;
    for i in 0..truth.len() {
        if !is(&truth[i]) {
            // One sample that is not so does not end a breach: two in a row do.
            let one = breach && truth[i] == Truth::False && truth.get(i + 1).is_some_and(&is) && g.of.get(i + 1) == Some(&g.of[i]);
            open &= one;
            continue;
        }
        match out.last_mut() {
            Some(r) if open && g.of[r.last] == g.of[i] => r.last = i,
            _ => out.push(Run { first: i, last: i, to: 0. }),
        }
        open = true;
    }
    for r in &mut out {
        r.to = g.until(r.first, r.last + 1).unwrap_or_else(|| end(r.last));
    }
    out
}

/// What one way of reading the signals gives.
struct Found {
    answer: Answer,
    /// The breaches that count, and the longest of all.
    breaches: Vec<day::Crossing>,
    longest: Option<(f64, f64)>,
    /// The value of the formula that is the nearest to its limit, or the furthest beyond it, and when.
    value: Option<(f64, f64)>,
    curve: Series,
    /// The words behind "while" were so at one time at least.
    met: bool,
}

fn look(l: &Limit, rule: &Rule, inputs: &[Input], spans: &[Span], whole: bool, allow: Option<f64>) -> Found {
    let grid = Grid::new(inputs, spans, whole);
    let work = Work { inputs, grid: &grid, along: false, keep: &[] };
    // Each comparison on the straight line between samples, as it stands from sample to sample, and whose samples those are.
    let mut parts: Vec<(Vec<Truth>, Vec<Truth>, Option<usize>)> = vec![];
    let truth = join(&rule.breach, false, &mut |c, not| {
        let line = work.said(c, not);
        if allow.is_some() {
            let (stands, own) = work.stands(c, not, &line);
            parts.push((line.clone(), stands, own));
        }
        line
    });
    // How long a breach is matters only where some of it is allowed.
    let lasting = allow.map(|_| {
        let mut all = parts.iter();
        join(&rule.breach, false, &mut |_, _| all.next().map_or(vec![], |p| p.1.clone()))
    });
    let shown = lasting.as_ref().unwrap_or(&truth);
    // Whether the two readings differ there only in signals with the same samples. Then the longer one is that of a limit on such a
    // signal alone. With two that differ, each made longer from its own samples, nobody knows whether both were so at one time.
    let certain = |r: &Run| {
        let mut other = parts.iter().filter(|p| p.0[r.first..=r.last] != p.1[r.first..=r.last]).map(|p| p.2);
        match other.next() {
            None => true,
            Some(None) => false,
            Some(Some(k)) => other.all(|o| o.is_some_and(|o| inputs[o].t == inputs[k].t)),
        }
    };
    let long = |a: f64, b: f64| allow.is_none_or(|m| b - a > m * (1. + 1e-9) + 1e-9);
    let lasts = |r: &Run| long(grid.t[r.first], r.to);
    // What is no breach at any time on the straight line is none for some seconds either.
    let sure: Vec<Run> = runs(&grid, shown, |t| *t == Truth::True, |i| grid.t[i], true).into_iter().filter(|r| truth[r.first..=r.last].contains(&Truth::True)).collect();
    let straight = runs(&grid, &truth, |t| *t == Truth::True, |i| grid.t[i], true);
    let longest = sure.iter().map(|r| (r.to - grid.t[r.first], grid.t[r.first])).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)));
    let values = rule.value.as_ref().map(|n| work.values(n));
    let up = l.most.is_some();
    let past = |v: f64| if up { v } else { -v };
    let furthest = |from: usize, to: usize| values.as_ref().and_then(|v| (from..to).filter_map(|i| v[i].ok().map(|x| (x.0, grid.t[i]))).max_by(|a, b| past(a.0).total_cmp(&past(b.0)).then(b.1.total_cmp(&a.1))));
    // Whether nothing in the log is known before it, or nothing after it: then it can have begun earlier or gone on.
    let from = inputs.iter().filter_map(|i| i.t.first().copied()).fold(f64::INFINITY, f64::min);
    let to = inputs.iter().filter_map(|i| i.t.last().copied()).fold(f64::NEG_INFINITY, f64::max);
    let cut = |r: &Run| {
        let p = &spans[grid.of[r.first]];
        let silent = |i: usize| grid.of[i] != grid.of[r.first] || matches!(shown[i], Truth::Open(_));
        // Nothing but silence there, or one sample that is not so, which ends nothing.
        let at_most_one = |range: std::ops::Range<usize>| {
            let mut said = range.filter(|i| !silent(*i));
            said.next().is_none_or(|i| shown[i] == Truth::False && said.next().is_none())
        };
        (p.from <= from && at_most_one(0..r.first)) || (p.to >= to && at_most_one(r.last + 1..grid.t.len()))
    };
    let breaches: Vec<day::Crossing> = sure.iter().filter(|r| lasts(r) && (certain(r) || straight.iter().any(|s| lasts(s) && s.first <= r.last && r.first <= s.last))).map(|r| {
        let from = grid.t[r.first];
        let (worst, at) = furthest(r.first, r.last + 1).unwrap_or((r.to - from, from));
        day::Crossing { from, to: r.to, worst, at }
    }).collect();
    let maybe = |t: &Truth| match t { Truth::True => true, Truth::Open(w) => !matches!(w, Why::Edge(_)), Truth::False => false };
    let answer = if !breaches.is_empty() {
        Answer::Crossed
    } else {
        // Not known for long enough to hide a breach that counts.
        let stop = |i: usize| spans[grid.of[i]].to;
        let by_sample = runs(&grid, shown, maybe, stop, true).into_iter().filter(|r| truth[r.first..=r.last].iter().any(maybe)).map(|r| (r, shown));
        let by_line = lasting.iter().flat_map(|_| runs(&grid, &truth, maybe, stop, true)).filter(|r| !certain(r)).map(|r| (r, &truth));
        let hides = by_sample.chain(by_line).find(|(r, _)| lasts(r)).map(|(r, all)| {
            let told = certain(&r);
            let open = (r.first..=r.last).filter_map(|i| match all[i] { Truth::Open(w) if told || w != Why::Close => Some((w, grid.t[i])), _ => None });
            let why = match open.reduce(|a, b| if worse(a.0, b.0) != a.0 { b } else { a }) {
                Some((w, t)) => because(w, t, &rule.names, inputs),
                None => "Its signals have their samples at different times, so how long it lasted is not certain.".into(),
            };
            (why, r.to - grid.t[r.first])
        });
        match hides {
            Some((why, for_s)) => Answer::NotChecked(why + &allow.map_or(String::new(), |_| format!(" It may have been out of limits for {for_s:.1} s."))),
            None if truth.iter().all(|t| matches!(t, Truth::Open(Why::Edge(_)))) => Answer::NotChecked(if whole { "No valid samples in this log." } else { "No valid samples in flight." }.into()),
            None if allow.is_some() && sure.iter().any(cut) => Answer::NotChecked(day::CUT_SHORT.into()),
            None => Answer::Held,
        }
    };
    let mut curve = Series::default();
    match &values {
        Some(v) => for (t, v) in grid.t.iter().zip(v) {
            if let Ok((v, _)) = v {
                curve.t.push(*t);
                curve.v.push(*v);
            }
        },
        // How long the breach has lasted so far.
        None => {
            let mut began = vec![None; shown.len()];
            sure.iter().for_each(|r| began[r.first..=r.last].fill(Some(grid.t[r.first])));
            for (i, t) in grid.t.iter().enumerate().filter(|(i, _)| !matches!(shown[*i], Truth::Open(_))) {
                curve.t.push(*t);
                curve.v.push(began[i].map_or(0., |b| t - b));
            }
        }
    }
    // Two spans can touch. A curve has one value at one time.
    let keep: Vec<bool> = (0..curve.t.len()).map(|i| i == 0 || curve.t[i] > curve.t[i - 1]).collect();
    let pick = |v: &[f64]| v.iter().zip(&keep).filter(|k| *k.1).map(|k| *k.0).collect::<Vec<f64>>();
    let curve = Series { t: pick(&curve.t), v: pick(&curve.v) };
    let met = rule.only.as_ref().is_none_or(|(c, _)| work.truths(c).contains(&Truth::True));
    Found { answer, breaches, longest, value: furthest(0, grid.t.len()), curve, met }
}

/// Why it is not known, as a sentence.
fn because(w: Why, t: f64, names: &[String], inputs: &[Input]) -> String {
    let name = |k: usize| names.get(k).map_or("A signal", String::as_str);
    match w {
        Why::Gap(k, from, long) => format!("{} has a gap of {long:.1} s starting at {from:.1} s.", name(k)),
        Why::Lost(k) => format!("{} has no valid value at {t:.1} s.", name(k)),
        Why::Stuck(k) => {
            let (a, b) = inputs.iter().find(|i| i.of == k).and_then(|i| i.still.iter().find(|a| t >= a.0 && t <= a.1)).copied().unwrap_or((t, t));
            format!("{} did not change from {a:.1} s to {b:.1} s, while other signals did. The sensor may have stopped.", name(k))
        }
        Why::Close => format!("Too close to the limit to call at {t:.1} s, within the resolution of the log."),
        _ => format!("The formula has no value at {t:.1} s, as after a division by 0."),
    }
}

/// The plain channels that a log can have more than once: those of a battery and those of a GPS.
pub(crate) fn family(kind: &str) -> Option<usize> {
    match kind { "Battery voltage" | "Cell voltage" | "Battery current" => Some(0), "Satellites" | "GPS horizontal accuracy" => Some(1), _ => None }
}

/// Which battery or which GPS a plain channel is of, from 0: 1 for "Battery voltage 2".
fn place(c: &Channel) -> usize {
    c.name[day::kind(&c.name).len()..].trim().parse::<usize>().map_or(0, |n| n.saturating_sub(1))
}

/// The batteries and the GPS receivers that the names of one line stand for, from 0. Names without a number stand for each one that
/// the log has. Beside a numbered name of the same kind they stand for the first one: "Battery current + Battery current 2". Beside
/// numbered names of other kinds only, nothing says which one is meant: "Battery current 2 > 40 A while Cell voltage < 3.5 V". That
/// is an error when the log has several.
fn stand_for(names: &[&str], f: &File) -> Result<[Vec<usize>; 2], String> {
    let mut out = [vec![0], vec![0]];
    for (which, all) in out.iter_mut().enumerate() {
        let of = |n: &str| day::plain_name(day::kind(n)).filter(|k| family(k) == Some(which));
        let (bare, numbered): (Vec<&str>, Vec<&str>) = names.iter().copied().filter(|n| of(n).is_some()).partition(|n| day::plain_name(n).is_some());
        let mut there: Vec<usize> = f.channels.iter().filter(|c| c.from != c.name && family(day::kind(&c.name)) == Some(which)).map(place).collect();
        there.sort_unstable();
        there.dedup();
        if there.is_empty() || bare.is_empty() {
            continue;
        }
        if numbered.is_empty() {
            *all = there;
        } else if let Some(n) = bare.iter().find(|n| there.len() > 1 && numbered.iter().all(|m| of(m) != of(n))) {
            return Err(which_one(n, which, &there));
        }
    }
    Ok(out)
}

/// Asks for a number behind a name, in a log that has several batteries or GPS receivers.
fn which_one(name: &str, which: usize, there: &[usize]) -> String {
    let (many, new) = (if which == 0 { "batteries" } else { "GPS receivers" }, day::today(name));
    let such: Vec<String> = there.iter().take(2).map(|k| format!("{new} {}", k + 1)).collect();
    format!("The log has {} {many}, and \"{name}\" does not say which one. Write a number behind each name, such as {}.", there.len(), such.join(" or "))
}

/// The place of a signal among the channels of a log. `nth`: which battery and which GPS, from 0.
fn find(f: &File, name: &str, nth: [usize; 2], missing: &dyn Fn(&str) -> String) -> Result<usize, String> {
    let of_log = |c: &Channel| c.from == c.name;
    if let Some(j) = f.channels.iter().position(|c| of_log(c) && c.name == name).or_else(|| f.channels.iter().position(|c| of_log(c) && day::named(name, &c.name))).filter(|_| day::own_name(name)) {
        return Ok(j);
    }
    let own = match day::plain_name(name) {
        Some(n) => {
            let k = family(n).map_or(0, |i| nth[i]);
            let want = if k == 0 { n.to_string() } else { format!("{n} {}", k + 1) };
            f.channels.iter().position(|c| !of_log(c) && c.name == want)
        }
        None => f.channels.iter().position(|c| !of_log(c) && day::meant(name, &c.name)),
    };
    own.ok_or_else(|| if f.signals.iter().any(|s| day::named(name, s)) { format!("The signal \"{name}\" is still being read.") } else { format!("The log has no signal \"{name}\".{}", missing(name)) })
}

/// The channels of these names in a log, and their units.
fn signals<'a>(names: &[String], f: &'a File, nth: [usize; 2], missing: &dyn Fn(&str) -> String) -> Result<(Vec<&'a Channel>, Vec<Dim>), String> {
    let (mut channels, mut dims) = (vec![], vec![]);
    for n in names {
        let c = &f.channels[find(f, n, nth, missing)?];
        if !c.why.is_empty() {
            return Err(c.why.clone());
        }
        dims.push(match &c.unit {
            Some(u) => Dim { of: powers(u).ok_or_else(|| format!("{n} is in {u}, which cannot stand in a formula."))?, ..NONE },
            None => Dim { raw: !counted(n), ..NONE },
        });
        channels.push(c);
    }
    Ok((channels, dims))
}

/// Holds a rule against one log: one answer, or one for each battery and each GPS when the log has several and the rule names none
/// of them by its number. With each its curve. `missing` helps with a name that no log has.
pub(crate) fn judge(l: &Limit, rule: &Rule, f: &File, whole: bool, over: (&[Span], Option<&str>, Option<f64>), missing: &dyn Fn(&str) -> String) -> Vec<(Judged, Option<Channel>)> {
    let names: Vec<&str> = rule.names.iter().map(String::as_str).collect();
    let several = match stand_for(&names, f) { Ok(s) => s, Err(why) => return vec![((None, Answer::NotChecked(why), vec![]), None)] };
    let [packs, gps] = &several;
    let many = packs.len() * gps.len() > 1;
    packs.iter().flat_map(|a| gps.iter().map(move |b| [*a, *b])).map(|nth| {
        let (judged, curve) = one(l, rule, f, whole, over, nth, missing);
        let which = [("battery", nth[0], packs.len()), ("GPS", nth[1], gps.len())].into_iter().filter(|w| w.2 > 1).map(|w| format!("{} {}", w.0, w.1 + 1)).collect::<Vec<_>>().join(", ");
        (judged, curve.map(|c| if many { Channel { name: format!("{} ({which})", c.name), ..c } } else { c }))
    }).collect()
}

/// The highest value of the signal and when it was, or the lowest, for a limit on one signal whose answer is a time:
/// `Altitude < 50 m`. The person asked about a height, so the answer names it too: "highest 48.2 m at 12.3 s".
fn furthest(rule: &Rule, channels: &[&Channel], spans: &[Span]) -> Option<String> {
    if rule.is_value() || rule.only.is_some() {
        return None;
    }
    let (Node::Sig(k), _, most, x, unit) = (match &rule.breach { Cond::Not(c) => one_number(c, false, true), c => one_number(c, true, true) })? else { return None };
    let c = channels.get(k)?;
    let shown = c.shown(spans);
    // For the cells of a battery the curve is the lowest one.
    let s: &Series = match &c.cells { Some(cells) if most => &cells.high, _ => &shown };
    let inside = s.t.iter().copied().zip(s.v.iter().copied()).filter(|(t, v)| v.is_finite() && spans.iter().any(|p| *t >= p.from && *t <= p.to));
    let (t, v) = inside.reduce(|a, b| if (most && b.1 > a.1) || (!most && b.1 < a.1) { b } else { a })?;
    // A 0 without a unit is in that of the signal.
    let unit = if unit.is_empty() { c.unit.as_deref().unwrap_or("") } else { unit };
    Some(format!("{} {} at {t:.1} s", if most { "highest" } else { "lowest" }, crate::day_out::beside(v, [None, Some(x)], unit)))
}

fn one(l: &Limit, rule: &Rule, f: &File, whole: bool, (spans, mode, allow): (&[Span], Option<&str>, Option<f64>), nth: [usize; 2], missing: &dyn Fn(&str) -> String) -> (Judged, Option<Channel>) {
    let no = |why: String| ((None, Answer::NotChecked(why), vec![]), None);
    // The units first: with those wrong, no number means anything.
    let (channels, dims) = match signals(&rule.names, f, nth, missing) { Ok(s) => s, Err(why) => return no(why) };
    if let Err(why) = units(&rule.breach, &dims).and_then(|()| same_place(&rule.breach, &channels, &rule.names)) {
        return no(why);
    }
    if let Some(why) = day::no_time(f, whole, spans, mode) {
        return no(why);
    }
    // For a battery cell once with the lowest one and once with the highest. `high`: the places of the signals that are read at their
    // highest cell. `other`: a signal that is read in another way.
    let inputs = |high: &[usize], other: Option<(usize, &Series, Option<f64>)>| -> Vec<Input> {
        channels.iter().enumerate().map(|(k, c)| match (other.filter(|o| o.0 == k), &c.cells) {
            (Some((_, s, off)), _) => {
                // The same samples counted in another way are missing at the same times. Another sensor has its own.
                let (clocks, empty, missing) = if off.is_none() { (c.clocks.clone(), c.empty.clone(), c.missing.clone()) } else { Default::default() };
                Input::new(k, &Channel { name: c.name.clone(), from: c.from.clone(), unit: c.unit.clone(), doubt: off.unwrap_or(c.doubt), clocks, empty, missing, ..Channel::default() }, s, spans)
            }
            (None, Some(cells)) if high.contains(&k) => Input::new(k, c, &cells.high, spans),
            _ => Input::new(k, c, &c.shown(spans), spans),
        }).collect()
    };
    let by = |high: &[usize], other: Option<(usize, &Series, Option<f64>)>| look(l, rule, &inputs(high, other), spans, whole, allow);
    let rank = |a: &Answer| match a { Answer::Crossed => 0, Answer::NotChecked(_) => 1, Answer::Held => 2 };
    // The lowest cells and the highest ones. A condition on the cells of two packs can be so at the highest cell of one and the lowest
    // cell of the other: "Cell voltage 1 > 4.25 V while Cell voltage 2 < 3.3 V".
    let packs: Vec<usize> = channels.iter().enumerate().filter(|(_, c)| c.cells.is_some()).map(|(k, _)| k).collect();
    let mut sides: Vec<Vec<usize>> = vec![vec![]];
    if rule.is_value() && !packs.is_empty() {
        sides.push(packs);
    } else {
        for k in packs {
            let more: Vec<Vec<usize>> = sides.iter().map(|s| s.iter().copied().chain([k]).collect()).collect();
            sides.extend(more);
        }
    }
    let mut found = by(&[], None);
    for high in &sides[1..] {
        let next = by(high, None);
        if rank(&next.answer) < rank(&found.answer) || rank(&next.answer) == rank(&found.answer) && l.most.is_some() && rule.is_value() {
            found = next;
        }
    }
    let mut why: Option<String> = None;
    if !matches!(found.answer, Answer::NotChecked(_)) {
        // The same numbers counted in another way: where that gives another answer, nobody can say.
        why = channels.iter().enumerate().flat_map(|(k, c)| c.others.iter().map(move |o| (k, o))).find(|(k, o)| sides.iter().map(|high| rank(&by(high, Some((*k, &o.series, None))).answer)).min() != Some(rank(&found.answer))).map(|(k, o)| format!("{} different for {}, which would change the result.", o.says, rule.names[k]));
    }
    if found.answer == Answer::Held && why.is_none() {
        let ways = channels.iter().enumerate().flat_map(|(k, c)| c.ways.iter().filter_map(move |w| Some((k, w, w.margin?))));
        let other = ways.into_iter().find(|(k, w, m)| sides.iter().any(|high| { let x = by(high, Some((*k, &w.series, Some(*m)))); x.answer == Answer::Crossed && x.longest.is_some_and(|x| x.0 >= 1.) }));
        // One cell that is worse than the log shows: whatever it was, would the limit still hold?
        let cell = channels.iter().enumerate().filter(|(_, c)| !c.unseen.is_empty()).find(|(k, _)| sides.iter().any(|high| {
            let mut i = inputs(high, None);
            i[*k].hidden = true;
            look(l, rule, &i, spans, whole, allow).answer != Answer::Held
        }));
        let twice = channels.iter().enumerate().find(|(_, c)| c.twice > 0);
        why = match (other, cell, twice) {
            (Some((k, w, _)), ..) => Some(format!("With the {} in place of {} the result would be FAIL. The log does not show which is right.", w.name, rule.names[k])),
            (_, Some((_, c)), _) => Some(format!("{}: one cell that differs from the others cannot be seen.", c.unseen)),
            (.., Some((k, c))) => Some(format!("{} samples of {} have the same timestamp as the one before but a different value, so they were not read.", c.twice, rule.names[k])),
            _ => channels.iter().find_map(|c| day::loose_end(f, c, whole)),
        };
        // A most for a ground speed, when the GPS has the largest one far from that of the autopilot.
        let most = [true, false].into_iter().find_map(|strict| {
            let one = match &rule.breach { Cond::Not(c) => one_number(c, false, strict), c => one_number(c, true, strict) };
            if let Some((Node::Sig(k), _, true, ..)) = one { Some(k) } else { None }
        });
        if why.is_none() {
            why = most.or((rule.is_value() && channels.len() == 1).then_some(0)).and_then(|k| channels.get(k)?.far(spans));
        }
        if let Some((_, says)) = rule.only.as_ref().filter(|_| why.is_none() && !found.met) {
            why = Some(format!("\"{says}\" never applied{}, so this limit had nothing to check.", if whole { " in this log" } else { " in flight" }));
        }
    }
    let answer = why.map_or(found.answer, Answer::NotChecked);
    let value = match (rule.is_value(), &answer) {
        (true, _) => found.value,
        // A breach of one last sample has no length that can be shown.
        (false, Answer::Crossed) => found.longest.filter(|x| x.0 > 0.),
        (false, Answer::Held) => Some(found.longest.unwrap_or((0., f64::NAN))),
        (false, Answer::NotChecked(_)) => None,
    };
    let breaches = if answer == Answer::Crossed { found.breaches } else { vec![] };
    let from = channels.iter().map(|c| c.from.as_str()).collect::<Vec<_>>().join("; ");
    let curve = Channel { name: l.of.clone(), from: format!("calculated from {from}"), unit: Some(l.unit.clone()), series: found.curve, notes: furthest(rule, &channels, spans).into_iter().collect(), made: true, ..Channel::default() };
    ((value, answer, breaches), Some(curve))
}

// ---- A part of a flight ----

/// The part of a flight in which a condition is so, for a number that is taken of that part only: "Ground speed > 12 m/s".
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub names: Vec<String>,
    /// As it is written.
    pub words: String,
    cond: Cond,
}

/// A shorter stretch is the vehicle on its way through, and not that part of the flight. A choice of ours.
pub const STRETCH_S: f64 = 2.;

pub fn part(text: &str) -> Result<Part, String> {
    let mut names = vec![];
    let (cond, second) = expr::condition(text, &mut names, None)?;
    if second.is_some() {
        return Err("\"while\" stands once in a line. Join the rest with \"and\"".into());
    }
    if names.is_empty() {
        return Err("write a channel or a signal behind \"while\". This compares numbers only".into());
    }
    if let Some(n) = names.iter().find(|n| n.contains('*')) {
        return Err(format!("\"{n}\" fits several signals. A condition takes one signal by its name"));
    }
    bare_number(&cond, &names)?;
    Ok(Part { names, words: text.trim().into(), cond })
}

/// The stretches of `spans` in which it is so, from their first to their last sample. An error says why nobody knows: a signal
/// that is missing, or a gap in one that decides it. A sample too close to call is in no stretch. `of` is the channel that the number
/// is taken of, with the name that asked for it: the voltage of battery 2 goes with the current of battery 2.
pub(crate) fn times(p: &Part, (asked, of): (&str, &Channel), f: &File, spans: &[Span], whole: bool, missing: &dyn Fn(&str) -> String) -> Result<Vec<Span>, String> {
    let own = if of.from == of.name { None } else { family(day::kind(&of.name)) };
    let names: Vec<&str> = p.names.iter().map(String::as_str).chain(own.map(|_| asked)).collect();
    let mut nth = [0, 0];
    for (which, all) in stand_for(&names, f)?.iter().enumerate() {
        nth[which] = match (all.as_slice(), p.names.iter().find(|n| day::plain_name(n).and_then(family) == Some(which))) {
            ([one], _) => *one,
            _ if own == Some(which) => place(of),
            (_, Some(n)) => return Err(which_one(n, which, all)),
            _ => 0,
        };
    }
    let (channels, dims) = signals(&p.names, f, nth, missing)?;
    units(&p.cond, &dims)?;
    same_place(&p.cond, &channels, &p.names)?;
    let inputs: Vec<Input> = channels.iter().enumerate().map(|(k, c)| Input::new(k, c, &c.shown(spans), spans)).collect();
    let grid = Grid::new(&inputs, spans, whole);
    let truth = Work { inputs: &inputs, grid: &grid, along: false, keep: &[] }.truths(&p.cond);
    let open = truth.iter().zip(&grid.t).filter_map(|(t, at)| match t { Truth::Open(w) if !matches!(w, Why::Edge(_) | Why::Close) => Some((*w, *at)), _ => None });
    if let Some((w, t)) = open.reduce(|a, b| if worse(a.0, b.0) != a.0 { b } else { a }) {
        return Err(because(w, t, &p.names, &inputs));
    }
    Ok(runs(&grid, &truth, |t| *t == Truth::True, |i| grid.t[i], false).into_iter().map(|r| Span { from: grid.t[r.first], to: grid.t[r.last], name: p.words.clone() }).filter(|s| s.to - s.from >= STRETCH_S).collect())
}
