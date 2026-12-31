//! Reversible source custody at the actual broad numerical-reader audit
//! boundary. Source links are hypotheses, never proofs of natural-language
//! meaning. Missing source/goal/role links remain observable.
use super::{
    goal_contract, local_role_audit, pipeline, relation_frames, relation_graph, Refusal, Source,
    Span,
};
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Quantity,
    ActorCandidate,
    PeerCandidate,
    ItemCandidate,
    Predicate,
    Connector,
    TemporalCue,
    QuantifierCue,
    QualificationCue,
    Unparsed,
    GoalOwnerCandidate,
    GoalItemCandidate,
    GoalUnitCandidate,
    GoalTemporalCandidate,
    GoalQualifierCandidate,
    GoalScope,
    QuestionPremiseScope,
    TargetPhrase,
    UnresolvedReferent,
    LocalRoleCandidate,
    LocalRoleConflict,
    RateCandidate,
    GraphOccurrence,
}

impl LinkKind {
    /// Structural scope does not resolve a token. Unknown takes precedence.
    fn structural_only(self) -> bool {
        matches!(
            self,
            Self::GoalScope | Self::QuestionPremiseScope | Self::TargetPhrase
        )
    }

    fn unresolved(self) -> bool {
        matches!(
            self,
            Self::Unparsed | Self::UnresolvedReferent | Self::LocalRoleConflict
        )
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Link {
    pub kind: LinkKind,
    pub span: Span,
    pub observation: Option<usize>,
    /// Native graph vertex ordinal, when the link comes from that namespace.
    pub graph_vertex: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct Piece<'a> {
    pub span: Span,
    pub exact: &'a str,
    pub links: Vec<usize>,
    pub whitespace: bool,
    pub unresolved: bool,
    pub lexical_candidate_only: bool,
}

#[derive(Debug, Serialize)]
pub struct Custody<'a> {
    pub schema: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub links: Vec<Link>,
    pub question: Vec<Piece<'a>>,
    pub passage: Vec<Piece<'a>>,
    pub nonspace_bytes: usize,
    pub lexical_candidate_bytes: usize,
    pub unresolved_nonspace_bytes: usize,
    pub base_pipeline_available: bool,
    pub goal_contract_present: bool,
    pub goal_referent_unresolved: bool,
    pub graph_budget_exhausted: bool,
    pub frame_budget_exhausted: bool,
    pub acquisition_truncated: bool,
    pub observation_count: usize,
    pub observations_with_scalar: usize,
    pub unparsed_count: usize,
    pub local_role_conflicts: usize,
    pub exact_replay_verified: bool,
    pub semantic_verified: bool,
    pub admissible: bool,
}

#[derive(Debug, Serialize)]
pub struct Audit<'a> {
    pub custody: Custody<'a>,
    pub pipeline: pipeline::PipelineReport,
}

fn digest(s: &str) -> String {
    Digest::of(s.as_bytes()).to_hex()
}

fn link(
    links: &mut Vec<Link>,
    kind: LinkKind,
    span: Option<Span>,
    observation: Option<usize>,
    vertex: Option<usize>,
) {
    if let Some(span) = span {
        links.push(Link {
            kind,
            span,
            observation,
            graph_vertex: vertex,
        });
    }
}

/// Partition by every exact binding boundary plus whitespace boundaries,
/// so no byte is omitted even where all parser hypotheses are missing.
/// The event sweep carries link IDs without merging equal surface strings.
fn partition<'a>(source: Source, text: &'a str, links: &[Link]) -> Result<Vec<Piece<'a>>, Refusal> {
    let mut bounds = BTreeSet::from([0, text.len()]);
    let mut starts = BTreeMap::<usize, Vec<usize>>::new();
    let mut ends = BTreeMap::<usize, Vec<usize>>::new();
    let mut previous = None;
    for (pos, ch) in text.char_indices() {
        let w = ch.is_whitespace();
        if previous != Some(w) {
            bounds.insert(pos);
        }
        previous = Some(w);
    }
    for (i, l) in links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.span.source == source)
    {
        let s = l.span;
        if s.start >= s.end || text.get(s.start..s.end).is_none() {
            return Err(Refusal::Source);
        }
        bounds.insert(s.start);
        bounds.insert(s.end);
        starts.entry(s.start).or_default().push(i);
        ends.entry(s.end).or_default().push(i);
    }
    let mut active = BTreeSet::<usize>::new();
    let all: Vec<_> = bounds.into_iter().collect();
    let mut pieces = Vec::new();
    for interval in all.windows(2) {
        let (start, end) = (interval[0], interval[1]);
        if let Some(ids) = ends.get(&start) {
            for id in ids {
                if !active.remove(id) {
                    return Err(Refusal::Proof);
                }
            }
        }
        if let Some(ids) = starts.get(&start) {
            active.extend(ids);
        }
        let exact = text.get(start..end).ok_or(Refusal::Source)?;
        let whitespace = exact.chars().all(char::is_whitespace);
        let explicit_unknown = active.iter().any(|&i| links[i].kind.unresolved());
        let candidate = active
            .iter()
            .any(|&i| !links[i].kind.structural_only() && !links[i].kind.unresolved());
        let unresolved = !whitespace && (explicit_unknown || !candidate);
        pieces.push(Piece {
            span: Span { source, start, end },
            exact,
            links: active.iter().copied().collect(),
            whitespace,
            unresolved,
            lexical_candidate_only: !whitespace && candidate && !explicit_unknown,
        });
    }
    Ok(pieces)
}

/// Rebuild both sources only from their ordered pieces. Validate span identity,
/// byte continuity and caller-retained expected source digest in addition to
/// checking the source bytes; no equality on a lossy sketch is substituted.
pub fn replay<'a>(pieces: &[Piece<'a>], source: Source, expected: &str) -> Result<String, Refusal> {
    let mut out = String::new();
    for p in pieces {
        let s = p.span;
        if s.source != source
            || s.start != out.len()
            || s.end.checked_sub(s.start) != Some(p.exact.len())
            || p.exact.is_empty()
        {
            return Err(Refusal::Source);
        }
        out.push_str(p.exact);
    }
    if digest(&out) != expected {
        return Err(Refusal::Proof);
    }
    Ok(out)
}

fn goal_links(links: &mut Vec<Link>, g: &goal_contract::GoalContract) {
    link(links, LinkKind::GoalScope, Some(g.query), None, None);
    link(
        links,
        LinkKind::QuestionPremiseScope,
        g.premise_prefix,
        None,
        None,
    );
    link(links, LinkKind::TargetPhrase, g.target_phrase, None, None);
    for &s in &g.query_referents {
        link(links, LinkKind::GoalOwnerCandidate, Some(s), None, None);
    }
    for &s in &g.unresolved_referents {
        link(links, LinkKind::UnresolvedReferent, Some(s), None, None);
    }
}

/// Observe real production research stages on unchanged source. When source
/// parsing fails, the document still has exact, explicitly unresolved custody.
/// The explicit byte budget limits the *new* carrier; inherited reader limits
/// remain visible separately and do not silently truncate the source.
pub fn audit<'a>(q: &'a str, p: &'a str, max_source_bytes: usize) -> Result<Audit<'a>, Refusal> {
    if q.len().checked_add(p.len()).ok_or(Refusal::Budget)? > max_source_bytes {
        return Err(Refusal::Budget);
    }
    let report = pipeline::audit(q, p, &[]);
    let mut links = Vec::new();
    let mut observation_count = 0;
    let mut observations_with_scalar = 0;
    let mut unparsed_count = 0;
    if let Some(inv) = &report.source {
        observation_count = inv.candidates.len();
        observations_with_scalar = inv
            .candidates
            .iter()
            .filter(|o| o.candidate.is_some())
            .count();
        unparsed_count = inv.unparsed.len();
        for (i, c) in inv.candidates.iter().enumerate() {
            let o = &c.observation;
            link(
                &mut links,
                if c.candidate.is_some() {
                    LinkKind::Quantity
                } else {
                    LinkKind::Unparsed
                },
                Some(o.number),
                Some(i),
                None,
            );
            for (kind, span) in [
                (LinkKind::ActorCandidate, o.subject),
                (LinkKind::PeerCandidate, o.counterparty),
                (LinkKind::ItemCandidate, o.item),
                (LinkKind::Predicate, o.predicate),
                (LinkKind::Connector, o.connector),
            ] {
                link(&mut links, kind, span, Some(i), None);
            }
        }
        for &s in &inv.unparsed {
            link(&mut links, LinkKind::Unparsed, Some(s), None, None);
        }
        for (kind, spans) in [
            (LinkKind::TemporalCue, &inv.target.temporal),
            (LinkKind::QuantifierCue, &inv.target.quantifiers),
            (LinkKind::QualificationCue, &inv.target.qualifications),
        ] {
            for &s in spans {
                link(&mut links, kind, Some(s), None, None);
            }
        }
    }
    if let Some(g) = &report.goal_contract {
        goal_links(&mut links, g);
    }
    if let Some(inv) = &report.goal_inventory {
        use super::goal_inventory::GoalRole;
        for m in &inv.mentions {
            let kind = match m.role {
                GoalRole::Owner => LinkKind::GoalOwnerCandidate,
                GoalRole::Item => LinkKind::GoalItemCandidate,
                GoalRole::Unit => LinkKind::GoalUnitCandidate,
                GoalRole::Temporal => LinkKind::GoalTemporalCandidate,
                GoalRole::Qualifier => LinkKind::GoalQualifierCandidate,
            };
            for s in [Some(m.question), m.source] {
                link(&mut links, kind, s, None, None);
            }
        }
    }
    if let Some(graph) = &report.source_graph {
        for (i, v) in graph.vertices.iter().enumerate() {
            // Graph role and edges remain in the returned native graph, keyed by ordinal.
            link(
                &mut links,
                LinkKind::GraphOccurrence,
                v.span,
                v.observation,
                Some(i),
            );
        }
    }
    if let Some(frames) = &report.relation_frames {
        for f in &frames.frames {
            for s in [
                Some(f.quantity),
                f.predicate,
                f.actor,
                f.peer,
                f.item,
                f.connector,
            ] {
                link(
                    &mut links,
                    LinkKind::LocalRoleCandidate,
                    s,
                    Some(f.observation),
                    None,
                );
            }
        }
    }
    if let Some(audit) = &report.local_role_audit {
        for r in &audit.receipts {
            let kind = if r.comparison == local_role_audit::Comparison::ConflictingSourceRoles {
                LinkKind::LocalRoleConflict
            } else {
                LinkKind::LocalRoleCandidate
            };
            if let Some(d) = r.observed {
                for s in [d.from, d.to, d.predicate, d.quantity, d.item] {
                    link(&mut links, kind, Some(s), Some(r.observation), None);
                }
            }
        }
    }
    let question = partition(Source::Question, q, &links)?;
    let passage = partition(Source::Passage, p, &links)?;
    let qsha = digest(q);
    let psha = digest(p);
    if replay(&question, Source::Question, &qsha)? != q
        || replay(&passage, Source::Passage, &psha)? != p
    {
        return Err(Refusal::Proof);
    }
    let nonspace_bytes: usize = question
        .iter()
        .chain(&passage)
        .filter(|x| !x.whitespace)
        .map(|x| x.exact.len())
        .sum();
    let lexical_candidate_bytes: usize = question
        .iter()
        .chain(&passage)
        .filter(|x| x.lexical_candidate_only)
        .map(|x| x.exact.len())
        .sum();
    let unresolved_nonspace_bytes: usize = question
        .iter()
        .chain(&passage)
        .filter(|x| x.unresolved)
        .map(|x| x.exact.len())
        .sum();
    if lexical_candidate_bytes.checked_add(unresolved_nonspace_bytes) != Some(nonspace_bytes) {
        return Err(Refusal::Proof);
    }
    let graph_budget_exhausted = report
        .source_graph
        .as_ref()
        .is_some_and(|g: &relation_graph::SourceGraph| g.budget_exhausted);
    let frame_budget_exhausted = report
        .relation_frames
        .as_ref()
        .is_some_and(|f: &relation_frames::Frames| f.coverage.budget_exhausted);
    let acquisition_truncated = graph_budget_exhausted
        || frame_budget_exhausted
        || report
            .goal_inventory
            .as_ref()
            .is_some_and(|g| g.truncated || g.referents_truncated)
        || report
            .goal_dependencies
            .as_ref()
            .is_some_and(|d| d.budget_exhausted)
        || report
            .goal_binding
            .as_ref()
            .is_some_and(|b| b.budget_exhausted || b.malformed);
    let custody = Custody {
        schema: "sml-native-source-custody/v1",
        question_sha256: qsha,
        passage_sha256: psha,
        links,
        question,
        passage,
        nonspace_bytes,
        lexical_candidate_bytes,
        unresolved_nonspace_bytes,
        base_pipeline_available: report.source.is_some(),
        goal_contract_present: report.goal_contract.is_some(),
        goal_referent_unresolved: report
            .goal_contract
            .as_ref()
            .is_some_and(|g| g.unresolved_referent),
        graph_budget_exhausted,
        frame_budget_exhausted,
        acquisition_truncated,
        observation_count,
        observations_with_scalar,
        unparsed_count,
        local_role_conflicts: report.local_role_audit.as_ref().map_or(0, |a| a.conflicts),
        exact_replay_verified: true,
        semantic_verified: false,
        admissible: false,
    };
    Ok(Audit {
        custody,
        pipeline: report,
    })
}
