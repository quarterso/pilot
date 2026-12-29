//! A small formula over named signals, for `pilot derive`, `pilot find` and the limits of a folder ([`crate::joined`]). Nothing is
//! run but what is here.

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Num(f64),
    /// A number with its unit, in the plain unit: 40 A. Only a limit has them.
    Qty(f64, &'static str),
    /// A place in the list of names.
    Sig(usize),
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Call(&'static str, Vec<Node>),
    /// One of > >= < <=, then what stands left and right of it, the value when it holds and the one when it does not.
    If(&'static str, Vec<Node>),
}

/// Comparisons joined with "and", "or" and brackets, as a limit has them.
#[derive(Debug, Clone, PartialEq)]
pub enum Cond {
    /// Whether `left` is under ('<') or over ('>') `right`, or also equal to it, with the text of both sides as it was written.
    Cmp { op: char, equal: bool, left: Node, right: Node, said: [String; 2] },
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
}

/// Words of a condition. None of them is the name of a signal, unless it stands in {}.
const JOINS: [&str; 8] = ["and", "or", "while", "is", "over", "above", "under", "below"];

/// The names of the functions and how many values each takes.
const FUNCTIONS: [(&str, usize); 19] = [("abs", 1), ("sqrt", 1), ("sin", 1), ("cos", 1), ("tan", 1), ("asin", 1), ("acos", 1), ("atan", 1), ("atan2", 2), ("min", 2), ("max", 2), ("hypot", 2), ("deg", 1), ("rad", 1), ("ln", 1), ("deriv", 1), ("integral", 1), ("lowpass", 2), ("mean", 2)];

/// Those that need the whole signal and not one moment of it.
const OVER_TIME: [&str; 4] = ["deriv", "integral", "lowpass", "mean"];

struct Reader<'a> {
    c: Vec<char>,
    i: usize,
    names: &'a mut Vec<String>,
    /// For a limit: a number may have its unit, and a plain channel its name with spaces.
    limit: bool,
    /// Whether the comparisons that are read now say what must never be. None where a word like "max" has no place.
    never: Option<bool>,
    /// The first word like "max" that was read in front of a sign.
    measured: Option<String>,
}

impl Reader<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.c.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
        self.c.get(self.i).copied()
    }

    fn eat(&mut self, w: char) -> bool {
        let is = self.peek() == Some(w);
        if is {
            self.i += 1;
        }
        is
    }

    /// The word that begins at `k`: letters, digits and what a name in a log has.
    fn word_at(&self, k: usize) -> String {
        self.c[k.min(self.c.len())..].iter().take_while(|c| c.is_alphanumeric() || matches!(**c, '_' | '.' | '[' | ']')).collect()
    }

    /// Takes this word when it is the next one.
    fn word(&mut self, w: &str) -> bool {
        self.peek();
        let is = self.word_at(self.i).eq_ignore_ascii_case(w);
        if is {
            self.i += w.len();
        }
        is
    }

    /// The unit behind a number, the longest that fits: "m/s" and not "m", up to "degrees per second". None when no word stands there.
    fn unit(&mut self) -> Result<Option<(f64, &'static str)>, String> {
        self.peek();
        let rest = &self.c[self.i..];
        for n in (1..=rest.len().min(18)).rev() {
            let inside = rest.get(n).is_some_and(|c| c.is_alphanumeric() || *c == '_');
            if inside || rest[n - 1].is_whitespace() {
                continue;
            }
            if let Some(u) = crate::joined::unit(&rest[..n].iter().collect::<String>()) {
                self.i += n;
                return Ok(Some(u));
            }
        }
        let word = self.word_at(self.i);
        if word.is_empty() || JOINS.iter().any(|j| word.eq_ignore_ascii_case(j)) {
            return Ok(None);
        }
        Err(format!("the unit \"{word}\" is not recognized"))
    }

    /// The name of a plain channel that begins here, "Battery current" or "cell voltage 2": how many letters it has.
    fn channel(&self) -> Option<usize> {
        let rest = &self.c[self.i..];
        let ends = |n: usize| !rest.get(n).is_some_and(|c| c.is_alphanumeric() || matches!(*c, '_' | '.' | '['));
        let n = crate::day::plain_names().filter(|name| rest.len() >= name.len() && name.chars().zip(rest).all(|(a, b)| a.eq_ignore_ascii_case(b))).map(str::len).filter(|n| ends(*n)).max()?;
        // The number of a second battery or GPS belongs to the name.
        let digits = rest[n..].iter().skip(1).take_while(|c| c.is_ascii_digit()).count();
        let all = n + 1 + digits;
        Some(if rest.get(n) == Some(&' ') && (1..=2).contains(&digits) && ends(all) { all } else { n })
    }

    /// Conditions with "or" between them. "and" binds tighter.
    fn any(&mut self) -> Result<Cond, String> {
        let mut all = vec![self.all()?];
        while self.word("or") {
            all.push(self.all()?);
        }
        Ok(if all.len() > 1 { Cond::Any(all) } else { all.remove(0) })
    }

    fn all(&mut self) -> Result<Cond, String> {
        let mut all = vec![self.item()?];
        while self.word("and") {
            all.push(self.item()?);
        }
        Ok(if all.len() > 1 { Cond::All(all) } else { all.remove(0) })
    }

    fn item(&mut self) -> Result<Cond, String> {
        if self.peek() == Some('(') && self.joins() {
            self.i += 1;
            let c = self.any()?;
            return if self.eat(')') { Ok(c) } else { Err("a bracket is not closed".into()) };
        }
        self.comparison()
    }

    /// Whether the bracket that opens here is one around comparisons, and not one of a formula: there is a sign in it, and not
    /// only the sign of an if( ).
    fn joins(&self) -> bool {
        let (mut open, mut k, mut of_if): (Vec<bool>, usize, bool) = (vec![], self.i, false);
        while let Some(&c) = self.c.get(k) {
            match c {
                '{' => k += self.c[k..].iter().position(|c| *c == '}').unwrap_or(0),
                '(' => open.push(of_if || open.last() == Some(&true)),
                ')' => {
                    open.pop();
                    if open.is_empty() {
                        return false;
                    }
                }
                '<' | '>' | '≤' | '≥' if open.last() == Some(&false) => return true,
                _ => {}
            }
            let word = self.word_at(k);
            if !c.is_whitespace() {
                of_if = word == "if";
            }
            if open.last() == Some(&false) && JOINS[4..].iter().any(|j| word.eq_ignore_ascii_case(j)) {
                return true;
            }
            k += word.chars().count().max(1);
        }
        false
    }

    /// `<`, `<=`, `>`, `>=`, or a word for the first and the third.
    fn sign(&mut self) -> Option<(char, bool)> {
        let from = self.i;
        let c = self.peek();
        if let Some(c @ ('<' | '>' | '≤' | '≥')) = c {
            self.i += 1;
            let op = if matches!(c, '<' | '≤') { '<' } else { '>' };
            let equal = matches!(c, '≤' | '≥') || self.c.get(self.i) == Some(&'=');
            self.i += usize::from(self.c.get(self.i) == Some(&'='));
            return Some((op, equal));
        }
        self.word("is");
        if self.word("over") || self.word("above") {
            return Some(('>', false));
        }
        if self.word("under") || self.word("below") {
            return Some(('<', false));
        }
        self.i = from;
        None
    }

    /// "max", "min" and the other words that an ordinary limit has in front of its sign.
    fn measure(&mut self) -> Option<String> {
        const WORDS: [&str; 11] = ["max", "maximum", "highest", "min", "minimum", "lowest", "within", "stays", "mean", "average", "avg"];
        self.peek();
        let word = self.word_at(self.i);
        let is = self.limit && WORDS.iter().any(|w| word.eq_ignore_ascii_case(w));
        if !is {
            return None;
        }
        self.i += word.chars().count();
        Some(word)
    }

    fn comparison(&mut self) -> Result<Cond, String> {
        self.peek();
        let from = self.i;
        let left = self.sum()?;
        let mid = self.i;
        let word = self.measure();
        let Some((op, equal)) = self.sign() else {
            return Err("write a comparison, such as Battery current > 40 A, with one of > >= < <=".into());
        };
        if let Some(word) = word {
            // "max <= 120 m" is every sample, and "never max > 120 m" is any sample. The others need all samples at once.
            let same = match (word.to_lowercase().as_str(), self.never) {
                (_, None) | ("mean" | "average" | "avg", _) => false,
                ("within" | "stays", Some(never)) => !never,
                ("max" | "maximum" | "highest", Some(never)) => (op == '>') == never,
                (_, Some(never)) => (op == '<') == never,
            };
            if !same {
                return Err(no_word(&word));
            }
            self.measured.get_or_insert(word);
        }
        let to = self.i;
        let right = self.sum()?;
        let text = |a: usize, b: usize| self.c[a..b].iter().collect::<String>().trim().to_string();
        let said = [text(from, mid), text(to, self.i)];
        if self.sign().is_some() {
            return Err("one comparison has one sign. Write two of them with \"and\", such as Roll > -30 deg and Roll < 30 deg".into());
        }
        Ok(Cond::Cmp { op, equal, left, right, said })
    }

    fn sum(&mut self) -> Result<Node, String> {
        let mut a = self.product()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.i += 1;
            a = Node::Bin(op, Box::new(a), Box::new(self.product()?));
        }
        Ok(a)
    }

    fn product(&mut self) -> Result<Node, String> {
        let mut a = self.unary()?;
        while let Some(op @ ('*' | '/')) = self.peek() {
            self.i += 1;
            a = Node::Bin(op, Box::new(a), Box::new(self.unary()?));
        }
        Ok(a)
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.eat('-') {
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        // ^ binds tighter than the sign before it (-2^2 is -4) and works from the right.
        let base = self.primary()?;
        if self.eat('^') {
            return Ok(Node::Bin('^', Box::new(base), Box::new(self.unary()?)));
        }
        Ok(base)
    }

    fn signal(&mut self, name: String) -> Node {
        let k = self.names.iter().position(|n| *n == name).unwrap_or_else(|| {
            self.names.push(name);
            self.names.len() - 1
        });
        Node::Sig(k)
    }

    /// What follows `if(`: a comparison and two values.
    fn choice(&mut self) -> Result<Node, String> {
        let left = self.sum()?;
        let sign = self.peek();
        if !matches!(sign, Some('<' | '>')) {
            return Err("if( is written as: if(a > b, value, other value), with one of > >= < <=".into());
        }
        self.i += 1;
        // The = has to follow at once.
        let or_equal = self.c.get(self.i) == Some(&'=');
        if or_equal {
            self.i += 1;
        }
        let op = match (sign, or_equal) {
            (Some('>'), false) => ">",
            (Some('>'), true) => ">=",
            (_, false) => "<",
            (_, true) => "<=",
        };
        let mut all = vec![left, self.sum()?];
        for _ in 0..2 {
            if !self.eat(',') {
                return Err("if( takes a comparison and two values".into());
            }
            all.push(self.sum()?);
        }
        if !self.eat(')') {
            return Err("a bracket is not closed".into());
        }
        Ok(Node::If(op, all))
    }

    fn primary(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek() else { return Err("the formula ends too soon".into()) };
        if c == '(' {
            self.i += 1;
            let a = self.sum()?;
            if !self.eat(')') {
                return Err("a bracket is not closed".into());
            }
            return Ok(a);
        }
        if c == '{' {
            let from = self.i + 1;
            let Some(len) = self.c[from..].iter().position(|c| *c == '}') else { return Err("a { is not closed".into()) };
            let name: String = self.c[from..from + len].iter().collect();
            self.i = from + len + 1;
            return Ok(self.signal(name.trim().to_string()));
        }
        if c.is_ascii_digit() || c == '.' {
            let from = self.i;
            while self.c.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                self.i += 1;
            }
            if self.c.get(self.i).is_some_and(|c| *c == 'e' || *c == 'E') {
                self.i += 1;
                if self.c.get(self.i).is_some_and(|c| *c == '+' || *c == '-') {
                    self.i += 1;
                }
                while self.c.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            let s: String = self.c[from..self.i].iter().collect();
            if self.limit && s.contains("..") {
                return Err("a range cannot stand here. Write two comparisons with \"and\", such as Roll > -30 deg and Roll < 30 deg".into());
            }
            let x = crate::calc::number(&s).ok_or_else(|| format!("\"{s}\" is not a number"))?;
            if self.limit && self.c.get(self.i) == Some(&',') && self.c.get(self.i + 1).is_some_and(char::is_ascii_digit) {
                return Err(format!("\"{s},\" has a comma in the number. Use a decimal point, and a space behind a comma between two values"));
            }
            if let Some((k, u)) = if self.limit { self.unit()? } else { None } {
                return Ok(Node::Qty(x * k, u));
            }
            return Ok(Node::Num(x));
        }
        if c.is_alphabetic() || c == '_' {
            let from = self.i;
            if let Some(n) = if self.limit { self.channel() } else { None } {
                self.i += n;
                let name: String = self.c[from..from + n].iter().collect();
                return Ok(self.signal(name));
            }
            while self.c.get(self.i).is_some_and(|c| c.is_alphanumeric() || matches!(*c, '_' | '.' | '[' | ']')) {
                self.i += 1;
            }
            let word: String = self.c[from..self.i].iter().collect();
            if self.limit && JOINS.iter().any(|j| word.eq_ignore_ascii_case(j)) {
                return Err(format!("a value is missing before \"{word}\""));
            }
            if word == "if" && self.peek() == Some('(') {
                self.i += 1;
                return self.choice();
            }
            if self.peek() == Some('(') {
                let Some(&(name, n)) = FUNCTIONS.iter().find(|f| f.0 == word) else { return Err(format!("\"{word}\" is not a function")) };
                self.i += 1;
                let mut args = vec![self.sum()?];
                while self.eat(',') {
                    args.push(self.sum()?);
                }
                if !self.eat(')') {
                    return Err("a bracket is not closed".into());
                }
                if args.len() != n {
                    return Err(format!("{name} takes {n} value(s)"));
                }
                if ["lowpass", "mean"].contains(&name) && !matches!(args[1], Node::Num(s) | Node::Qty(s, "s") if s > 0.) {
                    return Err(format!("the second value of {name} is a number of seconds above 0"));
                }
                return Ok(Node::Call(name, args));
            }
            if word == "pi" {
                return Ok(Node::Num(std::f64::consts::PI));
            }
            return Ok(self.signal(word));
        }
        Err(format!("\"{c}\" is not part of a formula"))
    }
}

/// Reads one formula. The signals it names are added to `names`, and `Node::Sig` is the place there.
pub fn parse(text: &str, names: &mut Vec<String>) -> Result<Node, String> {
    // The length bounds how deep the reading can go.
    if text.chars().count() > 300 {
        return Err("a formula is 300 characters at most".into());
    }
    let mut r = Reader { c: text.chars().collect(), i: 0, names, limit: false, never: None, measured: None };
    let a = r.sum()?;
    if let Some(c) = r.peek() {
        return Err(format!("\"{text}\": something follows the formula, from \"{c}\""));
    }
    Ok(a)
}

fn no_word(word: &str) -> String {
    format!("\"{word}\" cannot stand here, because this is checked at every sample. Leave the word out, or write a limit of its own with it, without \"Never\" and \"while\"")
}

/// Whether two comparisons are joined with "or" (or with "and") anywhere in it.
fn has(c: &Cond, or: bool) -> bool {
    match c {
        Cond::Cmp { .. } => false,
        Cond::Not(a) => has(a, or),
        Cond::All(a) => !or || a.iter().any(|c| has(c, or)),
        Cond::Any(a) => or || a.iter().any(|c| has(c, or)),
    }
}

/// Reads the condition of a limit: comparisons joined with "and", "or" and brackets, and one more behind "while". The signals it
/// names are added to `names`. `never`: whether it says what must never be, or what must always be. None for the condition of a
/// part of a flight.
pub fn condition(text: &str, names: &mut Vec<String>, never: Option<bool>) -> Result<(Cond, Option<Cond>), String> {
    // The length bounds how deep the reading can go.
    if text.chars().count() > 300 {
        return Err("a limit is 300 characters at most".into());
    }
    let mut r = Reader { c: text.chars().collect(), i: 0, names, limit: true, never, measured: None };
    let first = r.any()?;
    // "a max > 1 and b max > 2" is about two moments, and a sample is one.
    if let Some(word) = r.measured.take().filter(|_| has(&first, never == Some(false))) {
        return Err(no_word(&word));
    }
    r.never = None;
    let second = if r.word("while") { Some(r.any()?) } else { None };
    if r.word("while") {
        return Err("\"while\" stands once in a limit. Join the rest with \"and\"".into());
    }
    if r.peek().is_some() {
        let rest: String = r.c[r.i..].iter().collect();
        return Err(format!("not understood from \"{}\" on. The name of a signal with spaces or signs in it stands in braces, such as {{Motor temp}}", rest.trim()));
    }
    Ok((first, second))
}

/// The rows that follow each other with a value and no step longer than `gap`: from and to, `to` not included.
fn runs(x: &[f64], t: &[f64], gap: f64) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for i in 0..x.len() {
        if !x[i].is_finite() {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.1 == i && t[i] - t[i - 1] <= gap * (1. + 1e-9) => r.1 = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}

/// deriv, integral, lowpass and mean of a whole column. Nothing is worked out across a hole.
pub(crate) fn over_time(f: &str, x: &[f64], span: f64, t: &[f64], gap: f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    for (k, &(from, to)) in runs(x, t, gap).iter().enumerate() {
        match f {
            "deriv" => {
                for i in from..to {
                    let before = (i > from).then(|| ((x[i] - x[i - 1]) / (t[i] - t[i - 1]), t[i] - t[i - 1]));
                    let after = (i + 1 < to).then(|| ((x[i + 1] - x[i]) / (t[i + 1] - t[i]), t[i + 1] - t[i]));
                    out[i] = match (before, after) {
                        // The slope of the parabola through three samples, also with uneven steps.
                        (Some((a, ha)), Some((b, hb))) => (a * hb + b * ha) / (ha + hb),
                        (Some((a, _)), None) | (None, Some((a, _))) => a,
                        (None, None) => f64::NAN,
                    };
                }
            }
            // What was added in a hole is not known, so the sum ends at the first one.
            "integral" if k > 0 => {}
            "integral" => {
                let mut sum = 0.;
                for i in from..to {
                    if i > from {
                        sum += (x[i] + x[i - 1]) / 2. * (t[i] - t[i - 1]);
                    }
                    out[i] = sum;
                }
            }
            "lowpass" => {
                let mut y = x[from];
                for i in from..to {
                    if i > from {
                        y += (1. - (-(t[i] - t[i - 1]) / span).exp()) * (x[i] - y);
                    }
                    out[i] = y;
                }
            }
            _ => {
                let mut sums = vec![0.; to - from + 1];
                for i in from..to {
                    sums[i - from + 1] = sums[i - from] + x[i];
                }
                let mut first = from;
                for i in from..to {
                    while t[i] - t[first] > span * (1. + 1e-9) {
                        first += 1;
                    }
                    out[i] = (sums[i - from + 1] - sums[first - from]) / (i + 1 - first) as f64;
                }
            }
        }
    }
    out
}

/// The columns of the names, in their order.
pub struct Columns<'a> {
    pub plain: Vec<&'a [f64]>,
    /// The same with every heading counted on past a full turn, for what looks along the time.
    pub turned: Vec<&'a [f64]>,
}

/// The value at every time. It may be not finite: the caller looks.
pub fn column(n: &Node, names: &Columns, turned: bool, t: &[f64], gap: f64) -> Vec<f64> {
    match n {
        Node::Num(x) | Node::Qty(x, _) => vec![*x; t.len()],
        Node::Sig(k) => (if turned { &names.turned } else { &names.plain }).get(*k).map_or(vec![f64::NAN; t.len()], |c| c.to_vec()),
        Node::Neg(a) => column(a, names, turned, t, gap).into_iter().map(|v| -v).collect(),
        Node::Bin(op, a, b) => {
            let (a, b) = (column(a, names, turned, t, gap), column(b, names, turned, t, gap));
            a.into_iter()
                .zip(b)
                .map(|(a, b): (f64, f64)| match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => a / b,
                    _ => a.powf(b),
                })
                .collect()
        }
        Node::If(op, all) => {
            let c: Vec<Vec<f64>> = all.iter().map(|x| column(x, names, turned, t, gap)).collect();
            (0..t.len())
                .map(|i| {
                    let (a, b): (f64, f64) = (c[0][i], c[1][i]);
                    // Without a value nothing is known to hold or not to hold.
                    if !a.is_finite() || !b.is_finite() {
                        return f64::NAN;
                    }
                    let holds = match *op {
                        ">" => a > b,
                        ">=" => a >= b,
                        "<" => a < b,
                        _ => a <= b,
                    };
                    if holds { c[2][i] } else { c[3][i] }
                })
                .collect()
        }
        Node::Call(f, args) if OVER_TIME.contains(f) => {
            let span = if let Some(Node::Num(s) | Node::Qty(s, _)) = args.get(1) { *s } else { 0. };
            over_time(f, &column(&args[0], names, true, t, gap), span, t, gap)
        }
        Node::Call(f, args) => {
            let c: Vec<Vec<f64>> = args.iter().map(|x| column(x, names, turned, t, gap)).collect();
            (0..t.len()).map(|i| call(f, c[0][i], c.get(1).map_or(f64::NAN, |b| b[i]))).collect()
        }
    }
}

pub(crate) fn call(f: &str, a: f64, b: f64) -> f64 {
    // min and max of a number that is not one stay that: f64::min would drop it.
    match f {
        "abs" => a.abs(),
        "sqrt" => a.sqrt(),
        "sin" => a.sin(),
        "cos" => a.cos(),
        "tan" => a.tan(),
        "asin" => a.asin(),
        "acos" => a.acos(),
        "atan" => a.atan(),
        "atan2" => a.atan2(b),
        "min" | "max" if a.is_nan() || b.is_nan() => f64::NAN,
        "min" => a.min(b),
        "max" => a.max(b),
        "hypot" => a.hypot(b),
        "deg" => a.to_degrees(),
        "rad" => a.to_radians(),
        "ln" => a.ln(),
        _ => f64::NAN,
    }
}
