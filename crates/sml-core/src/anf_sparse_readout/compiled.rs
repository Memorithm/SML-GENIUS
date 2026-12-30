//! Optional fixed-alpha inference for a fitted hierarchical binary readout.
use super::{SparseBinaryReadout, SparseReadoutError};

#[derive(Debug, Clone, PartialEq)]
struct Node {
    probability: f64,
    // Root is at index 0 and is never a child. Zero denotes an absent edge.
    child: [u32; 2],
}

/// Immutable sparse trie with one node per observed prefix. A changed alpha
/// or different TRAIN counts require a fresh compilation.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledSparseBinaryReadout {
    nodes: Vec<Node>,
    width: usize,
}

impl SparseBinaryReadout {
    /// Compile TRAIN probabilities at a fixed alpha. Refuse an insufficient
    /// node budget before allocating, including the root in the budget.
    pub fn compile_with_alpha(
        &self,
        alpha: f64,
        max_nodes: usize,
    ) -> Result<CompiledSparseBinaryReadout, SparseReadoutError> {
        if !alpha.is_finite() || alpha <= 0.0 {
            return Err(SparseReadoutError::Shape);
        }
        let count = self.stored_contexts();
        if count > max_nodes || count > u32::MAX as usize {
            return Err(SparseReadoutError::Overflow);
        }
        let root = self.counts[0].get(&0).ok_or(SparseReadoutError::Empty)?;
        let p = (root[1] as f64 + 0.5) / (self.samples as f64 + 1.0);
        let mut nodes = Vec::new();
        nodes
            .try_reserve_exact(count)
            .map_err(|_| SparseReadoutError::Overflow)?;
        self.emit_prefix(&mut nodes, 0, 0, p, alpha);
        debug_assert_eq!(nodes.len(), count);
        Ok(CompiledSparseBinaryReadout {
            nodes,
            width: self.width,
        })
    }

    // Depth is bounded by the fitted width (<= 63). The parent probability
    // is computed once, with exactly the reference floating-point operations.
    fn emit_prefix(
        &self,
        nodes: &mut Vec<Node>,
        depth: usize,
        row: u64,
        p: f64,
        alpha: f64,
    ) -> u32 {
        let index = nodes.len();
        nodes.push(Node {
            probability: p,
            child: [0; 2],
        });
        if depth < self.width {
            for bit in 0..2 {
                let key = row | ((bit as u64) << depth);
                if let Some(c) = self.counts[depth + 1].get(&key) {
                    let n = (c[0] + c[1]) as f64;
                    let kt = (c[1] as f64 + 0.5) / (n + 1.0);
                    let weight = n / (n + alpha);
                    let next = weight * kt + (1.0 - weight) * p;
                    nodes[index].child[bit] = self.emit_prefix(nodes, depth + 1, key, next, alpha);
                }
            }
        }
        index as u32
    }
}

impl CompiledSparseBinaryReadout {
    /// Look up the deepest observed prefix, least significant bit first.
    /// No deeper count can exist below an absent edge, since fit inserts
    /// every shorter prefix of every observed address.
    pub fn predict_one(&self, mut row: u64) -> Result<f64, SparseReadoutError> {
        if row >> self.width != 0 {
            return Err(SparseReadoutError::Width);
        }
        let mut node = &self.nodes[0];
        for _ in 0..self.width {
            let child = node.child[(row & 1) as usize];
            if child == 0 {
                break;
            }
            node = &self.nodes[child as usize];
            row >>= 1;
        }
        Ok(node.probability)
    }

    pub fn stored_contexts(&self) -> usize {
        self.nodes.len()
    }

    /// Payload of the live nodes only. Excludes allocator and Vec metadata.
    pub fn node_bytes(&self) -> usize {
        std::mem::size_of_val(self.nodes.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_even_for_missing_paths_and_nondefault_alpha() {
        for width in 0..=10 {
            let limit = 1 << width;
            let rows: Vec<_> = (0..89u64).map(|i| (i * i + 3 * i + 1) % limit).collect();
            let labels: Vec<_> = (0..rows.len()).map(|i| i % 5 <= 1).collect();
            let m = SparseBinaryReadout::fit(&rows, &labels, width).unwrap();
            let n = m.stored_contexts();
            assert_eq!(
                m.compile_with_alpha(4.0, n - 1),
                Err(SparseReadoutError::Overflow)
            );
            for alpha in [f64::MIN_POSITIVE, 0.125, 4.0, 19.5, f64::MAX] {
                let trie = m.compile_with_alpha(alpha, n).unwrap();
                assert_eq!(trie.stored_contexts(), n);
                assert_eq!(trie.node_bytes(), n * std::mem::size_of::<Node>());
                for row in 0..limit {
                    assert_eq!(
                        trie.predict_one(row).unwrap().to_bits(),
                        m.predict_with_alpha(row, alpha).unwrap().to_bits()
                    );
                }
                assert_eq!(trie.predict_one(limit), Err(SparseReadoutError::Width));
            }
        }
    }

    #[test]
    fn width_63_is_sparse_and_invalid_alpha_is_rejected() {
        let high = 1u64 << 62;
        let m = SparseBinaryReadout::fit(&[0, high], &[true, false], 63).unwrap();
        for a in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(m.compile_with_alpha(a, 65), Err(SparseReadoutError::Shape));
        }
        let trie = m.compile_with_alpha(4.0, 65).unwrap();
        assert_eq!(trie.stored_contexts(), 65);
        for row in [0, 1, high, high + 3, 1u64 << 63] {
            assert_eq!(trie.predict_one(row), m.predict_one(row));
        }
    }
}
