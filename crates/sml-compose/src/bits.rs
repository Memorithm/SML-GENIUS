//! Bit-sliced Boolean columns: one bit per sample row, 64 rows per word.

/// A column of `len` Boolean values packed in little-endian 64-bit words.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Col {
    words: Vec<u64>,
    len: usize,
}

impl Col {
    /// All-false column of `len` rows.
    #[must_use]
    pub fn zeros(len: usize) -> Self {
        Self {
            words: vec![0; len.div_ceil(64)],
            len,
        }
    }

    /// All-true column of `len` rows (bits past `len` stay clear).
    #[must_use]
    pub fn ones(len: usize) -> Self {
        let mut c = Self {
            words: vec![u64::MAX; len.div_ceil(64)],
            len,
        };
        c.mask_tail();
        c
    }

    /// Builds a column from a predicate over row indices.
    pub fn from_fn(len: usize, mut f: impl FnMut(usize) -> bool) -> Self {
        let mut c = Self::zeros(len);
        for r in 0..len {
            if f(r) {
                c.set(r, true);
            }
        }
        c
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn words(&self) -> &[u64] {
        &self.words
    }

    #[must_use]
    pub fn get(&self, r: usize) -> bool {
        (self.words[r / 64] >> (r % 64)) & 1 == 1
    }

    pub fn set(&mut self, r: usize, v: bool) {
        let m = 1u64 << (r % 64);
        if v {
            self.words[r / 64] |= m;
        } else {
            self.words[r / 64] &= !m;
        }
    }

    fn mask_tail(&mut self) {
        let r = self.len % 64;
        if r != 0 {
            if let Some(last) = self.words.last_mut() {
                *last &= (1u64 << r) - 1;
            }
        }
    }

    #[must_use]
    pub fn count_ones(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    #[must_use]
    pub fn and(&self, o: &Self) -> Self {
        self.zip(o, |a, b| a & b)
    }

    #[must_use]
    pub fn xor(&self, o: &Self) -> Self {
        self.zip(o, |a, b| a ^ b)
    }

    #[must_use]
    pub fn and_not(&self, o: &Self) -> Self {
        self.zip(o, |a, b| a & !b)
    }

    #[must_use]
    pub fn not(&self) -> Self {
        let mut c = Self {
            words: self.words.iter().map(|w| !w).collect(),
            len: self.len,
        };
        c.mask_tail();
        c
    }

    fn zip(&self, o: &Self, f: impl Fn(u64, u64) -> u64) -> Self {
        assert_eq!(self.len, o.len, "column length mismatch");
        Self {
            words: self
                .words
                .iter()
                .zip(&o.words)
                .map(|(&a, &b)| f(a, b))
                .collect(),
            len: self.len,
        }
    }

    /// Number of rows where both columns are set (`|self & o|`).
    #[must_use]
    pub fn and_count(&self, o: &Self) -> usize {
        self.words
            .iter()
            .zip(&o.words)
            .map(|(&a, &b)| (a & b).count_ones() as usize)
            .sum()
    }

    /// Iterates over set row indices.
    pub fn iter_ones(&self) -> impl Iterator<Item = usize> + '_ {
        self.words.iter().enumerate().flat_map(|(w, &word)| {
            let mut x = word;
            core::iter::from_fn(move || {
                if x == 0 {
                    None
                } else {
                    let t = x.trailing_zeros() as usize;
                    x &= x - 1;
                    Some(w * 64 + t)
                }
            })
        })
    }

    /// Heap bytes actually reserved for this column.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.words.capacity() * core::mem::size_of::<u64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_and_counts_match_naive() {
        let a = Col::from_fn(130, |r| r % 3 == 0);
        let b = Col::from_fn(130, |r| r % 5 == 0);
        assert_eq!(
            a.and(&b).count_ones(),
            (0..130).filter(|r| r % 15 == 0).count()
        );
        assert_eq!(a.and_count(&b), a.and(&b).count_ones());
        assert_eq!(a.not().count_ones(), 130 - a.count_ones());
        assert_eq!(Col::ones(130).count_ones(), 130);
        let ones: Vec<usize> = a.iter_ones().collect();
        assert_eq!(ones, (0..130).filter(|r| r % 3 == 0).collect::<Vec<_>>());
        assert_eq!(a.xor(&a).count_ones(), 0);
        assert_eq!(a.and_not(&b).count_ones(), a.count_ones() - a.and_count(&b));
    }
}
