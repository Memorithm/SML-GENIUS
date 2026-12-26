//! Connects the typed local lookup broker to bounded native NLI deliberation.
//! External caller pins source roster, task scope and permits. A retrieved
//! passage is only evidence data, never a new capability or a new tool call.
use super::{
    agentic_tools::{Broker, Permit, Proposal, Request, Scope, Value},
    evidence_deliberation::{Deliberator, Limits, Receipt, Span},
    hash::Digest,
};

pub struct Lookup<'a> {
    pub proposal: Proposal,
    pub permit: &'a Permit,
    pub family: Digest,
    pub start: usize,
    pub end: usize,
}

/// The exact expected evidence pin is supplied independently, not computed
/// from the retrieved text to approve itself. A caller may use a CCOS adapter
/// to prepare the immutable typed snapshot, but this function has no CCOS
/// deployment or host access and cannot fetch new documents.
pub fn consult_and_screen(
    broker: &mut Broker,
    deliberator: &Deliberator<'_>,
    scope: Scope,
    expected_roster: Digest,
    claim: &str,
    lookups: &[Lookup<'_>],
    limits: Limits,
) -> Result<Receipt, &'static str> {
    if scope.checkpoint != deliberator.checkpoint()
        || scope.task == Digest::ZERO
        || scope.protocol == Digest::ZERO
        || expected_roster == Digest::ZERO
        || claim.trim().is_empty()
        || claim.len() > 8192
        || !(1..=64).contains(&limits.max_steps)
        || !(1..=2 * 1024 * 1024).contains(&limits.max_document_bytes)
        || !(1..=limits.max_steps).contains(&limits.min_families)
        || lookups.len() > limits.max_steps
    {
        return Err("unbound or exceeded consultation scope");
    }
    let mut budget = 0usize;
    for l in lookups {
        let Request::Lookup {
            document,
            max_bytes,
            ..
        } = l.proposal.request
        else {
            return Err("expected typed lookup");
        };
        if l.proposal.scope != scope
            || l.permit.exact_proposal != l.proposal.id()
            || document == Digest::ZERO
            || l.family == Digest::ZERO
            || l.start >= l.end
            || l.end > max_bytes
        {
            return Err("unadmitted evidence lookup");
        }
        budget = budget.checked_add(max_bytes).ok_or("consultation budget")?;
    }
    if budget > limits.max_document_bytes {
        return Err("consultation budget");
    }
    let mut retrieved = Vec::with_capacity(lookups.len());
    for lookup in lookups {
        let receipt = broker
            .execute(lookup.proposal, lookup.permit)
            .map_err(|_| "tool refused")?;
        if receipt.proposal != lookup.proposal.id() {
            return Err("unmatched tool receipt");
        }
        let Value::UntrustedText(text) = receipt.value else {
            return Err("unavailable evidence");
        };
        let Request::Lookup { document, .. } = lookup.proposal.request else {
            unreachable!("validated lookup")
        };
        retrieved.push((document, text));
    }
    let spans: Vec<_> = lookups
        .iter()
        .zip(&retrieved)
        .map(|(l, (source, text))| Span {
            source: *source,
            family: l.family,
            document: text,
            start: l.start,
            end: l.end,
        })
        .collect();
    deliberator.evaluate(expected_roster, claim, &spans, limits)
}

#[cfg(test)]
mod tests {
    use super::super::{
        agentic_tools::Snapshot,
        evidence_deliberation::{roster_pin, Outcome},
    };
    use super::*;
    use crate::posit::nli::Encoding;
    use std::collections::BTreeMap;

    #[test]
    fn exact_document_alias_lookup_cannot_split_its_family_even_with_legacy_pin() {
        use super::super::hash::Canonical;
        let claim = "The panel opens.";
        let text = "The panel opens. The door closes.";
        let first = Digest::of(b"first alias");
        let second = Digest::of(b"second alias");
        let fa = Digest::of(b"first family");
        let fb = Digest::of(b"second family");
        let bytes = [1u8; 16]; // Neutral reference only; failure precedes prediction.
        let checkpoint = Digest::of(&bytes);
        let d = Deliberator::open(&bytes, checkpoint).unwrap();
        let scope = Scope {
            task: Digest::of(b"task"),
            checkpoint,
            protocol: Digest::of(b"protocol"),
        };
        let docs = BTreeMap::from([(first, text.to_owned()), (second, text.to_owned())]);
        let snapshot_pin = Snapshot::pin(&docs).unwrap();
        let snapshot = Snapshot::load(docs, snapshot_pin).unwrap();
        let mut broker = Broker::new(scope, false, Some(snapshot), 2, text.len() * 2).unwrap();
        let proposal = |sequence, document| Proposal {
            scope,
            sequence,
            request: Request::Lookup {
                snapshot: snapshot_pin,
                document,
                max_bytes: text.len(),
            },
        };
        let p0 = proposal(0, first);
        let p1 = proposal(1, second);
        let a0 = Permit {
            exact_proposal: p0.id(),
        };
        let a1 = Permit {
            exact_proposal: p1.id(),
        };
        let limits = Limits {
            max_steps: 2,
            max_document_bytes: text.len() * 2,
            min_families: 2,
        };
        let end0 = "The panel opens.".len();
        let lookups = [
            Lookup {
                proposal: p0,
                permit: &a0,
                family: fa,
                start: 0,
                end: end0,
            },
            Lookup {
                proposal: p1,
                permit: &a1,
                family: fb,
                start: end0 + 1,
                end: text.len(),
            },
        ];
        // Exact old v1 encoding, which accepted this inconsistent alias
        // roster. This pin must not authorize it on the corrected checker.
        let mut old = Canonical::new("SML_NLI_EVIDENCE_ROSTER_V1");
        old.str(claim)
            .u64(2)
            .u64((text.len() * 2) as u64)
            .u64(2)
            .u64(2);
        let doc = Digest::of(text.as_bytes());
        old.digest(&first)
            .digest(&fa)
            .digest(&doc)
            .u64(0)
            .u64(end0 as u64);
        old.digest(&second)
            .digest(&fb)
            .digest(&doc)
            .u64((end0 + 1) as u64)
            .u64(text.len() as u64);
        assert!(matches!(
            consult_and_screen(
                &mut broker,
                &d,
                scope,
                old.finish(),
                claim,
                &lookups,
                limits
            ),
            Err("invalid, duplicate, or inconsistent evidence provenance")
        ));
    }

    #[test]
    fn exact_lookup_receipts_feed_actual_native_evidence_screen() {
        let claim = "The crane lifts the crate.";
        let a = claim;
        let b = "Galaxies evaporate.";
        // Deliberately encode conflicting votes in a synthetic reference;
        // the test checks tool identity and abstention, NOT NLI accuracy.
        let mut bytes = [1u8; 16];
        let pos = Encoding::from_text(a, claim).unwrap().overlap();
        let neg = Encoding::from_text(b, claim).unwrap().overlap();
        assert_ne!(pos, neg);
        bytes[pos] = 0;
        bytes[neg] = 2;
        let model_pin = Digest::of(&bytes);
        let model = Deliberator::open(&bytes, model_pin).unwrap();
        let doc_a = Digest::of(b"doc a");
        let doc_b = Digest::of(b"doc b");
        let fam_a = Digest::of(b"family a");
        let fam_b = Digest::of(b"family b");
        let scope = Scope {
            task: Digest::of(b"bounded query"),
            checkpoint: model_pin,
            protocol: Digest::of(b"reviewed native evidence protocol"),
        };
        let docs = BTreeMap::from([(doc_a, a.to_string()), (doc_b, b.to_string())]);
        let snapshot_pin = Snapshot::pin(&docs).unwrap();
        let snapshot = Snapshot::load(docs, snapshot_pin).unwrap();
        let mut broker = Broker::new(scope, false, Some(snapshot), 2, a.len() + b.len()).unwrap();
        let p0 = Proposal {
            scope,
            sequence: 0,
            request: Request::Lookup {
                snapshot: snapshot_pin,
                document: doc_a,
                max_bytes: a.len(),
            },
        };
        let p1 = Proposal {
            scope,
            sequence: 1,
            request: Request::Lookup {
                snapshot: snapshot_pin,
                document: doc_b,
                max_bytes: b.len(),
            },
        };
        let permit0 = Permit {
            exact_proposal: p0.id(),
        };
        let permit1 = Permit {
            exact_proposal: p1.id(),
        };
        let limits = Limits {
            max_steps: 2,
            max_document_bytes: 4096,
            min_families: 1,
        };
        let spans = [
            Span {
                source: doc_a,
                family: fam_a,
                document: a,
                start: 0,
                end: a.len(),
            },
            Span {
                source: doc_b,
                family: fam_b,
                document: b,
                start: 0,
                end: b.len(),
            },
        ];
        let pin = roster_pin(claim, &spans, limits).unwrap();
        let requests = [
            Lookup {
                proposal: p0,
                permit: &permit0,
                family: fam_a,
                start: 0,
                end: a.len(),
            },
            Lookup {
                proposal: p1,
                permit: &permit1,
                family: fam_b,
                start: 0,
                end: b.len(),
            },
        ];
        assert!(consult_and_screen(
            &mut broker,
            &model,
            scope,
            pin,
            claim,
            &requests,
            Limits {
                max_steps: 1,
                ..limits
            }
        )
        .is_err());
        let stale = Scope {
            checkpoint: Digest::of(b"other"),
            ..scope
        };
        assert!(
            consult_and_screen(&mut broker, &model, stale, pin, claim, &requests, limits).is_err()
        );
        let result =
            consult_and_screen(&mut broker, &model, scope, pin, claim, &requests, limits).unwrap();
        assert_eq!(result.outcome, Outcome::AbstainConflicting);
        assert_eq!(result.steps.len(), 2);
        assert_eq!(result.steps[0].source, doc_a);
        assert_eq!(result.steps[1].source, doc_b);
        assert!(
            consult_and_screen(&mut broker, &model, scope, pin, claim, &requests, limits).is_err()
        );
    }
}
