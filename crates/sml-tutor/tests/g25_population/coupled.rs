//! End-to-end synthetic witness. The two native pages deliberately write
//! different bits so a multi-selection can reach the agreement check.
#[path = "g25_observe.rs"]
mod g25_observe;

use super::{fixture, Fixture};
use sml_core::{
    anf_local::{LocalAnfGate, LocalAnfNetwork, LocalAnfRewriter},
    delta_kv::{DeltaKvCounters, DeltaKvMemory, DELTA_KV_SCALE},
    delta_kv_dynamic::DeltaKvDynamicRekeyKernel,
    delta_kv_recurrent::DeltaKvRecurrentPolicy,
    delta_kv_semantic::{DeltaKvSemanticProjectionPolicy, DeltaKvSemanticProjector},
    mor::{MixtureOfRouters, MorPolicy, PreviousRoute, RouterId},
    mor_registry::{MorRegistryPolicy, MorRouterRegistry, RouterSpecialization},
    pascal_vector_projection::Pvp6PopulationProfile,
    pvp6_executor::{Pvp6Bank, Pvp6Gate},
    pvp6_sbg::{SbgAnfPlan, SbgCoordinate, SbgField},
    pvp6_sbg_atlas::{SbgExpertAtlas, SbgExpertWork},
    pvp6_sbg_coupled::{CoupledSbgError, CoupledSbgLoop},
    pvp6_sbg_expert_loop::RoutedExpertSemantic,
    pvp6_sbg_experts::SbgAnfExpert,
    pvp6_sbg_routing::{RoutedSemantic, SbgRoutingContext},
    semantic::{
        run_semantic_recurrent, SemanticBitField, SemanticExpertSignature, SemanticMorBridge,
        SemanticMorTopK, SemanticRewriter, SemanticRouterSignature, SemanticState,
    },
    toy_tasks::SplitMix64,
    HaltingPolicy, PageId,
};
use sml_tutor::{
    g25::{DENSE_BYTES, ROWS, UNITS},
    g25_population::{
        catalog_identity,
        coupled::{CycleError, G25Loop, Mode},
        inventory::ordered_slots,
        Error, Limits, Population,
    },
    store::{PinnedKnowledge, StoreError},
};
use std::{fs, time::Instant};

type Model = CoupledSbgLoop<LocalAnfRewriter<256>, 256, 64, 8>;
type State = SemanticState<256>;
const HIGH: u32 = UNITS - 1;

fn model(both: bool) -> Model {
    model_with_context(both, |context| context)
}

fn model_with_context(
    both: bool,
    transform: impl FnOnce(SbgRoutingContext<256>) -> SbgRoutingContext<256>,
) -> Model {
    let identity = |i| LocalAnfGate::new(vec![i], vec![2], 256).unwrap();
    let network =
        LocalAnfNetwork::new(255, (0..255).map(identity).collect(), identity(64)).unwrap();
    let registry = MorRouterRegistry::new(
        vec![RouterSpecialization {
            router_id: RouterId(0),
            experts: vec![PageId(0), PageId(HIGH)],
        }],
        MorRegistryPolicy {
            expert_count: UNITS,
            max_routers: 1,
            max_edges: 2,
            max_fanout: 2,
            require_full_coverage: false,
        },
    )
    .unwrap();
    let bridge = SemanticMorBridge::new(
        vec![SemanticRouterSignature {
            router_id: RouterId(0),
            signature: SemanticBitField::from_set_indices(&(0..128).collect::<Vec<_>>()).unwrap(),
        }],
        vec![
            SemanticExpertSignature {
                page_id: PageId(0),
                signature: SemanticBitField::zeroed().unwrap(),
            },
            SemanticExpertSignature {
                page_id: PageId(HIGH),
                signature: SemanticBitField::ones().unwrap(),
            },
        ],
        if both {
            SemanticMorTopK::Two
        } else {
            SemanticMorTopK::One
        },
    )
    .unwrap();
    let engine = MixtureOfRouters::new(MorPolicy {
        min_experts: if both { 2 } else { 1 },
        ..MorPolicy::default()
    })
    .unwrap();
    let seed = State::zeroed().unwrap();
    let context = transform(SbgRoutingContext {
        bridge,
        registry,
        engine,
        runtime_hints: vec![],
    });
    let route = context
        .bridge
        .route(
            &seed,
            &context.registry,
            &context.engine,
            &context.runtime_hints,
            &PreviousRoute::default(),
        )
        .unwrap()
        .decision;
    let routed = RoutedSemantic::new(LocalAnfRewriter::new(network).unwrap(), context, 2).unwrap();
    let page = |id, dest| {
        let v = |bit| SbgCoordinate {
            field: SbgField::Value,
            bit,
        };
        let plan = SbgAnfPlan::new(vec![(0..6).map(v).collect()], vec![v(dest)]).unwrap();
        // A nonidentity native page catches accidental reads before PVP.
        let gate = Pvp6Gate::from_monomials(if id == HIGH { &[0, 2] } else { &[1] }).unwrap();
        SbgAnfExpert::new(
            PageId(id),
            Pvp6Bank::new(vec![gate]).unwrap(),
            plan,
            Pvp6PopulationProfile::AffineUniform,
        )
        .unwrap()
    };
    let atlas = SbgExpertAtlas::new(vec![page(0, 0), page(HIGH, 1)], 2).unwrap();
    let experts = RoutedExpertSemantic::new(
        routed,
        atlas,
        SbgExpertWork {
            pages: 4,
            gate_queries: 4,
            retained_words: 8,
        },
    )
    .unwrap();
    let projector = DeltaKvSemanticProjector::new(
        DeltaKvSemanticProjectionPolicy {
            semantic_weight: 1,
            mor_weight: 32,
        },
        17,
    )
    .unwrap();
    let key = projector.project(&seed, &route, None).unwrap();
    let mut memory = DeltaKvMemory::new(8, 1).unwrap();
    memory
        .update(
            &key.key_q12,
            &[2000],
            DELTA_KV_SCALE as u16,
            &mut DeltaKvCounters::default(),
        )
        .unwrap();
    // Memory writes coordinate 254. Readout at 64 remains independently checkable.
    let memory = DeltaKvDynamicRekeyKernel::new(
        memory,
        projector,
        route,
        None,
        vec![254],
        DeltaKvRecurrentPolicy::default(),
    )
    .unwrap();
    CoupledSbgLoop::new(experts, memory).unwrap()
}

fn identity_body() -> Vec<u8> {
    let mut bytes = vec![0; DENSE_BYTES];
    for bit in 0..256 {
        bytes[(bit + 1) * 32 + bit / 8] = 1 << (bit % 8);
    }
    bytes
}

fn limits() -> Limits {
    Limits {
        active: 2,
        vector_xors: 2 * ROWS as usize,
        logical_payload_bytes: 2 * DENSE_BYTES,
    }
}

fn input(i: u8) -> State {
    let mut rng = SplitMix64::new(0xb425_f021_46a3_71d5 ^ u64::from(i));
    let mut words = (0..4).map(|_| rng.next_u64()).collect::<Vec<_>>();
    // Weight > 2 excludes the TRAIN basis. First byte differs from all Tutor exam tags.
    words[0] = (words[0] & !65535) | 0xa7 | (u64::from(i) << 8);
    let mut s = State::zeroed().unwrap();
    s.value = SemanticBitField::from_words(words).unwrap();
    s.meaning_mask.set(33, true).unwrap();
    if i % 2 == 1 {
        s.routing = SemanticBitField::ones().unwrap();
    }
    s
}

fn post_page(s: &State, learned: bool) -> State {
    let mut next = s.clone();
    if learned {
        next.value.set(1, !s.value.get(1).unwrap()).unwrap();
    }
    next
}

fn oracle(s: &State, learned: bool) -> SemanticBitField<256> {
    let s = post_page(s, learned);
    let bit = |i| s.value.get(i).unwrap();
    let mut expected = s.value.clone();
    if learned {
        for j in 0..256 {
            expected
                .set(
                    j,
                    bit(j) ^ bit((j + 239) % 256) ^ (bit(j) & bit((j + 255) % 256)),
                )
                .unwrap();
        }
    }
    expected
}

fn read(model: &Model, s: &State) -> bool {
    model.experts().routed().inner().output(s).unwrap()
}

#[test]
fn paired_native_readout() {
    let Fixture {
        scratch,
        slots,
        manifest,
        certified,
        ..
    } = fixture(identity_body());
    let store = PinnedKnowledge::open(&scratch.0, 1, Some(manifest)).unwrap();
    let pin = catalog_identity(1, manifest, &slots);
    let population = Population::open(&store, slots, pin, limits()).unwrap();
    let template = model(false);
    let policy = HaltingPolicy {
        min_depth: 1,
        max_depth: 1,
        stable_hamming_threshold: 0,
    };
    let mut correct = [0; 2];
    let (mut gains, mut losses, mut keys, mut reads, mut xors) = (0, 0, 0, 0, 0);
    let mut us = [Vec::new(), Vec::new(), Vec::new()];
    for i in 0..=u8::MAX {
        let s = input(i);
        let learned = i % 2 == 1;
        let expected = oracle(&s, learned);
        let mut baseline = template.clone();
        let mut observe = G25Loop::new(template.clone(), &population, Mode::Observe).unwrap();
        let mut apply = G25Loop::new(template.clone(), &population, Mode::Apply).unwrap();
        let mut outcomes = [None, None, None];
        // Counterbalance the order of the three calls across rows.
        for j in 0..3 {
            let arm = (usize::from(i) + j) % 3;
            let state = s.clone();
            let start = Instant::now();
            let out = match arm {
                0 => run_semantic_recurrent(state, &mut baseline, policy).unwrap(),
                1 => run_semantic_recurrent(state, &mut observe, policy).unwrap(),
                _ => run_semantic_recurrent(state, &mut apply, policy).unwrap(),
            };
            us[arm].push(start.elapsed().as_micros());
            outcomes[arm] = Some(out);
        }
        let [Some(off), Some(shadow), Some(on)] = outcomes else {
            unreachable!()
        };
        assert_eq!(off, shadow);
        assert_eq!(observe.model(), &baseline);
        assert_eq!(observe.last(), apply.last());
        let receipt = apply.last().unwrap();
        assert_eq!(receipt.outputs.len(), 1);
        assert_eq!(receipt.outputs[0].unit, if learned { HIGH } else { 0 });
        if learned {
            assert_eq!(receipt.outputs[0].checkpoint, certified.object);
        }
        xors += receipt.vector_xors;
        let b = apply.model();
        assert_eq!(baseline.memory_usage(), b.memory_usage());
        assert_eq!(baseline.experts(), b.experts());
        let a_cycle = &baseline.cycles()[0];
        let b_cycle = &b.cycles()[0];
        assert_eq!(a_cycle.post_expert, post_page(&s, learned));
        assert_eq!(b_cycle.post_expert.value, expected);
        assert_eq!(b_cycle.post_expert.routing, s.routing);
        assert_eq!(b_cycle.post_expert.meaning_mask, s.meaning_mask);
        assert_eq!(b_cycle.post_expert.ambiguity, s.ambiguity);
        assert_eq!(b_cycle.output, on.state);
        keys += usize::from(a_cycle.memory.key_q12 != b_cycle.memory.key_q12);
        reads += usize::from(a_cycle.memory.read_values_q12 != b_cycle.memory.read_values_q12);
        let label = expected.get(64).unwrap();
        let a_ok = read(&baseline, &off.state) == label;
        let b_ok = read(b, &on.state) == label;
        correct[0] += usize::from(a_ok);
        correct[1] += usize::from(b_ok);
        gains += usize::from(!a_ok && b_ok);
        losses += usize::from(a_ok && !b_ok);
        if !learned {
            assert_eq!(on, off);
        }
    }
    assert!(gains > 0 && keys > 0 && reads > 0);
    assert_eq!((correct[1], losses), (256, 0));
    for t in &mut us {
        t.sort_unstable();
    }
    println!("G25 synthetic n=256 retained_identity=128 off={} apply={} gains={gains} losses={losses} changed_keys={keys} changed_reads={reads} xor_per_matched_arm={xors} p50_us={:?} p95_us={:?}",
        correct[0],correct[1],us.each_ref().map(|t|t[127]),us.each_ref().map(|t|t[243]));
}

#[test]
fn refusals_are_atomic_and_inventory_is_not_mastery() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let Fixture {
        scratch,
        slots,
        manifest,
        certified,
        ..
    } = fixture(identity_body());
    let root = &scratch.0;
    let store = PinnedKnowledge::open(root, 1, Some(manifest)).unwrap();
    let pin = catalog_identity(1, manifest, &slots);
    let keys = slots.iter().flat_map(|s| s.entry.key.0).collect::<Vec<_>>();
    assert_eq!(ordered_slots(&store, &keys).unwrap(), slots);
    assert!(ordered_slots(&store, &keys[32..]).is_err());
    let mut tiny = limits();
    tiny.vector_xors = 1;
    let capped = Population::open(&store, slots.clone(), pin, tiny).unwrap();
    let population = Population::open(&store, slots, pin, limits()).unwrap();
    let inv = population.inventory().unwrap();
    assert_eq!(
        (inv.slots, inv.referenced_objects, inv.dense_objects),
        (25000, 4, 2)
    );
    assert_eq!(
        (
            inv.missing_objects,
            inv.malformed_objects,
            inv.corrupt_objects
        ),
        (1, 1, 0)
    );
    fs::write(root.join("keys"), &keys).unwrap();
    let scan = |catalog: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sml-g25-inventory"))
            .arg(root)
            .arg(root.join("keys"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "1 {} {catalog}",
            manifest.to_hex()
        )
        .unwrap();
        child.wait_with_output().unwrap()
    };
    let out = scan(&pin.to_hex());
    assert_eq!(out.status.code(), Some(2));
    let message = String::from_utf8(out.stdout).unwrap();
    assert!(message.contains("objects=4 aliases=24996 dense=2 missing=1 malformed=1 corrupt=0"));
    assert!(message.contains("provenance=unchecked mastery=unchecked"));
    let bad = scan(&manifest.to_hex());
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());

    let high = input(1);
    let template = model(false);
    let mut blocked = G25Loop::new(template.clone(), &capped, Mode::Apply).unwrap();
    assert!(matches!(
        blocked.rewrite(&high, 1),
        Err(CycleError::Population(Error::Budget))
    ));
    assert_eq!(blocked.model(), &template);
    assert!(blocked.last().is_none());

    let dual = model(true);
    let mut mixed = G25Loop::new(dual.clone(), &population, Mode::Apply).unwrap();
    let mut split = high.clone();
    split.routing = SemanticBitField::from_set_indices(&(0..128).collect::<Vec<_>>()).unwrap();
    assert!(matches!(
        mixed.rewrite(&split, 1),
        Err(CycleError::Disagreement)
    ));
    assert_eq!(mixed.model(), &dual);
    split.value.clear();
    split.value.set(1, true).unwrap();
    mixed.rewrite(&split, 1).unwrap();
    assert_eq!(mixed.last().unwrap().outputs.len(), 2);

    let mut live = G25Loop::new(template.clone(), &population, Mode::Apply).unwrap();
    let first = live.rewrite(&high, 1).unwrap();
    let mut replay = live.clone();
    replay.rewrite(&first.state, 2).unwrap();
    assert_eq!(
        replay.model().cycles()[1].post_expert.value,
        oracle(&first.state, true)
    );
    assert!(matches!(
        G25Loop::new(live.model().clone(), &population, Mode::Observe),
        Err(CoupledSbgError::NotFresh)
    ));
    let before = live.clone();
    fs::write(
        root.join("objects").join(certified.object.to_hex()),
        b"damaged",
    )
    .unwrap();
    assert_eq!(population.inventory().unwrap().corrupt_objects, 1);
    assert!(matches!(
        live.rewrite(&first.state, 2),
        Err(CycleError::Population(Error::Store(StoreError::Corrupt(_))))
    ));
    assert_eq!(live.model(), before.model());
    assert_eq!(live.last(), before.last());
    // Unselected damage must not affect the other route or the unbound reference.
    let low = input(0);
    let mut control = template.clone();
    let mut other = G25Loop::new(template, &population, Mode::Apply).unwrap();
    assert_eq!(
        other.rewrite(&low, 1).unwrap(),
        control.rewrite(&low, 1).unwrap()
    );
    control.rewrite(&high, 2).unwrap();
}

// Separate Linux processes keep fixture construction out of each arm's high water mark.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "optional isolated cost measurement, no private population required"]
fn footprint() {
    use sml_tutor::hash::Digest;
    use std::process::Command;
    const ARM: &str = "SML_G25_FIXTURE_ARM";
    if let Ok(arm) = std::env::var(ARM) {
        let template = model(false);
        if arm == "off" {
            for i in 0..32 {
                std::hint::black_box(template.clone().rewrite(&input(i), 1).unwrap());
            }
        } else {
            let mode = match arm.as_str() {
                "observe" => Mode::Observe,
                "apply" => Mode::Apply,
                _ => panic!("invalid test arm"),
            };
            let pin = |name| Digest::from_hex(&std::env::var(name).unwrap()).unwrap();
            let store =
                PinnedKnowledge::open(".", 1, Some(pin("SML_G25_FIXTURE_MANIFEST"))).unwrap();
            let slots = ordered_slots(&store, &fs::read("keys").unwrap()).unwrap();
            let pop =
                Population::open(&store, slots, pin("SML_G25_FIXTURE_CATALOG"), limits()).unwrap();
            for i in 0..32 {
                let mut live = G25Loop::new(template.clone(), &pop, mode).unwrap();
                std::hint::black_box(live.rewrite(&input(i), 1).unwrap());
            }
        }
        let status = fs::read_to_string("/proc/self/status").unwrap();
        println!(
            "G25 arm={arm} {}",
            status
                .lines()
                .find(|line| line.starts_with("VmHWM:"))
                .unwrap()
        );
        return;
    }
    let Fixture {
        scratch,
        slots,
        manifest,
        ..
    } = fixture(identity_body());
    let root = &scratch.0;
    let pin = catalog_identity(1, manifest, &slots);
    let keys = slots.iter().flat_map(|s| s.entry.key.0).collect::<Vec<_>>();
    fs::write(root.join("keys"), keys).unwrap();
    let size = |path| fs::metadata(path).unwrap().len();
    let bytes = size(root.join("HEAD"))
        + size(root.join("keys"))
        + size(root.join("manifests").join(manifest.to_hex()))
        + [0, HIGH]
            .iter()
            .map(|&i| {
                size(
                    root.join("objects")
                        .join(slots[i as usize].entry.object.to_hex()),
                )
            })
            .sum::<u64>();
    println!("G25 fixture admitted files apparent_bytes={bytes}");
    for arm in ["off", "observe", "apply"] {
        let status = Command::new(std::env::current_exe().unwrap())
            .current_dir(root)
            .args(["--ignored", "--exact", "coupled::footprint", "--nocapture"])
            .env(ARM, arm)
            .env("SML_G25_FIXTURE_MANIFEST", manifest.to_hex())
            .env("SML_G25_FIXTURE_CATALOG", pin.to_hex())
            .status()
            .unwrap();
        assert!(status.success());
    }
}

#[test]
fn ccos_wake_required_before_native_value_commit() {
    use ccos_enterprise_qpages::{
        connections as k, policy::VariantPolicy, AdvancedQPageVariant as V, QPageRegistry,
    };
    use sml_tutor::{
        g25_population::linked::{descriptor, Linked, LinkedLoop, Refusal},
        hash::Digest,
    };
    let Fixture {
        scratch,
        slots,
        manifest,
        ..
    } = fixture(identity_body());
    let store = PinnedKnowledge::open(&scratch.0, 1, Some(manifest)).unwrap();
    let pin = catalog_identity(1, manifest, &slots);
    let bytes = descriptor(&slots[HIGH as usize]);
    let population = Population::open(&store, slots, pin, limits()).unwrap();
    let (mut registry, mut policy) = (QPageRegistry::default(), VariantPolicy::default());
    for v in [V::Hierarchical, V::TemporalWindowed] {
        registry.activate(v);
        policy.permit(v);
    }
    let scope = k::Scope {
        tenant: [1; 32],
        projection: [2; 32],
        checkpoint: pin.0,
        provider_image: [3; 32],
        provider_generation: 1,
        expert_count: UNITS,
    };
    let proof = k::ProofPin {
        evidence: [4; 32],
        family: [5; 32],
    };
    let version = k::Version {
        key: k::Key {
            id: 1,
            from: 0,
            to: HIGH,
            relation: k::Relation::Cooperates,
        },
        revision: 1,
        recorded_at: 1,
        valid_from: 1,
        valid_until: None,
        tier: k::Tier::Secondary,
        proof,
        body_sha256: Digest::of(&bytes).0,
        body_bytes: bytes.len() as u32,
        priority: 1,
        approval: [6; 32],
        transition: k::Transition::Initial,
    };
    let snapshot = k::Snapshot {
        schema_version: 1,
        scope,
        epoch: 1,
        versions: vec![version],
    };
    let links = k::ConnectionIndex::from_snapshot(&registry, &policy, scope, snapshot).unwrap();
    let proofs = std::collections::BTreeSet::from([proof]);
    let query = k::Query {
        scope,
        from: 0,
        known_at: 1,
        valid_at: 1,
        limits: k::Limits {
            max_candidates: 1,
            max_returned: 1,
            max_body_bytes: 1024,
        },
    };
    let mut source = Linked {
        population: &population,
        registry: &registry,
        policy: &policy,
        links: &links,
        authority: k::Authority {
            scope,
            proofs: &proofs,
        },
        query,
        wake: None,
    };
    let s = input(1);
    let template = model(false);
    let mut blocked = LinkedLoop::new(template.clone(), &source, Mode::Apply).unwrap();
    assert!(matches!(
        blocked.rewrite(&s, 1),
        Err(sml_core::posit::coupled::CycleError::Population(
            Refusal::Missing
        ))
    ));
    assert_eq!(blocked.model(), &template);
    assert!(blocked.last().is_none());
    source.wake = Some(Digest::of(b"reviewed cue"));
    let mut admitted = LinkedLoop::new(template.clone(), &source, Mode::Apply).unwrap();
    admitted.rewrite(&s, 1).unwrap();
    assert_eq!(admitted.last().unwrap().admitted, [version]);
    assert_eq!(
        admitted.model().cycles()[0].post_expert.value,
        oracle(&s, true)
    );
    assert_eq!(links.active_count(), 0);
    let revoked = std::collections::BTreeSet::new();
    source.authority.proofs = &revoked;
    let mut refused = LinkedLoop::new(template.clone(), &source, Mode::Apply).unwrap();
    assert!(matches!(
        refused.rewrite(&s, 1),
        Err(sml_core::posit::coupled::CycleError::Population(
            Refusal::Missing
        ))
    ));
    assert_eq!(refused.model(), &template);
}

#[test]
fn active_connection_changes_native_top_k_before_execution() {
    use ccos_enterprise_qpages::{
        connections as k, policy::VariantPolicy, AdvancedQPageVariant as V, QPageRegistry,
    };
    use sml_tutor::{
        g25_population::linked::{descriptor, Linked, LinkedLoop},
        hash::Digest,
    };
    let Fixture {
        scratch,
        slots,
        manifest,
        ..
    } = fixture(identity_body());
    let store = PinnedKnowledge::open(&scratch.0, 1, Some(manifest)).unwrap();
    let pin = catalog_identity(1, manifest, &slots);
    let descriptors = [descriptor(&slots[0]), descriptor(&slots[HIGH as usize])];
    let population = Population::open(&store, slots, pin, limits()).unwrap();
    let (mut registry, mut policy) = (QPageRegistry::default(), VariantPolicy::default());
    for v in [V::Hierarchical, V::TemporalWindowed] {
        registry.activate(v);
        policy.permit(v);
    }
    let scope = k::Scope {
        tenant: [1; 32],
        projection: [2; 32],
        checkpoint: pin.0,
        provider_image: [3; 32],
        provider_generation: 1,
        expert_count: UNITS,
    };
    let proof = k::ProofPin {
        evidence: [4; 32],
        family: [5; 32],
    };
    let make = |id, from, to, tier| {
        let bytes = &descriptors[usize::from(to == HIGH)];
        k::Version {
            key: k::Key {
                id,
                from,
                to,
                relation: k::Relation::Cooperates,
            },
            revision: 1,
            recorded_at: 1,
            valid_from: 1,
            valid_until: None,
            tier,
            proof,
            body_sha256: Digest::of(bytes).0,
            body_bytes: bytes.len() as u32,
            priority: 1,
            approval: [6; 32],
            transition: k::Transition::Initial,
        }
    };
    // Same registered experts, same weights, same top-k=1 and cap.
    // The control adds the identical destination under an unrelated source.
    let base_link = make(1, 7, 0, k::Tier::Active);
    let added = make(2, 7, HIGH, k::Tier::Active);
    let control = make(2, 8, HIGH, k::Tier::Active);
    let dormant = make(2, 7, HIGH, k::Tier::Secondary);
    let graphs = [
        vec![base_link],
        vec![base_link, added],
        vec![base_link, control],
        vec![base_link],
        vec![base_link, dormant],
    ];
    let proofs = std::collections::BTreeSet::from([proof]);
    let query = k::Query {
        scope,
        from: 7,
        known_at: 1,
        valid_at: 1,
        limits: k::Limits {
            max_candidates: 2,
            max_returned: 2,
            max_body_bytes: 1024,
        },
    };
    let mut s = input(0);
    // HIGH wins by 31,250 ppm without priors. Base edge makes 0 win;
    // a candidate edge to HIGH restores HIGH while obeying the same cap.
    s.routing = SemanticBitField::from_set_indices(&(0..132).collect::<Vec<_>>()).unwrap();
    let mut outputs = Vec::new();
    for versions in graphs {
        let links = k::ConnectionIndex::from_snapshot(
            &registry,
            &policy,
            scope,
            k::Snapshot {
                schema_version: 1,
                scope,
                epoch: versions.len() as u64,
                versions,
            },
        )
        .unwrap();
        let source = Linked {
            population: &population,
            registry: &registry,
            policy: &policy,
            links: &links,
            authority: k::Authority {
                scope,
                proofs: &proofs,
            },
            query,
            wake: None,
        };
        let template = model_with_context(false, |base| {
            assert!(source.candidate_routing_context(&base, 100_001).is_err());
            source.candidate_routing_context(&base, 100_000).unwrap()
        });
        let mut machine = LinkedLoop::new(template, &source, Mode::Apply).unwrap();
        machine.rewrite(&s, 1).unwrap();
        let result = machine.model().cycles()[0].post_expert.value.clone();
        let route = machine.model().experts().routed().cycles()[0]
            .route
            .decision
            .selected_experts
            .clone();
        assert_eq!(route.len(), 1);
        assert_eq!(machine.last().unwrap().admitted.len(), 1);
        outputs.push((route[0], result));
    }
    assert_eq!(outputs[0], (PageId(0), oracle(&s, false)));
    assert_eq!(outputs[1], (PageId(HIGH), oracle(&s, true)));
    assert_ne!(outputs[0].1, outputs[1].1);
    assert_eq!(outputs[2], outputs[0]);
    assert_eq!(outputs[3], outputs[0]);
    assert_eq!(outputs[4], outputs[0]);
}
