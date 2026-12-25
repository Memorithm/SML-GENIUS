//! NIR-02 on the CPU: parity of every implementation, and refusals.
mod nir_programs;

use nir_programs::{check_corpus, corpus, plan, prefer, unbounded, BINDING};
use sml_core::anf_wide_sparse::WideAnfPruningPolicy;
use sml_core::tutor::hash::{Canonical, Digest};
use sml_runtime::native_exec::{
    program::{AnfProgram, Gate, ProgramBackend, ProgramDevice, PushError, Words},
    serial_reference, Device, End, Fault, OpId, Placement, PlanError, Planner, Reason, Refusal,
    Rejection, Resources, Status, Target,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Digest of the oracle words of the whole corpus.
const FROZEN: &str = "b890b1c78201e6812592653a88125d56fd37f57c1b52941d5b7e150e60b2b0b7";
const NO_GPU: &str = "no adapter in this test";
const CPU: [&str; 4] = [
    "cpu-scalar",
    "cpu-u64",
    "cpu-u64-zero-subtree",
    "cpu-u64-adaptive",
];

fn cpu_only() -> ProgramBackend {
    ProgramBackend::new(Err(NO_GPU.into()), None)
}

#[test]
fn the_frozen_corpus_is_unchanged() {
    let cases = corpus();
    let mut c = Canonical::new("SML_NIR_02_PROGRAM_FIXTURE_V1");
    for w in cases.iter().flat_map(|c| &c.expected).flatten() {
        c.u64(*w);
    }
    assert_eq!(c.finish().to_hex(), FROZEN);
}

#[test]
fn every_cpu_implementation_equals_the_independent_oracle() {
    for name in CPU {
        let costs = prefer(name, &Device::Cpu);
        let backend = ProgramBackend::new(Err(NO_GPU.into()), Some(costs));
        check_corpus(backend, Target::Cpu, name, &Device::Cpu);
    }
    // Without measurements, the scalar control runs.
    check_corpus(cpu_only(), Target::Cpu, CPU[0], &Device::Cpu);
}

fn small() -> Arc<AnfProgram> {
    let xor = Gate::Truth2 {
        left: 0,
        right: 1,
        table: 0b0110,
    };
    Arc::new(AnfProgram::new(2, vec![xor], 2).unwrap())
}

#[test]
fn the_revision_covers_the_whole_declaration() {
    let anf = |inputs: &[usize], monomials: &[&[usize]]| Gate::Anf {
        inputs: inputs.to_vec(),
        monomials: monomials.iter().map(|m| m.to_vec()).collect(),
    };
    let truth2 = |left, right, table| Gate::Truth2 { left, right, table };
    let revisions = [
        (2, vec![truth2(0, 1, 6)], 2),
        (3, vec![truth2(0, 1, 6)], 2),
        (2, vec![truth2(0, 1, 6)], 1),
        (2, vec![truth2(1, 0, 6)], 2),
        (2, vec![truth2(0, 1, 7)], 2),
        (2, vec![truth2(0, 1, 6), truth2(0, 1, 6)], 2),
        (2, vec![anf(&[0, 1], &[])], 2),
        (2, vec![anf(&[0, 1], &[&[]])], 2),
        (2, vec![anf(&[1, 0], &[&[]])], 2),
        (2, vec![anf(&[0, 1], &[&[0, 1]])], 2),
        (2, vec![anf(&[0, 1], &[&[0], &[1]])], 2),
    ]
    .map(|(inputs, gates, output)| AnfProgram::new(inputs, gates, output).unwrap().revision());
    for (i, a) in revisions.iter().enumerate() {
        assert!(revisions[..i].iter().all(|b| a != b), "case {i}");
    }
    assert!(AnfProgram::new(2, vec![truth2(0, 2, 6)], 2).is_err());
}

#[test]
fn without_a_device_a_gpu_request_is_refused_and_nothing_is_planned() {
    let mut backend = cpu_only();
    for target in [Target::Gpu, Target::GpuInterface] {
        let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
        let words = Words::Direct(vec![1, 2]);
        let refused = backend.push(&mut planner, &small(), words, unbounded(target));
        let Err(PushError::NoImplementation(refused)) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(refused.target, target);
        assert_eq!(refused.rejected.len(), 7);
        for (name, why) in refused.rejected {
            let expected = if CPU.contains(&name) {
                Rejection::OtherTarget
            } else {
                Rejection::Unavailable(NO_GPU.into())
            };
            assert_eq!(why, expected);
        }
        assert_eq!(planner.finish(), Err(PlanError::Empty));
    }
}

#[test]
fn invalid_shapes_and_tight_budgets_are_refused_without_side_effect() {
    let mut backend = cpu_only();
    let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
    let p = small();
    let any = unbounded(Target::Cpu);
    let mut push = |words, placement| backend.push(&mut planner, &p, words, placement);
    let direct = |words: &[u64]| Words::Direct(words.to_vec());
    assert_eq!(push(direct(&[]), any), Err(PushError::Shape));
    assert_eq!(push(direct(&[1, 2, 3]), any), Err(PushError::Shape));
    let ghost = OpId(Digest::ZERO);
    let unknown = push(Words::Composed(vec![ghost, ghost]), any);
    assert_eq!(unknown, Err(PushError::UnknownProgram(ghost)));
    let a = push(direct(&[1, 2]), any).unwrap();
    let b = push(direct(&[1, 2, 3, 4]), any).unwrap();
    assert_eq!(
        push(Words::Composed(vec![a, b]), any),
        Err(PushError::Shape)
    );
    assert_eq!(push(Words::Composed(vec![a]), any), Err(PushError::Shape));
    let tight = Placement {
        max_host_bytes: 0,
        ..any
    };
    let Err(PushError::NoImplementation(no)) = push(direct(&[5, 6]), tight) else {
        panic!("a zero budget must be refused");
    };
    let memory = |r: &&(&str, Rejection)| matches!(r.1, Rejection::HostBytes { .. });
    assert_eq!(no.rejected.iter().filter(memory).count(), CPU.len());
    assert_eq!(planner.finish().unwrap().len(), 2);
    // The bound applies to each candidate: one too small for the packed
    // evaluators still admits the scalar control.
    let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
    let costs = prefer("cpu-u64", &Device::Cpu);
    let mut backend = ProgramBackend::new(Err(NO_GPU.into()), Some(costs));
    let id = backend
        .push(&mut planner, &p, direct(&[1, 2]), any)
        .unwrap();
    let packed = backend.selection(id).unwrap().resources.host_bytes;
    let below = Placement {
        max_host_bytes: packed - 1,
        ..any
    };
    let id = backend.push(&mut planner, &p, direct(&[3, 4]), below);
    let choice = backend.selection(id.unwrap()).unwrap();
    assert_eq!(choice.implementation.name, "cpu-scalar");
    assert_eq!(choice.reason, Reason::FirstRegistered);
}

/// A device under test control. It computes on the CPU, so it stands for a
/// software adapter unless a test makes it lie.
struct Fake {
    device: Device,
    wrong: bool,
    broken: Arc<AtomicBool>,
}

impl ProgramDevice for Fake {
    fn device(&self) -> Device {
        self.device.clone()
    }
    fn resources(&self, _: &AnfProgram, blocks: usize) -> Result<Resources, String> {
        Ok(Resources {
            host_bytes: 0,
            device_bytes: 100 * blocks as u64,
        })
    }
    fn run(
        &self,
        program: &AnfProgram,
        _: WideAnfPruningPolicy,
        words: &[u64],
    ) -> Result<Vec<u64>, String> {
        if self.broken.load(Ordering::Relaxed) {
            return Err("device lost".into());
        }
        let mut out = program.evaluate_scalar(words);
        // One wrong lane in the last block of the widest cases only.
        if self.wrong && out.len() > 64 {
            *out.last_mut().unwrap() ^= 1 << 63;
        }
        Ok(out)
    }
}

fn adapter(physical: bool) -> Device {
    Device::Adapter {
        identity: "fake".into(),
        physical,
    }
}

fn with(device: Device, wrong: bool) -> (ProgramBackend, Arc<AtomicBool>) {
    let broken = Arc::new(AtomicBool::new(false));
    let fake = Fake {
        device,
        wrong,
        broken: Arc::clone(&broken),
    };
    (ProgramBackend::new(Ok(Box::new(fake)), None), broken)
}

#[test]
fn a_wrong_or_disguised_device_never_qualifies() {
    for (device, wrong) in [(adapter(true), true), (Device::Cpu, false)] {
        let (mut backend, _) = with(device, wrong);
        let failed = |s: &Status| matches!(s, Status::Unqualified(_));
        let entries = backend.registry().entries();
        assert_eq!(entries.filter(|(_, s)| failed(s)).count(), 3);
        let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
        let words = Words::Direct(vec![1, 2]);
        let refused = backend.push(
            &mut planner,
            &small(),
            words,
            unbounded(Target::GpuInterface),
        );
        assert!(matches!(refused, Err(PushError::NoImplementation(_))));
    }
    let (mut software, _) = with(adapter(false), false);
    let mut push = |target, max_device_bytes| {
        let mut planner = Planner::new(Digest::ZERO, BINDING, 8);
        let placement = Placement {
            max_device_bytes,
            ..unbounded(target)
        };
        let words = Words::Direct(vec![1, 2, 3, 4]);
        software.push(&mut planner, &small(), words, placement)
    };
    assert!(push(Target::Gpu, 200).is_err());
    assert!(push(Target::GpuInterface, 199).is_err());
    assert!(push(Target::GpuInterface, 200).is_ok());
}

#[test]
fn a_device_failure_is_a_failed_operation_not_a_cpu_result() {
    let (mut backend, broken) = with(adapter(true), false);
    let (plan, ids) = plan(&mut backend, &corpus()[1], Target::Gpu);
    broken.store(true, Ordering::Relaxed);
    let records = serial_reference(&plan, &backend);
    for (i, record) in records.iter().enumerate() {
        let expected = if i < 3 {
            End::Failed(Fault::Operator("device lost".into()))
        } else {
            End::Refused(Refusal::Dependency(ids[0]))
        };
        assert_eq!(record.end, expected);
        assert_eq!(backend.executed(record.op), None);
    }
}
