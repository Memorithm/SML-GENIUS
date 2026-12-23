//! E8 host boundary. Only an authenticated caller may supply the catalogue,
//! current proof set, verified initial facts and semantic labels. No tools,
//! implicit grants, analogy promotion or writes to the model.
use super::{k::Scope, Digest, Memory, BUDGET};
use ccos_enterprise_qpages::memory_facets::{
    Authority, Catalog, Error, Facet, PageRef, Recall, RecallRequest, Snapshot,
};
use ccos_enterprise_runtime::Deployment;
use ccos_enterprise_tenancy::TenantId;
use std::collections::BTreeMap;

impl Memory {
    /// Keep the loaded projection and checkpoint; bind the separate, admitted
    /// provider generation to its tenant. This does not grant any permissions.
    pub fn facet_scope(&self, tenant: &TenantId, provider_image: Digest, generation: u64) -> Scope {
        Scope {
            tenant: Deployment::connection_tenant_digest(tenant),
            provider_image: provider_image.0,
            provider_generation: generation,
            ..self.scope
        }
    }
}

pub struct Layer {
    catalog: Catalog,
    scope: Scope,
}
pub struct Evidence {
    scope: Scope,
    pending: BTreeMap<(u64, u32), String>,
    pub plan: Recall,
    /// Only factual tracks can supply passages. A cross-domain candidate
    /// needs its own independent factual admission to ever reach the reader.
    pub passages: Vec<(PageRef, String)>,
    pub hypotheses: Vec<PageRef>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Plan(Error),
    Context,
    Changed,
}
impl Layer {
    pub fn open(
        deployment: &Deployment,
        tenant: &TenantId,
        scope: Scope,
        snapshot: Snapshot,
    ) -> Result<Self, Error> {
        if scope.expert_count != super::UNITS || scope.provider_generation == 0 {
            return Err(Error::ScopeMismatch);
        }
        let catalog = deployment.open_memory_facets(tenant, scope, snapshot)?;
        Ok(Self { catalog, scope })
    }
    /// Re-evaluate the live deployment and authority on each read. Load each
    /// selected body once, including hypotheses, before releasing any track.
    pub fn read(
        &self,
        deployment: &Deployment,
        tenant: &TenantId,
        authority: &Authority<'_>,
        request: RecallRequest<'_>,
        mut fetch: impl FnMut(PageRef) -> Option<String>,
    ) -> Result<Evidence, Refusal> {
        if self.scope != authority.scope {
            return Err(Refusal::Plan(Error::ScopeMismatch));
        }
        if request.limits.body_bytes > BUDGET as u64 || request.limits.pages > 16 {
            return Err(Refusal::Context);
        }
        let plan = deployment
            .plan_memory_facets(tenant, &self.catalog, authority, request)
            .map_err(Refusal::Plan)?;
        let mut bodies = BTreeMap::new();
        let mut charged = 0;
        for r in &plan.unique {
            if !authority.proofs.contains(&r.proof) {
                return Err(Refusal::Changed);
            }
            let text = fetch(*r).ok_or(Refusal::Changed)?;
            if text.len() != r.body_bytes as usize
                || Digest::of(text.as_bytes()).0 != r.body_sha256
                || text.contains(['\n', '\r', '\t', '\0'])
                || bodies.insert((r.id, r.revision), text).is_some()
            {
                return Err(Refusal::Changed);
            }
            charged += u64::from(r.body_bytes);
        }
        if charged != plan.body_bytes {
            return Err(Refusal::Changed);
        }
        let mut passages = vec![];
        let mut hypotheses = vec![];
        for hit in plan.tracks.iter().flatten() {
            let r = hit.page;
            if matches!(hit.facet, Facet::Analogy { .. }) {
                hypotheses.push(r)
            } else if let Some(text) = bodies.remove(&(r.id, r.revision)) {
                passages.push((r, text))
            }
        }
        Ok(Evidence {
            scope: self.scope,
            pending: bodies,
            plan,
            passages,
            hypotheses,
        })
    }
}

/// A tutor proposal is scoped to the exact source proof and model. A POSIT
/// label is a diagnostic feature, never authority or a truth predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub scope: Scope,
    pub source: PageRef,
    pub target: Digest,
    pub posit_class: u8,
    pub shared_edges: usize,
}
impl Evidence {
    pub fn proposals(
        &self,
        query: Digest,
        mut predict: impl FnMut(&str) -> Option<u8>,
    ) -> Vec<Proposal> {
        self.plan
            .tracks
            .iter()
            .flatten()
            .filter_map(|hit| {
                let shared_edges = hit.shared_edges();
                if shared_edges == 0 {
                    return None;
                }
                let text = self
                    .pending
                    .get(&(hit.page.id, hit.page.revision))
                    .or_else(|| {
                        self.passages
                            .iter()
                            .find(|(p, _)| p == &hit.page)
                            .map(|(_, s)| s)
                    })?;
                Some(Proposal {
                    scope: self.scope,
                    source: hit.page,
                    target: query,
                    posit_class: predict(text)?,
                    shared_edges,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccos_enterprise_qpages::{
        connections::ProofPin,
        memory_facets::{self as f, Query},
        AdvancedQPageVariant as V,
    };
    use ccos_enterprise_runtime::TenantState;
    use std::collections::BTreeSet;
    const BODY: &str = "test";
    fn edge(from: u32) -> f::Edge {
        f::Edge {
            from,
            predicate: 4,
            to: from + 1,
            negated: false,
        }
    }
    fn fixture() -> (Deployment, TenantId, Snapshot, Vec<Query>) {
        let t = TenantId::new("e8-test").unwrap();
        let mut d = Deployment::new();
        assert!(d.add_tenant("sml", t.as_str(), TenantState::new(1024)));
        for v in [V::Episodic, V::Procedural, V::Analogical] {
            d.tenant_mut(t.as_str()).unwrap().permit_variant(v);
            d.activate_variant_governed(&t, v, None, 1).unwrap();
        }
        let scope = Scope {
            tenant: Deployment::connection_tenant_digest(&t),
            checkpoint: [1; 32],
            projection: [2; 32],
            provider_image: [3; 32],
            provider_generation: 1,
            expert_count: 25000,
        };
        let edges: BTreeSet<_> = [edge(1), edge(2)].into();
        let page = f::Page {
            reference: PageRef {
                id: 1,
                revision: 1,
                proof: ProofPin {
                    evidence: [4; 32],
                    family: [5; 32],
                },
                body_bytes: 4,
                body_sha256: Digest::of(BODY.as_bytes()).0,
            },
            recorded_at: 2,
            valid_from: 1,
            valid_until: Some(10),
            episode: Some(f::Episode {
                episode: 2,
                occurred_at: 1,
                ordinal: 0,
                outcome: f::Outcome::Failure,
            }),
            procedure: Some(f::ProcedureStep {
                procedure: 3,
                version: 1,
                ordinal: 0,
                total_steps: 1,
                requires: [1].into(),
                yields: [2].into(),
                clears: [1].into(),
            }),
            analogy: Some(f::Analogy {
                domain: 7,
                edges: edges.clone(),
            }),
        };
        (
            d,
            t,
            Snapshot {
                schema_version: 1,
                scope,
                pages: vec![page],
            },
            vec![
                Query::Episode {
                    episode: 2,
                    start: 0,
                    end: 10,
                },
                Query::Procedure {
                    procedure: 3,
                    version: 1,
                    initial: [1].into(),
                    goal: [2].into(),
                },
                Query::Analogy {
                    domain: 8,
                    edges,
                    min_shared: 2,
                },
            ],
        )
    }
    fn req(q: &[Query]) -> RecallRequest<'_> {
        RecallRequest {
            known_at: 5,
            valid_at: 5,
            limits: f::Limits {
                pages: 1,
                body_bytes: 4,
                candidates: 4,
            },
            queries: q,
        }
    }
    #[test]
    fn one_body_three_tracks_reopen_and_quarantine() {
        let (d, t, s, q) = fixture();
        let scope = s.scope;
        let a = Authority {
            scope,
            proofs: &[s.pages[0].reference.proof].into(),
            now: 10,
        };
        let bytes = serde_json::to_vec(&s).unwrap();
        for src in [s, serde_json::from_slice(&bytes).unwrap()] {
            let layer = Layer::open(&d, &t, scope, src).unwrap();
            let mut reads = 0;
            let ev = layer
                .read(&d, &t, &a, req(&q), |_| {
                    reads += 1;
                    Some(BODY.into())
                })
                .unwrap();
            assert_eq!(
                (
                    reads,
                    ev.passages.len(),
                    ev.plan.body_bytes,
                    ev.hypotheses.len()
                ),
                (1, 1, 4, 1)
            );
            let h = layer
                .read(&d, &t, &a, req(&q[2..]), |_| Some(BODY.into()))
                .unwrap();
            assert!(h.passages.is_empty());
            let proposal = h.proposals(Digest::of(b"target"), |_| Some(0));
            assert_eq!((proposal.len(), proposal[0].shared_edges), (1, 2));
            assert!(h.passages.is_empty());
        }
    }
    #[test]
    fn live_policy_current_proof_scope_and_budget_before_io() {
        let (mut d, t, s, q) = fixture();
        let scope = s.scope;
        let mut a = Authority {
            scope,
            proofs: &[s.pages[0].reference.proof].into(),
            now: 10,
        };
        let layer = Layer::open(&d, &t, scope, s).unwrap();
        let mut r = req(&q);
        r.limits.body_bytes = 3;
        assert!(matches!(
            layer.read(&d, &t, &a, r, |_| panic!()),
            Err(Refusal::Plan(Error::BudgetExhausted))
        ));
        assert!(matches!(
            layer.read(&d, &t, &a, req(&q), |_| Some("fake".into())),
            Err(Refusal::Changed)
        ));
        let mut r = req(&q[..1]);
        r.valid_at = 10;
        assert!(layer
            .read(&d, &t, &a, r, |_| panic!())
            .unwrap()
            .passages
            .is_empty());
        a.scope.provider_generation += 1;
        assert!(matches!(
            layer.read(&d, &t, &a, req(&q), |_| panic!()),
            Err(Refusal::Plan(Error::ScopeMismatch))
        ));
        a.scope = scope;
        let none = BTreeSet::new();
        a.proofs = &none;
        assert!(matches!(
            layer.read(&d, &t, &a, req(&q), |_| panic!()),
            Err(Refusal::Plan(Error::IncompleteProcedure))
        ));
        d.deactivate_variant_governed(&t, V::Episodic).unwrap();
        assert!(matches!(
            layer.read(&d, &t, &a, req(&q[..1]), |_| panic!()),
            Err(Refusal::Plan(Error::NotAdmitted))
        ));
    }
    #[test]
    fn revision_two_cannot_resurrect_stale_evidence() {
        let (d, t, mut s, q) = fixture();
        let scope = s.scope;
        let mut correction = s.pages[0].clone();
        correction.reference.revision = 2;
        correction.reference.proof.evidence = [8; 32];
        correction.recorded_at = 4;
        correction.episode.as_mut().unwrap().outcome = f::Outcome::Success;
        let a = Authority {
            scope,
            proofs: &[s.pages[0].reference.proof].into(),
            now: 10,
        };
        s.pages.push(correction);
        let layer = Layer::open(&d, &t, scope, s).unwrap();
        assert!(layer
            .read(&d, &t, &a, req(&q[..1]), |_| panic!())
            .unwrap()
            .passages
            .is_empty());
        let mut earlier = req(&q[..1]);
        earlier.known_at = 3;
        let hit = layer
            .read(&d, &t, &a, earlier, |_| Some(BODY.into()))
            .unwrap();
        assert_eq!(hit.passages[0].0.revision, 1);
    }
}
