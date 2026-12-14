//! Incremental DBM-04E for a single bounded sequence. This does not install
//! a graph callback. All history is private to the session and reversible.
use super::super::super::{MAX_TOKENS, MIX};
use super::{identity, softmax, Key, MemoryError, PlanePrediction, Result, WIDTH};

/// An enabled session stores packed keys and the original floating values.
/// The precision and the OFF switch are fixed for the entire session.
/// Create a new session when changing either, or when starting another episode.
/// Sessions deliberately have no Debug, serialization or shared global state.
pub struct PlaneSession<const B: usize> {
    episode: u64,
    enabled: bool,
    position: usize,
    keys: Vec<Key<B>>,
    rows: Vec<Vec<f32>>,
    sums: Vec<f64>,
}

impl<const B: usize> PlaneSession<B> {
    pub fn new(episode: u64, enabled: bool) -> Result<Self> {
        super::validate_precision::<B>()?;
        Ok(Self {
            episode,
            enabled,
            position: 0,
            keys: Vec::new(),
            rows: Vec::new(),
            sums: if enabled {
                vec![0.0; WIDTH]
            } else {
                Vec::new()
            },
        })
    }

    /// The position required by the next push.
    #[must_use]
    pub fn position(&self) -> usize {
        self.position
    }

    /// Drop speculative positions at and after `keep`. Rejected rewinds
    /// leave the previously committed prefix intact.
    pub fn rewind(&mut self, episode: u64, keep: usize) -> Result<()> {
        if episode != self.episode || keep > self.position {
            return Err(MemoryError::Geometry);
        }
        self.rows.truncate(keep);
        self.keys.truncate(keep);
        self.position = keep;
        Ok(())
    }

    /// Consume exactly one new token. An out-of-order call, a different
    /// sequence, invalid values or exceeding 64 tokens cannot advance the cursor.
    /// No implicit eviction: the caller controls the context boundary.
    pub fn push(&mut self, episode: u64, position: usize, row: &[f32]) -> Result<PlanePrediction> {
        if episode != self.episode
            || position != self.position
            || position >= MAX_TOKENS
            || row.len() != WIDTH
        {
            return Err(MemoryError::Geometry);
        }
        if !row.iter().all(|v| v.is_finite()) {
            return Err(MemoryError::NonFinite);
        }
        if !self.enabled {
            self.position += 1;
            return Ok(PlanePrediction {
                weights: identity(self.position),
                output: row.to_vec(),
            });
        }

        let query = Key::<B>::encode(row);
        let mut scores = Vec::with_capacity(position + 1);
        scores.extend(self.keys.iter().map(|k| Some(query.score(k))));
        // The diagonal dot is the exact sum already computed by encode.
        scores.push(Some(query.normalize(&query, query.norm2)));
        let weights = softmax(&scores);
        let output = if weights[..position].iter().all(|&p| p == 0.0) {
            row.to_vec()
        } else {
            // Keep each lane's product and reduction order identical to
            // dense_memory::output. Traverse adjacent coordinates together.
            self.sums.fill(-0.0);
            let visible = self
                .rows
                .iter()
                .map(Vec::as_slice)
                .chain(std::iter::once(row));
            for (&p, value) in weights.iter().zip(visible) {
                for (acc, &v) in self.sums.iter_mut().zip(value) {
                    *acc += p * f64::from(v);
                }
            }
            row.iter()
                .zip(&self.sums)
                .map(|(&h, &sum)| ((1.0 - MIX) * f64::from(h) + MIX * sum) as f32)
                .collect()
        };
        self.keys.push(query);
        self.rows.push(row.to_vec());
        self.position += 1;
        Ok(PlanePrediction { weights, output })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{infer, Episode};
    use super::*;

    fn sample() -> Episode {
        let mut rows: Vec<Vec<f32>> = (0..MAX_TOKENS)
            .map(|i| {
                (0..WIDTH)
                    .map(|j| {
                        let x = (((i + 3) * (j + 17) + i * 13) % 127) as f32 - 63.0;
                        match j % 64 {
                            0 => -0.0,
                            1 => 0.0,
                            2 => f32::from_bits(1),
                            3 => -f32::from_bits(1),
                            _ => x * 2.0_f32.powi((j / 64) as i32 - 17),
                        }
                    })
                    .collect()
            })
            .collect();
        rows[0].fill(-0.0);
        rows[1].fill(0.0);
        rows[15][63] = f32::MAX;
        rows[16][63] = -f32::MAX;
        Episode { id: 11, rows }
    }

    fn exact(a: &PlanePrediction, b: &PlanePrediction) {
        assert_eq!(a.weights.len(), b.weights.len());
        assert_eq!(a.output.len(), WIDTH);
        assert!(a
            .weights
            .iter()
            .zip(&b.weights)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(a
            .output
            .iter()
            .zip(&b.output)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    fn replay<const B: usize>(enabled: bool) {
        let mut e = sample();
        let mut state = PlaneSession::<B>::new(e.id, enabled).unwrap();
        let initial = infer::<B>(&e, enabled).unwrap();
        for (i, (row, p)) in e.rows.iter().zip(&initial).enumerate() {
            exact(&state.push(e.id, i, row).unwrap(), p);
        }
        assert_eq!(state.position(), MAX_TOKENS);
        assert_eq!(
            state.push(e.id, MAX_TOKENS, &e.rows[0]).unwrap_err(),
            MemoryError::Geometry
        );
        assert_eq!(state.rewind(12, 0), Err(MemoryError::Geometry));
        assert_eq!(
            state.rewind(e.id, MAX_TOKENS + 1),
            Err(MemoryError::Geometry)
        );
        assert_eq!(state.position(), MAX_TOKENS);
        for keep in [32, 17, 1, 0] {
            state.rewind(e.id, keep).unwrap();
            assert_eq!(state.keys.len(), if enabled { keep } else { 0 });
            assert_eq!(state.rows.len(), state.keys.len());
            e.rows[keep..].reverse();
            let changed = infer::<B>(&e, enabled).unwrap();
            for (i, p) in changed.iter().enumerate().skip(keep) {
                exact(&state.push(e.id, i, &e.rows[i]).unwrap(), p);
            }
        }
        if !enabled {
            assert!(state.rows.is_empty() && state.keys.is_empty() && state.sums.is_empty());
        }
    }

    #[test]
    fn matches_batch_across_all_widths_and_alternate_suffixes() {
        for enabled in [false, true] {
            replay::<2>(enabled);
            replay::<4>(enabled);
            replay::<6>(enabled);
            replay::<8>(enabled);
        }
    }

    #[test]
    fn invalid_push_is_atomic_and_history_is_owned() {
        assert!(matches!(
            PlaneSession::<3>::new(1, true),
            Err(MemoryError::Geometry)
        ));
        for enabled in [false, true] {
            let e = sample();
            let expected = infer::<4>(&e, enabled).unwrap();
            let mut session = PlaneSession::<4>::new(e.id, enabled).unwrap();
            let mut scratch = e.rows[0].clone();
            exact(&session.push(e.id, 0, &scratch).unwrap(), &expected[0]);
            scratch.fill(f32::NAN);
            assert_eq!(
                session.push(e.id, 1, &scratch).unwrap_err(),
                MemoryError::NonFinite
            );
            for (id, pos, row) in [
                (12, 1, &e.rows[1][..]),
                (11, 0, &e.rows[1][..]),
                (11, 2, &e.rows[1][..]),
                (11, 1, &e.rows[1][..WIDTH - 1]),
            ] {
                assert_eq!(
                    session.push(id, pos, row).unwrap_err(),
                    MemoryError::Geometry
                );
            }
            assert_eq!(session.position(), 1);
            exact(&session.push(e.id, 1, &e.rows[1]).unwrap(), &expected[1]);
        }
    }
}
