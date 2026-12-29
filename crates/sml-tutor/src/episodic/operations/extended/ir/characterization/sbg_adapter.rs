//! Source-linked retrieval sketch audit, not a semantic parser or a proof.
//! A document-local dictionary never confuses equal text at distinct spans.
//! Unresolved frames stay in the caller's exact ledger; sketches cannot prune it.
use super::super::Span;
use super::relation_frames::{Direction, Frame, Kind};
use serde::Serialize;
use sml_core::semantic::{
    astra_sbg::geometry::{Context, Frame as GeometryFrame, Frames, Layout, SbgSketch, Schema},
    SemanticBitField as Bits, SemanticRoleSet as Roles,
};
use sml_core::tutor::hash::Digest;

const WIDTH: usize = 128;
const CAPACITY: usize = WIDTH / 3;
const MAX_FRAMES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Symbol {
    Participant {
        occurrence: Span,
    },
    Action {
        predicate: Span,
        quantity: Span,
        item: Span,
        connector: Option<Span>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Exact {
    source: Symbol,
    action: Symbol,
    destination: Symbol,
}

#[derive(Debug, Serialize)]
pub struct Audit {
    pub question_sha256: String,
    pub passage_sha256: String,
    pub frame_candidates: usize,
    pub complete_transfers: usize,
    pub unsupported: usize,
    pub budget_exhausted: bool,
    pub source_frame_budget_exhausted: bool,
    pub distinct_exact_pairs: u64,
    pub dictionary_capacity: usize,
    pub dictionary_size: usize,
    pub dictionary_overflow: bool,
    pub dictionary_sha256: Option<String>,
    pub layouts: Vec<LayoutAudit>,
    pub admissible: bool,
}

#[derive(Debug, Serialize)]
pub struct LayoutAudit {
    pub layout: &'static str,
    pub projected: usize,
    pub rejected: usize,
    pub distinct_exact_pairs: u64,
    pub sketch_collisions: u64,
    pub compared_pairs: u64,
    pub sketch_storage_bytes: usize,
}

fn exact(f: &Frame, q: &str, p: &str) -> Option<Exact> {
    if f.kind != Kind::Transfer || f.unresolved_roles {
        return None;
    }
    let (a, b) = (f.actor?, f.peer?);
    if a == b {
        return None;
    }
    let (source, destination) = match f.direction {
        Direction::ActorToPeer => (a, b),
        Direction::PeerToActor => (b, a),
        Direction::Unordered => return None,
    };
    let predicate = f.predicate?;
    let item = f.item?;
    for s in [
        Some(a),
        Some(b),
        Some(predicate),
        Some(f.quantity),
        Some(item),
        f.connector,
    ]
    .into_iter()
    .flatten()
    {
        s.text(q, p).ok()?;
    }
    Some(Exact {
        source: Symbol::Participant { occurrence: source },
        action: Symbol::Action {
            predicate,
            quantity: f.quantity,
            item,
            connector: f.connector,
        },
        destination: Symbol::Participant {
            occurrence: destination,
        },
    })
}

fn bit(i: usize) -> Option<Bits<WIDTH>> {
    Bits::from_set_indices(&[i]).ok()
}

fn run_layout(
    layout: Layout,
    name: &'static str,
    exacts: &[(usize, Exact)],
    dictionary: &[Symbol],
) -> LayoutAudit {
    let mut report = LayoutAudit {
        layout: name,
        projected: 0,
        rejected: exacts.len(),
        distinct_exact_pairs: 0,
        sketch_collisions: 0,
        compared_pairs: 0,
        sketch_storage_bytes: 0,
    };
    let Some(roles) = bit(64)
        .zip(bit(65))
        .zip(bit(66).zip(bit(67)))
        .and_then(|((s, a), (o, n))| Roles::new(s, a, o, n).ok())
    else {
        return report;
    };
    let schema = Schema {
        revision: 1,
        role_set: 7,
        layout,
        frames: Frames {
            v: GeometryFrame::Value(1),
            m: GeometryFrame::Value(1),
            a: GeometryFrame::Context(2),
            r: GeometryFrame::Router(3),
        },
    };
    // These sketches are private to this function and this exact dictionary.
    // Time=0 means unknown; no negative scope or affirmation is inferred.
    let mut projected: Vec<(Exact, SbgSketch<WIDTH>)> = Vec::new();
    for &(index, triple) in exacts {
        let encode = |symbol| dictionary.iter().position(|s| *s == symbol).and_then(bit);
        let Some((s, (a, o))) =
            encode(triple.source).zip(encode(triple.action).zip(encode(triple.destination)))
        else {
            continue;
        };
        let Ok(sketch) = SbgSketch::project(
            schema,
            Context {
                source: index as u64 + 1,
                time: 0,
                negated_scope: None,
            },
            &roles,
            [&s, &a, &o],
        ) else {
            continue;
        };
        report.sketch_storage_bytes += sketch.storage_bytes();
        for (prior, previous) in &projected {
            report.compared_pairs += 1;
            if *prior != triple {
                report.distinct_exact_pairs += 1;
                // Do not count source, time or metadata as rescuing a collision.
                if sketch.content() == previous.content()
                    && sketch.relation() == previous.relation()
                {
                    report.sketch_collisions += 1;
                }
            }
        }
        projected.push((triple, sketch));
    }
    report.projected = projected.len();
    report.rejected = exacts.len() - projected.len();
    report
}

pub(super) fn audit(q: &str, p: &str, frames: &[Frame], upstream_incomplete: bool) -> Audit {
    let mut report = Audit {
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        frame_candidates: frames.len(),
        complete_transfers: 0,
        unsupported: 0,
        budget_exhausted: frames.len() > MAX_FRAMES,
        source_frame_budget_exhausted: upstream_incomplete,
        distinct_exact_pairs: 0,
        dictionary_capacity: CAPACITY,
        dictionary_size: 0,
        dictionary_overflow: false,
        dictionary_sha256: None,
        layouts: Vec::new(),
        admissible: false,
    };
    if report.budget_exhausted {
        return report;
    }
    let exacts: Vec<_> = frames
        .iter()
        .enumerate()
        .filter_map(|(i, f)| exact(f, q, p).map(|key| (i, key)))
        .collect();
    report.complete_transfers = exacts.len();
    report.unsupported = frames.len() - exacts.len();
    report.distinct_exact_pairs = exacts
        .iter()
        .enumerate()
        .map(|(i, (_, e))| exacts[..i].iter().filter(|(_, other)| other != e).count() as u64)
        .sum();
    let mut dictionary = Vec::new();
    for (_, e) in &exacts {
        for s in [e.source, e.action, e.destination] {
            if !dictionary.contains(&s) {
                dictionary.push(s);
            }
        }
    }
    report.dictionary_size = dictionary.len();
    report.dictionary_overflow = dictionary.len() > CAPACITY;
    // All layouts have the same support. Reject the whole sketch audit when
    // the fixed coordinate budget cannot contain the complete dictionary.
    if report.dictionary_overflow {
        return report;
    }
    report.dictionary_sha256 = serde_json::to_vec(&dictionary)
        .ok()
        .map(|b| Digest::of(&b).to_hex());
    for (layout, name) in [
        (Layout::MajorityB16, "majority_b16"),
        (Layout::XorV1, "xor_v1"),
        (Layout::SlotsV1, "slots_v1"),
    ] {
        report
            .layouts
            .push(run_layout(layout, name, &exacts, &dictionary));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::super::super::Source;
    use super::*;

    fn at(p: &str, word: &str, from: usize) -> Span {
        let start = p[from..].find(word).unwrap() + from;
        Span {
            source: Source::Passage,
            start,
            end: start + word.len(),
        }
    }
    fn transfer(p: &str, from: usize, direction: Direction) -> Frame {
        Frame {
            observation: from,
            kind: Kind::Transfer,
            direction,
            lexical_preference: true,
            quantity: at(p, "3", from),
            predicate: Some(at(p, "gave", from)),
            actor: Some(at(p, "Ada", from)),
            peer: Some(at(p, "Bea", from)),
            item: Some(at(p, "rings", from)),
            connector: Some(at(p, "to", from)),
            unresolved_roles: false,
            semantic_verified: false,
        }
    }

    #[test]
    fn exact_roles_and_occurrences_survive_audit() {
        let p = "Ada gave 3 rings to Bea. Ada gave 3 rings to Bea.";
        let a = transfer(p, 0, Direction::ActorToPeer);
        let b = transfer(p, 0, Direction::PeerToActor);
        let c = transfer(p, 25, Direction::ActorToPeer);
        let report = audit("How many rings?", p, &[a, b, c], false);
        assert!(!report.admissible);
        assert_eq!(report.dictionary_size, 6);
        assert_eq!(report.complete_transfers, 3);
        assert_eq!(report.layouts.len(), 3);
        for layout in &report.layouts {
            assert_eq!(layout.projected, 3);
            assert_eq!(layout.distinct_exact_pairs, 3);
            assert_eq!(layout.compared_pairs, 3);
        }
        assert_eq!(report.layouts[2].sketch_collisions, 0);
    }

    #[test]
    fn overflow_and_unresolved_are_never_silent_truncation() {
        let p = "Ada gave 3 rings to Bea. ".repeat(20);
        let mut frames: Vec<_> = (0..20)
            .map(|i| transfer(&p, i * 25, Direction::ActorToPeer))
            .collect();
        frames[0].unresolved_roles = true;
        let result = audit("How many rings?", &p, &frames, true);
        assert_eq!(result.frame_candidates, 20);
        assert!(result.source_frame_budget_exhausted);
        assert_eq!(result.complete_transfers, 19);
        assert_eq!(result.unsupported, 1);
        assert!(result.dictionary_overflow);
        assert!(result.layouts.is_empty());
        assert!(!result.admissible);
    }

    #[test]
    fn invalid_source_and_document_identity() {
        let p = "Ada gave 3 rings to Bea.";
        let mut wrong = transfer(p, 0, Direction::ActorToPeer);
        wrong.quantity.end = p.len() + 1;
        let r = audit("How many rings?", p, &[wrong], false);
        assert_eq!(r.unsupported, 1);
        assert_eq!(r.complete_transfers, 0);
        let s = audit(
            "How many rings?",
            p,
            &[transfer(p, 0, Direction::ActorToPeer)],
            false,
        );
        let t = audit(
            "How many rings?",
            &format!("{p} "),
            &[transfer(p, 0, Direction::ActorToPeer)],
            false,
        );
        assert_ne!(s.passage_sha256, t.passage_sha256);
        assert_eq!(s.dictionary_sha256, t.dictionary_sha256);
        // Same coordinates are not same document. No exported sketch API.
        assert!(!s.admissible && !t.admissible);
    }
}
