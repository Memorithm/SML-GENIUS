//! Single multivariate look-up gate over a screened support (k <= 8).
//!
//! This is a deliberately simple stand-in for the adaptive local-gate
//! selector developed on another branch (ARITY-01): it only exists so that
//! the representation choice can compare "one wide gate" with composed
//! circuits. A real selector plugs in through [`super::StructureLearner`].

use super::{flat::screen, flat::top_support, FitContext, Model, StructureLearner};
use crate::data::Dataset;
use crate::net::{Net, MAX_LUT_ARITY};

/// Majority-vote LUT over the `k` best-screened inputs.
#[derive(Debug, Clone, Copy)]
pub struct JuntaLut {
    pub k: usize,
}

impl StructureLearner for JuntaLut {
    fn name(&self) -> String {
        format!("junta-lut-k{}", self.k)
    }

    fn fit(&self, data: &Dataset, _ctx: &FitContext) -> Option<Model> {
        let k = self.k.min(MAX_LUT_ARITY).min(data.inputs() as usize);
        if k == 0 || data.is_empty() {
            return None;
        }
        let support = top_support(&screen(data), k);
        let cells = 1usize << k;
        let mut votes = vec![(0u32, 0u32); cells];
        for (r, &x) in data.xs().iter().enumerate() {
            let cell = support
                .iter()
                .enumerate()
                .fold(0usize, |a, (b, &v)| a | ((x >> v & 1) as usize) << b);
            if data.y().get(r) {
                votes[cell].1 += 1;
            } else {
                votes[cell].0 += 1;
            }
        }
        let mut table = vec![0u64; cells.div_ceil(64)];
        for (c, &(zero, one)) in votes.iter().enumerate() {
            if one > zero {
                table[c / 64] |= 1u64 << (c % 64);
            }
        }
        let mut net = Net::new(data.inputs());
        let ins = support.iter().map(|&v| net.var(v)).collect();
        let root = net.lut(ins, table);
        Some(Model::new(self.name(), &net, root))
    }
}
