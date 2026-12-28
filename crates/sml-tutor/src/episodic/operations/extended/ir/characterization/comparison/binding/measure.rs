//! Build typed equations on source positions. Only after selecting the
//! question, its participants and the dimensions may a source be decoded.
use super::{language, native, Marker, Model, Proof, Refusal, Result, Role, Source, Span};
use crate::episodic::operations::extended::{ir::Operator, scan, units::Unit, N};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    DifferenceSplit,
    RatioSplit,
    EqualShare,
    UnitGap,
    PeriodicGap,
    Repetition,
    Capacity,
    Drift,
}

#[derive(Debug, Serialize)]
pub struct Term {
    pub span: Span,
    pub role: &'static str,
    pub unit: String,
}
#[derive(Debug, Serialize)]
pub struct Equation {
    pub kind: Kind,
    pub participants: Vec<String>,
    pub target: String,
    pub output: String,
    pub terms: Vec<Term>,
    pub markers: Vec<Marker>,
}

pub(super) fn origin(q: &str, p: &str, s: &str) -> Option<Span> {
    for (base, source) in [(p, Source::Passage), (q, Source::Question)] {
        if let Some(i) = (s.as_ptr() as usize).checked_sub(base.as_ptr() as usize) {
            if i < base.len() && !s.is_empty() && base.get(i..i + s.len()) == Some(s) {
                return Some(Span {
                    source,
                    start: i,
                    end: i + s.len(),
                });
            }
        }
    }
    None
}

pub(super) fn count(s: &str) -> bool {
    !s.is_empty()
        && ((s.len() <= 8 && s.bytes().all(|c| c.is_ascii_digit()))
            || crate::episodic::quantity::small(&s.to_ascii_lowercase()).is_some() && s != "twice")
}
pub(super) fn words(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}
pub(super) fn item(w: &[&str]) -> Option<String> {
    language::object(w).ok()?;
    if w.iter().any(|x| {
        matches!(
            *x,
            "or" | "some"
                | "before"
                | "after"
                | "around"
                | "approximately"
                | "roughly"
                | "another"
                | "nearly"
                | "almost"
                | "not"
                | "both"
                | "neither"
                | "no"
                | "only"
                | "other"
        )
    }) {
        return None;
    }
    Some(w.join(" ").to_lowercase())
}

impl Equation {
    pub(super) fn new(kind: Kind, target: &str, output: &str, actors: &[&str]) -> Self {
        Self {
            kind,
            target: target.into(),
            output: output.into(),
            participants: actors.iter().map(|s| s.to_string()).collect(),
            terms: vec![],
            markers: vec![],
        }
    }
    pub(super) fn push(
        &mut self,
        q: &str,
        p: &str,
        token: &str,
        role: &'static str,
        unit: &str,
    ) -> Option<()> {
        let span = origin(q, p, token)?;
        self.terms.push(Term {
            span,
            role,
            unit: unit.into(),
        });
        Some(())
    }
    pub(super) fn mark(&mut self, q: &str, p: &str, token: &str, role: Role) -> Option<()> {
        self.markers.push(Marker {
            source: origin(q, p, token)?,
            role,
        });
        Some(())
    }
    fn values(&self, model: &Model, q: &str, p: &str) -> Result<Vec<u64>> {
        if self.markers.is_empty() || self.terms.len() > 12 {
            return Err(Refusal::Source);
        }
        let get = |s: Span| s.text(q, p).map_err(|_| Refusal::Source);
        for marker in &self.markers {
            let word = get(marker.source)?;
            model.require(word, marker.role)?;
        }
        let mut out = vec![];
        for t in &self.terms {
            let s = get(t.span)?;
            let n = match t.role {
                "interval" | "duration" | "sessions"
                    if matches!(s, "a" | "an" | "per" | "every" | "each") =>
                {
                    1
                }
                "interval" if s == "half-hour" => 30,
                "quantity" if s == "a" || s == "an" => 1,
                "multiplier" if s == "twice" => 2,
                "multiplier" if s == "triple" => 3,
                _ => language::cardinal(s)?,
            };
            if n > 99_999_999 {
                return Err(Refusal::Domain);
            }
            out.push(n);
        }
        // The lexical parser must cover every explicit magnitude recognized by
        // the common scanner, exactly once. Structural constants are separate.
        for (source, s) in [(Source::Passage, p), (Source::Question, q)] {
            let mut hits = vec![];
            scan::scan(s, None, false, &mut hits).ok_or(Refusal::Source)?;
            for h in hits {
                let mut ids = self.terms.iter().enumerate().filter(|(_, term)| {
                    let a = term.span;
                    a.source == source && a.start <= h.range.start && a.end >= h.range.end
                });
                let (i, t) = ids.next().ok_or(Refusal::Source)?;
                let raw = get(t.span)?;
                if ids.next().is_some()
                    || h.percent
                    || !(h.n == N::int(out[i] as i64)
                        || (raw == "half-hour" && h.n == N::new(1, 2).ok_or(Refusal::Proof)?))
                {
                    return Err(Refusal::Source);
                }
            }
        }
        Ok(out)
    }

    pub(super) fn evaluate(
        &self,
        model: &Model,
        q: &str,
        p: &str,
        budget: usize,
        proof: &mut Proof,
    ) -> Result<u64> {
        use Kind::*;
        use Operator::{Add, Div, Mul, Sub};
        let v = self.values(model, q, p)?;
        let mut tape = native::Tape::default();
        let ids = v
            .iter()
            .enumerate()
            // Normalize the arithmetic only after checking the original units.
            // Ratios and numbers of cycles do not carry the stock dimension.
            .map(|(i, &n)| {
                let scalar = match self.kind {
                    RatioSplit => i == 1,
                    Drift | PeriodicGap | UnitGap => i == 2,
                    Repetition => i != 0,
                    Capacity => i == 0,
                    DifferenceSplit | EqualShare => false,
                };
                tape.number(i, n, scalar, "numerator")
            })
            .collect::<Vec<_>>();
        let at = |i: usize| ids[i];
        let literal = |t: &mut native::Tape, n: usize, role| t.number(0, n as u64, true, role);
        let root = match self.kind {
            DifferenceSplit | RatioSplit => {
                let first = self.target == self.participants[0];
                let (top, bottom) = if self.kind == DifferenceSplit {
                    let two = literal(&mut tape, 2, "participants");
                    (tape.pair(Sub, at(0), at(1)), two)
                } else {
                    if v[1] == 0 {
                        return Err(Refusal::Domain);
                    }
                    let one = literal(&mut tape, 1, "unit_coefficient");
                    (at(0), tape.pair(Add, at(1), one))
                };
                let small = tape.pair(Div, top, bottom);
                if first {
                    tape.pair(Sub, at(0), small)
                } else {
                    small
                }
            }
            EqualShare => {
                let sum = ids
                    .iter()
                    .copied()
                    .reduce(|a, b| tape.pair(Add, a, b))
                    .ok_or(Refusal::Missing)?;
                let n = literal(&mut tape, self.participants.len(), "participants");
                tape.pair(Div, sum, n)
            }
            PeriodicGap | UnitGap => {
                let (a, b) = if self.kind == PeriodicGap && v[1] > v[0] {
                    (1, 0)
                } else {
                    (0, 1)
                };
                let gap = tape.pair(Sub, at(a), at(b));
                tape.pair(Mul, gap, at(2))
            }
            Capacity => {
                let total = tape.pair(Mul, at(0), at(1));
                tape.pair(Div, total, at(2))
            }
            Drift => {
                let delta = tape.pair(Mul, at(1), at(2));
                tape.pair(
                    if self.terms[1].role == "decrease" {
                        Sub
                    } else {
                        Add
                    },
                    at(0),
                    delta,
                )
            }
            Repetition => {
                let (a, b) = self.factors()?;
                let mut whole = at(2);

                if a != 1 {
                    let n = tape.number(2, a, true, "time_factor");
                    whole = tape.pair(Mul, whole, n);
                }
                let mut period = at(1);
                if b != 1 {
                    let n = tape.number(1, b, true, "time_factor");
                    period = tape.pair(Mul, period, n)
                }
                let mut cycles = tape.pair(Div, whole, period);
                if self.terms.last().is_some_and(|t| t.role == "sessions") {
                    cycles = tape.pair(Mul, cycles, at(ids.len() - 1))
                }
                let load = if ids.len() >= 4 && self.terms[3].role == "size" {
                    tape.pair(Mul, at(0), at(3))
                } else {
                    at(0)
                };
                tape.pair(Mul, load, cycles)
            }
        };
        let expected = self.witness(&v)?;
        let result = native::run(tape, root, budget, proof)?;
        if result != expected {
            return Err(Refusal::Proof);
        }
        Ok(result)
    }
    fn factors(&self) -> Result<(u64, u64)> {
        let time = |i: usize| {
            Unit::from(&self.terms[i].unit)
                .filter(|u| matches!(u.kind, "time" | "calendar"))
                .ok_or(Refusal::Dimension)
        };
        let (from, to) = (time(2)?, time(1)?);
        let conv = |a: Unit, b: Unit| {
            a.convert(N::ONE, b)
                .filter(|z| z.whole())
                .and_then(|z| z.render().parse::<u64>().ok())
        };
        if let Some(n) = conv(from, to) {
            Ok((n, 1))
        } else if let Some(n) = conv(to, from) {
            Ok((1, n))
        } else {
            Err(Refusal::Dimension)
        }
    }
    fn witness(&self, values: &[u64]) -> Result<u64> {
        use Kind::*;
        let v = values.iter().map(|&x| u128::from(x)).collect::<Vec<_>>();
        let div = |x: u128, y: u128| {
            if y != 0 && x % y == 0 {
                Ok(x / y)
            } else {
                Err(Refusal::Domain)
            }
        };
        if let Some(session) = self.terms.last().filter(|t| t.role == "sessions") {
            let outer = Unit::from(&session.unit).ok_or(Refusal::Dimension)?;
            let inner = Unit::from(&self.terms[2].unit).ok_or(Refusal::Dimension)?;
            let maximum = outer
                .convert(N::ONE, inner)
                .filter(|n| n.whole())
                .and_then(|n| n.render().parse::<u128>().ok())
                .ok_or(Refusal::Dimension)?;
            if v[2] == 0 || v[2] > maximum {
                return Err(Refusal::Domain);
            }
        }
        let n = match self.kind {
            DifferenceSplit | RatioSplit => {
                let (t, d) = (v[0], v[1]);
                let first = if self.kind == DifferenceSplit {
                    if d > t {
                        return Err(Refusal::Domain);
                    }
                    div(t + d, 2)?
                } else {
                    div(t * d, 1 + d)?
                };
                let second = t - first;
                if first + second != t
                    || match self.kind {
                        DifferenceSplit => first != second + d,
                        _ => first != second * d,
                    }
                {
                    return Err(Refusal::Proof);
                }
                if self.participants[0] == self.target {
                    first
                } else {
                    second
                }
            }
            EqualShare => div(v.iter().sum(), self.participants.len() as u128)?,
            UnitGap | PeriodicGap => {
                if self.kind == PeriodicGap && !(1..=7).contains(&v[2]) {
                    return Err(Refusal::Domain);
                }
                let a = v[0] * v[2];
                let b = v[1] * v[2];
                if self.kind == UnitGap && v[1] > v[0] {
                    return Err(Refusal::Domain);
                }
                a.abs_diff(b)
            }
            Capacity => div(v[0] * v[1], v[2])?,
            Drift => {
                let delta = v[1] * v[2];
                if self.terms[1].role == "decrease" {
                    v[0].checked_sub(delta).ok_or(Refusal::Domain)?
                } else {
                    v[0] + delta
                }
            }
            Repetition => {
                let (a, b) = self.factors()?;
                let cycles = div(v[2] * u128::from(a), v[1] * u128::from(b))?
                    * if self.terms.last().is_some_and(|t| t.role == "sessions") {
                        v[v.len() - 1]
                    } else {
                        1
                    };
                let amount = if self.terms.get(3).is_some_and(|t| t.role == "size") {
                    v[3]
                } else {
                    1
                };
                (cycles * v[0]).checked_mul(amount).ok_or(Refusal::Domain)?
            }
        };
        if n > 1_000_000_000_000 {
            return Err(Refusal::Domain);
        }
        Ok(n as u64)
    }
}
