//! TRAIN-only ordering of premise or transformation candidates. The score is a
//! search priority. Logical admissibility and proof checking belong to Witness.
//! The caller supplies verified positives, negatives and split provenance.
use sml_compose::{bits::Col, learn::flat::monomial_masks, net::Net};
use sml_core::tutor::anf_lesson::evaluate;
use sml_core::{
    anf_sparse_readout::{CompiledSparseBinaryReadout, SparseBinaryReadout},
    pascal_vector_projection::{Pvp6Architecture, Pvp6PopulationProfile, Pvp6Workload},
    pvp6_executor::{Pvp6Bank, Pvp6ExecutionPath, Pvp6Gate},
    pvp6_sbg::{SbgAnfPlan, SbgCoordinate, SbgField},
    semantic::SemanticState,
};
use std::collections::BTreeMap;

const INPUTS: usize = 16;
const DOMAIN: usize = 1 << INPUTS;
pub(super) const MAX_GATES: usize = 8;
const MAX_NODES: usize = (2 << MAX_GATES) - 1;
const MAX_ROWS: usize = 1_000_000;
pub(super) const ALPHA: f64 = 4.0;
const MICROBITS: f64 = 1_000_000.0;
type Counts = [u32; 2];

/// The selected ANF products are the address bits, least significant first.
/// Keep the original table to isolate the exact compiled-readout ablation.
#[derive(Clone, Debug)]
pub struct Gates {
    masks: Vec<u64>,
    routes: Vec<u8>,
    counts: SparseBinaryReadout,
    compiled: CompiledSparseBinaryReadout,
}

impl Gates {
    /// Greedy selection from 16 variables and their 120 pairwise products.
    pub fn fit(rows: &[(u64, bool)]) -> Result<Self, String> {
        Self::train(rows, 2)
    }

    /// Ablation with the same search and output cap, using single bits only.
    pub fn fit_linear(rows: &[(u64, bool)]) -> Result<Self, String> {
        Self::train(rows, 1)
    }

    /// Ablation without gate selection. Keep the low eight bits in input order.
    pub fn fit_fixed(rows: &[(u64, bool)]) -> Result<Self, String> {
        Self::train(rows, 0)
    }

    fn train(rows: &[(u64, bool)], degree: u8) -> Result<Self, String> {
        if rows.is_empty() || rows.len() > MAX_ROWS {
            return Err("expected 1..=1000000 training rows".into());
        }
        let mut totals = [0; 2];
        let mut grouped = BTreeMap::<u64, Counts>::new();
        for &(x, y) in rows {
            if x >= DOMAIN as u64 {
                return Err("premise signature exceeds 16 bits".into());
            }
            grouped.entry(x).or_default()[usize::from(y)] += 1;
            totals[usize::from(y)] += 1;
        }
        if totals.contains(&0) {
            return Err("both positive and negative examples are required".into());
        }
        let masks = if degree == 0 {
            (0..MAX_GATES).map(|i| 1 << i).collect()
        } else {
            select(&grouped, &[totals], degree, 0, MAX_GATES)
        };
        let routes = compile_routes(&masks)?;

        let (addresses, labels): (Vec<_>, Vec<_>) = rows
            .iter()
            .map(|&(x, y)| (u64::from(routes[x as usize]), y))
            .unzip();
        let counts = SparseBinaryReadout::fit(&addresses, &labels, masks.len())
            .map_err(|e| format!("premise counts: {e:?}"))?;
        let compiled = counts
            .compile_with_alpha(ALPHA, MAX_NODES)
            .map_err(|e| format!("premise trie: {e:?}"))?;
        Ok(Self {
            masks,
            routes,
            counts,
            compiled,
        })
    }

    /// Invalid signatures have lowest priority and never alias valid inputs.
    pub fn score(&self, x: u64) -> f64 {
        if x >= DOMAIN as u64 {
            return f64::NEG_INFINITY;
        }
        self.compiled
            .predict_one(u64::from(self.routes[x as usize]))
            .expect("validated SBG route")
    }

    /// Same learned address, with the original fixed-alpha prefix lookup.
    pub fn reference_score(&self, x: u64) -> f64 {
        if x >= DOMAIN as u64 {
            return f64::NEG_INFINITY;
        }
        self.counts
            .predict_with_alpha(u64::from(self.routes[x as usize]), ALPHA)
            .expect("validated SBG route")
    }

    pub(super) fn route(&self, x: u64) -> u8 {
        self.routes[x as usize]
    }

    pub fn selected(&self) -> &[u64] {
        &self.masks
    }

    pub fn stored_contexts(&self) -> usize {
        self.compiled.stored_contexts()
    }

    /// Live trie payload. Excludes the reference counts and routing table.
    pub fn node_bytes(&self) -> usize {
        self.compiled.node_bytes()
    }

    pub fn routing_bytes(&self) -> usize {
        self.routes.len()
    }
}

// One held-out row per label at every prefix. For a bin of size n, removal
// leaves KT = (count[label] - 0.5) / n and weight (n - 1) / (n - 1 + alpha).
// If the child disappears, its weight is zero. Only the addressed prefix and
// label are removed, so repeats and contradictory examples keep multiplicity.
fn loss(bins: &[Counts], parents: &[[f64; 2]]) -> (u64, Vec<[f64; 2]>) {
    let mut total = 0;
    let mut probabilities = vec![[0.0; 2]; bins.len()];
    for (i, bin) in bins.iter().enumerate() {
        let n = f64::from(bin[0] + bin[1]);
        for (y, &count) in bin.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let kt = (f64::from(count) - 0.5) / n;
            let p = if parents.is_empty() {
                kt
            } else {
                let w = (n - 1.0) / (n - 1.0 + ALPHA);
                w * kt + (1.0 - w) * parents[i % parents.len()][y]
            };
            probabilities[i][y] = p;
            total += (-f64::from(count) * p.log2() * MICROBITS).round() as u64;
        }
    }
    (total, probabilities)
}

// Multiple roots condition loss on a validated one-hot action. The action
// stays fixed while Compose searches only the remaining input coordinates.
pub(super) fn select(
    grouped: &BTreeMap<u64, Counts>,
    totals: &[Counts],
    degree: u8,
    skip: u8,
    limit: usize,
) -> Vec<u64> {
    // Shared Compose DAG on distinct TRAIN signatures. The largest case has
    // 136 candidate columns, each at most 65,536 bits.
    let support: Vec<u8> = (skip..INPUTS as u8).collect();
    let mut masks: Vec<_> = monomial_masks(&support, u32::from(degree))
        .into_iter()
        .filter(|&m| m != 0)
        .collect();
    masks.sort_unstable_by_key(|m| (m.count_ones(), *m));
    let mut net = Net::new(INPUTS as u8);
    let roots: Vec<_> = masks.iter().map(|&m| net.monomial(m)).collect();
    let (keys, counts): (Vec<_>, Vec<_>) = grouped.iter().map(|(&x, &c)| (x, c)).unzip();
    let vars: Vec<_> = (0..INPUTS)
        .map(|i| Col::from_fn(keys.len(), |j| keys[j] & (1 << i) != 0))
        .collect();
    let columns = net.eval_cols(&roots, &vars);
    let mut selected = Vec::new();
    let mut addresses: Vec<_> = keys
        .iter()
        .map(|x| {
            if skip == 0 {
                0
            } else {
                (x & ((1 << skip) - 1)).trailing_zeros() as usize
            }
        })
        .collect();
    let (mut current, mut parents) = loss(totals, &[]);
    for depth in 0..limit {
        let mut best = None;
        let mut lowest = current;
        let offset = totals.len() << depth;
        for (i, column) in columns.iter().enumerate() {
            if selected.contains(&masks[i]) {
                continue;
            }
            let mut bins = vec![[0; 2]; 2 * offset];
            for (j, &[a, b]) in counts.iter().enumerate() {
                let k = addresses[j] + usize::from(column.get(j)) * offset;
                bins[k][0] += a;
                bins[k][1] += b;
            }
            // Do not reward a redundant bit merely for smoothing again.
            if !(0..offset).any(|k| bins[k] != [0; 2] && bins[k + offset] != [0; 2]) {
                continue;
            }
            let (value, probabilities) = loss(&bins, &parents);
            if value < lowest {
                lowest = value;
                best = Some((i, probabilities));
            }
        }
        let Some((i, probabilities)) = best else {
            break;
        };
        selected.push(masks[i]);
        for j in columns[i].iter_ones() {
            addresses[j] += offset;
        }
        parents = probabilities;
        current = lowest;
    }
    selected
}

fn trace_error(e: impl std::fmt::Debug) -> String {
    format!("SBG projection: {e:?}")
}

fn compile_routes(masks: &[u64]) -> Result<Vec<u8>, String> {
    project(&masks.iter().map(|&m| vec![m as u16]).collect::<Vec<_>>())
}

// Materialize the exact SBG projection once. Exhaustively compare every
// output (possibly an XOR of products) with Tutor's scalar ANF evaluator.
pub(super) fn project(outputs_anf: &[Vec<u16>]) -> Result<Vec<u8>, String> {
    if outputs_anf.len() > MAX_GATES || outputs_anf.iter().any(|p| p.len() > 64) {
        return Err("invalid ANF projection width".into());
    }
    if outputs_anf.is_empty() {
        return Ok(vec![0; DOMAIN]);
    }
    let lane = (0..INPUTS)
        .map(|bit| SbgCoordinate {
            field: SbgField::Value,
            bit,
        })
        .collect();
    let outputs = (0..outputs_anf.len())
        .map(|bit| SbgCoordinate {
            field: SbgField::Routing,
            bit,
        })
        .collect();
    let plan = SbgAnfPlan::<INPUTS, DOMAIN>::new(vec![lane], outputs).map_err(trace_error)?;
    let scalar: Vec<Vec<u32>> = outputs_anf
        .iter()
        .map(|p| p.iter().copied().map(u32::from).collect())
        .collect();
    let gates = outputs_anf
        .iter()
        .map(|terms| Pvp6Gate::from_monomials(terms))
        .collect::<Result<Vec<_>, _>>()
        .map_err(trace_error)?;
    let bank = Pvp6Bank::<DOMAIN>::new(gates).map_err(trace_error)?;
    // An identity polynomial can contain several monomials. The native
    // mixed-density contract checks every gate against this exact maximum.
    let density = outputs_anf.iter().map(Vec::len).max().unwrap() as u32;
    let workload = Pvp6Workload::new(density, 1, 1, Pvp6PopulationProfile::AffineUniform);
    let path = Pvp6ExecutionPath::Scalar(Pvp6Architecture::SparseAnfScan);
    let mut state = SemanticState::<INPUTS>::zeroed().map_err(trace_error)?;
    let mut routes = Vec::with_capacity(DOMAIN);
    for x in 0..DOMAIN {
        for bit in 0..INPUTS {
            state
                .value
                .set(bit, x & (1 << bit) != 0)
                .map_err(trace_error)?;
        }
        let queries = plan.queries(&state).map_err(trace_error)?;
        let batch = if density == 1 {
            bank.evaluate_on(path, workload, &queries)
        } else {
            bank.evaluate_bounded_on(path, workload, &queries)
        }
        .map_err(trace_error)?;
        plan.apply_into(&mut state, &batch).map_err(trace_error)?;
        let mut route = 0;
        for (i, terms) in scalar.iter().enumerate() {
            let value = state.routing.get(i).map_err(trace_error)?;
            if value != evaluate(terms, &[u64::MAX], x as u32) {
                return Err("SBG disagrees with Tutor ANF".into());
            }
            route |= u8::from(value) << i;
        }
        routes.push(route);
    }
    Ok(routes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervised_product_changes_rank_and_replays() {
        let rows: Vec<_> = (0u64..128).map(|i| ((i % 4) << 12, i % 4 == 3)).collect();
        let model = Gates::fit(&rows).unwrap();
        let low = Gates::fit_fixed(&rows).unwrap();
        let linear = Gates::fit_linear(&rows).unwrap();
        assert_eq!(model.selected()[0], 3 << 12);
        assert!(linear.selected().iter().all(|m| m.count_ones() == 1));
        assert_eq!(low.score(0).to_bits(), low.score(3 << 12).to_bits());
        assert!(model.score(3 << 12) > model.score(1 << 12));
        let reversed: Vec<_> = rows.into_iter().rev().collect();
        assert_eq!(Gates::fit(&reversed).unwrap().selected(), model.selected());
        assert_eq!(model.routing_bytes(), DOMAIN);
        assert!(model.stored_contexts() <= MAX_NODES);
        for x in 0..DOMAIN as u64 {
            assert_eq!(model.score(x).to_bits(), model.reference_score(x).to_bits());
        }
    }

    #[test]
    fn equal_inputs_with_opposite_labels_do_not_produce_a_fake_split() {
        let model = Gates::fit(&[(1, true), (1, false)]).unwrap();
        assert!(model.selected().is_empty());
        assert_eq!(model.score(3), 0.5);
    }

    #[test]
    fn reject_invalid_training_and_never_alias_out_of_range_queries() {
        assert!(Gates::fit(&[]).is_err());
        assert!(Gates::fit(&[(1, true)]).is_err());
        assert!(Gates::fit(&[(1 << INPUTS, true), (0, false)]).is_err());
        let model = Gates::fit(&[(1, true), (0, false)]).unwrap();
        assert!(!model.score(1 << INPUTS).is_finite());
    }
}
