//! Existing `Pvp6Bank` evaluation as plan operations. No new kernel: the bank,
//! its density contract and its `Selected` arm are those of `sml-core`.
//!
//! A block maps addresses to one word per address, bit `g` being gate `g`.
//! Blocks compose: the words of earlier blocks supply the address bits of a
//! later one, so `f(g1(x), .., gk(x))` stays factored.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use sml_core::pascal_vector_projection::{Pvp6PopulationProfile, Pvp6Workload};
use sml_core::pvp6_executor::{Pvp6Bank, Pvp6ExecutionPath};
use sml_core::tutor::hash::{Canonical, Digest};

use super::drive::Backend;
use super::plan::{
    BackendClass, Effect, OpId, OpRequest, OperatorId, OutputSize, PlanError, Planner,
};
use super::scheduler::{Fault, WorkOrder};

const NAME: &str = "pvp6-anf-bank";

/// Where the addresses of a block come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addresses {
    Direct(Vec<usize>),
    /// Low address bits from the first block, next bits from the second, and
    /// so on: one bit per gate.
    Composed(Vec<OpId>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnfPlanError {
    Plan(PlanError),
    NoAddresses,
    AddressOutOfRange(usize),
    /// Blocks hold at most 64 gates, one output word per address.
    TooManyGates(usize),
    /// The dependency is not a block of this backend.
    UnknownBlock(OpId),
    /// Composed blocks have different address counts, or too many gates in
    /// total for the domain of this bank.
    ShapeMismatch,
}

impl fmt::Display for AnfPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ANF block refused: {self:?}")
    }
}

impl std::error::Error for AnfPlanError {}

impl From<PlanError> for AnfPlanError {
    fn from(e: PlanError) -> Self {
        Self::Plan(e)
    }
}

struct Block<const BITS: usize> {
    bank: Arc<Pvp6Bank<BITS>>,
    count: usize,
    /// Empty for a composed block.
    direct: Vec<usize>,
    /// Gates of each composed dependency.
    widths: Vec<usize>,
}

/// Immutable blocks, addressed by operation identity.
#[derive(Default)]
pub struct AnfBackend<const BITS: usize> {
    blocks: BTreeMap<OpId, Block<BITS>>,
}

impl<const BITS: usize> AnfBackend<BITS> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            blocks: BTreeMap::new(),
        }
    }

    /// Number of gates of a block, that is of address bits it can supply.
    #[must_use]
    pub fn gates(&self, id: OpId) -> Option<usize> {
        self.blocks.get(&id).map(|b| b.bank.gates().len())
    }

    /// Adds a block to the plan and keeps what is needed to execute it.
    pub fn push(
        &mut self,
        planner: &mut Planner,
        bank: &Arc<Pvp6Bank<BITS>>,
        addresses: Addresses,
    ) -> Result<OpId, AnfPlanError> {
        let gates = bank.gates().len();
        if gates > 64 {
            return Err(AnfPlanError::TooManyGates(gates));
        }
        let mut input = Canonical::new("SML_NIR_ANF_INPUT_V1");
        let (count, direct, deps, widths) = match addresses {
            Addresses::Direct(direct) => {
                if let Some(&a) = direct.iter().find(|&&a| a >= BITS) {
                    return Err(AnfPlanError::AddressOutOfRange(a));
                }
                input.str("direct");
                direct.iter().for_each(|&a| {
                    input.u64(a as u64);
                });
                (direct.len(), direct, Vec::new(), Vec::new())
            }
            Addresses::Composed(deps) => {
                let mut widths = Vec::with_capacity(deps.len());
                let mut count = None;
                for id in &deps {
                    let b = self.blocks.get(id).ok_or(AnfPlanError::UnknownBlock(*id))?;
                    if *count.get_or_insert(b.count) != b.count {
                        return Err(AnfPlanError::ShapeMismatch);
                    }
                    widths.push(b.bank.gates().len());
                }
                // BITS is a power of two, checked when the bank was built.
                if widths.iter().sum::<usize>() > BITS.trailing_zeros() as usize {
                    return Err(AnfPlanError::ShapeMismatch);
                }
                input.str("composed");
                (count.unwrap_or(0), Vec::new(), deps, widths)
            }
        };
        if count == 0 {
            return Err(AnfPlanError::NoAddresses);
        }
        let words = |n: usize| n as u64 * 8;
        let id = planner.push(OpRequest {
            operator: OperatorId {
                name: NAME,
                revision: revision(bank),
            },
            input: input.finish(),
            deps,
            effect: Effect::Pure,
            backend: BackendClass::Cpu,
            output: OutputSize::Exact(words(count)),
            // Addresses, query-major words, packed gate rows, one truth table.
            scratch_bytes: words(2 * count + gates * count.div_ceil(64) + BITS / 64),
        })?;
        self.blocks.insert(
            id,
            Block {
                bank: Arc::clone(bank),
                count,
                direct,
                widths,
            },
        );
        Ok(id)
    }
}

/// Identity of the coefficients, gate by gate.
fn revision<const BITS: usize>(bank: &Pvp6Bank<BITS>) -> Digest {
    let mut c = Canonical::new("SML_NIR_PVP6_BANK_V1");
    c.u64(BITS as u64);
    for gate in bank.gates() {
        c.u64(gate.monomials().len() as u64);
        for &m in gate.monomials() {
            c.u64(u64::from(m));
        }
    }
    c.finish()
}

/// Little-endian words of a block output.
#[must_use]
pub fn output_words(bytes: &[u8]) -> Vec<u64> {
    bytes
        .chunks_exact(8)
        .map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")))
        .collect()
}

impl<const BITS: usize> Backend for AnfBackend<BITS> {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        let fail = |e: &dyn fmt::Debug| Fault::Operator(format!("{e:?}"));
        let block = self
            .blocks
            .get(&order.op())
            .ok_or_else(|| fail(&"unknown block"))?;
        let composed;
        let addresses = if block.widths.is_empty() {
            &block.direct
        } else {
            let mut all = vec![0usize; block.count];
            let mut shift = 0;
            for (bytes, width) in order.inputs().iter().zip(&block.widths) {
                for (a, word) in all.iter_mut().zip(output_words(bytes)) {
                    // Unused high bits are zero, so the word is below BITS.
                    *a |= (word as usize) << shift;
                }
                shift += width;
            }
            composed = all;
            &composed
        };
        let density = block
            .bank
            .gates()
            .iter()
            .map(|g| g.monomials().len())
            .max()
            .unwrap_or(0);
        let workload = Pvp6Workload::new(
            u32::try_from(density).map_err(|e| fail(&e))?,
            u32::try_from(addresses.len()).map_err(|e| fail(&e))?,
            1,
            // Only labels the policy cell. It does not change any output.
            Pvp6PopulationProfile::AffineUniform,
        );
        let words = block
            .bank
            .evaluate_bounded_on(Pvp6ExecutionPath::Selected, workload, addresses)
            .and_then(|r| r.to_query_major_words())
            .map_err(|e| fail(&e))?;
        Ok(words.iter().flat_map(|w| w.to_le_bytes()).collect())
    }
}
