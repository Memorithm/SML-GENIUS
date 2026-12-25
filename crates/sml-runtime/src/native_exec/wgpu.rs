//! NIR-02: the existing portable ANF kernel as a [`ProgramDevice`].
//!
//! Vulkan, Metal or DX12 through WGPU, without a vendor SDK. One mutex
//! serializes executions, so the device holds one program at a time and the
//! declared device bytes of one operation are the peak of this module.

use std::sync::Mutex;

use sml_core::anf_native_program::{NativeAnfGpuLimits, NativeAnfGpuPlan};
use sml_core::anf_wide_sparse::WideAnfPruningPolicy;
use sml_native_kernels::portable_gpu::{PortableAnfLimits, PortableGpu};

use super::program::{AnfProgram, ProgramDevice};
use super::registry::{Device, Resources};

pub struct WgpuDevice {
    gpu: Mutex<PortableGpu>,
    device: Device,
}

impl WgpuDevice {
    /// Opens the default adapter, or tells why there is none.
    pub fn open() -> Result<Self, String> {
        let gpu = PortableGpu::open().map_err(|e| e.to_string())?;
        let id = gpu.identity();
        let device = Device::Adapter {
            identity: format!("{} / {} / {}", id.name, id.backend, id.kind),
            physical: matches!(id.kind.as_str(), "IntegratedGpu" | "DiscreteGpu"),
        };
        Ok(Self {
            gpu: Mutex::new(gpu),
            device,
        })
    }
}

fn lower(program: &AnfProgram) -> Result<NativeAnfGpuPlan, String> {
    let limits = NativeAnfGpuLimits {
        max_records: 1 << 18,
        max_plan_bytes: 1 << 23,
        max_pruning_temp_bytes: 1 << 24,
        max_scratch_words: 1 << 20,
    };
    let plan = program.compiled().prepare_gpu_plan(limits);
    plan.map_err(|e| e.to_string())
}

/// The registry already applied the byte budget of the operation and decided
/// whether a software adapter is acceptable. This keeps the device limits.
const fn limits(max_blocks: usize) -> PortableAnfLimits {
    PortableAnfLimits {
        max_blocks,
        max_device_payload_bytes: usize::MAX,
        require_physical_adapter: false,
    }
}

const POISONED: &str = "an earlier execution panicked on this device";

impl ProgramDevice for WgpuDevice {
    fn device(&self) -> Device {
        self.device.clone()
    }

    fn resources(&self, program: &AnfProgram, blocks: usize) -> Result<Resources, String> {
        let plan = lower(program)?;
        let gpu = self.gpu.lock().map_err(|_| POISONED)?;
        let device = gpu
            .anf_payload_bytes(&plan, limits(blocks))
            .map_err(|e| e.to_string())?;
        // Records twice, input bytes, then one 32-byte receipt per block,
        // mapped and parsed.
        let host = 2 * plan.logical_bytes() + blocks * (program.inputs() * 8 + 2 * 32);
        Ok(Resources {
            host_bytes: host as u64,
            device_bytes: device as u64,
        })
    }

    fn run(
        &self,
        program: &AnfProgram,
        policy: WideAnfPruningPolicy,
        words: &[u64],
    ) -> Result<Vec<u64>, String> {
        let plan = lower(program)?;
        let blocks = words.len() / program.inputs();
        let mut gpu = self.gpu.lock().map_err(|_| POISONED)?;
        let receipts = gpu
            .prepare_anf(&plan, limits(blocks))
            .and_then(|mut p| p.execute(words, policy))
            .map_err(|e| e.to_string())?;
        Ok(receipts.iter().map(|r| r.output).collect())
    }
}
