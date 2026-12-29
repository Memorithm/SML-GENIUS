//! Explicit closed scalar arithmetic, kept separate from natural-language
//! inference. Independent recursive descent certifies the exact source-bound
//! postfix program produced by Pratt parsing, not just an equal final value.
//! No production admission; unknown variables, context and syntax stay refused.
use super::super::super::number::N;
use serde::Serialize;
use sml_core::tutor::hash::Digest;

const MAX_TOKENS: usize = 128;
const MAX_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Number,
    Plus,
    Minus,
    Mul,
    Div,
    Pow,
    Fact,
    Percent,
    Open(char),
    Close(char),
    Bar,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Literal,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Neg,
    Abs,
    Factorial,
    Percent,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Node {
    pub op: Operation,
    pub source_start: usize,
    pub source_end: usize,
    pub inputs: Vec<usize>,
    pub value: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Certificate {
    pub source_sha256: String,
    pub expression_start: usize,
    pub expression_end: usize,
    pub nodes: Vec<Node>,
    pub root: usize,
    pub value: String,
    pub admissible: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Source,
    Goal,
    Syntax,
    Budget,
    Arithmetic,
    IndependentMismatch,
    Ambiguity,
}
type Result<T> = std::result::Result<T, Refusal>;

// A narrow contract: an explicitly requested closed expression and no hidden
// premises in another source part. No substring fishing from a word problem.
fn expression(q: &str, p: &str) -> Result<(usize, usize)> {
    if !p.trim().is_empty()
        || q.len() > MAX_BYTES
        || q.trim().is_empty()
        || q.chars().any(|c| c.is_control() && !c.is_whitespace())
    {
        return Err(Refusal::Source);
    }
    let trimmed = q.trim();
    let mut start = q.len() - q.trim_start().len();
    let mut end = start + trimmed.len();
    let lower = trimmed.to_ascii_lowercase();
    let prefixes = [
        "what will be the result of ",
        "what is the value of ",
        "what is the result of ",
        "find the value of ",
        "determine the value of ",
        "what is ",
        "calculate ",
        "evaluate ",
        "compute ",
        "calculez ",
        "calculer ",
        "quelle est la valeur de ",
    ];
    if let Some(prefix) = prefixes.iter().find(|x| lower.starts_with(**x)) {
        start += prefix.len();
    }
    // The entire remainder must be an expression. A terminal question mark,
    // equation request '= ?' or one sentence-ending period is not an operand.
    let tail = q[start..end].trim_end();
    end = start + tail.len();
    if q[..end].ends_with('?') {
        end -= 1;
        end = q[..end].trim_end().len();
    }
    if q[..end].ends_with('=') {
        end -= 1;
        end = q[..end].trim_end().len();
    }
    if q[..end].ends_with('.') {
        end -= 1;
        end = q[..end].trim_end().len();
    }
    if start >= end {
        return Err(Refusal::Goal);
    }
    start += q[start..end].len() - q[start..end].trim_start().len();
    if start >= end {
        return Err(Refusal::Goal);
    }
    Ok((start, end))
}
fn lex(q: &str, start: usize, end: usize) -> Result<Vec<Token>> {
    let mut at = start;
    let mut out = vec![];
    while at < end {
        let c = q[at..end].chars().next().ok_or(Refusal::Syntax)?;
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        let begin = at;
        at += c.len_utf8();
        let kind = if c.is_ascii_digit() || c == '.' {
            // Decimal point is allowed only as part of a single literal.
            while at < end && q.as_bytes()[at].is_ascii_digit() {
                at += 1;
            }
            if c != '.' && at < end && q.as_bytes()[at] == b'.' {
                at += 1;
                let a = at;
                while at < end && q.as_bytes()[at].is_ascii_digit() {
                    at += 1;
                }
                if a == at {
                    return Err(Refusal::Syntax);
                }
            }
            if N::parse(&q[begin..at], false).is_none() {
                return Err(Refusal::Syntax);
            }
            Kind::Number
        } else {
            match c {
                '+' => Kind::Plus,
                '-' | '−' => Kind::Minus,
                '*' | '×' | 'x' | 'X' => Kind::Mul,
                '/' | '÷' => Kind::Div,
                '^' => Kind::Pow,
                '!' => Kind::Fact,
                '%' => Kind::Percent,
                '(' | '[' | '{' => Kind::Open(c),
                ')' | ']' | '}' => Kind::Close(c),
                '|' => Kind::Bar,
                _ => return Err(Refusal::Syntax),
            }
        };
        out.push(Token {
            kind,
            start: begin,
            end: at,
        });
        if out.len() > MAX_TOKENS {
            return Err(Refusal::Budget);
        }
    }
    if out.is_empty() {
        return Err(Refusal::Goal);
    }
    // Double factorial and chained percent/postfix operators have distinct
    // domain conventions; do not reinterpret them as repeated factorial.
    if out.windows(2).any(|w| {
        matches!(w[0].kind, Kind::Fact | Kind::Percent)
            && matches!(w[1].kind, Kind::Fact | Kind::Percent)
    }) {
        return Err(Refusal::Syntax);
    }
    Ok(out)
}
// A slash can be a fraction bar while a division glyph is an operation.
// A mixed unparenthesized product chain can therefore denote two different
// exact expressions. Preserve the ambiguity rather than learn a teacher's
// choice of grouping. Delimited operands resolve the distinction.
fn guard_mixed_division(q: &str, tokens: &[Token]) -> Result<()> {
    let mut seen: Vec<Option<&str>> = vec![None];
    let mut expect_operand = true;
    for t in tokens {
        match t.kind {
            Kind::Open(_) => {
                seen.push(None);
                expect_operand = true;
            }
            Kind::Close(_) => {
                if seen.len() <= 1 {
                    return Err(Refusal::Syntax);
                }
                seen.pop();
                expect_operand = false;
            }
            Kind::Bar => {
                if expect_operand {
                    seen.push(None);
                    expect_operand = true;
                } else {
                    if seen.len() <= 1 {
                        return Err(Refusal::Syntax);
                    }
                    seen.pop();
                    expect_operand = false;
                }
            }
            Kind::Plus | Kind::Minus => {
                if !expect_operand {
                    *seen.last_mut().ok_or(Refusal::Syntax)? = None;
                }
                expect_operand = true;
            }
            Kind::Div => {
                let glyph = &q[t.start..t.end];
                let last = seen.last_mut().ok_or(Refusal::Syntax)?;
                if last.is_some_and(|x| x != glyph) {
                    return Err(Refusal::Ambiguity);
                }
                *last = Some(glyph);
                expect_operand = true;
            }
            Kind::Mul | Kind::Pow => expect_operand = true,
            Kind::Number | Kind::Fact | Kind::Percent => expect_operand = false,
        }
    }
    Ok(())
}
fn close(c: char) -> char {
    match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => unreachable!(),
    }
}
fn wire(n: N) -> String {
    let (a, b) = n.rational_pair();
    if b == 1 {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}
fn calculate(op: Operation, a: N, b: Option<N>) -> Result<N> {
    let v = match op {
        Operation::Literal => Some(a),
        Operation::Add => a.add(b.ok_or(Refusal::Syntax)?),
        Operation::Sub => a.sub(b.ok_or(Refusal::Syntax)?),
        Operation::Mul => a.mul(b.ok_or(Refusal::Syntax)?),
        Operation::Div => a.div(b.ok_or(Refusal::Syntax)?),
        Operation::Pow => a.pow(b.ok_or(Refusal::Syntax)?),
        Operation::Neg => Some(a.neg()),
        Operation::Abs => Some(a.abs()),
        Operation::Percent => a.div(N::int(100)),
        Operation::Factorial => {
            let (n, d) = a.rational_pair();
            if d != 1 || !(0..=20).contains(&n) {
                None
            } else {
                let mut result = N::ONE;
                for x in 2..=n {
                    result = result
                        .mul(N::new(x, 1).ok_or(Refusal::Arithmetic)?)
                        .ok_or(Refusal::Arithmetic)?;
                }
                Some(result)
            }
        }
    };
    v.ok_or(Refusal::Arithmetic)
}
struct Tape<'a> {
    q: &'a str,
    t: &'a [Token],
    at: usize,
    nodes: Vec<Node>,
    values: Vec<N>,
}
impl<'a> Tape<'a> {
    fn new(q: &'a str, t: &'a [Token]) -> Self {
        Self {
            q,
            t,
            at: 0,
            nodes: vec![],
            values: vec![],
        }
    }
    fn peek(&self) -> Option<Kind> {
        self.t.get(self.at).map(|t| t.kind)
    }
    fn take(&mut self) -> Result<Token> {
        let t = *self.t.get(self.at).ok_or(Refusal::Syntax)?;
        self.at += 1;
        Ok(t)
    }
    fn require(&mut self, k: Kind) -> Result<()> {
        if self.take()?.kind == k {
            Ok(())
        } else {
            Err(Refusal::Syntax)
        }
    }
    fn emit(&mut self, op: Operation, t: Token, inputs: Vec<usize>) -> Result<usize> {
        let value = if op == Operation::Literal {
            N::parse(&self.q[t.start..t.end], false).ok_or(Refusal::Arithmetic)?
        } else {
            calculate(
                op,
                *self
                    .values
                    .get(*inputs.first().ok_or(Refusal::Syntax)?)
                    .ok_or(Refusal::Syntax)?,
                inputs.get(1).and_then(|i| self.values.get(*i)).copied(),
            )?
        };
        let id = self.nodes.len();
        self.nodes.push(Node {
            op,
            source_start: t.start,
            source_end: t.end,
            inputs,
            value: wire(value),
        });
        self.values.push(value);
        Ok(id)
    }
    fn binary(&mut self, op: Operation, t: Token, a: usize, b: usize) -> Result<usize> {
        self.emit(op, t, vec![a, b])
    }
    fn unary(&mut self, op: Operation, t: Token, a: usize) -> Result<usize> {
        self.emit(op, t, vec![a])
    }
    // Candidate: precedence-climbing Pratt parser.
    fn pratt(&mut self, min: u8) -> Result<usize> {
        let token = self.take()?;
        let mut a = match token.kind {
            Kind::Number => self.emit(Operation::Literal, token, vec![])?,
            Kind::Plus => self.pratt(5)?,
            Kind::Minus => {
                let v = self.pratt(5)?;
                self.unary(Operation::Neg, token, v)?
            }
            Kind::Open(c) => {
                let v = self.pratt(0)?;
                self.require(Kind::Close(close(c)))?;
                v
            }
            Kind::Bar => {
                let v = self.pratt(0)?;
                self.require(Kind::Bar)?;
                self.unary(Operation::Abs, token, v)?
            }
            _ => return Err(Refusal::Syntax),
        };
        loop {
            let Some(k) = self.peek() else {
                break;
            };
            if matches!(k, Kind::Fact | Kind::Percent) {
                if 9 < min {
                    break;
                }
                let t = self.take()?;
                a = self.unary(
                    if k == Kind::Fact {
                        Operation::Factorial
                    } else {
                        Operation::Percent
                    },
                    t,
                    a,
                )?;
                continue;
            }
            let (l, r, op) = match k {
                Kind::Plus => (1, 2, Operation::Add),
                Kind::Minus => (1, 2, Operation::Sub),
                Kind::Mul => (3, 4, Operation::Mul),
                Kind::Div => (3, 4, Operation::Div),
                Kind::Pow => (7, 6, Operation::Pow),
                _ => break,
            };
            if l < min {
                break;
            }
            let t = self.take()?;
            let b = self.pratt(r)?;
            a = self.binary(op, t, a, b)?;
        }
        Ok(a)
    }
    // Independent structure: conventional grammar, no precedence numbers.
    fn sum(&mut self) -> Result<usize> {
        let mut a = self.product()?;
        while matches!(self.peek(), Some(Kind::Plus | Kind::Minus)) {
            let t = self.take()?;
            let b = self.product()?;
            a = self.binary(
                if t.kind == Kind::Plus {
                    Operation::Add
                } else {
                    Operation::Sub
                },
                t,
                a,
                b,
            )?;
        }
        Ok(a)
    }
    fn product(&mut self) -> Result<usize> {
        let mut a = self.sign()?;
        while matches!(self.peek(), Some(Kind::Mul | Kind::Div)) {
            let t = self.take()?;
            let b = self.sign()?;
            a = self.binary(
                if t.kind == Kind::Mul {
                    Operation::Mul
                } else {
                    Operation::Div
                },
                t,
                a,
                b,
            )?;
        }
        Ok(a)
    }
    fn sign(&mut self) -> Result<usize> {
        match self.peek() {
            Some(Kind::Plus) => {
                self.take()?;
                self.sign()
            }
            Some(Kind::Minus) => {
                let t = self.take()?;
                let a = self.sign()?;
                self.unary(Operation::Neg, t, a)
            }
            _ => self.power(),
        }
    }
    fn power(&mut self) -> Result<usize> {
        let a = self.postfix()?;
        if self.peek() == Some(Kind::Pow) {
            let t = self.take()?;
            let b = self.sign()?;
            self.binary(Operation::Pow, t, a, b)
        } else {
            Ok(a)
        }
    }
    fn postfix(&mut self) -> Result<usize> {
        let mut a = self.primary()?;
        while matches!(self.peek(), Some(Kind::Fact | Kind::Percent)) {
            let t = self.take()?;
            a = self.unary(
                if t.kind == Kind::Fact {
                    Operation::Factorial
                } else {
                    Operation::Percent
                },
                t,
                a,
            )?;
        }
        Ok(a)
    }
    fn primary(&mut self) -> Result<usize> {
        let t = self.take()?;
        match t.kind {
            Kind::Number => self.emit(Operation::Literal, t, vec![]),
            Kind::Open(c) => {
                let a = self.sum()?;
                self.require(Kind::Close(close(c)))?;
                Ok(a)
            }
            Kind::Bar => {
                let a = self.sum()?;
                self.require(Kind::Bar)?;
                self.unary(Operation::Abs, t, a)
            }
            _ => Err(Refusal::Syntax),
        }
    }
}
/// A source-linked exact scalar expression certificate; no mathematical word
/// problem or unverified interpretation is admitted by this experimental route.
pub fn read(q: &str, p: &str) -> Result<Certificate> {
    let (s, e) = expression(q, p)?;
    let tokens = lex(q, s, e)?;
    guard_mixed_division(q, &tokens)?;
    // Reject a lone scalar; merely finding a number is not reasoning.
    if !tokens.iter().any(|t| {
        matches!(
            t.kind,
            Kind::Plus
                | Kind::Minus
                | Kind::Mul
                | Kind::Div
                | Kind::Pow
                | Kind::Fact
                | Kind::Percent
                | Kind::Bar
        )
    }) {
        return Err(Refusal::Goal);
    }
    let mut a = Tape::new(q, &tokens);
    let root = a.pratt(0)?;
    if a.at != tokens.len() {
        return Err(Refusal::Syntax);
    }
    let mut b = Tape::new(q, &tokens);
    let independent = b.sum()?;
    if b.at != tokens.len() || root != independent || a.nodes != b.nodes {
        return Err(Refusal::IndependentMismatch);
    }
    Ok(Certificate {
        source_sha256: Digest::of(q.as_bytes()).to_hex(),
        expression_start: s,
        expression_end: e,
        value: a.nodes[root].value.clone(),
        root,
        nodes: a.nodes,
        admissible: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precedence_and_exact_source() {
        for (q, v) in [
            ("What is the value of 2 + 3 * 4?", "14"),
            ("Evaluate -2^2?", "-4"),
            ("Calculate (-2)^2?", "4"),
            ("Compute 2^3^2?", "512"),
            ("Find the value of 2^-3?", "1/8"),
            ("Calculate |16 - 5| - |5 - 12|?", "4"),
            ("Compute 4! / (4 - 3)! = ?", "24"),
            ("Calculate 50% * 8?", "4"),
            ("Evaluate 2 × (3 + 4)?", "14"),
        ] {
            let c = read(q, "").unwrap();
            assert_eq!(c.value, v);
            assert!(!c.admissible);
            for n in c.nodes.iter().filter(|x| x.op == Operation::Literal) {
                assert!(N::parse(&q[n.source_start..n.source_end], false).is_some());
            }
        }
    }
    #[test]
    fn mixed_fraction_bar_requires_grouping() {
        assert_eq!(
            read("Calculate 9 - 3 ÷ 1 / 3 + 3?", ""),
            Err(Refusal::Ambiguity)
        );
        assert_eq!(
            read("Calculate 9 - 3 ÷ (1 / 3) + 3?", "").unwrap().value,
            "3"
        );
        assert_eq!(
            read("Calculate 9 - (3 ÷ 1) / 3 + 3?", "").unwrap().value,
            "11"
        );
    }
    #[test]
    fn refuses_missing_context_variables_and_partial_syntax() {
        for (q, p) in [
            ("2 + x?", ""),
            ("What is 4?", ""),
            ("What is 4/0?", ""),
            ("Calculate (2+3]?", ""),
            ("Calculate 2+3 for Ada?", ""),
            ("Calculate 2+3?", "Ada has 6."),
            ("Calculate 2(3+4)?", ""),
            ("Calculate 0^0?", ""),
            ("What is ?", ""),
            ("Calculate 3!!?", ""),
        ] {
            assert!(read(q, p).is_err(), "{q}");
        }
    }
}
