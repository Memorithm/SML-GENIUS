//! Device-resident portable ANF command stream. Uses the existing WGPU device
//! exclusively and never falls back to CPU. Input/output transfer and all
//! scratch buffers have a fixed explicit logical payload cap.
use super::{copy_for_host_read, entry, words_to_bytes, PortableGpu};
use sml_core::anf_native_program::NativeAnfGpuPlan;
use sml_core::anf_wide_sparse::WideAnfPruningPolicy;
use wgpu::util::DeviceExt;

const ANF_WGSL: &str = include_str!("../wgsl/anf_program.wgsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortableAnfLimits {
    pub max_blocks: usize,
    pub max_device_payload_bytes: usize,
    pub require_physical_adapter: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortableAnfError {
    Shape,
    Budget,
    NonPhysicalAdapter,
    Device(String),
    InvalidReceipt,
}
impl std::fmt::Display for PortableAnfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PortableAnfError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnfGpuReceipt {
    pub output: u64,
    pub truth2_nodes: u32,
    pub wide_nodes: u32,
    pub pruned_wide_nodes: u32,
    pub skipped_prefix_nodes: u32,
    pub sampled_ands: u32,
    pub prefix_ands: u32,
}
#[derive(Clone, Copy, Debug)]
struct Allocation {
    code: usize,
    input: usize,
    scratch: usize,
    output: usize,
    total: usize,
}
fn allocation(plan: &NativeAnfGpuPlan, max_blocks: usize) -> Result<Allocation, PortableAnfError> {
    if max_blocks == 0 {
        return Err(PortableAnfError::Shape);
    }
    let mul = |a: usize, b: usize| a.checked_mul(b).ok_or(PortableAnfError::Budget);
    // All indexed addresses fit WGSL's u32, not merely host usize.
    let count = |words: usize| {
        let n = mul(max_blocks, words)?;
        u32::try_from(n).map_err(|_| PortableAnfError::Budget)?;
        Ok::<usize, PortableAnfError>(n)
    };
    let input = mul(count(plan.inputs() as usize)?, 8)?;
    let scratch = mul(count(plan.scratch_words() as usize)?, 8)?;
    let output = mul(count(8)?, 4)?;
    let code = plan.logical_bytes().max(32);
    let total = [code, input, scratch, output, output, 32]
        .into_iter()
        .try_fold(0usize, |s, v| {
            s.checked_add(v).ok_or(PortableAnfError::Budget)
        })?;
    Ok(Allocation {
        code,
        input,
        scratch,
        output,
        total,
    })
}

#[derive(Clone, Copy, Debug, Default)]
struct ExpectedCounts {
    truth: u32,
    wide: u32,
    sparse: u32,
    adaptive: u32,
    prefix: u32,
    samples: u32,
}
impl ExpectedCounts {
    fn from_plan(plan: &NativeAnfGpuPlan) -> Self {
        let mut n = Self::default();
        for r in plan.records() {
            match r[0] {
                1 => n.truth += 1,
                2 => {
                    n.wide += 1;
                    if r[5] == 0 {
                        n.sparse += 1;
                        if r[2] >= 256 && r[3] >= 4 {
                            n.adaptive += 1;
                            n.samples += 2 * r[3];
                        }
                    }
                }
                4 => n.prefix += 1,
                _ => {}
            }
        }
        n
    }
    fn accepts(self, r: AnfGpuReceipt, mode: u32) -> bool {
        let pruning = match mode {
            0 => r.pruned_wide_nodes == 0,
            1 => r.pruned_wide_nodes == self.sparse,
            _ => r.pruned_wide_nodes <= self.adaptive,
        };
        r.truth2_nodes == self.truth
            && r.wide_nodes == self.wide
            && pruning
            && r.prefix_ands.checked_add(r.skipped_prefix_nodes) == Some(self.prefix)
            && (r.pruned_wide_nodes != 0 || r.skipped_prefix_nodes == 0)
            && r.sampled_ands == if mode == 2 { self.samples } else { 0 }
    }
}

fn begin_device_scope(d: &wgpu::Device) {
    d.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    d.push_error_scope(wgpu::ErrorFilter::Validation);
}
fn end_device_scope(d: &wgpu::Device) -> Result<(), PortableAnfError> {
    let validation = pollster::block_on(d.pop_error_scope());
    let memory = pollster::block_on(d.pop_error_scope());
    if let Some(e) = validation.or(memory) {
        return Err(PortableAnfError::Device(e.to_string()));
    }
    Ok(())
}

/// The validated command stream and all data buffers stay allocated across
/// invocations. `&mut self` serializes writes/readback of this preparation.
pub struct PreparedPortableAnf<'a> {
    gpu: &'a mut PortableGpu,
    bind: wgpu::BindGroup,
    pipeline: wgpu::ComputePipeline,
    input: wgpu::Buffer,
    params: wgpu::Buffer,
    output: wgpu::Buffer,
    readback: wgpu::Buffer,
    max_blocks: usize,
    inputs: u32,
    scratch_words: u32,
    output_index: u32,
    records: u32,
    bytes: usize,
    expected: ExpectedCounts,
}

impl PortableGpu {
    /// Device payload of [`Self::prepare_anf`] for the same arguments, or the
    /// reason it would be refused. Nothing is allocated or compiled.
    pub fn anf_payload_bytes(
        &self,
        plan: &NativeAnfGpuPlan,
        limits: PortableAnfLimits,
    ) -> Result<usize, PortableAnfError> {
        self.admit_anf(plan, limits).map(|a| a.total)
    }

    fn admit_anf(
        &self,
        plan: &NativeAnfGpuPlan,
        limits: PortableAnfLimits,
    ) -> Result<Allocation, PortableAnfError> {
        if limits.require_physical_adapter
            && !matches!(self.identity.kind.as_str(), "IntegratedGpu" | "DiscreteGpu")
        {
            return Err(PortableAnfError::NonPhysicalAdapter);
        }
        let a = allocation(plan, limits.max_blocks)?;
        let d = &self.device;
        let dl = d.limits();
        if a.total > limits.max_device_payload_bytes
            || [a.code, a.input, a.scratch, a.output].iter().any(|&v| {
                v as u64 > dl.max_buffer_size
                    || v as u64 > u64::from(dl.max_storage_buffer_binding_size)
            })
            || limits.max_blocks.div_ceil(64) > dl.max_compute_workgroups_per_dimension as usize
            || dl.max_storage_buffers_per_shader_stage < 4
            || dl.max_compute_invocations_per_workgroup < 64
            || dl.max_compute_workgroup_size_x < 64
            || dl.max_uniform_buffers_per_shader_stage < 1
            || dl.max_uniform_buffer_binding_size < 32
            || dl.max_bindings_per_bind_group < 5
        {
            return Err(PortableAnfError::Budget);
        }
        Ok(a)
    }

    /// Compile and upload the single native program, with no simulation or
    /// fallback. Physical qualification refuses unknown/virtual/CPU adapters.
    pub fn prepare_anf<'a>(
        &'a mut self,
        plan: &NativeAnfGpuPlan,
        limits: PortableAnfLimits,
    ) -> Result<PreparedPortableAnf<'a>, PortableAnfError> {
        let a = self.admit_anf(plan, limits)?;
        let d = &self.device;
        // Parse and validate before opening the WGPU shader error boundary.
        validate_shader()?;
        let mut code = Vec::new();
        code.try_reserve_exact(a.code)
            .map_err(|_| PortableAnfError::Budget)?;
        for record in plan.records() {
            for w in record {
                code.extend_from_slice(&w.to_le_bytes());
            }
        }
        code.resize(a.code, 0);
        begin_device_scope(d);
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sml-anf-program"),
            source: wgpu::ShaderSource::Wgsl(ANF_WGSL.into()),
        });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uniform = wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bind_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sml-anf-program"),
            entries: &[
                storage(0, true),
                storage(1, true),
                storage(2, false),
                storage(3, false),
                uniform,
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: Some(&layout),
            module: &module,
            entry_point: Some("anf_program"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let instructions = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("anf-resident-code"),
            contents: &code,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let buffer = |label, size: usize, usage| {
            d.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer(
            "anf-input",
            a.input,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let scratch = buffer("anf-scratch", a.scratch, wgpu::BufferUsages::STORAGE);
        let output = buffer(
            "anf-output",
            a.output,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let readback = buffer(
            "anf-readback",
            a.output,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let params = buffer(
            "anf-params",
            32,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bind_layout,
            entries: &[
                entry(0, &instructions),
                entry(1, &input),
                entry(2, &scratch),
                entry(3, &output),
                entry(4, &params),
            ],
        });
        end_device_scope(d)?;
        Ok(PreparedPortableAnf {
            gpu: self,
            bind,
            pipeline,
            input,
            params,
            output,
            readback,
            max_blocks: limits.max_blocks,
            inputs: plan.inputs(),
            scratch_words: plan.scratch_words(),
            output_index: plan.output(),
            records: plan.records().len() as u32,
            bytes: a.total,
            expected: ExpectedCounts::from_plan(plan),
        })
    }
}
impl PreparedPortableAnf<'_> {
    #[must_use]
    pub const fn device_payload_bytes(&self) -> usize {
        self.bytes
    }
    #[must_use]
    pub fn identity(&self) -> &super::AdapterIdentity {
        self.gpu.identity()
    }
    /// Block-major u64 source words, one adjacent pair of u32 halves per word.
    /// Copies complete output receipts back; returns an error on any device or
    /// malformed-receipt problem. No CPU fallback.
    pub fn execute(
        &mut self,
        input: &[u64],
        policy: WideAnfPruningPolicy,
    ) -> Result<Vec<AnfGpuReceipt>, PortableAnfError> {
        let inputs = self.inputs as usize;
        if input.is_empty() || input.len() % inputs != 0 {
            return Err(PortableAnfError::Shape);
        }
        let blocks = input.len() / inputs;
        if blocks > self.max_blocks {
            return Err(PortableAnfError::Budget);
        }
        let mode = match policy {
            WideAnfPruningPolicy::Unconditional => 0,
            WideAnfPruningPolicy::ZeroSubtree => 1,
            WideAnfPruningPolicy::Adaptive => 2,
        };
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(input.len() * 8)
            .map_err(|_| PortableAnfError::Budget)?;
        for &w in input {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let d = &self.gpu.device;
        let q = &self.gpu.queue;
        begin_device_scope(d);
        q.write_buffer(&self.input, 0, &bytes);
        q.write_buffer(
            &self.params,
            0,
            &words_to_bytes(&[
                blocks as u32,
                self.inputs,
                self.scratch_words,
                self.output_index,
                self.records,
                mode,
                0,
                0,
            ]),
        );
        let size = (blocks * 32) as u64;
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.dispatch_workgroups(blocks.div_ceil(64) as u32, 1, 1);
        }
        copy_for_host_read(&mut enc, &self.output, &self.readback, size);
        q.submit([enc.finish()]);
        end_device_scope(d)?;
        let slice = self.readback.slice(..size);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        d.poll(wgpu::PollType::Wait)
            .map_err(|e| PortableAnfError::Device(e.to_string()))?;
        rx.recv()
            .map_err(|e| PortableAnfError::Device(e.to_string()))?
            .map_err(|e| PortableAnfError::Device(e.to_string()))?;
        let mapped = slice.get_mapped_range();
        let mut result = Vec::new();
        let parsed = (|| {
            result
                .try_reserve_exact(blocks)
                .map_err(|_| PortableAnfError::Budget)?;
            for b in mapped.chunks_exact(32) {
                let w = |i: usize| {
                    u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().expect("fixed receipt"))
                };
                if w(7) == u32::MAX {
                    return Err(PortableAnfError::InvalidReceipt);
                }
                let r = AnfGpuReceipt {
                    output: u64::from(w(0)) | (u64::from(w(1)) << 32),
                    truth2_nodes: w(2),
                    wide_nodes: w(3),
                    pruned_wide_nodes: w(4),
                    skipped_prefix_nodes: w(5),
                    sampled_ands: w(6),
                    prefix_ands: w(7),
                };
                if !self.expected.accepts(r, mode) {
                    return Err(PortableAnfError::InvalidReceipt);
                }
                result.push(r);
            }
            if result.len() != blocks {
                return Err(PortableAnfError::InvalidReceipt);
            }
            Ok(())
        })();
        drop(mapped);
        self.readback.unmap();
        parsed?;
        Ok(result)
    }
}
fn validate_shader() -> Result<(), PortableAnfError> {
    let module = naga::front::wgsl::parse_str(ANF_WGSL)
        .map_err(|e| PortableAnfError::Device(e.emit_to_string(ANF_WGSL)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| PortableAnfError::Device(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::anf_native_program::{
        NativeAnfGpuLimits, NativeAnfOp, NativeAnfProgram, NativeProgramLimits,
    };
    use sml_core::anf_wide_sparse::{WideAnfGate, WideAnfLimits};
    use sml_core::train::TruthTable2;

    fn fixture() -> NativeAnfProgram {
        let k = 256usize;
        let terms = (0..4)
            .flat_map(|j| (32..k).map(move |i| vec![0, 1, 2 + j, i]))
            .collect();
        let gate = WideAnfGate::from_monomials(
            (0..k).collect(),
            terms,
            k,
            WideAnfLimits::new(1024, 1024, 4096, 4096, 4096),
        )
        .unwrap();
        let dense = WideAnfGate::from_monomials(
            vec![k, 7],
            vec![vec![], vec![0], vec![1], vec![0, 1]],
            k + 1,
            WideAnfLimits::new(8, 256, 1024, 256, 1024),
        )
        .unwrap();
        NativeAnfProgram::new(
            k,
            vec![
                NativeAnfOp::Wide(gate),
                NativeAnfOp::Wide(dense),
                NativeAnfOp::Truth2 {
                    left: k + 1,
                    right: 8,
                    table: TruthTable2::new(0b1011).unwrap(),
                },
            ],
            k + 2,
            NativeProgramLimits {
                max_inputs: k,
                max_operations: 3,
                max_program_payload_bytes: 1 << 24,
                max_scratch_words: 1 << 20,
            },
        )
        .unwrap()
    }
    fn plan(n: &NativeAnfProgram) -> NativeAnfGpuPlan {
        n.prepare_gpu_plan(NativeAnfGpuLimits {
            max_records: 16384,
            max_plan_bytes: 1 << 20,
            max_pruning_temp_bytes: 1 << 20,
            max_scratch_words: 1 << 20,
        })
        .unwrap()
    }
    #[test]
    fn wgsl_validates_without_opening_a_device_and_sizes_are_bounded() {
        validate_shader().unwrap();
        let p = plan(&fixture());
        let a = allocation(&p, 129).unwrap();
        assert_eq!(a.input, 129 * 256 * 8);
        assert_eq!(a.total, a.code + a.input + a.scratch + 2 * a.output + 32);
        assert!(allocation(&p, 0).is_err());
        assert!(allocation(&p, u32::MAX as usize).is_err());
    }
    fn panel() -> Vec<u64> {
        let mut data = Vec::new();
        let k = 256;
        for block in 0..129u32 {
            let mut x = vec![u64::MAX; k];
            let a = 255u64.rotate_left(block % 64);
            x[0] = a;
            x[1] = if block % 2 == 0 { a } else { a.rotate_left(8) };
            for v in &mut x[2..6] {
                *v = if block % 2 == 0 { a } else { a.rotate_left(16) };
            }
            for (i, v) in x.iter_mut().enumerate().skip(6) {
                *v = 0x9e3779b97f4a7c15u64.wrapping_mul((i as u64 + 1) * (u64::from(block) + 1));
            }
            data.extend(x);
        }
        for bit in [31, 32, 63] {
            let mut x = vec![u64::MAX; k];
            x[0..6].fill(1u64 << bit);
            data.extend(x);
        }
        data
    }
    #[test]
    fn optional_device_matches_native_on_same_blocks_and_grouped_order() {
        let required = std::env::var_os("SML_PORTABLE_GPU_REQUIRED").is_some()
            || std::env::var_os("SML_PORTABLE_GPU_REQUIRE_HARDWARE").is_some();
        let physical = std::env::var_os("SML_PORTABLE_GPU_REQUIRE_HARDWARE").is_some();
        let mut gpu = match PortableGpu::open() {
            Ok(g) => g,
            Err(e) => {
                assert!(!required, "GPU required: {e}");
                eprintln!("SKIPPED portable ANF device: {e}");
                return;
            }
        };
        let n = fixture();
        let plan = plan(&n);
        let data = panel();
        let blocks = data.len() / 256;
        let mut p = gpu
            .prepare_anf(
                &plan,
                PortableAnfLimits {
                    max_blocks: blocks,
                    max_device_payload_bytes: 1 << 24,
                    require_physical_adapter: physical,
                },
            )
            .unwrap();
        eprintln!(
            "ANF_GPU_ADAPTER={:?} logical_device_bytes={}",
            p.identity(),
            p.device_payload_bytes()
        );
        let order = (0..blocks)
            .filter(|i| i % 2 == 0)
            .chain((0..blocks).filter(|i| i % 2 == 1))
            .collect::<Vec<_>>();
        let grouped = order
            .iter()
            .flat_map(|&i| data[i * 256..(i + 1) * 256].iter().copied())
            .collect::<Vec<_>>();
        for policy in [
            WideAnfPruningPolicy::Unconditional,
            WideAnfPruningPolicy::ZeroSubtree,
            WideAnfPruningPolicy::Adaptive,
        ] {
            let native = n.prepare(policy, 1 << 20).unwrap();
            let mut scratch = vec![0; n.scratch_words()];
            let got = p.execute(&data, policy).unwrap();
            let re = p.execute(&grouped, policy).unwrap();
            for (i, (x, r)) in data.chunks_exact(256).zip(&got).enumerate() {
                let expected = native.evaluate_lanes(x, &mut scratch).unwrap();
                assert_eq!(r.output, expected.output);
                assert_eq!(r.truth2_nodes as usize, expected.truth2_nodes);
                assert_eq!(r.wide_nodes as usize, expected.wide_nodes);
                assert_eq!(r.pruned_wide_nodes as usize, expected.pruned_wide_nodes);
                assert_eq!(
                    r.skipped_prefix_nodes as usize,
                    expected.skipped_prefix_nodes
                );
                assert_eq!(r.sampled_ands as usize, expected.sampled_ands);
                assert_eq!(*r, re[order.iter().position(|&id| id == i).unwrap()]);
            }
        }
        assert!(p
            .execute(&data[..data.len() - 1], WideAnfPruningPolicy::Adaptive)
            .is_err());
    }
}
