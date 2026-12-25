use super::*;

const NEED: Need = Need {
    operator: "op",
    target: Target::Cpu,
    inputs: 8,
    blocks: 8,
    size: 8,
    max_host_bytes: 100,
    max_device_bytes: 100,
};

fn descriptor(name: &'static str, class: BackendClass) -> Descriptor {
    Descriptor {
        name,
        revision: 1,
        operator: "op",
        class,
        word_bits: 64,
        max_inputs: 8,
        max_blocks: 8,
    }
}

fn panel() -> Panel {
    Panel {
        expected: vec![vec![1, 2], vec![3]],
    }
}

fn adapter(physical: bool) -> Device {
    Device::Adapter {
        identity: format!("adapter physical={physical}"),
        physical,
    }
}

fn add(r: &mut Registry, name: &'static str, device: Device) {
    let p = panel();
    let d = descriptor(name, device.class());
    let status = r.register(d, Ok(device), &p, |i| Ok(p.expected[i].clone()));
    assert!(matches!(status, Ok(Status::Qualified { .. })));
}

fn free(_: &Descriptor) -> Result<Resources, String> {
    Ok(Resources::default())
}

fn gpu(target: Target) -> Need {
    Need { target, ..NEED }
}

#[test]
fn only_exact_repeatable_candidates_on_their_declared_device_qualify() {
    let p = panel();
    let mut r = Registry::new();
    let cpu = |name| descriptor(name, BackendClass::Cpu);
    let mut calls = 0;
    let good = |i: usize| Ok(p.expected[i].clone());
    r.register(cpu("counted"), Ok(Device::Cpu), &p, |i| {
        calls += 1;
        good(i)
    })
    .unwrap();
    assert_eq!(calls, 4);
    let mut unqualified = |d, device, panel: &Panel, run: &mut dyn FnMut(usize) -> _| {
        let status = r.register(d, Ok(device), panel, run).unwrap().clone();
        assert!(matches!(status, Status::Unqualified(_)), "{status:?}");
    };
    // A truncated last case, an error, a second run that differs, no panel.
    unqualified(cpu("short"), Device::Cpu, &p, &mut |i| {
        Ok(p.expected[i][..1]
            .iter()
            .map(|b| b * u8::from(i == 0))
            .collect())
    });
    unqualified(cpu("error"), Device::Cpu, &p, &mut |_| Err("no".into()));
    let mut seen = 0;
    unqualified(cpu("unstable"), Device::Cpu, &p, &mut |i| {
        seen += 1;
        if seen > 2 {
            Ok(vec![9])
        } else {
            good(i)
        }
    });
    unqualified(cpu("empty"), Device::Cpu, &Panel::default(), &mut { good });
    // A CPU computation declared as GPU, and the reverse.
    let as_gpu = descriptor("masked", BackendClass::Gpu);
    unqualified(as_gpu, Device::Cpu, &p, &mut { good });
    unqualified(cpu("reverse"), adapter(true), &p, &mut { good });
    let again = r.register(cpu("counted"), Ok(Device::Cpu), &p, good);
    assert_eq!(again, Err(DuplicateImplementation("counted")));

    let chosen = r.select(&NEED, None, free).unwrap();
    assert_eq!(chosen.implementation.name, "counted");
    assert_eq!(chosen.rejected.len(), 6);
    let refused = r.select(&gpu(Target::GpuInterface), None, free);
    let refused = refused.unwrap_err();
    assert_eq!(refused.rejected.len(), 7);
    assert!(refused.rejected.iter().all(|(name, why)| match why {
        Rejection::Unqualified(_) => *name == "masked",
        why => *why == Rejection::OtherTarget,
    }));
}

#[test]
fn a_gpu_requirement_is_never_served_by_a_cpu_or_a_software_adapter() {
    let mut r = Registry::new();
    add(&mut r, "cpu", Device::Cpu);
    assert!(r.select(&gpu(Target::Gpu), None, free).is_err());
    let missing = descriptor("absent", BackendClass::Gpu);
    r.register(missing, Err("no adapter".into()), &panel(), |_| {
        panic!("an unavailable candidate must not run")
    })
    .unwrap();
    add(&mut r, "software", adapter(false));
    let refused = r.select(&gpu(Target::Gpu), None, free).unwrap_err();
    assert_eq!(
        refused.rejected,
        [
            ("cpu", Rejection::OtherTarget),
            ("absent", Rejection::Unavailable("no adapter".into())),
            (
                "software",
                Rejection::NotPhysical("adapter physical=false".into())
            ),
        ]
    );
    let test_only = r.select(&gpu(Target::GpuInterface), None, free).unwrap();
    assert_eq!(test_only.implementation.name, "software");
    assert_eq!(test_only.device, adapter(false));
    add(&mut r, "physical", adapter(true));
    let physical = r.select(&gpu(Target::Gpu), None, free).unwrap();
    assert_eq!(physical.implementation.name, "physical");
    // And a CPU request never moves to a GPU.
    let cpu = r.select(&NEED, None, free).unwrap();
    assert_eq!(cpu.implementation.name, "cpu");
}

#[test]
fn bounds_are_inclusive_and_checked_before_cost() {
    let mut r = Registry::new();
    add(&mut r, "a", Device::Cpu);
    let refuse = |need: Need, resources: Result<Resources, String>| {
        let got = r.select(&need, None, |_| resources.clone());
        got.map(|s| s.implementation.name)
            .map_err(|e| e.rejected[0].1.clone())
    };
    let bytes = |host_bytes, device_bytes| {
        Ok(Resources {
            host_bytes,
            device_bytes,
        })
    };
    assert_eq!(refuse(NEED, bytes(100, 100)), Ok("a"));
    assert_eq!(
        refuse(NEED, bytes(101, 0)),
        Err(Rejection::HostBytes { needed: 101 })
    );
    assert_eq!(
        refuse(NEED, bytes(0, 101)),
        Err(Rejection::DeviceBytes { needed: 101 })
    );
    assert_eq!(
        refuse(NEED, Err("shape".into())),
        Err(Rejection::Unsupported("shape".into()))
    );
    let wide = Need { inputs: 9, ..NEED };
    assert_eq!(
        refuse(wide, bytes(0, 0)),
        Err(Rejection::TooManyInputs { max: 8 })
    );
    let long = Need { blocks: 9, ..NEED };
    assert_eq!(
        refuse(long, bytes(0, 0)),
        Err(Rejection::TooManyBlocks { max: 8 })
    );
    let other = Need {
        operator: "other",
        ..NEED
    };
    assert!(r
        .select(&other, None, free)
        .unwrap_err()
        .rejected
        .is_empty());
}

#[test]
fn costs_count_only_for_the_same_revision_device_and_class() {
    let mut r = Registry::new();
    for name in ["a", "b", "c"] {
        add(&mut r, name, Device::Cpu);
    }
    let cost = |implementation, nanos| Cost {
        implementation,
        revision: 1,
        device: Device::Cpu,
        class: NEED.class(),
        nanos,
    };
    let pick = |costs: Vec<Cost>| {
        let table = CostTable::freeze(costs).unwrap();
        let s = r.select(&NEED, Some(&table), free).unwrap();
        match s.reason {
            Reason::Measured { costs, .. } => assert_eq!(costs, table.digest()),
            Reason::FirstRegistered => assert_eq!(s.implementation.name, "a"),
        }
        (s.implementation.name, s.reason != Reason::FirstRegistered)
    };
    assert_eq!(pick(vec![]), ("a", false));
    assert_eq!(pick(vec![cost("c", 900)]), ("c", true));
    assert_eq!(
        pick(vec![cost("a", 5), cost("b", 4), cost("c", 6)]),
        ("b", true)
    );
    // Ties follow registration order, not table order.
    assert_eq!(pick(vec![cost("c", 4), cost("b", 4)]), ("b", true));
    let mut stale = cost("b", 1);
    stale.revision = 2;
    let mut foreign = cost("b", 1);
    foreign.device = adapter(true);
    let mut larger = cost("b", 1);
    larger.class = Need { blocks: 16, ..NEED }.class();
    assert_eq!(pick(vec![stale, foreign, larger]), ("a", false));
    let repeated = CostTable::freeze(vec![cost("a", 1), cost("a", 2)]);
    assert_eq!(repeated, Err(RepeatedCost));
    // A cheaper candidate that does not fit is not chosen.
    let table = CostTable::freeze(vec![cost("a", 9), cost("b", 1)]).unwrap();
    let s = r.select(&NEED, Some(&table), |d| {
        Ok(Resources {
            host_bytes: if d.name == "b" { 101 } else { 0 },
            device_bytes: 0,
        })
    });
    assert_eq!(s.unwrap().implementation.name, "a");
    assert_ne!(table.digest(), CostTable::freeze(vec![]).unwrap().digest());
}
