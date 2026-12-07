//! Conventional references for QWL-07A comparisons.
//!
//! * [`ConventionalMap`]: an ordinary bounded hash map with FIFO eviction,
//!   the "conventional external memory" control;
//! * [`exhaustive_lookup`]: linear scan of an append-only log, the exhaustive
//!   control used on small corpora.
//!
//! Neither is an SML mechanism; both exist only to bound what the SML
//! adapters must at least match.

use std::collections::{BTreeMap, VecDeque};

use crate::codec::ContextId;

/// Bounded map; when full, the oldest inserted key is evicted.
#[derive(Debug, Clone)]
pub struct ConventionalMap {
    capacity: usize,
    entries: BTreeMap<(ContextId, Vec<u8>), Vec<u8>>,
    order: VecDeque<(ContextId, Vec<u8>)>,
    evictions: u64,
}

impl ConventionalMap {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: BTreeMap::new(),
            order: VecDeque::new(),
            evictions: 0,
        }
    }

    pub fn write(&mut self, context: ContextId, key: &[u8], value: &[u8]) {
        let id = (context, key.to_vec());
        if self.entries.insert(id.clone(), value.to_vec()).is_none() {
            self.order.push_back(id);
            while self.entries.len() > self.capacity {
                if let Some(old) = self.order.pop_front() {
                    self.entries.remove(&old);
                    self.evictions += 1;
                }
            }
        }
    }

    pub fn retract(&mut self, context: ContextId, key: &[u8]) {
        let id = (context, key.to_vec());
        if self.entries.remove(&id).is_some() {
            self.order.retain(|k| k != &id);
        }
    }

    #[must_use]
    pub fn read(&self, context: ContextId, key: &[u8]) -> Option<&[u8]> {
        self.entries
            .get(&(context, key.to_vec()))
            .map(Vec::as_slice)
    }

    #[must_use]
    pub const fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Approximate payload bytes (keys + values), excluding allocator overhead.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|((_, k), v)| 4 + k.len() + v.len())
            .sum()
    }
}

/// One appended event of the exhaustive control log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub context: ContextId,
    pub key: Vec<u8>,
    /// `None` is a retraction.
    pub value: Option<Vec<u8>>,
}

/// Latest value for `(context, key)` by scanning the whole log from the end.
/// Returns the value and the number of events inspected.
#[must_use]
pub fn exhaustive_lookup<'a>(
    log: &'a [LogEvent],
    context: ContextId,
    key: &[u8],
) -> (Option<&'a [u8]>, usize) {
    for (inspected, event) in log.iter().rev().enumerate() {
        if event.context == context && event.key == key {
            return (event.value.as_deref(), inspected + 1);
        }
    }
    (None, log.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventional_map_evicts_fifo_and_retracts() {
        let mut m = ConventionalMap::new(2);
        m.write(ContextId(0), b"a", b"1");
        m.write(ContextId(0), b"b", b"2");
        m.write(ContextId(0), b"a", b"1b");
        m.write(ContextId(0), b"c", b"3");
        assert_eq!(m.read(ContextId(0), b"a"), None);
        assert_eq!(m.read(ContextId(0), b"c"), Some(&b"3"[..]));
        assert_eq!(m.evictions(), 1);
        m.retract(ContextId(0), b"c");
        assert_eq!(m.read(ContextId(0), b"c"), None);
    }

    #[test]
    fn exhaustive_lookup_returns_latest_and_counts_work() {
        let log = vec![
            LogEvent {
                context: ContextId(0),
                key: b"k".to_vec(),
                value: Some(b"v1".to_vec()),
            },
            LogEvent {
                context: ContextId(1),
                key: b"k".to_vec(),
                value: Some(b"other".to_vec()),
            },
            LogEvent {
                context: ContextId(0),
                key: b"k".to_vec(),
                value: Some(b"v2".to_vec()),
            },
        ];
        assert_eq!(
            exhaustive_lookup(&log, ContextId(0), b"k"),
            (Some(&b"v2"[..]), 1)
        );
        assert_eq!(
            exhaustive_lookup(&log, ContextId(1), b"k"),
            (Some(&b"other"[..]), 2)
        );
        assert_eq!(exhaustive_lookup(&log, ContextId(2), b"k"), (None, 3));
    }
}
