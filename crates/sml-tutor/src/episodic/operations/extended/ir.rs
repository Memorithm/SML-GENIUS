//! Numeric IR v1: explicit facts, ordered dependencies and fail-closed dimensions.
//! A legacy selector trace is never a certificate of semantic binding.
use super::{number::N, units::Unit};
use std::collections::BTreeMap;

#[path = "ir/characterization.rs"]
pub mod characterization;
#[path = "ir/scoped.rs"]
pub mod scoped;
#[path = "ir/wide.rs"]
mod wide;
pub use wide::{render_native_wide, WideNativePlan};

const MAX_NODES: usize = 256;
const MAX_TAG: usize = 64;
const MAX_POWER: i8 = 8;
const MAX_LEGACY: u32 = 999_999;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum Source {
    Question,
    Passage,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Span {
    pub source: Source,
    pub start: usize,
    pub end: usize,
}
impl Span {
    fn text<'a>(self, q: &'a str, p: &'a str) -> Result<&'a str, IrError> {
        let s = match self.source {
            Source::Question => q,
            Source::Passage => p,
        };
        s.get(self.start..self.end)
            .filter(|s| !s.trim().is_empty())
            .ok_or(IrError::Source)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Measure,
    TotalSupply,
    PerItemCapacity,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Literal {
    pub number: Span,
    pub unit: Option<Span>,
    pub object: Option<Span>,
    pub owner: Option<Span>,
    pub role: Role,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operator {
    Add,
    Sub,
    AbsGap,
    Mul,
    Div,
    FullCapacity,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Node {
    /// Compatibility only: the existing selector chose this occurrence.
    Legacy {
        number: Span,
        value: u32,
    },
    Quantity(Literal),
    Binary {
        op: Operator,
        left: usize,
        right: usize,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    LegacyUnsigned,
    TypedReference,
    /// Decimal whole-number operands up to 512 bits; exact source binding required.
    TypedWideUnsigned,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NumericIrGraph {
    pub profile: Profile,
    pub french: bool,
    pub nodes: Vec<Node>,
    pub root: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IrError {
    Shape,
    Source,
    Dimension,
    Role,
    Arithmetic,
    UnsupportedNative,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Atom {
    Legacy,
    Unit(&'static str),
    Count(String),
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Dim(BTreeMap<Atom, i8>);
impl Dim {
    fn single(atom: Atom) -> Self {
        Self(BTreeMap::from([(atom, 1)]))
    }
    fn combine(&self, rhs: &Self, sign: i8) -> Result<Self, IrError> {
        let mut out = self.0.clone();
        for (atom, n) in &rhs.0 {
            let e = out.get(atom).copied().unwrap_or(0) + sign * n;
            if e.abs() > MAX_POWER {
                return Err(IrError::Dimension);
            }
            if e == 0 {
                out.remove(atom);
            } else {
                out.insert(atom.clone(), e);
            }
        }
        Ok(Self(out))
    }
    fn display(&self) -> Vec<(String, i8)> {
        self.0
            .iter()
            .map(|(a, n)| {
                let label = match a {
                    Atom::Legacy => "legacy-unbound".to_owned(),
                    Atom::Unit(k) => (*k).to_owned(),
                    Atom::Count(k) => format!("count:{k}"),
                };
                (label, *n)
            })
            .collect()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceValue {
    pub node: usize,
    pub exact_base_value: String,
    pub dimension: Vec<(String, i8)>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evaluation {
    pub value: String,
    pub dimension: Vec<(String, i8)>,
    pub trace: Vec<TraceValue>,
    /// False on the compatibility route; typed inputs are supplied by an
    /// upstream binder, not inferred or semantically certified by this IR.
    pub typed_arithmetic: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeIntegerPlan {
    Read(u32),
    Add(u32, u32),
    AbsGap(u32, u32),
}
struct Prepared {
    dim: Dim,
    // Source value and normalization are separate until structural validation finishes.
    literal: Option<(N, N)>,
    role: Option<Role>,
}
fn tag(s: &str) -> Result<String, IrError> {
    let v = s.trim().to_lowercase();
    if v.is_empty() || v.len() > MAX_TAG || !v.chars().all(|c| c.is_alphabetic() || c == '-') {
        return Err(IrError::Source);
    }
    Ok(v)
}
fn source_bounds(q: &str, p: &str) -> Result<(), IrError> {
    source_bounds_parts(q, p, false)
}
/// Read-only research perception accepts an intact single-part document.
/// Production solver/admission still requires the original two-part contract.
fn source_bounds_research(q: &str, p: &str) -> Result<(), IrError> {
    source_bounds_parts(q, p, true)
}
fn source_bounds_parts(q: &str, p: &str, single_part: bool) -> Result<(), IrError> {
    let empty = if single_part {
        q.trim().is_empty() && p.trim().is_empty()
    } else {
        q.trim().is_empty() || p.trim().is_empty()
    };
    if empty
        || q.len() > 2048
        || p.len() > 16384
        || q.chars().any(char::is_control)
        || p.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        Err(IrError::Source)
    } else {
        Ok(())
    }
}
fn literal_dimension(lit: &Literal, q: &str, p: &str) -> Result<(Dim, N), IrError> {
    if let Some(owner) = lit.owner {
        tag(owner.text(q, p)?)?;
        if lit.object.is_none() {
            return Err(IrError::Role);
        }
    }
    let (dim, factor) = match (lit.unit, lit.object) {
        (Some(us), None) => {
            // Unit must be attached to this numeric occurrence, not merely
            // present elsewhere in the source.
            if us.source != lit.number.source {
                return Err(IrError::Role);
            }
            let doc = if us.source == Source::Passage { p } else { q };
            let (lo, hi) = if us.start >= lit.number.end {
                (lit.number.end, us.start)
            } else if lit.number.start >= us.end {
                (us.end, lit.number.start)
            } else {
                return Err(IrError::Role);
            };
            if !doc.get(lo..hi).is_some_and(|s| s.trim().is_empty()) {
                return Err(IrError::Role);
            }
            let unit =
                Unit::from(&us.text(q, p)?.trim().to_lowercase()).ok_or(IrError::Dimension)?;
            (Dim::single(Atom::Unit(unit.kind)), unit.factor)
        }
        (None, Some(obj)) => (Dim::single(Atom::Count(tag(obj.text(q, p)?)?)), N::ONE),
        (None, None) => (Dim::default(), N::ONE),
        _ => return Err(IrError::Shape),
    };
    Ok((dim, factor))
}
/// Refuse an asserted span cut out of a longer numeric token. This is a
/// boundary check, not automatic linguistic attribution.
fn whole_numeric_span<'a>(span: Span, q: &'a str, p: &'a str) -> Result<&'a str, IrError> {
    let doc = match span.source {
        Source::Question => q,
        Source::Passage => p,
    };
    let raw = span.text(q, p)?;
    let before = doc.get(..span.start).ok_or(IrError::Source)?;
    let after = doc.get(span.end..).ok_or(IrError::Source)?;
    let mut prev = before.chars().rev();
    let mut next = after.chars();
    let left = prev.next();
    let right = next.next();
    let joins = |c: Option<char>, d: Option<char>| {
        c.is_some_and(|c| {
            c.is_numeric()
                || matches!(c, '+' | '-' | '−' | '/' | '⁄')
                || (matches!(c, '.' | ',' | 'e' | 'E' | '\u{00a0}' | '\u{202f}' | ' ')
                    && d.is_some_and(char::is_numeric))
        })
    };
    if joins(left, prev.next()) || joins(right, next.next()) {
        return Err(IrError::Source);
    }
    Ok(raw)
}

impl NumericIrGraph {
    fn prepare(&self, q: &str, p: &str) -> Result<Vec<Prepared>, IrError> {
        if self.profile == Profile::TypedWideUnsigned {
            return Err(IrError::UnsupportedNative);
        }
        source_bounds(q, p)?;
        if self.nodes.is_empty() || self.nodes.len() > MAX_NODES || self.root >= self.nodes.len() {
            return Err(IrError::Shape);
        }
        // Canonical topological order: all dependencies strictly precede users.
        // This rejects both cycles and forward references before evaluation.
        let mut reachable = vec![false; self.nodes.len()];
        reachable[self.root] = true;
        for (i, node) in self.nodes.iter().enumerate().rev() {
            if let Node::Binary { left, right, .. } = node {
                if *left >= i || *right >= i {
                    return Err(IrError::Shape);
                }
                if reachable[i] {
                    reachable[*left] = true;
                    reachable[*right] = true;
                }
            }
        }
        if reachable.iter().any(|x| !x) {
            return Err(IrError::Shape);
        }
        let mut v: Vec<Prepared> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let prep = match node {
                Node::Legacy { number, value } => {
                    if self.profile != Profile::LegacyUnsigned
                        || number.source != Source::Passage
                        || *value > MAX_LEGACY
                    {
                        return Err(IrError::Shape);
                    }
                    let digits: String = number
                        .text(q, p)?
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    if digits.is_empty()
                        || digits.len() > 6
                        || !digits.bytes().all(|c| c.is_ascii_digit())
                        || digits.parse::<u32>().ok() != Some(*value)
                    {
                        return Err(IrError::Source);
                    }
                    Prepared {
                        dim: Dim::single(Atom::Legacy),
                        literal: Some((N::int((*value).into()), N::ONE)),
                        role: None,
                    }
                }
                Node::Quantity(lit) => {
                    if self.profile != Profile::TypedReference
                        || (lit.unit.is_some() && lit.object.is_some())
                    {
                        return Err(IrError::Shape);
                    }
                    let n = N::parse(whole_numeric_span(lit.number, q, p)?, self.french)
                        .ok_or(IrError::Source)?;
                    let (dim, factor) = literal_dimension(lit, q, p)?;
                    Prepared {
                        dim,
                        literal: Some((n, factor)),
                        role: Some(lit.role),
                    }
                }
                Node::Binary { op, left, right } => {
                    let a = &v[*left];
                    let b = &v[*right];
                    if self.profile == Profile::LegacyUnsigned
                        && !matches!(op, Operator::Add | Operator::AbsGap)
                    {
                        return Err(IrError::UnsupportedNative);
                    }
                    let dim = match op {
                        Operator::Add | Operator::Sub | Operator::AbsGap => {
                            if a.dim != b.dim {
                                return Err(IrError::Dimension);
                            }
                            a.dim.clone()
                        }
                        Operator::Mul => a.dim.combine(&b.dim, 1)?,
                        Operator::Div => a.dim.combine(&b.dim, -1)?,
                        Operator::FullCapacity => {
                            if a.dim != b.dim
                                || !["length", "volume", "mass"]
                                    .iter()
                                    .any(|k| a.dim == Dim::single(Atom::Unit(k)))
                            {
                                return Err(IrError::Dimension);
                            }
                            // The total and divisor are explicitly bound roles; no
                            // magnitude-based swapping. Derived roles require a later pass.
                            if a.role != Some(Role::TotalSupply)
                                || b.role != Some(Role::PerItemCapacity)
                            {
                                return Err(IrError::Role);
                            }
                            Dim::default()
                        }
                    };
                    Prepared {
                        dim,
                        literal: None,
                        role: None,
                    }
                }
            };
            v.push(prep);
        }
        Ok(v)
    }
    /// Exact reference arithmetic after complete shape, role and dimension checks.
    pub fn evaluate(&self, q: &str, p: &str) -> Result<Evaluation, IrError> {
        let prep = self.prepare(q, p)?;
        let mut values: Vec<N> = Vec::with_capacity(prep.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let value = match node {
                Node::Legacy { .. } | Node::Quantity(_) => {
                    let (n, factor) = prep[i].literal.ok_or(IrError::Shape)?;
                    n.mul(factor)
                }
                Node::Binary { op, left, right } => {
                    let (a, b) = (values[*left], values[*right]);
                    match op {
                        Operator::Add => a.add(b),
                        Operator::Sub => a.sub(b),
                        Operator::AbsGap => a.sub(b).map(N::abs),
                        Operator::Mul => a.mul(b),
                        Operator::Div => a.div(b),
                        Operator::FullCapacity => {
                            if a >= N::ZERO && b > N::ZERO {
                                a.div(b).map(N::floor)
                            } else {
                                None
                            }
                        }
                    }
                }
            }
            .ok_or(IrError::Arithmetic)?;
            values.push(value);
        }
        Ok(Evaluation {
            value: values[self.root].render(),
            dimension: prep[self.root].dim.display(),
            trace: values
                .iter()
                .enumerate()
                .map(|(i, v)| TraceValue {
                    node: i,
                    exact_base_value: v.render(),
                    dimension: prep[i].dim.display(),
                })
                .collect(),
            typed_arithmetic: self.profile == Profile::TypedReference,
        })
    }
    /// Native backend coverage: one identity or two normalized literal
    /// operands with ADD/absolute gap. Unit normalization itself remains CPU
    /// reference arithmetic; unsupported operators return an explicit refusal.
    pub fn native_integer_plan(&self, q: &str, p: &str) -> Result<NativeIntegerPlan, IrError> {
        let v = self.prepare(q, p)?;
        let integer = |i: usize| -> Result<u32, IrError> {
            let (n, factor) = v[i].literal.ok_or(IrError::UnsupportedNative)?;
            let n = n.mul(factor).ok_or(IrError::Arithmetic)?;
            let n = n
                .render()
                .parse::<u32>()
                .map_err(|_| IrError::UnsupportedNative)?;
            if n > MAX_LEGACY {
                return Err(IrError::UnsupportedNative);
            }
            Ok(n)
        };
        match self.nodes.as_slice() {
            [Node::Legacy { .. } | Node::Quantity(_)] if self.root == 0 => {
                Ok(NativeIntegerPlan::Read(integer(0)?))
            }
            [Node::Legacy { .. } | Node::Quantity(_), Node::Legacy { .. } | Node::Quantity(_), Node::Binary {
                op,
                left: 0,
                right: 1,
            }] if self.root == 2 => match op {
                Operator::Add => Ok(NativeIntegerPlan::Add(integer(0)?, integer(1)?)),
                Operator::AbsGap => Ok(NativeIntegerPlan::AbsGap(integer(0)?, integer(1)?)),
                _ => Err(IrError::UnsupportedNative),
            },
            _ => Err(IrError::UnsupportedNative),
        }
    }
    /// Versioned canonical encoding of this ordered graph and exact inputs.
    /// No dependence on JSON field order, platform size, or map iteration.
    pub fn canonical_bytes(&self, q: &str, p: &str) -> Result<Vec<u8>, IrError> {
        if self.profile == Profile::TypedWideUnsigned {
            self.native_wide_plan(q, p)?;
        } else {
            self.prepare(q, p)?;
        }
        fn n(v: &mut Vec<u8>, x: usize) {
            v.extend_from_slice(&(x as u64).to_le_bytes());
        }
        fn s(v: &mut Vec<u8>, x: &str) {
            n(v, x.len());
            v.extend_from_slice(x.as_bytes());
        }
        fn span(v: &mut Vec<u8>, x: Span) {
            v.push(match x.source {
                Source::Question => 0,
                Source::Passage => 1,
            });
            n(v, x.start);
            n(v, x.end);
        }
        fn optional(v: &mut Vec<u8>, x: Option<Span>) {
            v.push(u8::from(x.is_some()));
            if let Some(x) = x {
                span(v, x);
            }
        }
        let mut out = b"SML-NUMERIC-IR\x01".to_vec();
        out.push(match self.profile {
            Profile::LegacyUnsigned => 0,
            Profile::TypedReference => 1,
            Profile::TypedWideUnsigned => 2,
        });
        out.push(u8::from(self.french));
        s(&mut out, q);
        s(&mut out, p);
        n(&mut out, self.nodes.len());
        n(&mut out, self.root);
        for node in &self.nodes {
            match node {
                Node::Legacy { number, value } => {
                    out.push(0);
                    span(&mut out, *number);
                    out.extend_from_slice(&value.to_le_bytes());
                }
                Node::Quantity(x) => {
                    out.push(1);
                    span(&mut out, x.number);
                    optional(&mut out, x.unit);
                    optional(&mut out, x.object);
                    optional(&mut out, x.owner);
                    out.push(match x.role {
                        Role::Measure => 0,
                        Role::TotalSupply => 1,
                        Role::PerItemCapacity => 2,
                    });
                }
                Node::Binary { op, left, right } => {
                    out.push(2);
                    out.push(match op {
                        Operator::Add => 0,
                        Operator::Sub => 1,
                        Operator::AbsGap => 2,
                        Operator::Mul => 3,
                        Operator::Div => 4,
                        Operator::FullCapacity => 5,
                    });
                    n(&mut out, *left);
                    n(&mut out, *right);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(p: &str, s: &str) -> Span {
        let start = p.find(s).unwrap();
        Span {
            source: Source::Passage,
            start,
            end: start + s.len(),
        }
    }
    fn quantity(p: &str, number: &str, unit: &str, role: Role) -> Node {
        Node::Quantity(Literal {
            number: at(p, number),
            unit: Some(at(p, unit)),
            object: None,
            owner: None,
            role,
        })
    }
    fn two(a: Node, b: Node, op: Operator) -> NumericIrGraph {
        NumericIrGraph {
            profile: Profile::TypedReference,
            french: false,
            nodes: vec![
                a,
                b,
                Node::Binary {
                    op,
                    left: 0,
                    right: 1,
                },
            ],
            root: 2,
        }
    }
    #[test]
    fn exact_rate_dimension_and_replay() {
        let p = "120 km in 1.5 hours.";
        let g = two(
            quantity(p, "120", "km", Role::Measure),
            quantity(p, "1.5", "hours", Role::Measure),
            Operator::Div,
        );
        let x = g.evaluate("rate?", p).unwrap();
        assert_eq!(x.value, "200/9");
        assert_eq!(x.dimension, vec![("length".into(), 1), ("time".into(), -1)]);
        assert_eq!(
            g.canonical_bytes("rate?", p).unwrap(),
            g.canonical_bytes("rate?", p).unwrap()
        );
        assert_ne!(
            g.canonical_bytes("rate?", p).unwrap(),
            g.canonical_bytes("other rate?", p).unwrap()
        );
        assert_eq!(
            g.native_integer_plan("rate?", p),
            Err(IrError::UnsupportedNative)
        );
    }
    #[test]
    fn role_binding_capacity_not_magnitude() {
        let p = "500 ml available, each bottle holds 2 l.";
        let a = quantity(p, "500", "ml", Role::TotalSupply);
        // Use the last standalone 'l', not the 'l' inside ml.
        let b = Node::Quantity(Literal {
            number: at(p, "2"),
            unit: Some(Span {
                source: Source::Passage,
                start: p.rfind('l').unwrap(),
                end: p.rfind('l').unwrap() + 1,
            }),
            object: None,
            owner: None,
            role: Role::PerItemCapacity,
        });
        assert_eq!(
            two(a.clone(), b.clone(), Operator::FullCapacity)
                .evaluate("full bottles?", p)
                .unwrap()
                .value,
            "0"
        );
        assert_eq!(
            two(b, a, Operator::FullCapacity).evaluate("full bottles?", p),
            Err(IrError::Role)
        );
        let p = "2 l available; 500 ml for one bottle.";
        assert_eq!(
            two(
                quantity(p, "2", "l", Role::TotalSupply),
                quantity(p, "500", "ml", Role::PerItemCapacity),
                Operator::FullCapacity
            )
            .evaluate("full bottles?", p)
            .unwrap()
            .value,
            "4"
        );
    }
    #[test]
    fn cross_dimension_and_detached_unit_refuse() {
        let p = "4 km and 2 hours.";
        let a = quantity(p, "4", "km", Role::Measure);
        let b = quantity(p, "2", "hours", Role::Measure);
        assert_eq!(
            two(a.clone(), b.clone(), Operator::Add).evaluate("sum?", p),
            Err(IrError::Dimension)
        );
        let bad = Node::Quantity(Literal {
            number: at(p, "4"),
            unit: Some(at(p, "hours")),
            object: None,
            owner: None,
            role: Role::Measure,
        });
        assert_eq!(
            two(bad, b, Operator::Add).evaluate("sum?", p),
            Err(IrError::Role)
        );
    }
    #[test]
    fn distinct_currency_calendar_and_objects_refuse() {
        let p = "7 usd, 2 eur.";
        assert_eq!(
            two(
                quantity(p, "7", "usd", Role::Measure),
                quantity(p, "2", "eur", Role::Measure),
                Operator::Add
            )
            .evaluate("sum?", p),
            Err(IrError::Dimension)
        );
        let p = "2 months, 30 days.";
        assert_eq!(
            two(
                quantity(p, "2", "months", Role::Measure),
                quantity(p, "30", "days", Role::Measure),
                Operator::Add
            )
            .evaluate("sum?", p),
            Err(IrError::Dimension)
        );
        let p = "Alice has 6 apples, Bea has 12 pears.";
        let a = Node::Quantity(Literal {
            number: at(p, "6"),
            unit: None,
            object: Some(at(p, "apples")),
            owner: Some(at(p, "Alice")),
            role: Role::Measure,
        });
        let b = Node::Quantity(Literal {
            number: at(p, "12"),
            unit: None,
            object: Some(at(p, "pears")),
            owner: Some(at(p, "Bea")),
            role: Role::Measure,
        });
        assert_eq!(
            two(a, b, Operator::Add).evaluate("total apples?", p),
            Err(IrError::Dimension)
        );
    }
    #[test]
    fn invalid_graph_and_numeric_errors_fail_closed() {
        let p = "2 m and 0 m.";
        let a = quantity(p, "2", "m", Role::Measure);
        let b = Node::Quantity(Literal {
            number: at(p, "0"),
            unit: Some(Span {
                source: Source::Passage,
                start: 11,
                end: 12,
            }),
            object: None,
            owner: None,
            role: Role::Measure,
        });
        // Correct literal span for second m.
        let b = if let Node::Quantity(mut x) = b {
            x.unit = Some(Span {
                source: Source::Passage,
                start: p.rfind('m').unwrap(),
                end: p.rfind('m').unwrap() + 1,
            });
            Node::Quantity(x)
        } else {
            unreachable!()
        };
        let mut g = two(a.clone(), b, Operator::Div);
        assert_eq!(g.evaluate("divide?", p), Err(IrError::Arithmetic));
        g.nodes[2] = Node::Binary {
            op: Operator::Add,
            left: 2,
            right: 1,
        };
        assert_eq!(g.evaluate("sum?", p), Err(IrError::Shape));
        g.nodes[2] = Node::Binary {
            op: Operator::Add,
            left: 0,
            right: 0,
        };
        assert_eq!(g.evaluate("sum?", p), Err(IrError::Shape));
        g.nodes = vec![a];
        g.root = 4;
        assert_eq!(g.evaluate("sum?", p), Err(IrError::Shape));
    }
    #[test]
    fn typed_integer_normalization_is_distinct_from_native_operation() {
        let p = "2 kg and 50 g";
        let a = quantity(p, "2", "kg", Role::Measure);
        let b = Node::Quantity(Literal {
            number: at(p, "50"),
            unit: Some(Span {
                source: Source::Passage,
                start: p.rfind('g').unwrap(),
                end: p.rfind('g').unwrap() + 1,
            }),
            object: None,
            owner: None,
            role: Role::Measure,
        });
        let g = two(a, b, Operator::Add);
        assert_eq!(
            g.native_integer_plan("mass?", p),
            Ok(NativeIntegerPlan::Add(2000, 50))
        );
        assert_eq!(g.evaluate("mass?", p).unwrap().value, "2050");
        let p = "0.5 m and 2 m";
        let a = quantity(p, "0.5", "m", Role::Measure);
        let b = Node::Quantity(Literal {
            number: at(p, "2"),
            unit: Some(Span {
                source: Source::Passage,
                start: p.rfind('m').unwrap(),
                end: p.rfind('m').unwrap() + 1,
            }),
            object: None,
            owner: None,
            role: Role::Measure,
        });
        let g = two(a, b, Operator::Add);
        assert_eq!(
            g.native_integer_plan("length?", p),
            Err(IrError::UnsupportedNative)
        );
        assert_eq!(g.evaluate("length?", p).unwrap().value, "2.5");
    }
    #[test]
    fn legacy_native_plan_does_not_claim_binding() {
        let p = "999999 and 999998.";
        let a = Node::Legacy {
            number: at(p, "999999"),
            value: 999999,
        };
        let b = Node::Legacy {
            number: at(p, "999998"),
            value: 999998,
        };
        let mut g = two(a, b, Operator::AbsGap);
        g.profile = Profile::LegacyUnsigned;
        assert_eq!(
            g.native_integer_plan("difference?", p),
            Ok(NativeIntegerPlan::AbsGap(999999, 999998))
        );
        let v = g.evaluate("difference?", p).unwrap();
        assert_eq!(v.value, "1");
        assert!(!v.typed_arithmetic);
    }
}
