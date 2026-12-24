//! Elastic native GF(2) ANF gate with a dense k<=8 fast path and a wide,
//! sparse, bit-sliced execution path. No 2^k table exists for sparse gates.
//!
//! A sparse monomial is stored as ceil(k/64) packed mask words. A compiled
//! prefix DAG shares intermediate ANDs between monomials. Its caller-owned
//! scratch is reused across 64-lane evaluations and recurrent state steps.
//! This is an execution primitive, not a fitted wide-gate learner.

use std::collections::BTreeMap;
use std::mem::size_of;

use crate::anf_large::LargeAnfGate;
use crate::anf_local::{LocalAnfError, LocalAnfGate, LocalAnfNetwork};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideAnfLimits {
    /// Explicit caller-controlled safety ceiling, not an algebraic width cap.
    pub max_fan_in: usize,
    pub max_monomials: usize,
    pub max_term_input_refs: usize,
    pub max_stored_mask_words: usize,
    pub max_prefix_nodes: usize,
}

impl WideAnfLimits {
    pub const fn new(
        max_fan_in: usize,
        max_monomials: usize,
        max_term_input_refs: usize,
        max_stored_mask_words: usize,
        max_prefix_nodes: usize,
    ) -> Self {
        Self {
            max_fan_in,
            max_monomials,
            max_term_input_refs,
            max_stored_mask_words,
            max_prefix_nodes,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WideAnfError {
    EmptyFanIn,
    BudgetExceeded,
    Allocation,
    InputOutOfRange(usize),
    DuplicateInput(usize),
    MonomialOutOfRange(usize),
    DuplicateMonomialInput(usize),
    DuplicateMonomial,
    SourceTooShort,
    ScratchTooShort,
    InvalidNetwork,
    Local(LocalAnfError),
}

impl From<LocalAnfError> for WideAnfError {
    fn from(e: LocalAnfError) -> Self {
        Self::Local(e)
    }
}

impl std::fmt::Display for WideAnfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for WideAnfError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WideAnfBackend {
    Dense,
    Sparse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PrefixNode {
    /// Node 0 is the implicit constant 1; stored nodes are numbered 1..=len.
    parent: usize,
    /// Local variable number (index into the gate's dynamic inputs).
    variable: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SparseBody {
    /// Canonical wide masks: no dense 2^k coefficients ever allocated.
    masks: Vec<Vec<u64>>,
    /// Share the AND of sorted variable prefixes between active monomials.
    nodes: Vec<PrefixNode>,
    /// Terminal node for every active monomial, including node 0 = constant.
    terminals: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Execution {
    Dense(LocalAnfGate),
    Sparse(SparseBody),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WideAnfGate {
    inputs: Vec<usize>,
    /// Cached exact global source bound; no O(k) validation in the hot loop.
    required_source_len: usize,
    active_monomials: usize,
    execution: Execution,
}

/// Conservative logical temporary payload used by the native constructor.
/// Retained gate payload, allocator metadata and B-tree node overhead are
/// accounted separately; this bounds the canonical headers, validation
/// indices and actual transition key/value payload before construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideAnfConstructionBound {
    pub temporary_bytes: usize,
    pub evaluation_scratch_words: usize,
    pub retained_payload_upper: usize,
}

fn uses_dense(fan_in: usize, term_count: usize) -> bool {
    fan_in <= crate::anf_local::LOCAL_ANF_MAX_FAN_IN && term_count >= (1usize << fan_in).div_ceil(4)
}

pub fn construction_bound(
    fan_in: usize,
    term_count: usize,
    references: usize,
    limits: WideAnfLimits,
) -> Result<WideAnfConstructionBound, WideAnfError> {
    if fan_in == 0 {
        return Err(WideAnfError::EmptyFanIn);
    }
    let mask_words = fan_in
        .div_ceil(64)
        .checked_mul(term_count)
        .ok_or(WideAnfError::BudgetExceeded)?;
    if fan_in > limits.max_fan_in
        || term_count > limits.max_monomials
        || references > limits.max_term_input_refs
        || mask_words > limits.max_stored_mask_words
    {
        return Err(WideAnfError::BudgetExceeded);
    }
    let mut temporary_bytes = fan_in
        .checked_mul(size_of::<usize>())
        .and_then(|v| {
            term_count
                .checked_mul(size_of::<Vec<usize>>())
                .and_then(|w| v.checked_add(w))
        })
        .ok_or(WideAnfError::BudgetExceeded)?;
    let evaluation_scratch_words = if uses_dense(fan_in, term_count) {
        1usize << fan_in
    } else {
        let prefix_nodes = references.min(limits.max_prefix_nodes);
        temporary_bytes = prefix_nodes
            .checked_mul(size_of::<((usize, usize), usize)>())
            .and_then(|v| temporary_bytes.checked_add(v))
            .ok_or(WideAnfError::BudgetExceeded)?;
        prefix_nodes
            .checked_add(1)
            .ok_or(WideAnfError::BudgetExceeded)?
    };
    let input_bytes = fan_in
        .checked_mul(size_of::<usize>())
        .ok_or(WideAnfError::BudgetExceeded)?;
    let retained_payload_upper = if uses_dense(fan_in, term_count) {
        input_bytes
            .checked_mul(2)
            .and_then(|v| {
                (1usize << fan_in)
                    .div_ceil(64)
                    .checked_mul(size_of::<u64>())
                    .and_then(|w| v.checked_add(w))
            })
            .ok_or(WideAnfError::BudgetExceeded)?
    } else {
        let prefix_nodes = references.min(limits.max_prefix_nodes);
        let masks = mask_words
            .checked_mul(size_of::<u64>())
            .ok_or(WideAnfError::BudgetExceeded)?;
        let nodes = prefix_nodes
            .checked_mul(size_of::<PrefixNode>())
            .ok_or(WideAnfError::BudgetExceeded)?;
        let terminals = term_count
            .checked_mul(size_of::<usize>())
            .ok_or(WideAnfError::BudgetExceeded)?;
        input_bytes
            .checked_add(masks)
            .and_then(|v| v.checked_add(nodes))
            .and_then(|v| v.checked_add(terminals))
            .ok_or(WideAnfError::BudgetExceeded)?
    };
    Ok(WideAnfConstructionBound {
        temporary_bytes,
        evaluation_scratch_words,
        retained_payload_upper,
    })
}

impl WideAnfGate {
    /// Monomials are lists of gate-local variables; [] is constant one and
    /// an empty list of monomials means the zero function. Inputs address
    /// the caller's global source vector. All bounds are checked up front.
    pub fn from_monomials(
        inputs: Vec<usize>,
        monomials: Vec<Vec<usize>>,
        source_width: usize,
        limits: WideAnfLimits,
    ) -> Result<Self, WideAnfError> {
        let k = inputs.len();
        if k == 0 {
            return Err(WideAnfError::EmptyFanIn);
        }
        if k > limits.max_fan_in || monomials.len() > limits.max_monomials {
            return Err(WideAnfError::BudgetExceeded);
        }
        let mut unique_inputs = inputs.clone();
        unique_inputs.sort_unstable();
        for &index in &unique_inputs {
            if index >= source_width {
                return Err(WideAnfError::InputOutOfRange(index));
            }
        }
        if let Some(pair) = unique_inputs.windows(2).find(|w| w[0] == w[1]) {
            return Err(WideAnfError::DuplicateInput(pair[0]));
        }
        // Every index is < source_width, hence +1 is safe; exactly the
        // same precondition as checking all input indices on every call.
        let required_source_len = unique_inputs[k - 1] + 1;
        let mask_words_per_term = k.div_ceil(64);
        let mask_words_total = mask_words_per_term
            .checked_mul(monomials.len())
            .ok_or(WideAnfError::BudgetExceeded)?;
        if mask_words_total > limits.max_stored_mask_words {
            return Err(WideAnfError::BudgetExceeded);
        }
        let mut canonical = Vec::new();
        canonical
            .try_reserve_exact(monomials.len())
            .map_err(|_| WideAnfError::Allocation)?;
        let mut references = 0usize;
        for mut term in monomials {
            term.sort_unstable();
            for &index in &term {
                if index >= k {
                    return Err(WideAnfError::MonomialOutOfRange(index));
                }
            }
            if let Some(pair) = term.windows(2).find(|w| w[0] == w[1]) {
                return Err(WideAnfError::DuplicateMonomialInput(pair[0]));
            }
            references = references
                .checked_add(term.len())
                .ok_or(WideAnfError::BudgetExceeded)?;
            if references > limits.max_term_input_refs {
                return Err(WideAnfError::BudgetExceeded);
            }
            canonical.push(term);
        }
        canonical.sort_unstable();
        if canonical.windows(2).any(|w| w[0] == w[1]) {
            return Err(WideAnfError::DuplicateMonomial);
        }

        let term_count = canonical.len();
        // Fixed density policy: dense only at k<=8 and >=25% occupancy.
        // Otherwise avoid exponential coefficient storage and evaluation.
        let use_dense = uses_dense(k, term_count);

        let execution = if use_dense {
            let bit_count = 1usize << k;
            let mut coefficient_words = vec![0u64; bit_count.div_ceil(64)];
            for term in &canonical {
                let index = term.iter().fold(0usize, |acc, &bit| acc | (1usize << bit));
                coefficient_words[index / 64] |= 1u64 << (index % 64);
            }
            Execution::Dense(LocalAnfGate::new(
                inputs.clone(),
                coefficient_words,
                source_width,
            )?)
        } else {
            let mut masks = Vec::new();
            let mut nodes = Vec::new();
            let mut terminals = Vec::new();
            masks
                .try_reserve_exact(term_count)
                .map_err(|_| WideAnfError::Allocation)?;
            nodes
                .try_reserve_exact(references.min(limits.max_prefix_nodes))
                .map_err(|_| WideAnfError::Allocation)?;
            terminals
                .try_reserve_exact(term_count)
                .map_err(|_| WideAnfError::Allocation)?;
            let mut transitions = BTreeMap::<(usize, usize), usize>::new();
            for term in &canonical {
                let mut mask = Vec::new();
                mask.try_reserve_exact(mask_words_per_term)
                    .map_err(|_| WideAnfError::Allocation)?;
                mask.resize(mask_words_per_term, 0u64);
                let mut parent = 0usize;
                for &variable in term {
                    mask[variable / 64] |= 1u64 << (variable % 64);
                    let key = (parent, variable);
                    parent = if let Some(&existing) = transitions.get(&key) {
                        existing
                    } else {
                        if nodes.len() >= limits.max_prefix_nodes {
                            return Err(WideAnfError::BudgetExceeded);
                        }
                        nodes.push(PrefixNode { parent, variable });
                        let inserted = nodes.len();
                        transitions.insert(key, inserted);
                        inserted
                    };
                }
                masks.push(mask);
                terminals.push(parent);
            }
            Execution::Sparse(SparseBody {
                masks,
                nodes,
                terminals,
            })
        };
        Ok(Self {
            inputs,
            required_source_len,
            active_monomials: term_count,
            execution,
        })
    }

    /// Compatibility bridge from the existing low-fan-in LocalAnfGate.
    pub fn from_local(
        gate: &LocalAnfGate,
        source_width: usize,
        limits: WideAnfLimits,
    ) -> Result<Self, WideAnfError> {
        let k = gate.fan_in();
        let mut monomials = Vec::new();
        for mask in 0..gate.monomial_count() {
            if gate.coefficient(mask) {
                let local = (0..k)
                    .filter(|&bit| mask & (1usize << bit) != 0)
                    .collect::<Vec<_>>();
                monomials.push(local);
            }
        }
        Self::from_monomials(gate.inputs().to_vec(), monomials, source_width, limits)
    }

    /// Bridge the existing sparse u32 address domain (1..31 bits) to
    /// an arbitrary global wide source vector, without changing its ANF.
    pub fn from_large(
        gate: &LargeAnfGate,
        source_inputs: Vec<usize>,
        source_width: usize,
        limits: WideAnfLimits,
    ) -> Result<Self, WideAnfError> {
        if source_inputs.len() != gate.address_bits() as usize {
            return Err(WideAnfError::InvalidNetwork);
        }
        let k = gate.address_bits() as usize;
        let monomials = gate
            .monomials()
            .iter()
            .map(|&mask| {
                (0..k)
                    .filter(|&bit| mask & (1u32 << bit) != 0)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        Self::from_monomials(source_inputs, monomials, source_width, limits)
    }

    #[must_use]
    pub fn backend(&self) -> WideAnfBackend {
        match self.execution {
            Execution::Dense(_) => WideAnfBackend::Dense,
            Execution::Sparse(_) => WideAnfBackend::Sparse,
        }
    }

    #[must_use]
    pub fn input_positions(&self) -> &[usize] {
        &self.inputs
    }

    #[must_use]
    pub fn fan_in(&self) -> usize {
        self.inputs.len()
    }

    #[must_use]
    pub fn active_monomials(&self) -> usize {
        self.active_monomials
    }

    #[must_use]
    pub fn prefix_nodes(&self) -> usize {
        match &self.execution {
            Execution::Dense(_) => 0,
            Execution::Sparse(body) => body.nodes.len(),
        }
    }

    #[must_use]
    pub fn stored_mask_words(&self) -> usize {
        match &self.execution {
            Execution::Dense(_) => 0,
            Execution::Sparse(body) => body.masks.iter().map(Vec::len).sum(),
        }
    }

    #[must_use]
    pub fn scratch_words(&self) -> usize {
        match &self.execution {
            Execution::Dense(gate) => gate.monomial_count(),
            Execution::Sparse(body) => body.nodes.len() + 1,
        }
    }

    /// Logical payload bytes only (packed coefficients, index/prefix arrays);
    /// excludes allocator headers/capacity and resident memory overhead.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        let input_bytes = self.inputs.len() * size_of::<usize>();
        match &self.execution {
            Execution::Dense(gate) => {
                // The compatibility backend also owns a second Vec of
                // physical indices; count BOTH logical index payloads.
                input_bytes
                    + std::mem::size_of_val(gate.inputs())
                    + gate.monomial_count().div_ceil(64) * size_of::<u64>()
            }
            Execution::Sparse(body) => {
                input_bytes
                    + self.stored_mask_words() * size_of::<u64>()
                    + body.nodes.len() * size_of::<PrefixNode>()
                    + body.terminals.len() * size_of::<usize>()
            }
        }
    }

    /// Independent scalar reference: the sparse path reads packed monomial
    /// masks, NOT the cached-prefix nodes used by the u64 batch evaluator.
    pub fn evaluate_scalar(&self, source: &[bool]) -> Result<bool, WideAnfError> {
        if source.len() < self.required_source_len {
            return Err(WideAnfError::SourceTooShort);
        }
        match &self.execution {
            Execution::Dense(gate) => Ok(gate.evaluate(source)),
            Execution::Sparse(body) => {
                let mut result = false;
                for monomial in &body.masks {
                    let mut active = true;
                    for (word_index, &mask) in monomial.iter().enumerate() {
                        let mut set_bits = mask;
                        while set_bits != 0 {
                            let bit = set_bits.trailing_zeros() as usize;
                            let local = word_index * 64 + bit;
                            if !source[self.inputs[local]] {
                                active = false;
                                break;
                            }
                            set_bits &= set_bits - 1;
                        }
                        if !active {
                            break;
                        }
                    }
                    result ^= active;
                }
                Ok(result)
            }
        }
    }

    /// Exact 64-lane evaluation. Caller owns scratch to avoid per-step
    /// allocations. All bounds are checked before writing scratch.
    pub fn evaluate_lanes(&self, source: &[u64], scratch: &mut [u64]) -> Result<u64, WideAnfError> {
        if source.len() < self.required_source_len {
            return Err(WideAnfError::SourceTooShort);
        }
        if scratch.len() < self.scratch_words() {
            return Err(WideAnfError::ScratchTooShort);
        }
        match &self.execution {
            Execution::Dense(gate) => Ok(gate.evaluate_lanes(source, scratch)),
            Execution::Sparse(body) => {
                scratch[0] = u64::MAX;
                for (index, node) in body.nodes.iter().enumerate() {
                    scratch[index + 1] = scratch[node.parent] & source[self.inputs[node.variable]];
                }
                Ok(body
                    .terminals
                    .iter()
                    .fold(0u64, |out, &terminal| out ^ scratch[terminal]))
            }
        }
    }
}

/// Internal stream shared by the portable lowering and the native gate.
/// Parent IDs are local to the root (ID 0); end is the exclusive zero-based
/// traversal cursor after the subtree. Global source addresses are retained.
pub(crate) enum PortablePrefixEvent {
    Header {
        nodes: usize,
        probes: usize,
        constant: bool,
        dense: bool,
    },
    Probe([usize; 3]),
    Node {
        parent: usize,
        source: usize,
        end: usize,
        terminal: bool,
    },
}

impl WideAnfGate {
    pub(crate) fn portable_prefix_upper(&self) -> Result<usize, WideAnfError> {
        match &self.execution {
            Execution::Dense(g) => Ok(g.monomial_count()),
            Execution::Sparse(b) => b
                .nodes
                .len()
                .checked_add(17)
                .ok_or(WideAnfError::BudgetExceeded),
        }
    }

    /// No new global ANF expansion. Dense gates enumerate their existing
    /// bounded local monomial slots; sparse gates reuse the native preorder,
    /// terminal and exact probe plan. Compiler scratch is explicitly capped.
    pub(crate) fn emit_portable_prefix(
        &self,
        max_extra_bytes: usize,
        mut emit: impl FnMut(PortablePrefixEvent) -> Result<(), WideAnfError>,
    ) -> Result<(), WideAnfError> {
        match &self.execution {
            Execution::Dense(gate) => {
                let nodes = gate.monomial_count() - 1;
                emit(PortablePrefixEvent::Header {
                    nodes,
                    probes: 0,
                    constant: gate.coefficient(0),
                    dense: true,
                })?;
                for mask in 1..=nodes {
                    emit(PortablePrefixEvent::Node {
                        parent: mask & (mask - 1),
                        source: self.inputs[mask.trailing_zeros() as usize],
                        end: mask,
                        terminal: gate.coefficient(mask),
                    })?;
                }
            }
            Execution::Sparse(body) => {
                let plan = self.prepare_pruning(max_extra_bytes)?;
                emit(PortablePrefixEvent::Header {
                    nodes: body.nodes.len(),
                    probes: plan.probes.len(),
                    constant: plan.constant,
                    dense: false,
                })?;
                for &probe in &plan.probes {
                    emit(PortablePrefixEvent::Probe(probe))?;
                }
                for (i, node) in body.nodes.iter().enumerate() {
                    emit(PortablePrefixEvent::Node {
                        parent: node.parent,
                        source: self.inputs[node.variable],
                        end: plan.ends[i],
                        terminal: plan.terminal[i] != 0,
                    })?;
                }
            }
        }
        Ok(())
    }
}

/// Explicit evaluation policy. The legacy evaluator remains the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WideAnfPruningPolicy {
    Unconditional,
    ZeroSubtree,
    Adaptive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideAnfPruningReceipt {
    pub output: u64,
    pub used_pruning: bool,
    /// Number of prefix ANDs; excludes sampling and dense backend work.
    pub prefix_ands: usize,
    pub skipped_prefix_nodes: usize,
    pub sample_ands: usize,
}

/// An opt-in plan borrows the exact gate: it cannot be used with another
/// gate's wiring or coefficients. Scratch is the legacy prefix scratch.
/// The lexically ordered canonical monomials compile to a prefix tree in
/// preorder. A zero prefix proves all descendants zero, so skipping them
/// never guesses at the parity of the active terms.
pub struct WideAnfPruningPlan<'a> {
    gate: &'a WideAnfGate,
    ends: Vec<usize>,
    terminal: Vec<u8>,
    constant: bool,
    probes: Vec<[usize; 3]>,
}

impl WideAnfGate {
    /// Extra *logical payload* cap (not allocator/RSS or time accounting).
    pub fn prepare_pruning(
        &self,
        max_extra_bytes: usize,
    ) -> Result<WideAnfPruningPlan<'_>, WideAnfError> {
        let Execution::Sparse(body) = &self.execution else {
            return Ok(WideAnfPruningPlan {
                gate: self,
                ends: Vec::new(),
                terminal: Vec::new(),
                constant: false,
                probes: Vec::new(),
            });
        };
        let n = body.nodes.len();
        // Preflight even the maximum bounded sample buffer, before reserving.
        let bytes = n
            .checked_mul(size_of::<usize>() + size_of::<u8>())
            .and_then(|v| v.checked_add(16 * size_of::<[usize; 3]>()))
            .ok_or(WideAnfError::BudgetExceeded)?;
        if bytes > max_extra_bytes {
            return Err(WideAnfError::BudgetExceeded);
        }
        let mut ends = Vec::new();
        let mut terminal = Vec::new();
        let mut probes = Vec::new();
        ends.try_reserve_exact(n)
            .map_err(|_| WideAnfError::Allocation)?;
        terminal
            .try_reserve_exact(n)
            .map_err(|_| WideAnfError::Allocation)?;
        probes
            .try_reserve_exact(16)
            .map_err(|_| WideAnfError::Allocation)?;
        ends.extend(1..=n);
        terminal.resize(n, 0u8);
        for (i, node) in body.nodes.iter().enumerate().rev() {
            if node.parent > 0 {
                ends[node.parent - 1] = ends[node.parent - 1].max(ends[i]);
            }
        }
        // Verify the contiguity property before permitting subtree skips.
        // On preorder insertion, the ancestor chain may contain only
        // earlier nodes whose ranges contain this node.
        let mut previous = 0usize;
        for (i, node) in body.nodes.iter().enumerate() {
            let id = i + 1;
            while previous > 0 && ends[previous - 1] < id {
                previous = body.nodes[previous - 1].parent;
            }
            if node.parent != previous {
                return Err(WideAnfError::InvalidNetwork);
            }
            previous = id;
        }
        let constant = body.terminals.contains(&0);
        for &t in &body.terminals {
            if t > 0 {
                terminal[t - 1] = 1;
            }
        }
        // Deterministic evenly spaced sample of actual depth-three prefixes.
        // These are exact local AND operands, not a population density proxy.
        let triple = |i: usize| {
            let c = &body.nodes[i];
            if c.parent == 0 {
                return None;
            }
            let b = &body.nodes[c.parent - 1];
            if b.parent == 0 {
                return None;
            }
            let a = &body.nodes[b.parent - 1];
            (a.parent == 0).then_some([
                self.inputs[a.variable],
                self.inputs[b.variable],
                self.inputs[c.variable],
            ])
        };
        let eligible = (0..n).filter(|&i| triple(i).is_some()).count();
        let desired = eligible.min(16);
        let mut offset = 0usize;
        for i in 0..n {
            if let Some(t) = triple(i) {
                if probes.len() < desired
                    && offset
                        == probes.len() * (eligible / desired)
                            + probes.len() * (eligible % desired) / desired
                {
                    probes.push(t);
                }
                offset += 1;
            }
        }
        Ok(WideAnfPruningPlan {
            gate: self,
            ends,
            terminal,
            constant,
            probes,
        })
    }
}

impl WideAnfPruningPlan<'_> {
    #[must_use]
    pub fn extra_payload_bytes(&self) -> usize {
        self.ends.len() * size_of::<usize>()
            + self.terminal.len() * size_of::<u8>()
            + self.probes.len() * size_of::<[usize; 3]>()
    }

    pub fn evaluate_lanes(
        &self,
        source: &[u64],
        scratch: &mut [u64],
        policy: WideAnfPruningPolicy,
    ) -> Result<WideAnfPruningReceipt, WideAnfError> {
        if source.len() < self.gate.required_source_len {
            return Err(WideAnfError::SourceTooShort);
        }
        if scratch.len() < self.gate.scratch_words() {
            return Err(WideAnfError::ScratchTooShort);
        }
        let Execution::Sparse(body) = &self.gate.execution else {
            return Ok(WideAnfPruningReceipt {
                output: self.gate.evaluate_lanes(source, scratch)?,
                used_pruning: false,
                prefix_ands: 0,
                skipped_prefix_nodes: 0,
                sample_ands: 0,
            });
        };
        let mut sample_ands = 0;
        let prune = match policy {
            WideAnfPruningPolicy::Unconditional => false,
            WideAnfPruningPolicy::ZeroSubtree => true,
            WideAnfPruningPolicy::Adaptive if body.nodes.len() >= 256 && self.probes.len() >= 4 => {
                let zeros = self
                    .probes
                    .iter()
                    .filter(|t| source[t[0]] & source[t[1]] & source[t[2]] == 0)
                    .count();
                sample_ands = 2 * self.probes.len();
                zeros * 2 >= self.probes.len()
            }
            WideAnfPruningPolicy::Adaptive => false,
        };
        let n = body.nodes.len();
        if !prune {
            return Ok(WideAnfPruningReceipt {
                output: self.gate.evaluate_lanes(source, scratch)?,
                used_pruning: false,
                prefix_ands: n,
                skipped_prefix_nodes: 0,
                sample_ands,
            });
        }
        scratch[0] = u64::MAX;
        let mut out = if self.constant { u64::MAX } else { 0 };
        let mut i = 0;
        let mut visits = 0;
        while i < n {
            let node = &body.nodes[i];
            let v = scratch[node.parent] & source[self.gate.inputs[node.variable]];
            scratch[i + 1] = v;
            visits += 1;
            if v == 0 {
                i = self.ends[i];
                continue;
            }
            if self.terminal[i] == 1 {
                out ^= v;
            }
            i += 1;
        }
        Ok(WideAnfPruningReceipt {
            output: out,
            used_pruning: true,
            prefix_ands: visits,
            skipped_prefix_nodes: n - visits,
            sample_ands,
        })
    }
}

/// Runtime-sized recurrent network running the same native state/input/readout
/// contract as LocalAnfNetwork, with wide sparse gates allowed at each slot.
/// This adapter does not modify existing SBG/MOR/Delta-KV integrations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WideAnfNetwork {
    state_bits: usize,
    input_bits: usize,
    gates: Vec<WideAnfGate>,
    readout: WideAnfGate,
}

impl WideAnfNetwork {
    pub fn new(
        state_bits: usize,
        input_bits: usize,
        gates: Vec<WideAnfGate>,
        readout: WideAnfGate,
    ) -> Result<Self, WideAnfError> {
        let source_width = state_bits
            .checked_add(input_bits)
            .ok_or(WideAnfError::InvalidNetwork)?;
        if state_bits == 0 || input_bits == 0 || gates.len() != state_bits {
            return Err(WideAnfError::InvalidNetwork);
        }
        if gates
            .iter()
            .chain(std::iter::once(&readout))
            .any(|gate| gate.inputs.iter().any(|&index| index >= source_width))
        {
            return Err(WideAnfError::InvalidNetwork);
        }
        Ok(Self {
            state_bits,
            input_bits,
            gates,
            readout,
        })
    }

    /// Native compatibility bridge; does not alter LocalAnfNetwork.
    pub fn from_local(
        network: &LocalAnfNetwork,
        limits: WideAnfLimits,
    ) -> Result<Self, WideAnfError> {
        let source_width = network.source_width();
        let mut gates = Vec::new();
        gates
            .try_reserve_exact(network.state_bits())
            .map_err(|_| WideAnfError::Allocation)?;
        for gate in network.gates() {
            gates.push(WideAnfGate::from_local(gate, source_width, limits)?);
        }
        let readout = WideAnfGate::from_local(network.readout(), source_width, limits)?;
        Self::new(network.state_bits(), network.input_bits(), gates, readout)
    }

    #[must_use]
    pub fn source_width(&self) -> usize {
        self.state_bits + self.input_bits
    }

    #[must_use]
    pub fn scratch_words(&self) -> usize {
        self.gates
            .iter()
            .chain(std::iter::once(&self.readout))
            .map(WideAnfGate::scratch_words)
            .max()
            .unwrap_or(0)
    }

    pub fn step_lanes(
        &self,
        source: &mut [u64],
        next: &mut [u64],
        scratch: &mut [u64],
    ) -> Result<(), WideAnfError> {
        if source.len() < self.source_width() {
            return Err(WideAnfError::SourceTooShort);
        }
        if next.len() < self.state_bits || scratch.len() < self.scratch_words() {
            return Err(WideAnfError::ScratchTooShort);
        }
        for (slot, gate) in next.iter_mut().take(self.state_bits).zip(&self.gates) {
            *slot = gate.evaluate_lanes(source, scratch)?;
        }
        source[..self.state_bits].copy_from_slice(&next[..self.state_bits]);
        Ok(())
    }

    pub fn readout_lanes(&self, source: &[u64], scratch: &mut [u64]) -> Result<u64, WideAnfError> {
        self.readout.evaluate_lanes(source, scratch)
    }

    /// All-zero initial state, one caller-owned scratch reused across time.
    /// `inputs` is step-major with input_bits lane words per step.
    pub fn run_lanes(&self, inputs: &[u64]) -> Result<Vec<u64>, WideAnfError> {
        if inputs.len() % self.input_bits != 0 {
            return Err(WideAnfError::InvalidNetwork);
        }
        let steps = inputs.len() / self.input_bits;
        let mut out = Vec::new();
        out.try_reserve_exact(steps)
            .map_err(|_| WideAnfError::Allocation)?;
        let mut source = vec![0u64; self.source_width()];
        let mut next = vec![0u64; self.state_bits];
        let mut scratch = vec![0u64; self.scratch_words()];
        for chunk in inputs.chunks_exact(self.input_bits) {
            source[self.state_bits..].copy_from_slice(chunk);
            self.step_lanes(&mut source, &mut next, &mut scratch)?;
            out.push(self.readout_lanes(&source, &mut scratch)?);
        }
        Ok(out)
    }
}

/// Borrowed network-level plan. No default-path or checkpoint change.
pub struct WideAnfPrunedNetwork<'a> {
    network: &'a WideAnfNetwork,
    gates: Vec<WideAnfPruningPlan<'a>>,
    readout: WideAnfPruningPlan<'a>,
    extra_payload_bytes: usize,
}

impl WideAnfNetwork {
    /// Aggregate logical plan payload budget, including the readout.
    pub fn prepare_pruned_network(
        &self,
        max_extra_bytes: usize,
    ) -> Result<WideAnfPrunedNetwork<'_>, WideAnfError> {
        let mut remaining = max_extra_bytes;
        let mut gates = Vec::new();
        gates
            .try_reserve_exact(self.gates.len())
            .map_err(|_| WideAnfError::Allocation)?;
        for g in &self.gates {
            let plan = g.prepare_pruning(remaining)?;
            remaining -= plan.extra_payload_bytes();
            gates.push(plan);
        }
        let readout = self.readout.prepare_pruning(remaining)?;
        remaining -= readout.extra_payload_bytes();
        Ok(WideAnfPrunedNetwork {
            network: self,
            gates,
            readout,
            extra_payload_bytes: max_extra_bytes - remaining,
        })
    }
}

impl WideAnfPrunedNetwork<'_> {
    #[must_use]
    pub const fn extra_payload_bytes(&self) -> usize {
        self.extra_payload_bytes
    }

    /// Exact native recurrent OFF/ON evaluation. The caller still chooses
    /// the policy; no learned state or checkpoint is modified.
    pub fn run_lanes(
        &self,
        inputs: &[u64],
        policy: WideAnfPruningPolicy,
    ) -> Result<Vec<u64>, WideAnfError> {
        let network = self.network;
        if inputs.len() % network.input_bits != 0 {
            return Err(WideAnfError::InvalidNetwork);
        }
        let steps = inputs.len() / network.input_bits;
        let mut out = Vec::new();
        out.try_reserve_exact(steps)
            .map_err(|_| WideAnfError::Allocation)?;
        let mut source = vec![0u64; network.source_width()];
        let mut next = vec![0u64; network.state_bits];
        let mut scratch = vec![0u64; network.scratch_words()];
        for chunk in inputs.chunks_exact(network.input_bits) {
            source[network.state_bits..].copy_from_slice(chunk);
            for (slot, gate) in next.iter_mut().zip(&self.gates) {
                *slot = gate.evaluate_lanes(&source, &mut scratch, policy)?.output;
            }
            source[..network.state_bits].copy_from_slice(&next);
            out.push(
                self.readout
                    .evaluate_lanes(&source, &mut scratch, policy)?
                    .output,
            );
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local::{LocalAnfShape, LocalAnfWiring};
    use crate::toy_tasks::SplitMix64;

    fn limits() -> WideAnfLimits {
        WideAnfLimits::new(2048, 256, 8192, 8192, 8192)
    }

    fn literal(term: &[usize], lane: usize, input: &[u64]) -> bool {
        term.iter().all(|&index| (input[index] >> lane) & 1 == 1)
    }

    #[test]
    fn all_wide_widths_equal_independent_literal_oracle_over_64_lanes() {
        for k in [8, 16, 32, 64, 128, 256, 1024] {
            let mut rng = SplitMix64::new(k as u64 * 31);
            let mut inputs = (0..k).map(|_| rng.next_u64()).collect::<Vec<_>>();
            let monomials = vec![
                vec![],
                vec![0],
                vec![k - 1],
                vec![0, k / 2, k - 1],
                (0..k).collect::<Vec<_>>(),
            ];
            let gate =
                WideAnfGate::from_monomials((0..k).collect(), monomials.clone(), k, limits())
                    .unwrap();
            for mode in 0..3 {
                if mode == 1 {
                    inputs.fill(0);
                }
                if mode == 2 {
                    inputs.fill(u64::MAX);
                }
                let mut scratch = vec![0; gate.scratch_words()];
                let actual = gate.evaluate_lanes(&inputs, &mut scratch).unwrap();
                for lane in 0..64 {
                    let expected = monomials
                        .iter()
                        .fold(false, |parity, m| parity ^ literal(m, lane, &inputs));
                    assert_eq!((actual >> lane) & 1 != 0, expected, "k={k}, lane={lane}");
                    let scalar = inputs
                        .iter()
                        .map(|w| (w >> lane) & 1 != 0)
                        .collect::<Vec<_>>();
                    assert_eq!(gate.evaluate_scalar(&scalar).unwrap(), expected);
                }
            }
            if k > 8 {
                assert_eq!(gate.backend(), WideAnfBackend::Sparse);
                assert_eq!(gate.stored_mask_words(), monomials.len() * k.div_ceil(64));
            }
        }
    }

    #[test]
    fn backend_selects_density_and_constant_and_zero_are_exact() {
        let k = 8;
        let monomials = (0..128)
            .map(|mask| (0..k).filter(|&i| mask & (1 << i) != 0).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let dense = WideAnfGate::from_monomials((0..k).collect(), monomials, k, limits()).unwrap();
        assert_eq!(dense.backend(), WideAnfBackend::Dense);
        assert_eq!(dense.scratch_words(), 256);
        assert_eq!(dense.payload_bytes(), 160); // both input index arrays + 32B coefficients
        let sparse =
            WideAnfGate::from_monomials((0..k).collect(), vec![vec![0]], k, limits()).unwrap();
        assert_eq!(sparse.backend(), WideAnfBackend::Sparse);
        assert!(sparse.scratch_words() < dense.scratch_words());
        let zero = WideAnfGate::from_monomials(vec![0], vec![], 1, limits()).unwrap();
        let one = WideAnfGate::from_monomials(vec![0], vec![vec![]], 1, limits()).unwrap();
        let mut zero_scratch = vec![0u64; zero.scratch_words()];
        let mut one_scratch = vec![0u64; one.scratch_words()];
        assert_eq!(zero.evaluate_lanes(&[u64::MAX], &mut zero_scratch), Ok(0));
        assert_eq!(one.evaluate_lanes(&[0], &mut one_scratch), Ok(u64::MAX));
    }

    #[test]
    fn all_invalid_inputs_and_budgets_reject_without_modifying_caller_buffers() {
        let lim = limits();
        assert_eq!(
            WideAnfGate::from_monomials(vec![], vec![], 0, lim),
            Err(WideAnfError::EmptyFanIn)
        );
        assert_eq!(
            WideAnfGate::from_monomials(vec![1], vec![], 1, lim),
            Err(WideAnfError::InputOutOfRange(1))
        );
        assert_eq!(
            WideAnfGate::from_monomials(vec![0, 0], vec![], 2, lim),
            Err(WideAnfError::DuplicateInput(0))
        );
        assert_eq!(
            WideAnfGate::from_monomials(vec![0], vec![vec![1]], 1, lim),
            Err(WideAnfError::MonomialOutOfRange(1))
        );
        assert_eq!(
            WideAnfGate::from_monomials(vec![0, 1], vec![vec![0, 0]], 2, lim),
            Err(WideAnfError::DuplicateMonomialInput(0))
        );
        assert_eq!(
            WideAnfGate::from_monomials(vec![0], vec![vec![0], vec![0]], 1, lim),
            Err(WideAnfError::DuplicateMonomial)
        );
        assert_eq!(
            WideAnfGate::from_monomials(
                vec![0, 1, 2],
                vec![vec![0, 1, 2]],
                3,
                WideAnfLimits::new(2, 1, 10, 10, 10),
            ),
            Err(WideAnfError::BudgetExceeded)
        );
        assert_eq!(
            WideAnfGate::from_monomials(
                (0..1024).collect(),
                vec![(0..1024).collect()],
                1024,
                WideAnfLimits::new(2048, 256, 8192, 8192, 30),
            ),
            Err(WideAnfError::BudgetExceeded)
        );
        let gate = WideAnfGate::from_monomials(vec![0, 1], vec![vec![0], vec![1]], 2, lim).unwrap();
        let mut scratch = vec![0x5555u64; gate.scratch_words() - 1];
        assert_eq!(
            gate.evaluate_lanes(&[0, 0], &mut scratch),
            Err(WideAnfError::ScratchTooShort)
        );
        assert!(scratch.iter().all(|w| *w == 0x5555));
        assert_eq!(
            gate.evaluate_lanes(&[0], &mut vec![0; gate.scratch_words()]),
            Err(WideAnfError::SourceTooShort)
        );
    }

    #[test]
    fn cached_global_bound_preserves_source_validation_for_noncontiguous_inputs() {
        let gate = WideAnfGate::from_monomials(vec![2, 99], vec![vec![0], vec![1]], 100, limits())
            .unwrap();
        let mut scratch = vec![0u64; gate.scratch_words()];
        let short = vec![u64::MAX; 99];
        assert_eq!(
            gate.evaluate_lanes(&short, &mut scratch),
            Err(WideAnfError::SourceTooShort)
        );
        assert_eq!(
            gate.evaluate_scalar(&[true; 99]),
            Err(WideAnfError::SourceTooShort)
        );
        let mut exact = vec![0u64; 100];
        exact[2] = u64::MAX;
        exact[99] = 0;
        assert_eq!(gate.evaluate_lanes(&exact, &mut scratch), Ok(u64::MAX));
    }

    #[test]
    fn native_recurrent_network_bridge_is_bit_exact_at_k8_n128() {
        for seed in [11, 29] {
            let local = LocalAnfNetwork::random(
                LocalAnfShape {
                    state_bits: 128,
                    fan_in: 8,
                    readout_fan_in: 8,
                    wiring: LocalAnfWiring::Local,
                },
                seed,
            )
            .unwrap();
            let wide = WideAnfNetwork::from_local(&local, limits()).unwrap();
            let mut rng = SplitMix64::new(seed ^ 0xf1f1_f2f2_f3f3_f4f4);
            let mut local_state = vec![0u64; local.source_width()];
            let mut local_next = vec![0u64; local.state_bits()];
            let mut local_scratch = vec![0u64; local.scratch_len()];
            let input_words = (0..256).map(|_| rng.next_u64()).collect::<Vec<_>>();
            let wide_output = wide.run_lanes(&input_words).unwrap();
            for (t, &word) in input_words.iter().enumerate() {
                local_state[local.state_bits()] = word;
                local.step_lanes(&mut local_state, &mut local_next, &mut local_scratch);
                let native_y = local
                    .readout()
                    .evaluate_lanes(&local_state, &mut local_scratch);
                assert_eq!(native_y, wide_output[t], "seed={seed}, timestep={t}");
            }
        }
    }

    #[test]
    fn million_address_existing_large_gate_bridges_exactly_at_k31() {
        let terms = vec![0u32, 1, 3, 1 << 20, 1 << 30, (1 << 30) | 1];
        let large = LargeAnfGate::new(31, terms).unwrap();
        let bridge = WideAnfGate::from_large(&large, (0..31).collect(), 31, limits()).unwrap();
        assert_eq!(bridge.backend(), WideAnfBackend::Sparse);
        let mut rng = SplitMix64::new(18);
        let input = (0..31).map(|_| rng.next_u64()).collect::<Vec<_>>();
        let mut scratch = vec![0u64; bridge.scratch_words()];
        let got = bridge.evaluate_lanes(&input, &mut scratch).unwrap();
        for lane in 0..64 {
            let address = input
                .iter()
                .enumerate()
                .fold(0u32, |a, (i, &word)| a | (((word >> lane) as u32 & 1) << i));
            assert_eq!(
                (got >> lane) & 1 != 0,
                large.evaluate(address).unwrap(),
                "lane={lane}"
            );
        }
    }

    #[test]
    fn wide_network_can_really_step_with_gate_fan_in_above_eight() {
        let lim = limits();
        let state_bits = 1024;
        let inputs = (0..state_bits).collect::<Vec<_>>();
        let wide_and = WideAnfGate::from_monomials(
            inputs,
            vec![(0..state_bits).collect()],
            state_bits + 1,
            lim,
        )
        .unwrap();
        assert_eq!(wide_and.scratch_words(), state_bits + 1);
        // The source is fully configurable: a 1024-input AND in one
        // recurrent slot next to ordinary copy/zero slots is admissible.
        let copy =
            WideAnfGate::from_monomials(vec![state_bits], vec![vec![0]], state_bits + 1, lim)
                .unwrap();
        let mut gates = vec![copy.clone(); state_bits];
        gates[0] = wide_and;
        let net = WideAnfNetwork::new(state_bits, 1, gates, copy).unwrap();
        let mut source = vec![u64::MAX; net.source_width()];
        let mut next = vec![0u64; state_bits];
        let mut scratch = vec![0u64; net.scratch_words()];
        net.step_lanes(&mut source, &mut next, &mut scratch)
            .unwrap();
        assert_eq!(source[0], u64::MAX);
        assert_eq!(net.readout_lanes(&source, &mut scratch), Ok(u64::MAX));
    }
    #[test]
    fn pruning_preserves_native_parity_and_bounds() {
        let lim = WideAnfLimits::new(2048, 2048, 32768, 32768, 32768);
        for k in [8, 16, 256, 1024] {
            let terms = vec![
                vec![],
                vec![0],
                vec![k - 1],
                vec![0, k / 2, k - 1],
                (0..k).collect(),
            ];
            let g = WideAnfGate::from_monomials((0..k).rev().collect(), terms, k, lim).unwrap();
            let p = g.prepare_pruning(1 << 20).unwrap();
            if g.backend() == WideAnfBackend::Sparse {
                assert!(matches!(
                    g.prepare_pruning(0),
                    Err(WideAnfError::BudgetExceeded)
                ));
            }
            let mut rng = SplitMix64::new(k as u64);
            let mut scratch = vec![u64::MAX; g.scratch_words()];
            for trial in 0..128 {
                let words = (0..k)
                    .map(|_| match trial % 4 {
                        0 => 0,
                        1 => u64::MAX,
                        2 => rng.next_u64(),
                        _ => rng.next_u64() & rng.next_u64() & rng.next_u64(),
                    })
                    .collect::<Vec<_>>();
                let want = g.evaluate_lanes(&words, &mut scratch).unwrap();
                for policy in [
                    WideAnfPruningPolicy::Unconditional,
                    WideAnfPruningPolicy::ZeroSubtree,
                    WideAnfPruningPolicy::Adaptive,
                ] {
                    scratch.fill(u64::MAX);
                    let got = p.evaluate_lanes(&words, &mut scratch, policy).unwrap();
                    assert_eq!(got.output, want);
                    assert_eq!(got.prefix_ands + got.skipped_prefix_nodes, g.prefix_nodes());
                }
            }
            assert_eq!(
                p.evaluate_lanes(&[], &mut scratch, WideAnfPruningPolicy::Adaptive),
                Err(WideAnfError::SourceTooShort)
            );
            assert_eq!(
                p.evaluate_lanes(&vec![0; k], &mut [], WideAnfPruningPolicy::Adaptive),
                Err(WideAnfError::ScratchTooShort)
            );
        }
    }

    #[test]
    fn pruning_adaptive_switch_is_exact_on_sparse_and_dense_inputs() {
        let k = 256;
        let terms = (0..253).map(|i| vec![i, i + 1, i + 2, i + 3]).collect();
        let g = WideAnfGate::from_monomials(
            (0..k).collect(),
            terms,
            k,
            WideAnfLimits::new(1024, 1024, 8192, 8192, 8192),
        )
        .unwrap();
        let p = g.prepare_pruning(1 << 20).unwrap();
        let mut scratch = vec![0; g.scratch_words()];
        let zero = p
            .evaluate_lanes(&vec![0; k], &mut scratch, WideAnfPruningPolicy::Adaptive)
            .unwrap();
        let full = p
            .evaluate_lanes(
                &vec![u64::MAX; k],
                &mut scratch,
                WideAnfPruningPolicy::Adaptive,
            )
            .unwrap();
        assert!(zero.used_pruning && zero.skipped_prefix_nodes > 0);
        assert!(!full.used_pruning && full.skipped_prefix_nodes == 0);
        assert_eq!(zero.output, 0);
        assert_eq!(full.output, u64::MAX);
    }
    #[test]
    fn pruning_network_is_bit_exact_on_recurrent_off_on_and_budget() {
        let k = 64;
        let lim = WideAnfLimits::new(1024, 1024, 8192, 8192, 8192);
        let gates = (0..k)
            .map(|i| {
                WideAnfGate::from_monomials(
                    (0..k + 1).collect(),
                    vec![vec![i], vec![k], vec![i, (i + 1) % k, k]],
                    k + 1,
                    lim,
                )
                .unwrap()
            })
            .collect();
        let readout = WideAnfGate::from_monomials(
            (0..k + 1).collect(),
            vec![vec![], vec![0, 1, 2], vec![k], (0..k).collect()],
            k + 1,
            lim,
        )
        .unwrap();
        let network = WideAnfNetwork::new(k, 1, gates, readout).unwrap();
        let mut rng = SplitMix64::new(993);
        let input = (0..513)
            .map(|i| if i % 3 == 0 { 0 } else { rng.next_u64() })
            .collect::<Vec<_>>();
        let reference = network.run_lanes(&input).unwrap();
        assert!(matches!(
            network.prepare_pruned_network(1),
            Err(WideAnfError::BudgetExceeded)
        ));
        let plan = network.prepare_pruned_network(1 << 20).unwrap();
        assert!(plan.extra_payload_bytes() > 0);
        for policy in [
            WideAnfPruningPolicy::Unconditional,
            WideAnfPruningPolicy::ZeroSubtree,
            WideAnfPruningPolicy::Adaptive,
        ] {
            assert_eq!(plan.run_lanes(&input, policy).unwrap(), reference);
        }
    }
}
