//! Small, bounded expression grammar. Affine expressions stay affine
//! throughout evaluation. Reject products of unknowns and non-unique roots.
use super::{number::N, units::Unit};

#[derive(Clone, Copy)]
struct Linear {
    slope: N,
    offset: N,
}
impl Linear {
    fn constant(offset: N) -> Self {
        Self {
            slope: N::ZERO,
            offset,
        }
    }
    fn scalar(self) -> Option<N> {
        (self.slope == N::ZERO).then_some(self.offset)
    }
    fn scale(self, v: N) -> Option<Self> {
        Some(Self {
            slope: self.slope.mul(v)?,
            offset: self.offset.mul(v)?,
        })
    }
    fn apply(self, op: char, r: Self) -> Option<Self> {
        match op {
            '+' => Some(Self {
                slope: self.slope.add(r.slope)?,
                offset: self.offset.add(r.offset)?,
            }),
            '-' | '−' => self.apply('+', r.scale(N::int(-1))?),
            '*' | '×' | '·' => match r.scalar() {
                Some(n) => self.scale(n),
                None => r.scale(self.scalar()?),
            },
            '/' | '÷' | '⁄' => self.scale(N::ONE.div(r.scalar()?)?),
            '^' => Some(Self::constant(self.scalar()?.pow(r.scalar()?)?)),
            _ => None,
        }
    }
}

pub(super) fn statistic(op: &str, mut values: Vec<N>) -> Option<N> {
    let n = N::int(values.len() as i64);
    let sum = |xs: &[N]| xs.iter().try_fold(N::ZERO, |a, &b| a.add(b));
    let first = *values.first()?;
    match op {
        "sum" | "somme" => sum(&values),
        "product" | "produit" => values.into_iter().try_fold(N::ONE, N::mul),
        "mean" | "avg" | "average" | "moyenne" => sum(&values)?.div(n),
        "min" | "minimum" => values.into_iter().min(),
        "max" | "maximum" => values.into_iter().max(),
        "median" | "médiane" | "mediane" => {
            values.sort_unstable();
            let k = values.len() / 2;
            if values.len() % 2 == 1 {
                Some(values[k])
            } else {
                values[k - 1].add(values[k])?.div(N::int(2))
            }
        }
        "range" | "étendue" => values.iter().max()?.sub(*values.iter().min()?),
        "sqrt" | "racine" if values.len() == 1 => first.sqrt(),
        "abs" if values.len() == 1 => Some(first.abs()),
        "floor" if values.len() == 1 => Some(first.floor()),
        "ceil" if values.len() == 1 => Some(first.ceil()),
        "gcd" | "pgcd" if values.len() == 2 => first.gcd(values[1]),
        "lcm" | "ppcm" if values.len() == 2 => {
            first.div(first.gcd(values[1])?)?.mul(values[1]).map(N::abs)
        }
        "round" | "arrondi" if values.len() == 2 => first.round(values[1]),
        "variance" | "stddev" | "écarttype" => {
            let mean = sum(&values)?.div(n)?;
            let variance = values
                .into_iter()
                .try_fold(N::ZERO, |s, v| s.add(v.sub(mean)?.pow(N::int(2))?))?
                .div(n)?;
            if op == "variance" {
                Some(variance)
            } else {
                variance.sqrt()
            }
        }
        "weighted" | "pondérée" if values.len() % 2 == 0 => {
            let (mut total, mut weights) = (N::ZERO, N::ZERO);
            for pair in values.chunks_exact(2) {
                if pair[1] < N::ZERO {
                    return None;
                }
                total = total.add(pair[0].mul(pair[1])?)?;
                weights = weights.add(pair[1])?;
            }
            total.div(weights)
        }
        "mod" if values.len() == 2 && values.iter().all(|v| v.whole()) && values[1] > N::ZERO => {
            first.sub(first.div(values[1])?.floor().mul(values[1])?)
        }
        _ => None,
    }
}
struct Parser<'a> {
    s: &'a str,
    fr: bool,
    left: usize,
    bindings: std::collections::BTreeMap<String, N>,
}
impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        self.s = self.s.trim_start();
        self.s.chars().next()
    }
    fn take(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.s = &self.s[c.len_utf8()..];
            true
        } else {
            false
        }
    }
    fn word(&mut self) -> Option<String> {
        self.peek()?;
        let i = self
            .s
            .find(|x: char| !x.is_alphabetic())
            .unwrap_or(self.s.len());
        if i == 0 || i > 48 {
            return None;
        }
        let w = self.s[..i].to_lowercase();
        self.s = &self.s[i..];
        Some(w)
    }
    fn atom(&mut self, depth: usize) -> Option<Linear> {
        let c = self.peek()?;
        if self.take('(') {
            let v = self.expr(0, depth + 1)?;
            return self.take(')').then_some(v);
        }
        if self.take('-') || self.take('−') {
            return self.expr(3, depth + 1)?.scale(N::int(-1));
        }
        if self.take('+') {
            return self.expr(3, depth + 1);
        }
        if c.is_alphabetic() {
            let word = self.word()?;
            if word == "x" {
                return Some(Linear {
                    slope: N::ONE,
                    offset: N::ZERO,
                });
            }
            if !self.take('(') {
                return self.bindings.get(&word).copied().map(Linear::constant);
            }
            if matches!(word.as_str(), "convert" | "convertir") {
                let value = self.expr(0, depth + 1)?.scalar()?;
                if !self.take(';') {
                    return None;
                }
                let from = Unit::from(&self.word()?)?;
                if !self.take(';') {
                    return None;
                }
                let to = Unit::from(&self.word()?)?;
                if !self.take(')') {
                    return None;
                }
                return Some(Linear::constant(from.convert(value, to)?));
            }
            let mut list = Vec::new();
            loop {
                list.push(self.expr(0, depth + 1)?.scalar()?);
                if list.len() > 48 {
                    return None;
                }
                if self.take(')') {
                    break;
                }
                if !self.take(';') {
                    return None;
                }
            }
            return Some(Linear::constant(statistic(&word, list)?));
        }
        // Separate list elements with ';' so the decimal comma is unambiguous.
        let mut end = 0;
        let mut prev = ' ';
        for (i, ch) in self.s.char_indices() {
            if !(ch.is_ascii_digit()
                || matches!(ch, '.' | ',' | 'e' | 'E')
                || ch.is_whitespace()
                || (matches!(ch, '+' | '-') && matches!(prev, 'e' | 'E')))
            {
                break;
            }
            end = i + ch.len_utf8();
            prev = ch;
        }
        let v = N::parse(&self.s[..end], self.fr)?;
        self.s = &self.s[end..];
        if self.take('x') {
            Some(Linear {
                slope: v,
                offset: N::ZERO,
            })
        } else {
            Some(Linear::constant(v))
        }
    }
    fn expr(&mut self, min: u8, depth: usize) -> Option<Linear> {
        if depth > 16 || self.left == 0 {
            return None;
        }
        self.left -= 1;
        let mut lhs = self.atom(depth)?;
        if self.take('%') {
            lhs = lhs.scale(N::new(1, 100)?)?;
        }
        while let Some(op) = self.peek() {
            let precedence = match op {
                '+' | '-' | '−' => 1,
                '*' | '×' | '·' | '/' | '÷' | '⁄' => 2,
                '^' => 3,
                _ => break,
            };
            if precedence < min {
                break;
            }
            self.take(op);
            let rhs = self.expr(
                if op == '^' {
                    precedence
                } else {
                    precedence + 1
                },
                depth + 1,
            )?;
            lhs = lhs.apply(op, rhs)?;
        }
        Some(lhs)
    }
}
pub(super) fn calculate(s: &str, fr: bool) -> Option<N> {
    if s.len() > 1024 || s.chars().any(char::is_control) {
        return None;
    }
    let mut p = Parser {
        s,
        fr,
        left: 96,
        bindings: std::collections::BTreeMap::new(),
    };
    // Named constants are local to one request and may only depend on
    // earlier constants. No I/O, evaluation of arbitrary code or recursion.
    while let Some(rest) =
        p.s.trim_start()
            .strip_prefix("let ")
            .or_else(|| p.s.trim_start().strip_prefix("soit "))
    {
        p.s = rest;
        let name = p.word()?;
        if name == "x" || p.bindings.len() == 16 || p.bindings.contains_key(&name) || !p.take('=') {
            return None;
        }
        let n = p.expr(0, 0)?.scalar()?;
        if !p.take(';') {
            return None;
        }
        p.bindings.insert(name, n);
    }
    let lhs = p.expr(0, 0)?;
    let v = if p.take('=') {
        let d = lhs.apply('-', p.expr(0, 0)?)?;
        d.offset.neg().div(d.slope)?
    } else {
        lhs.scalar()?
    };
    p.peek().is_none().then_some(v)
}
