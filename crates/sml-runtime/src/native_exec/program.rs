//! NIR-02: factored ANF programs, with the implementations that already exist
//! behind one registry.
//!
//! A program maps blocks of 64 independent lanes to one word per block. The
//! scalar control reads the declared monomials lane by lane and shares no code
//! with the packed CPU evaluator or the GPU kernel.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use sml_core::anf_native_program::{NativeAnfOp, NativeAnfProgram, NativeProgramLimits};
use sml_core::anf_wide_sparse::{WideAnfGate, WideAnfLimits, WideAnfPruningPolicy};
use sml_core::train::TruthTable2;
use sml_core::tutor::hash::{Canonical, Digest};

use super::anf::output_words;
use super::drive::Backend;
use super::plan::{
    BackendClass, Effect, OpId, OpRequest, OperatorId, OutputSize, PlanError, Planner,
};
use super::registry::{
    CostTable, Descriptor, Device, Need, NoImplementation, Panel, Placement, Registry, Resources,
    Selection,
};
use super::scheduler::{Fault, WorkOrder};

/// Name of the operator in plans and in the registry.
pub const ANF_PROGRAM: &str = "anf-program";

const MAX_INPUTS: usize = 1 << 12;
const MAX_BLOCKS: u64 = 1 << 20;
/// Bound on the pruning tables of one program.
const MAX_PRUNING_BYTES: usize = 1 << 24;

/// One gate. Signals are the program inputs, then the earlier gates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Bit `left + 2 * right` of `table`.
    Truth2 {
        left: usize,
        right: usize,
        table: u8,
    },
    /// XOR of products. A monomial lists positions in `inputs`. An empty
    /// monomial is the constant one, an empty list is the constant zero.
    Anf {
        inputs: Vec<usize>,
        monomials: Vec<Vec<usize>>,
    },
}

/// A validated program with its declaration and its compiled form.
pub struct AnfProgram {
    inputs: usize,
    gates: Vec<Gate>,
    output: usize,
    compiled: NativeAnfProgram,
    revision: Digest,
}

/// The program does not satisfy the contract of the existing evaluator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidProgram(pub String);

impl fmt::Display for InvalidProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ANF program refused: {}", self.0)
    }
}

impl std::error::Error for InvalidProgram {}

impl AnfProgram {
    pub fn new(inputs: usize, gates: Vec<Gate>, output: usize) -> Result<Self, InvalidProgram> {
        let invalid = |e: &dyn fmt::Debug| InvalidProgram(format!("{e:?}"));
        let wide = WideAnfLimits::new(MAX_INPUTS, 1 << 16, 1 << 20, 1 << 20, 1 << 18);
        let mut operations = Vec::with_capacity(gates.len());
        for (i, gate) in gates.iter().enumerate() {
            operations.push(match gate {
                Gate::Truth2 { left, right, table } => NativeAnfOp::Truth2 {
                    left: *left,
                    right: *right,
                    table: TruthTable2::new(*table).map_err(|e| invalid(&e))?,
                },
                Gate::Anf {
                    inputs: from,
                    monomials,
                } => NativeAnfOp::Wide(
                    WideAnfGate::from_monomials(from.clone(), monomials.clone(), inputs + i, wide)
                        .map_err(|e| invalid(&e))?,
                ),
            });
        }
        let limits = NativeProgramLimits {
            max_inputs: MAX_INPUTS,
            max_operations: 1 << 14,
            max_program_payload_bytes: 1 << 26,
            max_scratch_words: 1 << 20,
        };
        let compiled =
            NativeAnfProgram::new(inputs, operations, output, limits).map_err(|e| invalid(&e))?;
        Ok(Self {
            revision: revision(inputs, &gates, output),
            inputs,
            gates,
            output,
            compiled,
        })
    }

    #[must_use]
    pub const fn inputs(&self) -> usize {
        self.inputs
    }

    #[must_use]
    pub const fn compiled(&self) -> &NativeAnfProgram {
        &self.compiled
    }

    /// Identity of the declaration, independent of any implementation.
    #[must_use]
    pub const fn revision(&self) -> Digest {
        self.revision
    }

    /// Scalar control: one lane at a time, from the declaration.
    #[must_use]
    pub fn evaluate_scalar(&self, words: &[u64]) -> Vec<u64> {
        let mut signals = vec![false; self.inputs + self.gates.len()];
        let mut lane = |block: &[u64], lane: usize| {
            for (signal, word) in signals.iter_mut().zip(block) {
                *signal = word >> lane & 1 == 1;
            }
            for (i, gate) in self.gates.iter().enumerate() {
                signals[self.inputs + i] = match gate {
                    Gate::Truth2 { left, right, table } => {
                        let row = u8::from(signals[*left]) + 2 * u8::from(signals[*right]);
                        table >> row & 1 == 1
                    }
                    Gate::Anf { inputs, monomials } => {
                        let on = |m: &&Vec<usize>| m.iter().all(|&v| signals[inputs[v]]);
                        monomials.iter().filter(on).count() % 2 == 1
                    }
                };
            }
            u64::from(signals[self.output]) << lane
        };
        words
            .chunks_exact(self.inputs)
            .map(|block| (0..64).fold(0, |word, i| word | lane(block, i)))
            .collect()
    }

    fn evaluate_packed(
        &self,
        policy: WideAnfPruningPolicy,
        words: &[u64],
    ) -> Result<Vec<u64>, String> {
        let text = |e| format!("{e:?}");
        let prepared = self
            .compiled
            .prepare(policy, MAX_PRUNING_BYTES)
            .map_err(text)?;
        let mut scratch = vec![0; self.compiled.scratch_words()];
        words
            .chunks_exact(self.inputs)
            .map(|block| prepared.evaluate_lanes(block, &mut scratch))
            .map(|r| r.map(|r| r.output).map_err(text))
            .collect()
    }
}

fn revision(inputs: usize, gates: &[Gate], output: usize) -> Digest {
    let mut c = Canonical::new("SML_NIR_ANF_PROGRAM_V1");
    c.u64(inputs as u64).u64(output as u64);
    c.u64(gates.len() as u64);
    let list = |c: &mut Canonical, values: &[usize]| {
        c.u64(values.len() as u64);
        for &v in values {
            c.u64(v as u64);
        }
    };
    for gate in gates {
        match gate {
            Gate::Truth2 { left, right, table } => {
                c.str("truth2");
                list(&mut c, &[*left, *right, usize::from(*table)]);
            }
            Gate::Anf { inputs, monomials } => {
                c.str("anf");
                list(&mut c, inputs);
                c.u64(monomials.len() as u64);
                monomials.iter().for_each(|m| list(&mut c, m));
            }
        }
    }
    c.finish()
}

/// A device that can run ANF programs. Implementations report errors. They
/// must not compute the result elsewhere.
pub trait ProgramDevice: Send + Sync {
    fn device(&self) -> Device;
    /// Needs of one execution, or why the device cannot run it.
    fn resources(&self, program: &AnfProgram, blocks: usize) -> Result<Resources, String>;
    /// One output word per block.
    fn run(
        &self,
        program: &AnfProgram,
        policy: WideAnfPruningPolicy,
        words: &[u64],
    ) -> Result<Vec<u64>, String>;
}

#[derive(Clone, Copy)]
enum Kernel {
    Scalar,
    Packed(WideAnfPruningPolicy),
    Device(WideAnfPruningPolicy),
}

/// Registration order: the first of each class is used without measurements.
const KERNELS: [(&str, Kernel); 7] = {
    use WideAnfPruningPolicy::{Adaptive, Unconditional, ZeroSubtree};
    [
        ("cpu-scalar", Kernel::Scalar),
        ("cpu-u64", Kernel::Packed(Unconditional)),
        ("cpu-u64-zero-subtree", Kernel::Packed(ZeroSubtree)),
        ("cpu-u64-adaptive", Kernel::Packed(Adaptive)),
        ("wgpu-u32", Kernel::Device(Unconditional)),
        ("wgpu-u32-zero-subtree", Kernel::Device(ZeroSubtree)),
        ("wgpu-u32-adaptive", Kernel::Device(Adaptive)),
    ]
};

fn kernel(name: &str) -> Option<Kernel> {
    KERNELS.iter().find(|k| k.0 == name).map(|k| k.1)
}

/// Where the input words of an operation come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Words {
    /// Block by block, one word per program input.
    Direct(Vec<u64>),
    /// Input `i` of every block is the output of the `i`-th program.
    Composed(Vec<OpId>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushError {
    Plan(PlanError),
    /// No block, a partial block, or dependencies of different lengths.
    Shape,
    /// The dependency is not an operation of this backend.
    UnknownProgram(OpId),
    NoImplementation(NoImplementation),
}

impl fmt::Display for PushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ANF program not planned: {self:?}")
    }
}

impl std::error::Error for PushError {}

struct Planned {
    program: Arc<AnfProgram>,
    blocks: usize,
    /// Empty for a composed operation.
    direct: Vec<u64>,
    selection: Selection,
}

/// What produced the last output of an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Executed {
    pub implementation: &'static str,
    pub device: Device,
}

/// Plans and runs ANF programs with registered implementations only. An
/// execution error is a failed operation: no other implementation is tried.
pub struct ProgramBackend {
    registry: Registry,
    costs: Option<CostTable>,
    device: Option<Box<dyn ProgramDevice>>,
    planned: BTreeMap<OpId, Planned>,
    executed: Mutex<BTreeMap<OpId, Executed>>,
}

impl ProgramBackend {
    /// Qualifies every implementation. `device` is an opened device or the
    /// reason there is none, which is repeated in each refusal.
    #[must_use]
    pub fn new(device: Result<Box<dyn ProgramDevice>, String>, costs: Option<CostTable>) -> Self {
        let cases = panel();
        let expected = Panel {
            expected: cases
                .iter()
                .map(|(p, words)| bytes(&p.evaluate_scalar(words)))
                .collect(),
        };
        let mut registry = Registry::new();
        for (name, kernel) in KERNELS {
            let on_device = matches!(kernel, Kernel::Device(_));
            let descriptor = Descriptor {
                name,
                revision: 1,
                operator: ANF_PROGRAM,
                class: if on_device {
                    BackendClass::Gpu
                } else {
                    BackendClass::Cpu
                },
                word_bits: match kernel {
                    Kernel::Scalar => 1,
                    Kernel::Packed(_) => 64,
                    Kernel::Device(_) => 32,
                },
                max_inputs: MAX_INPUTS as u64,
                max_blocks: MAX_BLOCKS,
            };
            let runs_on = match (&device, on_device) {
                (Ok(d), true) => Ok(d.device()),
                (Err(reason), true) => Err(reason.clone()),
                (_, false) => Ok(Device::Cpu),
            };
            registry
                .register(descriptor, runs_on, &expected, |i| {
                    let (program, words) = &cases[i];
                    run(kernel, device.as_deref().ok(), program, words).map(|w| bytes(&w))
                })
                .expect("kernel names are distinct");
        }
        Self {
            registry,
            costs,
            device: device.ok(),
            planned: BTreeMap::new(),
            executed: Mutex::new(BTreeMap::new()),
        }
    }

    #[must_use]
    pub const fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The choice made for a planned operation.
    #[must_use]
    pub fn selection(&self, id: OpId) -> Option<&Selection> {
        self.planned.get(&id).map(|p| &p.selection)
    }

    /// What produced the output, or `None` if none was produced.
    #[must_use]
    pub fn executed(&self, id: OpId) -> Option<Executed> {
        let all = self.executed.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(&id).cloned()
    }

    /// Selects an implementation and adds the operation to the plan. On an
    /// error, neither the plan nor this backend has changed.
    pub fn push(
        &mut self,
        planner: &mut Planner,
        program: &Arc<AnfProgram>,
        words: Words,
        placement: Placement,
    ) -> Result<OpId, PushError> {
        let inputs = program.inputs;
        let mut input = Canonical::new("SML_NIR_PROGRAM_INPUT_V1");
        let (blocks, direct, deps) = match words {
            Words::Direct(words) => {
                if words.is_empty() || words.len() % inputs != 0 {
                    return Err(PushError::Shape);
                }
                input.str("direct");
                words.iter().for_each(|&w| {
                    input.u64(w);
                });
                (words.len() / inputs, words, Vec::new())
            }
            Words::Composed(deps) => {
                let mut blocks = None;
                for id in &deps {
                    let dep = self.planned.get(id).ok_or(PushError::UnknownProgram(*id))?;
                    if *blocks.get_or_insert(dep.blocks) != dep.blocks {
                        return Err(PushError::Shape);
                    }
                }
                if deps.len() != inputs {
                    return Err(PushError::Shape);
                }
                input.str("composed");
                (blocks.ok_or(PushError::Shape)?, Vec::new(), deps)
            }
        };
        // Composed inputs are gathered in a buffer of their own.
        let gathered = if deps.is_empty() {
            0
        } else {
            (blocks * inputs * 8) as u64
        };
        let need = Need {
            operator: ANF_PROGRAM,
            target: placement.target,
            inputs: inputs as u64,
            blocks: blocks as u64,
            size: program.compiled.scratch_words() as u64,
            max_host_bytes: placement.max_host_bytes,
            max_device_bytes: placement.max_device_bytes,
        };
        let device = self.device.as_deref();
        let selection = self
            .registry
            .select(&need, self.costs.as_ref(), |d| {
                let kernel = kernel(d.name).ok_or("unknown kernel")?;
                let mut r = resources(kernel, device, program, blocks)?;
                r.host_bytes = r.host_bytes.checked_add(gathered).ok_or("overflow")?;
                Ok(r)
            })
            .map_err(PushError::NoImplementation)?;
        let id = planner
            .push(OpRequest {
                operator: OperatorId {
                    name: ANF_PROGRAM,
                    revision: program.revision,
                },
                input: input.finish(),
                deps,
                effect: Effect::Pure,
                backend: placement.target.class(),
                output: OutputSize::Exact(blocks as u64 * 8),
                scratch_bytes: selection.resources.host_bytes,
            })
            .map_err(PushError::Plan)?;
        self.planned.insert(
            id,
            Planned {
                program: Arc::clone(program),
                blocks,
                direct,
                selection,
            },
        );
        Ok(id)
    }
}

impl Backend for ProgramBackend {
    fn execute(&self, order: &WorkOrder) -> Result<Vec<u8>, Fault> {
        let fail = |e: &str| Fault::Operator(e.to_owned());
        let op = self
            .planned
            .get(&order.op())
            .ok_or_else(|| fail("unknown program"))?;
        let name = op.selection.implementation.name;
        let kernel = kernel(name).ok_or_else(|| fail("unknown kernel"))?;
        let gathered;
        let words = if op.direct.is_empty() {
            let inputs = op.program.inputs;
            let mut all = vec![0; op.blocks * inputs];
            for (i, output) in order.inputs().iter().enumerate() {
                for (block, word) in output_words(output).into_iter().enumerate() {
                    all[block * inputs + i] = word;
                }
            }
            gathered = all;
            &gathered
        } else {
            &op.direct
        };
        let output =
            run(kernel, self.device.as_deref(), &op.program, words).map_err(|e| fail(&e))?;
        let executed = Executed {
            implementation: name,
            device: match (kernel, &self.device) {
                (Kernel::Device(_), Some(d)) => d.device(),
                _ => Device::Cpu,
            },
        };
        self.executed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(order.op(), executed);
        Ok(bytes(&output))
    }
}

fn run(
    kernel: Kernel,
    device: Option<&dyn ProgramDevice>,
    program: &AnfProgram,
    words: &[u64],
) -> Result<Vec<u64>, String> {
    match kernel {
        Kernel::Scalar => Ok(program.evaluate_scalar(words)),
        Kernel::Packed(policy) => program.evaluate_packed(policy, words),
        Kernel::Device(policy) => device.ok_or("no device")?.run(program, policy, words),
    }
}

fn resources(
    kernel: Kernel,
    device: Option<&dyn ProgramDevice>,
    program: &AnfProgram,
    blocks: usize,
) -> Result<Resources, String> {
    // Output words before their conversion to bytes.
    let words = blocks * 8;
    let host = match kernel {
        Kernel::Scalar => program.inputs + program.gates.len(),
        Kernel::Packed(policy) => {
            let prepared = program
                .compiled
                .prepare(policy, MAX_PRUNING_BYTES)
                .map_err(|e| format!("{e:?}"))?;
            program.compiled.scratch_words() * 8 + prepared.extra_payload_bytes()
        }
        Kernel::Device(_) => {
            let mut r = device.ok_or("no device")?.resources(program, blocks)?;
            r.host_bytes = r.host_bytes.checked_add(words as u64).ok_or("overflow")?;
            return Ok(r);
        }
    };
    Ok(Resources {
        host_bytes: (host + words) as u64,
        device_bytes: 0,
    })
}

fn bytes(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Qualification cases: constants, all truth tables, a dense gate, a sparse
/// gate wide enough for pruning, and lanes on both sides of the `u32` halves
/// and of a 64-block workgroup.
fn panel() -> Vec<(AnfProgram, Vec<u64>)> {
    let truth2 = |left, right, table| Gate::Truth2 { left, right, table };
    let constant = |one: bool| Gate::Anf {
        inputs: vec![0],
        monomials: vec![vec![]; usize::from(one)],
    };
    let mut tables: Vec<Gate> = (0..16).map(|t| truth2(0, 1, t)).collect();
    for i in 0..16 {
        // Accumulates every table with an asymmetric function.
        tables.push(truth2(
            if i == 0 { 2 } else { 18 + i },
            3 + i,
            0b0110 ^ (i as u8 & 1),
        ));
    }
    let dense = Gate::Anf {
        inputs: vec![3, 0, 2],
        monomials: vec![vec![], vec![0], vec![1, 2], vec![0, 1, 2]],
    };
    let wide = 256;
    let sparse = Gate::Anf {
        inputs: (0..wide).collect(),
        monomials: (0..4)
            .flat_map(|j| (32..wide).map(move |i| vec![0, 1, 2 + j, i]))
            .collect(),
    };
    let build = |inputs, gates: Vec<Gate>, blocks| {
        let output = inputs + gates.len() - 1;
        let program = AnfProgram::new(inputs, gates, output).expect("a valid panel program");
        (program, lanes(inputs, blocks))
    };
    vec![
        build(1, vec![constant(false)], 1),
        build(1, vec![constant(true)], 2),
        build(3, tables, 65),
        build(4, vec![dense, truth2(4, 1, 0b1011)], 64),
        build(wide, vec![sparse, truth2(wide, 7, 0b0110)], 6),
    ]
}

/// Deterministic input words. The first blocks are all zero, all one and
/// single lanes, so that sparse gates see empty and full prefixes.
fn lanes(inputs: usize, blocks: usize) -> Vec<u64> {
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    let edges = [0, u64::MAX, 1 << 31, 1 << 32, 1 << 63];
    let mut words = Vec::with_capacity(inputs * blocks);
    for block in 0..blocks {
        for i in 0..inputs {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            words.push(match edges.get(block) {
                // One varying input keeps full prefixes from being constant.
                Some(edge) if i + 1 < inputs || inputs == 1 => *edge,
                _ if i < 2 => x | x.rotate_left(9),
                _ => x,
            });
        }
    }
    words
}
