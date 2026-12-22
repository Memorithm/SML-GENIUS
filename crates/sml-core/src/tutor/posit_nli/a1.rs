//! A1 experiments only. The optional readout has no access to a model writer.
//! Learn from the actual frozen Full decision and the same text at fit and test.
use crate::posit::nli::{
    progressive::{
        relations::syntax::{evidence, DIM},
        Arm, Bank, Decision,
    },
    Encoding, Inference,
};
use crate::tutor::hash::Digest;

type Result<T> = std::result::Result<T, &'static str>;
const MAGIC: &[u8; 8] = b"SMLA1v01";
const SIZE: usize = DIM + 3 + 6 + 25000;
const COUNT: usize = 50000;
const LIMIT: i32 = 16384;

pub struct A1 {
    generation: Digest,
    source: Digest,
    weights: Vec<[i16; 3]>,
}
struct Lesson {
    indices: Vec<u32>,
    label: usize,
}
pub struct Teacher<'a> {
    model: &'a Inference,
    bank: &'a Bank,
    lessons: Vec<Lesson>,
    counts: [usize; 2],
}

fn encode(p: &str, h: &str, prior: &Decision) -> Result<Vec<u32>> {
    let mut x = evidence(p, h, &Encoding::from_text(p, h)?).features;
    if prior.page > 1
        || prior.class > 2
        || prior.units.len() > 4
        || prior.units.iter().any(|id| id.0 >= 25000)
    {
        return Err("invalid POSIT receipt");
    }
    let label = u32::from(prior.class);
    x.push(DIM as u32 + label);
    x.push(DIM as u32 + 3 + 3 * prior.page + label);
    x.extend(prior.units.iter().map(|id| DIM as u32 + 9 + id.0));
    if x.len() > 128 || x.iter().any(|&i| i as usize >= SIZE) {
        return Err("feature bounds");
    }
    Ok(x)
}
impl Inference {
    pub fn a1_tutor<'a>(&'a self, bank: &'a Bank) -> Result<Teacher<'a>> {
        if bank.count() != 25000 {
            return Err("full frozen bank required");
        }
        Ok(Teacher {
            model: self,
            bank,
            lessons: Vec::new(),
            counts: [0; 2],
        })
    }
    /// None is exactly #1297. An explicit candidate uses the native decision,
    /// language page and selected experts, after the unmodified Delta-KV cycle.
    pub fn predict_a1(
        &self,
        p: &str,
        h: &str,
        bank: &Bank,
        candidate: Option<&A1>,
    ) -> Result<(Decision, u8)> {
        let d = self.predict_progressive(p, h, bank, 25000, Arm::Full)?;
        let class = match candidate {
            None => d.class,
            Some(head) if head.generation == bank.generation() => {
                head.class(&encode(p, h, &d)?, d.class)
            }
            _ => return Err("bank mismatch"),
        };
        Ok((d, class))
    }
}
impl Teacher<'_> {
    pub fn teach(&mut self, language: usize, p: &str, h: &str, label: usize) -> Result<()> {
        if language > 1 || label > 2 || p.trim().is_empty() || self.counts[language] >= COUNT {
            return Err("A1 row");
        }
        let d = self
            .model
            .predict_progressive(p, h, self.bank, 25000, Arm::Full)?;
        self.lessons.push(Lesson {
            indices: encode(p, h, &d)?,
            label,
        });
        self.counts[language] += 1;
        Ok(())
    }
    pub fn freeze(self, source: Digest) -> Result<A1> {
        if self.counts != [COUNT; 2] || source == Digest::ZERO {
            return Err("incomplete A1");
        }
        Ok(A1 {
            generation: self.bank.generation(),
            source,
            weights: fit(&self.lessons),
        })
    }
}

// Normalized least mean squares. One example contributes once per epoch.
// Fixed order and step schedule, no test-driven threshold or early stop.
fn fit(rows: &[Lesson]) -> Vec<[i16; 3]> {
    let mut weights = vec![[0i32; 3]; SIZE];
    let mut sum = vec![[0i32; 3]; SIZE];
    for rate in [4, 6, 8, 12] {
        for row in rows {
            let mut err = [-LIMIT / 2; 3];
            err[row.label] = LIMIT;
            for &idx in &row.indices {
                for (e, v) in err.iter_mut().zip(weights[idx as usize]) {
                    *e -= v;
                }
            }
            let delta = err.map(|v| v / (rate * row.indices.len() as i32));
            for &idx in &row.indices {
                for (w, d) in weights[idx as usize].iter_mut().zip(delta) {
                    *w = (*w + d).clamp(-LIMIT, LIMIT);
                }
            }
        }
        for (acc, w) in sum.iter_mut().zip(&weights) {
            for (s, x) in acc.iter_mut().zip(w) {
                *s += x;
            }
        }
    }
    sum.into_iter().map(|w| w.map(|a| (a / 4) as i16)).collect()
}
impl A1 {
    fn class(&self, x: &[u32], base: u8) -> u8 {
        let mut scores = [0i32; 3];
        for &idx in x {
            for (s, v) in scores.iter_mut().zip(self.weights[idx as usize]) {
                *s += i32::from(v);
            }
        }
        let mut k = base as usize;
        for i in 0..3 {
            if scores[i] > scores[k] {
                k = i
            }
        }
        k as u8
    }
    pub fn active(&self) -> usize {
        self.weights.iter().filter(|w| **w != [0; 3]).count()
    }
    pub fn checkpoint(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.generation.0);
        out.extend(self.source.0);
        for row in &self.weights {
            for w in row {
                out.extend(w.to_le_bytes());
            }
        }
        out
    }
    pub fn restore(bank: &Bank, source: Digest, bytes: &[u8], pin: Digest) -> Result<Self> {
        Self::decode(bank.generation(), source, bytes, pin)
    }
    fn decode(generation: Digest, source: Digest, b: &[u8], pin: Digest) -> Result<Self> {
        if b.len() != 72 + SIZE * 6
            || Digest::of(b) != pin
            || &b[..8] != MAGIC
            || b[8..40] != generation.0
            || b[40..72] != source.0
        {
            return Err("A1 checkpoint identity");
        }
        let weights = b[72..]
            .chunks_exact(6)
            .map(|a| std::array::from_fn(|i| i16::from_le_bytes([a[2 * i], a[2 * i + 1]])))
            .collect::<Vec<[i16; 3]>>();
        if weights
            .iter()
            .flatten()
            .any(|&w| i32::from(w).abs() > LIMIT)
        {
            return Err("A1 coefficient");
        }
        let head = Self {
            generation,
            source,
            weights,
        };
        if head.active() == 0 {
            return Err("empty A1");
        }
        Ok(head)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lessons_survive_reload_and_reject_wrong_sources() {
        let rows: Vec<_> = (0..3)
            .map(|label| Lesson {
                indices: vec![label as u32],
                label,
            })
            .collect();
        let g = Digest::of(b"bank");
        let s = Digest::of(b"curriculum");
        let head = A1 {
            generation: g,
            source: s,
            weights: fit(&rows),
        };
        let mut raw = head.checkpoint();
        let pin = Digest::of(&raw);
        let back = A1::decode(g, s, &raw, pin).unwrap();
        for i in 0..3 {
            assert_eq!(back.class(&[i], (i as u8 + 1) % 3), i as u8);
        }
        assert_eq!(back.class(&[14], 2), 2);
        assert!(A1::decode(s, g, &raw, pin).is_err());
        raw[90] ^= 1;
        assert!(A1::decode(g, s, &raw, pin).is_err());
    }
    #[test]
    fn full_class_changes_the_training_vector() {
        let mut d = Decision {
            class: 0,
            page: 1,
            units: vec![],
        };
        let a = encode("Luc hésite.", "Luc accepte.", &d).unwrap();
        d.class = 1;
        assert_ne!(a, encode("Luc hésite.", "Luc accepte.", &d).unwrap());
    }
}
