//! Exact ranking over a factorized raw-source interval universe.
//! This is an experimental proposal mechanism, not a learned resolver.
//! A typed learner can score endpoints independently before this operation.
use std::{cmp::Ordering, collections::BinaryHeap};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub source_bytes: usize,
    pub endpoint_count: usize,
    pub index_cells: usize,
    pub frontier: usize,
    pub results: usize,
    /// Abstract index operations and heap insert/remove calls, not CPU cycles.
    pub work: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum Refusal {
    SourceBytes,
    Endpoints,
    Scores,
    Index,
    Frontier,
    Results,
    Work,
    Allocation,
    Arithmetic,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub score: i128,
}
impl Ord for Span {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.start.cmp(&self.start))
            .then_with(|| other.end.cmp(&self.end))
    }
}
impl PartialOrd for Span {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
#[derive(Debug, Eq, PartialEq)]
pub struct Ranked {
    pub spans: Vec<Span>,
    pub universe: u128,
    pub endpoint_count: usize,
    pub index_cells: usize,
    pub frontier_peak: usize,
    pub work: u64,
    /// Best not-yet-emitted entry; Some means results are only an exact prefix.
    pub next: Option<Span>,
    pub admissible: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Endpoint {
    start: usize,
    end: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Node {
    first: usize,
    lo: usize,
    hi: usize,
    best: usize,
    bias: i64,
    rank: Span,
}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> Ordering {
        self.rank
            .cmp(&o.rank)
            .then_with(|| self.lo.cmp(&o.lo))
            .then_with(|| self.hi.cmp(&o.hi))
            .then_with(|| self.first.cmp(&o.first))
            .then_with(|| self.best.cmp(&o.best))
    }
}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
struct Work {
    used: u64,
    cap: u64,
}
impl Work {
    fn tick(&mut self) -> Result<(), Refusal> {
        self.used = self.used.checked_add(1).ok_or(Refusal::Arithmetic)?;
        if self.used > self.cap {
            Err(Refusal::Work)
        } else {
            Ok(())
        }
    }
}
fn better(a: Option<usize>, b: Option<usize>, scores: &[i64]) -> Option<usize> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(i), Some(j)) => Some(
            if scores[i] > scores[j] || (scores[i] == scores[j] && i < j) {
                i
            } else {
                j
            },
        ),
    }
}
struct RangeMax<'a> {
    tree: Vec<Option<usize>>,
    base: usize,
    scores: &'a [i64],
}
impl<'a> RangeMax<'a> {
    fn build(scores: &'a [i64], lim: Limits, w: &mut Work) -> Result<Self, Refusal> {
        let base = scores
            .len()
            .max(1)
            .checked_next_power_of_two()
            .ok_or(Refusal::Arithmetic)?;
        let cells = base.checked_mul(2).ok_or(Refusal::Arithmetic)?;
        if cells > lim.index_cells {
            return Err(Refusal::Index);
        }
        let mut tree = Vec::new();
        tree.try_reserve_exact(cells)
            .map_err(|_| Refusal::Allocation)?;
        tree.resize(cells, None);
        for i in 0..scores.len() {
            w.tick()?;
            tree[base + i] = Some(i)
        }
        for i in (1..base).rev() {
            w.tick()?;
            tree[i] = better(tree[i * 2], tree[i * 2 + 1], scores)
        }
        Ok(Self { tree, base, scores })
    }
    fn best(&self, lo: usize, hi: usize, w: &mut Work) -> Result<usize, Refusal> {
        let (mut l, mut r) = (lo + self.base, hi + self.base);
        let mut ans = None;
        while l < r {
            w.tick()?;
            if l & 1 == 1 {
                ans = better(ans, self.tree[l], self.scores);
                l += 1
            }
            if r & 1 == 1 {
                r -= 1;
                ans = better(ans, self.tree[r], self.scores)
            }
            l /= 2;
            r /= 2;
        }
        ans.ok_or(Refusal::Arithmetic)
    }
}
struct Frontier<'a> {
    heap: BinaryHeap<Node>,
    peak: usize,
    lim: Limits,
    points: &'a [Endpoint],
    start: &'a [i64],
    end: RangeMax<'a>,
}
impl Frontier<'_> {
    fn add(
        &mut self,
        i: usize,
        l: usize,
        r: usize,
        bias: i64,
        w: &mut Work,
    ) -> Result<(), Refusal> {
        if l == r {
            return Ok(());
        }
        if self.heap.len() >= self.lim.frontier {
            return Err(Refusal::Frontier);
        }
        let j = self.end.best(l, r, w)?;
        w.tick()?;
        self.heap.try_reserve(1).map_err(|_| Refusal::Allocation)?;
        self.heap.push(Node {
            first: i,
            lo: l,
            hi: r,
            best: j,
            bias,
            rank: Span {
                start: self.points[i].start,
                end: self.points[j].end,
                score: i128::from(self.start[i])
                    + i128::from(self.end.scores[j])
                    + i128::from(bias),
            },
        });
        self.peak = self.peak.max(self.heap.len());
        Ok(())
    }
}
/// Exact lexicographic score order. No fixed source-span or model depth cap.
/// Score vectors are indexed by non-whitespace Unicode scalar order, not gold tokens.
/// A hard resource refusal returns no claimed prefix. A result-limit prefix retains
/// the first unseen candidate; the caller must never treat omitted spans as false.
pub fn rank(
    source: &str,
    start_scores: &[i64],
    end_scores: &[i64],
    lim: Limits,
) -> Result<Ranked, Refusal> {
    rank_joint(source, start_scores, end_scores, &[], lim)
}
/// Joint endpoint and non-whitespace scalar length-bin likelihood.
/// Bin b contains lengths [2^b, 2^(b+1)); every positive length belongs to one.
pub fn rank_joint(
    source: &str,
    start_scores: &[i64],
    end_scores: &[i64],
    length_bias: &[i64],
    lim: Limits,
) -> Result<Ranked, Refusal> {
    if source.len() > lim.source_bytes {
        return Err(Refusal::SourceBytes);
    }
    let mut w = Work {
        used: 0,
        cap: lim.work,
    };
    let mut n = 0usize;
    for c in source.chars() {
        w.tick()?;
        if !c.is_whitespace() {
            n = n.checked_add(1).ok_or(Refusal::Arithmetic)?;
            if n > lim.endpoint_count {
                return Err(Refusal::Endpoints);
            }
        }
    }
    if start_scores.len() != n || end_scores.len() != n {
        return Err(Refusal::Scores);
    }
    let universe = (n as u128)
        .checked_mul(n as u128 + 1)
        .ok_or(Refusal::Arithmetic)?
        / 2;
    let mut points = Vec::new();
    points
        .try_reserve_exact(n)
        .map_err(|_| Refusal::Allocation)?;
    for (lo, c) in source.char_indices() {
        w.tick()?;
        if !c.is_whitespace() {
            points.push(Endpoint {
                start: lo,
                end: lo + c.len_utf8(),
            })
        }
    }
    if n == 0 {
        return Ok(Ranked {
            spans: vec![],
            universe,
            endpoint_count: 0,
            index_cells: 0,
            frontier_peak: 0,
            work: w.used,
            next: None,
            admissible: false,
        });
    }
    if !length_bias.is_empty() && length_bias.len() < (usize::BITS - n.leading_zeros()) as usize {
        return Err(Refusal::Scores);
    }
    if n > lim.frontier {
        return Err(Refusal::Frontier);
    }
    let end = RangeMax::build(end_scores, lim, &mut w)?;
    let index_cells = end.tree.len();
    let mut f = Frontier {
        heap: BinaryHeap::new(),
        peak: 0,
        lim,
        points: &points,
        start: start_scores,
        end,
    };
    for i in 0..n {
        if length_bias.is_empty() {
            f.add(i, i, n, 0, &mut w)?;
        } else {
            let mut width = 1usize;
            let mut b = 0;
            while width <= n - i {
                let lo = i + width - 1;
                let hi = i + width.saturating_mul(2).saturating_sub(1).min(n - i);
                f.add(i, lo, hi, length_bias[b], &mut w)?;
                b += 1;
                if width > usize::MAX / 2 {
                    break;
                }
                width *= 2;
            }
        }
    }
    let wanted = lim
        .results
        .min(usize::try_from(universe).unwrap_or(usize::MAX));
    let mut spans = Vec::new();
    spans
        .try_reserve_exact(wanted)
        .map_err(|_| Refusal::Allocation)?;
    while spans.len() < wanted {
        w.tick()?;
        let node = f.heap.pop().ok_or(Refusal::Arithmetic)?;
        spans.push(node.rank);
        f.add(node.first, node.lo, node.best, node.bias, &mut w)?;
        f.add(node.first, node.best + 1, node.hi, node.bias, &mut w)?;
    }
    let next = f.heap.peek().map(|n| n.rank);
    Ok(Ranked {
        spans,
        universe,
        endpoint_count: n,
        index_cells,
        frontier_peak: f.peak,
        work: w.used,
        next,
        admissible: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn limit() -> Limits {
        Limits {
            source_bytes: 1000,
            endpoint_count: 1000,
            index_cells: 4096,
            frontier: 4096,
            results: 1000,
            work: 1000000,
        }
    }
    fn brute(s: &str, a: &[i64], b: &[i64]) -> Vec<Span> {
        let points: Vec<_> = s
            .char_indices()
            .filter(|(_, c)| !c.is_whitespace())
            .collect();
        let mut out = vec![];
        for (i, &(lo, _)) in points.iter().enumerate() {
            for (j, &(off, c)) in points.iter().enumerate().skip(i) {
                out.push(Span {
                    start: lo,
                    end: off + c.len_utf8(),
                    score: i128::from(a[i]) + i128::from(b[j]),
                })
            }
        }
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }
    #[test]
    fn all_scores_exact() {
        for mut mask in 0..729u32 {
            let mut a = [0; 3];
            let mut b = [0; 3];
            for v in a.iter_mut().chain(b.iter_mut()) {
                *v = (mask % 3) as i64 - 1;
                mask /= 3;
            }
            let expected = brute("a 😀z", &a, &b);
            for k in 0..=7 {
                let mut l = limit();
                l.results = k;
                let got = rank("a 😀z", &a, &b, l).unwrap();
                assert_eq!(got.spans, expected[..k.min(6)]);
                assert_eq!(got.next, expected.get(k).copied());
                assert!(!got.admissible);
            }
        }
    }
    #[test]
    fn rejects_and_keeps_unicode() {
        let a = [i64::MAX, i64::MIN];
        let b = [i64::MAX, i64::MIN];
        let got = rank("A 🧬", &a, &b, limit()).unwrap();
        assert_eq!(got.spans, brute("A 🧬", &a, &b));
        assert_eq!(got.universe, 3);
        let mut l = limit();
        l.work = 2;
        assert_eq!(rank("A 🧬", &a, &b, l), Err(Refusal::Work));
        l = limit();
        l.index_cells = 2;
        assert_eq!(rank("A 🧬", &a, &b, l), Err(Refusal::Index));
        l = limit();
        l.frontier = 1;
        assert_eq!(rank("A 🧬", &a, &b, l), Err(Refusal::Frontier));
        l = limit();
        l.endpoint_count = 1;
        assert_eq!(rank("A 🧬", &a, &b, l), Err(Refusal::Endpoints));
        assert_eq!(rank("a", &[], &[], limit()), Err(Refusal::Scores));
        assert_eq!(rank("  \n", &[], &[], limit()).unwrap().universe, 0);
    }
}

#[cfg(test)]
mod joint_tests {
    use super::*;
    #[test]
    fn exact_all_bins_ties_and_prefix() {
        let s = "é a β😀 z q x";
        let points: Vec<_> = s
            .char_indices()
            .filter(|(_, c)| !c.is_whitespace())
            .collect();
        let n = points.len();
        for seed in 0..127usize {
            let a: Vec<_> = (0..n)
                .map(|i| ((seed * 19 + i * 11) % 7) as i64 - 3)
                .collect();
            let b: Vec<_> = (0..n)
                .map(|i| ((seed * 7 + i * 19) % 9) as i64 - 4)
                .collect();
            let bias: Vec<_> = (0..3)
                .map(|i| ((seed * 13 + i * 5) % 11) as i64 - 5)
                .collect();
            let mut expected = vec![];
            for i in 0..n {
                for j in i..n {
                    let q = (usize::BITS - (j - i + 1).leading_zeros() - 1) as usize;
                    expected.push(Span {
                        start: points[i].0,
                        end: points[j].0 + points[j].1.len_utf8(),
                        score: a[i] as i128 + b[j] as i128 + bias[q] as i128,
                    });
                }
            }
            expected.sort_unstable_by(|a, b| b.cmp(a));
            for k in 0..=expected.len() + 1 {
                let lim = Limits {
                    source_bytes: s.len(),
                    endpoint_count: n,
                    index_cells: 32,
                    frontier: 128,
                    results: k,
                    work: 20000,
                };
                let got = rank_joint(s, &a, &b, &bias, lim).unwrap();
                assert_eq!(got.spans, expected[..k.min(expected.len())]);
                assert_eq!(got.next, expected.get(k).copied());
                assert_eq!(got.universe, expected.len() as u128);
            }
        }
    }
    #[test]
    fn rejects_missing_bins_and_frontier() {
        let s = "abcde";
        let a = [0; 5];
        let mut l = Limits {
            source_bytes: 5,
            endpoint_count: 5,
            index_cells: 16,
            frontier: 40,
            results: 5,
            work: 20000,
        };
        assert_eq!(rank_joint(s, &a, &a, &[0, 0], l), Err(Refusal::Scores));
        l.frontier = 5;
        assert_eq!(rank_joint(s, &a, &a, &[0, 0, 0], l), Err(Refusal::Frontier));
    }
}
