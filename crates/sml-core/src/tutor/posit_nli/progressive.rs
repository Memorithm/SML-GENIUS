//! TRAIN-only curriculum. One context, one lesson, one complete G25 acquisition.
//! The recount checks the supervised statistic, not semantic mastery.
use crate::{
    posit::{
        active_bits,
        nli::{
            progressive::{describe, term, Features, Sparse},
            Encoding, Inference,
        },
        Vector, DENSE_BYTES,
    },
    tutor::{
        g25::{acquisition::acquire, Error, LessonBinding, UNITS},
        hash::{Canonical, Digest},
        teacher::{Oracle, Proposal, Verdict},
    },
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
type Result<T> = std::result::Result<T, &'static str>;
pub const STAGES: [usize; 5] = [64, 512, 4096, 12500, UNITS as usize];
const MIN_SUPPORT: usize = 24;

#[derive(Clone, Copy)]
struct Row {
    features: Features,
    label: usize,
}

#[derive(Default)]
pub struct Builder {
    rows: [Vec<Row>; 2],
    contexts: [HashMap<String, Vec<u32>>; 2],
    stream: [Canonical; 2],
}
impl Inference {
    pub fn progressive_tutor(&self) -> Builder {
        Builder {
            stream: std::array::from_fn(|_| Canonical::new("SML_G25_CONTEXT_TEXT_V1")),
            ..Builder::default()
        }
    }
}
struct Lesson {
    key: String,
    identity: Digest,
    indices: Vec<u32>,
}
pub struct Curriculum {
    rows: [Vec<Row>; 2],
    lessons: Vec<Lesson>,
    pub revision: Digest,
}
fn render(bucket: [u32; 3]) -> [u8; 4] {
    let n: u32 = bucket.iter().sum();
    let mut vote = [0; 4];
    if n != 0 {
        for c in 0..3 {
            vote[c] = (255 * (bucket[c] + 1) / (n + 3)) as u8;
        }
        vote[3] = n.min(255) as u8;
    }
    vote
}
fn recount(rows: &[Row], indices: &[u32]) -> BTreeMap<u16, [u32; 3]> {
    let mut m = BTreeMap::new();
    for &i in indices {
        let r = rows[i as usize];
        for (lane, [a, b]) in r.features.into_iter().enumerate() {
            let index = ((lane as u16) << 8) | (u16::from(a) << 4) | u16::from(b);
            m.entry(index).or_insert([0; 3])[r.label] += 1;
        }
    }
    m
}
impl Builder {
    pub fn teach(&mut self, language: usize, p: &str, h: &str, label: usize) -> Result<()> {
        if language > 1 || label > 2 || p.trim().is_empty() || self.rows[language].len() >= 100_000
        {
            return Err("training bounds");
        }
        let (features, keys) = describe(p, h, &Encoding::from_text(p, h)?);
        let id = self.rows[language].len() as u32;
        self.stream[language].str(p).str(h).u64(label as u64);
        self.rows[language].push(Row { features, label });
        for key in keys {
            self.contexts[language].entry(key).or_default().push(id);
        }
        Ok(())
    }

    /// Interleave languages by descending support, breaking ties on the key.
    /// No held-out scores, predicted accuracy or page IDs in the fitted votes.
    pub fn freeze(self) -> Result<Curriculum> {
        let sources = self.stream.map(Canonical::finish);
        if sources[0] == sources[1] {
            return Err("duplicate language streams");
        }
        let mut plan = Canonical::new("SML_G25_LEXICAL_QUADRATICS_V1");
        plan.digest(&sources[0]).digest(&sources[1]);
        let mut selected: [Vec<Lesson>; 2] = [Vec::new(), Vec::new()];
        let mut signatures = BTreeSet::new();
        for (language, map) in self.contexts.into_iter().enumerate() {
            let rows = &self.rows[language];
            let mut candidates = map
                .into_iter()
                .filter(|(_, indices)| indices.len() >= MIN_SUPPORT)
                .collect::<Vec<_>>();
            candidates
                .sort_unstable_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
            let mut seen = BTreeSet::new();
            for (key, indices) in candidates {
                let first = rows[indices[0] as usize].label;
                if indices.iter().all(|i| rows[*i as usize].label == first) {
                    continue;
                }
                let mut sample = Canonical::new("SML_G25_CONTEXT_INDEX_V1");
                for &i in &indices {
                    sample.u64(i as u64);
                }
                let sample = sample.finish();
                if !seen.insert(sample) {
                    continue;
                }
                // Remove aliases before assigning IDs, then check actual
                // learned dense digests again when accepting a stage.
                let mut content = Canonical::new("SML_G25_CONTEXT_SUPPORT_V1");
                for (k, v) in recount(rows, &indices) {
                    content.u64(k as u64).bytes(&render(v));
                }
                if !signatures.insert(content.finish()) {
                    continue;
                }
                let mut lesson = Canonical::new("SML_G25_CONTEXT_LESSON_V1");
                lesson.digest(&sources[language]).str(&key).digest(&sample);
                selected[language].push(Lesson {
                    key,
                    identity: lesson.finish(),
                    indices,
                });
                if selected[language].len() == UNITS as usize / 2 {
                    break;
                }
            }
            if selected[language].len() != UNITS as usize / 2 {
                return Err("insufficient distinct TRAIN missions");
            }
        }
        let [en, fr] = selected;
        let lessons: Vec<_> = en.into_iter().zip(fr).flat_map(|(a, b)| [a, b]).collect();
        for l in &lessons {
            plan.digest(&l.identity);
        }
        Ok(Curriculum {
            lessons,
            revision: plan.finish(),
            rows: self.rows,
        })
    }
}

// One independently accumulated sparse histogram per mission, addressed
// directly by the two active coordinates of the canonical input.
struct Verifier(BTreeMap<u16, [u32; 3]>);
impl Oracle for Verifier {
    fn name(&self) -> &str {
        "sml-context-sparse-recount-v1"
    }
    fn verify(&self, p: &Proposal) -> Verdict {
        let Ok(x) = Vector::try_from(p.payload.as_slice()) else {
            return Verdict::Reject("width".into());
        };
        let mut bits = [0; 256];
        let n = active_bits(&x, &mut bits);
        if n > 2 {
            return Verdict::Reject("not canonical".into());
        }
        let mut result = [0u8; 32];
        let (i, j) = (bits[0] as usize, bits[1] as usize);
        if n == 2 && i / 32 == j / 32 && i % 32 < 16 && j % 32 >= 16 {
            let lane = i / 32;
            let index = (lane * 256 + i % 16 * 16 + j % 16) as u16;
            if let Some(counts) = self.0.get(&index) {
                let total = counts.iter().map(|n| u64::from(*n)).sum::<u64>();
                for c in 0..3 {
                    result[lane * 4 + c] = ((u64::from(counts[c]) + 1) * 255 / (total + 3)) as u8;
                }
                result[lane * 4 + 3] = total.min(255) as u8;
            }
        }
        if p.claimed_answer == result {
            Verdict::Accept
        } else {
            Verdict::Reject("histogram".into())
        }
    }
}
fn train_one(rows: &[Row], unit: usize, lesson: &Lesson, revision: Digest) -> Result<Vec<u8>> {
    let mut counts = [[0u32; 3]; 2048];
    for &i in &lesson.indices {
        let r = rows[i as usize];
        for k in 0..8 {
            counts[term(&r.features, k) as usize][r.label] += 1;
        }
    }
    let verifier = Verifier(recount(rows, &lesson.indices));
    let label = |x: Vector| {
        let mut answer = [0u8; 32];
        for lane in 0..8 {
            let offset = lane * 4;
            let mask = u32::from_le_bytes(x[offset..offset + 4].try_into().unwrap());
            if mask & 65535 != 0 && mask >> 16 != 0 {
                let a = mask.trailing_zeros() as usize;
                let b = (mask >> 16).trailing_zeros() as usize;
                answer[offset..offset + 4]
                    .copy_from_slice(&render(counts[256 * lane + 16 * a + b]));
            }
        }
        Ok::<Vector, Error>(answer)
    };
    let binding =
        LessonBinding::new(lesson.identity, unit as u32, revision).map_err(|_| "lesson")?;
    let candidate = acquire(
        binding,
        "sml-context-annotated-v1",
        label,
        &verifier,
        2 * DENSE_BYTES,
        || false,
    )
    .map_err(|_| "G25 acquisition")?;
    let sparse = Sparse::from_dense(&candidate.body)?;
    let mut out = Vec::new();
    out.extend((unit as u32).to_le_bytes());
    out.extend((lesson.indices.len() as u32).to_le_bytes());
    out.extend(lesson.identity.0);
    out.extend(candidate.receipt.object().0);
    out.extend(candidate.receipt.evidence().0);
    out.extend((lesson.key.len() as u16).to_le_bytes());
    out.extend(lesson.key.as_bytes());
    out.extend((sparse.0.len() as u16).to_le_bytes());
    for (k, v) in sparse.0 {
        out.extend(k.to_le_bytes());
        out.extend(v);
    }
    Ok(out)
}

impl Curriculum {
    pub fn minimum_support(&self) -> usize {
        self.lessons
            .iter()
            .map(|l| l.indices.len())
            .min()
            .unwrap_or(0)
    }
    /// Only complete steps of the frozen ladder. Prior packs are bound
    /// into the next header, and the loader checks the entire chain.
    pub fn stage(
        &self,
        start: usize,
        end: usize,
        previous: Digest,
        workers: usize,
    ) -> Result<Vec<u8>> {
        let target = STAGES.iter().position(|&s| s == end).ok_or("stage")?;
        if start != if target == 0 { 0 } else { STAGES[target - 1] }
            || (start == 0) != (previous == Digest::ZERO)
            || !(1..=8).contains(&workers)
        {
            return Err("stage order or worker bound");
        }
        let mut data = b"SMLCTX01".to_vec();
        data.extend(self.revision.0);
        data.extend(previous.0);
        data.extend((start as u32).to_le_bytes());
        data.extend((end as u32).to_le_bytes());
        let mut entries = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for i in 0..workers {
                handles.push(scope.spawn(move || {
                    let mut group = Vec::new();
                    for unit in (start + i..end).step_by(workers) {
                        let record = train_one(
                            &self.rows[unit % 2],
                            unit,
                            &self.lessons[unit],
                            self.revision,
                        )?;
                        group.push((unit, record));
                    }
                    Ok::<_, &'static str>(group)
                }));
            }
            let mut all = Vec::new();
            for thread in handles {
                all.extend(thread.join().map_err(|_| "worker")??);
            }
            Ok::<_, &'static str>(all)
        })?;
        entries.sort_unstable_by_key(|r| r.0);
        for (_, v) in entries {
            data.extend(v);
        }
        Ok(data)
    }
}

/// Paired union of successes across prior stages. A gain on another item can
/// never compensate for a lost one. This examiner has no inference interface.
pub struct Retention<'a> {
    gold: &'a [u8],
    protected: Vec<bool>,
}
impl<'a> Retention<'a> {
    pub fn new(gold: &'a [u8]) -> Result<Self> {
        if gold.is_empty() || gold.iter().any(|&v| v > 2) {
            return Err("invalid reference");
        }
        Ok(Self {
            gold,
            protected: vec![false; gold.len()],
        })
    }
    fn check(&self, y: &[u8]) -> Result<()> {
        if y.len() != self.gold.len() || y.iter().any(|&v| v > 2) {
            return Err("incompatible predictions");
        }
        Ok(())
    }
    pub fn protect(&mut self, answers: &[u8]) -> Result<()> {
        self.check(answers)?;
        for ((item, y), a) in self.protected.iter_mut().zip(self.gold).zip(answers) {
            *item |= y == a;
        }
        Ok(())
    }
    pub fn protected(&self) -> usize {
        self.protected.iter().filter(|v| **v).count()
    }
    pub fn violations(&self, trial: &[u8]) -> Result<usize> {
        self.check(trial)?;
        let n = self.protected();
        if n == 0 {
            return Err("no retained evidence");
        }
        Ok(self
            .protected
            .iter()
            .zip(self.gold)
            .zip(trial)
            .filter(|((p, y), a)| **p && y != a)
            .count())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn earlier_success_survives_an_intermediate_regression_in_the_ledger() {
        let mut history = Retention::new(&[2, 1, 1]).unwrap();
        assert!(history.violations(&[2, 1, 1]).is_err());
        history.protect(&[2, 0, 0]).unwrap();
        history.protect(&[0, 1, 0]).unwrap();
        assert!(history.protect(&[0, 0, 3]).is_err());
        assert_eq!(history.protected(), 2);
        assert_eq!(history.violations(&[0, 1, 1]), Ok(1));
        assert_eq!(history.violations(&[2, 1, 0]), Ok(0));
        assert!(history.violations(&[2]).is_err());
    }
    #[test]
    fn rejected_corpora_and_skipped_stages() {
        let mut b = Builder::default();
        assert!(b.teach(0, "test", "", 1).is_err());
        assert!(b.teach(0, "A", "B", 3).is_err());
        assert!(b.teach(2, "A", "B", 0).is_err());
        b.teach(0, "A", "B", 1).unwrap();
        assert!(b.freeze().is_err());
        let plan = Curriculum {
            rows: Default::default(),
            lessons: vec![],
            revision: Digest::of(b"plan"),
        };
        assert!(plan.stage(0, 512, Digest::ZERO, 1).is_err());
        assert!(plan.stage(0, 64, Digest::ZERO, 9).is_err());
        assert!(plan.stage(64, 512, Digest::ZERO, 1).is_err());
    }
    #[test]
    fn one_mission_is_actually_acquired_from_annotations() {
        let x = [[4, 7]; 8];
        let rows: Vec<_> = (0..35)
            .map(|i| Row {
                features: x,
                label: usize::from(i < 5),
            })
            .collect();
        let mission = Lesson {
            key: "h:valve".into(),
            identity: Digest::of(b"mission"),
            indices: (0..35).collect(),
        };
        let raw = train_one(&rows, 0, &mission, Digest::of(b"revision")).unwrap();
        let term_bytes = raw.len() - 8 * 6;
        for (i, pair) in raw[term_bytes..].chunks_exact(6).enumerate() {
            assert_eq!(u16::from_le_bytes([pair[0], pair[1]]), term(&x, i));
            assert_eq!(&pair[2..], &[208, 40, 6, 35]);
        }
    }
}
