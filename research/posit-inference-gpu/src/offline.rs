use super::*;
#[test]
fn hardware_free_wgsl_validation() {
    let source = sml_core::posit::nli::progressive::gpu::WGSL;
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap();
    let code = naga::back::spv::write_vec(&module, &info, &Default::default(), None).unwrap();
    assert_eq!(code[0], 0x07230203);
    assert_eq!(module.entry_points.len(), 1);
    assert_eq!(module.entry_points[0].name, "full");
    assert_eq!(module.entry_points[0].workgroup_size, [8, 1, 1]);
}

#[test]
fn rejects_train_gold_path_changes_and_known_bad_dispatches() {
    let fixed = include_str!("../../../scripts/posit/corpora.sha256");
    for name in [
        "train-en.input",
        "held-en.gold",
        "../held-en.input",
        "mismatch.input",
    ] {
        assert!(input_pin(name, fixed).is_err());
    }
    assert!(input_pin("hans-constituent.input", fixed).is_ok());
    assert!(!admitted(|_| None));
    let expected = [
        ("GITHUB_REPOSITORY", "Memorithm/RemoteOps"),
        ("GITHUB_REF", "refs/heads/main"),
        ("GITHUB_EVENT_NAME", "workflow_dispatch"),
        ("GITHUB_RUN_ATTEMPT", "1"),
        ("GITHUB_ACTOR", "CHECKUPAUTO"),
        ("RUNNER_NAME", "thor-remoteops-arm64-01"),
        ("RUNNER_OS", "Linux"),
        ("RUNNER_ARCH", "ARM64"),
        ("APPROVAL", "approve-one-posit-gpu-comparison"),
    ];
    let get = |key: &str| {
        expected
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    };
    assert!(admitted(get));
    for (field, _) in expected {
        assert!(!admitted(|key| if key == field { None } else { get(key) }));
    }
}

#[test]
fn paired_full_cycles_and_exact_group_latency() {
    for n in [12, 91, 96, 5010, 10000, 100000] {
        for width in [1, MAX_BATCH.min(n)] {
            let count = batches(n, width);
            assert!(count >= 32 && count.is_multiple_of(2));
            assert_eq!(count * width % n, 0);
        }
    }
    let sample = || Times {
        cpu: (1..=100).rev().collect(),
        gpu: vec![10; 100],
        answers: [0, 1, 2, 1].repeat(50),
    };
    let classes = Digest::of(&[0, 1, 2, 1]).to_hex();
    let report = sample().report(2, 4, &classes).unwrap();
    assert!(report.contains("p50_batch_ns=51 p95_batch_ns=96"));
    assert!(report.contains("pairs_s=200000000.000"));
    let mut broken = sample();
    broken.answers[190] = 1;
    assert!(broken.report(2, 4, &classes).is_err());
}
