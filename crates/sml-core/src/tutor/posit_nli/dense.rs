//! Optional acquisition of two experimental NLI missions from text annotations.
//! A histogram teacher and a separate sparse recount share the encoder and
//! source labels. Their agreement tests compilation, never truth of an
//! annotation, linguistic mastery or independence from the training corpus.
use super::{Encoding, Trainer, DENSE_BYTES, TRIAL_BYTES};
use crate::posit::{active_bits, nli::OFFSETS, Vector};
use crate::tutor::{
    g25::{
        acquisition::{acquire, CandidateSet, Receipt},
        LessonBinding,
    },
    hash::{Canonical, Digest},
    teacher::{Oracle, Proposal, Verdict},
};
use std::collections::BTreeMap;

const WIDTHS: [usize; 5] = [16, 16, 16, 8, 8];
const CAPACITY: [usize; 5] = [256, 32, 256, 128, 64];
struct Histogram {
    lanes: [Vec<[u32; 3]>; 5],
}
impl Default for Histogram {
    fn default() -> Self {
        Self {
            lanes: CAPACITY.map(|n| vec![[0; 3]; n]),
        }
    }
}
impl Histogram {
    fn observe(&mut self, e: &Encoding, label: usize) {
        for (j, (x, y)) in e.pairs().into_iter().enumerate() {
            let at = (x - OFFSETS[2 * j]) * WIDTHS[j] + y - OFFSETS[2 * j + 1];
            self.lanes[j][at][label] += 1;
        }
    }

    /// Answer a basis query using empirical smoothed class frequencies.
    /// No coefficient table, page identifier or evaluation answer as input.
    fn vote(&self, x: Vector) -> Vector {
        let on = |i: usize| x[i / 8] & (1 << (i % 8)) != 0;
        let mut output = [0; 32];
        for (lane, &width) in WIDTHS.iter().enumerate() {
            let left = OFFSETS[2 * lane];
            let right = OFFSETS[2 * lane + 1];
            let Some(i) = (left..right).find(|&k| on(k)) else {
                continue;
            };
            let Some(j) = (right..right + width).find(|&k| on(k)) else {
                continue;
            };
            let bucket = self.lanes[lane][(i - left) * width + j - right];
            if bucket == [0; 3] {
                continue;
            }
            let n = bucket.map(|v| u64::from(v) + 4);
            let sum = n.iter().sum::<u64>();
            let scale = match lane {
                0 | 1 => 255,
                2 | 3 => 128,
                _ => 192,
            };
            for (c, v) in n.into_iter().enumerate() {
                output[3 * lane + c] = (v * scale / sum) as u8;
            }
        }
        output
    }
}

struct Recount<'a>(&'a BTreeMap<(usize, usize), [u64; 3]>);
impl Oracle for Recount<'_> {
    fn name(&self) -> &str {
        "sml-nli-sparse-recount-v1"
    }
    fn verify(&self, p: &Proposal) -> Verdict {
        let Ok(input) = Vector::try_from(p.payload.as_slice()) else {
            return Verdict::Reject("width".into());
        };
        let mut bits = [0; 256];
        let count = active_bits(&input, &mut bits);
        if count > 2 {
            return Verdict::Reject("off basis".into());
        }
        let mut expected = [0; 32];
        if count == 2 {
            let key = (bits[0] as usize, bits[1] as usize);
            if let Some(bucket) = self.0.get(&key) {
                let (offset, weight) = match key.0 {
                    120..=135 => (0, 255),
                    152..=153 => (3, 255),
                    170..=185 => (6, 128),
                    202..=217 => (9, 128),
                    226..=233 => (12, 192),
                    _ => return Verdict::Reject("lane".into()),
                };
                for i in 0..3 {
                    expected[offset + i] =
                        ((bucket[i] + 4) * weight / (bucket.iter().sum::<u64>() + 12)) as u8;
                }
            }
        }
        if p.claimed_answer == expected {
            Verdict::Accept
        } else {
            Verdict::Reject("vote".into())
        }
    }
}

/// Caller records the identities of the two frozen TRAIN files. We bind each
/// lesson to the actual supervised text stream as well, including its order.
pub struct DenseTraining {
    verifier: Trainer,
    teacher: [Histogram; 2],
    streams: [Canonical; 2],
}

impl Trainer {
    /// Enable before the first lesson only. A warm session retains its
    /// frozen reference. Its original weights remain immutable.
    pub fn with_g25(self) -> Result<DenseTraining, &'static str> {
        if self.totals != [[0; 3]; 2] {
            return Err("already taught");
        }
        Ok(DenseTraining {
            verifier: self,
            teacher: std::array::from_fn(|_| Histogram::default()),
            streams: std::array::from_fn(|_| Canonical::new("SML_NLI_ANNOTATIONS_V1")),
        })
    }
}

pub struct Trial {
    pub bytes: Vec<u8>,
    pub receipts: Vec<Receipt>,
    pub revision: Digest,
}
impl DenseTraining {
    pub fn teach(
        &mut self,
        lang: usize,
        p: &str,
        h: &str,
        label: usize,
    ) -> Result<(), &'static str> {
        let e = Encoding::from_text(p, h)?;
        self.verifier.teach(lang, p, h, label)?;
        self.teacher[lang].observe(&e, label);
        self.streams[lang].str(p).str(h).u64(label as u64);
        Ok(())
    }

    /// Two experimental page assignments only. Requires nonempty, different
    /// input identities and binds the plan to both streams. No G25 store write.
    pub fn freeze(
        self,
        sources: [Digest; 2],
        mut stop: impl FnMut() -> bool,
    ) -> Result<Trial, &'static str> {
        if sources.contains(&Digest::ZERO) || sources[0] == sources[1] {
            return Err("source identity");
        }
        let streams = self.streams.map(Canonical::finish);
        if streams[0] == streams[1] {
            return Err("same lesson twice");
        }
        let mut bytes = self.verifier.reference_bytes()?;
        let mut plan = Canonical::new("SML_NLI_G25_PILOT_V1");
        plan.bytes(&bytes);
        let mut lessons = [Digest::ZERO; 2];
        for i in 0..2 {
            let mut lesson = Canonical::new("SML_NLI_CLASS_VOTES_V1");
            lesson
                .str(["en", "fr"][i])
                .digest(&sources[i])
                .digest(&streams[i]);
            lessons[i] = lesson.finish();
            plan.digest(&lessons[i]);
        }
        let revision = plan.finish();
        let mut receipts = Vec::new();
        let mut set = CandidateSet::default();
        for (id, lesson) in lessons.into_iter().enumerate() {
            let binding = LessonBinding::new(lesson, id as u32, revision).map_err(|_| "binding")?;
            let a = acquire(
                binding,
                "sml-nli-histogram-v1",
                |x| Ok(self.teacher[id].vote(x)),
                &Recount(&self.verifier.cells[id]),
                2 * DENSE_BYTES,
                &mut stop,
            )
            .map_err(|_| "dense acquisition refused")?;
            set.record(&a)
                .map_err(|_| "duplicate or damaged candidate")?;
            bytes.extend_from_slice(&a.body);
            receipts.push(a.receipt);
        }
        if bytes.len() != TRIAL_BYTES || set.count() != 2 || stop() {
            return Err("incomplete trial");
        }
        Ok(Trial {
            bytes,
            receipts,
            revision,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit::{coupled::Mode, nli::Inference};
    use crate::tutor::posit_nli::{restore, BASE_BYTES};
    #[test]
    fn bilingual_votes_relearn_identical_weights_and_model_decisions() {
        let mut direct = Inference::initial_training();
        let mut dense = Inference::initial_training().with_g25().unwrap();
        assert!(dense.teach(2, "A", "B", 0).is_err());
        for i in 0..3 {
            for (lang, p, h) in [
                (
                    0,
                    "the motor is on",
                    [
                        "the motor is on",
                        "the motor is blue",
                        "the motor is not on",
                    ][i],
                ),
                (
                    1,
                    "la porte est fermée",
                    [
                        "la porte est fermée",
                        "la porte est bleue",
                        "la porte est ouverte",
                    ][i],
                ),
            ] {
                direct.teach(lang, p, h, i).unwrap();
                dense.teach(lang, p, h, i).unwrap();
            }
        }
        let expected = direct.freeze().unwrap();
        let trial = dense
            .freeze([Digest::of(b"EN"), Digest::of(b"FR")], || false)
            .unwrap();
        assert_eq!(trial.bytes, expected);
        assert_eq!(trial.receipts.len(), 2);
        for (i, r) in trial.receipts.iter().enumerate() {
            assert_eq!(r.unit(), i as u32);
            assert_eq!(
                r.object(),
                Digest::of(
                    &trial.bytes[BASE_BYTES + i * DENSE_BYTES..BASE_BYTES + (i + 1) * DENSE_BYTES]
                )
            );
        }
        let pin = Digest::of(&expected);
        let a = restore(&expected, pin).unwrap();
        let b = restore(&trial.bytes, pin).unwrap();
        for mode in [None, Some(Mode::Observe), Some(Mode::Apply)] {
            let p = "the lamp is on";
            let h = "the lamp is not on";
            assert_eq!(
                a.predict(p, h, mode).unwrap(),
                b.predict(p, h, mode).unwrap()
            );
        }
    }
    #[test]
    fn late_start_shared_sources_and_duplicate_streams_are_refused() {
        let mut t = Trainer::default();
        t.teach(0, "the pump", "the pump", 0).unwrap();
        assert!(t.with_g25().is_err());
        let d = Digest::of(b"source");
        assert!(Trainer::default()
            .with_g25()
            .unwrap()
            .freeze([d, d], || false)
            .is_err());
        assert!(Trainer::default()
            .with_g25()
            .unwrap()
            .freeze([d, Digest::of(b"other")], || false)
            .is_err());
    }
}
