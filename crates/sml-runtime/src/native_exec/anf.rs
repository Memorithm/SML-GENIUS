//! Existing `Pvp6Bank` evaluation as plan operations. No new kernel: the bank,
//! its density contract and its `Selected` arm are those of `sml-core`.
//!
//! A block maps addresses to one word per address, bit `g` being gate `g`.
//! Blocks compose: the words of earlier blocks supply the address bits of a
//! later one, so `f(g1(x), .., gk(x))` stays factored.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use sml_core::pascal_vector_projection::{Pvp6Architecture, Pvp6PopulationProfile, Pvp6Workload};
use sml_core::pvp6_executor::{Pvp6Bank, Pvp6ExecutionPath, Pvp6Gate};
use sml_core::tutor::hash::{Canonical, Digest};

use super::derived::Metered;
use super::drive::Backend;
use super::plan::{
    BackendClass, Effect, OpId, OpRequest, OperatorId, OutputSize, PlanError, Planner,
};
use super::registry::{
    CostTable, Descriptor, Device, Need, NoImplementation, Panel, Placement, Registry, Resources,
    Selection, Target,
};
use super::scheduler::{Fault, WorkOrder};

/// Name of the operator in plans and in the registry.
pub const PVP6_BANK: &str = "pvp6-anf-bank";

/// Where the addresses of a block come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addresses {
    Direct(Vec<usize>),
    /// Low address bits from the first block, next bits from the second, and
    /// so on: one bit per gate.
    Composed(Vec<OpId>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnfPlanError {
    NoImplementation(NoImplementation),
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
    path: Pvp6ExecutionPath,
    selection: Option<Selection>,
}

/// Existing arms of the bank, monomial scan first as the control.
const ARMS: [(&str, Pvp6ExecutionPath); 6] = {
    use Pvp6Architecture::{PascalAnfMaterialize, SparseAnfScan, SubmaskCoefficientQuery};
    use Pvp6ExecutionPath::{Bitsliced, BitslicedCost, BitslicedUnshared, Scalar};
    [
        ("cpu-sparse-scan", Scalar(SparseAnfScan)),
        ("cpu-submask", Scalar(SubmaskCoefficientQuery)),
        ("cpu-pascal", Scalar(PascalAnfMaterialize)),
        ("cpu-bitsliced", Bitsliced),
        ("cpu-bitsliced-unshared", BitslicedUnshared),
        ("cpu-bitsliced-cost", BitslicedCost),
    ]
};

fn arm(name: &str) -> Option<Pvp6ExecutionPath> {
    ARMS.iter().find(|a| a.0 == name).map(|a| a.1)
}

/// Qualifies the arms of `Pvp6Bank<BITS>`. All of them run on the CPU, so a
/// GPU target is refused.
///
/// # Panics
/// If `BITS` is not a valid domain of the bank.
#[must_use]
pub fn bank_registry<const BITS: usize>() -> Registry {
    let cases = panel::<BITS>();
    let expected = Panel {
        expected: cases
            .iter()
            .map(|(bank, addresses)| {
                let row = addresses.iter().map(|&a| {
                    let on = |m: &&u16| usize::from(**m) & a == usize::from(**m);
                    let parity = |g: &Pvp6Gate<BITS>| g.monomials().iter().filter(on).count() & 1;
                    let gates = bank.gates().iter().enumerate();
                    gates.fold(0u64, |w, (g, gate)| w | (parity(gate) as u64) << g)
                });
                row.flat_map(u64::to_le_bytes).collect()
            })
            .collect(),
    };
    let mut registry = Registry::new();
    for (name, path) in ARMS {
        let descriptor = Descriptor {
            name,
            revision: 1,
            operator: PVP6_BANK,
            class: BackendClass::Cpu,
            word_bits: 64,
            max_inputs: u64::from(BITS.trailing_zeros()),
            max_blocks: u64::from(u32::MAX),
        };
        registry
            .register(descriptor, Ok(Device::Cpu), &expected, |i| {
                evaluate(&cases[i].0, path, &cases[i].1)
            })
            .expect("arm names are distinct");
    }
    registry
}

/// Constant, single, full and mixed gates, at both ends of the domain, for one
/// address and on both sides of a packed word.
fn panel<const BITS: usize>() -> Vec<(Pvp6Bank<BITS>, Vec<usize>)> {
    let last = u16::try_from(BITS - 1).expect("monomials are 16-bit masks");
    let gate = |m: &[u16]| Pvp6Gate::from_monomials(m).expect("a valid panel gate");
    let mixed = |g: u16| -> Vec<u16> {
        let mut m: Vec<u16> = (0..=g).map(|t| (g * 257 + t * 73) & last).collect();
        m.sort_unstable();
        m.dedup();
        m
    };
    let edges = vec![gate(&[0]), gate(&[last]), gate(&[0, 1, last]), gate(&[2])];
    let dense = vec![gate(&(0..=last.min(1023)).collect::<Vec<_>>()); 1];
    let full = (0..64).map(|g| gate(&mixed(g))).collect();
    let addresses = |n: usize| (0..n).map(|q| (q * 37 + q / 5) % BITS).chain([BITS - 1]);
    [(edges, 0), (dense, 63), (full, 64)]
        .into_iter()
        .map(|(gates, n)| {
            let bank = Pvp6Bank::new(gates).expect("a valid panel bank");
            (bank, addresses(n).collect())
        })
        .collect()
}

fn evaluate<const BITS: usize>(
    bank: &Pvp6Bank<BITS>,
    path: Pvp6ExecutionPath,
    addresses: &[usize],
) -> Result<Vec<u8>, String> {
    let text = |e: &dyn fmt::Debug| format!("{e:?}");
    let density = bank.gates().iter().map(|g| g.monomials().len()).max();
    let workload = Pvp6Workload::new(
        u32::try_from(density.unwrap_or(0)).map_err(|e| text(&e))?,
        u32::try_from(addresses.len()).map_err(|e| text(&e))?,
        1,
        // Only labels the policy cell. It does not change any output.
        Pvp6PopulationProfile::AffineUniform,
    );
    let words = bank
        .evaluate_bounded_on(path, workload, addresses)
        .and_then(|r| r.to_query_major_words())
        .map_err(|e| text(&e))?;
    Ok(words.iter().flat_map(|w| w.to_le_bytes()).collect())
}

const fn words(n: usize) -> u64 {
    n as u64 * 8
}

/// How the arm of a block is decided.
type Chooser<'a> = dyn Fn(&Need) -> Result<Selection, NoImplementation> + 'a;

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

    /// The choice made for a block added by [`Self::push_on`].
    #[must_use]
    pub fn selection(&self, id: OpId) -> Option<&Selection> {
        self.blocks.get(&id)?.selection.as_ref()
    }

    /// Adds a block to the plan and keeps what is needed to execute it.
    pub fn push(
        &mut self,
        planner: &mut Planner,
        bank: &Arc<Pvp6Bank<BITS>>,
        addresses: Addresses,
    ) -> Result<OpId, AnfPlanError> {
        self.add(planner, bank, addresses, None)
    }

    /// Same as [`Self::push`], on an arm chosen by [`bank_registry`].
    pub fn push_on(
        &mut self,
        planner: &mut Planner,
        bank: &Arc<Pvp6Bank<BITS>>,
        addresses: Addresses,
        placement: Placement,
        registry: &Registry,
        costs: Option<&CostTable>,
    ) -> Result<OpId, AnfPlanError> {
        let gates = bank.gates().len();
        let choose = |need: &Need| {
            let need = Need {
                target: placement.target,
                max_host_bytes: placement.max_host_bytes,
                max_device_bytes: placement.max_device_bytes,
                ..*need
            };
            let count = need.blocks as usize;
            registry.select(&need, costs, |d| {
                // Fixed tables of the arm, on top of the addresses, the
                // query-major words and the packed gate rows.
                let tables = match arm(d.name).ok_or("unknown arm")? {
                    Pvp6ExecutionPath::Scalar(Pvp6Architecture::PascalAnfMaterialize) => BITS / 64,
                    Pvp6ExecutionPath::Scalar(_) => 0,
                    _ => 2 * 64,
                };
                Ok(Resources {
                    host_bytes: words(2 * count + gates * count.div_ceil(64) + tables),
                    device_bytes: 0,
                })
            })
        };
        self.add(planner, bank, addresses, Some(&choose))
    }

    fn add(
        &mut self,
        planner: &mut Planner,
        bank: &Arc<Pvp6Bank<BITS>>,
        addresses: Addresses,
        choose: Option<&Chooser<'_>>,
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
        let selection = choose
            .map(|choose| {
                choose(&Need {
                    operator: PVP6_BANK,
                    target: Target::Cpu,
                    inputs: u64::from(BITS.trailing_zeros()),
                    blocks: count as u64,
                    size: bank
                        .gates()
                        .iter()
                        .map(|g| g.monomials().len() as u64)
                        .sum(),
                    max_host_bytes: 0,
                    max_device_bytes: 0,
                })
            })
            .transpose()
            .map_err(AnfPlanError::NoImplementation)?;
        let path = match &selection {
            None => Pvp6ExecutionPath::Selected,
            Some(s) => arm(s.implementation.name).expect("only arms can be selected"),
        };
        let id = planner.push(OpRequest {
            operator: OperatorId {
                name: PVP6_BANK,
                revision: revision(bank),
            },
            input: input.finish(),
            deps,
            effect: Effect::Pure,
            backend: BackendClass::Cpu,
            output: OutputSize::Exact(words(count)),
            // Addresses, query-major words, packed gate rows, one truth table.
            scratch_bytes: selection.as_ref().map_or_else(
                || words(2 * count + gates * count.div_ceil(64) + BITS / 64),
                |s| s.resources.host_bytes,
            ),
        })?;
        self.blocks.insert(
            id,
            Block {
                bank: Arc::clone(bank),
                count,
                direct,
                widths,
                path,
                selection,
            },
        );
        Ok(id)
    }
}

/// The work is the number of monomial evaluations that the block stands for,
/// one per monomial and address. It does not depend on the selected arm.
impl<const BITS: usize> Metered for AnfBackend<BITS> {
    fn execute_metered(&self, order: &WorkOrder) -> Result<(Vec<u8>, u64), Fault> {
        let bytes = self.execute(order)?;
        let block = &self.blocks[&order.op()];
        let gates = block.bank.gates().iter();
        let monomials: usize = gates.map(|g| g.monomials().len()).sum();
        Ok((bytes, (monomials * block.count) as u64))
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
        evaluate(&block.bank, block.path, addresses).map_err(Fault::Operator)
    }
}
