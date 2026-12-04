//! Fail-closed coordination contract for the CSP / V888-BOOL consumer handoff.
//!
//! This module does not implement a connectome simulator and does not qualify a
//! V888-derived topology. It encodes the evidence boundaries required by
//! SML-GENIUS issue #59 before a future V888-BOOL-4.0 consumer experiment may
//! be admitted.

use core::fmt;

pub const V888_BOOL_STRATEGY_REVISION: &str = "2026-09-22.1";
pub const V888_BOOL_STRATEGY_COMMIT: &str = "7f8f08e764dd5f36688533e9f7e7fb2f290f6e17";
pub const V888_BOOL_HANDOFF_STAGE: &str = "V888-BOOL-4.0";
pub const V888_BOOL_INTERFACE_ID: &str = "sml.v888-bool-handoff.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCountKind {
    MetadataNodes,
    DirectedPairs,
    Contacts,
    RawRecords,
}

impl SourceCountKind {
    const fn bit(self) -> u8 {
        match self {
            Self::MetadataNodes => 1,
            Self::DirectedPairs => 2,
            Self::Contacts => 4,
            Self::RawRecords => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceCount {
    pub kind: SourceCountKind,
    pub value: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceScope<'a> {
    pub scope_id: &'a str,
    pub artifact_sha256: &'a str,
    pub counts: &'a [SourceCount],
}

impl SourceScope<'_> {
    pub fn validate(self) -> Result<(), V888ContractError> {
        if self.scope_id.is_empty() {
            return Err(V888ContractError::MissingSourceScope);
        }
        if self.scope_id.trim() != self.scope_id || self.scope_id.chars().any(char::is_control) {
            return Err(V888ContractError::InvalidSourceScope);
        }
        if !is_lower_hex(self.artifact_sha256, 64) {
            return Err(V888ContractError::InvalidSourceArtifactSha256);
        }
        if self.counts.is_empty() {
            return Err(V888ContractError::MissingScopedCounts);
        }

        let mut seen = 0_u8;
        for count in self.counts {
            if count.value == 0 {
                return Err(V888ContractError::ZeroScopedCount(count.kind));
            }
            let bit = count.kind.bit();
            if seen & bit != 0 {
                return Err(V888ContractError::DuplicateScopedCount(count.kind));
            }
            seen |= bit;
        }

        let required = SourceCountKind::MetadataNodes.bit() | SourceCountKind::DirectedPairs.bit();
        if seen & required != required {
            return Err(V888ContractError::MissingExecutableGraphCounts);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DelayedXorProtocol {
    pub delay_steps: u32,
    pub bounded_readout_bits: u32,
    pub fixed_recurrence: bool,
    pub exact_sequential_logic_control: bool,
    pub no_reservoir_control: bool,
    pub topology_matched_control: bool,
    pub simplified_lif_rail: bool,
    pub integer_event_rail: bool,
    pub boolean_recurrent_rail: bool,
    pub hidden_input_history: bool,
    pub cross_trial_state_leakage: bool,
}

impl DelayedXorProtocol {
    pub fn validate(self) -> Result<(), V888ContractError> {
        if self.delay_steps == 0 {
            return Err(V888ContractError::ZeroDelay);
        }
        if self.bounded_readout_bits == 0 {
            return Err(V888ContractError::UnboundedReadout);
        }
        if !self.fixed_recurrence {
            return Err(V888ContractError::RecurrenceNotFrozen);
        }
        if !self.exact_sequential_logic_control
            || !self.no_reservoir_control
            || !self.topology_matched_control
        {
            return Err(V888ContractError::MissingDelayedXorControl);
        }
        if !self.simplified_lif_rail || !self.integer_event_rail || !self.boolean_recurrent_rail {
            return Err(V888ContractError::MissingDynamicsRail);
        }
        if self.hidden_input_history {
            return Err(V888ContractError::HiddenInputHistory);
        }
        if self.cross_trial_state_leakage {
            return Err(V888ContractError::CrossTrialStateLeakage);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandoffAblations {
    pub graph_only: bool,
    pub existing_router_only: bool,
    pub hybrid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExistingStackReuse {
    pub gf2_anf: bool,
    pub bounded_memory: bool,
    pub routing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndependentValidation {
    pub scirust_executable_graph_qualified: bool,
    pub sml_quality_qualified: bool,
    pub sml_resource_qualified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V888BoolHandoff<'a> {
    pub stage: &'a str,
    pub strategy_revision: &'a str,
    pub strategy_commit: &'a str,
    pub rust_interface_id: &'a str,
    pub rust_source_commit: &'a str,
    pub graph_artifact_sha256: &'a str,
    pub source: SourceScope<'a>,
    pub ablations: HandoffAblations,
    pub existing_stack: ExistingStackReuse,
    pub validation: IndependentValidation,
    pub max_memory_bytes: u64,
    pub max_readout_bits: u32,
    pub hidden_input_history_bypass: bool,
    pub raw_v888_inference_dependency: bool,
    pub protected_final_access: bool,
    pub model_promotion_requested: bool,
    pub default_runtime_policy_change: bool,
}

impl V888BoolHandoff<'_> {
    pub fn validate(self) -> Result<(), V888ContractError> {
        if self.stage != V888_BOOL_HANDOFF_STAGE {
            return Err(V888ContractError::WrongHandoffStage);
        }
        if self.strategy_revision != V888_BOOL_STRATEGY_REVISION
            || self.strategy_commit != V888_BOOL_STRATEGY_COMMIT
        {
            return Err(V888ContractError::WrongStrategyIdentity);
        }
        if self.rust_interface_id != V888_BOOL_INTERFACE_ID {
            return Err(V888ContractError::WrongRustInterfaceIdentity);
        }
        if !is_lower_hex(self.rust_source_commit, 40) {
            return Err(V888ContractError::InvalidRustSourceCommit);
        }
        if !is_lower_hex(self.graph_artifact_sha256, 64) {
            return Err(V888ContractError::InvalidGraphArtifactSha256);
        }
        self.source.validate()?;

        if !self.ablations.graph_only
            || !self.ablations.existing_router_only
            || !self.ablations.hybrid
        {
            return Err(V888ContractError::MissingHandoffAblation);
        }
        if !self.existing_stack.gf2_anf
            || !self.existing_stack.bounded_memory
            || !self.existing_stack.routing
        {
            return Err(V888ContractError::ExistingBooleanStackNotReused);
        }
        if self.max_memory_bytes == 0 || self.max_readout_bits == 0 {
            return Err(V888ContractError::MissingBoundedResources);
        }
        if self.hidden_input_history_bypass {
            return Err(V888ContractError::HiddenInputHistory);
        }
        if self.raw_v888_inference_dependency {
            return Err(V888ContractError::RawV888InferenceDependency);
        }
        if !self.validation.scirust_executable_graph_qualified {
            return Err(V888ContractError::SciRustGraphGateOpen);
        }
        if !self.validation.sml_quality_qualified || !self.validation.sml_resource_qualified {
            return Err(V888ContractError::IndependentSmlValidationMissing);
        }
        if self.protected_final_access {
            return Err(V888ContractError::ProtectedFinalAccess);
        }
        if self.model_promotion_requested {
            return Err(V888ContractError::ModelPromotionRequested);
        }
        if self.default_runtime_policy_change {
            return Err(V888ContractError::DefaultRuntimePolicyChange);
        }
        Ok(())
    }
}

/// Versioned SciRust interface that produces the executable V888 graph.
pub const SCIRUST_V888_EXECUTABLE_GRAPH_CONTRACT: &str = "scirust.banc-v888.executable-graph/v1";

/// Pinned evidence record of the SciRust executable-graph gate (scirust #1520).
///
/// This mirrors `scirust_graph::v888_executable::BANC_V888_BOOL01_QUALIFICATION`
/// plus the identity of the merged, Thor-reproduced consumer contract. SML does
/// not depend on SciRust at build time and never reads raw V888 data: it only
/// binds a handoff to these exact identities and counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SciRustGraphQualification {
    pub contract: &'static str,
    pub scirust_issue: u32,
    pub scirust_pull_request: u32,
    /// Merge commit of the consumer contract on SciRust `master`.
    pub scirust_merge_commit: &'static str,
    /// Exact head on which the Thor reproduction gate ran green.
    pub qualifying_head_commit: &'static str,
    /// Thor workflow run that re-produced the graph and re-validated it.
    pub thor_gate_run: u64,
    /// Original V888-BOOL-0.1 source-qualification run and producer commit.
    pub source_run: u64,
    pub producer_commit: &'static str,
    pub metadata_sha256: &'static str,
    pub edgelist_sha256: &'static str,
    pub raw_synapses_sha256: &'static str,
    /// Raw SHA-256 of the canonical `V8CSR001` graph bytes.
    pub graph_sha256: &'static str,
    pub node_map_sha256: &'static str,
    pub graph_bytes: u64,
    pub metadata_nodes: u64,
    pub directed_pairs: u64,
    pub contacts: u64,
    pub raw_records: u64,
}

/// SciRust #1520, closed by PR #1521 on 2026-10-04 after the exact-head Thor
/// gate (run 37219779463) reproduced the graph from the frozen BANC v888 inputs.
pub const SCIRUST_1520_QUALIFICATION: SciRustGraphQualification = SciRustGraphQualification {
    contract: SCIRUST_V888_EXECUTABLE_GRAPH_CONTRACT,
    scirust_issue: 1520,
    scirust_pull_request: 1521,
    scirust_merge_commit: "f52853dce375612bf0c4af1bd186168b7b152e22",
    qualifying_head_commit: "d8aaa861e8f121e581ed2ca89587debb4fe763b6",
    thor_gate_run: 37_219_779_463,
    source_run: 35_717_145_115,
    producer_commit: "d61ffb6a79ebe975c1d867ad1a728fd01126fde0",
    metadata_sha256: "86ccf5df0c67419f8c5f43e93a7ed38d23a080e9f7fde26737290252f3780098",
    edgelist_sha256: "8c296e946f3c69a8c7222f30ad75fa8a98eeb189124fec6df829c9125f4be64b",
    raw_synapses_sha256: "0dfb5cf89ba156d076beab2da38d87eaa63dcbe45d76f86b108570fb5b961dd0",
    graph_sha256: "385111a69cc8a1d748c0bdfd9b0b738c51fe83cde98f45762553435a2d15a2a4",
    node_map_sha256: "eaa481b3aef42f63fb9e2e8f9c27d1405c073c54d11cbcd656ca9432904f425a",
    graph_bytes: 166_466_540,
    metadata_nodes: 188_508,
    directed_pairs: 13_620_865,
    contacts: 42_309_621,
    raw_records: 198_816_365,
};

impl SciRustGraphQualification {
    /// Check that the record itself is well formed (canonical hashes, non-zero
    /// counts, contacts at least directed pairs, raw records at least contacts).
    pub fn validate(self) -> Result<(), V888ContractError> {
        if self.contract != SCIRUST_V888_EXECUTABLE_GRAPH_CONTRACT {
            return Err(V888ContractError::SciRustQualificationInvalid);
        }
        let commits = [
            self.scirust_merge_commit,
            self.qualifying_head_commit,
            self.producer_commit,
        ];
        let digests = [
            self.metadata_sha256,
            self.edgelist_sha256,
            self.raw_synapses_sha256,
            self.graph_sha256,
            self.node_map_sha256,
        ];
        if commits.iter().any(|c| !is_lower_hex(c, 40))
            || digests.iter().any(|d| !is_lower_hex(d, 64))
        {
            return Err(V888ContractError::SciRustQualificationInvalid);
        }
        if self.scirust_issue == 0
            || self.scirust_pull_request == 0
            || self.thor_gate_run == 0
            || self.source_run == 0
            || self.graph_bytes == 0
            || self.metadata_nodes == 0
            || self.directed_pairs == 0
            || self.contacts < self.directed_pairs
            || self.raw_records < self.contacts
        {
            return Err(V888ContractError::SciRustQualificationInvalid);
        }
        Ok(())
    }

    /// Exact audited value for one typed scope.
    pub const fn expected_count(self, kind: SourceCountKind) -> u64 {
        match kind {
            SourceCountKind::MetadataNodes => self.metadata_nodes,
            SourceCountKind::DirectedPairs => self.directed_pairs,
            SourceCountKind::Contacts => self.contacts,
            SourceCountKind::RawRecords => self.raw_records,
        }
    }

    /// Whether `sha256` names one of the frozen source artifacts of this scope.
    pub fn is_source_artifact(self, sha256: &str) -> bool {
        [
            self.metadata_sha256,
            self.edgelist_sha256,
            self.raw_synapses_sha256,
            self.graph_sha256,
        ]
        .contains(&sha256)
    }
}

impl V888BoolHandoff<'_> {
    /// Validate the handoff and bind it to an exact SciRust graph qualification.
    ///
    /// On top of [`Self::validate`], the self-declared
    /// `scirust_executable_graph_qualified` flag must be backed by evidence:
    /// the graph artifact SHA-256 must be the qualified `V8CSR001` digest, the
    /// source scope must name one of the frozen source artifacts, and every
    /// typed count supplied must equal the audited value for that scope.
    /// A mismatch is reported, never reconciled.
    pub fn validate_bound_to(
        self,
        qualification: SciRustGraphQualification,
    ) -> Result<(), V888ContractError> {
        qualification.validate()?;
        self.validate()?;
        if self.graph_artifact_sha256 != qualification.graph_sha256 {
            return Err(V888ContractError::SciRustGraphIdentityMismatch);
        }
        if !qualification.is_source_artifact(self.source.artifact_sha256) {
            return Err(V888ContractError::SciRustSourceArtifactMismatch);
        }
        for count in self.source.counts {
            if count.value != qualification.expected_count(count.kind) {
                return Err(V888ContractError::SciRustGraphCountMismatch(count.kind));
            }
        }
        Ok(())
    }
}

fn is_lower_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum V888ContractError {
    MissingSourceScope,
    InvalidSourceScope,
    InvalidSourceArtifactSha256,
    MissingScopedCounts,
    ZeroScopedCount(SourceCountKind),
    DuplicateScopedCount(SourceCountKind),
    MissingExecutableGraphCounts,
    ZeroDelay,
    UnboundedReadout,
    RecurrenceNotFrozen,
    MissingDelayedXorControl,
    MissingDynamicsRail,
    HiddenInputHistory,
    CrossTrialStateLeakage,
    WrongHandoffStage,
    WrongStrategyIdentity,
    WrongRustInterfaceIdentity,
    InvalidRustSourceCommit,
    InvalidGraphArtifactSha256,
    MissingHandoffAblation,
    ExistingBooleanStackNotReused,
    MissingBoundedResources,
    RawV888InferenceDependency,
    SciRustGraphGateOpen,
    IndependentSmlValidationMissing,
    ProtectedFinalAccess,
    ModelPromotionRequested,
    DefaultRuntimePolicyChange,
    SciRustQualificationInvalid,
    SciRustGraphIdentityMismatch,
    SciRustSourceArtifactMismatch,
    SciRustGraphCountMismatch(SourceCountKind),
}

impl fmt::Display for V888ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for V888ContractError {}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNTS: [SourceCount; 4] = [
        SourceCount {
            kind: SourceCountKind::MetadataNodes,
            value: 188_508,
        },
        SourceCount {
            kind: SourceCountKind::DirectedPairs,
            value: 13_620_865,
        },
        SourceCount {
            kind: SourceCountKind::Contacts,
            value: 42_309_621,
        },
        SourceCount {
            kind: SourceCountKind::RawRecords,
            value: 198_816_365,
        },
    ];

    fn source() -> SourceScope<'static> {
        SourceScope {
            scope_id: "banc-v888-detector-v3-audited-scope",
            artifact_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            counts: &COUNTS,
        }
    }

    fn handoff() -> V888BoolHandoff<'static> {
        V888BoolHandoff {
            stage: V888_BOOL_HANDOFF_STAGE,
            strategy_revision: V888_BOOL_STRATEGY_REVISION,
            strategy_commit: V888_BOOL_STRATEGY_COMMIT,
            rust_interface_id: V888_BOOL_INTERFACE_ID,
            rust_source_commit: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            graph_artifact_sha256:
                "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            source: source(),
            ablations: HandoffAblations {
                graph_only: true,
                existing_router_only: true,
                hybrid: true,
            },
            existing_stack: ExistingStackReuse {
                gf2_anf: true,
                bounded_memory: true,
                routing: true,
            },
            validation: IndependentValidation {
                scirust_executable_graph_qualified: true,
                sml_quality_qualified: true,
                sml_resource_qualified: true,
            },
            max_memory_bytes: 64 * 1024 * 1024,
            max_readout_bits: 4096,
            hidden_input_history_bypass: false,
            raw_v888_inference_dependency: false,
            protected_final_access: false,
            model_promotion_requested: false,
            default_runtime_policy_change: false,
        }
    }

    #[test]
    fn scoped_source_counts_keep_graph_and_contact_semantics_distinct() {
        source().validate().unwrap();

        let duplicate = [
            SourceCount {
                kind: SourceCountKind::MetadataNodes,
                value: 1,
            },
            SourceCount {
                kind: SourceCountKind::DirectedPairs,
                value: 2,
            },
            SourceCount {
                kind: SourceCountKind::DirectedPairs,
                value: 3,
            },
        ];
        let invalid = SourceScope {
            scope_id: "duplicate-directed-pairs",
            artifact_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            counts: &duplicate,
        };
        assert_eq!(
            invalid.validate(),
            Err(V888ContractError::DuplicateScopedCount(
                SourceCountKind::DirectedPairs
            ))
        );
    }

    #[test]
    fn source_scope_rejects_noncanonical_identifiers() {
        let mut missing = source();
        missing.scope_id = "";
        assert_eq!(
            missing.validate(),
            Err(V888ContractError::MissingSourceScope)
        );

        let mut internal = source();
        internal.scope_id = "scope with internal spaces";
        assert_eq!(internal.validate(), Ok(()));

        for scope_id in [
            " ",
            "\t",
            " leading",
            "trailing ",
            "embedded\0control",
            "line\nbreak",
        ] {
            let mut malformed = source();
            malformed.scope_id = scope_id;
            assert_eq!(
                malformed.validate(),
                Err(V888ContractError::InvalidSourceScope),
                "{scope_id:?}"
            );
        }
    }

    #[test]
    fn delayed_xor_requires_controls_rails_and_no_hidden_history() {
        let protocol = DelayedXorProtocol {
            delay_steps: 4,
            bounded_readout_bits: 256,
            fixed_recurrence: true,
            exact_sequential_logic_control: true,
            no_reservoir_control: true,
            topology_matched_control: true,
            simplified_lif_rail: true,
            integer_event_rail: true,
            boolean_recurrent_rail: true,
            hidden_input_history: false,
            cross_trial_state_leakage: false,
        };
        protocol.validate().unwrap();

        assert_eq!(
            DelayedXorProtocol {
                hidden_input_history: true,
                ..protocol
            }
            .validate(),
            Err(V888ContractError::HiddenInputHistory)
        );
        assert_eq!(
            DelayedXorProtocol {
                boolean_recurrent_rail: false,
                ..protocol
            }
            .validate(),
            Err(V888ContractError::MissingDynamicsRail)
        );
    }

    #[test]
    fn v888_bool_4_handoff_requires_all_ablation_and_validation_gates() {
        handoff().validate().unwrap();

        assert_eq!(
            V888BoolHandoff {
                validation: IndependentValidation {
                    scirust_executable_graph_qualified: false,
                    ..handoff().validation
                },
                ..handoff()
            }
            .validate(),
            Err(V888ContractError::SciRustGraphGateOpen)
        );

        assert_eq!(
            V888BoolHandoff {
                raw_v888_inference_dependency: true,
                ..handoff()
            }
            .validate(),
            Err(V888ContractError::RawV888InferenceDependency)
        );

        assert_eq!(
            V888BoolHandoff {
                ablations: HandoffAblations {
                    hybrid: false,
                    ..handoff().ablations
                },
                ..handoff()
            }
            .validate(),
            Err(V888ContractError::MissingHandoffAblation)
        );
    }

    #[test]
    fn source_scope_rejects_noncanonical_hashes_and_missing_counts() {
        for sha in [
            "",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "gaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            " aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            let mut bad = source();
            bad.artifact_sha256 = sha;
            assert_eq!(
                bad.validate(),
                Err(V888ContractError::InvalidSourceArtifactSha256),
                "{sha:?}"
            );
        }

        let mut empty = source();
        empty.counts = &[];
        assert_eq!(
            empty.validate(),
            Err(V888ContractError::MissingScopedCounts)
        );

        let zero = [
            SourceCount {
                kind: SourceCountKind::MetadataNodes,
                value: 1,
            },
            SourceCount {
                kind: SourceCountKind::Contacts,
                value: 0,
            },
        ];
        let mut zero_scope = source();
        zero_scope.counts = &zero;
        assert_eq!(
            zero_scope.validate(),
            Err(V888ContractError::ZeroScopedCount(
                SourceCountKind::Contacts
            ))
        );

        // Contacts and raw records must not substitute for executable graph counts.
        let no_pairs = [
            SourceCount {
                kind: SourceCountKind::MetadataNodes,
                value: 1,
            },
            SourceCount {
                kind: SourceCountKind::Contacts,
                value: 2,
            },
            SourceCount {
                kind: SourceCountKind::RawRecords,
                value: 3,
            },
        ];
        let mut no_pairs_scope = source();
        no_pairs_scope.counts = &no_pairs;
        assert_eq!(
            no_pairs_scope.validate(),
            Err(V888ContractError::MissingExecutableGraphCounts)
        );
        let no_nodes = [SourceCount {
            kind: SourceCountKind::DirectedPairs,
            value: 1,
        }];
        let mut no_nodes_scope = source();
        no_nodes_scope.counts = &no_nodes;
        assert_eq!(
            no_nodes_scope.validate(),
            Err(V888ContractError::MissingExecutableGraphCounts)
        );
    }

    #[test]
    fn delayed_xor_rejects_every_missing_bound_control_and_leak() {
        let ok = DelayedXorProtocol {
            delay_steps: 1,
            bounded_readout_bits: 1,
            fixed_recurrence: true,
            exact_sequential_logic_control: true,
            no_reservoir_control: true,
            topology_matched_control: true,
            simplified_lif_rail: true,
            integer_event_rail: true,
            boolean_recurrent_rail: true,
            hidden_input_history: false,
            cross_trial_state_leakage: false,
        };
        ok.validate().unwrap();
        let cases = [
            (
                DelayedXorProtocol {
                    delay_steps: 0,
                    ..ok
                },
                V888ContractError::ZeroDelay,
            ),
            (
                DelayedXorProtocol {
                    bounded_readout_bits: 0,
                    ..ok
                },
                V888ContractError::UnboundedReadout,
            ),
            (
                DelayedXorProtocol {
                    fixed_recurrence: false,
                    ..ok
                },
                V888ContractError::RecurrenceNotFrozen,
            ),
            (
                DelayedXorProtocol {
                    exact_sequential_logic_control: false,
                    ..ok
                },
                V888ContractError::MissingDelayedXorControl,
            ),
            (
                DelayedXorProtocol {
                    no_reservoir_control: false,
                    ..ok
                },
                V888ContractError::MissingDelayedXorControl,
            ),
            (
                DelayedXorProtocol {
                    topology_matched_control: false,
                    ..ok
                },
                V888ContractError::MissingDelayedXorControl,
            ),
            (
                DelayedXorProtocol {
                    simplified_lif_rail: false,
                    ..ok
                },
                V888ContractError::MissingDynamicsRail,
            ),
            (
                DelayedXorProtocol {
                    integer_event_rail: false,
                    ..ok
                },
                V888ContractError::MissingDynamicsRail,
            ),
            (
                DelayedXorProtocol {
                    cross_trial_state_leakage: true,
                    ..ok
                },
                V888ContractError::CrossTrialStateLeakage,
            ),
        ];
        for (protocol, expected) in cases {
            assert_eq!(protocol.validate(), Err(expected), "{protocol:?}");
        }
    }

    #[test]
    fn v888_bool_4_handoff_rejects_every_identity_and_policy_violation() {
        let h = handoff();
        let cases = [
            (
                V888BoolHandoff {
                    stage: "V888-BOOL-3.0",
                    ..h
                },
                V888ContractError::WrongHandoffStage,
            ),
            (
                V888BoolHandoff {
                    strategy_revision: "2026-09-22.2",
                    ..h
                },
                V888ContractError::WrongStrategyIdentity,
            ),
            (
                V888BoolHandoff {
                    strategy_commit: "7f8f08e764dd5f36688533e9f7e7fb2f290f6e18",
                    ..h
                },
                V888ContractError::WrongStrategyIdentity,
            ),
            (
                V888BoolHandoff {
                    rust_interface_id: "sml.v888-bool-handoff.v2",
                    ..h
                },
                V888ContractError::WrongRustInterfaceIdentity,
            ),
            (
                V888BoolHandoff {
                    rust_source_commit: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
                    ..h
                },
                V888ContractError::InvalidRustSourceCommit,
            ),
            (
                V888BoolHandoff {
                    rust_source_commit: "bbbbbbb",
                    ..h
                },
                V888ContractError::InvalidRustSourceCommit,
            ),
            (
                V888BoolHandoff {
                    graph_artifact_sha256: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    ..h
                },
                V888ContractError::InvalidGraphArtifactSha256,
            ),
            (
                V888BoolHandoff {
                    source: SourceScope {
                        scope_id: "",
                        ..h.source
                    },
                    ..h
                },
                V888ContractError::MissingSourceScope,
            ),
            (
                V888BoolHandoff {
                    ablations: HandoffAblations {
                        graph_only: false,
                        ..h.ablations
                    },
                    ..h
                },
                V888ContractError::MissingHandoffAblation,
            ),
            (
                V888BoolHandoff {
                    ablations: HandoffAblations {
                        existing_router_only: false,
                        ..h.ablations
                    },
                    ..h
                },
                V888ContractError::MissingHandoffAblation,
            ),
            (
                V888BoolHandoff {
                    existing_stack: ExistingStackReuse {
                        gf2_anf: false,
                        ..h.existing_stack
                    },
                    ..h
                },
                V888ContractError::ExistingBooleanStackNotReused,
            ),
            (
                V888BoolHandoff {
                    existing_stack: ExistingStackReuse {
                        bounded_memory: false,
                        ..h.existing_stack
                    },
                    ..h
                },
                V888ContractError::ExistingBooleanStackNotReused,
            ),
            (
                V888BoolHandoff {
                    existing_stack: ExistingStackReuse {
                        routing: false,
                        ..h.existing_stack
                    },
                    ..h
                },
                V888ContractError::ExistingBooleanStackNotReused,
            ),
            (
                V888BoolHandoff {
                    max_memory_bytes: 0,
                    ..h
                },
                V888ContractError::MissingBoundedResources,
            ),
            (
                V888BoolHandoff {
                    max_readout_bits: 0,
                    ..h
                },
                V888ContractError::MissingBoundedResources,
            ),
            (
                V888BoolHandoff {
                    hidden_input_history_bypass: true,
                    ..h
                },
                V888ContractError::HiddenInputHistory,
            ),
            (
                V888BoolHandoff {
                    validation: IndependentValidation {
                        sml_quality_qualified: false,
                        ..h.validation
                    },
                    ..h
                },
                V888ContractError::IndependentSmlValidationMissing,
            ),
            (
                V888BoolHandoff {
                    validation: IndependentValidation {
                        sml_resource_qualified: false,
                        ..h.validation
                    },
                    ..h
                },
                V888ContractError::IndependentSmlValidationMissing,
            ),
            (
                V888BoolHandoff {
                    protected_final_access: true,
                    ..h
                },
                V888ContractError::ProtectedFinalAccess,
            ),
            (
                V888BoolHandoff {
                    model_promotion_requested: true,
                    ..h
                },
                V888ContractError::ModelPromotionRequested,
            ),
            (
                V888BoolHandoff {
                    default_runtime_policy_change: true,
                    ..h
                },
                V888ContractError::DefaultRuntimePolicyChange,
            ),
        ];
        for (candidate, expected) in cases {
            assert_eq!(candidate.validate(), Err(expected), "{expected:?}");
        }
    }

    fn bound_handoff() -> V888BoolHandoff<'static> {
        V888BoolHandoff {
            graph_artifact_sha256: SCIRUST_1520_QUALIFICATION.graph_sha256,
            source: SourceScope {
                scope_id: "banc-v888-detector-v3-metadata-induced",
                artifact_sha256: SCIRUST_1520_QUALIFICATION.raw_synapses_sha256,
                counts: &COUNTS,
            },
            ..handoff()
        }
    }

    #[test]
    fn pinned_scirust_1520_record_is_well_formed() {
        assert_eq!(SCIRUST_1520_QUALIFICATION.validate(), Ok(()));
        for count in COUNTS {
            assert_eq!(
                SCIRUST_1520_QUALIFICATION.expected_count(count.kind),
                count.value
            );
        }
    }

    #[test]
    fn handoff_binds_to_exact_scirust_graph_qualification() {
        assert_eq!(
            bound_handoff().validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Ok(())
        );
        // Only the two executable-graph scopes are mandatory.
        let partial = V888BoolHandoff {
            source: SourceScope {
                counts: &COUNTS[..2],
                ..bound_handoff().source
            },
            ..bound_handoff()
        };
        assert_eq!(
            partial.validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Ok(())
        );
    }

    #[test]
    fn scirust_binding_rejects_foreign_graph_source_and_counts() {
        assert_eq!(
            handoff().validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Err(V888ContractError::SciRustGraphIdentityMismatch)
        );
        let foreign_source = V888BoolHandoff {
            source: SourceScope {
                artifact_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                ..bound_handoff().source
            },
            ..bound_handoff()
        };
        assert_eq!(
            foreign_source.validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Err(V888ContractError::SciRustSourceArtifactMismatch)
        );
        // Swapping contacts into the directed-pair scope must not pass.
        let swapped = [
            SourceCount {
                kind: SourceCountKind::MetadataNodes,
                value: 188_508,
            },
            SourceCount {
                kind: SourceCountKind::DirectedPairs,
                value: 42_309_621,
            },
        ];
        let wrong_pairs = V888BoolHandoff {
            source: SourceScope {
                counts: &swapped,
                ..bound_handoff().source
            },
            ..bound_handoff()
        };
        assert_eq!(
            wrong_pairs.validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Err(V888ContractError::SciRustGraphCountMismatch(
                SourceCountKind::DirectedPairs
            ))
        );
        // The bound check never bypasses the base gates.
        let open_gate = V888BoolHandoff {
            validation: IndependentValidation {
                sml_quality_qualified: false,
                ..bound_handoff().validation
            },
            ..bound_handoff()
        };
        assert_eq!(
            open_gate.validate_bound_to(SCIRUST_1520_QUALIFICATION),
            Err(V888ContractError::IndependentSmlValidationMissing)
        );
    }

    #[test]
    fn malformed_scirust_record_is_rejected() {
        let truncated = SciRustGraphQualification {
            graph_sha256: "385111a6",
            ..SCIRUST_1520_QUALIFICATION
        };
        assert_eq!(
            bound_handoff().validate_bound_to(truncated),
            Err(V888ContractError::SciRustQualificationInvalid)
        );
        let inverted = SciRustGraphQualification {
            contacts: 1,
            ..SCIRUST_1520_QUALIFICATION
        };
        assert_eq!(
            inverted.validate(),
            Err(V888ContractError::SciRustQualificationInvalid)
        );
        let wrong_contract = SciRustGraphQualification {
            contract: "scirust.banc-v888.executable-graph/v0",
            ..SCIRUST_1520_QUALIFICATION
        };
        assert_eq!(
            wrong_contract.validate(),
            Err(V888ContractError::SciRustQualificationInvalid)
        );
    }
}
