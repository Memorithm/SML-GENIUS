//! Bounded portable execution lowering of the accepted native ANF program.
//! Each record is eight u32 values (32 bytes). No device is opened here.
use super::{NativeAnfOp, NativeAnfProgram, NativeProgramError};
use crate::anf_wide_sparse::{PortablePrefixEvent, WideAnfError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeAnfGpuLimits {
    pub max_records: usize,
    pub max_plan_bytes: usize,
    pub max_pruning_temp_bytes: usize,
    pub max_scratch_words: usize,
}

/// Validated, immutable, backend-neutral command stream. Portable devices use
/// two adjacent u32 halves for each u64 lane word. Every invocation processes
/// one independent packed block; scratch is private to that block.
#[derive(Debug)]
pub struct NativeAnfGpuPlan {
    records: Vec<[u32; 8]>,
    inputs: u32,
    scratch_words: u32,
    output: u32,
}
impl NativeAnfGpuPlan {
    #[must_use]
    pub fn records(&self) -> &[[u32; 8]] {
        &self.records
    }
    #[must_use]
    pub const fn inputs(&self) -> u32 {
        self.inputs
    }
    #[must_use]
    pub const fn scratch_words(&self) -> u32 {
        self.scratch_words
    }
    #[must_use]
    pub const fn output(&self) -> u32 {
        self.output
    }
    #[must_use]
    pub fn logical_bytes(&self) -> usize {
        self.records.len() * 32
    }
}

const TRUTH: u32 = 1;
const WIDE: u32 = 2;
const PROBE: u32 = 3;
const PREFIX: u32 = 4;
fn narrow(x: usize) -> Result<u32, WideAnfError> {
    u32::try_from(x).map_err(|_| WideAnfError::BudgetExceeded)
}

impl NativeAnfProgram {
    /// Compile directly from the validated program, preserving native prefix
    /// order, term XOR and probes. Dense local gates stay bounded by their
    /// existing local coefficient table; no whole-network expansion.
    pub fn prepare_gpu_plan(
        &self,
        limits: NativeAnfGpuLimits,
    ) -> Result<NativeAnfGpuPlan, NativeProgramError> {
        let count = self.operations.iter().try_fold(0usize, |n, op| {
            let add = match op {
                NativeAnfOp::Truth2 { .. } => 1,
                NativeAnfOp::Wide(g) => g.portable_prefix_upper()?,
            };
            n.checked_add(add).ok_or(WideAnfError::BudgetExceeded)
        })?;
        let bytes = count.checked_mul(32).ok_or(NativeProgramError::Budget)?;
        // Bound record indices and worst counters (two ANDs per probe).
        if count > limits.max_records
            || bytes > limits.max_plan_bytes
            || count > (u32::MAX / 2) as usize
            || self.scratch > limits.max_scratch_words
        {
            return Err(NativeProgramError::Budget);
        }
        let inputs = narrow(self.inputs)?;
        let output = narrow(self.output)?;
        let scratch_words = narrow(self.scratch)?;
        let root = self
            .inputs
            .checked_add(self.operations.len())
            .ok_or(NativeProgramError::Budget)?;
        let mut records = Vec::new();
        records
            .try_reserve_exact(count)
            .map_err(|_| NativeProgramError::Allocation)?;
        for (i, op) in self.operations.iter().enumerate() {
            let dst = narrow(self.inputs + i)?;
            match op {
                NativeAnfOp::Truth2 { left, right, table } => records.push([
                    TRUTH,
                    dst,
                    narrow(*left)?,
                    narrow(*right)?,
                    u32::from(table.code()),
                    0,
                    0,
                    0,
                ]),
                NativeAnfOp::Wide(g) => {
                    let mut nodes_start = 0usize;
                    let mut node_index = 0usize;
                    g.emit_portable_prefix(limits.max_pruning_temp_bytes, |event| {
                        if records.len() >= count {
                            return Err(WideAnfError::BudgetExceeded);
                        }
                        match event {
                            PortablePrefixEvent::Header {
                                nodes,
                                probes,
                                constant,
                                dense,
                            } => {
                                nodes_start = records
                                    .len()
                                    .checked_add(1 + probes)
                                    .ok_or(WideAnfError::BudgetExceeded)?;
                                records.push([
                                    WIDE,
                                    dst,
                                    narrow(nodes)?,
                                    narrow(probes)?,
                                    u32::from(constant),
                                    u32::from(dense),
                                    narrow(root)?,
                                    0,
                                ]);
                            }
                            PortablePrefixEvent::Probe([a, b, c]) => records.push([
                                PROBE,
                                narrow(a)?,
                                narrow(b)?,
                                narrow(c)?,
                                0,
                                0,
                                0,
                                0,
                            ]),
                            PortablePrefixEvent::Node {
                                parent,
                                source,
                                end,
                                terminal,
                            } => {
                                let node_dst = root
                                    .checked_add(node_index + 1)
                                    .ok_or(WideAnfError::BudgetExceeded)?;
                                let parent = root
                                    .checked_add(parent)
                                    .ok_or(WideAnfError::BudgetExceeded)?;
                                let end_pc = nodes_start
                                    .checked_add(end)
                                    .ok_or(WideAnfError::BudgetExceeded)?;
                                if node_dst >= self.scratch
                                    || parent >= node_dst
                                    || source >= dst as usize
                                    || end_pc <= records.len()
                                    || end_pc > count
                                {
                                    return Err(WideAnfError::InvalidNetwork);
                                }
                                records.push([
                                    PREFIX,
                                    narrow(node_dst)?,
                                    narrow(parent)?,
                                    narrow(source)?,
                                    narrow(end_pc)?,
                                    u32::from(terminal),
                                    dst,
                                    0,
                                ]);
                                node_index += 1;
                            }
                        }
                        Ok(())
                    })?;
                }
            }
        }
        Ok(NativeAnfGpuPlan {
            records,
            inputs,
            scratch_words,
            output,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anf_native_program::NativeProgramLimits;
    use crate::anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy};
    use crate::train::TruthTable2;

    fn limits() -> NativeAnfGpuLimits {
        NativeAnfGpuLimits {
            max_records: 16384,
            max_plan_bytes: 1 << 20,
            max_pruning_temp_bytes: 1 << 20,
            max_scratch_words: 1 << 20,
        }
    }
    fn plimits() -> NativeProgramLimits {
        NativeProgramLimits {
            max_inputs: 4096,
            max_operations: 4096,
            max_program_payload_bytes: 1 << 24,
            max_scratch_words: 1 << 20,
        }
    }
    /// Independent u32-pair record interpreter for protocol verification only.
    /// Not a GPU fallback and not part of the production executor.
    fn execute(
        p: &NativeAnfGpuPlan,
        input: &[u64],
        policy: WideAnfPruningPolicy,
    ) -> (u64, usize, usize) {
        type Pair = [u32; 2];
        let pair = |x: u64| [x as u32, (x >> 32) as u32];
        let and = |a: Pair, b: Pair| [a[0] & b[0], a[1] & b[1]];
        let xor = |a: Pair, b: Pair| [a[0] ^ b[0], a[1] ^ b[1]];
        let mut s = vec![[0, 0]; p.scratch_words as usize];
        for (slot, &x) in s.iter_mut().zip(input) {
            *slot = pair(x);
        }
        let mut pc = 0;
        let mut prune = false;
        let mut skipped = 0;
        let mut used = 0;
        while pc < p.records.len() {
            let r = p.records[pc];
            let at = |i: usize| r[i] as usize;
            match r[0] {
                TRUTH => {
                    let (a, b) = (s[at(2)], s[at(3)]);
                    let mut v = [0, 0];
                    for j in 0..4 {
                        if r[4] & (1 << j) != 0 {
                            let l = if j & 1 != 0 { a } else { [!a[0], !a[1]] };
                            let q = if j & 2 != 0 { b } else { [!b[0], !b[1]] };
                            v = vxor(v, and(l, q));
                        }
                    }
                    s[at(1)] = v;
                    pc += 1;
                }
                WIDE => {
                    s[at(1)] = if r[4] != 0 { [u32::MAX; 2] } else { [0; 2] };
                    s[at(6)] = [u32::MAX; 2];
                    let mut zeros = 0;
                    for _ in 0..at(3) {
                        pc += 1;
                        let q = p.records[pc];
                        assert_eq!(q[0], PROBE);
                        zeros += usize::from(
                            and(and(s[q[1] as usize], s[q[2] as usize]), s[q[3] as usize])
                                == [0, 0],
                        );
                    }
                    prune = r[5] == 0
                        && match policy {
                            WideAnfPruningPolicy::Unconditional => false,
                            WideAnfPruningPolicy::ZeroSubtree => true,
                            WideAnfPruningPolicy::Adaptive => {
                                at(2) >= 256 && at(3) >= 4 && zeros * 2 >= at(3)
                            }
                        };
                    used += usize::from(prune);
                    pc += 1;
                }
                PREFIX => {
                    let v = and(s[at(2)], s[at(3)]);
                    s[at(1)] = v;
                    if prune && v == [0, 0] {
                        skipped += at(4) - pc - 1;
                        pc = at(4);
                    } else {
                        if r[5] != 0 {
                            s[at(6)] = xor(s[at(6)], v);
                        }
                        pc += 1;
                    }
                }
                _ => panic!("invalid portable record"),
            }
        }
        let v = s[p.output as usize];
        ((u64::from(v[1]) << 32) | u64::from(v[0]), used, skipped)
    }
    fn vxor(a: [u32; 2], b: [u32; 2]) -> [u32; 2] {
        [a[0] ^ b[0], a[1] ^ b[1]]
    }
    #[test]
    fn matches_native_u64_all_binary_tables_and_constant_dense_gate() {
        for code in 0..16 {
            let g = WideAnfGate::from_monomials(
                vec![0, 1],
                vec![vec![], vec![0], vec![0, 1]],
                2,
                WideAnfLimits::new(8, 256, 1024, 1024, 1024),
            )
            .unwrap();
            let n = NativeAnfProgram::new(
                2,
                vec![
                    NativeAnfOp::Wide(g),
                    NativeAnfOp::Truth2 {
                        left: 2,
                        right: 0,
                        table: TruthTable2::new(code).unwrap(),
                    },
                ],
                3,
                plimits(),
            )
            .unwrap();
            let p = n.prepare_gpu_plan(limits()).unwrap();
            let mut scratch = vec![0; n.scratch_words()];
            let masks = [
                0,
                u64::MAX,
                1 << 31,
                1 << 32,
                1 << 63,
                0x00000000ffffffff,
                0xffffffff00000000,
            ];
            for left in masks {
                for right in masks {
                    let input = [left, right];
                    for policy in [
                        WideAnfPruningPolicy::Unconditional,
                        WideAnfPruningPolicy::ZeroSubtree,
                        WideAnfPruningPolicy::Adaptive,
                    ] {
                        let want = n
                            .prepare(policy, 1 << 20)
                            .unwrap()
                            .evaluate_lanes(&input, &mut scratch)
                            .unwrap();
                        assert_eq!(execute(&p, &input, policy).0, want.output);
                    }
                }
            }
        }
    }
    #[test]
    fn zero_operations_preserve_input_and_overbudget_refuses() {
        let n = NativeAnfProgram::new(1, Vec::new(), 0, plimits()).unwrap();
        let p = n.prepare_gpu_plan(limits()).unwrap();
        assert!(p.records().is_empty());
        assert_eq!(
            execute(&p, &[0x87654321abcdef01], WideAnfPruningPolicy::Adaptive),
            (0x87654321abcdef01, 0, 0)
        );
        let mut tiny = limits();
        tiny.max_scratch_words = 0;
        assert!(n.prepare_gpu_plan(tiny).is_err());
    }

    #[test]
    fn same_marginal_density_sparse_prefixes_match_native_pruning() {
        let k = 256usize;
        let terms = (0..4)
            .flat_map(|j| (32..k).map(move |i| vec![0, 1, 2 + j, i]))
            .collect();
        let g = WideAnfGate::from_monomials(
            (0..k).collect(),
            terms,
            k,
            WideAnfLimits::new(1024, 1024, 4096, 4096, 4096),
        )
        .unwrap();
        let n = NativeAnfProgram::new(
            k,
            vec![
                NativeAnfOp::Wide(g),
                NativeAnfOp::Truth2 {
                    left: k,
                    right: 7,
                    table: TruthTable2::XOR,
                },
            ],
            k + 1,
            plimits(),
        )
        .unwrap();
        let plan = n.prepare_gpu_plan(limits()).unwrap();
        let mut scratch = vec![0; n.scratch_words()];
        for block in 0..128 {
            let mut x = vec![u64::MAX; k];
            let a = 255u64.rotate_left(block % 64);
            x[0] = a;
            x[1] = if block % 2 == 0 { a } else { a.rotate_left(8) };
            for w in &mut x[2..6] {
                *w = if block % 2 == 0 { a } else { a.rotate_left(16) };
            }
            for policy in [
                WideAnfPruningPolicy::Unconditional,
                WideAnfPruningPolicy::ZeroSubtree,
                WideAnfPruningPolicy::Adaptive,
            ] {
                let want = n
                    .prepare(policy, 1 << 20)
                    .unwrap()
                    .evaluate_lanes(&x, &mut scratch)
                    .unwrap();
                let got = execute(&plan, &x, policy);
                assert_eq!(
                    got,
                    (
                        want.output,
                        want.pruned_wide_nodes,
                        want.skipped_prefix_nodes
                    )
                );
                if policy == WideAnfPruningPolicy::Adaptive && block % 2 == 1 {
                    assert!(got.1 > 0 && got.2 > 0);
                }
            }
        }
        // A whole-prefix skip must never trigger on a nonzero single half.
        for bit in [31, 32, 63] {
            let mut x = vec![u64::MAX; k];
            x[0..6].fill(1u64 << bit);
            let want = n
                .prepare(WideAnfPruningPolicy::Adaptive, 1 << 20)
                .unwrap()
                .evaluate_lanes(&x, &mut scratch)
                .unwrap();
            assert_eq!(
                execute(&plan, &x, WideAnfPruningPolicy::Adaptive),
                (want.output, 0, 0)
            );
            let forced = n
                .prepare(WideAnfPruningPolicy::ZeroSubtree, 1 << 20)
                .unwrap()
                .evaluate_lanes(&x, &mut scratch)
                .unwrap();
            assert_eq!(
                execute(&plan, &x, WideAnfPruningPolicy::ZeroSubtree),
                (forced.output, 1, 0)
            );
        }
        let mut tiny = limits();
        tiny.max_plan_bytes = 1;
        assert!(n.prepare_gpu_plan(tiny).is_err());
        tiny = limits();
        tiny.max_pruning_temp_bytes = 0;
        assert!(n.prepare_gpu_plan(tiny).is_err());
    }
}
