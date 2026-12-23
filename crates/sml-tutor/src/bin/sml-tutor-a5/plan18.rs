//! Optional A18 operation classifier. Shared by the CPU trainer and reader.
pub const N: usize = 7;
pub const DIM: usize = 4096;
pub const SIZE: usize = 8 + N * DIM * 2;
pub const KIND: [u8; 8] = *b"SML18Q01";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Other,
    Unit,
    Sales,
    Remaining,
    Overtime,
    Duration,
    Saving,
}
const PLANS: [Plan; N] = [
    Plan::Other,
    Plan::Unit,
    Plan::Sales,
    Plan::Remaining,
    Plan::Overtime,
    Plan::Duration,
    Plan::Saving,
];
pub struct Planner(pub Vec<[i16; N]>);
pub fn keys(text: &str) -> Vec<usize> {
    let mut keys = vec![0];
    let mut prior = String::new();
    for word in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(72)
    {
        let s = word.to_lowercase();
        for term in [s.as_str(), &format!("{prior}/{s}")] {
            let hash = term.bytes().fold(0x811c9dc5u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(16777619)
            });
            keys.push(1 + hash as usize % (DIM - 1));
        }
        prior = s;
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}
impl Planner {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() != SIZE || !data.starts_with(&KIND) {
            return None;
        }
        let mut v = data[8..]
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]));
        let table = (0..DIM)
            .map(|_| std::array::from_fn(|_| v.next().unwrap()))
            .collect();
        Some(Self(table))
    }
    pub fn predict(&self, text: &str) -> Plan {
        let mut scores = [0i32; N];
        for i in keys(text) {
            for (s, &w) in scores.iter_mut().zip(&self.0[i]) {
                *s += i32::from(w)
            }
        }
        let mut order = [0, 1, 2, 3, 4, 5, 6];
        order.sort_by_key(|&i| std::cmp::Reverse(scores[i]));
        if scores[order[0]] - scores[order[1]] < 16 {
            Plan::Other
        } else {
            PLANS[order[0]]
        }
    }
}
