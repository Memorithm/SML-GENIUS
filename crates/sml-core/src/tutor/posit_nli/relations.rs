//! TRAIN-only skill estimates and a signed relation model. No evaluation
//! labels, inference cache, store writer or promotion capabilities.
use crate::posit::nli::progressive::{
    relations::syntax::{Evidence, DIM},
    term, Bank, Features,
};
use crate::tutor::hash::{Canonical, Digest};
type Result<T> = std::result::Result<T, &'static str>;
const COUNT: usize = 25000;
const SCALE: i32 = 64;
const WIDTH: usize = 8 + 2 * 32 + COUNT * 8 + DIM * 6;

struct Lesson {
    x: Features,
    e: Evidence,
    gold: usize,
    general: i32,
}
pub struct Coach<'a> {
    bank: &'a Bank,
    rows: Vec<Lesson>,
    membership: Vec<Vec<u32>>,
    seen: [usize; 2],
    source: Canonical,
}
// Per term, keep four disjoint premise groups. Every assessment subtracts
// the entire fold before computing a probability, including repeated premises.
type Counts = [[u32; 3]; 4];
fn histogram(rows: &[Lesson], indices: &[u32]) -> Vec<Counts> {
    let mut hist = vec![[[0; 3]; 4]; 2048];
    for &i in indices {
        let row = &rows[i as usize];
        for lane in 0..8 {
            hist[term(&row.x, lane) as usize][row.e.fold][row.gold] += 1;
        }
    }
    hist
}
fn distribution(hist: &[Counts], row: &Lesson) -> [i32; 3] {
    let mut total = [0; 3];
    for lane in 0..8 {
        let mut counts = [1u32; 3];
        for (group, buckets) in hist[term(&row.x, lane) as usize].iter().enumerate() {
            if group != row.e.fold {
                for (dest, n) in counts.iter_mut().zip(buckets) {
                    *dest += n;
                }
            }
        }
        let n = counts.iter().sum::<u32>();
        for (dest, v) in total.iter_mut().zip(counts) {
            *dest += (v * 256 / n) as i32;
        }
    }
    total.map(|v| v / 8)
}
fn loss(hist: &[Counts], row: &Lesson) -> i32 {
    distribution(hist, row)
        .into_iter()
        .enumerate()
        .map(|(i, v)| (v - 256 * i32::from(i == row.gold)).pow(2))
        .sum::<i32>()
        / 256
}
fn train_skill(rows: &[Lesson], indices: &[u32]) -> [i16; 4] {
    let hist = histogram(rows, indices);
    let mut score = [0i32; 4];
    let mut count = [0i32; 4];
    for &i in indices {
        let row = &rows[i as usize];
        score[row.e.family] += row.general - loss(&hist, row);
        count[row.e.family] += 1;
    }
    let prior = score.iter().sum::<i32>() / (indices.len() as i32 + 64);
    std::array::from_fn(|i| ((score[i] + 32 * prior) / (count[i] + 32)) as i16)
}
// Fixed-point normalized least mean squares. Four complete passes over TRAIN,
// no validation-driven stopping. Averaging the four snapshots is deterministic.
fn train_relations(rows: &[Lesson]) -> Vec<[i16; 3]> {
    let mut w = vec![[0i32; 3]; DIM];
    let mut sums = vec![[0i32; 3]; DIM];
    for rate in [4, 6, 8, 12] {
        for row in rows {
            let input = &row.e.features;
            let mut delta: [i32; 3] = std::array::from_fn(|c| {
                if c == row.gold {
                    256 * SCALE
                } else {
                    -128 * SCALE
                }
            });
            for &k in input {
                for (d, x) in delta.iter_mut().zip(w[k as usize]) {
                    *d -= x;
                }
            }
            let update = delta.map(|v| v / (rate * input.len() as i32));
            for &k in input {
                for (v, d) in w[k as usize].iter_mut().zip(update) {
                    *v = (*v + d).clamp(-16384, 16384);
                }
            }
        }
        for (acc, weights) in sums.iter_mut().zip(&w) {
            for (s, x) in acc.iter_mut().zip(weights) {
                *s += x;
            }
        }
    }
    sums.into_iter()
        .map(|v| v.map(|n| (n / 4) as i16))
        .collect()
}

impl<'a> Coach<'a> {
    pub(crate) fn new(bank: &'a Bank) -> Result<Self> {
        if bank.count() != COUNT {
            return Err("complete bank required");
        }
        Ok(Self {
            bank,
            rows: Vec::new(),
            membership: vec![Vec::new(); COUNT],
            seen: [0; 2],
            source: Canonical::new("SML_REL_FOUR_FOLDS_V1"),
        })
    }
    pub fn teach(&mut self, language: usize, p: &str, h: &str, gold: usize) -> Result<()> {
        if language > 1
            || (language == 1 && self.seen[0] != 82896)
            || (language == 0 && self.seen[1] != 0)
            || gold > 2
            || self.seen[language] >= 82896
            || p.trim().is_empty()
        {
            return Err("invalid training row");
        }
        let id = self.rows.len() as u32;
        let (x, e) = self
            .bank
            .observe_contexts(language, p, h, |unit| self.membership[unit].push(id))?;
        self.source
            .u64(language as u64)
            .str(p)
            .str(h)
            .u64(gold as u64);
        self.rows.push(Lesson {
            x,
            e,
            gold,
            general: 0,
        });
        self.seen[language] += 1;
        Ok(())
    }
    pub fn freeze(mut self) -> Result<Vec<u8>> {
        if self.seen != [82896, 82896]
            || self
                .membership
                .iter()
                .enumerate()
                .any(|(i, v)| v.len() != self.bank.support(i))
        {
            return Err("unmatched curriculum");
        }
        for lang in 0..2 {
            // Derive language membership from the fit input order below.
            let start = lang * self.seen[0];
            let end = start + self.seen[lang];
            let indices = (start as u32..end as u32).collect::<Vec<_>>();
            let general = histogram(&self.rows, &indices);
            for row in &mut self.rows[start..end] {
                row.general = loss(&general, row);
            }
        }
        let skill = self
            .membership
            .iter()
            .map(|ids| train_skill(&self.rows, ids))
            .collect();
        let weights = train_relations(&self.rows);
        Ok(Policy {
            bank: self.bank.generation(),
            source: self.source.finish(),
            skill,
            weights,
        }
        .serialize())
    }
}
pub struct Policy {
    bank: Digest,
    source: Digest,
    skill: Vec<[i16; 4]>,
    weights: Vec<[i16; 3]>,
}
impl Policy {
    fn serialize(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(WIDTH);
        data.extend(b"SMLREL01");
        data.extend(self.bank.0);
        data.extend(self.source.0);
        for value in self
            .skill
            .iter()
            .flatten()
            .chain(self.weights.iter().flatten())
        {
            data.extend(value.to_le_bytes());
        }
        data
    }
    pub fn restore(bank: &Bank, data: &[u8], pin: Digest) -> Result<Self> {
        if data.len() != WIDTH
            || &data[..8] != b"SMLREL01"
            || bank.count() != COUNT
            || data[8..40] != bank.generation().0
            || data[40..72] == [0; 32]
            || pin == Digest::ZERO
            || Digest::of(data) != pin
        {
            return Err("unbound selection");
        }
        let mut fields = data[72..]
            .chunks_exact(2)
            .map(|v| i16::from_le_bytes([v[0], v[1]]));
        let skill = (0..COUNT)
            .map(|_| std::array::from_fn(|_| fields.next().unwrap()))
            .collect::<Vec<[i16; 4]>>();
        let weights = (0..DIM)
            .map(|_| std::array::from_fn(|_| fields.next().unwrap()))
            .collect::<Vec<[i16; 3]>>();
        if skill.iter().flatten().any(|v| v.unsigned_abs() > 512)
            || weights.iter().flatten().any(|v| v.unsigned_abs() > 16384)
        {
            return Err("unbounded scores");
        }
        Ok(Self {
            bank: bank.generation(),
            source: Digest(data[40..72].try_into().unwrap()),
            skill,
            weights,
        })
    }
    pub fn inventory(&self) -> (usize, usize) {
        (
            self.skill.iter().filter(|v| **v != [0; 4]).count(),
            self.weights.iter().filter(|v| **v != [0; 3]).count(),
        )
    }
    pub(crate) fn matches(&self, bank: &Bank) -> bool {
        self.bank == bank.generation() && bank.count() == COUNT
    }
    pub(crate) fn rank(&self, id: usize, family: usize, base: u32) -> u32 {
        (700000 + (base as i32 - 800000) / 4 + 6000 * i32::from(self.skill[id][family]))
            .clamp(100000, 1000000) as u32
    }
    pub(crate) fn scores(&self, features: &[u32]) -> [u16; 3] {
        let mut scores = [0; 3];
        for &k in features {
            for (dest, v) in scores.iter_mut().zip(self.weights[k as usize]) {
                *dest += i32::from(v);
            }
        }
        scores.map(|v| (384 + (v / SCALE).clamp(-384, 384)) as u16)
    }
}

#[cfg(test)]
pub(crate) fn fixture(bank: &Bank, id: usize) -> Vec<u8> {
    let mut skill = vec![[0; 4]; COUNT];
    skill[id] = [40; 4];
    Policy {
        bank: bank.generation(),
        source: Digest::of(b"test"),
        skill,
        weights: vec![[0; 3]; DIM],
    }
    .serialize()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(fold: usize, gold: usize) -> Lesson {
        Lesson {
            x: [[1, 2]; 8],
            e: Evidence {
                introduced: false,
                features: vec![10, 20],
                family: 1,
                fold,
                direct: None,
            },
            gold,
            general: 0,
        }
    }
    #[test]
    fn held_fold_never_votes_for_itself() {
        let mut rows = vec![row(2, 1), row(2, 2), row(1, 0), row(0, 0)];
        let scores = |r: &[Lesson]| distribution(&histogram(r, &[0, 1, 2, 3]), &r[0]);
        assert_eq!(scores(&rows), [153, 51, 51]);
        rows[0].gold = 2;
        rows[1].gold = 0;
        assert_eq!(scores(&rows), [153, 51, 51]);
        rows[3].gold = 1;
        assert_eq!(scores(&rows), [102, 102, 51]);
    }
    #[test]
    fn relation_votes_are_learned_and_signed() {
        let rows = (0..128).map(|i| row(i % 4, 2)).collect::<Vec<_>>();
        let w = train_relations(&rows);
        assert!(w[10][0] < 0 && w[10][1] < 0 && w[10][2] > 0);
        assert_eq!(w[10], w[20]);
        assert_eq!(w[11], [0; 3]);
    }
}
