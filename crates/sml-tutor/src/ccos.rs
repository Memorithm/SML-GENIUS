//! Read-only CCOS Enterprise projection for the CPU research reader.
//! Only the reviewed, public A9 graph is admitted by this profile. A model
//! digest, session, user utterance or retrieved document cannot grant access.
use ccos_enterprise_qpages::{
    causal as c, connections as k, policy::VariantPolicy, temporal as t, AdvancedQPageVariant as V,
    QPageRegistry,
};
use sml_core::tutor::{g25::UNITS, hash::Digest};
use std::collections::{BTreeMap, BTreeSet};

mod a10_delta;
pub mod chronology;
pub mod facets;
pub mod image;
pub mod lesson;
pub mod scalar;
type Result<T> = std::result::Result<T, &'static str>;
const GRAPH: &str = "27f1e6c6980baa2ed7162b71096e22547ff327e3b84dc4df2a617bdc88475cbf";
pub const MAX_PAGES: usize = 100_000;
pub const BUDGET: usize = 1024;

pub struct Memory {
    registry: QPageRegistry,
    policy: VariantPolicy,
    scope: k::Scope,
    links: k::ConnectionIndex,
    grants: BTreeSet<k::ProofPin>,
    address: BTreeMap<String, u32>,
    // Only offsets and metadata are retained for dormant edge bodies.
    offset: Vec<(usize, usize)>,
}

fn profile() -> (QPageRegistry, VariantPolicy) {
    let mut registry = QPageRegistry::default();
    let mut policy = VariantPolicy::default();
    for variant in [V::Hierarchical, V::CausalChain, V::TemporalWindowed] {
        registry.activate(variant);
        policy.permit(variant);
    }
    (registry, policy)
}

fn scope(checkpoint: Digest, graph: Digest) -> k::Scope {
    k::Scope {
        tenant: Digest::of(b"SML-public-research-v1").0,
        checkpoint: checkpoint.0,
        projection: graph.0,
        provider_image: graph.0,
        provider_generation: 1,
        expert_count: UNITS,
    }
}

struct Projection {
    address: BTreeMap<String, u32>,
    offset: Vec<(usize, usize)>,
    snapshot: k::Snapshot,
}

// The address space is G25. Lexical routing slots are not certified
// coefficients or a claim that the corresponding experts have been trained.
fn project(graph: &[u8], checkpoint: Digest) -> Result<Projection> {
    let identity = Digest::of(graph);
    if identity.to_hex() != GRAPH {
        return Err("unreviewed A9 projection");
    }
    let raw = std::str::from_utf8(graph).map_err(|_| "graph encoding")?;
    let mut address = BTreeMap::new();
    let mut offset = vec![];
    let mut versions = vec![];
    let mut seen = BTreeSet::new();
    let mut pos = 0;
    for line in raw.split_inclusive('\n') {
        let row: Vec<_> = line.trim_end().split('\t').collect();
        let [a, b, _] = row.as_slice() else {
            return Err("graph columns");
        };
        let mut slot = |word: &str| {
            let next = address.len() as u32;
            *address.entry(word.to_owned()).or_insert(next)
        };
        let (from, to) = (slot(a), slot(b));
        if to >= UNITS || from >= UNITS {
            return Err("G25 capacity");
        }
        let hot = seen.insert(from);
        let body = Digest::of(line.as_bytes()).0;
        offset.push((pos, line.len()));
        pos += line.len();
        versions.push(k::Version {
            key: k::Key {
                id: offset.len() as u64,
                from,
                to,
                relation: k::Relation::Cooperates,
            },
            revision: 1,
            recorded_at: 1,
            valid_from: 1,
            valid_until: None,
            tier: if hot {
                k::Tier::Active
            } else {
                k::Tier::Secondary
            },
            proof: k::ProofPin {
                evidence: body,
                family: identity.0,
            },
            body_sha256: body,
            body_bytes: line.len() as u32,
            priority: if hot { 2 } else { 1 },
            approval: identity.0,
            transition: k::Transition::Initial,
        });
    }
    Ok(Projection {
        address,
        offset,
        snapshot: k::Snapshot {
            schema_version: 1,
            scope: scope(checkpoint, identity),
            epoch: versions.len() as u64,
            versions,
        },
    })
}

pub(super) fn initial(graph: &[u8], checkpoint: Digest) -> Result<Vec<u8>> {
    serde_json::to_vec(&project(graph, checkpoint)?.snapshot).map_err(|_| "snapshot encode")
}

// A language-only candidate must never rewrite graph, active/dormant tiers,
// grants, versions or evidence; only the canonical checkpoint scope changes.
fn rebound_snapshot(snapshot: &[u8], new_checkpoint: Digest) -> Result<Vec<u8>> {
    let mut existing: k::Snapshot =
        serde_json::from_slice(snapshot).map_err(|_| "CCOS snapshot")?;
    existing.scope.checkpoint = new_checkpoint.0;
    serde_json::to_vec(&existing).map_err(|_| "snapshot encode")
}

pub(super) fn rebind_language_scope(
    graph: &[u8],
    old_checkpoint: Digest,
    old_snapshot: &[u8],
    new_checkpoint: Digest,
) -> Result<Vec<u8>> {
    Memory::restore(graph, old_checkpoint, old_snapshot)?;
    let new = rebound_snapshot(old_snapshot, new_checkpoint)?;
    if new != initial(graph, new_checkpoint)? {
        return Err("non-language projection drift");
    }
    Memory::restore(graph, new_checkpoint, &new)?;
    Ok(new)
}

pub struct Expansion {
    pub term: String,
    pub from: u32,
    pub to: u32,
    pub dormant: bool,
}
impl Memory {
    pub fn restore(graph: &[u8], checkpoint: Digest, snapshot: &[u8]) -> Result<Self> {
        let Projection {
            address,
            offset,
            snapshot: expected,
        } = project(graph, checkpoint)?;
        // Compare with the canonical projection before deserializing. No
        // untrusted permission, ranking or transition can enter this profile.
        if serde_json::to_vec(&expected).map_err(|_| "snapshot encode")? != snapshot {
            return Err("projection or tier drift");
        }
        let scope = expected.scope;
        let grants = expected.versions.iter().map(|v| v.proof).collect();
        drop(expected);
        let (registry, policy) = profile();
        let snapshot = serde_json::from_slice(snapshot).map_err(|_| "CCOS snapshot")?;
        let links = k::ConnectionIndex::from_snapshot(&registry, &policy, scope, snapshot)
            .map_err(|_| "CCOS admission")?;
        Ok(Self {
            registry,
            policy,
            scope,
            links,
            grants,
            address,
            offset,
        })
    }
    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.address.len(),
            self.links.active_count(),
            self.offset.len() - self.links.active_count(),
        )
    }
    /// Explicit query-scoped wake. Never stage a permanent publication from a cue.
    pub fn expand(
        &self,
        word: &str,
        wake: bool,
        mut fetch: impl FnMut(usize, usize) -> Result<Vec<u8>>,
    ) -> Result<Vec<Expansion>> {
        let Some(&from) = self.address.get(word) else {
            return Ok(vec![]);
        };
        let query = k::Query {
            scope: self.scope,
            from,
            known_at: 1,
            valid_at: 1,
            limits: k::Limits {
                max_candidates: 8,
                max_returned: 4,
                max_body_bytes: BUDGET as u64,
            },
        };
        let authority = k::Authority {
            scope: self.scope,
            proofs: &self.grants,
        };
        let mut out = vec![];
        let plan = if wake {
            self.links
                .dormant_preview(&self.registry, &self.policy, query, &authority)
        } else {
            self.links
                .active_plan(&self.registry, &self.policy, query, &authority)
        }
        .map_err(|_| "link plan")?;
        for v in plan.links {
            if wake {
                let ticket = self
                    .links
                    .stage_wake(
                        &self.registry,
                        &self.policy,
                        query,
                        &authority,
                        v.key.id,
                        Digest::of(word.as_bytes()).0,
                    )
                    .map_err(|_| "wake denied")?;
                if ticket.version() != v {
                    return Err("stale cue");
                }
            }
            let (start, n) = self.offset[v.key.id as usize - 1];
            let bytes = fetch(start, n)?;
            if bytes.len() != n || Digest::of(&bytes).0 != v.body_sha256 {
                return Err("link body changed");
            }
            let term = std::str::from_utf8(&bytes)
                .map_err(|_| "link encoding")?
                .split('\t')
                .nth(1)
                .ok_or("link body")?;
            if self.address.get(term) != Some(&v.key.to) {
                return Err("wrong address");
            }
            out.push(Expansion {
                term: term.into(),
                from,
                to: v.key.to,
                dormant: wake,
            });
        }
        Ok(out)
    }
    pub fn timeline(&self, rows: &[t::TemporalPage], identity: Digest) -> Result<Timeline> {
        let scope = t::Scope {
            tenant_identity: self.scope.tenant,
            projection_identity: identity.0,
        };
        let index = t::TemporalIndex::build(&self.registry, &self.policy, scope, rows, MAX_PAGES)
            .map_err(|_| "timeline")?;
        Ok(Timeline { scope, index })
    }
    pub fn select(&self, timeline: &Timeline, valid: i64, known: i64) -> Result<t::TemporalResult> {
        timeline
            .index
            .select(
                &self.registry,
                &self.policy,
                timeline.scope,
                valid,
                known,
                MAX_PAGES,
            )
            .map_err(|_| "timeline selection")
    }
    /// Only admitted evidence edges between currently visible events are
    /// traversable. Hypotheses never stand in for observations.
    pub fn path(
        &self,
        events: &[c::Event],
        edges: &[c::Edge],
        source: u64,
        target: u64,
        identity: Digest,
    ) -> Result<c::ResultPaths> {
        let scope = c::Scope {
            tenant_identity: self.scope.tenant,
            projection_identity: identity.0,
        };
        let ids: BTreeSet<_> = events.iter().map(|e| e.id).collect();
        if edges
            .iter()
            .any(|e| !ids.contains(&e.evidence) || e.relation == c::Relation::Hypothetical)
        {
            return Err("inadmissible evidence");
        }
        let idx = c::CausalIndex::new(
            &self.registry,
            &self.policy,
            scope,
            events,
            edges,
            c::Limits {
                events: 4096,
                edges: 4096,
            },
        )
        .map_err(|_| "causal projection")?;
        idx.query(
            &self.registry,
            &self.policy,
            scope,
            source,
            target,
            c::Budget {
                max_hops: 4,
                max_examined_edges: 4096,
                max_states: 4096,
            },
        )
        .map_err(|_| "causal search")
    }
}
pub struct Timeline {
    scope: t::Scope,
    index: t::TemporalIndex,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tiny() -> Memory {
        let (registry, policy) = profile();
        let data = b"alpha\tbeta\t0.5\n";
        let d = Digest::of(data);
        let scope = scope(Digest::of(b"checkpoint"), d);
        let proof = k::ProofPin {
            evidence: d.0,
            family: d.0,
        };
        let version = k::Version {
            key: k::Key {
                id: 1,
                from: 0,
                to: UNITS - 1,
                relation: k::Relation::Cooperates,
            },
            revision: 1,
            recorded_at: 1,
            valid_from: 1,
            valid_until: None,
            tier: k::Tier::Secondary,
            proof,
            body_sha256: d.0,
            body_bytes: data.len() as u32,
            priority: 1,
            approval: d.0,
            transition: k::Transition::Initial,
        };
        let snapshot = k::Snapshot {
            schema_version: 1,
            scope,
            epoch: 1,
            versions: vec![version],
        };
        let links = k::ConnectionIndex::from_snapshot(&registry, &policy, scope, snapshot).unwrap();
        Memory {
            registry,
            policy,
            scope,
            links,
            grants: BTreeSet::from([proof]),
            address: BTreeMap::from([("alpha".to_owned(), 0), ("beta".to_owned(), UNITS - 1)]),
            offset: vec![(0, data.len())],
        }
    }
    #[test]
    fn rebound_snapshot_changes_only_checkpoint_scope() {
        let m = tiny();
        let snapshot = m.links.snapshot();
        let raw = serde_json::to_vec(&snapshot).unwrap();
        let next = Digest::of(b"language-only-test");
        let actual = rebound_snapshot(&raw, next).unwrap();
        let mut expected: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        expected["scope"]["checkpoint"] = serde_json::to_value(next.0).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&actual).unwrap(),
            expected
        );
        assert!(rebind_language_scope(b"unreviewed", Digest::ZERO, &raw, next).is_err());
    }

    #[test]
    fn cold_links_do_not_self_authorize_or_promote() {
        let mut m = tiny();
        assert!(m
            .expand("alpha", false, |_, _| panic!())
            .unwrap()
            .is_empty());
        assert!(m.expand("alpha", true, |_, n| Ok(vec![0; n])).is_err());
        let v = m
            .expand("alpha", true, |_, _| Ok(b"alpha\tbeta\t0.5\n".to_vec()))
            .unwrap();
        assert!(v[0].dormant);
        assert_eq!((v[0].from, v[0].to), (0, 24999));
        assert_eq!(m.links.active_count(), 0);
        m.grants.clear();
        assert!(m.expand("alpha", true, |_, _| panic!()).unwrap().is_empty());
        assert!(initial(b"unreviewed", Digest::ZERO).is_err());
    }
    #[test]
    fn sleep_restart_and_verified_wake() {
        let m = tiny();
        let (r, p, s) = (&m.registry, &m.policy, m.scope);
        let mut snap = m.links.snapshot();
        snap.versions[0].tier = k::Tier::Active;
        let active = k::ConnectionIndex::from_snapshot(r, p, s, snap).unwrap();
        let auth = k::Authority {
            scope: s,
            proofs: &m.grants,
        };
        let old = active.snapshot().versions[0];
        let sleep = k::Version {
            tier: k::Tier::Secondary,
            revision: 2,
            recorded_at: 2,
            transition: k::Transition::Slept { prior_revision: 1 },
            ..old
        };
        let next = active
            .stage_reviewed_version(r, p, &auth, 1, sleep)
            .unwrap();
        let raw = serde_json::to_vec(next.snapshot()).unwrap();
        let reopen = |scope| {
            k::ConnectionIndex::from_snapshot(r, p, scope, serde_json::from_slice(&raw).unwrap())
        };
        assert!(reopen(k::Scope {
            tenant: [9; 32],
            ..s
        })
        .is_err());
        let cold = reopen(s).unwrap();
        let q = k::Query {
            scope: s,
            from: 0,
            known_at: 2,
            valid_at: 2,
            limits: k::Limits {
                max_candidates: 1,
                max_returned: 1,
                max_body_bytes: 1024,
            },
        };
        assert_eq!(
            cold.active_plan(r, p, q, &auth).unwrap().dormant_inspected,
            0
        );
        let ticket = cold.stage_wake(r, p, q, &auth, 1, [3; 32]).unwrap();
        let commit = k::WakeCommit {
            body: k::BodyReceipt {
                sha256: old.body_sha256,
                bytes: old.body_bytes,
            },
            approval: k::WakeApproval {
                ticket,
                receipt: [4; 32],
            },
            recorded_at: 3,
            effective_at: 3,
        };
        let k::WakeOutcome::Staged(prepared) = cold
            .stage_publish_wake(r, p, &auth, ticket, commit)
            .unwrap()
        else {
            panic!()
        };
        let hot = k::ConnectionIndex::from_snapshot(r, p, s, prepared.into_snapshot()).unwrap();
        assert_eq!(hot.active_count(), 1);
        assert_eq!(cold.active_count(), 0);
        assert!(hot.active_plan(r, p, q, &auth).is_err());
    }
    #[test]
    fn objection_preserved_and_hypotheses_rejected() {
        let m = tiny();
        let events = [1, 2, 3].map(|id| c::Event {
            id,
            time: id as i64,
        });
        let e = c::Edge {
            id: 1,
            source: 1,
            target: 2,
            evidence: 1,
            cost: 1,
            relation: c::Relation::ObservedSupport,
        };
        let b = c::Edge {
            id: 2,
            source: 2,
            target: 3,
            evidence: 2,
            ..e
        };
        let d = c::Edge {
            id: 3,
            target: 3,
            relation: c::Relation::ObservedObjection,
            ..e
        };
        let select = |edges: &[c::Edge]| m.path(&events, edges, 1, 3, Digest::of(b"abc"));
        let paths = select(&[e, b, d]).unwrap();
        assert_eq!(paths.support_candidate.unwrap().edge_ids, vec![1, 2]);
        assert_eq!(paths.objection_candidate.unwrap().edge_ids, vec![3]);
        assert!(select(&[c::Edge {
            relation: c::Relation::Hypothetical,
            ..e
        }])
        .is_err());
        assert!(select(&[c::Edge { evidence: 4, ..e }]).is_err());
    }
    #[test]
    fn effective_and_knowledge_time_are_independent() {
        let m = tiny();
        let row = t::TemporalPage {
            id: 1,
            claim: 7,
            valid: t::Interval {
                from: 2,
                until: Some(10),
            },
            recorded: t::Interval {
                from: 3,
                until: Some(5),
            },
        };
        let current = t::TemporalPage {
            id: 2,
            recorded: t::Interval {
                from: 5,
                until: None,
            },
            ..row
        };
        let t = m
            .timeline(&[row, current], Digest::of(b"versions"))
            .unwrap();
        assert_eq!(m.select(&t, 2, 4).unwrap().ids, vec![1]);
        assert_eq!(m.select(&t, 2, 5).unwrap().ids, vec![2]);
        assert!(m.select(&t, 10, 5).unwrap().ids.is_empty());
        assert!(m.select(&t, 2, 2).unwrap().ids.is_empty());
    }
}
