//! Bounded lazy source-goal join. Missing slots are explicit unknowns,
//! never inferred absences. No joined tuple is an admissible answer.
use super::learned_span::SpanProposal;
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

const MAX_EXPANSIONS: usize = 512;
const CAP: usize = 12;
type Span = [usize; 2];
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Frame {
    pub slots: [Vec<Span>; 4],
    pub prefix: Option<Span>,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct JoinReceipt {
    pub source_sha256: String,
    pub baseline: Vec<Frame>,
    pub typed: Vec<Frame>,
    pub expansions: usize,
    pub budget_exhausted: bool,
    pub typed_rejections: usize,
    pub admissible: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Choice {
    cost: usize,
    spans: Vec<Span>,
}
fn overlaps(a: Span, b: Span) -> bool {
    a[0] < b[1] && b[0] < a[1]
}
fn choices(s: &str, proposals: &[SpanProposal], field: usize) -> Vec<Choice> {
    let mut ranked = vec![];
    let mut seen = BTreeSet::new();
    for x in proposals.iter().filter(|x| x.field == field) {
        let sp = [x.span.start, x.span.end];
        if x.admissible || sp[0] >= sp[1] || s.get(sp[0]..sp[1]).is_none() || !seen.insert(sp) {
            continue;
        }
        ranked.push(sp);
        if ranked.len() == CAP {
            break;
        }
    }
    let mut out = vec![Choice {
        cost: 4,
        spans: vec![],
    }];
    for (i, &a) in ranked.iter().enumerate() {
        out.push(Choice {
            cost: i + 1,
            spans: vec![a],
        });
        for (j, &b) in ranked.iter().enumerate().skip(i + 1) {
            if overlaps(a, b) {
                continue;
            }
            let mut p = vec![a, b];
            p.sort_unstable();
            out.push(Choice {
                cost: i + j + 3,
                spans: p,
            });
        }
    }
    out.sort();
    out
}
fn query_marker(s: &str) -> Option<Span> {
    // Source boundary proposal only; retain all prefix text regardless.
    let mut start = None;
    let mut found = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if c.is_alphabetic() {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(a) = start.take() {
            let w = s[a..i].to_lowercase();
            if matches!(
                w.as_str(),
                "how"
                    | "what"
                    | "which"
                    | "calculate"
                    | "find"
                    | "determine"
                    | "combien"
                    | "quel"
                    | "quelle"
            ) {
                found = Some([a, i]);
            }
        }
    }
    found
}
fn compatible(f: &Frame, marker: Option<Span>) -> bool {
    if let Some(m) = marker {
        if f.slots[0].len() != 1 || f.slots[0][0][0] > m[0] || f.slots[0][0][1] < m[1] {
            return false;
        }
    } else if !f.slots[0].is_empty() {
        return false;
    }
    let prefix = f.slots[0].first().map(|x| x[0]).unwrap_or(0);
    for a in 0..4 {
        for &x in &f.slots[a] {
            if a > 0 && x[0] < prefix {
                return false;
            }
            for (b, other) in f.slots.iter().enumerate().skip(a + 1) {
                // One source mention may play both item and referent roles.
                if other
                    .iter()
                    .any(|&y| overlaps(x, y) && !(a == 1 && b == 2 && x == y))
                {
                    return false;
                }
            }
        }
    }
    true
}
pub fn join(s: &str, proposals: &[SpanProposal]) -> JoinReceipt {
    let mut r = JoinReceipt {
        source_sha256: Digest::of(s.as_bytes()).to_hex(),
        baseline: vec![],
        typed: vec![],
        expansions: 0,
        budget_exhausted: false,
        typed_rejections: 0,
        admissible: false,
    };
    if s.len() > 16384 || proposals.len() > 48 {
        r.budget_exhausted = true;
        return r;
    }
    let sets: [Vec<Choice>; 4] = std::array::from_fn(|i| choices(s, proposals, i));
    let score = |ix: [usize; 4]| (0..4).map(|j| sets[j][ix[j]].cost).sum::<usize>();
    let marker = query_marker(s);
    let mut work = BinaryHeap::new();
    let mut seen = BTreeSet::new();
    work.push(Reverse((score([0; 4]), [0; 4])));
    seen.insert([0; 4]);
    while r.expansions < MAX_EXPANSIONS {
        let Some(Reverse((_, ix))) = work.pop() else {
            break;
        };
        r.expansions += 1;
        let slots = std::array::from_fn(|j| sets[j][ix[j]].spans.clone());
        let prefix = slots[0]
            .first()
            .map(|x| x[0])
            .or_else(|| marker.map(|x| x[0]))
            .filter(|&i| i > 0)
            .map(|i| [0, i]);
        let frame = Frame {
            slots,
            prefix,
            admissible: false,
        };
        if r.baseline.len() < CAP {
            r.baseline.push(frame.clone());
        }
        if compatible(&frame, marker) {
            if r.typed.len() < CAP {
                r.typed.push(frame);
            }
        } else {
            r.typed_rejections += 1;
        }
        for j in 0..4 {
            let mut next = ix;
            next[j] += 1;
            if next[j] < sets[j].len() && seen.insert(next) {
                work.push(Reverse((score(next), next)));
            }
        }
    }
    r.budget_exhausted = !work.is_empty();
    r
}
#[cfg(test)]
mod tests {
    use super::super::learned_span::ByteSpan;
    use super::*;
    fn proposal(field: usize, a: usize, b: usize) -> SpanProposal {
        SpanProposal {
            field,
            span: ByteSpan { start: a, end: b },
            score: 0,
            admissible: false,
        }
    }
    #[test]
    fn prefix_and_roles_are_preserved() {
        let q = "If Ada has 6 washers, how many washers does Bea have?";
        let at = q.find("how many").unwrap();
        let item = q[at..].find("washers").unwrap() + at;
        let owner = q.find("Bea").unwrap();
        let action = q.rfind("have").unwrap();
        let p = [
            proposal(0, at, at + 8),
            proposal(1, item, item + 7),
            proposal(2, owner, owner + 3),
            proposal(3, action, action + 4),
            proposal(2, 3, 6),
        ];
        let r = join(q, &p);
        assert!(r.expansions <= MAX_EXPANSIONS);
        assert!(r.typed.iter().any(|x| x.slots
            == [
                vec![[at, at + 8]],
                vec![[item, item + 7]],
                vec![[owner, owner + 3]],
                vec![[action, action + 4]]
            ]
            && x.prefix == Some([0, at])));
        assert!(r
            .typed
            .iter()
            .all(|f| !f.admissible && f.slots[2].iter().all(|x| x[0] >= at)));
    }
}
