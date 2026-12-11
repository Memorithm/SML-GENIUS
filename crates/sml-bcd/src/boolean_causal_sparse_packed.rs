//! SML-BCD/16: exact sparse packed recurrent interventions.
//! A separate scalar reference frees all 64 word lanes for perturbations.
//! Evaluate only gates touched by an actual difference in at least one lane.

use crate::boolean_causal_compact::{CompactReport, StreamingBuilder};
use crate::boolean_causal_intervention::{
    validate, InterventionError, InterventionReport, SourceEffect, StepEffect,
};
use crate::boolean_causal_topology::topology;
use sml_core::anf_local::{LocalAnfGate, LocalAnfNetwork, LOCAL_ANF_MAX_FAN_IN};

pub const LANES: usize = 64;

/// Explicit experimental crossover threshold, not a calibrated default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrontierPolicy {
    dense_percent: u8,
    weighted: bool,
    unique: bool,
}

impl FrontierPolicy {
    pub fn new(dense_percent: u8) -> Option<Self> {
        (1..=100).contains(&dense_percent).then_some(Self {
            dense_percent,
            weighted: false,
            unique: false,
        })
    }

    /// Weight each target by its native ANF monomial slot count.
    /// This is a structural proxy, not a calibrated physical cost.
    pub fn weighted(dense_percent: u8) -> Option<Self> {
        Self::new(dense_percent).map(|p| Self {
            weighted: true,
            ..p
        })
    }

    /// Count each affected target's ANF slot weight once, reusing the frontier.
    pub fn unique_weighted(dense_percent: u8) -> Option<Self> {
        Self::weighted(dense_percent).map(|p| Self { unique: true, ..p })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HybridWork {
    pub baseline_gate_calls: u64,
    pub word_state_gate_calls: u64,
    pub word_readout_calls: u64,
    pub edge_visits: u64,
    pub degree_lookups: u64,
    pub unique_weight_lookups: u64,
    pub duplicate_targets: u64,
    pub sparse_steps: u64,
    pub dense_steps: u64,
    pub mode_switches: u64,
    pub gathered_words: u64,
    pub local_gather_calls: u64,
    pub changed_lane_coordinates: u64,
    pub extinct_batch_steps: u64,
    pub batches: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HybridReport {
    pub logical: InterventionReport,
    pub work: HybridWork,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactHybridReport {
    pub logical: CompactReport,
    pub work: HybridWork,
}

trait Capture {
    fn begin_batch(&mut self, sources: &[usize], horizon: usize);
    fn begin_step(&mut self, depth: usize);
    fn changed(&mut self, lane: usize, target: usize);
    fn readout(&mut self, lane: usize);
    fn finish_step(&mut self);
    fn extinct(&mut self, start: usize, horizon: usize);
    fn end_batch(&mut self);
}

struct FullCapture {
    effects: Vec<SourceEffect>,
    batch_start: usize,
}

impl Capture for FullCapture {
    fn begin_batch(&mut self, sources: &[usize], horizon: usize) {
        self.batch_start = self.effects.len();
        self.effects
            .extend(sources.iter().map(|&source| SourceEffect {
                source,
                steps: Vec::with_capacity(horizon),
            }));
    }

    fn begin_step(&mut self, depth: usize) {
        for effect in &mut self.effects[self.batch_start..] {
            effect.steps.push(StepEffect {
                depth,
                changed: Vec::new(),
                readout_changed: false,
            });
        }
    }

    fn changed(&mut self, lane: usize, target: usize) {
        self.effects[self.batch_start + lane]
            .steps
            .last_mut()
            .expect("active step")
            .changed
            .push(target);
    }

    fn readout(&mut self, lane: usize) {
        self.effects[self.batch_start + lane]
            .steps
            .last_mut()
            .expect("active step")
            .readout_changed = true;
    }

    fn finish_step(&mut self) {}

    fn extinct(&mut self, start: usize, horizon: usize) {
        for effect in &mut self.effects[self.batch_start..] {
            effect.steps.extend((start..horizon).map(|i| StepEffect {
                depth: i + 1,
                changed: Vec::new(),
                readout_changed: false,
            }));
        }
    }

    fn end_batch(&mut self) {}
}

impl Capture for StreamingBuilder {
    fn begin_batch(&mut self, sources: &[usize], _horizon: usize) {
        self.begin_batch(sources);
    }

    fn begin_step(&mut self, _depth: usize) {
        self.begin_step();
    }

    fn changed(&mut self, lane: usize, target: usize) {
        self.changed(lane, target);
    }

    fn readout(&mut self, lane: usize) {
        self.readout(lane);
    }

    fn finish_step(&mut self) {
        self.finish_step();
    }

    fn extinct(&mut self, start: usize, horizon: usize) {
        self.extinct(horizon - start);
    }

    fn end_batch(&mut self) {
        self.end_batch();
    }
}

fn broadcast(bit: bool) -> u64 {
    0_u64.wrapping_sub(u64::from(bit))
}

fn gather(words: &mut [u64], reference: &[bool], delta: &[u64], input: bool) {
    for ((word, &bit), &difference) in words.iter_mut().zip(reference).zip(delta) {
        *word = broadcast(bit) ^ difference;
    }
    words[reference.len()] = broadcast(input);
}

/// Explicit collection strategy, with no change to the default backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatherMode {
    Full,
    Local,
}

fn evaluate_local(
    gate: &LocalAnfGate,
    reference: &[bool],
    delta: &[u64],
    input: bool,
    products: &mut [u64],
    work: &mut HybridWork,
) -> u64 {
    let mut values = [0_u64; LOCAL_ANF_MAX_FAN_IN];
    for (value, &source) in values.iter_mut().zip(gate.inputs()) {
        *value = if source == reference.len() {
            broadcast(input)
        } else {
            broadcast(reference[source]) ^ delta[source]
        };
    }
    work.gathered_words += gate.fan_in() as u64;
    work.local_gather_calls += 1;
    gate.evaluate_gathered(&values[..gate.fan_in()], products)
}

/// Preserve the scalar logical budget and complete report, including empty
/// steps after extinction. Counters separate scalar from word gate calls.
pub fn intervene_sparse_packed(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
) -> Result<HybridReport, InterventionError> {
    intervene_with_policy(network, initial, inputs, sources, logical_budget, None)
}

/// Switch evaluation modes at synchronous boundaries without changing
/// the baseline, lane assignment, or logical admission. The degree sum
/// is an upper bound on unique affected gates, not measured density.
pub fn intervene_dynamic(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
    policy: FrontierPolicy,
) -> Result<HybridReport, InterventionError> {
    intervene_with_policy(
        network,
        initial,
        inputs,
        sources,
        logical_budget,
        Some(policy),
    )
}

fn intervene_with_policy(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
    sources: &[usize],
    logical_budget: u64,
    policy: Option<FrontierPolicy>,
) -> Result<HybridReport, InterventionError> {
    let gate_evaluations = validate(network, initial, inputs, sources, logical_budget)?;
    let prepared = PreparedHybrid::new(network, policy)?;
    Ok(prepared.execute_validated(initial, inputs, sources, gate_evaluations))
}

#[derive(Debug)]
struct WeightedCosts {
    total: usize,
    outgoing: Vec<usize>,
    weights: Vec<usize>,
}

/// Reusable graph preparation tied to an immutable borrow of the exact network.
/// Rust prevents coefficient or wiring mutation while the plan is in use.
/// A policy is frozen at preparation; every execution independently validates
/// its logical budget and builds a fresh baseline and scratch buffers.
///
/// ```compile_fail
/// use sml_core::anf_local::LocalAnfNetwork;
/// use sml_bcd::boolean_causal_sparse_packed::PreparedHybrid;
/// fn stale(network: &mut LocalAnfNetwork) {
///     let plan = PreparedHybrid::new(network, None).unwrap();
///     network.gates_mut()[0].flip(0);
///     let _ = plan.execute(&[false], &[true], &[0], 4);
/// }
/// ```
#[derive(Debug)]
pub struct PreparedHybrid<'a> {
    network: &'a LocalAnfNetwork,
    policy: Option<FrontierPolicy>,
    gather_mode: GatherMode,
    reverse: Vec<Vec<usize>>,
    readout_support: Vec<usize>,
    weighted_costs: Option<WeightedCosts>,
}

/// A frozen reference trajectory bound to the exact immutable prepared plan.
/// Owns a copy of the input sequence and all reference states. Only the
/// intervention source list may vary between executions.
#[derive(Debug)]
pub struct FrozenReference<'p, 'a> {
    plan: &'p PreparedHybrid<'a>,
    inputs: Vec<bool>,
    states: Vec<Vec<bool>>,
    outputs: Vec<bool>,
}

impl FrozenReference<'_, '_> {
    /// Actual scalar gate calls paid once when preparing this reference.
    pub fn preparation_gate_calls(&self) -> u64 {
        self.inputs.len() as u64 * (self.plan.network.state_bits() as u64 + 1)
    }

    /// Stream a compact report without materializing the full report.
    pub fn execute_compact(
        &self,
        sources: &[usize],
        logical_budget: u64,
        workspace: &mut HybridWorkspace,
    ) -> Result<CompactHybridReport, InterventionError> {
        validate(
            self.plan.network,
            &self.states[0],
            &self.inputs,
            sources,
            logical_budget,
        )?;
        let mut report = self.plan.compact_against_reference(
            &self.inputs,
            sources,
            &self.states,
            &self.outputs,
            workspace,
        );
        report.work.baseline_gate_calls = 0;
        Ok(report)
    }

    /// Retained logical Boolean entries, excluding allocation overhead.
    pub fn logical_entries(&self) -> usize {
        self.states.iter().map(Vec::len).sum::<usize>() + self.inputs.len() + self.outputs.len()
    }

    /// Preserve the original per-panel logical admission cost even though
    /// the reference has already been paid. Actual baseline calls are zero.
    pub fn execute(
        &self,
        sources: &[usize],
        logical_budget: u64,
        workspace: &mut HybridWorkspace,
    ) -> Result<HybridReport, InterventionError> {
        let gate_evaluations = validate(
            self.plan.network,
            &self.states[0],
            &self.inputs,
            sources,
            logical_budget,
        )?;
        let mut report = self.plan.execute_against_reference(
            &self.inputs,
            sources,
            gate_evaluations,
            &self.states,
            &self.outputs,
            workspace,
        );
        report.work.baseline_gate_calls = 0;
        Ok(report)
    }
}

fn reference_trajectory(
    network: &LocalAnfNetwork,
    initial: &[bool],
    inputs: &[bool],
) -> (Vec<Vec<bool>>, Vec<bool>) {
    let mut baseline = Vec::with_capacity(inputs.len() + 1);
    let mut outputs = Vec::with_capacity(inputs.len());
    baseline.push(initial.to_vec());
    for (t, &input) in inputs.iter().enumerate() {
        let (next, output) = network.step(&baseline[t], input);
        baseline.push(next);
        outputs.push(output);
    }
    (baseline, outputs)
}

/// Reusable temporary storage, independent of the owned intervention report.
/// A workspace may be reused across plans; dimensions and contents are reset
/// after logical admission. It never caches coefficients or topology.
#[derive(Debug, Default)]
pub struct HybridWorkspace {
    words: Vec<u64>,
    next_delta: Vec<u64>,
    next_active: Vec<usize>,
    products: Vec<u64>,
    delta: Vec<u64>,
    active: Vec<usize>,
    affected: Vec<usize>,
    marked: Vec<bool>,
}

impl HybridWorkspace {
    fn reset(&mut self, width: usize, scratch: usize, local: bool) {
        self.words.resize(if local { 0 } else { width + 1 }, 0);
        self.next_delta.resize(if local { width } else { 0 }, 0);
        self.next_delta.fill(0);
        self.products.resize(scratch, 0);
        self.delta.resize(width, 0);
        self.delta.fill(0);
        self.marked.resize(width, false);
        self.marked.fill(false);
        self.active.clear();
        self.affected.clear();
        self.next_active.clear();
        self.active.reserve(width);
        self.affected.reserve(width);
        if local {
            self.next_active.reserve(width);
        }
    }

    /// Retained capacity of the eight scratch vectors, in elements.
    /// This is not a byte count: element sizes differ and Vec<bool> is
    /// represented here in logical bool elements.
    pub fn capacities(&self) -> [usize; 8] {
        [
            self.words.capacity(),
            self.next_delta.capacity(),
            self.next_active.capacity(),
            self.products.capacity(),
            self.delta.capacity(),
            self.active.capacity(),
            self.affected.capacity(),
            self.marked.capacity(),
        ]
    }
}

impl<'a> PreparedHybrid<'a> {
    pub fn new(
        network: &'a LocalAnfNetwork,
        policy: Option<FrontierPolicy>,
    ) -> Result<Self, InterventionError> {
        Self::with_gather_mode(network, policy, GatherMode::Full)
    }

    pub fn with_gather_mode(
        network: &'a LocalAnfNetwork,
        policy: Option<FrontierPolicy>,
        gather_mode: GatherMode,
    ) -> Result<Self, InterventionError> {
        if network.state_bits() == 0
            || network.state_bits() > crate::boolean_causal_intervention::MAX_STATE_BITS
        {
            return Err(InterventionError::StateWidth);
        }
        if network.input_bits() != 1 {
            return Err(InterventionError::InputWidth);
        }
        let width = network.state_bits();
        let graph = topology(network).map_err(|_| InterventionError::StateWidth)?;
        let mut reverse = vec![Vec::new(); width];
        for (target, gate) in graph.state.iter().enumerate() {
            for &source in &gate.functional {
                if source < width {
                    reverse[source].push(target);
                }
            }
        }
        let readout_support = graph
            .readout
            .functional
            .into_iter()
            .filter(|&source| source < width)
            .collect();

        let weighted_costs = policy.filter(|p| p.weighted).map(|_| {
            let weights: Vec<_> = network
                .gates()
                .iter()
                .map(|gate| gate.monomial_count())
                .collect();
            let total = weights.iter().sum();
            let outgoing = if policy.is_some_and(|p| p.unique) {
                Vec::new()
            } else {
                reverse
                    .iter()
                    .map(|targets| targets.iter().map(|&j| weights[j]).sum())
                    .collect()
            };
            WeightedCosts {
                total,
                outgoing,
                weights,
            }
        });

        Ok(Self {
            network,
            policy,
            gather_mode,
            reverse,
            readout_support,
            weighted_costs,
        })
    }

    /// Prepare a bounded reference for repeated interventions under one context.
    /// Validate the context before allocating; this does not admit any future
    /// intervention panel or relax its original logical budget.
    pub fn freeze_reference(
        &self,
        initial: &[bool],
        inputs: &[bool],
    ) -> Result<FrozenReference<'_, 'a>, InterventionError> {
        use crate::boolean_causal_intervention::MAX_GATE_EVALUATIONS;
        // A one-source panel validates all context bounds. The source is not
        // evaluated here; actual preparation runs only the baseline.
        validate(self.network, initial, inputs, &[0], MAX_GATE_EVALUATIONS)?;
        let (states, outputs) = reference_trajectory(self.network, initial, inputs);
        Ok(FrozenReference {
            plan: self,
            inputs: inputs.to_vec(),
            states,
            outputs,
        })
    }

    pub fn execute(
        &self,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        logical_budget: u64,
    ) -> Result<HybridReport, InterventionError> {
        let gate_evaluations = validate(self.network, initial, inputs, sources, logical_budget)?;
        Ok(self.execute_validated(initial, inputs, sources, gate_evaluations))
    }

    fn execute_validated(
        &self,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        gate_evaluations: u64,
    ) -> HybridReport {
        self.execute_in_workspace(
            initial,
            inputs,
            sources,
            gate_evaluations,
            &mut HybridWorkspace::default(),
        )
    }

    /// Reuse scratch capacity; admission failure leaves the workspace intact.
    /// Reports own their data, so later executions cannot mutate old reports.
    pub fn execute_reusing(
        &self,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        logical_budget: u64,
        workspace: &mut HybridWorkspace,
    ) -> Result<HybridReport, InterventionError> {
        let gate_evaluations = validate(self.network, initial, inputs, sources, logical_budget)?;
        Ok(self.execute_in_workspace(initial, inputs, sources, gate_evaluations, workspace))
    }

    fn execute_in_workspace(
        &self,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        gate_evaluations: u64,
        workspace: &mut HybridWorkspace,
    ) -> HybridReport {
        let (baseline, outputs) = reference_trajectory(self.network, initial, inputs);
        self.execute_against_reference(
            inputs,
            sources,
            gate_evaluations,
            &baseline,
            &outputs,
            workspace,
        )
    }

    /// Direct compact assembly, with fresh baseline and reused scratch.
    pub fn execute_compact(
        &self,
        initial: &[bool],
        inputs: &[bool],
        sources: &[usize],
        logical_budget: u64,
        workspace: &mut HybridWorkspace,
    ) -> Result<CompactHybridReport, InterventionError> {
        validate(self.network, initial, inputs, sources, logical_budget)?;
        let (baseline, outputs) = reference_trajectory(self.network, initial, inputs);
        Ok(self.compact_against_reference(inputs, sources, &baseline, &outputs, workspace))
    }

    fn compact_against_reference(
        &self,
        inputs: &[bool],
        sources: &[usize],
        baseline: &[Vec<bool>],
        outputs: &[bool],
        workspace: &mut HybridWorkspace,
    ) -> CompactHybridReport {
        let mut capture =
            StreamingBuilder::new(self.network.state_bits(), inputs.len(), sources.len());
        let work = self.propagate(inputs, sources, baseline, outputs, workspace, &mut capture);
        CompactHybridReport {
            logical: capture.finish(),
            work,
        }
    }

    fn execute_against_reference(
        &self,
        inputs: &[bool],
        sources: &[usize],
        gate_evaluations: u64,
        baseline: &[Vec<bool>],
        outputs: &[bool],
        workspace: &mut HybridWorkspace,
    ) -> HybridReport {
        let mut capture = FullCapture {
            effects: Vec::with_capacity(sources.len()),
            batch_start: 0,
        };
        let work = self.propagate(inputs, sources, baseline, outputs, workspace, &mut capture);
        HybridReport {
            logical: InterventionReport {
                width: self.network.state_bits(),
                horizon: inputs.len(),
                gate_evaluations,
                effects: capture.effects,
            },
            work,
        }
    }

    fn propagate<C: Capture>(
        &self,
        inputs: &[bool],
        sources: &[usize],
        baseline: &[Vec<bool>],
        outputs: &[bool],
        workspace: &mut HybridWorkspace,
        capture: &mut C,
    ) -> HybridWork {
        let network = self.network;
        let width = network.state_bits();
        let policy = self.policy;
        let reverse = &self.reverse;
        let weighted_costs = self.weighted_costs.as_ref();
        let mut work = HybridWork {
            baseline_gate_calls: inputs.len() as u64 * (width as u64 + 1),
            batches: sources.len().div_ceil(LANES),
            ..HybridWork::default()
        };
        let local = self.gather_mode == GatherMode::Local;
        workspace.reset(width, network.scratch_len(), local);
        let HybridWorkspace {
            words,
            next_delta,
            next_active,
            products,
            delta,
            active,
            affected,
            marked,
        } = workspace;

        for batch in sources.chunks(LANES) {
            let mask = u64::MAX >> (LANES - batch.len());
            delta.fill(0);
            active.clear();
            capture.begin_batch(batch, inputs.len());
            for (lane, &source) in batch.iter().enumerate() {
                delta[source] = 1_u64 << lane;
                active.push(source);
            }
            let mut previous_dense = None;
            for (t, &input) in inputs.iter().enumerate() {
                if active.is_empty() {
                    work.extinct_batch_steps += (inputs.len() - t) as u64;
                    capture.extinct(t, inputs.len());
                    break;
                }
                affected.clear();
                // The unique policy builds the actual frontier at most once.
                // Stop early on crossing the threshold; discard partial marks
                // before evaluating all gates in dense mode.
                let unique = policy.is_some_and(|p| p.unique);
                let dense = if unique {
                    let p = policy.expect("unique policy");
                    let costs = weighted_costs.expect("weighted costs");
                    let threshold = (costs.total * usize::from(p.dense_percent)).div_ceil(100);
                    let mut cost = 0;
                    let mut crossed = false;
                    'frontier: for &coordinate in active.iter() {
                        for &target in &reverse[coordinate] {
                            work.edge_visits += 1;
                            if marked[target] {
                                work.duplicate_targets += 1;
                                continue;
                            }
                            marked[target] = true;
                            affected.push(target);
                            work.unique_weight_lookups += 1;
                            cost += costs.weights[target];
                            if cost >= threshold {
                                crossed = true;
                                break 'frontier;
                            }
                        }
                    }
                    crossed
                } else {
                    policy.is_some_and(|p| {
                        let total = weighted_costs.map_or(width, |costs| costs.total);
                        let threshold = (total * usize::from(p.dense_percent)).div_ceil(100);
                        let mut cost_sum = 0;
                        for &coordinate in active.iter() {
                            work.degree_lookups += 1;
                            cost_sum += weighted_costs.map_or_else(
                                || reverse[coordinate].len(),
                                |costs| costs.outgoing[coordinate],
                            );
                            if cost_sum >= threshold {
                                return true;
                            }
                        }
                        false
                    })
                };
                if previous_dense.is_some_and(|previous| previous != dense) {
                    work.mode_switches += 1;
                }
                previous_dense = Some(dense);
                if dense {
                    work.dense_steps += 1;
                    for target in affected.drain(..) {
                        marked[target] = false;
                    }
                    affected.extend(0..width);
                } else {
                    work.sparse_steps += 1;
                    if !unique {
                        for &coordinate in active.iter() {
                            for &target in &reverse[coordinate] {
                                work.edge_visits += 1;
                                if !marked[target] {
                                    marked[target] = true;
                                    affected.push(target);
                                }
                            }
                        }
                    }
                    affected.sort_unstable();
                }
                if !local && !affected.is_empty() {
                    gather(words, &baseline[t], delta, input);
                    work.gathered_words += width as u64 + 1;
                }
                // The full gather freezes the entire old state. Local
                // gathering instead uses separate old and new differences.
                if !local {
                    for coordinate in active.drain(..) {
                        delta[coordinate] = 0;
                    }
                }
                capture.begin_step(t + 1);
                for &target in affected.iter() {
                    marked[target] = false;
                    work.word_state_gate_calls += 1;
                    let gate = &network.gates()[target];
                    let output = if local {
                        evaluate_local(gate, &baseline[t], delta, input, products, &mut work)
                    } else {
                        gate.evaluate_lanes(words, products)
                    };
                    let mut changed = (output ^ broadcast(baseline[t + 1][target])) & mask;
                    if local {
                        next_delta[target] = changed;
                        if changed != 0 {
                            next_active.push(target);
                        }
                    } else {
                        delta[target] = changed;
                        if changed != 0 {
                            active.push(target);
                        }
                    }
                    while changed != 0 {
                        let lane = changed.trailing_zeros() as usize;
                        capture.changed(lane, target);
                        work.changed_lane_coordinates += 1;
                        changed &= changed - 1;
                    }
                }
                if local {
                    for coordinate in active.drain(..) {
                        delta[coordinate] = 0;
                    }
                    core::mem::swap(delta, next_delta);
                    core::mem::swap(active, next_active);
                }
                if self.readout_support.iter().any(|&i| delta[i] != 0) {
                    work.word_readout_calls += 1;
                    let output = if local {
                        evaluate_local(
                            network.readout(),
                            &baseline[t + 1],
                            delta,
                            input,
                            products,
                            &mut work,
                        )
                    } else {
                        gather(words, &baseline[t + 1], delta, input);
                        work.gathered_words += width as u64 + 1;
                        network.readout().evaluate_lanes(words, products)
                    };
                    let mut changed = (output ^ broadcast(outputs[t])) & mask;
                    while changed != 0 {
                        let lane = changed.trailing_zeros() as usize;
                        capture.readout(lane);
                        changed &= changed - 1;
                    }
                }
                capture.finish_step();
            }
            capture.end_batch();
        }
        work
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean_causal_intervention::{intervene, MAX_GATE_EVALUATIONS};
    use crate::boolean_causal_packed::intervene_packed;
    use crate::boolean_causal_sparse::intervene_sparse;
    use sml_core::anf_local::LocalAnfGate;

    fn gate(inputs: Vec<usize>, table: &[bool], width: usize) -> LocalAnfGate {
        LocalAnfGate::from_truth_table(inputs, table, width).unwrap()
    }

    #[test]
    fn exact_cancellation_and_batch_extinction() {
        let network = LocalAnfNetwork::new(
            4,
            vec![
                gate(vec![0], &[false, false], 5),
                gate(vec![0], &[false, true], 5),
                gate(vec![0], &[false, true], 5),
                gate(vec![1, 2], &[false, true, true, false], 5),
            ],
            gate(vec![3], &[false, true], 5),
        )
        .unwrap();
        let initial = [false; 4];
        let inputs = [true, false, true, false];
        let result = intervene_sparse_packed(&network, &initial, &inputs, &[0], 40).unwrap();
        assert_eq!(
            result.logical,
            intervene(&network, &initial, &inputs, &[0], 40).unwrap()
        );
        assert_eq!(result.work.baseline_gate_calls, 20);
        assert_eq!(result.work.word_state_gate_calls, 3);
        assert_eq!(result.work.word_readout_calls, 0);
        assert_eq!(result.work.edge_visits, 4);
        assert_eq!(result.work.extinct_batch_steps, 2);
        assert_eq!(result.work.changed_lane_coordinates, 2);
    }

    #[test]
    fn all_backends_agree_at_full_word_boundaries() {
        for width in [1, 8, 63, 64, 65, 128, 256] {
            for family in 0..3 {
                let gates = (0..width)
                    .map(|i| {
                        if width == 1 {
                            return gate(vec![0, 1], &[false, false, false, true], 2);
                        }
                        let j = match family {
                            0 => (i + 1) % width,
                            1 => (i + width / 2) % width,
                            _ => usize::from(i == 0),
                        };
                        let table: Vec<_> = (0..8).map(|a| (a & 1 != 0) ^ (a & 6 == 6)).collect();
                        gate(vec![j, i, width], &table, width + 1)
                    })
                    .collect();
                let readout = gate(vec![0], &[false, true], width + 1);
                let network = LocalAnfNetwork::new(width, gates, readout).unwrap();
                let initial: Vec<_> = (0..width).map(|i| i % 3 == 0).collect();
                let inputs = [true, false, true, true, false];
                let sources: Vec<_> = (0..width).rev().collect();
                let hybrid = intervene_sparse_packed(
                    &network,
                    &initial,
                    &inputs,
                    &sources,
                    MAX_GATE_EVALUATIONS,
                )
                .unwrap();
                let scalar =
                    intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS).unwrap();
                let packed =
                    intervene_packed(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap();
                let sparse =
                    intervene_sparse(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap();
                assert_eq!(hybrid.logical, scalar);
                assert_eq!(hybrid.logical, packed.logical);
                assert_eq!(hybrid.logical, sparse.logical);
                for threshold in [1, 50, 100] {
                    let dynamic = intervene_dynamic(
                        &network,
                        &initial,
                        &inputs,
                        &sources,
                        MAX_GATE_EVALUATIONS,
                        FrontierPolicy::new(threshold).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(dynamic.logical, scalar);
                    let weighted = intervene_dynamic(
                        &network,
                        &initial,
                        &inputs,
                        &sources,
                        MAX_GATE_EVALUATIONS,
                        FrontierPolicy::weighted(threshold).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(weighted.logical, scalar);
                    let unique = intervene_dynamic(
                        &network,
                        &initial,
                        &inputs,
                        &sources,
                        MAX_GATE_EVALUATIONS,
                        FrontierPolicy::unique_weighted(threshold).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(unique.logical, scalar);
                    for policy in [
                        None,
                        FrontierPolicy::new(threshold),
                        FrontierPolicy::weighted(threshold),
                        FrontierPolicy::unique_weighted(threshold),
                    ] {
                        let plan =
                            PreparedHybrid::with_gather_mode(&network, policy, GatherMode::Local)
                                .unwrap();
                        let result = plan
                            .execute(&initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                            .unwrap();
                        assert_eq!(result.logical, scalar);
                        assert_eq!(
                            result.work.local_gather_calls,
                            result.work.word_state_gate_calls + result.work.word_readout_calls,
                        );
                    }
                }
                assert_eq!(hybrid.work.batches, width.div_ceil(LANES));
                let changed: usize = scalar
                    .effects
                    .iter()
                    .flat_map(|e| &e.steps)
                    .map(|s| s.changed.len())
                    .sum();
                assert_eq!(hybrid.work.changed_lane_coordinates, changed as u64);
                assert!(
                    hybrid.work.word_state_gate_calls + hybrid.work.word_readout_calls
                        <= hybrid.work.batches as u64 * inputs.len() as u64 * (width as u64 + 1)
                );
            }
        }
    }

    #[test]
    fn switches_from_sparse_to_dense_and_preserves_exact_report() {
        let and = &[false, false, false, true];
        let network = LocalAnfNetwork::new(
            4,
            vec![
                gate(vec![0, 4], and, 5),
                gate(vec![0, 4], and, 5),
                gate(vec![1, 4], and, 5),
                gate(vec![2, 4], and, 5),
            ],
            gate(vec![3], &[false, true], 5),
        )
        .unwrap();
        let initial = [false; 4];
        let inputs = [true, true, false, true];
        let dynamic = intervene_dynamic(
            &network,
            &initial,
            &inputs,
            &[0],
            40,
            FrontierPolicy::new(75).unwrap(),
        )
        .unwrap();
        assert_eq!(
            dynamic.logical,
            intervene(&network, &initial, &inputs, &[0], 40).unwrap()
        );
        assert_eq!(dynamic.work.sparse_steps, 1);
        assert_eq!(dynamic.work.dense_steps, 2);
        assert_eq!(dynamic.work.mode_switches, 1);
        assert_eq!(dynamic.work.extinct_batch_steps, 1);
        assert_eq!(dynamic.work.edge_visits, 2);
    }

    #[test]
    fn switches_from_dense_to_sparse_without_stale_marks() {
        let network = LocalAnfNetwork::new(
            4,
            vec![
                gate(vec![0], &[false, false], 5),
                gate(vec![0], &[false, true], 5),
                gate(vec![0], &[false, true], 5),
                gate(vec![0], &[false, true], 5),
            ],
            gate(vec![3], &[false, true], 5),
        )
        .unwrap();
        let initial = [false; 4];
        let inputs = [true, false, true];
        let dynamic = intervene_dynamic(
            &network,
            &initial,
            &inputs,
            &[0],
            30,
            FrontierPolicy::new(75).unwrap(),
        )
        .unwrap();
        assert_eq!(
            dynamic.logical,
            intervene(&network, &initial, &inputs, &[0], 30).unwrap()
        );
        assert_eq!(dynamic.work.dense_steps, 1);
        assert_eq!(dynamic.work.sparse_steps, 1);
        assert_eq!(dynamic.work.mode_switches, 1);
        assert_eq!(dynamic.work.extinct_batch_steps, 1);
        assert_eq!(dynamic.work.edge_visits, 0);
        assert!(FrontierPolicy::new(0).is_none());
        assert!(FrontierPolicy::new(101).is_none());
    }

    #[test]
    fn weighted_policy_distinguishes_expensive_and_cheap_targets() {
        // One eight-input gate reads source 0 functionally, although
        // its other wired coordinates are irrelevant. Seven cheap
        // gates read source 1. Count-based and weighted policies
        // should disagree at the same percentage.
        let width = 8;
        let table: Vec<_> = (0..256).map(|a| a & 1 != 0).collect();
        let mut gates = vec![gate((0..8).collect(), &table, 9)];
        gates.extend((1..8).map(|_| gate(vec![1], &[false, true], 9)));
        let network = LocalAnfNetwork::new(width, gates, gate(vec![0], &[false, true], 9)).unwrap();
        let initial = [false; 8];
        let inputs = [false];
        for source in [0, 1] {
            let count = intervene_dynamic(
                &network,
                &initial,
                &inputs,
                &[source],
                18,
                FrontierPolicy::new(50).unwrap(),
            )
            .unwrap();
            let weighted = intervene_dynamic(
                &network,
                &initial,
                &inputs,
                &[source],
                18,
                FrontierPolicy::weighted(50).unwrap(),
            )
            .unwrap();
            assert_eq!(count.logical, weighted.logical);
            assert_eq!(
                weighted.logical,
                intervene(&network, &initial, &inputs, &[source], 18).unwrap()
            );
            assert_eq!(count.work.dense_steps, u64::from(source == 1));
            assert_eq!(weighted.work.dense_steps, u64::from(source == 0));
        }
        assert!(FrontierPolicy::weighted(0).is_none());
        assert!(FrontierPolicy::weighted(101).is_none());
    }

    #[test]
    fn unique_weighted_frontier_avoids_reconvergent_double_count() {
        let xor = &[false, true, true, false];
        let network = LocalAnfNetwork::new(
            4,
            vec![
                gate(vec![0, 1], xor, 5),
                gate(vec![0, 1], xor, 5),
                gate(vec![2], &[false, true], 5),
                gate(vec![3], &[false, true], 5),
            ],
            gate(vec![0], &[false, true], 5),
        )
        .unwrap();
        let initial = [false; 4];
        let inputs = [false, true];
        let sources = [0, 1];
        let bound = intervene_dynamic(
            &network,
            &initial,
            &inputs,
            &sources,
            30,
            FrontierPolicy::weighted(100).unwrap(),
        )
        .unwrap();
        let unique = intervene_dynamic(
            &network,
            &initial,
            &inputs,
            &sources,
            30,
            FrontierPolicy::unique_weighted(100).unwrap(),
        )
        .unwrap();
        assert_eq!(unique.logical, bound.logical);
        assert_eq!(
            unique.logical,
            intervene(&network, &initial, &inputs, &sources, 30).unwrap()
        );
        assert_eq!(bound.work.dense_steps, 2);
        assert_eq!(unique.work.dense_steps, 0);
        assert_eq!(unique.work.sparse_steps, 2);
        assert_eq!(unique.work.unique_weight_lookups, 4);
        assert_eq!(unique.work.duplicate_targets, 4);
        assert_eq!(unique.work.edge_visits, 8);
        assert_eq!(unique.work.word_state_gate_calls, 4);
        assert!(FrontierPolicy::unique_weighted(0).is_none());
        assert!(FrontierPolicy::unique_weighted(101).is_none());
    }

    #[test]
    fn prepared_reuse_preserves_full_reports_and_budget() {
        let mut network = LocalAnfNetwork::new(
            2,
            vec![
                gate(vec![0, 2], &[false, true, true, false], 3),
                gate(vec![0, 1], &[false, true, true, false], 3),
            ],
            gate(vec![1], &[false, true], 3),
        )
        .unwrap();
        for policy in [
            None,
            FrontierPolicy::new(50),
            FrontierPolicy::weighted(50),
            FrontierPolicy::unique_weighted(50),
        ] {
            let prepared = PreparedHybrid::new(&network, policy).unwrap();
            for initial in [[false, true], [true, false]] {
                for sources in [&[0, 1][..], &[1][..]] {
                    let inputs = [true, false, true];
                    let expected =
                        intervene_with_policy(&network, &initial, &inputs, sources, 27, policy)
                            .unwrap();
                    let actual = prepared.execute(&initial, &inputs, sources, 27).unwrap();
                    assert_eq!(actual, expected);
                    assert_eq!(
                        actual.logical,
                        intervene(&network, &initial, &inputs, sources, 27).unwrap()
                    );
                }
            }
            assert_eq!(
                prepared.execute(&[false; 2], &[true], &[0], 5),
                Err(InterventionError::Budget)
            );
        }
        // A new plan is required after a coefficient change.
        network.gates_mut()[0].flip(1);
        let prepared = PreparedHybrid::new(&network, None).unwrap();
        assert_eq!(
            prepared
                .execute(&[false; 2], &[true], &[0], 6)
                .unwrap()
                .logical,
            intervene(&network, &[false; 2], &[true], &[0], 6).unwrap()
        );
    }

    #[test]
    fn local_gather_preserves_synchronous_state_and_readout() {
        // Swap two state bits, then read the new state and current input.
        let network = LocalAnfNetwork::new(
            4,
            vec![
                gate(vec![1], &[false, true], 5),
                gate(vec![0], &[false, true], 5),
                gate(vec![2], &[false, false], 5),
                gate(vec![3], &[false, false], 5),
            ],
            gate(vec![0, 4], &[false, true, true, false], 5),
        )
        .unwrap();
        let initial = [false; 4];
        let inputs = [true, false, true];
        let sources = [0];
        let full = PreparedHybrid::new(&network, None)
            .unwrap()
            .execute(&initial, &inputs, &sources, 30)
            .unwrap();
        let local = PreparedHybrid::with_gather_mode(&network, None, GatherMode::Local)
            .unwrap()
            .execute(&initial, &inputs, &sources, 30)
            .unwrap();
        assert_eq!(local.logical, full.logical);
        assert_eq!(
            local.logical,
            intervene(&network, &initial, &inputs, &sources, 30).unwrap()
        );
        assert_eq!(full.work.gathered_words, 20);
        assert_eq!(local.work.gathered_words, 5);
        assert_eq!(local.work.local_gather_calls, 4);
        assert_eq!(local.logical.effects[0].steps[0].changed, vec![1]);
        assert_eq!(local.logical.effects[0].steps[1].changed, vec![0]);
    }

    #[test]
    fn workspace_reuse_across_shapes_modes_and_rejected_calls() {
        let mut workspace = HybridWorkspace::default();
        for width in [65, 1, 128, 8, 65] {
            let gates = (0..width)
                .map(|i| gate(vec![i, width], &[false, true, true, false], width + 1))
                .collect();
            let network =
                LocalAnfNetwork::new(width, gates, gate(vec![0], &[false, true], width + 1))
                    .unwrap();
            let initial = vec![false; width];
            for mode in [GatherMode::Local, GatherMode::Full, GatherMode::Local] {
                let plan = PreparedHybrid::with_gather_mode(
                    &network,
                    FrontierPolicy::unique_weighted(50),
                    mode,
                )
                .unwrap();
                let sources: Vec<_> = (0..width).rev().collect();
                let inputs = [true, false, true];
                let first = plan
                    .execute_reusing(
                        &initial,
                        &inputs,
                        &sources,
                        MAX_GATE_EVALUATIONS,
                        &mut workspace,
                    )
                    .unwrap();
                let caps = workspace.capacities();
                let snapshot = first.clone();
                assert_eq!(
                    plan.execute_reusing(&initial, &inputs, &sources, 0, &mut workspace),
                    Err(InterventionError::Budget)
                );
                assert_eq!(workspace.capacities(), caps);
                let second = plan
                    .execute_reusing(
                        &initial,
                        &[false],
                        &[0],
                        MAX_GATE_EVALUATIONS,
                        &mut workspace,
                    )
                    .unwrap();
                assert_eq!(
                    second,
                    plan.execute(&initial, &[false], &[0], MAX_GATE_EVALUATIONS)
                        .unwrap()
                );
                assert_eq!(workspace.capacities(), caps);
                assert_eq!(first, snapshot);
                assert_eq!(
                    first.logical,
                    intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS).unwrap()
                );
                assert_eq!(
                    first,
                    plan.execute(&initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap()
                );
            }
        }
    }

    #[test]
    fn frozen_reference_reuses_exact_context_and_preserves_logical_budget() {
        let width = 65;
        let gates = (0..width)
            .map(|i| gate(vec![i, width], &[false, true, true, false], width + 1))
            .collect();
        let network =
            LocalAnfNetwork::new(width, gates, gate(vec![0], &[false, true], width + 1)).unwrap();
        let mut initial = vec![false; width];
        let mut inputs = vec![true, false, true];
        let saved_initial = initial.clone();
        let saved_inputs = inputs.clone();
        let mut workspace = HybridWorkspace::default();
        for mode in [GatherMode::Full, GatherMode::Local] {
            let plan = PreparedHybrid::with_gather_mode(
                &network,
                FrontierPolicy::unique_weighted(50),
                mode,
            )
            .unwrap();
            let frozen = plan.freeze_reference(&initial, &inputs).unwrap();
            assert_eq!(frozen.preparation_gate_calls(), 198);
            assert_eq!(frozen.logical_entries(), 266);
            initial[0] = true;
            inputs[0] = false;
            for sources in [&[0][..], &[64, 0, 1][..]] {
                let mut expected = plan
                    .execute(&saved_initial, &saved_inputs, sources, MAX_GATE_EVALUATIONS)
                    .unwrap();
                assert_eq!(
                    expected.logical,
                    intervene(
                        &network,
                        &saved_initial,
                        &saved_inputs,
                        sources,
                        MAX_GATE_EVALUATIONS
                    )
                    .unwrap()
                );
                expected.work.baseline_gate_calls = 0;
                let actual = frozen
                    .execute(sources, MAX_GATE_EVALUATIONS, &mut workspace)
                    .unwrap();
                assert_eq!(actual, expected);
                assert_eq!(
                    frozen.execute(sources, actual.logical.gate_evaluations - 1, &mut workspace),
                    Err(InterventionError::Budget)
                );
            }
            assert!(matches!(
                plan.freeze_reference(&[], &inputs),
                Err(InterventionError::StateWidth)
            ));
            assert!(matches!(
                plan.freeze_reference(&initial, &[]),
                Err(InterventionError::Horizon)
            ));
            initial.clone_from(&saved_initial);
            inputs.clone_from(&saved_inputs);
        }
    }

    #[test]
    fn direct_compact_matches_canonical_full_encoding_across_batches() {
        for width in [1, 8, 63, 64, 65, 128, 256] {
            let gates = (0..width)
                .map(|i| gate(vec![i, width], &[false, false, false, true], width + 1))
                .collect();
            let network = LocalAnfNetwork::new(
                width,
                gates,
                gate(vec![width - 1], &[false, true], width + 1),
            )
            .unwrap();
            let initial = vec![true; width];
            let inputs = [true, true, false, true, false];
            let sources: Vec<_> = (0..width).rev().collect();
            for mode in [GatherMode::Full, GatherMode::Local] {
                for policy in [None, FrontierPolicy::unique_weighted(50)] {
                    let plan = PreparedHybrid::with_gather_mode(&network, policy, mode).unwrap();
                    let mut workspace = HybridWorkspace::default();
                    let full = plan
                        .execute(&initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                        .unwrap();
                    let direct = plan
                        .execute_compact(
                            &initial,
                            &inputs,
                            &sources,
                            MAX_GATE_EVALUATIONS,
                            &mut workspace,
                        )
                        .unwrap();
                    assert_eq!(
                        direct.logical,
                        CompactReport::encode(&full.logical).unwrap()
                    );
                    assert_eq!(direct.logical.decode().unwrap(), full.logical);
                    assert_eq!(direct.work, full.work);
                    assert_eq!(
                        full.logical,
                        intervene(&network, &initial, &inputs, &sources, MAX_GATE_EVALUATIONS)
                            .unwrap()
                    );
                    let frozen = plan.freeze_reference(&initial, &inputs).unwrap();
                    let cached = frozen
                        .execute_compact(&sources, MAX_GATE_EVALUATIONS, &mut workspace)
                        .unwrap();
                    assert_eq!(cached.logical, direct.logical);
                    let mut expected = direct.work;
                    expected.baseline_gate_calls = 0;
                    assert_eq!(cached.work, expected);
                    assert_eq!(
                        frozen.execute_compact(&sources, 0, &mut workspace),
                        Err(InterventionError::Budget)
                    );
                }
            }
        }
    }

    #[test]
    fn refuses_logical_budget_even_if_no_gate_is_affected() {
        let network = LocalAnfNetwork::new(
            1,
            vec![gate(vec![0], &[false, false], 2)],
            gate(vec![0], &[false, false], 2),
        )
        .unwrap();
        assert_eq!(
            intervene_sparse_packed(&network, &[false], &[true], &[0], 3),
            Err(InterventionError::Budget)
        );
    }
}
