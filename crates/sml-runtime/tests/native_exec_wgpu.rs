//! NIR-02 on WGPU. A software adapter checks correctness, never speed, and
//! never satisfies a physical GPU requirement.
mod nir_programs;

use nir_programs::{check_corpus, corpus, prefer, unbounded, BINDING};
use sml_core::tutor::hash::Digest;
use sml_runtime::native_exec::{
    program::{ProgramBackend, ProgramDevice, PushError, Words},
    wgpu::WgpuDevice,
    Device, Placement, Planner, Rejection, Status, Target,
};

const GPU: [&str; 3] = ["wgpu-u32", "wgpu-u32-zero-subtree", "wgpu-u32-adaptive"];

fn open() -> Option<WgpuDevice> {
    match WgpuDevice::open() {
        Ok(device) => {
            eprintln!("NIR-02 adapter: {:?}", device.device());
            Some(device)
        }
        Err(e) => {
            let required = [
                "SML_PORTABLE_GPU_REQUIRED",
                "SML_PORTABLE_GPU_REQUIRE_HARDWARE",
            ];
            let required = required.iter().any(|v| std::env::var_os(v).is_some());
            assert!(!required, "adapter required: {e}");
            eprintln!("SKIPPED NIR-02 WGPU: {e}");
            None
        }
    }
}

#[test]
fn every_wgpu_implementation_equals_the_independent_oracle() {
    for name in GPU {
        let Some(gpu) = open() else { return };
        let device = gpu.device();
        let costs = prefer(name, &device);
        let backend = ProgramBackend::new(Ok(Box::new(gpu)), Some(costs));
        for (d, status) in backend.registry().entries() {
            let ok = matches!(status, Status::Qualified { .. });
            assert!(ok, "{}: {status:?}", d.name);
        }
        check_corpus(backend, Target::GpuInterface, name, &device);
    }
}

#[test]
fn the_physical_requirement_and_the_device_budget_are_enforced() {
    let Some(gpu) = open() else { return };
    let Device::Adapter { identity, physical } = gpu.device() else {
        panic!("a WGPU device is an adapter");
    };
    let hardware = ["IntegratedGpu", "DiscreteGpu"];
    assert_eq!(physical, hardware.iter().any(|k| identity.ends_with(k)));
    if std::env::var_os("SML_PORTABLE_GPU_REQUIRE_HARDWARE").is_some() {
        assert!(physical, "hardware adapter required");
    }
    let mut backend = ProgramBackend::new(Ok(Box::new(gpu)), None);
    let case = &corpus()[0];
    let mut push = |target, max_device_bytes| {
        let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
        let placement = Placement {
            max_device_bytes,
            ..unbounded(target)
        };
        let words = Words::Direct(case.direct[0].clone());
        backend.push(&mut planner, &case.programs[0].compiled, words, placement)
    };
    match push(Target::Gpu, u64::MAX) {
        Ok(_) => assert!(physical),
        Err(PushError::NoImplementation(no)) => {
            assert!(!physical);
            let software = |r: &&(&str, Rejection)| matches!(r.1, Rejection::NotPhysical(_));
            assert_eq!(no.rejected.iter().filter(software).count(), GPU.len());
        }
        Err(e) => panic!("{e}"),
    }
    let Err(PushError::NoImplementation(no)) = push(Target::GpuInterface, 0) else {
        panic!("a zero device budget must be refused");
    };
    let needed = no.rejected.iter().find_map(|r| match r.1 {
        Rejection::DeviceBytes { needed } => Some(needed),
        _ => None,
    });
    let needed = needed.unwrap();
    assert!(push(Target::GpuInterface, needed - 1).is_err());
    assert!(push(Target::GpuInterface, needed).is_ok());
}
