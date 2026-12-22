//! Only this module can request a device. No adapter is touched in unit tests.
use super::{Result, MAX_BATCH};
use sml_core::posit::nli::progressive::gpu::{QUERY_BYTES, REPLY_BYTES, WGSL};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use wgpu::{
    util::DeviceExt, AdapterInfo, Backend, Backends, Buffer, BufferUsages as Use, DeviceType,
};

fn physical(a: &AdapterInfo) -> bool {
    let identity = format!("{} {} {}", a.name, a.driver, a.driver_info).to_lowercase();
    a.backend == Backend::Vulkan
        && matches!(
            a.device_type,
            DeviceType::IntegratedGpu | DeviceType::DiscreteGpu
        )
        && a.vendor != 0
        && !a.name.trim().is_empty()
        && ![
            "llvmpipe",
            "lavapipe",
            "swiftshader",
            "software",
            "softpipe",
            "virtual",
            "virgl",
            "venus",
            "microsoft basic",
            "warp",
            "lvp",
            "vkrunner",
        ]
        .iter()
        .any(|name| identity.contains(name))
}

pub struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    input: Buffer,
    output: Buffer,
    staging: Buffer,
    lost: Arc<AtomicBool>,
    pub info: AdapterInfo,
    pub resident: usize,
}

impl Device {
    pub fn open(anchors: &[u8], bank: &[u8]) -> Result<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: Backends::VULKAN,
            ..Default::default()
        });
        let mut adapters = instance
            .enumerate_adapters(Backends::VULKAN)
            .into_iter()
            .filter(|a| physical(&a.get_info()));
        let adapter = adapters.next().ok_or("no physical Vulkan adapter")?;
        if adapters.next().is_some() {
            return Err("ambiguous device selection".into());
        }
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| {
            flag.store(true, Ordering::SeqCst);
        });
        // Uncaptured wgpu errors remain fatal. No software or CPU path on failure.
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("SML-Genius POSIT Full"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("full"),
            compilation_options: Default::default(),
            cache: None,
        });
        let upload = |contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage: Use::STORAGE,
            })
        };
        let make = |bytes: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (MAX_BATCH * bytes) as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let prior = upload(anchors);
        let experts = upload(bank);
        let input = make(QUERY_BYTES, Use::STORAGE | Use::COPY_DST);
        let output = make(REPLY_BYTES, Use::STORAGE | Use::COPY_SRC);
        let staging = make(REPLY_BYTES, Use::COPY_DST | Use::MAP_READ);
        let entries = [&prior, &experts, &input, &output]
            .into_iter()
            .enumerate()
            .map(|(binding, b)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: b.as_entire_binding(),
            })
            .collect::<Vec<_>>();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        queue.submit([]);
        device.poll(wgpu::PollType::Wait)?;
        let resident = anchors.len() + bank.len() + MAX_BATCH * (QUERY_BYTES + 2 * REPLY_BYTES);
        let gpu = Self {
            device,
            queue,
            pipeline,
            group,
            input,
            output,
            staging,
            lost,
            info,
            resident,
        };
        gpu.buffer_bytes()?;
        Ok(gpu)
    }

    pub fn buffer_bytes(&self) -> Result<usize> {
        let bytes = usize::try_from(self.device.get_internal_counters().hal.buffer_memory.read())?;
        if bytes < self.resident || self.lost.load(Ordering::SeqCst) {
            return Err("invalid device counters or device lost".into());
        }
        Ok(bytes)
    }

    pub fn submit(&self, packed: &[u8]) -> Result<Vec<u8>> {
        let rows = packed.len() / QUERY_BYTES;
        if !(1..=MAX_BATCH).contains(&rows) || packed.len() != QUERY_BYTES * rows {
            return Err("invalid batch width".into());
        }
        let size = (rows * REPLY_BYTES) as u64;
        self.queue.write_buffer(&self.input, 0, packed);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.dispatch_workgroups(rows as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&self.output, 0, &self.staging, 0, size);
        // FLAT-ATTENTION #344 observed unequal first reads on the implicit path.
        // Transition before submission, then require the very first reply to match.
        encoder.transition_resources(
            std::iter::once(wgpu::BufferTransition {
                buffer: &self.staging,
                state: wgpu::BufferUses::MAP_READ,
            }),
            std::iter::empty(),
        );
        self.queue.submit([encoder.finish()]);
        let slice = self.staging.slice(..size);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |status| {
            let _ = tx.send(status);
        });
        self.device.poll(wgpu::PollType::Wait)?;
        rx.recv()??;
        let bytes = slice.get_mapped_range().to_vec();
        self.staging.unmap();
        if self.lost.load(Ordering::SeqCst) {
            return Err("device lost".into());
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_physical_vulkan_metadata_is_admissible() {
        let mut a = AdapterInfo {
            name: "test".into(),
            backend: Backend::Vulkan,
            vendor: 1,
            device: 1,
            driver: "test".into(),
            driver_info: String::new(),
            device_type: DeviceType::IntegratedGpu,
        };
        assert!(physical(&a));
        a.device_type = DeviceType::DiscreteGpu;
        assert!(physical(&a));
        for driver in [
            "SwiftShader",
            "LLVMPipe",
            "software rasterizer",
            "lavapipe",
            "virgl",
        ] {
            a.driver = driver.into();
            assert!(!physical(&a));
        }
        a.driver.clear();
        for kind in [DeviceType::VirtualGpu, DeviceType::Cpu, DeviceType::Other] {
            a.device_type = kind;
            assert!(!physical(&a));
        }
        a.device_type = DeviceType::IntegratedGpu;
        a.backend = Backend::Gl;
        assert!(!physical(&a));
    }
}
