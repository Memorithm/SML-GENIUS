//! Opt-in offline profile for the authenticated host API. The operator owns
//! the fixture journal; no question or recalled text can configure admission.
use super::*;
use ccos_enterprise_qpages::{
    connections::ProofPin,
    memory_facets::{self as f, Authority, Limits, PageRef, Query, RecallRequest, Snapshot},
    AdvancedQPageVariant as V,
};
use ccos_enterprise_runtime::{Deployment, TenantState};
use ccos_enterprise_tenancy::TenantId;
use serde::Deserialize;
use sml_tutor::ccos::facets::{Layer, Refusal};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Labels {
    topic: String,
    metric: Option<String>,
    episode: Option<f::Episode>,
    procedure: Option<f::ProcedureStep>,
    analogy: Option<f::Analogy>,
    target: Option<f::Analogy>,
}
#[derive(Default)]
pub(super) struct Notes {
    entries: BTreeMap<usize, Labels>,
    hypotheses: Vec<(Labels, u64, usize, Digest)>,
}
impl Notes {
    pub(super) fn note(&mut self, a: &Archive, raw: &str) -> Result<()> {
        let i = a.pages.len().checked_sub(1).ok_or("orphan annotation")?;
        if raw.len() > 8192
            || !a.pages[i].cold
            // A Z annotation addresses an entire immutable observation.
            // Never bind it to only the final overlap chunk of a long turn.
            || a.pages[i].turn_start != i
            || a.pages[i].meta.claim < 1 << 63
            || self.entries.contains_key(&i)
        {
            return Err("only immutable single public pages".into());
        }
        let entry: Labels = serde_json::from_str(raw)?;
        if entry.episode.is_none() && entry.procedure.is_none() {
            return Err("hypotheses require their own store".into());
        }
        self.entries.insert(i, entry);
        Ok(())
    }
    pub(super) fn hypothesis(&mut self, key: &str, text: &str, offset: u64) -> Result<()> {
        if key.len() > 8192
            || self.hypotheses.len() >= 256
            || text.len() > BUDGET
            || !valid_line(text)
        {
            return Err("candidate budget".into());
        }
        let labels: Labels = serde_json::from_str(key)?;
        if labels.episode.is_some() || labels.procedure.is_some() || labels.analogy.is_none() {
            return Err("hypothesis only".into());
        }
        self.hypotheses
            .push((labels, offset, text.len(), Digest::of(text.as_bytes())));
        Ok(())
    }
}
pub(super) struct Profile {
    deployment: Deployment,
    tenant: TenantId,
    mask: String,
    width: usize,
    pub(super) budget: usize,
    pub(super) notes: Notes,
    pub(super) bodies: BTreeMap<usize, String>,
    pub(super) trace: String,
    pub(super) scalar: Option<(u32, Vec<usize>)>,
    pub(super) preserve: bool,
    pub(super) chronology: bool,
}
impl Profile {
    pub(super) fn new(mask: &str, width: usize, budget: usize) -> Result<Self> {
        if !matches!(
            mask,
            "off" | "e" | "p" | "a" | "ep" | "ea" | "pa" | "epa" | "oracle"
        ) || !(1..=16).contains(&width)
            || !(1..=BUDGET).contains(&budget)
        {
            return Err("facet profile".into());
        }
        let tenant = TenantId::new("sml-a24-offline").ok_or("tenant")?;
        let mut deployment = Deployment::new();
        if !deployment.add_tenant("sml", tenant.as_str(), TenantState::new(BUDGET as u64)) {
            return Err("tenant registration".into());
        }
        let active = match mask {
            "off" => "",
            "oracle" => "p",
            _ => mask,
        };
        for (c, v) in [
            ('e', V::Episodic),
            ('p', V::Procedural),
            ('a', V::Analogical),
        ] {
            if active.contains(c) {
                deployment
                    .tenant_mut(tenant.as_str())
                    .ok_or("policy")?
                    .permit_variant(v);
                deployment.activate_variant_governed(&tenant, v, None, 1)?;
            }
        }
        Ok(Self {
            deployment,
            tenant,
            mask: active.to_owned(),
            width,
            budget,
            notes: Notes::default(),
            bodies: BTreeMap::new(),
            trace: String::new(),
            scalar: None,
            preserve: false,
            chronology: false,
        })
    }
    // LongMemEval has no independently supplied procedures or comparable
    // role graphs. Use a session-local group of user turns around the first
    // semantic anchor. No gold fields, question IDs or oracle inputs.
    fn session(&self, a: &Archive, order: &[usize]) -> BTreeMap<usize, Labels> {
        let mut labels = BTreeMap::new();
        let Some(&anchor) = order.iter().find(|&&i| a.pages[i].user_turn) else {
            return labels;
        };
        let conversation = a.pages[anchor].session;
        let mut ordinal = 0;
        for (i, p) in a.pages.iter().enumerate() {
            if p.session == conversation && p.user_turn {
                let episode = 1 + (ordinal / self.width) as u64;
                labels.insert(
                    i,
                    Labels {
                        topic: String::new(),
                        metric: None,
                        episode: Some(f::Episode {
                            episode,
                            occurred_at: i as u64 + 1,
                            ordinal: ordinal as u32,
                            outcome: f::Outcome::Observed,
                        }),
                        procedure: None,
                        analogy: None,
                        target: None,
                    },
                );
                ordinal += 1;
            }
        }
        let epoch = labels[&anchor].episode.unwrap().episode;
        labels.retain(|_, l| l.episode.unwrap().episode == epoch);
        labels
    }

    pub(super) fn implicit(&self) -> bool {
        self.notes.entries.is_empty() && self.notes.hypotheses.is_empty()
    }

    // Implicit episodes are a window constructed by this reader. Never trim
    // an operator-declared episode, a procedure, a hypothesis or a timeline.
    // Project the anchor window onto the *remaining* capacity before calling
    // the catalog. Each member shared with the primary ranking is free here
    // because its reference and bytes have already been counted by fill.
    fn protected_window(
        &self,
        a: &Archive,
        pick: &mut Selection,
    ) -> Result<BTreeMap<usize, Labels>> {
        let (mut original, mut bytes) = a.fill(pick, self.budget, Reserved::default())?;
        let mut labels = self.session(a, &original);
        let Some(&seed) = original.iter().find(|i| labels.contains_key(i)) else {
            return Ok(labels);
        };
        let mut extra: Vec<_> = labels
            .keys()
            .copied()
            .filter(|i| !original.contains(i))
            .collect();
        extra.sort_by_key(|i| (i.abs_diff(seed), *i));
        for i in extra {
            if original.len() < 16 && a.pages[i].size <= self.budget - bytes {
                bytes += a.pages[i].size;
                original.push(i);
            } else {
                labels.remove(&i);
            }
        }
        pick.ids = original;
        Ok(labels)
    }
    pub(super) fn route(
        &mut self,
        image: &Image,
        a: &Archive,
        file: &mut File,
        q: &str,
        pick: &mut Selection,
        probe: Option<&Analysis>,
    ) -> Result<Reserved> {
        self.bodies.clear();
        self.scalar = None;
        self.trace = "idle\t0\t0\t0\t0\t-".into();
        if self.mask.is_empty() || pick.conflict {
            return Ok(Reserved::default());
        }
        let implicit;
        let mut stable = false;
        let labels = if self.implicit() {
            if !self.mask.contains('e')
                || !a.edges.is_empty()
                || a.pages.iter().any(|p| p.meta.claim < 1 << 63)
            {
                return Ok(Reserved::default());
            }
            stable = self.preserve;
            implicit = if stable {
                self.protected_window(a, pick)?
            } else {
                self.session(a, &pick.ids)
            };
            &implicit
        } else {
            &self.notes.entries
        };
        let mut pages = Vec::new();
        let mut proofs = BTreeSet::new();
        let mut tracks = BTreeMap::new();
        let mut provider = Canonical::new("SML_A24_PUBLIC_FIXTURE");
        for (i, l, size, digest) in labels
            .iter()
            .map(|(&i, l)| (i, l, a.pages[i].size, a.pages[i].digest))
            .chain(
                self.notes
                    .hypotheses
                    .iter()
                    .enumerate()
                    .map(|(i, (l, _, size, d))| (i + a.pages.len(), l, *size, *d)),
            )
        {
            let id = i as u64 + 1;
            provider.bytes(&serde_json::to_vec(l)?);
            let mut family = Canonical::new("SML_A24_SOURCE");
            family.u64(id).digest(&digest);
            let proof = ProofPin {
                evidence: digest.0,
                family: family.finish().0,
            };
            proofs.insert(proof);
            pages.push(f::Page {
                reference: PageRef {
                    id,
                    revision: 1,
                    proof,
                    body_sha256: digest.0,
                    body_bytes: size.try_into()?,
                },
                recorded_at: id,
                valid_from: 0,
                valid_until: None,
                episode: l.episode,
                procedure: l.procedure.clone(),
                analogy: l.analogy.clone(),
            });
            if !l.topic.is_empty() && !words(q).any(|s| s == l.topic) {
                continue;
            }
            if let Some(e) = l.episode.filter(|_| self.mask.contains('e')) {
                tracks.entry('e').or_insert(Query::Episode {
                    episode: e.episode,
                    start: 0,
                    end: u64::MAX,
                });
            }
            if let Some(p) = l.procedure.as_ref().filter(|_| self.mask.contains('p')) {
                // Fixture vocabulary: the work order is open (1) and the
                // requested postcondition is a reviewed measurement (2).
                tracks.entry('p').or_insert(Query::Procedure {
                    procedure: p.procedure,
                    version: p.version,
                    initial: [1].into(),
                    goal: [2].into(),
                });
            }
            if let Some(t) = l.target.as_ref().filter(|_| self.mask.contains('a')) {
                tracks.entry('a').or_insert(Query::Analogy {
                    domain: t.domain,
                    edges: t.edges.clone(),
                    min_shared: 2,
                });
            }
        }
        if tracks.is_empty() {
            return Ok(Reserved::default());
        }
        provider.bytes(&serde_json::to_vec(&pages)?);
        let scope = image.memory.facet_scope(&self.tenant, provider.finish(), 1);
        let layer = Layer::open(
            &self.deployment,
            &self.tenant,
            scope,
            Snapshot {
                schema_version: 1,
                scope,
                pages,
            },
        )
        .map_err(|e| format!("open: {e:?}"))?;
        let queries: Vec<_> = tracks.into_values().collect();
        let request = RecallRequest {
            known_at: u64::MAX,
            valid_at: u64::MAX,
            limits: Limits {
                candidates: 4096,
                pages: 16,
                body_bytes: self.budget as u64,
            },
            queries: &queries,
        };
        let authority = Authority {
            scope,
            proofs: &proofs,
            now: u64::MAX,
        };
        let outcome = layer.read(&self.deployment, &self.tenant, &authority, request, |r| {
            let i = r.id as usize - 1;
            if i < a.pages.len() {
                return a.read(i, file).ok();
            }
            let (_, offset, n, _) = self.notes.hypotheses.get(i - a.pages.len())?;
            file.seek(SeekFrom::Start(*offset)).ok()?;
            let mut bytes = vec![0; *n];
            file.read_exact(&mut bytes).ok()?;
            String::from_utf8(bytes).ok()
        });
        let evidence = match outcome {
            Ok(x) => x,
            Err(Refusal::Plan(
                e @ (f::Error::BudgetExhausted
                | f::Error::IncompleteProcedure
                | f::Error::AmbiguousProcedure),
            )) => {
                self.trace = format!("{e:?}\t0\t0\t0\t0\t-");
                // No partial chain or unverified fallback.
                pick.ids.clear();
                return Ok(Reserved::default());
            }
            Err(e) => return Err(format!("refused: {e:?}").into()),
        };
        let proposals = evidence.proposals(Digest::of(q.as_bytes()), |text| {
            let start = probe.map(|_| Instant::now());
            let prediction = image
                .experts
                .predict(text, q, Some(sml_core::posit::coupled::Mode::Apply))
                .ok();
            if let Some(((a, t), value)) = probe.zip(start).zip(prediction.as_ref()) {
                a.record("analogy_posit_anf", t, size_of_val(value), || {
                    fingerprint((text, q))
                });
            }
            prediction.map(|x| x.class)
        });
        let mut counts = [0; 3];
        for hit in evidence.plan.tracks.iter().flatten() {
            counts[match hit.facet {
                f::Facet::Episode(_) => 0,
                f::Facet::Procedure(_) => 1,
                f::Facet::Analogy { .. } => 2,
            }] += 1
        }
        // Compute only from the complete, governed procedure. Never from a
        // lexical fallback passage, a page identifier or an analogy.
        if let Some(tutor) = &image.tutor {
            let steps: Vec<_> = evidence
                .plan
                .tracks
                .iter()
                .flatten()
                .filter(|h| matches!(h.facet, f::Facet::Procedure(_)))
                .map(|h| h.page)
                .collect();
            if let Some(metric) = steps
                .first()
                .and_then(|r| labels.get(&(r.id as usize - 1)))
                .and_then(|l| l.metric.as_ref())
            {
                let bodies: Vec<_> = steps
                    .iter()
                    .map(|r| {
                        evidence
                            .passages
                            .iter()
                            .find(|(p, _)| p == r)
                            .map(|(_, b)| b.as_str())
                            .ok_or("missing governed step")
                    })
                    .collect::<std::result::Result<_, _>>()?;
                if let Some(y) = tutor.calculate(metric, q, &bodies) {
                    self.scalar = Some((y, steps.iter().map(|r| r.id as usize - 1).collect()));
                } else {
                    pick.ids.clear();
                    self.trace = format!(
                        "UnresolvedMetric\t{}\t{}\t{}\t{}\t-",
                        counts[0], counts[1], counts[2], evidence.plan.candidate_visits
                    );
                    return Ok(Reserved::default());
                }
            }
        }
        let mut priority = vec![];
        // Only bodies on a factual track enter the reader. Charge every other
        // unique reference now, even when the lexical index contains it too.
        let admitted: BTreeSet<_> = evidence
            .plan
            .unique
            .iter()
            .map(|r| r.id as usize - 1)
            .collect();
        let mut reserved = Reserved {
            pages: evidence.plan.unique.len() - evidence.passages.len(),
            bytes: evidence.plan.body_bytes as usize,
        };
        for (r, body) in evidence.passages {
            let i = r.id as usize - 1;
            if i >= a.pages.len() {
                return Err("non-factual body".into());
            }
            reserved.bytes -= body.len();
            self.bodies.insert(i, body);
            priority.push(i);
        }
        if stable {
            if admitted.len() != labels.len() || !labels.keys().all(|i| self.bodies.contains_key(i))
            {
                return Err("incomplete implicit episode".into());
            }
        } else {
            pick.ids.retain(|i| !admitted.contains(i));
            priority.append(&mut pick.ids);
            pick.ids = priority;
        }
        let links = proposals
            .iter()
            .map(|p| {
                format!(
                    "{}:{}:{}:{}:{}",
                    p.source.id,
                    p.source.revision,
                    p.shared_edges,
                    p.posit_class,
                    Digest(p.source.proof.evidence).to_hex()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        self.trace = format!(
            "ok\t{}\t{}\t{}\t{}\t{}",
            counts[0],
            counts[1],
            counts[2],
            evidence.plan.candidate_visits,
            if links.is_empty() { "-" } else { &links }
        );
        Ok(reserved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotation_cannot_bind_only_the_tail_of_a_split_observation() {
        let mut a = Archive::default();
        let mut notes = Notes::default();
        let label = serde_json::to_string(&Labels {
            topic: String::new(),
            metric: None,
            episode: Some(f::Episode {
                episode: 1,
                occurred_at: 1,
                ordinal: 0,
                outcome: f::Outcome::Observed,
            }),
            procedure: None,
            analogy: None,
            target: None,
        })
        .unwrap();
        // A 513-character cold observation is split into two overlap pages.
        a.append("D", "7", &"x".repeat(513), 0).unwrap();
        assert_eq!(a.pages.len(), 2);
        assert_ne!(a.pages[1].turn_start, 1);
        assert!(notes.note(&a, &label).is_err());
        assert!(notes.entries.is_empty());

        // The next complete cold observation is still valid and its own
        // assigned page, even though a previous turn was split.
        a.append("D", "7", "Complete evidence.", 0).unwrap();
        notes.note(&a, &label).unwrap();
        assert!(notes.entries.contains_key(&2));
    }

    #[test]
    fn windows_spend_only_spare_capacity_and_preserve_rank() {
        let mut a = Archive::default();
        for i in 0..21 {
            a.append(
                "M",
                if i < 4 { "2" } else { "3" },
                "2024/01/01 (Mon) 10:00 user test.",
                0,
            )
            .unwrap();
        }
        let size = a.pages[0].size;
        for width in [1, 2, 4, 16] {
            for slots in 1..=17 {
                let profile = Profile::new("e", width, slots * size).unwrap();
                let mut pick = Selection {
                    ids: [2, 5, 8, 7, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20].into(),
                    ..Selection::default()
                };
                let (base, _) = a.fill(&pick, profile.budget, Reserved::default()).unwrap();
                let labels = profile.protected_window(&a, &mut pick).unwrap();
                let (selected, n) = a.fill(&pick, profile.budget, Reserved::default()).unwrap();
                assert!(selected.starts_with(&base));
                assert!(selected.len() <= 16 && n <= profile.budget);
                assert!(labels.contains_key(&2));
                assert!(labels.keys().all(|i| selected.contains(i)));
                assert_eq!(
                    selected.len(),
                    selected.iter().collect::<BTreeSet<_>>().len()
                );
            }
        }
        let profile = Profile::new("e", 4, 3 * size).unwrap();
        let mut pick = Selection {
            ids: vec![0, 4],
            ..Selection::default()
        };
        let labels = profile.protected_window(&a, &mut pick).unwrap();
        assert_eq!(pick.ids, [0, 4, 1]);
        assert_eq!(labels.keys().copied().collect::<Vec<_>>(), [0, 1]);
    }
    #[test]
    fn anchor_is_the_first_admitted_turn_not_a_displaced_oversize_turn() {
        let mut a = Archive::default();
        a.append(
            "M",
            "3",
            "2024/01/01 (Mon) 10:00 user This passage cannot fit.",
            0,
        )
        .unwrap();
        a.append("M", "6", "2024/01/03 (Wed) 10:00 user ok.", 0)
            .unwrap();
        let profile = Profile::new("e", 4, 34).unwrap();
        let mut pick = Selection {
            ids: vec![0, 1],
            ..Selection::default()
        };
        let labels = profile.protected_window(&a, &mut pick).unwrap();
        assert_eq!(pick.ids, [1]);
        assert_eq!(labels.keys().copied().collect::<Vec<_>>(), [1]);
    }
}
