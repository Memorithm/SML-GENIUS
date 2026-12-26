//! TRAIN-only skill estimates and a signed relation model. No evaluation
//! labels, inference cache, store writer or promotion capabilities.
use crate::posit::nli::progressive::{
    relations::syntax::{Evidence, DIM},
    term, Bank, Features,
};
use crate::tutor::hash::Canonical;
type Result<T> = std::result::Result<T, &'static str>;
pub use crate::posit::nli::progressive::relations::policy::Policy;
use crate::posit::nli::progressive::relations::policy::{COUNT, SCALE};
impl crate::posit::nli::Inference {
    pub fn relation_tutor<'a>(&self, bank: &'a Bank) -> Result<Coach<'a>> {
        if !self.has_anchors() {
            return Err("missing anchors");
        }
        Coach::new(bank)
    }
}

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
        Ok(Policy::encode_fit(
            self.bank.generation(),
            self.source.finish(),
            skill,
            weights,
        ))
    }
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
