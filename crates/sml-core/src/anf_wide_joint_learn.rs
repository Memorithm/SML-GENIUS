//! Bounded exact joint GF(2) coefficient learner for a *declared* monomial basis.
//! No free support search, noisy fit, TEST input, or implicit model mutation.
use crate::anf_local_incremental::LaneData;
use crate::anf_wide_sparse::{construction_bound, WideAnfError, WideAnfGate, WideAnfLimits};
use std::mem::size_of;

const MAX_DECLARED: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointLimits {
    pub max_rows: u64,
    pub max_feature_refs: usize,
    pub max_workspace_bytes: usize,
    pub max_feature_ands: u64,
    pub max_row_scans: u64,
    pub max_word_xors: u64,
    pub max_backsolve_words: u64,
    pub max_export_steps: u64,
    pub gate: WideAnfLimits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointError {
    Shape,
    Budget,
    Allocation,
    Contradiction,
    Underdetermined { rank: usize, columns: usize },
    Export(WideAnfError),
    ExportMismatch,
}
impl From<WideAnfError> for JointError {
    fn from(value: WideAnfError) -> Self {
        Self::Export(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointReceipt {
    pub rows: u64,
    pub columns: usize,
    pub rank: usize,
    pub active_terms: usize,
    /// Logical temporary payload only; allocator overhead and gate representation are separate.
    pub workspace_bytes: usize,
    /// Conservative extra logical temporary payload of the native constructor.
    pub construction_temporary_bytes: usize,
    pub feature_ands: u64,
    pub row_scans: u64,
    pub word_xors: u64,
    pub backsolve_words: u64,
    pub export_steps: u64,
    pub gate_payload_bytes: usize,
}
#[derive(Debug)]
pub struct JointFit {
    pub gate: WideAnfGate,
    pub receipt: JointReceipt,
}

fn alloc<T: Clone>(count: usize, value: T) -> Result<Vec<T>, JointError> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(count)
        .map_err(|_| JointError::Allocation)?;
    result.resize(count, value);
    Ok(result)
}
fn copy<T: Copy>(values: &[T]) -> Result<Vec<T>, JointError> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(values.len())
        .map_err(|_| JointError::Allocation)?;
    result.extend_from_slice(values);
    Ok(result)
}
fn add_bytes(total: usize, count: usize, width: usize) -> Result<usize, JointError> {
    count
        .checked_mul(width)
        .and_then(|b| total.checked_add(b))
        .ok_or(JointError::Budget)
}
fn rows(data: &LaneData, max_rows: u64) -> Result<u64, JointError> {
    if data.target_bits != 1 || data.input_bits == 0 || data.blocks.is_empty() {
        return Err(JointError::Shape);
    }
    let mut result = 0u64;
    for block in &data.blocks {
        if block.steps != 1
            || block.inputs.len() != data.input_bits
            || block.targets.len() != 1
            || block.valid == 0
        {
            return Err(JointError::Shape);
        }
        result = result
            .checked_add(u64::from(block.valid.count_ones()))
            .ok_or(JointError::Budget)?;
        if result > max_rows {
            return Err(JointError::Budget);
        }
    }
    Ok(result)
}
fn get_bit(words: &[u64], index: usize) -> bool {
    words[index / 64] >> (index % 64) & 1 != 0
}
fn set_bit(words: &mut [u64], index: usize) {
    words[index / 64] |= 1u64 << (index % 64);
}

/// Learn only identifiable, noiseless coefficients. Inputs address the global
/// source; feature indices are strictly increasing indices into `wiring`.
/// Empty feature denotes a constant. Duplicate columns by identity are refused;
/// algebraically dependent columns are refused via rank, even if not duplicates.
pub fn fit_joint_wide_anf(
    train: &LaneData,
    wiring: &[usize],
    features: &[Vec<usize>],
    limits: JointLimits,
) -> Result<JointFit, JointError> {
    let p = features.len();
    let k = wiring.len();
    if p == 0 || k == 0 || p > MAX_DECLARED || k > MAX_DECLARED {
        return Err(JointError::Shape);
    }
    if k > limits.gate.max_fan_in {
        return Err(JointError::Budget);
    }
    let row_count = rows(train, limits.max_rows)?;
    let mut refs = 0usize;
    for f in features {
        if f.len() > k || f.windows(2).any(|w| w[0] >= w[1]) || f.iter().any(|&v| v >= k) {
            return Err(JointError::Shape);
        }
        refs = refs.checked_add(f.len()).ok_or(JointError::Budget)?;
        if refs > limits.max_feature_refs {
            return Err(JointError::Budget);
        }
    }
    let words = (p + 1).div_ceil(64);
    let matrix_words = p.checked_mul(words).ok_or(JointError::Budget)?;
    // Account for simultaneous scratch, basis, row, coefficient, feature words,
    // validation index arrays and bounded owned export input/reference storage.
    let mut bytes = 0;
    for (count, width) in [
        (matrix_words, 8),
        (words, 8),
        (words, 8),
        (p, 8),
        (p, 1),
        (p, size_of::<usize>()),
        (k, size_of::<usize>()),
        (k, size_of::<usize>()),
        (p, size_of::<Vec<usize>>()),
        (refs, size_of::<usize>()),
    ] {
        bytes = add_bytes(bytes, count, width)?;
    }
    let feature_ands = (refs as u64)
        .checked_mul(train.blocks.len() as u64)
        .ok_or(JointError::Budget)?;
    // Two full column passes per row: pack and pivot search. Exact XOR work
    // is charged on each elimination independently, and backsolve separately.
    let row_scan_ceiling = row_count
        .checked_mul(p as u64)
        .and_then(|v| v.checked_mul(2))
        .ok_or(JointError::Budget)?;
    let backsolve_words = (p as u64)
        .checked_mul(words as u64)
        .ok_or(JointError::Budget)?;
    if bytes > limits.max_workspace_bytes
        || feature_ands > limits.max_feature_ands
        || row_scan_ceiling > limits.max_row_scans
        || backsolve_words > limits.max_backsolve_words
    {
        return Err(JointError::Budget);
    }
    let mut wi = copy(wiring)?;
    wi.sort_unstable();
    if wi[k - 1] >= train.input_bits || wi.windows(2).any(|w| w[0] == w[1]) {
        return Err(JointError::Shape);
    }
    let mut order = alloc(p, 0usize)?;
    for (i, v) in order.iter_mut().enumerate() {
        *v = i;
    }
    order.sort_unstable_by(|&a, &b| features[a].cmp(&features[b]));
    if order.windows(2).any(|w| features[w[0]] == features[w[1]]) {
        return Err(JointError::Shape);
    }
    drop(order);
    drop(wi);
    let mut basis = alloc(matrix_words, 0u64)?;
    let mut seen = alloc(p, 0u8)?;
    let mut lane = alloc(p, 0u64)?;
    let mut row = alloc(words, 0u64)?;
    let mut rank = 0usize;
    let mut xors = 0u64;
    let mut scans = 0u64;
    for block in &train.blocks {
        for (f, l) in features.iter().zip(&mut lane) {
            *l = f
                .iter()
                .fold(u64::MAX, |word, &i| word & block.inputs[wiring[i]]);
        }
        let mut valid = block.valid;
        while valid != 0 {
            let bit = valid.trailing_zeros();
            valid &= valid - 1;
            row.fill(0);
            for (j, &word) in lane.iter().enumerate() {
                if word >> bit & 1 != 0 {
                    set_bit(&mut row, j);
                }
            }
            scans += p as u64;
            if block.targets[0] >> bit & 1 != 0 {
                set_bit(&mut row, p);
            }
            let mut inserted = false;
            for (j, pivot) in seen.iter_mut().enumerate() {
                scans += 1;
                if !get_bit(&row, j) {
                    continue;
                }
                let offset = j * words;
                if *pivot == 0 {
                    basis[offset..offset + words].copy_from_slice(&row);
                    *pivot = 1;
                    rank += 1;
                    inserted = true;
                    break;
                }
                let start = j / 64;
                xors = xors
                    .checked_add((words - start) as u64)
                    .ok_or(JointError::Budget)?;
                if xors > limits.max_word_xors {
                    return Err(JointError::Budget);
                }
                for (a, b) in row[start..]
                    .iter_mut()
                    .zip(&basis[offset + start..offset + words])
                {
                    *a ^= *b;
                }
            }
            if !inserted && get_bit(&row, p) {
                return Err(JointError::Contradiction);
            }
        }
    }
    if rank != p {
        return Err(JointError::Underdetermined { rank, columns: p });
    }
    let mut coefficients = alloc(words, 0u64)?;
    for j in (0..p).rev() {
        let pivot = &basis[j * words..(j + 1) * words];
        let parity = pivot
            .iter()
            .zip(&coefficients)
            .fold(0u32, |acc, (a, b)| acc ^ (a & b).count_ones())
            & 1
            != 0;
        if get_bit(pivot, p) ^ parity {
            set_bit(&mut coefficients, j);
        }
    }
    drop(basis);
    drop(seen);
    drop(lane);
    drop(row);
    let active_terms = (0..p).filter(|&j| get_bit(&coefficients, j)).count();
    let active_refs = features
        .iter()
        .enumerate()
        .filter(|(j, _)| get_bit(&coefficients, *j))
        .try_fold(0usize, |s, (_, f)| {
            s.checked_add(f.len()).ok_or(JointError::Budget)
        })?;
    if active_terms > limits.gate.max_monomials || active_refs > limits.gate.max_term_input_refs {
        return Err(JointError::Budget);
    }
    // Bound the constructor BEFORE allocating the exported basis or calling
    // WideAnfGate: canonical headers, cloned validation indices and sparse
    // transition keys/values can dominate a small basis with a long term.
    let construction = construction_bound(k, active_terms, active_refs, limits.gate)?;
    let workspace_bytes = add_bytes(
        bytes
            .checked_add(construction.temporary_bytes)
            .ok_or(JointError::Budget)?,
        construction.evaluation_scratch_words,
        size_of::<u64>(),
    )?;
    let export_step_ceiling = (construction.evaluation_scratch_words as u64)
        .checked_add(active_terms as u64)
        .and_then(|v| v.checked_mul(train.blocks.len() as u64))
        .ok_or(JointError::Budget)?;
    if workspace_bytes > limits.max_workspace_bytes || export_step_ceiling > limits.max_export_steps
    {
        return Err(JointError::Budget);
    }
    let mut active = Vec::new();
    active
        .try_reserve_exact(active_terms)
        .map_err(|_| JointError::Allocation)?;
    for (j, f) in features.iter().enumerate() {
        if get_bit(&coefficients, j) {
            active.push(copy(f)?);
        }
    }
    let gate = WideAnfGate::from_monomials(copy(wiring)?, active, train.input_bits, limits.gate)?;
    // The preflight already covered this upper bound. Fail closed if a future
    // constructor implementation exceeds its declared logical scratch bound.
    if gate.scratch_words() > construction.evaluation_scratch_words {
        return Err(JointError::Budget);
    }
    let export_steps = (gate.scratch_words() as u64)
        .checked_add(gate.active_monomials() as u64)
        .and_then(|v| v.checked_mul(train.blocks.len() as u64))
        .ok_or(JointError::Budget)?;
    if workspace_bytes > limits.max_workspace_bytes || export_steps > limits.max_export_steps {
        return Err(JointError::Budget);
    }
    let mut scratch = alloc(gate.scratch_words(), 0u64)?;
    for block in &train.blocks {
        if (gate.evaluate_lanes(&block.inputs, &mut scratch)? ^ block.targets[0]) & block.valid != 0
        {
            return Err(JointError::ExportMismatch);
        }
    }
    let gate_payload_bytes = gate.payload_bytes();
    Ok(JointFit {
        gate,
        receipt: JointReceipt {
            rows: row_count,
            columns: p,
            rank,
            active_terms,
            workspace_bytes,
            construction_temporary_bytes: construction.temporary_bytes,
            feature_ands,
            row_scans: scans,
            word_xors: xors,
            backsolve_words,
            export_steps,
            gate_payload_bytes,
        },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairedReceipt {
    pub rows: u64,
    pub parent_errors: u64,
    pub candidate_errors: u64,
    pub corrections: u64,
    pub losses: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairedLimits {
    pub max_rows: u64,
    pub max_gate_calls: u64,
    pub max_scratch_words: usize,
    pub max_evaluation_steps: u64,
}
pub fn compare_wide_anf(
    parent: &WideAnfGate,
    candidate: &WideAnfGate,
    data: &LaneData,
    limits: PairedLimits,
) -> Result<PairedReceipt, JointError> {
    let n = rows(data, limits.max_rows)?;
    if (data.blocks.len() as u64)
        .checked_mul(2)
        .ok_or(JointError::Budget)?
        > limits.max_gate_calls
        || parent
            .scratch_words()
            .checked_add(candidate.scratch_words())
            .ok_or(JointError::Budget)?
            > limits.max_scratch_words
    {
        return Err(JointError::Budget);
    }
    let work = [
        parent.scratch_words(),
        parent.active_monomials(),
        candidate.scratch_words(),
        candidate.active_monomials(),
    ]
    .iter()
    .try_fold(0u64, |sum, &v| {
        sum.checked_add(v as u64).ok_or(JointError::Budget)
    })?
    .checked_mul(data.blocks.len() as u64)
    .ok_or(JointError::Budget)?;
    if work > limits.max_evaluation_steps {
        return Err(JointError::Budget);
    }
    let mut a = alloc(parent.scratch_words(), 0u64)?;
    let mut b = alloc(candidate.scratch_words(), 0u64)?;
    let mut out = PairedReceipt {
        rows: n,
        parent_errors: 0,
        candidate_errors: 0,
        corrections: 0,
        losses: 0,
    };
    for block in &data.blocks {
        let p = (parent.evaluate_lanes(&block.inputs, &mut a)? ^ block.targets[0]) & block.valid;
        let c = (candidate.evaluate_lanes(&block.inputs, &mut b)? ^ block.targets[0]) & block.valid;
        out.parent_errors += u64::from(p.count_ones());
        out.candidate_errors += u64::from(c.count_ones());
        out.corrections += u64::from((p & !c).count_ones());
        out.losses += u64::from((!p & c).count_ones());
    }
    Ok(out)
}
/// A strict DEV gain and no lost previously correct predictions in either panel.
/// Separate data provenance and TEST independence are the caller's responsibility.
fn admits_joint_candidate(dev: PairedReceipt, retention: PairedReceipt) -> bool {
    dev.rows > 0
        && retention.rows > 0
        && dev.corrections > 0
        && dev.losses == 0
        && retention.losses == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointAdmission {
    pub dev: PairedReceipt,
    pub retention: PairedReceipt,
    pub accepted: bool,
}
pub fn qualify_joint_candidate(
    parent: &WideAnfGate,
    candidate: &WideAnfGate,
    dev: &LaneData,
    retention: &LaneData,
    limits: PairedLimits,
) -> Result<JointAdmission, JointError> {
    if dev.input_bits != retention.input_bits {
        return Err(JointError::Shape);
    }
    let dev = compare_wide_anf(parent, candidate, dev, limits)?;
    let retention = compare_wide_anf(parent, candidate, retention, limits)?;
    Ok(JointAdmission {
        dev,
        retention,
        accepted: admits_joint_candidate(dev, retention),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_local_incremental::LaneBlock;
    fn gate_limits() -> WideAnfLimits {
        WideAnfLimits::new(4096, 4096, 1 << 20, 1 << 20, 1 << 18)
    }
    fn fit_limits() -> JointLimits {
        JointLimits {
            max_rows: 8192,
            max_feature_refs: 8192,
            max_workspace_bytes: 1 << 22,
            max_feature_ands: 1 << 26,
            max_row_scans: 1 << 27,
            max_word_xors: 1 << 29,
            max_backsolve_words: 1 << 24,
            max_export_steps: 1 << 26,
            gate: gate_limits(),
        }
    }
    fn paired_limits() -> PairedLimits {
        PairedLimits {
            max_rows: 8192,
            max_gate_calls: 1000,
            max_scratch_words: 1 << 18,
            max_evaluation_steps: 1 << 28,
        }
    }
    fn next(s: &mut u64) -> u64 {
        *s = s.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = *s;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn oracle(wiring: &[usize], terms: &[Vec<usize>], source: &[u64]) -> u64 {
        terms.iter().fold(0, |p, f| {
            p ^ f.iter().fold(u64::MAX, |v, &i| v & source[wiring[i]])
        })
    }
    fn data(k: usize, wiring: &[usize], terms: &[Vec<usize>], n: usize, mut seed: u64) -> LaneData {
        let blocks = (0..n.div_ceil(64))
            .map(|j| {
                let inputs = (0..k).map(|_| next(&mut seed)).collect::<Vec<_>>();
                let target = oracle(wiring, terms, &inputs);
                let rem = n - j * 64;
                LaneBlock {
                    steps: 1,
                    inputs,
                    targets: vec![target],
                    valid: if rem >= 64 {
                        u64::MAX
                    } else {
                        (1u64 << rem) - 1
                    },
                }
            })
            .collect();
        LaneData {
            input_bits: k,
            target_bits: 1,
            blocks,
        }
    }
    fn features(k: usize) -> Vec<Vec<usize>> {
        let mut f = vec![vec![]];
        f.extend((0..k).map(|i| vec![i]));
        f.extend([
            vec![0, 1],
            vec![2, 3],
            vec![4, 5, 6],
            vec![7, 8, 9, 10],
            vec![1, 3],
            vec![5, 7],
            vec![0, 3, 7],
            vec![1, 2, 4, 8],
        ]);
        f
    }
    #[test]
    fn exact_joint_fan_in_16_to_1024_and_test_only_after_admission() {
        for k in [16, 32, 64, 256, 1024] {
            let w = (0..k).rev().collect::<Vec<_>>();
            let f = features(k);
            let old = vec![vec![], vec![k - 1], vec![4, 5, 6]];
            let mut desired = old.clone();
            desired.extend([vec![0, 1], vec![2, 3], vec![7, 8, 9, 10]]);
            let train = data(k, &w, &desired, 3 * f.len() + 17, 0x9111 + k as u64);
            let parent =
                WideAnfGate::from_monomials(w.clone(), old.clone(), k, gate_limits()).unwrap();
            let fit = fit_joint_wide_anf(&train, &w, &f, fit_limits()).unwrap();
            let dev = data(k, &w, &desired, 1001, 9917 + k as u64);
            let mut retain = data(k, &w, &old, 1003, 7329 + k as u64);
            for b in &mut retain.blocks {
                for j in [0, 2, 7] {
                    b.inputs[w[j]] = 0;
                }
                b.targets[0] = oracle(&w, &old, &b.inputs);
            }
            let a = qualify_joint_candidate(&parent, &fit.gate, &dev, &retain, paired_limits())
                .unwrap();
            assert!(a.accepted);
            assert_eq!(a.dev.losses, 0);
            assert_eq!(a.retention.losses, 0);
            let test = data(k, &w, &desired, 2049, 93243 + k as u64);
            let h = compare_wide_anf(&parent, &fit.gate, &test, paired_limits()).unwrap();
            assert_eq!(h.candidate_errors, 0);
            assert_eq!(fit.receipt.rank, f.len());
            assert_eq!(fit.receipt.active_terms, 6);
            println!("k={k} {:?} dev={:?} test={:?}", fit.receipt, a.dev, h);
        }
    }
    #[test]
    fn no_loss_rejects_equal_totals_and_old_domain_regression() {
        let k = 16;
        let w = (0..k).rev().collect::<Vec<_>>();
        let f = features(k);
        let old = vec![vec![], vec![k - 1]];
        let mut desired = old.clone();
        desired.push(vec![0, 1]);
        let parent = WideAnfGate::from_monomials(w.clone(), old.clone(), k, gate_limits()).unwrap();
        let fit =
            fit_joint_wide_anf(&data(k, &w, &desired, 200, 94), &w, &f, fit_limits()).unwrap();
        let dev = data(k, &w, &desired, 257, 199);
        let retain = data(k, &w, &old, 257, 159);
        let rejected =
            qualify_joint_candidate(&parent, &fit.gate, &dev, &retain, paired_limits()).unwrap();
        assert!(rejected.retention.losses > 0);
        assert!(!rejected.accepted);
        let mut equal = data(k, &w, &old, 2, 78);
        equal.blocks[0].inputs[w[0]] = 3;
        equal.blocks[0].inputs[w[1]] = 3;
        equal.blocks[0].targets[0] = oracle(&w, &old, &equal.blocks[0].inputs) ^ 1;
        let r = compare_wide_anf(&parent, &fit.gate, &equal, paired_limits()).unwrap();
        assert_eq!(
            (r.parent_errors, r.candidate_errors, r.corrections, r.losses),
            (1, 1, 1, 1)
        );
        assert!(
            !qualify_joint_candidate(&parent, &fit.gate, &dev, &equal, paired_limits())
                .unwrap()
                .accepted
        );
    }
    #[test]
    fn refuses_shapes_rank_inconsistency_and_all_budgets() {
        let k = 16;
        let w = (0..k).rev().collect::<Vec<_>>();
        let f = features(k);
        let terms = vec![vec![0, 1]];
        let train = data(k, &w, &terms, 200, 96);
        let mut bad = train.clone();
        bad.blocks[0].valid = 0;
        assert!(matches!(
            fit_joint_wide_anf(&bad, &w, &f, fit_limits()),
            Err(JointError::Shape)
        ));
        let mut dup = f.clone();
        dup.push(vec![]);
        assert!(matches!(
            fit_joint_wide_anf(&train, &w, &dup, fit_limits()),
            Err(JointError::Shape)
        ));
        let mut duplicate = train.clone();
        let mut b = duplicate.blocks[0].clone();
        b.targets[0] ^= 1;
        duplicate.blocks.push(b);
        assert!(matches!(
            fit_joint_wide_anf(&duplicate, &w, &f, fit_limits()),
            Err(JointError::Contradiction)
        ));
        let mut linked = train.clone();
        for b in &mut linked.blocks {
            b.inputs[w[1]] = b.inputs[w[0]];
            b.targets[0] = oracle(&w, &terms, &b.inputs);
        }
        assert!(matches!(
            fit_joint_wide_anf(&linked, &w, &f, fit_limits()),
            Err(JointError::Underdetermined { .. })
        ));
        for mut l in [fit_limits(); 8].into_iter().enumerate().map(|(i, mut l)| {
            match i {
                0 => l.max_rows = 0,
                1 => l.max_feature_refs = 0,
                2 => l.max_workspace_bytes = 0,
                3 => l.max_feature_ands = 0,
                4 => l.max_row_scans = 0,
                5 => l.max_word_xors = 0,
                6 => l.max_backsolve_words = 0,
                _ => l.max_export_steps = 0,
            };
            l
        }) {
            assert!(matches!(
                fit_joint_wide_anf(&train, &w, &f, l),
                Err(JointError::Budget)
            ));
            l.max_rows = 1;
            assert!(matches!(
                fit_joint_wide_anf(&train, &w, &f, l),
                Err(JointError::Budget)
            ));
        }
    }
    #[test]
    fn exhaustive_three_variable_functions_and_invalid_lanes() {
        let wiring = [2, 0, 1];
        let features = (0..8usize)
            .map(|mask| (0..3).filter(|i| mask & (1 << i) != 0).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let inputs = (0..3)
            .map(|i| (0..8).fold(0u64, |word, lane| word | (((lane >> i) & 1) as u64) << lane))
            .collect::<Vec<_>>();
        for truth in 0..256u64 {
            let first = LaneData {
                input_bits: 3,
                target_bits: 1,
                blocks: vec![LaneBlock {
                    steps: 1,
                    inputs: inputs.clone(),
                    targets: vec![truth],
                    valid: 0xff,
                }],
            };
            let mut poison = first.clone();
            poison.blocks[0].targets[0] |= !0xffu64;
            let a = fit_joint_wide_anf(&first, &wiring, &features, fit_limits()).unwrap();
            let b = fit_joint_wide_anf(&poison, &wiring, &features, fit_limits()).unwrap();
            assert_eq!(a.gate, b.gate);
            assert_eq!(a.receipt.rank, 8);
            let mut scratch = vec![0; a.gate.scratch_words()];
            assert_eq!(
                a.gate.evaluate_lanes(&inputs, &mut scratch).unwrap() & 0xff,
                truth
            );
        }
    }
    #[test]
    fn long_sparse_term_constructor_is_preflight_bounded() {
        let k = 4096;
        let wiring = (0..k).collect::<Vec<_>>();
        let feature = vec![wiring.clone()];
        let train = LaneData {
            input_bits: k,
            target_bits: 1,
            blocks: vec![LaneBlock {
                steps: 1,
                inputs: vec![u64::MAX; k],
                targets: vec![1],
                valid: 1,
            }],
        };
        let plenty = fit_joint_wide_anf(&train, &wiring, &feature, fit_limits()).unwrap();
        assert_eq!(plenty.receipt.active_terms, 1);
        assert_eq!(plenty.gate.scratch_words(), k + 1);
        let bound = construction_bound(k, 1, k, gate_limits()).unwrap();
        assert_eq!(
            bound.temporary_bytes,
            k * size_of::<usize>()
                + size_of::<Vec<usize>>()
                + k * size_of::<((usize, usize), usize)>()
        );
        assert_eq!(
            plenty.receipt.construction_temporary_bytes,
            bound.temporary_bytes
        );
        let old_limit = plenty.receipt.workspace_bytes - bound.temporary_bytes;
        let mut restricted = fit_limits();
        restricted.max_workspace_bytes = old_limit;
        assert!(matches!(
            fit_joint_wide_anf(&train, &wiring, &feature, restricted),
            Err(JointError::Budget)
        ));
        restricted.max_workspace_bytes = plenty.receipt.workspace_bytes - 1;
        assert!(matches!(
            fit_joint_wide_anf(&train, &wiring, &feature, restricted),
            Err(JointError::Budget)
        ));
        restricted.max_workspace_bytes = plenty.receipt.workspace_bytes;
        assert_eq!(
            fit_joint_wide_anf(&train, &wiring, &feature, restricted)
                .unwrap()
                .gate,
            plenty.gate
        );
        println!(
            "old_limit={old_limit} corrected_bound={} constructor_temporary={}",
            plenty.receipt.workspace_bytes, bound.temporary_bytes
        );
    }
}
