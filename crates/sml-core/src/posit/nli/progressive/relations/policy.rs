//! Frozen relation coefficients and the native readout contract.
use super::{syntax::DIM, Bank, Digest, Result};
pub(crate) const COUNT: usize = crate::learning::UNITS as usize;
pub(crate) const SCALE: i32 = 64;
const WIDTH: usize = 8 + 2 * 32 + COUNT * 8 + DIM * 6;
pub struct Policy {
    bank: Digest,
    source: Digest,
    skill: Vec<[i16; 4]>,
    weights: Vec<[i16; 3]>,
}
impl Policy {
    pub(crate) fn encode_fit(
        bank: Digest,
        source: Digest,
        skill: Vec<[i16; 4]>,
        weights: Vec<[i16; 3]>,
    ) -> Vec<u8> {
        Self {
            bank,
            source,
            skill,
            weights,
        }
        .serialize()
    }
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
