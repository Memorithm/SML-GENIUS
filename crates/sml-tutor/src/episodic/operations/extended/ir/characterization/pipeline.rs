//! Opt-in architecture audit for the numerical reader. Each stage exposes
//! its own evidence level; diagnostic success is deliberately not admission.
use super::super::super::number::N;
use super::{
    grounded_problem::{
        inventory, GroundedCertificate, GroundedProblem, GroundedScalar, ScalarInventory,
        ScalarSource,
    },
    problem::{Evidence, ModelStudy, Problem, ProblemError},
};
use serde::Serialize;
use sml_core::tutor::hash::Digest;

const MAX_HYPOTHESES: usize = 8;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Comprehension,
    Quantities,
    Disambiguation,
    EntitiesUnitsTime,
    Objective,
    Relations,
    Formalism,
    Decomposition,
    Synthesis,
    SelectionStop,
    Execution,
    Verification,
    ArbitrationLearning,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A bounded mechanical contract has been checked, not general language understanding.
    Checked,
    Candidate,
    Blocked,
}
#[derive(Debug, Serialize)]
pub struct StageReceipt {
    pub stage: Stage,
    pub status: Status,
    pub reason: &'static str,
    pub observations: usize,
}
#[derive(Debug, Serialize)]
pub struct Component {
    pub variables: Vec<usize>,
    pub relations: Vec<usize>,
    pub contains_target: bool,
}
#[derive(Debug, Serialize)]
pub struct HypothesisReceipt {
    pub hypothesis_sha256: String,
    pub source_scope_checked: bool,
    pub components: Vec<Component>,
    pub error: Option<ProblemError>,
    pub arithmetic: Option<GroundedCertificate>,
    /// Conditional algebraic model study, never a proof of source semantics.
    pub model_study: Option<super::problem::ModelStudy>,
    pub projection: Option<super::affine_projection::Projection>,
    pub projection_error: Option<ProblemError>,
    pub projected_program: Option<super::affine_projection::ExecutableProjection>,
    pub symbolic_program: Option<super::affine_projection::ExecutableProjection>,
    pub symbolic_program_error: Option<ProblemError>,
    pub explicit_target_dimension_match: Option<bool>,
}
#[derive(Debug, Serialize)]
pub struct ProgramReceipt {
    pub program_sha256: String,
    pub error: Option<ProblemError>,
    pub arithmetic: Option<super::grounded_program::ProgramCertificate>,
}
#[derive(Debug, Serialize)]
pub struct PipelineReport {
    pub schema: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    pub stages: Vec<StageReceipt>,
    pub source: Option<ScalarInventory>,
    pub implicit_conversions: Option<super::implicit_units::ConversionInventory>,
    pub rate_hypotheses: Vec<super::rate_inventory::RateCandidate>,
    pub hypotheses: Vec<HypothesisReceipt>,
    pub ambiguity: Option<super::ambiguity::AmbiguityLedger>,
    pub programs: Vec<ProgramReceipt>,
    pub synthesis: Option<super::synthesis::ProposalBatch>,
    pub semantic_goals: Vec<super::semantic_transfer::SemanticGoalReceipt>,
    pub goal_contrasts: Vec<super::contrast::GoalContrast>,
    pub semantic_transfer_supported: bool,
    pub goal_inventory: Option<super::goal_inventory::GoalInventory>,
    pub goal_contract: Option<super::goal_contract::GoalContract>,
    pub goal_binding: Option<super::goal_binding::BindingAudit>,
    pub coupled_total: Option<super::linear_relations::CoupledTotal>,
    pub comparison_ledger: Option<super::comparison_ledger::ComparisonLedger>,
    pub comparison_reference: Option<super::comparison_witness::ComparisonReference>,
    pub shadow_answer: super::shadow_candidate::ShadowAnswer,
    pub source_graph: Option<super::relation_graph::SourceGraph>,
    pub goal_dependencies: Option<super::relation_graph::GoalDependencies>,
    pub relation_algebra: Option<super::relation_algebra::Audit>,
    pub relation_frames: Option<super::relation_frames::Frames>,
    pub sbg_audit: Option<super::sbg_adapter::Audit>,
    pub local_role_audit: Option<super::local_role_audit::Audit>,
    pub event_ledger: Option<super::event_ledger::Ledger>,
    pub predicate_ledger: Option<super::predicate_ledger::Ledger>,
    pub supplied_hypotheses: usize,
    pub hypothesis_budget_exceeded: bool,
    pub target_unit: Option<super::output_unit::TargetUnit>,
    pub goal_dimension: Option<super::goal_dimension::Prediction>,
    pub output_units: Vec<super::output_unit::OutputReceipt>,
    pub analogical: Option<super::analogy::AnalogyBatch>,
    pub arbitration: super::arbitration::Arbitration,
    /// No diagnostic candidate can cross this boundary until a separate
    /// semantic examiner, learned goal and explicit arbitration exist.
    pub admissible: bool,
}
fn receipt(
    stage: Stage,
    status: Status,
    reason: &'static str,
    observations: usize,
) -> StageReceipt {
    StageReceipt {
        stage,
        status,
        reason,
        observations,
    }
}
fn contained(span: Evidence, evidence: &[Evidence]) -> bool {
    evidence
        .iter()
        .any(|e| span.question == e.question && e.start <= span.start && span.end <= e.end)
}
fn source_evidence(s: GroundedScalar) -> Vec<Evidence> {
    match s.source {
        ScalarSource::Zero {} | ScalarSource::One {} | ScalarSource::MinusOne {} => vec![],
        ScalarSource::Number { number } => vec![number],
        ScalarSource::NumberWord { word } | ScalarSource::RatioWord { word } => vec![word],
        ScalarSource::Percent { number, marker } => vec![number, marker],
        ScalarSource::UnitRatio { from, to } => vec![from, to],
        ScalarSource::Measure { number, unit } => vec![number, unit],
        ScalarSource::Count { number, object } => vec![number, object],
        ScalarSource::Rate {
            number,
            unit,
            marker,
            denominator,
        } => vec![number, unit, marker, denominator],
    }
}
/// A necessary provenance condition: all nonstructural coefficients and
/// constants occur inside the relation's own evidence spans. This does not
/// establish the direction or meaning of that relation.
fn scope(h: &GroundedProblem) -> bool {
    h.target_evidence.question
        && h.relations.iter().all(|r| {
            r.terms
                .iter()
                .flat_map(|t| source_evidence(t.coefficient))
                .chain(source_evidence(r.constant))
                .all(|s| contained(s, &r.evidence))
        })
}
/// Connected components of nonzero affine incidences. Keep *every* component
/// (including those outside the target) so contradictions cannot be hidden.
fn components(p: &Problem) -> Result<Vec<Component>, ProblemError> {
    let n = p.variables.len();
    if n == 0 || p.target >= n {
        return Err(ProblemError::Shape);
    }
    let mut row_vars = Vec::with_capacity(p.relations.len());
    for r in &p.relations {
        let mut v = Vec::new();
        for t in &r.terms {
            if t.variable >= n {
                return Err(ProblemError::Shape);
            }
            if N::parse(&t.coefficient, false).ok_or(ProblemError::Arithmetic)? != N::ZERO {
                v.push(t.variable)
            }
        }
        row_vars.push(v);
    }
    let mut assigned = vec![false; n];
    let mut used = vec![false; row_vars.len()];
    let mut result = Vec::new();
    for root in 0..n {
        if assigned[root] {
            continue;
        }
        let mut vars = vec![root];
        assigned[root] = true;
        let mut rows = Vec::new();
        let mut i = 0;
        while i < vars.len() {
            let v = vars[i];
            i += 1;
            for (r, terms) in row_vars.iter().enumerate() {
                if used[r] || !terms.contains(&v) {
                    continue;
                }
                used[r] = true;
                rows.push(r);
                for &t in terms {
                    if !assigned[t] {
                        assigned[t] = true;
                        vars.push(t)
                    }
                }
            }
        }
        vars.sort_unstable();
        rows.sort_unstable();
        let contains_target = vars.contains(&p.target);
        result.push(Component {
            variables: vars,
            relations: rows,
            contains_target,
        });
    }
    for (r, done) in used.into_iter().enumerate() {
        if !done {
            result.push(Component {
                variables: vec![],
                relations: vec![r],
                contains_target: false,
            });
        }
    }
    Ok(result)
}
fn examine(q: &str, p: &str, h: &GroundedProblem) -> HypothesisReceipt {
    let digest = serde_json::to_vec(h)
        .map(|v| Digest::of(&v).to_hex())
        .unwrap_or_default();
    let mut out = HypothesisReceipt {
        hypothesis_sha256: digest,
        source_scope_checked: scope(h),
        components: vec![],
        error: None,
        arithmetic: None,
        model_study: None,
        projection: None,
        projection_error: None,
        projected_program: None,
        symbolic_program: None,
        symbolic_program_error: None,
        explicit_target_dimension_match: None,
    };
    let result = (|| {
        if !out.source_scope_checked {
            return Err(ProblemError::Source);
        }
        let graph = h.compile(q, p)?;
        out.components = components(&graph)?;
        out.explicit_target_dimension_match = super::output_unit::target(q)
            .map(|t| graph.variables[graph.target].dimension == t.kind);
        let study = graph.study_models(q, p, 32)?;
        let certificate = match &study {
            ModelStudy::UniqueWithinSystem { proof } => h.bind_certificate(q, p, proof.clone()),
            // Preserve explicit countermodels/contradictions and do not claim
            // an incomplete feasibility search proves an impossible domain.
            ModelStudy::DistinctModels { .. } => Err(ProblemError::Underdetermined),
            ModelStudy::InconsistentSystem { .. } => Err(ProblemError::Inconsistent),
            ModelStudy::InconsistentDomain { .. } => Err(ProblemError::Domain),
            ModelStudy::Incomplete { .. } => h.solve(q, p),
        };
        out.model_study = Some(study);
        let certificate = certificate?;
        h.verify(q, p, &certificate)?;
        Ok(certificate)
    })();
    match result {
        Ok(c) => {
            match super::symbolic_affine::emit(h, q, p, &c) {
                Ok(program) => out.symbolic_program = Some(program),
                Err(error) => out.symbolic_program_error = Some(error),
            }
            match super::affine_projection::derive(h, q, p, &c).and_then(|v| {
                super::affine_projection::verify(h, q, p, &c, &v)?;
                Ok(v)
            }) {
                Ok(v) => {
                    out.projected_program = super::affine_projection::emit(h, q, p, &c, &v).ok();
                    out.projection = Some(v);
                }
                Err(e) => out.projection_error = Some(e),
            }
            out.arithmetic = Some(c);
        }
        Err(e) => out.error = Some(e),
    }
    out
}
/// Diagnostic research entry point. Empty hypotheses is a source-only audit.
/// A nonempty list is explicitly external, never claimed as learned synthesis.
pub fn audit(q: &str, p: &str, external: &[GroundedProblem]) -> PipelineReport {
    audit_multi(q, p, external, &[])
}
/// Opt-in source transformation audit. The original pipeline output and
/// answer admission remain exactly the baseline; temporal candidates are
/// exposed only for subsequent independently qualified learning. Flat and
/// coherent bundle evidence are additive, never a replacement for baseline.
#[derive(Debug, Serialize)]
pub struct TemporalPipelineReport {
    pub baseline: PipelineReport,
    pub enabled: bool,
    pub temporal: Option<super::temporal_source::TemporalInventory>,
    pub source_refused: bool,
}
pub fn audit_with_temporal_source(
    q: &str,
    p: &str,
    external: &[GroundedProblem],
    enabled: bool,
) -> TemporalPipelineReport {
    let baseline = audit(q, p, external);
    let (temporal, source_refused) = if enabled {
        match super::temporal_source::inventory(q, p) {
            Ok(inventory) => (Some(inventory), false),
            Err(_) => (None, true),
        }
    } else {
        (None, false)
    };
    TemporalPipelineReport {
        baseline,
        enabled,
        temporal,
        source_refused,
    }
}

pub fn audit_multi(
    q: &str,
    p: &str,
    external: &[GroundedProblem],
    program_hypotheses: &[super::grounded_program::GroundedProgram],
) -> PipelineReport {
    audit_research(q, p, external, program_hypotheses, false)
}
pub fn audit_research(
    q: &str,
    p: &str,
    external: &[GroundedProblem],
    program_hypotheses: &[super::grounded_program::GroundedProgram],
    synthesize: bool,
) -> PipelineReport {
    audit_internal(q, p, external, program_hypotheses, synthesize, None, None)
}
pub fn audit_with_memory(
    q: &str,
    p: &str,
    external: &[GroundedProblem],
    programs: &[super::grounded_program::GroundedProgram],
    synthesize: bool,
    memory: &super::analogy::AnalogyMemory,
) -> PipelineReport {
    audit_internal(q, p, external, programs, synthesize, Some(memory), None)
}
/// Source-only goal hypotheses are advisory; never change admission.
pub fn audit_with_goal_model(
    q: &str,
    p: &str,
    model: &super::goal_dimension::GoalDimensionModel,
) -> PipelineReport {
    audit_internal(q, p, &[], &[], false, None, Some(model))
}
fn audit_internal(
    q: &str,
    p: &str,
    external: &[GroundedProblem],
    program_hypotheses: &[super::grounded_program::GroundedProgram],
    synthesize: bool,
    memory: Option<&super::analogy::AnalogyMemory>,
    goal_model: Option<&super::goal_dimension::GoalDimensionModel>,
) -> PipelineReport {
    use Stage::*;
    use Status::*;
    let source = inventory(q, p).ok();
    let count = source.as_ref().map_or(0, |x| x.candidates.len());
    let unresolved = source.as_ref().map_or(0, |x| {
        x.candidates
            .iter()
            .filter(|c| c.candidate.is_none())
            .count()
            + x.unparsed.len()
    });
    let implicit_conversions = source
        .as_ref()
        .map(|s| super::implicit_units::suggest(q, p, s));
    let implicit_count = implicit_conversions
        .as_ref()
        .map_or(0, |c| c.candidates.len());
    let ambiguity = source.as_ref().map(|s| super::ambiguity::inspect(q, p, s));
    let ambiguity_count = ambiguity.as_ref().map_or(0, |x| x.links.len());
    let rate_hypotheses = source
        .as_ref()
        .map_or_else(Vec::new, |s| super::rate_inventory::suggest(q, p, s));
    let goal_inventory = source
        .as_ref()
        .map(|s| super::goal_inventory::suggest(q, p, s));
    let goal_count = goal_inventory.as_ref().map_or(0, |x| x.mentions.len());
    let goal_contract = goal_inventory
        .as_ref()
        .and_then(|g| super::goal_contract::suggest(q, g));
    let coupled_total = source
        .as_ref()
        .zip(goal_contract.as_ref())
        .and_then(|(s, g)| super::linear_relations::suggest(q, p, s, g));
    let comparison_ledger = source
        .as_ref()
        .and_then(|_| super::comparison_ledger::suggest(q, p));
    let comparison_reference = comparison_ledger
        .as_ref()
        .and_then(|c| super::comparison_witness::verify(q, p, c));
    let shadow_answer = super::shadow_candidate::review(
        q,
        p,
        comparison_ledger.as_ref(),
        comparison_reference.as_ref(),
        coupled_total.as_ref(),
    );
    let event_ledger = source
        .as_ref()
        .zip(goal_inventory.as_ref())
        .map(|(s, g)| super::event_ledger::suggest(q, p, s, g));
    let predicate_ledger = source
        .as_ref()
        .map(|s| super::predicate_ledger::suggest(q, p, s, goal_contract.as_ref()));
    let source_graph = source
        .as_ref()
        .map(|s| super::relation_graph::build(q, p, s, goal_inventory.as_ref(), &rate_hypotheses));
    let goal_dependencies = source_graph
        .as_ref()
        .map(super::relation_graph::goal_dependencies);
    let graph_edges = source_graph.as_ref().map_or(0, |g| g.edges.len());
    let relation_algebra = source_graph.as_ref().map(super::relation_algebra::audit);
    let goal_binding = source_graph
        .as_ref()
        .zip(goal_inventory.as_ref())
        .zip(goal_contract.as_ref())
        .zip(relation_algebra.as_ref())
        .map(|(((g, i), c), a)| super::goal_binding::inspect(q, p, g, i, c, a));
    let relation_frames = source
        .as_ref()
        .map(|s| super::relation_frames::suggest(q, p, s));
    let sbg_audit = relation_frames
        .as_ref()
        .map(|r| super::sbg_adapter::audit(q, p, &r.frames, r.coverage.budget_exhausted));
    let local_role_audit = relation_frames
        .as_ref()
        .map(|r| super::local_role_audit::audit(q, p, r));
    let target_unit = source.as_ref().and_then(|_| super::output_unit::target(q));
    let goal_dimension = goal_model.and_then(|m| source.as_ref().and_then(|s| m.predict(q, s)));
    let goal_votes = goal_dimension.as_ref().map_or(0, |p| p.ranked.len());
    let analogical = memory.and_then(|m| source.as_ref().map(|_| m.propose(q, p)));
    let analogy_count = analogical.as_ref().map_or(0, |x| x.proposals.len());
    // Keep the blind combinatorial search as the historical comparison;
    // the constructive predicate lane above actually receives the goal contract
    // before it makes programs. No unqualified contextual ranking substituted.
    let synthesis = if synthesize {
        source.as_ref().map(|s| super::synthesis::propose(q, p, s))
    } else {
        None
    };
    let synthesized = synthesis.as_ref().map_or(0, |s| s.proposals.len());
    let valid = source.is_some();
    let supplied_hypotheses = external.len().saturating_add(program_hypotheses.len());
    let bounded = supplied_hypotheses <= MAX_HYPOTHESES;
    let programs = if valid && bounded {
        program_hypotheses
            .iter()
            .map(|h| {
                let program_sha256 = serde_json::to_vec(h)
                    .map(|x| Digest::of(&x).to_hex())
                    .unwrap_or_default();
                let result = h.solve(q, p).and_then(|c| {
                    h.verify(q, p, &c)?;
                    Ok(c)
                });
                match result {
                    Ok(c) => ProgramReceipt {
                        program_sha256,
                        error: None,
                        arithmetic: Some(c),
                    },
                    Err(e) => ProgramReceipt {
                        program_sha256,
                        error: Some(e),
                        arithmetic: None,
                    },
                }
            })
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let verified_programs = programs.iter().filter(|x| x.arithmetic.is_some()).count();
    let hypotheses = if valid && bounded {
        external
            .iter()
            .map(|h| examine(q, p, h))
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let scoped = hypotheses.iter().filter(|h| h.source_scope_checked).count();
    let compiled = hypotheses
        .iter()
        .filter(|h| !h.components.is_empty())
        .count();
    let solved = hypotheses.iter().filter(|h| h.arithmetic.is_some()).count()
        + verified_programs
        + synthesized
        + analogy_count;
    let semantic_transfer_supported =
        valid && bounded && super::transfer::goal_reference(q, p).is_ok();
    let mut semantic_goals = Vec::new();
    let mut goal_contrasts = Vec::new();
    if valid && bounded {
        for h in program_hypotheses.iter().take(MAX_HYPOTHESES) {
            goal_contrasts.push(super::contrast::goal(q, p, h));
        }
        if let Some(s) = &synthesis {
            for z in &s.proposals {
                goal_contrasts.push(super::contrast::goal(q, p, &z.program));
            }
        }
    }
    if semantic_transfer_supported {
        for h in program_hypotheses.iter().take(MAX_HYPOTHESES) {
            if let Ok(receipt) = super::semantic_transfer::verify_goal(q, p, h) {
                semantic_goals.push(receipt);
            }
        }
        if let Some(s) = &synthesis {
            for z in &s.proposals {
                if let Ok(receipt) = super::semantic_transfer::verify_goal(q, p, &z.program) {
                    semantic_goals.push(receipt);
                }
            }
        }
    }
    if semantic_transfer_supported {
        if let Some(a) = &analogical {
            for z in &a.proposals {
                if let Ok(receipt) = super::semantic_transfer::verify_goal(q, p, &z.program) {
                    semantic_goals.push(receipt);
                }
            }
        }
    }
    let mut output_units = Vec::new();
    if target_unit.is_some() && bounded {
        for (h, r) in program_hypotheses.iter().zip(&programs) {
            if let Some(c) = &r.arithmetic {
                if let Ok(unit) = super::output_unit::verify(q, p, h, c) {
                    output_units.push(unit);
                }
            }
        }
        if let Some(s) = &synthesis {
            for z in &s.proposals {
                if let Ok(unit) = super::output_unit::verify(q, p, &z.program, &z.certificate) {
                    output_units.push(unit);
                }
            }
        }
        if let Some(a) = &analogical {
            for z in &a.proposals {
                if let Ok(unit) = super::output_unit::verify(q, p, &z.program, &z.certificate) {
                    output_units.push(unit);
                }
            }
        }
    }
    let arbitration = super::arbitration::review(q, p, &semantic_goals);
    let has_agreement = arbitration.decision == super::arbitration::Decision::ReferenceConsensus;
    let component_count: usize = hypotheses.iter().map(|h| h.components.len()).sum();
    let stages = vec![
        receipt(
            Comprehension,
            if valid { Candidate } else { Blocked },
            "source segmentation observed; meaning not certified",
            usize::from(valid),
        ),
        receipt(
            Quantities,
            if valid { Candidate } else { Blocked },
            "explicit lexical inventory and implicit conversion hypotheses; no arbitrary constants",
            count + implicit_count + rate_hypotheses.len(),
        ),
        receipt(
            Disambiguation,
            if valid { Candidate } else { Blocked },
            "unknown spans and ambiguity links preserved; no semantic disambiguation",
            unresolved + ambiguity_count,
        ),
        receipt(
            EntitiesUnitsTime,
            if valid { Candidate } else { Blocked },
            "lexical entity and unit proposals only",
            source.as_ref().map_or(0, |x| {
                x.candidates
                    .iter()
                    .filter(|c| c.candidate.is_some())
                    .count()
            }),
        ),
        receipt(
            Objective,
            if goal_count + goal_votes > 0 { Candidate } else { Blocked },
            "source-linked target alternatives and optional learned dimension hypotheses; not semantically verified",
            goal_count + goal_votes,
        ),
        receipt(
            Relations,
            if scoped+graph_edges>0 { Candidate } else { Blocked },
            "source-linked event and role graph; external relation scope checked; direction not certified",
            scoped+graph_edges,
        ),
        receipt(
            Formalism,
            if compiled + verified_programs + synthesized + analogy_count > 0 {
                Checked
            } else {
                Blocked
            },
            "bounded affine and typed expression alternatives; formalism selection not learned",
            compiled + verified_programs + synthesized + analogy_count,
        ),
        receipt(
            Decomposition,
            if compiled + verified_programs + synthesized + analogy_count > 0 {
                Checked
            } else {
                Blocked
            },
            "all affine components retained; expression reachability validated",
            component_count + verified_programs + synthesized + analogy_count,
        ),
        receipt(
            Synthesis,
            if synthesized + analogy_count > 0 { Candidate } else { Blocked },
            if analogy_count>0 {"source-only analogical program memory and bounded native alternatives"} else if synthesize && synthesized > 0 {
                "native source-grounded typed proposals; structural ranking only"
            } else if synthesize {
                "native synthesis attempted; no qualified proposals"
            } else if bounded {
                "external hypotheses only; no native autonomous synthesis"
            } else {
                "hypothesis budget exceeded"
            },
            hypotheses.len() + programs.len() + synthesized + analogy_count,
        ),
        receipt(
            SelectionStop,
            Blocked,
            "no qualified learned goal, ranking or stopping authority",
            0,
        ),
        receipt(
            Execution,
            if solved > 0 { Checked } else { Blocked },
            "exact rational solve; no claim of ANF execution",
            solved,
        ),
        receipt(
            Verification,
            if !semantic_goals.is_empty() {
                Checked
            } else if solved > 0 {
                Candidate
            } else {
                Blocked
            },
            if !semantic_goals.is_empty() {
                "target-specific transfer witness checked; broader semantics not qualified"
            } else if !output_units.is_empty() {
                "arithmetic and explicit target-unit compatibility checked; semantic proof absent"
            } else {
                "arithmetic certificate replayed; independent semantic proof absent"
            },
            if semantic_goals.is_empty() {
                solved
            } else {
                semantic_goals.len()
            },
        ),
        receipt(
            ArbitrationLearning,
            if has_agreement { Candidate } else { Blocked },
            if has_agreement {
                "verified narrow goal agreement, research only; no persistent learning"
            } else {
                "research trace only; no answer admission or persistent update"
            },
            arbitration.supporting_programs.len(),
        ),
    ];
    PipelineReport {
        schema: "sml-numeric-pipeline-audit/v1",
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        stages,
        source,
        implicit_conversions,
        rate_hypotheses,
        hypotheses,
        ambiguity,
        programs,
        synthesis,
        semantic_goals,
        goal_contrasts,
        semantic_transfer_supported,
        goal_inventory,
        goal_contract,
        goal_binding,
        coupled_total,
        comparison_ledger,
        comparison_reference,
        shadow_answer,
        relation_algebra,
        source_graph,
        goal_dependencies,
        relation_frames,
        sbg_audit,
        local_role_audit,
        event_ledger,
        predicate_ledger,
        supplied_hypotheses,
        hypothesis_budget_exceeded: !bounded,
        target_unit,
        goal_dimension,
        output_units,
        analogical,
        arbitration,
        admissible: false,
    }
}

#[cfg(test)]
mod temporal_source_raccord_tests {
    use super::*;
    #[test]
    fn opt_in_preserves_actual_default_pipeline_and_returns_witnesses() {
        let q = "At 3:30pm, how long is a meeting?";
        let p = "The meeting lasts half an hour.";
        let reference = audit(q, p, &[]);
        let off = audit_with_temporal_source(q, p, &[], false);
        let on = audit_with_temporal_source(q, p, &[], true);
        assert!(off.temporal.is_none() && !off.source_refused);
        assert_eq!(
            serde_json::to_value(&reference).unwrap(),
            serde_json::to_value(&off.baseline).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&reference).unwrap(),
            serde_json::to_value(&on.baseline).unwrap()
        );
        let inventory = on.temporal.unwrap();
        assert!(inventory
            .candidates
            .iter()
            .any(|c| c.kind == "hour24" && c.exact_value == "15"));
        assert!(inventory
            .candidates
            .iter()
            .any(|c| c.kind == "duration_minute" && c.exact_value == "30"));
        assert!(!inventory.answer_admissible && !inventory.semantic_role_certified);
        super::super::temporal_source::verify(q, p, &inventory).unwrap();
        use super::super::temporal_bundle::{Kind, Match, Requirement};
        let req = vec![vec![
            Requirement {
                kind: Kind::Hour12,
                value: Some("3".into()),
            },
            Requirement {
                kind: Kind::ClockMinute,
                value: Some("30".into()),
            },
            Requirement {
                kind: Kind::Meridiem,
                value: Some("1".into()),
            },
        ]];
        assert!(matches!(
            super::super::temporal_source::coherent_support(q, p, &inventory, &req).unwrap(),
            Match::Unique(_)
        ));
        assert_eq!(on.baseline.admissible, reference.admissible);
    }
}
