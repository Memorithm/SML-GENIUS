//! Independent R5 control. Only two fixed test functions; no Tutor engine or training.
use super::super::TempRoot;
use super::{identity_body, input, limits, model, HIGH};
use sml_core::{
    semantic::{SemanticBitField, SemanticRewriter},
    PageId,
};
use sml_tutor::{
    g25::{DENSE_BYTES, UNITS},
    g25_population::{
        catalog_identity,
        coupled::{CycleError, G25Loop, Mode},
        Population, Slot,
    },
    hash::Digest,
    store::{EntryRecord, PinnedKnowledge},
};
use std::{
    fmt::Write as _,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

fn constants() -> (TempRoot, Digest, Vec<Slot>) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("sbg-r5-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let root = TempRoot(path);
    for folder in ["objects", "manifests"] {
        fs::create_dir(root.0.join(folder)).unwrap();
    }
    let [identity, zero] = [identity_body(), vec![0; DENSE_BYTES]].map(|body| {
        let digest = Digest::of(&body);
        fs::write(root.0.join("objects").join(digest.to_hex()), body).unwrap();
        digest
    });
    let lesson = Digest::of(b"R5 synthetic");
    let certificate = Digest::of(b"R5 marker, no mastery claim");
    let absent = Digest::of(b"not provisioned");
    let mut manifest = String::from("SML_TUTOR_MANIFEST_V1\nversion 1\nparent none\n");
    let slots = (0..UNITS)
        .map(|unit| {
            let key = Digest::of(&unit.to_le_bytes());
            let object = match unit {
                0 => identity,
                HIGH => zero,
                _ => absent,
            };
            writeln!(
                manifest,
                "entry {} {} {} {}",
                key.to_hex(),
                lesson.to_hex(),
                certificate.to_hex(),
                object.to_hex()
            )
            .unwrap();
            Slot {
                unit,
                entry: EntryRecord {
                    key,
                    object,
                    lesson,
                    certificate,
                },
            }
        })
        .collect();
    let digest = Digest::of(manifest.as_bytes());
    fs::write(root.0.join("manifests").join(digest.to_hex()), manifest).unwrap();
    fs::write(
        root.0.join("HEAD"),
        format!("SML_TUTOR_HEAD_V1\n1 {}\n", digest.to_hex()),
    )
    .unwrap();
    (root, digest, slots)
}

#[test]
fn r5_observe_can_veto_and_replay() {
    let (root, manifest, slots) = constants();
    let pin = catalog_identity(1, manifest, &slots);
    let pass = || {
        let store = PinnedKnowledge::open(&root.0, 1, Some(manifest)).unwrap();
        let pop = Population::open(&store, slots.clone(), pin, limits()).unwrap();
        let mut split = input(1);
        split.routing = SemanticBitField::from_set_indices(&(0..128).collect::<Vec<_>>()).unwrap();
        let dual = model(true);
        let mut off = dual.clone();
        off.rewrite(&split, 1).unwrap();
        let mut selected = off.cycles()[0].selected.clone();
        selected.sort_by_key(|page| page.0);
        assert_eq!(selected, [PageId(0), PageId(HIGH)]);
        assert!(off.cycles()[0].post_expert.value.count_ones() > 0);
        for mode in [Mode::Observe, Mode::Apply] {
            let mut attached = G25Loop::new(dual.clone(), &pop, mode).unwrap();
            assert!(matches!(
                attached.rewrite(&split, 1),
                Err(CycleError::Disagreement)
            ));
            assert_eq!(attached.model().memory(), dual.memory());
            assert_eq!(attached.model(), &dual);
            assert!(attached.last().is_none());
        }

        let mut receipts = Vec::new();
        let mut xors = 0;
        for (row, unit) in [(0, 0), (1, HIGH)] {
            let state = input(row);
            let one = model(false);
            let mut baseline = one.clone();
            let original = baseline.rewrite(&state, 1).unwrap();
            let before = &baseline.cycles()[0].post_expert.value;
            let w = before.count_ones() as usize;
            assert!(w > 1);
            let expected = if unit == 0 {
                before.clone()
            } else {
                SemanticBitField::zeroed().unwrap()
            };
            let mut bytes = [0u8; 32];
            for (dst, word) in bytes.chunks_exact_mut(8).zip(expected.words()) {
                dst.copy_from_slice(&word.to_le_bytes());
            }
            for mode in [Mode::Observe, Mode::Apply] {
                let mut live = G25Loop::new(one.clone(), &pop, mode).unwrap();
                let result = live.rewrite(&state, 1).unwrap();
                let cycle = &live.model().cycles()[0];
                assert_eq!(cycle.selected, [PageId(unit)]);
                assert!(cycle.memory.read_macs_delta > 0);
                if mode == Mode::Observe {
                    assert_eq!(result, original);
                    assert_eq!(live.model(), &baseline);
                } else {
                    assert_eq!(cycle.post_expert.value, expected);
                }
                let receipt = live.last().unwrap();
                assert_eq!(receipt.catalog, pin);
                assert_eq!(receipt.outputs.len(), 1);
                let out = &receipt.outputs[0];
                assert_eq!(
                    (out.unit, out.checkpoint, out.value),
                    (unit, slots[unit as usize].entry.object, bytes)
                );
                assert_eq!(receipt.vector_xors, 1 + w + w * (w - 1) / 2);
                xors += receipt.vector_xors;
                receipts.push((receipt.clone(), cycle.clone()));
            }
        }
        let units: Vec<_> = receipts.iter().map(|(r, _)| r.outputs[0].unit).collect();
        assert_eq!(units, [0, 0, HIGH, HIGH]);
        println!("R5 dual off=ok observe=disagreement apply=disagreement mono_committed_units={units:?} committed_vector_xors={xors}");
        receipts
    };
    let initial = pass();
    let reloaded = pass();
    assert_eq!(initial, reloaded);
    println!("R5 replay_equal={} synthetic_only=true", initial.len());
}
