#![forbid(unsafe_code)]
use sml_core::{
    mor::{
        ExpertProposal, MixtureOfRouters, MorDecision, MorPolicy, PreviousRoute, RouterId,
        RouterInput,
    },
    PageId,
};
use sml_tutor::{
    domain::KnowledgeState,
    engine::{Engine, EngineConfig},
    executor::CancellationToken,
    g25::{self, DENSE_BYTES, UNITS},
    g25_population::{catalog_identity, Error, Limits, Population, Slot},
    hash::Digest,
    store::{self, EntryRecord, PinnedKnowledge},
};
use std::fmt::Write as _;
use std::fs;
fn decision(id: u32) -> MorDecision {
    MixtureOfRouters::new(MorPolicy::default())
        .unwrap()
        .route(
            &[RouterInput {
                router_id: RouterId(0),
                affinity_ppm: 1_000_000,
                reliability_ppm: 1_000_000,
                confidence_ppm: 1_000_000,
                balance_bias_ppm: 0,
                proposals: vec![ExpertProposal {
                    page_id: PageId(id),
                    score_ppm: 1_000_000,
                }],
            }],
            &[],
            &PreviousRoute::default(),
        )
        .unwrap()
}
struct TempRoot(std::path::PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[path = "g25_population/coupled.rs"]
mod coupled;

struct Fixture {
    scratch: TempRoot,
    slots: Vec<Slot>,
    manifest: Digest,
    certified: EntryRecord,
    trained: Vec<u8>,
}

fn fixture(a: Vec<u8>) -> Fixture {
    fixture_for_review(a, None)
}

fn fixture_for_review(a: Vec<u8>, review_lesson: Option<Digest>) -> Fixture {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let scratch = std::env::temp_dir().join(format!(
        "sml-g25-catalog-test-{}-{}",
        std::process::id(),
        now.as_nanos()
    ));
    fs::create_dir(&scratch).unwrap();
    let scratch = TempRoot(scratch);
    let root = &scratch.0;
    for f in ["manifests", "objects"] {
        fs::create_dir(root.join(f)).unwrap();
    }
    let cfg = EngineConfig {
        workers: 1,
        wave: 1,
        max_attempts: 1,
        ..EngineConfig::default()
    };
    let (mut tutor, _) = Engine::open_g25_synthetic(&root.join("tutor"), UNITS - 1, cfg).unwrap();
    let result = tutor.run(&CancellationToken::new()).unwrap();
    assert_eq!(result.states.get(&KnowledgeState::Consolidated), Some(&1));
    let certified = *tutor
        .store()
        .snapshot()
        .unwrap()
        .entries
        .values()
        .next()
        .unwrap();
    let b = tutor.store().get(&certified.key).unwrap().unwrap();
    let ad = Digest::of(&a);
    let bd = Digest::of(&b);
    // This witness uses synthetic metadata and two synthetic dense payloads.
    let absent = Digest::of(b"no object on disk");
    let short = Digest::of(b"short");
    fs::write(root.join("objects").join(short.to_hex()), b"short").unwrap();
    fs::write(root.join("objects").join(ad.to_hex()), &a).unwrap();
    fs::write(root.join("objects").join(bd.to_hex()), &b).unwrap();
    let mut manifest = String::from("SML_TUTOR_MANIFEST_V1\nversion 1\nparent none\n");
    let mut slots = Vec::new();
    for unit in 0..UNITS {
        let rec = if unit == UNITS - 1 {
            certified
        } else {
            EntryRecord {
                key: Digest::of(&unit.to_le_bytes()),
                lesson: review_lesson.unwrap_or_else(|| Digest::of(b"synthetic lesson")),
                certificate: Digest::of(b"synthetic certificate marker; not mastery"),
                object: if unit == 0 {
                    ad
                } else if review_lesson.is_some() {
                    // Distinct references only. These objects intentionally do not exist.
                    Digest::of(format!("missing-{unit}").as_bytes())
                } else if unit == 2 {
                    short
                } else {
                    absent
                },
            }
        };
        writeln!(
            manifest,
            "entry {} {} {} {}",
            rec.key.to_hex(),
            rec.lesson.to_hex(),
            rec.certificate.to_hex(),
            rec.object.to_hex()
        )
        .unwrap();
        slots.push(Slot { unit, entry: rec });
    }
    let m = Digest::of(manifest.as_bytes());
    fs::write(root.join("manifests").join(m.to_hex()), manifest).unwrap();
    fs::write(
        root.join("HEAD"),
        format!("SML_TUTOR_HEAD_V1\n1 {}\n", m.to_hex()),
    )
    .unwrap();
    Fixture {
        scratch,
        slots,
        manifest: m,
        certified,
        trained: b,
    }
}

#[test]
fn full_catalog_native_route_and_bounded_dense_dispatch() {
    let mut a = vec![0u8; DENSE_BYTES];
    a[0] = 42;
    let Fixture {
        scratch,
        slots,
        manifest: m,
        certified,
        trained: mut b,
    } = fixture(a);
    let root = &scratch.0;
    let bd = certified.object;
    for unit in 0..UNITS {
        assert_eq!(decision(unit).selected_experts, [PageId(unit)]);
    }
    assert!(matches!(
        PinnedKnowledge::open(root, 2, Some(m)),
        Err(store::StoreError::PinMismatch { .. })
    ));
    let store = PinnedKnowledge::open(root, 1, Some(m)).unwrap();
    let pin = catalog_identity(1, m, &slots);
    let caps = Limits {
        active: 2,
        vector_xors: 4,
        logical_payload_bytes: 2 * DENSE_BYTES,
    };
    assert!(matches!(
        Population::open(&store, slots[..slots.len() - 1].to_vec(), pin, caps),
        Err(Error::Catalog)
    ));
    let mut bad = slots.clone();
    bad[1].entry = bad[0].entry;
    assert!(matches!(
        Population::open(&store, bad, pin, caps),
        Err(Error::DuplicateKey)
    ));
    let mut bad = slots.clone();
    bad[0].entry.certificate = Digest::of(b"changed");
    assert!(matches!(
        Population::open(&store, bad, pin, caps),
        Err(Error::Slot(0))
    ));
    let bad_caps = Limits {
        logical_payload_bytes: 2 * DENSE_BYTES - 1,
        ..caps
    };
    assert!(matches!(
        Population::open(&store, slots.clone(), pin, bad_caps),
        Err(Error::Budget)
    ));
    let p = Population::open(&store, slots, pin, caps).unwrap();
    let exam_pins = (0..UNITS)
        .map(|id| Digest::of(&id.to_le_bytes()))
        .collect::<Vec<_>>();
    assert!(matches!(p.reexamine(&exam_pins), Err(Error::Catalog)));
    let mut x = [0; 32];
    x[0] = 1;
    let engine = MixtureOfRouters::new(MorPolicy::default()).unwrap();
    assert!(matches!(
        p.route_and_evaluate(&engine, &[], &[], &PreviousRoute::default(), x),
        Err(Error::Router(_))
    ));
    let (route, lo) = p
        .route_and_evaluate(
            &engine,
            &[RouterInput {
                router_id: RouterId(0),
                affinity_ppm: 1_000_000,
                reliability_ppm: 1_000_000,
                confidence_ppm: 1_000_000,
                balance_bias_ppm: 0,
                proposals: vec![ExpertProposal {
                    page_id: PageId(0),
                    score_ppm: 1_000_000,
                }],
            }],
            &[],
            &PreviousRoute::default(),
            x,
        )
        .unwrap();
    assert_eq!(route, decision(0));
    assert_eq!(lo.outputs[0].value[0], 42);
    assert_eq!(lo.catalog, pin);
    let hi = p.evaluate(&decision(UNITS - 1), x).unwrap();
    let mut independent = [0; 32];
    independent[0] = 1;
    independent[2] = 2; // unit impulse at bit 17 in the frozen fixture.
    assert_eq!(hi.outputs[0].value, independent);
    assert_eq!(hi.outputs[0].checkpoint, certified.object);
    let mut invalid = decision(0);
    invalid.selected_experts.push(PageId(0));
    assert!(matches!(p.evaluate(&invalid, x), Err(Error::Selection)));
    invalid.selected_experts = vec![PageId(UNITS)];
    assert!(matches!(p.evaluate(&invalid, x), Err(Error::Selection)));
    assert!(matches!(
        p.evaluate(&decision(1), [255; 32]),
        Err(Error::Budget)
    ));
    assert!(matches!(p.evaluate(&decision(1), x), Err(Error::Store(_))));
    assert!(matches!(
        p.evaluate(&decision(2), x),
        Err(Error::Model(g25::Error::Format))
    ));
    // Both endpoints in one route, preserve original order and per-unit equality.
    let mut both = decision(0);
    both.selected_experts.push(PageId(UNITS - 1));
    let result = p.evaluate(&both, x).unwrap();
    assert_eq!(result.outputs, [lo.outputs[0], hi.outputs[0]]);
    assert_eq!(result.vector_xors, 4);
    // Damage an object in the same private synthetic store; no successful prefix is returned.
    b[0] ^= 1;
    fs::write(root.join("objects").join(bd.to_hex()), b).unwrap();
    assert!(matches!(
        p.evaluate(&both, x),
        Err(Error::Store(store::StoreError::Corrupt(_)))
    ));
    println!("G25 slots=25000 native_address_routes=25000 dense_objects=2 tutor_certified_fixture=1 paired_outputs=2 logical_xors=4 checks=12 full_population_weights_verified=false");
}

#[test]
fn pinned_review_never_counts_a_partial_synthetic_population() {
    use sml_tutor::{
        g25::{review::Evidence, LessonBinding, ROWS},
        lesson::LessonSpec,
    };
    let lesson =
        LessonSpec::native_train_order_v1(Digest::of(b"synthetic"), Digest::of(b"fixture"));
    let f = fixture_for_review(vec![0; DENSE_BYTES], Some(lesson.id()));
    let store = PinnedKnowledge::open(&f.scratch.0, 1, Some(f.manifest)).unwrap();
    let catalog = catalog_identity(1, f.manifest, &f.slots);
    let binding = LessonBinding::new(lesson.id(), 0, catalog).unwrap();
    let basis = vec![[0; 32]; ROWS as usize];
    let mut evidence = Evidence {
        lesson: &lesson,
        basis: &basis,
        dev: &[([7; 32], [0; 32])],
        test: &[([11; 32], [0; 32])],
        testtest: &[([13; 32], [0; 32])],
        retention: &[([14; 32], [0; 32])],
    };
    let mut pins = (0..UNITS)
        .map(|id| Digest::of(&id.to_le_bytes()))
        .collect::<Vec<_>>();
    pins[0] = evidence.identity(binding, f.slots[0].entry.object).unwrap();
    let pop = Population::open(
        &store,
        f.slots,
        catalog,
        Limits {
            active: 1,
            vector_xors: ROWS as usize,
            logical_payload_bytes: 2 * DENSE_BYTES,
        },
    )
    .unwrap();
    assert!(pop.reexamine(&pins[1..]).is_err());
    let mut session = pop.reexamine(&pins).unwrap();
    evidence.test = &[([11; 32], [1; 32])];
    assert!(matches!(
        session.examine_next(&evidence),
        Err(Error::Model(g25::Error::Identity))
    ));
    evidence.test = &[([11; 32], [0; 32])];
    let first = session.examine_next(&evidence).unwrap();
    assert_eq!(
        (first.unit, first.examined, first.replayed),
        (0, ROWS as usize + 4, 3)
    );
    assert!(matches!(
        session.examine_next(&evidence),
        Err(Error::Store(_))
    ));
    assert!(matches!(session.finish(), Err(Error::Selection)));
}
