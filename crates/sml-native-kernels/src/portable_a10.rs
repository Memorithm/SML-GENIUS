//! Resident vendor-neutral A10 delta counter. The model's existing CPU word
//! hashing emits exact signed events; all counts are accumulated on the device.
//! No CPU fallback. Readback is only performed at the end of one bounded delta.
use super::{copy_for_host_read, entry, words_to_bytes, PortableGpu, PortableGpuError};
use wgpu::util::DeviceExt;
pub const A10_TRIGRAM_WORDS: usize = 1 << 24;
pub const A10_DELTA_WORDS: usize = 1 << 25;
const SOURCE: &str = include_str!("../wgsl/a10_delta.wgsl");
const MAX_EVENTS: u64 = i32::MAX as u64;
const MAX_BATCH: usize = 1 << 20;
const SIGN: u32 = 1 << 31;

pub struct PortableA10Delta<'a> {
    gpu: &'a PortableGpu,
    counts: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    batch_cap: usize,
    event_cap: u64,
    events: u64,
}
fn fail(s: &str) -> PortableGpuError {
    PortableGpuError::Device(s.to_string())
}
impl PortableGpu {
    /// A physical run must set `require_physical` true. A false value exists
    /// for the separately labelled software Vulkan parity qualification.
    pub fn prepare_a10_delta(
        &self,
        batch_cap: usize,
        event_cap: u64,
        device_payload_cap: usize,
        require_physical: bool,
    ) -> Result<PortableA10Delta<'_>, PortableGpuError> {
        if require_physical
            && !matches!(self.identity.kind.as_str(), "IntegratedGpu" | "DiscreteGpu")
        {
            return Err(fail("physical A10 adapter required"));
        }
        if batch_cap == 0 || batch_cap > MAX_BATCH || event_cap == 0 || event_cap > MAX_EVENTS {
            return Err(fail("invalid A10 delta envelope"));
        }
        let count_bytes = A10_DELTA_WORDS * 4;
        let batch_bytes = batch_cap * 4;
        let payload = count_bytes
            .checked_mul(2)
            .and_then(|n| n.checked_add(batch_bytes))
            .ok_or_else(|| fail("A10 payload overflow"))?;
        let limits = self.device.limits();
        if payload > device_payload_cap
            || count_bytes as u64 > limits.max_buffer_size
            || count_bytes as u32 > limits.max_storage_buffer_binding_size
            || batch_bytes as u32 > limits.max_storage_buffer_binding_size
            || batch_cap.div_ceil(64) > limits.max_compute_workgroups_per_dimension as usize
        {
            return Err(fail("A10 device payload or binding cap"));
        }
        let d = &self.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sml-a10-delta"),
            source: wgpu::ShaderSource::Wgsl(SOURCE.into()),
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
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sml-a10-delta-bind"),
            entries: &[storage(0, true), storage(1, false)],
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sml-a10-delta-add"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("add_events"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let counts = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sml-a10-delta-counts"),
            size: count_bytes as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.clear_buffer(&counts, 0, None);
        self.queue.submit([enc.finish()]);
        d.poll(wgpu::PollType::Wait)
            .map_err(|e| fail(&e.to_string()))?;
        Ok(PortableA10Delta {
            gpu: self,
            counts,
            layout,
            pipeline,
            batch_cap,
            event_cap,
            events: 0,
        })
    }
}
impl PortableA10Delta<'_> {
    pub fn events(&self) -> u64 {
        self.events
    }
    /// `event & 0x7fff_ffff` is a validated count index; bit 31 is -1.
    /// Negative counts are never accepted in the trigram region.
    pub fn add_events(&mut self, events: &[u32]) -> Result<(), PortableGpuError> {
        let n = self
            .events
            .checked_add(events.len() as u64)
            .ok_or_else(|| fail("A10 event counter overflow"))?;
        if events.is_empty()
            || events.len() > self.batch_cap
            || n > self.event_cap
            || events.iter().any(|e| {
                let i = (e & !SIGN) as usize;
                i >= A10_DELTA_WORDS || i < A10_TRIGRAM_WORDS && e & SIGN != 0
            })
        {
            return Err(fail("A10 invalid or over-budget event batch"));
        }
        let d = &self.gpu.device;
        let input = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sml-a10-delta-events"),
            contents: &words_to_bytes(events),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[entry(0, &input), entry(1, &self.counts)],
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(events.len().div_ceil(64) as u32, 1, 1);
        }
        self.gpu.queue.submit([enc.finish()]);
        d.poll(wgpu::PollType::Wait)
            .map_err(|e| fail(&e.to_string()))?;
        self.events = n;
        Ok(())
    }
    /// Write every count as little-endian i32 to the caller's delta sink.
    /// The caller provides and pins the SML10D01 header and source provenance.
    pub fn finish(self, mut output: impl std::io::Write) -> Result<u64, PortableGpuError> {
        if self.events == 0 {
            return Err(fail("empty A10 delta"));
        }
        let d = &self.gpu.device;
        let size = (A10_DELTA_WORDS * 4) as u64;
        let read = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sml-a10-delta-readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        copy_for_host_read(&mut enc, &self.counts, &read, size);
        self.gpu.queue.submit([enc.finish()]);
        let slice = read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        d.poll(wgpu::PollType::Wait)
            .map_err(|e| fail(&e.to_string()))?;
        rx.recv()
            .map_err(|e| fail(&e.to_string()))?
            .map_err(|e| fail(&e.to_string()))?;
        let mapped = slice.get_mapped_range();
        if mapped.len() != size as usize {
            return Err(fail("A10 readback length"));
        }
        output
            .write_all(&mapped)
            .map_err(|e| fail(&e.to_string()))?;
        drop(mapped);
        read.unmap();
        Ok(self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "portable-anf")]
    #[test]
    fn shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(SOURCE).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
    struct Oracle {
        expected: std::collections::BTreeMap<usize, i32>,
        words: usize,
    }
    impl std::io::Write for Oracle {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if buf.len() % 4 != 0 {
                return Err(std::io::Error::other("unaligned delta readback"));
            }
            for w in buf.chunks_exact(4) {
                let actual = i32::from_le_bytes(w.try_into().unwrap());
                let expected = self.expected.remove(&self.words).unwrap_or_default();
                if actual != expected {
                    return Err(std::io::Error::other(format!(
                        "delta mismatch at {}",
                        self.words
                    )));
                }
                self.words += 1;
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn a10_gpu_full_delta_exact_and_refuses_invalid_updates() {
        let gpu = match PortableGpu::open() {
            Ok(g) => g,
            Err(e) => {
                assert!(
                    std::env::var_os("SML_PORTABLE_GPU_REQUIRED").is_none(),
                    "required A10 adapter absent: {e}"
                );
                eprintln!("SKIPPED A10 GPU: {e}");
                return;
            }
        };
        let physical = std::env::var_os("SML_PORTABLE_GPU_REQUIRE_HARDWARE").is_some();
        eprintln!("A10 GPU adapter: {:?}", gpu.identity());
        if matches!(gpu.identity().kind.as_str(), "SOFTWARE_RASTERIZER") {
            assert!(gpu.prepare_a10_delta(128, 500, 300 << 20, true).is_err());
        }
        assert!(gpu
            .prepare_a10_delta(128, 500, 128 << 20, physical)
            .is_err());
        let mut delta = gpu
            .prepare_a10_delta(128, 500, 300 << 20, physical)
            .unwrap();
        let tri = A10_TRIGRAM_WORDS as u32;
        let last = (A10_DELTA_WORDS - 1) as u32;
        assert!(delta.add_events(&[SIGN | 3]).is_err());
        assert!(delta.add_events(&[A10_DELTA_WORDS as u32]).is_err());
        assert_eq!(delta.events(), 0);
        let mut expected = std::collections::BTreeMap::<usize, i32>::new();
        let mut count = 0;
        for events in [
            vec![0; 65],
            vec![1, tri + 4, SIGN | (tri + 4), last, last, SIGN | last],
            vec![SIGN | (tri + 5), SIGN | (tri + 5), tri + 4],
        ] {
            for &e in &events {
                *expected.entry((e & !SIGN) as usize).or_default() +=
                    if e & SIGN != 0 { -1 } else { 1 };
                count += 1;
            }
            delta.add_events(&events).unwrap();
        }
        let mut check = Oracle { expected, words: 0 };
        assert_eq!(delta.finish(&mut check).unwrap(), count);
        assert_eq!(check.words, A10_DELTA_WORDS);
        assert!(check.expected.is_empty());
        eprintln!(
            "A10_DEVICE_DELTA_EXACT words={} events={count}",
            check.words
        );
    }
}
